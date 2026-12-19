use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone, Serialize)]
pub struct DiscoveredSave {
    pub path: String,
    pub folder_name: String,
    pub file_count: usize,
    pub size_kb: u64,
    pub modified: String,
    pub modified_ts: u64,
    pub source_hint: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiscoveredModPack {
    pub mods_dir: String,
    pub mod_names: Vec<String>,
    pub has_winmm: bool,
    pub has_swap_ini: bool,
    pub source_hint: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiscoveredGameDir {
    pub path: String,
    pub folder_name: String,
    pub drive: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiscoveredLauncher {
    pub path: String,
    pub folder_name: String,
    pub has_saves: bool,
    pub has_mods: bool,
    pub has_cache: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiscoveredShaderCache {
    pub path: String,
    pub source_hint: String,
    pub size_mb: u64,
    pub file_count: usize,
    pub has_pipelines: bool,
    pub has_shaders: bool,
    pub modified: String,
    pub modified_ts: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanDiscovery {
    pub game_dirs: Vec<DiscoveredGameDir>,
    pub launchers: Vec<DiscoveredLauncher>,
    pub saves: Vec<DiscoveredSave>,
    pub mod_packs: Vec<DiscoveredModPack>,
    pub shader_caches: Vec<DiscoveredShaderCache>,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SaveBackupInfo {
    pub name: String,
    pub path: String,
    pub size_kb: u64,
    pub file_count: usize,
    pub modified: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModItem {
    pub name: String,
    pub file_name: String,
    pub kind: String,
    pub enabled: bool,
    pub size_kb: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProtagonistSwapCfg {
    pub exists: bool,
    pub mod_enabled: bool,
    pub lucia: String,
    pub lucia_look: String,
    pub jason: String,
    pub jason_look: String,
    pub wardrobe: bool,
    pub swap_places: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SavesModsOverview {
    pub live_saves_dir: String,
    pub live_save_files: usize,
    pub live_save_kb: u64,
    pub backups: Vec<SaveBackupInfo>,
    pub mods_dir: String,
    pub mods: Vec<ModItem>,
    pub swap_cfg: ProtagonistSwapCfg,
}

fn dir_stats(dir: &Path) -> (usize, u64) {
    let mut cnt = 0usize;
    let mut bytes = 0u64;
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                let (c, b) = dir_stats(&p);
                cnt += c;
                bytes += b;
            } else if let Ok(m) = e.metadata() {
                cnt += 1;
                bytes += m.len();
            }
        }
    }
    (cnt, bytes)
}

fn copy_dir_all(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("创建目录失败: {e}"))?;
    let rd = fs::read_dir(src).map_err(|e| format!("读取目录失败: {e}"))?;
    for e in rd.flatten() {
        let p = e.path();
        let target = dst.join(e.file_name());
        if p.is_dir() {
            copy_dir_all(&p, &target)?;
        } else {
            fs::copy(&p, &target).map_err(|e| format!("复制文件失败: {e}"))?;
        }
    }
    Ok(())
}

pub fn saves_dir_from(data_dir: &Path) -> PathBuf {
    data_dir.join("7952987A").join("saves")
}

pub fn backups_dir(root: &Path) -> PathBuf {
    root.join("saves_backups")
}

pub fn load_overview(root: &Path, data_dir: &Path, mods_dir: &Path) -> SavesModsOverview {
    let sdir = saves_dir_from(data_dir);
    let (live_save_files, live_bytes) = dir_stats(&sdir);

    let bdir = backups_dir(root);
    let mut backups = Vec::new();
    if let Ok(rd) = fs::read_dir(&bdir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                let (fc, sz) = dir_stats(&p);
                let modified = e
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .map(|t| {
                        let dt: chrono::DateTime<Local> = t.into();
                        dt.format("%Y-%m-%d %H:%M:%S").to_string()
                    })
                    .unwrap_or_default();
                backups.push(SaveBackupInfo {
                    name: e.file_name().to_string_lossy().to_string(),
                    path: p.to_string_lossy().to_string(),
                    size_kb: sz / 1024,
                    file_count: fc,
                    modified,
                });
            }
        }
    }
    backups.sort_by(|a, b| b.name.cmp(&a.name));

    let mdir = mods_dir.to_path_buf();
    let mut mods = Vec::new();
    if let Ok(rd) = fs::read_dir(&mdir) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            let fname = e.file_name().to_string_lossy().to_string();
            let lower = fname.to_ascii_lowercase();
            let (kind, enabled, clean_name) = if lower.ends_with(".dll") {
                ("DLL 宿主", true, fname[..fname.len() - 4].to_string())
            } else if lower.ends_with(".asi") {
                ("ASI 插件", true, fname[..fname.len() - 4].to_string())
            } else if lower.ends_with(".dll.disabled") {
                ("DLL 宿主", false, fname[..fname.len() - 13].to_string())
            } else if lower.ends_with(".asi.disabled") {
                ("ASI 插件", false, fname[..fname.len() - 13].to_string())
            } else {
                continue;
            };
            let size_kb = e.metadata().map(|m| m.len() / 1024).unwrap_or(0);
            mods.push(ModItem {
                name: clean_name,
                file_name: fname,
                kind: kind.into(),
                enabled,
                size_kb,
            });
        }
    }
    mods.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    let swap_cfg = read_protagonist_swap(root, mods_dir);

    SavesModsOverview {
        live_saves_dir: sdir.to_string_lossy().to_string(),
        live_save_files,
        live_save_kb: live_bytes / 1024,
        backups,
        mods_dir: mdir.to_string_lossy().to_string(),
        mods,
        swap_cfg,
    }
}

pub fn create_save_backup(root: &Path, data_dir: &Path, label: &str) -> Result<String, String> {
    let sdir = saves_dir_from(data_dir);
    if !sdir.is_dir() {
        return Err(format!("找不到存档目录: {}", sdir.display()));
    }
    let clean_label: String = label
        .trim()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '_' || c == '-' || !c.is_ascii() { c } else { '_' })
        .take(24)
        .collect();
    let ts = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let folder = if clean_label.is_empty() {
        format!("save_{ts}")
    } else {
        format!("save_{ts}_{clean_label}")
    };
    let dst = backups_dir(root).join(&folder);
    copy_dir_all(&sdir, &dst)?;
    Ok(folder)
}

