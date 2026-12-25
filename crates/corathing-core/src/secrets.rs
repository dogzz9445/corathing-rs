//! 비밀 값: 비밀번호, 토큰이 든 헤더, 비공개 일정 주소.
//!
//! 작업 공간 파일에는 자리만 남기고(`{"$secret": "ds5.password"}`) 값은 봉해서 옆의 `secrets.json` 에 둔다.
//! 봉하고 여는 방법은 운영체제마다 달라서 본체가 [`Sealer`] 로 준다. 데이터소스는 늘 채워진 설정을 받으므로 이 일을 모른다.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use crate::field::{Field, FieldKind};

const MARK: &str = "$secret";
const FORMAT: u32 = 1;

/// 비밀 값을 봉하고 여는 방법.
pub trait Sealer {
    fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, String>;
    fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, String>;
}

#[derive(Serialize, Deserialize)]
struct File {
    format: u32,
    values: BTreeMap<String, String>,
}

/// 값 하나. 열지 못한 값도 봉한 채로 들고 있는다. 원래 PC 로 돌아가면 다시 열린다.
struct Entry {
    plain: Option<Json>,
    sealed: Option<String>,
}

pub struct Secrets {
    sealer: Box<dyn Sealer>,
    path: Option<PathBuf>,
    entries: BTreeMap<String, Entry>,
    /// 파일과 다르다.
    changed: bool,
}

fn key(owner: &str, field: &str) -> String {
    format!("{owner}.{field}")
}

fn is_empty(value: &Json) -> bool {
    match value {
        Json::Null => true,
        Json::String(s) => s.is_empty(),
        Json::Array(items) => items.is_empty(),
        _ => false,
    }
}

fn is_mark(value: &Json) -> bool {
    value.get(MARK).is_some()
}

impl Secrets {
    /// `path` 가 None 이면 파일에 쓰지 않는다.
    pub fn new(path: Option<PathBuf>, sealer: Box<dyn Sealer>) -> Self {
        Secrets { sealer, path, entries: BTreeMap::new(), changed: false }
    }

    /// 파일을 읽는다. 파일이 없으면 비어 있고, 읽지 못하면 까닭을 돌려준다 (파일은 그대로 있다).
    pub fn load(path: PathBuf, sealer: Box<dyn Sealer>) -> Result<Self, String> {
        let mut secrets = Secrets::new(Some(path.clone()), sealer);
        if !path.exists() {
            return Ok(secrets);
        }
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let file: File = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        if file.format != FORMAT {
            return Err(format!("모르는 파일 형식 버전 {}", file.format));
        }
        for (key, sealed) in file.values {
            let plain = secrets.unseal(&sealed);
            secrets.entries.insert(key, Entry { plain, sealed: Some(sealed) });
        }
        Ok(secrets)
    }

    fn unseal(&self, sealed: &str) -> Option<Json> {
        let bytes = BASE64.decode(sealed).ok()?;
        serde_json::from_slice(&self.sealer.open(&bytes).ok()?).ok()
    }

    /// 자리를 값으로 채운 설정. 열지 못한 칸은 비운다.
    /// 다른 데이터소스의 자리를 적어 둔 것은 채우지 않는다. 그러지 않으면 남의 비밀 값을 빼낼 수 있다.
    pub fn fill(&mut self, owner: &str, config: &Json) -> Json {
        let mut config = config.clone();
        for (field, value) in config.as_object_mut().into_iter().flatten() {
            if !is_mark(value) {
                continue;
            }
            let key = key(owner, field);
            let own = value[MARK] == key.as_str();
            *value = Json::Null;
            if own {
                // 비밀 값 파일 없이 작업 공간만 옮겨 왔으면 빈 자리를 기억해 둔다.
                let entry = self.entries.entry(key).or_insert(Entry { plain: None, sealed: None });
                *value = entry.plain.clone().unwrap_or(Json::Null);
            }
        }
        config
    }

    /// 비밀 값 칸을 자리로 바꾸고 값은 여기에 둔다.
    pub fn strip(&mut self, owner: &str, fields: &[Field], config: &mut Json) {
        for field in fields.iter().filter(|f| matches!(f.kind, FieldKind::Secret { .. })) {
            let key = key(owner, &field.id);
            let value = config.get(&field.id).cloned().unwrap_or(Json::Null);
            if is_mark(&value) {
                continue;
            }
            let known = self.entries.get(&key);
            if is_empty(&value) {
                // 값이 있는데 비어 왔으면 열거나 읽지 못한 것이다. 지우는 일은 [`Secrets::forget`] 로만 한다.
                if known.is_none() {
                    continue;
                }
            } else if known.and_then(|e| e.plain.as_ref()) != Some(&value) {
                self.entries.insert(key.clone(), Entry { plain: Some(value), sealed: None });
                self.changed = true;
            }
            config[&field.id] = json!({ MARK: key });
        }
    }

