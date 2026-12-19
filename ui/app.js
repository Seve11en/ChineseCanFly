// 中国人能飞 2.0 — 三引擎融合启动器前端控制器 (Pure ES6, Zero Dependencies)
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
  engines: null,
  hardware: null,
  running: false,
  swapCfg: null,
  bindingsCfg: null,
  listeningKey: null,
  lastScan: null,
  updateInfo: null,
  modalEngineId: null,
  modalVersions: [],
  runtimeOverview: null,
  deployingRuntime: false,
};

function escHtml(s) {
  return String(s || "").replace(/[&<>"']/g, (c) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
  }[c]));
}

function setVal(id, v) {
  const el = document.getElementById(id);
  if (!el) return;
  const opts = [...el.options];
  if (opts.some((o) => o.value === v)) {
    el.value = v;
    return;
  }
  // Numeric-equivalent match (e.g. "1" -> "1.0", "0" -> "0.0") so saved settings.ini always restores cleanly
  const num = Number(v);
  if (v !== "" && !Number.isNaN(num)) {
    const hit = opts.find((o) => o.value !== "" && !Number.isNaN(Number(o.value)) && Number(o.value) === num);
    if (hit) el.value = hit.value;
  }
}

function toast(msg, isErr = false) {
  const wrap = document.getElementById("toastWrap");
  if (!wrap) return;
  const el = document.createElement("div");
  el.className = "toast" + (isErr ? " err" : "");
  el.textContent = msg;
  wrap.appendChild(el);
  setTimeout(() => el.remove(), 3800);
}

function appendTerminal(line) {
  const term = document.getElementById("liveTerminal");
  if (!term) return;
  if (term.textContent.length > 60000) {
    term.textContent = term.textContent.slice(-30000);
  }
  term.textContent += "\n" + line;
  term.scrollTop = term.scrollHeight;
}

window.__viceEvent = (name, payload) => {
  if (name === "log_line") {
    appendTerminal(payload.line);
  } else if (name === "runtime_progress") {
    renderRuntimeProgress(payload);
  } else if (name === "update_progress") {
    renderUpdateProgress(payload);
  } else if (name === "proc_exit") {
    appState.running = false;
    renderRunButtons();
    if (payload.warmup_done) {
      document.getElementById("warmupBanner")?.classList.add("hidden");
      toast("着色器满核预热完成！现在启动游戏丝滑零卡顿！");
    }
    if (payload.session_summary) {
      renderSessionSummary(payload.session_summary);
    }
    if (payload.device_removed) {
      const cb = document.getElementById("crashBanner");
      if (cb) cb.classList.remove("hidden");
      toast("检测到显卡驱动重置（Device Removed），已弹出防崩溃修复建议！", true);
    } else if (payload.report && payload.report.crashed_with_mods) {
      toast(`检测到开启 ${payload.report.active_mods_count} 个 MOD 时异常退出，首页已提供一键无 MOD 安全重试！`, true);
    } else if (!payload.warmup_done) {
      toast(`进程已结束 (${payload.kind}, exit=${payload.code})`);
    }
  }
};

function switchTab(tabId) {
  document.querySelectorAll(".nav-btn").forEach((b) => b.classList.toggle("active", b.dataset.tab === tabId));
  document.querySelectorAll(".tab-panel").forEach((p) => p.classList.toggle("active", p.id === `tab-${tabId}`));
  if (tabId === "bindings") refreshBindings();
  if (tabId === "saves") refreshSavesMods();
  if (tabId === "health") refreshHealth();
}

function activeEngineCard() {
  if (!appState.engines || !appState.engines.engines) return null;
  return (
    appState.engines.engines.find((e) => e.id === appState.engines.active_engine) ||
    appState.engines.engines[0] ||
    null
  );
}

function renderRunButtons() {
  const btnPlay = document.getElementById("btnLaunchMain");
  const btnStop = document.getElementById("btnStopMain");
  const title = document.getElementById("btnLaunchTitle");
  const sub = document.getElementById("btnLaunchSub");
  const card = activeEngineCard();
  if (appState.running) {
    btnPlay.disabled = true;
    title.textContent = "游戏运行中...";
    sub.textContent = "可在「体检与终端」查看实时输出";
    btnStop.classList.remove("hidden");
  } else {
    btnPlay.disabled = false;
    title.textContent = "启动游戏";
    sub.textContent = card
      ? `${card.title} · ${card.active_version || "未安装内核"}`
      : "载入当前启动项";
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
    document.getElementById("gpuMiniVram").textContent = `${(gpu.vram_used_mb / 1024).toFixed(1)}/${(gpu.vram_total_mb / 1024).toFixed(1)} GB`;
    document.getElementById("gpuMiniPower").textContent = `${gpu.power_w}W · ${gpu.clock_mhz}MHz`;
  } else {
    document.getElementById("gpuMiniTemp").textContent = "独显";
    document.getElementById("gpuMiniBar").style.width = "100%";
    document.getElementById("gpuMiniVram").textContent = `显存 ${(gpu.vram_total_mb / 1024).toFixed(1)} GB`;
    document.getElementById("gpuMiniPower").textContent = "跨品牌兼容模式";
  }
}

/* ==================== THREE CORE ENGINE CARDS ==================== */
function shaBadgeHtml(status) {
  if (status === "verified") return `<span class="tag tag-ok">SHA-256 已验签</span>`;
  if (status === "mismatch") return `<span class="tag tag-bad">哈希异常·禁启</span>`;
  if (status === "local") return `<span class="tag tag-info">本地就绪</span>`;
  if (status === "locked") return `<span class="tag tag-locked">未点亮 · 仅限 Linux</span>`;
  return `<span class="tag tag-warn">待安装</span>`;
}

function renderEngines(engOv) {
  if (!engOv) return;
  appState.engines = engOv;
  const grid = document.getElementById("engineGrid");
  const linuxDock = document.getElementById("linuxPortDock");
  const active = activeEngineCard();

  // Sidebar kernel status badge
  const sideText = document.getElementById("sidebarKernelText");
  const sideDot = document.getElementById("sidebarKernelDot");
  if (active && sideText) {
    sideText.textContent = active.installed
      ? `${active.title} · ${active.active_version}`
      : `${active.title}（待安装）`;
    if (sideDot) {
      sideDot.className = "dot " + (active.sha_status === "verified" ? "dot-green" : active.installed ? "dot-cyan" : "dot-gold");
    }
  }

  const allEngines = engOv.engines || [];
  const coreEngines = allEngines.filter((e) => !e.platform_only);
  const linuxPorts = allEngines.filter((e) => e.platform_only === "linux");

  if (grid) {
    grid.innerHTML = coreEngines.map((e) => {
      const isActive = e.id === engOv.active_engine;
      const shaShort = e.sha256 ? `${e.sha256.slice(0, 12)}...` : "尚未安装内核文件";
      const verLabel = e.installed ? e.active_version : "点击下方选版本或一键升级";
      const instCnt = (e.installed_versions || []).length;
      const hwRecTag = e.is_hw_recommended
        ? `<span class="tag tag-ok" title="${escHtml(e.hw_recommend_reason)}">★ 本机推荐</span>`
        : "";
      const activeTag = isActive
        ? `<span class="tag tag-info">当前启用</span>`
        : `<span class="tag badge-neutral">${escHtml(e.badge)}</span>`;
      return `
        <div class="engine-card ${isActive ? "active" : ""}" data-engine-id="${escHtml(e.id)}">
          <div class="engine-head">
            <div class="engine-title">${escHtml(e.title)}</div>
            <div class="btn-row" style="gap:5px">${hwRecTag}${activeTag}</div>
          </div>
          <div class="engine-sub">${escHtml(e.subtitle)}</div>
          <div class="engine-meta">
            <div class="engine-meta-row">
              <span class="engine-ver-text" title="${escHtml(verLabel)}">${escHtml(verLabel)}</span>
              ${shaBadgeHtml(e.sha_status)}
            </div>
            <div class="engine-meta-row">
              <span class="muted" style="color:#93c5fd;overflow:hidden;text-overflow:ellipsis;white-space:nowrap" title="${escHtml(e.adaptive_label)}">自适应：${escHtml(e.adaptive_label || e.version_family)}</span>
            </div>
            <div class="engine-meta-row">
              <span class="engine-sha mono">SHA: ${escHtml(shaShort)}</span>
              <span class="muted">本地 ${instCnt} 版</span>
            </div>
          </div>
          <div class="engine-actions">
            <button type="button" class="btn-safe btn-sm" data-act="upgrade" data-eid="${escHtml(e.id)}">⚡ 一键升级</button>
            <button type="button" class="btn-ghost btn-sm" data-act="versions" data-eid="${escHtml(e.id)}">☰ 一键选版本</button>
          </div>
        </div>
      `;
    }).join("");

    grid.querySelectorAll(".engine-card").forEach((el) => {
      el.addEventListener("click", async (ev) => {
        if (ev.target.closest("button")) return;
        const eid = el.dataset.engineId;
        if (!eid || eid === engOv.active_engine) return;
        try {
          const res = await invoke("select_engine", { engine_id: eid });
          renderState(res.state);
          renderEngines(res.engines);
          const cur = activeEngineCard();
          toast(`已切换【${cur?.title || eid}】底层参数已按版本自适应（已保留你的手动分辨率/插帧/锁帧）`);
        } catch (err) {
          toast(err.message, true);
        }
      });
    });

    grid.querySelectorAll('button[data-act="upgrade"]').forEach((btn) => {
      btn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        runEngineUpgrade(btn.dataset.eid, btn);
      });
    });

    grid.querySelectorAll('button[data-act="versions"]').forEach((btn) => {
      btn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        openVersionModal(btn.dataset.eid);
      });
    });
  }

  if (linuxDock) {
    const hostLabel = (engOv.host_os || "windows").toUpperCase();
    linuxDock.innerHTML = linuxPorts.map((e) => {
      const lit = Boolean(e.platform_supported);
      const isActive = lit && e.id === engOv.active_engine;
      const stateClass = lit ? (isActive ? "lit active" : "lit") : "unlit";
      const ledClass = lit ? "port-led lit" : "port-led off";
      const statusBadge = !lit
        ? `<span class="tag tag-locked">未点亮 · 仅限 Linux（当前 ${escHtml(hostLabel)}）</span>`
        : isActive
          ? `<span class="tag tag-info">Linux 已点亮 · 当前启用</span>`
          : `<span class="tag tag-ok">Linux 已点亮 · 可切换</span>`;
      const hwRecTag = lit && e.is_hw_recommended
        ? `<span class="tag tag-ok" title="${escHtml(e.hw_recommend_reason)}">★ 本机推荐</span>`
        : "";
      const verText = !lit
        ? "等待 Linux 环境点亮（需 Linux + AVX2 + AMD RDNA 2/3/4）"
        : e.installed
          ? `当前版本：${e.active_version}`
          : "已点亮，可从 Radicle 拉取源码或选择提交版本";
      return `
        <div class="linux-port-card ${stateClass}" data-engine-id="${escHtml(e.id)}" data-lit="${lit ? "1" : "0"}" title="${escHtml(lit ? e.adaptive_summary : e.platform_lock_reason)}">
          <div class="linux-port-left">
            <div class="linux-port-head">
              <span class="${ledClass}" aria-hidden="true"></span>
              <span class="linux-port-title">${escHtml(e.title)}</span>
              <span class="tag tag-linux-chip">LINUX 独立端口</span>
              ${hwRecTag}
              ${statusBadge}
            </div>
            <div class="linux-port-sub">${escHtml(e.subtitle)}</div>
            <div class="linux-port-meta">
              <span class="mono">Radicle: ${escHtml(e.radicle_id || e.repo_label)}</span>
              <span class="linux-port-sep">·</span>
              <span>${escHtml(verText)}</span>
            </div>
          </div>
          <div class="linux-port-actions">
            <button type="button" class="btn-safe btn-sm" data-act="upgrade" data-eid="${escHtml(e.id)}" ${lit ? "" : "disabled"} title="${lit ? "拉取最新提交并编译升级" : escHtml(e.platform_lock_reason)}">⚡ 一键升级</button>
            <button type="button" class="btn-ghost btn-sm" data-act="versions" data-eid="${escHtml(e.id)}" ${lit ? "" : "disabled"} title="${lit ? "查看 Radicle 提交版本列表" : escHtml(e.platform_lock_reason)}">☰ 选版本</button>
            <button type="button" class="btn-soft btn-sm" data-act="open-repo" data-url="${escHtml(e.releases_url)}" title="在浏览器打开官方 Radicle 项目页">↗ Radicle 仓库</button>
          </div>
        </div>
      `;
    }).join("");

    linuxDock.querySelectorAll(".linux-port-card").forEach((el) => {
      el.addEventListener("click", async (ev) => {
        if (ev.target.closest("button")) return;
        const eid = el.dataset.engineId;
        const lit = el.dataset.lit === "1";
        const cardObj = linuxPorts.find((x) => x.id === eid);
        if (!lit) {
          toast(cardObj?.platform_lock_reason || "该端口仅在 Linux 系统下点亮，当前系统为 Windows", true);
          return;
        }
        if (!eid || eid === engOv.active_engine) return;
        try {
          const res = await invoke("select_engine", { engine_id: eid });
          renderState(res.state);
          renderEngines(res.engines);
          const cur = activeEngineCard();
          toast(`已切换【${cur?.title || eid}】`);
        } catch (err) {
          toast(err.message, true);
        }
      });
    });

    linuxDock.querySelectorAll('button[data-act="upgrade"]').forEach((btn) => {
      btn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        runEngineUpgrade(btn.dataset.eid, btn);
      });
    });

    linuxDock.querySelectorAll('button[data-act="versions"]').forEach((btn) => {
      btn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        openVersionModal(btn.dataset.eid);
      });
    });

    linuxDock.querySelectorAll('button[data-act="open-repo"]').forEach((btn) => {
      btn.addEventListener("click", async (ev) => {
        ev.stopPropagation();
        const url = btn.dataset.url;
        if (!url) return;
        try {
          await invoke("open_url", { url });
        } catch (err) {
          toast(err.message, true);
        }
      });
    });
  }

  renderHeroSummary();
  renderRunButtons();

  // Keep preset subtitle & DLSS 5 status synced with active Engine × Version 3D adaptation
  const presetSub = document.getElementById("presetSubText");
  if (presetSub && active && active.adaptive_summary) {
    presetSub.textContent = `${active.adaptive_summary}（切引擎保留手动分辨率/锁帧/插帧，点下方预设或「一键智能匹配」按当前版本重算）`;
  }
  const dlssBadge = document.getElementById("dlss5StatusBadge");
  if (dlssBadge && active) {
    if (!active.supports_dlss5) {
      dlssBadge.textContent = `当前启动项（${active.title}）不使用 DLSS 5`;
      dlssBadge.className = "tag badge-neutral";
    } else if (appState.state) {
      dlssBadge.textContent = appState.state.has_dlss5_nr_dll ? "已检测到 nvngx_dlssnr.dll" : "未检测到 DLSS 5 组件";
      dlssBadge.className = "tag " + (appState.state.has_dlss5_nr_dll ? "tag-ok" : "tag-warn");
    }
  }
  syncDlss5PresetButtons();
  refreshRuntimeOverview();
}

