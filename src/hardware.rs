use serde::Serialize;
use std::collections::BTreeMap;
use std::os::windows::process::CommandExt;
use std::process::Command;
use winreg::enums::*;
use winreg::RegKey;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize)]
pub struct EnvRule {
    pub status: String,     // "rec" | "ok" | "warn" | "block"
    pub auto_value: String, // "1" | "" etc.
    pub badge: String,      // short Chinese tag
    pub reason: String,     // why rec / warn / blocked on THIS machine
    pub on_issue: String,   // if issue happens, what to close/open first
}

#[derive(Debug, Clone, Serialize)]
pub struct OptionRule {
    pub status: String, // "rec" | "ok" | "warn" | "block"
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TroubleshootRule {
    pub symptom: String,    // e.g. "画面卡死 / Device Removed / 驱动重启"
    pub close_first: String,
    pub open_or_set: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PresetEstimate {
    pub id: String,
    pub est_fps_main: String, // e.g. "52 ~ 60" or "88 ~ 110"
    pub est_fps_sub: String,  // e.g. "FPS 预估（1440p 质量）"
    pub badge_text: String,   // e.g. "★ 本机最推荐" | "显存偏紧·不建议"
    pub badge_kind: String,   // "rec" | "ok" | "warn" | "tight"
    pub desc: String,
    pub chips: Vec<String>,
    pub is_recommended: bool,
}

#[derive(Debug, Clone)]
pub struct HardwareRawSpec {
    pub gpu_name: String,
    pub vram_total_mb: u32,
    pub cpu_name: String,
    pub cpu_threads: u32,
    pub ram_total_gb: u32,
    pub ram_speed_mt: u32,
    pub ram_type: String,
    pub monitor_width: u32,
    pub monitor_height: u32,
    pub monitor_hz: u32,
    pub is_amd_edition: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct HardwareProfile {
    pub gpu_name: String,
    pub gpu_vendor: String, // "nvidia" | "amd" | "intel" | "unknown"
    pub nvidia_arch: String, // "blackwell" | "ada" | "ampere" | "turing" | "gtx" | ""
    pub vram_total_mb: u32,
    pub vram_gb: u32,
    pub cpu_name: String,
    pub cpu_threads: u32,
    pub cpu_arch: String, // "x3d" | "zen5" | "zen4" | "intel_hybrid" | "mid_modern" | "entry"
    pub cpu_arch_label: String,
    pub ram_total_gb: u32,
    pub ram_speed_mt: u32,
    pub ram_type: String,
    pub monitor_width: u32,
    pub monitor_height: u32,
    pub monitor_hz: u32,
    pub hdr_active: bool,
    pub hdr_max_nits: u32,
    pub hdr_bits_per_color: u32,
    pub supports_dlss: bool,
    pub supports_dlss_fg: bool,
    pub supports_mfg_unlocker: bool,
    pub supports_fsr_fg: bool,
    pub supports_reflex: bool,
    pub supports_hw_rt: bool,
    pub is_amd_edition: bool,
    pub amd_arch: String, // "rdna4" | "rdna3" | "rdna2" | "legacy" | ""
    // Adaptive recommendations (GPU x CPU arch x RAM MT/s)
    pub rec_resolution: String,
    pub rec_card_budget: u64,
    pub rec_safe_budget: u64,
    pub rec_rt: String,
    pub rec_upscaler: String,
    pub rec_frame_generator: String,
    pub rec_subrender_heavy: u32,
    pub rec_subrender_async: u32,
    pub rec_draw_scale: String,
    pub rec_density: String,
    pub rec_tex_stream: String,
    pub rec_audio_cores: String,
    pub tuning_summary: String,
    pub rec_preset_id: String,
    pub rec_preset_reason: String,
    pub tier_badge: String,
    // Dynamic per-option & per-env rules + tailored troubleshooting + per-preset FPS estimator
    pub env_rules: BTreeMap<String, EnvRule>,
    pub option_rules: BTreeMap<String, OptionRule>,
    pub troubleshoot_guide: Vec<TroubleshootRule>,
    pub preset_estimates: BTreeMap<String, PresetEstimate>,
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
    fn GetSystemFirmwareTable(
        firmware_table_provider_signature: u32,
        firmware_table_id: u32,
        p_firmware_table_buffer: *mut u8,
        buffer_size: u32,
    ) -> u32;
}

/// Pure-Win32 SMBIOS Type 17 parser (<1ms, zero shell spawn) returning (total_gb, speed_mt, ddr_type).
fn query_ram_profile() -> (u32, u32, String) {
    let mut ms: MemoryStatusEx = unsafe { std::mem::zeroed() };
    ms.dw_length = std::mem::size_of::<MemoryStatusEx>() as u32;
    let total_gb = if unsafe { GlobalMemoryStatusEx(&mut ms) } != 0 {
        ((ms.ull_total_phys as f64) / (1024.0 * 1024.0 * 1024.0)).round().max(4.0) as u32
    } else {
        16
    };

    const RSMB: u32 = 0x5253_4D42; // 'RSMB'
    let needed = unsafe { GetSystemFirmwareTable(RSMB, 0, std::ptr::null_mut(), 0) };
    if needed < 16 || needed > 2 * 1024 * 1024 {
        return (total_gb, 0, "RAM".into());
    }
    let mut buf = vec![0u8; needed as usize];
    let got = unsafe { GetSystemFirmwareTable(RSMB, 0, buf.as_mut_ptr(), needed) };
    if got < 16 {
        return (total_gb, 0, "RAM".into());
    }
    // RawSMBIOSData header is 8 bytes; table bytes start at offset 8
    let mut i = 8usize;
    let end = (got as usize).min(buf.len());
    let mut best_speed: u32 = 0;
    let mut best_type: u8 = 0;
    let mut smbios_total_mb: u64 = 0;
    while i + 4 <= end {
        let h_type = buf[i];
        let h_len = buf[i + 1] as usize;
        if h_len < 4 || i + h_len > end {
            break;
        }
        // SMBIOS Type 17: Memory Device
        if h_type == 17 && h_len >= 0x17 {
            let size_word = u16::from_le_bytes([buf[i + 0x0C], buf[i + 0x0D]]);
            if size_word != 0 && size_word != 0xFFFF {
                let dimm_mb: u64 = if size_word == 0x7FFF && h_len >= 0x20 {
                    u32::from_le_bytes([buf[i + 0x1C], buf[i + 0x1D], buf[i + 0x1E], buf[i + 0x1F]])
                        as u64
                } else if (size_word & 0x8000) != 0 {
                    ((size_word & 0x7FFF) as u64) / 1024
                } else {
                    size_word as u64
                };
                smbios_total_mb = smbios_total_mb.saturating_add(dimm_mb);
                let mem_type = buf[i + 0x12];
                let rated_speed = u16::from_le_bytes([buf[i + 0x15], buf[i + 0x16]]) as u32;
                let cfg_speed = if h_len >= 0x22 {
                    u16::from_le_bytes([buf[i + 0x20], buf[i + 0x21]]) as u32
                } else {
                    0
                };
                let speed = if (800..=16000).contains(&cfg_speed) {
                    cfg_speed
                } else if (800..=16000).contains(&rated_speed) {
                    rated_speed
                } else {
                    0
                };
                if speed > best_speed {
                    best_speed = speed;
                }
                if mem_type != 0 && best_type == 0 {
                    best_type = mem_type;
                }
            }
        }
        // Advance past string-set (terminated by double NUL)
        let mut j = i + h_len;
        while j + 1 < end && !(buf[j] == 0 && buf[j + 1] == 0) {
            j += 1;
        }
        i = j + 2;
        if h_type == 127 {
            break;
        }
    }
    let ram_type = match best_type {
        0x22 => "DDR5",
        0x23 => "LPDDR5",
        0x1A => "DDR4",
        0x1E => "LPDDR4",
        0x18 => "DDR3",
        _ => {
            if best_speed >= 4800 {
                "DDR5"
            } else if best_speed >= 2133 {
                "DDR4"
            } else {
                "RAM"
            }
        }
    };
    let final_gb = if smbios_total_mb >= 1024 {
        (smbios_total_mb / 1024) as u32
    } else {
        total_gb
    };
    (final_gb, best_speed, ram_type.into())
}

fn classify_cpu_arch(cpu_name: &str, threads: u32) -> (String, String) {
    let up = cpu_name.to_ascii_uppercase();
    if up.contains("X3D") {
        return ("x3d".into(), "AMD X3D 大缓存".into());
    }
    if up.contains("RYZEN") {
        if up.contains(" 9") || up.contains("AI 9") || up.contains("AI 7") || up.contains("AI 3") {
            return ("zen5".into(), "AMD Zen 5".into());
        }
        if up.contains(" 7") || up.contains(" 8") {
            return ("zen4".into(), "AMD Zen 4".into());
        }
        if threads >= 12 {
            return ("mid_modern".into(), "AMD Zen 2/3".into());
        }
        return ("entry".into(), "AMD 轻量核".into());
    }
    if up.contains("INTEL") || up.contains("CORE") {
        if up.contains("ULTRA") {
            return ("intel_hybrid".into(), "Intel Core Ultra 大小核".into());
        }
        for token in up.split(|c: char| !c.is_ascii_alphanumeric()) {
            let digits: String = token.chars().take_while(|c| c.is_ascii_digit()).collect();
            if digits.len() == 5 {
                if let Ok(num) = digits.parse::<u32>() {
                    if (12000..15000).contains(&num) {
                        return ("intel_hybrid".into(), "Intel 12-14代 大小核".into());
                    }
                    if (10000..12000).contains(&num) {
                        return if threads >= 12 {
                            ("mid_modern".into(), "Intel 10-11代".into())
                        } else {
                            ("entry".into(), "Intel 轻量核".into())
                        };
                    }
                }
            }
        }
    }
    if threads >= 12 {
        ("mid_modern".into(), "主流多核".into())
    } else {
        ("entry".into(), "轻量/老架构".into())
    }
}

fn classify_nvidia_arch(name: &str, vendor: &str) -> String {
    if vendor != "nvidia" {
        return String::new();
    }
    let up = name.to_ascii_uppercase();
    if up.contains("GTX") {
        return "gtx".into();
    }
    for token in up.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.len() == 4 && token.chars().all(|c| c.is_ascii_digit()) {
            if let Ok(num) = token.parse::<u32>() {
                if (5000..7000).contains(&num) {
                    return "blackwell".into();
                } else if (4000..5000).contains(&num) {
                    return "ada".into();
                } else if (3000..4000).contains(&num) {
                    return "ampere".into();
                } else if (2000..3000).contains(&num) {
                    return "turing".into();
                }
            }
        }
    }
    String::new()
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

/// Pure-Win32 DXGI IDXGIOutput6::GetDesc1 probe (<2ms, zero external crates).
/// Returns `(windows_hdr_active, max_luminance_nits, bits_per_color)`.
fn query_hdr_display() -> (bool, u32, u32) {
    use std::ffi::c_void;

    #[repr(C)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    #[repr(C)]
    struct DxgiOutputDesc1 {
        device_name: [u16; 32],
        desktop_coordinates: [i32; 4],
        attached_to_desktop: i32,
        rotation: u32,
        monitor: *mut c_void,
        bits_per_color: u32,
        color_space: u32,
        red_primary: [f32; 2],
        green_primary: [f32; 2],
        blue_primary: [f32; 2],
        white_point: [f32; 2],
        min_luminance: f32,
        max_luminance: f32,
        max_full_frame_luminance: f32,
    }

    #[link(name = "dxgi")]
    unsafe extern "system" {
        fn CreateDXGIFactory1(riid: *const Guid, pp_factory: *mut *mut c_void) -> i32;
    }

    // IID_IDXGIFactory1: {770aae78-f26f-4dba-a829-253c83d1b387}
    const IID_FACTORY1: Guid = Guid {
        data1: 0x770a_ae78,
        data2: 0xf26f,
        data3: 0x4dba,
        data4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
    };
    // IID_IDXGIOutput6: {068346e8-aaec-4b84-add7-137f513f77a1}
    const IID_OUTPUT6: Guid = Guid {
        data1: 0x0683_46e8,
        data2: 0xaaec,
        data3: 0x4b84,
        data4: [0xad, 0xd7, 0x13, 0x7f, 0x51, 0x3f, 0x77, 0xa1],
    };
    const DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020: u32 = 12;

    unsafe fn vtbl_fn(obj: *mut c_void, index: usize) -> *const c_void {
        unsafe {
            let vtbl = *(obj as *const *const *const c_void);
            *vtbl.add(index)
        }
    }
    unsafe fn release(obj: *mut c_void) {
        if !obj.is_null() {
            unsafe {
                let f: unsafe extern "system" fn(*mut c_void) -> u32 =
                    std::mem::transmute(vtbl_fn(obj, 2));
                let _ = f(obj);
            }
        }
    }

    let mut factory: *mut c_void = std::ptr::null_mut();
    let hr = unsafe { CreateDXGIFactory1(&IID_FACTORY1, &mut factory) };
    if hr < 0 || factory.is_null() {
        return (false, 0, 8);
    }

    let mut fallback: Option<(bool, u32, u32)> = None;
    let mut found_hdr: Option<(bool, u32, u32)> = None;

    unsafe {
        let enum_adapters1: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
            std::mem::transmute(vtbl_fn(factory, 12));
        for a in 0..8u32 {
            let mut adapter: *mut c_void = std::ptr::null_mut();
            if enum_adapters1(factory, a, &mut adapter) < 0 || adapter.is_null() {
                break;
            }
            let enum_outputs: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
                std::mem::transmute(vtbl_fn(adapter, 7));
            for o in 0..8u32 {
                let mut output: *mut c_void = std::ptr::null_mut();
                if enum_outputs(adapter, o, &mut output) < 0 || output.is_null() {
                    break;
                }
                let qi: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32 =
                    std::mem::transmute(vtbl_fn(output, 0));
                let mut out6: *mut c_void = std::ptr::null_mut();
                if qi(output, &IID_OUTPUT6, &mut out6) >= 0 && !out6.is_null() {
                    let get_desc1: unsafe extern "system" fn(*mut c_void, *mut DxgiOutputDesc1) -> i32 =
                        std::mem::transmute(vtbl_fn(out6, 18));
                    let mut desc: DxgiOutputDesc1 = std::mem::zeroed();
                    if get_desc1(out6, &mut desc) >= 0 {
                        let is_hdr = desc.color_space == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
                        let max_nits = if desc.max_luminance.is_finite() && desc.max_luminance >= 100.0 {
                            desc.max_luminance.round() as u32
                        } else {
                            0
                        };
                        let bpc = desc.bits_per_color.clamp(8, 16);
                        if fallback.is_none() {
                            fallback = Some((is_hdr, max_nits, bpc));
                        }
                        if is_hdr && found_hdr.is_none() {
                            found_hdr = Some((true, max_nits, bpc));
                        }
                    }
                    release(out6);
                }
                release(output);
            }
            release(adapter);
        }
        release(factory);
    }

    found_hdr.or(fallback).unwrap_or((false, 0, 8))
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
    let cpu_name = query_cpu_name();
    let cpu_threads = std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(8);
    let (ram_total_gb, ram_speed_mt, ram_type) = query_ram_profile();
    let (monitor_width, monitor_height, monitor_hz) = query_primary_monitor();
    let (hdr_active, hdr_max_nits, hdr_bits_per_color) = query_hdr_display();

    let mut profile = build_profile_from_spec(HardwareRawSpec {
        gpu_name,
        vram_total_mb,
        cpu_name,
        cpu_threads,
        ram_total_gb,
        ram_speed_mt,
        ram_type,
        monitor_width,
        monitor_height,
        monitor_hz,
        is_amd_edition: cfg!(feature = "amd-edition"),
    });
    profile.hdr_active = hdr_active;
    profile.hdr_max_nits = hdr_max_nits;
    profile.hdr_bits_per_color = hdr_bits_per_color;
    profile
}

/// Pure dynamic hardware-evaluation engine (zero hardcoded PC presets).
/// Works for any arbitrary CPU × GPU × VRAM × RAM(MT/s) × Monitor combination.
pub fn build_profile_from_spec(spec: HardwareRawSpec) -> HardwareProfile {
    let HardwareRawSpec {
        gpu_name,
        vram_total_mb,
        cpu_name,
        cpu_threads,
        ram_total_gb,
        ram_speed_mt,
        ram_type,
        monitor_width,
        monitor_height,
        monitor_hz,
        is_amd_edition,
    } = spec;

    let gpu_vendor = classify_vendor(&gpu_name);
    let nvidia_arch = classify_nvidia_arch(&gpu_name, &gpu_vendor);
    let vram_gb = ((vram_total_mb as f64) / 1024.0).round().max(1.0) as u32;
    let (cpu_arch, cpu_arch_label) = classify_cpu_arch(&cpu_name, cpu_threads);

    let amd_arch = detect_amd_arch(&gpu_name, &gpu_vendor);
    let up_gpu = gpu_name.to_ascii_uppercase();
    let supports_dlss = !is_amd_edition && gpu_vendor == "nvidia" && up_gpu.contains("RTX");
    let supports_dlss_fg = !is_amd_edition && is_rtx_40_or_50(&gpu_name);
    let supports_mfg_unlocker =
        !is_amd_edition && gpu_vendor == "nvidia" && matches!(nvidia_arch.as_str(), "turing" | "ampere");
    let supports_reflex = !is_amd_edition && gpu_vendor == "nvidia";
    let supports_fsr_fg = gpu_vendor == "amd" || gpu_vendor == "nvidia" || gpu_vendor == "intel";
    let supports_hw_rt = supports_hardware_rt(&gpu_name, &gpu_vendor);
    let is_intel_arc = gpu_vendor == "intel" && up_gpu.contains("ARC");
    let rec_rt = if supports_hw_rt
        && vram_gb >= 10
        && nvidia_arch != "turing"
        && amd_arch != "rdna2"
        && (!is_intel_arc || vram_gb >= 12)
    {
        "hardware".to_string()
    } else {
        "off".to_string()
    };

    let rec_upscaler = if is_amd_edition {
        "fsr".to_string()
    } else if supports_dlss {
        "dlss".to_string()
    } else if is_intel_arc {
        "xess".to_string()
    } else {
        "fsr".to_string()
    };

    let rec_frame_generator = if is_amd_edition {
        // vodka-rdna v1.4.1-pre.3+: XeSS 2x FG is cleaner while driving on AMD; FSR remains 1-click selectable
        "xess".to_string()
    } else if supports_dlss_fg {
        "dlss".to_string()
    } else if is_intel_arc {
        "xess".to_string()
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

    // Joint GPU (NVIDIA/AMD) x CPU Architecture x RAM Speed (MT/s) tuning matrix
    let slow_or_tight_ram = (ram_speed_mt > 0 && ram_speed_mt < 4400) || ram_total_gb <= 16;
    let fast_ddr5 = ram_speed_mt >= 5200 && ram_total_gb >= 32;
    let strong_cpu = matches!(cpu_arch.as_str(), "x3d" | "zen5");
    let weak_cpu = matches!(cpu_arch.as_str(), "entry") || (cpu_arch == "mid_modern" && cpu_threads <= 12);

    let rec_draw_scale = if vram_gb <= 8 || weak_cpu {
        "70%".to_string()
    } else if strong_cpu && fast_ddr5 && vram_gb >= 12 {
        "85%".to_string()
    } else if slow_or_tight_ram {
        "75%".to_string()
    } else {
        "80%".to_string()
    };

    let rec_density = if weak_cpu || ram_total_gb <= 16 {
        "60%".to_string()
    } else if slow_or_tight_ram {
        "70%".to_string()
    } else if strong_cpu && fast_ddr5 {
        "85%".to_string()
    } else {
        "75%".to_string()
    };

    let rec_tex_stream = if vram_gb <= 8 || ram_total_gb <= 16 || (ram_speed_mt > 0 && ram_speed_mt <= 3600 && vram_gb <= 12) {
        "low".to_string()
    } else if vram_gb >= 16 && fast_ddr5 {
        "high".to_string()
    } else {
        "medium".to_string()
    };

    let rec_audio_cores = if cpu_arch == "intel_hybrid" {
        "fast".to_string()
    } else {
        String::new()
    };

    let ram_desc = if ram_speed_mt > 0 {
        format!("{ram_total_gb}G {ram_type} {ram_speed_mt} MT/s")
    } else {
        format!("{ram_total_gb}G 内存")
    };
    let nv_label = match nvidia_arch.as_str() {
        "blackwell" => "RTX 50 (Blackwell)",
        "ada" => "RTX 40 (Ada)",
        "ampere" => "RTX 30 (Ampere)",
        "turing" => "RTX 20 (Turing)",
        "gtx" => "GTX 老架构",
        _ => "",
    };
    let tuning_summary = if cpu_arch == "intel_hybrid" {
        format!(
            "已按【{nv_label} × {cpu_arch_label} × {ram_desc}】联合算档：音频锁大核防爆音、视距 {rec_draw_scale}、密度 {rec_density}、流式材质 {rec_tex_stream}"
        )
    } else if strong_cpu && fast_ddr5 {
        format!(
            "已按【{nv_label} × {cpu_arch_label} × {ram_desc}】旗舰带宽联合算档：释放高视距 {rec_draw_scale} + 高密度 {rec_density} + 5 线程真异步"
        )
    } else if slow_or_tight_ram || weak_cpu {
        format!(
            "已按【{cpu_arch_label} × {ram_desc}】减压联合算档：收紧视距 {rec_draw_scale}、密度 {rec_density}、流式 {rec_tex_stream} 消除内存/处理器瓶颈"
        )
    } else {
        format!(
            "已按【{cpu_arch_label} × {ram_desc}】均衡算档：视距 {rec_draw_scale}、密度 {rec_density}、{rec_subrender_async} 线程真异步"
        )
    };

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

    let mut profile = HardwareProfile {
        gpu_name,
        gpu_vendor,
        nvidia_arch,
        vram_total_mb,
        vram_gb,
        cpu_name,
        cpu_threads,
        cpu_arch,
        cpu_arch_label,
        ram_total_gb,
        ram_speed_mt,
        ram_type,
        monitor_width,
        monitor_height,
        monitor_hz,
        hdr_active: false,
        hdr_max_nits: 0,
        hdr_bits_per_color: 8,
        supports_dlss,
        supports_dlss_fg,
        supports_mfg_unlocker,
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
        rec_draw_scale,
        rec_density,
        rec_tex_stream,
        rec_audio_cores,
        tuning_summary,
        rec_preset_id,
        rec_preset_reason,
        tier_badge,
        env_rules: BTreeMap::new(),
        option_rules: BTreeMap::new(),
        troubleshoot_guide: Vec::new(),
        preset_estimates: BTreeMap::new(),
    };
    compute_dynamic_rules(&mut profile);
    profile.preset_estimates = compute_preset_estimates(&profile);
    profile
}

fn compute_dynamic_rules(hw: &mut HardwareProfile) {
    let up_gpu = hw.gpu_name.to_ascii_uppercase();
    let is_amd = hw.is_amd_edition || hw.gpu_vendor == "amd";
    let is_intel = !hw.is_amd_edition && hw.gpu_vendor == "intel";
    let is_nv = !hw.is_amd_edition && hw.gpu_vendor == "nvidia";
    let is_rx7900 = is_amd && up_gpu.contains("7900");
    let is_blackwell = is_nv && hw.nvidia_arch == "blackwell";
    let is_ada_or_bw = is_nv && matches!(hw.nvidia_arch.as_str(), "blackwell" | "ada");
    let is_rtx_20_30 = hw.supports_mfg_unlocker;
    let is_gtx = is_nv && hw.nvidia_arch == "gtx";
    let fast_ddr5 = hw.ram_speed_mt >= 5200 && hw.ram_total_gb >= 32;
    let tight_ram = hw.ram_total_gb <= 16 || (hw.ram_speed_mt > 0 && hw.ram_speed_mt < 4400);
    let strong_cpu = matches!(hw.cpu_arch.as_str(), "x3d" | "zen5" | "zen4");
    let is_hybrid = hw.cpu_arch == "intel_hybrid";
    let low_threads = hw.cpu_threads <= 8;

    fn push_env<R: Into<String>>(
        map: &mut BTreeMap<String, EnvRule>,
        k: &str,
        status: &str,
        auto_val: &str,
        badge: &str,
        reason: R,
        on_issue: &str,
    ) {
        map.insert(
            k.to_string(),
            EnvRule {
                status: status.to_string(),
                auto_value: auto_val.to_string(),
                badge: badge.to_string(),
                reason: reason.into(),
                on_issue: on_issue.to_string(),
            },
        );
    }
    let mut env_map = BTreeMap::<String, EnvRule>::new();
    macro_rules! add_env {
        ($k:expr, $st:expr, $av:expr, $b:expr, $r:expr, $i:expr $(,)?) => {
            push_env(&mut env_map, $k, $st, $av, $b, $r, $i)
        };
    }

    // 1. LARP_RECORD_PRIORITY
    if low_threads {
        add_env!(
            "LARP_RECORD_PRIORITY",
            "warn",
            "",
            "不建议（≤8线程）",
            format!("当前处理器仅 {} 线程，提权录制线程易抢占音频与磁盘加载线程导致爆音/加载卡顿。", hw.cpu_threads),
            "若出现爆音、贴图慢加载或操作延迟 → 立即关闭此项。",
        );
    } else if is_amd || is_hybrid || hw.cpu_arch == "mid_modern" {
        add_env!(
            "LARP_RECORD_PRIORITY",
            "rec",
            "1",
            "本机自动匹配",
            if is_hybrid {
                format!("识别到 {}，自动开启录制提权可防止 Windows 把渲染线程丢进小核（E-Core）引发掉帧。", hw.cpu_arch_label)
            } else {
                format!("当前 {} ({} 线程)，自动开启可减少绘制提交等待、拉稳 1% Low。", hw.cpu_arch_label, hw.cpu_threads)
            },
            "若后台直播/录屏变卡 → 关闭此项即可恢复系统调度均衡。",
        );
    } else {
        add_env!(
            "LARP_RECORD_PRIORITY",
            "ok",
            "",
            "可选进阶",
            format!("当前 {} 全大核性能充裕，通常无需提权；高速飙车掉 1% Low 时可按需开启。", hw.cpu_arch_label),
            "若录屏软件掉帧或音频偶发卡顿 → 关闭此项。",
        );
    }

    // 2. LARP_AMD_GLASS_PREPASS
    if is_amd {
        add_env!(
            "LARP_AMD_GLASS_PREPASS",
            "warn",
            "",
            "留空自动跳过防卡死",
            "A卡（RDNA）留空即自动跳过易致卡死的玻璃预通道；仅在排查透明材质异常时手动勾选强开。",
            "若勾选后在车窗/玻璃场景卡死或驱动超时 → 立刻取消勾选恢复自动跳过。",
        );
    } else {
        add_env!(
            "LARP_AMD_GLASS_PREPASS",
            "block",
            "",
            "本机禁选（仅A卡）",
            format!("当前显卡为 {}（非 AMD 显卡），此开关仅用于 AMD RDNA 驱动避坑，已禁止勾选。", hw.gpu_name),
            "无需操作。",
        );
    }

    // 3a. LARP_ASYNC_CLOSE (v0.7.7 native async D3D12 command-list Close worker — cuts thin_wait_ms hitches)
    if hw.cpu_threads >= 12 {
        add_env!(
            "LARP_ASYNC_CLOSE",
            "rec",
            "1",
            "v0.7.7 降卡顿推荐",
            format!("当前处理器 {} 线程充裕，开启 v0.7.7 原生异步关指令列表可将 D3D12 Close() 卸载至后台线程，削平高速开车尖峰卡顿。", hw.cpu_threads),
            "若极少数旧驱动出现异常退出 → 取消勾选即可切回主线程同步关闭。",
        );
    } else if hw.cpu_threads >= 8 {
        add_env!(
            "LARP_ASYNC_CLOSE",
            "ok",
            "",
            "多核可选提稳",
            "8 线程处理器可按需开启，若后台同时开录屏/直播建议保持关闭。",
            "若音频卡顿或掉帧 → 关闭此项。",
        );
    } else {
        add_env!(
            "LARP_ASYNC_CLOSE",
            "warn",
            "",
            "不建议（≤6线程）",
            format!("当前仅 {} 线程，额外后台关闭线程会与主录制争抢核心，建议保持关闭。", hw.cpu_threads),
            "保持关闭即可。",
        );
    }

    // 3b. LARP_CBV_SCRATCH_REUSE (v0.7.7 #2469 CBV scratch revalidation)
    if is_gtx {
        add_env!(
            "LARP_CBV_SCRATCH_REUSE",
            "block",
            "",
            "本机禁选（GTX老架构）",
            "GTX 10/16 架构保守跳过实验性 CBV 缓存复用，避免驱动兼容异常。",
            "无需操作。",
        );
    } else if hw.vram_gb >= 10 && !low_threads {
        add_env!(
            "LARP_CBV_SCRATCH_REUSE",
            "rec",
            "1",
            "v0.7.7 复用提速",
            "开启 v0.7.7 常量缓冲草稿复用（#2469），减少万级绘制路口下的重复常量上传开销。",
            "若偶发贴图/光影闪烁 → 取消勾选即可。",
        );
    } else {
        add_env!(
            "LARP_CBV_SCRATCH_REUSE",
            "ok",
            "",
            "v0.7.7 可选优化",
            "减少高绘制量场景常量缓冲重复提交，可按需开启。",
            "若出现画面闪烁 → 取消勾选。",
        );
    }

    // 3c. LARP_ALIAS_SHARE (v0.7.7 opt-in AMD RDNA tiled aliasing VRAM saver)
    if is_amd && hw.vram_gb <= 12 {
        add_env!(
            "LARP_ALIAS_SHARE",
            "ok",
            "",
            "A卡 8~12G 省显存",
            format!("v0.7.7 新增 A 卡专属平铺别名复用（当前 {}G 显存），显存吃紧时勾选可显著降低峰值占用。", hw.vram_gb),
            "若个别街区贴图闪烁 → 取消勾选恢复默认独立堆。",
        );
    } else if is_amd {
        add_env!(
            "LARP_ALIAS_SHARE",
            "warn",
            "",
            "A卡大显存无需开",
            format!("当前 A 卡拥有 {}G 充裕显存，默认独立堆最稳，一般无需开启别名复用。", hw.vram_gb),
            "保持关闭即可。",
        );
    } else {
        add_env!(
            "LARP_ALIAS_SHARE",
            "block",
            "",
            "本机禁选（仅A卡）",
            format!("当前显卡为 {}，平铺别名共享仅用于 AMD RDNA 显存优化，已禁止勾选。", hw.gpu_name),
            "无需操作。",
        );
    }

    // 4. LARP_HOST_FLOAT
    if !is_nv {
        add_env!(
            "LARP_HOST_FLOAT",
            "block",
            "",
            "本机禁选（仅N卡）",
            format!("当前显卡非 NVIDIA（{}），原生快速浮点指令仅适配 N 卡架构，强开会引发驱动崩溃，已禁选。", hw.gpu_name),
            "切勿强开；A/I 卡使用默认着色器路径最稳。",
        );
    } else if is_gtx {
        add_env!(
            "LARP_HOST_FLOAT",
            "block",
            "",
            "本机禁选（GTX老架构）",
            "GTX 10/16 老架构对原生快速浮点支持不完整，极易触发 DXGI Device Removed，已禁止勾选。",
            "若曾手动开启导致闪退，请点击「一键清零」。",
        );
    } else if is_ada_or_bw && hw.vram_gb >= 10 {
        add_env!(
            "LARP_HOST_FLOAT",
            "rec",
            "1",
            "本机自动匹配",
            format!("识别到 {} ({}G)，自动启用原生快速浮点可稳定提帧且已验证兼容新驱动。", hw.gpu_name, hw.vram_gb),
            "若遇到显卡驱动重置（Device Removed）或画面噪点 → 第一时间关闭此项。",
        );
    } else {
        add_env!(
            "LARP_HOST_FLOAT",
            "ok",
            "",
            "N卡可选提帧",
            format!("当前 {} ({}G) 可尝试开启提帧，但老驱动或 8G 显存卡建议先跑稳再开。", hw.gpu_name, hw.vram_gb),
            "若闪退 / Device Removed → 立刻关闭此项并更新最新 N 卡驱动。",
        );
    }

    // 5. LARP_TEXTURE_AT_CACHE (CPU side lookup cache — safe on almost all >=12T or fast RAM)
    if hw.vram_gb <= 6 && hw.ram_total_gb <= 16 {
        add_env!(
            "LARP_TEXTURE_AT_CACHE",
            "ok",
            "",
            "可选（省CPU）",
            "16G 内存 + 6G 显存组合默认关闭以省内存；若 CPU 占用偏高可开启。",
            "若内存占用超 90% 引发卡顿 → 关闭此项释放系统内存。",
        );
    } else {
        add_env!(
            "LARP_TEXTURE_AT_CACHE",
            "rec",
            "1",
            "本机自动匹配",
            format!("{} + {}G 内存带宽充足，自动开启贴图查表缓存可显著降低高绘制量街区 CPU 录制耗时。", hw.cpu_arch_label, hw.ram_total_gb),
            "若出现极罕见贴图闪烁 → 关闭此项即可恢复。",
        );
    }

    // 6. LARP_UPLOAD_TAILS
    if hw.ram_total_gb >= 24 && !low_threads {
        add_env!(
            "LARP_UPLOAD_TAILS",
            "rec",
            "1",
            "本机自动匹配",
            format!("当前 {}G 内存 + {} 线程，自动复用上传尾区可减少高频堆分配、平滑 1% Low。", hw.ram_total_gb, hw.cpu_threads),
            "若遇流式加载异常或报错 → 关闭此项。",
        );
    } else {
        add_env!(
            "LARP_UPLOAD_TAILS",
            "ok",
            "",
            "可选进阶",
            "16G 内存或 ≤8 线程默认关闭保持保守内存占用，可按需测试。",
            "若出现内存吃紧/闪退 → 关闭此项。",
        );
    }

    // 7. LARP_STRIPED_SWEEP
    if !low_threads && hw.vram_gb >= 8 {
        add_env!(
            "LARP_STRIPED_SWEEP",
            "rec",
            "1",
            "本机自动匹配",
            format!("当前 {} 线程 + {}G 显存，自动分片清理描述符可明显压低高负载爆炸场景的帧时间尖峰。", hw.cpu_threads, hw.vram_gb),
            "若遇卡顿尖峰变多 → 关闭此项对比。",
        );
    } else {
        add_env!(
            "LARP_STRIPED_SWEEP",
            "ok",
            "",
            "可选进阶",
            "轻量线程/小显存默认不主动开启，避免额外线程切换开销。",
            "若帧时间抖动变大 → 关闭此项。",
        );
    }

    // 8. LARP_SHARPEN_RCAS_TILE
    if hw.vram_gb >= 10 && !is_gtx {
        add_env!(
            "LARP_SHARPEN_RCAS_TILE",
            "rec",
            "1",
            "本机自动匹配",
            format!("当前 {}G 显存，启用共享内存分块锐化配合 0.2 轻度锐化画面更清晰且开销极低。", hw.vram_gb),
            "若画面边缘过锐有白边 → 把「超分锐化」改为关闭并关掉此项。",
        );
    } else {
        add_env!(
            "LARP_SHARPEN_RCAS_TILE",
            "ok",
            "",
            "可选（需开锐化）",
            "小显存卡默认关闭以省下锐化池显存，需要清晰度时再开启。",
            "若显存吃紧 → 关闭此项与「超分锐化」。",
        );
    }

    // 9. LARP_SUN_TILE_PACK & 10. LARP_SHADOW_PAD_ELIDE (mild experimental GPU bandwidth savers)
    for (k, desc_ok) in [
        ("LARP_SUN_TILE_PACK", "紧凑打包太阳阴影分块降低带宽消耗（高显存新卡可尝试）。"),
        ("LARP_SHADOW_PAD_ELIDE", "消除冗余阴影填充拷贝省显存带宽（高显存新卡可尝试）。"),
    ] {
        if hw.vram_gb <= 6 || is_gtx {
            add_env!(
                k,
                "warn",
                "",
                "不建议（老卡/小显存）",
                format!("当前 {} ({}G) 容错较低，实验性阴影优化易引发阴影闪烁或驱动超时，不建议开启。", hw.gpu_name, hw.vram_gb),
                "若出现阴影破面、闪黑块或 Device Removed → 立刻关闭此项。",
            );
        } else {
            add_env!(
                k,
                "ok",
                "",
                "进阶实验·默认关",
                desc_ok.to_string(),
                "若阴影闪烁、条纹或驱动重置 → 立即关闭此项。",
            );
        }
    }

    // 11. VODKA_BATCH_DETILE & 12. VODKA_SCOPED_BARRIERS (high TDR sensitivity!)
    for (k, label_ok) in [
        ("VODKA_BATCH_DETILE", "贴图批量解块可缓解高速开车卡顿，但对驱动敏感；仅 RTX 40/50 12G+ 新驱动建议手动尝试。"),
        ("VODKA_SCOPED_BARRIERS", "精准收窄管线屏障可小幅提帧，但极易在旧驱动/小显存上触发 Device Removed。"),
    ] {
        if hw.vram_gb <= 6 || is_gtx || (is_amd && matches!(hw.amd_arch.as_str(), "legacy" | "rdna2")) {
            add_env!(
                k,
                "block",
                "",
                "本机禁选（易TDR崩）",
                format!("当前 {} ({}G) 开启此项极易触发 DXGI Device Removed / 驱动黑屏重启，已自动禁止勾选。", hw.gpu_name, hw.vram_gb),
                "保持禁用即可；遇到崩溃请用「一键防崩溃安全模式」。",
            );
        } else if hw.vram_gb <= 8 || is_amd {
            add_env!(
                k,
                "warn",
                "",
                "不建议（易触发TDR）",
                format!("当前 {} ({}G) 显存搬运或驱动屏障敏感度高，开启后容易在切换街区时 Device Removed。", hw.gpu_name, hw.vram_gb),
                "一旦出现闪退 / 驱动重启 / 贴图花屏 → 第一时间关闭此项！",
            );
        } else {
            add_env!(
                k,
                "ok",
                "",
                "高配进阶·默认关",
                label_ok.to_string(),
                "若出现 Device Removed、花屏或贴图错乱 → 第一时间关闭此项！",
            );
        }
    }

    // 13-15. Universal blacklist / high-harm items
    add_env!(
        "LARP_KEEP_GRAPHICS_PIPELINES",
        "warn",
        "",
        "全平台不建议",
        "会常驻全部基础管线导致启动编译时间翻倍且内存暴涨，实测几乎无帧数提升，不建议勾选。",
        "若启动变慢几倍或内存爆满 → 立即关闭此项。",
    );
    add_env!(
        "LARP_HEAP_DIRECT",
        "block",
        "",
        "全平台禁选（必掉帧）",
        "实测会让多核并行分片退化为单锁串行，显卡占用暴跌且帧率大幅下降，已全局禁止勾选。",
        "严禁开启。",
    );
    add_env!(
        "LARP_RT_FAST_TRACE",
        "block",
        "",
        "全平台禁选（破洞爆显存）",
        "强制全开会让底层光追加速结构显存暴涨，并引发明显光追阴影破洞与闪退，已全局禁止勾选。",
        "严禁开启；默认内核已安全启用顶层加速优化。",
    );

    // ==================== PER-OPTION RULES (画质与引擎红绿灯) ====================
    fn push_opt<R: Into<String>>(map: &mut BTreeMap<String, OptionRule>, k: &str, status: &str, reason: R) {
        map.insert(k.to_string(), OptionRule { status: status.to_string(), reason: reason.into() });
    }
    let mut opt_map = BTreeMap::<String, OptionRule>::new();
    macro_rules! add_opt {
        ($k:expr, $st:expr, $r:expr $(,)?) => {
            push_opt(&mut opt_map, $k, $st, $r)
        };
    }

    // Resolution
    add_opt!(&format!("resolution:{}", hw.rec_resolution), "rec", format!("匹配当前 {}×{} 显示器与 {}G 显存甜点", hw.monitor_width, hw.monitor_height, hw.vram_gb));
    if hw.vram_gb <= 6 {
        add_opt!("resolution:3840x2160", "block", format!("当前仅 {}G 显存，4K 必爆显存闪退", hw.vram_gb));
        add_opt!("resolution:3440x1440", "block", format!("当前仅 {}G 显存，带鱼屏极易爆显存", hw.vram_gb));
        add_opt!("resolution:2560x1440", "warn", format!("{}G 显存跑 2K 压力极大，建议保持 1080P", hw.vram_gb));
    } else if hw.vram_gb <= 8 {
        add_opt!("resolution:3840x2160", "block", "8G 显存开 4K 必然爆显存导致 Device Removed");
        add_opt!("resolution:3440x1440", "warn", "8G 显存跑带鱼屏需开性能档超分，否则易卡顿");
        if hw.rec_resolution != "2560x1440" {
            add_opt!("resolution:2560x1440", "warn", "8G 显存跑 2K 建议搭配平衡/性能档超分并收紧显存预算");
        }
    } else if hw.vram_gb <= 12 {
        add_opt!("resolution:3840x2160", "warn", "12G 显存跑 4K 需配合平衡/性能档超分并关光线重建");
    }

    // Console tier
    add_opt!("console:series-s", "rec", "轻量主机档位，帧数高且显存稳，全卡首选");
    if hw.vram_gb <= 8 {
        add_opt!("console:series-x", "block", format!("{}G 显存选高配主机档 (Series X) 极易爆显存闪退，已禁止", hw.vram_gb));
    } else if hw.vram_gb <= 12 {
        add_opt!("console:series-x", "warn", "12G 显存选 Series X 炸街时显存极易触顶掉帧，不建议");
    }

    // Upscaler
    add_opt!(&format!("upscaler:{}", hw.rec_upscaler), "rec", format!("最匹配当前 {} 显卡的超分引擎", hw.gpu_name));
    if !hw.supports_dlss {
        add_opt!(
            "upscaler:dlss",
            "block",
            if hw.is_amd_edition {
                "A卡专享版已彻底隔离 DLSS 防止 DXGI 钩子冲突"
            } else {
                "当前显卡无 RTX Tensor 核心，不支持英伟达 DLSS"
            },
        );
    }

    // Frame generation & generator
    if !is_blackwell {
        if is_rtx_20_30 {
            add_opt!("frame_generation:3x", "block", "RTX 20/30 需先勾选下方 MFGUnlocker 解锁插件并放置 mfg\\MFGUnlocker.dll");
            add_opt!("frame_generation:4x", "block", "RTX 20/30 需先勾选下方 MFGUnlocker 解锁插件并放置 mfg\\MFGUnlocker.dll");
        } else {
            add_opt!("frame_generation:3x", "block", "3 倍多帧生成仅限 RTX 50 (Blackwell) 显卡硬件支持");
            add_opt!("frame_generation:4x", "block", "4 倍多帧生成仅限 RTX 50 (Blackwell) 显卡硬件支持");
        }
    }
    if hw.vram_gb <= 6 {
        add_opt!("frame_generation:2x", "warn", "≤6G 显存开帧生成会额外占用约 800MB 显存，易触发爆显存");
    }
    add_opt!(&format!("frame_generator:{}", hw.rec_frame_generator), "rec", "当前显卡最佳倍帧引擎");
    if !hw.supports_dlss_fg {
        if is_rtx_20_30 {
            add_opt!("frame_generator:dlss", "block", "RTX 20/30 需先勾选下方 MFGUnlocker 解锁插件（或直接改用 FSR / XeSS）");
        } else {
            add_opt!("frame_generator:dlss", "block", "DLSS-G 硬件倍帧仅限 RTX 40 / 50 系列支持，请改用 FSR 或 XeSS");
        }
    }
    if is_rtx_20_30 {
        add_opt!("mfg_unlocker:on", "ok", "RTX 20/30 可选：需放置 mfg\\MFGUnlocker.dll，解锁非官方 DLSS 2x/3x/4x 帧生成");
    } else if is_ada_or_bw {
        add_opt!("mfg_unlocker:on", "block", "RTX 40/50 已原生硬件支持 DLSS 帧生成，无需第三方解锁插件");
    } else {
        add_opt!("mfg_unlocker:on", "block", "仅适用于 RTX 20/30 系列显卡");
    }

    // Reflex
    if !hw.supports_reflex {
        add_opt!("reflex:boost", "block", "Reflex 为 NVIDIA 显卡专属技术，非 N 卡不可选");
        add_opt!("reflex:on", "block", "Reflex 为 NVIDIA 显卡专属技术，非 N 卡不可选");
        add_opt!("reflex:off", "rec", "非 N 卡保持关闭，由允许撕裂控制低延迟");
    } else {
        add_opt!("reflex:on", "rec", "N 卡推荐：兼顾低延迟与帧生成兼容");
    }

    // Ray Reconstruction
    if !hw.supports_dlss || hw.vram_gb <= 8 {
        add_opt!("ray_reconstruction:on", "block", if !hw.supports_dlss { "光线重建仅限 RTX 显卡 + DLSS 开启" } else { "≤8G 显存开启光线重建额外吃 890MB 显存极易闪退" });
    } else {
        add_opt!("ray_reconstruction:on", "warn", "额外消耗约 5.5ms 帧时间 + 890MB 显存，实测不建议开启");
    }
    add_opt!("ray_reconstruction:off", "rec", "关闭可省 5.5ms 耗时与 890MB 显存");

    // Subrender workers
    add_opt!(&format!("subrender:{}", hw.rec_subrender_async), "rec", format!("{} 线程 CPU 最稳档位，解锁真异步计算", hw.cpu_threads));
    if low_threads {
        for w in 5..=8 {
            add_opt!(&format!("subrender:{w}"), "block", format!("当前 CPU 仅 {} 线程，设 {w} 个子渲染线程会饿死主线程导致严重卡死", hw.cpu_threads));
        }
    } else {
        for w in 6..=8 {
            add_opt!(&format!("subrender:{w}"), "warn", "超过 5 线程会导致内核强制关闭硬件异步计算，反而掉帧");
        }
    }

    // RT
    if !hw.supports_hw_rt || hw.vram_gb <= 6 {
        add_opt!("rt:hardware", "block", if !hw.supports_hw_rt { "当前显卡不支持硬件光线追踪 (DXR)" } else { "≤6G 显存开启硬件光追必爆显存/触发 Device Removed" });
        add_opt!("rt:off", "rec", "关闭光追保障流畅与不崩溃");
    } else if hw.vram_gb <= 8 || hw.nvidia_arch == "turing" || hw.amd_arch == "rdna2" {
        add_opt!("rt:hardware", "warn", format!("当前 {} ({}G) 开硬件光追帧数压力极大，不建议开启", hw.gpu_name, hw.vram_gb));
        add_opt!("rt:off", "rec", "建议关闭光追换取稳定流畅");
    } else {
        add_opt!("rt:hardware", "rec", "本机硬件光追能力充足，推荐开启");
    }

    // Async compute checkbox
    if is_gtx || hw.vram_gb <= 6 || (is_amd && hw.amd_arch == "legacy") {
        add_opt!("async_compute:on", "block", format!("当前 {} ({}G) 开启主机异步计算队列极易触发 Device Removed，已禁用", hw.gpu_name, hw.vram_gb));
    } else if hw.nvidia_arch == "turing" || (is_amd && hw.amd_arch == "rdna2") || (is_intel && hw.vram_gb <= 8) {
        add_opt!("async_compute:on", "warn", "此代架构/显存开启异步计算偶发驱动超时，若闪退请优先取消勾选");
    } else {
        add_opt!("async_compute:on", "rec", "推荐开启（配合 5 线程解锁真异步计算提帧）");
    }

    // ==================== TAILORED TROUBLESHOOTING GUIDE ====================
    let mut guide = Vec::new();
    guide.push(TroubleshootRule {
        symptom: "游戏闪退 / 黑屏 / 报错 Device Removed（驱动重置）".into(),
        close_first: if is_nv {
            "① 先关「精准管线屏障 / 贴图批量解块 / 原生快速浮点」→ ② 取消勾选「主机异步计算」→ ③ 若开着硬件光追，改为「关闭」".into()
        } else if is_amd {
            "① 先关「贴图批量解块 / 精准管线屏障」→ ② 确保「AMD 玻璃预通道」保持未勾选（自动跳过）→ ③ 取消勾选「主机异步计算」".into()
        } else {
            "① 清零全部实验环境变量 → ② 关闭「主机异步计算」与「硬件光追」".into()
        },
        open_or_set: if is_rx7900 {
            format!("v0.7.7 内核已原生合入 RDNA 玻璃/分片防挂死修复；若仍异常请将显存上限降到 {} 兆并点首页「防崩溃安全模式」或清空缓存（不删存档）。", hw.rec_safe_budget)
        } else {
            format!("将显存上限降到安全值 {} 兆（或直接点首页「防崩溃安全模式」），并点「清空缓存（不删存档）」后重启。", hw.rec_safe_budget)
        },
    });

    guide.push(TroubleshootRule {
        symptom: "高速开车卡顿 / 1% Low 帧骤降 / 声音爆音卡顿".into(),
        close_first: format!(
            "① 确保子渲染线程不超过 {}（6~8 线程会关闭真异步反而更卡）→ ② 关闭「常驻基础管线」与「树木细分」{}",
            hw.rec_subrender_async,
            if tight_ram { " → ③ 当前内存带宽/容量偏紧，勿开 90% 以上视距与密度" } else { "" }
        ),
        open_or_set: if is_hybrid {
            format!("保持「渲染录制提权 (LARP_RECORD_PRIORITY)」开启（本机已自动为 {} 注入音频锁大核 LARP_AUDIO_CORES=fast），视距设为 {}、密度设为 {}。", hw.cpu_arch_label, hw.rec_draw_scale, hw.rec_density)
        } else if strong_cpu && fast_ddr5 {
            format!("打开「贴图查表缓存 + 上传尾区复用 + 分片清理加速」，子渲染保持 {} 线程解锁真异步，视距 {} 即可兼顾画质与稳帧。", hw.rec_subrender_async, hw.rec_draw_scale)
        } else {
            format!("打开「贴图查表缓存」与「分片清理加速」，将视距降至 {}、人车密度降至 {} 缓解 CPU/内存压力。", hw.rec_draw_scale, hw.rec_density)
        },
    });

    guide.push(TroubleshootRule {
        symptom: "显存爆满 / 远景贴图变糊 / 进城帧数腰斩".into(),
        close_first: "① 务必关闭「光线重建 (RR)」（立省 890MB）→ ② 主机档位切回「轻量主机档 (Series S)」→ ③ 关闭「树木细分」与「超分锐化」".into(),
        open_or_set: format!(
            "将显存预算上限设为 {} 兆（若仍爆再降到 {} 兆），超分档位切到「平衡档」或「性能档」，分辨率用 {}。",
            hw.rec_card_budget, hw.rec_safe_budget, hw.rec_resolution
        ),
    });

    guide.push(TroubleshootRule {
        symptom: "操作有拖影 / 鼠标发飘 / 帧生成撕裂".into(),
        close_first: "① 若对延迟敏感，关闭「帧生成倍帧」改用原生稳 60 帧档 → ② 关闭「动态模糊」".into(),
        open_or_set: if hw.supports_reflex {
            "打开「允许屏幕撕裂 (allowTearing)」；不开帧生成时建议把 Reflex 设为「关闭 (off)」防止 60 帧拍频抖动，仅在开启 2x/3x/4x 帧生成时设为「标准开启 (on)」。".into()
        } else {
            "打开「允许屏幕撕裂 (allowTearing)」降低输入延迟；倍帧引擎优先选「XeSS」或「FSR」对比拖影表现。".into()
        },
    });

    hw.env_rules = env_map;
    hw.option_rules = opt_map;
    hw.troubleshoot_guide = guide;
}

/// Estimates relative GPU raster/RT throughput normalized to RTX 5070 12GB = 1.00
/// (anchored to verified v0.7.7 real-world benchmarks on RTX 5070 12G & RTX 3070 8G).
fn estimate_gpu_score(hw: &HardwareProfile) -> f32 {
    let g = hw.gpu_name.to_ascii_uppercase();
    // NVIDIA RTX 50 / 40 / 30 / 20 / GTX
    if g.contains("5090") { return 1.85; }
    if g.contains("4090") { return 1.65; }
    if g.contains("5080") { return 1.42; }
    if g.contains("4080") { return 1.30; }
    if g.contains("5070 TI") || g.contains("4070 TI") { return 1.18; }
    if g.contains("5070") || g.contains("4070 SUPER") { return 1.00; }
    if g.contains("3090") || g.contains("3080 TI") || g.contains("4070") { return 0.92; }
    if g.contains("3080") { return 0.85; }
    if g.contains("5060 TI") || g.contains("4060 TI") || g.contains("3070 TI") { return 0.78; }
    if g.contains("3070") { return 0.74; }
    if g.contains("5060") || g.contains("4060") || g.contains("3060 TI") { return 0.63; }
    if g.contains("3060") || g.contains("2080") { return 0.54; }
    if g.contains("2070") || g.contains("2060") { return 0.45; }
    if g.contains("3050") || g.contains("1660") || g.contains("1080") { return 0.35; }
    if g.contains("GTX") { return 0.28; }

    // AMD Radeon RX 9000 / 7000 / 6000
    if g.contains("7900 XTX") { return 1.22; }
    if g.contains("9070 XT") || g.contains("7900 XT") { return 1.12; }
    if g.contains("9070") || g.contains("7900 GRE") || g.contains("7800 XT") || g.contains("6950") || g.contains("6900") { return 0.96; }
    if g.contains("7700 XT") || g.contains("6800") { return 0.78; }
    if g.contains("6750") || g.contains("6700") || g.contains("7600 XT") { return 0.60; }
    if g.contains("7600") || g.contains("6650") || g.contains("6600") { return 0.46; }

    // Intel Arc B / A
    if g.contains("B580") { return 0.72; }
    if g.contains("A770") || g.contains("B570") { return 0.58; }
    if g.contains("A750") { return 0.48; }
    if g.contains("A580") || g.contains("A380") { return 0.36; }

    // Fallback by VRAM tier
    match hw.vram_gb {
        16.. => 1.10,
        12..=15 => 0.85,
        8..=11 => 0.62,
        _ => 0.40,
    }
}

fn compute_preset_estimates(hw: &HardwareProfile) -> BTreeMap<String, PresetEstimate> {
    let mut map = BTreeMap::new();
    let gpu = estimate_gpu_score(hw);
    let res_mult = match hw.rec_resolution.as_str() {
        "3840x2160" => 0.58_f32,
        "2560x1440" => 1.00_f32,
        _ => 1.38_f32, // 1080p
    };
    let (cpu_cap, cpu_scale) = match hw.cpu_arch.as_str() {
        "x3d" => (60.0_f32, 1.04_f32),
        "zen5" | "zen4" => (58.0, 1.00),
        "intel_hybrid" => (56.0, 0.96),
        "mid_modern" => (50.0, 0.86),
        _ => (40.0, 0.74),
    };
    let ram_scale = if hw.ram_speed_mt >= 5200 && hw.ram_total_gb >= 32 {
        1.03_f32
    } else if hw.ram_total_gb <= 16 || (hw.ram_speed_mt > 0 && hw.ram_speed_mt < 3600) {
        0.93_f32
    } else {
        1.00_f32
    };
    let is_low_vram = hw.vram_gb <= 8;
    let is_amd = hw.is_amd_edition || hw.gpu_vendor == "amd";
    let up_short = match hw.rec_upscaler.as_str() {
        "dlss" => "DLSS",
        "xess" => "XeSS",
        _ => "FSR",
    };
    let fg_short = match hw.rec_frame_generator.as_str() {
        "dlss" => "DLSS-G 2x",
        "xess" => "XeSS 2x",
        _ => "FSR 2x",
    };

    let clamp_pair = |raw_lo: f32, raw_hi: f32, cap: f32| -> (u32, u32) {
        let lo = raw_lo.clamp(16.0, cap).round() as u32;
        let hi = raw_hi.clamp(lo as f32 + 2.0, cap).round() as u32;
        (lo.min(cap as u32), hi.min(cap as u32))
    };

    // 1. native_rampage (100% Native, full draw/density on >=10G, 80% on <=8G; anchored to RTX 5070 1440p v0.7.7 = 31~40 FPS)
    let vram_pen_nat = if is_low_vram { 0.82 } else if hw.vram_gb >= 12 { 1.0 } else { 0.92 };
    let nat_base = 35.0 * gpu * res_mult * vram_pen_nat * ram_scale;
    let (nat_lo, nat_hi) = clamp_pair(nat_base * 0.86, (nat_base * 1.15).min(cpu_cap), 60.0);
    let nat_tight = is_low_vram || nat_lo < 26;
    let nat_rec = hw.rec_preset_id == "native_rampage";
    map.insert(
        "native_rampage".into(),
        PresetEstimate {
            id: "native_rampage".into(),
            est_fps_main: format!("{nat_lo} ~ {nat_hi}"),
            est_fps_sub: format!("FPS 预估（{} 原生）", hw.rec_resolution),
            badge_text: if nat_rec {
                "★ 本机最推荐".into()
            } else if nat_tight {
                "显存/算力偏紧".into()
            } else {
                "100% 原生画质".into()
            },
            badge_kind: if nat_rec { "rec" } else if nat_tight { "tight" } else { "ok" }.into(),
            desc: if nat_tight {
                format!("本机 {}G 显存/算力跑原生负载偏高，建议优先选「高清流畅」或「稳 60 帧」档。", hw.vram_gb)
            } else {
                "保留 100% 原生分辨率与满血植被细节，自动关闭 Reflex 消除拍频抖动。".into()
            },
            chips: vec![
                format!("{} 原生", hw.rec_resolution),
                format!("{} 线程异步", hw.rec_subrender_async),
                "关Reflex防抖".into(),
                format!("预算 {}M", hw.rec_card_budget),
            ],
            is_recommended: nat_rec,
        },
    );

    // 2. quality_55 (Quality upscaler + hardware draw_scale/density + async; anchored to RTX 5070 1440p v0.7.7 = 48~59, RTX 3070 1080p = 44~54)
    let q_gpu = 51.0 * gpu * res_mult * ram_scale;
    let q_eff = q_gpu.min(cpu_cap * cpu_scale);
    let (q_lo, q_hi) = clamp_pair(q_eff * 0.88, q_eff * 1.12, 60.0);
    let q_rec = hw.rec_preset_id == "quality_55";
    map.insert(
        "quality_55".into(),
        PresetEstimate {
            id: "quality_55".into(),
            est_fps_main: format!("{q_lo} ~ {q_hi}"),
            est_fps_sub: format!("FPS 预估（{} {}质量）", hw.rec_resolution, up_short),
            badge_text: if q_rec { "★ 本机最推荐".into() } else { "画质流畅均衡".into() },
            badge_kind: if q_rec { "rec" } else { "ok" }.into(),
            desc: format!("为本机匹配 {} 质量档 + {} 线程真异步 + 关 Reflex，清晰度与帧稳兼得。", up_short, hw.rec_subrender_async),
            chips: vec![
                format!("{} {}质量", hw.rec_resolution, up_short),
                format!("视距 {} · 密度 {}", hw.rec_draw_scale, hw.rec_density),
                format!("{} 线程异步", hw.rec_subrender_async),
                if is_amd { "RDNA隔离".into() } else { "关Reflex防抖".into() },
            ],
            is_recommended: q_rec,
        },
    );

    // 3. native_60 (Balanced upscaler + trimmed shadows/volumetrics + 0 FG latency; anchored to RTX 5070 = 56~60, RTX 3060/3070 1080p = 52~60)
    let n60_gpu = 60.0 * gpu * res_mult * ram_scale;
    let n60_eff = n60_gpu.min(cpu_cap * (cpu_scale + 0.04));
    let (n60_lo, n60_hi) = clamp_pair(n60_eff * 0.90, n60_eff * 1.10, 60.0);
    let n60_rec = hw.rec_preset_id == "native_60";
    map.insert(
        "native_60".into(),
        PresetEstimate {
            id: "native_60".into(),
            est_fps_main: format!("{n60_lo} ~ {n60_hi}"),
            est_fps_sub: format!("FPS 预估（{} 零插帧）", up_short),
            badge_text: if n60_rec { "★ 本机最推荐".into() } else { "稳帧零延迟".into() },
            badge_kind: if n60_rec { "rec" } else { "ok" }.into(),
            desc: format!("{} 平衡档 + 精简体积光/次级阴影，显存占用最低、操作最跟手。", up_short),
            chips: vec![
                format!("{} {}平衡", hw.rec_resolution, up_short),
                format!("{} 线程异步", hw.rec_subrender_async),
                if hw.rec_audio_cores == "fast" {
                    "音频锁大核".into()
                } else if is_low_vram {
                    format!("8G防爆 {}M", hw.rec_card_budget)
                } else {
                    "零插帧延迟".into()
                },
            ],
            is_recommended: n60_rec,
        },
    );

    // 4. fg2x_highhz (Quality/Balanced base x ~1.78 real FG 2x yield, capped at monitor Hz & 120 FPS)
    let fg_base = if is_low_vram { q_eff * 0.96 } else { q_eff * 0.92 };
    let fg_cap = (hw.monitor_hz as f32).clamp(60.0, 120.0);
    let (fg_lo, fg_hi) = clamp_pair(fg_base * 1.62, fg_base * 1.88, fg_cap);
    let fg_rec = hw.rec_preset_id == "fg2x_highhz";
    let low_hz = hw.monitor_hz < 90;
    map.insert(
        "fg2x_highhz".into(),
        PresetEstimate {
            id: "fg2x_highhz".into(),
            est_fps_main: format!("{fg_lo} ~ {fg_hi}"),
            est_fps_sub: format!("FPS 输出（{}）", fg_short),
            badge_text: if fg_rec {
                "★ 本机最推荐".into()
            } else if low_hz {
                "显示器 60Hz 收益有限".into()
            } else {
                "高刷倍帧丝滑".into()
            },
            badge_kind: if fg_rec { "rec" } else if low_hz { "warn" } else { "ok" }.into(),
            desc: if low_hz {
                format!("检测到显示器为 {}Hz，开启倍帧会额外增加延迟，一般更推荐「稳 60 帧」档。", hw.monitor_hz)
            } else {
                format!("{} 底座 + {} 输出，适配本机 {}Hz 高刷屏，自动联动防撕裂。", if is_low_vram { "平衡档" } else { "质量档" }, fg_short, hw.monitor_hz)
            },
            chips: vec![
                fg_short.into(),
                format!("{}Hz 屏幕适配", hw.monitor_hz),
                if hw.supports_reflex { "Reflex 自动开".into() } else { "自动防撕裂".into() },
            ],
            is_recommended: fg_rec,
        },
    );

    map
}

/// Dynamic hardware-matched safe env flags derived purely from `hw.env_rules` (no fixed PC table).
#[allow(dead_code)]
pub fn recommended_env_flags(hw: &HardwareProfile, enable_rcas: bool) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    for (k, r) in &hw.env_rules {
        if r.status == "rec" && !r.auto_value.is_empty() {
            if k == "LARP_SHARPEN_RCAS_TILE" && !enable_rcas {
                continue;
            }
            env.insert(k.clone(), r.auto_value.clone());
        }
    }
    env
}

/// Dynamic advanced turbo env flags: enables all `rec` + safe `ok` items, strictly excluding `block` and `warn`.
#[allow(dead_code)]
pub fn turbo_env_flags(hw: &HardwareProfile, enable_rcas: bool) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    for (k, r) in &hw.env_rules {
        if r.status == "block" || r.status == "warn" {
            continue;
        }
        if k == "LARP_SHARPEN_RCAS_TILE" && !enable_rcas {
            continue;
        }
        if r.status == "rec" || r.status == "ok" {
            let v = if r.auto_value.is_empty() { "1" } else { r.auto_value.as_str() };
            env.insert(k.clone(), v.to_string());
        }
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_hardware_reads_ram_and_joint_tuning() {
        let hw = detect_hardware();
        println!(
            "HW_VERIFY: gpu={} ({}) vram={}G | cpu={} ({}T, arch={}/{}) | ram={}G {} {}MT/s | res={} budget={} draw={} den={} tex={} audio={} | summary={}",
            hw.gpu_name,
            hw.nvidia_arch,
            hw.vram_gb,
            hw.cpu_name,
            hw.cpu_threads,
            hw.cpu_arch,
            hw.cpu_arch_label,
            hw.ram_total_gb,
            hw.ram_type,
            hw.ram_speed_mt,
            hw.rec_resolution,
            hw.rec_card_budget,
            hw.rec_draw_scale,
            hw.rec_density,
            hw.rec_tex_stream,
            hw.rec_audio_cores,
            hw.tuning_summary
        );
        assert!(hw.ram_total_gb >= 8, "RAM GB should be detected");
        assert!(hw.ram_speed_mt >= 1600, "SMBIOS RAM MT/s should be detected");
        assert!(!hw.cpu_arch.is_empty());
        assert!(!hw.tuning_summary.is_empty());
        assert!(!hw.env_rules.is_empty());
        assert!(!hw.option_rules.is_empty());
        assert!(!hw.troubleshoot_guide.is_empty());
    }

    #[test]
    fn dynamic_engine_adapts_to_arbitrary_pc_combinations() {
        // 1. Intel 13th-gen hybrid + RTX 4070 12G + 32G DDR5 5600
        let pc1 = build_profile_from_spec(HardwareRawSpec {
            gpu_name: "NVIDIA GeForce RTX 4070".into(),
            vram_total_mb: 12288,
            cpu_name: "13th Gen Intel(R) Core(TM) i5-13600KF".into(),
            cpu_threads: 20,
            ram_total_gb: 32,
            ram_speed_mt: 5600,
            ram_type: "DDR5".into(),
            monitor_width: 2560,
            monitor_height: 1440,
            monitor_hz: 165,
            is_amd_edition: false,
        });
        assert_eq!(pc1.rec_audio_cores, "fast");
        assert_eq!(pc1.env_rules["LARP_RECORD_PRIORITY"].status, "rec");
        assert_eq!(pc1.env_rules["LARP_HOST_FLOAT"].status, "rec");
        assert_eq!(pc1.env_rules["LARP_ASYNC_CLOSE"].status, "rec");
        assert_eq!(pc1.env_rules["LARP_CBV_SCRATCH_REUSE"].status, "rec");
        assert_eq!(pc1.env_rules["LARP_ALIAS_SHARE"].status, "block");
        assert_eq!(pc1.option_rules["frame_generation:3x"].status, "block");
        assert_eq!(pc1.preset_estimates.len(), 4);

        // 2. Old GTX 1660 Super 6G + 6-core 6-thread CPU + 16G DDR4 2666
        let pc2 = build_profile_from_spec(HardwareRawSpec {
            gpu_name: "NVIDIA GeForce GTX 1660 SUPER".into(),
            vram_total_mb: 6144,
            cpu_name: "Intel(R) Core(TM) i5-9400F CPU @ 2.90GHz".into(),
            cpu_threads: 6,
            ram_total_gb: 16,
            ram_speed_mt: 2666,
            ram_type: "DDR4".into(),
            monitor_width: 1920,
            monitor_height: 1080,
            monitor_hz: 60,
            is_amd_edition: false,
        });
        assert_eq!(pc2.rec_subrender_async, 4);
        assert_eq!(pc2.option_rules["upscaler:dlss"].status, "block");
        assert_eq!(pc2.option_rules["rt:hardware"].status, "block");
        assert_eq!(pc2.option_rules["async_compute:on"].status, "block");
        assert_eq!(pc2.option_rules["subrender:5"].status, "block");
        assert_eq!(pc2.env_rules["LARP_HOST_FLOAT"].status, "block");
        assert_eq!(pc2.env_rules["VODKA_SCOPED_BARRIERS"].status, "block");
        assert!(recommended_env_flags(&pc2, false).is_empty());

        // 3. AMD RX 7900 XTX 24G + 7800X3D + 32G DDR5 6000
        let pc3 = build_profile_from_spec(HardwareRawSpec {
            gpu_name: "AMD Radeon RX 7900 XTX".into(),
            vram_total_mb: 24576,
            cpu_name: "AMD Ryzen 7 7800X3D 8-Core Processor".into(),
            cpu_threads: 16,
            ram_total_gb: 32,
            ram_speed_mt: 6000,
            ram_type: "DDR5".into(),
            monitor_width: 3840,
            monitor_height: 2160,
            monitor_hz: 144,
            is_amd_edition: true,
        });
        assert_eq!(pc3.env_rules["LARP_ASYNC_CLOSE"].status, "rec");
        assert_eq!(pc3.env_rules["LARP_HOST_FLOAT"].status, "block");
        assert_eq!(pc3.option_rules["upscaler:dlss"].status, "block");
        assert_eq!(pc3.option_rules["reflex:on"].status, "block");
        let pc3_env = recommended_env_flags(&pc3, true);
        assert_eq!(pc3_env.get("LARP_ASYNC_CLOSE").map(String::as_str), Some("1"));
        assert!(!pc3_env.contains_key("LARP_HOST_FLOAT"));

        // 4. Mainstream 8G RTX 3060 Ti + R5 5600X + 16G DDR4 3600
        let pc4 = build_profile_from_spec(HardwareRawSpec {
            gpu_name: "NVIDIA GeForce RTX 3060 Ti".into(),
            vram_total_mb: 8192,
            cpu_name: "AMD Ryzen 5 5600X 6-Core Processor".into(),
            cpu_threads: 12,
            ram_total_gb: 16,
            ram_speed_mt: 3600,
            ram_type: "DDR4".into(),
            monitor_width: 2560,
            monitor_height: 1440,
            monitor_hz: 144,
            is_amd_edition: false,
        });
        assert_eq!(pc4.option_rules["console:series-x"].status, "block");
        assert_eq!(pc4.option_rules["resolution:3840x2160"].status, "block");
        assert_eq!(pc4.option_rules["frame_generator:dlss"].status, "block");
        assert_eq!(pc4.option_rules["ray_reconstruction:on"].status, "block");
        assert_eq!(pc4.option_rules["mfg_unlocker:on"].status, "ok");
        assert!(pc4.supports_mfg_unlocker);
        assert_eq!(pc4.rec_card_budget, 6144);
        assert_eq!(pc4.env_rules["VODKA_SCOPED_BARRIERS"].status, "warn");

        // 5. Intel Arc B580 12G + i5-13600KF + 32G DDR5 5600
        let pc5 = build_profile_from_spec(HardwareRawSpec {
            gpu_name: "Intel(R) Arc(TM) B580 Graphics".into(),
            vram_total_mb: 12288,
            cpu_name: "13th Gen Intel(R) Core(TM) i5-13600KF".into(),
            cpu_threads: 20,
            ram_total_gb: 32,
            ram_speed_mt: 5600,
            ram_type: "DDR5".into(),
            monitor_width: 2560,
            monitor_height: 1440,
            monitor_hz: 144,
            is_amd_edition: false,
        });
        assert_eq!(pc5.gpu_vendor, "intel");
        assert_eq!(pc5.rec_upscaler, "xess");
        assert_eq!(pc5.rec_frame_generator, "xess");
        assert!(!pc5.supports_mfg_unlocker);
        assert_eq!(pc5.option_rules["upscaler:dlss"].status, "block");
        assert_eq!(pc5.option_rules["frame_generator:dlss"].status, "block");
        assert_eq!(pc5.option_rules["reflex:on"].status, "block");
        assert_eq!(pc5.option_rules["mfg_unlocker:on"].status, "block");
        assert_eq!(pc5.env_rules["LARP_HOST_FLOAT"].status, "block");
        assert_eq!(pc5.env_rules["LARP_AMD_GLASS_PREPASS"].status, "block");
        assert!(!recommended_env_flags(&pc5, false).contains_key("LARP_HOST_FLOAT"));

        // 6. Intel Arc A750 8G: RT off, async warn, RR blocked, safe 6144 MB budget
        let pc6 = build_profile_from_spec(HardwareRawSpec {
            gpu_name: "Intel(R) Arc(TM) A750 Graphics".into(),
            vram_total_mb: 8192,
            cpu_name: "12th Gen Intel(R) Core(TM) i5-12400F".into(),
            cpu_threads: 12,
            ram_total_gb: 16,
            ram_speed_mt: 3200,
            ram_type: "DDR4".into(),
            monitor_width: 1920,
            monitor_height: 1080,
            monitor_hz: 144,
            is_amd_edition: false,
        });
        assert_eq!(pc6.rec_upscaler, "xess");
        assert_eq!(pc6.rec_frame_generator, "xess");
        assert_eq!(pc6.rec_rt, "off");
        assert_eq!(pc6.rec_card_budget, 6144);
        assert_eq!(pc6.option_rules["ray_reconstruction:on"].status, "block");
        assert_eq!(pc6.option_rules["async_compute:on"].status, "warn");
    }
}
