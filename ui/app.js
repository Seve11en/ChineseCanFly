// Vice Turbo Launcher — Frontend Controller (Pure ES6, Zero Dependencies)
(() => {
let reqSeq = 1;
const pending = new Map();

function invoke(cmd, args = {}) {
  return new Promise((resolve, reject) => {
    const id = reqSeq++;
    pending.set(id, { resolve, reject });
    window.ipc.postMessage(JSON.stringify({ id, cmd, args }));
  });
}

window.__viceResolve = (resp) => {
  const entry = pending.get(resp.id);
  if (!entry) return;
  pending.delete(resp.id);
  if (resp.ok) entry.resolve(resp.data);
  else entry.reject(new Error(resp.error || "操作失败"));
};

const appState = {
  state: null,
  hardware: null,
  sessions: [],
  running: false,
  buildLabel: "",
  buildId: "",
  swapCfg: null,
  bindingsCfg: null,
  listeningKey: null,
};

const ENV_META = [
  { key: "LARP_RECORD_PRIORITY", title: "渲染录制提权（LARP_RECORD_PRIORITY）", safe: true, tag: "A卡防卡顿推荐", desc: "渲染录制阶段临时提升线程优先级，减少 A 卡与多核处理器上的绘制等待卡顿。" },
  { key: "LARP_AMD_GLASS_PREPASS", title: "AMD 玻璃预通道开关（LARP_AMD_GLASS_PREPASS）", safe: true, tag: "A卡防卡死", desc: "留空即按 A 卡型号自动跳过易致卡死的玻璃预通道（仅排障时手动强开）。" },
  { key: "LARP_HOST_FLOAT", title: "原生快速浮点（LARP_HOST_FLOAT）", safe: true, amdHide: true, tag: "进阶·默认关", desc: "英伟达原生浮点快速指令（高配新驱动可提帧；若遇 Device Removed 请关闭）。" },
  { key: "LARP_SUN_TILE_PACK", title: "太阳阴影紧包（LARP_SUN_TILE_PACK）", safe: true, tag: "进阶·默认关", desc: "紧凑打包太阳阴影分块标志位，减少显存带宽占用（实验项，默认关）。" },
  { key: "VODKA_BATCH_DETILE", title: "贴图批量解块（VODKA_BATCH_DETILE）", safe: true, tag: "进阶·默认关", desc: "批量化贴图去瓦片化波次，缓解高速开车卡顿（部分驱动易触发 TDR，默认关）。" },
  { key: "VODKA_SCOPED_BARRIERS", title: "精准管线屏障（VODKA_SCOPED_BARRIERS）", safe: true, tag: "进阶·默认关", desc: "收窄管线屏障作用域提帧（部分显卡/老驱动易引发 Device Removed，默认关）。" },
  { key: "LARP_TEXTURE_AT_CACHE", title: "贴图查表缓存（LARP_TEXTURE_AT_CACHE）", safe: true, tag: "进阶·默认关", desc: "录制线程缓存近期贴图查表结果，降低高绘制量场景处理器耗时。" },
  { key: "LARP_UPLOAD_TAILS", title: "上传尾区复用（LARP_UPLOAD_TAILS）", safe: true, tag: "进阶·默认关", desc: "复用上传缓冲区尾部空闲空间，减少临时内存堆分配。" },
  { key: "LARP_STRIPED_SWEEP", title: "分片清理加速（LARP_STRIPED_SWEEP）", safe: true, tag: "进阶·默认关", desc: "分片执行描述符清理，平滑高负载帧间尖峰。" },
  { key: "LARP_SHADOW_PAD_ELIDE", title: "阴影冗余消除（LARP_SHADOW_PAD_ELIDE）", safe: true, tag: "进阶·默认关", desc: "消除冗余阴影缓冲区对齐填充拷贝（实验项，默认关）。" },
  { key: "LARP_SHARPEN_RCAS_TILE", title: "共享内存锐化（LARP_SHARPEN_RCAS_TILE）", safe: true, tag: "进阶·默认关", desc: "开启共享内存分块锐化（配合超分锐化 0.2 效果最佳）。" },
  { key: "LARP_HEAP_DIRECT", title: "直连堆模式（LARP_HEAP_DIRECT）", safe: false, tag: "实测掉帧·慎开", desc: "⚠️ 实测会将并行分片退化为单锁串行，显卡占用下降且掉帧，建议关闭！" },
  { key: "LARP_KEEP_GRAPHICS_PIPELINES", title: "常驻基础管线（LARP_KEEP_GRAPHICS_PIPELINES）", safe: false, tag: "开机翻倍·慎开", desc: "⚠️ 常驻额外基础管线，实测启动时间翻倍且无明显提帧，建议关闭！" },
  { key: "LARP_RT_FAST_TRACE", title: "全局光追快溯（LARP_RT_FAST_TRACE）", safe: false, tag: "慎开全部", desc: "⚠️ 默认仅优化顶层加速结构；强制全开会让底层加速结构暴涨并导致光追阴影破洞！" },
];

function toast(msg, isErr = false) {
  const wrap = document.getElementById("toastWrap");
  const el = document.createElement("div");
  el.className = "toast" + (isErr ? " err" : "");
  el.textContent = msg;
  wrap.appendChild(el);
  setTimeout(() => el.remove(), 3400);
}

function appendTerminal(line) {
  const term = document.getElementById("liveTerminal");
  if (term.textContent.length > 60000) {
    term.textContent = term.textContent.slice(-30000);
  }
  term.textContent += "\n" + line;
  term.scrollTop = term.scrollHeight;
}

window.__viceEvent = (name, payload) => {
  if (name === "log_line") {
    appendTerminal(payload.line);
  } else if (name === "proc_exit") {
    appState.running = false;
    renderRunButtons();
    if (payload.device_removed) {
      const cb = document.getElementById("crashBanner");
      if (cb) cb.classList.remove("hidden");
      toast("检测到显卡驱动重置（Device Removed），已弹出防崩溃一键修复引导！", true);
    } else {
      toast(`任务已结束 (${payload.kind}, exit=${payload.code})，正在自动刷新战报...`);
    }
    if (payload.kind === "play") {
      refreshLogs();
    }
  }
};

function switchTab(tabId) {
  document.querySelectorAll(".nav-btn").forEach((b) => b.classList.toggle("active", b.dataset.tab === tabId));
  document.querySelectorAll(".tab-panel").forEach((p) => p.classList.toggle("active", p.id === `tab-${tabId}`));
  if (tabId === "analyzer" && appState.sessions.length === 0) refreshLogs();
  if (tabId === "bindings") refreshBindings();
  if (tabId === "saves") refreshSavesMods();
  if (tabId === "health") refreshHealth();
}

function renderRunButtons() {
  const btnPlay = document.getElementById("btnLaunchMain");
  const btnStop = document.getElementById("btnStopMain");
  const title = document.getElementById("btnLaunchTitle");
  const sub = document.getElementById("btnLaunchSub");
  if (appState.running) {
    btnPlay.disabled = true;
    title.textContent = "运行中...";
    sub.textContent = "可在“体检与终端”查看实时输出";
    btnStop.classList.remove("hidden");
  } else {
    btnPlay.disabled = false;
    title.textContent = "启动游戏";
    sub.textContent = "直接载入当前实测配置";
    btnStop.classList.add("hidden");
  }
}

function renderGpu(gpu) {
  if (!gpu) return;
  const shortName = gpu.name
    .replace("NVIDIA GeForce ", "")
    .replace("AMD Radeon ", "Radeon ")
    .replace("Intel(R) ", "Intel ");
  document.getElementById("gpuMiniName").textContent = shortName;
  if (gpu.live_sensors) {
    document.getElementById("gpuMiniTemp").textContent = `${gpu.temp_c}°C`;
    const pct = Math.min(100, Math.round((gpu.vram_used_mb / Math.max(1, gpu.vram_total_mb)) * 100));
    document.getElementById("gpuMiniBar").style.width = `${pct}%`;
    document.getElementById("gpuMiniVram").textContent = `${(gpu.vram_used_mb / 1024).toFixed(1)}/${(gpu.vram_total_mb / 1024).toFixed(1)}G`;
    document.getElementById("gpuMiniPower").textContent = `${gpu.power_w}瓦 · ${gpu.clock_mhz}兆`;
  } else {
    document.getElementById("gpuMiniTemp").textContent = "独显";
    document.getElementById("gpuMiniBar").style.width = "100%";
    document.getElementById("gpuMiniVram").textContent = `显存 ${(gpu.vram_total_mb / 1024).toFixed(1)} (GB)`;
    document.getElementById("gpuMiniPower").textContent = "跨品牌兼容模式";
  }
}

function zhUpscalerName(u) {
  const m = { dlss: "英伟达超分 (DLSS)", fsr: "通用超分 (FSR)", xess: "英特尔超分 (XeSS)", off: "原厂抗锯齿" };
  return m[u] || u;
}
function zhModeName(m) {
  const map = { native: "原生", "ultra quality": "超高", quality: "质量", balanced: "平衡", performance: "性能" };
  return map[m] || m;
}
function zhFgName(f) {
  const map = { off: "关闭", "2x": "二倍帧", "3x": "三倍帧", "4x": "四倍帧" };
  return map[f] || f;
}
function zhReflexName(r) {
  const map = { off: "关闭", on: "开启", boost: "强力增强" };
  return map[r] || r;
}

function renderHardware(hw) {
  if (!hw) return;
  appState.hardware = hw;
  if (hw.is_amd_edition) {
    document.body.classList.add("amd-theme");
    const sub = document.getElementById("brandSub");
    if (sub) sub.textContent = "A卡专享版 (AMD v1.0.2)";
    const k = document.getElementById("heroKicker");
    if (k) k.textContent = "AMD RADEON 专享 · RDNA 分代自适应 · 零 N 卡库冲突";
    const t = document.getElementById("heroTitle");
    if (t) t.textContent = "中国人能飞 · A卡专享启动台";
  }
  const shortGpu = hw.gpu_name.replace("NVIDIA GeForce ", "");
  const up = zhUpscalerName(hw.rec_upscaler);
  const fgLabel = hw.is_amd_edition
    ? "AMD 通用倍帧 (FSR / XeSS)"
    : hw.supports_dlss_fg
      ? "硬件双倍帧 (DLSS-G)"
      : "通用双倍帧 (FSR)";
  document.getElementById("hwTierBadge").textContent = hw.tier_badge;
  document.getElementById("hwBannerText").textContent =
    `本机识别：显卡（${shortGpu} · ${hw.vram_gb}G）· 处理器（${hw.cpu_name} · ${hw.cpu_threads} 线程）· 显示器 ${hw.monitor_width}×${hw.monitor_height} ${hw.monitor_hz} 赫兹`;
  document.getElementById("presetSubText").textContent =
    `已针对本机自动算档：推荐分辨率 ${hw.rec_resolution} · 安全显存上限 ${hw.rec_card_budget} 兆 · ${up} · ${fgLabel}（点击任意卡片或“智能匹配”立即生效）`;

  document.getElementById("chipsRampage").innerHTML =
    `<span>${hw.rec_resolution} 原生</span><span>${hw.rec_subrender_async} 线程稳帧异步</span><span>预算 ${hw.rec_card_budget} 兆</span>`;
  document.getElementById("chipsQuality").innerHTML =
    `<span>质量档超分</span><span>${hw.rec_subrender_async} 线程异步</span><span>${hw.vram_gb <= 8 ? "70% 视距防爆" : "80% 视距"}</span>`;
  document.getElementById("chips60").innerHTML =
    `<span>平衡档超分</span><span>${hw.rec_subrender_async} 线程异步</span><span>${hw.vram_gb <= 8 ? "8G 安全预算" : "低显存占用"}</span>`;
  document.getElementById("chipsFg").innerHTML =
    `<span>${hw.supports_dlss_fg ? "硬件双倍帧" : "通用双倍帧"}</span><span>${hw.monitor_hz} 赫兹适配</span><span>${hw.supports_reflex ? "低延迟开启" : "自动防撕裂"}</span>`;
}

function renderState(st) {
  appState.state = st;
  const ini = st.settings_ini || {};
  const mode = ini.upscaler_mode || "native";
  const fg = ini.frame_generation || "off";
  const reflex = ini.reflex || "off";

  // Show first-run setup banner if vodka.exe or game exe is missing
  const banner = document.getElementById("setupBanner");
  if (!st.has_vodka || !st.has_game_exe) {
    banner.classList.remove("hidden");
    const miss = [];
    if (!st.has_vodka) miss.push("未找到 vodka.exe（请点击右侧选择启动器目录）");
    if (!st.has_game_exe) miss.push("未找到 game_scarlett_master.exe（请选择游戏本体目录）");
    document.getElementById("setupBannerDesc").textContent = miss.join("；");
  } else {
    banner.classList.add("hidden");
  }

  const presetNames = {
    safe_mode: "🛡️ 防崩溃安全模式",
    native_rampage: "原生画质抗压档",
    quality_55: "高清质量流畅档",
    native_60: "稳 60 帧无插帧档",
    fg2x_highhz: "帧生成 2x 超顺滑档",
    custom: "自定义配置",
  };

  document.getElementById("heroSummary").textContent =
    `当前启用【${presetNames[st.active_preset] || "自定义配置"}】 · 分辨率 ${st.resolution} · 超分 ${zhModeName(mode)} · 帧生成 ${zhFgName(fg)} · 低延迟 ${zhReflexName(reflex)} · 子渲染 ${st.subrender_workers} 线程`;

  const tags = [
    st.console === "series-s" ? "轻量主机档 (Series S)" : "高配主机档 (Series X)",
    `显存上限 ${st.card_budget} 兆`,
    st.allow_tearing ? "允许撕裂（低延迟）" : "限制撕裂",
    st.simple_overlay ? "游戏内简版中文浮层 (F9/F10)" : "游戏内完整浮层 (F9/F10)",
    `有效环境变量 ${Object.keys(st.env_flags || {}).length} 项`,
  ];
  document.getElementById("heroTags").innerHTML = tags.map((t) => `<span class="hero-tag">${t}</span>`).join("");
  document.getElementById("stripGameDir").textContent = st.game_dir || "未配置（点击上方“更改路径”选择游戏本体目录）";

  document.querySelectorAll(".preset-card").forEach((c) => {
    c.classList.toggle("selected", c.dataset.preset === st.active_preset);
  });

  // Populate settings controls
  setVal("cfgResolution", st.resolution);
  setVal("cfgConsole", st.console);
  setVal("iniUpscaler", ini.upscaler || (appState.hardware && appState.hardware.is_amd_edition ? "fsr" : "dlss"));
  setVal("iniUpscalerMode", mode);
  setVal("iniFrameGen", fg === "off" ? "__DELETE__" : fg);
  setVal("iniFrameGenVendor", ini.frame_generator || (appState.hardware ? appState.hardware.rec_frame_generator : "fsr"));
  setVal("iniReflex", reflex);
  setVal("iniRR", ini.ray_reconstruction || "off");
  setVal("iniSharpen", ini.upscaler_sharpening || "off");
  setVal("iniDrawScale", ini.draw_scale || "__DELETE__");
  setVal("iniDensity", ini.crowd_density || "__DELETE__");

  const tq = ini.tree_quality || "high";
  const tt = ini.tree_tessellation_enabled || "on";
  setVal("iniTree", tt === "on" ? "high_on" : tq === "low" ? "low_off" : "med_off");

  const hdr = ini.hdr || "on";
  const blur = ini.motion_blur || "off";
  setVal("iniHdrBlur", hdr === "on" ? (blur === "on" ? "hdr_on_blur_on" : "hdr_on_blur_off") : "hdr_off_blur_off");

  setVal("cfgSubrender", String(st.subrender_workers));
  document.getElementById("cfgCardBudget").value = st.card_budget;
  setVal("cfgRt", st.rt);
  setVal("cfgDsStrength", st.ds_trigger_strength || "strong");
  document.getElementById("cfgExtraArgs").value = st.extra_game_args || "";
  document.getElementById("cfgAllowTearing").checked = !!st.allow_tearing;
  document.getElementById("cfgSkipIntro").checked = !!st.skip_intro;
  document.getElementById("cfgAsyncCompute").checked = !!st.async_compute;
  document.getElementById("cfgPerfOverlay").checked = !!st.perf_overlay;
  document.getElementById("cfgSimpleOverlay").checked = st.simple_overlay !== false;
  document.getElementById("cfgDsTriggers").checked = !!st.ds_triggers;
  document.getElementById("cfgDsHaptics").checked = !!st.ds_haptics;

  // Render Env Shield
  const envGrid = document.getElementById("envGrid");
  const isAmdEd = !!(appState.hardware && appState.hardware.is_amd_edition);
  envGrid.innerHTML = ENV_META.filter((m) => !(isAmdEd && m.amdHide)).map((m) => {
    const val = (st.env_flags || {})[m.key];
    const on = !!val && val !== "0" && val !== "off";
    return `
      <div class="env-item ${m.safe ? "" : "warn-card"}">
        <div class="env-top">
          <label class="chk-row">
            <input type="checkbox" class="env-chk" data-key="${m.key}" ${on ? "checked" : ""} />
            <span class="env-key">${m.title || m.key}</span>
          </label>
          <span class="env-tag ${m.safe ? "tag-ok" : "tag-bad"}">${m.tag}</span>
        </div>
        <div class="env-desc">${m.desc}</div>
      </div>
    `;
  }).join("");
}

function setVal(id, val) {
  const el = document.getElementById(id);
  if (!el) return;
  if ([...el.options].some((o) => o.value === val)) el.value = val;
}

/* ==================== LOG ANALYZER ==================== */
async function refreshLogs() {
  try {
    const data = await invoke("analyze_logs");
    appState.sessions = data.sessions || [];
    const selA = document.getElementById("selSessionA");
    const selB = document.getElementById("selSessionB");

    if (appState.sessions.length === 0) {
      document.getElementById("analyzerKpis").innerHTML = `<div class="kpi-card"><div class="kpi-lbl">暂无日志</div><div class="kpi-sub">启动游戏游玩 30 秒以上后自动生成战报</div></div>`;
      return;
    }

    const latest = appState.sessions[0];
    document.getElementById("stripLastSession").textContent =
      `第 ${latest.index} 局 ${latest.build_tag} · 均值 ${latest.avg_fps} 帧 · 低帧 ${latest.med_p99_ms} 毫秒 · 显存 ${(latest.max_card_mb / 1024).toFixed(2)} (GB)`;

    const opts = appState.sessions.map((s) =>
      `<option value="${s.index}">第 ${s.index} 局 · ${s.build_tag} · ${s.avg_fps} 帧 (${s.duration_sec}秒 · ${s.avg_draws}绘制)</option>`
    ).join("");
    selA.innerHTML = opts;
    selB.innerHTML = `<option value="0">不对比（仅看主选局）</option>` + opts;
    if (appState.sessions.length >= 2) {
      selB.value = String(appState.sessions[1].index);
    }
    renderAnalyzer();
  } catch (e) {
    toast(e.message, true);
  }
}

function renderAnalyzer() {
  const idA = Number(document.getElementById("selSessionA").value);
  const idB = Number(document.getElementById("selSessionB").value);
  const sA = appState.sessions.find((s) => s.index === idA);
  const sB = idB ? appState.sessions.find((s) => s.index === idB) : null;
  if (!sA) return;

  const lvColor = sA.max_vram_level === 0 ? "c-green" : sA.max_vram_level === 1 ? "c-gold" : "c-red";
  document.getElementById("analyzerKpis").innerHTML = `
    <div class="kpi-card"><div class="kpi-lbl">平均 / 中位帧率</div><div class="kpi-num c-cyan">${sA.avg_fps} 帧</div><div class="kpi-sub">中位 ${sA.med_fps} · 范围 ${sA.min_fps}~${sA.max_fps}</div></div>
    <div class="kpi-card"><div class="kpi-lbl">百分之一低帧 (P99)</div><div class="kpi-num c-pink">${sA.med_p99_ms} 毫秒</div><div class="kpi-sub">高分位 ${sA.med_p95_ms} 毫秒 · 抖动 ${sA.med_jit95_ms} 毫秒</div></div>
    <div class="kpi-card"><div class="kpi-lbl">大卡顿（超 65 毫秒）</div><div class="kpi-num ${sA.hitches > 60 ? "c-red" : "c-gold"}">${sA.hitches} 次</div><div class="kpi-sub">峰值尖峰 ${sA.max_hitch_ms} 毫秒 · 报错 ${sA.errors}</div></div>
    <div class="kpi-card"><div class="kpi-lbl">峰值显存 / 压力等级</div><div class="kpi-num ${lvColor}">${(sA.max_card_mb / 1024).toFixed(2)} (GB)</div><div class="kpi-sub">压力 ${sA.max_vram_level} 级 · 搬运 ${sA.moved_count} · 丢弃 ${sA.dropped_count}</div></div>
    <div class="kpi-card"><div class="kpi-lbl">绘制量 / 准备耗时</div><div class="kpi-num">${sA.avg_draws}</div><div class="kpi-sub">峰值 ${sA.max_draws} · 准备 ${sA.avg_prep_ms} 毫秒</div></div>
  `;

  // Render SVG FPS Chart
  renderFpsSvg(sA);

  // Render VRAM Pools
  const poolMeta = {
    Textures: ["贴图池", "#00e5ff"],
    Copies: ["副本池", "#ff2e93"],
    Streamed: ["流式池", "#a855f7"],
    Geometry: ["几何池", "#ffb84d"],
    RayTracing: ["光追池", "#22e58a"],
    FedHeap: ["共享堆", "#60a5fa"],
    Bind: ["绑定池", "#f472b6"],
    Sharpen: ["锐化池", "#94a3b8"],
  };
  const entries = Object.entries(sA.pools || {}).sort((a, b) => b[1] - a[1]);
  const maxP = Math.max(1, ...entries.map((e) => e[1]));
  const statusBanner =
    sA.max_vram_level === 0
      ? `<div style="margin-bottom:10px;font-size:12px;color:#22e58a;font-weight:700">● 显存健康度极佳（零压力 · 零缺空间 · 渲染 ${sA.render_res} → ${sA.output_res}）</div>`
      : `<div style="margin-bottom:10px;font-size:12px;color:#ff4d6d;font-weight:700">▲ 警告：检测到 ${sA.max_vram_level} 级显存高压（缺空间 ${sA.no_room} 次 · 搬运 ${sA.moved_mb} 兆）</div>`;

  document.getElementById("vramPoolsWrap").innerHTML =
    statusBanner +
    entries
      .map(([k, mb]) => {
        const w = Math.round((mb / maxP) * 100);
        const [zhName, col] = poolMeta[k] || [k, "#00e5ff"];
        return `<div class="pool-row">
          <span>${zhName}</span>
          <div class="pool-bar"><div class="pool-fill" style="width:${w}%;background:${col}"></div></div>
          <span class="mono" style="text-align:right">${mb} 兆</span>
        </div>`;
      })
      .join("");

  // Render Dual-Session Comparison Table
  const bandLabels = ["< 8,000", "8,000–9,999", "10,000–12,999", "13,000+"];
  const findBand = (s, lbl) => (s.bands || []).find((b) => b.label === lbl);

  if (!sB) {
    document.getElementById("compareTableWrap").innerHTML = `
      <table class="cmp-table">
        <thead><tr><th>绘制量区间</th><th>采样窗口</th><th>平均帧率</th><th>中位帧率</th><th>准备耗时</th><th>低帧耗时</th></tr></thead>
        <tbody>
          ${bandLabels
            .map((lbl) => {
              const b = findBand(sA, lbl);
              if (!b) return "";
              return `<tr><td><strong>${lbl}</strong></td><td>${b.windows} 窗</td><td class="c-cyan"><strong>${b.avg_fps} 帧</strong></td><td>${b.med_fps} 帧</td><td>${b.avg_prep_ms} 毫秒</td><td>${b.med_p99_ms} 毫秒</td></tr>`;
            })
            .join("")}
        </tbody>
      </table>`;
  } else {
    const diffFmt = (a, b, unit = "", lowerBetter = false) => {
      const d = a - b;
      const good = lowerBetter ? d < 0 : d > 0;
      const cls = Math.abs(d) < 0.05 ? "" : good ? "diff-pos" : "diff-neg";
      const sign = d > 0 ? "+" : "";
      return `<span class="${cls}">${sign}${d.toFixed(2)}${unit}</span>`;
    };
    const rows = [
      `<tr><td><strong>整体平均帧率</strong></td><td>${sA.avg_fps} 帧</td><td>${sB.avg_fps} 帧</td><td>${diffFmt(sA.avg_fps, sB.avg_fps, " 帧")}</td></tr>`,
      `<tr><td><strong>整体中位帧率</strong></td><td>${sA.med_fps} 帧</td><td>${sB.med_fps} 帧</td><td>${diffFmt(sA.med_fps, sB.med_fps, " 帧")}</td></tr>`,
      `<tr><td><strong>百分之一低帧耗时 (P99)</strong></td><td>${sA.med_p99_ms} 毫秒</td><td>${sB.med_p99_ms} 毫秒</td><td>${diffFmt(sA.med_p99_ms, sB.med_p99_ms, " 毫秒", true)}</td></tr>`,
      `<tr><td><strong>超 65 毫秒大卡顿次数</strong></td><td>${sA.hitches} 次</td><td>${sB.hitches} 次</td><td>${diffFmt(sA.hitches, sB.hitches, " 次", true)}</td></tr>`,
      `<tr><td><strong>显存搬运 / 丢弃</strong></td><td>${sA.moved_count} / ${sA.dropped_count}</td><td>${sB.moved_count} / ${sB.dropped_count}</td><td>${diffFmt(sA.moved_count, sB.moved_count, " 次搬运", true)}</td></tr>`,
    ];
    for (const lbl of bandLabels) {
      const bA = findBand(sA, lbl);
      const bB = findBand(sB, lbl);
      if (bA || bB) {
        rows.push(`<tr>
          <td><strong>档位 ${lbl} 绘制</strong></td>
          <td>${bA ? `${bA.avg_fps} 帧 <small class="muted">(低帧 ${bA.med_p99_ms}毫秒 · ${bA.windows}窗)</small>` : "—"}</td>
          <td>${bB ? `${bB.avg_fps} 帧 <small class="muted">(低帧 ${bB.med_p99_ms}毫秒 · ${bB.windows}窗)</small>` : "—"}</td>
          <td>${bA && bB ? diffFmt(bA.avg_fps, bB.avg_fps, " 帧") : "—"}</td>
        </tr>`);
      }
    }
    document.getElementById("compareTableWrap").innerHTML = `
      <table class="cmp-table">
        <thead><tr><th>对比维度</th><th>主选 第 ${sA.index} 局（${sA.build_tag}）</th><th>对照 第 ${sB.index} 局（${sB.build_tag}）</th><th>主选净差值</th></tr></thead>
        <tbody>${rows.join("")}</tbody>
      </table>`;
  }
}

function renderFpsSvg(s) {
  const pts = s.series || [];
  if (pts.length < 2) {
    document.getElementById("fpsChartWrap").innerHTML = `<div class="muted">采样点不足</div>`;
    return;
  }
  const W = 540, H = 195, padL = 36, padR = 12, padT = 14, padB = 24;
  const maxFps = Math.max(62, ...pts.map((p) => p.fps));
  const xOf = (i) => padL + (i / (pts.length - 1)) * (W - padL - padR);
  const yOf = (f) => padT + (1 - f / maxFps) * (H - padT - padB);

  const linePts = pts.map((p, i) => `${xOf(i).toFixed(1)},${yOf(p.fps).toFixed(1)}`).join(" ");
  const areaPts = `${xOf(0).toFixed(1)},${H - padB} ${linePts} ${xOf(pts.length - 1).toFixed(1)},${H - padB}`;

  const grids = [20, 30, 40, 60].filter((v) => v <= maxFps).map((v) => {
    const y = yOf(v).toFixed(1);
    const col = v === 60 ? "rgba(34,229,138,0.35)" : "rgba(255,255,255,0.08)";
    return `<line x1="${padL}" y1="${y}" x2="${W - padR}" y2="${y}" stroke="${col}" stroke-dasharray="4 4"/>
            <text x="4" y="${Number(y) + 4}" fill="#8b95b5" font-size="10">${v}</text>`;
  }).join("");

  document.getElementById("fpsChartWrap").innerHTML = `
    <svg viewBox="0 0 ${W} ${H}" style="width:100%;height:auto">
      <defs>
        <linearGradient id="fpsGrad" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stop-color="#00e5ff" stop-opacity="0.38"/>
          <stop offset="100%" stop-color="#ff2e93" stop-opacity="0.02"/>
        </linearGradient>
      </defs>
      ${grids}
      <polygon points="${areaPts}" fill="url(#fpsGrad)"/>
      <polyline points="${linePts}" fill="none" stroke="#00e5ff" stroke-width="2.4" stroke-linejoin="round"/>
      <text x="${padL}" y="${H - 6}" fill="#8b95b5" font-size="10">0s</text>
      <text x="${W - 44}" y="${H - 6}" fill="#8b95b5" font-size="10">${s.duration_sec}s</text>
    </svg>`;
}

/* ==================== KEYBINDINGS (STEAM GTA5) ==================== */
const BIND_GROUPS = [
  {
    title: "🚶 步行与战斗（侠盗猎车五核心操控）",
    items: [
      { key: "MoveUp", label: "前进 / 载具油门", sub: "常规移动" },
      { key: "MoveDown", label: "后退 / 刹车倒车", sub: "常规移动" },
      { key: "MoveLeft", label: "向左移动 / 左转", sub: "常规移动" },
      { key: "MoveRight", label: "向右移动 / 右转", sub: "常规移动" },
      { key: "RT", label: "射击 / 开火", sub: "主开火键" },
      { key: "LT", label: "瞄准 / 聚焦", sub: "主瞄准键" },
      { key: "Sprint", label: "自动冲刺键", sub: "按住奔跑省手" },
      { key: "A", label: "奔跑 / 确认", sub: "手柄 A 键" },
      { key: "X", label: "跳跃 / 攀爬", sub: "手柄 X 键" },
      { key: "B", label: "换弹 / 返回取消", sub: "手柄 B 键" },
      { key: "RB", label: "进入掩体", sub: "手柄 RB 键" },
      { key: "LB", label: "武器轮盘", sub: "手柄 LB 键" },
      { key: "LS", label: "潜行 / 下蹲", sub: "左摇杆下压" },
      { key: "RS", label: "向后看", sub: "右摇杆下压" },
      { key: "Focus", label: "特殊能力 / 专注", sub: "双摇杆同按" },
      { key: "QuickThrow", label: "快速投掷 / 引爆", sub: "瞄准扔雷" },
      { key: "SwitchShoulder", label: "切换左右肩视角", sub: "瞄准时切换" },
      { key: "Dive", label: "游泳下潜", sub: "水中专用" },
    ],
  },
  {
    title: "🚗 载具驾驶与飞行（汽车 / 飞机）",
    items: [
      { key: "Y", label: "上车 / 下车", sub: "载具进出" },
      { key: "Horn", label: "汽车喇叭", sub: "GTA5 经典 E 键" },
      { key: "Handbrake", label: "手刹 / 漂移", sub: "陆地载具" },
      { key: "Headlights", label: "开关车灯", sub: "远近光灯" },
      { key: "VehicleAim", label: "车内探头瞄准", sub: "不误触刹车" },
      { key: "AircraftPitchForward", label: "飞机机头下压", sub: "全键盘 Num8" },
      { key: "AircraftPitchBack", label: "飞机机头上抬", sub: "全键盘 Num5" },
      { key: "AircraftYawLeft", label: "飞机左偏航", sub: "方向舵左转" },
      { key: "AircraftYawRight", label: "飞机右偏航", sub: "方向舵右转" },
      { key: "AircraftGear", label: "飞机起落架", sub: "收放起落架" },
    ],
  },
  {
    title: "📱 界面、视角与交互",
    items: [
      { key: "DpadRight", label: "场景交互 / 右键", sub: "互动触发" },
      { key: "View", label: "切换镜头视角", sub: "第一/三人称" },
      { key: "Menu", label: "暂停主菜单", sub: "系统菜单" },
      { key: "DpadUp", label: "拿出手机 / 上键", sub: "方向上" },
      { key: "DpadDown", label: "快捷导航 / 下键", sub: "方向下" },
      { key: "DpadLeft", label: "载具菜单 / 左键", sub: "方向左" },
      { key: "RightStickMouse", label: "鼠标模拟右摇杆", sub: "撬锁/小游戏" },
    ],
  },
];

function zhKeyLabel(raw) {
  if (!raw || raw.toLowerCase() === "none") return "未绑定";
  const map = {
    mouse1: "鼠标左键",
    mouse2: "鼠标右键",
    mouse3: "鼠标中键",
    mouse4: "鼠标侧键4",
    mouse5: "鼠标侧键5",
    wheelup: "滚轮向上",
    wheeldown: "滚轮向下",
    space: "空格",
    shift: "换挡 (Shift)",
    lshift: "左换挡",
    rshift: "右换挡",
    ctrl: "控制 (Ctrl)",
    lctrl: "左控制",
    rctrl: "右控制",
    alt: "交替 (Alt)",
    capslock: "大写锁 (Caps)",
    tab: "制表 (Tab)",
    esc: "退出 (Esc)",
    enter: "回车 (Enter)",
    backspace: "退格",
    up: "方向上 ↑",
    down: "方向下 ↓",
    left: "方向左 ←",
    right: "方向右 →",
  };
  return raw
    .split(",")
    .map((p) => {
      const t = p.trim();
      const low = t.toLowerCase();
      if (map[low]) return map[low];
      if (/^num\d$/i.test(t)) return `小键盘 ${t.slice(3)}`;
      return t;
    })
    .join(" / ");
}

function eventToBindToken(e) {
  const c = e.code || "";
  if (c.startsWith("Key") && c.length === 4) return c.slice(3).toUpperCase();
  if (c.startsWith("Digit") && c.length === 6) return c.slice(5);
  if (c.startsWith("Numpad") && /^Numpad\d$/.test(c)) return "Num" + c.slice(6);
  if (/^F([1-9]|1[0-2])$/.test(c)) return c;
  const codeMap = {
    Space: "Space",
    ShiftLeft: "Shift",
    ShiftRight: "Shift",
    ControlLeft: "Ctrl",
    ControlRight: "Ctrl",
    AltLeft: "Alt",
    AltRight: "Alt",
    Tab: "Tab",
    CapsLock: "CapsLock",
    Enter: "Enter",
    Backspace: "Backspace",
    ArrowUp: "Up",
    ArrowDown: "Down",
    ArrowLeft: "Left",
    ArrowRight: "Right",
    Insert: "Insert",
    Home: "Home",
    End: "End",
    PageUp: "PageUp",
    PageDown: "PageDown",
    Minus: "Minus",
    Equal: "Equals",
    BracketLeft: "LBracket",
    BracketRight: "RBracket",
    Semicolon: "Semicolon",
    Quote: "Quote",
    Comma: "Comma",
    Period: "Period",
    Slash: "Slash",
    Backquote: "Grave",
    Backslash: "Backslash",
  };
  return codeMap[c] || null;
}

async function refreshBindings() {
  try {
    const cfg = await invoke("get_bindings");
    renderBindings(cfg);
  } catch (e) { toast(e.message, true); }
}

function renderBindings(cfg) {
  appState.bindingsCfg = cfg;
  appState.listeningKey = null;

  document.querySelectorAll(".bind-preset-card").forEach((c) => {
    c.classList.toggle("selected", c.dataset.bindPreset === cfg.active_preset);
  });

  document.getElementById("bindAimSens").value = cfg.aim_sensitivity;
  document.getElementById("lblAimSens").textContent = Number(cfg.aim_sensitivity).toFixed(4);
  setVal("bindSprintMode", cfg.sprint_mode || "tap");
  setVal("bindAutoCenter", cfg.vehicle_auto_center || "auto");
  setVal("bindPrompts", cfg.prompts || "keys");
  document.getElementById("bindKbDriving").checked = !!cfg.keyboard_driving;
  document.getElementById("bindNativeActions").checked = !!cfg.native_actions;
  document.getElementById("bindWheelSwitch").checked = !!cfg.wheel_weapon_switch;
  document.getElementById("bindInvertY").checked = !!cfg.invert_y;
  document.getElementById("bindAutoPad").checked = !!cfg.auto_pad_layout;

  const wrap = document.getElementById("bindGroupsWrap");
  wrap.innerHTML = BIND_GROUPS.map((g) => `
    <div class="bind-group-title">${g.title}</div>
    <div class="bind-grid">
      ${g.items.map((it) => {
        const val = (cfg.keys || {})[it.key] || "none";
        return `<div class="bind-row">
          <div>
            <div class="bind-label">${it.label}</div>
            <div class="bind-sub">${it.sub} (${it.key})</div>
          </div>
          <button class="keycap-btn" data-bind-key="${it.key}" title="点击后直接按新按键或鼠标">${zhKeyLabel(val)}</button>
        </div>`;
      }).join("")}
    </div>
  `).join("");

  wrap.querySelectorAll(".keycap-btn").forEach((btn) => {
    btn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      startListenKey(btn.dataset.bindKey, btn);
    });
  });
}

