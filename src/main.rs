#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bindings;
mod config;
mod diag_export;
mod hardware;
mod health;
mod log_analyzer;
mod runner;
mod saves_mods;

use crate::bindings::BindingsConfig;
use crate::config::{LauncherState, save_root_pointer};
use crate::hardware::HardwareProfile;
use crate::runner::Runner;
use crate::saves_mods::ProtagonistSwapCfg;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::windows::WindowExtWindows;
use tao::window::WindowBuilder;
use wry::WebViewBuilder;
use wry::http::{Response, header::CONTENT_TYPE};

const INDEX_HTML: &str = include_str!("../ui/index.html");
const STYLE_CSS: &str = include_str!("../ui/style.css");
const APP_JS: &str = include_str!("../ui/app.js");
const ICON_PNG: &[u8] = include_bytes!("../ui/icon.png");
const ICON_RGBA: &[u8] = include_bytes!("../assets/icon_64.rgba");

#[derive(Debug)]
enum UserEvent {
    EvalJs(String),
}

#[derive(Debug, Deserialize)]
struct IpcReq {
    id: u64,
    cmd: String,
    #[serde(default)]
    args: Value,
}

#[derive(Debug, Serialize)]
struct IpcResp {
    id: u64,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(
        hwnd: isize,
        dw_attribute: u32,
        pv_attribute: *const std::ffi::c_void,
        cb_attribute: u32,
    ) -> i32;
}

fn enable_dark_titlebar(hwnd: isize) {
    let val: u32 = 1;
    unsafe {
        // DWMWA_USE_IMMERSIVE_DARK_MODE = 20
        let _ = DwmSetWindowAttribute(hwnd, 20, &val as *const u32 as *const _, 4);
    }
}

fn reveal_in_explorer(path: &str) -> Result<(), String> {
    let p = Path::new(path);
    if !p.exists() {
        return Err(format!("路径不存在: {path}"));
    }
    Command::new("explorer.exe")
        .arg(format!("/select,{path}"))
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|e| format!("打开资源管理器失败: {e}"))?;
    Ok(())
}

fn open_in_explorer(path: &str) -> Result<(), String> {
    let p = Path::new(path);
    if !p.exists() {
        return Err(format!("路径不存在: {path}"));
    }
    Command::new("explorer.exe")
        .arg(path)
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|e| format!("打开资源管理器失败: {e}"))?;
    Ok(())
}

fn push_event(proxy: &tao::event_loop::EventLoopProxy<UserEvent>, event_name: &str, payload: Value) {
    let js = format!(
        "window.__viceEvent && window.__viceEvent({}, {});",
        serde_json::to_string(event_name).unwrap_or_else(|_| "\"\"".into()),
        payload
    );
    let _ = proxy.send_event(UserEvent::EvalJs(js));
}

fn send_ipc_resp(proxy: &tao::event_loop::EventLoopProxy<UserEvent>, resp: IpcResp) {
    if let Ok(json_str) = serde_json::to_string(&resp) {
        let js = format!("window.__viceResolve && window.__viceResolve({json_str});");
        let _ = proxy.send_event(UserEvent::EvalJs(js));
    }
}

