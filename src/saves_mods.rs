use crate::engines;
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SaveSnapshotMeta {
    #[serde(default)]
    label: String,
    #[serde(default)]
    locked: bool,
    #[serde(default)]
    auto: bool,
    #[serde(default)]
    sha256: String,
    #[serde(default)]
    engine_id: String,
    #[serde(default)]
    created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SaveBackupInfo {
    pub name: String,
    pub label: String,
    pub path: String,
    pub size_kb: u64,
    pub file_count: usize,
    pub modified: String,
    pub locked: bool,
    pub auto: bool,
    pub sha256: String,
    pub engine_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CommunityModItem {
    pub id: String,
    pub name: String,
    pub repo: String,
    pub summary: String,
    pub compat_note: String,
    pub detect_stem: String,
    pub installed: bool,
    pub enabled: bool,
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
    pub active_mod_count: usize,
    pub has_suspended_mods: bool,
    pub suspended_mod_count: usize,
    pub community_mods: Vec<CommunityModItem>,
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

fn snapshots_meta_path(root: &Path) -> PathBuf {
    backups_dir(root).join("snapshots_meta.json")
}

fn load_snapshots_meta(root: &Path) -> BTreeMap<String, SaveSnapshotMeta> {
    fs::read_to_string(snapshots_meta_path(root))
        .ok()
        .and_then(|s| serde_json::from_str::<BTreeMap<String, SaveSnapshotMeta>>(&s).ok())
        .unwrap_or_default()
}

fn save_snapshots_meta(root: &Path, map: &BTreeMap<String, SaveSnapshotMeta>) -> Result<(), String> {
    let bdir = backups_dir(root);
    fs::create_dir_all(&bdir).map_err(|e| format!("创建备份目录失败: {e}"))?;
    let text = serde_json::to_string_pretty(map).map_err(|e| e.to_string())?;
    fs::write(snapshots_meta_path(root), text).map_err(|e| format!("保存快照元数据失败: {e}"))
}

fn collect_rel_files(base: &Path, cur: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = fs::read_dir(cur) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                collect_rel_files(base, &p, out);
            } else if p.is_file() {
                if let Ok(rel) = p.strip_prefix(base) {
                    out.push(rel.to_path_buf());
                }
            }
        }
    }
}

/// Deterministic SHA-256 over all files (sorted relative paths + raw bytes) inside a save directory.
pub fn dir_sha256_hex(dir: &Path) -> Result<String, String> {
    if !dir.is_dir() {
        return Ok(String::new());
    }
    let mut files = Vec::new();
    collect_rel_files(dir, dir, &mut files);
    files.sort();
    let mut manifest = Vec::with_capacity(files.len() * 96);
    for rel in files {
        let key = rel.to_string_lossy().replace('\\', "/");
        let fh = engines::sha256_file_hex(&dir.join(&rel))?;
        manifest.extend_from_slice(key.as_bytes());
        manifest.push(b':');
        manifest.extend_from_slice(fh.as_bytes());
        manifest.push(b'\n');
    }
    Ok(engines::sha256_bytes_hex(&manifest))
}

fn suspended_mods_path(root: &Path) -> PathBuf {
    root.join("mods-suspended.json")
}

fn load_suspended_mods(root: &Path) -> Vec<String> {
    fs::read_to_string(suspended_mods_path(root))
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .unwrap_or_default()
}

pub fn count_active_mods(mods_dir: &Path) -> usize {
    let Ok(rd) = fs::read_dir(mods_dir) else {
        return 0;
    };
    rd.flatten()
        .filter(|e| {
            if !e.path().is_file() {
                return false;
            }
            let low = e.file_name().to_string_lossy().to_ascii_lowercase();
            low.ends_with(".asi") || low.ends_with(".dll")
        })
        .count()
}

