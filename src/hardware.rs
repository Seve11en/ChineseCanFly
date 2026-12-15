use serde::Serialize;
use std::collections::BTreeMap;
use std::os::windows::process::CommandExt;
use std::process::Command;
use winreg::enums::*;
use winreg::RegKey;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize)]
pub struct HardwareProfile {
    pub gpu_name: String,
    pub gpu_vendor: String, // "nvidia" | "amd" | "intel" | "unknown"
    pub vram_total_mb: u32,
    pub vram_gb: u32,
    pub cpu_name: String,
    pub cpu_threads: u32,
    pub monitor_width: u32,
    pub monitor_height: u32,
    pub monitor_hz: u32,
    pub supports_dlss: bool,
    pub supports_dlss_fg: bool,
    pub supports_fsr_fg: bool,
    pub supports_reflex: bool,
    pub supports_hw_rt: bool,
    pub is_amd_edition: bool,
    pub amd_arch: String, // "rdna4" | "rdna3" | "rdna2" | "legacy" | ""
    // Adaptive recommendations
    pub rec_resolution: String,
    pub rec_card_budget: u64,
    pub rec_safe_budget: u64,
    pub rec_rt: String,
    pub rec_upscaler: String,
    pub rec_frame_generator: String,
    pub rec_subrender_heavy: u32,
    pub rec_subrender_async: u32,
    pub rec_preset_id: String,
    pub rec_preset_reason: String,
    pub tier_badge: String,
}

#[repr(C)]
struct DevModeW {
    dm_device_name: [u16; 32],
    dm_spec_version: u16,
    dm_driver_version: u16,
    dm_size: u16,
    dm_driver_extra: u16,
    dm_fields: u32,
    _union: [u8; 16],
    dm_color: i16,
    dm_duplex: i16,
    dm_y_resolution: i16,
    dm_tt_option: i16,
    dm_collate: i16,
    dm_form_name: [u16; 32],
    dm_log_pixels: u16,
    dm_bits_per_pel: u32,
    dm_pels_width: u32,
    dm_pels_height: u32,
    dm_display_flags: u32,
    dm_display_frequency: u32,
    dm_icm_method: u32,
    dm_icm_intent: u32,
    dm_media_type: u32,
    dm_dither_type: u32,
    dm_reserved1: u32,
    dm_reserved2: u32,
    dm_panning_width: u32,
    dm_panning_height: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn EnumDisplaySettingsW(
        lpsz_device_name: *const u16,
        i_mode_num: u32,
        lp_dev_mode: *mut DevModeW,
    ) -> i32;
}

fn query_primary_monitor() -> (u32, u32, u32) {
    const ENUM_CURRENT_SETTINGS: u32 = 0xFFFF_FFFF;
    let mut dm: DevModeW = unsafe { std::mem::zeroed() };
    dm.dm_size = std::mem::size_of::<DevModeW>() as u16;
    let ok = unsafe { EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut dm) };
    if ok != 0 && dm.dm_pels_width >= 1280 && dm.dm_pels_height >= 720 {
        let hz = if dm.dm_display_frequency >= 30 {
            dm.dm_display_frequency
        } else {
            60
        };
        return (dm.dm_pels_width, dm.dm_pels_height, hz);
    }
    (1920, 1080, 60)
}

fn query_cpu_name() -> String {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0")
        .ok()
        .and_then(|k| k.get_value::<String, _>("ProcessorNameString").ok())
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_else(|| "未知处理器".into())
}

fn classify_vendor(name: &str) -> String {
    let low = name.to_ascii_lowercase();
    if low.contains("nvidia") || low.contains("geforce") || low.contains("rtx") || low.contains("gtx") || low.contains("quadro") {
        "nvidia".into()
    } else if low.contains("amd") || low.contains("radeon") {
        "amd".into()
    } else if low.contains("intel") || low.contains("arc") {
        "intel".into()
    } else {
        "unknown".into()
    }
}

fn is_rtx_40_or_50(name: &str) -> bool {
    let up = name.to_ascii_uppercase();
    if !up.contains("RTX") {
        return false;
    }
    for token in up.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.len() == 4 && token.chars().all(|c| c.is_ascii_digit()) {
            if let Ok(num) = token.parse::<u32>() {
                if num >= 4000 && num < 7000 {
                    return true;
                }
            }
        }
    }
    false
}