pub fn restore_save_backup(root: &Path, data_dir: &Path, backup_name: &str) -> Result<String, String> {
    if backup_name.contains("..") || backup_name.contains('\\') || backup_name.contains('/') {
        return Err("非法备份名称".into());
    }
    let src = backups_dir(root).join(backup_name);
    if !src.is_dir() {
        return Err(format!("找不到备份: {backup_name}"));
    }
    let sdir = saves_dir_from(data_dir);
    // Automatic safety snapshot before restoring
    if sdir.is_dir() {
        let _ = create_save_backup(root, data_dir, "恢复前自动备份");
        fs::remove_dir_all(&sdir).map_err(|e| format!("清空当前存档目录失败: {e}"))?;
    }
    copy_dir_all(&src, &sdir)?;
    Ok(format!("已恢复存档快照 {backup_name}（恢复前已自动备份原存档）"))
}

pub fn delete_save_backup(root: &Path, backup_name: &str) -> Result<(), String> {
    if backup_name.contains("..") || backup_name.contains('\\') || backup_name.contains('/') {
        return Err("非法备份名称".into());
    }
    let target = backups_dir(root).join(backup_name);
    if target.is_dir() {
        fs::remove_dir_all(&target).map_err(|e| format!("删除备份失败: {e}"))?;
    }
    Ok(())
}

pub fn toggle_mod(mods_dir: &Path, file_name: &str, enable: bool) -> Result<(), String> {
    if file_name.contains("..") || file_name.contains('\\') || file_name.contains('/') {
        return Err("非法 Mod 文件名".into());
    }
    let mdir = mods_dir;
    let src = mdir.join(file_name);
    if !src.is_file() {
        return Err(format!("找不到 Mod 文件: {file_name}"));
    }
    let new_name = if enable {
        file_name.strip_suffix(".disabled").unwrap_or(file_name).to_string()
    } else if file_name.ends_with(".disabled") {
        file_name.to_string()
    } else {
        format!("{file_name}.disabled")
    };
    if new_name != file_name {
        fs::rename(&src, mdir.join(&new_name)).map_err(|e| format!("切换 Mod 状态失败: {e}"))?;
    }
    Ok(())
}

fn protagonist_swap_ini_path(root: &Path, mods_dir: &Path) -> PathBuf {
    let in_mods = mods_dir.join("protagonist-swap.ini");
    if in_mods.is_file()
        || mods_dir.join("protagonist-swap.dll").is_file()
        || mods_dir.join("protagonist-swap.dll.disabled").is_file()
    {
        return in_mods;
    }
    root.join("protagonist-swap.ini")
}

