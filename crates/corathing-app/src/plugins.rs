//! 플러그인 불러오기. 규약은 corathing-sdk 의 문서를 본다.
//!
//! - 실행 파일 폴더와 그 아래 `plugins/` 에서 `corathing_plugin_*` 라이브러리를 찾는다.
//! - ABI 줄이 본체와 하나라도 다르면 불러오지 않는다.
//! - 플러그인 함수는 모두 `catch_unwind` 안에서 부른다.
//! - 불러온 라이브러리는 내리지 않는다 (프로그램이 끝날 때까지 둔다). 그래서 끄고 켜는 것은 다시 켤 때 적용된다.
//! - 꺼 둔 플러그인은 파일을 열지도 않는다. 목록은 [`PluginList`] 이 `plugins.json` 에 적는다.

use std::ffi::CStr;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use corathing_sdk::corathing_core::abi::AbiInfo;
use corathing_sdk::corathing_core::plugin_list::{ALWAYS_ON, PluginInfo, PluginList, Seen};
use corathing_sdk::{ABI_SYMBOL, INFO_SYMBOL, PLUGIN_SYMBOL, PluginConstructor, Registry, TextFn};
use gpui_kit::{App, Global};

pub struct LoadedPlugins {
    pub registry: Registry,
    pub plugins: Plugins,
}

/// 찾은 플러그인들과 꺼 둔 목록.
pub struct Plugins {
    pub reports: Vec<PluginReport>,
    list: PluginList,
    /// 목록을 적을 파일. 없으면 끄고 켤 수 없다.
    file: Option<PathBuf>,
    /// 목록을 읽지 못한 까닭.
    unreadable: Option<String>,
}
impl Global for Plugins {}

pub struct PluginReport {
    /// 목록에서 이 플러그인을 가리는 이름: 앞뒤를 뗀 파일 이름.
    pub id: String,
    pub path: PathBuf,
    /// 파일에서 읽은 것. 예전에 빌드한 플러그인에는 없다.
    pub info: Option<PluginInfo>,
    pub outcome: Outcome,
}

pub enum Outcome {
    Loaded {
        name: &'static str,
        widgets: Vec<&'static str>,
        sources: Vec<&'static str>,
        duplicate_keys: Vec<&'static str>,
    },
    /// 버전이 달라서 불러오지 않음.
    Rejected { mismatches: Vec<&'static str>, plugin_abi: String },
    Failed(String),
    /// 꺼 두어서 파일을 열지 않음.
    Off,
    /// 켜 두었지만 이번에는 기본 플러그인만으로 켜서 파일을 열지 않음.
    LeftOut,
}

impl PluginReport {
    pub fn summary(&self) -> String {
        let file = self.path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        match &self.outcome {
            Outcome::Loaded { name, widgets, duplicate_keys, .. } => {
                let mut line = format!("불러옴 {file} ({name}): {}", widgets.join(", "));
                if !duplicate_keys.is_empty() {
                    line.push_str(&format!(" / 이미 있는 key 라 버림: {}", duplicate_keys.join(", ")));
                }
                line
            }
            Outcome::Rejected { mismatches, plugin_abi } => {
                format!("거절 {file}: 버전이 다름 ({}) — 플러그인 쪽 {plugin_abi}", mismatches.join(", "))
            }
            Outcome::Failed(reason) => format!("실패 {file}: {reason}"),
            Outcome::Off => format!("꺼 둠 {file}"),
            Outcome::LeftOut => format!("빼고 켬 {file}"),
        }
    }