function getDlss5SystemRecommendation() {
  const hw = appState.hardware || {};
  const st = appState.state || {};
  const card = activeEngineCard();
  if (card && !card.supports_dlss5) {
    return {
      mode: "off",
      hint: `推荐：关闭（当前启动项「${card.title}」不使用 DLSS 5）`,
      toast: `当前启动项「${card.title}」不使用 DLSS 5，已为你关闭并还原默认！`,
    };
  }
  if (hw.gpu_vendor && hw.gpu_vendor !== "nvidia") {
    return {
      mode: "off",
      hint: "推荐：关闭（非 NVIDIA 显卡不支持 DLSS 5 神经渲染）",
      toast: "检测到非 NVIDIA 显卡，已为你关闭 DLSS 5 并还原默认！",
    };
  }
  if (!st.has_dlss5_nr_dll) {
    return {
      mode: "off",
      hint: "推荐：关闭（当前目录未检测到 nvngx_dlssnr.dll 组件）",
      toast: "未检测到 nvngx_dlssnr.dll 组件，已为你关闭 DLSS 5 并还原默认！",
    };
  }
  if ((hw.vram_gb || 0) < 12) {
    return {
      mode: "off",
      hint: `推荐：关闭（本机显存 ${hw.vram_gb || 8}G，关闭以保障稳帧防爆显存）`,
      toast: `本机显存 ${hw.vram_gb || 8}G 偏紧，已为你关闭 DLSS 5 以保证稳帧！`,
    };
  }
  return {
    mode: "rec75",
    hint: `推荐：75% 流畅预设（${(hw.gpu_name || "RTX").replace("NVIDIA GeForce ", "")} · ${hw.vram_gb}G 显存 · 当前启动项已原生支持）`,
    toast: `已按本机 ${hw.vram_gb}G 显存与当前启动项自动匹配「75% 流畅预设」！`,
  };
}

function syncDlss5PresetButtons() {
  const nrOn = document.getElementById("iniNrOn")?.value || "off";
  const scale = document.getElementById("iniNrScale")?.value || "100%";
  const preset = document.getElementById("iniNrPreset")?.value || "1";
  const style = document.getElementById("iniNrStyle")?.value || "0";

  let activeBtnId = null;
  if (nrOn !== "on") {
    activeBtnId = "btnDlss5Reset";
  } else if (style === "1" || preset === "2") {
    activeBtnId = "btnDlss5Cinema";
  } else if (scale === "75%" && preset === "1" && style === "0") {
    activeBtnId = "btnDlss5Rec75";
  }

  for (const id of ["btnDlss5Reset", "btnDlss5Rec75", "btnDlss5Cinema"]) {
    const el = document.getElementById(id);
    if (!el) continue;
    const isGreen = id === activeBtnId;
    el.classList.toggle("btn-safe", isGreen);
    el.classList.toggle("btn-ghost", !isGreen);
  }

  const hintEl = document.getElementById("dlss5RecHint");
  if (hintEl) {
    hintEl.textContent = getDlss5SystemRecommendation().hint;
  }
}

async function runEngineUpgrade(engineId, btnEl) {
  const orig = btnEl ? btnEl.textContent : "";
  if (btnEl) {
    btnEl.disabled = true;
    btnEl.textContent = "⏳ 升级中...";
  }
  toast("正在联网检测该启动项最新版本（自动优选国内镜像）...");
  try {
    const res = await invoke("upgrade_engine", { engine_id: engineId });
    if (res.state) renderState(res.state);
    if (res.engines) renderEngines(res.engines);
    toast(res.message);
  } catch (e) {
    toast(e.message, true);
  } finally {
    if (btnEl) {
      btnEl.disabled = false;
      btnEl.textContent = orig;
    }
  }
}

async function openVersionModal(engineId) {
  appState.modalEngineId = engineId;
  const modal = document.getElementById("versionModal");
  const title = document.getElementById("verModalTitle");
  const sub = document.getElementById("verModalSub");
  const warn = document.getElementById("verModalWarn");
  const list = document.getElementById("verModalList");
  const card = (appState.engines?.engines || []).find((e) => e.id === engineId);

  title.textContent = `${card ? card.title : engineId} · 一键选择版本`;
  sub.textContent = `上游源：${card ? card.repo_label : ""} · 正在实时查询在线可用版本与本地已安装版本...`;
  warn.classList.add("hidden");
  list.innerHTML = `<div class="muted" style="padding:18px;text-align:center">⏳ 正在拉取开源仓库可用版本列表...</div>`;
  modal.classList.remove("hidden");

  try {
    const res = await invoke("fetch_engine_versions", { engine_id: engineId });
    appState.modalVersions = res.versions || [];
    sub.textContent = `上游源：${card ? card.repo_label : ""} · 共发现 ${appState.modalVersions.length} 个可用版本（切换版本绝不触碰共享存档与 MOD）`;
    if (res.warning) {
      warn.textContent = res.warning;
      warn.classList.remove("hidden");
    }
    renderModalVersionList();
  } catch (e) {
    list.innerHTML = `<div class="muted" style="padding:18px;color:#fca5a5">拉取失败：${escHtml(e.message)}</div>`;
  }
}

function renderModalVersionList() {
  const list = document.getElementById("verModalList");
  const vers = appState.modalVersions || [];
  if (vers.length === 0) {
    list.innerHTML = `<div class="muted" style="padding:18px;text-align:center">暂未获取到可用版本，可点击右上角「导入本地 EXE」直接绑定内核文件。</div>`;
    return;
  }
  list.innerHTML = vers.map((v, idx) => {
    const statusTag = v.is_active
      ? `<span class="tag tag-info">当前使用</span>`
      : v.installed
        ? `<span class="tag tag-ok">本地已装</span>`
        : `<span class="tag badge-neutral">在线可装</span>`;
    const pinTag = v.is_pinned_verified
      ? (v.sha_status === "verified" ? `<span class="tag tag-ok">官方验签</span>` : `<span class="tag tag-warn">强制验签</span>`)
      : "";
    const metaParts = [
      v.published_at ? `日期：${v.published_at}` : "",
      v.size_mb > 0 ? `${v.size_mb} MB` : "",
      v.source ? `来源：${v.source}` : "",
      v.sha256 ? `SHA256: ${v.sha256.slice(0, 12)}` : "",
    ].filter(Boolean).join(" · ");
    const btnLabel = v.is_active ? "当前版本" : v.installed ? "一键切换" : "一键下载并切换";
    return `
      <div class="ver-row ${v.is_active ? "active-ver" : ""}">
        <div class="ver-info">
          <div class="ver-title">
            <span>${escHtml(v.tag)}</span>
            <span class="muted" style="font-weight:500">${escHtml(v.name !== v.tag ? v.name : "")}</span>
            ${statusTag}${pinTag}
          </div>
          <div class="ver-meta">${escHtml(metaParts)}</div>
          ${v.notes ? `<div class="ver-notes" title="${escHtml(v.notes)}">${escHtml(v.notes)}</div>` : ""}
        </div>
        <button type="button" class="${v.is_active ? "btn-ghost" : v.installed ? "btn-safe" : "btn-primary"} btn-sm"
          ${v.is_active ? "disabled" : ""} onclick="window.applyModalVersion(${idx}, this)">${btnLabel}</button>
      </div>
    `;
  }).join("");
}

window.applyModalVersion = async (idx, btnEl) => {
  const v = appState.modalVersions[idx];
  const eid = appState.modalEngineId;
  if (!v || !eid) return;
  const orig = btnEl.textContent;
  btnEl.disabled = true;
  btnEl.textContent = v.installed ? "切换中..." : "下载中...";
  try {
    const res = await invoke("install_engine_version", {
      engine_id: eid,
      tag: v.tag,
      name: v.name || v.tag,
      download_url: v.download_url || "",
    });
    renderState(res.state);
    renderEngines(res.engines);
    toast(res.message);
    document.getElementById("versionModal").classList.add("hidden");
  } catch (e) {
    toast(e.message, true);
    btnEl.disabled = false;
    btnEl.textContent = orig;
  }
};

/* ==================== HARDWARE & STATE ==================== */
function zhUpscalerName(u) {
  return ({ dlss: "DLSS", fsr: "FSR 3.1", xess: "XeSS 2", off: "原厂 TAAU" })[u] || u;
}
function zhModeName(m) {
  return ({ native: "原生 100%", "ultra quality": "超高", quality: "质量", balanced: "平衡", performance: "性能" })[m] || m;
}
function zhFgName(f) {
  return ({ off: "关闭", "2x": "2倍插帧", "3x": "3倍插帧", "4x": "4倍插帧" })[f] || f;
}

function renderHeroSummary() {
  const st = appState.state;
  const card = activeEngineCard();
  if (!st) return;
  const ini = st.settings_ini || {};
  const fg = ini.frame_generation || "off";
  const fps = ini.frame_rate || "60";
  const mode = ini.upscaler_mode || "native";
  const up = ini.upscaler || "dlss";

  const titleEl = document.getElementById("heroTitle");
  const descEl = document.getElementById("heroSummary");
  const tagsEl = document.getElementById("heroTags");
  if (titleEl) {
    titleEl.textContent = card ? `中国人能飞 · ${card.title}` : "中国人能飞 启动台";
  }
  if (descEl) {
    descEl.textContent = card && card.installed
      ? `当前内核版本：${card.active_version} ｜ 分辨率 ${st.resolution} · ${zhUpscalerName(up)} (${zhModeName(mode)}) · 锁帧 ${fps} FPS · 插帧${zhFgName(fg)}`
      : "当前启动项尚未安装内核，请点击下方卡片「一键选版本」或「一键升级」获取。";
  }
  if (tagsEl) {
    const tags = [
      st.resolution,
      st.rt === "hardware" ? "硬件光追" : "光追关",
      `${zhUpscalerName(up)} · ${zhModeName(mode)}`,
      `锁帧 ${fps} FPS`,
      fg === "off" ? "零延迟无插帧" : zhFgName(fg),
      ...(card ? card.effective_env_summary.slice(0, 2) : []),
    ];
    tagsEl.innerHTML = tags.map((t) => `<span>${escHtml(t)}</span>`).join("");
  }
}

function renderHardware(hw) {
  if (!hw) return;
  appState.hardware = hw;
  const shortGpu = hw.gpu_name.replace("NVIDIA GeForce ", "");
  const ramStr = hw.ram_total_gb > 0
    ? (hw.ram_speed_mt > 0 ? `${hw.ram_total_gb}G ${hw.ram_type} ${hw.ram_speed_mt}MT/s` : `${hw.ram_total_gb}G ${hw.ram_type || "内存"}`)
    : "内存检测中";
  const archTag = hw.cpu_arch_label ? ` · ${hw.cpu_arch_label}` : "";
  document.getElementById("hwTierBadge").textContent = hw.tier_badge;
  document.getElementById("hwBannerText").textContent =
    `本机识别：${shortGpu} (${hw.vram_gb}G) · ${hw.cpu_name} (${hw.cpu_threads}T${archTag}) · ${ramStr} · ${hw.monitor_width}×${hw.monitor_height} ${hw.monitor_hz}Hz`;
  document.getElementById("presetSubText").textContent =
    `智能推荐：${hw.rec_resolution} · ${zhUpscalerName(hw.rec_upscaler)} · 显存自动预算 ${hw.rec_card_budget} MB`;

  const estMap = hw.preset_estimates || {};
  document.querySelectorAll("#presetGrid .preset-card").forEach((card) => {
    const est = estMap[card.dataset.preset];
    if (!est) return;
    const badgeEl = card.querySelector(".preset-badge");
    if (badgeEl) {
      badgeEl.textContent = est.badge_text;
      badgeEl.className = "preset-badge " + (est.badge_kind === "rec" ? "badge-rec" : est.badge_kind === "tight" ? "badge-tight" : est.badge_kind === "warn" ? "badge-gold" : "badge-neutral");
    }
    const fpsEl = card.querySelector(".preset-fps");
    if (fpsEl) fpsEl.innerHTML = `${escHtml(est.est_fps_main)} <span>${escHtml(est.est_fps_sub)}</span>`;
    const descEl = card.querySelector("p");
    if (descEl) descEl.textContent = est.desc;
    const chipsEl = card.querySelector(".preset-chips");
    if (chipsEl && Array.isArray(est.chips)) {
      chipsEl.innerHTML = est.chips.map((c) => `<span>${escHtml(c)}</span>`).join("");
    }
  });

  applyDynamicOptionRules(hw);
  renderTroubleshootGuide(hw);
}

function applyDynamicOptionRules(hw) {
  const rules = (hw && hw.option_rules) || {};
  const selectMap = [
    ["cfgResolution", "resolution"],
    ["cfgConsole", "console"],
    ["cfgRt", "rt"],
    ["iniUpscaler", "upscaler"],
    ["iniFrameGen", "frame_generation"],
    ["iniFrameGenVendor", "frame_generator"],
    ["iniReflex", "reflex"],
    ["iniRR", "ray_reconstruction"],
  ];
  for (const [elId, prefix] of selectMap) {
    const sel = document.getElementById(elId);
    if (!sel) continue;
    for (const opt of sel.options) {
      if (!opt.dataset.baseText) opt.dataset.baseText = opt.textContent;
      const base = opt.dataset.baseText;
      const r = rules[`${prefix}:${opt.value}`];
      opt.disabled = false;
      if (!r) {
        opt.textContent = base;
        opt.title = "";
      } else if (r.status === "block") {
        opt.disabled = true;
        opt.textContent = `${base}（不可选）`;
        opt.title = r.reason;
      } else if (r.status === "warn") {
        opt.textContent = `${base}（不建议）`;
        opt.title = r.reason;
      } else if (r.status === "rec") {
        opt.textContent = `${base}（推荐）`;
        opt.title = r.reason;
      } else {
        opt.textContent = base;
      }
    }
  }
}