function stopListenKey() {
  appState.listeningKey = null;
  document.querySelectorAll(".keycap-btn.listening").forEach((b) => {
    b.classList.remove("listening");
    const k = b.dataset.bindKey;
    const val = (appState.bindingsCfg && appState.bindingsCfg.keys[k]) || "none";
    b.textContent = zhKeyLabel(val);
  });
}

function startListenKey(actionKey, btnEl) {
  stopListenKey();
  appState.listeningKey = actionKey;
  btnEl.classList.add("listening");
  btnEl.textContent = "请按新键...";
}

function applyCapturedToken(token) {
  const k = appState.listeningKey;
  if (!k || !appState.bindingsCfg) return;
  appState.bindingsCfg.keys[k] = token;
  stopListenKey();
  const btn = document.querySelector(`.keycap-btn[data-bind-key="${k}"]`);
  if (btn) btn.textContent = zhKeyLabel(token);
  toast(`已暂存按键：${zhKeyLabel(token)}（点击右上角“保存全部键位”立即生效）`);
}

window.addEventListener("keydown", (e) => {
  if (!appState.listeningKey) return;
  e.preventDefault();
  e.stopPropagation();
  if (e.code === "Escape") {
    stopListenKey();
    return;
  }
  if (e.code === "Delete") {
    applyCapturedToken("none");
    return;
  }
  const tok = eventToBindToken(e);
  if (tok) applyCapturedToken(tok);
}, true);