    /// 값이 있는데 여기서는 열지 못하는가 (다른 PC 에서 옮겨 왔을 때).
    pub fn is_locked(&self, owner: &str, field: &str) -> bool {
        self.entries.get(&key(owner, field)).is_some_and(|e| e.plain.is_none())
    }

    pub fn forget(&mut self, owner: &str, field: &str) {
        self.changed |= self.entries.remove(&key(owner, field)).is_some();
    }

    /// 지운 데이터소스의 값을 모두 버린다.
    pub fn forget_owner(&mut self, owner: &str) {
        let before = self.entries.len();
        self.entries.retain(|key, _| key.split_once('.').is_none_or(|(o, _)| o != owner));
        self.changed |= self.entries.len() != before;
    }

    /// 바뀌었으면 파일에 쓴다. 봉하지 못한 값이 있으면 나머지만 쓰고 까닭을 돌려준다. 그 값은 다음에 다시 해 본다.
    pub fn save(&mut self) -> Result<(), String> {
        let Some(path) = self.path.clone().filter(|_| self.changed) else { return Ok(()) };
        let mut problem = None;
        for entry in self.entries.values_mut().filter(|e| e.sealed.is_none()) {
            let Some(plain) = &entry.plain else { continue };
            match self.sealer.seal(plain.to_string().as_bytes()) {
                Ok(bytes) => entry.sealed = Some(BASE64.encode(bytes)),
                Err(e) => problem = Some(e),
            }
        }
        let values = self.entries.iter().filter_map(|(k, e)| Some((k.clone(), e.sealed.clone()?))).collect();
        let text = serde_json::to_string_pretty(&File { format: FORMAT, values }).map_err(|e| e.to_string())?;
        write_private(&path, &text).map_err(|e| e.to_string())?;
        match problem {
            Some(e) => Err(e),
            None => {
                self.changed = false;
                Ok(())
            }
        }
    }

    /// 파일에 쓴 값을 다시 읽어, 들고 있는 값과 모두 같은지 본다. 원본을 지우기 전에 확인할 때 쓴다.
    pub fn verify(&self) -> Result<(), String> {
        let Some(path) = &self.path else { return Ok(()) };
        if self.entries.values().all(|e| e.plain.is_none()) {
            return Ok(());
        }
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let file: File = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        for (key, entry) in &self.entries {
            if entry.plain.is_some() && file.values.get(key).and_then(|s| self.unseal(s)) != entry.plain {
                return Err(format!("'{key}' 를 다시 읽지 못했어요"));
            }
        }
        Ok(())
    }
}