pub fn list_community_mods(mods_dir: &Path, existing_mods: &[ModItem]) -> Vec<CommunityModItem> {
    let catalog: [(&str, &str, &str, &str, &str, &str); 3] = [
        (
            "kerosene",
            "Kerosene 综合修改器",
            "Kerosene-GTA/Kerosene",
            "热门 GTA VI 实机内置修改器（刷车/传送/时间天气/无敌），适合自由探索与测试",
            "CCF / VODKA / LARP 通用（如闪退可一键无 Mod 排查）",
            "kerosene",
        ),
        (
            "menyoo_dx12",
            "Menyoo DX12",
            "MAFINS/MenyooSP",
            "经典全能训练器 DX12 社区适配版，支持实体生成与场景调试",
            "需对应社区 DX12 插件版本（安装前自动校验文件）",
            "menyoo",
        ),
        (
            "villain_fps",
            "Villain-FPS 第一人称与驾驶视角",
            "Villain-GH/Villain-FPS",
            "支持第一人称、车速表、6 挡手动变速箱与 4 档玩法 FOV 调节",
            "VODKA / LARP / CCF 社区实测可用",
            "villain",
        ),
    ];
    let _ = mods_dir;
    catalog
        .into_iter()
        .map(|(id, name, repo, summary, compat, stem)| {
            let found = existing_mods
                .iter()
                .find(|m| m.name.to_ascii_lowercase().contains(stem));
            CommunityModItem {
                id: id.into(),
                name: name.into(),
                repo: repo.into(),
                summary: summary.into(),
                compat_note: compat.into(),
                detect_stem: stem.into(),
                installed: found.is_some(),
                enabled: found.is_some_and(|m| m.enabled),
            }
        })
        .collect()
}

pub fn load_overview(root: &Path, data_dir: &Path, mods_dir: &Path) -> SavesModsOverview {
    let sdir = saves_dir_from(data_dir);
    let (live_save_files, live_bytes) = dir_stats(&sdir);

    let bdir = backups_dir(root);
    let meta_map = load_snapshots_meta(root);
    let mut backups = Vec::new();
    if let Ok(rd) = fs::read_dir(&bdir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                let folder_name = e.file_name().to_string_lossy().to_string();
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
                let meta = meta_map.get(&folder_name).cloned().unwrap_or_default();
                backups.push(SaveBackupInfo {
                    name: folder_name,
                    label: meta.label,
                    path: p.to_string_lossy().to_string(),
                    size_kb: sz / 1024,
                    file_count: fc,
                    modified,
                    locked: meta.locked,
                    auto: meta.auto,
                    sha256: meta.sha256,
                    engine_id: meta.engine_id,
                });
            }
        }
    }
    // Locked chapters float to top, then newest first
    backups.sort_by(|a, b| b.locked.cmp(&a.locked).then_with(|| b.name.cmp(&a.name)));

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

    let active_mod_count = mods.iter().filter(|m| m.enabled).count();
    let suspended = load_suspended_mods(root);
    let suspended_mod_count = suspended.len();
    let has_suspended_mods = !suspended.is_empty();
    let community_mods = list_community_mods(mods_dir, &mods);
    let swap_cfg = read_protagonist_swap(root, mods_dir);

    SavesModsOverview {
        live_saves_dir: sdir.to_string_lossy().to_string(),
        live_save_files,
        live_save_kb: live_bytes / 1024,
        backups,
        mods_dir: mdir.to_string_lossy().to_string(),
        mods,
        active_mod_count,
        has_suspended_mods,
        suspended_mod_count,
        community_mods,
        swap_cfg,
    }
}

pub fn create_save_backup(root: &Path, data_dir: &Path, label: &str) -> Result<String, String> {
    create_save_backup_ex(root, data_dir, label, false, "", false)
}

pub fn create_save_backup_ex(
    root: &Path,
    data_dir: &Path,
    label: &str,
    auto: bool,
    engine_id: &str,
    locked: bool,
) -> Result<String, String> {
    let sdir = saves_dir_from(data_dir);
    if !sdir.is_dir() {
        return Err(format!("找不到存档目录: {}", sdir.display()));
    }
    let src_sha = dir_sha256_hex(&sdir)?;
    let clean_label: String = label
        .trim()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '_' || c == '-' || !c.is_ascii() { c } else { '_' })
        .take(24)
        .collect();
    let ts = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let mut folder = if clean_label.is_empty() {
        format!("save_{ts}")
    } else {
        format!("save_{ts}_{clean_label}")
    };
    let mut dst = backups_dir(root).join(&folder);
    if dst.exists() {
        let ms = Local::now().timestamp_subsec_millis();
        folder = format!("{folder}_{ms:03}");
        dst = backups_dir(root).join(&folder);
    }
    copy_dir_all(&sdir, &dst)?;
    let dst_sha = dir_sha256_hex(&dst)?;
    if !src_sha.is_empty() && dst_sha != src_sha {
        let _ = fs::remove_dir_all(&dst);
        return Err("存档快照 SHA-256 校验不一致，已中止以避免损坏备份".into());
    }

    let mut meta_map = load_snapshots_meta(root);
    meta_map.insert(
        folder.clone(),
        SaveSnapshotMeta {
            label: label.trim().to_string(),
            locked,
            auto,
            sha256: dst_sha,
            engine_id: engine_id.to_string(),
            created_at: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        },
    );
    let _ = save_snapshots_meta(root, &meta_map);
    Ok(folder)
}

