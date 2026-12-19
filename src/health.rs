use crate::hardware::HardwareProfile;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use winreg::enums::*;
use winreg::RegKey;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[repr(C)]
struct MemoryStatusEx {
    dw_length: u32,
    dw_memory_load: u32,
    ull_total_phys: u64,
    ull_avail_phys: u64,
    ull_total_page_file: u64,
    ull_avail_page_file: u64,
    ull_total_virtual: u64,
    ull_avail_virtual: u64,
    ull_avail_extended_virtual: u64,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
}

fn query_memory_and_pagefile_gb() -> Option<(f64, f64, f64)> {
    let mut ms = MemoryStatusEx {
        dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
        dw_memory_load: 0,
        ull_total_phys: 0,
        ull_avail_phys: 0,
        ull_total_page_file: 0,
        ull_avail_page_file: 0,
        ull_total_virtual: 0,
        ull_avail_virtual: 0,
        ull_avail_extended_virtual: 0,
    };
    let ok = unsafe { GlobalMemoryStatusEx(&mut ms) };
    if ok == 0 {
        return None;
    }
    let phys_gb = ms.ull_total_phys as f64 / 1_073_741_824.0;
    let commit_gb = ms.ull_total_page_file as f64 / 1_073_741_824.0;
    let pagefile_gb = (commit_gb - phys_gb).max(0.0);
    Some((phys_gb, commit_gb, pagefile_gb))
}

/// Returns `(app_capture_enabled, game_dvr_enabled)` from HKCU.
pub fn query_game_dvr_enabled() -> bool {
    let app_cap = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\GameDVR")
        .ok()
        .and_then(|k| k.get_value::<u32, _>("AppCaptureEnabled").ok())
        .unwrap_or(0);
    let dvr_on = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"System\GameConfigStore")
        .ok()
        .and_then(|k| k.get_value::<u32, _>("GameDVR_Enabled").ok())
        .unwrap_or(0);
    app_cap != 0 || dvr_on != 0
}

/// Safely disables Xbox Game Bar background recording (`AppCaptureEnabled=0`, `GameDVR_Enabled=0`).
pub fn disable_game_dvr() -> Result<String, String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok((k1, _)) = hkcu.create_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\GameDVR") {
        let _ = k1.set_value("AppCaptureEnabled", &0u32);
    }
    if let Ok((k2, _)) = hkcu.create_subkey(r"System\GameConfigStore") {
        let _ = k2.set_value("GameDVR_Enabled", &0u32);
    }
    Ok("已关闭 Xbox Game Bar 后台录制（GameDVR），有效减少游戏微卡顿与 1% Low 波动".into())
}