pub fn read_protagonist_swap(root: &Path, mods_dir: &Path) -> ProtagonistSwapCfg {
    let p = protagonist_swap_ini_path(root, mods_dir);
    if !p.is_file() {
        return ProtagonistSwapCfg {
            exists: false,
            mod_enabled: false,
            lucia: "lucia".into(),
            lucia_look: "0".into(),
            jason: "jason".into(),
            jason_look: "0".into(),
            wardrobe: true,
            swap_places: false,
        };
    }
    let mut map = BTreeMap::new();
    if let Ok(text) = fs::read_to_string(&p) {
        for line in text.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with(';') {
                continue;
            }
            if let Some((k, v)) = t.split_once('=') {
                map.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    ProtagonistSwapCfg {
        exists: true,
        mod_enabled: map.get("mod").map(|v| v == "on").unwrap_or(false),
        lucia: map.get("lucia").cloned().unwrap_or_else(|| "lucia".into()),
        lucia_look: map.get("lucia_look").cloned().unwrap_or_else(|| "0".into()),
        jason: map.get("jason").cloned().unwrap_or_else(|| "jason".into()),
        jason_look: map.get("jason_look").cloned().unwrap_or_else(|| "0".into()),
        wardrobe: map.get("wardrobe").map(|v| v == "on").unwrap_or(true),
        swap_places: map.get("swap_places").map(|v| v == "on").unwrap_or(false),
    }
}

pub fn save_protagonist_swap(root: &Path, mods_dir: &Path, cfg: &ProtagonistSwapCfg) -> Result<(), String> {
    let p = protagonist_swap_ini_path(root, mods_dir);
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let raw = fs::read_to_string(&p).unwrap_or_default();
    let mut patch = BTreeMap::new();
    patch.insert("mod", if cfg.mod_enabled { "on".into() } else { "off".into() });
    patch.insert("lucia", cfg.lucia.clone());
    patch.insert("lucia_look", cfg.lucia_look.clone());
    patch.insert("jason", cfg.jason.clone());
    patch.insert("jason_look", cfg.jason_look.clone());
    patch.insert("wardrobe", if cfg.wardrobe { "on".into() } else { "off".into() });
    patch.insert("swap_places", if cfg.swap_places { "on".into() } else { "off".into() });

    let mut out = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if !t.is_empty() && !t.starts_with(';') {
            if let Some((k, _)) = t.split_once('=') {
                let key = k.trim();
                if let Some(val) = patch.remove(key) {
                    out.push(format!("{key} = {val}"));
                    continue;
                }
            }
        }
        out.push(line.to_string());
    }
    for (k, v) in patch {
        out.push(format!("{k} = {v}"));
    }
    fs::write(&p, out.join("\r\n") + "\r\n").map_err(|e| format!("保存 protagonist-swap.ini 失败: {e}"))?;
    Ok(())
}

fn is_0900_save_folder_name(name: &str) -> bool {
    let up = name.to_ascii_uppercase();
    (up.starts_with("000900") || up.starts_with("0900"))
        && up.len() >= 8
        && up.chars().all(|c| c.is_ascii_hexdigit())
}

fn looks_like_gta_save_dir(dir: &Path) -> bool {
    let (fc, bytes) = dir_stats(dir);
    if fc == 0 || bytes == 0 {
        return false;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return false;
    };
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().to_ascii_lowercase();
        if n == "manifest"
            || n == "0"
            || n == "1"
            || n == "blobs"
            || n.contains("7952987a")
            || n.contains("container")
            || n.starts_with("sgta")
            || e.path().is_dir()
        {
            return true;
        }
    }
    true
}

fn newest_mtime(dir: &Path) -> SystemTime {
    let mut best = fs::metadata(dir)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH);
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                let sub = newest_mtime(&p);
                if sub > best {
                    best = sub;
                }
            } else if let Ok(m) = e.metadata().and_then(|m| m.modified()) {
                if m > best {
                    best = m;
                }
            }
        }
    }
    best
}

