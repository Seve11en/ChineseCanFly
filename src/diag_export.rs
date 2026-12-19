use crate::config::LauncherState;
use crate::hardware::HardwareProfile;
use crate::health;
use chrono::Local;
use serde::Serialize;
use std::fs;
use std::path::Path;
use winreg::enums::*;
use winreg::RegKey;

#[derive(Debug, Clone, Serialize)]
pub struct DiagExportResult {
    pub zip_path: String,
    pub zip_name: String,
    pub size_kb: u64,
    pub entry_count: usize,
    pub message: String,
}

fn query_registry_driver_version(gpu_name: &str) -> Option<String> {
    let base = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}")
        .ok()?;
    let target = gpu_name.to_ascii_lowercase();
    for sub in base.enum_keys().flatten() {
        if sub.len() != 4 || !sub.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(k) = base.open_subkey(&sub) else { continue };
        let Ok(desc) = k.get_value::<String, _>("DriverDesc") else { continue };
        let low = desc.to_ascii_lowercase();
        if low == target || low.contains(&target) || target.contains(&low) {
            if let Ok(ver) = k.get_value::<String, _>("DriverVersion") {
                return Some(ver);
            }
        }
    }
    None
}

fn replace_case_insensitive(input: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return input.to_string();
    }
    let low_in = input.to_ascii_lowercase();
    let low_nd = needle.to_ascii_lowercase();
    if !low_in.contains(&low_nd) {
        return input.to_string();
    }
    // Safe ASCII-length-matching scan; fall back to exact match if non-ASCII lengths diverge.
    if low_in.len() != input.len() || low_nd.len() != needle.len() {
        return input.replace(needle, replacement);
    }
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while let Some(pos) = low_in[i..].find(&low_nd) {
        out.push_str(&input[i..i + pos]);
        out.push_str(replacement);
        i += pos + needle.len();
    }
    out.push_str(&input[i..]);
    out
}

