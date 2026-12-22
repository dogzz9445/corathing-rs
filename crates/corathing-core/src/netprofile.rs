//! 네트워크 프로필: 어댑터에 적용할 IPv4 설정 묶음 (C# 판 `NetworkProfiles`, IPMate 의 "프로파일").
//!
//! 검사, netsh 명령 만들기, 지금 설정과 비교, 항목 필드 변환은 윈도우와 상관없어서 여기서 테스트한다.
//! 어댑터 설정 읽기는 PowerShell 의 `Get-NetIPConfiguration` 출력(JSON)을 읽는다. 윈도우 언어와 상관없이 같은 모양이다.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

pub const NAME: &str = "name";
pub const ADAPTER: &str = "adapter";
pub const DHCP: &str = "dhcp";
pub const ADDRESS: &str = "address";
pub const MASK: &str = "mask";
pub const GATEWAY: &str = "gateway";
pub const DNS_DHCP: &str = "dnsDhcp";
pub const DNS1: &str = "dns1";
pub const DNS2: &str = "dns2";

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// 비우면 데이터소스의 기본 어댑터.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub adapter: String,
    #[serde(default)]
    pub dhcp: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub address: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mask: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub gateway: String,
    /// DNS 도 DHCP 로. 고정 IP 에서는 쓸 수 없다.
    #[serde(default)]
    pub dns_dhcp: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dns1: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dns2: String,
}

/// 어댑터의 지금 IPv4 설정.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Adapter {
    pub name: String,
    pub description: String,
    pub up: bool,
    pub dhcp: bool,
    /// (주소, 마스크)
    pub addresses: Vec<(String, String)>,
    pub gateways: Vec<String>,
    pub dns: Vec<String>,
}

pub fn is_ipv4(text: &str) -> bool {
    let parts: Vec<&str> = text.trim().split('.').collect();
    parts.len() == 4
        && parts.iter().all(|p| !p.is_empty() && p.len() <= 3 && p.chars().all(|c| c.is_ascii_digit()) && p.parse::<u16>().is_ok_and(|n| n <= 255))
}

/// 255.255.255.0 → 24. 앞에서부터 1 이 이어지지 않으면 None.
pub fn prefix_length(mask: &str) -> Option<u32> {
    if !is_ipv4(mask) {
        return None;
    }
    let bits = mask.trim().split('.').fold(0u32, |acc, p| (acc << 8) | p.parse::<u32>().unwrap_or(0));
    let ones = bits.leading_ones();
    (bits.checked_shl(ones).unwrap_or(0) == 0).then_some(ones)
}

pub fn is_mask(text: &str) -> bool {
    prefix_length(text).is_some_and(|p| p > 0)
}

pub fn mask_from_prefix(prefix: u32) -> String {
    let bits: u32 = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix.min(32)) };
    bits.to_be_bytes().iter().map(|b| b.to_string()).collect::<Vec<_>>().join(".")
}

/// 명령줄에 그대로 들어가므로 따옴표와 cmd·PowerShell 특수 문자, 제어 문자를 받지 않는다.
pub fn safe_adapter_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= 256
        && !name.chars().any(|c| c.is_control() || matches!(c, '"' | '&' | '|' | '<' | '>' | '^' | '%' | '!' | '\'' | '`' | '$'))
}

/// 저장·적용할 수 있는 프로필인지. 문제가 없으면 None.
pub fn validate(p: &Profile) -> Option<String> {
    if p.name.trim().is_empty() {
        return Some("이름을 적어 주세요".into());
    }
    if !p.adapter.trim().is_empty() && !safe_adapter_name(&p.adapter) {
        return Some(format!("어댑터 이름 '{}' 에 쓸 수 없는 글자가 있어요 (\" ' & | < > ^ % ! ` $)", p.adapter));
    }
    if !p.dhcp {
        if !is_ipv4(&p.address) {
            return Some(format!("주소 '{}' 가 IPv4 주소가 아니에요", p.address));
        }
        if !is_mask(&p.mask) {
            return Some(format!("마스크 '{}' 가 서브넷 마스크가 아니에요 (예: 255.255.255.0)", p.mask));
        }
        if !p.gateway.trim().is_empty() && !is_ipv4(&p.gateway) {
            return Some(format!("게이트웨이 '{}' 가 IPv4 주소가 아니에요", p.gateway));
        }
        if p.dns_dhcp {
            return Some("DNS 자동은 IP 도 자동(DHCP)일 때만 쓸 수 있어요".into());
        }
    }
    if !p.dns_dhcp {
        for dns in [&p.dns1, &p.dns2] {
            if !dns.trim().is_empty() && !is_ipv4(dns) {
                return Some(format!("DNS '{dns}' 가 IPv4 주소가 아니에요"));
            }
        }
        if p.dns1.trim().is_empty() && !p.dns2.trim().is_empty() {
            return Some("보조 DNS 보다 기본 DNS 를 먼저 적어 주세요".into());
        }
    }
    None
}

