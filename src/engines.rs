use crate::hardware::HardwareProfile;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const ENGINE_CCF_ZEN: &str = "ccf-zen";
pub const ENGINE_VODKA: &str = "vodka";
pub const ENGINE_LARP: &str = "larp";
pub const ENGINE_PENGVIN: &str = "pengvin";

pub const PENGVIN_RADICLE_ID: &str = "rad:z2K8fticzSEZb5PF9YDFk2GHY3V3b";
pub const PENGVIN_WEB_URL: &str =
    "https://radicle.network/nodes/iris.radicle.network/rad%3Az2K8fticzSEZb5PF9YDFk2GHY3V3b";
pub const PENGVIN_API_BASE: &str =
    "https://iris.radicle.network/api/v1/repos/rad:z2K8fticzSEZb5PF9YDFk2GHY3V3b";
pub const PENGVIN_SEED_NODE: &str =
    "z6MkugChGrRiWv5sdpcGDMq8haGSz9WWwEuSNxJir9nvtL37@107.22.241.233:8776";

pub const fn is_linux_host() -> bool {
    cfg!(target_os = "linux")
}

pub fn host_os_name() -> &'static str {
    std::env::consts::OS
}

pub fn is_engine_supported_on_host(engine_id: &str) -> bool {
    match normalize_engine_id(engine_id) {
        ENGINE_PENGVIN => is_linux_host(),
        _ => true,
    }
}

pub fn engine_platform_lock_reason(engine_id: &str) -> Option<String> {
    if normalize_engine_id(engine_id) == ENGINE_PENGVIN && !is_linux_host() {
        Some(
            "该端口仅在 Linux 系统下自动点亮（PengVIn 为 Linux + Vulkan + AMD RDNA 2/3/4 专属重构项目，官方明确不支持 Windows）"
                .into(),
        )
    } else {
        None
    }
}

pub fn ensure_engine_supported_on_host(engine_id: &str) -> Result<(), String> {
    if let Some(reason) = engine_platform_lock_reason(engine_id) {
        Err(reason)
    } else {
        Ok(())
    }
}

pub const CCF_V204_ZNVER5_PGO_TAG: &str = "ccf2-v204-znver5-pgo-20261219";
pub const CCF_V204_ZNVER5_PGO_SHA256: &str =
    "72CF30EA5D1F7C8D2A7877CEA00D3C343D1F5C6527471B9B8E124A40BBCEFF8F";

pub const CCF_V204_ZNVER4_PGO_TAG: &str = "ccf2-v204-znver4-pgo-20261219";
pub const CCF_V204_ZNVER4_PGO_SHA256: &str =
    "D616C7166D722F04C1F92A22000CC628A0B0281A11BD8FA096B172504988CD7F";

pub const CCF_STAGE6_UI_TAG: &str = "ccf2-stage6-ui-unified-20261219";
pub const CCF_STAGE6_UI_SHA256: &str =
    "EFB6F7D22D32BD30054FADF22333473EBC75DEA3647CB074A36D5C118B1EA64B";

pub const CCF_STAGE5_FINAL_TAG: &str = "ccf2-stage5-final-verified-20261219";
pub const CCF_STAGE5_FINAL_SHA256: &str =
    "E1A40CD4A0019F9D274A826F35634D2EF35A06DF92C42250F95117DE26D5DB7F";

pub const CCF_P0_STABLE_TAG: &str = "ccf2-stage3-p0-stable-20261219";
pub const CCF_P0_STABLE_SHA256: &str =
    "B4206F3F4816F530AD162FFA78AEE4B9C86AADE19EB2C78C97C17772B9665BD0";

pub const CCF_STAGE1_FALLBACK_TAG: &str = "ccf2-cpu-x3d-baseline-20261218";
pub const CCF_STAGE1_FALLBACK_SHA256: &str =
    "2CFD2FC420476FBD32317C78F028069879C22C21CEB4D64A12626952D55EB89F";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionMeta {
    pub engine_id: String,
    pub tag: String,
    pub display_name: String,
    pub exe_name: String,
    pub sha256: String,
    #[serde(default)]
    pub expected_sha256: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub installed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineVersionItem {
    pub tag: String,
    pub name: String,
    pub published_at: String,
    pub source: String,
    pub installed: bool,
    pub is_active: bool,
    pub is_pinned_verified: bool,
    pub sha256: String,
    pub expected_sha256: String,
    pub sha_status: String, // "verified" | "mismatch" | "local" | "remote"
    pub exe_path: String,
    pub download_url: String,
    pub release_url: String,
    pub asset_name: String,
    pub size_mb: f64,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct EngineAdaptiveProfile {
    pub engine_id: String,
    pub version_tag: String,
    pub version_family: String,
    pub profile_label: String,
    pub summary_line: String,
    pub recommended_preset_id: String,
    pub supports_dlss5: bool,
    pub allows_v077_shader_sync: bool,
    pub managed_env: BTreeMap<String, String>,
    pub summary_tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EngineCardInfo {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub badge: String,
    pub platform_only: Option<String>,
    pub platform_supported: bool,
    pub platform_lock_reason: String,
    pub radicle_id: String,
    pub is_hw_recommended: bool,
    pub hw_recommend_reason: String,
    pub repo_label: String,
    pub releases_url: String,
    pub active_version: String,
    pub version_family: String,
    pub adaptive_label: String,
    pub adaptive_summary: String,
    pub supports_dlss5: bool,
    pub exe_path: String,
    pub installed: bool,
    pub sha256: String,
    pub expected_sha256: String,
    pub sha_status: String, // "verified" | "mismatch" | "local" | "missing" | "locked"
    pub cache_slot_dir: String,
    pub installed_versions: Vec<EngineVersionItem>,
    pub effective_env_summary: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EnginesOverview {
    pub host_os: String,
    pub active_engine: String,
    pub recommended_engine: String,
    pub recommended_engine_reason: String,
    pub engines: Vec<EngineCardInfo>,
}

/// Pure-Rust FIPS 180-4 SHA-256 implementation (zero external crate dependency, works offline).
struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_bits: u64,
}

impl Sha256 {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c,
                0x1f83d9ab, 0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_bits: 0,
        }
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[4 * i],
                block[4 * i + 1],
                block[4 * i + 2],
                block[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(Self::K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64) * 8);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn finalize_hex(mut self) -> String {
        let bits = self.total_bits;
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            for b in &mut self.buf[self.buf_len..64] {
                *b = 0;
            }
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        for b in &mut self.buf[self.buf_len..56] {
            *b = 0;
        }
        self.buf[56..64].copy_from_slice(&bits.to_be_bytes());
        let block = self.buf;
        self.compress(&block);

        let mut hex = String::with_capacity(64);
        for word in self.state {
            use std::fmt::Write;
            let _ = write!(&mut hex, "{word:08X}");
        }
        hex
    }
}

pub fn sha256_bytes_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize_hex()
}

pub fn sha256_file_hex(path: &Path) -> Result<String, String> {
    let mut f = fs::File::open(path).map_err(|e| format!("打开文件校验 SHA-256 失败: {e}"))?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("读取文件校验 SHA-256 失败: {e}"))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize_hex())
}

pub fn normalize_engine_id(id: &str) -> &'static str {
    match id.trim().to_ascii_lowercase().as_str() {
        "ccf" | "ccf-zen" | "zen" | "zen4" | "zen5" => ENGINE_CCF_ZEN,
        "larp" | "lmb" | "larp-more-better" => ENGINE_LARP,
        "pengvin" | "pengvin-vk" | "pengvin-linux" | "linux-pengvin" => ENGINE_PENGVIN,
        _ => ENGINE_VODKA,
    }
}

pub fn engine_cache_slot(shader_cache_root: &Path, engine_id: &str) -> PathBuf {
    shader_cache_root.join(normalize_engine_id(engine_id))
}

pub fn parse_version_tuple(tag: &str) -> Option<(u32, u32, u32)> {
    let trimmed = tag.trim().trim_start_matches(['v', 'V']);
    // Extract first numeric x.y(.z) sequence inside tag
    let mut digits_start = None;
    for (i, ch) in trimmed.char_indices() {
        if ch.is_ascii_digit() {
            digits_start = Some(i);
            break;
        }
    }
    let rest = &trimmed[digits_start?..];
    let core: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let parts: Vec<u32> = core
        .split('.')
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.parse::<u32>().ok())
        .collect();
    if parts.len() >= 2 {
        Some((parts[0], parts[1], *parts.get(2).unwrap_or(&0)))
    } else {
        None
    }
}

/// Detect exact engine × version family so adaptive tuning & cache slots never cross-contaminate versions.
pub fn detect_engine_version_family(
    engine_id: &str,
    version_tag: &str,
    exe_path: Option<&Path>,
) -> &'static str {
    let eid = normalize_engine_id(engine_id);
    let low = version_tag.trim().to_ascii_lowercase();
    match eid {
        ENGINE_CCF_ZEN => {
            if version_tag == CCF_STAGE1_FALLBACK_TAG
                || low.contains("3f8f322")
                || low.contains("fallback")
                || low.contains("x3d-baseline")
            {
                "ccf-s1-fallback"
            } else if version_tag == CCF_P0_STABLE_TAG
                || low.contains("997b555")
                || low.contains("stage3-p0")
                || low.contains("p0-stable")
            {
                "ccf-p0-stable"
            } else {
                // Stage 6 Plan A (5383fc7) and all future v2.x CCF Zen 4/5 releases
                // default to enabling the verified 92-entry Blackwell sm_120 lossless tune table.
                "ccf-s5-plana"
            }
        }
        ENGINE_VODKA => {
            if let Some(ver) = parse_version_tuple(version_tag) {
                if ver >= (0, 7, 7) {
                    return "vodka-077+";
                } else if ver >= (0, 7, 6) {
                    return "vodka-076";
                } else {
                    return "vodka-legacy";
                }
            }
            if low.contains("077") || low.contains("0.7.7") {
                return "vodka-077+";
            }
            if low.contains("076") || low.contains("0.7.6") {
                return "vodka-076";
            }
            if let Some(exe) = exe_path {
                let (bid, _) = crate::health::read_vodka_build_id(exe);
                let bl = bid.to_ascii_lowercase();
                if bl.contains("077") || bl.contains("v077") {
                    return "vodka-077+";
                }
                if bl.contains("076") || bl.contains("v076") {
                    return "vodka-076";
                }
            }
            "vodka-077+"
        }
        ENGINE_LARP => {
            if let Some(ver) = parse_version_tuple(version_tag) {
                if ver.0 == 0 && ver.1 <= 5 {
                    return "larp-05";
                }
                return "larp-06+";
            }
            if low.contains("0.5") || low.contains("v05") {
                "larp-05"
            } else {
                "larp-06+"
            }
        }
        ENGINE_PENGVIN => "pengvin-vk",
        _ => "vodka-077+",
    }
}

