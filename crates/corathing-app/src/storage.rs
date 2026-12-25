//! 작업 공간 파일을 열고, 예전 형식이면 옮긴다. 비밀 값을 운영체제로 봉한다.

use std::path::{Path, PathBuf};

use corathing_sdk::Registry;
use corathing_sdk::corathing_core::secrets::{Sealer, Secrets};
use corathing_sdk::corathing_core::workspace::{WORKSPACE_FORMAT, Workspace, write_whole};
use serde_json::Value as Json;

/// 작업 공간 파일 위치. `CORATHING_HOME` 이 있으면 그 폴더를 쓴다 (시험·캡처용).
pub fn workspace_path() -> Option<PathBuf> {
    let dir = match std::env::var_os("CORATHING_HOME") {
        Some(dir) => PathBuf::from(dir),
        None => dirs::config_dir()?.join("corathing-rs"),
    };
    Some(dir.join("workspace.json"))
}

pub struct Opened {
    pub workspace: Workspace,
    pub secrets: Secrets,
    /// 저장할 파일. 원본을 덮어쓰면 안 될 때는 None.
    pub store: Option<PathBuf>,
    pub notice: Option<String>,
}

impl Opened {
    /// 원본을 건드리지 않도록 저장을 끄고 연다.
    fn read_only(workspace: Workspace, notice: String) -> Self {
        Opened { workspace, secrets: Secrets::new(None, sealer()), store: None, notice: Some(notice) }
    }
}

/// 파일이 없으면 예제로 시작한다. 읽거나 옮기다 실패하면 원본을 그대로 두고 저장을 끈다.
pub fn open(path: Option<PathBuf>, registry: &Registry) -> Opened {
    let Some(path) = path else {
        return Opened::read_only(Workspace::sample(), "설정 폴더를 찾지 못해 저장하지 않는다".into());
    };
    let text = match path.exists().then(|| std::fs::read_to_string(&path)).transpose() {
        Ok(text) => text,
        Err(err) => return Opened::read_only(Workspace::sample(), unreadable(&path, &err.to_string())),
    };
    let workspace = match text.as_deref().map(Workspace::from_json).transpose() {
        Ok(workspace) => workspace.unwrap_or_else(Workspace::sample),
        Err(err) => return Opened::read_only(Workspace::sample(), unreadable(&path, &err.to_string())),
    };
    let secrets_path = path.with_file_name("secrets.json");
    let (secrets, mut notice) = match Secrets::load(secrets_path.clone(), sealer()) {
        Ok(secrets) => (secrets, None),
        // 읽지 못한 파일은 이름을 바꿔 남기고 새로 시작한다.
        Err(err) => match std::fs::rename(&secrets_path, free_name(&path.with_file_name("secrets.broken.json"))) {
            Ok(()) => (Secrets::new(Some(secrets_path), sealer()), Some(format!("비밀번호를 모아 둔 파일을 읽지 못했어요: {err}"))),
            Err(_) => return Opened::read_only(workspace, format!("비밀번호를 모아 둔 파일을 읽지 못해 저장하지 않는다: {err}")),
        },
    };
    let mut opened = Opened { workspace, secrets, store: Some(path.clone()), notice: None };
    let from = opened.workspace.format;
    if from != WORKSPACE_FORMAT {
        let before = opened.workspace.clone();
        match migrate(&mut opened.workspace, &mut opened.secrets, text.as_deref().unwrap_or("{}"), &path, registry) {
            Ok(backup) => notice = Some(format!("파일을 새 형식으로 옮겼어요. 예전 파일은 {backup} 에 남겼어요{}.", if from == 1 { " (비밀번호는 빼고)" } else { "" })),
            Err(err) => return Opened::read_only(before, format!("파일을 새 형식으로 옮기지 못해 저장하지 않는다 (원본은 그대로 둠): {err}")),
        }
    }
    opened.notice = notice;
    opened
}

fn unreadable(path: &Path, err: &str) -> String {
    format!("{} 를 읽지 못해 예제로 시작함 (원본은 그대로 둠): {err}", path.display())
}