window.addEventListener("mousedown", (e) => {
  if (!appState.listeningKey) return;
  if (e.target && e.target.classList && e.target.classList.contains("keycap-btn") && e.target.classList.contains("listening")) {
    return;
  }
  e.preventDefault();
  e.stopPropagation();
  const mMap = { 0: "Mouse1", 1: "Mouse3", 2: "Mouse2", 3: "Mouse4", 4: "Mouse5" };
  const tok = mMap[e.button];
  if (tok) applyCapturedToken(tok);
}, true);

async function saveBindingsAll() {
  if (!appState.bindingsCfg) return;
  const cfg = JSON.parse(JSON.stringify(appState.bindingsCfg));
  cfg.aim_sensitivity = parseFloat(document.getElementById("bindAimSens").value) || 0.0015;
  cfg.sprint_mode = document.getElementById("bindSprintMode").value;
  cfg.vehicle_auto_center = document.getElementById("bindAutoCenter").value;
  cfg.prompts = document.getElementById("bindPrompts").value;
  cfg.keyboard_driving = document.getElementById("bindKbDriving").checked;
  cfg.native_actions = document.getElementById("bindNativeActions").checked;
  cfg.wheel_weapon_switch = document.getElementById("bindWheelSwitch").checked;
  cfg.invert_y = document.getElementById("bindInvertY").checked;
  cfg.auto_pad_layout = document.getElementById("bindAutoPad").checked;
  try {
    const fresh = await invoke("save_bindings", { cfg });
    renderBindings(fresh);
    toast("全部键位已写入 bindings.ini（游戏运行中自动实时生效）！");
  } catch (e) { toast(e.message, true); }
}

