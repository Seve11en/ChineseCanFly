use crate::hardware::HardwareProfile;
use crate::updater::{GITHUB_REPO, deploy_v077_shaders_to};
use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread;
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const USER_AGENT: &str = concat!(
    "User-Agent: ChineseCanFly-Launcher/",
    env!("CARGO_PKG_VERSION")
);
const GH_MIRRORS: &[&str] = crate::updater::GH_MIRRORS;

#[derive(Debug, Clone, Serialize)]
pub struct RuntimeProgress {
    pub target: String,
    pub phase: String, // "scan" | "download" | "extract" | "done" | "error"
    pub percent: u8,
    pub downloaded_mb: f64,
    pub total_mb: f64,
    pub speed_mb_s: f64,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuntimeComponentStatus {
    pub id: String,
    pub name: String,
    pub installed: bool,
    pub required_for_gpu: bool,
    pub size_mb: f64,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Dlss5PrereqStatus {
    pub is_nvidia_gpu: bool,
    pub active_engine: String,
    pub active_engine_supports_dlss5: bool,
    pub has_dlss5_nr_dll: bool,
    pub dlss5_nr_size_mb: f64,
    pub has_dlss_base_dll: bool,
    pub driver_version: String,
    pub driver_meets_610_88: Option<bool>,
    pub all_ready: bool,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuntimeOverview {
    pub components: Vec<RuntimeComponentStatus>,
    pub missing_base_ids: Vec<String>,
    pub base_all_ready: bool,
    pub dlss5: Dlss5PrereqStatus,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeployOutcome {
    pub deployed_items: Vec<String>,
    pub source: String,
    pub message: String,
    pub overview: RuntimeOverview,
}

/// Parse NVIDIA driver version strings such as `"610.88"` or `"595.71"` into `(major, minor)`.
pub fn parse_driver_ver(s: &str) -> Option<(u32, u32)> {
    let cleaned = s.trim();
    let mut parts = cleaned.split('.');
    let major: u32 = parts.next()?.trim().parse().ok()?;
    let minor_raw = parts.next().unwrap_or("0").trim();
    let minor_digits: String = minor_raw.chars().take_while(|c| c.is_ascii_digit()).collect();
    let minor: u32 = if minor_digits.is_empty() {
        0
    } else {
        minor_digits.parse().ok()?
    };
    Some((major, minor))
}

fn query_nvidia_driver_version() -> String {
    let Ok(out) = Command::new("nvidia-smi")
        .args(["--query-gpu=driver_version", "--format=csv,noheader,nounits"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return String::new();
    };
    if !out.status.success() {
        return String::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string()
}

fn file_mb(p: &Path) -> f64 {
    let len = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    (len as f64 / (1024.0 * 1024.0) * 100.0).round() / 100.0
}

fn dir_mb(dir: &Path) -> f64 {
    fn walk(d: &Path) -> u64 {
        let mut s = 0u64;
        if let Ok(rd) = fs::read_dir(d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    s += walk(&p);
                } else if let Ok(m) = e.metadata() {
                    s += m.len();
                }
            }
        }
        s
    }
    (walk(dir) as f64 / (1024.0 * 1024.0) * 100.0).round() / 100.0
}

pub fn find_vodka_shader_replace_dir(root: &Path) -> PathBuf {
    let installed = crate::engines::list_installed_versions(root, crate::engines::ENGINE_VODKA, "");
    if let Some(first) = installed.first() {
        if let Some(parent) = Path::new(&first.exe_path).parent() {
            return parent.join("shader-replace");
        }
    }
    let root_sr = root.join("shader-replace");
    if root_sr.is_dir() {
        return root_sr;
    }
    root.join("engines")
        .join(crate::engines::ENGINE_VODKA)
        .join("v0.7.7")
        .join("shader-replace")
}

pub fn count_shader_replace_files(root: &Path) -> usize {
    let mut best = 0usize;
    let vodka_sr = find_vodka_shader_replace_dir(root);
    for cand in [vodka_sr, root.join("shader-replace")] {
        if let Ok(rd) = fs::read_dir(&cand) {
            let cnt = rd
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().ends_with(".dxil"))
                .count();
            if cnt > best {
                best = cnt;
            }
        }
    }
    best
}

pub fn inspect_runtime_overview(
    root: &Path,
    hw: &HardwareProfile,
    active_engine: &str,
    active_engine_supports_dlss5: bool,
) -> RuntimeOverview {
    let is_nvidia = hw.gpu_vendor == "nvidia";
    let is_amd = hw.gpu_vendor == "amd" || hw.is_amd_edition;

    let d3d_ok = root.join("D3D12").join("D3D12Core.dll").is_file();
    let dlss_ok = root.join("dlss").join("nvngx_dlss.dll").is_file();
    let sl_ok = root.join("streamline").join("sl.interposer.dll").is_file()
        && root.join("streamline").join("nvngx_dlssg.dll").is_file();
    let fsr_ok = root.join("fsr").join("amd_fidelityfx_loader_dx12.dll").is_file()
        && root.join("fsr").join("amd_fidelityfx_upscaler_dx12.dll").is_file()
        && root.join("fsr").join("amd_fidelityfx_framegeneration_dx12.dll").is_file();
    let xess_ok = root.join("xess").join("libxess.dll").is_file();
    let sdl_ok = root.join("SDL3.dll").is_file();
    let sr_count = count_shader_replace_files(root);
    let sr_ok = sr_count >= 170;

    let dlss5_path = if root.join("dlss-nr-compat").join("nvngx_dlssnr.dll").is_file() {
        Some(root.join("dlss-nr-compat").join("nvngx_dlssnr.dll"))
    } else if root.join("nvngx_dlssnr.dll").is_file() {
        Some(root.join("nvngx_dlssnr.dll"))
    } else {
        None
    };
    let has_dlss5_nr_dll = dlss5_path.is_some();
    let dlss5_nr_size_mb = dlss5_path.as_deref().map(file_mb).unwrap_or(0.0);

    let components = vec![
        RuntimeComponentStatus {
            id: "d3d12".into(),
            name: "DirectX 12 Agility SDK (D3D12Core.dll)".into(),
            installed: d3d_ok,
            required_for_gpu: true,
            size_mb: dir_mb(&root.join("D3D12")),
            detail: if d3d_ok { "已就绪".into() } else { "缺失 D3D12Core.dll".into() },
        },
        RuntimeComponentStatus {
            id: "dlss".into(),
            name: "NVIDIA DLSS 超分与光线重建库 (dlss/)".into(),
            installed: dlss_ok,
            required_for_gpu: is_nvidia,
            size_mb: dir_mb(&root.join("dlss")),
            detail: if dlss_ok { "已就绪".into() } else { "缺失 nvngx_dlss.dll".into() },
        },
        RuntimeComponentStatus {
            id: "streamline".into(),
            name: "NVIDIA Streamline 硬件帧生成 (streamline/)".into(),
            installed: sl_ok,
            required_for_gpu: is_nvidia,
            size_mb: dir_mb(&root.join("streamline")),
            detail: if sl_ok { "已就绪".into() } else { "缺失 sl.interposer.dll / nvngx_dlssg.dll".into() },
        },
        RuntimeComponentStatus {
            id: "fsr".into(),
            name: "AMD FidelityFX FSR 3.1 / 4 与倍帧库 (fsr/)".into(),
            installed: fsr_ok,
            required_for_gpu: is_amd || !is_nvidia,
            size_mb: dir_mb(&root.join("fsr")),
            detail: if fsr_ok { "已就绪".into() } else { "缺失 FSR 超分或倍帧库".into() },
        },
        RuntimeComponentStatus {
            id: "xess".into(),
            name: "Intel XeSS 2 跨卡超分与倍帧库 (xess/)".into(),
            installed: xess_ok,
            required_for_gpu: !is_nvidia && !is_amd,
            size_mb: dir_mb(&root.join("xess")),
            detail: if xess_ok { "已就绪".into() } else { "缺失 libxess.dll".into() },
        },
        RuntimeComponentStatus {
            id: "sdl3".into(),
            name: "SDL3 手柄驱动与键鼠默认配置 (SDL3.dll)".into(),
            installed: sdl_ok,
            required_for_gpu: true,
            size_mb: file_mb(&root.join("SDL3.dll")),
            detail: if sdl_ok { "已就绪".into() } else { "缺失 SDL3.dll".into() },
        },
        RuntimeComponentStatus {
            id: "shader_replace".into(),
            name: "VODKA v0.7.7 隔离替换着色器包（离线内置）".into(),
            installed: sr_ok,
            required_for_gpu: false,
            size_mb: dir_mb(&find_vodka_shader_replace_dir(root)),
            detail: if sr_ok {
                format!("已就绪 {sr_count} 个 .dxil")
            } else {
                format!("当前仅 {sr_count} 个，可离线秒速补齐 183 个")
            },
        },
        RuntimeComponentStatus {
            id: "dlss5_nr".into(),
            name: "DLSS 5 神经渲染核心模型 (dlss-nr-compat/nvngx_dlssnr.dll)".into(),
            installed: has_dlss5_nr_dll,
            required_for_gpu: false,
            size_mb: dlss5_nr_size_mb,
            detail: if has_dlss5_nr_dll {
                format!("已就绪 ({dlss5_nr_size_mb:.1} MB)")
            } else {
                "未部署（开启 DLSS 5 神经渲染必备）".into()
            },
        },
    ];

    let mut missing_base_ids: Vec<String> = Vec::new();
    for c in &components {
        if c.id == "dlss5_nr" {
            continue;
        }
        if !c.installed && (c.required_for_gpu || matches!(c.id.as_str(), "d3d12" | "sdl3" | "fsr" | "xess")) {
            missing_base_ids.push(c.id.clone());
        }
    }
    let base_all_ready = missing_base_ids.is_empty();

    let driver_version = if is_nvidia {
        query_nvidia_driver_version()
    } else {
        String::new()
    };
    let driver_meets_610_88 = parse_driver_ver(&driver_version).map(|v| v >= (610, 88));
    let all_ready = is_nvidia && has_dlss5_nr_dll && dlss_ok && active_engine_supports_dlss5;

    let summary = if !is_nvidia {
        "非 NVIDIA 显卡不支持 DLSS 5 神经渲染，建议保持关闭".into()
    } else if !has_dlss5_nr_dll {
        "缺失 dlss-nr-compat\\nvngx_dlssnr.dll，点击「一键下载部署」或「导入本地文件」即可补齐".into()
    } else if !dlss_ok {
        "已检测到 nvngx_dlssnr.dll，但缺失 dlss\\nvngx_dlss.dll 基础库，点击一键补齐即可".into()
    } else if !active_engine_supports_dlss5 {
        "DLSS 5 前置文件已全部就绪！当前启动项（如 LARP 或旧版内核）未开启 DLSS 5，请切换至自研 CCF 2.0 或 VODKA 启动项".into()
    } else if driver_meets_610_88 == Some(false) {
        format!(
            "前置文件已就绪（当前驱动 {driver_version}，官方建议 ≥610.88 以发挥完整 DLSS 5 神经渲染）"
        )
    } else {
        "DLSS 5 前置组件、基础 DLSS 库与当前启动项均已就绪！".into()
    };

    RuntimeOverview {
        components,
        missing_base_ids,
        base_all_ready,
        dlss5: Dlss5PrereqStatus {
            is_nvidia_gpu: is_nvidia,
            active_engine: active_engine.to_string(),
            active_engine_supports_dlss5,
            has_dlss5_nr_dll,
            dlss5_nr_size_mb,
            has_dlss_base_dll: dlss_ok,
            driver_version,
            driver_meets_610_88,
            all_ready,
            summary,
        },
    }
}

fn verify_pe_file(path: &Path, min_bytes: u64) -> Result<(), String> {
    let meta = fs::metadata(path).map_err(|e| format!("无法读取文件信息: {e}"))?;
    if meta.len() < min_bytes {
        return Err(format!(
            "文件体积异常（仅 {} 字节，预期至少 {} 字节），已拒绝部署",
            meta.len(),
            min_bytes
        ));
    }
    let mut f = fs::File::open(path).map_err(|e| format!("打开文件校验失败: {e}"))?;
    let mut magic = [0u8; 2];
    f.read_exact(&mut magic)
        .map_err(|e| format!("读取 PE 文件头失败: {e}"))?;
    if &magic != b"MZ" {
        return Err("文件头校验失败（不是有效的 Windows DLL/PE 二进制文件）".into());
    }
    Ok(())
}

fn copy_dir_files_only(src: &Path, dst: &Path) -> Result<usize, String> {
    fs::create_dir_all(dst).map_err(|e| format!("创建目录失败 {}: {e}", dst.display()))?;
    let mut copied = 0usize;
    let rd = fs::read_dir(src).map_err(|e| format!("读取目录失败 {}: {e}", src.display()))?;
    for e in rd.flatten() {
        let from = e.path();
        let to = dst.join(e.file_name());
        if from.is_dir() {
            copied += copy_dir_files_only(&from, &to)?;
        } else if from.is_file() {
            fs::copy(&from, &to).map_err(|err| format!("复制 {} 失败: {err}", to.display()))?;
            copied += 1;
        }
    }
    Ok(copied)
}

/// Normalize target request into a concrete list of component IDs to deploy.
fn expand_target_ids(target: &str, missing_base: &[String]) -> Vec<String> {
    match target.trim().to_ascii_lowercase().as_str() {
        "dlss5" | "dlss5_nr" => vec!["dlss5_nr".into(), "dlss".into()],
        "all_missing" | "missing" => {
            if missing_base.is_empty() {
                vec![
                    "d3d12".into(),
                    "dlss".into(),
                    "streamline".into(),
                    "fsr".into(),
                    "xess".into(),
                    "sdl3".into(),
                ]
            } else {
                missing_base.to_vec()
            }
        }
        "all" | "runtime_all" => vec![
            "d3d12".into(),
            "dlss".into(),
            "streamline".into(),
            "fsr".into(),
            "xess".into(),
            "sdl3".into(),
            "shader_replace".into(),
        ],
        other => vec![other.to_string()],
    }
}

/// Search sibling directories, game_dir parent, and NVIDIA NGX folders for existing runtime files.
fn find_local_candidate_roots(root: &Path, game_dir: &Path) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let canon_root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut push_unique = |p: PathBuf| {
        if !p.is_dir() {
            return;
        }
        let cp = fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
        if cp == canon_root {
            return;
        }
        if !roots.iter().any(|x| x == &cp) {
            roots.push(cp);
        }
    };

    // 1. Sibling directories of launcher root (e.g. previous version folder)
    if let Some(parent) = root.parent() {
        if let Ok(rd) = fs::read_dir(parent) {
            for e in rd.flatten().take(40) {
                let p = e.path();
                if p.is_dir() {
                    push_unique(p);
                }
            }
        }
    }
    // 2. game_dir and its parent siblings
    if game_dir.is_dir() {
        push_unique(game_dir.to_path_buf());
        if let Some(gp) = game_dir.parent() {
            push_unique(gp.to_path_buf());
            if let Ok(rd) = fs::read_dir(gp) {
                for e in rd.flatten().take(30) {
                    let p = e.path();
                    if p.is_dir() {
                        push_unique(p);
                    }
                }
            }
        }
    }
    roots
}

fn find_local_nvngx_dlssnr_in_nvidia_cache() -> Option<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(pd) = std::env::var("ProgramData") {
        dirs.push(PathBuf::from(pd).join("NVIDIA").join("NGX").join("models"));
    }
    dirs.push(PathBuf::from(r"C:\Program Files\NVIDIA Corporation\NGX"));

    fn search(dir: &Path, depth: u8) -> Option<PathBuf> {
        if depth == 0 {
            return None;
        }
        let rd = fs::read_dir(dir).ok()?;
        for e in rd.flatten().take(120) {
            let p = e.path();
            if p.is_file() {
                if e.file_name().to_string_lossy().eq_ignore_ascii_case("nvngx_dlssnr.dll")
                    && verify_pe_file(&p, 10_000_000).is_ok()
                {
                    return Some(p);
                }
            } else if p.is_dir() {
                if let Some(hit) = search(&p, depth - 1) {
                    return Some(hit);
                }
            }
        }
        None
    }

    for d in dirs {
        if d.is_dir() {
            if let Some(hit) = search(&d, 4) {
                return Some(hit);
            }
        }
    }
    None
}

fn try_deploy_component_from_local_root(root: &Path, cand: &Path, comp_id: &str) -> Result<bool, String> {
    match comp_id {
        "d3d12" => {
            let src = cand.join("D3D12");
            if src.join("D3D12Core.dll").is_file() && verify_pe_file(&src.join("D3D12Core.dll"), 100_000).is_ok() {
                copy_dir_files_only(&src, &root.join("D3D12"))?;
                return Ok(true);
            }
        }
        "dlss" => {
            let src = cand.join("dlss");
            if src.join("nvngx_dlss.dll").is_file() && verify_pe_file(&src.join("nvngx_dlss.dll"), 1_000_000).is_ok() {
                copy_dir_files_only(&src, &root.join("dlss"))?;
                return Ok(true);
            }
        }
        "streamline" => {
            let src = cand.join("streamline");
            if src.join("sl.interposer.dll").is_file() && src.join("nvngx_dlssg.dll").is_file() {
                copy_dir_files_only(&src, &root.join("streamline"))?;
                return Ok(true);
            }
        }
        "fsr" => {
            let src = cand.join("fsr");
            if src.join("amd_fidelityfx_loader_dx12.dll").is_file()
                && src.join("amd_fidelityfx_upscaler_dx12.dll").is_file()
            {
                copy_dir_files_only(&src, &root.join("fsr"))?;
                return Ok(true);
            }
        }
        "xess" => {
            let src = cand.join("xess");
            if src.join("libxess.dll").is_file() && verify_pe_file(&src.join("libxess.dll"), 1_000_000).is_ok() {
                copy_dir_files_only(&src, &root.join("xess"))?;
                return Ok(true);
            }
        }
        "sdl3" => {
            let src = cand.join("SDL3.dll");
            if src.is_file() && verify_pe_file(&src, 100_000).is_ok() {
                fs::copy(&src, root.join("SDL3.dll")).map_err(|e| format!("复制 SDL3.dll 失败: {e}"))?;
                if cand.join("locales").is_dir() && !root.join("locales").join("zh-CN.json").is_file() {
                    let _ = copy_dir_files_only(&cand.join("locales"), &root.join("locales"));
                }
                if !root.join("bindings.ini").is_file() {
                    let _ = crate::bindings::apply_bindings_preset(root, "vodka");
                }
                return Ok(true);
            }
        }
        "dlss5_nr" => {
            for rel in [cand.join("dlss-nr-compat").join("nvngx_dlssnr.dll"), cand.join("nvngx_dlssnr.dll")] {
                if rel.is_file() && verify_pe_file(&rel, 10_000_000).is_ok() {
                    let dst_dir = root.join("dlss-nr-compat");
                    fs::create_dir_all(&dst_dir).map_err(|e| format!("创建 dlss-nr-compat 失败: {e}"))?;
                    fs::copy(&rel, dst_dir.join("nvngx_dlssnr.dll"))
                        .map_err(|e| format!("复制 nvngx_dlssnr.dll 失败: {e}"))?;
                    return Ok(true);
                }
            }
        }
        _ => {}
    }
    Ok(false)
}

fn curl_get_text(url: &str, timeout_secs: u32) -> Result<String, String> {
    let out = Command::new("curl.exe")
        .args([
            "-fsSL",
            "--connect-timeout",
            "8",
            "--max-time",
            &timeout_secs.to_string(),
            "-H",
            USER_AGENT,
            "-H",
            "Accept: application/vnd.github+json",
            url,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("调用 curl.exe 失败: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "HTTP 请求失败 (code={})",
            out.status.code().unwrap_or(-1)
        ));
    }
    String::from_utf8(out.stdout).map_err(|e| format!("响应编码无效: {e}"))
}

struct RemoteAssetCandidate {
    name: String,
    url: String,
    size_bytes: u64,
    priority: u8,
}

fn resolve_remote_asset(want_dlss5: bool) -> Result<RemoteAssetCandidate, String> {
    let api_url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases?per_page=15");
    let mut candidates: Vec<RemoteAssetCandidate> = Vec::new();

    if let Ok(raw) = curl_get_text(&api_url, 12) {
        if let Ok(Value::Array(releases)) = serde_json::from_str::<Value>(&raw) {
            for rel in releases {
                if rel.get("draft").and_then(|v| v.as_bool()).unwrap_or(false) {
                    continue;
                }
                if let Some(assets) = rel.get("assets").and_then(|v| v.as_array()) {
                    for a in assets {
                        let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("");
                        let url = a
                            .get("browser_download_url")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        let size = a.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                        let low = name.to_ascii_lowercase();
                        if url.is_empty() || !low.ends_with(".zip") {
                            continue;
                        }
                        if low.contains("launcheronly") || low.contains("source") || low.contains("ccfkernel") || low.contains("kernelupdate") {
                            continue;
                        }
                        if want_dlss5 {
                            if low.contains("dlss5") || low.contains("dlss-nr") || low.contains("dlssnr") {
                                candidates.push(RemoteAssetCandidate {
                                    name: name.to_string(),
                                    url: url.to_string(),
                                    size_bytes: size,
                                    priority: 0,
                                });
                            } else if size > 250_000_000 {
                                candidates.push(RemoteAssetCandidate {
                                    name: name.to_string(),
                                    url: url.to_string(),
                                    size_bytes: size,
                                    priority: 2,
                                });
                            }
                        } else if low.contains("runtimepack") || low.contains("runtime-pack") || low.contains("runtimes") {
                            candidates.push(RemoteAssetCandidate {
                                name: name.to_string(),
                                url: url.to_string(),
                                size_bytes: size,
                                priority: 0,
                            });
                        } else if size > 250_000_000 {
                            candidates.push(RemoteAssetCandidate {
                                name: name.to_string(),
                                url: url.to_string(),
                                size_bytes: size,
                                priority: 2,
                            });
                        }
                    }
                }
            }
        }
    }

    // Fallback: mirrored update-manifest.json if GitHub API is unreachable in mainland China
    if candidates.is_empty() {
        let manifest_url =
            format!("https://raw.githubusercontent.com/{GITHUB_REPO}/main/update-manifest.json");
        for mirror in GH_MIRRORS {
            let u = format!("{mirror}{manifest_url}");
            if let Ok(raw) = curl_get_text(&u, 10) {
                if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                    if let Some(ch) = v.get("universal") {
                        let key = if want_dlss5 { "dlss5_nr_zip_url" } else { "runtime_pack_zip_url" };
                        if let Some(dl) = ch.get(key).and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
                            candidates.push(RemoteAssetCandidate {
                                name: key.to_string(),
                                url: dl.to_string(),
                                size_bytes: 0,
                                priority: 1,
                            });
                            break;
                        }
                        if let Some(dl) = ch.get("full_zip_url").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
                            candidates.push(RemoteAssetCandidate {
                                name: "full_release.zip".to_string(),
                                url: dl.to_string(),
                                size_bytes: 430_000_000,
                                priority: 3,
                            });
                            break;
                        }
                    }
                }
            }
        }
    }

    candidates.sort_by_key(|c| c.priority);
    candidates.into_iter().next().ok_or_else(|| {
        "未能连接到 GitHub 发布源（国内网络波动时可点击「导入本地文件/压缩包」，直接选用夸克网盘完整包或单独 DLL 一键部署）".into()
    })
}