/// 예전 형식의 파일을 백업으로 남기고 새 형식으로 저장한다. 버튼과 보드 번호는 읽을 때 이미 새 모양이 됐다.
/// 순서가 중요하다: 백업을 다 쓴 다음에만 원본을 바꾼다. 중간에 실패하면 원본이 그대로 있다.
/// 남긴 백업의 파일 이름을 돌려준다.
fn migrate(workspace: &mut Workspace, secrets: &mut Secrets, text: &str, path: &Path, registry: &Registry) -> Result<String, String> {
    let from = workspace.format;
    // 형식 1 에는 비밀 값이 그대로 적혀 있어서 백업에서 비운다. 그 뒤로는 자리만 있어서 똑같이 복사한다.
    let kept = if from == 1 { move_secrets_out(workspace, secrets, text, registry)? } else { text.to_string() };
    let backup = free_name(&path.with_file_name(format!("workspace.v{from}.json")));
    write_whole(&backup, &kept).map_err(|e| e.to_string())?;
    workspace.format = WORKSPACE_FORMAT;
    if let Err(err) = workspace.save(path) {
        // 원본이 그대로 있으니, 켤 때마다 같은 백업이 쌓이지 않게 치운다.
        let _ = std::fs::remove_file(&backup);
        return Err(err.to_string());
    }
    Ok(backup.file_name().unwrap_or_default().to_string_lossy().into_owned())
}

/// 형식 1 의 비밀 값을 봉해 쓰고 다시 읽어 확인한다. 비밀 값을 비운 원본의 글을 돌려준다.
fn move_secrets_out(workspace: &mut Workspace, secrets: &mut Secrets, text: &str, registry: &Registry) -> Result<String, String> {
    let mut original: Json = serde_json::from_str(text).map_err(|e| e.to_string())?;
    for def in &mut workspace.data_sources {
        let Some(factory) = registry.find_source(&def.kind) else { continue };
        let before = def.config.clone();
        secrets.strip(&def.id, &factory.config_fields(), &mut def.config);
        blank_changed(&mut original, &def.id, &before, &def.config);
    }
    secrets.save()?;
    secrets.verify()?;
    serde_json::to_string_pretty(&original).map_err(|e| e.to_string())
}

/// 백업에서는 비밀 값으로 빠진 칸을 비운다.
fn blank_changed(original: &mut Json, id: &str, before: &Json, after: &Json) {
    let sources = original["data_sources"].as_array_mut().into_iter().flatten();
    for source in sources.filter(|s| s["id"] == id) {
        for (field, value) in source["config"].as_object_mut().into_iter().flatten() {
            if before.get(field) != after.get(field) {
                *value = Json::from("");
            }
        }
    }
}

/// 아직 없는 파일 이름: `a.json`, `a-2.json` …
pub fn free_name(path: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    std::iter::once(path.to_path_buf())
        .chain((2..).map(|n| path.with_file_name(format!("{stem}-{n}.json"))))
        .find(|p| !p.exists())
        .expect("빈 이름이 있다")
}

/// 이 컴퓨터에서 비밀 값을 봉하는 방법.
pub fn sealer() -> Box<dyn Sealer> {
    Box::new(System)
}

struct System;

/// 윈도우 계정으로 암호화한다 (DPAPI). 같은 PC 의 같은 계정에서만 열린다.
#[cfg(windows)]
impl Sealer for System {
    fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        use windows_sys::Win32::Security::Cryptography::{CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData};
        crypt(plain, |input, output| unsafe {
            CryptProtectData(input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, output)
        })
    }

    fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        use windows_sys::Win32::Security::Cryptography::{CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData};
        crypt(sealed, |input, output| unsafe {
            CryptUnprotectData(input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, output)
        })
    }
}

/// 윈도우가 돌려준 메모리를 복사하고 놓아준다.
#[cfg(windows)]
fn crypt(
    data: &[u8],
    call: impl FnOnce(
        *const windows_sys::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB,
        *mut windows_sys::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB,
    ) -> windows_sys::core::BOOL,
) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB;
    let length = u32::try_from(data.len()).map_err(|_| "값이 너무 길어요".to_string())?;
    let input = CRYPT_INTEGER_BLOB { cbData: length, pbData: data.as_ptr().cast_mut() };
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    if call(&input, &mut output) == 0 {
        return Err(format!("윈도우 암호화: {}", std::io::Error::last_os_error()));
    }
    // 성공하면 output 은 LocalAlloc 으로 받은 cbData 바이트다.
    unsafe {
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(bytes)
    }
}