fn handle_command(
    req: IpcReq,
    root_lock: Arc<Mutex<PathBuf>>,
    hw: Arc<HardwareProfile>,
    runner: Arc<Runner>,
    proxy: tao::event_loop::EventLoopProxy<UserEvent>,
) {
    let id = req.id;
    let res: Result<Value, String> = (|| match req.cmd.as_str() {
        "get_bootstrap" => {
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let (running, mode, pid) = runner.status();
            let (build_id, build_label) = health::read_vodka_build_id(Path::new(&st.vodka_exe));
            let gpu = health::query_gpu_live(Some(&hw));
            Ok(json!({
                "state": st,
                "hardware": *hw,
                "running": running,
                "run_mode": mode,
                "run_pid": pid,
                "build_id": build_id,
                "build_label": build_label,
                "gpu": gpu,
            }))
        }
        "get_gpu_live" => {
            let gpu = health::query_gpu_live(Some(&hw));
            let (running, mode, pid) = runner.status();
            Ok(json!({ "gpu": gpu, "running": running, "run_mode": mode, "run_pid": pid }))
        }
        "apply_preset" => {
            let preset = req.args.get("preset").and_then(|v| v.as_str()).ok_or("缺少 preset 参数")?;
            let root = root_lock.lock().unwrap().clone();
            let st = config::apply_preset(&root, preset, &hw)?;
            Ok(json!({ "state": st }))
        }
        "set_env_profile" => {
            let profile = req.args.get("profile").and_then(|v| v.as_str()).unwrap_or("clean");
            let root = root_lock.lock().unwrap().clone();
            let st = config::set_env_profile(&root, profile, &hw)?;
            Ok(json!({ "state": st }))
        }
        "clear_shader_cache" => {
            if runner.status().0 {
                return Err("请先停止运行中的游戏或预热任务后再清理着色器缓存".into());
            }
            let root = root_lock.lock().unwrap().clone();
            let msg = config::clear_shader_cache(&root)?;
            Ok(json!({ "message": msg }))
        }
        "save_all_settings" => {
            let root = root_lock.lock().unwrap().clone();
            let st: LauncherState = serde_json::from_value(
                req.args.get("state").cloned().ok_or("缺少 state 参数")?,
            )
            .map_err(|e| format!("参数解析失败: {e}"))?;
            let ini_patch: BTreeMap<String, String> = req
                .args
                .get("ini_patch")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();

            config::save_launcher_config(&root, &st)?;
            if !ini_patch.is_empty() {
                let ini_path = Path::new(&st.data_dir).join("7952987A").join("settings.ini");
                config::write_settings_ini_patch(&ini_path, &ini_patch)?;
            }
            config::write_user_env_flags(&st.env_flags)?;
            let fresh = config::load_state(&root, &hw);
            Ok(json!({ "state": fresh }))
        }
        "pick_folder" => {
            let title = req.args.get("title").and_then(|v| v.as_str()).unwrap_or("选择目录");
            let picked = rfd::FileDialog::new().set_title(title).pick_folder();
            Ok(json!({ "path": picked.map(|p| p.to_string_lossy().to_string()) }))
        }
        "set_root_dir" => {
            let dir = req.args.get("dir").and_then(|v| v.as_str()).ok_or("缺少 dir")?;
            let p = PathBuf::from(dir);
            if !p.join("vodka.exe").is_file() {
                return Err("所选目录下未找到 vodka.exe，请选择正确的启动器目录".into());
            }
            *root_lock.lock().unwrap() = p.clone();
            save_root_pointer(&p);
            let st = config::load_state(&p, &hw);
            let (build_id, build_label) = health::read_vodka_build_id(Path::new(&st.vodka_exe));
            Ok(json!({ "state": st, "build_id": build_id, "build_label": build_label }))
        }
        "set_game_dir" => {
            let dir = req.args.get("dir").and_then(|v| v.as_str()).ok_or("缺少 dir")?;
            let p = PathBuf::from(dir);
            if !p.join("game_scarlett_master.exe").is_file() {
                return Err("所选目录下未找到 game_scarlett_master.exe，请选择正确的游戏本体目录".into());
            }
            let root = root_lock.lock().unwrap().clone();
            let mut st = config::load_state(&root, &hw);
            st.game_dir = dir.to_string();
            config::save_launcher_config(&root, &st)?;
            let fresh = config::load_state(&root, &hw);
            Ok(json!({ "state": fresh }))
        }
        "launch_game" => {
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let p_line = proxy.clone();
            let p_exit = proxy.clone();
            let pid = runner.launch_game(
                &st,
                move |line| push_event(&p_line, "log_line", json!({ "line": line })),
                move |code, kind, dr| {
                    push_event(&p_exit, "proc_exit", json!({ "code": code, "kind": kind, "device_removed": dr }))
                },
            )?;
            Ok(json!({ "pid": pid }))
        }
        "prepare_shaders" => {
            let mode = req.args.get("mode").and_then(|v| v.as_str()).unwrap_or("balanced");
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let p_line = proxy.clone();
            let p_exit = proxy.clone();
            let pid = runner.prepare_shaders(
                &st,
                mode,
                move |line| push_event(&p_line, "log_line", json!({ "line": line })),
                move |code, kind, dr| {
                    push_event(&p_exit, "proc_exit", json!({ "code": code, "kind": kind, "device_removed": dr }))
                },
            )?;
            Ok(json!({ "pid": pid }))
        }
        "stop_process" => {
            let msg = runner.stop()?;
            Ok(json!({ "message": msg }))
        }
        "analyze_logs" => {
            let root = root_lock.lock().unwrap().clone();
            let sessions = log_analyzer::analyze_launcher_log(&root)?;
            Ok(json!({ "sessions": sessions }))
        }
        "get_saves_mods" => {
            let root = root_lock.lock().unwrap().clone();
            let ov = saves_mods::load_overview(&root);
            Ok(serde_json::to_value(ov).map_err(|e| e.to_string())?)
        }
        "backup_saves" => {
            let label = req.args.get("label").and_then(|v| v.as_str()).unwrap_or("");
            let root = root_lock.lock().unwrap().clone();
            let folder = saves_mods::create_save_backup(&root, label)?;
            let ov = saves_mods::load_overview(&root);
            Ok(json!({ "folder": folder, "overview": ov }))
        }
        "restore_save" => {
            let name = req.args.get("name").and_then(|v| v.as_str()).ok_or("缺少 name")?;
            let root = root_lock.lock().unwrap().clone();
            let msg = saves_mods::restore_save_backup(&root, name)?;
            let ov = saves_mods::load_overview(&root);
            Ok(json!({ "message": msg, "overview": ov }))
        }
        "delete_save_backup" => {
            let name = req.args.get("name").and_then(|v| v.as_str()).ok_or("缺少 name")?;
            let root = root_lock.lock().unwrap().clone();
            saves_mods::delete_save_backup(&root, name)?;
            let ov = saves_mods::load_overview(&root);
            Ok(json!({ "overview": ov }))
        }
        "toggle_mod" => {
            let file_name = req.args.get("file_name").and_then(|v| v.as_str()).ok_or("缺少 file_name")?;
            let enable = req.args.get("enable").and_then(|v| v.as_bool()).ok_or("缺少 enable")?;
            let root = root_lock.lock().unwrap().clone();
            saves_mods::toggle_mod(&root, file_name, enable)?;
            let ov = saves_mods::load_overview(&root);
            Ok(json!({ "overview": ov }))
        }
        "save_protagonist_swap" => {
            let cfg: ProtagonistSwapCfg = serde_json::from_value(
                req.args.get("cfg").cloned().ok_or("缺少 cfg")?,
            )
            .map_err(|e| format!("换模参数解析失败: {e}"))?;
            let root = root_lock.lock().unwrap().clone();
            saves_mods::save_protagonist_swap(&root, &cfg)?;
            let ov = saves_mods::load_overview(&root);
            Ok(json!({ "overview": ov }))
        }
        "run_health" => {
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let report = health::run_health_check(&root, Path::new(&st.cache_dir), &hw);
            Ok(serde_json::to_value(report).map_err(|e| e.to_string())?)
        }
        "set_ultimate_power" => {
            let msg = health::set_ultimate_power_plan()?;
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let report = health::run_health_check(&root, Path::new(&st.cache_dir), &hw);
            Ok(json!({ "message": msg, "report": report }))
        }
        "get_bindings" => {
            let root = root_lock.lock().unwrap().clone();
            let cfg = bindings::load_bindings(&root);
            Ok(serde_json::to_value(cfg).map_err(|e| e.to_string())?)
        }
        "apply_bindings_preset" => {
            let preset = req.args.get("preset").and_then(|v| v.as_str()).ok_or("缺少 preset 参数")?;
            let root = root_lock.lock().unwrap().clone();
            let cfg = bindings::apply_bindings_preset(&root, preset)?;
            Ok(serde_json::to_value(cfg).map_err(|e| e.to_string())?)
        }
        "save_bindings" => {
            let cfg: BindingsConfig = serde_json::from_value(
                req.args.get("cfg").cloned().ok_or("缺少 cfg 参数")?,
            )
            .map_err(|e| format!("键位参数解析失败: {e}"))?;
            let root = root_lock.lock().unwrap().clone();
            let fresh = bindings::save_bindings(&root, &cfg)?;
            Ok(serde_json::to_value(fresh).map_err(|e| e.to_string())?)
        }
        "export_diag_zip" => {
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let res = diag_export::export_diagnostic_zip(&root, &st, &hw)?;
            let _ = reveal_in_explorer(&res.zip_path);
            Ok(serde_json::to_value(res).map_err(|e| e.to_string())?)
        }
        "open_path" => {
            let path = req.args.get("path").and_then(|v| v.as_str()).ok_or("缺少 path")?;
            open_in_explorer(path)?;
            Ok(json!({ "ok": true }))
        }
        _ => Err(format!("未知指令: {}", req.cmd)),
    })();

    let resp = match res {
        Ok(data) => IpcResp { id, ok: true, data: Some(data), error: None },
        Err(error) => IpcResp { id, ok: false, data: None, error: Some(error) },
    };
    send_ipc_resp(&proxy, resp);
}