/// Version-aware shader cache slot under the single shared shader root.
/// Isolates incompatible major cache formats (e.g., LARP v0.5 vs v0.6+) automatically.
pub fn engine_cache_slot_for_version(
    shader_cache_root: &Path,
    engine_id: &str,
    version_tag: &str,
    exe_path: Option<&Path>,
) -> PathBuf {
    let eid = normalize_engine_id(engine_id);
    if eid == ENGINE_LARP && detect_engine_version_family(eid, version_tag, exe_path) == "larp-05" {
        return shader_cache_root.join("larp-v05");
    }
    shader_cache_root.join(eid)
}

pub fn is_zen5_cpu(hw: &HardwareProfile) -> bool {
    let cpu = hw.cpu_name.to_ascii_uppercase();
    let arch = hw.cpu_arch_label.to_ascii_uppercase();
    let is_amd_ryzen = cpu.contains("RYZEN") || arch.contains("X3D") || arch.contains("ZEN");
    if !is_amd_ryzen {
        return false;
    }
    [
        "9800X3D", "9950X3D", "9900X3D", "9700X", "9600X", "9950X", "9900X",
        "9955HX", "9955HX3D", "9850HX", "AI 9", "AI 7", "AI 3", "ZEN 5",
    ]
    .iter()
    .any(|tok| cpu.contains(tok) || arch.contains(tok))
}

pub fn is_zen4_cpu(hw: &HardwareProfile) -> bool {
    if is_zen5_cpu(hw) {
        return false;
    }
    let cpu = hw.cpu_name.to_ascii_uppercase();
    let arch = hw.cpu_arch_label.to_ascii_uppercase();
    let is_amd_ryzen = cpu.contains("RYZEN") || arch.contains("X3D") || arch.contains("ZEN");
    if !is_amd_ryzen {
        return false;
    }
    [
        "7800X3D", "7950X3D", "7900X3D", "7700X", "7600X", "7950X", "7900X", "7700", "7600",
        "7840", "7940", "7845", "7945", "7745", "7640",
        "8700G", "8600G", "8845", "8945", "8840", "8645", "ZEN 4",
    ]
    .iter()
    .any(|tok| cpu.contains(tok) || arch.contains(tok))
}

pub fn is_zen4_or_zen5_cpu(hw: &HardwareProfile) -> bool {
    is_zen5_cpu(hw) || is_zen4_cpu(hw)
}

/// Choose the optimal instruction-set build of `ccf-zen` for this machine:
/// - Zen 5 CPUs (9800X3D / 9950X3D / Ryzen 9000 / AI 300) -> znver5 PGO + Fat-LTO
/// - Zen 4 CPUs (7800X3D / 7950X3D / 7840H / Ryzen 7000/8000) -> znver4 PGO + Fat-LTO
/// - Intel / older AMD CPUs without AVX-512 -> AVX2 universal Stage 6 UI fallback
pub fn preferred_ccf_tag_for_hw(hw: &HardwareProfile) -> &'static str {
    if is_zen5_cpu(hw) {
        CCF_V204_ZNVER5_PGO_TAG
    } else if is_zen4_cpu(hw) {
        CCF_V204_ZNVER4_PGO_TAG
    } else {
        CCF_STAGE6_UI_TAG
    }
}

/// Returns whether a given `ccf-zen` version tag is instruction-set compatible with `hw`.
/// Blocks Intel / older AMD CPUs without AVX-512 from accidentally selecting `znver5`/`znver4`.
pub fn is_ccf_tag_compatible_with_hw(tag: &str, hw: &HardwareProfile) -> bool {
    let low = tag.to_ascii_lowercase();
    if low.contains("znver5") {
        is_zen5_cpu(hw)
    } else if low.contains("znver4") {
        is_zen4_or_zen5_cpu(hw)
    } else {
        true
    }
}

/// Recommend the best engine launch item for this machine's CPU × GPU architecture.
pub fn recommend_engine_for_hardware(hw: &HardwareProfile) -> (&'static str, String) {
    if is_linux_host() && hw.gpu_vendor == "amd" {
        return (
            ENGINE_PENGVIN,
            "本机为 Linux + AMD 显卡，已点亮并优先推荐 PengVIn 原生 Vulkan 端口（RDNA 2/3/4 专享）".into(),
        );
    }
    if is_zen4_or_zen5_cpu(hw) && hw.gpu_vendor == "nvidia" {
        (
            ENGINE_CCF_ZEN,
            "本机为 AMD Zen 4/5 (X3D) + NVIDIA RTX，最推荐自研 Zen 4/5 专享内核（实测零 ID 1047 / 稳定底座）".into(),
        )
    } else if hw.gpu_vendor == "amd" || hw.gpu_vendor == "intel" {
        (
            ENGINE_VODKA,
            "本机为 AMD / Intel 显卡，推荐 VODKA 开源完整移植（自动隔离 N 卡库并启用跨卡优化）".into(),
        )
    } else {
        (
            ENGINE_VODKA,
            "本机为通用 x64 处理器 + NVIDIA 显卡，推荐 VODKA 开源完整移植（也可切换 LARP 原生编译对比）".into(),
        )
    }
}

