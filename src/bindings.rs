use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const ACTION_KEYS: &[&str] = &[
    "MoveUp",
    "MoveDown",
    "MoveLeft",
    "MoveRight",
    "RT",
    "LT",
    "A",
    "Sprint",
    "B",
    "X",
    "Y",
    "LB",
    "RB",
    "LS",
    "RS",
    "Focus",
    "Menu",
    "View",
    "DpadUp",
    "DpadDown",
    "DpadLeft",
    "DpadRight",
    "Horn",
    "Handbrake",
    "Headlights",
    "QuickThrow",
    "SwitchShoulder",
    "Dive",
    "VehicleAim",
    "AircraftYawLeft",
    "AircraftYawRight",
    "AircraftPitchForward",
    "AircraftPitchBack",
    "AircraftGear",
    "RightStickMouse",
    "LookUp",
    "LookDown",
    "LookLeft",
    "LookRight",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BindingsConfig {
    pub exists: bool,
    pub path: String,
    pub active_preset: String,
    pub aim_sensitivity: f32,
    pub stick_sensitivity: f32,
    pub invert_y: bool,
    pub keyboard_driving: bool,
    pub vehicle_auto_center: String,
    pub native_actions: bool,
    pub wheel_weapon_switch: bool,
    pub auto_pad_layout: bool,
    pub sprint_mode: String,
    pub prompts: String,
    pub keys: BTreeMap<String, String>,
}

pub fn bindings_path(root: &Path) -> PathBuf {
    root.join("bindings.ini")
}

fn default_vodka_keys() -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for (k, v) in [
        ("MoveUp", "W"),
        ("MoveDown", "S"),
        ("MoveLeft", "A"),
        ("MoveRight", "D"),
        ("Sprint", "none"),
        ("RT", "Mouse1"),
        ("LT", "Mouse2"),
        ("A", "Shift, Enter"),
        ("B", "R, Backspace"),
        ("X", "Space, X"),
        ("Y", "F"),
        ("LB", "Tab"),
        ("RB", "Q, Mouse5"),
        ("LS", "Ctrl"),
        ("RS", "C, Mouse3"),
        ("Focus", "CapsLock, Mouse4"),
        ("Menu", "Esc"),
        ("View", "V"),
        ("DpadUp", "Up"),
        ("DpadDown", "Down"),
        ("DpadLeft", "Left"),
        ("DpadRight", "E, Right"),
        ("Horn", "N"),
        ("Handbrake", "Space"),
        ("Headlights", "H"),
        ("QuickThrow", "G"),
        ("SwitchShoulder", "X"),
        ("Dive", "Ctrl"),
        ("VehicleAim", "Mouse2"),
        ("AircraftYawLeft", "Q"),
        ("AircraftYawRight", "E"),
        ("AircraftPitchForward", "Shift"),
        ("AircraftPitchBack", "Ctrl"),
        ("AircraftGear", "G"),
        ("RightStickMouse", "Alt"),
        ("LookUp", "I"),
        ("LookDown", "K"),
        ("LookLeft", "J"),
        ("LookRight", "L"),
    ] {
        m.insert(k.to_string(), v.to_string());
    }
    m
}

