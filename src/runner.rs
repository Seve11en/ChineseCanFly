use crate::config::LauncherState;
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::thread;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DXGI_DEVICE_REMOVED: i32 = 0x887A_0005_u32 as i32;
const DXGI_DEVICE_HUNG: i32 = 0x887A_0006_u32 as i32;
const DXGI_DEVICE_RESET: i32 = 0x887A_0007_u32 as i32;

fn is_device_removed_line(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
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

    pub fn launch_game<F, G>(&self, st: &LauncherState, on_line: F, on_exit: G) -> Result<u32, String>
    where
        F: Fn(String) + Send + Sync + 'static,
        G: Fn(i32, String, bool) + Send + 'static,
    {
        if self.active_pid.lock().unwrap().is_some() {
            return Err("已有游戏或预热任务正在运行，请先停止".into());
        }
        let root = Path::new(&st.root_dir);
        let exe = Path::new(&st.vodka_exe);
        if !exe.is_file() {
            return Err(format!("找不到内核可执行文件: {}", exe.display()));
        }
        let game_exe = Path::new(&st.game_dir).join("game_scarlett_master.exe");
        if !game_exe.is_file() {
            return Err(format!("找不到游戏主程序: {}", game_exe.display()));
        }

        let mut cmd = Command::new(exe);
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
        apply_common_env(&mut cmd, st);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

        let child = cmd.spawn().map_err(|e| format!("启动游戏失败: {e}"))?;
        let pid = child.id();
        *self.active_pid.lock().unwrap() = Some(pid);
        *self.active_mode.lock().unwrap() = Some("play".into());

        let log_file = root.join("logs").join("launcher.log");
        self.spawn_io_pump(child, log_file, true, "play".into(), on_line, on_exit);
        Ok(pid)
    }

    pub fn prepare_shaders<F, G>(
        &self,
        st: &LauncherState,
        mode: &str,
        on_line: F,
        on_exit: G,
    ) -> Result<u32, String>
    where
        F: Fn(String) + Send + Sync + 'static,
        G: Fn(i32, String, bool) + Send + 'static,
    {
        if self.active_pid.lock().unwrap().is_some() {
            return Err("已有游戏或预热任务正在运行，请先停止".into());
        }
        let root = Path::new(&st.root_dir);
        let exe = Path::new(&st.vodka_exe);
        if !exe.is_file() {
            return Err(format!("找不到内核可执行文件: {}", exe.display()));
        }
        let pm = match mode {
            "balanced" | "fast" => mode,
            _ => "full",
        };
        let mut cmd = Command::new(exe);
        cmd.current_dir(root);
        cmd.args(["prepare-shaders", &st.game_dir, "--prepare-mode", pm]);
        apply_common_env(&mut cmd, st);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

        let child = cmd.spawn().map_err(|e| format!("启动着色器预热失败: {e}"))?;
        let pid = child.id();
        *self.active_pid.lock().unwrap() = Some(pid);
        *self.active_mode.lock().unwrap() = Some(format!("prepare:{pm}"));

        let log_file = root.join("logs").join("prepare-shaders.log");
        self.spawn_io_pump(child, log_file, false, format!("prepare:{pm}"), on_line, on_exit);
        Ok(pid)
    }

    fn spawn_io_pump<F, G>(
        &self,
        mut child: Child,
        log_path: std::path::PathBuf,
        append_log: bool,
        kind: String,
        on_line: F,
        on_exit: G,
    ) where
        F: Fn(String) + Send + Sync + 'static,
        G: Fn(i32, String, bool) + Send + 'static,
    {
        let active_pid = self.active_pid.clone();
        let active_mode = self.active_mode.clone();
        let on_line = Arc::new(on_line);
        let saw_dev_removed = Arc::new(AtomicBool::new(false));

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
        let t1 = stdout.map(|out| {
            thread::spawn(move || {
                let reader = BufReader::new(out);
                for line in reader.lines().map_while(Result::ok) {
                    let clean = strip_ansi(&line);
                    if is_device_removed_line(&clean) {
                        dr1.store(true, Ordering::Relaxed);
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
        let t2 = stderr.map(|err| {
            thread::spawn(move || {
                let reader = BufReader::new(err);
                for line in reader.lines().map_while(Result::ok) {
                    let clean = strip_ansi(&line);
                    if is_device_removed_line(&clean) {
                        dr2.store(true, Ordering::Relaxed);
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
            *active_pid.lock().unwrap() = None;
            *active_mode.lock().unwrap() = None;
            on_exit(code, kind, is_dr);
        });
    }
}

fn apply_common_env(cmd: &mut Command, st: &LauncherState) {
    let root = Path::new(&st.root_dir);
    cmd.env("LARP_DATA_DIR", &st.data_dir);
    cmd.env("LARP_CACHE_DIR", &st.cache_dir);
    let sr = root.join("shader-replace");
    if sr.is_dir() {
        cmd.env("LARP_SHADER_REPLACE", &sr);
    }
    let is_amd_edition = cfg!(feature = "amd-edition");
    if is_amd_edition {
        // AMD edition strictly isolates NVIDIA DLSS / Streamline / HostFloat to avoid DXGI hook conflicts
        cmd.env_remove("LARP_DLSS_PATH");
        cmd.env_remove("LARP_STREAMLINE_DIR");
        cmd.env_remove("LARP_HOST_FLOAT");
        // Ensure draw-list translators receive demand priority boost while title waits (cuts hitches on AMD)
        cmd.env("LARP_THIN_PRIORITY", "demand");
        for (k, sub) in [("LARP_FSR_PATH", "fsr"), ("LARP_XESS_PATH", "xess")] {
            let p = root.join(sub);
            if p.is_dir() {
                cmd.env(k, p);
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
                cmd.env(k, p);
            }
        }
    }
    cmd.env("LARP_SDL_PATH", root);
    let bind = root.join("bindings.ini");
    if bind.is_file() {
        cmd.env("LARP_MNK_BINDINGS", bind);
    }
    cmd.env("LARP_RESOLUTION", &st.resolution);
    cmd.env("LARP_RT", &st.rt);
    cmd.env("LARP_SUBRENDER_WORKERS", st.subrender_workers.to_string());
    if st.simple_overlay {
        cmd.env("LARP_SIMPLE_OVERLAY", "1");
    } else {
        cmd.env_remove("LARP_SIMPLE_OVERLAY");
    }
    cmd.env(
        "LARP_PERF_OVERLAY",
        if st.perf_overlay {
            if st.simple_overlay { "simple" } else { "1" }
        } else {
            "0"
        },
    );
    if !st.allow_tearing {
        cmd.env("LARP_NO_TEARING", "1");
    } else {
        cmd.env_remove("LARP_NO_TEARING");
    }
    if st.vsync {
        cmd.env("LARP_VSYNC", "1");
    } else {
        cmd.env_remove("LARP_VSYNC");
    }
    if !st.async_compute {
        cmd.env("LARP_ASYNC_COMPUTE", "0");
    } else {
        cmd.env_remove("LARP_ASYNC_COMPUTE");
    }
    if !st.ds_triggers {
        cmd.env("LARP_DS_TRIGGERS", "0");
    }
    if !st.ds_haptics {
        cmd.env("LARP_DS_HAPTICS", "0");
    }
    if !st.ds_trigger_strength.is_empty() {
        cmd.env("LARP_DS_TRIGGER_STRENGTH", &st.ds_trigger_strength);
    }
    // Clear then apply user's managed Turbo env flags cleanly
    for &k in crate::config::TURBO_ENV_KEYS {
        if is_amd_edition && k == "LARP_HOST_FLOAT" {
            cmd.env_remove(k);
            continue;
        }
        match st.env_flags.get(k).map(|s| s.trim()) {
            Some(v) if !v.is_empty() && v != "0" && v != "off" => {
                cmd.env(k, v);
            }
            _ => {
                cmd.env_remove(k);
            }
        }
    }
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