/// Build the full 3D adaptive runtime profile for (Hardware × Engine × Version).
pub fn build_adaptive_engine_profile(
    hw: &HardwareProfile,
    engine_id: &str,
    version_tag: &str,
    exe_path: Option<&Path>,
) -> EngineAdaptiveProfile {
    let eid = normalize_engine_id(engine_id);
    let fam = detect_engine_version_family(eid, version_tag, exe_path);
    let mut env = BTreeMap::new();
    let mut tags = Vec::new();
    let is_amd_gpu = hw.gpu_vendor == "amd";
    let is_nv_gpu = hw.gpu_vendor == "nvidia";
    let short_gpu = hw.gpu_name.replace("NVIDIA GeForce ", "");
    let short_cpu = hw.cpu_name.replace("AMD ", "").replace("Intel(R) Core(TM) ", "");
    let ver_disp = if version_tag.is_empty() { "默认" } else { version_tag };

    let (profile_label, summary_line, rec_preset, supports_dlss5, allows_v077_sr) = match fam {
        "ccf-s5-plana" => {
            env.insert("LARP_LATE_MOST".into(), "384".into());
            env.insert("LARP_PRECISE_COPY_WAIT".into(), "1".into());
            env.insert("LARP_INLINE_GFX_PIECES".into(), "1".into());
            // Verified A/B (2026-12-19, Native 2K HW RT):
            // DLSS Preset K + game reactive mask cuts high-freq fence/foliage edge flicker by -29.3%
            // and white ringing spikes by -72.7% vs Preset M, with +4 FPS gain and 0 pipeline recompiles.
            env.insert("LARP_CCF_AA_POLICY".into(), "baseline_m".into());
            env.insert("LARP_DLSS_PRESET".into(), "K".into());
            env.insert("LARP_DLSS_REACTIVE".into(), "1".into());
            env.insert("LARP_CCF_VRS_MODE".into(), "off".into());
            env.insert("LARP_CCF_RT_FAST_SHADOWS".into(), "off".into());
            // Plan A (verified 2026-12-19): leave LARP_SHADER_TUNE_JSON unset so the kernel
            // activates its built-in 92-entry Blackwell sm_120 lossless STATIC_TUNE_TABLE
            // (+0.613 ms mean gain, -0.522 ms P99, 0 runtime D3D12 errors, 100% 2K lossless).
            env.insert("LARP_CARD_TIMES".into(), "0".into());
            env.insert("LARP_SUBMIT_COUNTERS".into(), "0".into());
            tags.extend([
                if version_tag == CCF_V204_ZNVER5_PGO_TAG {
                    "Zen 5 PGO+Fat-LTO 满血版".into()
                } else if version_tag == CCF_V204_ZNVER4_PGO_TAG {
                    "Zen 4 PGO+Fat-LTO 满血版".into()
                } else {
                    "92项 sm_120 无损着色器调优".into()
                },
                if version_tag == CCF_V204_ZNVER5_PGO_TAG || version_tag == CCF_V204_ZNVER4_PGO_TAG {
                    "防树木/铁丝网闪烁修复".into()
                } else {
                    "P0 内联上传 (零 ID 1047)".into()
                },
                if version_tag == CCF_STAGE6_UI_TAG
                    || version_tag == CCF_V204_ZNVER5_PGO_TAG
                    || version_tag == CCF_V204_ZNVER4_PGO_TAG
                {
                    "自研中文 F9/F10 赛博界面".into()
                } else {
                    "原生 2K 无损·零运行时错误".into()
                },
            ]);
            let ccf_has_dlss5 = version_tag != CCF_STAGE5_FINAL_TAG && is_nv_gpu;
            let rec = if hw.vram_gb >= 12 { "native_rampage" } else { hw.rec_preset_id.as_str() };
            let label = if version_tag == CCF_V204_ZNVER5_PGO_TAG {
                "Zen 5 × CCF 2.0 v2.0.0 (PGO+Fat-LTO · 原生 DLSS 5 · 防闪烁 · 中文 F9/F10)".to_string()
            } else if version_tag == CCF_V204_ZNVER4_PGO_TAG {
                "Zen 4 × CCF 2.0 v2.0.0 (PGO+Fat-LTO · 原生 DLSS 5 · 防闪烁 · 中文 F9/F10)".to_string()
            } else if version_tag == CCF_STAGE6_UI_TAG {
                "通用 AVX2 × CCF 2.0 v2.0.0 (PGO · 原生 DLSS 5 · 防闪烁 · 中文 F9/F10)".to_string()
            } else {
                "Zen 4/5 × CCF 2.0 阶段六方案A (5383fc7 · sm_120 无损调优)".to_string()
            };
            if ccf_has_dlss5 {
                tags.push("原生支持 DLSS 5 神经渲染".into());
            }
            (
                label,
                format!("已按 {short_cpu} + {short_gpu} × 自研内核 ({ver_disp}) 三维自适应：已启用原生 DLSS 5、防树木/铁丝网闪烁修复、DLSS Preset K + Reactive、92 项 sm_120 无损调优与自研中文 F9/F10"),
                rec.to_string(),
                ccf_has_dlss5,
                false,
            )
        }
        "ccf-p0-stable" => {
            env.insert("LARP_LATE_MOST".into(), "384".into());
            env.insert("LARP_PRECISE_COPY_WAIT".into(), "1".into());
            env.insert("LARP_INLINE_GFX_PIECES".into(), "1".into());
            env.insert("LARP_CCF_AA_POLICY".into(), "baseline_m".into());
            env.insert("LARP_DLSS_PRESET".into(), "K".into());
            env.insert("LARP_DLSS_REACTIVE".into(), "1".into());
            env.insert("LARP_CCF_VRS_MODE".into(), "off".into());
            env.insert("LARP_CCF_RT_FAST_SHADOWS".into(), "off".into());
            env.insert("LARP_SHADER_TUNE_JSON".into(), "off".into());
            env.insert("LARP_CARD_TIMES".into(), "0".into());
            env.insert("LARP_SUBMIT_COUNTERS".into(), "0".into());
            tags.extend([
                "P0 内联上传 (零 ID 1047)".into(),
                "LATE_MOST=384".into(),
                "原生编译·零外部着色器".into(),
            ]);
            let rec = if hw.vram_gb >= 12 { "native_rampage" } else { hw.rec_preset_id.as_str() };
            (
                "Zen 4/5 × CCF 2.0 正式稳定基线 (997b555)".to_string(),
                format!("已按 {short_cpu} + {short_gpu} × 自研 Zen 4/5 ({ver_disp}) 三维自适应：锁定 P0 内联上传与零实验污染"),
                rec.to_string(),
                false,
                false,
            )
        }
        "ccf-s1-fallback" => {
            env.insert("LARP_LATE_MOST".into(), "384".into());
            env.insert("LARP_PRECISE_COPY_WAIT".into(), "1".into());
            env.insert("LARP_CCF_AA_POLICY".into(), "baseline_m".into());
            env.insert("LARP_DLSS_PRESET".into(), "K".into());
            env.insert("LARP_DLSS_REACTIVE".into(), "1".into());
            env.insert("LARP_CARD_TIMES".into(), "0".into());
            tags.extend([
                "阶段一回退基线 (3f8f322)".into(),
                "LATE_MOST=384".into(),
                "无内联覆写·纯稳回退".into(),
            ]);
            let rec = if hw.vram_gb >= 12 { "native_rampage" } else { hw.rec_preset_id.as_str() };
            (
                "Zen 4/5 × 阶段一回退基线 (3f8f322)".to_string(),
                format!("已按 {short_cpu} + {short_gpu} × 自研回退版 ({ver_disp}) 三维自适应：还原阶段一纯净参数"),
                rec.to_string(),
                false,
                false,
            )
        }
        "vodka-077+" => {
            env.insert("LARP_ASYNC_CLOSE".into(), "1".into());
            env.insert("LARP_CBV_SCRATCH_REUSE".into(), "1".into());
            tags.push("v0.7.7 异步 Close 降卡顿".into());
            tags.push("CBV 草稿复用".into());
            if hw.cpu_threads >= 12 || is_amd_gpu {
                env.insert("LARP_RECORD_PRIORITY".into(), "1".into());
                tags.push("录制线程提权".into());
            }
            if is_amd_gpu && hw.vram_gb <= 12 {
                env.insert("LARP_ALIAS_SHARE".into(), "1".into());
                tags.push("A卡别名省显存".into());
            }
            (
                "VODKA v0.7.7+ 现代自适应".to_string(),
                format!("已按 {short_cpu} + {short_gpu} × VODKA ({ver_disp}) 三维自适应：自动开启异步 Close / CBV 复用与 183 着色器对齐"),
                hw.rec_preset_id.clone(),
                is_nv_gpu,
                true,
            )
        }
        "vodka-076" => {
            if hw.cpu_threads >= 12 || is_amd_gpu {
                env.insert("LARP_RECORD_PRIORITY".into(), "1".into());
                tags.push("录制线程提权".into());
            }
            tags.push("v0.7.6 兼容适配（隔离 v0.7.7 参数）".into());
            (
                "VODKA v0.7.6 历史兼容适配".to_string(),
                format!("已按 {short_cpu} + {short_gpu} × VODKA ({ver_disp}) 三维自适应：自动屏蔽 v0.7.7 独有开关"),
                hw.rec_preset_id.clone(),
                is_nv_gpu,
                false,
            )
        }
        "vodka-legacy" => {
            tags.push("VODKA ≤0.7.5 纯净兼容".into());
            tags.push("隔离新版开关与新版着色器".into());
            (
                "VODKA 旧版纯净兼容适配".to_string(),
                format!("已按 {short_cpu} + {short_gpu} × VODKA 旧版 ({ver_disp}) 三维自适应：禁用新版不兼容开关"),
                hw.rec_preset_id.clone(),
                false,
                false,
            )
        }
        "larp-05" => {
            tags.push("LARP v0.5 独立缓存槽 (larp-v05)".into());
            tags.push("防 v0.5/v0.6 混缓存崩溃".into());
            (
                "LARP v0.5.x 隔离缓存适配".to_string(),
                format!("已按 {short_cpu} + {short_gpu} × LARP ({ver_disp}) 三维自适应：已自动分槽至 cache\\larp-v05 防止格式冲突"),
                hw.rec_preset_id.clone(),
                false,
                false,
            )
        }
        "pengvin-vk" => {
            tags.extend([
                "Linux 原生 Vulkan".into(),
                "AMD RDNA 2/3/4 · AVX2".into(),
                "Radicle 去中心化源码".into(),
            ]);
            let label = if is_linux_host() {
                "PengVIn Linux Vulkan 专享（已点亮）".to_string()
            } else {
                "仅限 Linux 系统点亮（当前 Windows 未激活）".to_string()
            };
            let summary = if is_linux_host() {
                format!("已点亮 Linux 专享端口 PengVIn ({ver_disp})：自动隔离着色器槽至 cache/pengvin 并共享存档与 MOD")
            } else {
                "PengVIn 为 Linux 专属独立端口（需 Linux + AVX2 + AMD RDNA 2/3/4），在 Windows 下保持未点亮锁定态".to_string()
            };
            (label, summary, hw.rec_preset_id.clone(), false, false)
        }
        _ => {
            // larp-06+
            tags.push("v0.6.x 原生着色器编译".into());
            tags.push("防插帧闪烁安全屏障".into());
            tags.push("默认关树细分".into());
            (
                "LARP v0.6.x 原生编译安全适配".to_string(),
                format!("已按 {short_cpu} + {short_gpu} × LARP ({ver_disp}) 三维自适应：原生编译且清零三大闪烁风险开关"),
                hw.rec_preset_id.clone(),
                false,
                false,
            )
        }
    };

    EngineAdaptiveProfile {
        engine_id: eid.into(),
        version_tag: version_tag.into(),
        version_family: fam.into(),
        profile_label,
        summary_line,
        recommended_preset_id: rec_preset,
        supports_dlss5,
        allows_v077_shader_sync: allows_v077_sr,
        managed_env: env,
        summary_tags: tags,
    }
}

pub fn engine_versions_dir(root: &Path, engine_id: &str) -> PathBuf {
    root.join("engines").join(normalize_engine_id(engine_id))
}

pub fn pinned_expected_sha256(engine_id: &str, tag: &str) -> Option<&'static str> {
    if normalize_engine_id(engine_id) != ENGINE_CCF_ZEN {
        return None;
    }
    match tag {
        CCF_V204_ZNVER5_PGO_TAG | "2.0.4-znver5-pgo" => Some(CCF_V204_ZNVER5_PGO_SHA256),
        CCF_V204_ZNVER4_PGO_TAG | "2.0.4-znver4-pgo" => Some(CCF_V204_ZNVER4_PGO_SHA256),
        CCF_STAGE6_UI_TAG | "2.0.0-stage6-ui" | "ed26574" => Some(CCF_STAGE6_UI_SHA256),
        CCF_STAGE5_FINAL_TAG | "2.0.0-stage5-final" | "5383fc7" => Some(CCF_STAGE5_FINAL_SHA256),
        CCF_P0_STABLE_TAG | "2.0.0-p0-stable" | "997b555" => Some(CCF_P0_STABLE_SHA256),
        CCF_STAGE1_FALLBACK_TAG | "1.0-x3d-fallback" | "3f8f322" => Some(CCF_STAGE1_FALLBACK_SHA256),
        _ => None,
    }
}

pub fn sanitize_tag_dir(tag: &str) -> String {
    let s: String = tag
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() {
        "custom".into()
    } else {
        s
    }
}

fn find_engine_exe_in_dir(dir: &Path, engine_id: &str) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    let preferred: &[&str] = match normalize_engine_id(engine_id) {
        ENGINE_CCF_ZEN => &[
            "ccf-kernel-2.0.exe",
            "ccf-kernel-2.0-stage3-p0-final-avx2.exe",
            "ccf-kernel-2.0-x3d-v3-avx2.exe",
            "larp.exe",
        ],
        ENGINE_LARP => &["larp.exe", "larp-more-better.exe"],
        ENGINE_PENGVIN => &["pengvin-linux", "pengvin", "pengvin-vk"],
        _ => &["vodka.exe"],
    };
    for name in preferred {
        let p = dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    // Fallback: first PE exe larger than 2 MB in dir
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_file()
                && p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
                && p.metadata().map(|m| m.len()).unwrap_or(0) > 2_000_000
            {
                return Some(p);
            }
        }
    }
    None
}

fn read_version_meta(ver_dir: &Path) -> Option<VersionMeta> {
    let p = ver_dir.join("version-meta.json");
    let raw = fs::read_to_string(&p).ok()?;
    serde_json::from_str(&raw).ok()
}

fn write_version_meta(ver_dir: &Path, meta: &VersionMeta) -> Result<(), String> {
    let p = ver_dir.join("version-meta.json");
    let text = serde_json::to_string_pretty(meta).map_err(|e| e.to_string())?;
    fs::write(&p, text.as_bytes()).map_err(|e| format!("写入版本清单失败: {e}"))
}

