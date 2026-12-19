use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const USER_AGENT: &str = concat!("User-Agent: ChineseCanFly-Launcher/", env!("CARGO_PKG_VERSION"));
pub const GITHUB_REPO: &str = "Seve11en/ChineseCanFly";
const V077_SHADERS_ZIP: &[u8] = include_bytes!("../assets/v077_shader_replace.zip");

/// Verified high-speed GitHub acceleration pool (dead `ghfast.top` removed).
/// Ordered by domestic reliability; `race_github_mirrors` dynamically re-ranks by live throughput.
pub const GH_MIRROR_NODES: &[(&str, &str)] = &[
    ("https://edgeone.gh-proxy.com/", "EdgeOne 国内加速"),
    ("https://gh-proxy.org/", "GH-Proxy 主节点"),
    ("https://cdn.gh-proxy.com/", "CDN 加速节点"),
    ("https://hk.gh-proxy.com/", "香港高速节点"),
    ("https://gh-proxy.com/", "备用加速节点"),
    ("", "GitHub 直连"),
];

pub const GH_MIRRORS: &[&str] = &[
    "https://edgeone.gh-proxy.com/",
    "https://gh-proxy.org/",
    "https://cdn.gh-proxy.com/",
    "https://hk.gh-proxy.com/",
    "https://gh-proxy.com/",
    "",
];

/// Abort & switch mirror if sustained transfer speed drops below 64 KB/s for 6 seconds.
pub const SLOW_SPEED_LIMIT_BPS: &str = "65536";
pub const SLOW_SPEED_TIME_SECS: &str = "6";

#[derive(Debug, Clone, Serialize)]
pub struct DownloadProgress {
    pub phase: String, // "race" | "download" | "extract" | "done"
    pub percent: u8,
    pub downloaded_mb: f64,
    pub total_mb: f64,
    pub speed_mb_s: f64,
    pub mirror: String,
    pub detail: String,
}

/// Parallel 64 KB range probe across all GitHub mirror nodes (<= ~0.8s typical, 3s hard cap).
/// Returns mirrors ordered from highest measured throughput to lowest, with unmeasured fallbacks appended.
pub fn race_github_mirrors(raw_url: &str) -> Vec<(&'static str, &'static str)> {
    let is_gh = raw_url.starts_with("https://github.com/")
        || raw_url.starts_with("https://raw.githubusercontent.com/");
    if !is_gh {
        return vec![("", "直连下载")];
    }
    let results: Vec<(usize, &'static str, &'static str, f64)> = thread::scope(|s| {
        let handles: Vec<_> = GH_MIRROR_NODES
            .iter()
            .enumerate()
            .map(|(idx, &(prefix, label))| {
                let try_url = format!("{prefix}{raw_url}");
                s.spawn(move || {
                    let out = Command::new("curl.exe")
                        .args([
                            "-sSL",
                            "-r",
                            "0-65535",
                            "-o",
                            "NUL",
                            "--connect-timeout",
                            "2",
                            "--max-time",
                            "3",
                            "-w",
                            "%{http_code}|%{speed_download}",
                            "-H",
                            USER_AGENT,
                            &try_url,
                        ])
                        .creation_flags(CREATE_NO_WINDOW)
                        .output();
                    let speed = match out {
                        Ok(o) if o.status.success() => {
                            let s = String::from_utf8_lossy(&o.stdout);
                            let mut parts = s.trim().split('|');
                            let code = parts.next().unwrap_or("");
                            let spd = parts.next().unwrap_or("0").parse::<f64>().unwrap_or(0.0);
                            if (code == "200" || code == "206") && spd > 1024.0 {
                                spd
                            } else {
                                0.0
                            }
                        }
                        _ => 0.0,
                    };
                    (idx, prefix, label, speed)
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok())
            .collect()
    });

    rank_raced_mirrors(results)
}

fn rank_raced_mirrors(
    mut probes: Vec<(usize, &'static str, &'static str, f64)>,
) -> Vec<(&'static str, &'static str)> {
    probes.sort_by(|a, b| {
        let a_ok = a.3 > 0.0;
        let b_ok = b.3 > 0.0;
        match (a_ok, b_ok) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            (true, true) => b
                .3
                .partial_cmp(&a.3)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.0.cmp(&b.0)),
            (false, false) => a.0.cmp(&b.0),
        }
    });
    probes.into_iter().map(|(_, p, l, _)| (p, l)).collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct AltUpdateOption {
    pub version: String,
    pub tag: String,
    pub launcher_zip_url: String,
    pub kernel_zip_url: String,
    pub release_url: String,
    pub quark_url: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub channel: String, // "universal" | "amd"
    pub gpu_vendor: String,
    pub can_switch_universal: bool,
    pub has_update: bool,
    pub latest_version: String,
    pub latest_tag: String,
    pub release_name: String,
    pub release_notes: String,
    pub release_url: String,
    pub launcher_zip_url: String,
    pub kernel_zip_url: String,
    pub quark_url: String,
    pub quark_code: String,
    pub alt_universal: Option<AltUpdateOption>,
    pub source: String,
    pub error: String,
}

/// Clean up leftover `.exe.old` and `_update_tmp_*` staging folders from a previous self-update on startup.
pub fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let old = PathBuf::from(format!("{}.old", exe.to_string_lossy()));
        if old.is_file() {
            let _ = fs::remove_file(&old);
        }
        if let Some(dir) = exe.parent() {
            if let Ok(rd) = fs::read_dir(dir) {
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    if name.starts_with("_update_tmp_") && e.path().is_dir() {
                        let _ = fs::remove_dir_all(e.path());
                    }
                }
            }
        }
    }
}