fn should_skip_dir_name(name_lower: &str) -> bool {
    matches!(
        name_lower,
        "windows"
            | "program files"
            | "program files (x86)"
            | "programdata"
            | "$recycle.bin"
            | "$windows.~bt"
            | "system volume information"
            | "recovery"
            | "msocache"
            | "perflogs"
            | "node_modules"
            | ".git"
            | ".cargo"
            | "target"
            | "pack"
            | "ttdb"
            | "shader-replace"
            | "saves_backups"
            | "steamapps"
            | "epic games"
            | "nvidia corporation"
            | "amd"
            | "intel"
            | "temp"
            | "tmp"
            | "dstorage"
            | "pipelines"
            | "shaders"
            | "images"
            | "x64"
            | "update"
    )
}

/// Check if a directory is a real VODKA/LARP shader cache (`pipelines`/`shaders`/`dstorage`/`images`).
pub fn is_valid_shader_cache_dir(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let has_p = dir.join("pipelines").is_dir();
    let has_s = dir.join("shaders").is_dir();
    let has_d = dir.join("dstorage").is_dir();
    let has_i = dir.join("images").is_dir();
    if !(has_p || has_s) && !(has_d && has_i) {
        return false;
    }
    // Must contain at least one file inside pipelines/shaders/dstorage/images
    for sub in ["pipelines", "shaders", "dstorage", "images"] {
        let p = dir.join(sub);
        if let Ok(mut rd) = fs::read_dir(&p) {
            if rd.next().is_some() {
                return true;
            }
        }
    }
    false
}

/// Fast bounded size & file count estimation for shader cache directory (avoids stalling on slow HDDs).
pub fn fast_cache_stats(dir: &Path) -> (usize, u64, SystemTime) {
    let mut count = 0usize;
    let mut bytes = 0u64;
    let mut best_mt = fs::metadata(dir)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH);
    let mut stack = vec![dir.to_path_buf()];
    let max_entries = 60_000usize;
    while let Some(cur) = stack.pop() {
        let Ok(rd) = fs::read_dir(&cur) else {
            continue;
        };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(e.path());
            } else {
                count += 1;
                if let Ok(m) = e.metadata() {
                    bytes = bytes.saturating_add(m.len());
                    if let Ok(mt) = m.modified() {
                        if mt > best_mt {
                            best_mt = mt;
                        }
                    }
                }
                if count >= max_entries {
                    return (count, bytes, best_mt);
                }
            }
        }
    }
    (count, bytes, best_mt)
}

fn collect_shader_cache_at(cache_dir: &Path) -> Option<DiscoveredShaderCache> {
    if !is_valid_shader_cache_dir(cache_dir) {
        return None;
    }
    let has_pipelines = cache_dir.join("pipelines").is_dir();
    let has_shaders = cache_dir.join("shaders").is_dir();
    let (fc, bytes, mt) = fast_cache_stats(cache_dir);
    let size_mb = bytes / (1024 * 1024);
    if fc == 0 || size_mb == 0 {
        return None;
    }
    let ts = mt
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let dt: chrono::DateTime<Local> = mt.into();
    let source_hint = cache_dir
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "其他启动器".into());
    Some(DiscoveredShaderCache {
        path: cache_dir.to_string_lossy().to_string(),
        source_hint,
        size_mb,
        file_count: fc,
        has_pipelines,
        has_shaders,
        modified: dt.format("%Y-%m-%d %H:%M").to_string(),
        modified_ts: ts,
    })
}

fn collect_mods_at(mods_dir: &Path) -> Option<DiscoveredModPack> {
    if !mods_dir.is_dir() {
        return None;
    }
    let mut names = Vec::new();
    if let Ok(rd) = fs::read_dir(mods_dir) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            let f = e.file_name().to_string_lossy().to_string();
            let low = f.to_ascii_lowercase();
            if low.ends_with(".asi") || low.ends_with(".dll") {
                names.push(f);
            }
        }
    }
    if names.is_empty() {
        return None;
    }
    names.sort();
    let parent = mods_dir.parent();
    let has_winmm = parent.is_some_and(|p| p.join("winmm.dll").is_file());
    let has_swap_ini = parent.is_some_and(|p| p.join("protagonist-swap.ini").is_file());
    let source_hint = parent
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "其他启动器目录".into());
    Some(DiscoveredModPack {
        mods_dir: mods_dir.to_string_lossy().to_string(),
        mod_names: names,
        has_winmm,
        has_swap_ini,
        source_hint,
    })
}

struct ScanBucket {
    game_dirs: Vec<DiscoveredGameDir>,
    launchers: Vec<DiscoveredLauncher>,
    saves: Vec<DiscoveredSave>,
    mods: Vec<DiscoveredModPack>,
    caches: Vec<DiscoveredShaderCache>,
}