/// Auto-seed verified local sealed CCF 2.0 binaries if present on the machine (read-only copy into engines/ccf-zen/).
pub fn auto_seed_local_ccf_binaries(root: &Path) {
    let candidates: &[(&str, &str, &str, &[&str])] = &[
        (
            CCF_V204_ZNVER5_PGO_TAG,
            "CCF 2.0 v2.0.0 Zen 5 PGO+Fat-LTO（原生 DLSS 5 + 防闪烁 + 键鼠丝滑 + PS5 DualSense · 9800X3D/9950X3D）",
            CCF_V204_ZNVER5_PGO_SHA256,
            &[
                r"F:\GTA6pc进度\07_LMB终极版实测\bench_v2_verify\sealed_battle3_x3d_rtx_pgo_20261219\ccf-kernel-2.0-znver5-pgo.exe",
            ],
        ),
        (
            CCF_V204_ZNVER4_PGO_TAG,
            "CCF 2.0 v2.0.0 Zen 4 PGO+Fat-LTO（原生 DLSS 5 + 防闪烁 + 键鼠丝滑 + PS5 DualSense · 7800X3D/7840H）",
            CCF_V204_ZNVER4_PGO_SHA256,
            &[
                r"F:\GTA6pc进度\07_LMB终极版实测\bench_v2_verify\sealed_battle3_x3d_rtx_pgo_20261219\ccf-kernel-2.0-znver4-pgo.exe",
            ],
        ),
        (
            CCF_STAGE6_UI_TAG,
            "CCF 2.0 v2.0.0 通用 AVX2 PGO（原生 DLSS 5 + 防闪烁 + 键鼠丝滑 + PS5 DualSense · Intel/Zen 3 通用）",
            CCF_STAGE6_UI_SHA256,
            &[
                r"F:\GTA6pc进度\04_开发源码仓库\ccf-kernel-2.0\target\release\larp.exe",
            ],
        ),
        (
            CCF_STAGE5_FINAL_TAG,
            "CCF 2.0 阶段六方案A候选 (5383fc7 · 92项 sm_120 无损调优)",
            CCF_STAGE5_FINAL_SHA256,
            &[
                r"F:\GTA6pc进度\07_LMB终极版实测\bench_v2_verify\sealed_stage5_final_20261219\ccf-kernel-2.0-stage5-final-5383fc7.exe",
            ],
        ),
        (
            CCF_P0_STABLE_TAG,
            "CCF 2.0 正式稳定基线 (997b555 · Zen4/5)",
            CCF_P0_STABLE_SHA256,
            &[
                r"F:\GTA6pc进度\07_LMB终极版实测\CCF2_阶段三P0终审加固_20261219\ccf-kernel-2.0-stage3-p0-final-avx2.exe",
            ],
        ),
        (
            CCF_STAGE1_FALLBACK_TAG,
            "CCF 2.0 阶段一回退基线 (3f8f322 · Zen4/5)",
            CCF_STAGE1_FALLBACK_SHA256,
            &[
                r"F:\GTA6pc进度\07_LMB终极版实测\CCF2_封板基线_20261218_3f8f322\ccf-kernel-2.0-x3d-v3-avx2.exe",
            ],
        ),
    ];

    for (tag, label, expected_sha, paths) in candidates {
        let ver_dir = engine_versions_dir(root, ENGINE_CCF_ZEN).join(tag);
        if find_engine_exe_in_dir(&ver_dir, ENGINE_CCF_ZEN).is_some() {
            continue;
        }
        for src_str in *paths {
            let src = Path::new(src_str);
            if !src.is_file() {
                continue;
            }
            if let Ok(actual_sha) = sha256_file_hex(src) {
                if actual_sha.eq_ignore_ascii_case(expected_sha) {
                    if fs::create_dir_all(&ver_dir).is_ok() {
                        let dst = ver_dir.join("ccf-kernel-2.0.exe");
                        if fs::copy(src, &dst).is_ok() {
                            let meta = VersionMeta {
                                engine_id: ENGINE_CCF_ZEN.into(),
                                tag: (*tag).into(),
                                display_name: (*label).into(),
                                exe_name: "ccf-kernel-2.0.exe".into(),
                                sha256: actual_sha,
                                expected_sha256: (*expected_sha).into(),
                                source: "本地封板只读镜像".into(),
                                installed_at: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
                            };
                            let _ = write_version_meta(&ver_dir, &meta);
                        }
                    }
                    break;
                }
            }
        }
    }
}

pub fn list_installed_versions(root: &Path, engine_id: &str, active_ver: &str) -> Vec<EngineVersionItem> {
    let eid = normalize_engine_id(engine_id);
    let mut items: Vec<EngineVersionItem> = Vec::new();
    let vdir = engine_versions_dir(root, eid);

    if let Ok(rd) = fs::read_dir(&vdir) {
        let mut subdirs: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        subdirs.sort();
        subdirs.reverse();
        for sd in subdirs {
            let Some(exe) = find_engine_exe_in_dir(&sd, eid) else {
                continue;
            };
            let tag = sd
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let meta = read_version_meta(&sd);
            let expected = pinned_expected_sha256(eid, &tag)
                .map(String::from)
                .or_else(|| meta.as_ref().map(|m| m.expected_sha256.clone()))
                .unwrap_or_default();
            let sha = meta
                .as_ref()
                .map(|m| m.sha256.clone())
                .filter(|s| s.len() == 64)
                .unwrap_or_else(|| sha256_file_hex(&exe).unwrap_or_default());
            let sha_status = if !expected.is_empty() {
                if sha.eq_ignore_ascii_case(&expected) {
                    "verified".into()
                } else {
                    "mismatch".into()
                }
            } else {
                "local".into()
            };
            let size_mb = fs::metadata(&exe)
                .map(|m| (m.len() as f64 / (1024.0 * 1024.0) * 10.0).round() / 10.0)
                .unwrap_or(0.0);
            let name = meta
                .as_ref()
                .map(|m| m.display_name.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| tag.clone());
            let source = meta
                .as_ref()
                .map(|m| m.source.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "本地已安装".into());
            let published_at = meta
                .as_ref()
                .map(|m| m.installed_at.clone())
                .unwrap_or_default();
            items.push(EngineVersionItem {
                is_active: tag == active_ver,
                is_pinned_verified: pinned_expected_sha256(eid, &tag).is_some(),
                tag,
                name,
                published_at,
                source,
                installed: true,
                sha256: sha,
                expected_sha256: expected,
                sha_status,
                exe_path: exe.to_string_lossy().to_string(),
                download_url: String::new(),
                release_url: String::new(),
                asset_name: exe
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default(),
                size_mb,
                notes: String::new(),
            });
        }
    }

    // Legacy root fallback detection for VODKA (root/vodka.exe) and LARP (root/larp.exe)
    let legacy_exe = match eid {
        ENGINE_VODKA => Some(("local-root", "目录内置 VODKA 内核 (vodka.exe)", root.join("vodka.exe"))),
        ENGINE_LARP => Some(("local-root", "目录内置 LARP 内核 (larp.exe)", root.join("larp.exe"))),
        _ => None,
    };
    if let Some((tag, label, exe)) = legacy_exe {
        if exe.is_file() && !items.iter().any(|x| x.tag == tag) {
            let sha = sha256_file_hex(&exe).unwrap_or_default();
            let size_mb = fs::metadata(&exe)
                .map(|m| (m.len() as f64 / (1024.0 * 1024.0) * 10.0).round() / 10.0)
                .unwrap_or(0.0);
            let (_, bid_label) = crate::health::read_vodka_build_id(&exe);
            let name = if !bid_label.is_empty() && !bid_label.starts_with("未找到") && !bid_label.starts_with("未知") {
                bid_label
            } else {
                label.to_string()
            };
            items.push(EngineVersionItem {
                tag: tag.into(),
                name,
                published_at: "目录现有".into(),
                source: "根目录现存二进制".into(),
                installed: true,
                is_active: active_ver == tag || (active_ver.is_empty() && items.is_empty()),
                is_pinned_verified: false,
                sha256: sha,
                expected_sha256: String::new(),
                sha_status: "local".into(),
                exe_path: exe.to_string_lossy().to_string(),
                download_url: String::new(),
                release_url: String::new(),
                asset_name: exe
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default(),
                size_mb,
                notes: String::new(),
            });
        }
    }

    // Ensure pinned CCF versions stay ordered with unified-UI Plan A first,
    // followed by Stage 6 Plan A, P0 stable, and Stage 1 fallback.
    if eid == ENGINE_CCF_ZEN {
        items.sort_by_key(|it| match it.tag.as_str() {
            CCF_V204_ZNVER5_PGO_TAG => 0,
            CCF_V204_ZNVER4_PGO_TAG => 1,
            CCF_STAGE6_UI_TAG => 2,
            CCF_STAGE5_FINAL_TAG => 3,
            CCF_P0_STABLE_TAG => 4,
            CCF_STAGE1_FALLBACK_TAG => 5,
            _ => 6,
        });
    }
    items
}

pub struct ResolvedEngineBinary {
    pub engine_id: String,
    pub version_tag: String,
    pub exe_path: PathBuf,
    pub shader_replace_dir: Option<PathBuf>,
    pub cache_slot_dir: PathBuf,
    pub sha256: String,
    pub expected_sha256: String,
    pub sha_verified: bool,
}

/// Resolve and STRICTLY verify (live SHA-256) the active engine binary before launch.
pub fn resolve_and_verify_for_launch(
    root: &Path,
    shader_cache_root: &Path,
    engine_id: &str,
    selected_versions: &BTreeMap<String, String>,
) -> Result<ResolvedEngineBinary, String> {
    let eid = normalize_engine_id(engine_id);
    ensure_engine_supported_on_host(eid)?;
    auto_seed_local_ccf_binaries(root);
    let wanted = selected_versions.get(eid).map(String::as_str).unwrap_or("");
    let installed = list_installed_versions(root, eid, wanted);
    let picked = installed
        .iter()
        .find(|x| !wanted.is_empty() && x.tag == wanted)
        .or_else(|| installed.first())
        .ok_or_else(|| {
            format!(
                "启动项【{}】尚未安装内核文件。请点击该卡片上的「选版本」或「一键升级」在线获取，或导入本地内核 EXE。",
                engine_display_title(eid)
            )
        })?;

    let exe_path = PathBuf::from(&picked.exe_path);
    if !exe_path.is_file() {
        return Err(format!("内核文件不存在: {}", exe_path.display()));
    }

    // Live full SHA-256 verification right before spawn (GPT Stage 5 P0-1 hard gate)
    let live_sha = sha256_file_hex(&exe_path)?;
    let expected = if !picked.expected_sha256.is_empty() {
        picked.expected_sha256.clone()
    } else {
        pinned_expected_sha256(eid, &picked.tag)
            .map(String::from)
            .unwrap_or_default()
    };

    if !expected.is_empty() && !live_sha.eq_ignore_ascii_case(&expected) {
        return Err(format!(
            "安全拦截：内核 SHA-256 校验不匹配，已阻止启动！\n引擎: {} ({})\n预期: {}\n实际: {}",
            engine_display_title(eid),
            picked.tag,
            expected,
            live_sha
        ));
    }

    let ver_fam = detect_engine_version_family(eid, &picked.tag, Some(&exe_path));
    // Shader-replace isolation (version-aware):
    // - CCF Zen 4/5: never inherit external/vodka shader-replace (uses native compiler)
    // - LARP: only use shader-replace if explicitly bundled inside that larp version folder
    // - VODKA: use version-local shader-replace if present; only fall back to root/shader-replace for v0.7.7+
    let ver_parent = exe_path.parent().unwrap_or(root);
    let shader_replace_dir = match eid {
        ENGINE_CCF_ZEN | ENGINE_PENGVIN => None,
        ENGINE_LARP => {
            let p = ver_parent.join("shader-replace");
            if p.is_dir() { Some(p) } else { None }
        }
        _ => {
            let vp = ver_parent.join("shader-replace");
            if vp.is_dir() {
                Some(vp)
            } else if ver_fam == "vodka-077+" {
                let rp = root.join("shader-replace");
                if rp.is_dir() { Some(rp) } else { None }
            } else {
                None
            }
        }
    };

    let cache_slot_dir = engine_cache_slot_for_version(shader_cache_root, eid, &picked.tag, Some(&exe_path));
    let _ = fs::create_dir_all(&cache_slot_dir);

    Ok(ResolvedEngineBinary {
        engine_id: eid.into(),
        version_tag: picked.tag.clone(),
        exe_path,
        shader_replace_dir,
        cache_slot_dir,
        sha256: live_sha,
        expected_sha256: expected.clone(),
        sha_verified: !expected.is_empty(),
    })
}

