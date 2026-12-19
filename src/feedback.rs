use crate::config::LauncherState;
use crate::diag_export;
use crate::hardware::HardwareProfile;
use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const USER_AGENT: &str = concat!(
    "User-Agent: ChineseCanFly-Launcher/",
    env!("CARGO_PKG_VERSION")
);

pub const DEV_PRIMARY_EMAIL: &str = "1659545231@qq.com";
pub const DEV_CC_EMAIL: &str = "FantasticAboy1@gmail.com";

const MAX_LOG_BODY_CHARS: usize = 36_000;
const ACCOUNT_FILE_NAME: &str = "feedback-account.json";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FeedbackAccount {
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub logged_in: bool,
    #[serde(default)]
    pub registered_at: String,
    #[serde(default)]
    pub last_feedback_at: String,
    #[serde(default)]
    pub sent_count: u32,
    #[serde(default)]
    pub custom_webhook_url: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FeedbackAccountView {
    pub account: FeedbackAccount,
    pub dev_primary_email: String,
    pub dev_cc_email: String,
    pub gateway_label: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FeedbackLogPreview {
    pub env_summary: String,
    pub log_excerpt: String,
    pub full_text: String,
    pub error_count: usize,
    pub log_lines: usize,
    pub size_kb: f64,
    pub log_source: String,
    pub generated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FeedbackSendResult {
    pub delivered: bool,
    pub needs_activation: bool,
    pub message: String,
    pub gateway_reply: String,
    pub saved_report_path: String,
    pub zip_path: String,
    pub account: FeedbackAccount,
    pub preview: FeedbackLogPreview,
}

pub fn account_path(root: &Path) -> PathBuf {
    root.join(ACCOUNT_FILE_NAME)
}

pub fn validate_user_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let count = trimmed.chars().count();
    if count < 2 {
        return Err("请填写至少 2 个字符的用户 ID（昵称）".into());
    }
    if count > 32 {
        return Err("用户 ID（昵称）不能超过 32 个字符".into());
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err("用户 ID 不能包含控制字符".into());
    }
    Ok(trimmed.to_string())
}

pub fn validate_email(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 120 {
        return Err("请填写有效的邮箱地址（例如 123456@qq.com）".into());
    }
    if trimmed.chars().any(|c| c.is_whitespace() || !c.is_ascii()) {
        return Err("邮箱地址只能包含英文字符、数字和常见符号，不能含空格或中文标点".into());
    }
    let parts: Vec<&str> = trimmed.split('@').collect();
    if parts.len() != 2 {
        return Err("邮箱格式不正确，必须包含单个 @ 符号".into());
    }
    let (local, domain) = (parts[0], parts[1]);
    if local.is_empty()
        || domain.len() < 3
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
        || domain.contains("..")
    {
        return Err("邮箱域名格式不正确（例如 qq.com / 163.com / gmail.com）".into());
    }
    let tld = domain.rsplit('.').next().unwrap_or("");
    if tld.len() < 2 || !tld.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err("邮箱后缀不正确（例如 .com / .cn / .net）".into());
    }
    Ok(trimmed.to_string())
}

fn durable_write_json(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
    }
    let tmp = path.with_extension("json.tmp");
    {
        let mut f = File::create(&tmp).map_err(|e| format!("写入邮箱账号临时文件失败: {e}"))?;
        f.write_all(text.as_bytes())
            .map_err(|e| format!("写入邮箱账号数据失败: {e}"))?;
        f.sync_all().map_err(|e| format!("刷新邮箱账号磁盘缓存失败: {e}"))?;
    }
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
        fs::write(path, text.as_bytes()).map_err(|e| format!("保存邮箱账号失败: {e}"))?;
    }
    Ok(())
}

pub fn load_account(root: &Path) -> FeedbackAccount {
    let p = account_path(root);
    let Ok(raw) = fs::read_to_string(&p) else {
        return FeedbackAccount::default();
    };
    serde_json::from_str::<FeedbackAccount>(&raw).unwrap_or_default()
}

pub fn save_account(root: &Path, acc: &FeedbackAccount) -> Result<(), String> {
    let text = serde_json::to_string_pretty(acc).map_err(|e| e.to_string())?;
    durable_write_json(&account_path(root), &text)
}