/// 윈도우가 아니면 암호화하지 않는다. 파일을 나만 읽을 수 있게 둘 뿐이다 (개발용).
#[cfg(not(windows))]
impl Sealer for System {
    fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        Ok(plain.to_vec())
    }

    fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        Ok(sealed.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use corathing_sdk::Field;
    use corathing_sdk::corathing_runtime::Source;
    use corathing_sdk::live::DataSourceFactory;
    use serde_json::json;

    use super::*;

    struct Vault;

    impl DataSourceFactory for Vault {
        fn key(&self) -> &'static str {
            "test.vault"
        }
        fn display_name(&self) -> &'static str {
            "금고"
        }
        fn config_fields(&self) -> Vec<Field> {
            vec![Field::text("host", "주소"), Field::secret("password", "비밀번호")]
        }
        fn source(&self, _: &Json) -> Box<dyn Source> {
            unreachable!("띄우지 않는다")
        }
    }

    fn registry() -> Registry {
        let mut registry = Registry::default();
        registry.data_source(Vault);
        registry
    }

    fn home(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("corathing-storage-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn old_file() -> String {
        json!({
            "format": 1,
            "projects": [{ "name": "a", "workflows": [{ "name": "b", "widgets": [] }] }],
            "data_sources": [
                { "id": "ds1", "kind": "test.vault", "name": "금고", "config": { "host": "h", "password": "pw-secret" } },
                { "id": "ds2", "kind": "no.plugin", "name": "모름", "config": { "password": "kept" } },
            ],
            "from_the_future": "그대로",
        })
        .to_string()
    }

    #[test]
    fn sealing_round_trips_on_this_system() {
        let sealer = sealer();
        let sealed = sealer.seal("비밀 번호".as_bytes()).unwrap();
        assert_eq!(sealer.open(&sealed).unwrap(), "비밀 번호".as_bytes());
        if cfg!(windows) {
            assert!(!String::from_utf8_lossy(&sealed).contains("비밀"));
            assert!(sealer.open(b"not sealed here").is_err());
        }
    }

    #[test]
    fn an_old_file_moves_its_secrets_out_and_leaves_a_backup() {
        let dir = home("old");
        let path = dir.join("workspace.json");
        std::fs::write(&path, old_file()).unwrap();
        let mut opened = open(Some(path.clone()), &registry());
        assert_eq!(opened.store.as_ref(), Some(&path));
        assert_eq!(opened.workspace.format, WORKSPACE_FORMAT);
        assert_eq!(opened.secrets.fill("ds1", &opened.workspace.data_sources[0].config), json!({ "host": "h", "password": "pw-secret" }));
        assert_eq!(opened.workspace.data_sources[1].config, json!({ "password": "kept" }), "종류를 모르면 그대로 둔다");
        for entry in std::fs::read_dir(&dir).unwrap() {
            let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            assert!(!text.contains("pw-secret"), "{text}");
        }
        let backup: Json = serde_json::from_str(&std::fs::read_to_string(dir.join("workspace.v1.json")).unwrap()).unwrap();
        assert_eq!(backup["format"], 1);
        assert_eq!(backup["data_sources"][0]["config"], json!({ "host": "h", "password": "" }));
        assert_eq!(backup["from_the_future"], "그대로");

        // 다시 열면 옮길 것이 없고 값도 그대로다.
        let mut again = open(Some(path), &registry());
        assert_eq!(again.notice, None);
        assert_eq!(again.secrets.fill("ds1", &again.workspace.data_sources[0].config)["password"], "pw-secret");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failed_move_leaves_the_old_file_alone() {
        let dir = home("fail");
        let path = dir.join("workspace.json");
        std::fs::write(&path, old_file()).unwrap();
        // 비밀 값을 쓸 임시 파일 자리에 폴더가 있어서 쓸 수 없다.
        std::fs::create_dir_all(dir.join("secrets.json.tmp/x")).unwrap();
        let opened = open(Some(path.clone()), &registry());
        assert_eq!(opened.store, None);
        assert!(opened.notice.unwrap().contains("원본은 그대로"));
        assert_eq!(opened.workspace.data_sources[0].config["password"], "pw-secret", "이번에는 옛 설정으로 쓴다");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), old_file());
        assert!(!dir.join("workspace.v1.json").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn format_2_file() -> String {
        // 백업은 글자까지 같아야 해서, 앱이 쓰지 않는 줄바꿈과 모르는 칸을 넣는다.
        json!({
            "format": 2,
            "projects": [{ "name": "a", "workflows": [{ "name": "b", "widgets": [] }] }],
            "quick_bar": [{ "label": "문서", "kind": "folder", "target": "/docs" }],
            "data_sources": [{ "id": "ds1", "kind": "test.vault", "name": "금고", "config": { "host": "h", "password": { "$secret": "ds1.password" } } }],
            "from_the_future": "그대로",
        })
        .to_string()
            + "\n\n"
    }

    #[test]
    fn a_format_2_file_is_copied_as_it_was_and_then_changed() {
        let dir = home("v2");
        let path = dir.join("workspace.json");
        std::fs::write(&path, format_2_file()).unwrap();
        std::fs::write(dir.join("workspace.v2.json"), "먼저 있던 파일").unwrap();
        let opened = open(Some(path.clone()), &registry());
        assert_eq!((opened.store.as_ref(), opened.workspace.format), (Some(&path), WORKSPACE_FORMAT));
        assert!(opened.notice.unwrap().contains("workspace.v2-2.json"));
        assert_eq!(std::fs::read_to_string(dir.join("workspace.v2-2.json")).unwrap(), format_2_file());
        assert_eq!(std::fs::read_to_string(dir.join("workspace.v2.json")).unwrap(), "먼저 있던 파일");
        let saved: Json = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!((&saved["format"], &saved["quick_bar"]), (&json!(3), &Json::Null));
        assert_eq!(saved["quick_buttons"][0]["command"], json!({ "source": "host", "action": "open", "args": { "target": "/docs" } }));
        assert_eq!(saved["data_sources"][0]["config"]["password"], json!({ "$secret": "ds1.password" }));
        assert_eq!((&saved["hotkeys"][0]["keys"], &saved["projects"][0]["workflows"][0]["id"]), (&json!("Ctrl+Alt+C"), &json!("b1")));

        let again = open(Some(path), &registry());
        assert_eq!((again.notice, again.workspace), (None, opened.workspace));
        assert!(!dir.join("workspace.v2-3.json").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn when_a_format_2_file_cannot_be_changed_it_stays_and_nothing_is_saved() {
        // 임시 파일 자리에 폴더가 있으면 그 파일을 쓸 수 없다. 백업을 쓰다가, 그리고 새 파일을 쓰다가 실패하는 경우.
        for (name, blocked) in [("v2-backup", "workspace.v2.json.tmp"), ("v2-save", "workspace.json.tmp")] {
            let dir = home(name);
            let path = dir.join("workspace.json");
            std::fs::write(&path, format_2_file()).unwrap();
            std::fs::create_dir_all(dir.join(blocked).join("x")).unwrap();
            let opened = open(Some(path.clone()), &registry());
            assert_eq!(opened.store, None, "{name}");
            assert!(opened.notice.unwrap().contains("원본은 그대로"));
            assert_eq!(opened.workspace.quick_buttons.len(), 1, "이번에는 저장하지 않고 쓴다");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), format_2_file());
            assert!(!dir.join("workspace.v2.json").exists());
            // 까닭이 없어지면 다음에 켤 때 옮겨진다.
            std::fs::remove_dir_all(dir.join(blocked)).unwrap();
            assert!(open(Some(path.clone()), &registry()).store.is_some());
            assert_eq!(std::fs::read_to_string(dir.join("workspace.v2.json")).unwrap(), format_2_file());
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn a_broken_secrets_file_is_kept_aside() {
        let dir = home("broken");
        std::fs::write(dir.join("secrets.json"), "{ broken").unwrap();
        let opened = open(Some(dir.join("workspace.json")), &registry());
        assert!(opened.store.is_some() && opened.notice.is_some());
        assert_eq!(std::fs::read_to_string(dir.join("secrets.broken.json")).unwrap(), "{ broken");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
