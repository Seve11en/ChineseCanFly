use crate::engines::{self, ENGINE_CCF_ZEN, ENGINE_VODKA};
use crate::hardware::HardwareProfile;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Legacy experimental/turbo keys scrubbed before every launch so no stale env ever bleeds across engines.
pub const LEGACY_SCRUB_ENV_KEYS: &[&str] = &[
    "LARP_RECORD_PRIORITY",
    "LARP_ASYNC_CLOSE",
    "LARP_CBV_SCRATCH_REUSE",
    "LARP_ALIAS_SHARE",
    "LARP_AMD_GLASS_PREPASS",
    "LARP_GUARD_MESH_INDIRECT",
    "LARP_HOST_FLOAT",
    "LARP_SUN_TILE_PACK",
    "VODKA_BATCH_DETILE",
    "VODKA_SCOPED_BARRIERS",
    "LARP_TEXTURE_AT_CACHE",
    "LARP_UPLOAD_TAILS",
    "LARP_STRIPED_SWEEP",
    "LARP_SHADOW_PAD_ELIDE",
    "LARP_SHARPEN_RCAS_TILE",
    "LARP_HEAP_DIRECT",
    "LARP_KEEP_GRAPHICS_PIPELINES",
    "LARP_RT_FAST_TRACE",
    // Stage 2-4 experimental / telemetry switches (GPT Stage 5 P0-1 hygiene)
    "LARP_DEEP_BARRIERS",
    "LARP_COPY_BATCH_BARRIERS",
    "LARP_HEAP_PASS_CLAIM",
    "LARP_SHADER_TUNE_JSON",
    "LARP_CCF_VRS_MODE",
    "LARP_CCF_RT_FAST_SHADOWS",
    "LARP_COALESCE_INLINE_PIECES",
    "LARP_COALESCE_GLOBAL_BARRIERS",
    "LARP_TRIM_SINGLE_QUEUE_SYNC",
    "LARP_CARD_TIMES",
    "LARP_SUBMIT_COUNTERS",
    "LARP_CAPTURE_FULLRES",
    "LARP_PIECES_TRACE",
    "LARP_W32_CBV_REMAT",
    "LARP_F16_SSA",
    "LARP_TLAS_OPT",
    "LARP_INLINE_GFX_PIECES",
    "LARP_LATE_MOST",
    "LARP_PRECISE_COPY_WAIT",
    "LARP_CCF_AA_POLICY",
    "LARP_DLSS_PRESET",
    "LARP_DLSS_REACTIVE",
];

fn default_true() -> bool {
    true
}

fn default_ds_speaker_gain_db() -> i32 {
    6
}

fn default_display_mode() -> String {
    "borderless".to_string()
}

fn default_overlay_theme() -> String {
    "cyber".to_string()
}