pub fn sanitize_text(raw: &str) -> String {
    let mut s = raw.to_string();
    if let Ok(prof) = std::env::var("USERPROFILE") {
        let trimmed = prof.trim();
        if !trimmed.is_empty() {
            s = replace_case_insensitive(&s, &trimmed.replace('\\', "\\\\"), r"C:\\Users\\<USER>");
            s = replace_case_insensitive(&s, trimmed, r"C:\Users\<USER>");
            s = replace_case_insensitive(&s, &trimmed.replace('\\', "/"), "C:/Users/<USER>");
        }
    }
    if let Ok(user) = std::env::var("USERNAME") {
        let u = user.trim();
        if u.len() >= 2 && !u.eq_ignore_ascii_case("user") && !u.eq_ignore_ascii_case("admin") {
            let p1 = format!(r"\Users\{u}\");
            let p2 = format!(r"\\Users\\{u}\\");
            let p3 = format!("/Users/{u}/");
            s = replace_case_insensitive(&s, &p1, r"\Users\<USER>\");
            s = replace_case_insensitive(&s, &p2, r"\\Users\\<USER>\\");
            s = replace_case_insensitive(&s, &p3, "/Users/<USER>/");
        }
    }
    if let Ok(pc) = std::env::var("COMPUTERNAME") {
        let c = pc.trim();
        if c.len() >= 3 {
            s = replace_case_insensitive(&s, c, "<PC>");
        }
    }
    s
}

fn extract_log_excerpt(log_path: &Path, tail_lines: usize) -> String {
    let Ok(raw) = fs::read_to_string(log_path) else {
        return format!("(未找到日志文件: {})\r\n", log_path.file_name().and_then(|n| n.to_str()).unwrap_or("log"));
    };
    let lines: Vec<&str> = raw.lines().collect();
    let mut errors: Vec<String> = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        let low = line.to_ascii_lowercase();
        if low.contains("device removed")
            || low.contains("device_removed")
            || low.contains("device_hung")
            || low.contains("device_reset")
            || low.contains("0x887a")
            || low.contains("panic")
            || low.contains("fatal")
            || low.contains("error")
            || low.contains("no room")
            || low.contains("finished (exit=")
        {
            errors.push(format!("L{}: {}", idx + 1, line));
        }
    }
    if errors.len() > 300 {
        errors = errors.split_off(errors.len() - 300);
    }

    let start_tail = lines.len().saturating_sub(tail_lines);
    let mut out = String::new();
    out.push_str(&format!(
        "=== 关键错误/警告摘要（共 {} 条，总日志 {} 行） ===\r\n",
        errors.len(),
        lines.len()
    ));
    if errors.is_empty() {
        out.push_str("(未检测到明显报错关键词)\r\n");
    } else {
        for e in &errors {
            out.push_str(e);
            out.push_str("\r\n");
        }
    }
    out.push_str(&format!("\r\n=== 日志末尾 {} 行 ===\r\n", lines.len() - start_tail));
    for line in &lines[start_tail..] {
        out.push_str(line);
        out.push_str("\r\n");
    }
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

/// Minimal standards-compliant PKZIP writer (Store method 0 + IEEE CRC-32 + UTF-8 flag 0x0800).
/// Zero external crates; opens natively in Windows Explorer, 7-Zip, WinRAR, macOS, and Linux.
fn write_store_zip(zip_path: &Path, entries: &[(&str, Vec<u8>)]) -> Result<(), String> {
    let mut buf: Vec<u8> = Vec::with_capacity(64 * 1024);
    let mut central: Vec<u8> = Vec::with_capacity(4096);

    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        let crc = crc32(data);
        let size = data.len() as u32;
        let local_offset = buf.len() as u32;

        // Local file header (30 bytes + filename + data)
        buf.extend_from_slice(&0x0403_4B50u32.to_le_bytes()); // signature
        buf.extend_from_slice(&20u16.to_le_bytes());          // version needed (2.0)
        buf.extend_from_slice(&0x0800u16.to_le_bytes());      // UTF-8 filename flag
        buf.extend_from_slice(&0u16.to_le_bytes());           // compression: 0 (store)
        buf.extend_from_slice(&0u16.to_le_bytes());           // mod time
        buf.extend_from_slice(&0x5990u16.to_le_bytes());      // mod date
        buf.extend_from_slice(&crc.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());           // compressed size
        buf.extend_from_slice(&size.to_le_bytes());           // uncompressed size
        buf.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());           // extra len
        buf.extend_from_slice(name_bytes);
        buf.extend_from_slice(data);

        // Central directory header (46 bytes + filename)
        central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());      // version made by
        central.extend_from_slice(&20u16.to_le_bytes());      // version needed
        central.extend_from_slice(&0x0800u16.to_le_bytes());  // UTF-8 flag
        central.extend_from_slice(&0u16.to_le_bytes());       // store
        central.extend_from_slice(&0u16.to_le_bytes());       // mod time
        central.extend_from_slice(&0x5990u16.to_le_bytes());  // mod date
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());       // extra len
        central.extend_from_slice(&0u16.to_le_bytes());       // comment len
        central.extend_from_slice(&0u16.to_le_bytes());       // disk start
        central.extend_from_slice(&0u16.to_le_bytes());       // internal attr
        central.extend_from_slice(&0u32.to_le_bytes());       // external attr
        central.extend_from_slice(&local_offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let cd_offset = buf.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    buf.extend_from_slice(&central);

    // End of central directory record (22 bytes)
    buf.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());               // disk number
    buf.extend_from_slice(&0u16.to_le_bytes());               // disk with CD
    buf.extend_from_slice(&count.to_le_bytes());              // entries on disk
    buf.extend_from_slice(&count.to_le_bytes());              // total entries
    buf.extend_from_slice(&cd_size.to_le_bytes());
    buf.extend_from_slice(&cd_offset.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());               // comment len

    if let Some(parent) = zip_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建日志目录失败: {e}"))?;
    }
    fs::write(zip_path, &buf).map_err(|e| format!("写入排障 ZIP 失败: {e}"))
}

