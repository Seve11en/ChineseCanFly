use crate::config::LauncherState;
use crate::engines::{self, EngineAdaptiveProfile, ResolvedEngineBinary};
use crate::hardware::HardwareProfile;
use crate::health;
use crate::saves_mods;
use crate::session_report::{self, SessionAccumulator, SessionReport};
use serde_json::json;
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::thread;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const ABOVE_NORMAL_PRIORITY_CLASS: u32 = 0x0000_8000;
const DXGI_DEVICE_REMOVED: i32 = 0x887A_0005_u32 as i32;
const DXGI_DEVICE_HUNG: i32 = 0x887A_0006_u32 as i32;
const DXGI_DEVICE_RESET: i32 = 0x887A_0007_u32 as i32;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetDiskFreeSpaceExW(
        lp_directory_name: *const u16,
        lp_free_bytes_available_to_caller: *mut u64,
        lp_total_number_of_bytes: *mut u64,
        lp_total_number_of_free_bytes: *mut u64,
    ) -> i32;
}

fn free_disk_gb(path: &Path) -> Option<u64> {
    let dir = if path.exists() {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    let mut wide: Vec<u16> = dir.as_os_str().to_string_lossy().encode_utf16().collect();
    wide.push(0);
    let mut avail: u64 = 0;
    let mut total: u64 = 0;
    let mut free: u64 = 0;
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut free) };
    if ok != 0 {
        Some(avail / (1024 * 1024 * 1024))
    } else {
        None
    }
}

fn is_device_removed_line(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    // Ignore startup advisor / diagnostic hints mentioning 0x887A0005 as a potential risk
    // (e.g. "[advisor] NVIDIA 着色器堆仍为默认 512 MiB（可能导致 0x887A0005 设备丢失崩溃）。")
    if low.contains("[advisor]")
        || low.contains("可能导致")
        || low.contains("may cause")
        || low.contains("nv-profile")
        || low.contains("着色器堆")
        || low.contains("shader heap")
    {
        return false;
    }
    low.contains("device removed")
        || low.contains("device_removed")
        || low.contains("device_hung")
        || low.contains("device_reset")
        || low.contains("0x887a0005")
        || low.contains("0x887a0006")
        || low.contains("0x887a0007")
}

pub struct Runner {
    active_pid: Arc<Mutex<Option<u32>>>,
    active_mode: Arc<Mutex<Option<String>>>,
}

impl Runner {
    pub fn new() -> Self {
        Self {
            active_pid: Arc::new(Mutex::new(None)),
            active_mode: Arc::new(Mutex::new(None)),
        }
    }

    pub fn status(&self) -> (bool, Option<String>, Option<u32>) {
        let pid = *self.active_pid.lock().unwrap();
        let mode = self.active_mode.lock().unwrap().clone();
        (pid.is_some(), mode, pid)
    }

    pub fn stop(&self) -> Result<String, String> {
        let pid_opt = *self.active_pid.lock().unwrap();
        let Some(pid) = pid_opt else {
            return Ok("当前没有运行中的进程".into());
        };
        let _ = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!(
                    "$p = Get-Process -Id {pid} -ErrorAction SilentlyContinue; if ($p) {{ if (-not $p.CloseMainWindow()) {{ Stop-Process -Id {pid} -Force }} }}"
                ),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        Ok(format!("已向进程 PID {pid} 发送关闭信号"))
    }