/// 어댑터에 프로필을 적용하는 netsh 명령들.
pub fn build_commands(p: &Profile, adapter: &str) -> Result<Vec<String>, String> {
    if !safe_adapter_name(adapter) {
        return Err(format!("어댑터 이름 '{adapter}' 는 쓸 수 없어요"));
    }
    if let Some(e) = validate(p) {
        return Err(e);
    }
    let name = format!("name=\"{}\"", adapter.trim());
    let mut c = Vec::new();
    if p.dhcp {
        c.push(format!("netsh interface ipv4 set address {name} source=dhcp"));
    } else {
        let gw = if p.gateway.trim().is_empty() { "none".to_string() } else { p.gateway.trim().to_string() };
        c.push(format!(
            "netsh interface ipv4 set address {name} source=static address={} mask={} gateway={gw}",
            p.address.trim(),
            p.mask.trim()
        ));
    }
    if p.dns_dhcp {
        c.push(format!("netsh interface ipv4 set dnsservers {name} source=dhcp"));
    } else if p.dns1.trim().is_empty() {
        c.push(format!("netsh interface ipv4 set dnsservers {name} source=static address=none"));
    } else {
        c.push(format!("netsh interface ipv4 set dnsservers {name} source=static address={} register=primary validate=no", p.dns1.trim()));
        if !p.dns2.trim().is_empty() {
            c.push(format!("netsh interface ipv4 add dnsservers {name} address={} index=2 validate=no", p.dns2.trim()));
        }
    }
    Ok(c)
}

/// 관리자 권한 cmd 하나로 돌릴 인자. 앞 명령이 실패하면 멈춘다.
pub fn cmd_arguments(commands: &[String]) -> String {
    format!("/d /s /c \"{}\"", commands.join(" && "))
}

/// UAC 창을 띄워 cmd 를 관리자로 돌리는 PowerShell 명령. 끝나면 cmd 의 종료 코드로 끝난다.
pub fn elevate_script(commands: &[String]) -> String {
    let args = cmd_arguments(commands).replace('\'', "''");
    format!(
        "$p = Start-Process -FilePath \"$env:SystemRoot\\System32\\cmd.exe\" -ArgumentList '{args}' -Verb RunAs -WindowStyle Hidden -Wait -PassThru; exit $p.ExitCode"
    )
}

/// 어댑터 설정을 JSON 으로 내는 PowerShell 명령.
pub const READ_SCRIPT: &str = "$ErrorActionPreference='SilentlyContinue'; @(Get-NetIPConfiguration -All | ForEach-Object { [pscustomobject]@{ Name=$_.InterfaceAlias; Description=$_.InterfaceDescription; Up=([string]$_.NetAdapter.Status -eq 'Up'); Dhcp=([string]$_.NetIPv4Interface.Dhcp -eq 'Enabled'); Addresses=@($_.IPv4Address | ForEach-Object { [pscustomobject]@{ Address=$_.IPAddress; Prefix=[int]$_.PrefixLength } }); Gateways=@($_.IPv4DefaultGateway | ForEach-Object { $_.NextHop }); Dns=@($_.DNSServer | Where-Object { $_.AddressFamily -eq 2 } | ForEach-Object { $_.ServerAddresses }) } }) | ConvertTo-Json -Depth 4 -Compress";

fn strings(v: Option<&Json>) -> Vec<String> {
    match v {
        Some(Json::Array(items)) => items.iter().flat_map(|i| strings(Some(i))).collect(),
        Some(Json::String(s)) if !s.is_empty() => vec![s.clone()],
        _ => vec![],
    }
}

fn objects(v: Option<&Json>) -> Vec<&Json> {
    match v {
        Some(Json::Array(items)) => items.iter().collect(),
        Some(o @ Json::Object(_)) => vec![o],
        _ => vec![],
    }
}