pub fn export_diagnostic_zip(
    root: &Path,
    st: &LauncherState,
    hw: &HardwareProfile,
) -> Result<DiagExportResult, String> {
    let report = health::run_health_check(root, Path::new(&st.cache_dir), hw);
    let live_drv = report
        .gpu
        .as_ref()
        .map(|g| g.driver.clone())
        .filter(|d| !d.is_empty() && d != "AMD" && d != "INTEL" && d != "NVIDIA")
        .or_else(|| query_registry_driver_version(&hw.gpu_name))
        .unwrap_or_else(|| "未知".into());

    let now = Local::now();
    let stamp = now.format("%Y%m%d_%H%M%S").to_string();

    let mut summary = String::new();
    summary.push_str("======================================================\r\n");
    summary.push_str(concat!("  中国人能飞启动器 v", env!("CARGO_PKG_VERSION"), " · 三引擎脱敏排障报告\r\n"));
    summary.push_str(&format!("  当前启动项: {} (版本: {})\r\n", st.active_engine, st.engine_versions.get(&st.active_engine).map(String::as_str).unwrap_or("未选")));
    summary.push_str(&format!("  共享存档目录: {}\r\n", sanitize_text(&st.data_dir)));
    summary.push_str(&format!("  共享 MOD 目录: {}\r\n", sanitize_text(&st.mods_dir)));
    summary.push_str(&format!("  共享着色器根: {}\r\n", sanitize_text(&st.cache_dir)));
    summary.push_str(&format!("  导出时间: {}\r\n", now.format("%Y-%m-%d %H:%M:%S")));
    summary.push_str("  隐私声明: 已自动脱敏本机用户名与电脑名，不包含任何游戏存档\r\n");
    summary.push_str("======================================================\r\n\r\n");

    summary.push_str("【硬件信息】\r\n");
    summary.push_str(&format!("显卡型号: {} ({})\r\n", hw.gpu_name, hw.gpu_vendor));
    summary.push_str(&format!("显存容量: {} MB ({} GB)\r\n", hw.vram_total_mb, hw.vram_gb));
    summary.push_str(&format!("显卡驱动: {}\r\n", live_drv));
    summary.push_str(&format!(
        "硬件能力: DLSS={} | DLSS-FG={} | 硬件光追={} | Reflex={}\r\n",
        hw.supports_dlss, hw.supports_dlss_fg, hw.supports_hw_rt, hw.supports_reflex
    ));
    summary.push_str(&format!("处理器  : {} ({} 线程)\r\n", hw.cpu_name, hw.cpu_threads));
    summary.push_str(&format!("主显示器: {}x{} @ {} Hz\r\n\r\n", hw.monitor_width, hw.monitor_height, hw.monitor_hz));

    summary.push_str("【当前启动器配置】\r\n");
    summary.push_str(&format!("内核标识: {} ({})\r\n", report.build_label, report.build_id));
    summary.push_str(&format!("激活预设: {}\r\n", st.active_preset));
    summary.push_str(&format!(
        "核心参数: console={} | res={} | cardBudget={} MB | subrender={} | rt={} | asyncCompute={} | allowTearing={}\r\n",
        st.console, st.resolution, st.card_budget, st.subrender_workers, st.rt, st.async_compute, st.allow_tearing
    ));
    summary.push_str(&format!("着色器缓存大小: {:.2} GB\r\n", report.cache_total_gb));
    summary.push_str(&format!("电源计划: {}\r\n", report.power_plan));
    if st.env_flags.is_empty() {
        summary.push_str("底层实验环境变量: 全部关闭（纯净安全状态）\r\n\r\n");
    } else {
        summary.push_str("底层实验环境变量:\r\n");
        for (k, v) in &st.env_flags {
            summary.push_str(&format!("  - {k}={v}\r\n"));
        }
        summary.push_str("\r\n");
    }

    summary.push_str("【9 项运行库体检结果】\r\n");
    for it in &report.items {
        summary.push_str(&format!("  [{}] {}: {}\r\n", it.status.to_uppercase(), it.name, it.detail));
    }

    let mut entries: Vec<(&str, Vec<u8>)> = Vec::new();
    entries.push(("01_硬件与体检摘要.txt", sanitize_text(&summary).into_bytes()));

    let cfg_path = root.join("launcher-config.json");
    if let Ok(txt) = fs::read_to_string(&cfg_path) {
        entries.push(("02_launcher-config.json", sanitize_text(&txt).into_bytes()));
    }

    let ini_path = Path::new(&st.data_dir).join("7952987A").join("settings.ini");
    if let Ok(txt) = fs::read_to_string(&ini_path) {
        entries.push(("03_settings.ini", sanitize_text(&txt).into_bytes()));
    }

    let bind_path = root.join("bindings.ini");
    if let Ok(txt) = fs::read_to_string(&bind_path) {
        entries.push(("04_bindings.ini", sanitize_text(&txt).into_bytes()));
    }

    let main_log = root.join("logs").join("launcher.log");
    let excerpt = extract_log_excerpt(&main_log, 500);
    entries.push(("05_launcher_error_excerpt.log", sanitize_text(&excerpt).into_bytes()));

    let prep_log = root.join("logs").join("prepare-shaders.log");
    if prep_log.is_file() {
        let p_ex = extract_log_excerpt(&prep_log, 120);
        entries.push(("06_prepare_shaders_excerpt.log", sanitize_text(&p_ex).into_bytes()));
    }

    let zip_name = format!("中国人能飞-排障报告-{stamp}.zip");
    let zip_path = root.join("logs").join(&zip_name);
    write_store_zip(&zip_path, &entries)?;

    let size_bytes = fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0);
    let size_kb = (size_bytes + 1023) / 1024;
    let zip_path_str = zip_path.to_string_lossy().to_string();

    Ok(DiagExportResult {
        zip_path: zip_path_str,
        zip_name: zip_name.clone(),
        size_kb,
        entry_count: entries.len(),
        message: format!("已生成脱敏排障包 {zip_name}（{size_kb} KB，不含存档），已在文件夹中选中！"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_standard_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn store_zip_has_valid_signatures() {
        let tmp = std::env::temp_dir().join("ccf_diag_test.zip");
        let entries = vec![("hello.txt", b"hello world".to_vec())];
        write_store_zip(&tmp, &entries).unwrap();
        let bytes = fs::read(&tmp).unwrap();
        assert_eq!(&bytes[0..4], b"PK\x03\x04");
        assert!(bytes.windows(4).any(|w| w == b"PK\x05\x06"));
        let _ = fs::remove_file(&tmp);
    }
}