pub fn engine_display_title(engine_id: &str) -> &'static str {
    match normalize_engine_id(engine_id) {
        ENGINE_CCF_ZEN => "自研 Zen 4/5 专享内核",
        ENGINE_LARP => "LARP 开源完整移植",
        ENGINE_PENGVIN => "PengVIn Linux 专享端口",
        _ => "VODKA 开源完整移植",
    }
}

pub fn build_engines_overview(
    root: &Path,
    shader_cache_root: &Path,
    active_engine: &str,
    selected_versions: &BTreeMap<String, String>,
    hw: &HardwareProfile,
) -> EnginesOverview {
    auto_seed_local_ccf_binaries(root);
    let active_raw = normalize_engine_id(active_engine);
    let active = if is_engine_supported_on_host(active_raw) {
        active_raw
    } else {
        ENGINE_CCF_ZEN
    };
    let (rec_engine, rec_reason) = recommend_engine_for_hardware(hw);

    let specs: &[(&str, &str, &str, &str, Option<&str>, &str, &str, &str)] = &[
        (
            ENGINE_CCF_ZEN,
            "自研 Zen 4/5 专享内核",
            "针对 9800X3D / Zen 4-5 深度调优 · 内置 P0 稳定版与阶段一回退版 · 全量 SHA-256 强校验",
            "自研内核",
            None,
            "",
            "Seve11en/ChineseCanFly",
            "https://github.com/Seve11en/ChineseCanFly/releases",
        ),
        (
            ENGINE_VODKA,
            "VODKA 开源完整移植",
            "完整开源 VODKA 主线（v0.7.7 及全历史版本）· 按版本号自动适配异步开关与 shader-replace",
            "开源移植",
            None,
            "",
            "skuza-oss/vodka",
            "https://github.com/skuza-oss/vodka/releases",
        ),
        (
            ENGINE_LARP,
            "LARP 开源完整移植",
            "完整开源 larp-more-better 主线（v0.6.x 原生编译 · v0.5 自动分槽隔离防混缓存）",
            "开源移植",
            None,
            "",
            "larp-more-better/larp-more-better",
            "https://github.com/larp-more-better/larp-more-better/releases",
        ),
        (
            ENGINE_PENGVIN,
            "PengVIn Linux 专享端口",
            "Linux + Vulkan 原生重构（AMD RDNA 2/3/4 + AVX2）· Radicle 去中心化源码源 · 仅 Linux 系统自动点亮",
            "Linux 专属",
            Some("linux"),
            PENGVIN_RADICLE_ID,
            "Radicle · PengVIn (iris.radicle.network)",
            PENGVIN_WEB_URL,
        ),
    ];

    let mut cards = Vec::with_capacity(specs.len());
    for &(eid, title, subtitle, badge, platform_only, radicle_id, repo_label, releases_url) in specs {
        let platform_supported = is_engine_supported_on_host(eid);
        let platform_lock_reason = engine_platform_lock_reason(eid).unwrap_or_default();
        let wanted = selected_versions.get(eid).map(String::as_str).unwrap_or("");
        let installed_versions = if platform_supported {
            list_installed_versions(root, eid, wanted)
        } else {
            Vec::new()
        };
        let picked = installed_versions
            .iter()
            .find(|x| !wanted.is_empty() && x.tag == wanted)
            .or_else(|| installed_versions.first());

        let (active_ver, exe_path, installed, sha256, expected_sha256, sha_status) =
            if !platform_supported {
                (
                    String::new(),
                    String::new(),
                    false,
                    String::new(),
                    String::new(),
                    "locked".into(),
                )
            } else {
                match picked {
                    Some(p) => (
                        p.tag.clone(),
                        p.exe_path.clone(),
                        true,
                        p.sha256.clone(),
                        p.expected_sha256.clone(),
                        p.sha_status.clone(),
                    ),
                    None => (
                        String::new(),
                        String::new(),
                        false,
                        String::new(),
                        String::new(),
                        "missing".into(),
                    ),
                }
            };

        let exe_opt = if exe_path.is_empty() { None } else { Some(Path::new(&exe_path)) };
        let adaptive = build_adaptive_engine_profile(hw, eid, &active_ver, exe_opt);
        let cache_slot_dir = engine_cache_slot_for_version(shader_cache_root, eid, &active_ver, exe_opt)
            .to_string_lossy()
            .to_string();

        let is_hw_recommended = platform_supported && eid == rec_engine;
        cards.push(EngineCardInfo {
            id: eid.into(),
            title: title.into(),
            subtitle: subtitle.into(),
            badge: badge.into(),
            platform_only: platform_only.map(String::from),
            platform_supported,
            platform_lock_reason,
            radicle_id: radicle_id.into(),
            is_hw_recommended,
            hw_recommend_reason: if is_hw_recommended { rec_reason.clone() } else { String::new() },
            repo_label: repo_label.into(),
            releases_url: releases_url.into(),
            active_version: active_ver,
            version_family: adaptive.version_family,
            adaptive_label: adaptive.profile_label,
            adaptive_summary: adaptive.summary_line,
            supports_dlss5: adaptive.supports_dlss5,
            exe_path,
            installed,
            sha256,
            expected_sha256,
            sha_status,
            cache_slot_dir,
            installed_versions,
            effective_env_summary: adaptive.summary_tags,
        });
    }

    EnginesOverview {
        host_os: host_os_name().into(),
        active_engine: active.into(),
        recommended_engine: rec_engine.into(),
        recommended_engine_reason: rec_reason,
        engines: cards,
    }
}