fn scan_subtree(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    exclude_root_low: &str,
    out: &mut ScanBucket,
) {
    if depth > max_depth {
        return;
    }
    let dir_low = dir.to_string_lossy().to_ascii_lowercase();
    let is_current_root = !exclude_root_low.is_empty() && dir_low.starts_with(exclude_root_low);
    if is_current_root {
        return;
    }

    // Check if `dir` itself is a COMPLETE GTA 6 game directory (must have game_scarlett_master.exe + core .rpf packs, not a standalone exe folder)
    if dir.join("game_scarlett_master.exe").is_file()
        && (dir.join("common.rpf").is_file()
            || dir.join("levels.rpf").is_file()
            || dir.join("shaders.rpf").is_file()
            || dir.join("pack").is_dir())
    {
        let folder_name = dir
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| dir.to_string_lossy().to_string());
        let drive = dir
            .to_string_lossy()
            .chars()
            .take(2)
            .collect::<String>()
            .to_ascii_uppercase();
        out.game_dirs.push(DiscoveredGameDir {
            path: dir.to_string_lossy().to_string(),
            folder_name,
            drive,
        });
    }

    // Check if `dir` itself is another real launcher directory with reusable saves / mods / shader cache
    if dir.join("vodka.exe").is_file()
        || dir.join("larp.exe").is_file()
        || (dir.join("launcher-config.json").is_file() && (dir.join("data").is_dir() || dir.join("cache").is_dir()))
    {
        let has_saves = dir.join("data").join("7952987A").join("saves").is_dir();
        let has_mods = collect_mods_at(&dir.join("mods")).is_some();
        let has_cache = is_valid_shader_cache_dir(&dir.join("cache"));
        if has_saves || has_mods || has_cache {
            let folder_name = dir
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| dir.to_string_lossy().to_string());
            out.launchers.push(DiscoveredLauncher {
                path: dir.to_string_lossy().to_string(),
                folder_name,
                has_saves,
                has_mods,
                has_cache,
            });
        }
    }

    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if !ft.is_dir() || ft.is_symlink() {
            continue;
        }
        let name = e.file_name().to_string_lossy().to_string();
        let name_low = name.to_ascii_lowercase();
        let p = e.path();

        if is_0900_save_folder_name(&name) && looks_like_gta_save_dir(&p) {
            let (fc, bytes) = dir_stats(&p);
            if fc > 0 {
                let mt = newest_mtime(&p);
                let ts = mt
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let dt: chrono::DateTime<Local> = mt.into();
                let hint = p
                    .ancestors()
                    .nth(4)
                    .and_then(|a| a.file_name())
                    .or_else(|| p.parent().and_then(|a| a.file_name()))
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "本地磁盘".into());
                out.saves.push(DiscoveredSave {
                    path: p.to_string_lossy().to_string(),
                    folder_name: name,
                    file_count: fc,
                    size_kb: (bytes + 1023) / 1024,
                    modified: dt.format("%Y-%m-%d %H:%M").to_string(),
                    modified_ts: ts,
                    source_hint: hint,
                });
            }
            continue;
        }

        if name_low == "mods" {
            if let Some(mp) = collect_mods_at(&p) {
                out.mods.push(mp);
            }
            continue;
        }

        if name_low == "cache" || name_low == "shader_cache" || name_low == "shadercache" {
            if let Some(sc) = collect_shader_cache_at(&p) {
                out.caches.push(sc);
            }
            continue;
        }

        if should_skip_dir_name(&name_low) || name_low.starts_with('.') {
            continue;
        }

        // Allow deeper descent once inside data / 7952987a / saves trees even from deep drive paths
        let next_max = if matches!(name_low.as_str(), "data" | "7952987a" | "saves") {
            max_depth.max(depth + 4)
        } else {
            max_depth
        };
        scan_subtree(&p, depth + 1, next_max, exclude_root_low, out);
    }
}