    pub fn launch_game<F, G>(
        &self,
        st: &LauncherState,
        hw: &HardwareProfile,
        on_line: F,
        on_exit: G,
    ) -> Result<u32, String>
    where
        F: Fn(String) + Send + Sync + 'static,
        G: Fn(i32, String, bool, Option<SessionReport>) + Send + 'static,
    {
        if self.active_pid.lock().unwrap().is_some() {
            return Err("已有游戏或预热任务正在运行，请先停止".into());
        }
        let root = Path::new(&st.root_dir);
        let resolved = engines::resolve_and_verify_for_launch(
            root,
            Path::new(&st.cache_dir),
            &st.active_engine,
            &st.engine_versions,
        )?;
        let game_exe = Path::new(&st.game_dir).join("game_scarlett_master.exe");
        if !game_exe.is_file() {
            return Err(format!("找不到游戏主程序: {}", game_exe.display()));
        }
        // P0-3: Automatic SHA-256 deduplicated safety snapshot before every game launch (keeps latest 10 unlocked).
        let _ = saves_mods::auto_backup_before_event(
            root,
            Path::new(&st.data_dir),
            &resolved.engine_id,
            "启动前自动快照",
            10,
        );
        ensure_shared_mods_visible(root, Path::new(&st.mods_dir), &resolved.exe_path);
        ensure_agility_sdk_visible(root, &resolved.exe_path);
        let _ = fs::create_dir_all(&st.data_dir);
        let _ = fs::create_dir_all(&resolved.cache_slot_dir);

        let active_mods_count = saves_mods::count_active_mods(Path::new(&st.mods_dir));
        let acc = SessionAccumulator::new(
            &resolved.engine_id,
            engines::engine_display_title(&resolved.engine_id),
            &resolved.version_tag,
            &st.resolution,
            active_mods_count,
        );

        let mut cmd = Command::new(&resolved.exe_path);
        cmd.current_dir(root);
        cmd.args([
            "run",
            &game_exe.to_string_lossy(),
            "--execute",
            "--console",
            &st.console,
            "--card-budget",
            &st.card_budget.to_string(),
            "--",
        ]);
        if st.skip_intro {
            cmd.arg("-skipToIIS");
        }
        for tok in st.extra_game_args.split_whitespace() {
            if !tok.is_empty() {
                cmd.arg(tok);
            }
        }
        let adaptive = engines::build_adaptive_engine_profile(
            hw,
            &resolved.engine_id,
            &resolved.version_tag,
            Some(&resolved.exe_path),
        );
        ensure_agility_sdk_visible(root, &resolved.exe_path);
        ensure_dlssg_synced(root);
        let applied_env = apply_common_env(&mut cmd, st, hw, &resolved, &adaptive);
        write_launch_snapshot(root, st, &resolved, &adaptive, &applied_env, "play");
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

        let child = cmd.spawn().map_err(|e| format!("启动游戏失败: {e}"))?;
        let pid = child.id();
        *self.active_pid.lock().unwrap() = Some(pid);
        *self.active_mode.lock().unwrap() = Some(format!("play:{}", resolved.engine_id));

        let log_file = root.join("logs").join("launcher.log");
        self.spawn_io_pump(
            child,
            root.to_path_buf(),
            log_file,
            true,
            format!("play:{}@{}", resolved.engine_id, resolved.version_tag),
            resolved.engine_id.clone(),
            resolved.sha256.clone(),
            Some(acc),
            on_line,
            on_exit,
        );
        Ok(pid)
    }