/// Fast registry GPU scan across NVIDIA / AMD / Intel (reads 64-bit qwMemorySize, avoids 4GB WMI overflow)
fn query_gpu_from_registry() -> Option<(String, u32)> {
    let base = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}")
        .ok()?;
    let mut best: Option<(String, u32, u8)> = None;
    for sub in base.enum_keys().flatten() {
        if sub.len() != 4 || !sub.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(k) = base.open_subkey(&sub) else { continue };
        let Ok(desc) = k.get_value::<String, _>("DriverDesc") else { continue };
        let low = desc.to_ascii_lowercase();
        if low.contains("basic display") || low.contains("remote") || low.contains("virtual") {
            continue;
        }
        let vram_bytes: u64 = k
            .get_value::<u64, _>("HardwareInformation.qwMemorySize")
            .ok()
            .or_else(|| {
                k.get_value::<u32, _>("HardwareInformation.MemorySize")
                    .ok()
                    .map(|v| v as u64)
            })
            .or_else(|| {
                k.get_raw_value("HardwareInformation.MemorySize")
                    .ok()
                    .and_then(|rv| {
                        if rv.bytes.len() >= 8 {
                            Some(u64::from_le_bytes(rv.bytes[..8].try_into().ok()?))
                        } else if rv.bytes.len() >= 4 {
                            Some(u32::from_le_bytes(rv.bytes[..4].try_into().ok()?) as u64)
                        } else {
                            None
                        }
                    })
            })
            .unwrap_or(0);
        let vram_mb = (vram_bytes / (1024 * 1024)) as u32;
        // Prefer discrete GPUs over integrated graphics
        let is_igpu = low.contains("radeon(tm) graphics")
            || low.contains("uhd graphics")
            || low.contains("iris")
            || (low.contains("amd radeon graphics") && vram_mb <= 2048);
        let prio: u8 = if is_igpu { 0 } else { 1 };
        let replace = match &best {
            None => true,
            Some((_, bv, bp)) => (prio, vram_mb) > (*bp, *bv),
        };
        if replace {
            best = Some((desc, vram_mb, prio));
        }
    }
    best.map(|(n, v, _)| (n, v))
}

