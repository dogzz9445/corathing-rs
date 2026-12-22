//! 플러그인 불러오기. 규약은 corathing-sdk 의 문서를 본다.
//!
//! - 실행 파일 폴더와 그 아래 `plugins/` 에서 `corathing_plugin_*` 라이브러리를 찾는다.
//! - ABI 줄이 본체와 하나라도 다르면 불러오지 않는다.
//! - 플러그인 함수는 모두 `catch_unwind` 안에서 부른다.
//! - 불러온 라이브러리는 내리지 않는다 (프로그램이 끝날 때까지 둔다).

use std::ffi::CStr;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use corathing_sdk::corathing_core::abi::AbiInfo;
use corathing_sdk::{ABI_SYMBOL, AbiLineFn, PLUGIN_SYMBOL, PluginConstructor, Registry};

pub struct LoadedPlugins {
    pub registry: Registry,
    pub reports: Vec<PluginReport>,
}

pub struct PluginReport {
    pub path: PathBuf,
    pub outcome: Outcome,
}

pub enum Outcome {
    Loaded {
        name: &'static str,
        widgets: Vec<&'static str>,
        duplicate_keys: Vec<&'static str>,
    },
    /// 버전이 달라서 불러오지 않음.
    Rejected { mismatches: Vec<&'static str>, plugin_abi: String },
    Failed(String),
}

impl PluginReport {
    pub fn summary(&self) -> String {
        let file = self.path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        match &self.outcome {
            Outcome::Loaded { name, widgets, duplicate_keys } => {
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
        }
    }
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

fn is_plugin_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let stem = name.strip_prefix(std::env::consts::DLL_PREFIX).unwrap_or(name);
    stem.starts_with("corathing_plugin_")
        && path.extension().and_then(|e| e.to_str()) == Some(std::env::consts::DLL_EXTENSION)
}

pub fn load_all() -> LoadedPlugins {
    let host = corathing_sdk::host_abi();
    let mut registry = Registry::default();
    let mut reports = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for dir in plugin_dirs() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| is_plugin_file(p)).collect();
        files.sort();
        for path in files {
            let Some(file_name) = path.file_name().map(|f| f.to_os_string()) else { continue };
            if !seen.insert(file_name) {
                continue;
            }
            let outcome = load_one(&path, &host, &mut registry);
            reports.push(PluginReport { path, outcome });
        }
    }

    LoadedPlugins { registry, reports }
}

fn load_one(path: &Path, host: &AbiInfo, registry: &mut Registry) -> Outcome {
    // SAFETY: 플러그인은 신뢰하는 코드다(샌드박스 없음). 아래에서 ABI 를 먼저 확인한다.
    let library = match unsafe { libloading::Library::new(path) } {
        Ok(lib) => lib,
        Err(err) => {
            // libloading 은 OS 오류를 source 에 둔다 (예: os error 126 = 필요한 DLL 이 없음, 127 = 함수가 없음).
            let detail = std::error::Error::source(&err).map(|s| format!(" ({s})")).unwrap_or_default();
            return Outcome::Failed(format!("라이브러리를 열 수 없음: {err}{detail}"));
        }
    };

    let abi_line = {
        // SAFETY: 진입점 모양은 SDK 의 AbiLineFn 과 같다 (declare_plugin! 이 만든다).
        let abi_fn = match unsafe { library.get::<AbiLineFn>(ABI_SYMBOL) } {
            Ok(f) => *f,
            Err(_) => return Outcome::Failed("corathing_abi_line 진입점이 없음".into()),
        };
        match catch_unwind(|| abi_fn()) {
            // SAFETY: 플러그인이 돌려주는 포인터는 NUL 로 끝나는 정적 문자열이다.
            Ok(ptr) if !ptr.is_null() => unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned(),
            Ok(_) => return Outcome::Failed("ABI 줄이 비어 있음".into()),
            Err(_) => return Outcome::Failed("ABI 확인 중 panic".into()),
        }
    };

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
    let duplicate_keys = registry.merge(own);

    // 내리지 않는다: 위젯 vtable 과 문자열이 이 라이브러리 안에 있다.
    std::mem::forget(plugin);
    std::mem::forget(library);

    Outcome::Loaded { name, widgets, duplicate_keys }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_plugin_file_names() {
        let ext = std::env::consts::DLL_EXTENSION;
        let prefix = std::env::consts::DLL_PREFIX;
        assert!(is_plugin_file(Path::new(&format!("{prefix}corathing_plugin_basics.{ext}"))));
        assert!(!is_plugin_file(Path::new(&format!("{prefix}corathing_sdk.{ext}"))));
        assert!(!is_plugin_file(Path::new("corathing_plugin_basics.txt")));
    }
}