    /// 켜 두었는데 다 불러오지 못했으면 그 까닭.
    pub fn trouble(&self) -> Option<String> {
        let whole = match &self.outcome {
            Outcome::Loaded { duplicate_keys, .. } => duplicate_keys.is_empty(),
            Outcome::Off | Outcome::LeftOut => true,
            Outcome::Rejected { .. } | Outcome::Failed(_) => false,
        };
        (!whole).then(|| self.summary())
    }
}

impl Plugins {
    /// 이 앱이 작업 공간의 주인이 된 뒤에 부른다. 이번에 불러온 것을 적어 두고, 읽지 못한 목록은 따로 남기고 알릴 글을 돌려준다.
    pub fn remember(&mut self) -> Option<String> {
        let notice = self.unreadable.take().map(|problem| {
            let aside = self.file.as_ref().map(|file| {
                let kept = crate::storage::free_name(&file.with_file_name("plugins.broken.json"));
                std::fs::rename(file, &kept).map(|()| kept.file_name().unwrap_or_default().to_string_lossy().into_owned())
            });
            match aside {
                Some(Ok(kept)) => format!("꺼 둔 플러그인 목록을 읽지 못해서 모두 켰어요. 예전 파일은 {kept} 에 남겼어요: {problem}"),
                _ => {
                    self.file = None;
                    format!("꺼 둔 플러그인 목록을 읽지 못해서 모두 켰어요. 이번에는 끄거나 켤 수 없어요: {problem}")
                }
            }
        });
        let mut list = self.list.clone();
        for report in &self.reports {
            if let Outcome::Loaded { name, widgets, sources, .. } = &report.outcome {
                let keys = |keys: &[&str]| keys.iter().map(|k| k.to_string()).collect();
                list.saw(&report.id, Seen { name: name.to_string(), info: report.info.clone().unwrap_or_default(), widgets: keys(widgets), sources: keys(sources) });
            }
        }
        if list != self.list
            && let Err(e) = self.store(list)
        {
            eprintln!("plugins.json: {e}");
        }
        notice
    }

    fn store(&mut self, list: PluginList) -> Result<(), String> {
        let file = self.file.as_ref().ok_or("꺼 둔 목록을 저장할 수 없어요")?;
        list.save(file)?;
        self.list = list;
        Ok(())
    }

    /// 다음에 켤 때 불러올지.
    pub fn will_be_on(&self, report: &PluginReport) -> bool {
        !self.list.is_off(&report.id)
    }

    /// 앱을 다시 켜야 적용되는 것이 있다.
    pub fn is_waiting(&self, report: &PluginReport) -> bool {
        self.will_be_on(report) == matches!(report.outcome, Outcome::Off | Outcome::LeftOut)
    }

    /// 이번에는 기본 플러그인만으로 켰고, 그래서 빠진 것이 있다.
    pub fn is_left_out(&self) -> bool {
        self.reports.iter().any(|r| matches!(r.outcome, Outcome::LeftOut))
    }

    /// 이름과 위젯·데이터소스의 수. 불러오지 않은 것은 마지막으로 불러왔을 때 본 것이다.
    pub fn about(&self, report: &PluginReport) -> (String, Option<(usize, usize)>) {
        match (&report.outcome, self.list.seen(&report.id)) {
            (Outcome::Loaded { name, widgets, sources, .. }, _) => (name.to_string(), Some((widgets.len(), sources.len()))),
            (_, Some(seen)) => (seen.name.clone(), Some((seen.widgets.len(), seen.sources.len()))),
            (_, None) => (report.id.clone(), None),
        }
    }

    /// 버전, 만든 사람, 설명. 파일에서 읽지 못했으면 마지막으로 불러왔을 때 본 것이다.
    pub fn info<'a>(&'a self, report: &'a PluginReport) -> Option<&'a PluginInfo> {
        report.info.as_ref().or_else(|| self.list.seen(&report.id).map(|seen| &seen.info)).filter(|info| !info.version.is_empty())
    }

