use crate::hardware::HardwareProfile;
use serde::Serialize;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use winreg::enums::*;
use winreg::RegKey;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize)]
pub struct HealthCheckItem {
    pub id: String,
    pub name: String,
    pub status: String, // "ok" | "warn" | "bad"
    pub detail: String,
    pub action: Option<String>,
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
    let exe = root.join("vodka.exe");
    let p_dir = cache_dir.join("pipelines");
    let s_dir = cache_dir.join("shaders");
    let d_dir = cache_dir.join("dstorage");

    let ((build_id, build_label), gpu, (power_plan, is_ultimate_power), p_bytes, s_bytes, d_bytes) =
        std::thread::scope(|s| {
            let h_id = s.spawn(|| read_vodka_build_id(&exe));
            let h_gpu = s.spawn(|| query_gpu_live(Some(hw)));
            let h_pwr = s.spawn(query_power_plan);
            let h_p = s.spawn(|| dir_size_bytes(&p_dir));
            let h_s = s.spawn(|| dir_size_bytes(&s_dir));
            let h_d = s.spawn(|| dir_size_bytes(&d_dir));
            (
                h_id.join().unwrap_or_default(),
                h_gpu.join().unwrap_or(None),
                h_pwr.join().unwrap_or_else(|_| ("未知".into(), false)),
                h_p.join().unwrap_or(0),
                h_s.join().unwrap_or(0),
                h_d.join().unwrap_or(0),
            )
        });

    let mut items = Vec::new();

    // 1. Core binary
    items.push(HealthCheckItem {
        id: "core".into(),
        name: "核心运行器 (vodka.exe)".into(),
        status: if exe.is_file() { "ok" } else { "bad" }.into(),
        detail: if exe.is_file() {
            format!("{build_label} · 标识 ({build_id})")
        } else {
            "未检测到核心运行器 (vodka.exe)".into()
        },
        action: None,
    });

    // 2. shader-replace
    let sr_dir = root.join("shader-replace");
    let sr_count = fs::read_dir(&sr_dir).map(|r| r.count()).unwrap_or(0);
    items.push(HealthCheckItem {
        id: "shaders".into(),
        name: "替换着色器包 (shader-replace)".into(),
        status: if sr_count >= 180 { "ok" } else if sr_count > 0 { "warn" } else { "bad" }.into(),
        detail: format!("已就绪 {sr_count} 个精简着色器文件"),
        action: None,
    });

    // 3. D3D12 Agility SDK
    let d3d = root.join("D3D12").join("D3D12Core.dll");
    items.push(HealthCheckItem {
        id: "d3d12".into(),
        name: "图形接口运行库 (D3D12Core.dll)".into(),
        status: if d3d.is_file() { "ok" } else { "bad" }.into(),
        detail: if d3d.is_file() {
            format!("图形核心库已就绪（{:.1} 兆）", d3d.metadata().map(|m| m.len() as f64 / 1e6).unwrap_or(0.0))
        } else {
            "缺失图形接口核心库 (D3D12Core.dll)".into()
        },
        action: None,
    });

    if hw.is_amd_edition || hw.gpu_vendor == "amd" {
        // 4. AMD FidelityFX FSR 3.1 / 4 & Frame Generation
        let fsr_loader = root.join("fsr").join("amd_fidelityfx_loader_dx12.dll").is_file();
        let fsr_up = root.join("fsr").join("amd_fidelityfx_upscaler_dx12.dll").is_file();
        let fsr_fg = root.join("fsr").join("amd_fidelityfx_framegeneration_dx12.dll").is_file();
        items.push(HealthCheckItem {
            id: "fsr_amd".into(),
            name: "AMD 专属超分与倍帧组件 (FSR 3.1 / FSR 4)".into(),
            status: if fsr_loader && fsr_up && fsr_fg { "ok" } else { "bad" }.into(),
            detail: format!(
                "加载器：{} · 超分：{} · 双倍帧生成：{}",
                if fsr_loader { "就绪" } else { "缺失" },
                if fsr_up { "就绪" } else { "缺失" },
                if fsr_fg { "就绪" } else { "缺失" }
            ),
            action: None,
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
            action: None,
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
            action: None,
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
            action: None,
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
                "缺少硬件帧生成运行库，无法开启硬件倍帧".into()
            },
            action: None,
        });

        // 6. FSR / XeSS / SDL3
        let fsr_ok = root.join("fsr").join("amd_fidelityfx_loader_dx12.dll").is_file();
        let xess_ok = root.join("xess").join("libxess.dll").is_file();
        let sdl_ok = root.join("SDL3.dll").is_file();
        items.push(HealthCheckItem {
            id: "extras".into(),
            name: "通用超分与手柄驱动 (FSR / XeSS / SDL3)".into(),
            status: if sdl_ok { "ok" } else { "warn" }.into(),
            detail: format!(
                "通用超分：{} · 英特尔超分：{} · 手柄接口：{}",
                if fsr_ok { "就绪" } else { "未装" },
                if xess_ok { "就绪" } else { "未装" },
                if sdl_ok { "就绪" } else { "缺失" }
            ),
            action: None,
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
    });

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