fn download_with_progress<F>(
    target: &str,
    asset: &RemoteAssetCandidate,
    dest: &Path,
    emit: &F,
) -> Result<String, String>
where
    F: Fn(RuntimeProgress) + Send + Sync,
{
    if let Some(p) = dest.parent() {
        let _ = fs::create_dir_all(p);
    }
    let total_mb = if asset.size_bytes > 0 {
        asset.size_bytes as f64 / (1024.0 * 1024.0)
    } else {
        0.0
    };
    let mut last_err = String::new();
    emit(RuntimeProgress {
        target: target.to_string(),
        phase: "download".into(),
        percent: 1,
        downloaded_mb: 0.0,
        total_mb: (total_mb * 10.0).round() / 10.0,
        speed_mb_s: 0.0,
        detail: "正在并发测速 6 个加速节点，自动优选本机最快通道...".into(),
    });
    let mirrors = crate::updater::race_github_mirrors(&asset.url);

    for (mirror, mirror_label) in mirrors {
        let try_url = format!("{mirror}{}", asset.url);
        let _ = fs::remove_file(dest);

        emit(RuntimeProgress {
            target: target.to_string(),
            phase: "download".into(),
            percent: 2,
            downloaded_mb: 0.0,
            total_mb: (total_mb * 10.0).round() / 10.0,
            speed_mb_s: 0.0,
            detail: format!("已优选【{mirror_label}】，正在高速下载 {} ...", asset.name),
        });

        let mut child = match Command::new("curl.exe")
            .args([
                "-fSL",
                "--connect-timeout",
                "8",
                "--speed-limit",
                crate::updater::SLOW_SPEED_LIMIT_BPS,
                "--speed-time",
                crate::updater::SLOW_SPEED_TIME_SECS,
                "--max-time",
                "900",
                "-H",
                USER_AGENT,
                "-o",
                &dest.to_string_lossy(),
                &try_url,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                last_err = format!("启动 curl.exe 失败: {e}");
                continue;
            }
        };

        let done_flag = Arc::new(AtomicBool::new(false));
        let start = Instant::now();
        let mut last_bytes = 0u64;
        let mut last_tick = Instant::now();

        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    done_flag.store(true, Ordering::Relaxed);
                    if status.success()
                        && dest.is_file()
                        && fs::metadata(dest).map(|m| m.len()).unwrap_or(0) > 100_000
                    {
                        if crate::updater::verify_zip_archive(dest).is_ok() {
                            return Ok(mirror_label.to_string());
                        }
                        let _ = fs::remove_file(dest);
                        last_err = format!("{mirror_label} 返回了残缺或非 ZIP 文件，已自动切换下一节点");
                        break;
                    }
                    let mut err_buf = String::new();
                    if let Some(mut se) = child.stderr.take() {
                        let _ = se.read_to_string(&mut err_buf);
                    }
                    let _ = fs::remove_file(dest);
                    last_err = format!(
                        "code={} {}",
                        status.code().unwrap_or(-1),
                        err_buf.trim().lines().last().unwrap_or("")
                    );
                    break;
                }
                Ok(None) => {
                    let cur_bytes = fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
                    let dt = last_tick.elapsed().as_secs_f64().max(0.1);
                    let spd = if cur_bytes >= last_bytes {
                        ((cur_bytes - last_bytes) as f64 / (1024.0 * 1024.0)) / dt
                    } else {
                        0.0
                    };
                    if start.elapsed() > Duration::from_millis(250) {
                        last_bytes = cur_bytes;
                        last_tick = Instant::now();
                    }
                    let dl_mb = cur_bytes as f64 / (1024.0 * 1024.0);
                    let pct = if asset.size_bytes > 0 {
                        ((cur_bytes as f64 / asset.size_bytes as f64) * 86.0).clamp(3.0, 88.0) as u8
                    } else {
                        25
                    };
                    emit(RuntimeProgress {
                        target: target.to_string(),
                        phase: "download".into(),
                        percent: pct,
                        downloaded_mb: (dl_mb * 10.0).round() / 10.0,
                        total_mb: (total_mb * 10.0).round() / 10.0,
                        speed_mb_s: (spd * 10.0).round() / 10.0,
                        detail: if total_mb > 0.0 {
                            format!(
                                "正在通过【{mirror_label}】下载 {}：{:.1} / {:.1} MB（{:.1} MB/s）",
                                asset.name, dl_mb, total_mb, spd
                            )
                        } else {
                            format!(
                                "正在通过【{mirror_label}】下载 {}：已下载 {:.1} MB（{:.1} MB/s）",
                                asset.name, dl_mb, spd
                            )
                        },
                    });
                    thread::sleep(Duration::from_millis(400));
                }
                Err(e) => {
                    last_err = format!("等待下载进程失败: {e}");
                    let _ = child.kill();
                    let _ = fs::remove_file(dest);
                    break;
                }
            }
        }
    }

    Err(format!(
        "所有在线节点下载均失败（{last_err}）。可改用夸克网盘下载完整包后点击「导入本地文件/压缩包」一键部署"
    ))
}

