//! ABI 비교에 쓸 값을 빌드할 때 박아 넣는다.
use std::path::{Path, PathBuf};
use std::process::Command;

/// SDK, core, runtime 의 소스, 의존성 버전을 모두 섞은 지문. 이 가운데 하나라도 다르면 구조체 모양이 다를 수 있다.
/// 버전 번호는 올리는 걸 잊을 수 있어서 내용으로 비교한다.
fn fingerprint(root: &Path) -> u64 {
    let mut files = vec![root.join("Cargo.lock")];
    for name in ["corathing-sdk", "corathing-core", "corathing-runtime"] {
        let folder = root.join("crates").join(name);
        files.push(folder.join("Cargo.toml"));
        println!("cargo:rerun-if-changed={}", folder.join("src").display());
        collect(&folder.join("src"), &mut files);
    }
    files.sort();
    // FNV-1a
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |bytes: &[u8]| {
        // 줄 끝은 받은 컴퓨터마다 다를 수 있어 빼고 센다.
        for &b in bytes.iter().filter(|b| **b != b'\r') {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for file in files {
        println!("cargo:rerun-if-changed={}", file.display());
        let name = file.strip_prefix(root).unwrap_or(&file).to_string_lossy().replace('\\', "/");
        mix(name.as_bytes());
        mix(&[0]);
        mix(&std::fs::read(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display())));
        mix(&[0]);
    }
    hash
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("source folder").flatten() {
        let path = entry.path();
        if path.is_dir() { collect(&path, out) } else { out.push(path) }
    }
}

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

    // 빌드 스크립트는 이 크레이트 폴더에서 돈다. 상대 경로라야 저장소를 옮기거나 복사해도 바뀐 소스를 알아챈다.
    let root = Path::new("../..");
    println!("cargo:rustc-env=CORATHING_SDK={}+{:016x}", env!("CARGO_PKG_VERSION"), fingerprint(root));

    // 워크스페이스 Cargo.toml 에 고정한 gpui-kit 버전을 그대로 읽는다.
    let manifest = root.join("Cargo.toml");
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
