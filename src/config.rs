use crate::hardware::{self, HardwareProfile};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use winreg::enums::*;
use winreg::RegKey;

pub const TURBO_ENV_KEYS: &[&str] = &[
    "LARP_RECORD_PRIORITY",
    "LARP_AMD_GLASS_PREPASS",
    "LARP_HOST_FLOAT",
    "LARP_SUN_TILE_PACK",
    "VODKA_BATCH_DETILE",
    "VODKA_SCOPED_BARRIERS",
    "LARP_TEXTURE_AT_CACHE",
    "LARP_UPLOAD_TAILS",
    "LARP_STRIPED_SWEEP",
    "LARP_SHADOW_PAD_ELIDE",
    "LARP_SHARPEN_RCAS_TILE",
    // Guarded / experimental (flagged with warnings in UI)
    "LARP_HEAP_DIRECT",
    "LARP_KEEP_GRAPHICS_PIPELINES",
    "LARP_RT_FAST_TRACE",
];

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LauncherState {
    pub root_dir: String,
    pub game_dir: String,
    pub vodka_exe: String,
    pub data_dir: String,
    pub cache_dir: String,
    pub has_vodka: bool,
    pub has_game_exe: bool,
    pub console: String,
    pub resolution: String,
    pub card_budget: u64,
    pub subrender_workers: u32,
    pub skip_intro: bool,
    pub allow_tearing: bool,
    pub vsync: bool,
    pub async_compute: bool,
    pub rt: String,
    pub perf_overlay: bool,
    #[serde(default = "default_true")]
    pub simple_overlay: bool,
    pub ds_triggers: bool,
    pub ds_haptics: bool,
    pub ds_trigger_strength: String,
    #[serde(default)]
    pub extra_game_args: String,
    pub active_preset: String,
    pub settings_ini: BTreeMap<String, String>,
    pub env_flags: BTreeMap<String, String>,
}

pub fn resolve_root_dir() -> PathBuf {
    // 1. Check next to executable
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("vodka.exe").is_file() {
                return dir.to_path_buf();
            }
            // 2. Check saved pointer beside executable
            let ptr = dir.join("vice-turbo-root.txt");
            if let Ok(raw) = fs::read_to_string(&ptr) {
                let p = PathBuf::from(raw.trim());
                if p.join("vodka.exe").is_file() {
                    return p;
                }
            }
        }
    }
    // 3. Check current working directory
    if let Ok(cwd) = std::env::current_dir() {
        if cwd.join("vodka.exe").is_file() {
            return cwd;
        }
    }
    // 4. Fallback to exe directory cleanly (first-run wizard will guide user)
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn save_root_pointer(root: &Path) {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir != root {
                let _ = fs::write(dir.join("vice-turbo-root.txt"), root.to_string_lossy().as_bytes());
            }
        }
    }
}

#[allow(dead_code)]
pub fn settings_ini_path(root: &Path) -> PathBuf {
    root.join("data").join("7952987A").join("settings.ini")
}

pub fn read_settings_ini(path: &Path) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Ok(text) = fs::read_to_string(path) else {
        return map;
    };
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') || trimmed.starts_with('[') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim().to_string();
            let val = v.trim().to_string();
            if !key.is_empty() {
                map.insert(key, val);
            }
        }
    }
    map
}

fn section_for_key(k: &str) -> &'static str {
    if matches!(k, "keep_graphics_pipelines" | "pipeline_cache_dir") {
        return "[layer]";
    }
    if matches!(
        k,
        "language"
            | "resolution"
            | "frame_rate"
            | "upscaler"
            | "upscaler_mode"
            | "upscaler_sharpening"
            | "hud_placement"
            | "hud_scale"
            | "exposure"
            | "frame_generation"
            | "frame_generator"
            | "reflex"
            | "texture_detail"
            | "cvv"
            | "first_person"
            | "first_person_fov"
            | "scaling_mode"
            | "taa"
            | "motion_blur"
            | "motion_blur_limit"
            | "motion_blur_scale"
            | "gamma"
            | "sync_interval"
            | "hdr"
            | "ray_reconstruction"
            | "vignette"
            | "aim_vignette"
            | "dark_edges"
            | "depth_of_field"
            | "heat_haze"
            | "draw_scale"
            | "crowd_density"
            | "traffic_density"
            | "frame_warp"
            | "frame_warp_reach"
            | "panel_scale"
            | "rain_fix"
    ) {
        return "[picture]";
    }
    "[untested]"
}