/// [`READ_SCRIPT`] 의 출력을 읽는다. 루프백과 0.0.0.0 게이트웨이는 뺀다.
pub fn parse_adapters(json: &str) -> Result<Vec<Adapter>, String> {
    let t = json.trim();
    if t.is_empty() {
        return Ok(vec![]);
    }
    let root: Json = serde_json::from_str(t).map_err(|e| format!("어댑터 정보를 읽지 못했어요: {e}"))?;
    let mut out = Vec::new();
    for o in objects(Some(&root)) {
        let name = o.get("Name").and_then(Json::as_str).unwrap_or("").to_string();
        if name.is_empty() || name.to_lowercase().starts_with("loopback") {
            continue;
        }
        let addresses = objects(o.get("Addresses"))
            .into_iter()
            .filter_map(|a| {
                let ip = a.get("Address")?.as_str()?.to_string();
                let prefix = a.get("Prefix").and_then(Json::as_u64).unwrap_or(0) as u32;
                Some((ip, mask_from_prefix(prefix)))
            })
            .collect();
        out.push(Adapter {
            name,
            description: o.get("Description").and_then(Json::as_str).unwrap_or("").to_string(),
            up: o.get("Up").and_then(Json::as_bool).unwrap_or(false),
            dhcp: o.get("Dhcp").and_then(Json::as_bool).unwrap_or(false),
            addresses,
            gateways: strings(o.get("Gateways")).into_iter().filter(|g| g != "0.0.0.0").collect(),
            dns: strings(o.get("Dns")),
        });
    }
    Ok(out)
}

/// 지금 설정이 프로필과 같은지. IP 주소·마스크·게이트웨이만 비교한다.
pub fn matches(p: &Profile, a: &Adapter) -> bool {
    if p.dhcp {
        return a.dhcp;
    }
    if a.dhcp || !a.addresses.iter().any(|(ip, mask)| ip == p.address.trim() && mask == p.mask.trim()) {
        return false;
    }
    if p.gateway.trim().is_empty() { a.gateways.is_empty() } else { a.gateways.iter().any(|g| g == p.gateway.trim()) }
}

/// 어댑터 고르기: 정한 이름 → 게이트웨이가 있는 켜진 어댑터 → 켜진 어댑터 → 첫 어댑터.
pub fn pick_adapter(adapters: &[Adapter], preferred: &str) -> Option<String> {
    let preferred = preferred.trim();
    if !preferred.is_empty() {
        return Some(adapters.iter().find(|a| a.name.eq_ignore_ascii_case(preferred)).map(|a| a.name.clone()).unwrap_or(preferred.to_string()));
    }
    adapters
        .iter()
        .find(|a| a.up && !a.gateways.is_empty())
        .or_else(|| adapters.iter().find(|a| a.up))
        .or_else(|| adapters.first())
        .map(|a| a.name.clone())
}

/// 지금 설정을 프로필로 (IPMate 의 자동 등록).
pub fn from_adapter(a: &Adapter, id: &str, name: &str) -> Profile {
    let first = a.addresses.first();
    let keep = |s: Option<&String>| if a.dhcp { String::new() } else { s.cloned().unwrap_or_default() };
    Profile {
        id: id.into(),
        name: name.into(),
        adapter: a.name.clone(),
        dhcp: a.dhcp,
        address: keep(first.map(|f| &f.0)),
        mask: keep(first.map(|f| &f.1)),
        gateway: keep(a.gateways.first()),
        dns_dhcp: a.dhcp,
        dns1: keep(a.dns.first()),
        dns2: keep(a.dns.get(1)),
    }
}