fn query_nvidia_static() -> Option<(String, u32)> {
    let out = Command::new("nvidia-smi")
        .args(["--query-gpu=name,memory.total", "--format=csv,noheader,nounits"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let line = String::from_utf8_lossy(&out.stdout).lines().next()?.trim().to_string();
    let mut parts = line.split(',').map(|s| s.trim());
    let name = parts.next()?.to_string();
    let vram = parts.next()?.parse::<f64>().ok()? as u32;
    Some((name, vram))
}

fn detect_amd_arch(name: &str, vendor: &str) -> String {
    if vendor != "amd" {
        return String::new();
    }
    let up = name.to_ascii_uppercase();
    for token in up.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.len() == 4 && token.chars().all(|c| c.is_ascii_digit()) {
            if let Ok(num) = token.parse::<u32>() {
                if (9000..10000).contains(&num) {
                    return "rdna4".into();
                } else if (7000..9000).contains(&num) {
                    return "rdna3".into();
                } else if (6000..7000).contains(&num) {
                    return "rdna2".into();
                } else {
                    return "legacy".into();
                }
            }
        }
    }
    "legacy".into()
}

fn supports_hardware_rt(name: &str, vendor: &str) -> bool {
    let up = name.to_ascii_uppercase();
    if vendor == "nvidia" {
        return up.contains("RTX");
    }
    if vendor == "amd" {
        // Radeon RX 6000 / 7000 / 8000 / 9000 series support DXR hardware RT
        for token in up.split(|c: char| !c.is_ascii_alphanumeric()) {
            if token.len() == 4 && token.chars().all(|c| c.is_ascii_digit()) {
                if let Ok(num) = token.parse::<u32>() {
                    if num >= 6000 && num < 10000 {
                        return true;
                    }
                }
            }
        }
        return false;
    }
    if vendor == "intel" {
        return up.contains("ARC");
    }
    false
}

pub fn safe_budget_for_vram(vram_mb: u32) -> u64 {
    if vram_mb == 0 {
        return 6144;
    }
    let gb = ((vram_mb as f64) / 1024.0).round() as u32;
    match gb {
        0..=6 => 4608,
        7..=8 => 6144,
        9..=10 => 8192,
        11..=12 => 10240,
        13..=16 => 13824,
        17..=20 => 17408,
        _ => 20480,
    }
}

pub fn ultra_safe_budget_for_vram(vram_mb: u32) -> u64 {
    if vram_mb == 0 {
        return 5120;
    }
    let gb = ((vram_mb as f64) / 1024.0).round() as u32;
    match gb {
        0..=6 => 4096,
        7..=8 => 5120,
        9..=10 => 7168,
        11..=12 => 8704,
        13..=16 => 11264,
        _ => 14336,
    }
}

pub fn detect_hardware() -> HardwareProfile {
    let (gpu_name, vram_total_mb) = query_nvidia_static()
        .or_else(query_gpu_from_registry)
        .unwrap_or_else(|| ("未检测到独立显卡".into(), 8192));

    let gpu_vendor = classify_vendor(&gpu_name);
    let vram_gb = ((vram_total_mb as f64) / 1024.0).round().max(1.0) as u32;
    let cpu_name = query_cpu_name();
    let cpu_threads = std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(8);
    let (monitor_width, monitor_height, monitor_hz) = query_primary_monitor();

    let is_amd_edition = cfg!(feature = "amd-edition");
    let amd_arch = detect_amd_arch(&gpu_name, &gpu_vendor);
    let up_gpu = gpu_name.to_ascii_uppercase();
    let supports_dlss = !is_amd_edition && gpu_vendor == "nvidia" && up_gpu.contains("RTX");
    let supports_dlss_fg = !is_amd_edition && is_rtx_40_or_50(&gpu_name);
    let supports_reflex = !is_amd_edition && gpu_vendor == "nvidia";
    let supports_fsr_fg = gpu_vendor == "amd" || gpu_vendor == "nvidia" || gpu_vendor == "intel";
    let supports_hw_rt = supports_hardware_rt(&gpu_name, &gpu_vendor);
    let rec_rt = if supports_hw_rt { "hardware".to_string() } else { "off".to_string() };

    let rec_upscaler = if is_amd_edition {
        "fsr".to_string()
    } else if supports_dlss {
        "dlss".to_string()
    } else if gpu_vendor == "intel" && up_gpu.contains("ARC") {
        "xess".to_string()
    } else {
        "fsr".to_string()
    };

    let rec_frame_generator = if is_amd_edition {
        "fsr".to_string()
    } else if supports_dlss_fg {
        "dlss".to_string()
    } else {
        "fsr".to_string()
    };

    let rec_card_budget = safe_budget_for_vram(vram_total_mb);
    let rec_safe_budget = ultra_safe_budget_for_vram(vram_total_mb);

    // Pick output resolution matching monitor & VRAM safety
    let rec_resolution = if monitor_width >= 3840 && monitor_height >= 2160 && vram_gb >= 16 {
        "3840x2160".to_string()
    } else if monitor_width >= 3440 && monitor_height >= 1440 && monitor_width < 3840 && vram_gb >= 12 {
        "3440x1440".to_string()
    } else if monitor_width >= 2560 && monitor_height >= 1440 && vram_gb >= 10 {
        "2560x1440".to_string()
    } else {
        "1920x1080".to_string()
    };

    // VODKA disables hardware Async Compute when subrenderWorkers > 5.
    // Auto-detect safely caps at 5 threads (for 10+ thread CPUs) and 4 threads (for <= 8 thread CPUs).
    let rec_subrender_async = if cpu_threads >= 10 { 5 } else { 4 };
    let rec_subrender_heavy = rec_subrender_async;

    let (rec_preset_id, rec_preset_reason, tier_badge) = if is_amd_edition {
        let arch_label = match amd_arch.as_str() {
            "rdna4" => "RDNA 4 (FSR 4)",
            "rdna3" => "RDNA 3 (FSR 3.1)",
            "rdna2" => "RDNA 2 (FSR 3.1)",
            "legacy" => "AMD 经典架构",
            _ => "A卡专享模式",
        };
        if vram_gb <= 8 || amd_arch == "legacy" {
            (
                "native_60".to_string(),
                format!(
                    "A卡专享识别：{arch_label} · {vram_gb}G 显存，推荐【稳 60 帧无插帧档】（FSR 平衡 + {rec_card_budget} 兆安全预算 + 防卡顿调度）"
                ),
                format!("AMD {arch_label} · {vram_gb}G"),
            )
        } else {
            (
                "quality_55".to_string(),
                format!(
                    "A卡专享识别：{arch_label} · {vram_gb}G 显存，推荐【高清质量流畅档】（FSR 质量 + 5 线程异步 + 零 N 卡库冲突）"
                ),
                format!("AMD {arch_label} · {vram_gb}G"),
            )
        }
    } else if vram_gb <= 8 {
        (
            "native_60".to_string(),
            format!(
                "检测到 {vram_gb} 千兆显存，推荐【稳 60 帧档】并自动收紧显存上限至 {rec_card_budget} 兆与 1080 分辨率，杜绝爆显存闪退"
            ),
            format!("{vram_gb}G 紧凑显存档"),
        )
    } else if vram_gb >= 16 {
        (
            "native_rampage".to_string(),
            format!(
                "检测到 {vram_gb} 千兆旗舰显存 + {cpu_threads} 线程，可直接畅玩【原生画质抗压档】（{rec_resolution}），或开启高清流畅档"
            ),
            format!("{vram_gb}G 旗舰级"),
        )
    } else {
        (
            "quality_55".to_string(),
            format!(
                "检测到 {vram_gb} 千兆主流甜点显存 + {cpu_threads} 线程，兼顾清晰度与流畅度推荐【高清质量流畅档】（{rec_resolution}）"
            ),
            format!("{vram_gb}G 甜点级"),
        )
    };

    HardwareProfile {
        gpu_name,
        gpu_vendor,
        vram_total_mb,
        vram_gb,
        cpu_name,
        cpu_threads,
        monitor_width,
        monitor_height,
        monitor_hz,
        supports_dlss,
        supports_dlss_fg,
        supports_fsr_fg,
        supports_reflex,
        supports_hw_rt,
        is_amd_edition,
        amd_arch,
        rec_resolution,
        rec_card_budget,
        rec_safe_budget,
        rec_rt,
        rec_upscaler,
        rec_frame_generator,
        rec_subrender_heavy,
        rec_subrender_async,
        rec_preset_id,
        rec_preset_reason,
        tier_badge,
    }
}

/// Safe default env flags for all presets:
/// - Universal edition: empty to maximize cross-GPU stability.
/// - AMD edition (or detected AMD GPU): enables ONLY CPU-side render-phase recording priority
///   (`LARP_RECORD_PRIORITY=1`) to cut hitches on AMD without touching risky GPU barriers.
pub fn recommended_env_flags(hw: &HardwareProfile, _enable_rcas: bool) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    if hw.is_amd_edition || hw.gpu_vendor == "amd" {
        env.insert("LARP_RECORD_PRIORITY".into(), "1".into());
    }
    env
}