function renderTroubleshootGuide(hw) {
  const wrap = document.getElementById("troubleGuideGrid");
  if (!wrap) return;
  const list = (hw && hw.troubleshoot_guide) || [];
  if (list.length === 0) {
    wrap.innerHTML = `<div class="muted">等待硬件分析完成...</div>`;
    return;
  }
  wrap.innerHTML = list.map((t) => `
    <div class="trouble-card">
      <div class="trouble-sym">⚠️ ${escHtml(t.symptom)}</div>
      <div class="trouble-row"><span class="t-lbl t-close">先关闭：</span><span>${escHtml(t.close_first)}</span></div>
      <div class="trouble-row"><span class="t-lbl t-open">再设置：</span><span>${escHtml(t.open_or_set)}</span></div>
    </div>
  `).join("");
}

function renderState(st) {
  if (!st) return;
  appState.state = st;
  const ini = st.settings_ini || {};

  // Setup banner only when game exe is missing
  const setupBanner = document.getElementById("setupBanner");
  if (setupBanner) {
    setupBanner.classList.toggle("hidden", !!st.has_game_exe);
  }

  // Shared paths hub
  document.getElementById("stripGameDir").textContent = st.game_dir || "未设置（点击更改或全盘识别）";
  document.getElementById("stripDataDir").textContent = st.data_dir || "--";
  document.getElementById("stripModsDir").textContent = st.mods_dir || "--";
  document.getElementById("stripCacheDir").textContent = st.cache_dir || "--";
  const isExtCache = st.cache_dir && st.root_dir && !st.cache_dir.toLowerCase().startsWith(st.root_dir.toLowerCase());
  document.getElementById("btnResetLocalCache").classList.toggle("hidden", !isExtCache);

  // Quick FG & FPS pills
  const fgCur = ini.frame_generation && ini.frame_generation !== "off" ? ini.frame_generation : "__DELETE__";
  document.querySelectorAll("#quickFgGroup .q-btn").forEach((b) => b.classList.toggle("active", b.dataset.fg === fgCur));
  const fpsCur = ini.frame_rate || "60";
  document.querySelectorAll("#quickFpsGroup .q-btn").forEach((b) => b.classList.toggle("active", b.dataset.fps === fpsCur));

  // Preset cards highlight
  document.querySelectorAll("#presetGrid .preset-card").forEach((c) => c.classList.toggle("selected", c.dataset.preset === st.active_preset));

  // Settings form bindings (Basic Graphics + DLSS5 + HDR10)
  setVal("cfgResolution", st.resolution || "2560x1440");
  setVal("cfgDisplayMode", st.display_mode === "windowed" ? "windowed" : "borderless");
  setVal("cfgRt", st.rt || "hardware");
  setVal("cfgConsole", st.console || "series-s");
  setVal("iniUpscaler", ini.upscaler || "dlss");
  setVal("iniUpscalerMode", ini.upscaler_mode || "native");
  setVal("iniFrameRate", ini.frame_rate || "60");
  setVal("iniFrameGen", fgCur);
  setVal("iniFrameGenVendor", ini.frame_generator || (appState.hardware?.rec_frame_generator || "fsr"));
  setVal("iniReflex", ini.reflex || "off");

  setVal("iniDrawScale", ini.draw_scale || "__DELETE__");
  setVal("iniDensity", ini.crowd_density || "__DELETE__");
  const treeVal = ini.tree_tessellation_enabled === "on" ? "high_on" : ini.tree_quality === "low" ? "low_off" : "med_off";
  setVal("iniTree", treeVal);
  setVal("iniSharpen", ini.upscaler_sharpening || "off");
  setVal("iniRR", ini.ray_reconstruction || "off");
  setVal("iniMotionBlur", ini.motion_blur || "off");
  setVal("cfgDsStrength", st.ds_trigger_strength || "strong");
  setVal("cfgOverlayTheme", st.overlay_theme || "cyber");

  document.getElementById("cfgSkipIntro").checked = !!st.skip_intro;
  document.getElementById("cfgAllowTearing").checked = !!st.allow_tearing;
  document.getElementById("cfgPerfOverlay").checked = !!st.perf_overlay;
  document.getElementById("cfgSimpleOverlay").checked = !!st.simple_overlay;
  document.getElementById("cfgDsTriggers").checked = !!st.ds_triggers;
  document.getElementById("cfgDsHaptics").checked = !!st.ds_haptics;
  const elDsSpk = document.getElementById("cfgDsSpeaker");
  if (elDsSpk) elDsSpk.checked = st.ds_speaker !== false;
  const elDsRadio = document.getElementById("cfgDsPoliceRadio");
  if (elDsRadio) {
    elDsRadio.checked = st.ds_police_radio !== false;
    elDsRadio.disabled = st.ds_speaker === false;
  }
  setVal("cfgDsSpeakerGain", String(typeof st.ds_speaker_gain_db === "number" ? st.ds_speaker_gain_db : 6));

  // DLSS 5 & HDR10
  setVal("iniNrOn", ini.neural_rendering || "off");
  setVal("iniNrScale", ini.neural_rendering_scale || "100%");
  setVal("iniNrPreset", ini.neural_rendering_preset || "1");
  setVal("iniNrStyle", ini.neural_rendering_style || "0");
  setVal("iniNrIntensity", ini.neural_rendering_intensity || "1.0");
  setVal("iniNrLocalTone", ini.neural_rendering_local_tone || "1.0");
  setVal("iniNrLocalStruct", ini.neural_rendering_local_structure || "1.0");
  setVal("iniNrSkin", ini.neural_rendering_skin_structure || "0.5");
  setVal("iniNrColor", ini.neural_rendering_color || "1.0");
  setVal("iniNrContrast", ini.neural_rendering_contrast || "1.0");
  setVal("iniNrExposure", ini.neural_rendering_exposure || "0.0");
  const gMask = (ini.neural_rendering_auto_mask || "on") === "off" ? "off" : "on";
  const gUi = (ini.neural_rendering_ui_correction || "on") === "off" ? "off" : "on";
  setVal("iniNrGuards", `${gMask}_${gUi}`);

  const dlssBadge = document.getElementById("dlss5StatusBadge");
  if (dlssBadge) {
    dlssBadge.textContent = st.has_dlss5_nr_dll ? "已检测到 nvngx_dlssnr.dll" : "未检测到 DLSS 5 组件";
    dlssBadge.className = "tag " + (st.has_dlss5_nr_dll ? "tag-ok" : "tag-warn");
  }
  syncDlss5PresetButtons();

  setVal("iniHdrEnable", ini.hdr || "off");
  setVal("iniHdrPeak", ini.hdr_peak_brightness || "__DELETE__");
  setVal("iniHdrPaperWhite", ini.hdr_paper_white || "__DELETE__");
  setVal("iniHdrBright", ini.hdr_brightness || "__DELETE__");
  setVal("iniHdrBlack", ini.hdr_black_level || "__DELETE__");
  setVal("cfgHdrMaxNits", String(st.hdr_max_nits || 0));

  const hw = appState.hardware;
  const hdrBadge = document.getElementById("hdrDxgiBadge");
  const hdrDetail = document.getElementById("hdrDxgiDetail");
  if (hw && hdrBadge && hdrDetail) {
    if (hw.hdr_supported) {
      hdrBadge.textContent = hw.hdr_active ? "系统 HDR 已开启" : "显示器支持 HDR10";
      hdrBadge.className = "tag " + (hw.hdr_active ? "tag-ok" : "tag-warn");
      hdrDetail.textContent = `DXGI 检测峰值亮度：${hw.hdr_max_nits || 1000} nits（${hw.hdr_active ? "可直接开启 HDR10" : "请先在 Windows 显示设置中打开 HDR"}）`;
    } else {
      hdrBadge.textContent = "SDR 显示器";
      hdrBadge.className = "tag badge-neutral";
      hdrDetail.textContent = "当前显示器未报告 HDR10 支持，建议保持关闭（SDR）。";
    }
  }

  renderHeroSummary();
}

/* ==================== KEYBINDINGS ==================== */
const BIND_GROUPS = [
  {
    title: "步行与战斗（侠盗猎车五核心操控）",
    items: [
      { key: "MoveUp", label: "前进 / 油门", sub: "常规移动" },
      { key: "MoveDown", label: "后退 / 刹车", sub: "常规移动" },
      { key: "MoveLeft", label: "向左 / 左转", sub: "常规移动" },
      { key: "MoveRight", label: "向右 / 右转", sub: "常规移动" },
      { key: "RT", label: "射击 / 开火", sub: "主开火键" },
      { key: "LT", label: "瞄准 / 聚焦", sub: "主瞄准键" },
      { key: "Sprint", label: "自动冲刺键", sub: "按住奔跑" },
      { key: "A", label: "奔跑 / 确认", sub: "手柄 A" },
      { key: "X", label: "跳跃 / 攀爬", sub: "手柄 X" },
      { key: "B", label: "换弹 / 返回", sub: "手柄 B" },
      { key: "RB", label: "进入掩体", sub: "手柄 RB" },
      { key: "LB", label: "武器轮盘", sub: "手柄 LB" },
      { key: "LS", label: "潜行 / 下蹲", sub: "左摇杆下压" },
      { key: "RS", label: "向后看", sub: "右摇杆下压" },
      { key: "Focus", label: "特殊能力", sub: "双摇杆同按" },
      { key: "QuickThrow", label: "快速投掷", sub: "瞄准扔雷" },
      { key: "SwitchShoulder", label: "切换左右肩", sub: "瞄准切换" },
      { key: "Dive", label: "游泳下潜", sub: "水中专用" },
    ],
  },
  {
    title: "载具驾驶与飞行",
    items: [
      { key: "Y", label: "上车 / 下车", sub: "载具进出" },
      { key: "Horn", label: "汽车喇叭", sub: "经典 E 键" },
      { key: "Handbrake", label: "手刹 / 漂移", sub: "陆地载具" },
      { key: "Headlights", label: "开关车灯", sub: "远近光灯" },
      { key: "VehicleAim", label: "车内探头瞄准", sub: "不误触刹车" },
      { key: "AircraftPitchForward", label: "飞机机头下压", sub: "Num8" },
      { key: "AircraftPitchBack", label: "飞机机头上抬", sub: "Num5" },
      { key: "AircraftYawLeft", label: "飞机左偏航", sub: "方向舵左" },
      { key: "AircraftYawRight", label: "飞机右偏航", sub: "方向舵右" },
      { key: "AircraftGear", label: "飞机起落架", sub: "收放起落架" },
    ],
  },
  {
    title: "界面、视角与交互",
    items: [
      { key: "DpadRight", label: "场景交互 / 右键", sub: "互动触发" },
      { key: "View", label: "切换镜头视角", sub: "第一/三人称" },
      { key: "Menu", label: "暂停主菜单", sub: "系统菜单" },
      { key: "DpadUp", label: "拿出手机 / 上键", sub: "方向上" },
      { key: "DpadDown", label: "快捷导航 / 下键", sub: "方向下" },
      { key: "DpadLeft", label: "载具菜单 / 左键", sub: "方向左" },
      { key: "RightStickMouse", label: "鼠标模拟右摇杆", sub: "小游戏专用" },
    ],
  },
];

function zhKeyLabel(raw) {
  if (!raw || raw.toLowerCase() === "none") return "未绑定";
  const map = {
    mouse1: "鼠标左键", mouse2: "鼠标右键", mouse3: "鼠标中键", mouse4: "侧键4", mouse5: "侧键5",
    wheelup: "滚轮上", wheeldown: "滚轮下", space: "空格", shift: "Shift", lshift: "左Shift",
    rshift: "右Shift", ctrl: "Ctrl", lctrl: "左Ctrl", rctrl: "右Ctrl", alt: "Alt",
    capslock: "CapsLock", tab: "Tab", esc: "Esc", enter: "Enter", backspace: "退格",
    up: "↑", down: "↓", left: "←", right: "→",
  };
  return raw.split(",").map((p) => {
    const t = p.trim();
    const low = t.toLowerCase();
    if (map[low]) return map[low];
    if (/^num\d$/i.test(t)) return `小键盘 ${t.slice(3)}`;
    return t;
  }).join(" / ");
}

function eventToBindToken(e) {
  const c = e.code || "";
  if (c.startsWith("Key") && c.length === 4) return c.slice(3).toUpperCase();
  if (c.startsWith("Digit") && c.length === 6) return c.slice(5);
  if (c.startsWith("Numpad") && /^Numpad\d$/.test(c)) return "Num" + c.slice(6);
  if (/^F([1-9]|1[0-2])$/.test(c)) return c;
  const codeMap = {
    Space: "Space", ShiftLeft: "Shift", ShiftRight: "Shift", ControlLeft: "Ctrl", ControlRight: "Ctrl",
    AltLeft: "Alt", AltRight: "Alt", Tab: "Tab", CapsLock: "CapsLock", Enter: "Enter", Backspace: "Backspace",
    ArrowUp: "Up", ArrowDown: "Down", ArrowLeft: "Left", ArrowRight: "Right", Insert: "Insert",
    Home: "Home", End: "End", PageUp: "PageUp", PageDown: "PageDown", Minus: "Minus", Equal: "Equals",
    BracketLeft: "LBracket", BracketRight: "RBracket", Semicolon: "Semicolon", Quote: "Quote",
    Comma: "Comma", Period: "Period", Slash: "Slash", Backquote: "Grave", Backslash: "Backslash",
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
  document.querySelectorAll(".bind-preset-card").forEach((c) => c.classList.toggle("selected", c.dataset.bindPreset === cfg.active_preset));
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
          <div><div class="bind-label">${it.label}</div><div class="bind-sub">${it.sub} (${it.key})</div></div>
          <button class="keycap-btn" data-bind-key="${it.key}">${zhKeyLabel(val)}</button>
        </div>`;
      }).join("")}
    </div>
  `).join("");

  wrap.querySelectorAll(".keycap-btn").forEach((btn) => {
    btn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      stopListenKey();
      appState.listeningKey = btn.dataset.bindKey;
      btn.classList.add("listening");
      btn.textContent = "请按新键...";
    });
  });
}

function stopListenKey() {
  appState.listeningKey = null;
  document.querySelectorAll(".keycap-btn.listening").forEach((b) => {
    b.classList.remove("listening");
    const val = (appState.bindingsCfg && appState.bindingsCfg.keys[b.dataset.bindKey]) || "none";
    b.textContent = zhKeyLabel(val);
  });
}