fn preset_keys(preset_id: &str) -> Result<(BTreeMap<String, String>, &'static str), String> {
    let mut m = default_vodka_keys();
    match preset_id {
        // Steam GTA 5 PC Full-Size Classic (E horn, Shift hold auto-sprint, Space jump/handbrake, Q cover, Num8/Num5 flight pitch)
        "gta5_steam" => {
            m.insert("Sprint".into(), "Shift".into());
            m.insert("A".into(), "Shift, Enter".into());
            m.insert("B".into(), "R, Backspace".into());
            m.insert("X".into(), "Space".into());
            m.insert("Y".into(), "F".into());
            m.insert("LB".into(), "Tab".into());
            m.insert("RB".into(), "Q, Mouse5".into());
            m.insert("LS".into(), "Ctrl".into());
            m.insert("RS".into(), "C, Mouse3".into());
            m.insert("Focus".into(), "CapsLock, Mouse4".into());
            m.insert("Horn".into(), "E".into());
            m.insert("Handbrake".into(), "Space".into());
            m.insert("Headlights".into(), "H".into());
            m.insert("QuickThrow".into(), "G".into());
            m.insert("SwitchShoulder".into(), "X".into());
            m.insert("Dive".into(), "Ctrl".into());
            m.insert("VehicleAim".into(), "Mouse2".into());
            m.insert("AircraftPitchForward".into(), "Num8".into());
            m.insert("AircraftPitchBack".into(), "Num5".into());
            m.insert("AircraftYawLeft".into(), "Q".into());
            m.insert("AircraftYawRight".into(), "E".into());
            m.insert("AircraftGear".into(), "G".into());
            Ok((m, "tap"))
        }
        // Steam GTA 5 PC Compact / Laptop (87-key / no numpad: Shift/Ctrl flight pitch, E horn, Shift auto-sprint)
        "gta5_compact" => {
            m.insert("Sprint".into(), "Shift".into());
            m.insert("A".into(), "Shift, Enter".into());
            m.insert("B".into(), "R, Backspace".into());
            m.insert("X".into(), "Space".into());
            m.insert("Y".into(), "F".into());
            m.insert("LB".into(), "Tab".into());
            m.insert("RB".into(), "Q, Mouse5".into());
            m.insert("LS".into(), "Ctrl".into());
            m.insert("RS".into(), "C, Mouse3".into());
            m.insert("Focus".into(), "CapsLock, Mouse4".into());
            m.insert("Horn".into(), "E".into());
            m.insert("Handbrake".into(), "Space".into());
            m.insert("Headlights".into(), "H".into());
            m.insert("QuickThrow".into(), "G".into());
            m.insert("SwitchShoulder".into(), "X".into());
            m.insert("Dive".into(), "Ctrl".into());
            m.insert("VehicleAim".into(), "Mouse2".into());
            m.insert("AircraftPitchForward".into(), "Shift".into());
            m.insert("AircraftPitchBack".into(), "Ctrl".into());
            m.insert("AircraftYawLeft".into(), "Q".into());
            m.insert("AircraftYawRight".into(), "E".into());
            m.insert("AircraftGear".into(), "G".into());
            Ok((m, "tap"))
        }
        "vodka_default" => Ok((m, "tap")),
        _ => Err(format!("未知键位预设: {preset_id}")),
    }
}

fn detect_preset(keys: &BTreeMap<String, String>) -> String {
    let horn = keys.get("Horn").map(|s| s.as_str()).unwrap_or("");
    let sprint = keys.get("Sprint").map(|s| s.as_str()).unwrap_or("");
    let pitch_f = keys.get("AircraftPitchForward").map(|s| s.as_str()).unwrap_or("");
    if horn.eq_ignore_ascii_case("E") && sprint.eq_ignore_ascii_case("Shift") && pitch_f.eq_ignore_ascii_case("Num8") {
        return "gta5_steam".into();
    }
    if horn.eq_ignore_ascii_case("E") && sprint.eq_ignore_ascii_case("Shift") && pitch_f.eq_ignore_ascii_case("Shift") {
        return "gta5_compact".into();
    }
    if horn.eq_ignore_ascii_case("N") && sprint.eq_ignore_ascii_case("none") && pitch_f.eq_ignore_ascii_case("Shift") {
        return "vodka_default".into();
    }
    "custom".into()
}

