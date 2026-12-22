//! 이 PC 의 CPU·메모리·디스크·네트워크를 잰다 (시스템 지표 데이터소스용).
//!
//! 윈도우 API 를 부르는 코드는 SDK 안에서만 컴파일되게 한다. 플러그인 DLL 이 같은 일을 직접 하면
//! 윈도우에서 플러그인이 열리지 않았다(os error 127). 그래서 inline 하지 않는 함수로만 내보낸다.

use std::time::Instant;

use corathing_core::live::{PointInfo, Value, ValueKind};

pub struct Sampler {
    system: Option<sysinfo::System>,
    networks: Option<sysinfo::Networks>,
    disks: Option<sysinfo::Disks>,
    last: Option<Instant>,
}

pub struct Snapshot {
    pub values: Vec<(String, Value)>,
    pub disk_points: Vec<PointInfo>,
}

/// 디스크 포인트 id: `C:\` → `disk.C`, `/` → `disk.root`, `/home` → `disk.home`.
pub fn disk_id(mount: &str) -> String {
    let cleaned: String = mount.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if cleaned.is_empty() { "disk.root".into() } else { format!("disk.{cleaned}") }
}

impl Sampler {
    #[inline(never)]
    pub fn new() -> Self {
        Sampler {
            system: sysinfo::System::new().ok(),
            networks: sysinfo::Networks::new_with_refreshed_list().ok(),
            disks: sysinfo::Disks::new_with_refreshed_list().ok(),
            last: None,
        }
    }

    #[inline(never)]
    pub fn sample(&mut self) -> Snapshot {
        let now = Instant::now();
        let elapsed = self.last.map(|l| now.duration_since(l).as_secs_f64()).unwrap_or(0.0);
        self.last = Some(now);
        let mut values = Vec::new();
        if let Some(system) = &mut self.system {
            system.refresh_cpu_usage();
            system.refresh_memory();
            let total = system.total_memory() as f64;
            let used = system.used_memory() as f64;
            values.push(("cpu".into(), Value::Number(system.global_cpu_usage() as f64)));
            values.push(("memory".into(), if total > 0.0 { Value::Number(used / total * 100.0) } else { Value::Error("모름".into()) }));
            values.push(("memory.used".into(), Value::Number(used)));
            values.push(("memory.total".into(), Value::Number(total)));
        }
        if let Some(networks) = &mut self.networks {
            networks.refresh(true);
            let (rx, tx) = networks.iter().fold((0u64, 0u64), |(r, t), (_, n)| (r + n.received(), t + n.transmitted()));
            if elapsed > 0.0 {
                values.push(("net.rx".into(), Value::Number(rx as f64 / elapsed)));
                values.push(("net.tx".into(), Value::Number(tx as f64 / elapsed)));
            }
        }
        let mut disk_points = Vec::new();
        if let Some(disks) = &mut self.disks {
            disks.refresh(true);
            // 같은 장치를 여러 곳에 붙인 경우(바인드 마운트)는 가장 짧은 자리 하나만 쓴다.
            let mut picked: Vec<(String, String, f64, f64)> = Vec::new();
            for disk in disks.iter().filter(|d| !d.is_removable() && d.total_space() > 0) {
                let device = disk.name().to_string_lossy().to_string();
                let mount = disk.mount_point().to_string_lossy().to_string();
                let entry = (device.clone(), mount.clone(), disk.total_space() as f64, disk.available_space() as f64);
                match picked.iter_mut().find(|p| !device.is_empty() && p.0 == device) {
                    Some(existing) if mount.len() < existing.1.len() => *existing = entry,
                    Some(_) => {}
                    None => picked.push(entry),
                }
            }
            let mut seen = std::collections::HashSet::new();
            for (_, mount, total, free) in picked {
                let id = disk_id(&mount);
                if !seen.insert(id.clone()) {
                    continue;
                }
                values.push((id.clone(), Value::Number((total - free) / total * 100.0)));
                values.push((format!("{id}.free"), Value::Number(free)));
                values.push((format!("{id}.total"), Value::Number(total)));
                disk_points.push(PointInfo::new(id.clone(), format!("디스크 {mount}"), ValueKind::Number).unit("%").range(Some(0.0), Some(100.0)));
                disk_points.push(PointInfo::new(format!("{id}.free"), format!("디스크 {mount} 남은 공간"), ValueKind::Number).unit("B"));
                disk_points.push(PointInfo::new(format!("{id}.total"), format!("디스크 {mount} 전체"), ValueKind::Number).unit("B"));
            }
        }
        Snapshot { values, disk_points }
    }
}


impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_ids() {
        assert_eq!(disk_id("C:\\"), "disk.C");
        assert_eq!(disk_id("/"), "disk.root");
        assert_eq!(disk_id("/home"), "disk.home");
    }

    #[test]
    fn sample_has_cpu_and_memory() {
        let mut s = Sampler::new();
        let snap = s.sample();
        assert!(snap.values.iter().any(|(k, _)| k == "cpu"));
        assert!(snap.values.iter().any(|(k, _)| k == "memory.total"));
    }
}
