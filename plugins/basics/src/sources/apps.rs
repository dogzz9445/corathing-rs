//! 실행 앱 데이터소스: 프로그램 경로와 인자를 모아 두고 켠다 (C# 판 ExecutableApps).

use corathing_sdk::Field;
use corathing_sdk::live::{
    ActionInfo, ActionResult, Args, CollectionInfo, DataSource, DataSourceFactory, Hub, Item, PointInfo, Value,
    ValueKind, actions,
};
use gpui_kit::{App, Entity};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::command::split_args;
use super::common::{arg, first_config, next_config};

pub struct AppsFactory;

#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
struct AppEntry {
    name: String,
    path: String,
    #[serde(default)]
    args: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    workdir: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct AppsConfig {
    #[serde(default)]
    apps: Vec<AppEntry>,
}

impl DataSourceFactory for AppsFactory {
    fn key(&self) -> &'static str {
        "basics.apps"
    }
    fn display_name(&self) -> &'static str {
        "실행 앱"
    }
    fn description(&self) -> &'static str {
        "프로그램 경로와 인자를 모아 두고, 항목 목록이나 실행 버튼으로 켜요."
    }
    fn default_config(&self) -> Json {
        serde_json::to_value(AppsConfig::default()).unwrap_or_default()
    }
    fn create(&self, config: &Json, hub: Entity<Hub>, cx: &mut App) -> Box<dyn DataSource> {
        let config: AppsConfig = first_config(config);
        let source = AppsSource { config };
        source.publish(&hub, cx);
        Box::new(source)
    }
}

struct AppsSource {
    config: AppsConfig,
}

const APPS: &str = "apps";

impl AppsSource {
    fn publish(&self, hub: &Entity<Hub>, cx: &mut App) {
        let items: Vec<Item> = self
            .config
            .apps
            .iter()
            .enumerate()
            .map(|(i, a)| Item {
                id: i.to_string(),
                title: if a.name.trim().is_empty() { a.path.clone() } else { a.name.clone() },
                subtitle: Some(if a.args.is_empty() { a.path.clone() } else { format!("{} {}", a.path, a.args) }),
                fields: [
                    ("name".to_string(), a.name.clone()),
                    ("path".to_string(), a.path.clone()),
                    ("args".to_string(), a.args.clone()),
                    ("workdir".to_string(), a.workdir.clone()),
                ]
                .into(),
                active: false,
            })
            .collect();
        let count = self.config.apps.len() as f64;
        hub.update(cx, |hub, cx| {
            hub.state.set_points(vec![PointInfo::new("count", "앱 수", ValueKind::Number)]);
            hub.state.set_collections(vec![CollectionInfo {
                id: APPS.into(),
                name: "앱".into(),
                fields: vec![
                    Field::text("name", "이름"),
                    Field::text("path", "경로"),
                    Field::text("args", "인자"),
                    Field::text("workdir", "작업 폴더"),
                ],
                item_actions: vec![actions::RUN.into()],
                editable: true,
            }]);
            hub.state.set_items(APPS, items);
            hub.publish_all([("count".to_string(), Value::Number(count))], cx);
        });
    }

    fn entry_from(args: &Args, base: AppEntry) -> AppEntry {
        let pick = |key: &str, old: String| args.get(key).map(|v| v.trim().to_string()).unwrap_or(old);
        AppEntry {
            name: pick("name", base.name),
            path: pick("path", base.path),
            args: pick("args", base.args),
            workdir: pick("workdir", base.workdir),
        }
    }

    fn find(&self, args: &Args) -> Option<usize> {
        let item = arg(args, actions::ITEM);
        item.parse::<usize>()
            .ok()
            .filter(|i| *i < self.config.apps.len())
            .or_else(|| self.config.apps.iter().position(|a| a.name == item))
    }

    fn run(&self, entry: &AppEntry) -> ActionResult {
        if entry.path.trim().is_empty() {
            return ActionResult::fail("경로가 비었어요");
        }
        let mut command = std::process::Command::new(entry.path.trim());
        command.args(split_args(&entry.args));
        if !entry.workdir.trim().is_empty() {
            command.current_dir(entry.workdir.trim());
        }
        match command.spawn() {
            Ok(_) => ActionResult::ok_with(format!("'{}' 를 켰어요", if entry.name.is_empty() { &entry.path } else { &entry.name })),
            Err(e) => ActionResult::fail(format!("켜지 못했어요: {e}")),
        }
    }
}

impl DataSource for AppsSource {
    fn actions(&self) -> Vec<ActionInfo> {
        vec![
            ActionInfo::new(actions::RUN, "켜기", vec![Field::item(actions::ITEM, "앱", APPS)]),
            ActionInfo::new(actions::ADD, "앱 추가", vec![Field::text("name", "이름"), Field::text("path", "경로"), Field::text("args", "인자")]),
            ActionInfo::new(actions::UPDATE, "앱 고치기", vec![Field::item(actions::ITEM, "앱", APPS)]),
            ActionInfo::new(actions::REMOVE, "앱 지우기", vec![Field::item(actions::ITEM, "앱", APPS)]),
        ]
    }

    fn invoke(&mut self, action: &str, args: &Args, hub: &Entity<Hub>, cx: &mut App) -> ActionResult {
        let result = match action {
            actions::RUN | actions::APPLY => {
                return match self.find(args) {
                    Some(i) => self.run(&self.config.apps[i].clone()),
                    None => ActionResult::fail("켤 앱을 찾지 못했어요"),
                };
            }
            actions::ADD => {
                let entry = Self::entry_from(args, AppEntry::default());
                if entry.path.is_empty() {
                    Err("경로가 비었어요".to_string())
                } else {
                    self.config.apps.push(entry);
                    Ok(())
                }
            }
            actions::UPDATE => match self.find(args) {
                Some(i) => {
                    self.config.apps[i] = Self::entry_from(args, self.config.apps[i].clone());
                    Ok(())
                }
                None => Err("고칠 앱을 찾지 못했어요".into()),
            },
            actions::REMOVE => match self.find(args) {
                Some(i) => {
                    self.config.apps.remove(i);
                    Ok(())
                }
                None => Err("지울 앱을 찾지 못했어요".into()),
            },
            other => Err(format!("'{other}' 는 실행 앱이 할 수 없는 일이에요")),
        };
        match result {
            Ok(()) => {
                self.publish(hub, cx);
                ActionResult::ok()
            }
            Err(e) => ActionResult::fail(e),
        }
    }

    fn config(&self) -> Option<Json> {
        serde_json::to_value(&self.config).ok()
    }

    fn reconfigure(&mut self, config: &Json, hub: &Entity<Hub>, cx: &mut App) {
        self.config = next_config(config, &self.config);
        self.publish(hub, cx);
    }
}
