//! Hardware probe (T4.1): what this machine can run, measured.
//!
//! RAM and cores come from the operating system (sysinfo); instruction-set support from the CPU
//! itself (CPUID); free disk for the drive holding `data_dir`; graphics adapter names from the OS
//! (Windows: the CIM Win32_VideoController list; Linux: DRM devices). Anything that cannot be
//! measured is reported as unknown (`None`), never guessed.

use std::path::Path;
use std::time::Duration;

use csm::HardwareProfile;
use sysinfo::{Disks, System};

/// Memory free for new work right now (cheap; for admission checks).
pub fn memory_available() -> u64 {
    let mut sys = System::new();
    sys.refresh_memory();
    sys.available_memory()
}

/// Memory a process is using right now (resident set), if it can be read.
pub fn process_memory(pid: u32) -> Option<u64> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate};
    let mut sys = System::new();
    let pid = Pid::from_u32(pid);
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_memory(),
    );
    sys.process(pid).map(sysinfo::Process::memory)
}

/// Physical cores (the right thread count for CPU inference), or logical cores if unknown.
pub fn inference_threads() -> u32 {
    System::physical_core_count()
        .or_else(|| std::thread::available_parallelism().ok().map(usize::from))
        .map_or(1, |n| u32::try_from(n).unwrap_or(1).max(1))
}

pub fn probe(data_dir: &Path) -> HardwareProfile {
    let mut sys = System::new();
    sys.refresh_memory();
    sys.refresh_cpu_all();
    let cpus = sys.cpus();
    HardwareProfile {
        os: System::long_os_version(),
        cpu_brand: cpus
            .first()
            .map(|c| c.brand().trim().to_string())
            .filter(|b| !b.is_empty()),
        physical_cores: System::physical_core_count().map(|n| n as u32),
        logical_cores: cpus.len() as u32,
        avx2: has_avx2(),
        avx512f: has_avx512f(),
        ram_total_bytes: sys.total_memory(),
        ram_available_bytes: sys.available_memory(),
        disk_free_bytes: free_space(data_dir),
        graphics: graphics(),
        probed_at: csm::now_ms(),
    }
}

#[cfg(target_arch = "x86_64")]
fn has_avx2() -> bool {
    std::arch::is_x86_feature_detected!("avx2")
}
#[cfg(target_arch = "x86_64")]
fn has_avx512f() -> bool {
    std::arch::is_x86_feature_detected!("avx512f")
}
#[cfg(not(target_arch = "x86_64"))]
fn has_avx2() -> bool {
    false
}
#[cfg(not(target_arch = "x86_64"))]
fn has_avx512f() -> bool {
    false
}

/// Windows' canonical form is `\\?\C:\...`, which never starts with a disk's mount point (`C:\`).
/// Drive paths lose the verbatim prefix; everything else (network shares, Unix paths) is unchanged.
fn plain(p: std::path::PathBuf) -> std::path::PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => std::path::PathBuf::from(rest),
        _ => p,
    }
}

/// Free bytes on the disk whose mount point is the longest prefix of `path`.
fn free_space(path: &Path) -> Option<u64> {
    let path = plain(std::fs::canonicalize(path).ok()?);
    let disks = Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        .filter(|d| path.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
}

#[cfg(windows)]
fn graphics() -> Option<Vec<String>> {
    let args: Vec<String> = [
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "Get-CimInstance Win32_VideoController | ForEach-Object { $_.Name }",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let limits = crate::Limits {
        wall_time: Duration::from_secs(15),
        max_output_bytes: 64 * 1024,
        ..crate::Limits::default()
    };
    let out = crate::run_limited(&"powershell.exe".into(), &args, b"", &limits).ok()?;
    let names: Vec<String> = String::from_utf8_lossy(&out)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();
    Some(names)
}

#[cfg(not(windows))]
fn graphics() -> Option<Vec<String>> {
    let _ = Duration::ZERO;
    let dir = std::fs::read_dir("/sys/class/drm").ok()?;
    let mut names: Vec<String> = dir
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with("card") && !n.contains('-')
        })
        .filter_map(|e| {
            let uevent = std::fs::read_to_string(e.path().join("device/uevent")).ok()?;
            uevent
                .lines()
                .find_map(|l| l.strip_prefix("DRIVER=").map(|d| format!("{d} graphics")))
        })
        .collect();
    names.sort();
    Some(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_verbatim_drive_paths_become_plain() {
        use std::path::PathBuf;
        assert_eq!(
            plain(PathBuf::from(r"\\?\C:\Users\a\data")),
            PathBuf::from(r"C:\Users\a\data")
        );
        assert_eq!(
            plain(PathBuf::from(r"\\?\UNC\server\share")),
            PathBuf::from(r"\\?\UNC\server\share")
        );
        assert_eq!(plain(PathBuf::from("/home/a")), PathBuf::from("/home/a"));
    }

    #[test]
    fn the_probe_measures_this_machine() {
        let p = probe(&std::env::temp_dir());
        assert!(p.logical_cores >= 1);
        assert!(p.ram_total_bytes > 0 && p.ram_available_bytes <= p.ram_total_bytes);
        assert!(
            p.disk_free_bytes.is_some_and(|f| f > 0),
            "free space on the data drive"
        );
        if let Some(phys) = p.physical_cores {
            assert!(phys >= 1 && phys <= p.logical_cores);
        }
        // Cross-check with the OS's own figure where it is cheap to read (Linux).
        #[cfg(target_os = "linux")]
        {
            let meminfo = std::fs::read_to_string("/proc/meminfo").expect("meminfo");
            let kb: u64 = meminfo
                .lines()
                .find(|l| l.starts_with("MemTotal:"))
                .and_then(|l| l.split_whitespace().nth(1)?.parse().ok())
                .expect("MemTotal");
            assert_eq!(p.ram_total_bytes, kb * 1024, "RAM matches /proc/meminfo");
            let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").expect("cpuinfo");
            assert_eq!(p.avx2, cpuinfo.contains(" avx2"), "AVX2 matches /proc/cpuinfo");
        }
        eprintln!("{p:#?}");
    }
}