/// 나만 읽을 수 있는 파일로 쓴다 (유닉스). 임시 파일에 쓰고 바꿔 넣는다. 윈도우는 사용자 폴더의 권한을 그대로 따른다.
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&tmp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    crate::workspace::put_in_place(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 글자를 뒤집고 이름을 붙이는 가짜 봉하기. 이름이 다르면(다른 PC) 열리지 않는다.
    struct Pc(&'static str);

    impl Sealer for Pc {
        fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
            if self.0 == "broken" {
                return Err("봉하지 못함".into());
            }
            Ok(self.0.bytes().chain(plain.iter().rev().copied()).collect())
        }
        fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
            let rest = sealed.strip_prefix(self.0.as_bytes()).ok_or("다른 PC")?;
            Ok(rest.iter().rev().copied().collect())
        }
    }

    fn fields() -> Vec<Field> {
        vec![Field::text("host", "주소"), Field::secret("password", "비밀번호"), Field::secret_addresses("sources", "주소들")]
    }

    fn file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("corathing-secrets-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("secrets.json")
    }

    #[test]
    fn values_leave_the_config_and_come_back() {
        let path = file("round");
        let config = json!({ "host": "h", "password": "pw-1", "sources": ["https://a.test/private.ics"] });
        let mut secrets = Secrets::load(path.clone(), Box::new(Pc("a"))).unwrap();
        let mut stripped = config.clone();
        secrets.strip("ds5", &fields(), &mut stripped);
        assert_eq!(stripped, json!({ "host": "h", "password": { MARK: "ds5.password" }, "sources": { MARK: "ds5.sources" } }));
        secrets.save().unwrap();
        secrets.verify().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("pw-1") && !text.contains("private.ics"));
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions()) & 0o777, 0o600);

        let mut again = Secrets::load(path.clone(), Box::new(Pc("a"))).unwrap();
        assert_eq!(again.fill("ds5", &stripped), config);
        // 바뀐 것이 없으면 다시 쓰지 않는다.
        let mut same = config.clone();
        again.strip("ds5", &fields(), &mut same);
        assert_eq!(same, stripped);
        assert!(!again.changed);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn another_pc_keeps_the_sealed_value_until_it_is_typed_again() {
        let path = file("moved");
        let mut stripped = json!({ "password": "pw" });
        let mut old = Secrets::load(path.clone(), Box::new(Pc("old"))).unwrap();
        old.strip("ds1", &fields(), &mut stripped);
        old.save().unwrap();

        let mut new = Secrets::load(path.clone(), Box::new(Pc("new"))).unwrap();
        let mut config = new.fill("ds1", &stripped);
        assert_eq!(config, json!({ "password": null }));
        assert!(new.is_locked("ds1", "password"));
        new.strip("ds1", &fields(), &mut config);
        assert_eq!(config, stripped, "자리는 그대로");
        new.save().unwrap();
        assert_eq!(Secrets::load(path.clone(), Box::new(Pc("old"))).unwrap().fill("ds1", &stripped), json!({ "password": "pw" }), "원래 PC 에서는 열린다");

        config["password"] = json!("again");
        new.strip("ds1", &fields(), &mut config);
        new.save().unwrap();
        assert!(!new.is_locked("ds1", "password"));
        assert_eq!(Secrets::load(path.clone(), Box::new(Pc("new"))).unwrap().fill("ds1", &stripped), json!({ "password": "again" }));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_missing_file_leaves_the_places_locked() {
        let mut secrets = Secrets::new(None, Box::new(Pc("a")));
        let stripped = json!({ "password": { MARK: "ds1.password" } });
        let mut config = secrets.fill("ds1", &stripped);
        assert!(secrets.is_locked("ds1", "password"));
        secrets.strip("ds1", &fields(), &mut config);
        assert_eq!(config, stripped);
    }

    #[test]
    fn clearing_or_removing_drops_the_value() {
        let mut secrets = Secrets::new(None, Box::new(Pc("a")));
        let mut config = json!({ "password": "pw", "sources": ["x"] });
        secrets.strip("ds1", &fields(), &mut config);
        secrets.strip("ds10", &fields(), &mut json!({ "password": "other" }));
        let mut empty = json!({ "password": "", "sources": ["x"] });
        secrets.strip("ds1", &fields(), &mut empty);
        assert_eq!(empty, config, "지운다고 하지 않았으면 값을 지킨다");
        secrets.forget("ds1", "password");
        let mut cleared = json!({ "password": "", "sources": ["x"] });
        secrets.strip("ds1", &fields(), &mut cleared);
        assert_eq!(cleared["password"], "");
        assert_eq!(secrets.entries.keys().collect::<Vec<_>>(), ["ds1.sources", "ds10.password"]);
        secrets.forget_owner("ds1");
        assert_eq!(secrets.entries.keys().collect::<Vec<_>>(), ["ds10.password"]);
    }

    #[test]
    fn a_source_cannot_ask_for_the_value_of_another() {
        let mut secrets = Secrets::new(None, Box::new(Pc("a")));
        secrets.strip("ds1", &fields(), &mut json!({ "password": "pw" }));
        let filled = secrets.fill("ds2", &json!({ "headers": { MARK: "ds1.password" }, "password": { MARK: "ds1.password" } }));
        assert_eq!(filled, json!({ "headers": null, "password": null }));
        assert_eq!(secrets.entries.len(), 1);
    }

    #[test]
    fn a_value_that_cannot_be_sealed_never_reaches_a_file() {
        let path = file("broken");
        let mut secrets = Secrets::load(path.clone(), Box::new(Pc("broken"))).unwrap();
        let mut config = json!({ "password": "pw-2" });
        secrets.strip("ds1", &fields(), &mut config);
        assert!(!config.to_string().contains("pw-2"));
        assert!(secrets.save().is_err() && secrets.changed);
        assert!(secrets.verify().is_err());
        assert!(!std::fs::read_to_string(&path).unwrap().contains("pw-2"));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