/// Pure-Rust ZIP integrity check (verifies PK magic + End-of-Central-Directory + entry count > 0).
/// Rejects truncated streams and HTTP 200 HTML rate-limit/error pages before extraction ever runs.
pub fn verify_zip_archive(zip_path: &Path) -> Result<usize, String> {
    let meta = fs::metadata(zip_path).map_err(|e| format!("无法读取压缩包信息: {e}"))?;
    if meta.len() < 128 {
        return Err(format!("下载的文件体积异常（仅 {} 字节），可能被镜像站截断或限流", meta.len()));
    }
    let mut f = fs::File::open(zip_path).map_err(|e| format!("打开压缩包失败: {e}"))?;
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).map_err(|e| format!("读取压缩包文件头失败: {e}"))?;
    if &magic[..2] != b"PK" {
        return Err("下载到的不是有效 ZIP 文件（镜像站可能返回了限流/拦截页面）".into());
    }
    drop(f);
    let f2 = fs::File::open(zip_path).map_err(|e| format!("重新打开压缩包失败: {e}"))?;
    let archive = zip::ZipArchive::new(f2)
        .map_err(|e| format!("ZIP 文件不完整或已损坏（校验失败: {e}）"))?;
    let count = archive.len();
    if count == 0 {
        return Err("ZIP 压缩包为空".into());
    }
    Ok(count)
}

/// 100% pure-Rust in-process ZIP extraction (zero PowerShell dependency, native UTF-8 Chinese paths,
/// Zip-Slip protected, CRC32 verified).
pub fn extract_zip_native(zip_path: &Path, dst_dir: &Path) -> Result<usize, String> {
    verify_zip_archive(zip_path)?;
    let _ = fs::remove_dir_all(dst_dir);
    fs::create_dir_all(dst_dir).map_err(|e| format!("创建临时解压目录失败: {e}"))?;
    let f = fs::File::open(zip_path).map_err(|e| format!("打开压缩包失败: {e}"))?;
    let mut archive = zip::ZipArchive::new(f)
        .map_err(|e| format!("解析压缩包失败: {e}"))?;
    let mut extracted = 0usize;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("读取压缩包条目 #{i} 失败: {e}"))?;
        let Some(rel_path) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let out_path = dst_dir.join(&rel_path);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)
                .map_err(|e| format!("创建目录失败 {}: {e}", out_path.display()))?;
            continue;
        }
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("创建父目录失败 {}: {e}", parent.display()))?;
        }
        if out_path.is_file() {
            if let Ok(m) = fs::metadata(&out_path) {
                let mut perms = m.permissions();
                if perms.readonly() {
                    perms.set_readonly(false);
                    let _ = fs::set_permissions(&out_path, perms);
                }
            }
        }
        let mut out_file = fs::File::create(&out_path)
            .map_err(|e| format!("写入解压文件失败 {}: {e}", out_path.display()))?;
        std::io::copy(&mut entry, &mut out_file)
            .map_err(|e| format!("解压文件内容校验失败 {}: {e}", out_path.display()))?;
        extracted += 1;
    }
    if extracted == 0 {
        return Err("压缩包内未解压出任何有效文件".into());
    }
    Ok(extracted)
}

pub fn parse_semver(tag: &str) -> (u32, u32, u32) {
    let trimmed = tag.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split('-').next().unwrap_or(trimmed);
    let mut parts = core.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    parse_semver(latest) > parse_semver(current)
}

/// Extract Quark Cloud share URL (`https://pan.quark.cn/s/...`) and optional extract code from release notes.
pub fn extract_quark_link(text: &str) -> (String, String) {
    let prefixes = ["https://pan.quark.cn/s/", "http://pan.quark.cn/s/"];
    let mut found_url = String::new();
    let mut after_pos = 0usize;
    for pref in prefixes {
        if let Some(idx) = text.find(pref) {
            let rest = &text[idx..];
            let end = rest
                .find(|c: char| {
                    c.is_whitespace()
                        || matches!(c, ')' | ']' | '>' | '"' | '\'' | '，' | '。' | '；' | '）')
                })
                .unwrap_or(rest.len());
            found_url = rest[..end].to_string();
            after_pos = idx + end;
            break;
        }
    }
    if found_url.is_empty() {
        return (String::new(), String::new());
    }
    // Look for optional 4-char extract code within next 48 chars
    let tail: String = text[after_pos..].chars().take(48).collect();
    let mut code = String::new();
    for marker in ["提取码", "密码", "code", "Code", "pwd"] {
        if let Some(m_idx) = tail.find(marker) {
            let after = &tail[m_idx + marker.len()..];
            let cleaned = after.trim_start_matches(|c: char| {
                c.is_whitespace() || matches!(c, ':' | '：' | '=' | '（' | '(')
            });
            let tok: String = cleaned
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            if tok.len() == 4 {
                code = tok;
                break;
            }
        }
    }
    (found_url, code)
}

