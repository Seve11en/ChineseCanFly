# 🦸‍♂️ 中国人能飞 · 全硬件自适应启动器（v1.0.7 全卡统一 · VODKA v0.7.7 内核 + 动态算帧版）

专为 PC 玩家打造的 **GTA 6 开源中文极速启动平台**（Rust + WebView2 原生轻量化，约 2.4 MB，GPL-3.0 开源）。
**N卡 / A卡 / Intel 显卡全系共用同一个下载链接**，启动器运行时自动识别显卡品牌并隔离对应底层库（无需再区分 N卡 / A卡 独立版本）；**v1.0.7** 正式升级至 **VODKA `v0.7.7`（`x86-64-v3` AVX2+FMA+BMI2 + Fat LTO）全卡通用中文内核**，并上线**首页 4 档按机动态算帧与搭配推荐**、**跨盘自动识别游戏与着色器缓存**、**游戏内 100% 汉化百分比进度条**与**全硬件统一自动热更新**。

---

## 📦 立即下载（v1.0.7 最新版 · N/A/Intel 全卡统一单链接）

> **v1.0.7 全卡通用中文内核 + 动态算帧版**：NVIDIA / AMD / Intel 显卡共用同一个下载链接，无需再区分 N卡/A卡 独立安装包！
> - **GitHub 最新版直达**：[v1.0.7 发布页](https://github.com/Seve11en/ChineseCanFly/releases/tag/v1.0.7) · [Releases Latest](https://github.com/Seve11en/ChineseCanFly/releases/latest)

| 版本 | 适用显卡 | 开源网直连下载 | ☁️ 国内高速下载（夸克网盘，历史/完整包备用） |
|---|---|---|---|
| **🚀 全卡统一新版 (`v1.0.7` · 推荐)** | **NVIDIA / AMD / Intel 全系显卡统一单链接**（内置 VODKA `v0.7.7 x86-64-v3` 全卡通用中文内核，运行时自动隔离 N/A/I 底层库） | [v1.0.7 发布页](https://github.com/Seve11en/ChineseCanFly/releases/tag/v1.0.7) · [最新版入口](https://github.com/Seve11en/ChineseCanFly/releases/latest) | 同右（已合并统一通道，老版本可通过启动器内一键在线更新直升 `v1.0.7`） |
| 历史参考：`v1.0.3` 通用/N卡夸克整合包 | NVIDIA RTX / GTX、Intel Arc | [v1.0.3 发布页](https://github.com/Seve11en/ChineseCanFly/releases/tag/v1.0.3) | [夸克网盘完整包 (195 MB)](https://pan.quark.cn/s/fc8ff2d60d1f) · 提取码：`56Yr` · 口令：`/~b04a3d2iFU~:/` |
| 历史参考：`v1.0.3-amd` A卡夸克整合包 | AMD Radeon RX 6000 / 7000 / 9000 (RDNA 2/3/4) | [v1.0.3-amd 发布页](https://github.com/Seve11en/ChineseCanFly/releases/tag/v1.0.3-amd) | [夸克网盘完整包 (138 MB)](https://pan.quark.cn/s/113795546549) · 提取码：`9eLq` · 口令：`/~cff13d2jMK~:/` |

> **下载选包指引**：
> - **老用户一键升核（已有 `v1.0.3 / v1.0.5 / v1.0.6` 完整包，强烈推荐）**：直接在启动器内点击「检查更新」自动在线升级；或下载 [v1.0.7 发布页](https://github.com/Seve11en/ChineseCanFly/releases/tag/v1.0.7) 中的 **`ChineseCanFly-v1.0.7-KernelUpdate.zip`（16.7 MB，含新版启动器 + `VODKA v0.7.7` 全卡通用中文内核 + 183 个配套着色器）**，解压覆盖游戏启动器根目录即可（**100% 保留存档、着色器缓存与 MOD**）。
> - **仅升级启动器外壳**：下载 **`ChineseCanFly-v1.0.7-LauncherOnly.zip`（1.1 MB）** 覆盖根目录 `中国人能飞启动器.exe`。
> - **新人首次使用**：优先访问 [v1.0.7 发布页](https://github.com/Seve11en/ChineseCanFly/releases/tag/v1.0.7) 下载完整整合包（或使用上方夸克网盘完整整合包解压后在启动器内一键在线升级至 `v1.0.7`）。

---

## ✨ v1.0.7 核心更新与亮点特性

1. **底层引擎升级至 VODKA `v0.7.7`（`x86-64-v3` 全卡通用中文内核）**
   - 采用官方标准 `x86-64-v3`（AVX2+FMA+BMI2 + Fat LTO）编译，兼容所有 Intel 4代+ 与全系 AMD Ryzen 处理器；合入 `v0.7.7` 三波 CPU/GPU 提交优化、8 GB+ 显存减负（Copy Slab 复用 + 堆隔离 + BLAS 压缩）与 DirectStorage 持久化 ZLIB 磁盘缓存，极限炸街 CPU 准备效率提升 **~25%~38%**，稳态最差大卡顿压至 **`68~104ms`**。
   - 原生合入 `vodka-rdna` A卡玻璃/纹理分片修复、Blackwell `nvidia-od` 阴影修复及 `183` 个官方 `VSH5` 配套替换着色器；首次从 `v0.7.6` 升级进游戏会通过中文百分比进度条重建一次 `VSH5` 缓存（保留旧 `cache` 目录，完成后热启约 16 秒）。
2. **首页 4 档按机动态算帧 & 展示本机实际搭配推荐**
   - 自动结合本机显卡型号、显存容量、CPU 架构、内存频率（SMBIOS MT/s）与显示器刷新率，实时推算首页 4 个预设档位的**预估帧率区间**，自动标出 **「★ 本机最推荐」**（显存/算力不足档位如实预警），并在卡片底部直接预览点击后本机实际套用的搭配参数。
3. **接入 `v0.7.7` 新加速护盾 · 防拍频抖动 · 磁盘自保护**
   - 新增 **`LARP_ASYNC_CLOSE`**（后台异步关闭指令列表，削平高速飙车卡顿）、**`LARP_CBV_SCRATCH_REUSE`**（常量草稿复用）、A卡 8~12G 专属 **`LARP_ALIAS_SHARE`**（平铺别名省显存），并清理旧版失效开关。
   - 不开帧生成时自动关闭 `Reflex` 消除 60 帧拍频抖动、默认 5 线程锁住真硬件异步计算；启动前自动检测缓存盘剩余空间动态限制 `LARP_DSTORAGE_ZLIB_CAP_MB`（2G / 4G / 8G），防止小容量硬盘被撑爆。
4. **全卡统一通道 + 运行时显卡品牌自动隔离（N/A/Intel 单链接）**
   - **NVIDIA / AMD / Intel 显卡全系共用同一个下载链接**，启动器运行时自动识别显卡品牌并隔离对应底层库（A卡自动屏蔽 N 卡专属环境变量并启用 RDNA 安全策略）；支持全硬件统一在线热更新。
5. **游戏内 100% 中文覆盖层提速 + 跨盘无损继承**
   - 内置微软雅黑 + Bahnschrift **持久 GDI 字模池**，首次按 `F9/F10` 及中文百分比进度条（`正在编译渲染管线 xx.x%` / `管线就绪 xx.x%`）绘制提速约 15 倍、消除微卡顿，并同步中文化 `v0.7.7` 左右摇杆灵敏度/曲线设置。
   - 0.4 秒内跨盘自动识别游戏本体、旧启动器、全部 `000900 / 0900` 存档、`mods` 与旧着色器缓存 `cache\`（零拷贝秒套用、导入前自动备份）。
6. **「画质与引擎」4 子页签 · 经典 GTA5 键位 · 炸街日志对比 · 安全模式**
   - 护眼暗灰蓝主题搭配 `基础画质`、`DLSS 5 与 HDR10`、`高级引擎与加速护盾`、`本机排障速查` 4 个子页签与红绿灯禁选锁；支持一键套用 Steam GTA5 经典键位、自动解析 `logs\launcher.log` 双局公平对比、防崩溃安全模式与脱敏排障包导出。

---

## 📜 开源协议

本项目基于 **GNU General Public License v3.0 (GPL-3.0)** 开源发布，完整启动器源码随 Release `Source.zip` 同步提供。