fn default_active_engine() -> String {
    ENGINE_CCF_ZEN.to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LauncherState {
    pub root_dir: String,
    pub game_dir: String,
    pub vodka_exe: String,
    pub data_dir: String,
    #[serde(default)]
    pub mods_dir: String,
    pub cache_dir: String,
    #[serde(default = "default_active_engine")]
    pub active_engine: String,
    #[serde(default)]
    pub engine_versions: BTreeMap<String, String>,
    pub has_vodka: bool,
    pub has_game_exe: bool,
    pub console: String,
    pub resolution: String,
    #[serde(default = "default_display_mode")]
    pub display_mode: String,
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
    #[serde(default = "default_true")]
    pub ds_speaker: bool,
    #[serde(default = "default_true")]
    pub ds_police_radio: bool,
    #[serde(default = "default_ds_speaker_gain_db")]
    pub ds_speaker_gain_db: i32,
    #[serde(default)]
    pub extra_game_args: String,
    #[serde(default)]
    pub mfg_unlocker: bool,
    #[serde(default)]
    pub has_mfg_unlocker_dll: bool,
    #[serde(default = "default_overlay_theme")]
    pub overlay_theme: String,
    #[serde(default)]
    pub hdr_max_nits: u32,
    #[serde(default)]
    pub has_dlss5_nr_dll: bool,
    pub active_preset: String,
    pub settings_ini: BTreeMap<String, String>,
    #[serde(default)]
    pub env_flags: BTreeMap<String, String>,
}

fn looks_like_launcher_root(dir: &Path) -> bool {
    dir.join("launcher-config.json").is_file()
        || dir.join("engines").is_dir()
        || dir.join("vodka.exe").is_file()
        || dir.join("larp.exe").is_file()
}

pub fn resolve_root_dir() -> PathBuf {
    // 1. Check next to executable
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if looks_like_launcher_root(dir) {
                return dir.to_path_buf();
            }
            // 2. Check saved pointer beside executable
            let ptr = dir.join("vice-turbo-root.txt");
            if let Ok(raw) = fs::read_to_string(&ptr) {
                let p = PathBuf::from(raw.trim());
                if p.is_dir() && looks_like_launcher_root(&p) {
                    return p;
                }
            }
        }
    }
    // 3. Check current working directory
    if let Ok(cwd) = std::env::current_dir() {
        if looks_like_launcher_root(&cwd) {
            return cwd;
        }
    }
    // 4. Fallback to exe directory cleanly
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
    if matches!(k, "keep_graphics_pipelines" | "pipeline_cache_dir" | "display_mode") {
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
            | "hdr_peak_brightness"
            | "hdr_black_level"
            | "hdr_brightness"
            | "hdr_paper_white"
            | "ray_reconstruction"
            | "neural_rendering"
            | "neural_rendering_scale"
            | "neural_rendering_preset"
            | "neural_rendering_style"
            | "neural_rendering_intensity"
            | "neural_rendering_local_tone"
            | "neural_rendering_local_structure"
            | "neural_rendering_skin_structure"
            | "neural_rendering_auto_mask"
            | "neural_rendering_ui_correction"
            | "neural_rendering_color"
            | "neural_rendering_contrast"
            | "neural_rendering_exposure"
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

/// Durable file write with flush + sync_all + Windows read-only/AV-lock safe replacement.
fn durable_write_file(path: &Path, bytes: &[u8], label: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建 {label} 目录失败: {e}"))?;
    }
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            perms.set_readonly(false);
            let _ = fs::set_permissions(path, perms);
        }
    }
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension().and_then(|s| s.to_str()).unwrap_or("cfg")
    ));
    {
        let mut f = File::create(&tmp).map_err(|e| format!("创建临时 {label} 失败: {e}"))?;
        f.write_all(bytes).map_err(|e| format!("写入临时 {label} 失败: {e}"))?;
        f.sync_all().map_err(|e| format!("刷新磁盘 {label} 失败: {e}"))?;
    }
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
        let mut f = File::create(path).map_err(|e| format!("保存 {label} 失败: {e}"))?;
        f.write_all(bytes).map_err(|e| format!("写入 {label} 失败: {e}"))?;
        f.sync_all().map_err(|e| format!("同步 {label} 到磁盘失败: {e}"))?;
    }
    Ok(())
}