/* ==================== SAVES & MODS ==================== */
async function refreshSavesMods() {
  try {
    const ov = await invoke("get_saves_mods");
    renderSavesMods(ov);
  } catch (e) {
    toast(e.message, true);
  }
}

function renderSavesMods(ov) {
  appState.swapCfg = ov.swap_cfg;
  document.getElementById("liveSaveStats").textContent = `（当前存档 ${ov.live_save_files} 文件 · ${ov.live_save_kb} KB）`;

  const bList = document.getElementById("backupList");
  if (!ov.backups || ov.backups.length === 0) {
    bList.innerHTML = `<div class="muted" style="padding:12px">暂无快照，点击右上角“创建存档快照”立即备份</div>`;
  } else {
    bList.innerHTML = ov.backups.map((b) => `
      <div class="list-row">
        <div>
          <div class="list-row-title">${b.name}</div>
          <div class="list-row-sub">${b.modified} · ${b.file_count} 文件 · ${b.size_kb} KB</div>
        </div>
        <div class="head-actions">
          <button class="btn-ghost btn-sm" onclick="restoreSave('${b.name}')">恢复</button>
          <button class="btn-danger" onclick="deleteSave('${b.name}')">删除</button>
        </div>
      </div>`).join("");
  }

  const mList = document.getElementById("modList");
  if (!ov.mods || ov.mods.length === 0) {
    mList.innerHTML = `<div class="muted" style="padding:12px">mods 目录暂无 .dll / .asi 插件</div>`;
  } else {
    mList.innerHTML = ov.mods.map((m) => `
      <div class="list-row">
        <div>
          <div class="list-row-title">${m.name} <span class="env-tag ${m.enabled ? "tag-ok" : "tag-bad"}">${m.enabled ? "已启用" : "已禁用"}</span></div>
          <div class="list-row-sub">${m.kind} · ${m.file_name} · ${m.size_kb} KB</div>
        </div>
        <button class="btn-ghost btn-sm" onclick="toggleMod('${m.file_name}', ${!m.enabled})">${m.enabled ? "禁用" : "启用"}</button>
      </div>`).join("");
  }

  const sw = ov.swap_cfg;
  const wrap = document.getElementById("swapFormWrap");
  if (!sw || !sw.exists) {
    wrap.innerHTML = `<div class="muted">未检测到 protagonist-swap.ini</div>`;
  } else {
    wrap.innerHTML = `
      <label class="chk-row" style="grid-column:span 2"><input type="checkbox" id="swEnabled" ${sw.mod_enabled ? "checked" : ""}/><span>启用主角换模（mod = on）</span></label>
      <label>女主替换角色（Lucia）<input class="input-text" id="swLucia" value="${sw.lucia}"/></label>
      <label>女主服装编号<input class="input-text" id="swLuciaLook" value="${sw.lucia_look}"/></label>
      <label>男主替换角色（Jason）<input class="input-text" id="swJason" value="${sw.jason}"/></label>
      <label>男主服装编号<input class="input-text" id="swJasonLook" value="${sw.jason_look}"/></label>
      <label class="chk-row"><input type="checkbox" id="swWardrobe" ${sw.wardrobe ? "checked" : ""}/><span>允许衣柜/理发店</span></label>
      <label class="chk-row"><input type="checkbox" id="swPlaces" ${sw.swap_places ? "checked" : ""}/><span>过场同步替换</span></label>
    `;
  }

  document.getElementById("btnOpenSaves").onclick = () => invoke("open_path", { path: ov.live_saves_dir });
  document.getElementById("btnOpenMods").onclick = () => invoke("open_path", { path: ov.mods_dir });
}