pub fn load_bindings(root: &Path) -> BindingsConfig {
    let p = bindings_path(root);
    let exists = p.is_file();
    let mut keys = default_vodka_keys();

    let mut aim_sensitivity = 0.0015f32;
    let mut stick_sensitivity = 0.135f32;
    let mut invert_y = false;
    let mut keyboard_driving = true;
    let mut vehicle_auto_center = "auto".to_string();
    let mut native_actions = true;
    let mut wheel_weapon_switch = true;
    let mut auto_pad_layout = true;
    let mut sprint_mode = "tap".to_string();
    let mut prompts = "auto".to_string();

    if let Ok(raw) = fs::read_to_string(&p) {
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
                continue;
            }
            let Some((k, v)) = trimmed.split_once('=') else { continue };
            let key = k.trim();
            let val = v.trim();
            match key {
                "AimSensitivity" => {
                    if let Ok(n) = val.parse::<f32>() {
                        aim_sensitivity = n;
                    }
                }
                "Sensitivity" => {
                    if let Ok(n) = val.parse::<f32>() {
                        stick_sensitivity = n;
                    }
                }
                "InvertY" => invert_y = val == "1" || val.eq_ignore_ascii_case("true") || val.eq_ignore_ascii_case("on"),
                "KeyboardDriving" => {
                    keyboard_driving = val == "1" || val.eq_ignore_ascii_case("true") || val.eq_ignore_ascii_case("on")
                }
                "VehicleAutoCenter" => vehicle_auto_center = val.to_ascii_lowercase(),
                "NativeActions" => {
                    native_actions = val == "1" || val.eq_ignore_ascii_case("true") || val.eq_ignore_ascii_case("on")
                }
                "WheelWeaponSwitch" => {
                    wheel_weapon_switch = val == "1" || val.eq_ignore_ascii_case("true") || val.eq_ignore_ascii_case("on")
                }
                "AutoPadLayout" => {
                    auto_pad_layout = val == "1" || val.eq_ignore_ascii_case("true") || val.eq_ignore_ascii_case("on")
                }
                "SprintMode" => sprint_mode = val.to_ascii_lowercase(),
                "Prompts" => prompts = val.to_ascii_lowercase(),
                other => {
                    if let Some(&canon) = ACTION_KEYS.iter().find(|&&ak| ak.eq_ignore_ascii_case(other)) {
                        keys.insert(canon.to_string(), val.to_string());
                    }
                }
            }
        }
    }

    let active_preset = detect_preset(&keys);
    BindingsConfig {
        exists,
        path: p.to_string_lossy().to_string(),
        active_preset,
        aim_sensitivity,
        stick_sensitivity,
        invert_y,
        keyboard_driving,
        vehicle_auto_center,
        native_actions,
        wheel_weapon_switch,
        auto_pad_layout,
        sprint_mode,
        prompts,
        keys,
    }
}

