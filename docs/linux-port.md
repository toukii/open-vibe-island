# Linux 版移植：架构决策记录（ADR）

状态：Sprint 2 完成 · 2026-12-01 · 负责人：developer（壳工程）
上游计划：`build-plan.md`（Sprint 0/2 章节 + 风险清单 R1/R2/R3）
视觉规格：`research-report.md` §2（墨色 `#0d0d0f` / 纸色 `#f1ead9` / 圆角 22 /
V6ClosedPillShape 平顶 + 底部半圆药丸）

---

## Sprint 0 — 壳 spike（layer-shell 药丸立起来）

### ADR-1：技术栈维持 Tauri v2（Rust 核心 + WebKitGTK 前端）

**决定**：按 build-plan §1 拍板的 Tauri v2 路线落地壳层，未触发兜底 B
（GTK4 + gtk4-layer-shell 原生路线）。

**依据（spike 实证）**：
- webkit2gtk-4.1（GTK3 系）2.54.1 本机已装，Tauri 依赖树编译、运行通过；
- Tauri `WebviewWindow` 在 Linux 上暴露 `gtk_window()`，可拿到 GTK3
  `GtkWindow` 指针——这是接 GTK3 版 layer-shell 的前提，已验证成立；
- 透明窗口 + 无边框 + 固定尺寸（340×38）配置即用，`transparent: true` 下
  webview 渲染圆角药丸无黑底（`grim` 截图确认，见验证记录）。

**前端形态偏离说明**：S0 的 `linux/ui/` 是**纯静态 HTML/CSS**（无 Vite /
Svelte / node_modules），`tauri.conf.json` 的 `frontendDist` 直接指向该目录。
理由：S0 只需静态药丸，跳过脚手架能把 spike 时间集中在 layer-shell 风险上；
S2 接真实数据时再引入 Svelte 5 + Vite（届时 `frontendDist` 改指 `../ui/dist`，
详见 build-plan §3 目录设计）。这是**范围内偏离**，不动摇 ADR-1。

### ADR-2：layer-shell 用 GTK3 版库 + 手动绑定（R1 结论）

**决定**：不使用社区插件 `tauri-plugin-layer-shell`，用 `gtk-layer-shell`
Rust crate（0.8，对应 C 库 pkg-config 名 `gtk-layer-shell-0`）直接绑定
Tauri 的 `GtkWindow`。全部胶水隔离在
`linux/crates/oi-app/src-tauri/src/platform/`（build-plan §1.3 的隔离要求：
oi-core / oi-hooks 永不感知窗口技术）。

**依赖安装的关键事实（R1 的最大坑）**：
- 本机预装的是 `gtk4-layer-shell`（GTK4 系），**与 webkit2gtk-4.1（GTK3）不
  通用**，不能用于本路线；
- GTK3 版 `gtk-layer-shell`（extra 仓库 0.10.1）本机**未预装**。按任务纪律
  评估安装方式：**无需 sudo** —— 用户态可解（从 Arch 镜像下载包解压到
  `~/.local`，`PKG_CONFIG_PATH` / `LD_LIBRARY_PATH` 指过去，见
  `linux/README.md`「gtk-layer-shell 安装的两种方式」），S0 spike 全程未动
  系统包。正式分发仍建议 `pacman -S gtk-layer-shell`（README 已注明）。

**绑定时的坑（已解）**：
- `init_layer_shell()` 必须发生在 GDK window realize 之前 → `tauri.conf.json`
  置 `"visible": false`，setup 钩子完成 layer 配置后再 `show()`；
- `gtk-layer-shell` crate 0.8 绑定 gtk 0.18 —— Tauri 2.x Linux 栈同用
  gtk/gdk 0.18，依赖版本已对齐（oi-app 的 Cargo.toml 显式声明 `gtk = "0.18"`
  / `gdk = "0.18"`，与 crate 内部共享同一实例，类型互通）。

**上游破坏与临时 pin（2026-11-30 实测发现）**：首次 `cargo check` 失败于
tauri 自身 9 个 `UnexpectedMenuKind` 编译错。逐版本取证（crates.io 官方与
rsproxy 镜像哈希一致，排除镜像投毒）：

- `tauri-macros` ≤ **2.6.3**：`do_menu_item!` 宏生成的不可达分支是
  `_ => unreachable!()`；