window.restoreSave = async (name) => {
  try {
    const res = await invoke("restore_save", { name });
    renderSavesMods(res.overview);
    toast(res.message);
  } catch (e) { toast(e.message, true); }
};
window.deleteSave = async (name) => {
  try {
    const res = await invoke("delete_save_backup", { name });
    renderSavesMods(res.overview);
    toast(`已删除备份 ${name}`);
  } catch (e) { toast(e.message, true); }
};
window.toggleMod = async (file_name, enable) => {
  try {
    const res = await invoke("toggle_mod", { file_name, enable });
    renderSavesMods(res.overview);
    toast(`${enable ? "已启用" : "已禁用"} ${file_name}`);
  } catch (e) { toast(e.message, true); }
};

/* ==================== HEALTH CHECK ==================== */
async function refreshHealth() {
  const grid = document.getElementById("healthGrid");
  if (grid && !grid.innerHTML.trim()) {
    grid.innerHTML = `<div class="health-card" style="grid-column:span 3"><div class="health-name"><span class="dot dot-cyan"></span>正在并行体检 9 项运行环境与着色器缓存...</div></div>`;
  }
  try {
    const rep = await invoke("run_health");
    renderHealth(rep);
  } catch (e) { toast(e.message, true); }
}

function renderHealth(rep) {
  if (rep.gpu) renderGpu(rep.gpu);
  document.getElementById("sidebarKernelText").textContent = rep.build_label;
  document.getElementById("healthGrid").innerHTML = (rep.items || []).map((it) => {
    const dot = it.status === "ok" ? "dot-green" : it.status === "warn" ? "dot-gold" : "dot-red";
    const act = it.action === "set_ultimate_power"
      ? `<button class="btn-primary btn-sm" onclick="fixUltimatePower()">一键切换卓越性能</button>`
      : "";
    return `<div class="health-card">
      <div class="health-top">
        <div class="health-name"><span class="dot ${dot}"></span>${it.name}</div>
        ${act}
      </div>
      <div class="health-detail">${it.detail}</div>
    </div>`;
  }).join("");
}