pub fn save_bindings(root: &Path, cfg: &BindingsConfig) -> Result<BindingsConfig, String> {
    let p = bindings_path(root);
    let b = |v: bool| if v { "1" } else { "0" };
    let g = |k: &str, def: &'static str| -> &str {
        cfg.keys
            .get(k)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(def)
    };

    let mut out = String::with_capacity(2048);
    out.push_str("# Save to reload bindings while playing, or use F10 -> Controls.\r\n");
    out.push_str("# Restart to change Enabled, NativeAim, MenuMouse or prompt icons.\r\n");
    out.push_str("# Live hotkeys: F5 = on-foot mode, F6 = cursor lock, F8 = auto-center, [/] = AimSensitivity\r\n");
    out.push_str(&format!("Sensitivity = {:.3}\r\n", cfg.stick_sensitivity.clamp(0.03, 0.50)));
    out.push_str("NativeAim = 1\r\n");
    out.push_str(&format!("AimSensitivity = {:.4}\r\n", cfg.aim_sensitivity.clamp(0.0003, 0.0100)));
    out.push_str(&format!("InvertY = {}\r\n", b(cfg.invert_y)));
    out.push_str("MenuMouse = 1\r\n");
    out.push_str(&format!("Prompts = {}\r\n", cfg.prompts));
    out.push_str("# Set to 0 when your on-foot bindings already match the game controller layout.\r\n");
    out.push_str(&format!("AutoPadLayout = {}\r\n", b(cfg.auto_pad_layout)));
    out.push_str(&format!("KeyboardDriving = {}\r\n", b(cfg.keyboard_driving)));
    out.push_str(&format!("VehicleAutoCenter = {}\r\n", cfg.vehicle_auto_center));
    out.push_str(&format!("NativeActions = {}\r\n", b(cfg.native_actions)));
    out.push_str(&format!("WheelWeaponSwitch = {}\r\n", b(cfg.wheel_weapon_switch)));
    out.push_str(&format!("Headlights = {}\r\n", g("Headlights", "H")));
    out.push_str(&format!("QuickThrow = {}\r\n", g("QuickThrow", "G")));
    out.push_str(&format!("SwitchShoulder = {}\r\n", g("SwitchShoulder", "X")));
    out.push_str(&format!("Dive = {}\r\n", g("Dive", "Ctrl")));
    out.push_str(&format!("VehicleAim = {}\r\n", g("VehicleAim", "Mouse2")));
    out.push_str(&format!("Horn = {}\r\n", g("Horn", "E")));
    out.push_str(&format!("Handbrake = {}\r\n", g("Handbrake", "Space")));
    out.push_str(&format!("AircraftYawLeft = {}\r\n", g("AircraftYawLeft", "Q")));
    out.push_str(&format!("AircraftYawRight = {}\r\n", g("AircraftYawRight", "E")));
    out.push_str(&format!("AircraftPitchForward = {}\r\n", g("AircraftPitchForward", "Num8")));
    out.push_str(&format!("AircraftPitchBack = {}\r\n", g("AircraftPitchBack", "Num5")));
    out.push_str(&format!("AircraftGear = {}\r\n", g("AircraftGear", "G")));
    out.push_str(&format!("Focus = {}\r\n", g("Focus", "CapsLock, Mouse4")));
    out.push_str(&format!("RightStickMouse = {}\r\n", g("RightStickMouse", "Alt")));
    out.push_str(&format!("MoveUp = {}\r\n", g("MoveUp", "W")));
    out.push_str(&format!("MoveDown = {}\r\n", g("MoveDown", "S")));
    out.push_str(&format!("MoveLeft = {}\r\n", g("MoveLeft", "A")));
    out.push_str(&format!("MoveRight = {}\r\n", g("MoveRight", "D")));
    out.push_str(&format!("Sprint = {}\r\n", g("Sprint", "Shift")));
    out.push_str(&format!("SprintMode = {}\r\n", cfg.sprint_mode));
    out.push_str(&format!("RT = {}\r\n", g("RT", "Mouse1")));
    out.push_str(&format!("LT = {}\r\n", g("LT", "Mouse2")));
    out.push_str(&format!("A = {}\r\n", g("A", "Shift, Enter")));
    out.push_str(&format!("B = {}\r\n", g("B", "R, Backspace")));
    out.push_str(&format!("X = {}\r\n", g("X", "Space")));
    out.push_str(&format!("Y = {}\r\n", g("Y", "F")));
    out.push_str(&format!("LB = {}\r\n", g("LB", "Tab")));
    out.push_str(&format!("RB = {}\r\n", g("RB", "Q, Mouse5")));
    out.push_str(&format!("LS = {}\r\n", g("LS", "Ctrl")));
    out.push_str(&format!("RS = {}\r\n", g("RS", "C, Mouse3")));
    out.push_str(&format!("Menu = {}\r\n", g("Menu", "Esc")));
    out.push_str(&format!("View = {}\r\n", g("View", "V")));
    out.push_str(&format!("DpadUp = {}\r\n", g("DpadUp", "Up")));
    out.push_str(&format!("DpadDown = {}\r\n", g("DpadDown", "Down")));
    out.push_str(&format!("DpadLeft = {}\r\n", g("DpadLeft", "Left")));
    out.push_str(&format!("DpadRight = {}\r\n", g("DpadRight", "E, Right")));
    out.push_str(&format!("LookUp = {}\r\n", g("LookUp", "I")));
    out.push_str(&format!("LookDown = {}\r\n", g("LookDown", "K")));
    out.push_str(&format!("LookLeft = {}\r\n", g("LookLeft", "J")));
    out.push_str(&format!("LookRight = {}\r\n", g("LookRight", "L")));

    let tmp = p.with_extension("ini.tmp");
    fs::write(&tmp, out.as_bytes()).map_err(|e| format!("写入临时键位文件失败: {e}"))?;
    fs::rename(&tmp, &p).map_err(|e| format!("保存 bindings.ini 失败: {e}"))?;
    let fresh = load_bindings(root);
    // Keep CCF/LARP translated runtime bindings synced immediately (supports live 300ms hot-reload)
    let _ = write_ccf_runtime_bindings_from(root, &fresh);
    Ok(fresh)
}