    /// 이 위젯이나 데이터소스가 없는 까닭: "날씨 플러그인을 꺼 두어서". 어느 플러그인의 것인지 모르면 없다.
    fn why_missing(&self, key: &str) -> Option<String> {
        let mut reasons: Vec<(u8, String)> = Vec::new();
        for (id, seen) in self.list.owners(key) {
            let name = &seen.name;
            reasons.push(match self.reports.iter().find(|r| r.id == id).map(|r| &r.outcome) {
                Some(Outcome::Off) => (0, format!("{name} 플러그인을 꺼 두어서")),
                Some(Outcome::LeftOut) => (0, format!("이번에는 {name} 플러그인을 빼고 켜서")),
                Some(Outcome::Rejected { .. } | Outcome::Failed(_)) => (1, format!("{name} 플러그인을 불러오지 못해서")),
                // 불러왔으면 이 key 는 이제 그 플러그인에 없다. `remember` 가 고쳐 적기 전이거나 적지 못했을 때다.
                Some(Outcome::Loaded { .. }) => continue,
                None => (2, format!("{name} 플러그인이 폴더에 없어서")),
            });
        }
        reasons.into_iter().min().map(|(_, reason)| reason)
    }
}

pub fn why_missing(key: &str, cx: &App) -> Option<String> {
    cx.try_global::<Plugins>()?.why_missing(key)
}

/// 다음에 켤 때 불러올지를 바로 파일에 적는다.
pub fn set_on(id: &str, on: bool, cx: &mut App) -> Result<(), String> {
    let plugins = cx.global_mut::<Plugins>();
    let mut list = plugins.list.clone();
    list.set_off(id, !on);
    plugins.store(list)
}

/// 플러그인을 넣는 폴더.
pub fn folder() -> Option<PathBuf> {
    plugin_dirs().into_iter().find(|dir| dir.is_dir())
}

/// 플러그인을 찾을 폴더들.
pub fn plugin_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(exe_dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
        dirs.push(exe_dir.join("plugins"));
        dirs.push(exe_dir);
    }
    dirs
}

/// 플러그인 파일이면 앞뒤를 뗀 이름 (`libcorathing_plugin_basics.so` → `corathing_plugin_basics`).
fn plugin_id(path: &Path) -> Option<&str> {
    if path.extension()?.to_str()? != std::env::consts::DLL_EXTENSION {
        return None;
    }
    let stem = path.file_stem()?.to_str()?;
    let id = stem.strip_prefix(std::env::consts::DLL_PREFIX).unwrap_or(stem);
    id.starts_with("corathing_plugin_").then_some(id)
}

/// 플러그인 파일들. 같은 이름이 두 폴더에 있으면 앞의 것만.
fn find() -> Vec<(String, PathBuf)> {
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    for dir in plugin_dirs() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        files.sort();
        for path in files {
            let Some(id) = plugin_id(&path).map(str::to_string) else { continue };
            if found.iter().all(|(other, _)| *other != id) {
                found.push((id, path));
            }
        }
    }
    found
}

/// 기본 플러그인 말고도 켜 둔 플러그인이 있다. 불러오지 않고 파일 이름만 본다.
pub fn has_others(file: Option<&Path>) -> bool {
    let list = file.and_then(|f| PluginList::load(f).ok()).unwrap_or_default();
    find().iter().any(|(id, _)| id != ALWAYS_ON && !list.is_off(id))
}

/// `file` 은 꺼 둔 목록. 읽기만 하고, 쓰는 것은 [`Plugins::remember`] 부터 한다. `only_basics` 면 기본 플러그인만 불러온다.
pub fn load_all(file: Option<PathBuf>, only_basics: bool) -> LoadedPlugins {
    let (list, unreadable) = match file.as_deref().map(PluginList::load).transpose() {
        Ok(list) => (list.unwrap_or_default(), None),
        Err(problem) => (PluginList::default(), Some(problem)),
    };
    let host = corathing_sdk::host_abi();
    let mut registry = Registry::default();
    let mut reports = Vec::new();
    for (id, path) in find() {
        let mut info = None;
        let outcome = if list.is_off(&id) {
            Outcome::Off
        } else if only_basics && id != ALWAYS_ON {
            Outcome::LeftOut
        } else {
            load_one(&path, &host, &mut info, &mut registry)
        };
        reports.push(PluginReport { id, path, info, outcome });
    }

    LoadedPlugins { registry, plugins: Plugins { reports, list, file, unreadable } }
}