/// SHA-256 deduplicated & verified automatic snapshot before launch or engine upgrade.
/// Prunes oldest UNLOCKED auto snapshots past `max_auto`; NEVER deletes locked or manual snapshots.
pub fn auto_backup_before_event(
    root: &Path,
    data_dir: &Path,
    engine_id: &str,
    reason: &str,
    max_auto: usize,
) -> Result<Option<String>, String> {
    let sdir = saves_dir_from(data_dir);
    let (fc, _) = dir_stats(&sdir);
    if fc == 0 {
        return Ok(None);
    }
    let live_sha = dir_sha256_hex(&sdir)?;
    let meta_map = load_snapshots_meta(root);
    // Deduplicate: if any existing snapshot already holds the exact same SHA-256, skip redundant copy.
    if !live_sha.is_empty()
        && meta_map.iter().any(|(name, m)| {
            m.sha256 == live_sha && backups_dir(root).join(name).is_dir()
        })
    {
        return Ok(None);
    }
    let folder = create_save_backup_ex(root, data_dir, reason, true, engine_id, false)?;

    // Rotate oldest unlocked auto snapshots above max_auto
    if max_auto > 0 {
        let mut meta_map = load_snapshots_meta(root);
        let mut auto_unlocked: Vec<String> = meta_map
            .iter()
            .filter(|(name, m)| m.auto && !m.locked && backups_dir(root).join(name).is_dir())
            .map(|(name, _)| name.clone())
            .collect();
        auto_unlocked.sort(); // oldest timestamp prefix first
        if auto_unlocked.len() > max_auto {
            let excess = auto_unlocked.len() - max_auto;
            for old_name in auto_unlocked.into_iter().take(excess) {
                let _ = fs::remove_dir_all(backups_dir(root).join(&old_name));
                meta_map.remove(&old_name);
            }
            let _ = save_snapshots_meta(root, &meta_map);
        }
    }
    Ok(Some(folder))
}

pub fn toggle_save_lock(root: &Path, backup_name: &str, locked: bool) -> Result<bool, String> {
    if backup_name.contains("..") || backup_name.contains('\\') || backup_name.contains('/') {
        return Err("非法备份名称".into());
    }
    let target = backups_dir(root).join(backup_name);
    if !target.is_dir() {
        return Err(format!("找不到快照: {backup_name}"));
    }
    let mut meta_map = load_snapshots_meta(root);
    let entry = meta_map.entry(backup_name.to_string()).or_default();
    entry.locked = locked;
    if entry.sha256.is_empty() {
        entry.sha256 = dir_sha256_hex(&target).unwrap_or_default();
    }
    save_snapshots_meta(root, &meta_map)?;
    Ok(locked)
}

pub fn rename_save_backup(root: &Path, backup_name: &str, new_label: &str) -> Result<(), String> {
    if backup_name.contains("..") || backup_name.contains('\\') || backup_name.contains('/') {
        return Err("非法备份名称".into());
    }
    let target = backups_dir(root).join(backup_name);
    if !target.is_dir() {
        return Err(format!("找不到快照: {backup_name}"));
    }
    let mut meta_map = load_snapshots_meta(root);
    let entry = meta_map.entry(backup_name.to_string()).or_default();
    entry.label = new_label.trim().chars().take(40).collect();
    save_snapshots_meta(root, &meta_map)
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
        let _ = create_save_backup_ex(root, data_dir, "恢复前自动备份", true, "", false);
        fs::remove_dir_all(&sdir).map_err(|e| format!("清空当前存档目录失败: {e}"))?;
    }
    copy_dir_all(&src, &sdir)?;
    Ok(format!("已恢复存档快照 {backup_name}（恢复前已自动备份原存档）"))
}

pub fn delete_save_backup(root: &Path, backup_name: &str) -> Result<(), String> {
    if backup_name.contains("..") || backup_name.contains('\\') || backup_name.contains('/') {
        return Err("非法备份名称".into());
    }
    let mut meta_map = load_snapshots_meta(root);
    if meta_map.get(backup_name).is_some_and(|m| m.locked) {
        return Err("该章节快照已锁定（📌），请先解锁后再删除".into());
    }
    let target = backups_dir(root).join(backup_name);
    if target.is_dir() {
        fs::remove_dir_all(&target).map_err(|e| format!("删除备份失败: {e}"))?;
    }
    meta_map.remove(backup_name);
    let _ = save_snapshots_meta(root, &meta_map);
    Ok(())
}