fn curl_get_text(url: &str, timeout_secs: u32) -> Result<String, String> {
    let out = Command::new("curl.exe")
        .args([
            "-fsSL",
            "--connect-timeout",
            "6",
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

fn build_empty_result(channel: &str, gpu_vendor: &str, err: String) -> UpdateCheckResult {
    UpdateCheckResult {
        current_version: APP_VERSION.to_string(),
        channel: channel.to_string(),
        gpu_vendor: gpu_vendor.to_string(),
        can_switch_universal: channel == "amd",
        has_update: false,
        latest_version: APP_VERSION.to_string(),
        latest_tag: format!(
            "v{APP_VERSION}{}",
            if channel == "amd" { "-amd" } else { "" }
        ),
        release_name: String::new(),
        release_notes: String::new(),
        release_url: format!("https://github.com/{GITHUB_REPO}/releases"),
        launcher_zip_url: String::new(),
        kernel_zip_url: String::new(),
        quark_url: String::new(),
        quark_code: String::new(),
        alt_universal: None,
        source: String::new(),
        error: err,
    }
}

fn pick_release_from_github_array(arr: &[Value], is_amd: bool) -> Option<&Value> {
    let mut best: Option<(&Value, (u32, u32, u32))> = None;
    for rel in arr {
        if rel.get("draft").and_then(|v| v.as_bool()).unwrap_or(false) {
            continue;
        }
        let tag = rel.get("tag_name").and_then(|v| v.as_str()).unwrap_or("");
        let tag_low = tag.to_ascii_lowercase();
        let rel_is_amd = tag_low.contains("amd") || tag_low.contains("rdna");
        if rel_is_amd != is_amd {
            continue;
        }
        let ver = parse_semver(tag);
        if ver == (0, 0, 0) {
            continue;
        }
        if best.is_none_or(|(_, bv)| ver > bv) {
            best = Some((rel, ver));
        }
    }
    best.map(|(r, _)| r)
}

fn extract_release_result(
    rel: &Value,
    target_amd: bool,
    gpu_vendor: &str,
    source: &str,
    alt_univ: Option<&Value>,
) -> UpdateCheckResult {
    let channel = if target_amd { "amd" } else { "universal" };
    let current_is_amd_bin = cfg!(feature = "amd-edition");
    let tag = rel
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let name = rel
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(&tag)
        .to_string();
    let body = rel
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let html_url = rel
        .get("html_url")
        .and_then(|v| v.as_str())
        .map(String::from)
        .unwrap_or_else(|| format!("https://github.com/{GITHUB_REPO}/releases"));

    let mut launcher_zip_url = String::new();
    let mut kernel_zip_url = String::new();
    if let Some(assets) = rel.get("assets").and_then(|v| v.as_array()) {
        for a in assets {
            let aname = a
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let dl = a
                .get("browser_download_url")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if dl.is_empty() || !aname.ends_with(".zip") {
                continue;
            }
            if aname.contains("launcheronly") || aname.contains("launcher-only") {
                launcher_zip_url = dl.to_string();
            } else if aname.contains("kernelupdate")
                || aname.contains("kernel-update")
                || aname.contains("vodka-update")
            {
                kernel_zip_url = dl.to_string();
            }
        }
    }

    let (quark_url, quark_code) = extract_quark_link(&body);
    let clean_ver = tag
        .trim()
        .trim_start_matches(['v', 'V'])
        .split('-')
        .next()
        .unwrap_or(APP_VERSION)
        .to_string();
    // Trigger update if newer semver OR if an AMD GPU user is still running the universal binary and AMD edition >= current exists
    let cross_edition_recommend = target_amd && !current_is_amd_bin && parse_semver(&tag) >= parse_semver(APP_VERSION);
    let has_update = is_newer_version(&tag, APP_VERSION) || cross_edition_recommend;

    // Optional universal fallback option for AMD GPU users ("A卡也可以更新通用版")
    let alt_universal = if target_amd {
        alt_univ.map(|u| {
            let utag = u.get("tag_name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let uver = utag.trim().trim_start_matches(['v', 'V']).split('-').next().unwrap_or(APP_VERSION).to_string();
            let ubody = u.get("body").and_then(|v| v.as_str()).unwrap_or("");
            let (uq, _) = extract_quark_link(ubody);
            let mut ulz = String::new();
            let mut ukz = String::new();
            if let Some(assets) = u.get("assets").and_then(|v| v.as_array()) {
                for a in assets {
                    let an = a.get("name").and_then(|v| v.as_str()).unwrap_or("").to_ascii_lowercase();
                    let dl = a.get("browser_download_url").and_then(|v| v.as_str()).unwrap_or("");
                    if !dl.is_empty() && an.ends_with(".zip") {
                        if an.contains("launcheronly") || an.contains("launcher-only") {
                            ulz = dl.to_string();
                        } else if an.contains("kernelupdate") || an.contains("kernel-update") || an.contains("vodka-update") {
                            ukz = dl.to_string();
                        }
                    }
                }
            }
            AltUpdateOption {
                version: uver,
                tag: utag,
                launcher_zip_url: ulz,
                kernel_zip_url: ukz,
                release_url: u.get("html_url").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                quark_url: uq,
            }
        })
    } else {
        None
    };

    // Keep release notes concise for banner tooltip
    let summary_notes: String = body
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("http"))
        .take(5)
        .collect::<Vec<_>>()
        .join(" / ");

    UpdateCheckResult {
        current_version: APP_VERSION.to_string(),
        channel: channel.to_string(),
        gpu_vendor: gpu_vendor.to_string(),
        can_switch_universal: target_amd && alt_universal.as_ref().is_some_and(|a| !a.launcher_zip_url.is_empty()),
        has_update,
        latest_version: clean_ver,
        latest_tag: tag,
        release_name: name,
        release_notes: summary_notes,
        release_url: html_url,
        launcher_zip_url,
        kernel_zip_url,
        quark_url,
        quark_code,
        alt_universal,
        source: source.to_string(),
        error: String::new(),
    }
}

/// Unified channel since v1.0.6: NVIDIA / AMD / Intel share one universal package & release link,
/// with runtime GPU auto-isolation for AMD and Intel GPUs.
pub fn resolve_target_amd(_gpu_vendor: &str, _is_amd_binary: bool) -> bool {
    false
}

/// Check latest version on GitHub Releases (with fallback to mirrored `update-manifest.json` in repo root).
pub fn check_for_update(gpu_vendor: &str) -> UpdateCheckResult {
    let target_amd = resolve_target_amd(gpu_vendor, cfg!(feature = "amd-edition"));
    let channel = if target_amd { "amd" } else { "universal" };

    // 1. Primary: GitHub Releases API (short timeout so mainland networks fall back to fast CDN manifest swiftly)
    let api_url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases?per_page=15");
    if let Ok(raw) = curl_get_text(&api_url, 6) {
        if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&raw) {
            let univ_rel = pick_release_from_github_array(&arr, false);
            let primary_rel = if target_amd {
                pick_release_from_github_array(&arr, true).or(univ_rel)
            } else {
                univ_rel
            };
            if let Some(rel) = primary_rel {
                let rel_is_amd = rel
                    .get("tag_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .contains("amd");
                return extract_release_result(
                    rel,
                    rel_is_amd,
                    gpu_vendor,
                    "GitHub Releases",
                    if rel_is_amd { univ_rel } else { None },
                );
            }
        }
    }

    // 2. Fallback for mainland China networks where api.github.com is blocked:
    //    try mirrored `update-manifest.json` hosted in repo main branch
    let manifest_raw_url = format!("https://raw.githubusercontent.com/{GITHUB_REPO}/main/update-manifest.json");
    for mirror in GH_MIRRORS {
        let url = format!("{mirror}{manifest_raw_url}");
        if let Ok(raw) = curl_get_text(&url, 10) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                let univ_obj = v.get("universal");
                if let Some(ch_obj) = v.get(channel).or(univ_obj) {
                    let tag = ch_obj.get("tag").and_then(|x| x.as_str()).unwrap_or("");
                    let ver = ch_obj.get("version").and_then(|x| x.as_str()).unwrap_or(tag);
                    let notes = ch_obj.get("notes").and_then(|x| x.as_str()).unwrap_or("").to_string();
                    let rel_url = ch_obj
                        .get("release_url")
                        .and_then(|x| x.as_str())
                        .map(String::from)
                        .unwrap_or_else(|| format!("https://github.com/{GITHUB_REPO}/releases"));
                    let launcher_zip_url = ch_obj
                        .get("launcher_zip_url")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    let kernel_zip_url = ch_obj
                        .get("kernel_zip_url")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    let quark_url = ch_obj
                        .get("quark_url")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    let quark_code = ch_obj
                        .get("quark_code")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    let alt_universal = if target_amd {
                        univ_obj.map(|u| AltUpdateOption {
                            version: u.get("version").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                            tag: u.get("tag").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                            launcher_zip_url: u.get("launcher_zip_url").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                            kernel_zip_url: u.get("kernel_zip_url").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                            release_url: u.get("release_url").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                            quark_url: u.get("quark_url").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                        })
                    } else {
                        None
                    };
                    if !ver.is_empty() {
                        let cross_rec = target_amd && !cfg!(feature = "amd-edition") && parse_semver(ver) >= parse_semver(APP_VERSION);
                        return UpdateCheckResult {
                            current_version: APP_VERSION.to_string(),
                            channel: channel.to_string(),
                            gpu_vendor: gpu_vendor.to_string(),
                            can_switch_universal: target_amd && alt_universal.as_ref().is_some_and(|a| !a.launcher_zip_url.is_empty()),
                            has_update: is_newer_version(ver, APP_VERSION) || cross_rec,
                            latest_version: ver.trim_start_matches(['v', 'V']).to_string(),
                            latest_tag: tag.to_string(),
                            release_name: ch_obj.get("name").and_then(|x| x.as_str()).unwrap_or(tag).to_string(),
                            release_notes: notes,
                            release_url: rel_url,
                            launcher_zip_url,
                            kernel_zip_url,
                            quark_url,
                            quark_code,
                            alt_universal,
                            source: if mirror.is_empty() { "GitHub Raw".into() } else { "国内加速镜像".into() },
                            error: String::new(),
                        };
                    }
                }
            }
        }
    }

    build_empty_result(
        channel,
        gpu_vendor,
        "当前网络暂无法连接更新源，可稍后重试或前往发布页/夸克网盘查看".into(),
    )
}

pub fn download_with_mirrors_progress<F>(
    raw_url: &str,
    dest: &Path,
    timeout_secs: u32,
    expected_bytes: u64,
    emit: &F,
) -> Result<String, String>
where
    F: Fn(DownloadProgress) + Send + Sync,
{
    if let Some(p) = dest.parent() {
        let _ = fs::create_dir_all(p);
    }
    emit(DownloadProgress {
        phase: "race".into(),
        percent: 3,
        downloaded_mb: 0.0,
        total_mb: (expected_bytes as f64 / (1024.0 * 1024.0) * 10.0).round() / 10.0,
        speed_mb_s: 0.0,
        mirror: "并发测速".into(),
        detail: "正在并发测速 6 个加速节点，自动优选本机最快通道...".into(),
    });
    let mirrors = race_github_mirrors(raw_url);
    let total_mb = expected_bytes as f64 / (1024.0 * 1024.0);
    let mut last_err = String::new();

    for (prefix, label) in mirrors {
        let try_url = format!("{prefix}{raw_url}");
        let _ = fs::remove_file(dest);
        emit(DownloadProgress {
            phase: "download".into(),
            percent: 6,
            downloaded_mb: 0.0,
            total_mb: (total_mb * 10.0).round() / 10.0,
            speed_mb_s: 0.0,
            mirror: label.to_string(),
            detail: format!("已优选【{label}】，开始高速下载..."),
        });

        let mut child = match Command::new("curl.exe")
            .args([
                "-fSL",
                "--connect-timeout",
                "8",
                "--speed-limit",
                SLOW_SPEED_LIMIT_BPS,
                "--speed-time",
                SLOW_SPEED_TIME_SECS,
                "--max-time",
                &timeout_secs.to_string(),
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

        let mut last_bytes = 0u64;
        let mut last_tick = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    if status.success()
                        && dest.is_file()
                        && fs::metadata(dest).map(|m| m.len()).unwrap_or(0) > 64_000
                    {
                        let is_zip = dest
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
                        if !is_zip || verify_zip_archive(dest).is_ok() {
                            return Ok(label.to_string());
                        }
                        let _ = fs::remove_file(dest);
                        last_err = format!("{label} 返回了残缺或非 ZIP 文件，已自动切换下一节点");
                        break;
                    }
                    let mut err_buf = String::new();
                    if let Some(mut se) = child.stderr.take() {
                        let _ = se.read_to_string(&mut err_buf);
                    }
                    let _ = fs::remove_file(dest);
                    last_err = format!(
                        "{label} code={} {}",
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
                    last_bytes = cur_bytes;
                    last_tick = Instant::now();
                    let dl_mb = cur_bytes as f64 / (1024.0 * 1024.0);
                    let pct = if expected_bytes > 0 {
                        ((cur_bytes as f64 / expected_bytes as f64) * 84.0 + 6.0).clamp(6.0, 90.0) as u8
                    } else {
                        40
                    };
                    emit(DownloadProgress {
                        phase: "download".into(),
                        percent: pct,
                        downloaded_mb: (dl_mb * 10.0).round() / 10.0,
                        total_mb: (total_mb * 10.0).round() / 10.0,
                        speed_mb_s: (spd * 10.0).round() / 10.0,
                        mirror: label.to_string(),
                        detail: if total_mb > 0.0 {
                            format!(
                                "正在通过【{label}】下载：{:.1} / {:.1} MB（{:.1} MB/s）",
                                dl_mb, total_mb, spd
                            )
                        } else {
                            format!("正在通过【{label}】下载：{:.1} MB（{:.1} MB/s）", dl_mb, spd)
                        },
                    });
                    thread::sleep(Duration::from_millis(300));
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
    Err(format!("所有下载节点均失败或过慢，请改用夸克网盘手动下载 ({last_err})"))
}

fn download_with_mirrors(raw_url: &str, dest: &Path, timeout_secs: u32) -> Result<String, String> {
    download_with_mirrors_progress(raw_url, dest, timeout_secs, 0, &|_| {})
}

fn extract_zip_ps(zip_path: &Path, dst_dir: &Path) -> Result<(), String> {
    extract_zip_native(zip_path, dst_dir).map(|_| ())
}

fn find_file_recursive(dir: &Path, predicate: &dyn Fn(&str) -> bool) -> Option<PathBuf> {
    let rd = fs::read_dir(dir).ok()?;
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(hit) = find_file_recursive(&p, predicate) {
                return Some(hit);
            }
        } else if p.is_file() {
            let n = e.file_name().to_string_lossy().to_string();
            if predicate(&n) {
                return Some(p);
            }
        }
    }
    None
}

fn verify_pe_exe(path: &Path, min_bytes: u64) -> Result<(), String> {
    let meta = fs::metadata(path).map_err(|e| format!("读取更新文件失败: {e}"))?;
    if meta.len() < min_bytes {
        return Err(format!("更新文件体积异常（仅 {} 字节），已中止保护原文件", meta.len()));
    }
    let bytes = fs::read(path).map_err(|e| format!("校验文件头失败: {e}"))?;
    if bytes.len() < 2 || bytes[0] != b'M' || bytes[1] != b'Z' {
        return Err("更新文件不是有效的 Windows 可执行程序（MZ 头校验失败），已中止".into());
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("创建目录失败 {}: {e}", dst.display()))?;
    let rd = fs::read_dir(src).map_err(|e| format!("读取目录失败 {}: {e}", src.display()))?;
    for entry in rd.flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if from.is_file() {
            fs::copy(&from, &to).map_err(|e| format!("复制文件失败 {}: {e}", to.display()))?;
        }
    }
    Ok(())
}

fn find_dir_recursive(dir: &Path, name: &str) -> Option<PathBuf> {
    let rd = fs::read_dir(dir).ok()?;
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if e.file_name().to_string_lossy().eq_ignore_ascii_case(name) {
                return Some(p);
            }
            if let Some(hit) = find_dir_recursive(&p, name) {
                return Some(hit);
            }
        }
    }
    None
}