/// Selectively extract ONLY requested runtime components from any ZIP archive (full release zip,
/// RuntimePack.zip, DLSS5-NR.zip, etc.) without ever touching saves, mods, configs, or engines.
pub fn extract_selected_runtimes_from_zip(
    zip_path: &Path,
    root: &Path,
    comp_ids: &[String],
) -> Result<Vec<String>, String> {
    if !zip_path.is_file() {
        return Err("压缩包文件不存在".into());
    }
    let mut want_dirs: Vec<&str> = Vec::new();
    let mut want_sdl3 = false;
    let mut want_bindings = false;
    for id in comp_ids {
        match id.as_str() {
            "d3d12" => want_dirs.push("D3D12"),
            "dlss" => want_dirs.push("dlss"),
            "streamline" => want_dirs.push("streamline"),
            "fsr" => want_dirs.push("fsr"),
            "xess" => want_dirs.push("xess"),
            "dlss5_nr" => want_dirs.push("dlss-nr-compat"),
            "sdl3" => {
                want_sdl3 = true;
                want_dirs.push("locales");
                if !root.join("bindings.ini").is_file() {
                    want_bindings = true;
                }
            }
            _ => {}
        }
    }
    if want_dirs.is_empty() && !want_sdl3 {
        return Ok(Vec::new());
    }

    crate::updater::verify_zip_archive(zip_path)?;
    let f = fs::File::open(zip_path).map_err(|e| format!("打开压缩包失败: {e}"))?;
    let mut archive = zip::ZipArchive::new(f)
        .map_err(|e| format!("解析压缩包失败: {e}"))?;
    let mut count = 0usize;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("读取压缩包条目 #{i} 失败: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let norm = entry.name().replace('\\', "/");
        let norm = norm.trim_start_matches('/');
        if norm.is_empty() || norm.contains("..") {
            continue;
        }
        let parts: Vec<&str> = norm.split('/').filter(|s| !s.is_empty()).collect();
        if parts.is_empty() {
            continue;
        }

        let mut rel: Option<PathBuf> = None;
        for (idx, seg) in parts.iter().enumerate() {
            if seg.eq_ignore_ascii_case("engines")
                || seg.eq_ignore_ascii_case("mods")
                || seg.eq_ignore_ascii_case("data")
                || seg.eq_ignore_ascii_case("cache")
                || seg.eq_ignore_ascii_case("logs")
            {
                rel = None;
                break;
            }
            if idx + 1 < parts.len() && want_dirs.iter().any(|wd| seg.eq_ignore_ascii_case(wd)) {
                let mut pb = PathBuf::new();
                for p in &parts[idx..] {
                    pb.push(p);
                }
                rel = Some(pb);
                break;
            }
        }
        if rel.is_none() {
            let under_protected = parts.iter().any(|seg| {
                seg.eq_ignore_ascii_case("engines")
                    || seg.eq_ignore_ascii_case("mods")
                    || seg.eq_ignore_ascii_case("data")
            });
            let leaf = parts[parts.len() - 1];
            if want_sdl3 && leaf.eq_ignore_ascii_case("SDL3.dll") && !under_protected {
                rel = Some(PathBuf::from("SDL3.dll"));
            } else if want_bindings && leaf.eq_ignore_ascii_case("bindings.ini") && !under_protected {
                rel = Some(PathBuf::from("bindings.ini"));
            } else if want_dirs.contains(&"dlss-nr-compat")
                && leaf.eq_ignore_ascii_case("nvngx_dlssnr.dll")
            {
                rel = Some(PathBuf::from("dlss-nr-compat").join("nvngx_dlssnr.dll"));
            }
        }

        if let Some(rel_pb) = rel {
            let dst = root.join(rel_pb);
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("创建目标目录失败 {}: {e}", parent.display()))?;
            }
            if dst.is_file() {
                if let Ok(m) = fs::metadata(&dst) {
                    let mut perms = m.permissions();
                    if perms.readonly() {
                        perms.set_readonly(false);
                        let _ = fs::set_permissions(&dst, perms);
                    }
                }
            }
            let mut out_file = fs::File::create(&dst)
                .map_err(|e| format!("写入运行库文件失败 {}: {e}", dst.display()))?;
            std::io::copy(&mut entry, &mut out_file)
                .map_err(|e| format!("解压运行库文件失败 {}: {e}", dst.display()))?;
            count += 1;
        }
    }

    if count == 0 {
        return Err("所选压缩包中未找到目标运行库或 DLSS 5 文件".into());
    }

    // Verify extracted critical binaries & report deployed labels
    let mut deployed = Vec::new();
    for id in comp_ids {
        match id.as_str() {
            "d3d12" if root.join("D3D12").join("D3D12Core.dll").is_file() => {
                verify_pe_file(&root.join("D3D12").join("D3D12Core.dll"), 100_000)?;
                deployed.push("D3D12 Agility SDK".into());
            }
            "dlss" if root.join("dlss").join("nvngx_dlss.dll").is_file() => {
                verify_pe_file(&root.join("dlss").join("nvngx_dlss.dll"), 1_000_000)?;
                deployed.push("NVIDIA DLSS".into());
            }
            "streamline"
                if root.join("streamline").join("sl.interposer.dll").is_file()
                    && root.join("streamline").join("nvngx_dlssg.dll").is_file() =>
            {
                deployed.push("Streamline DLSS-G".into());
            }
            "fsr" if root.join("fsr").join("amd_fidelityfx_loader_dx12.dll").is_file() => {
                deployed.push("AMD FSR 3.1/4".into());
            }
            "xess" if root.join("xess").join("libxess.dll").is_file() => {
                deployed.push("Intel XeSS 2".into());
            }
            "sdl3" if root.join("SDL3.dll").is_file() => {
                verify_pe_file(&root.join("SDL3.dll"), 100_000)?;
                if !root.join("bindings.ini").is_file() {
                    let _ = crate::bindings::apply_bindings_preset(root, "vodka");
                }
                deployed.push("SDL3 与默认键位".into());
            }
            "dlss5_nr" if root.join("dlss-nr-compat").join("nvngx_dlssnr.dll").is_file() => {
                verify_pe_file(&root.join("dlss-nr-compat").join("nvngx_dlssnr.dll"), 10_000_000)?;
                deployed.push("DLSS 5 神经渲染核心 (nvngx_dlssnr.dll)".into());
            }
            _ => {}
        }
    }
    Ok(deployed)
}