function applyCapturedToken(token) {
  const k = appState.listeningKey;
  if (!k || !appState.bindingsCfg) return;
  appState.bindingsCfg.keys[k] = token;
  stopListenKey();
  const btn = document.querySelector(`.keycap-btn[data-bind-key="${k}"]`);
  if (btn) btn.textContent = zhKeyLabel(token);
  toast(`已暂存按键：${zhKeyLabel(token)}（点右上角“保存全部键位”立即生效）`);
}

window.addEventListener("keydown", (e) => {
  if (!appState.listeningKey) return;
  e.preventDefault(); e.stopPropagation();
  if (e.code === "Escape") return stopListenKey();
  if (e.code === "Delete") return applyCapturedToken("none");
  const tok = eventToBindToken(e);
  if (tok) applyCapturedToken(tok);
}, true);

window.addEventListener("mousedown", (e) => {
  if (!appState.listeningKey) return;
  if (e.target?.classList?.contains("listening")) return;
  e.preventDefault(); e.stopPropagation();
  const tok = ({ 0: "Mouse1", 1: "Mouse3", 2: "Mouse2", 3: "Mouse4", 4: "Mouse5" })[e.button];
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
    toast("全部键位已写入 bindings.ini！");
  } catch (e) { toast(e.message, true); }
}

/* ==================== SAVES & MODS ==================== */
async function refreshSavesMods() {
  try {
    const ov = await invoke("get_saves_mods");
    renderSavesMods(ov);
  } catch (e) { toast(e.message, true); }
}

function renderSavesMods(ov) {
  appState.swapCfg = ov.swap_cfg;
  document.getElementById("liveSaveStats").textContent = `（${ov.live_save_files} 文件 · ${ov.live_save_kb} KB）`;

  const bList = document.getElementById("backupList");
  bList.innerHTML = (!ov.backups || ov.backups.length === 0)
    ? `<div class="muted" style="padding:12px">暂无快照，点击右上角「创建存档快照」立即备份（每次启动与换内核前也会自动安全快照）</div>`
    : ov.backups.map((b) => {
      const lockBadge = b.locked ? `<span class="tag tag-lock">📌 已锁定</span>` : "";
      const autoBadge = b.auto ? `<span class="tag tag-auto">自动</span>` : "";
      const shaShort = b.sha256 ? ` · SHA ${b.sha256.slice(0, 8)}` : "";
      const titleLabel = b.label ? `${escHtml(b.label)} <span class="muted" style="font-weight:400;font-size:11.5px">(${escHtml(b.name)})</span>` : escHtml(b.name);
      return `
      <div class="list-row">
        <div>
          <div class="list-row-title">${titleLabel} ${lockBadge} ${autoBadge}</div>
          <div class="list-row-sub">${escHtml(b.modified)} · ${b.file_count} 文件 · ${b.size_kb} KB${escHtml(shaShort)}</div>
        </div>
        <div class="btn-row">
          <button class="btn-ghost btn-sm" onclick="toggleSaveLock('${escHtml(b.name)}', ${!b.locked})">${b.locked ? "解锁" : "📌锁定"}</button>
          <button class="btn-ghost btn-sm" onclick="renameSave('${escHtml(b.name)}', '${escHtml(b.label || "")}')">备注</button>
          <button class="btn-ghost btn-sm" onclick="restoreSave('${escHtml(b.name)}')">恢复</button>
          <button class="btn-danger btn-sm" ${b.locked ? "disabled title='已锁定章节，请先解锁'" : ""} onclick="deleteSave('${escHtml(b.name)}')">删除</button>
        </div>
      </div>`;
    }).join("");

  const activeBadge = document.getElementById("modActiveBadge");
  if (activeBadge) {
    activeBadge.textContent = `（启用 ${ov.active_mod_count || 0} / 共 ${(ov.mods || []).length}）`;
  }
  const btnSusp = document.getElementById("btnSuspendAllMods");
  const btnRest = document.getElementById("btnRestoreAllMods");
  if (btnSusp) btnSusp.classList.toggle("hidden", (ov.active_mod_count || 0) === 0);
  if (btnRest) {
    const showRest = !!ov.has_suspended_mods || ((ov.mods || []).some((m) => !m.enabled) && (ov.active_mod_count || 0) === 0);
    btnRest.classList.toggle("hidden", !showRest);
    btnRest.textContent = ov.has_suspended_mods ? `一键恢复全部 (${ov.suspended_mod_count})` : "一键恢复全部";
  }

  const mList = document.getElementById("modList");
  mList.innerHTML = (!ov.mods || ov.mods.length === 0)
    ? `<div class="muted" style="padding:12px">共享 mods 目录暂无 .dll / .asi 插件</div>`
    : ov.mods.map((m) => `
      <div class="list-row">
        <div>
          <div class="list-row-title">${escHtml(m.name)} <span class="tag ${m.enabled ? "tag-ok" : "tag-bad"}">${m.enabled ? "已启用" : "已禁用"}</span></div>
          <div class="list-row-sub">${escHtml(m.kind)} · ${escHtml(m.file_name)} · ${m.size_kb} KB</div>
        </div>
        <button class="btn-ghost btn-sm" onclick="toggleMod('${escHtml(m.file_name)}', ${!m.enabled})">${m.enabled ? "禁用" : "启用"}</button>
      </div>`).join("");

  const cList = document.getElementById("communityModList");
  if (cList) {
    cList.innerHTML = (ov.community_mods || []).map((cm) => `
      <div class="list-row">
        <div>
          <div class="list-row-title">${escHtml(cm.name)} ${cm.installed ? `<span class="tag tag-ok">${cm.enabled ? "已安装" : "已禁用"}</span>` : `<span class="tag tag-info">社区精选</span>`}</div>
          <div class="list-row-sub">${escHtml(cm.summary)} · ${escHtml(cm.compat_note)}</div>
        </div>
        <button class="btn-safe btn-sm" onclick="installCommunityMod('${escHtml(cm.repo)}', this)">${cm.installed ? "重装/更新" : "一键安装"}</button>
      </div>`).join("");
  }

  const sw = ov.swap_cfg;
  const wrap = document.getElementById("swapFormWrap");
  wrap.innerHTML = (!sw || !sw.exists)
    ? `<div class="muted">未检测到 protagonist-swap.ini</div>`
    : `
      <label class="chk-row" style="grid-column:span 2"><input type="checkbox" id="swEnabled" ${sw.mod_enabled ? "checked" : ""}/><span>启用主角换模（mod = on）</span></label>
      <label>女主替换角色<input class="input-text" id="swLucia" value="${escHtml(sw.lucia)}"/></label>
      <label>女主服装编号<input class="input-text" id="swLuciaLook" value="${escHtml(sw.lucia_look)}"/></label>
      <label>男主替换角色<input class="input-text" id="swJason" value="${escHtml(sw.jason)}"/></label>
      <label>男主服装编号<input class="input-text" id="swJasonLook" value="${escHtml(sw.jason_look)}"/></label>
      <label class="chk-row"><input type="checkbox" id="swWardrobe" ${sw.wardrobe ? "checked" : ""}/><span>允许衣柜/理发店</span></label>
      <label class="chk-row"><input type="checkbox" id="swPlaces" ${sw.swap_places ? "checked" : ""}/><span>过场同步替换</span></label>
      <div class="muted" style="grid-column:span 2;font-size:12px;line-height:1.5;margin-top:4px">
        提示：需在共享 MOD 目录启用 <code>protagonist-swap.dll</code> 才生效；换模若出现人物缺身体/皮肤透明（如部分 NPC 服装编号 15），请将服装编号改为 <code>0</code>。
      </div>
    `;

  document.getElementById("btnOpenSaves").onclick = () => invoke("open_path", { path: ov.live_saves_dir });
  document.getElementById("btnOpenMods").onclick = () => invoke("open_path", { path: ov.mods_dir });
}

window.toggleSaveLock = async (name, locked) => {
  try { const r = await invoke("toggle_save_lock", { name, locked }); renderSavesMods(r.overview); toast(r.message); }
  catch (e) { toast(e.message, true); }
};
window.renameSave = async (name, currentLabel) => {
  const label = window.prompt("请输入该存档快照的章节备注（留空清除）：", currentLabel || "");
  if (label === null) return;
  try { const r = await invoke("rename_save_backup", { name, label }); renderSavesMods(r.overview); toast(r.message); }
  catch (e) { toast(e.message, true); }
};
window.installCommunityMod = async (repo, btn) => {
  if (btn) { btn.disabled = true; btn.textContent = "下载校验中..."; }
  try {
    const r = await invoke("install_community_mod", { repo });
    renderSavesMods(r.overview);
    toast(r.message);
  } catch (e) {
    toast(e.message, true);
    if (btn) { btn.disabled = false; btn.textContent = "一键安装"; }
  }
};

window.restoreSave = async (name) => {
  try { const r = await invoke("restore_save", { name }); renderSavesMods(r.overview); toast(r.message); }
  catch (e) { toast(e.message, true); }
};
window.deleteSave = async (name) => {
  try { const r = await invoke("delete_save_backup", { name }); renderSavesMods(r.overview); toast(`已删除备份 ${name}`); }
  catch (e) { toast(e.message, true); }
};
window.toggleMod = async (file_name, enable) => {
  try { const r = await invoke("toggle_mod", { file_name, enable }); renderSavesMods(r.overview); toast(`${enable ? "已启用" : "已禁用"} ${file_name}`); }
  catch (e) { toast(e.message, true); }
};

async function runPcSaveModScan(silentHome = false) {
  const wrap = document.getElementById("scanResultsWrap");
  const title = document.getElementById("scanResultsTitle");
  const body = document.getElementById("scanResultsBody");
  if (!silentHome) {
    wrap.classList.remove("hidden");
    title.textContent = "正在跨盘识别游戏本体、存档、MOD 与着色器...";
    body.innerHTML = `<div class="muted" style="padding:10px">并行扫描全部磁盘中，请稍候...</div>`;
  }
  try {
    const disc = await invoke("scan_pc_saves_mods");
    appState.lastScan = disc;
    renderScanDiscovery(disc);
    if (silentHome) await handleAutoDiscoverResult(disc);
    return disc;
  } catch (e) {
    if (!silentHome) {
      body.innerHTML = `<div class="muted" style="color:#fca5a5">扫描失败：${escHtml(e.message)}</div>`;
      toast("扫描失败: " + e.message, true);
    }
    return null;
  }
}

async function handleAutoDiscoverResult(disc) {
  const st = appState.state;
  if (!disc || !st) return;
  const games = disc.game_dirs || [];
  const saves = disc.saves || [];
  const packs = disc.mod_packs || [];
  const caches = disc.shader_caches || [];

  if (!st.has_game_exe && games.length > 0) {
    try {
      const res = await invoke("set_game_dir", { dir: games[0].path });
      renderState(res.state);
      toast(`已自动跨盘识别游戏本体（${games[0].drive} 盘）！`);
    } catch (_) {}
  }
  const total = games.length + saves.length + packs.length + caches.length;
  const nb = document.getElementById("noSaveBanner");
  if (!nb) return;
  if (total === 0) return nb.classList.add("hidden");

  const parts = [];
  if (games.length) parts.push(`游戏本体 ${games.length} 处`);
  if (saves.length) parts.push(`存档 ${saves.length} 处`);
  if (packs.length) parts.push(`MOD ${packs.length} 处`);
  if (caches.length) parts.push(`着色器 ${caches.length} 处`);
  document.getElementById("noSaveBannerTitle").textContent = `已跨盘自动识别本机资产（${(disc.elapsed_ms / 1000).toFixed(2)}s）`;
  document.getElementById("noSaveBannerDesc").textContent = `发现：${parts.join(" · ")}，可一键继承到三引擎共享路径。`;
  document.getElementById("btnQuickMigrateAll").classList.remove("hidden");
  nb.classList.remove("hidden");
}

function renderScanDiscovery(disc) {
  const games = disc.game_dirs || [];
  const saves = disc.saves || [];
  const packs = disc.mod_packs || [];
  const caches = disc.shader_caches || [];
  document.getElementById("scanResultsTitle").textContent =
    `识别完成（${(disc.elapsed_ms / 1000).toFixed(2)}s）：游戏 ${games.length} · 存档 ${saves.length} · MOD ${packs.length} · 着色器 ${caches.length}`;

  let html = "";
  if (games.length) {
    html += `<div class="list-stack" style="margin-bottom:10px">` + games.map((g, i) => `
      <div class="list-row">
        <div><div class="list-row-title">游戏本体 · ${escHtml(g.folder_name)} <span class="tag tag-info">${escHtml(g.drive)} 盘</span></div><div class="list-row-sub mono">${escHtml(g.path)}</div></div>
        <button class="btn-primary btn-sm" onclick="bindDiscoveredGame(${i})">设为游戏目录</button>
      </div>`).join("") + `</div>`;
  }
  if (saves.length) {
    html += `<div class="list-stack" style="margin-bottom:10px">` + saves.map((s, i) => `
      <div class="list-row">
        <div><div class="list-row-title">存档 · ${escHtml(s.folder_name)} <span class="tag tag-ok">${escHtml(s.source_hint)}</span></div><div class="list-row-sub mono">${escHtml(s.path)}</div></div>
        <button class="btn-safe btn-sm" onclick="importDiscoveredSave(${i})">导入共享存档</button>
      </div>`).join("") + `</div>`;
  }
  if (packs.length) {
    html += `<div class="list-stack" style="margin-bottom:10px">` + packs.map((p, i) => `
      <div class="list-row">
        <div><div class="list-row-title">MOD · ${p.mod_names.length} 个模组</div><div class="list-row-sub mono">${escHtml(p.mods_dir)}</div></div>
        <button class="btn-safe btn-sm" onclick="importDiscoveredMods(${i})">导入共享 MOD</button>
      </div>`).join("") + `</div>`;
  }
  if (caches.length) {
    html += `<div class="list-stack">` + caches.map((c, i) => `
      <div class="list-row">
        <div><div class="list-row-title">着色器 · ${(c.size_mb / 1024).toFixed(2)} GB (${c.file_count} 文件)</div><div class="list-row-sub mono">${escHtml(c.path)}</div></div>
        <button class="btn-ghost btn-sm" onclick="applyDiscoveredCache(${i})">设为共享着色器根</button>
      </div>`).join("") + `</div>`;
  }
  document.getElementById("scanResultsBody").innerHTML = html || `<div class="muted">未在其他磁盘发现额外游戏资产。</div>`;
}