/// Download and atomically apply launcher (+ optional kernel & shader-replace) update without touching saves, cache, or mods.
pub fn perform_self_update_with_progress<F>(
    root_dir: &Path,
    launcher_zip_url: &str,
    kernel_zip_url: &str,
    emit: F,
) -> Result<String, String>
where
    F: Fn(DownloadProgress) + Send + Sync,
{
    if launcher_zip_url.trim().is_empty() {
        return Err("该版本未提供自动更新包，请点击「夸克网盘」或「发布页」手动下载".into());
    }
    let cur_exe = std::env::current_exe().map_err(|e| format!("定位当前启动器路径失败: {e}"))?;
    // Stage inside the launcher's own whitelisted folder first so AV won't quarantine unsigned EXEs in %TEMP%
    let preferred_staging = root_dir.join(format!("_update_tmp_{}", std::process::id()));
    let staging = if fs::create_dir_all(&preferred_staging).is_ok() {
        preferred_staging
    } else {
        let fb = std::env::temp_dir().join(format!("ccf_self_update_{}", std::process::id()));
        fs::create_dir_all(&fb).map_err(|e| format!("创建临时更新目录失败: {e}"))?;
        fb
    };

    // 1. Download & verify launcher update (~6.4 MB expected for smooth progress bar)
    let l_zip = staging.join("launcher.zip");
    let via = download_with_mirrors_progress(launcher_zip_url, &l_zip, 90, 6_670_000, &emit)?;
    emit(DownloadProgress {
        phase: "extract".into(),
        percent: 93,
        downloaded_mb: 0.0,
        total_mb: 0.0,
        speed_mb_s: 0.0,
        mirror: via.clone(),
        detail: "下载完成，正在校验签名头并无损替换启动器...".into(),
    });
    let l_dir = staging.join("launcher_extracted");
    extract_zip_ps(&l_zip, &l_dir)?;

    let new_exe = find_file_recursive(&l_dir, &|n| {
        let low = n.to_ascii_lowercase();
        low.ends_with(".exe") && !low.starts_with("vodka") && !low.starts_with("larp")
    })
    .ok_or_else(|| "更新包中未找到新版启动器可执行文件".to_string())?;
    verify_pe_exe(&new_exe, 500_000)?;

    // 2. Optional kernel + shader-replace update (only when Release publishes a small KernelUpdate zip)
    let mut kernel_updated = false;
    if !kernel_zip_url.trim().is_empty() {
        let k_zip = staging.join("kernel.zip");
        if download_with_mirrors(kernel_zip_url, &k_zip, 180).is_ok() {
            let k_dir = staging.join("kernel_extracted");
            if extract_zip_ps(&k_zip, &k_dir).is_ok() {
                if let Some(new_vodka) = find_file_recursive(&k_dir, &|n| {
                    n.eq_ignore_ascii_case("vodka.exe")
                }) {
                    if verify_pe_exe(&new_vodka, 5_000_000).is_ok() {
                        let live_vodka = root_dir.join("vodka.exe");
                        if live_vodka.is_file() {
                            let _ = fs::copy(&live_vodka, root_dir.join("vodka.exe.bak"));
                        }
                        if fs::copy(&new_vodka, &live_vodka).is_ok() {
                            kernel_updated = true;
                        }
                    }
                }
                if let Some(new_sr) = find_dir_recursive(&k_dir, "shader-replace") {
                    let live_sr = root_dir.join("shader-replace");
                    let tmp_sr = root_dir.join("shader-replace.new");
                    let bak_sr = root_dir.join("shader-replace.bak");
                    let _ = fs::remove_dir_all(&tmp_sr);
                    if copy_dir_recursive(&new_sr, &tmp_sr).is_ok() {
                        let _ = fs::remove_dir_all(&bak_sr);
                        if live_sr.is_dir() {
                            let _ = fs::rename(&live_sr, &bak_sr);
                        }
                        if fs::rename(&tmp_sr, &live_sr).is_err() && bak_sr.is_dir() {
                            let _ = fs::rename(&bak_sr, &live_sr);
                        }
                    }
                }
            }
        }
    }

    // 3. Atomic Windows self-replace: rename running exe -> .old, copy new exe into place, relaunch
    let old_exe = PathBuf::from(format!("{}.old", cur_exe.to_string_lossy()));
    let _ = fs::remove_file(&old_exe);
    fs::rename(&cur_exe, &old_exe)
        .map_err(|e| format!("无法替换当前启动器（请确认未以只读运行或被杀软拦截）: {e}"))?;

    if let Err(e) = fs::copy(&new_exe, &cur_exe) {
        // Immediate rollback on failure
        let _ = fs::rename(&old_exe, &cur_exe);
        return Err(format!("写入新版启动器失败，已自动回滚原版本: {e}"));
    }

    let _ = fs::remove_dir_all(&staging);

    // Relaunch the updated binary and let caller exit cleanly
    let _ = Command::new(&cur_exe)
        .current_dir(cur_exe.parent().unwrap_or(root_dir))
        .spawn();

    emit(DownloadProgress {
        phase: "done".into(),
        percent: 100,
        downloaded_mb: 0.0,
        total_mb: 0.0,
        speed_mb_s: 0.0,
        mirror: via.clone(),
        detail: format!("已通过【{via}】更新完毕，正在自动重启新版启动器..."),
    });

    Ok(format!(
        "已通过【{via}】完成无损更新（{}），正在自动重启并自动清理替换新版着色器（存档/缓存/MOD 完整保留）...",
        if kernel_updated {
            "启动器 + 内核已同步升级"
        } else {
            "启动器已升级"
        }
    ))
}