/// Optional high-end turbo env bundle (explicitly opted in by advanced users).
pub fn turbo_env_flags(hw: &HardwareProfile, enable_rcas: bool) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    if hw.is_amd_edition || hw.gpu_vendor == "amd" {
        // AMD-safe turbo bundle: strictly excludes NVIDIA-only LARP_HOST_FLOAT and risky barrier hacks
        for k in [
            "LARP_RECORD_PRIORITY",
            "LARP_TEXTURE_AT_CACHE",
            "LARP_UPLOAD_TAILS",
            "LARP_STRIPED_SWEEP",
        ] {
            env.insert(k.into(), "1".into());
        }
        return env;
    }
    // LARP_HOST_FLOAT leverages NVIDIA fast float intrinsics; only enable on NVIDIA GPUs
    if hw.gpu_vendor == "nvidia" {
        env.insert("LARP_HOST_FLOAT".into(), "1".into());
    }
    for k in [
        "LARP_SUN_TILE_PACK",
        "VODKA_BATCH_DETILE",
        "VODKA_SCOPED_BARRIERS",
        "LARP_TEXTURE_AT_CACHE",
        "LARP_UPLOAD_TAILS",
        "LARP_STRIPED_SWEEP",
        "LARP_SHADOW_PAD_ELIDE",
    ] {
        env.insert(k.into(), "1".into());
    }
    if enable_rcas {
        env.insert("LARP_SHARPEN_RCAS_TILE".into(), "1".into());
    }
    env
}