pub fn build_account_view(root: &Path) -> FeedbackAccountView {
    let acc = load_account(root);
    let gateway_label = if !acc.custom_webhook_url.trim().is_empty() {
        format!("自定义网关 ({})", acc.custom_webhook_url.trim())
    } else {
        "免密码直发通道 (FormSubmit HTTPS)".to_string()
    };
    FeedbackAccountView {
        account: acc,
        dev_primary_email: DEV_PRIMARY_EMAIL.to_string(),
        dev_cc_email: DEV_CC_EMAIL.to_string(),
        gateway_label,
    }
}

pub fn register_or_login(
    root: &Path,
    user_id: &str,
    email: &str,
) -> Result<FeedbackAccountView, String> {
    let clean_id = validate_user_id(user_id)?;
    let clean_email = validate_email(email)?;
    let mut acc = load_account(root);
    let is_new = acc.registered_at.is_empty() || !acc.email.eq_ignore_ascii_case(&clean_email);
    acc.user_id = clean_id;
    acc.email = clean_email;
    acc.logged_in = true;
    if is_new {
        acc.registered_at = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    }
    save_account(root, &acc)?;
    Ok(build_account_view(root))
}

pub fn logout_account(root: &Path) -> Result<FeedbackAccountView, String> {
    let mut acc = load_account(root);
    acc.logged_in = false;
    save_account(root, &acc)?;
    Ok(build_account_view(root))
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let head: String = s.chars().take(max_chars).collect();
    format!("{head}\n... (日志已按邮箱体积上限自动截断，完整记录请查看本地排障 ZIP)")
}

fn collect_log_excerpt(root: &Path, terminal_text: &str) -> (String, usize, usize, String) {
    let launcher_log = root.join("logs").join("launcher.log");
    let prepare_log = root.join("logs").join("prepare-shaders.log");

    let (raw_log, source_label) = if let Ok(txt) = fs::read_to_string(&launcher_log) {
        if !txt.trim().is_empty() {
            (txt, "logs/launcher.log".to_string())
        } else if !terminal_text.trim().is_empty() {
            (terminal_text.to_string(), "实时终端输出".to_string())
        } else {
            (String::new(), "无历史运行日志".to_string())
        }
    } else if !terminal_text.trim().is_empty() {
        (terminal_text.to_string(), "实时终端输出".to_string())
    } else if let Ok(txt) = fs::read_to_string(&prepare_log) {
        (txt, "logs/prepare-shaders.log".to_string())
    } else {
        (String::new(), "无历史运行日志".to_string())
    };

    let clean = diag_export::sanitize_text(&raw_log);
    let all_lines: Vec<&str> = clean.lines().collect();
    // Slice from the last launcher session start marker so old historical sessions never contaminate
    // the current problem report or inflate error counts.
    let session_start_idx = if source_label == "logs/launcher.log" {
        all_lines
            .iter()
            .rposition(|l| l.contains("[launcher] Vice Turbo Launcher started"))
            .unwrap_or(0)
    } else {
        0
    };
    let sliced = session_start_idx > 0;
    let lines = &all_lines[session_start_idx..];
    let total_lines = lines.len();

    let mut error_lines: Vec<String> = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        let low = line.to_ascii_lowercase();
        if low.contains("[advisor]")
            || low.contains("可能导致")
            || low.contains("may cause")
            || low.contains("nv-profile")
            || low.contains("着色器堆")
            || low.contains("shader heap")
        {
            continue;
        }
        if low.contains("device removed")
            || low.contains("device_removed")
            || low.contains("device_hung")
            || low.contains("device_reset")
            || low.contains("0x887a")
            || low.contains("id 1047")
            || low.contains("panic")
            || low.contains("fatal")
            || low.contains(" error")
            || low.starts_with("error")
            || low.contains("[error]")
            || low.contains("no room")
            || low.contains("finished (exit=")
            || low.contains("crash")
        {
            error_lines.push(format!("L{}: {}", idx + 1, line));
        }
    }
    let error_count = error_lines.len();
    if error_lines.len() > 80 {
        error_lines = error_lines.split_off(error_lines.len() - 80);
    }

    let scope_note = if sliced { "，已自动切片最近一次启动会话" } else { "" };
    let mut out = String::new();
    out.push_str(&format!(
        "=== 关键错误与警告摘要（共命中 {error_count} 条，来源：{source_label}，本局计 {total_lines} 行{scope_note}）===\n"
    ));
    if error_lines.is_empty() {
        out.push_str("(未检测到明显报错关键词)\n");
    } else {
        for e in &error_lines {
            out.push_str(e);
            out.push('\n');
        }
    }

    let tail_count = 120usize;
    let start_tail = lines.len().saturating_sub(tail_count);
    out.push_str(&format!(
        "\n=== 运行日志末尾 {} 行 ===\n",
        lines.len() - start_tail
    ));
    if lines.is_empty() {
        out.push_str("(当前尚无运行日志记录)\n");
    } else {
        for line in &lines[start_tail..] {
            out.push_str(line);
            out.push('\n');
        }
    }

    let clean_term = diag_export::sanitize_text(terminal_text.trim());
    if source_label == "logs/launcher.log" && !clean_term.is_empty() {
        let term_lines: Vec<&str> = clean_term.lines().collect();
        let t_start = term_lines.len().saturating_sub(30);
        if term_lines.len() > 1 {
            out.push_str("\n=== 实时终端最新 30 行 ===\n");
            for line in &term_lines[t_start..] {
                out.push_str(line);
                out.push('\n');
            }
        }
    }

    (
        truncate_chars(&out, MAX_LOG_BODY_CHARS),
        error_count,
        total_lines,
        source_label,
    )
}