fn strip_key_tokens(raw: &str, drop_ci: &[&str]) -> String {
    let kept: Vec<&str> = raw
        .split(',')
        .map(str::trim)
        .filter(|tok| {
            !tok.is_empty()
                && !tok.eq_ignore_ascii_case("none")
                && !drop_ci.iter().any(|d| tok.eq_ignore_ascii_case(d))
        })
        .collect();
    if kept.is_empty() {
        "none".to_string()
    } else {
        kept.join(", ")
    }
}

/// Generates a CCF 2.0 / LARP compatible runtime bindings file (`logs/ccf_bindings_runtime.ini`)
/// from the shared VODKA-format `bindings.ini`:
/// 1. Normalizes `Sensitivity = 1.0` so CCF's `mousehook` never multiplies `CAMERA_SENS` by
///    VODKA's stick sensitivity (`0.135`, which previously made mouse look ~30x too slow).
/// 2. When `AutoPadLayout = 1` (GTA 6 default Standard pad scheme: A=Jump, LS=Sprint, X=Reload,
///    B=Crouch), applies VODKA's exact 4-button rotation `(A->LS, LS->B, B->X, X->A)` and sets
///    `SprintMode = hold` so `Shift` sprints cleanly, `Space` jumps, `R` reloads, `Ctrl` crouches,
///    and `Enter`/`Backspace` keep menu confirm/cancel intact.
pub fn prepare_ccf_runtime_bindings(root: &Path) -> Option<(PathBuf, f32)> {
    let p = bindings_path(root);
    if !p.is_file() {
        return None;
    }
    let cfg = load_bindings(root);
    let out_path = write_ccf_runtime_bindings_from(root, &cfg).ok()?;
    Some((out_path, cfg.aim_sensitivity.clamp(0.00005, 0.05)))
}

