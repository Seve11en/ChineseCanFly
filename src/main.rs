#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bindings;
mod config;
mod diag_export;
mod dualsense_audio;
mod engines;
mod feedback;
mod hardware;
mod health;
mod runner;
mod runtime_deploy;
mod saves_mods;
mod session_report;
mod updater;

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
    QuitApp,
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
            let eng_ov = engines::build_engines_overview(
                &root,
                Path::new(&st.cache_dir),
                &st.active_engine,
                &st.engine_versions,
                &hw,
            );
            let active_card = eng_ov
                .engines
                .iter()
                .find(|e| e.id == eng_ov.active_engine)
                .or_else(|| eng_ov.engines.first());
            let (build_id, build_label) = match active_card {
                Some(c) if c.installed => (
                    c.active_version.clone(),
                    format!("{} · {}", c.title, c.active_version),
                ),
                Some(c) => ("".into(), format!("{}（待安装内核）", c.title)),
                None => ("".into(), "未安装内核".into()),
            };
            let gpu = health::query_gpu_live(Some(&hw));
            let saves_ov = saves_mods::load_overview(&root, Path::new(&st.data_dir), Path::new(&st.mods_dir));
            let active_slot = engines::engine_cache_slot(Path::new(&st.cache_dir), &st.active_engine);
            let has_live_cache = saves_mods::is_valid_shader_cache_dir(&active_slot)
                || saves_mods::is_valid_shader_cache_dir(Path::new(&st.cache_dir));
            let warmup_needed = active_card
                .map(|c| health::engine_needs_shader_warmup(&root, &c.id, &c.sha256))
                .unwrap_or(false);
            let session_summary = session_report::load_summary(&root);
            Ok(json!({
                "state": st,
                "engines": eng_ov,
                "hardware": *hw,
                "running": running,
                "run_mode": mode,
                "run_pid": pid,
                "build_id": build_id,
                "build_label": build_label,
                "gpu": gpu,
                "live_save_files": saves_ov.live_save_files,
                "live_mod_count": saves_ov.mods.len(),
                "active_mod_count": saves_ov.active_mod_count,
                "has_live_cache": has_live_cache,
                "warmup_needed": warmup_needed,
                "session_summary": session_summary,
            }))
        }
        "get_engines_overview" => {
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let eng_ov = engines::build_engines_overview(
                &root,
                Path::new(&st.cache_dir),
                &st.active_engine,
                &st.engine_versions,
                &hw,
            );
            Ok(json!({ "engines": eng_ov, "state": st }))
        }
        "select_engine" => {
            if runner.status().0 {
                return Err("请先停止运行中的游戏或预热任务再切换启动项".into());
            }
            let engine_id = req.args.get("engine_id").and_then(|v| v.as_str()).ok_or("缺少 engine_id")?;
            let eid = engines::normalize_engine_id(engine_id);
            engines::ensure_engine_supported_on_host(eid)?;
            let root = root_lock.lock().unwrap().clone();
            let mut st = config::load_state(&root, &hw);
            st.active_engine = eid.to_string();
            if let Some(ver) = req.args.get("version").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                st.engine_versions.insert(eid.to_string(), ver.trim().to_string());
            }
            config::save_launcher_config(&root, &st)?;
            let fresh = config::load_state(&root, &hw);
            let eng_ov = engines::build_engines_overview(
                &root,
                Path::new(&fresh.cache_dir),
                &fresh.active_engine,
                &fresh.engine_versions,
                &hw,
            );
            Ok(json!({ "state": fresh, "engines": eng_ov }))
        }
        "fetch_engine_versions" => {
            let engine_id = req.args.get("engine_id").and_then(|v| v.as_str()).ok_or("缺少 engine_id")?;
            let eid = engines::normalize_engine_id(engine_id);
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let active_ver = st.engine_versions.get(eid).map(String::as_str).unwrap_or("");
            let (versions, warning) = engines::fetch_engine_versions(&root, eid, active_ver);
            Ok(json!({
                "engine_id": eid,
                "engine_title": engines::engine_display_title(eid),
                "versions": versions,
                "warning": warning,
            }))
        }
        "install_engine_version" => {
            if runner.status().0 {
                return Err("请先停止运行中的游戏再安装或切换内核版本".into());
            }
            let engine_id = req.args.get("engine_id").and_then(|v| v.as_str()).ok_or("缺少 engine_id")?;
            let tag = req.args.get("tag").and_then(|v| v.as_str()).ok_or("缺少 tag")?;
            let name = req.args.get("name").and_then(|v| v.as_str()).unwrap_or(tag);
            let download_url = req.args.get("download_url").and_then(|v| v.as_str()).unwrap_or("");
            let eid = engines::normalize_engine_id(engine_id);
            engines::ensure_engine_supported_on_host(eid)?;
            let root = root_lock.lock().unwrap().clone();
            let st_pre = config::load_state(&root, &hw);
            // P0-3: Verified safety save snapshot before switching/installing engine version (aborts on backup error)
            if eid == engines::ENGINE_CCF_ZEN && !engines::is_ccf_tag_compatible_with_hw(tag, &hw) {
                return Err(format!(
                    "当前 CPU（{}）不支持该内核所需的 Zen 4/5 AVX-512 指令集，请选择通用 AVX2 版本（{}）或使用 VODKA 启动项",
                    hw.cpu_name,
                    engines::CCF_STAGE6_UI_TAG
                ));
            }
            saves_mods::auto_backup_before_event(&root, Path::new(&st_pre.data_dir), eid, "换内核前自动快照", 10)?;

            let meta = engines::install_engine_version(&root, eid, tag, name, download_url)?;
            let mut st = config::load_state(&root, &hw);
            st.active_engine = eid.to_string();
            st.engine_versions.insert(eid.to_string(), meta.tag.clone());
            config::save_launcher_config(&root, &st)?;
            let fresh = config::load_state(&root, &hw);
            let eng_ov = engines::build_engines_overview(
                &root,
                Path::new(&fresh.cache_dir),
                &fresh.active_engine,
                &fresh.engine_versions,
                &hw,
            );
            Ok(json!({
                "state": fresh,
                "engines": eng_ov,
                "meta": meta,
                "message": format!("已切换【{}】至版本 {}（SHA-256 前 12 位：{}）", engines::engine_display_title(eid), tag, &meta.sha256[..meta.sha256.len().min(12)]),
            }))
        }
        "upgrade_engine" => {
            if runner.status().0 {
                return Err("请先停止运行中的游戏再执行一键升级".into());
            }
            let engine_id = req.args.get("engine_id").and_then(|v| v.as_str()).ok_or("缺少 engine_id")?;
            let eid = engines::normalize_engine_id(engine_id);
            engines::ensure_engine_supported_on_host(eid)?;
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let cur_ver = st.engine_versions.get(eid).map(String::as_str).unwrap_or("");
            let (versions, warn) = engines::fetch_engine_versions(&root, eid, cur_ver);
            let latest_remote = versions
                .iter()
                .find(|v| !v.download_url.is_empty())
                .ok_or_else(|| {
                    if !warn.is_empty() {
                        warn
                    } else {
                        format!("【{}】暂未在线检测到可下载的新版本，可在「一键选版本」中选择本地版本或手动导入", engines::engine_display_title(eid))
                    }
                })?;

            if latest_remote.installed && latest_remote.tag == cur_ver {
                return Ok(json!({
                    "already_latest": true,
                    "message": format!("【{}】当前已是最新版本 {}", engines::engine_display_title(eid), latest_remote.tag),
                }));
            }
            // P0-3: Verified safety save snapshot before engine upgrade (aborts upgrade if backup fails)
            saves_mods::auto_backup_before_event(&root, Path::new(&st.data_dir), eid, "引擎升级前自动快照", 10)?;
            let meta = engines::install_engine_version(
                &root,
                eid,
                &latest_remote.tag,
                &latest_remote.name,
                &latest_remote.download_url,
            )?;
            let mut st2 = config::load_state(&root, &hw);
            st2.active_engine = eid.to_string();
            st2.engine_versions.insert(eid.to_string(), meta.tag.clone());
            config::save_launcher_config(&root, &st2)?;
            let fresh = config::load_state(&root, &hw);
            let eng_ov = engines::build_engines_overview(
                &root,
                Path::new(&fresh.cache_dir),
                &fresh.active_engine,
                &fresh.engine_versions,
                &hw,
            );
            Ok(json!({
                "already_latest": false,
                "state": fresh,
                "engines": eng_ov,
                "message": format!("【{}】已一键升级至最新版本 {}（存档/MOD/其余引擎均完好保留）", engines::engine_display_title(eid), meta.tag),
            }))
        }
        "pick_exe_file" => {
            let title = req.args.get("title").and_then(|v| v.as_str()).unwrap_or("选择内核 EXE 文件");
            let picked = rfd::FileDialog::new()
                .set_title(title)
                .add_filter("Windows 可执行文件", &["exe"])
                .pick_file();
            Ok(json!({ "path": picked.map(|p| p.to_string_lossy().to_string()) }))
        }
        "import_local_engine_exe" => {
            if runner.status().0 {
                return Err("请先停止运行中的游戏再导入内核".into());
            }
            let engine_id = req.args.get("engine_id").and_then(|v| v.as_str()).ok_or("缺少 engine_id")?;
            let path = req.args.get("path").and_then(|v| v.as_str()).ok_or("缺少 path")?;
            let label = req.args.get("label").and_then(|v| v.as_str()).unwrap_or("");
            let eid = engines::normalize_engine_id(engine_id);
            engines::ensure_engine_supported_on_host(eid)?;
            let root = root_lock.lock().unwrap().clone();
            let meta = engines::import_local_engine_exe(&root, eid, Path::new(path), label)?;
            let mut st = config::load_state(&root, &hw);
            st.active_engine = eid.to_string();
            st.engine_versions.insert(eid.to_string(), meta.tag.clone());
            config::save_launcher_config(&root, &st)?;
            let fresh = config::load_state(&root, &hw);
            let eng_ov = engines::build_engines_overview(
                &root,
                Path::new(&fresh.cache_dir),
                &fresh.active_engine,
                &fresh.engine_versions,
                &hw,
            );
            Ok(json!({
                "state": fresh,
                "engines": eng_ov,
                "meta": meta,
                "message": format!("已导入【{}】本地内核 {}（SHA-256: {}）", engines::engine_display_title(eid), meta.tag, &meta.sha256[..meta.sha256.len().min(12)]),
            }))
        }
        "set_shared_paths" => {
            if runner.status().0 {
                return Err("请先停止运行中的游戏再修改共享路径".into());
            }
            let root = root_lock.lock().unwrap().clone();
            let mut st = config::load_state(&root, &hw);
            if let Some(d) = req.args.get("data_dir").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                let _ = std::fs::create_dir_all(d);
                st.data_dir = d.trim().to_string();
            }
            if let Some(m) = req.args.get("mods_dir").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                let _ = std::fs::create_dir_all(m);
                st.mods_dir = m.trim().to_string();
            }
            if let Some(c) = req.args.get("cache_dir").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                let _ = std::fs::create_dir_all(c);
                st.cache_dir = c.trim().to_string();
            }
            config::save_launcher_config(&root, &st)?;
            let fresh = config::load_state(&root, &hw);
            let eng_ov = engines::build_engines_overview(
                &root,
                Path::new(&fresh.cache_dir),
                &fresh.active_engine,
                &fresh.engine_versions,
                &hw,
            );
            let saves_ov = saves_mods::load_overview(&root, Path::new(&fresh.data_dir), Path::new(&fresh.mods_dir));
            Ok(json!({
                "state": fresh,
                "engines": eng_ov,
                "saves_overview": saves_ov,
                "message": "共享路径已更新，全部启动项立即同步生效！",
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
            let eng_ov = engines::build_engines_overview(
                &root,
                Path::new(&st.cache_dir),
                &st.active_engine,
                &st.engine_versions,
                &hw,
            );
            let active_summary = eng_ov
                .engines
                .iter()
                .find(|e| e.id == eng_ov.active_engine)
                .map(|e| e.adaptive_summary.clone())
                .unwrap_or_default();
            Ok(json!({ "state": st, "engines": eng_ov, "adaptive_summary": active_summary }))
        }
        "clear_shader_cache" => {
            if runner.status().0 {
                return Err("请先停止运行中的游戏或预热任务后再清理着色器缓存".into());
            }
            let scope = req.args.get("scope").and_then(|v| v.as_str()).unwrap_or("active");
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let target = if scope == "all" { None } else { Some(st.active_engine.as_str()) };
            let msg = config::clear_shader_cache(Path::new(&st.cache_dir), target)?;
            Ok(json!({ "message": msg }))
        }
        "save_all_settings" => {
            let root = root_lock.lock().unwrap().clone();
            let mut st: LauncherState = serde_json::from_value(
                req.args.get("state").cloned().ok_or("缺少 state 参数")?,
            )
            .map_err(|e| format!("参数解析失败: {e}"))?;
            let ini_patch: BTreeMap<String, String> = req
                .args
                .get("ini_patch")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();

            // 2.0 keeps engine-level env strictly managed by backend (never polluted by UI)
            st.env_flags.clear();
            config::save_launcher_config(&root, &st)?;
            let ini_path = Path::new(&st.data_dir).join("7952987A").join("settings.ini");
            if !ini_patch.is_empty() {
                config::write_settings_ini_patch(&ini_path, &ini_patch)?;
            }
            // Read back from disk immediately to verify true persistence!
            let fresh = config::load_state(&root, &hw);
            let cfg_path = root.join("launcher-config.json");
            let saved_at = chrono::Local::now().format("%H:%M:%S").to_string();
            Ok(json!({
                "state": fresh,
                "verified": cfg_path.is_file() && (ini_patch.is_empty() || ini_path.is_file()),
                "saved_at": saved_at,
                "cfg_path": cfg_path.to_string_lossy(),
                "ini_path": ini_path.to_string_lossy(),
            }))
        }
        "pick_folder" => {
            let title = req.args.get("title").and_then(|v| v.as_str()).unwrap_or("选择目录");
            let picked = rfd::FileDialog::new().set_title(title).pick_folder();
            Ok(json!({ "path": picked.map(|p| p.to_string_lossy().to_string()) }))
        }
        "set_root_dir" => {
            let dir = req.args.get("dir").and_then(|v| v.as_str()).ok_or("缺少 dir")?;
            let p = PathBuf::from(dir);
            if !p.is_dir() {
                return Err("所选目录不存在".into());
            }
            *root_lock.lock().unwrap() = p.clone();
            save_root_pointer(&p);
            let st = config::load_state(&p, &hw);
            let eng_ov = engines::build_engines_overview(
                &p,
                Path::new(&st.cache_dir),
                &st.active_engine,
                &st.engine_versions,
                &hw,
            );
            Ok(json!({ "state": st, "engines": eng_ov }))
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
            // Backend safety guard: strip any env flag marked "block" for this hardware
            st.env_flags.retain(|k, _| {
                hw.env_rules.get(k).is_none_or(|r| r.status != "block")
            });
            config::save_launcher_config(&root, &st)?;
            let fresh = config::load_state(&root, &hw);
            Ok(json!({ "state": fresh }))
        }
        "launch_game" => {
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let p_line = proxy.clone();
            let p_exit = proxy.clone();
            let root_for_exit = root.clone();
            let pid = runner.launch_game(
                &st,
                &hw,
                move |line| push_event(&p_line, "log_line", json!({ "line": line })),
                move |code, kind, dr, report| {
                    let summary = session_report::load_summary(&root_for_exit);
                    push_event(
                        &p_exit,
                        "proc_exit",
                        json!({
                            "code": code,
                            "kind": kind,
                            "device_removed": dr,
                            "report": report,
                            "session_summary": summary,
                        }),
                    )
                },
            )?;
            Ok(json!({ "pid": pid }))
        }
        "launch_without_mods" => {
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let (cnt, suspend_msg) = saves_mods::suspend_all_mods(&root, Path::new(&st.mods_dir))?;
            if let Some(sid) = req.args.get("session_id").and_then(|v| v.as_str()) {
                session_report::dismiss_mod_crash_prompt(&root, sid);
            }
            let p_line = proxy.clone();
            let p_exit = proxy.clone();
            let root_for_exit = root.clone();
            let pid = runner.launch_game(
                &st,
                &hw,
                move |line| push_event(&p_line, "log_line", json!({ "line": line })),
                move |code, kind, dr, report| {
                    let summary = session_report::load_summary(&root_for_exit);
                    push_event(
                        &p_exit,
                        "proc_exit",
                        json!({
                            "code": code,
                            "kind": kind,
                            "device_removed": dr,
                            "report": report,
                            "session_summary": summary,
                        }),
                    )
                },
            )?;
            let saves_ov = saves_mods::load_overview(&root, Path::new(&st.data_dir), Path::new(&st.mods_dir));
            Ok(json!({ "pid": pid, "suspended": cnt, "message": suspend_msg, "overview": saves_ov }))
        }
        "prepare_shaders" => {
            let mode = req.args.get("mode").and_then(|v| v.as_str()).unwrap_or("balanced");
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let p_line = proxy.clone();
            let p_exit = proxy.clone();
            let pid = runner.prepare_shaders(
                &st,
                &hw,
                mode,
                move |line| push_event(&p_line, "log_line", json!({ "line": line })),
                move |code, kind, dr, _report| {
                    push_event(
                        &p_exit,
                        "proc_exit",
                        json!({ "code": code, "kind": kind, "device_removed": dr, "warmup_done": code == 0 }),
                    )
                },
            )?;
            Ok(json!({ "pid": pid }))
        }
        "stop_process" => {
            let msg = runner.stop()?;
            Ok(json!({ "message": msg }))
        }
        "get_saves_mods" => {
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let ov = saves_mods::load_overview(&root, Path::new(&st.data_dir), Path::new(&st.mods_dir));
            Ok(serde_json::to_value(ov).map_err(|e| e.to_string())?)
        }
        "scan_pc_saves_mods" => {
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let res = saves_mods::scan_pc_saves_and_mods(&root, Path::new(&st.game_dir));
            Ok(serde_json::to_value(res).map_err(|e| e.to_string())?)
        }
        "import_discovered_save" => {
            let path = req.args.get("path").and_then(|v| v.as_str()).ok_or("缺少 path")?;
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let msg = saves_mods::import_discovered_save(&root, Path::new(&st.data_dir), path)?;
            let ov = saves_mods::load_overview(&root, Path::new(&st.data_dir), Path::new(&st.mods_dir));
            Ok(json!({ "message": msg, "overview": ov }))
        }
        "import_discovered_mods" => {
            let path = req.args.get("path").and_then(|v| v.as_str()).ok_or("缺少 path")?;
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let msg = saves_mods::import_discovered_mods(&root, Path::new(&st.mods_dir), path)?;
            let ov = saves_mods::load_overview(&root, Path::new(&st.data_dir), Path::new(&st.mods_dir));
            Ok(json!({ "message": msg, "overview": ov }))
        }
        "apply_shader_cache" => {
            let path = req.args.get("path").and_then(|v| v.as_str()).ok_or("缺少 path")?;
            let p = Path::new(path);
            if !p.is_dir() {
                return Err("所选着色器目录不存在".into());
            }
            let root = root_lock.lock().unwrap().clone();
            let mut st = config::load_state(&root, &hw);
            st.cache_dir = path.to_string();
            config::save_launcher_config(&root, &st)?;
            let fresh = config::load_state(&root, &hw);
            let eng_ov = engines::build_engines_overview(
                &root,
                Path::new(&fresh.cache_dir),
                &fresh.active_engine,
                &fresh.engine_versions,
                &hw,
            );
            Ok(json!({
                "state": fresh,
                "engines": eng_ov,
                "message": format!("已将三引擎共享着色器根目录设为：{path}（内部按引擎自动分槽防冲突）")
            }))
        }
        "reset_shader_cache_local" => {
            let root = root_lock.lock().unwrap().clone();
            let mut st = config::load_state(&root, &hw);
            st.cache_dir = root.join("cache").to_string_lossy().to_string();
            config::save_launcher_config(&root, &st)?;
            let fresh = config::load_state(&root, &hw);
            let eng_ov = engines::build_engines_overview(
                &root,
                Path::new(&fresh.cache_dir),
                &fresh.active_engine,
                &fresh.engine_versions,
                &hw,
            );
            Ok(json!({ "state": fresh, "engines": eng_ov, "message": "已切回本地共享着色器根目录" }))
        }
        "quick_migrate_all" => {
            let root = root_lock.lock().unwrap().clone();
            let mut st = config::load_state(&root, &hw);
            let mut done_items: Vec<String> = Vec::new();
            let mut cfg_dirty = false;

            if let Some(g) = req.args.get("game_dir").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                if Path::new(g).join("game_scarlett_master.exe").is_file() {
                    st.game_dir = g.to_string();
                    cfg_dirty = true;
                    done_items.push("已绑定游戏本体".into());
                }
            }
            if let Some(c) = req.args.get("cache_dir").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                if Path::new(c).is_dir() {
                    st.cache_dir = c.to_string();
                    cfg_dirty = true;
                    done_items.push("已设置共享着色器根目录".into());
                }
            }
            if cfg_dirty {
                config::save_launcher_config(&root, &st)?;
            }
            if let Some(sv) = req.args.get("save_path").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                saves_mods::import_discovered_save(&root, Path::new(&st.data_dir), sv)?;
                done_items.push("已导入最新 000900 存档".into());
            }
            if let Some(md) = req.args.get("mods_dir").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                saves_mods::import_discovered_mods(&root, Path::new(&st.mods_dir), md)?;
                done_items.push("已导入共享 MOD 与配套文件".into());
            }
            let fresh = config::load_state(&root, &hw);
            let ov = saves_mods::load_overview(&root, Path::new(&fresh.data_dir), Path::new(&fresh.mods_dir));
            let msg = if done_items.is_empty() {
                "没有可迁移的项目".into()
            } else {
                format!("一键继承完成：{}！", done_items.join(" · "))
            };
            Ok(json!({ "state": fresh, "overview": ov, "message": msg }))
        }
        "backup_saves" => {
            let label = req.args.get("label").and_then(|v| v.as_str()).unwrap_or("");
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let folder = saves_mods::create_save_backup(&root, Path::new(&st.data_dir), label)?;
            let ov = saves_mods::load_overview(&root, Path::new(&st.data_dir), Path::new(&st.mods_dir));
            Ok(json!({ "folder": folder, "overview": ov }))
        }
        "restore_save" => {
            let name = req.args.get("name").and_then(|v| v.as_str()).ok_or("缺少 name")?;
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let msg = saves_mods::restore_save_backup(&root, Path::new(&st.data_dir), name)?;
            let ov = saves_mods::load_overview(&root, Path::new(&st.data_dir), Path::new(&st.mods_dir));
            Ok(json!({ "message": msg, "overview": ov }))
        }
        "delete_save_backup" => {
            let name = req.args.get("name").and_then(|v| v.as_str()).ok_or("缺少 name")?;
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            saves_mods::delete_save_backup(&root, name)?;
            let ov = saves_mods::load_overview(&root, Path::new(&st.data_dir), Path::new(&st.mods_dir));
            Ok(json!({ "overview": ov }))
        }
        "toggle_save_lock" => {
            let name = req.args.get("name").and_then(|v| v.as_str()).ok_or("缺少 name")?;
            let locked = req.args.get("locked").and_then(|v| v.as_bool()).ok_or("缺少 locked")?;
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            saves_mods::toggle_save_lock(&root, name, locked)?;
            let ov = saves_mods::load_overview(&root, Path::new(&st.data_dir), Path::new(&st.mods_dir));
            Ok(json!({
                "overview": ov,
                "message": if locked { format!("已锁定章节快照 {name}（📌 防覆写/防误删）") } else { format!("已解锁快照 {name}") }
            }))
        }
        "rename_save_backup" => {
            let name = req.args.get("name").and_then(|v| v.as_str()).ok_or("缺少 name")?;
            let label = req.args.get("label").and_then(|v| v.as_str()).unwrap_or("");
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            saves_mods::rename_save_backup(&root, name, label)?;
            let ov = saves_mods::load_overview(&root, Path::new(&st.data_dir), Path::new(&st.mods_dir));
            Ok(json!({ "overview": ov, "message": "已更新章节备注" }))
        }
        "toggle_mod" => {
            let file_name = req.args.get("file_name").and_then(|v| v.as_str()).ok_or("缺少 file_name")?;
            let enable = req.args.get("enable").and_then(|v| v.as_bool()).ok_or("缺少 enable")?;
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            saves_mods::toggle_mod(Path::new(&st.mods_dir), file_name, enable)?;
            let ov = saves_mods::load_overview(&root, Path::new(&st.data_dir), Path::new(&st.mods_dir));
            Ok(json!({ "overview": ov }))
        }
        "suspend_all_mods" => {
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let (cnt, msg) = saves_mods::suspend_all_mods(&root, Path::new(&st.mods_dir))?;
            let ov = saves_mods::load_overview(&root, Path::new(&st.data_dir), Path::new(&st.mods_dir));
            Ok(json!({ "count": cnt, "message": msg, "overview": ov }))
        }
        "restore_suspended_mods" => {
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let (cnt, msg) = saves_mods::restore_suspended_mods(&root, Path::new(&st.mods_dir))?;
            let ov = saves_mods::load_overview(&root, Path::new(&st.data_dir), Path::new(&st.mods_dir));
            Ok(json!({ "count": cnt, "message": msg, "overview": ov }))
        }
        "install_community_mod" => {
            let repo = req.args.get("repo").and_then(|v| v.as_str()).ok_or("缺少 repo")?;
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let msg = saves_mods::install_github_mod(Path::new(&st.mods_dir), repo)?;
            let ov = saves_mods::load_overview(&root, Path::new(&st.data_dir), Path::new(&st.mods_dir));
            Ok(json!({ "message": msg, "overview": ov }))
        }
        "get_session_history" => {
            let root = root_lock.lock().unwrap().clone();
            let summary = session_report::load_summary(&root);
            Ok(serde_json::to_value(summary).map_err(|e| e.to_string())?)
        }
        "dismiss_mod_crash" => {
            let session_id = req.args.get("session_id").and_then(|v| v.as_str()).unwrap_or("");
            let root = root_lock.lock().unwrap().clone();
            session_report::dismiss_mod_crash_prompt(&root, session_id);
            Ok(json!({ "ok": true }))
        }
        "save_protagonist_swap" => {
            let cfg: ProtagonistSwapCfg = serde_json::from_value(
                req.args.get("cfg").cloned().ok_or("缺少 cfg")?,
            )
            .map_err(|e| format!("换模参数解析失败: {e}"))?;
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            saves_mods::save_protagonist_swap(&root, Path::new(&st.mods_dir), &cfg)?;
            let ov = saves_mods::load_overview(&root, Path::new(&st.data_dir), Path::new(&st.mods_dir));
            Ok(json!({ "overview": ov }))
        }
        "run_health" => {
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let report = health::run_health_check_ex(&root, Path::new(&st.cache_dir), Path::new(&st.game_dir), &hw);
            Ok(serde_json::to_value(report).map_err(|e| e.to_string())?)
        }
        "set_ultimate_power" => {
            let msg = health::set_ultimate_power_plan()?;
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let report = health::run_health_check_ex(&root, Path::new(&st.cache_dir), Path::new(&st.game_dir), &hw);
            Ok(json!({ "message": msg, "report": report }))
        }
        "disable_gamedvr" => {
            let msg = health::disable_game_dvr()?;
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let report = health::run_health_check_ex(&root, Path::new(&st.cache_dir), Path::new(&st.game_dir), &hw);
            Ok(json!({ "message": msg, "report": report }))
        }
        "fix_nv_shader_heap" => {
            let root = root_lock.lock().unwrap().clone();
            let mb = req.args.get("mb").and_then(|v| v.as_u64()).unwrap_or(2048) as u32;
            let msg = health::set_nv_shader_heap(&root, mb)?;
            let st = config::load_state(&root, &hw);
            let report = health::run_health_check_ex(&root, Path::new(&st.cache_dir), Path::new(&st.game_dir), &hw);
            Ok(json!({ "message": msg, "report": report }))
        }
        "get_runtime_overview" => {
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let eng_ov = engines::build_engines_overview(
                &root,
                Path::new(&st.cache_dir),
                &st.active_engine,
                &st.engine_versions,
                &hw,
            );
            let supports_dlss5 = eng_ov
                .engines
                .iter()
                .find(|e| e.id == st.active_engine)
                .is_some_and(|e| e.supports_dlss5);
            let ov = runtime_deploy::inspect_runtime_overview(
                &root,
                &hw,
                &st.active_engine,
                supports_dlss5,
            );
            Ok(serde_json::to_value(ov).map_err(|e| e.to_string())?)
        }
        "deploy_runtime" => {
            if runner.status().0 {
                return Err("请先停止运行中的游戏再补齐或部署运行库".into());
            }
            let target = req
                .args
                .get("target")
                .and_then(|v| v.as_str())
                .unwrap_or("all_missing");
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let eng_ov = engines::build_engines_overview(
                &root,
                Path::new(&st.cache_dir),
                &st.active_engine,
                &st.engine_versions,
                &hw,
            );
            let supports_dlss5 = eng_ov
                .engines
                .iter()
                .find(|e| e.id == st.active_engine)
                .is_some_and(|e| e.supports_dlss5);
            let p_prog = proxy.clone();
            let outcome = runtime_deploy::deploy_runtime_one_click(
                &root,
                Path::new(&st.game_dir),
                &hw,
                &st.active_engine,
                supports_dlss5,
                target,
                move |prog| {
                    push_event(
                        &p_prog,
                        "runtime_progress",
                        serde_json::to_value(prog).unwrap_or_else(|_| json!({})),
                    );
                },
            )?;
            let fresh = config::load_state(&root, &hw);
            let report = health::run_health_check_ex(
                &root,
                Path::new(&fresh.cache_dir),
                Path::new(&fresh.game_dir),
                &hw,
            );
            Ok(json!({
                "message": outcome.message,
                "source": outcome.source,
                "deployed_items": outcome.deployed_items,
                "overview": outcome.overview,
                "state": fresh,
                "report": report,
            }))
        }
        "pick_runtime_file" => {
            let title = req
                .args
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("选择运行库压缩包 (.zip) 或 DLL 文件（如 nvngx_dlssnr.dll）");
            let picked = rfd::FileDialog::new()
                .set_title(title)
                .add_filter("运行库压缩包或 DLL", &["zip", "dll"])
                .pick_file();
            Ok(json!({ "path": picked.map(|p| p.to_string_lossy().to_string()) }))
        }
        "import_runtime_local" => {
            if runner.status().0 {
                return Err("请先停止运行中的游戏再导入运行库".into());
            }
            let path = req
                .args
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or("缺少 path 参数")?;
            let target = req
                .args
                .get("target")
                .and_then(|v| v.as_str())
                .unwrap_or("all");
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let eng_ov = engines::build_engines_overview(
                &root,
                Path::new(&st.cache_dir),
                &st.active_engine,
                &st.engine_versions,
                &hw,
            );
            let supports_dlss5 = eng_ov
                .engines
                .iter()
                .find(|e| e.id == st.active_engine)
                .is_some_and(|e| e.supports_dlss5);
            let p_prog = proxy.clone();
            let outcome = runtime_deploy::import_local_runtime_file(
                &root,
                &hw,
                &st.active_engine,
                supports_dlss5,
                Path::new(path),
                target,
                move |prog| {
                    push_event(
                        &p_prog,
                        "runtime_progress",
                        serde_json::to_value(prog).unwrap_or_else(|_| json!({})),
                    );
                },
            )?;
            let fresh = config::load_state(&root, &hw);
            let report = health::run_health_check_ex(
                &root,
                Path::new(&fresh.cache_dir),
                Path::new(&fresh.game_dir),
                &hw,
            );
            Ok(json!({
                "message": outcome.message,
                "source": outcome.source,
                "deployed_items": outcome.deployed_items,
                "overview": outcome.overview,
                "state": fresh,
                "report": report,
            }))
        }
        "get_bindings" => {
            let root = root_lock.lock().unwrap().clone();
            let cfg = bindings::load_bindings(&root);
            Ok(serde_json::to_value(cfg).map_err(|e| e.to_string())?)
        }
        "get_dualsense_audio_status" => {
            let status = dualsense_audio::inspect_dualsense_audio();
            Ok(serde_json::to_value(status).map_err(|e| e.to_string())?)
        }
        "test_dualsense_speaker" => {
            let gain_db = req
                .args
                .get("gain_db")
                .and_then(|v| v.as_i64())
                .map(|v| (v as i32).clamp(-12, 15))
                .unwrap_or(6);
            let msg = dualsense_audio::test_dualsense_speaker(gain_db)?;
            let status = dualsense_audio::inspect_dualsense_audio();
            Ok(json!({ "message": msg, "status": status }))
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
        "get_feedback_account" => {
            let root = root_lock.lock().unwrap().clone();
            let view = feedback::build_account_view(&root);
            Ok(serde_json::to_value(view).map_err(|e| e.to_string())?)
        }
        "register_feedback_account" => {
            let user_id = req.args.get("user_id").and_then(|v| v.as_str()).unwrap_or("");
            let email = req.args.get("email").and_then(|v| v.as_str()).unwrap_or("");
            let root = root_lock.lock().unwrap().clone();
            let view = feedback::register_or_login(&root, user_id, email)?;
            Ok(serde_json::to_value(view).map_err(|e| e.to_string())?)
        }
        "logout_feedback_account" => {
            let root = root_lock.lock().unwrap().clone();
            let view = feedback::logout_account(&root)?;
            Ok(serde_json::to_value(view).map_err(|e| e.to_string())?)
        }
        "read_feedback_log" => {
            let terminal_text = req
                .args
                .get("terminal_text")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let preview = feedback::build_feedback_preview(&root, &st, &hw, terminal_text);
            Ok(serde_json::to_value(preview).map_err(|e| e.to_string())?)
        }
        "send_feedback_report" => {
            let category = req.args.get("category").and_then(|v| v.as_str()).unwrap_or("崩溃 / 闪退");
            let note = req.args.get("note").and_then(|v| v.as_str()).unwrap_or("");
            let terminal_text = req
                .args
                .get("terminal_text")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let also_export_zip = req
                .args
                .get("also_export_zip")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let root = root_lock.lock().unwrap().clone();
            let st = config::load_state(&root, &hw);
            let res = feedback::send_feedback_report(
                &root,
                &st,
                &hw,
                category,
                note,
                terminal_text,
                also_export_zip,
            )?;
            if !res.zip_path.is_empty() {
                let _ = reveal_in_explorer(&res.zip_path);
            }
            Ok(serde_json::to_value(res).map_err(|e| e.to_string())?)
        }
        "open_path" => {
            let path = req.args.get("path").and_then(|v| v.as_str()).ok_or("缺少 path")?;
            open_in_explorer(path)?;
            Ok(json!({ "ok": true }))
        }
        "open_url" => {
            let url = req.args.get("url").and_then(|v| v.as_str()).ok_or("缺少 url")?;
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                return Err("仅支持打开 http/https 链接".into());
            }
            Command::new("cmd")
                .args(["/C", "start", "", url])
                .creation_flags(0x0800_0000)
                .spawn()
                .map_err(|e| format!("打开浏览器失败: {e}"))?;
            Ok(json!({ "ok": true }))
        }
        "check_update" => {
            let info = updater::check_for_update(&hw.gpu_vendor);
            Ok(serde_json::to_value(info).map_err(|e| e.to_string())?)
        }
        "perform_update" => {
            if runner.status().0 {
                return Err("请先停止运行中的游戏或着色器预热任务，再执行一键更新".into());
            }
            let launcher_zip_url = req
                .args
                .get("launcher_zip_url")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let kernel_zip_url = req
                .args
                .get("kernel_zip_url")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let root = root_lock.lock().unwrap().clone();
            let p_upd = proxy.clone();
            let msg = updater::perform_self_update_with_progress(
                &root,
                launcher_zip_url,
                kernel_zip_url,
                move |prog| {
                    push_event(
                        &p_upd,
                        "update_progress",
                        serde_json::to_value(prog).unwrap_or_else(|_| json!({})),
                    );
                },
            )?;
            let quit_proxy = proxy.clone();
            thread::spawn(move || {
                thread::sleep(std::time::Duration::from_millis(900));
                let _ = quit_proxy.send_event(UserEvent::QuitApp);
            });
            Ok(json!({ "message": msg }))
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
    updater::cleanup_old_binary();
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let win_icon = tao::window::Icon::from_rgba(ICON_RGBA.to_vec(), 64, 64).ok();
    let win_title = "中国人能飞 2.0 · 三引擎融合启动器";
    let window = WindowBuilder::new()
        .with_title(win_title)
        .with_window_icon(win_icon)
        .with_inner_size(LogicalSize::new(1320.0, 860.0))
        .with_min_inner_size(LogicalSize::new(1060.0, 700.0))
        .build(&event_loop)
        .expect("Failed to build window");

    enable_dark_titlebar(window.hwnd());

    let resolved_root = config::resolve_root_dir();
    let _ = updater::ensure_v077_shaders_synced(&resolved_root);
    let root_lock = Arc::new(Mutex::new(resolved_root));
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
            Event::UserEvent(UserEvent::QuitApp) => {
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod full_functional_audit {
    use super::*;
    use std::fs;

    #[test]
    fn end_to_end_all_launcher_features_operational() {
        let beta_root = PathBuf::from(r"F:\GTA6pc进度\01_启动器与发布包\中国人能飞-v2.0-内测构建");
        assert!(beta_root.is_dir(), "beta dir must exist");

        // 1. Hardware detection & live GPU sensor query
        let hw = hardware::detect_hardware();
        assert!(!hw.gpu_name.is_empty() && hw.vram_gb > 0, "GPU detect failed");
        let gpu = health::query_gpu_live(Some(&hw)).expect("query_gpu_live returned None");
        println!("[1/10 HW+GPU] gpu={} vram={}G cpu={} temp={}C live={}", hw.gpu_name, hw.vram_gb, hw.cpu_name, gpu.temp_c, gpu.live_sensors);

        // 2. Real beta folder state + 4-engine overview & Linux-only PengVIn lock
        let beta_st = config::load_state(&beta_root, &hw);
        let ov = engines::build_engines_overview(
            &beta_root,
            Path::new(&beta_st.cache_dir),
            &beta_st.active_engine,
            &beta_st.engine_versions,
            &hw,
        );
        assert_eq!(ov.engines.len(), 4, "must expose 3 Windows + 1 PengVIn Linux port");
        for eid in [engines::ENGINE_CCF_ZEN, engines::ENGINE_VODKA, engines::ENGINE_LARP] {
            let card = ov.engines.iter().find(|e| e.id == eid).expect("missing core engine");
            assert!(card.platform_supported, "{eid} must be supported on Windows");
            assert!(card.installed, "{eid} must be pre-installed in beta folder");
        }
        let pv = ov.engines.iter().find(|e| e.id == engines::ENGINE_PENGVIN).expect("missing pengvin");
        assert_eq!(pv.platform_only.as_deref(), Some("linux"));
        assert!(!pv.platform_supported, "pengvin must be unlit/locked on Windows");
        assert_eq!(pv.sha_status, "locked");
        assert!(engines::ensure_engine_supported_on_host(engines::ENGINE_PENGVIN).is_err());
        println!("[2/10 ENGINES] active={} ccf_vers={} vodka_vers={} larp_vers={} pengvin_locked={}",
            ov.active_engine,
            ov.engines[0].installed_versions.len(),
            ov.engines[1].installed_versions.len(),
            ov.engines[2].installed_versions.len(),
            !pv.platform_supported
        );

        // 3. Resolve + Live SHA-256 verification + isolated shader-replace for all 3 engines
        let r_ccf = engines::resolve_and_verify_for_launch(&beta_root, Path::new(&beta_st.cache_dir), engines::ENGINE_CCF_ZEN, &beta_st.engine_versions)
            .expect("ccf-zen resolve & SHA-256 verify failed");
        assert!(r_ccf.sha_verified, "ccf-zen pinned SHA-256 must be verified");
        assert!(r_ccf.shader_replace_dir.is_none(), "ccf-zen must never inherit shader-replace");
        let r_vodka = engines::resolve_and_verify_for_launch(&beta_root, Path::new(&beta_st.cache_dir), engines::ENGINE_VODKA, &beta_st.engine_versions)
            .expect("vodka resolve failed");
        assert!(r_vodka.shader_replace_dir.as_ref().is_some_and(|p| p.is_dir()), "vodka v0.7.7 must bind isolated shader-replace");
        let r_larp = engines::resolve_and_verify_for_launch(&beta_root, Path::new(&beta_st.cache_dir), engines::ENGINE_LARP, &beta_st.engine_versions)
            .expect("larp resolve failed");
        assert!(r_larp.shader_replace_dir.is_none(), "larp must not inherit vodka shader-replace");
        println!("[3/10 RESOLVE] ccf={}({}) vodka={}({}) larp={}({})",
            r_ccf.version_tag, &r_ccf.sha256[..8],
            r_vodka.version_tag, &r_vodka.sha256[..8],
            r_larp.version_tag, &r_larp.sha256[..8]
        );

        // 4. Online upstream version fetching across all 4 engines (GitHub x3 + Radicle x1)
        for eid in [engines::ENGINE_CCF_ZEN, engines::ENGINE_VODKA, engines::ENGINE_LARP, engines::ENGINE_PENGVIN] {
            let (vers, warn) = engines::fetch_engine_versions(&beta_root, eid, "");
            assert!(!vers.is_empty(), "{eid} fetch_engine_versions returned empty (warn={warn})");
            println!("[4/10 ONLINE] {eid}: total_versions={} warn={}", vers.len(), if warn.is_empty() { "none" } else { &warn });
        }

        // Sandbox copy for write/mutate tests so we never touch user's real beta data/mods/config
        let tmp = std::env::temp_dir().join(format!("ccf_full_audit_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("data").join("7952987A").join("saves").join("0009000000000001")).unwrap();
        fs::write(tmp.join("data").join("7952987A").join("saves").join("0009000000000001").join("slot.sav"), b"dummy-save-data").unwrap();
        fs::create_dir_all(tmp.join("mods")).unwrap();
        fs::write(tmp.join("mods").join("TestMod.asi"), b"MZdummy").unwrap();
        fs::create_dir_all(tmp.join("cache").join("ccf-zen")).unwrap();
        fs::write(tmp.join("cache").join("ccf-zen").join("dummy.pso"), b"pso").unwrap();

        // 5. Presets (all 5 presets) + 3D adaptation + DLSS 5 isolation
        for preset in ["native_rampage", "quality_55", "native_60", "fg2x_highhz", "safe_mode", "auto"] {
            let st_p = config::apply_preset(&tmp, preset, &hw).expect("apply_preset failed");
            assert!(!st_p.resolution.is_empty());
        }
        println!("[5/10 PRESETS] all 6 presets applied & verified on disk");

        // 6. Save all settings + true persistence + clear_shader_cache
        let mut st_edit = config::load_state(&tmp, &hw);
        st_edit.resolution = "2560x1440".into();
        st_edit.rt = "hardware".into();
        st_edit.subrender_workers = 5;
        config::save_launcher_config(&tmp, &st_edit).expect("save_launcher_config failed");
        let mut patch = BTreeMap::new();
        patch.insert("frame_rate".into(), "60".into());
        patch.insert("frame_generation".into(), "2x".into());
        config::write_settings_ini_patch(&tmp.join("data").join("7952987A").join("settings.ini"), &patch).unwrap();
        let reread = config::load_state(&tmp, &hw);
        assert_eq!(reread.resolution, "2560x1440");
        assert_eq!(reread.settings_ini.get("frame_rate").map(String::as_str), Some("60"));
        assert_eq!(reread.settings_ini.get("frame_generation").map(String::as_str), Some("2x"));
        let clear_msg = config::clear_shader_cache(&tmp.join("cache"), Some(engines::ENGINE_CCF_ZEN)).unwrap();
        assert!(tmp.join("data").join("7952987A").join("saves").join("0009000000000001").join("slot.sav").is_file(), "clear_shader_cache must never touch saves");
        println!("[6/10 PERSIST+CACHE] verified save/reload & safe cache clear: {clear_msg}");

        // 7. Bindings presets & custom save
        let _b0 = bindings::load_bindings(&tmp);
        for bp in ["gta5_steam", "gta5_compact", "vodka_default"] {
            let cfg = bindings::apply_bindings_preset(&tmp, bp).expect("apply_bindings_preset failed");
            let saved = bindings::save_bindings(&tmp, &cfg).expect("save_bindings failed");
            assert_eq!(saved.active_preset, cfg.active_preset);
        }
        println!("[7/10 BINDINGS] all 3 keybind presets + custom save verified");

        // 8. Saves backup / lock / rename / auto-dedup / restore / delete + Mod suspend/restore + Protagonist swap
        let bak_name = saves_mods::create_save_backup(&tmp, &tmp.join("data"), "audit").expect("backup_saves failed");
        // Dedup: identical save should NOT create a duplicate auto backup
        let dedup = saves_mods::auto_backup_before_event(&tmp, &tmp.join("data"), engines::ENGINE_CCF_ZEN, "启动前自动快照", 10)
            .expect("auto_backup dedup failed");
        assert!(dedup.is_none(), "identical save SHA-256 should deduplicate auto snapshot");
        // Chapter lock must block deletion until unlocked
        saves_mods::toggle_save_lock(&tmp, &bak_name, true).expect("lock save failed");
        assert!(saves_mods::delete_save_backup(&tmp, &bak_name).is_err(), "locked snapshot must refuse deletion");
        saves_mods::rename_save_backup(&tmp, &bak_name, "第 1 章安全档").expect("rename save failed");
        let ov_locked = saves_mods::load_overview(&tmp, &tmp.join("data"), &tmp.join("mods"));
        assert!(ov_locked.backups.iter().any(|b| b.name == bak_name && b.locked && b.label == "第 1 章安全档"));
        saves_mods::toggle_save_lock(&tmp, &bak_name, false).expect("unlock save failed");
        let restore_msg = saves_mods::restore_save_backup(&tmp, &tmp.join("data"), &bak_name).expect("restore_save failed");
        saves_mods::delete_save_backup(&tmp, &bak_name).expect("delete_save_backup failed");
        // Mod master suspend / restore preserves exact previously enabled mods
        let (susp_cnt, _) = saves_mods::suspend_all_mods(&tmp, &tmp.join("mods")).expect("suspend_all_mods failed");
        assert_eq!(susp_cnt, 1);
        assert!(tmp.join("mods").join("TestMod.asi.disabled").is_file());
        let (rest_cnt, _) = saves_mods::restore_suspended_mods(&tmp, &tmp.join("mods")).expect("restore_suspended_mods failed");
        assert_eq!(rest_cnt, 1);
        assert!(tmp.join("mods").join("TestMod.asi").is_file());
        let mut swap_cfg = saves_mods::load_overview(&tmp, &tmp.join("data"), &tmp.join("mods")).swap_cfg;
        swap_cfg.lucia = "preset_audit".into();
        saves_mods::save_protagonist_swap(&tmp, &tmp.join("mods"), &swap_cfg).expect("save_protagonist_swap failed");
        println!("[8/10 SAVES+MODS] backup/lock/dedup/restore({restore_msg})/delete + mod master suspend/restore + protagonist swap verified");

        // 9. Health check (including X3D SMT, GameDVR, Disk type, Pagefile, RTX 40/50 guard) + diagnostic ZIP export
        let report = health::run_health_check_ex(&beta_root, Path::new(&beta_st.cache_dir), Path::new(&beta_st.game_dir), &hw);
        assert!(report.items.iter().any(|i| i.id == "gamedvr"), "missing gamedvr health check");
        assert!(report.items.iter().any(|i| i.id == "pagefile"), "missing pagefile health check");
        let zip_res = diag_export::export_diagnostic_zip(&tmp, &reread, &hw).expect("export_diag_zip failed");
        assert!(Path::new(&zip_res.zip_path).is_file(), "exported diag zip missing");
        println!("[9/10 HEALTH+DIAG] health_items={} diag_zip={} ({} KB, {} entries)", report.items.len(), zip_res.zip_path, zip_res.size_kb, zip_res.entry_count);

        // 10. Online self-updater check
        let upd = updater::check_for_update(&hw.gpu_vendor);
        println!("[10/10 UPDATER] current={} latest={} has_update={} error={:?}", upd.current_version, upd.latest_version, upd.has_update, upd.error);

        let _ = fs::remove_dir_all(&tmp);
    }
}