pub fn build_feedback_preview(
    root: &Path,
    st: &LauncherState,
    hw: &HardwareProfile,
    terminal_text: &str,
) -> FeedbackLogPreview {
    let now_str = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let acc = load_account(root);
    let active_ver = st
        .engine_versions
        .get(&st.active_engine)
        .map(String::as_str)
        .unwrap_or("未选");

    let mut env_summary = String::new();
    env_summary.push_str(&format!(
        "启动器版本: v{} | 采集时间: {}\n",
        crate::updater::APP_VERSION,
        now_str
    ));
    if acc.logged_in && !acc.user_id.is_empty() {
        env_summary.push_str(&format!("反馈用户: {} <{}>\n", acc.user_id, acc.email));
    }
    env_summary.push_str(&format!(
        "当前启动项: {} | 内核版本: {} | 激活预设: {}\n",
        st.active_engine, active_ver, st.active_preset
    ));
    env_summary.push_str(&format!(
        "显卡硬件: {} ({}, {} GB VRAM)\n",
        hw.gpu_name, hw.gpu_vendor, hw.vram_gb
    ));
    env_summary.push_str(&format!(
        "处理器与内存: {} ({} 线程) | 系统内存 {} GB ({} {} MT/s) | 显示器 {}x{} @ {}Hz\n",
        hw.cpu_name,
        hw.cpu_threads,
        hw.ram_total_gb,
        hw.ram_type,
        hw.ram_speed_mt,
        hw.monitor_width,
        hw.monitor_height,
        hw.monitor_hz
    ));
    env_summary.push_str(&format!(
        "核心画面参数: 分辨率={} | 光追={} | 控制台={} | 显存预算={}MB | 录制线程={} | 异步计算={} | 撕裂={}\n",
        st.resolution,
        st.rt,
        st.console,
        st.card_budget,
        st.subrender_workers,
        st.async_compute,
        st.allow_tearing
    ));
    let snap_path = root.join("logs").join("launch_snapshot.json");
    if let Ok(raw_snap) = fs::read_to_string(&snap_path) {
        if let Ok(v) = serde_json::from_str::<Value>(&raw_snap) {
            let sha = v.get("sha256").and_then(|x| x.as_str()).unwrap_or("");
            let fam = v.get("version_family").and_then(|x| x.as_str()).unwrap_or("");
            let ts = v.get("timestamp").and_then(|x| x.as_str()).unwrap_or("");
            if !sha.is_empty() || !fam.is_empty() {
                env_summary.push_str(&format!(
                    "最近一次启动快照: 时间={} | 版本族={} | 内核SHA256前16={}\n",
                    ts,
                    fam,
                    &sha[..sha.len().min(16)]
                ));
            }
        }
    }

    let env_summary = diag_export::sanitize_text(&env_summary);
    let (log_excerpt, error_count, log_lines, log_source) =
        collect_log_excerpt(root, terminal_text);

    let full_text = format!(
        "================ 中国人能飞 2.0 玩家问题反馈日志 ================\n\
         收件邮箱: {DEV_PRIMARY_EMAIL} (抄送: {DEV_CC_EMAIL})\n\
         {env_summary}\n\
         {log_excerpt}"
    );
    let size_kb = ((full_text.len() as f64) / 1024.0 * 10.0).round() / 10.0;

    FeedbackLogPreview {
        env_summary,
        log_excerpt,
        full_text,
        error_count,
        log_lines,
        size_kb,
        log_source,
        generated_at: now_str,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum GatewayOutcome {
    Delivered(String),
    NeedsActivation(String),
    Failed(String),
}

pub(crate) fn parse_gateway_response(http_code: u16, body: &str) -> GatewayOutcome {
    let trimmed = body.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        let msg = v
            .get("message")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let low = msg.to_ascii_lowercase();
        let ok_flag = v
            .get("success")
            .map(|x| {
                x.as_bool().unwrap_or(false)
                    || x.as_str()
                        .is_some_and(|s| s.eq_ignore_ascii_case("true"))
            })
            .unwrap_or(false);
        if low.contains("activation") || low.contains("confirm") || low.contains("activate") {
            return GatewayOutcome::NeedsActivation(if msg.is_empty() {
                "FormSubmit 已发送一次性激活确认邮件".into()
            } else {
                msg
            });
        }
        if ok_flag && (200..300).contains(&http_code) {
            return GatewayOutcome::Delivered(if msg.is_empty() {
                "邮件已成功投递".into()
            } else {
                msg
            });
        }
        if !msg.is_empty() {
            return GatewayOutcome::Failed(format!("HTTP {http_code}: {msg}"));
        }
    }
    let low = trimmed.to_ascii_lowercase();
    if low.contains("activation") || low.contains("activate form") {
        return GatewayOutcome::NeedsActivation(trimmed.chars().take(160).collect());
    }
    if (200..300).contains(&http_code) {
        return GatewayOutcome::Delivered(if trimmed.is_empty() {
            format!("HTTP {http_code} OK")
        } else {
            trimmed.chars().take(160).collect()
        });
    }
    GatewayOutcome::Failed(format!(
        "网关返回 HTTP {http_code}: {}",
        trimmed.chars().take(160).collect::<String>()
    ))
}

fn post_json_with_curl(url: &str, payload_file: &Path) -> Result<(u16, String), String> {
    let data_arg = format!("@{}", payload_file.to_string_lossy());
    let out = Command::new("curl.exe")
        .args([
            "-sS",
            "-L",
            "--connect-timeout",
            "10",
            "--max-time",
            "25",
            "-X",
            "POST",
            "-H",
            USER_AGENT,
            "-H",
            "Content-Type: application/json",
            "-H",
            "Accept: application/json",
            "-H",
            "Origin: https://github.com/Seve11en/ChineseCanFly",
            "-H",
            "Referer: https://github.com/Seve11en/ChineseCanFly",
            "--data-binary",
            &data_arg,
            "-w",
            "\n__HTTP_CODE__:%{http_code}",
            url,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("调用 curl.exe 失败: {e}"))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!(
            "网络连接失败 (curl code={}): {}",
            out.status.code().unwrap_or(-1),
            if stderr.is_empty() {
                "无法连接邮件转发网关，请检查网络或先点「读取并复制日志」手动发送"
            } else {
                &stderr
            }
        ));
    }

    let raw = String::from_utf8_lossy(&out.stdout).to_string();
    let marker = "\n__HTTP_CODE__:";
    if let Some(pos) = raw.rfind(marker) {
        let body = raw[..pos].to_string();
        let code_str = raw[pos + marker.len()..].trim();
        let code = code_str.parse::<u16>().unwrap_or(0);
        Ok((code, body))
    } else {
        Ok((200, raw))
    }
}

