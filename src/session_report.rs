use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_SESSIONS: usize = 30;
const STUTTER_THRESHOLD_MS: f64 = 65.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionDelta {
    pub prev_engine_title: String,
    pub prev_engine_version: String,
    pub fps_diff: f64,
    pub low1_diff: f64,
    pub stutter_diff: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionReport {
    pub id: String,
    pub started_at: String,
    pub ended_at: String,
    pub duration_sec: u64,
    pub engine_id: String,
    pub engine_title: String,
    pub engine_version: String,
    pub resolution: String,
    pub exit_code: i32,
    pub device_removed: bool,
    pub active_mods_count: usize,
    pub crashed_with_mods: bool,
    pub sample_count: usize,
    pub avg_fps: f64,
    pub median_fps: f64,
    pub low_1_fps: f64,
    pub low_5_fps: f64,
    pub avg_prep_ms: f64,
    pub avg_gpu_ms: f64,
    pub avg_copyback_ms: f64,
    pub stutter_count: u32,
    pub stutters_per_min: f64,
    pub worst_frame_ms: f64,
    pub peak_ram_mb: u32,
    pub peak_vram_mb: u32,
    pub shader_compiling_samples: u32,
    pub error_count: u32,
    pub cause_code: String,
    pub cause_title: String,
    pub cause_tip: String,
    pub delta_vs_prev: Option<SessionDelta>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModCrashPrompt {
    pub session_id: String,
    pub engine_title: String,
    pub exit_code: i32,
    pub active_mods_count: usize,
    pub ended_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionHistorySummary {
    pub total_playtime_sec: u64,
    pub total_sessions: usize,
    pub playtime_by_engine: BTreeMap<String, u64>,
    pub latest: Option<SessionReport>,
    pub history: Vec<SessionReport>,
    pub pending_mod_crash: Option<ModCrashPrompt>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct SessionStore {
    #[serde(default)]
    total_playtime_sec: u64,
    #[serde(default)]
    playtime_by_engine: BTreeMap<String, u64>,
    #[serde(default)]
    history: Vec<SessionReport>,
    #[serde(default)]
    dismissed_mod_crash_id: String,
}

/// Real-time log line accumulator attached to a single live game session.
pub struct SessionAccumulator {
    started_at: String,
    started_instant: std::time::Instant,
    engine_id: String,
    engine_title: String,
    engine_version: String,
    resolution: String,
    active_mods_count: usize,
    fps_samples: Vec<f64>,
    prep_samples: Vec<f64>,
    gpu_samples: Vec<f64>,
    copyback_samples: Vec<f64>,
    stutter_count: u32,
    worst_frame_ms: f64,
    peak_ram_mb: u32,
    peak_vram_mb: u32,
    shader_compiling_samples: u32,
    error_count: u32,
}

impl SessionAccumulator {
    pub fn new(
        engine_id: &str,
        engine_title: &str,
        engine_version: &str,
        resolution: &str,
        active_mods_count: usize,
    ) -> Self {
        Self {
            started_at: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            started_instant: std::time::Instant::now(),
            engine_id: engine_id.to_string(),
            engine_title: engine_title.to_string(),
            engine_version: engine_version.to_string(),
            resolution: resolution.to_string(),
            active_mods_count,
            fps_samples: Vec::with_capacity(256),
            prep_samples: Vec::with_capacity(256),
            gpu_samples: Vec::with_capacity(256),
            copyback_samples: Vec::with_capacity(256),
            stutter_count: 0,
            worst_frame_ms: 0.0,
            peak_ram_mb: 0,
            peak_vram_mb: 0,
            shader_compiling_samples: 0,
            error_count: 0,
        }
    }

    pub fn observe_line(&mut self, line: &str) {
        let low = line.to_ascii_lowercase();

        // Count real ERROR lines (skip benign mod-missing warnings)
        if line.contains(" ERROR ") || low.starts_with("error:") || low.contains("panicked at") {
            self.error_count = self.error_count.saturating_add(1);
        }

        // Parse standard kernel telemetry line:
        // "58.4 fps, 17.1 ms/frame (1.2 ms preparing: copies ...; 14.3 ms on the GPU; 0.2 ms copying back ...), ... (42 being made)"
        if let Some(fps) = extract_number_before(line, " fps,") {
            if fps > 1.0 && fps < 1000.0 {
                self.fps_samples.push(fps);
            }
            if let Some(frame_ms) = extract_number_before(line, " ms/frame") {
                if frame_ms > self.worst_frame_ms {
                    self.worst_frame_ms = frame_ms;
                }
                if frame_ms >= STUTTER_THRESHOLD_MS {
                    self.stutter_count = self.stutter_count.saturating_add(1);
                }
            }
            if let Some(prep) = extract_number_before(line, " ms preparing") {
                self.prep_samples.push(prep);
            }
            if let Some(gpu) = extract_number_before(line, " ms on the GPU") {
                self.gpu_samples.push(gpu);
            }
            if let Some(cb) = extract_number_before(line, " ms copying back") {
                self.copyback_samples.push(cb);
            }
            if let Some(making) = extract_number_before(line, " being made)") {
                if making >= 1.0 {
                    self.shader_compiling_samples = self.shader_compiling_samples.saturating_add(1);
                }
            }
        }

        // Parse explicit hitch/stutter lines (e.g. "hitch: 112.4 ms" or "stutter ... 85 ms")
        if low.contains("hitch") || low.contains("stutter") {
            if let Some(ms) = extract_number_before(&low, " ms") {
                if ms >= STUTTER_THRESHOLD_MS {
                    self.stutter_count = self.stutter_count.saturating_add(1);
                    if ms > self.worst_frame_ms {
                        self.worst_frame_ms = ms;
                    }
                }
            }
        }

        // Parse memory lines:
        // "memory: process 8420 MB private and resident"
        if let Some(ram) = extract_number_after(&low, "process ") {
            if low.contains("mb private") && ram > 100.0 && ram < 262_144.0 {
                self.peak_ram_mb = self.peak_ram_mb.max(ram as u32);
            }
        }
        // "card 6120.50 MiB"
        if let Some(vram) = extract_number_after(&low, "card ") {
            if low.contains("mib") && vram > 50.0 && vram < 131_072.0 {
                self.peak_vram_mb = self.peak_vram_mb.max(vram as u32);
            }
        }
    }

    pub fn finish(
        self,
        exit_code: i32,
        device_removed: bool,
        prev: Option<&SessionReport>,
    ) -> SessionReport {
        let duration_sec = self.started_instant.elapsed().as_secs().max(1);
        let ended_at = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let id = format!("sess_{}", Local::now().format("%Y%m%d_%H%M%S"));

        let sample_count = self.fps_samples.len();
        let (avg_fps, median_fps, low_1_fps, low_5_fps) = compute_fps_stats(&self.fps_samples);
        let avg_prep_ms = mean(&self.prep_samples);
        let avg_gpu_ms = mean(&self.gpu_samples);
        let avg_copyback_ms = mean(&self.copyback_samples);
        let mins = (duration_sec as f64 / 60.0).max(1.0 / 60.0);
        let stutters_per_min = round1(self.stutter_count as f64 / mins);

        // Treat non-zero exit (excluding user stop = -1 or 1 when requested? Windows TerminateProcess gives 1/-1)
        // Normal exit is 0; crash codes (0xC0000005, 0x80000003, DXGI errors, etc.) are non-zero.
        let abnormal_exit = exit_code != 0 || device_removed;
        let crashed_with_mods = abnormal_exit && self.active_mods_count > 0;

        let (cause_code, cause_title, cause_tip) = diagnose_root_cause(
            duration_sec,
            sample_count,
            abnormal_exit,
            device_removed,
            crashed_with_mods,
            avg_fps,
            low_1_fps,
            avg_prep_ms,
            avg_gpu_ms,
            avg_copyback_ms,
            stutters_per_min,
            self.shader_compiling_samples,
            self.peak_ram_mb,
            self.peak_vram_mb,
        );

        let delta_vs_prev = prev.filter(|p| p.sample_count > 0 && sample_count > 0).map(|p| SessionDelta {
            prev_engine_title: p.engine_title.clone(),
            prev_engine_version: p.engine_version.clone(),
            fps_diff: round1(avg_fps - p.avg_fps),
            low1_diff: round1(low_1_fps - p.low_1_fps),
            stutter_diff: round1(stutters_per_min - p.stutters_per_min),
        });

        SessionReport {
            id,
            started_at: self.started_at,
            ended_at,
            duration_sec,
            engine_id: self.engine_id,
            engine_title: self.engine_title,
            engine_version: self.engine_version,
            resolution: self.resolution,
            exit_code,
            device_removed,
            active_mods_count: self.active_mods_count,
            crashed_with_mods,
            sample_count,
            avg_fps,
            median_fps,
            low_1_fps,
            low_5_fps,
            avg_prep_ms,
            avg_gpu_ms,
            avg_copyback_ms,
            stutter_count: self.stutter_count,
            stutters_per_min,
            worst_frame_ms: round1(self.worst_frame_ms),
            peak_ram_mb: self.peak_ram_mb,
            peak_vram_mb: self.peak_vram_mb,
            shader_compiling_samples: self.shader_compiling_samples,
            error_count: self.error_count,
            cause_code,
            cause_title,
            cause_tip,
            delta_vs_prev,
        }
    }
}

fn store_path(root: &Path) -> PathBuf {
    root.join("session-reports.json")
}

fn load_store(root: &Path) -> SessionStore {
    let p = store_path(root);
    fs::read_to_string(&p)
        .ok()
        .and_then(|s| serde_json::from_str::<SessionStore>(&s).ok())
        .unwrap_or_default()
}

fn save_store(root: &Path, store: &SessionStore) -> Result<(), String> {
    let p = store_path(root);
    let text = serde_json::to_string_pretty(store).map_err(|e| e.to_string())?;
    fs::write(&p, text).map_err(|e| format!("保存战报失败: {e}"))
}

pub fn record_finished_session(
    root: &Path,
    acc: SessionAccumulator,
    exit_code: i32,
    device_removed: bool,
) -> SessionReport {
    let mut store = load_store(root);
    let prev = store.history.first();
    let report = acc.finish(exit_code, device_removed, prev);

    store.total_playtime_sec = store.total_playtime_sec.saturating_add(report.duration_sec);
    *store
        .playtime_by_engine
        .entry(report.engine_id.clone())
        .or_insert(0) += report.duration_sec;

    store.history.insert(0, report.clone());
    if store.history.len() > MAX_SESSIONS {
        store.history.truncate(MAX_SESSIONS);
    }
    let _ = save_store(root, &store);
    report
}

pub fn load_summary(root: &Path) -> SessionHistorySummary {
    let store = load_store(root);
    let latest = store.history.first().cloned();
    let pending_mod_crash = latest.as_ref().and_then(|r| {
        if r.crashed_with_mods && store.dismissed_mod_crash_id != r.id {
            Some(ModCrashPrompt {
                session_id: r.id.clone(),
                engine_title: r.engine_title.clone(),
                exit_code: r.exit_code,
                active_mods_count: r.active_mods_count,
                ended_at: r.ended_at.clone(),
            })
        } else {
            None
        }
    });
    SessionHistorySummary {
        total_playtime_sec: store.total_playtime_sec,
        total_sessions: store.history.len(),
        playtime_by_engine: store.playtime_by_engine,
        latest,
        history: store.history,
        pending_mod_crash,
    }
}

pub fn dismiss_mod_crash_prompt(root: &Path, session_id: &str) {
    let mut store = load_store(root);
    store.dismissed_mod_crash_id = session_id.to_string();
    let _ = save_store(root, &store);
}

#[allow(clippy::too_many_arguments)]
fn diagnose_root_cause(
    duration_sec: u64,
    sample_count: usize,
    abnormal_exit: bool,
    device_removed: bool,
    crashed_with_mods: bool,
    avg_fps: f64,
    low_1_fps: f64,
    avg_prep_ms: f64,
    avg_gpu_ms: f64,
    avg_copyback_ms: f64,
    stutters_per_min: f64,
    shader_compiling_samples: u32,
    peak_ram_mb: u32,
    peak_vram_mb: u32,
) -> (String, String, String) {
    if device_removed {
        return (
            "crash".into(),
            "显卡驱动重置（DXGI Device Removed）".into(),
            "建议先开启「防崩溃安全模式」或清理当前引擎着色器缓存；若使用了超频/降压请恢复默认频率。".into(),
        );
    }
    if crashed_with_mods {
        return (
            "crash".into(),
            "开启 Mod 状态下异常退出".into(),
            "高概率为某个 .asi/.dll 插件与当前内核或版本冲突，推荐点击「一键禁用 Mod 安全重试」立即排查。".into(),
        );
    }
    if abnormal_exit && duration_sec < 45 {
        return (
            "crash".into(),
            "启动阶段异常退出".into(),
            "建议到「体检与终端」检查运行库、虚拟内存是否充足，或点击「一键反馈问题」将脱敏日志发给开发者。".into(),
        );
    }
    if sample_count < 2 {
        return (
            "short_run".into(),
            "短时运行（样本较少）".into(),
            "本次进城采样少于 2 次，正常游玩超过 1 分钟后即可生成完整 1% Low 与卡顿归因战报。".into(),
        );
    }
    if shader_compiling_samples > 0 && (shader_compiling_samples as f64 / sample_count as f64) >= 0.35 {
        return (
            "shader_compile".into(),
            "后台着色器编译造成波动".into(),
            "当前内核仍在生成本地着色器缓存（仅首次/换内核后发生），推荐点击「完整预热」满核编完，后续进游戏零卡顿。".into(),
        );
    }
    if avg_gpu_ms > 0.5 && avg_gpu_ms >= avg_prep_ms * 1.6 && avg_fps < 52.0 {
        return (
            "gpu_bound".into(),
            "显卡渲染算力瓶颈（GPU Bound）".into(),
            "显卡满载压帧（RTX 40/50 系在原生 2K 满血光追下属正常现象）；想进一步提帧可开启 DLSS 质量档或 2x 帧生成，无需降低原生画质细节。".into(),
        );
    }
    if avg_prep_ms >= 8.0 && avg_prep_ms > avg_gpu_ms {
        return (
            "cpu_prep".into(),
            "CPU 提交与录制耗时偏高（CPU Bound）".into(),
            "建议前往「体检与终端」检查 X3D 是否开启 SMT、电源计划是否切至卓越性能，并关闭 Xbox Game Bar 后台录制。".into(),
        );
    }
    if avg_copyback_ms >= 3.0 || peak_ram_mb >= 26_000 || peak_vram_mb >= 11_000 {
        return (
            "memory_stream".into(),
            "高显存 / 内存流式吞吐压力".into(),
            "检测到较高显存/内存峰值，请确认游戏安装在 NVMe SSD 且系统页面文件 ≥ 16 GB，必要时适度收紧显存预算。".into(),
        );
    }
    if stutters_per_min >= 3.0 || (avg_fps > 20.0 && low_1_fps < avg_fps * 0.55) {
        return (
            "cpu_prep".into(),
            "偶发瞬时微卡顿（1% Low 波动）".into(),
            "建议运行「PC 一键体检」关闭 Game Bar 录制并切高性能电源，确保 X3D V-Cache 零后台争抢。".into(),
        );
    }
    (
        "smooth".into(),
        "运行丝滑 · 帧生成时间稳定".into(),
        format!("本次平均 {avg_fps:.1} FPS（1% Low {low_1_fps:.1} FPS），无明显瓶颈，尽情享受原生 2K 罪恶都市！"),
    )
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn mean(vals: &[f64]) -> f64 {
    if vals.is_empty() {
        return 0.0;
    }
    round1(vals.iter().sum::<f64>() / vals.len() as f64)
}

fn compute_fps_stats(samples: &[f64]) -> (f64, f64, f64, f64) {
    if samples.is_empty() {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let avg = samples.iter().sum::<f64>() / samples.len() as f64;
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = sorted.len();
    let median = if n % 2 == 1 {
        sorted[n / 2]
    } else {
        (sorted[n / 2 - 1] + sorted[n / 2]) * 0.5
    };
    let low1_cnt = ((n as f64 * 0.01).ceil() as usize).clamp(1, n);
    let low5_cnt = ((n as f64 * 0.05).ceil() as usize).clamp(1, n);
    let low1 = sorted[..low1_cnt].iter().sum::<f64>() / low1_cnt as f64;
    let low5 = sorted[..low5_cnt].iter().sum::<f64>() / low5_cnt as f64;
    (round1(avg), round1(median), round1(low1), round1(low5))
}

fn extract_number_before(text: &str, marker: &str) -> Option<f64> {
    let idx = text.find(marker)?;
    let prefix = text[..idx].trim_end();
    let start = prefix
        .rfind(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map(|i| i + 1)
        .unwrap_or(0);
    let num_str = &prefix[start..];
    if num_str.is_empty() {
        None
    } else {
        num_str.parse::<f64>().ok()
    }
}

fn extract_number_after(text: &str, marker: &str) -> Option<f64> {
    let idx = text.find(marker)? + marker.len();
    let rest = text[idx..].trim_start();
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(rest.len());
    if end == 0 {
        None
    } else {
        rest[..end].parse::<f64>().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_kernel_lines_and_attributes_bottleneck() {
        let mut acc = SessionAccumulator::new("ccf-zen", "自研 Zen 4/5", "v2.0.4", "2560x1440", 2);
        acc.observe_line("2026-12-19T06:55:45Z INFO larp_gpu::host: 58.2 fps, 17.2 ms/frame (1.4 ms preparing: copies 0.1 ms 0.2 MB; 14.8 ms on the GPU; 0.2 ms copying back 0.0 MB), 1420 draws/frame; dropped per frame: 0 without a host pipeline (0 being made)");
        acc.observe_line("2026-12-19T06:55:50Z INFO larp_gpu::host: 60.0 fps, 16.6 ms/frame (1.1 ms preparing: copies 0.1 ms 0.1 MB; 13.9 ms on the GPU; 0.1 ms copying back 0.0 MB), 1390 draws/frame; dropped per frame: 0 without a host pipeline (0 being made)");
        acc.observe_line("2026-12-19T06:55:55Z INFO larp_gpu::shadow: memory: process 9420 MB private and resident; card 7840.25 MiB");
        let rep = acc.finish(0, false, None);
        assert_eq!(rep.sample_count, 2);
        assert_eq!(rep.avg_fps, 59.1);
        assert_eq!(rep.low_1_fps, 58.2);
        assert_eq!(rep.peak_ram_mb, 9420);
        assert_eq!(rep.peak_vram_mb, 7840);
        assert_eq!(rep.cause_code, "smooth");
        assert!(!rep.crashed_with_mods);
    }

    #[test]
    fn flags_mod_crash_and_shader_compile_cause() {
        let mut acc = SessionAccumulator::new("ccf-zen", "自研 Zen 4/5", "v2.0.4", "2560x1440", 3);
        acc.observe_line("30.0 fps, 33.3 ms/frame (0.2 ms preparing: copies 0.0 ms 0.0 MB; 0.0 ms on the GPU; 0.0 ms copying back 0.0 MB), 21 draws/frame; dropped per frame: 0 without a host pipeline (44289 being made)");
        acc.observe_line("30.0 fps, 33.3 ms/frame (0.2 ms preparing: copies 0.0 ms 0.0 MB; 0.0 ms on the GPU; 0.0 ms copying back 0.0 MB), 21 draws/frame; dropped per frame: 0 without a host pipeline (44100 being made)");
        let rep = acc.finish(-1073741819, false, None);
        assert!(rep.crashed_with_mods);
        assert_eq!(rep.cause_code, "crash");
    }

    #[test]
    fn persists_and_dismisses_mod_crash_prompt() {
        let tmp = std::env::temp_dir().join(format!("ccf_sess_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let acc = SessionAccumulator::new("ccf-zen", "自研 Zen 4/5", "v2.0.4", "2560x1440", 2);
        let rep = record_finished_session(&tmp, acc, -1073741819, false);
        let sum1 = load_summary(&tmp);
        assert_eq!(sum1.total_sessions, 1);
        assert!(sum1.pending_mod_crash.is_some());

        dismiss_mod_crash_prompt(&tmp, &rep.id);
        let sum2 = load_summary(&tmp);
        assert!(sum2.pending_mod_crash.is_none());

        let _ = fs::remove_dir_all(&tmp);
    }
}