window.fixUltimatePower = async () => {
  try {
    const res = await invoke("set_ultimate_power");
    renderHealth(res.report);
    toast(res.message);
  } catch (e) { toast(e.message, true); }
};

/* ==================== WIRING & BOOTSTRAP ==================== */
async function saveAllSettings() {
  if (!appState.state) return;
  const st = JSON.parse(JSON.stringify(appState.state));
  st.resolution = document.getElementById("cfgResolution").value;
  st.console = document.getElementById("cfgConsole").value;
  st.subrender_workers = Number(document.getElementById("cfgSubrender").value);
  st.card_budget = Number(document.getElementById("cfgCardBudget").value) || 11776;
  st.rt = document.getElementById("cfgRt").value;
  st.ds_trigger_strength = document.getElementById("cfgDsStrength").value;
  st.extra_game_args = document.getElementById("cfgExtraArgs").value.trim();
  st.allow_tearing = document.getElementById("cfgAllowTearing").checked;
  st.skip_intro = document.getElementById("cfgSkipIntro").checked;
  st.async_compute = document.getElementById("cfgAsyncCompute").checked;
  st.perf_overlay = document.getElementById("cfgPerfOverlay").checked;
  st.simple_overlay = document.getElementById("cfgSimpleOverlay").checked;
  st.ds_triggers = document.getElementById("cfgDsTriggers").checked;
  st.ds_haptics = document.getElementById("cfgDsHaptics").checked;

  const env_flags = {};
  document.querySelectorAll(".env-chk").forEach((chk) => {
    if (chk.checked) {
      env_flags[chk.dataset.key] = chk.dataset.key === "LARP_KEEP_GRAPHICS_PIPELINES" ? "base" : chk.dataset.key === "LARP_RT_FAST_TRACE" ? "all" : "1";
    }
  });
  st.env_flags = env_flags;

  const treeVal = document.getElementById("iniTree").value;
  const hbVal = document.getElementById("iniHdrBlur").value;
  const den = document.getElementById("iniDensity").value;

  const ini_patch = {
    upscaler: document.getElementById("iniUpscaler").value,
    upscaler_mode: document.getElementById("iniUpscalerMode").value,
    frame_generation: document.getElementById("iniFrameGen").value,
    frame_generator: document.getElementById("iniFrameGenVendor").value || (appState.hardware ? appState.hardware.rec_frame_generator : "fsr"),
    reflex: document.getElementById("iniReflex").value,
    ray_reconstruction: document.getElementById("iniRR").value,
    upscaler_sharpening: document.getElementById("iniSharpen").value,
    draw_scale: document.getElementById("iniDrawScale").value,
    crowd_density: den,
    traffic_density: den,
    tree_quality: treeVal === "high_on" ? "high" : treeVal === "low_off" ? "low" : "medium",
    tree_tessellation_enabled: treeVal === "high_on" ? "on" : "off",
    hdr: hbVal.startsWith("hdr_on") ? "on" : "off",
    motion_blur: hbVal.endsWith("blur_on") ? "on" : "off",
  };

  try {
    const res = await invoke("save_all_settings", { state: st, ini_patch });
    renderState(res.state);
    toast("全部画质、引擎与环境变量已保存生效！");
  } catch (e) {
    toast(e.message, true);
  }
}