/// One-click deploy for missing runtime libraries or DLSS 5 prerequisites:
/// Tier 0: Offline built-in assets (`shader-replace` 183 shaders, `bindings.ini`)
/// Tier 1: Local PC fast copy from sibling/existing folders or NVIDIA NGX cache
/// Tier 2: Mirror-accelerated download from GitHub Releases (`RuntimePack` / `DLSS5-NR` / full fallback)
pub fn deploy_runtime_one_click<F>(
    root: &Path,
    game_dir: &Path,
    hw: &HardwareProfile,
    active_engine: &str,
    active_engine_supports_dlss5: bool,
    target: &str,
    emit: F,
) -> Result<DeployOutcome, String>
where
    F: Fn(RuntimeProgress) + Send + Sync,
{
    let pre = inspect_runtime_overview(root, hw, active_engine, active_engine_supports_dlss5);
    let wanted = expand_target_ids(target, &pre.missing_base_ids);
    let mut deployed_items: Vec<String> = Vec::new();
    let mut remaining: Vec<String> = Vec::new();
    let mut used_sources: Vec<String> = Vec::new();

    emit(RuntimeProgress {
        target: target.to_string(),
        phase: "scan".into(),
        percent: 5,
        downloaded_mb: 0.0,
        total_mb: 0.0,
        speed_mb_s: 0.0,
        detail: "正在扫描本机已有运行库与离线内置组件...".into(),
    });

    // Tier 0: Instant offline deployment for shader_replace & bindings.ini
    for id in &wanted {
        if id == "shader_replace" {
            let sr_dir = find_vodka_shader_replace_dir(root);
            let cnt = deploy_v077_shaders_to(&sr_dir)?;
            deployed_items.push(format!("VODKA v0.7.7 替换着色器 ({cnt} 个)"));
            if !used_sources.iter().any(|s| s == "启动器离线内置") {
                used_sources.push("启动器离线内置".into());
            }
        } else {
            remaining.push(id.clone());
        }
    }

    // Tier 1: Local PC zero-download copy (sibling launcher versions / game folder / NVIDIA NGX)
    if !remaining.is_empty() {
        let local_roots = find_local_candidate_roots(root, game_dir);
        let mut still_missing: Vec<String> = Vec::new();
        for id in &remaining {
            let mut found = false;
            for cand in &local_roots {
                if try_deploy_component_from_local_root(root, cand, id).unwrap_or(false) {
                    found = true;
                    break;
                }
            }
            if !found && id == "dlss5_nr" {
                if let Some(ngx_dll) = find_local_nvngx_dlssnr_in_nvidia_cache() {
                    let dst_dir = root.join("dlss-nr-compat");
                    fs::create_dir_all(&dst_dir).map_err(|e| format!("创建 dlss-nr-compat 失败: {e}"))?;
                    fs::copy(&ngx_dll, dst_dir.join("nvngx_dlssnr.dll"))
                        .map_err(|e| format!("从 NVIDIA NGX 缓存复制 nvngx_dlssnr.dll 失败: {e}"))?;
                    found = true;
                }
            }
            if found {
                deployed_items.push(component_zh_name(id).to_string());
                if !used_sources.iter().any(|s| s == "本机已有目录秒速补齐") {
                    used_sources.push("本机已有目录秒速补齐".into());
                }
            } else {
                still_missing.push(id.clone());
            }
        }
        remaining = still_missing;
    }

    // Tier 2: Online download from GitHub Releases via domestic mirrors + selective extraction
    if !remaining.is_empty() {
        let want_dlss5 = remaining.iter().any(|x| x == "dlss5_nr");
        let asset = resolve_remote_asset(want_dlss5)?;
        let tmp_dir = std::env::temp_dir().join("ccf_runtime_deploy");
        let _ = fs::create_dir_all(&tmp_dir);
        let tmp_zip = tmp_dir.join(format!("pkg_{}.zip", std::process::id()));
        let via = download_with_progress(target, &asset, &tmp_zip, &emit)?;

        emit(RuntimeProgress {
            target: target.to_string(),
            phase: "extract".into(),
            percent: 92,
            downloaded_mb: 0.0,
            total_mb: 0.0,
            speed_mb_s: 0.0,
            detail: "下载完成，正在按需校验并安全部署缺失运行库（不触碰存档与 MOD）...".into(),
        });

        let extracted = extract_selected_runtimes_from_zip(&tmp_zip, root, &remaining);
        let _ = fs::remove_file(&tmp_zip);
        let mut ext_names = extracted?;
        deployed_items.append(&mut ext_names);
        used_sources.push(format!("{via} ({})", asset.name));
    }

    let post = inspect_runtime_overview(root, hw, active_engine, active_engine_supports_dlss5);
    let source = if used_sources.is_empty() {
        "无需额外补齐".into()
    } else {
        used_sources.join(" + ")
    };
    let message = if deployed_items.is_empty() {
        "所有目标运行库已完整就绪，无需重复补齐！".into()
    } else {
        format!(
            "一键补齐完成（{}）：{}",
            source,
            deployed_items.join("、")
        )
    };

    emit(RuntimeProgress {
        target: target.to_string(),
        phase: "done".into(),
        percent: 100,
        downloaded_mb: 0.0,
        total_mb: 0.0,
        speed_mb_s: 0.0,
        detail: message.clone(),
    });

    Ok(DeployOutcome {
        deployed_items,
        source,
        message,
        overview: post,
    })
}

