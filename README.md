# 🦸‍♂️ 中国人能飞 2.0（v2.0.5 · 6 节点并发竞速极速更新 · 根治闪烁 · 键鼠丝滑 · PS5 DualSense · 运行库/DLSS 5 一键补齐）

专为 PC 玩家打造的 **游戏开源中文极速启动平台**（Rust + WebView2 原生轻量化，GPL-3.0 开源）。
**N卡 / A卡 / Intel 显卡全系共用同一个纯净发布包**，一套启动器整合 **自研 Zen 5 / Zen 4 双架构 PGO+Fat-LTO 满血内核（原生中文赛博 F9/F10）**、**VODKA v0.7.7 开源移植**、**LARP v0.6 开源移植** 以及 **PengVIn Linux 专属独立端口**，三大 Windows 引擎**共享存档 / MOD / 键位，严格隔离着色器缓存槽**。

> **⚡ v2.0.5 极速更新补丁已发布**：彻底移除失效的 `ghfast.top`，全链路升级为 **6 路国内高速 CDN 并发竞速（EdgeOne / gh-proxy.org / CDN / 香港 / 备用 + 直连）+ 慢节点 64 KB/s 自动熔断秒切 + 实时速率进度条**（实测 6.38 MB 热更新仅需 **0.5 ~ 0.9 秒**）。老玩家在启动器点「检查更新」一键秒升！

---

## 📦 立即下载（v2.0.5 启动器热更新 / v2.0.4 完整纯净包 · N/A/Intel 全卡统一）