    pub fn prepare_shaders<F, G>(
        &self,
        st: &LauncherState,
        hw: &HardwareProfile,
        mode: &str,
        on_line: F,
        on_exit: G,
    ) -> Result<u32, String>
    where
        F: Fn(String) + Send + Sync + 'static,
        G: Fn(i32, String, bool, Option<SessionReport>) + Send + 'static,
    {
        if self.active_pid.lock().unwrap().is_some() {
            return Err("已有游戏或预热任务正在运行，请先停止".into());
        }
        let root = Path::new(&st.root_dir);
        let resolved = engines::resolve_and_verify_for_launch(
            root,
            Path::new(&st.cache_dir),
            &st.active_engine,
            &st.engine_versions,
        )?;
        let adaptive = engines::build_adaptive_engine_profile(
            hw,
            &resolved.engine_id,
            &resolved.version_tag,
            Some(&resolved.exe_path),
        );
        ensure_agility_sdk_visible(root, &resolved.exe_path);
        let pm = match mode {
            "balanced" | "fast" => mode,
            _ => "full",
        };
        let mut cmd = Command::new(&resolved.exe_path);
        cmd.current_dir(root);
        cmd.args(["prepare-shaders", &st.game_dir, "--prepare-mode", pm]);
        let applied_env = apply_common_env(&mut cmd, st, hw, &resolved, &adaptive);
        // P0-4: Full-core above-normal priority shader warmup on X3D CPUs
        cmd.env("LARP_SHADER_WORKERS", hw.cpu_threads.max(4).to_string());
        write_launch_snapshot(root, st, &resolved, &adaptive, &applied_env, &format!("prepare:{pm}"));
        cmd.creation_flags(CREATE_NO_WINDOW | ABOVE_NORMAL_PRIORITY_CLASS);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

        let child = cmd.spawn().map_err(|e| format!("启动着色器预热失败: {e}"))?;
        let pid = child.id();
        *self.active_pid.lock().unwrap() = Some(pid);
        *self.active_mode.lock().unwrap() = Some(format!("prepare:{pm}"));

        let log_file = root.join("logs").join("prepare-shaders.log");
        self.spawn_io_pump(
            child,
            root.to_path_buf(),
            log_file,
            false,
            format!("prepare:{pm}:{}", resolved.engine_id),
            resolved.engine_id.clone(),
            resolved.sha256.clone(),
            None,
            on_line,
            on_exit,
        );
        Ok(pid)
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_io_pump<F, G>(
        &self,
        mut child: Child,
        root_dir: PathBuf,
        log_path: std::path::PathBuf,
        append_log: bool,
        kind: String,
        engine_id: String,
        exe_sha256: String,
        session_acc: Option<SessionAccumulator>,
        on_line: F,
        on_exit: G,
    ) where
        F: Fn(String) + Send + Sync + 'static,
        G: Fn(i32, String, bool, Option<SessionReport>) + Send + 'static,
    {
        let active_pid = self.active_pid.clone();
        let active_mode = self.active_mode.clone();
        let on_line = Arc::new(on_line);
        let saw_dev_removed = Arc::new(AtomicBool::new(false));
        let acc_shared = session_acc.map(|a| Arc::new(Mutex::new(Some(a))));

        if let Some(parent) = log_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let writer = OpenOptions::new()
            .create(true)
            .write(true)
            .append(append_log)
            .truncate(!append_log)
            .open(&log_path)
            .ok()
            .map(|f| Arc::new(Mutex::new(f)));

        if let Some(ref w) = writer {
            if let Ok(mut f) = w.lock() {
                let _ = writeln!(f, "\n[launcher] Vice Turbo Launcher started ({kind})");
            }
        }

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let w1 = writer.clone();
        let cb1 = on_line.clone();
        let dr1 = saw_dev_removed.clone();
        let acc1 = acc_shared.clone();
        let t1 = stdout.map(|out| {
            thread::spawn(move || {
                let reader = BufReader::new(out);
                for line in reader.lines().map_while(Result::ok) {
                    let clean = strip_ansi(&line);
                    if is_device_removed_line(&clean) {
                        dr1.store(true, Ordering::Relaxed);
                    }
                    if let Some(ref a) = acc1 {
                        if let Ok(mut g) = a.lock() {
                            if let Some(ref mut acc) = *g {
                                acc.observe_line(&clean);
                            }
                        }
                    }
                    if let Some(ref w) = w1 {
                        if let Ok(mut f) = w.lock() {
                            let _ = writeln!(f, "[stdout] {clean}");
                        }
                    }
                    cb1(clean);
                }
            })
        });

        let w2 = writer.clone();
        let cb2 = on_line.clone();
        let dr2 = saw_dev_removed.clone();
        let acc2 = acc_shared.clone();
        let t2 = stderr.map(|err| {
            thread::spawn(move || {
                let reader = BufReader::new(err);
                for line in reader.lines().map_while(Result::ok) {
                    let clean = strip_ansi(&line);
                    if is_device_removed_line(&clean) {
                        dr2.store(true, Ordering::Relaxed);
                    }
                    if let Some(ref a) = acc2 {
                        if let Ok(mut g) = a.lock() {
                            if let Some(ref mut acc) = *g {
                                acc.observe_line(&clean);
                            }
                        }
                    }
                    if let Some(ref w) = w2 {
                        if let Ok(mut f) = w.lock() {
                            let _ = writeln!(f, "[stderr] {clean}");
                        }
                    }
                    cb2(clean);
                }
            })
        });

        thread::spawn(move || {
            let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
            if let Some(h) = t1 {
                let _ = h.join();
            }
            if let Some(h) = t2 {
                let _ = h.join();
            }
            let is_dr = saw_dev_removed.load(Ordering::Relaxed)
                || code == DXGI_DEVICE_REMOVED
                || code == DXGI_DEVICE_HUNG
                || code == DXGI_DEVICE_RESET;
            if let Some(ref w) = writer {
                if let Ok(mut f) = w.lock() {
                    let _ = writeln!(f, "[launcher] {kind} finished (exit={code}, device_removed={is_dr})");
                }
            }
            if code == 0 || kind.starts_with("play:") {
                if code == 0 {
                    health::mark_engine_warmed(&root_dir, &engine_id, &exe_sha256);
                }
            }
            let report = acc_shared
                .and_then(|a| a.lock().ok().and_then(|mut g| g.take()))
                .map(|acc| session_report::record_finished_session(&root_dir, acc, code, is_dr));
            *active_pid.lock().unwrap() = None;
            *active_mode.lock().unwrap() = None;
            on_exit(code, kind, is_dr, report);
        });
    }
}

fn ensure_dir_junction(link_path: &Path, target_dir: &Path) {
    let same = fs::canonicalize(link_path)
        .ok()
        .zip(fs::canonicalize(target_dir).ok())
        .is_some_and(|(a, b)| a == b);
    if same {
        return;
    }
    if link_path.exists() {
        let is_reparse = fs::symlink_metadata(link_path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        if is_reparse {
            let _ = fs::remove_dir(link_path);
        } else {
            // Only replace an empty directory; never destroy an existing non-empty local mods folder.
            let is_empty = fs::read_dir(link_path)
                .map(|mut rd| rd.next().is_none())
                .unwrap_or(false);
            if is_empty {
                let _ = fs::remove_dir(link_path);
            } else {
                return;
            }
        }
    }
    let _ = Command::new("cmd")
        .args([
            "/C",
            "mklink",
            "/J",
            &link_path.to_string_lossy(),
            &target_dir.to_string_lossy(),
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

fn sync_optional_mod_sidecar(src: &Path, dst: &Path) {
    if !src.is_file() {
        return;
    }
    let same_path = fs::canonicalize(src)
        .ok()
        .zip(fs::canonicalize(dst).ok())
        .is_some_and(|(a, b)| a == b);
    if same_path {
        return;
    }
    let need_copy = match (fs::metadata(src), fs::metadata(dst)) {
        (Ok(sm), Ok(dm)) => {
            sm.len() != dm.len()
                || sm
                    .modified()
                    .ok()
                    .zip(dm.modified().ok())
                    .is_some_and(|(st, dt)| st > dt)
        }
        (Ok(_), Err(_)) => true,
        _ => false,
    };
    if need_copy {
        let _ = fs::copy(src, dst);
    }
}

/// Detect whether an enabled `ViceHook.dll` (not `.disabled`) lives in `mods_dir`.
/// Upstream `larp` / `ccf-kernel` only delegates `.asi` mods (such as `Kerosene.asi`) to
/// `ViceHook.dll` when `LARP_PLUGIN_HOST=ViceHook.dll` is explicitly set.
fn detect_enabled_plugin_host(mods_dir: &Path) -> Option<String> {
    let rd = fs::read_dir(mods_dir).ok()?;
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.eq_ignore_ascii_case("ViceHook.dll") {
            return Some(name);
        }
    }
    None
}

/// Ensure custom shared `mods_dir` is visible to all 3 engines both at `root\mods` AND next to
/// versioned engine EXEs (`engines/<id>/<ver>/mods`), because upstream `larp`/`ccf-kernel` scans
/// `exe_dir\mods` and `exe_dir\..\mods` rather than `LARP_MODS_DIR`.
/// Also syncs optional sidecars (`winmm.dll` and `protagonist-swap.ini`) into `exe_dir`.
fn ensure_shared_mods_visible(root: &Path, mods_dir: &Path, exe_path: &Path) {
    let _ = fs::create_dir_all(mods_dir);
    ensure_dir_junction(&root.join("mods"), mods_dir);

    let Some(exe_dir) = exe_path.parent() else {
        return;
    };
    let same_root = fs::canonicalize(exe_dir)
        .ok()
        .zip(fs::canonicalize(root).ok())
        .is_some_and(|(a, b)| a == b);
    if !same_root {
        ensure_dir_junction(&exe_dir.join("mods"), mods_dir);
        // Sync winmm.dll proxy if user placed one in launcher root or mods_dir
        let winmm_src = if root.join("winmm.dll").is_file() {
            root.join("winmm.dll")
        } else {
            mods_dir.join("winmm.dll")
        };
        sync_optional_mod_sidecar(&winmm_src, &exe_dir.join("winmm.dll"));
        // Sync protagonist-swap.ini so plugins resolving relative to exe_dir always find latest config
        let swap_src = if mods_dir.join("protagonist-swap.ini").is_file() {
            mods_dir.join("protagonist-swap.ini")
        } else {
            root.join("protagonist-swap.ini")
        };
        sync_optional_mod_sidecar(&swap_src, &exe_dir.join("protagonist-swap.ini"));
    }
}

/// Ensure D3D12 Agility SDK (`D3D12\D3D12Core.dll`) is visible next to versioned engine EXEs
/// (`engines/<id>/<tag>/D3D12`), because Windows resolves `D3D12SDKPath = ".\\D3D12\\"` relative
/// to the executable directory rather than CWD.
fn ensure_agility_sdk_visible(root: &Path, exe_path: &Path) {
    let root_d3d12 = root.join("D3D12");
    if !root_d3d12.join("D3D12Core.dll").is_file() {
        return;
    }
    let Some(exe_dir) = exe_path.parent() else {
        return;
    };
    let same = fs::canonicalize(exe_dir)
        .ok()
        .zip(fs::canonicalize(root).ok())
        .is_some_and(|(a, b)| a == b);
    if same {
        return;
    }
    let target = exe_dir.join("D3D12");
    if target.join("D3D12Core.dll").is_file() {
        return;
    }
    if target.exists() {
        let is_reparse = fs::symlink_metadata(&target)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        if is_reparse {
            let _ = fs::remove_dir(&target);
        } else {
            return;
        }
    }
    let _ = Command::new("cmd")
        .args([
            "/C",
            "mklink",
            "/J",
            &target.to_string_lossy(),
            &root_d3d12.to_string_lossy(),
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

/// Ensure `dlss\nvngx_dlssg.dll` stays synced with `streamline\nvngx_dlssg.dll` (310.9.16.0+),
/// because native NGX DLSS Frame Generation (`dlssfg`) looks up `nvngx_dlssg.dll` inside
/// `LARP_DLSS_PATH` (`dlss\`). Without it, NGX falls back to an old system/OTA `310.2.1.0` copy
/// which lacks RTX 50 3x/4x MFG and fails evaluation with `0xbad00005 (InvalidParameter)`.
pub(crate) fn ensure_dlssg_synced(root: &Path) {
    let sl_dll = root.join("streamline").join("nvngx_dlssg.dll");
    let dlss_dir = root.join("dlss");
    let dlss_dll = dlss_dir.join("nvngx_dlssg.dll");

    if sl_dll.is_file() {
        let sl_len = fs::metadata(&sl_dll).map(|m| m.len()).unwrap_or(0);
        let dlss_len = fs::metadata(&dlss_dll).map(|m| m.len()).unwrap_or(0);
        if sl_len > 100_000 && sl_len != dlss_len {
            let _ = fs::create_dir_all(&dlss_dir);
            let _ = fs::copy(&sl_dll, &dlss_dll);
        }
    } else if dlss_dll.is_file() {
        let dlss_len = fs::metadata(&dlss_dll).map(|m| m.len()).unwrap_or(0);
        if dlss_len > 100_000 {
            let sl_dir = root.join("streamline");
            let _ = fs::create_dir_all(&sl_dir);
            let _ = fs::copy(&dlss_dll, &sl_dll);
        }
    }
}

fn write_launch_snapshot(
    root: &Path,
    st: &LauncherState,
    resolved: &ResolvedEngineBinary,
    adaptive: &EngineAdaptiveProfile,
    applied_env: &BTreeMap<String, String>,
    kind: &str,
) {
    let logs = root.join("logs");
    let _ = fs::create_dir_all(&logs);
    let snap = json!({
        "timestamp": chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        "launcher_version": crate::updater::APP_VERSION,
        "kind": kind,
        "engine_id": resolved.engine_id,
        "version_tag": resolved.version_tag,
        "version_family": adaptive.version_family,
        "adaptive_label": adaptive.profile_label,
        "exe_path": resolved.exe_path.to_string_lossy(),
        "sha256": resolved.sha256,
        "expected_sha256": resolved.expected_sha256,
        "sha_verified": resolved.sha_verified,
        "shared_paths": {
            "game_dir": st.game_dir,
            "data_dir": st.data_dir,
            "mods_dir": st.mods_dir,
            "shader_cache_root": st.cache_dir,
            "active_shader_slot": resolved.cache_slot_dir.to_string_lossy(),
            "shader_replace_dir": resolved.shader_replace_dir.as_ref().map(|p| p.to_string_lossy().to_string()),
        },
        "effective_env": applied_env,
    });
    if let Ok(text) = serde_json::to_string_pretty(&snap) {
        let _ = fs::write(logs.join("launch_snapshot.json"), text.as_bytes());
    }
}

fn set_tracked_env(cmd: &mut Command, map: &mut BTreeMap<String, String>, k: &str, v: impl Into<String>) {
    let val = v.into();
    cmd.env(k, &val);
    map.insert(k.to_string(), val);
}

fn apply_common_env(
    cmd: &mut Command,
    st: &LauncherState,
    hw: &HardwareProfile,
    resolved: &ResolvedEngineBinary,
    adaptive: &EngineAdaptiveProfile,
) -> BTreeMap<String, String> {
    let mut tracked = BTreeMap::new();
    let root = Path::new(&st.root_dir);

    // Step 1 (GPT Stage 5 P0-1 Hygiene): ALWAYS scrub every legacy/experimental env var before applying engine × version profile!
    for &k in crate::config::LEGACY_SCRUB_ENV_KEYS {
        cmd.env_remove(k);
    }

    // Step 2: Bind the 3 shared paths (Saves/Data, MODs, Slotted Shader Cache)
    set_tracked_env(cmd, &mut tracked, "LARP_DATA_DIR", &st.data_dir);
    set_tracked_env(cmd, &mut tracked, "LARP_MODS_DIR", &st.mods_dir);
    if let Some(plugin_host) = detect_enabled_plugin_host(Path::new(&st.mods_dir)) {
        set_tracked_env(cmd, &mut tracked, "LARP_PLUGIN_HOST", plugin_host);
    } else {
        cmd.env_remove("LARP_PLUGIN_HOST");
    }
    set_tracked_env(
        cmd,
        &mut tracked,
        "LARP_CACHE_DIR",
        resolved.cache_slot_dir.to_string_lossy().to_string(),
    );

    // Adaptive DirectStorage ZLIB disk cache cap
    let cap_mb = match free_disk_gb(&resolved.cache_slot_dir) {
        Some(gb) if gb < 20 => "2048",
        Some(gb) if gb < 40 => "4096",
        _ => "8192",
    };
    set_tracked_env(cmd, &mut tracked, "LARP_DSTORAGE_ZLIB_CAP_MB", cap_mb);

    // Step 3: Isolated shader-replace per engine × version
    if adaptive.allows_v077_shader_sync && resolved.exe_path.parent().is_some_and(|p| p == root) {
        let _ = crate::updater::ensure_v077_shaders_synced(root);
    }
    if let Some(ref sr) = resolved.shader_replace_dir {
        set_tracked_env(cmd, &mut tracked, "LARP_SHADER_REPLACE", sr.to_string_lossy().to_string());
    } else {
        cmd.env_remove("LARP_SHADER_REPLACE");
    }

    // Step 4: Apply 3D adaptive (Hardware × Engine × Version) managed env vars automatically!
    for (k, v) in &adaptive.managed_env {
        set_tracked_env(cmd, &mut tracked, k, v.clone());
    }

    // Step 5: GPU vendor runtime isolation (NVIDIA / AMD / Intel)
    let is_amd_edition = cfg!(feature = "amd-edition");
    let is_amd_gpu = hw.gpu_vendor == "amd";
    let is_intel_gpu = !is_amd_edition && hw.gpu_vendor == "intel";
    if is_amd_edition || is_amd_gpu || is_intel_gpu {
        cmd.env_remove("LARP_DLSS_PATH");
        cmd.env_remove("LARP_STREAMLINE_DIR");
        cmd.env_remove("LARP_HOST_FLOAT");
        cmd.env_remove("LARP_MFG_UNLOCKER");
        if is_amd_edition || is_amd_gpu {
            set_tracked_env(cmd, &mut tracked, "LARP_THIN_PRIORITY", "demand");
        }
        for (k, sub) in [("LARP_FSR_PATH", "fsr"), ("LARP_XESS_PATH", "xess")] {
            let p = root.join(sub);
            if p.is_dir() {
                set_tracked_env(cmd, &mut tracked, k, p.to_string_lossy().to_string());
            }
        }
    } else {
        for (k, sub) in [
            ("LARP_DLSS_PATH", "dlss"),
            ("LARP_FSR_PATH", "fsr"),
            ("LARP_XESS_PATH", "xess"),
            ("LARP_STREAMLINE_DIR", "streamline"),
        ] {
            let p = root.join(sub);
            if p.is_dir() {
                set_tracked_env(cmd, &mut tracked, k, p.to_string_lossy().to_string());
            }
        }
        cmd.env_remove("LARP_MFG_UNLOCKER");
    }

    set_tracked_env(cmd, &mut tracked, "LARP_SDL_PATH", root.to_string_lossy().to_string());
    let bind = root.join("bindings.ini");
    if resolved.engine_id == engines::ENGINE_VODKA {
        cmd.env_remove("LARP_MOUSE_SENS");
        cmd.env_remove("LARP_MOUSE_CAMERA_SENS");
        if bind.is_file() {
            set_tracked_env(cmd, &mut tracked, "LARP_MNK_BINDINGS", bind.to_string_lossy().to_string());
        }
    } else if let Some((rt_bind, aim_sens)) = crate::bindings::prepare_ccf_runtime_bindings(root) {
        set_tracked_env(
            cmd,
            &mut tracked,
            "LARP_MNK_BINDINGS",
            rt_bind.to_string_lossy().to_string(),
        );
        set_tracked_env(cmd, &mut tracked, "LARP_MOUSE_SENS", "1.0");
        set_tracked_env(cmd, &mut tracked, "LARP_MOUSE_CAMERA_SENS", format!("{aim_sens:.4}"));
    } else if bind.is_file() {
        set_tracked_env(cmd, &mut tracked, "LARP_MNK_BINDINGS", bind.to_string_lossy().to_string());
    }
    set_tracked_env(cmd, &mut tracked, "LARP_RESOLUTION", &st.resolution);
    set_tracked_env(cmd, &mut tracked, "LARP_RT", &st.rt);
    // Battle 2/3 verified: 8 subrender workers on 8C/16T+ Zen 4/5 CPUs running ccf-zen
    // unlocks 3-way/4-way lighting split + phase=11 split (+3.4% FPS, 5x tighter 1% Low variance).
    // Keep VODKA/LARP at st.subrender_workers (5T) so VODKA async compute stays intact.
    let eff_workers = if resolved.engine_id == engines::ENGINE_CCF_ZEN
        && hw.cpu_threads >= 16
        && engines::is_zen4_or_zen5_cpu(hw)
        && st.subrender_workers >= 5
    {
        st.subrender_workers.max(8)
    } else {
        st.subrender_workers
    };
    set_tracked_env(cmd, &mut tracked, "LARP_SUBRENDER_WORKERS", eff_workers.to_string());
    set_tracked_env(cmd, &mut tracked, "LARP_LANG", "zh-CN");
    set_tracked_env(cmd, &mut tracked, "LARP_LANGUAGE", "zh-CN");
    set_tracked_env(cmd, &mut tracked, "LARP_OVERLAY_LANG", "zh-CN");
    let theme = st.overlay_theme.trim();
    set_tracked_env(
        cmd,
        &mut tracked,
        "LARP_OVERLAY_THEME",
        if !theme.is_empty() { theme } else { "cyber" },
    );
    if resolved.engine_id == engines::ENGINE_CCF_ZEN {
        set_tracked_env(cmd, &mut tracked, "LARP_OVERLAY_LEGACY", "1");
    } else {
        cmd.env_remove("LARP_OVERLAY_LEGACY");
    }
    cmd.env_remove("LARP_HDR");
    cmd.env_remove("LARP_HDR_PAPER_WHITE");
    if (200..=10000).contains(&st.hdr_max_nits) {
        set_tracked_env(cmd, &mut tracked, "LARP_HDR_MAX_NITS", st.hdr_max_nits.to_string());
    } else {
        cmd.env_remove("LARP_HDR_MAX_NITS");
    }
    if st.simple_overlay {
        set_tracked_env(cmd, &mut tracked, "LARP_SIMPLE_OVERLAY", "1");
    } else {
        cmd.env_remove("LARP_SIMPLE_OVERLAY");
    }
    set_tracked_env(
        cmd,
        &mut tracked,
        "LARP_PERF_OVERLAY",
        if st.perf_overlay {
            if st.simple_overlay { "simple" } else { "1" }
        } else {
            "0"
        },
    );
    if !st.allow_tearing {
        set_tracked_env(cmd, &mut tracked, "LARP_NO_TEARING", "1");
    } else {
        cmd.env_remove("LARP_NO_TEARING");
    }
    if st.vsync {
        set_tracked_env(cmd, &mut tracked, "LARP_VSYNC", "1");
    } else {
        cmd.env_remove("LARP_VSYNC");
    }
    let display_mode = if st.display_mode.eq_ignore_ascii_case("windowed") {
        "windowed"
    } else {
        "borderless"
    };
    set_tracked_env(cmd, &mut tracked, "LARP_DISPLAY_MODE", display_mode);
    if !st.async_compute {
        set_tracked_env(cmd, &mut tracked, "LARP_ASYNC_COMPUTE", "0");
    } else {
        cmd.env_remove("LARP_ASYNC_COMPUTE");
    }
    if !st.ds_triggers {
        set_tracked_env(cmd, &mut tracked, "LARP_DS_TRIGGERS", "0");
    } else {
        cmd.env_remove("LARP_DS_TRIGGERS");
    }
    // Note: in CCF 2.0 kernel, the 4-channel DualSense WASAPI audio thread (channels 1/2 = built-in
    // speaker + police radio, channels 3/4 = voice-coil haptics) initializes under `haptics.rs`.
    // When the user disables haptics but keeps the controller speaker enabled, keep the 4-ch pipeline
    // alive and attenuate actuator gain to -24 dB so police radio & pad speaker stay active.
    if !st.ds_haptics && !st.ds_speaker {
        set_tracked_env(cmd, &mut tracked, "LARP_DS_HAPTICS", "0");
        cmd.env_remove("LARP_HAPTICS_GAIN_DB");
    } else if !st.ds_haptics && st.ds_speaker {
        set_tracked_env(cmd, &mut tracked, "LARP_DS_HAPTICS", "1");
        set_tracked_env(cmd, &mut tracked, "LARP_HAPTICS_GAIN_DB", "-24");
    } else {
        cmd.env_remove("LARP_DS_HAPTICS");
        cmd.env_remove("LARP_HAPTICS_GAIN_DB");
    }
    set_tracked_env(
        cmd,
        &mut tracked,
        "LARP_DS_SPEAKER",
        if st.ds_speaker { "1" } else { "0" },
    );
    set_tracked_env(
        cmd,
        &mut tracked,
        "LARP_DS_POLICE_RADIO",
        if st.ds_speaker && st.ds_police_radio { "1" } else { "0" },
    );
    set_tracked_env(
        cmd,
        &mut tracked,
        "LARP_DS_SPEAKER_GAIN_DB",
        st.ds_speaker_gain_db.clamp(-12, 15).to_string(),
    );
    if !st.ds_trigger_strength.is_empty() {
        set_tracked_env(cmd, &mut tracked, "LARP_DS_TRIGGER_STRENGTH", &st.ds_trigger_strength);
    }
    if !hw.rec_audio_cores.is_empty() {
        set_tracked_env(cmd, &mut tracked, "LARP_AUDIO_CORES", &hw.rec_audio_cores);
    } else {
        cmd.env_remove("LARP_AUDIO_CORES");
    }

    tracked
}

pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for ch in chars.by_ref() {
                if ch.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_removed_line_ignores_advisor_shader_heap_hint() {
        assert!(!is_device_removed_line(
            "[advisor] NVIDIA 着色器堆仍为默认 512 MiB（可能导致 0x887A0005 设备丢失崩溃）。"
        ));
        assert!(!is_device_removed_line(
            "[advisor] Run `larp nv-profile --mb 2048` to avoid 0x887A0005 shader heap crash"
        ));
        assert!(is_device_removed_line(
            "ERROR DXGI_ERROR_DEVICE_REMOVED (0x887A0005)"
        ));
        assert!(is_device_removed_line(
            "FATAL: GPU device_hung 0x887A0006"
        ));
    }

    #[test]
    fn detect_enabled_plugin_host_finds_vicehook_and_ignores_disabled() {
        let tmp = std::env::temp_dir().join(format!("ccf_plugin_host_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        assert_eq!(detect_enabled_plugin_host(&tmp), None);
        fs::write(tmp.join("ViceHook.dll.disabled"), b"MZ").unwrap();
        assert_eq!(detect_enabled_plugin_host(&tmp), None);
        fs::write(tmp.join("ViceHook.dll"), b"MZ").unwrap();
        assert_eq!(
            detect_enabled_plugin_host(&tmp).as_deref(),
            Some("ViceHook.dll")
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn ensure_shared_mods_visible_links_nested_exe_dir_and_syncs_ini() {
        let tmp = std::env::temp_dir().join(format!("ccf_nested_mods_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let mods_dir = tmp.join("mods");
        let exe_dir = tmp.join("engines").join("ccf-zen").join("v2.0.4-test");
        fs::create_dir_all(&mods_dir).unwrap();
        fs::create_dir_all(&exe_dir).unwrap();
        fs::write(mods_dir.join("Kerosene.asi"), b"MZ").unwrap();
        fs::write(mods_dir.join("protagonist-swap.ini"), b"mod = on\n").unwrap();

        ensure_shared_mods_visible(&tmp, &mods_dir, &exe_dir.join("ccf-kernel-2.0.exe"));

        assert!(
            exe_dir.join("mods").join("Kerosene.asi").is_file(),
            "nested exe_dir/mods junction must expose shared mods"
        );
        assert!(
            exe_dir.join("protagonist-swap.ini").is_file(),
            "protagonist-swap.ini must be synced into nested exe_dir"
        );

        let _ = fs::remove_dir(exe_dir.join("mods"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn dualsense_speaker_and_police_radio_env_wiring_decouples_from_haptics() {
        let tmp = std::env::temp_dir().join(format!("ccf_ds_env_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let hw = crate::hardware::detect_hardware();
        let mut st = crate::config::load_state(&tmp, &hw);
        let resolved = ResolvedEngineBinary {
            engine_id: engines::ENGINE_CCF_ZEN.into(),
            version_tag: engines::CCF_V204_ZNVER5_PGO_TAG.into(),
            exe_path: tmp.join("ccf-kernel-2.0.exe"),
            shader_replace_dir: None,
            cache_slot_dir: tmp.join("cache").join("ccf-zen"),
            sha256: String::new(),
            expected_sha256: String::new(),
            sha_verified: true,
        };
        let adaptive = engines::build_adaptive_engine_profile(
            &hw,
            &resolved.engine_id,
            &resolved.version_tag,
            None,
        );

        // Case 1: Both haptics & speaker + police radio ON (default +6 dB)
        st.ds_haptics = true;
        st.ds_speaker = true;
        st.ds_police_radio = true;
        st.ds_speaker_gain_db = 6;
        let mut cmd1 = Command::new("cmd.exe");
        let env1 = apply_common_env(&mut cmd1, &st, &hw, &resolved, &adaptive);
        assert_eq!(env1.get("LARP_DS_SPEAKER").map(String::as_str), Some("1"));
        assert_eq!(env1.get("LARP_DS_POLICE_RADIO").map(String::as_str), Some("1"));
        assert_eq!(env1.get("LARP_DS_SPEAKER_GAIN_DB").map(String::as_str), Some("6"));
        assert_eq!(env1.get("LARP_DISPLAY_MODE").map(String::as_str), Some("borderless"));
        assert!(!env1.contains_key("LARP_DS_HAPTICS"));

        // Case 2: Haptics OFF, Speaker ON -> keep 4-ch pipeline active, mute actuators (-24 dB)
        st.ds_haptics = false;
        st.ds_speaker = true;
        st.ds_police_radio = true;
        st.ds_speaker_gain_db = 9;
        let mut cmd2 = Command::new("cmd.exe");
        let env2 = apply_common_env(&mut cmd2, &st, &hw, &resolved, &adaptive);
        assert_eq!(env2.get("LARP_DS_HAPTICS").map(String::as_str), Some("1"));
        assert_eq!(env2.get("LARP_HAPTICS_GAIN_DB").map(String::as_str), Some("-24"));
        assert_eq!(env2.get("LARP_DS_SPEAKER").map(String::as_str), Some("1"));
        assert_eq!(env2.get("LARP_DS_POLICE_RADIO").map(String::as_str), Some("1"));
        assert_eq!(env2.get("LARP_DS_SPEAKER_GAIN_DB").map(String::as_str), Some("9"));

        // Case 3: Both OFF -> full off
        st.ds_haptics = false;
        st.ds_speaker = false;
        let mut cmd3 = Command::new("cmd.exe");
        let env3 = apply_common_env(&mut cmd3, &st, &hw, &resolved, &adaptive);
        assert_eq!(env3.get("LARP_DS_HAPTICS").map(String::as_str), Some("0"));
        assert_eq!(env3.get("LARP_DS_SPEAKER").map(String::as_str), Some("0"));
        assert_eq!(env3.get("LARP_DS_POLICE_RADIO").map(String::as_str), Some("0"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn ensure_dlssg_synced_copies_streamline_dlssg_into_dlss_dir() {
        let tmp = std::env::temp_dir().join(format!("ccf_dlssg_sync_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("streamline")).unwrap();
        let mut fake_dll = vec![0u8; 200_000];
        fake_dll[0] = b'M';
        fake_dll[1] = b'Z';
        fs::write(tmp.join("streamline").join("nvngx_dlssg.dll"), &fake_dll).unwrap();

        ensure_dlssg_synced(&tmp);
        assert!(tmp.join("dlss").join("nvngx_dlssg.dll").is_file());
        assert_eq!(
            fs::metadata(tmp.join("dlss").join("nvngx_dlssg.dll")).unwrap().len(),
            200_000
        );
        let _ = fs::remove_dir_all(&tmp);
    }
}
