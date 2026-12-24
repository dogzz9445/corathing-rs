//! 본체와 플러그인이 같은 빌드인지 확인하는 정보.
//!
//! Rust 는 안정된 ABI 가 없어서, 컴파일러나 GPUI 버전이 다른 플러그인을 불러오면
//! 조용히 메모리가 깨질 수 있다. 그래서 불러오기 전에 이 문자열을 비교하고,
//! 하나라도 다르면 불러오지 않는다.

/// 플러그인 규약 버전. trait 모양이 바뀌면 올린다.
pub const PLUGIN_API_VERSION: u32 = 5;

/// 비교에 쓰는 값들. 문자열 하나로 합쳐서 비교한다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbiInfo {
    pub plugin_api: u32,
    pub rustc: String,
    pub sdk: String,
    pub gpui_kit: String,
}

impl AbiInfo {
    /// `plugin_api|rustc|sdk|gpui_kit` 형태로 만든다.
    pub fn to_line(&self) -> String {
        format!("{}|{}|{}|{}", self.plugin_api, self.rustc, self.sdk, self.gpui_kit)
    }

    pub fn parse(line: &str) -> Option<Self> {
        let mut parts = line.split('|');
        let plugin_api = parts.next()?.parse().ok()?;
        let rustc = parts.next()?.to_string();
        let sdk = parts.next()?.to_string();
        let gpui_kit = parts.next()?.to_string();
        if parts.next().is_some() {
            return None;
        }
        Some(Self { plugin_api, rustc, sdk, gpui_kit })
    }

    /// 본체(`self`)와 다른 항목 이름들. 비어 있으면 불러와도 된다.
    pub fn mismatches(&self, plugin: &AbiInfo) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.plugin_api != plugin.plugin_api {
            out.push("plugin_api");
        }
        if self.rustc != plugin.rustc {
            out.push("rustc");
        }
        if self.sdk != plugin.sdk {
            out.push("sdk");
        }
        if self.gpui_kit != plugin.gpui_kit {
            out.push("gpui_kit");
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> AbiInfo {
        AbiInfo {
            plugin_api: 1,
            rustc: "rustc 1.100.1".into(),
            sdk: "0.0.1".into(),
            gpui_kit: "1.1.0".into(),
        }
    }

    #[test]
    fn line_round_trip() {
        let info = sample();
        assert_eq!(AbiInfo::parse(&info.to_line()), Some(info));
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(AbiInfo::parse("1|a|b"), None);
        assert_eq!(AbiInfo::parse("x|a|b|c"), None);
        assert_eq!(AbiInfo::parse("1|a|b|c|d"), None);
    }

    #[test]
    fn reports_each_mismatch() {
        let host = sample();
        let mut plugin = sample();
        assert!(host.mismatches(&plugin).is_empty());
        plugin.rustc = "rustc 1.99.0".into();
        plugin.gpui_kit = "1.0.0".into();
        assert_eq!(host.mismatches(&plugin), vec!["rustc", "gpui_kit"]);
    }
}
