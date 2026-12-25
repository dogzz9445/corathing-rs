//! 꺼 둔 플러그인의 목록 (`workspace.json` 옆의 `plugins.json`).
//!
//! 플러그인은 파일 이름으로 가린다. 스스로 말하는 이름은 불러와야 알 수 있어서, 불러오다 꺼지는 플러그인을 끌 수 없다.
//! 꺼 둔 플러그인은 파일을 열지 않으므로, 이름과 무엇을 갖고 있었는지는 마지막으로 불러왔을 때 적어 둔 것(`seen`)으로 안다.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::workspace::write_whole;

const FORMAT: u32 = 1;

/// 끌 수 없는 플러그인. 끄면 위젯이 하나도 남지 않는다.
pub const ALWAYS_ON: &str = "corathing_plugin_basics";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginList {
    format: u32,
    #[serde(default)]
    off: BTreeSet<String>,
    #[serde(default)]
    seen: BTreeMap<String, Seen>,
}

/// 마지막으로 불러왔을 때 본 것.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    pub name: String,
    #[serde(default)]
    pub widgets: Vec<String>,
    #[serde(default)]
    pub sources: Vec<String>,
}

impl Default for PluginList {
    fn default() -> Self {
        Self { format: FORMAT, off: BTreeSet::new(), seen: BTreeMap::new() }
    }
}

impl PluginList {
    /// 파일이 없으면 빈 목록이다.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.to_string()),
        };
        let list: Self = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        if list.format > FORMAT {
            return Err(format!("더 새 판에서 만든 파일이에요 (형식 {})", list.format));
        }
        Ok(list)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        write_whole(path, &text).map_err(|e| e.to_string())
    }

    pub fn is_off(&self, plugin: &str) -> bool {
        plugin != ALWAYS_ON && self.off.contains(plugin)
    }

    pub fn set_off(&mut self, plugin: &str, off: bool) {
        if off && plugin != ALWAYS_ON {
            self.off.insert(plugin.into());
        } else {
            self.off.remove(plugin);
        }
    }

    pub fn saw(&mut self, plugin: &str, seen: Seen) {
        self.seen.insert(plugin.into(), seen);
    }

    pub fn seen(&self, plugin: &str) -> Option<&Seen> {
        self.seen.get(plugin)
    }

    /// 위젯이나 데이터소스의 key 를 갖고 있던 플러그인들. 둘이 같은 key 를 가질 수도 있다.
    pub fn owners<'a>(&'a self, key: &'a str) -> impl Iterator<Item = (&'a str, &'a Seen)> {
        self.seen.iter().filter(move |(_, s)| s.widgets.iter().chain(&s.sources).any(|k| k == key)).map(|(plugin, s)| (plugin.as_str(), s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEATHER: &str = "corathing_plugin_weather";

    #[test]
    fn off_and_seen_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("corathing-plugin-list-{}", std::process::id()));
        let path = dir.join("plugins.json");
        assert_eq!(PluginList::load(&path), Ok(PluginList::default()), "파일이 없으면 모두 켠다");

        let mut list = PluginList::default();
        list.saw(WEATHER, Seen { name: "날씨".into(), widgets: vec!["weather.today".into()], sources: vec!["weather.forecast".into()] });
        list.set_off(WEATHER, true);
        list.save(&path).unwrap();
        let again = PluginList::load(&path).unwrap();
        assert_eq!(again, list);
        assert!(again.is_off(WEATHER));
        for key in ["weather.today", "weather.forecast"] {
            assert_eq!(again.owners(key).map(|(plugin, seen)| (plugin, seen.name.as_str())).collect::<Vec<_>>(), [(WEATHER, "날씨")]);
        }
        assert_eq!(again.owners("weather").count(), 0);

        list.set_off(WEATHER, false);
        assert!(!list.is_off(WEATHER));
        assert!(list.seen(WEATHER).is_some());

        std::fs::write(&path, "{ 망가진 파일").unwrap();
        assert!(PluginList::load(&path).is_err());
        std::fs::write(&path, r#"{ "format": 2, "off": [] }"#).unwrap();
        assert!(PluginList::load(&path).unwrap_err().contains("더 새 판"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_basic_plugin_stays_on() {
        let mut list = PluginList::default();
        list.set_off(ALWAYS_ON, true);
        assert_eq!(list, PluginList::default());
        let by_hand: PluginList = serde_json::from_str(&format!(r#"{{ "format": 1, "off": ["{ALWAYS_ON}", "{WEATHER}"] }}"#)).unwrap();
        assert!(!by_hand.is_off(ALWAYS_ON), "파일에 직접 적어도 켠다");
        assert!(by_hand.is_off(WEATHER));
    }
}