/// Comment-preserving settings.ini updater. Keys with value "" or "__DELETE__" are removed.
pub fn write_settings_ini_patch(path: &Path, patch: &BTreeMap<String, String>) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
    }
    let existing = fs::read_to_string(path).unwrap_or_else(|_| "[picture]\r\n\r\n[untested]\r\n\r\n[layer]\r\n".into());
    let mut remaining = patch.clone();
    let mut out_lines: Vec<String> = Vec::new();

    for line in existing.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() && !trimmed.starts_with(';') && !trimmed.starts_with('#') && !trimmed.starts_with('[') {
            if let Some((k, _)) = trimmed.split_once('=') {
                let key = k.trim();
                if let Some(new_val) = remaining.remove(key) {
                    if !new_val.is_empty() && new_val != "__DELETE__" && new_val != "default" {
                        out_lines.push(format!("{key} = {new_val}"));
                    }
                    continue;
                }
            }
        }
        out_lines.push(line.to_string());
    }

    // Group remaining keys by section
    let mut pic_add = Vec::new();
    let mut unt_add = Vec::new();
    let mut lay_add = Vec::new();
    for (k, v) in remaining {
        if v.is_empty() || v == "__DELETE__" || v == "default" {
            continue;
        }
        let entry = format!("{k} = {v}");
        match section_for_key(&k) {
            "[picture]" => pic_add.push(entry),
            "[layer]" => lay_add.push(entry),
            _ => unt_add.push(entry),
        }
    }

    if !pic_add.is_empty() || !unt_add.is_empty() || !lay_add.is_empty() {
        let mut final_lines = Vec::with_capacity(out_lines.len() + pic_add.len() + unt_add.len() + lay_add.len());
        let mut pic_done = pic_add.is_empty();
        let mut unt_done = unt_add.is_empty();
        let mut lay_done = lay_add.is_empty();
        for line in out_lines {
            let s = line.trim();
            final_lines.push(line.clone());
            if s.eq_ignore_ascii_case("[picture]") && !pic_done {
                final_lines.extend(pic_add.iter().cloned());
                pic_done = true;
            } else if s.eq_ignore_ascii_case("[untested]") && !unt_done {
                final_lines.extend(unt_add.iter().cloned());
                unt_done = true;
            } else if s.eq_ignore_ascii_case("[layer]") && !lay_done {
                final_lines.extend(lay_add.iter().cloned());
                lay_done = true;
            }
        }
        if !pic_done {
            final_lines.push("[picture]".into());
            final_lines.extend(pic_add);
        }
        if !unt_done {
            final_lines.push("[untested]".into());
            final_lines.extend(unt_add);
        }
        if !lay_done {
            final_lines.push("[layer]".into());
            final_lines.extend(lay_add);
        }
        out_lines = final_lines;
    }

    let tmp = path.with_extension("ini.tmp");
    let content = out_lines.join("\r\n") + "\r\n";
    fs::write(&tmp, content.as_bytes()).map_err(|e| format!("写入临时 settings.ini 失败: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("保存 settings.ini 失败: {e}"))?;
    Ok(())
}

pub fn read_user_env_flags() -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(env_key) = hkcu.open_subkey("Environment") {
        for &k in TURBO_ENV_KEYS {
            if let Ok(val) = env_key.get_value::<String, _>(k) {
                if !val.trim().is_empty() {
                    map.insert(k.to_string(), val.trim().to_string());
                }
            }
        }
    }
    map
}

pub fn write_user_env_flags(flags: &BTreeMap<String, String>) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (env_key, _) = hkcu
        .create_subkey("Environment")
        .map_err(|e| format!("无法打开 HKCU\\Environment: {e}"))?;
    for &k in TURBO_ENV_KEYS {
        match flags.get(k).map(|s| s.trim()) {
            Some(v) if !v.is_empty() && v != "0" && v != "off" => {
                env_key.set_value(k, &v).map_err(|e| format!("写入环境变量 {k} 失败: {e}"))?;
            }
            _ => {
                let _ = env_key.delete_value(k);
            }
        }
    }
    Ok(())
}