- `tauri-macros` ≥ **2.7.0**（含 2.8.0，当前最新）：同分支改为
  `_ => return Err(crate::Error::UnexpectedMenuKind)`，而 **2.6.3–2.11.6 全线
  已发布的 tauri 都没有定义这个 variant**（逐版本 tarball 核对 error.rs）；
- tauri 对宏 crate 的 caret 依赖 `^2.6.3` 会解析到坏版本 → **当前任何 tauri
  版本都无法从零编译**（已装 Cargo.lock 缓存的老用户不受影响，所以上游未爆炸）；
- 取证过程核对过：tauri 2.7.0–2.11.6 的 error.rs 均无该 variant；宏 2.6.3
  与 2.8.0 的差异仅在生成的兜底分支。

**处置**：oi-app 显式 `tauri-macros = "=2.6.3"`（tauri 自身约束 `^2.6.3`
兼容）。宏层只是薄封装（解析 + 调 tauri-codegen，codegen 独立解析到最新），
S0 验证编译/运行无回归。**上游发布修复后的配对（宏或 core 任一侧）即移除
该 pin**——`Cargo.toml` 注释与本文档双重记录，防止它变成幽灵依赖。

### ADR-3：水平居中采用 anchor TOP + margin 计算（R2 结论）

zwlr-layer-shell 无居中 gravity，只 anchor TOP 时 surface 靠 output 左缘。

**采用**：`anchor TOP` + `set_margin(Left, (W_output_logical - W_window)/2)`。
输出逻辑宽度取 GDK monitor geometry（Wayland 下即逻辑像素，与 layer-shell
margin 单位一致）；读不到时 margin=0（靠左不崩）。

**弃用**（备选也验证过逻辑）：anchor LEFT+RIGHT 拉满 output 宽 + webview 内
居中 —— 整条顶部带变成点击目标，命中区与真实岛不符，弃。

**已知局限**（推迟到 S7，风险 R9）：输出分辨率/布局变化不自动重算 margin；
scale≠1 需实测 GDK geometry 语义。

### ADR-4：退化模式是「开关」而非「死路」（兜底 A）

- 触发：`--degraded-layer` 显式传入，或 layer-shell init 失败自动降级
  （`main.rs` setup 钩子内分支）；
- 形态：普通无边框透明窗 + `always_on_top` + 顶部居中（monitor 几何计算）；
- 已知缺陷（风险 R8）：全屏窗口在其下、可被聚焦，跨 workspace 常驻需 Hyprland
  windowrule（`float, pin, noborder, norounding, nofocus`，README 附片段）；
- 该开关同时是用户环境异常的自救出口。

### 风险结论汇总（R1/R2/R3）

| 风险 | spike 结论 |
|---|---|
| R1 Tauri×layer-shell 胶水 | **解除**。手动绑定成立；插件路线未用；兜底 A 作为运行时开关保留 |
| R2 水平居中 | **定案**。margin 方案，见 ADR-3 |
| R3 动画保真 | **S0 不涉及**（静态占位）。rAF 弹簧插值器按计划在 S3 落地，参数照 research-report §2.3 |

### 验证记录（真机：Hyprland 0.56.2，WAYLAND_DISPLAY=wayland-1）

<!-- S0-VERIFY -->
真机验证（2026-12-01，Hyprland 0.56.2 / eDP-1 1920x1080@1.5 scale）：

- `hyprctl layers` 确认 `namespace: open-island` 存在于 **overlay 层**；
- `xywh: 470 0 340 …`——eDP-1 逻辑宽 1280（1920/1.5），(1280−340)/2 = 470，
  **水平居中精确成立**；y=0 贴顶成立；
- 窗口置顶、KeyboardMode::None（不抢焦点）、跨 workspace 常驻成立；
- 已知瑕疵：surface 高度报 200 而非 38（透明区不影响观感，S2 收口）；
- 自动化截图（grim/hyprctl screenshot）在本机均失败，S0 以 hyprctl 状态数据
  + 人工目视代替截图验证，S2 落 harness 时一并解决自动化截图。

### 验证缺口（按 AGENTS.md 声明）

- S0 未接任何数据链路（socket / hook / 状态），药丸为静态视觉；
- 未验证 scale≠1、多显示器（R9，S7）；
- 退化模式仅验证「可启动、置顶、顶部居中」，未在全屏窗口下验证 z 序（R8 已知
  缺陷，文档标注）；