> **100% 纯净封装**：经自动化洁净审计确认 **0 个人存档、0 第三方 MOD 夹带、0 运行日志、0 邮箱缓存、0 历史实验版内核**，解压即用，内置完整《使用说明.txt》。
> - **GitHub 发布页直达**：[v2.0.5 极速更新](https://github.com/Seve11en/ChineseCanFly/releases/tag/v2.0.5) · [v2.0.4 完整包发布页](https://github.com/Seve11en/ChineseCanFly/releases/tag/v2.0.4) · [Releases Latest](https://github.com/Seve11en/ChineseCanFly/releases/latest)
> - **☁️ 国内高速下载 — 夸克网盘（`中国人能飞-v2.0.4-完整发布包_20261219.zip` · 438.15 MB，解压后在启动器内一键秒升 v2.0.5）**：https://pan.quark.cn/s/8b101e4e9f30 提取码：`3ZEf` （夸克APP口令：`/~5d9a3d6kpx~:/`）

| 发布包 | 体积 | 适用场景 |
|---|---|---|
| **`ChineseCanFly-v2.0.4-Full-AllInOne.zip`** | `438.15 MB` | **新用户推荐一步到位**：含启动器 + Zen 5 / Zen 4 PGO + 通用 AVX2 + VODKA v0.7.7 + LARP v0.6 + 全套运行库与 DLSS 5 + 《使用说明.txt》 |
| **`ChineseCanFly-v2.0.4-LauncherOnly.zip`** | `6.36 MB` | **仅升级启动器外壳**（或在启动器内点击「检查更新」一键热更新） |
| **`ChineseCanFly-v2.0.4-RuntimePack.zip`** | `182.85 MB` | **独立基础运行库包**（D3D12 / DLSS / Streamline / FSR / XeSS / SDL3 / locales，供启动器内「一键补齐缺失运行库」自动拉取） |
| **`ChineseCanFly-v2.0.4-DLSS5-NR.zip`** | `189.02 MB` | **独立 DLSS 5 神经渲染前置包**（`dlss-nr-compat/nvngx_dlssnr.dll`，供启动器内「一键部署 DLSS 5 前置」自动拉取） |
| **`ChineseCanFly-v2.0.4-CCFKernel-Zen5-PGO.zip`** | `11.44 MB` | **单独获取自研 Zen 5 PGO 内核**（9800X3D / 9950X3D 等专享） |
| **`ChineseCanFly-v2.0.4-CCFKernel-Zen4-PGO.zip`** | `11.44 MB` | **单独获取自研 Zen 4 PGO 内核**（7800X3D / 7950X3D / 7840H 等专享） |

---

## 🔥 v2.0.4 核心修复与升级

1. **根治树木明暗闪烁与铁丝网/树叶摩尔纹闪烁（无论是否开光追）**
   - 自研内核集成局部阴影隔离（`LARP_LOCAL_SHADOW_ISOLATION`）与禁用次级负 LOD 偏移，彻底解决树木明暗闪动与铁丝网锯齿闪烁。
   - 启动器默认切换为实测最优组合 **`LARP_DLSS_PRESET=K` + `LARP_DLSS_REACTIVE=1`** + 清零超分锐化（原生 2K 硬件光追实测高频边缘闪烁再降 **`-29.3%`**、锐化白点毛刺暴降 **`-72.7%`**、进城反涨 **`+4 FPS`** 且 0 管线重编译）。
   - 已通过真实进城 **D3D12 Debug Layer 0 错误验证**。

2. **修复 PC 键鼠操纵丝滑度 & 完整移植 `larp-frontier` PS5 DualSense 手柄增强**
   - 补齐 `bindings.ini` 驼峰配置解析（`KeyboardDriving` / `VehicleAutoCenter` / `SprintMode` / 飞行键位），实装步行按住 Shift `9 Hz` 自动连点冲刺（`SprintMode = tap`），菜单/载具/飞行零干扰。
   - 完整移植 `larp-frontier` PS5 DualSense 套件：PS5 原生载具引擎触觉 + R2 自适应限速阻尼档位（`ps5_drive`）、满功率触觉/马达输出（`LARP_DS_FULL_POWER`）、空闲状态防音圈静音修复、385 阶 1.3 kHz Kaiser 抗混叠低通滤波 + `+20 dB` 触觉增益（`gameinput` 192/192 单元测试通过）。

3. **新增「缺失运行库一键补齐」与「DLSS 5 前置一键下载/部署」**
   - 「体检与终端」页与「画质与引擎 → DLSS 5 & HDR10」页全面接入三层兜底一键部署：**离线内置 / 本机目录与 NGX 缓存秒补 → 国内镜像一键下载（实时进度条 + 优先拉取独立 `RuntimePack.zip` / `DLSS5-NR.zip`）→ 本地 `.dll` / `.zip` 校验导入**，全程保护用户存档、MOD 与配置零覆写。
   - DLSS 5 面板实时检测 `nvngx_dlssnr.dll`、`nvngx_dlss.dll`、NVIDIA 驱动版本（≥610.88 提示）与当前引擎支持状态，非 VODKA 启动项时提供一键切换按钮。

4. **彻底修复共享 MOD 与 `ViceHook.dll` / `Kerosene.asi` 加载**
   - 启动任意版本化引擎时自动挂载 NTFS `mods` 目录联接并同步 `winmm.dll` / `protagonist-swap.ini`，检测到启用 `ViceHook.dll` 时自动注入 `LARP_PLUGIN_HOST=ViceHook.dll`。

5. **新增 NVIDIA 驱动着色器堆三档自由切换（512 / 1024 / 2048 MiB）与 16 项体检**
   - 「体检与终端」页常驻 `512M 默认` / `1024M (8G稳)` / `2048M 推荐` 三个选择按钮，一键 UAC 提权覆盖全部三引擎，随时自由切换或还原默认，告别 `0x887A0005` 设备丢失崩溃。
   - 同步修复 `device_removed=true` 误报与跨会话日志污染。

6. **双架构 PGO + Fat-LTO 内核与 CPU 自动匹配**
   - 自动识别 Zen 5（`znver5-pgo`）、Zen 4（`znver4-pgo`）与 Intel / 老款无 AVX-512 处理器（通用 AVX2 兜底），配合 8 线程最优录制调度与原生中文赛博 F9/F10。

---

## 🛠️ 从源码编译

```bash
cargo test
cargo build --release
```

## 🔐 v2.0.4 校验清单（SHA-256）

```text
ea9841ef912138c26d8e724c2fc0b2e212c6a979168d83925cf635d93da30856  ChineseCanFly-v2.0.4-LauncherOnly.zip
3b1aa66107b4822b734b035f5d283d2d0fefa11ec4e03591c7156cfd2c2ba0c5  ChineseCanFly-v2.0.4-CCFKernel-Zen5-PGO.zip
99ca51ffdc34c68df98a9dc8e5ef3b7db17e495a23406f4ba43c358b8e11e136  ChineseCanFly-v2.0.4-CCFKernel-Zen4-PGO.zip
f11dc5c1f646787b7a859b2ed0dabff1abd69e4d42192dc6b0cc78a24ab16e2e  ChineseCanFly-v2.0.4-RuntimePack.zip
8cab825b0e3a19ded96b2d49047651691845edbe3f0280d3696b8cf52fb8a0b9  ChineseCanFly-v2.0.4-DLSS5-NR.zip
71385a6bb463d6cbc5f8ee60ea6ce44efddcf1eb4588c387195630726db640cc  ChineseCanFly-v2.0.4-Full-AllInOne.zip
```