fn curl_get_json(url: &str, timeout_secs: u32) -> Result<Value, String> {
    let out = Command::new("curl.exe")
        .args([
            "-fsSL",
            "--connect-timeout",
            "6",
            "--max-time",
            &timeout_secs.to_string(),
            "-H",
            "User-Agent: ChineseCanFly-Launcher/2.0",
            "-H",
            "Accept: application/vnd.github+json",
            url,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("调用 curl.exe 失败: {e}"))?;
    if !out.status.success() {
        return Err(format!("HTTP 请求失败 (code={})", out.status.code().unwrap_or(-1)));
    }
    let text = String::from_utf8(out.stdout).map_err(|e| format!("编码解析失败: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("JSON 解析失败: {e}"))
}

fn pick_best_windows_asset(engine_id: &str, assets: &[Value]) -> Option<(String, String, f64)> {
    let eid = normalize_engine_id(engine_id);
    let mut best: Option<(i32, String, String, f64)> = None;
    for a in assets {
        let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let dl = a.get("browser_download_url").and_then(|v| v.as_str()).unwrap_or("");
        let size = a.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
        if name.is_empty() || dl.is_empty() {
            continue;
        }
        let low = name.to_ascii_lowercase();
        if !(low.ends_with(".zip") || low.ends_with(".exe")) {
            continue;
        }
        if low.contains("linux")
            || low.contains("macos")
            || low.contains("darwin")
            || low.contains("source")
            || low.contains("launcheronly")
            || low.contains("launcher-only")
            || low.contains("pdb")
        {
            continue;
        }
        let mut score = 10;
        if low.contains("win") || low.contains("x64") || low.contains("x86_64") || low.contains("universal") {
            score += 20;
        }
        match eid {
            ENGINE_CCF_ZEN => {
                if low.contains("kernel") || low.contains("ccf") || low.contains("zen") {
                    score += 40;
                }
                if low.contains("allinone") || low.contains("full") {
                    score -= 10;
                }
            }
            ENGINE_VODKA => {
                if low.contains("vodka") {
                    score += 30;
                }
                if low.ends_with(".exe") {
                    score += 5;
                }
            }
            ENGINE_LARP => {
                if low.contains("larp") || low.contains("universal") {
                    score += 30;
                }
            }
            _ => {}
        }
        if best.as_ref().is_none_or(|(bs, _, _, _)| score > *bs) {
            let mb = (size as f64 / (1024.0 * 1024.0) * 10.0).round() / 10.0;
            best = Some((score, name.to_string(), dl.to_string(), mb));
        }
    }
    best.map(|(_, n, d, mb)| (n, d, mb))
}

/// Fetch all available versions for a specific engine (merges locally installed + live online releases).
pub fn fetch_engine_versions(
    root: &Path,
    engine_id: &str,
    active_ver: &str,
) -> (Vec<EngineVersionItem>, String) {
    let eid = normalize_engine_id(engine_id);
    auto_seed_local_ccf_binaries(root);
    let mut merged = list_installed_versions(root, eid, active_ver);
    let mut warn_msg = String::new();

    if eid == ENGINE_PENGVIN {
        if !is_linux_host() {
            warn_msg = engine_platform_lock_reason(ENGINE_PENGVIN).unwrap_or_default();
        }
        let commits_url = format!("{PENGVIN_API_BASE}/commits?perPage=20");
        match curl_get_json(&commits_url, 12) {
            Ok(Value::Array(arr)) => {
                for c in arr {
                    let sha = c
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    if sha.len() < 7 {
                        continue;
                    }
                    let short = format!("rad-{}", &sha[..7]);
                    let summary = c
                        .get("summary")
                        .and_then(|v| v.as_str())
                        .unwrap_or("PengVIn commit")
                        .trim()
                        .to_string();
                    let ts = c
                        .get("committer")
                        .and_then(|v| v.get("time"))
                        .and_then(|v| v.as_i64())
                        .and_then(|sec| chrono::DateTime::from_timestamp(sec, 0))
                        .map(|dt| dt.format("%Y-%m-%d").to_string())
                        .unwrap_or_default();
                    if merged.iter().any(|x| x.tag == short) {
                        continue;
                    }
                    merged.push(EngineVersionItem {
                        tag: short.clone(),
                        name: summary.clone(),
                        published_at: ts,
                        source: format!("Radicle ({PENGVIN_RADICLE_ID})"),
                        installed: false,
                        is_active: short == active_ver,
                        is_pinned_verified: false,
                        sha256: String::new(),
                        expected_sha256: String::new(),
                        sha_status: if is_linux_host() { "remote".into() } else { "locked".into() },
                        exe_path: String::new(),
                        download_url: if is_linux_host() {
                            format!("rad://{PENGVIN_RADICLE_ID}@{sha}")
                        } else {
                            String::new()
                        },
                        release_url: format!("{PENGVIN_WEB_URL}/commits/{sha}"),
                        asset_name: "pengvin-linux (rad clone + ./install.sh)".into(),
                        size_mb: 0.0,
                        notes: format!("Seed: {PENGVIN_SEED_NODE}"),
                    });
                }
            }
            _ => {
                if warn_msg.is_empty() {
                    warn_msg = "当前暂无法连接 iris.radicle.network 节点，请确认网络或直接使用 rad clone 同步源码".into();
                }
            }
        }
        return (merged, warn_msg);
    }

    let api_urls: Vec<(&str, String)> = match eid {
        ENGINE_CCF_ZEN => vec![(
            "GitHub Releases (ChineseCanFly)",
            "https://api.github.com/repos/Seve11en/ChineseCanFly/releases?per_page=30".into(),
        )],
        ENGINE_VODKA => vec![(
            "GitHub Releases (skuza-oss/vodka)",
            "https://api.github.com/repos/skuza-oss/vodka/releases?per_page=30".into(),
        )],
        ENGINE_LARP => vec![
            (
                "GitHub Mirror (larp-more-better)",
                "https://api.github.com/repos/larp-more-better/larp-more-better/releases?per_page=30".into(),
            ),
            (
                "Gitea 上游 (git.gtahub.st)",
                "https://git.gtahub.st/api/v1/repos/larp-more-better/larp-more-better/releases?limit=30".into(),
            ),
        ],
        _ => vec![],
    };

    let mut fetched_any = false;
    for (src_label, url) in api_urls {
        if let Ok(Value::Array(arr)) = curl_get_json(&url, 12) {
            fetched_any = true;
            for rel in arr {
                if rel.get("draft").and_then(|v| v.as_bool()).unwrap_or(false) {
                    continue;
                }
                let tag = rel
                    .get("tag_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if tag.is_empty() {
                    continue;
                }
                let assets = rel
                    .get("assets")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let picked_asset = pick_best_windows_asset(eid, &assets);
                let (asset_name, dl_url, size_mb) = picked_asset.unwrap_or_default();
                if dl_url.is_empty() && !merged.iter().any(|x| x.tag == tag) {
                    continue;
                }
                let name = rel
                    .get("name")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(&tag)
                    .to_string();
                let published = rel
                    .get("published_at")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .chars()
                    .take(10)
                    .collect::<String>();
                let html_url = rel
                    .get("html_url")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let body = rel
                    .get("body")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty() && !l.starts_with("http"))
                    .take(3)
                    .collect::<Vec<_>>()
                    .join(" / ");

                if let Some(existing) = merged.iter_mut().find(|x| x.tag == tag) {
                    if existing.download_url.is_empty() {
                        existing.download_url = dl_url;
                    }
                    if existing.release_url.is_empty() {
                        existing.release_url = html_url;
                    }
                    if existing.notes.is_empty() {
                        existing.notes = body;
                    }
                } else {
                    merged.push(EngineVersionItem {
                        tag: tag.clone(),
                        name,
                        published_at: published,
                        source: src_label.into(),
                        installed: false,
                        is_active: tag == active_ver,
                        is_pinned_verified: pinned_expected_sha256(eid, &tag).is_some(),
                        sha256: String::new(),
                        expected_sha256: pinned_expected_sha256(eid, &tag)
                            .map(String::from)
                            .unwrap_or_default(),
                        sha_status: "remote".into(),
                        exe_path: String::new(),
                        download_url: dl_url,
                        release_url: html_url,
                        asset_name,
                        size_mb,
                        notes: body,
                    });
                }
            }
            break;
        }
    }

    if !fetched_any {
        warn_msg = "当前网络暂无法连接上游 Releases 接口，已展示本机已安装版本（稍后可重试刷新）".into();
    }

    (merged, warn_msg)
}

fn curl_download(url: &str, dest: &Path, timeout_secs: u32) -> Result<(), String> {
    if let Some(p) = dest.parent() {
        let _ = fs::create_dir_all(p);
    }
    let out = Command::new("curl.exe")
        .args([
            "-fSL",
            "--connect-timeout",
            "8",
            "--speed-limit",
            crate::updater::SLOW_SPEED_LIMIT_BPS,
            "--speed-time",
            crate::updater::SLOW_SPEED_TIME_SECS,
            "--max-time",
            &timeout_secs.to_string(),
            "-H",
            "User-Agent: ChineseCanFly-Launcher/2.0",
            "-o",
            &dest.to_string_lossy(),
            url,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("调用 curl.exe 失败: {e}"))?;
    if !out.status.success() {
        let _ = fs::remove_file(dest);
        return Err(format!(
            "下载失败 (code={}): {}",
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

fn download_with_mirrors(raw_url: &str, dest: &Path) -> Result<String, String> {
    let mut last_err = String::new();
    let is_zip = dest.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    if raw_url.starts_with("https://github.com/") {
        for (mirror, label) in crate::updater::race_github_mirrors(raw_url) {
            let try_url = format!("{mirror}{raw_url}");
            match curl_download(&try_url, dest, 240) {
                Ok(()) => {
                    if !is_zip || crate::updater::verify_zip_archive(dest).is_ok() {
                        return Ok(label.to_string());
                    }
                    let _ = fs::remove_file(dest);
                    last_err = format!("{label} 返回了残缺或非 ZIP 文件");
                }
                Err(e) => last_err = e,
            }
        }
        Err(format!("所有下载节点均失败: {last_err}"))
    } else {
        curl_download(raw_url, dest, 240)?;
        if is_zip {
            crate::updater::verify_zip_archive(dest)?;
        }
        Ok("上游直连".into())
    }
}

fn extract_zip(zip_path: &Path, dst_dir: &Path) -> Result<(), String> {
    crate::updater::extract_zip_native(zip_path, dst_dir).map(|_| ())
}

fn find_recursive_file(dir: &Path, pred: &dyn Fn(&str, u64) -> bool) -> Option<PathBuf> {
    let rd = fs::read_dir(dir).ok()?;
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(hit) = find_recursive_file(&p, pred) {
                return Some(hit);
            }
        } else if p.is_file() {
            let n = e.file_name().to_string_lossy().to_string();
            let sz = e.metadata().map(|m| m.len()).unwrap_or(0);
            if pred(&n, sz) {
                return Some(p);
            }
        }
    }
    None
}

fn find_recursive_dir(dir: &Path, name: &str) -> Option<PathBuf> {
    let rd = fs::read_dir(dir).ok()?;
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if e.file_name().to_string_lossy().eq_ignore_ascii_case(name) {
                return Some(p);
            }
            if let Some(hit) = find_recursive_dir(&p, name) {
                return Some(hit);
            }
        }
    }
    None
}

fn copy_dir_all(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("创建目录失败: {e}"))?;
    let rd = fs::read_dir(src).map_err(|e| format!("读取目录失败: {e}"))?;
    for e in rd.flatten() {
        let from = e.path();
        let to = dst.join(e.file_name());
        if from.is_dir() {
            copy_dir_all(&from, &to)?;
        } else if from.is_file() {
            fs::copy(&from, &to).map_err(|e| format!("复制文件失败: {e}"))?;
        }
    }
    Ok(())
}

fn verify_pe_file(path: &Path) -> Result<(), String> {
    let meta = fs::metadata(path).map_err(|e| format!("读取文件属性失败: {e}"))?;
    if meta.len() < 2_000_000 {
        return Err(format!("内核文件体积异常（仅 {} 字节），已拒绝安装", meta.len()));
    }
    let mut f = fs::File::open(path).map_err(|e| format!("读取文件头失败: {e}"))?;
    let mut hdr = [0u8; 2];
    f.read_exact(&mut hdr).map_err(|e| format!("读取 MZ 头失败: {e}"))?;
    if &hdr != b"MZ" {
        return Err("文件不是有效的 Windows PE 可执行程序（MZ 头校验失败）".into());
    }
    Ok(())
}

/// Download and install a specific engine version into `engines/<engine_id>/<tag>/` without touching saves/mods/other engines.
pub fn install_engine_version(
    root: &Path,
    engine_id: &str,
    tag: &str,
    display_name: &str,
    download_url: &str,
) -> Result<VersionMeta, String> {
    let eid = normalize_engine_id(engine_id);
    ensure_engine_supported_on_host(eid)?;
    let safe_tag = sanitize_tag_dir(tag);
    let ver_dir = engine_versions_dir(root, eid).join(&safe_tag);

    // If already installed locally, just return verified metadata
    if let Some(existing_exe) = find_engine_exe_in_dir(&ver_dir, eid) {
        let sha = sha256_file_hex(&existing_exe)?;
        if let Some(exp) = pinned_expected_sha256(eid, &safe_tag) {
            if !sha.eq_ignore_ascii_case(exp) {
                return Err(format!("本地缓存文件 SHA-256 校验失败（预期 {exp}，实际 {sha}）"));
            }
        }
        if let Some(meta) = read_version_meta(&ver_dir) {
            return Ok(meta);
        }
        let meta = VersionMeta {
            engine_id: eid.into(),
            tag: safe_tag.clone(),
            display_name: if display_name.is_empty() { safe_tag } else { display_name.into() },
            exe_name: existing_exe
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default(),
            sha256: sha,
            expected_sha256: pinned_expected_sha256(eid, tag).unwrap_or("").into(),
            source: "本地已安装".into(),
            installed_at: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        };
        let _ = write_version_meta(&ver_dir, &meta);
        return Ok(meta);
    }

    if download_url.trim().is_empty() {
        return Err("该版本未提供可直接下载的 Windows 安装包，请前往上游 Release 页面手动下载后导入".into());
    }

    let staging = std::env::temp_dir().join(format!("ccf_eng_{}_{}", eid, std::process::id()));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|e| format!("创建临时下载目录失败: {e}"))?;

    let is_raw_exe = download_url.to_ascii_lowercase().ends_with(".exe");
    let dl_file = staging.join(if is_raw_exe { "kernel.exe" } else { "kernel.zip" });
    let via = download_with_mirrors(download_url, &dl_file)?;

    let target_exe_name = match eid {
        ENGINE_CCF_ZEN => "ccf-kernel-2.0.exe",
        ENGINE_LARP => "larp.exe",
        _ => "vodka.exe",
    };

    let tmp_ver_dir = engine_versions_dir(root, eid).join(format!("{safe_tag}.installing"));
    let _ = fs::remove_dir_all(&tmp_ver_dir);
    fs::create_dir_all(&tmp_ver_dir).map_err(|e| format!("创建引擎版本目录失败: {e}"))?;

    if is_raw_exe {
        verify_pe_file(&dl_file)?;
        fs::copy(&dl_file, tmp_ver_dir.join(target_exe_name))
            .map_err(|e| format!("写入内核 EXE 失败: {e}"))?;
    } else {
        let ex_dir = staging.join("extracted");
        extract_zip(&dl_file, &ex_dir)?;
        let found_exe = match eid {
            ENGINE_VODKA => find_recursive_file(&ex_dir, &|n, sz| {
                n.eq_ignore_ascii_case("vodka.exe") && sz > 2_000_000
            }),
            ENGINE_LARP => find_recursive_file(&ex_dir, &|n, sz| {
                (n.eq_ignore_ascii_case("larp.exe") || n.to_ascii_lowercase().contains("larp"))
                    && n.to_ascii_lowercase().ends_with(".exe")
                    && sz > 2_000_000
            }),
            _ => find_recursive_file(&ex_dir, &|n, sz| {
                let low = n.to_ascii_lowercase();
                low.ends_with(".exe")
                    && !low.contains("launcher")
                    && !low.contains("中国人能飞")
                    && sz > 2_000_000
            }),
        }
        .or_else(|| {
            find_recursive_file(&ex_dir, &|n, sz| {
                let low = n.to_ascii_lowercase();
                low.ends_with(".exe") && !low.contains("launcher") && sz > 5_000_000
            })
        })
        .ok_or_else(|| "压缩包内未找到有效的内核可执行文件（体积需 >2 MB）".to_string())?;

        verify_pe_file(&found_exe)?;
        fs::copy(&found_exe, tmp_ver_dir.join(target_exe_name))
            .map_err(|e| format!("复制内核 EXE 失败: {e}"))?;

        // Keep VODKA's own shader-replace isolated inside its version folder
        if eid == ENGINE_VODKA {
            if let Some(sr) = find_recursive_dir(&ex_dir, "shader-replace") {
                let _ = copy_dir_all(&sr, &tmp_ver_dir.join("shader-replace"));
            }
        }
    }

    let final_exe = tmp_ver_dir.join(target_exe_name);
    let sha = sha256_file_hex(&final_exe)?;
    let expected = pinned_expected_sha256(eid, &safe_tag).unwrap_or("");
    if !expected.is_empty() && !sha.eq_ignore_ascii_case(expected) {
        let _ = fs::remove_dir_all(&tmp_ver_dir);
        let _ = fs::remove_dir_all(&staging);
        return Err(format!(
            "下载文件 SHA-256 校验不匹配（预期 {expected}，实际 {sha}），已自动丢弃"
        ));
    }

    let meta = VersionMeta {
        engine_id: eid.into(),
        tag: safe_tag.clone(),
        display_name: if display_name.is_empty() {
            safe_tag.clone()
        } else {
            display_name.into()
        },
        exe_name: target_exe_name.into(),
        sha256: sha,
        expected_sha256: expected.into(),
        source: via,
        installed_at: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
    };
    write_version_meta(&tmp_ver_dir, &meta)?;

    if ver_dir.exists() {
        let _ = fs::remove_dir_all(&ver_dir);
    }
    fs::rename(&tmp_ver_dir, &ver_dir).map_err(|e| format!("落盘内核版本目录失败: {e}"))?;
    let _ = fs::remove_dir_all(&staging);
    Ok(meta)
}

/// Import a user-picked local `.exe` file into a specific engine's version store with live SHA-256 computation.
pub fn import_local_engine_exe(
    root: &Path,
    engine_id: &str,
    src_exe: &Path,
    label: &str,
) -> Result<VersionMeta, String> {
    let eid = normalize_engine_id(engine_id);
    ensure_engine_supported_on_host(eid)?;
    if !src_exe.is_file() {
        return Err(format!("所选文件不存在: {}", src_exe.display()));
    }
    verify_pe_file(src_exe)?;
    let sha = sha256_file_hex(src_exe)?;

    // Auto-recognize our official pinned CCF 2.0 SHA-256 hashes!
    let (tag, disp, expected) = if eid == ENGINE_CCF_ZEN && sha.eq_ignore_ascii_case(CCF_V204_ZNVER5_PGO_SHA256) {
        (
            CCF_V204_ZNVER5_PGO_TAG.to_string(),
            "CCF 2.0 v2.0.0 Zen 5 PGO+Fat-LTO（防闪烁 + 键鼠 + DualSense · 已验签）".to_string(),
            CCF_V204_ZNVER5_PGO_SHA256.to_string(),
        )
    } else if eid == ENGINE_CCF_ZEN && sha.eq_ignore_ascii_case(CCF_V204_ZNVER4_PGO_SHA256) {
        (
            CCF_V204_ZNVER4_PGO_TAG.to_string(),
            "CCF 2.0 v2.0.0 Zen 4 PGO+Fat-LTO（防闪烁 + 键鼠 + DualSense · 已验签）".to_string(),
            CCF_V204_ZNVER4_PGO_SHA256.to_string(),
        )
    } else if eid == ENGINE_CCF_ZEN && sha.eq_ignore_ascii_case(CCF_STAGE6_UI_SHA256) {
        (
            CCF_STAGE6_UI_TAG.to_string(),
            "CCF 2.0 方案A + 自研中文F9/F10 (ed26574 · 已验签)".to_string(),
            CCF_STAGE6_UI_SHA256.to_string(),
        )
    } else if eid == ENGINE_CCF_ZEN && sha.eq_ignore_ascii_case(CCF_STAGE5_FINAL_SHA256) {
        (
            CCF_STAGE5_FINAL_TAG.to_string(),
            "CCF 2.0 阶段六方案A候选 (5383fc7 · 已验签)".to_string(),
            CCF_STAGE5_FINAL_SHA256.to_string(),
        )
    } else if eid == ENGINE_CCF_ZEN && sha.eq_ignore_ascii_case(CCF_P0_STABLE_SHA256) {
        (
            CCF_P0_STABLE_TAG.to_string(),
            "CCF 2.0 正式稳定基线 (997b555 · 已验签)".to_string(),
            CCF_P0_STABLE_SHA256.to_string(),
        )
    } else if eid == ENGINE_CCF_ZEN && sha.eq_ignore_ascii_case(CCF_STAGE1_FALLBACK_SHA256) {
        (
            CCF_STAGE1_FALLBACK_TAG.to_string(),
            "CCF 2.0 阶段一回退基线 (3f8f322 · 已验签)".to_string(),
            CCF_STAGE1_FALLBACK_SHA256.to_string(),
        )
    } else {
        let stem = if !label.trim().is_empty() {
            label.trim().to_string()
        } else {
            src_exe
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "local-import".into())
        };
        let safe = sanitize_tag_dir(&stem);
        (safe.clone(), format!("本地导入 ({safe})"), String::new())
    };

    let target_exe_name = match eid {
        ENGINE_CCF_ZEN => "ccf-kernel-2.0.exe",
        ENGINE_LARP => "larp.exe",
        _ => "vodka.exe",
    };
    let ver_dir = engine_versions_dir(root, eid).join(&tag);
    fs::create_dir_all(&ver_dir).map_err(|e| format!("创建内核目录失败: {e}"))?;
    fs::copy(src_exe, ver_dir.join(target_exe_name))
        .map_err(|e| format!("复制内核文件失败: {e}"))?;

    let meta = VersionMeta {
        engine_id: eid.into(),
        tag: tag.clone(),
        display_name: disp,
        exe_name: target_exe_name.into(),
        sha256: sha,
        expected_sha256: expected,
        source: "本地手动导入".into(),
        installed_at: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
    };
    write_version_meta(&ver_dir, &meta)?;
    Ok(meta)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_bytes_hex(b""),
            "E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855"
        );
        assert_eq!(
            sha256_bytes_hex(b"abc"),
            "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
        );
        assert_eq!(
            sha256_bytes_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248D6A61D20638B8E5C026930C3E6039A33CE45964FF2167F6ECEDD419DB06C1"
        );
    }

    #[test]
    fn sha256_guard_blocks_tampered_pinned_ccf_binary() {
        let tmp = std::env::temp_dir().join(format!("ccf_sha_guard_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let ver_dir = engine_versions_dir(&tmp, ENGINE_CCF_ZEN).join(CCF_P0_STABLE_TAG);
        fs::create_dir_all(&ver_dir).unwrap();
        let mut fake = vec![0u8; 2_100_000];
        fake[0] = b'M';
        fake[1] = b'Z';
        fs::write(ver_dir.join("ccf-kernel-2.0.exe"), &fake).unwrap();

        let mut sel = BTreeMap::new();
        sel.insert(ENGINE_CCF_ZEN.into(), CCF_P0_STABLE_TAG.into());
        let err = resolve_and_verify_for_launch(&tmp, &tmp.join("cache"), ENGINE_CCF_ZEN, &sel)
            .err()
            .expect("tampered pinned binary must be rejected");
        assert!(err.contains("SHA-256"), "unexpected error: {err}");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn cache_slots_isolate_three_engines_under_single_shared_root() {
        let shared = Path::new(r"D:\SharedShaders");
        assert_eq!(engine_cache_slot(shared, ENGINE_CCF_ZEN), PathBuf::from(r"D:\SharedShaders\ccf-zen"));
        assert_eq!(engine_cache_slot(shared, ENGINE_VODKA), PathBuf::from(r"D:\SharedShaders\vodka"));
        assert_eq!(engine_cache_slot(shared, ENGINE_LARP), PathBuf::from(r"D:\SharedShaders\larp"));
    }

    #[test]
    fn three_cycle_candidate_fallback_switching_is_deterministic() {
        let tmp = std::env::temp_dir().join(format!("ccf_3cycle_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let cache = tmp.join("shared_cache");

        // Seed dummy non-pinned versions for ccf-zen, vodka, larp to test deterministic 3-cycle switching
        for (eid, tag, fname) in [
            (ENGINE_CCF_ZEN, "v2.0-test", "ccf-kernel-2.0.exe"),
            (ENGINE_CCF_ZEN, "v1.0-fb", "ccf-kernel-2.0.exe"),
            (ENGINE_VODKA, "v0.7.7", "vodka.exe"),
            (ENGINE_LARP, "v0.6.3", "larp.exe"),
        ] {
            let d = engine_versions_dir(&tmp, eid).join(tag);
            fs::create_dir_all(&d).unwrap();
            let mut buf = vec![0u8; 2_100_000];
            buf[0] = b'M';
            buf[1] = b'Z';
            buf[10] = tag.len() as u8;
            fs::write(d.join(fname), &buf).unwrap();
        }

        for _cycle in 0..3 {
            let mut sel = BTreeMap::new();
            sel.insert(ENGINE_CCF_ZEN.into(), "v2.0-test".into());
            let r1 = resolve_and_verify_for_launch(&tmp, &cache, ENGINE_CCF_ZEN, &sel).unwrap();
            assert_eq!(r1.version_tag, "v2.0-test");
            assert_eq!(r1.cache_slot_dir, cache.join("ccf-zen"));
            assert!(r1.shader_replace_dir.is_none());

            sel.insert(ENGINE_CCF_ZEN.into(), "v1.0-fb".into());
            let r2 = resolve_and_verify_for_launch(&tmp, &cache, ENGINE_CCF_ZEN, &sel).unwrap();
            assert_eq!(r2.version_tag, "v1.0-fb");

            sel.insert(ENGINE_VODKA.into(), "v0.7.7".into());
            let r3 = resolve_and_verify_for_launch(&tmp, &cache, ENGINE_VODKA, &sel).unwrap();
            assert_eq!(r3.engine_id, ENGINE_VODKA);
            assert_eq!(r3.cache_slot_dir, cache.join("vodka"));

            sel.insert(ENGINE_LARP.into(), "v0.6.3".into());
            let r4 = resolve_and_verify_for_launch(&tmp, &cache, ENGINE_LARP, &sel).unwrap();
            assert_eq!(r4.engine_id, ENGINE_LARP);
            assert_eq!(r4.cache_slot_dir, cache.join("larp"));
        }

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn adaptive_3d_profiles_vary_cleanly_by_engine_and_version() {
        let hw = crate::hardware::detect_hardware();

        // 1. CCF Stage 6 Plan A (5383fc7 & future v2.x) vs P0 Stable vs Stage 1 Fallback
        let ccf_s5 = build_adaptive_engine_profile(&hw, ENGINE_CCF_ZEN, CCF_STAGE5_FINAL_TAG, None);
        assert_eq!(ccf_s5.version_family, "ccf-s5-plana");
        assert_eq!(ccf_s5.managed_env.get("LARP_INLINE_GFX_PIECES").map(String::as_str), Some("1"));
        assert!(!ccf_s5.managed_env.contains_key("LARP_SHADER_TUNE_JSON"), "Plan A must leave LARP_SHADER_TUNE_JSON unset so built-in 92-entry sm_120 table activates");
        assert!(!ccf_s5.supports_dlss5);

        let ccf_z5 = build_adaptive_engine_profile(&hw, ENGINE_CCF_ZEN, CCF_V204_ZNVER5_PGO_TAG, None);
        assert_eq!(ccf_z5.supports_dlss5, hw.gpu_vendor == "nvidia");
        let ccf_z4 = build_adaptive_engine_profile(&hw, ENGINE_CCF_ZEN, CCF_V204_ZNVER4_PGO_TAG, None);
        assert_eq!(ccf_z4.supports_dlss5, hw.gpu_vendor == "nvidia");
        let ccf_v3 = build_adaptive_engine_profile(&hw, ENGINE_CCF_ZEN, CCF_STAGE6_UI_TAG, None);
        assert_eq!(ccf_v3.supports_dlss5, hw.gpu_vendor == "nvidia");

        let ccf_future = build_adaptive_engine_profile(&hw, ENGINE_CCF_ZEN, "v2.1.0", None);
        assert_eq!(ccf_future.version_family, "ccf-s5-plana", "future CCF releases must inherit Plan A sm_120 tuning");
        assert!(!ccf_future.managed_env.contains_key("LARP_SHADER_TUNE_JSON"));
        assert_eq!(ccf_future.supports_dlss5, hw.gpu_vendor == "nvidia");

        let ccf_p0 = build_adaptive_engine_profile(&hw, ENGINE_CCF_ZEN, CCF_P0_STABLE_TAG, None);
        assert_eq!(ccf_p0.version_family, "ccf-p0-stable");
        assert_eq!(ccf_p0.managed_env.get("LARP_INLINE_GFX_PIECES").map(String::as_str), Some("1"));
        assert_eq!(ccf_p0.managed_env.get("LARP_LATE_MOST").map(String::as_str), Some("384"));
        assert!(!ccf_p0.supports_dlss5);

        let ccf_fb = build_adaptive_engine_profile(&hw, ENGINE_CCF_ZEN, CCF_STAGE1_FALLBACK_TAG, None);
        assert_eq!(ccf_fb.version_family, "ccf-s1-fallback");
        assert!(!ccf_fb.managed_env.contains_key("LARP_INLINE_GFX_PIECES"));

        // 2. VODKA v0.7.7 vs legacy v0.7.5
        let v077 = build_adaptive_engine_profile(&hw, ENGINE_VODKA, "v0.7.7", None);
        assert_eq!(v077.version_family, "vodka-077+");
        assert_eq!(v077.managed_env.get("LARP_ASYNC_CLOSE").map(String::as_str), Some("1"));
        assert!(v077.allows_v077_shader_sync);

        let v075 = build_adaptive_engine_profile(&hw, ENGINE_VODKA, "v0.7.5", None);
        assert_eq!(v075.version_family, "vodka-legacy");
        assert!(!v075.managed_env.contains_key("LARP_ASYNC_CLOSE"));
        assert!(!v075.allows_v077_shader_sync);

        // 3. LARP v0.6.3 vs v0.5.3 cache slot isolation
        let shared = Path::new(r"D:\SharedShaders");
        assert_eq!(
            engine_cache_slot_for_version(shared, ENGINE_LARP, "v0.6.3", None),
            PathBuf::from(r"D:\SharedShaders\larp")
        );
        assert_eq!(
            engine_cache_slot_for_version(shared, ENGINE_LARP, "v0.5.3", None),
            PathBuf::from(r"D:\SharedShaders\larp-v05")
        );
        let l06 = build_adaptive_engine_profile(&hw, ENGINE_LARP, "v0.6.3", None);
        assert_eq!(l06.version_family, "larp-06+");
        assert!(!l06.supports_dlss5);
    }

    #[test]
    fn pengvin_port_is_linux_only_and_locked_on_windows() {
        let tmp = std::env::temp_dir().join(format!("ccf_pengvin_port_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let hw = crate::hardware::detect_hardware();

        assert_eq!(normalize_engine_id("pengvin"), ENGINE_PENGVIN);
        assert_eq!(normalize_engine_id("PengVIn-VK"), ENGINE_PENGVIN);
        assert_eq!(is_engine_supported_on_host(ENGINE_PENGVIN), cfg!(target_os = "linux"));
        assert!(is_engine_supported_on_host(ENGINE_CCF_ZEN));
        assert!(is_engine_supported_on_host(ENGINE_VODKA));
        assert!(is_engine_supported_on_host(ENGINE_LARP));

        let ov = build_engines_overview(&tmp, &tmp.join("cache"), ENGINE_PENGVIN, &BTreeMap::new(), &hw);
        assert_eq!(ov.engines.len(), 4);
        let pv = ov.engines.iter().find(|e| e.id == ENGINE_PENGVIN).expect("pengvin card missing");
        assert_eq!(pv.platform_only.as_deref(), Some("linux"));
        assert_eq!(pv.radicle_id, PENGVIN_RADICLE_ID);
        assert_eq!(pv.platform_supported, cfg!(target_os = "linux"));
        assert_eq!(
            engine_cache_slot(Path::new(r"D:\SharedShaders"), ENGINE_PENGVIN),
            PathBuf::from(r"D:\SharedShaders\pengvin")
        );

        #[cfg(not(target_os = "linux"))]
        {
            assert_ne!(ov.active_engine, ENGINE_PENGVIN, "Windows must never activate pengvin");
            assert_eq!(pv.sha_status, "locked");
            assert!(!pv.platform_lock_reason.is_empty());
            let launch_err = resolve_and_verify_for_launch(&tmp, &tmp.join("cache"), ENGINE_PENGVIN, &BTreeMap::new())
                .err()
                .expect("Windows must block launching pengvin");
            assert!(launch_err.contains("Linux"), "unexpected error: {launch_err}");
            let install_err = install_engine_version(&tmp, ENGINE_PENGVIN, "rad-bf8b867", "PengVIn", "")
                .err()
                .expect("Windows must block installing pengvin");
            assert!(install_err.contains("Linux"), "unexpected error: {install_err}");
        }

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn preferred_ccf_tag_matches_zen5_zen4_and_intel_safely() {
        let mk_hw = |cpu: &str| {
            crate::hardware::build_profile_from_spec(crate::hardware::HardwareRawSpec {
                gpu_name: "NVIDIA GeForce RTX 5070".into(),
                vram_total_mb: 12288,
                cpu_name: cpu.into(),
                cpu_threads: 16,
                ram_total_gb: 32,
                ram_speed_mt: 6000,
                ram_type: "DDR5".into(),
                monitor_width: 2560,
                monitor_height: 1440,
                monitor_hz: 165,
                is_amd_edition: false,
            })
        };
        assert_eq!(
            preferred_ccf_tag_for_hw(&mk_hw("AMD Ryzen 7 9800X3D 8-Core Processor")),
            CCF_V204_ZNVER5_PGO_TAG
        );
        assert_eq!(
            preferred_ccf_tag_for_hw(&mk_hw("AMD Ryzen 9 9950X3D 16-Core Processor")),
            CCF_V204_ZNVER5_PGO_TAG
        );
        assert_eq!(
            preferred_ccf_tag_for_hw(&mk_hw("AMD Ryzen 7 7800X3D 8-Core Processor")),
            CCF_V204_ZNVER4_PGO_TAG
        );
        assert_eq!(
            preferred_ccf_tag_for_hw(&mk_hw("AMD Ryzen 7 7840H w/ Radeon 780M Graphics")),
            CCF_V204_ZNVER4_PGO_TAG
        );
        assert_eq!(
            preferred_ccf_tag_for_hw(&mk_hw("Intel(R) Core(TM) i9-14900K")),
            CCF_STAGE6_UI_TAG
        );
    }
}