/// Comment-preserving settings.ini updater. Keys with value "" or "__DELETE__" are removed.
/// Deduplicates any stale repeated keys so later lines can NEVER override newly saved settings.
pub fn write_settings_ini_patch(path: &Path, patch: &BTreeMap<String, String>) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
    }
    let existing = fs::read_to_string(path).unwrap_or_else(|_| "[picture]\r\n\r\n[untested]\r\n\r\n[layer]\r\n".into());
    let mut remaining = patch.clone();
    let mut handled_keys: HashSet<String> = HashSet::new();
    let mut out_lines: Vec<String> = Vec::new();

    for line in existing.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() && !trimmed.starts_with(';') && !trimmed.starts_with('#') && !trimmed.starts_with('[') {
            if let Some((k, _)) = trimmed.split_once('=') {
                let key = k.trim();
                let key_low = key.to_ascii_lowercase();
                if handled_keys.contains(&key_low) {
                    continue;
                }
                if let Some(new_val) = remaining.remove(key) {
                    handled_keys.insert(key_low);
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

    let content = out_lines.join("\r\n") + "\r\n";
    durable_write_file(path, content.as_bytes(), "settings.ini")?;
    Ok(())
}

/// 2.0 launcher manages all kernel environment variables per-process at launch time and never pollutes HKCU\Environment.
pub fn read_user_env_flags() -> BTreeMap<String, String> {
    BTreeMap::new()
}

#[allow(dead_code)]
pub fn write_user_env_flags(_flags: &BTreeMap<String, String>) -> Result<(), String> {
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
    // Shared paths across all 3 engines (MODs, Saves/Data, Slotted Shader Cache Root)
    let default_data = root.join("data").to_string_lossy().to_string();
    let data_dir = paths
        .and_then(|p| p.get("dataDir"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or(default_data);

    let default_mods = root.join("mods").to_string_lossy().to_string();
    let mods_dir = paths
        .and_then(|p| p.get("modsDir"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or(default_mods);

    let default_cache = root.join("cache").to_string_lossy().to_string();
    let cache_dir = paths
        .and_then(|p| p.get("cacheDir"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or(default_cache);

    let mut engine_versions: BTreeMap<String, String> = raw
        .get("engines")
        .and_then(|e| e.get("versions"))
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    engines::auto_seed_local_ccf_binaries(root);
    let saved_active = raw
        .get("engines")
        .and_then(|e| e.get("active"))
        .and_then(|v| v.as_str())
        .map(engines::normalize_engine_id)
        .filter(|eid| engines::is_engine_supported_on_host(eid));
    let active_engine = match saved_active {
        Some(eid) => eid.to_string(),
        None => {
            let (rec_eid, _) = engines::recommend_engine_for_hardware(hw);
            if engines::is_engine_supported_on_host(rec_eid)
                && !engines::list_installed_versions(root, rec_eid, "").is_empty()
            {
                rec_eid.to_string()
            } else if !engines::list_installed_versions(root, ENGINE_CCF_ZEN, "").is_empty() {
                ENGINE_CCF_ZEN.to_string()
            } else {
                ENGINE_VODKA.to_string()
            }
        }
    };

    // Ensure selected version defaults cleanly to first installed version for each engine
    for eid in [
        ENGINE_CCF_ZEN,
        ENGINE_VODKA,
        engines::ENGINE_LARP,
        engines::ENGINE_PENGVIN,
    ] {
        if !engines::is_engine_supported_on_host(eid) {
            continue;
        }
        let cur = engine_versions.get(eid).cloned().unwrap_or_default();
        let inst = engines::list_installed_versions(root, eid, &cur);
        let ccf_incompatible = eid == ENGINE_CCF_ZEN
            && !cur.is_empty()
            && !engines::is_ccf_tag_compatible_with_hw(&cur, hw);
        if cur.is_empty() || !inst.iter().any(|x| x.tag == cur) || ccf_incompatible {
            let preferred = if eid == ENGINE_CCF_ZEN {
                let want = engines::preferred_ccf_tag_for_hw(hw);
                inst.iter()
                    .find(|x| x.tag == want)
                    .or_else(|| inst.iter().find(|x| engines::is_ccf_tag_compatible_with_hw(&x.tag, hw)))
                    .or_else(|| inst.first())
            } else {
                inst.first()
            };
            if let Some(first) = preferred {
                engine_versions.insert(eid.to_string(), first.tag.clone());
            }
        }
    }

    let active_inst = engines::list_installed_versions(
        root,
        &active_engine,
        engine_versions.get(&active_engine).map(String::as_str).unwrap_or(""),
    );
    let vodka_exe = active_inst
        .iter()
        .find(|x| x.is_active)
        .or_else(|| active_inst.first())
        .map(|x| x.exe_path.clone())
        .unwrap_or_else(|| root.join("vodka.exe").to_string_lossy().to_string());

    let has_vodka = Path::new(&vodka_exe).is_file();
    let has_game_exe = !game_dir.is_empty() && Path::new(&game_dir).join("game_scarlett_master.exe").is_file();

    let console = launch.and_then(|l| l.get("console")).and_then(|v| v.as_str()).unwrap_or("series-s").to_string();
    let resolution = launch
        .and_then(|l| l.get("resolution"))
        .and_then(|v| v.as_str())
        .unwrap_or(&hw.rec_resolution)
        .to_string();
    let display_mode = launch
        .and_then(|l| l.get("displayMode"))
        .and_then(|v| v.as_str())
        .map(|s| match s.trim().to_ascii_lowercase().as_str() {
            "windowed" => "windowed".to_string(),
            _ => "borderless".to_string(),
        })
        .unwrap_or_else(default_display_mode);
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
    let ds_speaker = launch.and_then(|l| l.get("dsSpeaker")).and_then(|v| v.as_bool()).unwrap_or(true);
    let ds_police_radio = launch.and_then(|l| l.get("dsPoliceRadio")).and_then(|v| v.as_bool()).unwrap_or(true);
    let ds_speaker_gain_db = launch
        .and_then(|l| l.get("dsSpeakerGainDb"))
        .and_then(|v| v.as_i64())
        .map(|v| (v as i32).clamp(-12, 15))
        .unwrap_or(6);
    let extra_game_args = launch
        .and_then(|l| l.get("extraGameArgs"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let mfg_unlocker = launch
        .and_then(|l| l.get("mfgUnlocker"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let has_mfg_unlocker_dll = root.join("mfg").join("MFGUnlocker.dll").is_file()
        || Path::new(&game_dir).join("bin").join("mfg").join("MFGUnlocker.dll").is_file();
    let overlay_theme = launch
        .and_then(|l| l.get("overlayTheme"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("cyber")
        .to_string();
    let hdr_max_nits = launch
        .and_then(|l| l.get("hdrMaxNits"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;
    let has_dlss5_nr_dll = root.join("dlss-nr-compat").join("nvngx_dlssnr.dll").is_file()
        || root.join("nvngx_dlssnr.dll").is_file();

    let ini_path = Path::new(&data_dir).join("7952987A").join("settings.ini");
    let settings_ini = read_settings_ini(&ini_path);
    let env_flags = read_user_env_flags();
    let active_preset = detect_preset(subrender_workers, async_compute, &rt, &settings_ini);

    LauncherState {
        root_dir: root.to_string_lossy().to_string(),
        game_dir,
        vodka_exe,
        data_dir,
        mods_dir,
        cache_dir,
        active_engine,
        engine_versions,
        has_vodka,
        has_game_exe,
        console,
        resolution,
        display_mode,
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
        ds_speaker,
        ds_police_radio,
        ds_speaker_gain_db,
        extra_game_args,
        mfg_unlocker,
        has_mfg_unlocker_dll,
        overlay_theme,
        hdr_max_nits,
        has_dlss5_nr_dll,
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
    raw["paths"]["modsDir"] = Value::String(st.mods_dir.clone());
    raw["paths"]["cacheDir"] = Value::String(st.cache_dir.clone());

    if !raw.get("engines").is_some_and(|v| v.is_object()) {
        raw["engines"] = serde_json::json!({});
    }
    let safe_active = {
        let norm = engines::normalize_engine_id(&st.active_engine);
        if engines::is_engine_supported_on_host(norm) {
            norm
        } else {
            ENGINE_CCF_ZEN
        }
    };
    raw["engines"]["active"] = Value::String(safe_active.into());
    raw["engines"]["versions"] = serde_json::to_value(&st.engine_versions).unwrap_or_else(|_| serde_json::json!({}));

    raw["launch"]["console"] = Value::String(st.console.clone());
    raw["launch"]["resolution"] = Value::String(st.resolution.clone());
    raw["launch"]["displayMode"] = Value::String(
        if st.display_mode.eq_ignore_ascii_case("windowed") {
            "windowed".to_string()
        } else {
            "borderless".to_string()
        },
    );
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
    raw["launch"]["dsSpeaker"] = Value::Bool(st.ds_speaker);
    raw["launch"]["dsPoliceRadio"] = Value::Bool(st.ds_police_radio);
    raw["launch"]["dsSpeakerGainDb"] = Value::Number((st.ds_speaker_gain_db.clamp(-12, 15) as i64).into());
    raw["launch"]["extraGameArgs"] = Value::String(st.extra_game_args.clone());
    raw["launch"]["mfgUnlocker"] = Value::Bool(st.mfg_unlocker);
    raw["launch"]["overlayTheme"] = Value::String(st.overlay_theme.clone());
    raw["launch"]["hdrMaxNits"] = Value::Number((st.hdr_max_nits as u64).into());

    let pretty = serde_json::to_string_pretty(&raw).map_err(|e| e.to_string())?;
    durable_write_file(&cfg_path, pretty.as_bytes(), "launcher-config.json")?;
    Ok(())
}

/// Apply one of 4 presets (or "auto") using 3D adaptation: (Hardware × Active Engine × Active Version).
pub fn apply_preset(root: &Path, preset_id: &str, hw: &HardwareProfile) -> Result<LauncherState, String> {
    let mut st = load_state(root, hw);
    let active_ver = st
        .engine_versions
        .get(&st.active_engine)
        .map(String::as_str)
        .unwrap_or("");
    let exe_opt = if st.vodka_exe.is_empty() {
        None
    } else {
        Some(Path::new(&st.vodka_exe))
    };
    let adaptive = engines::build_adaptive_engine_profile(hw, &st.active_engine, active_ver, exe_opt);
    let resolved_id = if preset_id == "auto" {
        adaptive.recommended_preset_id.as_str()
    } else {
        preset_id
    };
    let mut ini_patch: BTreeMap<String, String> = BTreeMap::new();
    // Only write DLSS 5 neural_rendering key on engines/versions that support it; strip it on CCF / LARP
    if adaptive.supports_dlss5 {
        ini_patch.insert("neural_rendering".into(), "off".into());
    } else {
        ini_patch.insert("neural_rendering".into(), "__DELETE__".into());
    }
    ini_patch.insert("frame_rate".into(), "60".into());
    ini_patch.insert("desired_fps".into(), "60".into());
    // Hardware-adaptive baseline: safe VRAM budget, monitor-matched resolution, vendor-matched upscaler
    st.resolution = hw.rec_resolution.clone();
    st.card_budget = hw.rec_card_budget;
    st.rt = hw.rec_rt.clone();
    let upscaler = hw.rec_upscaler.clone();
    let fg_vendor = hw.rec_frame_generator.clone();
    let is_low_vram = hw.vram_gb <= 8;
    if resolved_id == "safe_mode" || !hw.supports_mfg_unlocker {
        st.mfg_unlocker = false;
    }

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
            st.subrender_workers = hw.rec_subrender_async;
            st.allow_tearing = true;
            st.async_compute = hw
                .option_rules
                .get("async_compute:on")
                .is_none_or(|r| r.status != "block");
            for k in secondary_keys {
                ini_patch.insert(k.into(), "__DELETE__".into());
            }
            ini_patch.insert("upscaler".into(), upscaler);
            ini_patch.insert("upscaler_mode".into(), "native".into());
            ini_patch.insert("upscaler_sharpening".into(), "0.0".into());
            ini_patch.insert("ray_reconstruction".into(), "off".into());
            ini_patch.insert("frame_generation".into(), "__DELETE__".into());
            ini_patch.insert("frame_generator".into(), fg_vendor);
            ini_patch.insert("reflex".into(), "off".into());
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
            st.async_compute = hw
                .option_rules
                .get("async_compute:on")
                .is_none_or(|r| r.status != "block");
            for k in secondary_keys {
                ini_patch.insert(k.into(), "__DELETE__".into());
            }
            ini_patch.insert("upscaler".into(), upscaler);
            ini_patch.insert("upscaler_mode".into(), "quality".into());
            ini_patch.insert("upscaler_sharpening".into(), "0.0".into());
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
            ini_patch.insert("draw_scale".into(), hw.rec_draw_scale.clone());
            ini_patch.insert("crowd_density".into(), hw.rec_density.clone());
            ini_patch.insert("traffic_density".into(), hw.rec_density.clone());
            ini_patch.insert("small_cull_threshold".into(), "2".into());
            ini_patch.insert("lod_scale".into(), "0.75".into());
            ini_patch.insert("grass_lod".into(), "0.5".into());
            ini_patch.insert("hair_gpu_memory_budget".into(), if is_low_vram || hw.rec_tex_stream == "low" { "low" } else { "medium" }.into());
            ini_patch.insert("texture_streaming_quality".into(), hw.rec_tex_stream.clone());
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
            st.async_compute = hw
                .option_rules
                .get("async_compute:on")
                .is_none_or(|r| r.status != "block");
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
            ini_patch.insert("crowd_density".into(), if hw.rec_density == "60%" { "55%" } else { "65%" }.into());
            ini_patch.insert("traffic_density".into(), if hw.rec_density == "60%" { "55%" } else { "65%" }.into());
            ini_patch.insert("small_cull_threshold".into(), "4".into());
            ini_patch.insert("lod_scale".into(), "0.5".into());
            ini_patch.insert("grass_lod".into(), "0.5".into());
            ini_patch.insert("hair_gpu_memory_budget".into(), "low".into());
            ini_patch.insert("texture_streaming_quality".into(), hw.rec_tex_stream.clone());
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
            // Keep Series S profile + async_compute=off on RTX 40/50 to prevent
            // street RT TDR (51 pending submissions / 1.8s hang on RTX 5080) and
            // unlock 8-thread lighting/phase-11 split on 16T+ X3D CPUs.
            st.console = "series-s".into();
            st.subrender_workers = if hw.cpu_threads >= 16 { 8 } else { hw.rec_subrender_async };
            st.allow_tearing = true;
            st.async_compute = false;
            for k in secondary_keys {
                ini_patch.insert(k.into(), "__DELETE__".into());
            }
            ini_patch.insert("async_compute_enabled".into(), "off".into());
            ini_patch.insert("upscaler".into(), upscaler);
            ini_patch.insert("upscaler_mode".into(), if is_low_vram { "balanced" } else { "quality" }.into());
            ini_patch.insert("upscaler_sharpening".into(), "0.0".into());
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
            ini_patch.insert("draw_scale".into(), hw.rec_draw_scale.clone());
            ini_patch.insert("crowd_density".into(), hw.rec_density.clone());
            ini_patch.insert("traffic_density".into(), hw.rec_density.clone());
            ini_patch.insert("small_cull_threshold".into(), "2".into());
            ini_patch.insert("lod_scale".into(), "0.75".into());
            ini_patch.insert("grass_lod".into(), "0.5".into());
            ini_patch.insert("hair_gpu_memory_budget".into(), if is_low_vram || hw.rec_tex_stream == "low" { "low" } else { "medium" }.into());
            ini_patch.insert("texture_streaming_quality".into(), hw.rec_tex_stream.clone());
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

    // Engine × Version specific post-preset refinements:
    match adaptive.version_family.as_str() {
        "larp-06+" | "larp-05" => {
            // larp-more-better v0.6.x explicitly recommends tree_tessellation_enabled=off and has no DLSS 5
            ini_patch.insert("tree_tessellation_enabled".into(), "off".into());
            ini_patch.insert("neural_rendering".into(), "__DELETE__".into());
        }
        "ccf-s5-plana" | "ccf-p0-stable" | "ccf-s1-fallback" => {
            // CCF 2.0 Zen4/5 native baseline: strip unsupported VODKA DLSS 5 key; keep clean native sharpness
            ini_patch.insert("neural_rendering".into(), "__DELETE__".into());
            if resolved_id == "native_rampage" && hw.vram_gb >= 12 {
                ini_patch.insert("upscaler_mode".into(), "native".into());
                ini_patch.insert("frame_generation".into(), "__DELETE__".into());
                st.rt = hw.rec_rt.clone();
            }
        }
        "vodka-legacy" | "pengvin-vk" => {
            ini_patch.insert("neural_rendering".into(), "__DELETE__".into());
        }
        _ => {}
    }

    save_launcher_config(root, &st)?;
    let ini_path = Path::new(&st.data_dir).join("7952987A").join("settings.ini");
    write_settings_ini_patch(&ini_path, &ini_patch)?;
    Ok(load_state(root, hw))
}

/// Safely clear shader cache slot(s) under the shared shader root without ever touching `data` saves or `mods`.
pub fn clear_shader_cache(shader_root: &Path, engine_id: Option<&str>) -> Result<String, String> {
    let targets: Vec<(String, PathBuf)> = match engine_id {
        Some(eid) => {
            let norm = engines::normalize_engine_id(eid);
            let mut list = vec![(
                engines::engine_display_title(norm).into(),
                engines::engine_cache_slot(shader_root, norm),
            )];
            if norm == engines::ENGINE_LARP {
                list.push(("LARP v0.5 槽".into(), shader_root.join("larp-v05")));
            }
            list
        }
        None => vec![
            ("自研 Zen 4/5".into(), engines::engine_cache_slot(shader_root, ENGINE_CCF_ZEN)),
            ("VODKA".into(), engines::engine_cache_slot(shader_root, ENGINE_VODKA)),
            ("LARP v0.6+".into(), engines::engine_cache_slot(shader_root, engines::ENGINE_LARP)),
            ("LARP v0.5".into(), shader_root.join("larp-v05")),
            ("PengVIn Linux".into(), engines::engine_cache_slot(shader_root, engines::ENGINE_PENGVIN)),
        ],
    };

    let mut total_removed = 0usize;
    let mut cleared_names = Vec::new();
    for (label, dir) in targets {
        if !dir.is_dir() {
            continue;
        }
        let mut removed = 0usize;
        if let Ok(entries) = fs::read_dir(&dir) {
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
        }
        if removed > 0 {
            total_removed += removed;
            cleared_names.push(label);
        }
    }

    if total_removed == 0 {
        return Ok("目标着色器缓存槽已为空，无需清理（共享存档与 MOD 完整保留）".into());
    }
    Ok(format!(
        "已清空【{}】着色器缓存（移除 {total_removed} 项，共享存档与 MOD 完整保留）",
        cleared_names.join(" / ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_all_settings_persists_to_disk_and_eliminates_duplicate_ini_keys() {
        let tmp = std::env::temp_dir().join(format!("ccf_save_persist_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let ini_path = tmp.join("data").join("7952987A").join("settings.ini");
        fs::create_dir_all(ini_path.parent().unwrap()).unwrap();
        fs::write(
            &ini_path,
            "[picture]\r\nframe_rate = 30\r\nneural_rendering = on\r\n[untested]\r\nframe_rate = 30\r\nneural_rendering = on\r\n",
        )
        .unwrap();

        let mut patch = BTreeMap::new();
        patch.insert("frame_rate".into(), "90".into());
        patch.insert("neural_rendering".into(), "off".into());
        patch.insert("upscaler_mode".into(), "quality".into());
        write_settings_ini_patch(&ini_path, &patch).unwrap();

        let reread = read_settings_ini(&ini_path);
        assert_eq!(reread.get("frame_rate").map(String::as_str), Some("90"));
        assert_eq!(reread.get("neural_rendering").map(String::as_str), Some("off"));
        assert_eq!(reread.get("upscaler_mode").map(String::as_str), Some("quality"));

        let raw = fs::read_to_string(&ini_path).unwrap();
        assert_eq!(raw.matches("frame_rate =").count(), 1);
        assert_eq!(raw.matches("neural_rendering =").count(), 1);

        let hw = crate::hardware::detect_hardware();
        let mut st = load_state(&tmp, &hw);
        st.resolution = "3840x2160".into();
        st.display_mode = "windowed".into();
        st.rt = "off".into();
        st.skip_intro = false;
        st.ds_speaker = true;
        st.ds_police_radio = false;
        st.ds_speaker_gain_db = 9;
        save_launcher_config(&tmp, &st).unwrap();

        let reloaded = load_state(&tmp, &hw);
        assert_eq!(reloaded.resolution, "3840x2160");
        assert_eq!(reloaded.display_mode, "windowed");
        assert_eq!(reloaded.rt, "off");
        assert!(!reloaded.skip_intro);
        assert!(reloaded.ds_speaker);
        assert!(!reloaded.ds_police_radio);
        assert_eq!(reloaded.ds_speaker_gain_db, 9);
        assert_eq!(reloaded.settings_ini.get("frame_rate").map(String::as_str), Some("90"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