#[allow(dead_code)]
pub fn perform_self_update(
    root_dir: &Path,
    launcher_zip_url: &str,
    kernel_zip_url: &str,
) -> Result<String, String> {
    perform_self_update_with_progress(root_dir, launcher_zip_url, kernel_zip_url, |_| {})
}

fn is_vodka_v077_binary(vodka_exe: &Path) -> bool {
    let Ok(bytes) = fs::read(vodka_exe) else {
        return false;
    };
    bytes.windows(19).any(|w| w == b"VODKA-BUILD-ID:v077")
        || bytes.windows(12).any(|w| w == b"vodka 0.7.7\0")
        || bytes.windows(11).any(|w| w == b"vodka 0.7.7")
}

/// Automatically deletes stale pre-v0.7.7 shader-replace files and deploys the exact 183 official
/// v0.7.7 shader-replace files (incl. nvidia-od) on startup when a v0.7.7 vodka.exe is present.
/// This makes one-click updates from v1.0.3/v1.0.5/v1.0.6 100% automatic with zero manual steps.
pub fn ensure_v077_shaders_synced(root_dir: &Path) -> bool {
    let live_vodka = root_dir.join("vodka.exe");
    if !live_vodka.is_file() {
        return false;
    }
    let live_sr = root_dir.join("shader-replace");
    let marker = live_sr.join(".v077_synced");
    let key_new = live_sr.join("6f225b641c5b0708.compute.dxil");
    let key_od = live_sr.join("nvidia-od").join("191ecaed66eea3b1.compute.dxil");
    if marker.is_file() && key_new.is_file() && key_od.is_file() {
        return false;
    }
    if !is_vodka_v077_binary(&live_vodka) {
        return false;
    }

    let tmp_zip = std::env::temp_dir().join(format!("ccf_v077_sr_{}.zip", std::process::id()));
    let tmp_sr = root_dir.join("shader-replace.v077_new");
    let bak_sr = root_dir.join("shader-replace.bak_old");
    if fs::write(&tmp_zip, V077_SHADERS_ZIP).is_err() {
        return false;
    }
    let ok_extract = extract_zip_ps(&tmp_zip, &tmp_sr).is_ok();
    let _ = fs::remove_file(&tmp_zip);
    if !ok_extract || !tmp_sr.join("6f225b641c5b0708.compute.dxil").is_file() {
        let _ = fs::remove_dir_all(&tmp_sr);
        return false;
    }

    let _ = fs::remove_dir_all(&bak_sr);
    let had_old = live_sr.is_dir();
    if had_old && fs::rename(&live_sr, &bak_sr).is_err() {
        let _ = fs::remove_dir_all(&tmp_sr);
        return false;
    }
    if fs::rename(&tmp_sr, &live_sr).is_err() {
        if had_old && bak_sr.is_dir() {
            let _ = fs::rename(&bak_sr, &live_sr);
        }
        let _ = fs::remove_dir_all(&tmp_sr);
        return false;
    }
    let _ = fs::write(&marker, b"v0.7.7-183-synced\n");
    let _ = fs::remove_dir_all(&bak_sr);
    true
}