pub fn detect_preset(subrender: u32, async_compute: bool, rt: &str, ini: &BTreeMap<String, String>) -> String {
    let is_min_rt = ini.get("bvh_quality").map(|s| s.as_str()) == Some("low")
        && ini.get("async_compute_enabled").map(|s| s.as_str()) == Some("off");
    if !async_compute && (rt == "off" || is_min_rt) {
        return "safe_mode".into();
    }
    let mode = ini.get("upscaler_mode").map(|s| s.as_str()).unwrap_or("native");
    let fg = ini.get("frame_generation").map(|s| s.as_str()).unwrap_or("off");
    let draw = ini.get("draw_scale").map(|s| s.as_str()).unwrap_or("");
    if fg == "2x" || fg == "3x" || fg == "4x" {
        return "fg2x_highhz".into();
    }
    if mode == "native" && subrender >= 4 {
        return "native_rampage".into();
    }
    if mode == "balanced" || mode == "performance" || draw == "60%" {
        return "native_60".into();
    }
    if mode == "quality" || mode == "ultra quality" {
        return "quality_55".into();
    }
    "custom".into()
}

pub fn load_state(root: &Path, hw: &HardwareProfile) -> LauncherState {
    let cfg_path = root.join("launcher-config.json");
    let raw: Value = fs::read_to_string(&cfg_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| serde_json::json!({}));

    let paths = raw.get("paths");
    let launch = raw.get("launch");

    let game_dir = paths
        .and_then(|p| p.get("gameDir"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
        .unwrap_or_else(|| {
            if let Some(par) = root.parent() {
                if par.join("game_scarlett_master.exe").is_file() {
                    return par.to_string_lossy().to_string();
                }
            }
            if root.join("game_scarlett_master.exe").is_file() {
                return root.to_string_lossy().to_string();
            }
            String::new()
        });
    // Always bind vodka_exe / data_dir / cache_dir to the active launcher root
    // so copying/moving a folder never accidentally points to stale paths on another drive.
    let vodka_exe = root.join("vodka.exe").to_string_lossy().to_string();
    let data_dir = root.join("data").to_string_lossy().to_string();
    let cache_dir = root.join("cache").to_string_lossy().to_string();

    let has_vodka = Path::new(&vodka_exe).is_file();
    let has_game_exe = !game_dir.is_empty() && Path::new(&game_dir).join("game_scarlett_master.exe").is_file();

    let console = launch.and_then(|l| l.get("console")).and_then(|v| v.as_str()).unwrap_or("series-s").to_string();
    let resolution = launch
        .and_then(|l| l.get("resolution"))
        .and_then(|v| v.as_str())
        .unwrap_or(&hw.rec_resolution)
        .to_string();
    let card_budget = launch
        .and_then(|l| l.get("cardBudget"))
        .and_then(|v| v.as_u64())
        .unwrap_or(hw.rec_card_budget);
    let subrender_workers = launch
        .and_then(|l| l.get("subrenderWorkers"))
        .and_then(|v| v.as_u64())
        .unwrap_or(hw.rec_subrender_async as u64) as u32;
    let skip_intro = launch.and_then(|l| l.get("skipIntro")).and_then(|v| v.as_bool()).unwrap_or(true);
    let allow_tearing = launch.and_then(|l| l.get("allowTearing")).and_then(|v| v.as_bool()).unwrap_or(true);
    let vsync = launch.and_then(|l| l.get("vsync")).and_then(|v| v.as_bool()).unwrap_or(false);
    let async_compute = launch
        .and_then(|l| l.get("asyncCompute"))
        .and_then(|v| v.as_bool())
        .unwrap_or(hw.supports_hw_rt);
    let rt = launch
        .and_then(|l| l.get("rt"))
        .and_then(|v| v.as_str())
        .unwrap_or(&hw.rec_rt)
        .to_string();
    let perf_overlay = launch.and_then(|l| l.get("perfOverlay")).and_then(|v| v.as_bool()).unwrap_or(false);
    let simple_overlay = launch.and_then(|l| l.get("simpleOverlay")).and_then(|v| v.as_bool()).unwrap_or(true);
    let ds_triggers = launch.and_then(|l| l.get("dsTriggers")).and_then(|v| v.as_bool()).unwrap_or(true);
    let ds_haptics = launch.and_then(|l| l.get("dsHaptics")).and_then(|v| v.as_bool()).unwrap_or(true);
    let ds_trigger_strength = launch
        .and_then(|l| l.get("dsTriggerStrength"))
        .and_then(|v| v.as_str())
        .unwrap_or("strong")
        .to_string();
    let extra_game_args = launch
        .and_then(|l| l.get("extraGameArgs"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let ini_path = Path::new(&data_dir).join("7952987A").join("settings.ini");
    let settings_ini = read_settings_ini(&ini_path);
    let env_flags = read_user_env_flags();
    let active_preset = detect_preset(subrender_workers, async_compute, &rt, &settings_ini);

    LauncherState {
        root_dir: root.to_string_lossy().to_string(),
        game_dir,
        vodka_exe,
        data_dir,
        cache_dir,
        has_vodka,
        has_game_exe,
        console,
        resolution,
        card_budget,
        subrender_workers,
        skip_intro,
        allow_tearing,
        vsync,
        async_compute,
        rt,
        perf_overlay,
        simple_overlay,
        ds_triggers,
        ds_haptics,
        ds_trigger_strength,
        extra_game_args,
        active_preset,
        settings_ini,
        env_flags,
    }
}

pub fn save_launcher_config(root: &Path, st: &LauncherState) -> Result<(), String> {
    let cfg_path = root.join("launcher-config.json");
    let mut raw: Value = fs::read_to_string(&cfg_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| serde_json::json!({ "paths": {}, "launch": {} }));

    if !raw.get("paths").is_some_and(|v| v.is_object()) {
        raw["paths"] = serde_json::json!({});
    }
    if !raw.get("launch").is_some_and(|v| v.is_object()) {
        raw["launch"] = serde_json::json!({});
    }

    raw["paths"]["gameDir"] = Value::String(st.game_dir.clone());
    raw["paths"]["larpExe"] = Value::String(st.vodka_exe.clone());
    raw["paths"]["dataDir"] = Value::String(st.data_dir.clone());
    raw["paths"]["cacheDir"] = Value::String(st.cache_dir.clone());

    raw["launch"]["console"] = Value::String(st.console.clone());
    raw["launch"]["resolution"] = Value::String(st.resolution.clone());
    raw["launch"]["cardBudget"] = Value::Number(st.card_budget.into());
    raw["launch"]["subrenderWorkers"] = Value::Number((st.subrender_workers as u64).into());
    raw["launch"]["skipIntro"] = Value::Bool(st.skip_intro);
    raw["launch"]["allowTearing"] = Value::Bool(st.allow_tearing);
    raw["launch"]["vsync"] = Value::Bool(st.vsync);
    raw["launch"]["asyncCompute"] = Value::Bool(st.async_compute);
    raw["launch"]["rt"] = Value::String(st.rt.clone());
    raw["launch"]["perfOverlay"] = Value::Bool(st.perf_overlay);
    raw["launch"]["simpleOverlay"] = Value::Bool(st.simple_overlay);
    raw["launch"]["dsTriggers"] = Value::Bool(st.ds_triggers);
    raw["launch"]["dsHaptics"] = Value::Bool(st.ds_haptics);
    raw["launch"]["dsTriggerStrength"] = Value::String(st.ds_trigger_strength.clone());
    raw["launch"]["extraGameArgs"] = Value::String(st.extra_game_args.clone());

    let pretty = serde_json::to_string_pretty(&raw).map_err(|e| e.to_string())?;
    let tmp = cfg_path.with_extension("json.tmp");
    fs::write(&tmp, pretty.as_bytes()).map_err(|e| format!("写入 launcher-config.json 失败: {e}"))?;
    fs::rename(&tmp, &cfg_path).map_err(|e| format!("保存 launcher-config.json 失败: {e}"))?;
    Ok(())
}

/// Apply one of 4 hardware-adaptive presets (or "auto" to pick best preset for this PC).
pub fn apply_preset(root: &Path, preset_id: &str, hw: &HardwareProfile) -> Result<LauncherState, String> {
    let resolved_id = if preset_id == "auto" {
        hw.rec_preset_id.as_str()
    } else {
        preset_id
    };
    let mut st = load_state(root, hw);
    let mut ini_patch: BTreeMap<String, String> = BTreeMap::new();
    let enable_rcas = matches!(resolved_id, "quality_55" | "fg2x_highhz");
    let env_flags = if resolved_id == "safe_mode" {
        BTreeMap::new()
    } else {
        hardware::recommended_env_flags(hw, enable_rcas)
    };

    // Hardware-adaptive baseline: safe VRAM budget, monitor-matched resolution, vendor-matched upscaler
    st.resolution = hw.rec_resolution.clone();
    st.card_budget = hw.rec_card_budget;
    st.rt = hw.rec_rt.clone();
    let upscaler = hw.rec_upscaler.clone();
    let fg_vendor = hw.rec_frame_generator.clone();
    let is_low_vram = hw.vram_gb <= 8;

    let secondary_keys = [
        "draw_scale",
        "crowd_density",
        "traffic_density",
        "small_cull_threshold",
        "lod_scale",
        "volumetrics_quality",
        "volumetrics_lighting_quality",
        "ssro_sample_count",
        "shadow_long_shadows",
        "shadow_particle_shadows",
        "directional_shadow_quality",
        "local_shadow_quality",
        "directional_screen_space_shadow_quality",
        "world_height_shadow_quality",
        "water_reflection_res_x",
        "water_reflection_res_y",
        "water_lighting_quality",
        "water_simulation_quality",
        "water_tessellation_quality",
        "water_reflection_ssr",
        "subsurface_scatter_quality",
        "decal_quality",
        "global_illumination_quality",
        "reflection_quality",
        "bvh_quality",
        "lighting_quality",
        "particle_quality",
        "alpha_transmission",
        "tessellation",
        "pom_quality",
        "fur_display_quality",
        "hair_simulation_quality",
        "lens_flares_screen_res_div_exponent",
        "map_msaa",
        "sync_interval",
        "async_compute_enabled",
    ];

    match resolved_id {
        "safe_mode" => {
            st.console = "series-s".into();
            st.resolution = "1920x1080".into();
            st.card_budget = hw.rec_safe_budget;
            st.subrender_workers = 4;
            st.allow_tearing = false;
            st.vsync = false;
            st.async_compute = false;
            // Keep LARP_RT=hardware on RT-capable GPUs with minimum RT settings to avoid
            // full shader recompile TDR and empty-TLAS 0x887A0006 GPU hangs; only use "off" on non-RT cards.
            st.rt = hw.rec_rt.clone();
            for k in secondary_keys {
                ini_patch.insert(k.into(), "__DELETE__".into());
            }
            ini_patch.insert("async_compute_enabled".into(), "off".into());
            ini_patch.insert("bvh_quality".into(), "low".into());
            ini_patch.insert("global_illumination_quality".into(), "low".into());
            ini_patch.insert("reflection_quality".into(), "low".into());
            ini_patch.insert("rt_directional_shadows".into(), "low".into());
            ini_patch.insert("rt_local_shadows".into(), "low".into());
            ini_patch.insert("rt_lod_light_shadows".into(), "off".into());
            ini_patch.insert("rt_dynamic_shadows".into(), "off".into());
            ini_patch.insert("upscaler".into(), upscaler);
            ini_patch.insert("upscaler_mode".into(), "balanced".into());
            ini_patch.insert("upscaler_sharpening".into(), "off".into());
            ini_patch.insert("ray_reconstruction".into(), "off".into());
            ini_patch.insert("frame_generation".into(), "__DELETE__".into());
            ini_patch.insert("frame_generator".into(), fg_vendor);
            ini_patch.insert("reflex".into(), "off".into());
            ini_patch.insert("hdr".into(), "off".into());
            ini_patch.insert("frame_rate".into(), "60".into());
            ini_patch.insert("desired_fps".into(), "60".into());
            ini_patch.insert("motion_blur".into(), "off".into());
            ini_patch.insert("vignette".into(), "off".into());
            ini_patch.insert("draw_scale".into(), "70%".into());
            ini_patch.insert("crowd_density".into(), "65%".into());
            ini_patch.insert("traffic_density".into(), "65%".into());
            ini_patch.insert("small_cull_threshold".into(), "3".into());
            ini_patch.insert("lod_scale".into(), "0.75".into());
            ini_patch.insert("grass_lod".into(), "0.5".into());
            ini_patch.insert("hair_gpu_memory_budget".into(), "low".into());
            ini_patch.insert("texture_streaming_quality".into(), "low".into());
            ini_patch.insert("tree_tessellation_enabled".into(), "off".into());
            ini_patch.insert("tree_quality".into(), "medium".into());
            ini_patch.insert("volumetrics_quality".into(), "low".into());
            ini_patch.insert("volumetrics_lighting_quality".into(), "low".into());
            ini_patch.insert("ssro_sample_count".into(), "1".into());
            ini_patch.insert("shadow_long_shadows".into(), "off".into());
            ini_patch.insert("shadow_particle_shadows".into(), "off".into());
            ini_patch.insert("directional_shadow_quality".into(), "low".into());
            ini_patch.insert("local_shadow_quality".into(), "low".into());
            ini_patch.insert("map_msaa".into(), "off".into());
        }
        "native_rampage" => {
            st.subrender_workers = hw.rec_subrender_heavy;
            st.allow_tearing = true;
            st.async_compute = hw.supports_hw_rt;
            for k in secondary_keys {
                ini_patch.insert(k.into(), "__DELETE__".into());
            }
            ini_patch.insert("upscaler".into(), upscaler);
            ini_patch.insert("upscaler_mode".into(), "native".into());
            ini_patch.insert("upscaler_sharpening".into(), "0.5".into());
            ini_patch.insert("ray_reconstruction".into(), "off".into());
            ini_patch.insert("frame_generation".into(), "__DELETE__".into());
            ini_patch.insert("frame_generator".into(), fg_vendor);
            ini_patch.insert("reflex".into(), if hw.supports_reflex { "boost" } else { "off" }.into());
            ini_patch.insert("hdr".into(), "off".into());
            ini_patch.insert("frame_rate".into(), "60".into());
            ini_patch.insert("desired_fps".into(), "60".into());
            ini_patch.insert("motion_blur".into(), "off".into());
            ini_patch.insert("vignette".into(), "off".into());
            ini_patch.insert("grass_lod".into(), if is_low_vram { "0.5" } else { "0.75" }.into());
            ini_patch.insert("hair_gpu_memory_budget".into(), if is_low_vram { "low" } else { "medium" }.into());
            ini_patch.insert("texture_streaming_quality".into(), if is_low_vram { "low" } else { "medium" }.into());
            ini_patch.insert("tree_quality".into(), if is_low_vram { "medium" } else { "high" }.into());
            ini_patch.insert("tree_tessellation_enabled".into(), if is_low_vram { "off" } else { "on" }.into());
            if is_low_vram {
                ini_patch.insert("draw_scale".into(), "80%".into());
            }
            ini_patch.insert("rt_directional_shadows".into(), "low".into());
            ini_patch.insert("rt_local_shadows".into(), "low".into());
            ini_patch.insert("rt_lod_light_shadows".into(), "off".into());
            ini_patch.insert("rt_dynamic_shadows".into(), "off".into());
            ini_patch.insert("shadow_grass_shadows".into(), "low".into());
            ini_patch.insert("shadow_soft_shadows".into(), "low".into());
        }
        "quality_55" => {
            st.subrender_workers = hw.rec_subrender_async;
            st.allow_tearing = true;
            st.async_compute = hw.supports_hw_rt;
            for k in secondary_keys {
                ini_patch.insert(k.into(), "__DELETE__".into());
            }
            ini_patch.insert("upscaler".into(), upscaler);
            ini_patch.insert("upscaler_mode".into(), "quality".into());
            ini_patch.insert("upscaler_sharpening".into(), "0.2".into());
            ini_patch.insert("ray_reconstruction".into(), "off".into());
            ini_patch.insert("frame_generation".into(), "__DELETE__".into());
            ini_patch.insert("frame_generator".into(), fg_vendor);
            ini_patch.insert("reflex".into(), "off".into());
            ini_patch.insert("sync_interval".into(), "1".into());
            ini_patch.insert("hdr".into(), "off".into());
            ini_patch.insert("frame_rate".into(), "60".into());
            ini_patch.insert("desired_fps".into(), "60".into());
            ini_patch.insert("motion_blur".into(), "off".into());
            ini_patch.insert("vignette".into(), "off".into());
            ini_patch.insert("draw_scale".into(), if is_low_vram { "70%" } else { "80%" }.into());
            ini_patch.insert("crowd_density".into(), "75%".into());
            ini_patch.insert("traffic_density".into(), "75%".into());
            ini_patch.insert("small_cull_threshold".into(), "2".into());
            ini_patch.insert("lod_scale".into(), "0.75".into());
            ini_patch.insert("grass_lod".into(), "0.5".into());
            ini_patch.insert("hair_gpu_memory_budget".into(), if is_low_vram { "low" } else { "medium" }.into());
            ini_patch.insert("texture_streaming_quality".into(), if is_low_vram { "low" } else { "medium" }.into());
            ini_patch.insert("tree_tessellation_enabled".into(), "off".into());
            ini_patch.insert("tree_quality".into(), "medium".into());
            ini_patch.insert("volumetrics_quality".into(), "low".into());
            ini_patch.insert("volumetrics_lighting_quality".into(), "low".into());
            ini_patch.insert("ssro_sample_count".into(), "1".into());
            ini_patch.insert("shadow_long_shadows".into(), "off".into());
            ini_patch.insert("shadow_particle_shadows".into(), "off".into());
            ini_patch.insert("directional_shadow_quality".into(), "low".into());
            ini_patch.insert("local_shadow_quality".into(), "low".into());
            ini_patch.insert("subsurface_scatter_quality".into(), "low".into());
            ini_patch.insert("decal_quality".into(), "low".into());
            ini_patch.insert("map_msaa".into(), "off".into());
        }
        "native_60" => {
            st.subrender_workers = hw.rec_subrender_async;
            st.allow_tearing = true;
            st.async_compute = hw.supports_hw_rt;
            ini_patch.insert("upscaler".into(), upscaler);
            ini_patch.insert("upscaler_mode".into(), "balanced".into());
            ini_patch.insert("upscaler_sharpening".into(), "off".into());
            ini_patch.insert("ray_reconstruction".into(), "off".into());
            ini_patch.insert("frame_generation".into(), "__DELETE__".into());
            ini_patch.insert("frame_generator".into(), fg_vendor);
            ini_patch.insert("reflex".into(), "off".into());
            ini_patch.insert("sync_interval".into(), "1".into());
            ini_patch.insert("hdr".into(), "off".into());
            ini_patch.insert("frame_rate".into(), "60".into());
            ini_patch.insert("desired_fps".into(), "60".into());
            ini_patch.insert("motion_blur".into(), "off".into());
            ini_patch.insert("vignette".into(), "off".into());
            ini_patch.insert("draw_scale".into(), "60%".into());
            ini_patch.insert("crowd_density".into(), "65%".into());
            ini_patch.insert("traffic_density".into(), "65%".into());
            ini_patch.insert("small_cull_threshold".into(), "4".into());
            ini_patch.insert("lod_scale".into(), "0.5".into());
            ini_patch.insert("grass_lod".into(), "0.5".into());
            ini_patch.insert("hair_gpu_memory_budget".into(), "low".into());
            ini_patch.insert("texture_streaming_quality".into(), if is_low_vram { "low" } else { "medium" }.into());
            ini_patch.insert("tree_tessellation_enabled".into(), "off".into());
            ini_patch.insert("tree_quality".into(), "medium".into());
            ini_patch.insert("volumetrics_quality".into(), "low".into());
            ini_patch.insert("volumetrics_lighting_quality".into(), "low".into());
            ini_patch.insert("ssro_sample_count".into(), "1".into());
            ini_patch.insert("shadow_long_shadows".into(), "off".into());
            ini_patch.insert("shadow_particle_shadows".into(), "off".into());
            ini_patch.insert("directional_shadow_quality".into(), "low".into());
            ini_patch.insert("local_shadow_quality".into(), "low".into());
            ini_patch.insert("directional_screen_space_shadow_quality".into(), "0".into());
            ini_patch.insert("world_height_shadow_quality".into(), "0".into());
            ini_patch.insert("water_reflection_res_x".into(), "512".into());
            ini_patch.insert("water_reflection_res_y".into(), "256".into());
            ini_patch.insert("water_lighting_quality".into(), "low".into());
            ini_patch.insert("water_simulation_quality".into(), "low".into());
            ini_patch.insert("water_tessellation_quality".into(), "low".into());
            ini_patch.insert("water_reflection_ssr".into(), "off".into());
            ini_patch.insert("subsurface_scatter_quality".into(), "low".into());
            ini_patch.insert("decal_quality".into(), "low".into());
            ini_patch.insert("global_illumination_quality".into(), "low".into());
            ini_patch.insert("reflection_quality".into(), "low".into());
            ini_patch.insert("bvh_quality".into(), "low".into());
            ini_patch.insert("lighting_quality".into(), "low".into());
            ini_patch.insert("particle_quality".into(), "low".into());
            ini_patch.insert("alpha_transmission".into(), "low".into());
            ini_patch.insert("tessellation".into(), "low".into());
            ini_patch.insert("pom_quality".into(), "low".into());
            ini_patch.insert("fur_display_quality".into(), "low".into());
            ini_patch.insert("hair_simulation_quality".into(), "low".into());
            ini_patch.insert("lens_flares_screen_res_div_exponent".into(), "2".into());
            ini_patch.insert("map_msaa".into(), "off".into());
        }
        "fg2x_highhz" => {
            st.subrender_workers = hw.rec_subrender_async;
            st.allow_tearing = true;
            st.async_compute = hw.supports_hw_rt;
            for k in secondary_keys {
                ini_patch.insert(k.into(), "__DELETE__".into());
            }
            ini_patch.insert("upscaler".into(), upscaler);
            ini_patch.insert("upscaler_mode".into(), if is_low_vram { "balanced" } else { "quality" }.into());
            ini_patch.insert("upscaler_sharpening".into(), "0.2".into());
            ini_patch.insert("ray_reconstruction".into(), "off".into());
            ini_patch.insert("frame_generator".into(), fg_vendor);
            ini_patch.insert("frame_generation".into(), "2x".into());
            ini_patch.insert("reflex".into(), if hw.supports_reflex { "on" } else { "off" }.into());
            ini_patch.insert("sync_interval".into(), "1".into());
            ini_patch.insert("hdr".into(), "off".into());
            ini_patch.insert("frame_rate".into(), "60".into());
            ini_patch.insert("desired_fps".into(), "60".into());
            ini_patch.insert("motion_blur".into(), "off".into());
            ini_patch.insert("vignette".into(), "off".into());
            ini_patch.insert("draw_scale".into(), if is_low_vram { "70%" } else { "80%" }.into());
            ini_patch.insert("crowd_density".into(), "75%".into());
            ini_patch.insert("traffic_density".into(), "75%".into());
            ini_patch.insert("small_cull_threshold".into(), "2".into());
            ini_patch.insert("lod_scale".into(), "0.75".into());
            ini_patch.insert("grass_lod".into(), "0.5".into());
            ini_patch.insert("hair_gpu_memory_budget".into(), if is_low_vram { "low" } else { "medium" }.into());
            ini_patch.insert("texture_streaming_quality".into(), if is_low_vram { "low" } else { "medium" }.into());
            ini_patch.insert("tree_tessellation_enabled".into(), "off".into());
            ini_patch.insert("tree_quality".into(), "medium".into());
            ini_patch.insert("volumetrics_quality".into(), "low".into());
            ini_patch.insert("volumetrics_lighting_quality".into(), "low".into());
            ini_patch.insert("ssro_sample_count".into(), "1".into());
            ini_patch.insert("shadow_long_shadows".into(), "off".into());
            ini_patch.insert("shadow_particle_shadows".into(), "off".into());
            ini_patch.insert("directional_shadow_quality".into(), "low".into());
            ini_patch.insert("local_shadow_quality".into(), "low".into());
            ini_patch.insert("subsurface_scatter_quality".into(), "low".into());
            ini_patch.insert("decal_quality".into(), "low".into());
            ini_patch.insert("map_msaa".into(), "off".into());
        }
        _ => return Err(format!("未知预设: {preset_id}")),
    }

    save_launcher_config(root, &st)?;
    let ini_path = Path::new(&st.data_dir).join("7952987A").join("settings.ini");
    write_settings_ini_patch(&ini_path, &ini_patch)?;
    write_user_env_flags(&env_flags)?;
    Ok(load_state(root, hw))
}

pub fn set_env_profile(root: &Path, profile: &str, hw: &HardwareProfile) -> Result<LauncherState, String> {
    let flags = match profile {
        "turbo" => hardware::turbo_env_flags(hw, false),
        _ => BTreeMap::new(),
    };
    write_user_env_flags(&flags)?;
    Ok(load_state(root, hw))
}

/// Safely clear ONLY the active launcher's `cache` folder without ever touching `data` saves.
pub fn clear_shader_cache(root: &Path) -> Result<String, String> {
    let cache_dir = root.join("cache");
    if !cache_dir.is_dir() {
        return Ok("当前着色器缓存目录已为空，无需清理（存档未动）".into());
    }
    let mut removed = 0usize;
    let entries = fs::read_dir(&cache_dir).map_err(|e| format!("读取缓存目录失败: {e}"))?;
    for entry in entries.flatten() {
        let p = entry.path();
        let res = if p.is_dir() {
            fs::remove_dir_all(&p)
        } else {
            fs::remove_file(&p)
        };
        if res.is_ok() {
            removed += 1;
        }
    }
    Ok(format!("已清空着色器缓存（移除 {removed} 项，data 存档完整保留），建议随后运行着色器预热"))
}