window.onerror = (msg, src, line, col, err) => {
  const h = document.getElementById("heroSummary");
  if (h) h.textContent = `[JS ERROR] ${msg} (${line}:${col})`;
};

async function bootApp() {
  document.querySelectorAll(".nav-btn").forEach((b) => {
    b.addEventListener("click", () => switchTab(b.dataset.tab));
  });

  document.querySelectorAll(".preset-card").forEach((card) => {
    card.addEventListener("click", async () => {
      try {
        const res = await invoke("apply_preset", { preset: card.dataset.preset });
        renderState(res.state);
        toast(`已切换至【${card.querySelector("h3").textContent}】`);
      } catch (e) { toast(e.message, true); }
    });
  });

  document.getElementById("btnLaunchMain").addEventListener("click", async () => {
    try {
      const res = await invoke("launch_game");
      appState.running = true;
      renderRunButtons();
      appendTerminal(`[中国人能飞] 游戏已启动 (PID ${res.pid})...`);
      toast(`游戏已启动 (PID ${res.pid})`);
    } catch (e) { toast(e.message, true); }
  });

  document.getElementById("btnStopMain").addEventListener("click", async () => {
    try {
      const res = await invoke("stop_process");
      toast(res.message);
    } catch (e) { toast(e.message, true); }
  });

  document.getElementById("btnOpenRoot").addEventListener("click", () => {
    if (appState.state) invoke("open_path", { path: appState.state.root_dir });
  });
  document.getElementById("btnOpenLogs").addEventListener("click", () => {
    if (appState.state) invoke("open_path", { path: appState.state.root_dir + "\\logs" });
  });
  document.getElementById("btnQuickBackup").addEventListener("click", async () => {
    try {
      const res = await invoke("backup_saves", { label: "快捷备份" });
      toast(`存档已备份至 ${res.folder}`);
    } catch (e) { toast(e.message, true); }
  });

  const pickRootFlow = async () => {
    try {
      const r = await invoke("pick_folder", { title: "选择包含 vodka.exe 的启动器目录" });
      if (r.path) {
        const res = await invoke("set_root_dir", { dir: r.path });
        if (res.build_label) document.getElementById("sidebarKernelText").textContent = res.build_label;
        renderState(res.state);
        refreshLogs();
        refreshHealth();
        toast("已切换启动器目录！");
      }
    } catch (e) { toast(e.message, true); }
  };

  const pickGameFlow = async () => {
    try {
      const r = await invoke("pick_folder", { title: "选择包含 game_scarlett_master.exe 的游戏本体目录" });
      if (r.path) {
        const res = await invoke("set_game_dir", { dir: r.path });
        renderState(res.state);
        toast("游戏本体目录已保存！");
      }
    } catch (e) { toast(e.message, true); }
  };

  document.getElementById("btnPickRoot").addEventListener("click", pickRootFlow);
  document.getElementById("btnSetupVodka").addEventListener("click", pickRootFlow);
  document.getElementById("btnSetupGame").addEventListener("click", pickGameFlow);
  document.getElementById("btnPickGameDir").addEventListener("click", pickGameFlow);

  const applySafeModeFlow = async () => {
    try {
      const res = await invoke("apply_preset", { preset: "safe_mode" });
      renderState(res.state);
      const cb = document.getElementById("crashBanner");
      if (cb) cb.classList.add("hidden");
      toast("已切换【🛡️ 防崩溃安全模式】：最低光追防挂死、关异步/HDR/实验开关并收紧显存预算！");
    } catch (e) { toast(e.message, true); }
  };

  const clearCacheFlow = async () => {
    try {
      const res = await invoke("clear_shader_cache");
      toast(res.message);
      refreshHealth();
    } catch (e) { toast(e.message, true); }
  };

  const exportDiagFlow = async () => {
    try {
      toast("正在打包硬件、配置与脱敏日志（绝不含存档）...");
      const res = await invoke("export_diag_zip");
      toast(res.message);
    } catch (e) { toast(e.message, true); }
  };

  document.getElementById("btnAutoHw").addEventListener("click", async () => {
    try {
      const res = await invoke("apply_preset", { preset: "auto" });
      renderState(res.state);
      const reason = appState.hardware ? appState.hardware.rec_preset_reason : "已按本机硬件完成自适应匹配";
      toast(reason);
    } catch (e) { toast(e.message, true); }
  });

  document.getElementById("btnSafeMode").addEventListener("click", applySafeModeFlow);
  document.getElementById("btnCrashSafe").addEventListener("click", applySafeModeFlow);
  document.getElementById("btnCrashClearCache").addEventListener("click", clearCacheFlow);
  document.getElementById("btnClearCacheHealth").addEventListener("click", clearCacheFlow);
  document.getElementById("btnCrashExportDiag").addEventListener("click", exportDiagFlow);
  document.getElementById("btnExportDiagHealth").addEventListener("click", exportDiagFlow);
  document.getElementById("btnCrashDismiss").addEventListener("click", () => {
    document.getElementById("crashBanner").classList.add("hidden");
  });

  document.getElementById("btnEnvClean").addEventListener("click", async () => {
    try {
      const res = await invoke("set_env_profile", { profile: "clean" });
      renderState(res.state);
      toast("已清零全部底层实验环境变量（最稳防崩溃状态）！");
    } catch (e) { toast(e.message, true); }
  });
  document.getElementById("btnEnvTurbo").addEventListener("click", async () => {
    try {
      const res = await invoke("set_env_profile", { profile: "turbo" });
      renderState(res.state);
      toast("已启用实测进阶加速环境变量组合（如遇 Device Removed 请点左侧清零）！");
    } catch (e) { toast(e.message, true); }
  });

  document.getElementById("btnRefreshLogs").addEventListener("click", refreshLogs);
  document.getElementById("selSessionA").addEventListener("change", renderAnalyzer);
  document.getElementById("selSessionB").addEventListener("change", renderAnalyzer);
  document.getElementById("btnSaveSettings").addEventListener("click", saveAllSettings);

  // Keybindings events
  document.querySelectorAll(".bind-preset-card").forEach((card) => {
    card.addEventListener("click", async () => {
      try {
        const fresh = await invoke("apply_bindings_preset", { preset: card.dataset.bindPreset });
        renderBindings(fresh);
        toast(`已一键套用【${card.querySelector("h3").textContent}】并写入生效！`);
      } catch (e) { toast(e.message, true); }
    });
  });
  document.getElementById("bindAimSens").addEventListener("input", (e) => {
    document.getElementById("lblAimSens").textContent = Number(e.target.value).toFixed(4);
  });
  document.getElementById("btnSaveBindings").addEventListener("click", saveBindingsAll);
  document.getElementById("btnOpenBindings").addEventListener("click", () => {
    if (appState.state) invoke("open_path", { path: appState.state.root_dir });
  });

  document.getElementById("btnCreateBackup").addEventListener("click", async () => {
    const label = document.getElementById("inpBackupLabel").value;
    try {
      const res = await invoke("backup_saves", { label });
      renderSavesMods(res.overview);
      document.getElementById("inpBackupLabel").value = "";
      toast(`存档快照 ${res.folder} 创建成功！`);
    } catch (e) { toast(e.message, true); }
  });

  document.getElementById("btnSaveSwap").addEventListener("click", async () => {
    if (!appState.swapCfg || !appState.swapCfg.exists) return;
    const cfg = {
      exists: true,
      mod_enabled: document.getElementById("swEnabled").checked,
      lucia: document.getElementById("swLucia").value.trim(),
      lucia_look: document.getElementById("swLuciaLook").value.trim(),
      jason: document.getElementById("swJason").value.trim(),
      jason_look: document.getElementById("swJasonLook").value.trim(),
      wardrobe: document.getElementById("swWardrobe").checked,
      swap_places: document.getElementById("swPlaces").checked,
    };
    try {
      const res = await invoke("save_protagonist_swap", { cfg });
      renderSavesMods(res.overview);
      toast("主角换模配置已保存！");
    } catch (e) { toast(e.message, true); }
  });

  document.getElementById("btnRunHealth").addEventListener("click", refreshHealth);
  document.getElementById("btnClearTerm").addEventListener("click", () => {
    document.getElementById("liveTerminal").textContent = "[中国人能飞] 终端已清屏";
  });

  for (const [id, mode] of [["btnPrepFast", "fast"], ["btnPrepBal", "balanced"], ["btnPrepFull", "full"]]) {
    document.getElementById(id).addEventListener("click", async () => {
      try {
        const res = await invoke("prepare_shaders", { mode });
        appState.running = true;
        renderRunButtons();
        appendTerminal(`[中国人能飞] 着色器预热 (${mode}) 已启动 (PID ${res.pid})...`);
        toast(`着色器预热 (${mode}) 已启动`);
      } catch (e) { toast(e.message, true); }
    });
  }

  // Initial bootstrap
  try {
    const boot = await invoke("get_bootstrap");
    appState.running = !!boot.running;
    appState.buildId = boot.build_id;
    appState.buildLabel = boot.build_label;
    document.getElementById("sidebarKernelText").textContent = boot.build_label;
    renderHardware(boot.hardware);
    renderState(boot.state);
    renderRunButtons();
    renderGpu(boot.gpu);
    refreshLogs();
    refreshHealth();
  } catch (e) {
    toast("初始化失败: " + e.message, true);
  }

  // Live GPU polling every 4.5s
  setInterval(async () => {
    try {
      const d = await invoke("get_gpu_live");
      renderGpu(d.gpu);
      if (d.running !== appState.running) {
        appState.running = d.running;
        renderRunButtons();
      }
    } catch (_) {}
  }, 4500);
}

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", bootApp);
} else {
  bootApp();
}
})();