fn write_ccf_runtime_bindings_from(root: &Path, cfg: &BindingsConfig) -> Result<PathBuf, String> {
    let logs = root.join("logs");
    fs::create_dir_all(&logs).map_err(|e| format!("创建 logs 目录失败: {e}"))?;
    let dst = logs.join("ccf_bindings_runtime.ini");

    let g = |k: &str, fb: &str| -> String {
        cfg.keys
            .get(k)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(fb)
            .to_string()
    };
    let b = |v: bool| if v { "1" } else { "0" };

    let mut out = String::with_capacity(1400);
    out.push_str("# Auto-translated runtime bindings for CCF 2.0 / LARP (source: bindings.ini)\r\n");
    out.push_str("Sensitivity = 1.0\r\n");
    out.push_str(&format!("InvertY = {}\r\n", b(cfg.invert_y)));
    out.push_str(&format!("KeyboardDriving = {}\r\n", b(cfg.keyboard_driving)));
    out.push_str(&format!("VehicleAutoCenter = {}\r\n", cfg.vehicle_auto_center));
    out.push_str(&format!("Headlights = {}\r\n", g("Headlights", "H")));
    out.push_str(&format!("Horn = {}\r\n", g("Horn", "E")));
    out.push_str(&format!("Handbrake = {}\r\n", g("Handbrake", "Space")));
    out.push_str(&format!("AircraftYawLeft = {}\r\n", g("AircraftYawLeft", "Q")));
    out.push_str(&format!("AircraftYawRight = {}\r\n", g("AircraftYawRight", "E")));
    out.push_str(&format!("AircraftPitchForward = {}\r\n", g("AircraftPitchForward", "Num8")));
    out.push_str(&format!("AircraftPitchBack = {}\r\n", g("AircraftPitchBack", "Num5")));
    out.push_str(&format!("AircraftGear = {}\r\n", g("AircraftGear", "G")));
    out.push_str(&format!("Focus = {}\r\n", g("Focus", "CapsLock, Mouse4")));
    out.push_str(&format!("RightStickMouse = {}\r\n", g("RightStickMouse", "Alt")));
    out.push_str(&format!("MoveUp = {}\r\n", g("MoveUp", "W")));
    out.push_str(&format!("MoveDown = {}\r\n", g("MoveDown", "S")));
    out.push_str(&format!("MoveLeft = {}\r\n", g("MoveLeft", "A")));
    out.push_str(&format!("MoveRight = {}\r\n", g("MoveRight", "D")));
    out.push_str(&format!("RT = {}\r\n", g("RT", "Mouse1")));
    out.push_str(&format!("LT = {}\r\n", g("LT", "Mouse2")));

    if cfg.auto_pad_layout {
        // GTA 6 Default "Standard" pad scheme: LS=Sprint, A=Jump, X=Reload/Melee, B=Crouch.
        let sprint_raw = g("Sprint", "Shift");
        let sprint_key = if sprint_raw.eq_ignore_ascii_case("none") {
            let from_a = strip_key_tokens(&g("A", "Shift"), &["enter"]);
            if from_a.eq_ignore_ascii_case("none") {
                "Shift".to_string()
            } else {
                from_a
            }
        } else {
            sprint_raw
        };
        let jump_key = g("X", "Space");
        let reload_key = {
            let stripped = strip_key_tokens(&g("B", "R"), &["backspace"]);
            if stripped.eq_ignore_ascii_case("none") {
                "R".to_string()
            } else {
                stripped
            }
        };
        let crouch_key = g("LS", "Ctrl");

        // Do NOT enable 9 Hz Xbox-A tap pulse when Xbox A is Jump in Standard layout!
        out.push_str("SprintMode = hold\r\n");
        out.push_str(&format!("A = {jump_key}\r\n"));
        out.push_str("confirm = Enter\r\n");
        out.push_str(&format!("X = {reload_key}\r\n"));
        out.push_str(&format!("B = {crouch_key}\r\n"));
        out.push_str("cancel = Backspace\r\n");
        out.push_str(&format!("LS = {sprint_key}\r\n"));
    } else {
        out.push_str(&format!("SprintMode = {}\r\n", cfg.sprint_mode));
        let sprint_raw = g("Sprint", "Shift");
        let a_raw = g("A", "Shift, Enter");
        if !sprint_raw.eq_ignore_ascii_case("none") {
            out.push_str(&format!("A = {sprint_raw}\r\n"));
            out.push_str("confirm = Enter\r\n");
        } else {
            out.push_str(&format!("A = {a_raw}\r\n"));
        }
        out.push_str(&format!("B = {}\r\n", g("B", "R, Backspace")));
        out.push_str(&format!("X = {}\r\n", g("X", "Space")));
        out.push_str(&format!("LS = {}\r\n", g("LS", "Ctrl")));
    }

    out.push_str(&format!("Y = {}\r\n", g("Y", "F")));
    out.push_str(&format!("LB = {}\r\n", g("LB", "Tab")));
    out.push_str(&format!("RB = {}\r\n", g("RB", "Q, Mouse5")));
    out.push_str(&format!("RS = {}\r\n", g("RS", "C, Mouse3")));
    out.push_str(&format!("Menu = {}\r\n", g("Menu", "Esc")));
    out.push_str(&format!("View = {}\r\n", g("View", "V")));
    out.push_str(&format!("DpadUp = {}\r\n", g("DpadUp", "Up")));
    out.push_str(&format!("DpadDown = {}\r\n", g("DpadDown", "Down")));
    out.push_str(&format!("DpadLeft = {}\r\n", g("DpadLeft", "Left")));
    out.push_str(&format!("DpadRight = {}\r\n", g("DpadRight", "E, Right")));
    out.push_str(&format!("LookUp = {}\r\n", g("LookUp", "I")));
    out.push_str(&format!("LookDown = {}\r\n", g("LookDown", "K")));
    out.push_str(&format!("LookLeft = {}\r\n", g("LookLeft", "J")));
    out.push_str(&format!("LookRight = {}\r\n", g("LookRight", "L")));

    let tmp = dst.with_extension("ini.tmp");
    fs::write(&tmp, out.as_bytes()).map_err(|e| format!("写入 CCF 运行时键位文件失败: {e}"))?;
    fs::rename(&tmp, &dst).map_err(|e| format!("保存 CCF 运行时键位文件失败: {e}"))?;
    Ok(dst)
}

