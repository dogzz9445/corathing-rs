//! ABI 비교에 쓸 값을 빌드할 때 박아 넣는다.
use std::process::Command;

fn main() {
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let version = Command::new(&rustc)
        .arg("--version")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=CORATHING_RUSTC={version}");

    // 워크스페이스 Cargo.toml 에 고정한 gpui-kit 버전을 그대로 읽는다.
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    println!("cargo:rerun-if-changed={}", manifest.display());
    let text = std::fs::read_to_string(&manifest).expect("workspace Cargo.toml");
    let gpui_kit = text
        .lines()
        .find_map(|line| {
            let line = line.trim();
            let rest = line.strip_prefix("gpui-kit")?.trim_start().strip_prefix('=')?;
            Some(rest.trim().trim_matches('"').trim_start_matches('=').to_string())
        })
        .expect("gpui-kit version in workspace Cargo.toml");
    println!("cargo:rustc-env=CORATHING_GPUI_KIT={gpui_kit}");
}