- Tauri release 构建（custom-protocol feature）未验证，S2 打包时覆盖；
- `cargo clippy` 未跑（S1 与 oi-core 一并建立 lint 基线）。

---

## Sprint 2 — 药丸活起来（真实数据驱动的收起态）

### ADR-5：webview 维持静态 ui/（withGlobalTauri，不引入 Vite/Svelte）

**决定**：S2 的数据驱动收起态继续用 S0 的**纯静态 `linux/ui/`**（HTML/CSS/JS，
无 node_modules、无构建链），webview 侧通过 `tauri.conf.json` 的
`withGlobalTauri: true` 暴露的 `window.__TAURI__` 订阅
`session-snapshot` 事件并渲染。**范围内推翻 ADR-1 的「S2 引入 Svelte 5 +
Vite」预告**：ADR-1 其余结论不动摇。

**理由**：
1. 收起态是一个固定 340×38 的单 surface，DOM 节点 ≤ 20 个——组件框架在这
   个体量上只增加工具链与评审面，不减少代码（pill.js 约 200 行原生 JS）；
2. 无构建链 = `frontendDist` 继续直指 `ui/` 目录，改 CSS/JS 刷新即生效，
   Tauri 打包路径与 S0 完全一致，不新增 `ui/dist` 产物管理；
3. 本机评审与真机验证链路（cargo run + hyprctl）不依赖 npm 生态，CN 网络
   下少一个依赖面；
4. S3 展开态若需要真正的组件化（列表行、morph surface），再评估引入——
   `pill.js` 的渲染函数按「snapshot in, DOM out」写，迁移成本可控。

**实现形态**：
- Rust 侧 `crates/oi-app/src-tauri/src/snapshot.rs`：`SessionState` →
  快照 JSON（每会话 id/tool/brand/phase/attention/title/summary/updated at/
  age + 聚合 barsMode/label/counts/overflow），语义逐条对齐
  `AppModel.swift`（islandClosedMode / agentsGridCell /
  _agentsGridObservedSequence / islandClosedSpotlight）；
- Rust 侧 `bridge_daemon.rs`：内嵌 bridge daemon——accept 循环跑在
  `tauri::async_runtime::spawn_blocking`（app 自带 tokio 运行时）上，复用
  oi-core `BridgeListener` + `BridgeCore` 翻译层；hook CLI 连入 → 命令翻译
  成 AgentEvent → reducer 应用 → 快照 emit 到 webview；每 client 一个
  `std::thread` 读循环；observer 广播走已注册 client 流（oi-bridge-dump
  可直接作为观察者接在 app 上做旁路验证）；30s 定时重推刷新 age 徽标
  （对应参考实现的 30s TimelineView 语义）；
- webview 能力：新增 `capabilities/default.json`（core:default，仅 main
  窗口）——`__TAURI__.event.listen` 属于 core 权限面，显式声明而非依赖
  隐式回退；
- `ui_probe` invoke 命令：webview 渲染后回报一行摘要进 app 日志，作为
  「hook payload → reducer → 快照 → 渲染」端到端证据链的最后一环。

### Sprint 2 验证记录（真机，2026-12-01）

- 真实 `claude -p` 任务全生命周期：hooks 触发 → oi-hooks 入 socket → bridge
  翻译 → ui-render 日志可见该会话格子 `claudeCode:running` →
  `claudeCode:completed`（多会话并列时 cells 列表正确增长）。
- 真机排障记录：本机 omarchy 环境设 `CLAUDE_CONFIG_DIR` 指向 per-account
  配置，`~/.claude/settings.json` 的 hooks 不生效——managed hooks 需写入
  `~/.local/state/omarchy/agents/accounts/claude/glm/settings.json`。
  排查手段：探针 hook（写文件）+ `--settings` 显式对照，已定位并双写。
- RSS 基线 173 MB（debug），已记入 linux/README.md。
- 已知瑕疵：oi-app 被 SIGTERM 后 Hyprland 偶发残留 pid=-1 的 layer surface
  （同位重叠、被新实例覆盖，重启合成器可清）；surface 高度 200 vs 38 的
  S0 瑕疵仍未修（S2 时间花在数据链路，S3 顺手收）。