pub fn apply_bindings_preset(root: &Path, preset_id: &str) -> Result<BindingsConfig, String> {
    let mut cfg = load_bindings(root);
    let (keys, sprint_mode) = preset_keys(preset_id)?;
    cfg.keys = keys;
    cfg.sprint_mode = sprint_mode.to_string();
    cfg.keyboard_driving = true;
    cfg.native_actions = true;
    cfg.wheel_weapon_switch = true;
    cfg.auto_pad_layout = true;
    if preset_id == "gta5_steam" || preset_id == "gta5_compact" {
        cfg.vehicle_auto_center = "auto".into();
        cfg.prompts = "keys".into();
    }
    save_bindings(root, &cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ccf_runtime_bindings_rotates_standard_pad_layout_and_fixes_mouse_sensitivity() {
        let tmp = std::env::temp_dir().join(format!("ccf_bind_bridge_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let mut cfg = apply_bindings_preset(&tmp, "gta5_steam").unwrap();
        cfg.aim_sensitivity = 0.0060;
        cfg.stick_sensitivity = 0.135;
        cfg.auto_pad_layout = true;
        save_bindings(&tmp, &cfg).unwrap();

        let (rt_path, aim_sens) = prepare_ccf_runtime_bindings(&tmp).expect("runtime bindings");
        assert!((aim_sens - 0.0060).abs() < 1e-6);
        let text = fs::read_to_string(&rt_path).unwrap();
        assert!(text.contains("Sensitivity = 1.0"));
        assert!(text.contains("SprintMode = hold"));
        assert!(text.contains("LS = Shift"));
        assert!(text.contains("A = Space"));
        assert!(text.contains("confirm = Enter"));
        assert!(text.contains("X = R"));
        assert!(text.contains("B = Ctrl"));
        assert!(text.contains("cancel = Backspace"));
        assert!(!text.contains("\nSprint = "));

        // When AutoPadLayout = 0 (Classic pad scheme), preserve literal A/X/B/LS & tap sprint
        cfg.auto_pad_layout = false;
        save_bindings(&tmp, &cfg).unwrap();
        let (rt_path2, _) = prepare_ccf_runtime_bindings(&tmp).unwrap();
        let text2 = fs::read_to_string(&rt_path2).unwrap();
        assert!(text2.contains("Sensitivity = 1.0"));
        assert!(text2.contains("SprintMode = tap"));
        assert!(text2.contains("A = Shift"));
        assert!(text2.contains("X = Space"));
        assert!(text2.contains("LS = Ctrl"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