/// 플러그인이 들고 있는 글을 읽는다. 진입점이 없으면 `None`.
fn text(library: &libloading::Library, symbol: &[u8]) -> Option<Result<String, &'static str>> {
    // SAFETY: 이 이름들의 모양은 SDK 의 TextFn 과 같다 (declare_plugin! 이 만든다).
    let read = *unsafe { library.get::<TextFn>(symbol) }.ok()?;
    Some(match catch_unwind(|| read()) {
        // SAFETY: 플러그인이 돌려주는 포인터는 NUL 로 끝나는 정적 문자열이다.
        Ok(ptr) if !ptr.is_null() => Ok(unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned()),
        Ok(_) => Err("비어 있음"),
        Err(_) => Err("읽는 중 panic"),
    })
}

fn load_one(path: &Path, host: &AbiInfo, info: &mut Option<PluginInfo>, registry: &mut Registry) -> Outcome {
    // SAFETY: 플러그인은 신뢰하는 코드다(샌드박스 없음). 아래에서 ABI 를 먼저 확인한다.
    let library = match unsafe { libloading::Library::new(path) } {
        Ok(lib) => lib,
        Err(err) => {
            // libloading 은 OS 오류를 source 에 둔다 (예: os error 126 = 필요한 DLL 이 없음, 127 = 함수가 없음).
            let detail = std::error::Error::source(&err).map(|s| format!(" ({s})")).unwrap_or_default();
            return Outcome::Failed(format!("라이브러리를 열 수 없음: {err}{detail}"));
        }
    };

    let abi_line = match text(&library, ABI_SYMBOL) {
        Some(Ok(line)) => line,
        Some(Err(problem)) => return Outcome::Failed(format!("ABI 줄: {problem}")),
        None => return Outcome::Failed("corathing_abi_line 진입점이 없음".into()),
    };
    // 버전이 달라 거절하더라도 어느 플러그인의 몇 판인지는 보인다.
    *info = text(&library, INFO_SYMBOL).and_then(Result::ok).map(|text| PluginInfo::parse(&text));

    let Some(plugin_abi) = AbiInfo::parse(&abi_line) else {
        return Outcome::Failed(format!("ABI 줄을 읽을 수 없음: {abi_line}"));
    };
    let mismatches = host.mismatches(&plugin_abi);
    if !mismatches.is_empty() {
        // 버전이 다르면 다른 함수는 하나도 부르지 않는다.
        return Outcome::Rejected { mismatches, plugin_abi: abi_line };
    }

    // SAFETY: ABI 가 같으므로 Rust ABI 함수 포인터를 그대로 쓸 수 있다.
    let constructor = match unsafe { library.get::<PluginConstructor>(PLUGIN_SYMBOL) } {
        Ok(f) => *f,
        Err(_) => return Outcome::Failed("corathing_plugin 진입점이 없음".into()),
    };
    let plugin = match catch_unwind(constructor) {
        Ok(p) => p,
        Err(_) => return Outcome::Failed("플러그인을 만드는 중 panic".into()),
    };

    let mut own = Registry::default();
    if catch_unwind(AssertUnwindSafe(|| plugin.register(&mut own))).is_err() {
        // 여기까지 왔으면 라이브러리 코드가 이미 메모리에 있으니 내리지 않는다.
        std::mem::forget(plugin);
        std::mem::forget(library);
        return Outcome::Failed("등록 중 panic".into());
    }
    let name = plugin.name();
    let widgets: Vec<&'static str> = own.widgets().iter().map(|w| w.key()).collect();
    let sources: Vec<&'static str> = own.data_sources().iter().map(|s| s.key()).collect();
    let duplicate_keys = registry.merge(own);

    // 내리지 않는다: 위젯 vtable 과 문자열이 이 라이브러리 안에 있다.
    std::mem::forget(plugin);
    std::mem::forget(library);

    Outcome::Loaded { name, widgets, sources, duplicate_keys }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_plugin_file_names() {
        let ext = std::env::consts::DLL_EXTENSION;
        let prefix = std::env::consts::DLL_PREFIX;
        let id = |name: &str| plugin_id(Path::new(name)).map(str::to_string);
        assert_eq!(id(&format!("{prefix}corathing_plugin_basics.{ext}")).as_deref(), Some(ALWAYS_ON));
        assert_eq!(id(&format!("{prefix}corathing_sdk.{ext}")), None);
        assert_eq!(id("corathing_plugin_basics.txt"), None);
    }

    fn report(id: &str, outcome: Outcome) -> PluginReport {
        PluginReport { id: id.into(), path: PathBuf::from(id), info: Some(PluginInfo::parse("0.2.0\n날씨 모임\n")), outcome }
    }

    fn weather() -> Outcome {
        Outcome::Loaded { name: "날씨", widgets: vec!["weather.today"], sources: vec!["weather.forecast"], duplicate_keys: vec![] }
    }

    fn found(outcome: Outcome, file: &Path) -> Plugins {
        let loaded = PluginList::load(file);
        let (list, unreadable) = (loaded.clone().unwrap_or_default(), loaded.err());
        Plugins { reports: vec![report("corathing_plugin_weather", outcome)], list, file: Some(file.into()), unreadable }
    }

    #[test]
    fn a_plugin_turned_off_explains_its_cards() {
        let dir = std::env::temp_dir().join(format!("corathing-plugins-{}", std::process::id()));
        let file = dir.join("plugins.json");
        let mut on = found(weather(), &file);
        assert_eq!(on.remember(), None);
        assert_eq!(on.why_missing("weather.today"), None, "불러왔으면 까닭이 없다");
        assert!(!on.is_waiting(&on.reports[0]));
        let mut list = on.list.clone();
        list.set_off("corathing_plugin_weather", true);
        on.store(list).unwrap();
        assert!(on.is_waiting(&on.reports[0]), "앱을 다시 켜야 꺼진다");

        // 다시 켠 앱.
        let mut off = found(Outcome::Off, &file);
        off.reports[0].info = None;
        assert_eq!(off.remember(), None);
        assert_eq!(off.info(&off.reports[0]).map(|i| i.version.as_str()), Some("0.2.0"), "파일을 열지 않아도 버전을 안다");
        assert!(!off.is_waiting(&off.reports[0]) && !off.will_be_on(&off.reports[0]));
        assert_eq!(off.about(&off.reports[0]), ("날씨".to_string(), Some((1, 1))), "파일을 열지 않아도 이름을 안다");
        for key in ["weather.today", "weather.forecast"] {
            assert_eq!(off.why_missing(key).as_deref(), Some("날씨 플러그인을 꺼 두어서"));
        }
        assert_eq!(off.why_missing("other.card"), None);
        assert_eq!(found(Outcome::Failed("x".into()), &file).why_missing("weather.today").as_deref(), Some("날씨 플러그인을 불러오지 못해서"));
        let left_out = found(Outcome::LeftOut, &file);
        assert_eq!(left_out.why_missing("weather.today").as_deref(), Some("이번에는 날씨 플러그인을 빼고 켜서"));
        assert!(left_out.is_left_out() && !left_out.is_waiting(&left_out.reports[0]), "꺼 두었으니 다시 켜도 그대로다");
        let gone = Plugins { reports: vec![], ..found(Outcome::Off, &file) };
        assert_eq!(gone.why_missing("weather.today").as_deref(), Some("날씨 플러그인이 폴더에 없어서"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_broken_list_is_set_aside() {
        let dir = std::env::temp_dir().join(format!("corathing-plugins-broken-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("plugins.json");
        std::fs::write(&file, "{ 망가진 파일").unwrap();
        let mut plugins = found(weather(), &file);
        assert!(plugins.remember().unwrap().contains("plugins.broken.json"));
        assert_eq!(std::fs::read_to_string(dir.join("plugins.broken.json")).unwrap(), "{ 망가진 파일");
        assert!(PluginList::load(&file).unwrap().seen("corathing_plugin_weather").is_some(), "새 목록을 쓴다");
        let _ = std::fs::remove_dir_all(dir);
    }
}