window.bindDiscoveredGame = async (i) => {
  const item = appState.lastScan?.game_dirs?.[i]; if (!item) return;
  try { const r = await invoke("set_game_dir", { dir: item.path }); renderState(r.state); toast(`已绑定游戏本体：${item.path}`); }
  catch (e) { toast(e.message, true); }
};
window.importDiscoveredSave = async (i) => {
  const item = appState.lastScan?.saves?.[i]; if (!item) return;
  try { const r = await invoke("import_discovered_save", { path: item.path }); renderSavesMods(r.overview); toast(r.message); }
  catch (e) { toast(e.message, true); }
};
window.importDiscoveredMods = async (i) => {
  const item = appState.lastScan?.mod_packs?.[i]; if (!item) return;
  try { const r = await invoke("import_discovered_mods", { path: item.mods_dir }); renderSavesMods(r.overview); toast(r.message); }
  catch (e) { toast(e.message, true); }
};
window.applyDiscoveredCache = async (i) => {
  const item = appState.lastScan?.shader_caches?.[i]; if (!item) return;
  try { const r = await invoke("apply_shader_cache", { path: item.path }); renderState(r.state); if (r.engines) renderEngines(r.engines); toast(r.message); }
  catch (e) { toast(e.message, true); }
};

/* ==================== HEALTH & SESSION REPORTS ==================== */
function formatDurationZh(sec) {
  const s = Math.max(0, Number(sec) || 0);
  if (s < 60) return `${s} 秒`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m} 分钟`;
  const h = Math.floor(m / 60);
  const rem = m % 60;
  return rem ? `${h} 小时 ${rem} 分` : `${h} 小时`;
}

function renderSessionSummary(sum) {
  appState.sessionSummary = sum;
  // 1. Mod-crash recovery banner on Home
  const mb = document.getElementById("modCrashBanner");
  if (mb) {
    if (sum && sum.pending_mod_crash) {
      const p = sum.pending_mod_crash;
      document.getElementById("modCrashDesc").textContent =
        `上次运行【${p.engine_title}】开启了 ${p.active_mods_count} 个 MOD 后异常退出（退出码 ${p.exit_code} · ${p.ended_at}），点击右侧一键禁用 MOD 安全重试。`;
      mb.classList.remove("hidden");
    } else {
      mb.classList.add("hidden");
    }
  }

  // 2. Latest session compact report card on Home
  const homeCard = document.getElementById("sessionHomeCard");
  if (homeCard) {
    const latest = sum && sum.latest;
    if (!latest) {
      homeCard.classList.add("hidden");
    } else {
      homeCard.classList.remove("hidden");
      document.getElementById("sessionHomeCause").textContent =
        `${latest.engine_title} (${latest.engine_version}) · ${latest.cause_title}`;
      document.getElementById("sessionHomeTip").textContent = latest.cause_tip || "";
      const chips = [];
      if (latest.sample_count > 0) {
        chips.push(`<span class="sess-chip good">平均 <b>${latest.avg_fps}</b> FPS</span>`);
        chips.push(`<span class="sess-chip">1% Low <b>${latest.low_1_fps}</b> FPS</span>`);
        chips.push(`<span class="sess-chip ${latest.stutters_per_min >= 2 ? "warn" : "good"}">卡顿 <b>${latest.stutters_per_min}</b> 次/分</span>`);
        if (latest.peak_vram_mb > 0) chips.push(`<span class="sess-chip">峰值显存 <b>${(latest.peak_vram_mb / 1024).toFixed(1)} GB</b></span>`);
      }
      chips.push(`<span class="sess-chip">时长 <b>${formatDurationZh(latest.duration_sec)}</b></span>`);
      if (latest.delta_vs_prev) {
        const d = latest.delta_vs_prev;
        const sign = d.fps_diff >= 0 ? "+" : "";
        chips.push(`<span class="sess-chip ${d.fps_diff >= 0 ? "good" : "warn"}">对比上局 <b>${sign}${d.fps_diff} FPS</b></span>`);
      }
      document.getElementById("sessionHomeMetrics").innerHTML = chips.join("");
    }
  }

  // 3. Full session history list in Health tab
  const badge = document.getElementById("sessionPlaytimeBadge");
  if (badge && sum) {
    badge.textContent = `累计游玩：${formatDurationZh(sum.total_playtime_sec)} · 共 ${sum.total_sessions || 0} 局`;
  }
  const list = document.getElementById("sessionHistoryList");
  if (list) {
    const rows = (sum && sum.history) || [];
    if (rows.length === 0) {
      list.innerHTML = `<div class="muted" style="padding:10px">暂无对局记录。正常启动并游玩一次后，这里会自动生成帧率战报与卡顿原因诊断。</div>`;
    } else {
      list.innerHTML = rows.slice(0, 8).map((r) => {
        const tagCls = r.cause_code === "smooth" ? "tag-ok" : r.cause_code === "crash" ? "tag-bad" : "tag-info";
        const fpsStr = r.sample_count > 0
          ? `均 ${r.avg_fps} FPS · 1% Low ${r.low_1_fps} · 卡顿 ${r.stutters_per_min}/分 · CPU ${r.avg_prep_ms}ms / GPU ${r.avg_gpu_ms}ms`
          : `采样不足（时长 ${formatDurationZh(r.duration_sec)}）`;
        const deltaStr = r.delta_vs_prev
          ? ` · 较上局 ${r.delta_vs_prev.fps_diff >= 0 ? "+" : ""}${r.delta_vs_prev.fps_diff} FPS`
          : "";
        return `<div class="list-row">
          <div>
            <div class="list-row-title">${escHtml(r.engine_title)} (${escHtml(r.engine_version)}) <span class="tag ${tagCls}">${escHtml(r.cause_title)}</span></div>
            <div class="list-row-sub">${escHtml(r.ended_at)} · ${escHtml(r.resolution)} · ${escHtml(fpsStr)}${escHtml(deltaStr)}</div>
            <div class="muted" style="font-size:11.5px;margin-top:3px">建议：${escHtml(r.cause_tip)}</div>
          </div>
          <span class="tag tag-auto">${formatDurationZh(r.duration_sec)}</span>
        </div>`;
      }).join("");
    }
  }
}

function renderUpdateProgress(p) {
  if (!p) return;
  const wrap = document.getElementById("updateProgressWrap");
  if (!wrap) return;
  wrap.classList.remove("hidden");
  const pct = Math.max(0, Math.min(100, Number(p.percent) || 0));
  const txt = document.getElementById("updateProgressText");
  if (txt) txt.textContent = `${pct}% · ${p.detail || "正在高速下载更新..."}`;
  const fill = document.getElementById("updateProgressFill");
  if (fill) fill.style.width = `${pct}%`;
}

function renderRuntimeProgress(p) {
  if (!p) return;
  const pct = Math.max(0, Math.min(100, Number(p.percent) || 0));
  const detail = p.detail || "正在处理...";
  const isDlss5 = p.target === "dlss5" || p.target === "dlss5_nr";

  // Health tab progress banner
  const hWrap = document.getElementById("runtimeDeployProgress");
  if (hWrap) {
    hWrap.classList.remove("hidden");
    const tEl = document.getElementById("runtimeProgressTitle");
    if (tEl) tEl.textContent = isDlss5 ? "正在一键部署 DLSS 5 前置文件..." : "正在一键补齐运行库...";
    const pEl = document.getElementById("runtimeProgressPct");
    if (pEl) pEl.textContent = `${pct}%`;
    const mEl = document.getElementById("runtimeProgressText");
    if (mEl) mEl.textContent = detail;
    const fEl = document.getElementById("runtimeProgressFill");
    if (fEl) fEl.style.width = `${pct}%`;
    if (p.phase === "done") {
      setTimeout(() => { if (!appState.deployingRuntime) hWrap.classList.add("hidden"); }, 4200);
    }
  }

  // DLSS 5 tab inline progress bar
  const dWrap = document.getElementById("dlss5ProgressWrap");
  if (dWrap && isDlss5) {
    dWrap.classList.remove("hidden");
    const dm = document.getElementById("dlss5ProgressText");
    if (dm) dm.textContent = `${pct}% · ${detail}`;
    const df = document.getElementById("dlss5ProgressFill");
    if (df) df.style.width = `${pct}%`;
    if (p.phase === "done") {
      setTimeout(() => { if (!appState.deployingRuntime) dWrap.classList.add("hidden"); }, 4200);
    }
  }
}

function renderRuntimeOverview(ov) {
  if (!ov) return;
  appState.runtimeOverview = ov;

  // 1. Update top "一键补齐缺失运行库" button in Health tab
  const repBtn = document.getElementById("btnRepairAllRuntimes");
  if (repBtn) {
    const missCount = (ov.missing_base_ids || []).length;
    if (missCount > 0) {
      repBtn.textContent = `⬇ 一键补齐缺失运行库 (${missCount})`;
      repBtn.className = "btn-primary";
    } else {
      repBtn.textContent = "✓ 基础运行库已齐全（点击校验补齐）";
      repBtn.className = "btn-safe";
    }
  }

  // 2. Update DLSS 5 prerequisite status strip in Graphics -> DLSS 5 tab
  const pills = document.getElementById("dlss5PrereqPills");
  const d = ov.dlss5;
  if (pills && d) {
    const arr = [];
    arr.push(
      d.has_dlss5_nr_dll
        ? `<span class="tag tag-ok">✓ nvngx_dlssnr.dll (${d.dlss5_nr_size_mb} MB)</span>`
        : `<span class="tag tag-bad">✗ 缺失 nvngx_dlssnr.dll</span>`
    );
    arr.push(
      d.has_dlss_base_dll
        ? `<span class="tag tag-ok">✓ DLSS 基础库就绪</span>`
        : `<span class="tag tag-bad">✗ 缺失 nvngx_dlss.dll</span>`
    );
    arr.push(
      d.active_engine_supports_dlss5
        ? `<span class="tag tag-ok">✓ 当前启动项支持 DLSS 5</span>`
        : `<span class="tag tag-warn">! 仅自研 CCF 2.0 与 VODKA 启动项支持 DLSS 5</span>`
    );
    if (d.driver_version) {
      const drvCls = d.driver_meets_610_88 === false ? "tag-warn" : "tag-ok";
      arr.push(`<span class="tag ${drvCls}">驱动 ${escHtml(d.driver_version)}${d.driver_meets_610_88 === false ? "（建议 ≥610.88）" : ""}</span>`);
    }
    pills.innerHTML = arr.join("");

    const deployBtn = document.getElementById("btnDeployDlss5Online");
    if (deployBtn && !appState.deployingRuntime) {
      deployBtn.textContent = d.has_dlss5_nr_dll && d.has_dlss_base_dll
        ? "✓ 前置已就绪（重新校验 / 补齐）"
        : "⬇ 一键下载并部署 DLSS 5 前置";
      deployBtn.className = d.has_dlss5_nr_dll && d.has_dlss_base_dll ? "btn-safe btn-sm" : "btn-primary btn-sm";
    }

    const swBtn = document.getElementById("btnSwitchVodkaForDlss5");
    if (swBtn) {
      swBtn.classList.toggle("hidden", !d.is_nvidia_gpu || d.active_engine_supports_dlss5);
    }
  }
}

async function refreshRuntimeOverview() {
  try {
    const ov = await invoke("get_runtime_overview");
    renderRuntimeOverview(ov);
  } catch (_) {}
}

window.runDeployRuntime = async (target = "all_missing", btnEl = null) => {
  if (appState.deployingRuntime) {
    toast("正在执行运行库部署，请等待当前任务完成...", true);
    return;
  }
  appState.deployingRuntime = true;
  const oldTxt = btnEl ? btnEl.textContent : "";
  if (btnEl) {
    btnEl.disabled = true;
    btnEl.textContent = "⏳ 正在补齐部署...";
  }
  renderRuntimeProgress({
    target,
    phase: "scan",
    percent: 4,
    detail: "正在扫描本机已有文件与镜像源...",
  });
  try {
    const r = await invoke("deploy_runtime", { target });
    if (r.state) renderState(r.state);
    if (r.overview) renderRuntimeOverview(r.overview);
    if (r.report) renderHealthReport(r.report);
    toast(r.message);
  } catch (e) {
    toast(e.message, true);
    document.getElementById("runtimeDeployProgress")?.classList.add("hidden");
    document.getElementById("dlss5ProgressWrap")?.classList.add("hidden");
  } finally {
    appState.deployingRuntime = false;
    if (btnEl) {
      btnEl.disabled = false;
      btnEl.textContent = oldTxt;
    }
    refreshRuntimeOverview();
  }
};

window.runImportRuntimeLocal = async (target = "all", btnEl = null) => {
  if (appState.deployingRuntime) {
    toast("正在执行运行库部署，请稍候...", true);
    return;
  }
  try {
    const title = target === "dlss5"
      ? "选择 nvngx_dlssnr.dll 或包含 DLSS 5 的 .zip 压缩包"
      : "选择运行库 .zip 压缩包（支持完整发布包/RuntimePack）或 .dll 文件";
    const picked = await invoke("pick_runtime_file", { title });
    if (!picked || !picked.path) return;
    appState.deployingRuntime = true;
    const oldTxt = btnEl ? btnEl.textContent : "";
    if (btnEl) {
      btnEl.disabled = true;
      btnEl.textContent = "⏳ 校验导入中...";
    }
    const r = await invoke("import_runtime_local", { path: picked.path, target });
    if (r.state) renderState(r.state);
    if (r.overview) renderRuntimeOverview(r.overview);
    if (r.report) renderHealthReport(r.report);
    toast(r.message);
    if (btnEl) {
      btnEl.disabled = false;
      btnEl.textContent = oldTxt;
    }
  } catch (e) {
    toast(e.message, true);
  } finally {
    appState.deployingRuntime = false;
    refreshRuntimeOverview();
  }
};

function renderHealthReport(rep) {
  if (!rep) return;
  if (rep.gpu) renderGpu(rep.gpu);
  document.getElementById("healthGrid").innerHTML = (rep.items || []).map((it) => {
    const dot = it.status === "ok" ? "dot-green" : it.status === "warn" ? "dot-gold" : "dot-red";
    let act = "";
    if (it.action === "set_ultimate_power") {
      act = `<button class="btn-primary btn-sm" onclick="fixUltimatePower()">切换卓越性能</button>`;
    } else if (it.action === "disable_gamedvr") {
      act = `<button class="btn-safe btn-sm" onclick="fixDisableGameDvr()">一键关闭录制</button>`;
    } else if (it.action === "fix_nv_shader_heap") {
      const curMb = Number(it.meta_value || 512);
      const opts = [
        { mb: 512, label: "512M 默认" },
        { mb: 1024, label: "1024M (8G稳)" },
        { mb: 2048, label: "2048M 推荐" },
      ];
      act = `<div class="btn-row" style="gap:6px">` + opts.map((o) => {
        const active = curMb === o.mb;
        const cls = active ? "btn-safe btn-sm" : (o.mb === 2048 && curMb < 1024 ? "btn-primary btn-sm" : "btn-ghost btn-sm");
        return `<button class="${cls}" onclick="fixNvShaderHeap(${o.mb})">${active ? "✓ " : ""}${o.label}</button>`;
      }).join("") + `</div>`;
    } else if (it.action === "deploy_dlss5") {
      const ready = it.meta_value === "ready";
      act = `<div class="btn-row" style="gap:6px">
        <button class="${ready ? "btn-safe" : "btn-primary"} btn-sm" onclick="runDeployRuntime('dlss5', this)">${ready ? "重新校验" : "一键下载部署"}</button>
        <button class="btn-ghost btn-sm" onclick="runImportRuntimeLocal('dlss5', this)">导入本地</button>
      </div>`;
    } else if (it.action && it.action.startsWith("repair_runtime:")) {
      const comp = it.action.slice("repair_runtime:".length);
      act = `<button class="btn-primary btn-sm" onclick="runDeployRuntime('${escHtml(comp)}', this)">一键补齐</button>`;
    }
    return `<div class="health-card">
      <div class="health-top"><div class="health-name"><span class="dot ${dot}"></span>${escHtml(it.name)}</div>${act}</div>
      <div class="health-detail">${escHtml(it.detail)}</div>
    </div>`;
  }).join("");
}

async function refreshHealth() {
  try {
    const rep = await invoke("run_health");
    renderHealthReport(rep);
    refreshRuntimeOverview();
    try {
      const sum = await invoke("get_session_history");
      renderSessionSummary(sum);
    } catch (_) {}
  } catch (e) { toast(e.message, true); }
}

window.fixUltimatePower = async () => {
  try { const r = await invoke("set_ultimate_power"); refreshHealth(); toast(r.message); }
  catch (e) { toast(e.message, true); }
};
window.fixDisableGameDvr = async () => {
  try { const r = await invoke("disable_gamedvr"); refreshHealth(); toast(r.message); }
  catch (e) { toast(e.message, true); }
};
window.fixNvShaderHeap = async (mb = 2048) => {
  toast(mb === 512
    ? "正在请求管理员权限还原 NVIDIA 着色器堆为默认 512 MiB，请在弹窗中点击「是」..."
    : `正在请求管理员权限将 NVIDIA 着色器堆设为 ${mb} MiB，请在弹窗中点击「是」...`);
  try { const r = await invoke("fix_nv_shader_heap", { mb }); refreshHealth(); toast(r.message); }
  catch (e) { toast(e.message, true); }
};

/* ==================== SETTINGS SAVE & QUICK CONTROLS ==================== */
async function quickApplyFg(fgVal) {
  if (!appState.state) return;
  const st = JSON.parse(JSON.stringify(appState.state));
  const hw = appState.hardware || {};
  const ini = st.settings_ini || {};
  const ini_patch = { frame_generation: fgVal };
  if (fgVal !== "__DELETE__") {
    if (!ini.frame_generator) ini_patch.frame_generator = hw.rec_frame_generator || "fsr";
    if ((ini.upscaler || "off") === "off") ini_patch.upscaler = hw.rec_upscaler || "dlss";
    if (hw.supports_reflex && (ini.reflex || "off") === "off") ini_patch.reflex = "on";
  } else if (hw.supports_reflex) {
    ini_patch.reflex = "off";
  }
  try {
    const res = await invoke("save_all_settings", { state: st, ini_patch });
    renderState(res.state);
    toast(fgVal === "__DELETE__" ? "已关闭帧生成插帧（零延迟模式）" : `已一键切换帧生成插帧：${fgVal}`);
  } catch (e) { toast(e.message, true); }
}

async function quickApplyFps(fpsVal) {
  if (!appState.state) return;
  const st = JSON.parse(JSON.stringify(appState.state));
  const fpsNum = Number(fpsVal) || 60;
  const ini_patch = { frame_rate: String(fpsVal), desired_fps: fpsNum <= 30 ? "30" : fpsNum <= 40 ? "40" : "60" };
  try {
    const res = await invoke("save_all_settings", { state: st, ini_patch });
    renderState(res.state);
    toast(`已锁定帧率上限：${fpsVal} FPS`);
  } catch (e) { toast(e.message, true); }
}

function markSettingsDirty(isDirty) {
  const btn = document.getElementById("btnSaveSettings");
  if (!btn) return;
  if (isDirty) {
    btn.textContent = "● 保存全部修改（有未保存）";
    btn.classList.remove("btn-safe");
    btn.classList.add("btn-primary");
  }
}

async function saveAllSettings(customToast = null) {
  if (!appState.state) return false;
  const btn = document.getElementById("btnSaveSettings");
  if (btn) {
    btn.disabled = true;
    btn.textContent = "⏳ 正在写入磁盘...";
  }
  const st = JSON.parse(JSON.stringify(appState.state));
  st.resolution = document.getElementById("cfgResolution").value;
  st.display_mode = document.getElementById("cfgDisplayMode")?.value === "windowed" ? "windowed" : "borderless";
  st.rt = document.getElementById("cfgRt").value;
  st.console = document.getElementById("cfgConsole").value;
  st.ds_trigger_strength = document.getElementById("cfgDsStrength").value;
  st.overlay_theme = document.getElementById("cfgOverlayTheme").value || "cyber";
  st.hdr_max_nits = Number(document.getElementById("cfgHdrMaxNits").value || "0") || 0;
  st.skip_intro = document.getElementById("cfgSkipIntro").checked;
  st.allow_tearing = document.getElementById("cfgAllowTearing").checked;
  st.perf_overlay = document.getElementById("cfgPerfOverlay").checked;
  st.simple_overlay = document.getElementById("cfgSimpleOverlay").checked;
  st.ds_triggers = document.getElementById("cfgDsTriggers").checked;
  st.ds_haptics = document.getElementById("cfgDsHaptics").checked;
  st.ds_speaker = document.getElementById("cfgDsSpeaker")?.checked ?? true;
  st.ds_police_radio = document.getElementById("cfgDsPoliceRadio")?.checked ?? true;
  st.ds_speaker_gain_db = Number(document.getElementById("cfgDsSpeakerGain")?.value ?? "6");
  st.env_flags = {};

  const treeVal = document.getElementById("iniTree").value;
  const den = document.getElementById("iniDensity").value;
  const nrGuards = (document.getElementById("iniNrGuards").value || "on_on").split("_");
  const fpsRate = document.getElementById("iniFrameRate").value || "60";
  const fpsNum = Number(fpsRate) || 60;

  const ini_patch = {
    display_mode: st.display_mode === "windowed" ? "__DELETE__" : "borderless",
    upscaler: document.getElementById("iniUpscaler").value,
    upscaler_mode: document.getElementById("iniUpscalerMode").value,
    frame_rate: fpsRate,
    desired_fps: fpsNum <= 30 ? "30" : fpsNum <= 40 ? "40" : "60",
    frame_generation: document.getElementById("iniFrameGen").value,
    frame_generator: document.getElementById("iniFrameGenVendor").value || "fsr",
    reflex: document.getElementById("iniReflex").value,
    ray_reconstruction: document.getElementById("iniRR").value,
    upscaler_sharpening: document.getElementById("iniSharpen").value,
    draw_scale: document.getElementById("iniDrawScale").value,
    crowd_density: den,
    traffic_density: den,
    tree_quality: treeVal === "high_on" ? "high" : treeVal === "low_off" ? "low" : "medium",
    tree_tessellation_enabled: treeVal === "high_on" ? "on" : "off",
    hdr: document.getElementById("iniHdrEnable").value || "off",
    hdr_peak_brightness: document.getElementById("iniHdrPeak").value || "__DELETE__",
    hdr_paper_white: document.getElementById("iniHdrPaperWhite").value || "__DELETE__",
    hdr_brightness: document.getElementById("iniHdrBright").value || "__DELETE__",
    hdr_black_level: document.getElementById("iniHdrBlack").value || "__DELETE__",
    motion_blur: document.getElementById("iniMotionBlur").value || "off",
    neural_rendering: document.getElementById("iniNrOn").value || "off",
    neural_rendering_scale: document.getElementById("iniNrScale").value || "100%",
    neural_rendering_preset: document.getElementById("iniNrPreset").value || "1",
    neural_rendering_style: document.getElementById("iniNrStyle").value || "0",
    neural_rendering_intensity: document.getElementById("iniNrIntensity").value || "1.0",
    neural_rendering_local_tone: document.getElementById("iniNrLocalTone").value || "1.0",
    neural_rendering_local_structure: document.getElementById("iniNrLocalStruct").value || "1.0",
    neural_rendering_skin_structure: document.getElementById("iniNrSkin").value || "0.5",
    neural_rendering_auto_mask: nrGuards[0] || "on",
    neural_rendering_ui_correction: nrGuards[1] || "on",
    neural_rendering_color: document.getElementById("iniNrColor").value || "1.0",
    neural_rendering_contrast: document.getElementById("iniNrContrast").value || "1.0",
    neural_rendering_exposure: document.getElementById("iniNrExposure").value || "0.0",
  };
  try {
    const res = await invoke("save_all_settings", { state: st, ini_patch });
    renderState(res.state);
    if (btn) {
      btn.disabled = false;
      btn.classList.remove("btn-primary");
      btn.classList.add("btn-safe");
      btn.textContent = `✓ 已真实保存 (${res.saved_at || "已落盘"})`;
    }
    toast(customToast || `已真实写入磁盘并回读验证！(${res.saved_at || ""})`);
    return true;
  } catch (e) {
    if (btn) {
      btn.disabled = false;
      btn.classList.remove("btn-safe");
      btn.classList.add("btn-primary");
      btn.textContent = "保存全部修改";
    }
    toast("保存失败：" + e.message, true);
    return false;
  }
}

/* ==================== LAUNCHER SELF-UPDATE ==================== */
async function checkForUpdate(manual = false) {
  if (manual) toast("正在检查启动器最新版本...");
  try {
    const info = await invoke("check_update");
    appState.updateInfo = info;
    const banner = document.getElementById("updateBanner");
    if (info.has_update) {
      document.getElementById("updateBannerTitle").textContent = `发现启动器新版本 v${info.latest_version}（当前 v${info.current_version}）`;
      document.getElementById("updateBannerDesc").textContent = info.release_notes || "无损热更新，保留全部三引擎、共享存档与 MOD。";
      document.getElementById("btnDoAutoUpdate").classList.toggle("hidden", !info.launcher_zip_url);
      document.getElementById("btnOpenQuark").classList.toggle("hidden", !info.quark_url);
      banner.classList.remove("hidden");
    } else if (manual) {
      toast(info.error || `当前启动器已是最新 v${info.current_version}！`, !!info.error);
    }
  } catch (e) {
    if (manual) toast("检查更新失败: " + e.message, true);
  }
}

/* ==================== BOOTSTRAP ==================== */
async function bootApp() {
  document.querySelectorAll(".nav-btn").forEach((b) => b.addEventListener("click", () => switchTab(b.dataset.tab)));

  document.querySelectorAll("#settingsSubtabBar .subtab-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll("#settingsSubtabBar .subtab-btn").forEach((b) => b.classList.toggle("active", b === btn));
      document.querySelectorAll("#tab-settings .subtab-panel").forEach((p) => p.classList.toggle("active", p.id === `subtab-${btn.dataset.subtab}`));
    });
  });

  document.querySelectorAll("#quickFgGroup .q-btn").forEach((b) => b.addEventListener("click", () => quickApplyFg(b.dataset.fg)));
  document.querySelectorAll("#quickFpsGroup .q-btn").forEach((b) => b.addEventListener("click", () => quickApplyFps(b.dataset.fps)));

  document.querySelectorAll("#presetGrid .preset-card").forEach((card) => {
    card.addEventListener("click", async () => {
      try {
        const res = await invoke("apply_preset", { preset: card.dataset.preset });
        renderState(res.state);
        if (res.engines) renderEngines(res.engines);
        toast(`已按当前引擎版本套用【${card.querySelector("h3").textContent}】`);
      } catch (e) { toast(e.message, true); }
    });
  });

  // Launch / Stop
  document.getElementById("btnLaunchMain").addEventListener("click", async () => {
    try {
      const res = await invoke("launch_game");
      appState.running = true;
      renderRunButtons();
      const c = activeEngineCard();
      appendTerminal(`[中国人能飞 2.0] 启动 [${c ? c.title : ""}] (PID ${res.pid})...`);
      toast(`游戏已启动 (PID ${res.pid})`);
    } catch (e) { toast(e.message, true); }
  });
  document.getElementById("btnStopMain").addEventListener("click", async () => {
    try { const r = await invoke("stop_process"); toast(r.message); }
    catch (e) { toast(e.message, true); }
  });

  // Auto HW & Safe Mode
  document.getElementById("btnAutoHw").addEventListener("click", async () => {
    try {
      const r = await invoke("apply_preset", { preset: "auto" });
      renderState(r.state);
      if (r.engines) renderEngines(r.engines);
      toast(r.adaptive_summary || appState.hardware?.rec_preset_reason || "已完成本机 × 当前版本三维智能匹配");
    } catch (e) { toast(e.message, true); }
  });
  const safeFlow = async () => {
    try {
      const r = await invoke("apply_preset", { preset: "safe_mode" });
      renderState(r.state);
      document.getElementById("crashBanner").classList.add("hidden");
      toast("已切换防崩溃安全模式！");
    } catch (e) { toast(e.message, true); }
  };
  document.getElementById("btnSafeMode").addEventListener("click", safeFlow);
  document.getElementById("btnCrashSafe").addEventListener("click", safeFlow);

  // Shared Path Pickers
  const pickGame = async () => {
    const r = await invoke("pick_folder", { title: "选择包含 game_scarlett_master.exe 的游戏本体目录" });
    if (r.path) {
      const res = await invoke("set_game_dir", { dir: r.path });
      renderState(res.state);
      toast("游戏本体目录已更新！");
    }
  };
  document.getElementById("btnSetupGame").addEventListener("click", pickGame);
  document.getElementById("btnPickGameDir").addEventListener("click", pickGame);
  document.getElementById("btnSetupAutoScan").addEventListener("click", () => { switchTab("saves"); runPcSaveModScan(false); });

  document.getElementById("btnPickDataDir").addEventListener("click", async () => {
    const r = await invoke("pick_folder", { title: "选择三引擎共享的游戏存档（data）目录" });
    if (r.path) {
      const res = await invoke("set_shared_paths", { data_dir: r.path });
      renderState(res.state);
      if (res.engines) renderEngines(res.engines);
      toast(res.message);
    }
  });
  document.getElementById("btnPickModsDir").addEventListener("click", async () => {
    const r = await invoke("pick_folder", { title: "选择三引擎共享的 MOD（mods）目录" });
    if (r.path) {
      const res = await invoke("set_shared_paths", { mods_dir: r.path });
      renderState(res.state);
      if (res.engines) renderEngines(res.engines);
      toast(res.message);
    }
  });
  document.getElementById("btnPickCacheDir").addEventListener("click", async () => {
    const r = await invoke("pick_folder", { title: "选择三引擎共享着色器根目录（内部自动分槽）" });
    if (r.path) {
      const res = await invoke("set_shared_paths", { cache_dir: r.path });
      renderState(res.state);
      if (res.engines) renderEngines(res.engines);
      toast(res.message);
    }
  });
  document.getElementById("btnOpenDataDir").addEventListener("click", () => appState.state && invoke("open_path", { path: appState.state.data_dir }));
  document.getElementById("btnOpenModsDir").addEventListener("click", () => appState.state && invoke("open_path", { path: appState.state.mods_dir }));
  document.getElementById("btnOpenRoot").addEventListener("click", () => appState.state && invoke("open_path", { path: appState.state.root_dir }));
  document.getElementById("btnOpenLogs").addEventListener("click", () => appState.state && invoke("open_path", { path: appState.state.root_dir + "\\logs" }));
  document.getElementById("btnResetLocalCache").addEventListener("click", async () => {
    try { const r = await invoke("reset_shader_cache_local"); renderState(r.state); if (r.engines) renderEngines(r.engines); toast(r.message); }
    catch (e) { toast(e.message, true); }
  });
  document.getElementById("btnPickRoot").addEventListener("click", async () => {
    try {
      const r = await invoke("pick_folder", { title: "切换启动器工作目录" });
      if (r.path) {
        const res = await invoke("set_root_dir", { dir: r.path });
        renderState(res.state);
        if (res.engines) renderEngines(res.engines);
        toast("已切换工作目录！");
      }
    } catch (e) { toast(e.message, true); }
  });

  // Version Picker Modal actions
  document.getElementById("btnVerClose").addEventListener("click", () => document.getElementById("versionModal").classList.add("hidden"));
  document.getElementById("versionModal").addEventListener("click", (e) => {
    if (e.target.id === "versionModal") e.target.classList.add("hidden");
  });
  document.getElementById("btnVerRefresh").addEventListener("click", () => {
    if (appState.modalEngineId) openVersionModal(appState.modalEngineId);
  });
  document.getElementById("btnVerOpenUpstream").addEventListener("click", () => {
    const card = (appState.engines?.engines || []).find((e) => e.id === appState.modalEngineId);
    if (card && card.releases_url) invoke("open_url", { url: card.releases_url });
  });
  document.getElementById("btnVerImportLocal").addEventListener("click", async () => {
    const eid = appState.modalEngineId;
    if (!eid) return;
    try {
      const picked = await invoke("pick_exe_file", { title: "选择要导入的本地内核 EXE 文件" });
      if (!picked.path) return;
      const res = await invoke("import_local_engine_exe", { engine_id: eid, path: picked.path });
      renderState(res.state);
      renderEngines(res.engines);
      toast(res.message);
      openVersionModal(eid);
    } catch (e) { toast(e.message, true); }
  });

  // Settings & DLSS5 / HDR10 shortcuts
  document.getElementById("btnSaveSettings").addEventListener("click", () => saveAllSettings());
  document.querySelectorAll("#tab-settings select, #tab-settings input").forEach((el) => {
    el.addEventListener("change", () => markSettingsDirty(true));
  });
  document.getElementById("btnSettingsAutoAll").addEventListener("click", async () => {
    try {
      const r = await invoke("apply_preset", { preset: "auto" });
      renderState(r.state);
      if (r.engines) renderEngines(r.engines);
      toast(r.adaptive_summary || "已按本机硬件 × 当前引擎版本自动匹配画质！");
    } catch (e) { toast(e.message, true); }
  });
  document.getElementById("btnDlss5AutoMatch").addEventListener("click", async () => {
    const rec = getDlss5SystemRecommendation();
    if (rec.mode === "rec75") {
      setVal("iniNrOn", "on"); setVal("iniNrScale", "75%"); setVal("iniNrPreset", "1"); setVal("iniNrStyle", "0");
    } else {
      setVal("iniNrOn", "off"); setVal("iniNrScale", "100%"); setVal("iniNrPreset", "1"); setVal("iniNrStyle", "0"); setVal("iniNrIntensity", "1.0");
    }
    syncDlss5PresetButtons();
    await saveAllSettings(rec.toast);
  });
  document.getElementById("btnDlss5Reset").addEventListener("click", () => {
    setVal("iniNrOn", "off"); setVal("iniNrScale", "100%"); setVal("iniNrPreset", "1"); setVal("iniNrStyle", "0"); setVal("iniNrIntensity", "1.0");
    syncDlss5PresetButtons();
    saveAllSettings("已关闭 DLSS 5 并还原默认，设置已真实落盘保存！");
  });
  document.getElementById("btnDlss5Rec75").addEventListener("click", () => {
    setVal("iniNrOn", "on"); setVal("iniNrScale", "75%"); setVal("iniNrPreset", "1"); setVal("iniNrStyle", "0");
    syncDlss5PresetButtons();
    saveAllSettings("已启用 DLSS 5「75% 流畅预设」，设置已真实落盘保存！");
  });
  document.getElementById("btnDlss5Cinema").addEventListener("click", () => {
    setVal("iniNrOn", "on"); setVal("iniNrScale", "75%"); setVal("iniNrPreset", "2"); setVal("iniNrStyle", "1");
    syncDlss5PresetButtons();
    saveAllSettings("已启用 DLSS 5「电影光影预设」，设置已真实落盘保存！");
  });
  for (const id of ["iniNrOn", "iniNrScale", "iniNrPreset", "iniNrStyle"]) {
    document.getElementById(id)?.addEventListener("change", syncDlss5PresetButtons);
  }
  document.getElementById("btnHdrSyncDisplay").addEventListener("click", () => {
    const nits = appState.hardware?.hdr_max_nits || 1000;
    setVal("iniHdrEnable", appState.hardware?.hdr_active ? "on" : "off");
    setVal("iniHdrPeak", String([400, 500, 600, 800, 1000, 1200, 1500, 2000, 3000, 4000].reduce((a, b) => Math.abs(b - nits) < Math.abs(a - nits) ? b : a)));
    saveAllSettings();
  });

  // Bindings
  document.querySelectorAll(".bind-preset-card").forEach((card) => {
    card.addEventListener("click", async () => {
      try { const f = await invoke("apply_bindings_preset", { preset: card.dataset.bindPreset }); renderBindings(f); toast("已一键套用经典键位！"); }
      catch (e) { toast(e.message, true); }
    });
  });
  document.getElementById("bindAimSens").addEventListener("input", (e) => {
    document.getElementById("lblAimSens").textContent = Number(e.target.value).toFixed(4);
  });
  document.getElementById("btnSaveBindings").addEventListener("click", saveBindingsAll);
  document.getElementById("btnOpenBindings").addEventListener("click", () => appState.state && invoke("open_path", { path: appState.state.root_dir }));

  // Saves / Mods / Scan
  document.getElementById("btnQuickBackup").addEventListener("click", async () => {
    try { const r = await invoke("backup_saves", { label: "快捷备份" }); toast(`共享存档已备份至 ${r.folder}`); }
    catch (e) { toast(e.message, true); }
  });
  document.getElementById("btnCreateBackup").addEventListener("click", async () => {
    try {
      const label = document.getElementById("inpBackupLabel").value;
      const r = await invoke("backup_saves", { label });
      renderSavesMods(r.overview);
      document.getElementById("inpBackupLabel").value = "";
      toast(`快照 ${r.folder} 创建成功！`);
    } catch (e) { toast(e.message, true); }
  });
  document.getElementById("btnScanPcSaves").addEventListener("click", () => runPcSaveModScan(false));
  document.getElementById("btnCloseScanWrap").addEventListener("click", () => document.getElementById("scanResultsWrap").classList.add("hidden"));
  document.getElementById("btnHomeScanSaves").addEventListener("click", () => {
    switchTab("saves");
    if (appState.lastScan) { document.getElementById("scanResultsWrap").classList.remove("hidden"); renderScanDiscovery(appState.lastScan); }
    else runPcSaveModScan(false);
  });
  document.getElementById("btnQuickMigrateAll").addEventListener("click", async () => {
    const d = appState.lastScan; if (!d) return;
    try {
      const r = await invoke("quick_migrate_all", {
        game_dir: d.game_dirs?.[0]?.path || "",
        save_path: d.saves?.[0]?.path || "",
        mods_dir: d.mod_packs?.[0]?.mods_dir || "",
        cache_dir: d.shader_caches?.[0]?.path || "",
      });
      renderState(r.state); renderSavesMods(r.overview);
      document.getElementById("noSaveBanner").classList.add("hidden");
      toast(r.message);
    } catch (e) { toast(e.message, true); }
  });
  document.getElementById("btnNoSaveDismiss").addEventListener("click", () => document.getElementById("noSaveBanner").classList.add("hidden"));
  document.getElementById("btnSaveSwap").addEventListener("click", async () => {
    if (!appState.swapCfg?.exists) return;
    try {
      const r = await invoke("save_protagonist_swap", {
        cfg: {
          exists: true,
          mod_enabled: document.getElementById("swEnabled").checked,
          lucia: document.getElementById("swLucia").value.trim(),
          lucia_look: document.getElementById("swLuciaLook").value.trim(),
          jason: document.getElementById("swJason").value.trim(),
          jason_look: document.getElementById("swJasonLook").value.trim(),
          wardrobe: document.getElementById("swWardrobe").checked,
          swap_places: document.getElementById("swPlaces").checked,
        },
      });
      renderSavesMods(r.overview);
      toast("主角换模已保存！");
    } catch (e) { toast(e.message, true); }
  });

  // Health & Cache Clear & Shaders Prepare
  const clearCacheScope = async (scope) => {
    try { const r = await invoke("clear_shader_cache", { scope }); toast(r.message); refreshHealth(); }
    catch (e) { toast(e.message, true); }
  };
  document.getElementById("btnClearCacheHealth").addEventListener("click", () => clearCacheScope("active"));
  document.getElementById("btnCrashClearCache").addEventListener("click", () => clearCacheScope("active"));
  document.getElementById("btnClearAllCacheHealth").addEventListener("click", () => clearCacheScope("all"));
  const exportDiag = async () => {
    try { toast("正在生成三引擎脱敏排障包..."); const r = await invoke("export_diag_zip"); toast(r.message); }
    catch (e) { toast(e.message, true); }
  };
  document.getElementById("btnExportDiagHealth").addEventListener("click", exportDiag);
  document.getElementById("btnCrashExportDiag").addEventListener("click", exportDiag);
  document.getElementById("btnCrashDismiss").addEventListener("click", () => document.getElementById("crashBanner").classList.add("hidden"));
  document.getElementById("btnRunHealth").addEventListener("click", refreshHealth);
  document.getElementById("btnClearTerm").addEventListener("click", () => {
    document.getElementById("liveTerminal").textContent = "[中国人能飞 2.0] 终端已清屏";
  });

  // Feedback Account (Register/Login ID + Email) & One-Click Log Report
  let feedbackPreviewCache = null;

  function setFeedbackBanner(msg, kind = "ok") {
    const el = document.getElementById("fbStatusBanner");
    if (!el) return;
    if (!msg) {
      el.classList.add("hidden");
      el.textContent = "";
      return;
    }
    el.className = "fb-status " + kind;
    el.textContent = msg;
  }

  function renderFeedbackAccount(view) {
    if (!view || !view.account) return;
    const acc = view.account;
    const badge = document.getElementById("fbAccountBadge");
    const recv = document.getElementById("fbReceiverLine");
    const authForm = document.getElementById("fbAuthForm");
    const loggedPanel = document.getElementById("fbLoggedPanel");
    const summary = document.getElementById("fbUserSummary");
    const idInput = document.getElementById("fbInputId");
    const emailInput = document.getElementById("fbInputEmail");

    if (recv) {
      recv.textContent = `反馈直达开发者双邮箱：${view.dev_primary_email}（抄送 ${view.dev_cc_email}）`;
    }
    if (idInput && acc.user_id && !idInput.value) idInput.value = acc.user_id;
    if (emailInput && acc.email && !emailInput.value) emailInput.value = acc.email;

    if (acc.logged_in && acc.user_id && acc.email) {
      badge.className = "fb-badge online";
      badge.textContent = `已登录 · ID：${acc.user_id}`;
      authForm.classList.add("hidden");
      loggedPanel.classList.remove("hidden");
      const tail = acc.sent_count > 0
        ? `（已反馈 ${acc.sent_count} 次 · 最近：${acc.last_feedback_at || "刚刚"}）`
        : "（免密码已就绪，可一键发送脱敏日志）";
      summary.textContent = `当前账号：ID：${acc.user_id} · 邮箱：${acc.email} ${tail}`;
    } else {
      badge.className = "fb-badge offline";
      badge.textContent = "未登录邮箱";
      authForm.classList.remove("hidden");
      loggedPanel.classList.add("hidden");
    }
  }

  async function refreshFeedbackAccount() {
    try {
      const view = await invoke("get_feedback_account");
      renderFeedbackAccount(view);
      if (view?.account?.logged_in) {
        await refreshFeedbackLog(false);
      }
    } catch (_) {}
  }

  async function refreshFeedbackLog(showToast = false) {
    const termText = document.getElementById("liveTerminal")?.textContent || "";
    try {
      const p = await invoke("read_feedback_log", { terminal_text: termText });
      feedbackPreviewCache = p;
      const stats = document.getElementById("fbLogStats");
      const box = document.getElementById("fbPreviewBox");
      if (stats) {
        stats.textContent = `已采集脱敏日志：来源 ${p.log_source} · 共 ${p.log_lines} 行 · 命中报错 ${p.error_count} 条 · 体积约 ${p.size_kb} KB（${p.generated_at}）`;
      }
      if (box) box.value = p.full_text;
      if (showToast) toast(`已读取最新脱敏日志（${p.log_lines} 行，报错 ${p.error_count} 条）`);
      return p;
    } catch (e) {
      if (showToast) toast("读取日志失败: " + e.message, true);
      return null;
    }
  }

  async function copyTextToClipboard(text) {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      try {
        await navigator.clipboard.writeText(text);
        return true;
      } catch (_) {}
    }
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    let ok = false;
    try { ok = document.execCommand("copy"); } catch (_) {}
    document.body.removeChild(ta);
    return ok;
  }

  async function handleCopyFeedbackLog() {
    const p = await refreshFeedbackLog(false);
    if (!p || !p.full_text) {
      toast("暂无可复制的日志内容", true);
      return;
    }
    const ok = await copyTextToClipboard(p.full_text);
    if (ok) {
      toast(`已读取并复制完整脱敏日志（${p.size_kb} KB），可直接粘贴发送`);
      setFeedbackBanner(`已复制完整脱敏日志（${p.log_lines} 行 / ${p.size_kb} KB）到剪贴板。`, "ok");
    } else {
      toast("复制失败，请手动从下方预览框全选复制", true);
    }
  }

  document.getElementById("btnFbLogin").addEventListener("click", async () => {
    const user_id = document.getElementById("fbInputId").value.trim();
    const email = document.getElementById("fbInputEmail").value.trim();
    try {
      const view = await invoke("register_feedback_account", { user_id, email });
      renderFeedbackAccount(view);
      setFeedbackBanner(`注册/登录成功！欢迎 ${view.account.user_id}（${view.account.email}），现在可以一键读取并反馈问题日志。`, "ok");
      toast(`已登录反馈邮箱：${view.account.user_id}`);
      await refreshFeedbackLog(false);
    } catch (e) {
      setFeedbackBanner(e.message, "err");
      toast(e.message, true);
    }
  });

  document.getElementById("btnFbEditAccount").addEventListener("click", () => {
    document.getElementById("fbAuthForm").classList.remove("hidden");
    document.getElementById("fbLoggedPanel").classList.add("hidden");
    setFeedbackBanner("修改 ID 或邮箱后点击「注册并登录邮箱」即可保存更新。", "warn");
  });

  document.getElementById("btnFbLogout").addEventListener("click", async () => {
    try {
      const view = await invoke("logout_feedback_account");
      renderFeedbackAccount(view);
      setFeedbackBanner("已退出当前反馈邮箱登录。", "warn");
      toast("已退出邮箱登录");
    } catch (e) { toast(e.message, true); }
  });

  document.getElementById("btnFbRefreshLog").addEventListener("click", () => refreshFeedbackLog(true));
  document.getElementById("btnFbCopyLog").addEventListener("click", handleCopyFeedbackLog);
  document.getElementById("btnTermCopyLog").addEventListener("click", handleCopyFeedbackLog);

  document.getElementById("btnTermQuickFeedback").addEventListener("click", async () => {
    const card = document.getElementById("feedbackCard");
    if (card) card.scrollIntoView({ behavior: "smooth", block: "start" });
    await refreshFeedbackLog(false);
    const loggedHidden = document.getElementById("fbLoggedPanel").classList.contains("hidden");
    if (loggedHidden) {
      document.getElementById("fbInputId")?.focus();
      toast("请先填写用户 ID 和邮箱登录（无需密码），即可一键反馈日志");
    } else {
      document.getElementById("fbNote")?.focus();
      toast("已刷新最新脱敏日志，点击「一键反馈并发送到开发者邮箱」即可发送");
    }
  });

  document.getElementById("btnFbSend").addEventListener("click", async () => {
    const btn = document.getElementById("btnFbSend");
    const category = document.getElementById("fbCategory").value;
    const note = document.getElementById("fbNote").value.trim();
    const also_export_zip = document.getElementById("fbAlsoZip").checked;
    const terminal_text = document.getElementById("liveTerminal")?.textContent || "";

    btn.disabled = true;
    const oldLabel = btn.textContent;
    btn.textContent = "正在读取脱敏日志并发送...";
    setFeedbackBanner("正在自动读取脱敏日志并发送至开发者邮箱，请稍候...", "warn");
    try {
      const r = await invoke("send_feedback_report", {
        category,
        note,
        terminal_text,
        also_export_zip,
      });
      if (r.preview) {
        feedbackPreviewCache = r.preview;
        document.getElementById("fbPreviewBox").value = r.preview.full_text;
        document.getElementById("fbLogStats").textContent =
          `已发送脱敏日志：来源 ${r.preview.log_source} · 共 ${r.preview.log_lines} 行 · 命中报错 ${r.preview.error_count} 条 · ${r.preview.size_kb} KB`;
      }
      const view = await invoke("get_feedback_account");
      renderFeedbackAccount(view);
      if (r.delivered) {
        setFeedbackBanner(r.message, "ok");
        toast("一键反馈发送成功！");
        document.getElementById("fbNote").value = "";
      } else if (r.needs_activation) {
        setFeedbackBanner(r.message, "warn");
        toast("已触发开发者邮箱一次性激活确认邮件，点一次即可永久收信！");
      } else {
        setFeedbackBanner(r.message, "warn");
        toast(r.message);
      }
    } catch (e) {
      setFeedbackBanner(e.message, "err");
      toast(e.message, true);
    } finally {
      btn.disabled = false;
      btn.textContent = oldLabel;
    }
  });

  for (const [id, mode] of [["btnPrepFast", "fast"], ["btnPrepBal", "balanced"], ["btnPrepFull", "full"]]) {
    document.getElementById(id).addEventListener("click", async () => {
      try {
        const r = await invoke("prepare_shaders", { mode });
        appState.running = true;
        renderRunButtons();
        appendTerminal(`[中国人能飞 2.0] 着色器预热 (${mode}) 已启动 (PID ${r.pid})...`);
        toast(`着色器预热 (${mode}) 已启动`);
      } catch (e) { toast(e.message, true); }
    });
  }

  // Launcher self-update
  document.getElementById("btnCheckUpdate").addEventListener("click", () => checkForUpdate(true));
  document.getElementById("btnDoAutoUpdate").addEventListener("click", async (e) => {
    const info = appState.updateInfo;
    if (!info?.launcher_zip_url) return;
    const btn = e.currentTarget;
    const oldTxt = btn.textContent;
    btn.disabled = true;
    btn.textContent = "⏳ 优选加速中...";
    renderUpdateProgress({ percent: 2, detail: "正在并发测速 6 个加速节点，自动优选本机最快通道..." });
    try {
      const r = await invoke("perform_update", { launcher_zip_url: info.launcher_zip_url, kernel_zip_url: info.kernel_zip_url || "" });
      toast(r.message);
    } catch (err) {
      document.getElementById("updateProgressWrap")?.classList.add("hidden");
      btn.disabled = false;
      btn.textContent = oldTxt;
      toast(err.message, true);
    }
  });
  document.getElementById("btnOpenQuark").addEventListener("click", () => appState.updateInfo?.quark_url && invoke("open_url", { url: appState.updateInfo.quark_url }));
  document.getElementById("btnOpenReleasePage").addEventListener("click", () => invoke("open_url", { url: appState.updateInfo?.release_url || "https://github.com/Seve11en/ChineseCanFly/releases" }));
  document.getElementById("btnUpdateDismiss").addEventListener("click", () => document.getElementById("updateBanner").classList.add("hidden"));

  // P0 Four-Piece Suite Listeners
  document.getElementById("btnRetryNoMods")?.addEventListener("click", async () => {
    try {
      const sid = appState.sessionSummary?.pending_mod_crash?.session_id || "";
      const r = await invoke("launch_without_mods", { session_id: sid });
      appState.running = true;
      renderRunButtons();
      document.getElementById("modCrashBanner")?.classList.add("hidden");
      if (r.overview) renderSavesMods(r.overview);
      toast(`${r.message}，正在以无 MOD 安全模式重启游戏 (PID ${r.pid})`);
    } catch (e) { toast(e.message, true); }
  });
  document.getElementById("btnModCrashDismiss")?.addEventListener("click", async () => {
    const sid = appState.sessionSummary?.pending_mod_crash?.session_id || "";
    document.getElementById("modCrashBanner")?.classList.add("hidden");
    if (sid) await invoke("dismiss_mod_crash", { session_id: sid }).catch(() => {});
  });
  document.getElementById("btnQuickWarmup")?.addEventListener("click", async () => {
    try {
      const r = await invoke("prepare_shaders", { mode: "full" });
      appState.running = true;
      renderRunButtons();
      switchTab("health");
      appendTerminal(`[中国人能飞 2.0] 新内核全核满速着色器预热已启动 (PID ${r.pid})...`);
      toast("已启动全核满速着色器预热！");
    } catch (e) { toast(e.message, true); }
  });
  document.getElementById("btnWarmupDismiss")?.addEventListener("click", () => {
    document.getElementById("warmupBanner")?.classList.add("hidden");
  });
  document.getElementById("btnSessionViewHistory")?.addEventListener("click", () => {
    switchTab("health");
    document.getElementById("sessionHistoryCard")?.scrollIntoView({ behavior: "smooth", block: "start" });
  });
  document.getElementById("btnSuspendAllMods")?.addEventListener("click", async () => {
    try { const r = await invoke("suspend_all_mods"); renderSavesMods(r.overview); toast(r.message); }
    catch (e) { toast(e.message, true); }
  });
  document.getElementById("btnRestoreAllMods")?.addEventListener("click", async () => {
    try { const r = await invoke("restore_suspended_mods"); renderSavesMods(r.overview); toast(r.message); }
    catch (e) { toast(e.message, true); }
  });
  document.getElementById("btnInstallCustomMod")?.addEventListener("click", async () => {
    const inp = document.getElementById("inpCustomModRepo");
    const repo = (inp?.value || "").trim();
    if (!repo) return toast("请输入 GitHub 仓库名（如 owner/repo）", true);
    const btn = document.getElementById("btnInstallCustomMod");
    btn.disabled = true; btn.textContent = "校验安装中...";
    try {
      const r = await invoke("install_community_mod", { repo });
      renderSavesMods(r.overview);
      inp.value = "";
      toast(r.message);
    } catch (e) {
      toast(e.message, true);
    } finally {
      btn.disabled = false; btn.textContent = "安全安装";
    }
  });

async function refreshDualSenseAudioStatus(silent = true) {
  const badge = document.getElementById("dsAudioStatusBadge");
  const hint = document.getElementById("dsAudioHint");
  try {
    const s = await invoke("get_dualsense_audio_status");
    if (badge) {
      badge.textContent = s.ready
        ? (s.headphones_plugged ? "USB 4声道就绪 · 已插耳机" : `USB 4声道就绪 · ${s.endpoint_rate}Hz`)
        : (s.hid_connected && !s.usb_wired ? "仅蓝牙连接（需 USB 线）" : "未检测到 USB 4声道手柄");
      badge.className = "tag " + (s.ready ? "tag-ok" : (s.hid_connected ? "tag-warn" : "badge-neutral"));
    }
    if (hint) {
      const engineNote = appState.state?.active_engine === "ccf-zen"
        ? ""
        : " ⚠️ 当前所选启动项不是自研 CCF 2.0，请切回「自研 CCF 2.0」以启用游戏内警用频道手柄播报。";
      hint.textContent = `${s.summary}。${s.hint}${engineNote}`;
    }
    if (!silent) toast(s.summary, !s.ready);
  } catch (e) {
    if (badge) { badge.textContent = "检测失败"; badge.className = "tag tag-warn"; }
    if (!silent) toast(e.message, true);
  }
}

  // Runtime & DLSS 5 One-Click Deploy Listeners
  document.getElementById("btnRepairAllRuntimes")?.addEventListener("click", (e) => {
    runDeployRuntime("all_missing", e.currentTarget);
  });
  document.getElementById("btnImportRuntimeZip")?.addEventListener("click", (e) => {
    runImportRuntimeLocal("all", e.currentTarget);
  });
  document.getElementById("btnDeployDlss5Online")?.addEventListener("click", (e) => {
    runDeployRuntime("dlss5", e.currentTarget);
  });
  document.getElementById("btnImportDlss5Local")?.addEventListener("click", (e) => {
    runImportRuntimeLocal("dlss5", e.currentTarget);
  });
  document.getElementById("btnSwitchVodkaForDlss5")?.addEventListener("click", async () => {
    try {
      const r = await invoke("select_engine", { engine_id: "vodka" });
      if (r.state) renderState(r.state);
      if (r.engines) renderEngines(r.engines);
      toast("已切换至 VODKA 启动项，现在可完整体验 DLSS 5 神经渲染！");
    } catch (e) { toast(e.message, true); }
  });

  // DualSense Speaker & Police Radio Listeners
  document.getElementById("cfgDsSpeaker")?.addEventListener("change", (e) => {
    const radioEl = document.getElementById("cfgDsPoliceRadio");
    if (radioEl) radioEl.disabled = !e.target.checked;
  });
  document.getElementById("btnRefreshDsAudio")?.addEventListener("click", () => {
    refreshDualSenseAudioStatus(false);
  });
  document.getElementById("btnTestDsSpeaker")?.addEventListener("click", async (e) => {
    const btn = e.currentTarget;
    const gainDb = Number(document.getElementById("cfgDsSpeakerGain")?.value ?? "6");
    btn.disabled = true;
    const oldText = btn.textContent;
    btn.textContent = "🔊 正在播放警用呼叫音...";
    try {
      const r = await invoke("test_dualsense_speaker", { gain_db: gainDb });
      toast(r.message);
      refreshDualSenseAudioStatus(true);
    } catch (err) {
      toast(err.message, true);
      refreshDualSenseAudioStatus(true);
    } finally {
      btn.disabled = false;
      btn.textContent = oldText;
    }
  });

  // Initial Bootstrap
  try {
    const boot = await invoke("get_bootstrap");
    appState.running = !!boot.running;
    renderHardware(boot.hardware);
    renderState(boot.state);
    renderEngines(boot.engines);
    renderGpu(boot.gpu);
    if (boot.session_summary) renderSessionSummary(boot.session_summary);
    if (boot.warmup_needed) document.getElementById("warmupBanner")?.classList.remove("hidden");
    refreshHealth();
    refreshDualSenseAudioStatus(true);
    refreshFeedbackAccount();
    checkForUpdate(false);
    if (boot.state && (!boot.state.has_game_exe || boot.live_save_files === 0)) {
      runPcSaveModScan(true);
    }
  } catch (e) {
    toast("初始化失败: " + e.message, true);
  }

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