pub fn send_feedback_report(
    root: &Path,
    st: &LauncherState,
    hw: &HardwareProfile,
    category: &str,
    note: &str,
    terminal_text: &str,
    also_export_zip: bool,
) -> Result<FeedbackSendResult, String> {
    let mut acc = load_account(root);
    if !acc.logged_in || acc.user_id.trim().is_empty() || acc.email.trim().is_empty() {
        return Err("请先在上方填写用户 ID（取名）和邮箱完成登录后再一键反馈问题".into());
    }
    let clean_id = validate_user_id(&acc.user_id)?;
    let clean_email = validate_email(&acc.email)?;

    let cat = if category.trim().is_empty() {
        "运行问题反馈"
    } else {
        category.trim()
    };
    let clean_note = if note.trim().is_empty() {
        "(玩家未填写额外文字说明，请直接查阅下方日志与硬件环境摘要)".to_string()
    } else {
        diag_export::sanitize_text(note.trim())
    };

    let preview = build_feedback_preview(root, st, hw, terminal_text);

    let logs_dir = root.join("logs");
    let _ = fs::create_dir_all(&logs_dir);
    let report_path = logs_dir.join("last_feedback_report.txt");
    let full_backup = format!(
        "问题分类: {cat}\n玩家ID: {clean_id}\n联系邮箱: {clean_email}\n问题描述: {clean_note}\n\n{}",
        preview.full_text
    );
    let _ = fs::write(&report_path, full_backup.as_bytes());

    let zip_path = if also_export_zip {
        diag_export::export_diagnostic_zip(root, st, hw)
            .map(|r| r.zip_path)
            .unwrap_or_default()
    } else {
        String::new()
    };

    let active_ver = st
        .engine_versions
        .get(&st.active_engine)
        .map(String::as_str)
        .unwrap_or("default");
    let short_gpu = hw.gpu_name.replace("NVIDIA GeForce ", "");
    let subject = format!(
        "[中国人能飞反馈][{cat}] {clean_id} | {} ({active_ver}) | {short_gpu}",
        st.active_engine
    );

    let payload = json!({
        "name": clean_id,
        "email": clean_email,
        "_replyto": clean_email,
        "_cc": DEV_CC_EMAIL,
        "_subject": subject,
        "_template": "box",
        "_captcha": "false",
        "用户ID": clean_id,
        "联系邮箱": clean_email,
        "问题分类": cat,
        "问题描述": clean_note,
        "启动器与硬件摘要": preview.env_summary,
        "脱敏日志内容": preview.log_excerpt,
    });

    let payload_file = logs_dir.join(".feedback_payload.json");
    let payload_str = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
    fs::write(&payload_file, payload_str.as_bytes())
        .map_err(|e| format!("写入反馈临时负载失败: {e}"))?;

    let target_url = if !acc.custom_webhook_url.trim().is_empty() {
        acc.custom_webhook_url.trim().to_string()
    } else {
        format!("https://formsubmit.co/ajax/{DEV_PRIMARY_EMAIL}")
    };

    let post_res = post_json_with_curl(&target_url, &payload_file);
    let _ = fs::remove_file(&payload_file);

    let (http_code, body) = post_res?;
    match parse_gateway_response(http_code, &body) {
        GatewayOutcome::Delivered(reply) => {
            acc.last_feedback_at = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
            acc.sent_count = acc.sent_count.saturating_add(1);
            let _ = save_account(root, &acc);
            Ok(FeedbackSendResult {
                delivered: true,
                needs_activation: false,
                message: format!(
                    "反馈已成功发送至开发者邮箱 {DEV_PRIMARY_EMAIL}（同时抄送 {DEV_CC_EMAIL}）！如需追踪回复请留意你的邮箱 {clean_email}"
                ),
                gateway_reply: reply,
                saved_report_path: report_path.to_string_lossy().to_string(),
                zip_path,
                account: acc,
                preview,
            })
        }
        GatewayOutcome::NeedsActivation(reply) => {
            acc.last_feedback_at = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
            let _ = save_account(root, &acc);
            Ok(FeedbackSendResult {
                delivered: false,
                needs_activation: true,
                message: format!(
                    "仅需首次激活一次：已向开发者邮箱 {DEV_PRIMARY_EMAIL} 发送确认邮件，点一次激活链接后，以后所有玩家反馈都将永久直接送达收件箱（无需再次认证）"
                ),
                gateway_reply: reply,
                saved_report_path: report_path.to_string_lossy().to_string(),
                zip_path,
                account: acc,
                preview,
            })
        }
        GatewayOutcome::Failed(err) => Err(format!(
            "发送失败：{err}（脱敏日志已备份到 logs\\last_feedback_report.txt，你可点「读取并复制日志」手动发送）"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn email_and_id_validation_rejects_bad_inputs() {
        assert!(validate_user_id("A").is_err());
        assert!(validate_user_id("  ").is_err());
        assert_eq!(validate_user_id("  阿伟_9800X3D ").unwrap(), "阿伟_9800X3D");

        assert!(validate_email("41211@。xxx").is_err());
        assert!(validate_email("not-an-email").is_err());
        assert!(validate_email("a@b").is_err());
        assert!(validate_email("a@.com").is_err());
        assert_eq!(
            validate_email(" 1659545231@qq.com ").unwrap(),
            "1659545231@qq.com"
        );
        assert_eq!(
            validate_email("FantasticAboy1@gmail.com").unwrap(),
            "FantasticAboy1@gmail.com"
        );
    }

    #[test]
    fn register_persist_reload_and_logout_round_trip() {
        let tmp = std::env::temp_dir().join(format!(
            "ccf_feedback_nopass_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let view = register_or_login(&tmp, "测试玩家01", "41211@qq.com").unwrap();
        assert!(view.account.logged_in);
        assert_eq!(view.account.user_id, "测试玩家01");
        assert_eq!(view.account.email, "41211@qq.com");
        assert_eq!(view.dev_primary_email, DEV_PRIMARY_EMAIL);
        assert_eq!(view.dev_cc_email, DEV_CC_EMAIL);

        let reloaded = load_account(&tmp);
        assert!(reloaded.logged_in);
        assert_eq!(reloaded.user_id, "测试玩家01");
        assert_eq!(reloaded.email, "41211@qq.com");

        let logged_out = logout_account(&tmp).unwrap();
        assert!(!logged_out.account.logged_in);
        assert_eq!(logged_out.account.user_id, "测试玩家01");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn build_feedback_preview_sanitizes_and_extracts_errors() {
        let tmp = std::env::temp_dir().join(format!(
            "ccf_feedback_log_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("logs")).unwrap();
        fs::write(
            tmp.join("logs").join("launcher.log"),
            "INFO boot ok\nERROR DXGI_ERROR_DEVICE_REMOVED 0x887A0005\nINFO frame=100\n",
        )
        .unwrap();

        let hw = crate::hardware::detect_hardware();
        let st = crate::config::load_state(&tmp, &hw);
        let preview = build_feedback_preview(&tmp, &st, &hw, "");
        assert_eq!(preview.error_count, 1);
        assert_eq!(preview.log_lines, 3);
        assert_eq!(preview.log_source, "logs/launcher.log");
        assert!(preview.log_excerpt.contains("DXGI_ERROR_DEVICE_REMOVED"));
        assert!(preview.full_text.contains(DEV_PRIMARY_EMAIL));
        assert!(preview.full_text.contains(DEV_CC_EMAIL));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parse_gateway_response_handles_success_and_activation() {
        assert!(matches!(
            parse_gateway_response(200, r#"{"success":"true","message":"The form was submitted successfully."}"#),
            GatewayOutcome::Delivered(_)
        ));
        assert!(matches!(
            parse_gateway_response(200, r#"{"success":"false","message":"This form needs Activation. We've sent you an email containing an 'Activate Form' link."}"#),
            GatewayOutcome::NeedsActivation(_)
        ));
        assert!(matches!(
            parse_gateway_response(500, r#"{"success":"false","message":"Server busy"}"#),
            GatewayOutcome::Failed(_)
        ));
    }

    #[test]
    fn collect_log_excerpt_slices_latest_session_and_skips_advisor() {
        let tmp = std::env::temp_dir().join(format!(
            "ccf_feedback_slice_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("logs")).unwrap();
        let log = "\
[launcher] Vice Turbo Launcher started (play:old@1)
ERROR old_session_crash 0x887A0005
[launcher] play:old@1 finished (exit=1, device_removed=true)

[launcher] Vice Turbo Launcher started (play:ccf-zen@v204)
[stdout] [advisor] NVIDIA 着色器堆仍为默认 512 MiB（可能导致 0x887A0005 设备丢失崩溃）。
[stdout] INFO world entered ok
";
        fs::write(tmp.join("logs").join("launcher.log"), log).unwrap();

        let (excerpt, err_cnt, lines, _) = collect_log_excerpt(&tmp, "");
        assert_eq!(err_cnt, 0, "advisor hint and old session errors must not be counted");
        assert_eq!(lines, 3, "should only count lines from latest session");
        assert!(!excerpt.contains("old_session_crash"));
        assert!(excerpt.contains("已自动切片最近一次启动会话"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