pub fn to_fields(p: &Profile) -> BTreeMap<String, String> {
    [
        (NAME, p.name.clone()),
        (ADAPTER, p.adapter.clone()),
        (DHCP, p.dhcp.to_string()),
        (ADDRESS, p.address.clone()),
        (MASK, p.mask.clone()),
        (GATEWAY, p.gateway.clone()),
        (DNS_DHCP, p.dns_dhcp.to_string()),
        (DNS1, p.dns1.clone()),
        (DNS2, p.dns2.clone()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect()
}

fn parse_flag(field: &str, text: &str) -> Result<bool, String> {
    match text.trim().to_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "false" | "0" | "no" | "off" | "" => Ok(false),
        other => Err(format!("{field}: '{other}' 는 참거짓이 아니에요")),
    }
}

/// 인자에 있는 필드만 바꾼다.
pub fn apply_fields(p: &mut Profile, fields: &BTreeMap<String, String>) -> Result<(), String> {
    for (key, value) in fields {
        let v = value.trim().to_string();
        match key.as_str() {
            NAME => p.name = v,
            ADAPTER => p.adapter = v,
            DHCP => p.dhcp = parse_flag(DHCP, &v)?,
            ADDRESS => p.address = v,
            MASK => p.mask = v,
            GATEWAY => p.gateway = v,
            DNS_DHCP => p.dns_dhcp = parse_flag(DNS_DHCP, &v)?,
            DNS1 => p.dns1 = v,
            DNS2 => p.dns2 = v,
            _ => {}
        }
    }
    Ok(())
}

/// 목록 한 줄의 부제: "DHCP" 또는 "192.168.0.10/24 · gw 192.168.0.1 · 이더넷".
pub fn describe(p: &Profile) -> String {
    let mut text = if p.dhcp {
        "DHCP".to_string()
    } else {
        match prefix_length(&p.mask) {
            Some(prefix) => format!("{}/{prefix}", p.address),
            None => p.address.clone(),
        }
    };
    if !p.dhcp && !p.gateway.trim().is_empty() {
        text += &format!(" · gw {}", p.gateway);
    }
    if !p.adapter.trim().is_empty() {
        text += &format!(" · {}", p.adapter);
    }
    text
}

pub fn next_id<'a>(existing: impl IntoIterator<Item = &'a str>) -> String {
    let used: Vec<String> = existing.into_iter().map(str::to_lowercase).collect();
    (1..).map(|i| format!("profile{i}")).find(|id| !used.contains(id)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn office() -> Profile {
        Profile {
            id: "office".into(),
            name: "사무실".into(),
            address: "192.168.0.10".into(),
            mask: "255.255.255.0".into(),
            gateway: "192.168.0.1".into(),
            dns1: "8.8.8.8".into(),
            dns2: "1.1.1.1".into(),
            ..Default::default()
        }
    }

    #[test]
    fn masks_and_addresses() {
        assert!(is_ipv4("10.0.0.255"));
        assert!(!is_ipv4("10.0.0.256"));
        assert!(!is_ipv4("10.0.0"));
        assert_eq!(prefix_length("255.255.255.0"), Some(24));
        assert_eq!(prefix_length("255.0.255.0"), None);
        assert!(!is_mask("0.0.0.0"));
        assert_eq!(mask_from_prefix(20), "255.255.240.0");
        assert_eq!(mask_from_prefix(32), "255.255.255.255");
        assert!(!safe_adapter_name("a\"b"));
        assert!(safe_adapter_name("이더넷 2"));
    }

    #[test]
    fn validates_and_builds_commands() {
        let p = office();
        assert_eq!(validate(&p), None);
        let c = build_commands(&p, "이더넷").unwrap();
        assert_eq!(c[0], "netsh interface ipv4 set address name=\"이더넷\" source=static address=192.168.0.10 mask=255.255.255.0 gateway=192.168.0.1");
        assert_eq!(c.len(), 3);
        let mut bad = office();
        bad.dns_dhcp = true;
        assert!(validate(&bad).is_some());
        let dhcp = Profile { id: "h".into(), name: "집".into(), dhcp: true, dns_dhcp: true, ..Default::default() };
        assert_eq!(build_commands(&dhcp, "Wi-Fi").unwrap().len(), 2);
        assert!(elevate_script(&c).contains("-Verb RunAs"));
    }

    #[test]
    fn reads_adapters_and_matches() {
        let json = r#"[{"Name":"이더넷","Description":"Intel","Up":true,"Dhcp":false,"Addresses":{"Address":"192.168.0.10","Prefix":24},"Gateways":"192.168.0.1","Dns":["8.8.8.8","1.1.1.1"]},
                       {"Name":"Wi-Fi","Up":false,"Dhcp":true,"Addresses":[],"Gateways":[],"Dns":[]}]"#;
        let adapters = parse_adapters(json).unwrap();
        assert_eq!(adapters.len(), 2);
        assert_eq!(adapters[0].addresses[0].1, "255.255.255.0");
        assert!(matches(&office(), &adapters[0]));
        assert_eq!(pick_adapter(&adapters, ""), Some("이더넷".into()));
        assert_eq!(pick_adapter(&adapters, "wi-fi"), Some("Wi-Fi".into()));
        let captured = from_adapter(&adapters[0], "p1", "지금");
        assert_eq!(captured.dns2, "1.1.1.1");
        let mut p = office();
        let mut f = BTreeMap::new();
        f.insert(DHCP.to_string(), "true".to_string());
        apply_fields(&mut p, &f).unwrap();
        assert!(p.dhcp);
        assert_eq!(describe(&office()), "192.168.0.10/24 · gw 192.168.0.1");
        assert_eq!(next_id(["profile1", "x"]), "profile2");
    }
}