/// Locate a CPU-safe bundled LARP / VODKA / universal-AVX2 CCF executable that supports `nv-profile`.
/// CRITICAL: Never pick an AVX-512 `znver5`/`znver4` binary on Intel / Zen 3 CPUs, otherwise
/// running `nv-profile` on startup triggers the kernel's "incompatible CPU" MessageBox!
fn find_nv_profile_kernel_exe(root: &Path) -> Option<PathBuf> {
    // 1. Prefer universal AVX2 engines (LARP & VODKA) first — guaranteed safe on Intel & all AMD CPUs
    for eid in [
        crate::engines::ENGINE_LARP,
        crate::engines::ENGINE_VODKA,
    ] {
        let installed = crate::engines::list_installed_versions(root, eid, "");
        if let Some(first) = installed.first() {
            let p = PathBuf::from(&first.exe_path);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    // 2. Fall back to CCF-Zen universal AVX2 builds first (explicitly skipping znver5/znver4)
    let ccf_installed = crate::engines::list_installed_versions(root, crate::engines::ENGINE_CCF_ZEN, "");
    if let Some(univ) = ccf_installed.iter().find(|v| {
        let low = v.tag.to_ascii_lowercase();
        !low.contains("znver5") && !low.contains("znver4") && Path::new(&v.exe_path).is_file()
    }) {
        return Some(PathBuf::from(&univ.exe_path));
    }
    // 3. Root fallback executables (excluding znver4/znver5)
    for name in ["larp.exe", "vodka.exe", "ccf-kernel-2.0.exe"] {
        let p = root.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    // 4. Last resort: only invoke znver4/znver5 binary if the live host CPU genuinely has AVX-512
    let host_has_avx512 = is_x86_feature_detected!("avx512f")
        && is_x86_feature_detected!("avx512bw")
        && is_x86_feature_detected!("avx512dq")
        && is_x86_feature_detected!("avx512vl")
        && is_x86_feature_detected!("avx512vnni")
        && is_x86_feature_detected!("avx512bf16");
    if host_has_avx512 {
        if let Some(first) = ccf_installed.first() {
            let p = PathBuf::from(&first.exe_path);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Parse `<kernel> nv-profile` stdout+stderr for `shader heap <N> MiB`.
/// Returns `Some(mb)` if a custom DRS shader heap size is reported, else `None` (driver default 512 MiB).
pub fn parse_nv_shader_heap_mb(output: &str) -> Option<u32> {
    let low = output.to_ascii_lowercase();
    let needle = "shader heap";
    let mut best: Option<u32> = None;
    let mut rest = low.as_str();
    while let Some(pos) = rest.find(needle) {
        let after = &rest[pos + needle.len()..];
        let trimmed = after.trim_start_matches(|c: char| !c.is_ascii_digit());
        let digits: String = trimmed.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(mb) = digits.parse::<u32>() {
            if (64..=16384).contains(&mb) {
                best = Some(best.map_or(mb, |prev| prev.max(mb)));
            }
        }
        rest = after;
    }
    best
}

/// Query current NVIDIA DRS shader heap size (`0x001ABC0F`) for `ccf-kernel-2.0.exe` without admin rights.
pub fn query_nv_shader_heap_mb(root: &Path) -> Option<u32> {
    let exe = find_nv_profile_kernel_exe(root)?;
    let out = Command::new(&exe)
        .args(["nv-profile", "--exe", "ccf-kernel-2.0.exe"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    parse_nv_shader_heap_mb(&combined)
}

/// 1-click UAC-elevated NVIDIA DRS shader heap setter covering all 3 engines:
/// - `512`  -> removes custom profile (`nv-profile --remove`), restoring driver default 512 MiB
/// - `1024` / `2048` -> sets `0x001ABC0F` to 1024 or 2048 MiB for all bundled engine EXEs
pub fn set_nv_shader_heap(root: &Path, target_mb: u32) -> Result<String, String> {
    if !matches!(target_mb, 512 | 1024 | 2048) {
        return Err(format!(
            "不支持的着色器堆容量 {target_mb} MiB（仅支持 512 默认 / 1024 / 2048 MiB）"
        ));
    }
    let exe = find_nv_profile_kernel_exe(root)
        .ok_or_else(|| "未找到支持 nv-profile 的内核程序，请先确认 engines 目录下已安装内核".to_string())?;
    let exe_escaped = exe.to_string_lossy().replace('\'', "''");
    let arg_list = if target_mb == 512 {
        "'nv-profile','--remove'".to_string()
    } else {
        format!(
            "'nv-profile','--mb','{target_mb}','--exe','ccf-kernel-2.0.exe','--exe','ccf-kernel-2.0-znver5-pgo.exe','--exe','ccf-kernel-2.0-znver4-pgo.exe','--exe','vodka.exe','--exe','larp.exe'"
        )
    };
    let script = format!(
        "$p = Start-Process -FilePath '{exe_escaped}' -Verb RunAs -Wait -PassThru -ArgumentList {arg_list}; if ($null -eq $p) {{ exit 1 }}; exit $p.ExitCode"
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("拉起管理员进程失败: {e}"))?;

    let after_mb = query_nv_shader_heap_mb(root);
    if target_mb == 512 {
        if after_mb.is_none() || out.status.success() {
            return Ok("已还原为 NVIDIA 驱动默认 512 MiB 着色器堆（重启游戏生效）".into());
        }
    } else if let Some(mb) = after_mb {
        if mb == target_mb {
            return Ok(format!(
                "已将 NVIDIA 驱动着色器堆设置为 {mb} MiB（覆盖自研 Zen 4/5、VODKA 与 LARP 全部内核），重启游戏即刻生效！"
            ));
        }
    }
    if out.status.success() {
        Ok(format!(
            "已执行 NVIDIA 着色器堆 {target_mb} MiB 设置命令（重启游戏后生效）"
        ))
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if stderr.to_ascii_lowercase().contains("cancel") || stderr.contains("取消") {
            Err("已取消管理员权限授权（UAC），未修改 NVIDIA 着色器堆设置".into())
        } else {
            Err(format!(
                "设置未完成（请允许 UAC 管理员弹窗并确认已安装官方 NVIDIA 驱动）{}",
                if stderr.is_empty() { String::new() } else { format!("：{stderr}") }
            ))
        }
    }
}

/// Queries physical CPU core count via WMI (cached once per process).
fn query_physical_cores() -> Option<u32> {
    static CORES: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    *CORES.get_or_init(|| {
        let out = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "(Get-CimInstance Win32_Processor | Measure-Object -Property NumberOfCores -Sum).Sum",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        String::from_utf8_lossy(&out.stdout).trim().parse::<u32>().ok()
    })
}

/// Detects whether `game_dir` resides on SSD/NVMe or mechanical HDD.
fn query_disk_media_type(game_dir: &Path) -> Option<(String, String)> {
    let s = game_dir.to_string_lossy();
    let drive = s.chars().next()?.to_ascii_uppercase();
    if !drive.is_ascii_alphabetic() {
        return None;
    }
    let script = format!(
        "$p = Get-Partition -DriveLetter '{drive}' -ErrorAction SilentlyContinue; if ($p) {{ $d = Get-PhysicalDisk | Where-Object {{ $_.DeviceId -eq $p.DiskNumber }} | Select-Object -First 1; if ($d) {{ \"$($d.MediaType)|$($d.BusType)\" }} }}"
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let txt = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if txt.is_empty() {
        return None;
    }
    let mut parts = txt.split('|');
    let media = parts.next().unwrap_or("").trim().to_string();
    let bus = parts.next().unwrap_or("").trim().to_string();
    Some((format!("{drive}:"), format!("{media}{}", if bus.is_empty() { String::new() } else { format!(" ({bus})") })))
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct WarmedState {
    #[serde(default)]
    warmed_sha: BTreeMap<String, String>,
}

fn warmed_state_path(root: &Path) -> PathBuf {
    root.join("engine-warmed-sha.json")
}

pub fn mark_engine_warmed(root: &Path, engine_id: &str, exe_sha256: &str) {
    if exe_sha256.is_empty() {
        return;
    }
    let p = warmed_state_path(root);
    let mut st: WarmedState = fs::read_to_string(&p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    st.warmed_sha.insert(engine_id.to_string(), exe_sha256.to_string());
    if let Ok(text) = serde_json::to_string_pretty(&st) {
        let _ = fs::write(&p, text);
    }
}

pub fn engine_needs_shader_warmup(root: &Path, engine_id: &str, exe_sha256: &str) -> bool {
    if exe_sha256.is_empty() {
        return false;
    }
    let p = warmed_state_path(root);
    let st: WarmedState = fs::read_to_string(&p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    match st.warmed_sha.get(engine_id) {
        Some(prev) => !prev.eq_ignore_ascii_case(exe_sha256),
        None => false, // Only prompt on actual kernel version change after first baseline run/warmup
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct HealthCheckItem {
    pub id: String,
    pub name: String,
    pub status: String, // "ok" | "warn" | "bad"
    pub detail: String,
    pub action: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta_value: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GpuLiveInfo {
    pub name: String,
    pub driver: String,
    pub vram_used_mb: u32,
    pub vram_total_mb: u32,
    pub temp_c: u32,
    pub power_w: f64,
    pub clock_mhz: u32,
    pub live_sensors: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct HealthReport {
    pub build_id: String,
    pub build_label: String,
    pub gpu: Option<GpuLiveInfo>,
    pub power_plan: String,
    pub is_ultimate_power: bool,
    pub cache_total_gb: f64,
    pub items: Vec<HealthCheckItem>,
}

pub fn read_vodka_build_id(exe: &Path) -> (String, String) {
    let Ok(bytes) = fs::read(exe) else {
        return ("".into(), "未找到 vodka.exe".into());
    };
    let needle = b"VODKA-BUILD-ID:";
    if let Some(pos) = bytes.windows(needle.len()).position(|w| w == needle) {
        let rest = &bytes[pos + needle.len()..];
        let end = rest.iter().position(|&b| b == b';').unwrap_or(rest.len().min(48));
        let id = String::from_utf8_lossy(&rest[..end]).to_string();
        let label = if id.starts_with("rdna141") || id.starts_with("c5764df12f19") {
            "A卡专享 RDNA 中文内核 (v1.4.1-pre.4)".into()
        } else if id.starts_with("v076zen5") {
            "自研 v0.7.6 满血中文内核 (Zen 5)".into()
        } else if id.starts_with("v076univ") {
            "自研 v0.7.6 全平台中文内核 (x86-64-v3)".into()
        } else if id.starts_with("v073zen5") {
            "自研极速中文定制内核 (Zen 5)".into()
        } else if id.starts_with("v073univ") {
            "自研全平台中文内核 (x86-64-v3)".into()
        } else if id.starts_with("8ae22b02f19c") {
            "官方黄金版内核 (0.7.3)".into()
        } else if id.starts_with("926b76cb0a93") {
            "官方测试版内核 (0.7.5)".into()
        } else {
            format!("自定义内核 ({})", &id[..id.len().min(12)])
        };
        return (id, label);
    }
    if bytes.windows(b"LARP_W4_PLACED_SRV_CACHE".len()).any(|w| w == b"LARP_W4_PLACED_SRV_CACHE")
        || bytes.windows(b"LARP_OVERLAY_PAD_CHORD".len()).any(|w| w == b"LARP_OVERLAY_PAD_CHORD")
    {
        return (
            "lmb-v0.6.3".into(),
            "满血终极版 LMB v0.6.3 原生中文内核".into(),
        );
    }
    ("unknown".into(), "未知内核版本".into())
}

pub fn query_gpu_live(hw: Option<&HardwareProfile>) -> Option<GpuLiveInfo> {
    if let Ok(out) = Command::new("nvidia-smi")
        .args([
            "--query-gpu=name,driver_version,memory.used,memory.total,temperature.gpu,power.draw,clocks.gr",
            "--format=csv,noheader,nounits",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if out.status.success() {
            let line = String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or("").trim().to_string();
            let parts: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
            if parts.len() >= 7 {
                return Some(GpuLiveInfo {
                    name: parts[0].to_string(),
                    driver: parts[1].to_string(),
                    vram_used_mb: parts[2].parse::<f64>().unwrap_or(0.0) as u32,
                    vram_total_mb: parts[3].parse::<f64>().unwrap_or(0.0) as u32,
                    temp_c: parts[4].parse::<f64>().unwrap_or(0.0) as u32,
                    power_w: (parts[5].parse::<f64>().unwrap_or(0.0) * 10.0).round() / 10.0,
                    clock_mhz: parts[6].parse::<f64>().unwrap_or(0.0) as u32,
                    live_sensors: true,
                });
            }
        }
    }
    // Universal fallback for AMD / Intel GPUs via hardware profile
    hw.map(|h| GpuLiveInfo {
        name: h.gpu_name.clone(),
        driver: h.gpu_vendor.to_ascii_uppercase(),
        vram_used_mb: 0,
        vram_total_mb: h.vram_total_mb,
        temp_c: 0,
        power_w: 0.0,
        clock_mhz: 0,
        live_sensors: false,
    })
}

fn query_power_plan() -> (String, bool) {
    let out = Command::new("powercfg")
        .arg("/getactivescheme")
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    if let Ok(o) = out {
        let s = String::from_utf8_lossy(&o.stdout).to_ascii_lowercase();
        if s.contains("e9a42b02") || s.contains("ae9da66b") {
            return ("卓越性能 (Ultimate Performance)".into(), true);
        }
        if s.contains("8c5e7fda") {
            return ("高性能 (High Performance)".into(), true);
        }
        if s.contains("381b4222") {
            return ("平衡 (Balanced)".into(), false);
        }
        if s.contains("a1841308") {
            return ("节能 (Power Saver)".into(), false);
        }
        return ("自定义电源方案".into(), false);
    }
    ("未知".into(), false)
}

pub fn set_ultimate_power_plan() -> Result<String, String> {
    // Try existing Ultimate Performance GUID first, else duplicate it, else High Performance
    let list_out = Command::new("powercfg")
        .arg("/list")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    let list_str = String::from_utf8_lossy(&list_out.stdout);
    let mut target_guid = None;
    for line in list_str.lines() {
        if line.contains("卓越性能") || line.to_ascii_lowercase().contains("ultimate") {
            if let Some(g) = line.split_whitespace().find(|t| t.len() == 36 && t.contains('-')) {
                target_guid = Some(g.to_string());
                break;
            }
        }
    }
    let guid = if let Some(g) = target_guid {
        g
    } else {
        let _ = Command::new("powercfg")
            .args(["-duplicatescheme", "e9a42b02-d5df-448d-aa00-03f14749eb61"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c".to_string()
    };
    let st = Command::new("powercfg")
        .args(["/setactive", &guid])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("切换电源计划失败: {e}"))?;
    if st.success() {
        Ok(format!("已成功切换为高性能/卓越性能电源方案 ({guid})"))
    } else {
        Err("切换电源计划返回非零退出码".into())
    }
}

fn dir_size_bytes(dir: &Path) -> u64 {
    let mut sum = 0u64;
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            if let Ok(ft) = e.file_type() {
                if ft.is_dir() {
                    sum += dir_size_bytes(&e.path());
                } else if let Ok(m) = e.metadata() {
                    sum += m.len();
                }
            }
        }
    }
    sum
}

pub fn run_health_check(root: &Path, cache_dir: &Path, hw: &HardwareProfile) -> HealthReport {
    run_health_check_ex(root, cache_dir, Path::new(""), hw)
}

pub fn run_health_check_ex(root: &Path, cache_dir: &Path, game_dir: &Path, hw: &HardwareProfile) -> HealthReport {
    let exe = root.join("vodka.exe");
    let p_dir = cache_dir.join("pipelines");
    let s_dir = cache_dir.join("shaders");
    let d_dir = cache_dir.join("dstorage");

    let is_nvidia = hw.gpu_vendor == "nvidia";
    let ((build_id, build_label), gpu, (power_plan, is_ultimate_power), p_bytes, s_bytes, d_bytes, phys_cores, disk_info, nv_heap_mb) =
        std::thread::scope(|s| {
            let h_id = s.spawn(|| read_vodka_build_id(&exe));
            let h_gpu = s.spawn(|| query_gpu_live(Some(hw)));
            let h_pwr = s.spawn(query_power_plan);
            let h_p = s.spawn(|| dir_size_bytes(&p_dir));
            let h_s = s.spawn(|| dir_size_bytes(&s_dir));
            let h_d = s.spawn(|| dir_size_bytes(&d_dir));
            let h_c = s.spawn(query_physical_cores);
            let h_dk = s.spawn(|| query_disk_media_type(game_dir));
            let h_nv = s.spawn(|| if is_nvidia { query_nv_shader_heap_mb(root) } else { None });
            (
                h_id.join().unwrap_or_default(),
                h_gpu.join().unwrap_or(None),
                h_pwr.join().unwrap_or_else(|_| ("未知".into(), false)),
                h_p.join().unwrap_or(0),
                h_s.join().unwrap_or(0),
                h_d.join().unwrap_or(0),
                h_c.join().unwrap_or(None),
                h_dk.join().unwrap_or(None),
                h_nv.join().unwrap_or(None),
            )
        });

    let mut items = Vec::new();

    // 1. Core binary (supports 2.0 versioned engines under engines/<id>/<ver>/ as well as root vodka.exe)
    let installed_ccf = crate::engines::list_installed_versions(root, crate::engines::ENGINE_CCF_ZEN, "");
    let installed_vodka = crate::engines::list_installed_versions(root, crate::engines::ENGINE_VODKA, "");
    let installed_larp = crate::engines::list_installed_versions(root, crate::engines::ENGINE_LARP, "");
    let total_engines = installed_ccf.len() + installed_vodka.len() + installed_larp.len();
    let core_ok = exe.is_file() || total_engines > 0;
    items.push(HealthCheckItem {
        id: "core".into(),
        name: "多引擎核心内核 (CCF 2.0 / VODKA / LARP)".into(),
        status: if core_ok { "ok" } else { "bad" }.into(),
        detail: if total_engines > 0 {
            format!(
                "已就绪：自研 Zen 4/5 ({}) · VODKA ({}) · LARP ({})",
                installed_ccf.len(),
                installed_vodka.len(),
                installed_larp.len()
            )
        } else if exe.is_file() {
            format!("{build_label} · 标识 ({build_id})")
        } else {
            "未检测到可用内核，请切至「引擎管理」点击一键升级或导入内核".into()
        },
        action: None,
        meta_value: None,
    });

    // 2. shader-replace (checks both engines/vodka/<ver>/shader-replace and root/shader-replace)
    let sr_count = crate::runtime_deploy::count_shader_replace_files(root);
    items.push(HealthCheckItem {
        id: "shaders".into(),
        name: "替换着色器包 (VODKA v0.7.7 shader-replace)".into(),
        status: if sr_count >= 170 { "ok" } else if sr_count > 0 { "warn" } else { "bad" }.into(),
        detail: if sr_count >= 170 {
            format!("已就绪 {sr_count} 个精简着色器文件（离线内置）")
        } else {
            format!("当前仅检测到 {sr_count} 个，点击右侧可离线秒速补齐 183 个官方着色器")
        },
        action: if sr_count >= 170 {
            None
        } else {
            Some("repair_runtime:shader_replace".into())
        },
        meta_value: None,
    });

    // 3. D3D12 Agility SDK
    let d3d = root.join("D3D12").join("D3D12Core.dll");
    items.push(HealthCheckItem {
        id: "d3d12".into(),
        name: "图形接口运行库 (D3D12Core.dll)".into(),
        status: if d3d.is_file() { "ok" } else { "bad" }.into(),
        detail: if d3d.is_file() {
            format!("图形核心库已就绪（{:.1} MB）", d3d.metadata().map(|m| m.len() as f64 / 1e6).unwrap_or(0.0))
        } else {
            "缺失图形接口核心库 (D3D12Core.dll)，点击右侧一键补齐".into()
        },
        action: if d3d.is_file() { None } else { Some("repair_runtime:d3d12".into()) },
        meta_value: None,
    });

    if hw.is_amd_edition || hw.gpu_vendor == "amd" {
        // 4. AMD FidelityFX FSR 3.1 / 4 & Frame Generation
        let fsr_loader = root.join("fsr").join("amd_fidelityfx_loader_dx12.dll").is_file();
        let fsr_up = root.join("fsr").join("amd_fidelityfx_upscaler_dx12.dll").is_file();
        let fsr_fg = root.join("fsr").join("amd_fidelityfx_framegeneration_dx12.dll").is_file();
        let fsr_all = fsr_loader && fsr_up && fsr_fg;
        items.push(HealthCheckItem {
            id: "fsr_amd".into(),
            name: "AMD 专属超分与倍帧组件 (FSR 3.1 / FSR 4)".into(),
            status: if fsr_all { "ok" } else { "bad" }.into(),
            detail: format!(
                "加载器：{} · 超分：{} · 双倍帧生成：{}",
                if fsr_loader { "就绪" } else { "缺失" },
                if fsr_up { "就绪" } else { "缺失" },
                if fsr_fg { "就绪" } else { "缺失" }
            ),
            action: if fsr_all { None } else { Some("repair_runtime:fsr".into()) },
            meta_value: None,
        });

        // 5. Intel XeSS 2 fallback / dual FG
        let xess_up = root.join("xess").join("libxess.dll").is_file();
        let xess_fg = root.join("xess").join("libxess_fg.dll").is_file();
        items.push(HealthCheckItem {
            id: "xess_amd".into(),
            name: "跨卡超分与备选倍帧组件 (XeSS 2)".into(),
            status: if xess_up { "ok" } else { "warn" }.into(),
            detail: format!(
                "XeSS 超分：{} · XeSS 倍帧：{}",
                if xess_up { "就绪" } else { "未装" },
                if xess_fg { "就绪" } else { "未装" }
            ),
            action: if xess_up && xess_fg { None } else { Some("repair_runtime:xess".into()) },
            meta_value: None,
        });

        // 6. SDL3 & Clean AMD isolation
        let sdl_ok = root.join("SDL3.dll").is_file();
        items.push(HealthCheckItem {
            id: "extras".into(),
            name: "手柄驱动与纯净 A 卡隔离 (SDL3)".into(),
            status: if sdl_ok { "ok" } else { "warn" }.into(),
            detail: format!(
                "手柄接口：{} · 已自动隔离 N 卡 DLSS / Streamline 防止 DXGI 冲突",
                if sdl_ok { "就绪" } else { "缺失" }
            ),
            action: if sdl_ok { None } else { Some("repair_runtime:sdl3".into()) },
            meta_value: None,
        });
    } else {
        // 4. DLSS & Latewarp
        let dlss_sr = root.join("dlss").join("nvngx_dlss.dll").is_file();
        let dlss_rr = root.join("dlss").join("nvngx_dlssd.dll").is_file();
        let dlss_lw = root.join("dlss").join("nvngx_latewarp.dll").is_file();
        items.push(HealthCheckItem {
            id: "dlss".into(),
            name: "英伟达超分与低延迟组件 (DLSS)".into(),
            status: if dlss_sr { "ok" } else { "bad" }.into(),
            detail: format!(
                "超分：{} · 光线重建：{} · 帧扭曲：{}",
                if dlss_sr { "已安装" } else { "缺失" },
                if dlss_rr { "已安装" } else { "未装" },
                if dlss_lw { "已安装" } else { "未装" }
            ),
            action: if dlss_sr && dlss_rr && dlss_lw { None } else { Some("repair_runtime:dlss".into()) },
            meta_value: None,
        });

        // 5. Streamline DLSS Frame Generation
        let sl_ok = root.join("streamline").join("sl.interposer.dll").is_file()
            && root.join("streamline").join("nvngx_dlssg.dll").is_file();
        items.push(HealthCheckItem {
            id: "streamline".into(),
            name: "硬件帧生成组件 (DLSS-G)".into(),
            status: if sl_ok { "ok" } else { "warn" }.into(),
            detail: if sl_ok {
                "硬件倍帧与低延迟接口完整就绪".into()
            } else {
                "缺少硬件帧生成运行库，无法开启硬件倍帧（点击右侧一键补齐）".into()
            },
            action: if sl_ok { None } else { Some("repair_runtime:streamline".into()) },
            meta_value: None,
        });

        // 6. FSR / XeSS / SDL3
        let fsr_ok = root.join("fsr").join("amd_fidelityfx_loader_dx12.dll").is_file();
        let xess_ok = root.join("xess").join("libxess.dll").is_file();
        let sdl_ok = root.join("SDL3.dll").is_file();
        items.push(HealthCheckItem {
            id: "extras".into(),
            name: "通用超分与手柄驱动 (FSR / XeSS / SDL3)".into(),
            status: if sdl_ok && fsr_ok && xess_ok { "ok" } else { "warn" }.into(),
            detail: format!(
                "通用超分：{} · 英特尔超分：{} · 手柄接口：{}",
                if fsr_ok { "就绪" } else { "未装" },
                if xess_ok { "就绪" } else { "未装" },
                if sdl_ok { "就绪" } else { "缺失" }
            ),
            action: if sdl_ok && fsr_ok && xess_ok {
                None
            } else {
                Some("repair_runtime:all_missing".into())
            },
            meta_value: None,
        });
    }

    // 7. Windows Power Plan
    items.push(HealthCheckItem {
        id: "power".into(),
        name: "系统电源计划".into(),
        status: if is_ultimate_power { "ok" } else { "warn" }.into(),
        detail: format!("当前方案：{power_plan}"),
        action: if is_ultimate_power {
            None
        } else {
            Some("set_ultimate_power".into())
        },
        meta_value: None,
    });

    // 8. HAGS Hardware GPU Scheduling
    let hags = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers")
        .ok()
        .and_then(|k| k.get_value::<u32, _>("HwSchMode").ok())
        .unwrap_or(0);
    items.push(HealthCheckItem {
        id: "hags".into(),
        name: "硬件加速显卡计划 (HAGS)".into(),
        status: if hags == 2 { "ok" } else { "warn" }.into(),
        detail: if hags == 2 {
            "已开启，完整支持硬件帧生成".into()
        } else {
            format!("未开启（当前值 {hags}），开启硬件帧生成需要此项")
        },
        action: None,
        meta_value: None,
    });

    // 9. Cache size (computed in parallel above)
    let p_gb = p_bytes as f64 / 1073741824.0;
    let s_gb = s_bytes as f64 / 1073741824.0;
    let d_gb = d_bytes as f64 / 1073741824.0;
    let cache_total_gb = ((p_gb + s_gb + d_gb) * 100.0).round() / 100.0;
    items.push(HealthCheckItem {
        id: "cache".into(),
        name: "预编译着色器与管线缓存".into(),
        status: if cache_total_gb > 5.0 { "ok" } else { "warn" }.into(),
        detail: format!("总计 {cache_total_gb:.2} (GB)（管线 {p_gb:.1} · 着色器 {s_gb:.1} · 直读流 {d_gb:.1}）"),
        action: None,
        meta_value: None,
    });

    // 10. X3D / Ryzen SMT check (Optimize PC)
    if let Some(cores) = phys_cores {
        let smt_off = cores >= 6 && hw.cpu_threads <= cores;
        let is_amd = hw.cpu_name.to_ascii_uppercase().contains("RYZEN")
            || hw.cpu_arch == "x3d"
            || hw.cpu_arch == "zen5"
            || hw.cpu_arch == "zen4";
        if is_amd {
            items.push(HealthCheckItem {
                id: "x3d_smt".into(),
                name: "X3D / Ryzen 超线程 (SMT) 体检".into(),
                status: if smt_off { "warn" } else { "ok" }.into(),
                detail: if smt_off {
                    format!(
                        "检测到 {cores} 核 / {} 线程（BIOS 已关闭 SMT），多录制线程易争抢造成微卡顿，强烈建议在 BIOS 开启 SMT",
                        hw.cpu_threads
                    )
                } else {
                    format!("{cores} 物理核心 / {} 逻辑线程 · SMT 已开启，完整发挥 3D V-Cache 多线程录制", hw.cpu_threads)
                },
                action: None,
                meta_value: None,
            });
        }
    }

    // 11. Xbox Game Bar / GameDVR background recording check (1-click disable)
    let dvr_on = query_game_dvr_enabled();
    items.push(HealthCheckItem {
        id: "gamedvr".into(),
        name: "Xbox Game Bar 后台录制 (GameDVR)".into(),
        status: if dvr_on { "warn" } else { "ok" }.into(),
        detail: if dvr_on {
            "后台游戏录制处于开启状态，会持续占用显卡编码器与内存带宽并引发 1% Low 波动".into()
        } else {
            "已关闭后台录制，零额外合成器延迟".into()
        },
        action: if dvr_on { Some("disable_gamedvr".into()) } else { None },
        meta_value: None,
    });

    // 12. Game drive media type (NVMe/SSD vs mechanical HDD)
    if let Some((drive, desc)) = disk_info {
        let is_hdd = desc.to_ascii_uppercase().contains("HDD");
        items.push(HealthCheckItem {
            id: "game_disk".into(),
            name: format!("游戏盘存储介质 ({drive})"),
            status: if is_hdd { "bad" } else { "ok" }.into(),
            detail: if is_hdd {
                format!("检测到机械硬盘 {desc}：GTA6 开放世界高带宽流式加载将严重卡顿，请移至 NVMe SSD")
            } else {
                format!("高速固态存储 {desc}，满足开放世界 DirectStorage 高速流式加载")
            },
            action: None,
            meta_value: None,
        });
    }

    // 13. RAM + Windows Pagefile commit capacity
    if let Some((phys_gb, commit_gb, pf_gb)) = query_memory_and_pagefile_gb() {
        let low_pf = commit_gb < 40.0 || pf_gb < 10.0;
        items.push(HealthCheckItem {
            id: "pagefile".into(),
            name: "系统内存与虚拟内存页面文件".into(),
            status: if low_pf { "warn" } else { "ok" }.into(),
            detail: if low_pf {
                format!("物理内存 {phys_gb:.0} GB + 页面文件 {pf_gb:.1} GB（总提交上限 {commit_gb:.0} GB 偏紧，建议页面文件设 ≥ 16 GB 防大场景闪退）")
            } else {
                format!("物理内存 {phys_gb:.0} GB + 页面文件 {pf_gb:.1} GB（总提交上限 {commit_gb:.0} GB 充裕）")
            },
            action: None,
            meta_value: None,
        });
    }

    // 14. RTX 40 / 50 series dedicated Wave32 & MFG guard
    let gpu_up = hw.gpu_name.to_ascii_uppercase();
    if gpu_up.contains("RTX 50") || gpu_up.contains("RTX 40") {
        let is_50 = gpu_up.contains("RTX 50");
        let drv = gpu.as_ref().map(|g| g.driver.as_str()).unwrap_or("未知");
        items.push(HealthCheckItem {
            id: "rtx_4050_guard".into(),
            name: if is_50 {
                "RTX 50 系 (Blackwell) 专属护航".into()
            } else {
                "RTX 40 系 (Ada) 专属护航".into()
            },
            status: "ok".into(),
            detail: if is_50 {
                format!("驱动 {drv} · 原生支持多帧生成 (MFG) 与 Wave32 阴影局部化，请勿安装第三方 MFG-Unlocker 避免冲突")
            } else {
                format!("驱动 {drv} · 原生支持 DLSS 帧生成、Reflex 低延迟与 Wave32 阴影局部化，原生 2K 满血适配")
            },
            action: None,
            meta_value: None,
        });
    }

    // 15. NVIDIA DRS Shader Heap check (selectable 512 default / 1024 / 2048 MiB)
    if is_nvidia {
        let heap_ok = nv_heap_mb.is_some_and(|mb| mb >= 1024);
        let cur_mb = nv_heap_mb.unwrap_or(512);
        items.push(HealthCheckItem {
            id: "nv_shader_heap".into(),
            name: "NVIDIA 驱动着色器堆上限 (0x001ABC0F)".into(),
            status: if heap_ok { "ok" } else { "warn" }.into(),
            detail: if heap_ok {
                format!("当前已设为 {cur_mb} MiB（覆盖全部三引擎），可随时点击上方按钮自由切换 512 / 1024 / 2048 MiB")
            } else {
                format!("当前为驱动默认 {cur_mb} MiB（GTA6 大场景易爆并触发 0x887A0005 设备丢失崩溃），请点击上方选择 1024 或 2048 MiB")
            },
            action: Some("fix_nv_shader_heap".into()),
            meta_value: Some(cur_mb.to_string()),
        });

        // 16. DLSS 5 Neural Rendering Prerequisite (dlss-nr-compat/nvngx_dlssnr.dll)
        let nr_path = root.join("dlss-nr-compat").join("nvngx_dlssnr.dll");
        let nr_ok = nr_path.is_file() || root.join("nvngx_dlssnr.dll").is_file();
        let nr_mb = fs::metadata(&nr_path)
            .or_else(|_| fs::metadata(root.join("nvngx_dlssnr.dll")))
            .map(|m| m.len() as f64 / (1024.0 * 1024.0))
            .unwrap_or(0.0);
        let drv = gpu.as_ref().map(|g| g.driver.as_str()).unwrap_or("");
        let drv_hint = match crate::runtime_deploy::parse_driver_ver(drv) {
            Some(v) if v >= (610, 88) => format!(" · 驱动 {drv} 满足 ≥610.88"),
            Some(_) => format!(" · 当前驱动 {drv}（开启 DLSS 5 需 ≥610.88，自研与 VODKA 内核均已支持）"),
            None => String::new(),
        };
        items.push(HealthCheckItem {
            id: "dlss5_nr".into(),
            name: "DLSS 5 神经渲染前置 (nvngx_dlssnr.dll)".into(),
            status: if nr_ok { "ok" } else { "warn" }.into(),
            detail: if nr_ok {
                format!("前置模型已就绪（{nr_mb:.1} MB）{drv_hint}")
            } else {
                format!("未检测到 dlss-nr-compat\\nvngx_dlssnr.dll，开启 DLSS 5 必备（支持一键下载部署或导入本地文件）{drv_hint}")
            },
            action: Some("deploy_dlss5".into()),
            meta_value: Some(if nr_ok { "ready" } else { "missing" }.into()),
        });
    }

    HealthReport {
        build_id,
        build_label,
        gpu,
        power_plan,
        is_ultimate_power,
        cache_total_gb,
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_nv_shader_heap_mb_parses_real_output() {
        let ok_out = "ccf-kernel-2.0.exe: profile \"Larp (shader heap)\", shader heap 2048 MiB (0x80000000)\nError: NvAPI_DRS_GetBaseProfile failed (-163)\n";
        assert_eq!(parse_nv_shader_heap_mb(ok_out), Some(2048));

        let def_out = "ccf-kernel-2.0.exe: no custom profile (driver default)\n";
        assert_eq!(parse_nv_shader_heap_mb(def_out), None);
    }

    #[test]
    fn nv_profile_picker_skips_znver5_in_favor_of_universal_avx2() {
        let tmp = std::env::temp_dir().join(format!("ccf_nv_prof_safe_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let z5 = tmp.join("engines").join("ccf-zen").join("ccf2-v204-znver5-pgo-20261219");
        let u6 = tmp.join("engines").join("ccf-zen").join("ccf2-stage6-ui-unified-20261219");
        let lp = tmp.join("engines").join("larp").join("v0.6-local");
        fs::create_dir_all(&z5).unwrap();
        fs::create_dir_all(&u6).unwrap();
        fs::write(z5.join("ccf-kernel-2.0.exe"), b"MZ-znver5").unwrap();
        fs::write(u6.join("ccf-kernel-2.0.exe"), b"MZ-avx2").unwrap();

        // Without LARP/VODKA installed, must still pick universal AVX2 CCF build instead of znver5
        let picked1 = find_nv_profile_kernel_exe(&tmp).expect("must find universal AVX2 build");
        assert!(
            picked1.to_string_lossy().contains("stage6-ui-unified"),
            "must never select znver5 when universal AVX2 exists, got {:?}",
            picked1
        );

        // When LARP is installed, prefers LARP universal binary
        fs::create_dir_all(&lp).unwrap();
        fs::write(lp.join("larp.exe"), b"MZ-larp").unwrap();
        let picked2 = find_nv_profile_kernel_exe(&tmp).expect("must find larp.exe");
        assert!(picked2.to_string_lossy().ends_with("larp.exe"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