fn main() -> wry::Result<()> {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let win_icon = tao::window::Icon::from_rgba(ICON_RGBA.to_vec(), 64, 64).ok();
    let win_title = if cfg!(feature = "amd-edition") {
        "中国人能飞 · A卡专享版 (AMD Radeon v1.0.2)"
    } else {
        "中国人能飞 · 全硬件自适应启动器"
    };
    let window = WindowBuilder::new()
        .with_title(win_title)
        .with_window_icon(win_icon)
        .with_inner_size(LogicalSize::new(1320.0, 860.0))
        .with_min_inner_size(LogicalSize::new(1060.0, 700.0))
        .build(&event_loop)
        .expect("Failed to build window");

    enable_dark_titlebar(window.hwnd());

    let root_lock = Arc::new(Mutex::new(config::resolve_root_dir()));
    let hw = Arc::new(hardware::detect_hardware());
    let runner = Arc::new(Runner::new());

    let ipc_root = root_lock.clone();
    let ipc_hw = hw.clone();
    let ipc_runner = runner.clone();
    let ipc_proxy = proxy.clone();

    let webview = WebViewBuilder::new()
        .with_background_color((7, 8, 18, 255))
        .with_custom_protocol("vice".into(), move |_id, request| {
            let path = request.uri().path();
            let (mime, body): (&str, &[u8]) = match path {
                "/style.css" => ("text/css; charset=utf-8", STYLE_CSS.as_bytes()),
                "/app.js" => ("text/javascript; charset=utf-8", APP_JS.as_bytes()),
                "/icon.png" | "/favicon.ico" => ("image/png", ICON_PNG),
                _ => ("text/html; charset=utf-8", INDEX_HTML.as_bytes()),
            };
            Response::builder()
                .status(200)
                .header(CONTENT_TYPE, mime)
                .body(std::borrow::Cow::Borrowed(body))
                .unwrap()
        })
        .with_ipc_handler(move |msg| {
            let body = msg.body().to_string();
            let root = ipc_root.clone();
            let hw_c = ipc_hw.clone();
            let run = ipc_runner.clone();
            let prx = ipc_proxy.clone();
            thread::spawn(move || {
                if let Ok(req) = serde_json::from_str::<IpcReq>(&body) {
                    handle_command(req, root, hw_c, run, prx);
                }
            });
        })
        .with_url("http://vice.localhost/index.html")
        .build(&window)?;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *control_flow = ControlFlow::Exit,
            Event::UserEvent(UserEvent::EvalJs(js)) => {
                let _ = webview.evaluate_script(&js);
            }
            _ => {}
        }
    });
}