/// Tier 3: Manual local file import (supports direct `.dll` like `nvngx_dlssnr.dll` / `SDL3.dll`
/// OR any `.zip` package such as full release ZIP / RuntimePack / DLSS5-NR).
pub fn import_local_runtime_file<F>(
    root: &Path,
    hw: &HardwareProfile,
    active_engine: &str,
    active_engine_supports_dlss5: bool,
    picked: &Path,
    target: &str,
    emit: F,
) -> Result<DeployOutcome, String>
where
    F: Fn(RuntimeProgress) + Send + Sync,
{
    if !picked.is_file() {
        return Err("所选文件不存在".into());
    }
    let fname = picked
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let low = fname.to_ascii_lowercase();
    let mut deployed_items: Vec<String> = Vec::new();

    emit(RuntimeProgress {
        target: target.to_string(),
        phase: "extract".into(),
        percent: 45,
        downloaded_mb: 0.0,
        total_mb: 0.0,
        speed_mb_s: 0.0,
        detail: format!("正在校验并部署本地文件 {fname} ..."),
    });

    if low.ends_with(".dll") {
        let (dest, label, min_bytes) = if low == "nvngx_dlssnr.dll" {
            (
                root.join("dlss-nr-compat").join("nvngx_dlssnr.dll"),
                "DLSS 5 神经渲染核心 (nvngx_dlssnr.dll)",
                10_000_000u64,
            )
        } else if low == "d3d12core.dll" {
            (
                root.join("D3D12").join("D3D12Core.dll"),
                "D3D12Core.dll",
                100_000u64,
            )
        } else if low == "nvngx_dlss.dll" || low == "nvngx_dlssd.dll" || low == "nvngx_latewarp.dll" {
            (root.join("dlss").join(&fname), "NVIDIA DLSS 组件", 100_000u64)
        } else if low == "nvngx_dlssg.dll" || low.starts_with("sl.") {
            (root.join("streamline").join(&fname), "Streamline 帧生成组件", 50_000u64)
        } else if low.starts_with("amd_fidelityfx_") {
            (root.join("fsr").join(&fname), "AMD FSR 组件", 20_000u64)
        } else if low.starts_with("libxess") || low == "libxell.dll" {
            (root.join("xess").join(&fname), "Intel XeSS 组件", 50_000u64)
        } else if low == "sdl3.dll" {
            (root.join("SDL3.dll"), "SDL3 手柄驱动", 100_000u64)
        } else {
            return Err(format!(
                "未识别的运行库 DLL 文件名「{fname}」（支持 nvngx_dlssnr.dll / D3D12Core.dll / nvngx_dlss.dll / SDL3.dll 或直接导入整合 .zip 压缩包）"
            ));
        };
        verify_pe_file(picked, min_bytes)?;
        if let Some(p) = dest.parent() {
            fs::create_dir_all(p).map_err(|e| format!("创建目标目录失败: {e}"))?;
        }
        if dest.is_file() {
            let _ = fs::set_permissions(&dest, fs::metadata(&dest).unwrap().permissions());
        }
        fs::copy(picked, &dest).map_err(|e| format!("写入 {} 失败: {e}", dest.display()))?;
        if low == "nvngx_dlssg.dll" {
            let dlss_copy = root.join("dlss").join(&fname);
            let _ = fs::create_dir_all(root.join("dlss"));
            let _ = fs::copy(picked, &dlss_copy);
        }
        deployed_items.push(label.into());
    } else if low.ends_with(".zip") {
        let comp_ids = if target.eq_ignore_ascii_case("dlss5") || target.eq_ignore_ascii_case("dlss5_nr") {
            vec!["dlss5_nr".into(), "dlss".into()]
        } else {
            vec![
                "d3d12".into(),
                "dlss".into(),
                "streamline".into(),
                "fsr".into(),
                "xess".into(),
                "sdl3".into(),
                "dlss5_nr".into(),
            ]
        };
        let mut ext = extract_selected_runtimes_from_zip(picked, root, &comp_ids)?;
        deployed_items.append(&mut ext);
    } else {
        return Err("仅支持导入 .zip 运行库/完整发布包 或 .dll 运行库文件".into());
    }

    let post = inspect_runtime_overview(root, hw, active_engine, active_engine_supports_dlss5);
    let message = format!("本地一键部署成功：{}", deployed_items.join("、"));
    emit(RuntimeProgress {
        target: target.to_string(),
        phase: "done".into(),
        percent: 100,
        downloaded_mb: 0.0,
        total_mb: 0.0,
        speed_mb_s: 0.0,
        detail: message.clone(),
    });
    Ok(DeployOutcome {
        deployed_items,
        source: format!("本地导入 ({fname})"),
        message,
        overview: post,
    })
}