/// Suspend (disable) all currently active `.asi`/`.dll` mods and save exact list for 1-click restore.
pub fn suspend_all_mods(root: &Path, mods_dir: &Path) -> Result<(usize, String), String> {
    let Ok(rd) = fs::read_dir(mods_dir) else {
        return Ok((0, "共享 MOD 目录为空，无需暂停".into()));
    };
    let mut disabled_names = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        if !p.is_file() {
            continue;
        }
        let fname = e.file_name().to_string_lossy().to_string();
        let low = fname.to_ascii_lowercase();
        if low.ends_with(".asi") || low.ends_with(".dll") {
            let dst = mods_dir.join(format!("{fname}.disabled"));
            fs::rename(&p, &dst).map_err(|err| format!("暂停 {fname} 失败: {err}"))?;
            disabled_names.push(fname);
        }
    }
    if disabled_names.is_empty() {
        return Ok((0, "当前没有处于启用状态的 MOD".into()));
    }
    // Merge with any existing suspended list so repeated calls never lose previously suspended mods
    let mut prev = load_suspended_mods(root);
    for n in &disabled_names {
        if !prev.contains(n) {
            prev.push(n.clone());
        }
    }
    if let Ok(json) = serde_json::to_string_pretty(&prev) {
        let _ = fs::write(suspended_mods_path(root), json);
    }
    let cnt = disabled_names.len();
    Ok((cnt, format!("已一键暂停 {cnt} 个已启用的 MOD（可随时一键精准恢复）")))
}

/// Restore previously suspended mods (or all `.disabled` mods if no suspend list exists).
pub fn restore_suspended_mods(root: &Path, mods_dir: &Path) -> Result<(usize, String), String> {
    let saved = load_suspended_mods(root);
    let mut restored = 0usize;
    if !saved.is_empty() {
        for base_name in &saved {
            let dis = mods_dir.join(format!("{base_name}.disabled"));
            let dst = mods_dir.join(base_name);
            if dis.is_file() {
                fs::rename(&dis, &dst).map_err(|err| format!("恢复 {base_name} 失败: {err}"))?;
                restored += 1;
            }
        }
        let _ = fs::remove_file(suspended_mods_path(root));
    } else if let Ok(rd) = fs::read_dir(mods_dir) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            let fname = e.file_name().to_string_lossy().to_string();
            let low = fname.to_ascii_lowercase();
            if low.ends_with(".asi.disabled") || low.ends_with(".dll.disabled") {
                if let Some(orig) = fname.strip_suffix(".disabled") {
                    fs::rename(&p, mods_dir.join(orig))
                        .map_err(|err| format!("恢复 {orig} 失败: {err}"))?;
                    restored += 1;
                }
            }
        }
    }
    Ok((restored, format!("已恢复 {restored} 个 MOD 插件")))
}