/// Offline one-click deployment of the bundled 183 official VODKA v0.7.7 shader-replace files
/// into `target_sr_dir` (e.g. `<root>/engines/vodka/v0.7.7/shader-replace` or `<root>/shader-replace`).
pub fn deploy_v077_shaders_to(target_sr_dir: &Path) -> Result<usize, String> {
    let tmp_zip = std::env::temp_dir().join(format!("ccf_v077_sr_deploy_{}.zip", std::process::id()));
    let tmp_sr = target_sr_dir.with_extension("v077_deploy_tmp");
    let _ = fs::remove_dir_all(&tmp_sr);
    fs::write(&tmp_zip, V077_SHADERS_ZIP)
        .map_err(|e| format!("写入内置着色器压缩包失败: {e}"))?;
    let res = extract_zip_ps(&tmp_zip, &tmp_sr);
    let _ = fs::remove_file(&tmp_zip);
    res?;
    if !tmp_sr.join("6f225b641c5b0708.compute.dxil").is_file() {
        let _ = fs::remove_dir_all(&tmp_sr);
        return Err("内置着色器包完整性校验失败".into());
    }
    if let Some(p) = target_sr_dir.parent() {
        let _ = fs::create_dir_all(p);
    }
    let bak = target_sr_dir.with_extension("v077_deploy_bak");
    let _ = fs::remove_dir_all(&bak);
    let had_old = target_sr_dir.is_dir();
    if had_old {
        fs::rename(target_sr_dir, &bak)
            .map_err(|e| format!("备份旧着色器目录失败: {e}"))?;
    }
    if let Err(e) = fs::rename(&tmp_sr, target_sr_dir) {
        if had_old && bak.is_dir() {
            let _ = fs::rename(&bak, target_sr_dir);
        }
        let _ = fs::remove_dir_all(&tmp_sr);
        return Err(format!("部署着色器目录失败: {e}"));
    }
    let _ = fs::write(target_sr_dir.join(".v077_synced"), b"v0.7.7-183-synced\n");
    let _ = fs::remove_dir_all(&bak);
    let count = fs::read_dir(target_sr_dir)
        .map(|rd| rd.flatten().count())
        .unwrap_or(183);
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_and_quark_extraction_work() {
        assert!(is_newer_version("v2.0.1", "2.0.0"));
        assert!(is_newer_version("v2.0.1-amd", "2.0.0"));
        assert!(!is_newer_version("v2.0.0", "2.0.0"));
        assert!(!is_newer_version("v1.0.7", "2.0.0"));

        let body = "## 国内高速下载\n夸克网盘：https://pan.quark.cn/s/abc123XYZ999 提取码：8899\n欢迎测试！";
        let (url, code) = extract_quark_link(body);
        assert_eq!(url, "https://pan.quark.cn/s/abc123XYZ999");
        assert_eq!(code, "8899");

        // Unified single-channel update routing for all GPU vendors (N/A/I)
        assert!(!resolve_target_amd("amd", false));
        assert!(!resolve_target_amd("amd", true));
        assert!(!resolve_target_amd("nvidia", false));
        assert!(!resolve_target_amd("intel", false));
    }

    #[test]
    fn ensure_v077_shaders_synced_replaces_stale_shaders_automatically() {
        let tmp = std::env::temp_dir().join(format!("ccf_sr_sync_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let sr = tmp.join("shader-replace");
        fs::create_dir_all(&sr).unwrap();
        let stale = sr.join("1d7b30217b395cd8.vertex.dxil");
        fs::write(&stale, b"old-v076-shader").unwrap();
        fs::write(tmp.join("vodka.exe"), b"MZ...VODKA-BUILD-ID:v077v3zh-20261217;...").unwrap();

        assert!(ensure_v077_shaders_synced(&tmp));
        assert!(!stale.exists(), "stale v0.7.6 shader must be removed automatically");
        assert!(sr.join("6f225b641c5b0708.compute.dxil").is_file());
        assert!(sr.join("nvidia-od").join("191ecaed66eea3b1.compute.dxil").is_file());
        assert!(sr.join(".v077_synced").is_file());
        assert!(!ensure_v077_shaders_synced(&tmp));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn rank_raced_mirrors_prefers_fastest_and_demotes_dead_nodes() {
        let ranked = rank_raced_mirrors(vec![
            (0, "https://dead.example/", "Dead", 0.0),
            (1, "https://mid.example/", "Mid", 6_500_000.0),
            (2, "https://fast.example/", "Fast", 12_400_000.0),
            (3, "https://slow.example/", "Slow", 800_000.0),
        ]);
        assert_eq!(ranked[0].1, "Fast");
        assert_eq!(ranked[1].1, "Mid");
        assert_eq!(ranked[2].1, "Slow");
        assert_eq!(ranked[3].1, "Dead");
    }

    #[test]
    fn verify_zip_archive_rejects_html_and_truncated_files_and_extracts_utf8_natively() {
        let tmp = std::env::temp_dir().join(format!("ccf_native_zip_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        // 1. Reject HTTP 200 HTML rate-limit page disguised as .zip
        let html_fake = tmp.join("fake_html.zip");
        fs::write(&html_fake, "<html><body>429 Too Many Requests</body></html>".repeat(50)).unwrap();
        assert!(verify_zip_archive(&html_fake).is_err());

        // 2. Reject truncated ZIP (starts with PK but missing EOCD)
        let trunc = tmp.join("trunc.zip");
        let mut tbytes = vec![0u8; 2048];
        tbytes[..4].copy_from_slice(b"PK\x03\x04");
        fs::write(&trunc, &tbytes).unwrap();
        assert!(verify_zip_archive(&trunc).is_err());

        // 3. Extract bundled v077 shader ZIP natively with zero PowerShell
        let real_zip = tmp.join("real.zip");
        fs::write(&real_zip, V077_SHADERS_ZIP).unwrap();
        let cnt = verify_zip_archive(&real_zip).expect("valid zip must pass verification");
        assert!(cnt >= 180);
        let ex_dir = tmp.join("测试 中文目录(1)");
        let out_cnt = extract_zip_native(&real_zip, &ex_dir).expect("native pure-Rust unzip must succeed");
        assert!(out_cnt >= 180);
        assert!(ex_dir.join("6f225b641c5b0708.compute.dxil").is_file());

        let _ = fs::remove_dir_all(&tmp);
    }
}