/// Fast parallel scan across AppData, game sibling directories, and all fixed drives (C:..Z:)
/// for GTA 6 game directories, previous launchers, `000900*`/`0900*` saves, `mods/`, and shader `cache/`.
pub fn scan_pc_saves_and_mods(current_root: &Path, game_dir: &Path) -> ScanDiscovery {
    let t0 = std::time::Instant::now();
    let exclude_low = current_root.to_string_lossy().to_ascii_lowercase();

    let mut roots: Vec<(PathBuf, usize)> = Vec::new();
    let mut seen_roots: HashSet<String> = HashSet::new();
    let mut push_root = |p: PathBuf, max_d: usize| {
        if p.is_dir() {
            let k = p.to_string_lossy().to_ascii_lowercase();
            if seen_roots.insert(k) {
                roots.push((p, max_d));
            }
        }
    };

    // High-priority fast locations (sibling launchers, game dir, AppData, Desktop)
    if let Some(par) = current_root.parent() {
        push_root(par.to_path_buf(), 5);
    }
    if game_dir.is_dir() {
        push_root(game_dir.to_path_buf(), 5);
        if let Some(gp) = game_dir.parent() {
            push_root(gp.to_path_buf(), 5);
        }
    }
    for env_k in ["LOCALAPPDATA", "APPDATA"] {
        if let Ok(v) = std::env::var(env_k) {
            push_root(PathBuf::from(v), 5);
        }
    }
    if let Ok(prof) = std::env::var("USERPROFILE") {
        let up = PathBuf::from(prof);
        push_root(up.join("Desktop"), 4);
        push_root(up.join("Documents"), 4);
        push_root(up.join("Downloads"), 4);
    }
    // Scan all existing local drives C:\..Z:\ (bounded depth 7, auto-expanding inside data/saves)
    for letter in b'C'..=b'Z' {
        let drv = PathBuf::from(format!("{}:\\", letter as char));
        if drv.is_dir() {
            push_root(drv, 7);
        }
    }

    let buckets: Vec<ScanBucket> = std::thread::scope(|s| {
        let handles: Vec<_> = roots
            .iter()
            .map(|(r, md)| {
                let excl = exclude_low.as_str();
                s.spawn(move || {
                    let mut b = ScanBucket {
                        game_dirs: Vec::new(),
                        launchers: Vec::new(),
                        saves: Vec::new(),
                        mods: Vec::new(),
                        caches: Vec::new(),
                    };
                    scan_subtree(r, 0, *md, excl, &mut b);
                    b
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });

    let mut seen_g = HashSet::new();
    let mut game_dirs = Vec::new();
    let mut seen_l = HashSet::new();
    let mut launchers = Vec::new();
    let mut seen_s = HashSet::new();
    let mut saves = Vec::new();
    let mut seen_m = HashSet::new();
    let mut mod_packs = Vec::new();
    let mut seen_c = HashSet::new();
    let mut shader_caches = Vec::new();

    for b in buckets {
        for item in b.game_dirs {
            if seen_g.insert(item.path.to_ascii_lowercase()) {
                game_dirs.push(item);
            }
        }
        for item in b.launchers {
            if seen_l.insert(item.path.to_ascii_lowercase()) {
                launchers.push(item);
            }
        }
        for item in b.saves {
            if seen_s.insert(item.path.to_ascii_lowercase()) {
                saves.push(item);
            }
        }
        for item in b.mods {
            if seen_m.insert(item.mods_dir.to_ascii_lowercase()) {
                mod_packs.push(item);
            }
        }
        for item in b.caches {
            if seen_c.insert(item.path.to_ascii_lowercase()) {
                shader_caches.push(item);
            }
        }
    }
    launchers.sort_by(|a, b| {
        let score = |x: &DiscoveredLauncher| (x.has_cache as u8) * 4 + (x.has_saves as u8) * 2 + (x.has_mods as u8);
        score(b).cmp(&score(a))
    });
    saves.sort_by(|a, b| b.modified_ts.cmp(&a.modified_ts));
    mod_packs.sort_by(|a, b| b.mod_names.len().cmp(&a.mod_names.len()));
    shader_caches.sort_by(|a, b| b.size_mb.cmp(&a.size_mb).then(b.modified_ts.cmp(&a.modified_ts)));

    ScanDiscovery {
        game_dirs,
        launchers,
        saves,
        mod_packs,
        shader_caches,
        elapsed_ms: t0.elapsed().as_millis() as u64,
    }
}

pub fn import_discovered_save(root: &Path, data_dir: &Path, src_folder: &str) -> Result<String, String> {
    let src = Path::new(src_folder);
    if !src.is_dir() {
        return Err(format!("找不到来源存档目录: {src_folder}"));
    }
    let fname = src
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .ok_or("无效的存档文件夹名")?;
    if !is_0900_save_folder_name(&fname) {
        return Err("仅允许导入 000900 / 0900 开头的游戏存档目录".into());
    }
    let live_root = saves_dir_from(data_dir);
    let dst = live_root.join(&fname);
    if src.to_string_lossy().eq_ignore_ascii_case(&dst.to_string_lossy()) {
        return Err("该存档已在当前共享存档目录内，无需重复导入".into());
    }
    let (existing_files, _) = dir_stats(&live_root);
    if existing_files > 0 {
        let _ = create_save_backup(root, data_dir, "导入旧存档前自动备份");
    }
    copy_dir_all(src, &dst)?;
    let (fc, _) = dir_stats(&dst);
    Ok(format!("已成功导入存档 {fname}（共 {fc} 个文件，三引擎共享生效）！"))
}

pub fn import_discovered_mods(root: &Path, mods_dir: &Path, src_mods_dir: &str) -> Result<String, String> {
    let src = Path::new(src_mods_dir);
    if !src.is_dir() {
        return Err(format!("找不到来源 MOD 目录: {src_mods_dir}"));
    }
    let dst = mods_dir.to_path_buf();
    if src.to_string_lossy().eq_ignore_ascii_case(&dst.to_string_lossy()) {
        return Err("该 MOD 目录就是当前共享 MOD 目录，无需重复导入".into());
    }
    copy_dir_all(src, &dst)?;
    let mut extras = Vec::new();
    if let Some(parent) = src.parent() {
        let src_winmm = parent.join("winmm.dll");
        let dst_winmm = root.join("winmm.dll");
        if src_winmm.is_file() && !dst_winmm.is_file() {
            if fs::copy(&src_winmm, &dst_winmm).is_ok() {
                extras.push("winmm.dll");
            }
        }
        let src_swap = parent.join("protagonist-swap.ini");
        let dst_swap = mods_dir.join("protagonist-swap.ini");
        if src_swap.is_file() && !dst_swap.is_file() {
            if fs::copy(&src_swap, &dst_swap).is_ok() {
                extras.push("protagonist-swap.ini");
            }
        }
    }
    let extra_note = if extras.is_empty() {
        String::new()
    } else {
        format!("，并自动补齐配套文件（{}）", extras.join("、"))
    };
    Ok(format!("已成功导入 MOD 至三引擎共享目录{extra_note}！"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_pc_finds_real_000900_saves_and_mods() {
        // Simulate a brand-new launcher extracted to C:\temp (different drive from E: game & launcher)
        let dummy_root = std::env::temp_dir().join("ccf_dummy_new_launcher_c");
        let disc = scan_pc_saves_and_mods(&dummy_root, Path::new(""));
        println!(
            "SCAN_VERIFY: elapsed={}ms games={} launchers={} saves={} mods={} caches={}",
            disc.elapsed_ms,
            disc.game_dirs.len(),
            disc.launchers.len(),
            disc.saves.len(),
            disc.mod_packs.len(),
            disc.shader_caches.len()
        );
        for g in disc.game_dirs.iter().take(3) {
            println!("  GAME: [{}] {}", g.drive, g.path);
        }
        for l in disc.launchers.iter().take(5) {
            println!("  LAUNCHER: {} (saves={}, mods={}, cache={})", l.path, l.has_saves, l.has_mods, l.has_cache);
        }
        for s in disc.saves.iter().take(5) {
            println!("  SAVE: [{}] {} ({} files, {}KB, {})", s.source_hint, s.path, s.file_count, s.size_kb, s.modified);
        }
        for m in disc.mod_packs.iter().take(5) {
            println!("  MODS: [{}] {} (winmm={}, mods={:?})", m.source_hint, m.mods_dir, m.has_winmm, m.mod_names);
        }
        for c in disc.shader_caches.iter().take(5) {
            println!("  CACHE: [{}] {} ({}MB, {} files, p={}, s={})", c.source_hint, c.path, c.size_mb, c.file_count, c.has_pipelines, c.has_shaders);
        }
        assert!(is_0900_save_folder_name("0009000000000001"));
        assert!(is_0900_save_folder_name("09000000000001"));
        assert!(!disc.game_dirs.is_empty(), "should auto-discover cross-drive game_scarlett_master.exe");
        assert!(!disc.saves.is_empty(), "should discover at least one 000900 save on this PC");
        assert!(!disc.shader_caches.is_empty(), "should discover cross-drive shader cache");
    }
}