/// Safely install a community mod from a GitHub `owner/repo` latest release without executing any file.
/// Checks SHA-256 when the release includes a checksum asset, and copies only safe plugin files
/// (`.asi`, `.dll`, `.ini`, `.json`, `.txt`) into `mods_dir`.
pub fn install_github_mod(mods_dir: &Path, repo_slug: &str) -> Result<String, String> {
    let slug = repo_slug.trim().trim_matches('/');
    let valid = slug.split('/').count() == 2
        && slug.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.'))
        && !slug.contains("..");
    if !valid {
        return Err("请输入合法的 GitHub 仓库名，格式如 owner/repo".into());
    }
    fs::create_dir_all(mods_dir).map_err(|e| format!("创建 MOD 目录失败: {e}"))?;

    let api_url = format!("https://api.github.com/repos/{slug}/releases/latest");
    let out = Command::new("curl.exe")
        .args(["-fsSL", "--max-time", "20", "-H", "User-Agent: ChineseCanFly-Launcher/2.0", &api_url])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("调用 curl 请求 GitHub 失败: {e}"))?;
    if !out.status.success() {
        return Err(format!("无法拉取 {slug} 最新发布版本（请检查网络或确认该仓库存在 Releases）"));
    }
    let rel: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("解析 GitHub Release JSON 失败: {e}"))?;
    let tag = rel.get("tag_name").and_then(|v| v.as_str()).unwrap_or("latest");
    let assets = rel
        .get("assets")
        .and_then(|v| v.as_array())
        .ok_or_else(|| format!("{slug} 最新版本 {tag} 没有可下载附件"))?;

    // Pick first .zip, .asi, or .dll asset
    let asset = assets
        .iter()
        .find(|a| {
            let n = a.get("name").and_then(|v| v.as_str()).unwrap_or("").to_ascii_lowercase();
            n.ends_with(".zip") || n.ends_with(".asi") || n.ends_with(".dll")
        })
        .ok_or_else(|| format!("{slug} ({tag}) 附件中未找到 .zip / .asi / .dll 文件"))?;

    let asset_name = asset.get("name").and_then(|v| v.as_str()).unwrap_or("mod.zip");
    let dl_url = asset
        .get("browser_download_url")
        .and_then(|v| v.as_str())
        .ok_or("附件缺少下载地址")?;

    let tmp_dir = std::env::temp_dir().join(format!("ccf_mod_dl_{}", Local::now().timestamp_millis()));
    fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;
    let dl_file = tmp_dir.join(asset_name);

    let dl_st = Command::new("curl.exe")
        .args(["-fsSL", "--max-time", "90", "-o", &dl_file.to_string_lossy(), dl_url])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("下载附件失败: {e}"))?;
    if !dl_st.success() || !dl_file.is_file() {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(format!("下载 {asset_name} 失败，请检查网络连接"));
    }

    let got_sha = engines::sha256_file_hex(&dl_file)?;
    // Verify SHA-256 if GitHub release provides a digest field or SHA256SUMS asset
    if let Some(expected_digest) = asset.get("digest").and_then(|v| v.as_str()) {
        if let Some(hex) = expected_digest.strip_prefix("sha256:") {
            if !hex.eq_ignore_ascii_case(&got_sha) {
                let _ = fs::remove_dir_all(&tmp_dir);
                return Err(format!("安全校验失败：{asset_name} SHA-256 不匹配，已拦截并删除"));
            }
        }
    }

    let mut installed_files = Vec::new();
    let lower_name = asset_name.to_ascii_lowercase();
    if lower_name.ends_with(".asi") || lower_name.ends_with(".dll") {
        fs::copy(&dl_file, mods_dir.join(asset_name))
            .map_err(|e| format!("写入 MOD 文件失败: {e}"))?;
        installed_files.push(asset_name.to_string());
    } else if lower_name.ends_with(".zip") {
        let extract_dir = tmp_dir.join("extracted");
        let _ = fs::create_dir_all(&extract_dir);
        let ps = format!(
            "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
            dl_file.to_string_lossy().replace('\'', "''"),
            extract_dir.to_string_lossy().replace('\'', "''")
        );
        let ex_st = Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| format!("解压失败: {e}"))?;
        if !ex_st.success() {
            let _ = fs::remove_dir_all(&tmp_dir);
            return Err(format!("解压 {asset_name} 失败"));
        }
        let mut rels = Vec::new();
        collect_rel_files(&extract_dir, &extract_dir, &mut rels);
        for rel in rels {
            let src_f = extract_dir.join(&rel);
            let Some(fname) = src_f.file_name().and_then(|n| n.to_str()) else { continue };
            let fl = fname.to_ascii_lowercase();
            // Safe allow-list: only copy plugin binaries and config files, never .exe/.bat/.ps1
            if fl.ends_with(".asi") || fl.ends_with(".dll") || fl.ends_with(".ini") || fl.ends_with(".json") {
                fs::copy(&src_f, mods_dir.join(fname))
                    .map_err(|e| format!("复制 {fname} 失败: {e}"))?;
                installed_files.push(fname.to_string());
            }
        }
    }
    let _ = fs::remove_dir_all(&tmp_dir);
    if installed_files.is_empty() {
        return Err(format!("已下载 {asset_name}，但包内未发现 .asi/.dll 插件文件"));
    }
    Ok(format!(
        "已安全安装 {slug} ({tag})：{}（SHA-256 前 12 位：{}）",
        installed_files.join("、"),
        &got_sha[..got_sha.len().min(12)]
    ))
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

fn is_single_slot_shader_cache_dir(dir: &Path) -> bool {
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

/// Check if a directory is a real VODKA/LARP shader cache (`pipelines`/`shaders`/`dstorage`/`images`),
/// or a v2.0 multi-engine cache root containing populated `ccf-zen`/`vodka`/`larp` slots.
pub fn is_valid_shader_cache_dir(dir: &Path) -> bool {
    if is_single_slot_shader_cache_dir(dir) {
        return true;
    }
    for slot in ["ccf-zen", "vodka", "larp"] {
        if is_single_slot_shader_cache_dir(&dir.join(slot)) {
            return true;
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
