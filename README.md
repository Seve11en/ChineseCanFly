# 🦸‍♂️ 中国人能飞 2.0（v2.0.2 最新 · DLSS 4x 插帧修复 · 键鼠 1:1 对齐 · PS5 手柄警用频道播报 · 自研原生 DLSS 5）

专为 PC 玩家打造的 **游戏开源中文极速启动平台**（Rust + WebView2 原生轻量化，GPL-3.0 开源）。
**N卡 / A卡 / Intel 显卡全系共用同一个纯净发布包**，一套启动器整合 **自研 Zen 5 / Zen 4 / 通用 AVX2 三架构 PGO+Fat-LTO 满血内核（原生支持 DLSS 5 神经渲染 + 中文赛博 F9/F10）**、**VODKA v0.7.7 开源移植**、**LARP v0.6 开源移植** 以及 **PengVIn Linux 专属独立端口**，三大 Windows 引擎**共享存档 / MOD / 键位，严格隔离着色器缓存槽**。

---

## 📦 立即下载（最新 v2.0.2 重要热更新补丁 · 基于 v2.0.0 完整整合包）

> **老用户无损秒升（强烈推荐）**：已有 `v2.0.0` / `v2.0.1` 玩家直接在启动器内点击 **「检查更新 → 一键更新」** 即可 2 秒升级至 `v2.0.2`（仅 `6.47 MB`，存档 / MOD / 内核 / 着色器缓存 100% 保留）。
> **新用户一步到位**：先下载 `v2.0.0` 完整纯净整合包（解压即用），打开后点一次「检查更新」即升级到最新 `v2.0.2`：
> - **☁️ 夸克网盘国内高速下载（v2.0.0 完整纯净整合包，439.05 MB）**：https://pan.quark.cn/s/6dcb67785e4d · 提取码：`AqWb`（夸克 APP 口令：`/~12a33d6uGs~:/`）
> - **GitHub 发布页直达**：[v2.0.2 重要热更新补丁](https://github.com/Seve11en/ChineseCanFly/releases/tag/v2.0.2) · [v2.0.0 完整正式版](https://github.com/Seve11en/ChineseCanFly/releases/tag/v2.0.0) · [Releases Latest](https://github.com/Seve11en/ChineseCanFly/releases/latest)

| 发布包 | 体积 | 适用场景 |
|---|---|---|
| **`ChineseCanFly-v2.0.2-LauncherOnly.zip`** | `6.47 MB` | **v2.0.2 重要热更新补丁（最新）**：修复 DLSS-G 2x/3x/4x 插帧报错 + 修复 CCF 2.0 键鼠错位与鼠标灵敏度过慢 + 含 v2.0.1 PS5 手柄警用频道播报与默认无边框全屏 |
| **`ChineseCanFly-v2.0.0-Full-AllInOne.zip`** | `439.05 MB` | **新用户推荐完整整合包**：含启动器 + Zen 5 / Zen 4 / 通用 AVX2 三架构原生 DLSS 5 内核 + VODKA v0.7.7 + LARP v0.6 + 全套运行库与 DLSS 5 + 《使用说明.txt》 |
| **`ChineseCanFly-v2.0.0-RuntimePack.zip`** | `182.85 MB` | **独立基础运行库包**（D3D12 / DLSS / Streamline / FSR / XeSS / SDL3 / locales，供启动器内「一键补齐缺失运行库」自动拉取） |
| **`ChineseCanFly-v2.0.0-DLSS5-NR.zip`** | `189.02 MB` | **独立 DLSS 5 神经渲染前置包**（`dlss-nr-compat/nvngx_dlssnr.dll`，供启动器内「一键部署 DLSS 5 前置」自动拉取） |
| **`ChineseCanFly-v2.0.0-CCFKernel-Zen5-PGO.zip`** | `11.49 MB` | **单独获取自研 Zen 5 PGO 内核（原生 DLSS 5）**（9800X3D / 9950X3D 等专享） |
| **`ChineseCanFly-v2.0.0-CCFKernel-Zen4-PGO.zip`** | `11.49 MB` | **单独获取自研 Zen 4 PGO 内核（原生 DLSS 5）**（7800X3D / 7950X3D / 7840H 等专享） |

---

## 🛠️ v2.0.2 重要修复亮点

1. **彻底修复 DLSS-G 帧生成插帧（2x / 3x / 4x）失效与 `0xbad00005` 报错**
   - 每次启动前及导入运行库时，自动同步新版 `streamline\nvngx_dlssg.dll`（`310.9.16.0`）至 `dlss\nvngx_dlssg.dll`，彻底防止 NGX 回退到旧版 `310.2.1.0` 导致不支持 3x/4x 多帧生成及整局自动关闭插帧（RTX 5070 实测解锁最高 6x、4x 稳定 0 报错）。
2. **彻底修复自研 CCF 2.0 键鼠错位与鼠标灵敏度衰减近 30 倍问题**
   - 新增三引擎键鼠自动翻译桥：启用 `AutoPadLayout = 1` 时自动将键位对齐游戏默认手柄方案（`Shift` 奔跑 / `Space` 跳跃 / `R` 换弹 / `Ctrl` 蹲下，`Enter`/`Backspace` 保留菜单确认返回），告别按 Shift 变成跳跃。
   - 自动固定 CCF 2.0 运行时 `Sensitivity = 1.0` 并 1:1 透传你设定的 `AimSensitivity` 至 `LARP_MOUSE_CAMERA_SENS`，三引擎鼠标视角灵敏度完全一致。

---

## ✨ v2.0.1 轻量热更新亮点

1. **PS5 DualSense 手柄内置扬声器与游戏内警用频道播报（含一键发声测试）**
   - 「画质与引擎 → 基础画质」新增专属手柄扬声器控制面板，实时检测 USB 有线 4 声道 DualSense 音频设备与 3.5mm 耳机插入状态。
   - 支持独立开关 **「启用 PS5 手柄内置扬声器」**、**「游戏内警用频道通过手柄播报」** 以及 **`-6 dB ~ +12 dB` 音量增益（默认 `+6 dB` 响亮推荐）**；关闭手柄震动时仍自动保留 4 声道音频管线，不影响警用频道手柄发声。
   - 内置 **「🔊 一键测试手柄发声」**，无需启动游戏即可通过 USB HID 路由切换 + 4 声道 WASAPI 直接在 PS5 手柄内置扬声器播放警用无线电呼叫音。
2. **新增「显示模式」设置（默认启动即 DX12 无边框全屏）**
   - 启动游戏自动透传 `LARP_DISPLAY_MODE=borderless` 并同步写入 `settings.ini`，一进游戏即无边框全屏（Flip Model 零额外延迟，支持 G-SYNC/VRR 与丝滑 `Alt+Tab`），随时可按 `Alt + Enter` 切换窗口/全屏。
3. **跨盘资产扫描增强**：自动兼容识别 `v2.0` 多引擎分槽着色器缓存根目录（`cache/ccf-zen`、`vodka`、`larp`）。

---

## 🔥 v2.0.0 正式版核心特性与全面加固

1. **自研三架构内核全面原生支持 DLSS 5 神经渲染（默认 0 损耗）**
   - 自研 CCF 2.0（Zen 5 PGO / Zen 4 PGO / 通用 AVX2 PGO）均已原生移植 `dlss::nr` 神经渲染管线与中文 F10 `[DLSS5]` 专属调优页（默认关闭保证原生 2K 零开销；RTX 50 原生签名 NGX、RTX 20/30/40 哈希校验 openNR；自动识别根目录 `dlss-nr-compat\nvngx_dlssnr.dll`，游戏内 F10 实时调节分辨率比例、模型预设、渲染风格、强度、皮肤质感与后期色彩/对比/曝光）。

2. **纯 Rust 零失败热更新与 6 节点并发竞速**
   - 内置纯 Rust 进程内 ZIP 验签与解压（彻底移除 `powershell.exe` 依赖，原生支持中文路径与 CRC32 校验），下载后先校验完整 ZIP 结构再替换，自动拦截镜像站限流假包/残缺包并秒切下一节点。
   - 临时更新目录置于启动器自身白名单目录（`_update_tmp_*`），彻底告别 `%TEMP%` 触发杀软拦截；全链路 6 路多 CDN 并发竞速（EdgeOne / gh-proxy.org / CDN / 香港 / 备用 + 直连）+ `64 KB/s` 慢节点自动熔断秒切 + 实时网速进度条。

3. **根治树木明暗闪烁与铁丝网/树叶摩尔纹闪烁（无论是否开光追）**
   - 自研内核集成局部阴影隔离（`LARP_LOCAL_SHADOW_ISOLATION`）与禁用次级负 LOD 偏移；启动器默认启用实测最优防闪烁组合 **`LARP_DLSS_PRESET=K` + `LARP_DLSS_REACTIVE=1`** + 清零超分锐化（原生 2K 硬件光追实测高频边缘闪烁再降 **`-29.3%`**、白点毛刺暴降 **`-72.7%`**、进城反涨 **`+4 FPS`** 且 D3D12 Debug Layer **0 错误**）。

4. **键鼠操纵丝滑度修复 & 完整移植 `larp-frontier` PS5 DualSense 增强套件**
   - 补齐 `bindings.ini` 驼峰配置项解析并实装步行按住 Shift `9 Hz` 自动连点冲刺（`SprintMode = tap`），菜单/载具/飞行零干扰。
   - 完整移植 `larp-frontier` 的 `ps5_drive`（PS5 原生载具引擎触觉 + R2 自适应限速阻尼档位）、`LARP_DS_FULL_POWER` 满功率输出、空闲防音圈静音修复与 385 阶 1.3 kHz Kaiser 抗混叠低通滤波 + `+20 dB` 触觉增益（`gameinput` 192/192 单测通过）。

5. **全 CPU 架构安全护航 + 缺失运行库 / DLSS 5 前置一键补齐**
   - Zen 5 / Zen 4 自动匹配对应 PGO+Fat-LTO 专享内核，Intel 12/13/14 代及老款无 AVX-512 处理器全链路自动兜底通用 AVX2 版，体检、着色器堆扩容与版本切换全面防呆（彻底杜绝 `incompatible CPU` 弹窗）。
   - 「体检与终端」页与「DLSS 5 & HDR10」页全面支持三层兜底一键部署（离线/本机秒补 → 国内镜像一键下载 → 本地 `.dll`/`.zip` 导入），全程零覆写存档与 MOD。

6. **共享 MOD / `ViceHook.dll` 自动挂载 & NVIDIA 着色器堆三档自由切换**
   - 启动任意版本化引擎时自动挂载 NTFS `mods` 联接并同步 `winmm.dll` / `protagonist-swap.ini`，自动注入 `LARP_PLUGIN_HOST=ViceHook.dll`。
   - 「体检与终端」页提供 NVIDIA 着色器堆 **`512M 默认` / `1024M (8G稳)` / `2048M 推荐`** 一键 UAC 提权三档切换，告别 `0x887A0005` 设备丢失崩溃。

---

## 🛠️ 从源码编译

```bash
cargo test
cargo build --release
```

## 🔐 校验清单（SHA-256）

```text
a4d4b60ce443915f3fd7ae30af0e968dc5621b55bd597c2fc08ae8fbc67bd633  ChineseCanFly-v2.0.2-LauncherOnly.zip
cfef5aa26a3c642a900e1d2320027a63e6da73443d294675042cfb76351dc4e0  ChineseCanFly-v2.0.1-LauncherOnly.zip
d3c8c3d64ffb5a9da3d7c139172bb7053588ae660afdc9d2bd314154ee97511b  ChineseCanFly-v2.0.0-LauncherOnly.zip
b31e37d353df3ab0699f517dfae69fcd2876ecc8502573b5f9a54bac05b810fd  ChineseCanFly-v2.0.0-CCFKernel-Zen5-PGO.zip
19e24b251b29d57a00bbdb2dfa176326bc950a8243c8958058037c14d3ee03aa  ChineseCanFly-v2.0.0-CCFKernel-Zen4-PGO.zip
d98b5268d8d181e7a52133f9d8304902b253d9b5e533073620d58f900e3d941f  ChineseCanFly-v2.0.0-RuntimePack.zip
8cab825b0e3a19ded96b2d49047651691845edbe3f0280d3696b8cf52fb8a0b9  ChineseCanFly-v2.0.0-DLSS5-NR.zip
4dc97036cd5c58c1478a40bbf17e2105bc9a8bdb238b57f8ed2afd572715561c  ChineseCanFly-v2.0.0-Full-AllInOne.zip
```