fn component_zh_name(id: &str) -> &'static str {
    match id {
        "d3d12" => "D3D12 Agility SDK",
        "dlss" => "NVIDIA DLSS",
        "streamline" => "Streamline DLSS-G",
        "fsr" => "AMD FSR 3.1/4",
        "xess" => "Intel XeSS 2",
        "sdl3" => "SDL3 与默认键位",
        "shader_replace" => "VODKA v0.7.7 替换着色器",
        "dlss5_nr" => "DLSS 5 神经渲染核心 (nvngx_dlssnr.dll)",
        _ => "运行库组件",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::HardwareProfile;

    fn mock_nv_hw() -> HardwareProfile {
        let mut hw = crate::hardware::detect_hardware();
        hw.gpu_vendor = "nvidia".into();
        hw.gpu_name = "NVIDIA GeForce RTX 5070".into();
        hw.vram_total_mb = 12288;
        hw.vram_gb = 12;
        hw.is_amd_edition = false;
        hw
    }

    #[test]
    fn parse_driver_ver_compares_610_88_accurately() {
        assert_eq!(parse_driver_ver("610.88"), Some((610, 88)));
        assert_eq!(parse_driver_ver("595.71"), Some((595, 71)));
        assert!(parse_driver_ver("610.88").unwrap() >= (610, 88));
        assert!(parse_driver_ver("612.10").unwrap() >= (610, 88));
        assert!(parse_driver_ver("595.71").unwrap() < (610, 88));
        assert_eq!(parse_driver_ver(""), None);
    }

    #[test]
    fn selective_zip_import_only_extracts_runtimes_and_protects_saves() {
        let tmp = std::env::temp_dir().join(format!("ccf_rt_deploy_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let src = tmp.join("zip_src").join("中国人能飞-v2.0.4");
        let dst = tmp.join("launcher_root");
        fs::create_dir_all(src.join("D3D12")).unwrap();
        fs::create_dir_all(src.join("dlss-nr-compat")).unwrap();
        fs::create_dir_all(src.join("data")).unwrap();
        fs::create_dir_all(dst.join("data")).unwrap();

        // Write fake valid MZ binaries (>= threshold) and a user save file that MUST NOT be overwritten
        let mut fake_d3d = vec![0u8; 150_000];
        fake_d3d[0] = b'M';
        fake_d3d[1] = b'Z';
        fs::write(src.join("D3D12").join("D3D12Core.dll"), &fake_d3d).unwrap();

        let mut fake_nr = vec![0u8; 10_500_000];
        fake_nr[0] = b'M';
        fake_nr[1] = b'Z';
        fs::write(src.join("dlss-nr-compat").join("nvngx_dlssnr.dll"), &fake_nr).unwrap();

        fs::write(src.join("data").join("user.sav"), b"EVIL_OVERWRITE").unwrap();
        fs::write(dst.join("data").join("user.sav"), b"MY_REAL_SAVE").unwrap();

        let zip_path = tmp.join("pack.zip");
        let z_s = tmp.join("zip_src").to_string_lossy().replace('\'', "''");
        let z_p = zip_path.to_string_lossy().replace('\'', "''");
        let st = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!(
                    "Add-Type -AssemblyName System.IO.Compression.FileSystem; [System.IO.Compression.ZipFile]::CreateFromDirectory('{z_s}', '{z_p}')"
                ),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .unwrap();
        assert!(st.success());

        let hw = mock_nv_hw();
        let outcome = import_local_runtime_file(
            &dst,
            &hw,
            "vodka",
            true,
            &zip_path,
            "all",
            |_| {},
        )
        .expect("import from zip must succeed");

        assert!(dst.join("D3D12").join("D3D12Core.dll").is_file());
        assert!(dst.join("dlss-nr-compat").join("nvngx_dlssnr.dll").is_file());
        assert!(outcome.overview.dlss5.has_dlss5_nr_dll);
        assert_eq!(
            fs::read(dst.join("data").join("user.sav")).unwrap(),
            b"MY_REAL_SAVE",
            "user saves MUST never be touched by runtime extraction"
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn direct_dll_import_validates_mz_and_deploys_dlss5_nr() {
        let tmp = std::env::temp_dir().join(format!("ccf_rt_dll_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let dst = tmp.join("root");
        fs::create_dir_all(&dst).unwrap();
        let hw = mock_nv_hw();

        // Reject invalid non-MZ file
        let bad_dll = tmp.join("nvngx_dlssnr.dll");
        fs::write(&bad_dll, vec![b'X'; 10_500_000]).unwrap();
        assert!(import_local_runtime_file(&dst, &hw, "vodka", true, &bad_dll, "dlss5", |_| {}).is_err());

        // Accept valid MZ file >= 10 MB
        let mut good = vec![0u8; 10_500_000];
        good[0] = b'M';
        good[1] = b'Z';
        fs::write(&bad_dll, &good).unwrap();
        let res = import_local_runtime_file(&dst, &hw, "vodka", true, &bad_dll, "dlss5", |_| {})
            .expect("valid nvngx_dlssnr.dll must deploy");
        assert!(dst.join("dlss-nr-compat").join("nvngx_dlssnr.dll").is_file());
        assert!(res.overview.dlss5.has_dlss5_nr_dll);

        let _ = fs::remove_dir_all(&tmp);
    }
}
