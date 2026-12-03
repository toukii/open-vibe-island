# Linux 版移植：架构决策记录（ADR）

状态：Sprint 6 完成 · 2026-12-02 · 负责人：developer（壳工程）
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

---

## Sprint 3 — 岛壳：药丸 ↔ 展开面 morph + 会话列表

### ADR-6：单一固定 surface（520×610 永不 resize）+ input region 跟随形状

**决定**：layer surface 永久为**展开态尺寸** 520×610，收起药丸（340×38）与
展开岛（≤520×610）是同一 surface 内**交叉淡入的两个内容层**——与 mac 参考的
OverlayPanelController 一致（"window never resizes"，panelSize 即展开尺寸）。
Wayland input region 跟随可见形状（收起=药丸矩形，展开=岛矩形），透明余量
永远 click-through，保持 S0「命中区只有药丸本身」的取舍（弃用 anchor
LEFT+RIGHT 拉满宽的方案继续成立）。

**理由/实现**：
- 尺寸钉住：`tauri.conf.json windows[0]` 520×610 + layer_shell.rs
  `set_default_size` + `resize` 双保险。gtk-layer-shell 有意不提供尺寸 API
  （surface 跟随 GtkWindow 默认尺寸），S0 只配了 Tauri 尺寸导致 WebKit 自然
  高度胜出（200px 缺陷）——显式钉住后关闭该 S0 遗留；
- input region：`set_island_bounds` Tauri 命令（webview 拥有可见几何：它测量
  会话列表高度；surface 拥有合成器状态），GTK 侧用 cairo Region
  **替换式**更新（先 `input_shape_combine_region(None)` 清空再 combine，
  否则是叠加不是替换）；
- 键盘：`KeyboardMode::None ↔ OnDemand` 随展开翻转（OnDemand 是 ADR-8 的
  前提），GTK 调用统一经 `run_on_main_thread` 串行化。

### ADR-7：morph = 单一参数化 path 的逐帧插值

**决定**：收起与展开共享**一条**参数化 path `islandPath(x, w, h, r)`
（`V6ClosedPillShape` 的 SVG 移植：平顶 + 底部半圆，r 钳制到 w/2 与 h）。
参考实现里 topBar 剖面的 `OpenedIslandSurfaceShape` 本来就是
`V6ClosedPillShape(cornerRadius: 22)`——两条形状是同族参数点
（收起 (90, 340, 38, r19) ↔ 展开 (0, 520, H, r22)），morph 即四元组逐帧
插值，**不做通用 path morph**（webkit 每帧只重写一个 `d` 属性，这是 60fps
的前提，research §2.3 风险 R3 的落地）。

**动画参数**（research §2.3）：
- 展开：spring(response 0.42, dampingFraction 0.8)，驱动 rAF 半隐式 Euler
  （spring.js，S2 hover 同源）；
- 收起：timingCurve(0.4, 0, 0.2, 1) 计 0.30s（cubic-bezier x(u)=t 牛顿迭代
  + 二分兜底求 progress）；
- 内容交叉淡入：easeOut 0.18s；被揭示层延迟 **0.06s**——严格小于对侧
  0.18s 淡出时长，两内容层任一时刻至少一层可见，morph 全程岛不空窗
  （反馈轮 4 修订；旧值 0.12s 延迟 + 0.36s 卸载会让药丸先彻底消失再等
  面板，用户读作「刘海消失」）。内容层永久驻留（只靠 opacity +
  pointer-events，不再 display:none 卸载）——display:none 重入会整段
  跳过 transition，时序不确定；CSS 由 `body[data-island]` 状态翻转驱动；
- 动画器取消：spring.js 新增 `stop()`——硬停 rAF、pending 帧观察到 stopped
  后不再续排、不再回调。morph retarget/取消（如展开中途收起）依赖它，
  否则旧动画器继续写 path，与新动画器双写竞态。

### ADR-8：收起入口（Esc / 指针离开 / 点击外部 / 关闭按钮）

**最终决定（两轮用户反馈后的明确修订）**：展开列表保留四个用户入口，全部收敛到
同一 collapse 路径——
1. **Esc** keydown：展开态 surface 持 OnDemand keyboard，webview 收得到 key；
2. **指针离开**：仅在展开列表 settle 后启用，离开 300ms 收起，100ms 内回入会取消
   pending timer；完成卡和待审批卡不套用此计时器；
3. **点击外部**：展开态 OnDemand keyboard 下，外部点击使 GTK `is-active` 翻 false →
   Rust 发 `island-blur` → webview collapse；
4. **头部关闭按钮**（反馈轮 2 新增的可见入口）。

另有第 5 条**非用户入口**：行点击跳转成功后自动收起（reason=jump，焦点已移去终端）。
早期行间隙重建和 hover 闪烁曾导致误收，反馈轮 4 因而移除 pointer-leave；这些根因已由
原地 row reconciliation、完整 input region 和 blur 抑制修复。用户随后明确要求恢复
「离开即收」，故以 300ms 宽限重新启用。这是两轮相反反馈后的最终产品决定，不再沿用
此前「指针离开永不收起」的规则。

### Sprint 3 验证记录（真机：Hyprland 0.56.2，2026-12-01）

- 测试/lint：`cargo test -p oi-app` **8/8 绿**（新增 snapshot wire-key 测试
  锁 camelCase 契约）；`cargo clippy -p oi-app` **0 error**（仅余 1 条
  S2 前就存在的 workspace `tokio` 未用依赖 warning）。
- surface（ADR-6）：`hyprctl layers` → `xywh: 380 0 520 610`
  （eDP-1 逻辑宽 1280，(1280−520)/2=380 水平居中精确、y=0 贴顶、overlay
  层）；日志 `layer surface pinned to 520x610`。S0 的「高 200」缺陷关闭。
- 数据链路：`oi-hooks --source claude` 注入 UserPromptSubmit（s3-idle）+
  `--source codex` 注入 SessionStart（s3-codex）→ bridge accept → reducer →
  `ui-render` 两行（`bars=running running=2 cells=[claudeCode:running,
  codex:running]`），计数与聚合正确；30s 定时重推正常。
- **真机排障**：`cargo test` / `cargo clippy` **不刷新可运行的
  `target/debug/oi-app`**——07:43 的中间态旧产物让首启呈现 340×200 旧
  surface 且无 pinned 日志；显式 `cargo build -p oi-app` 后复验通过
  （Tauri 在编译期嵌入 ui/ 资产，改前端也必须重建）。教训已写入
  linux/README.md 运行基线。
- 无头 shim 冒烟（node DOM shim + 泵 rAF 驱动 island.js，30 项断言全绿）：
  分区顺序（Needs approval / Needs answer / In progress / Just done /
  Idle）、行 DOM（状态点/徽标/标题/mono age/stale 标记）、overview 计数
  徽标与 ViewThatFits 紧凑回退、展开/收起 probe 与 set_island_bounds
  推送、`stop()` 取消后旧动画器零写入（双写竞态回归项）。
- 期间发现并修复两个缺陷（fix(linux)，此前因 wire bug 展开面板从未真正
  渲染过而未暴露）：snapshot serde 缺 `rename_all`（wire 是 snake_case，
  webview 读 camelCase 全 undefined）；overview waiting 计数查了不存在的
  section id（应聚合 Needs approval + Needs answer）。

### Sprint 3 验证缺口（按 AGENTS.md 声明）

- **展开/收起交互待人工验证**：pill 点击展开、Esc 收起、点击外部
  （island-blur）、指针离开收起——无头环境无法合成点击与焦点（无
  ydotool；`wtype` 是键盘注入，到不了 KeyboardMode::None 的未聚焦
  surface）。shim 已覆盖上述路径的 JS/日志侧（collapse reason、
  expanded=true/false bounds 推送），真机点击链路留人工。
- input region 实际命中区（透明区点击是否穿透到下层窗口）待人工验证；
- scale≠1 / 多显示器 margin 重算（R9，S7）；退化模式 z 序（R8）；
- release 构建、打包与 RSS 复测（S7）。

### 反馈修复轮（2026-12-01，用户真机试用反馈）

**ADR-9：展开首击被误判「点击外部」**
- 现象：用户反馈「关闭按钮不能点击」。排查：①面板原本就没有关闭按钮
  （对齐 mac 收起交互）；②input region 非元凶（展开态矩形 (0,0,520,121)
  完整盖住头部，日志实证）；③真凶是 OnDemand 键盘在展开 settle 时的焦点
  抖动 → island-blur → `panel closed reason=click-outside`，面板内第一次
  点击被当成「点击外部」。
- 修复：头部新增真关闭按钮（纸色 62%、32×32 热区）+ island-blur 双宽限
  抑制（展开 settle 后 900ms、面板内 pointerdown 后 400ms 内忽略 blur）。

**反馈 1：窄岛** — surface 520→420、收起药丸 340→240（morph 参数、
input region、SVG 画布同步）；会话行改两行（点+标题 / 摘要+右对齐 age），
全部 ellipsis 截断，徽标列移除。

**反馈 3：行点击跳转（S6 前置窄版）** — jump.rs 纯函数匹配器：
①title 含 workspace/workdir basename ②class 含 terminalApp
③pid∈TTY 进程集；命中 focuswindow+focusworkspace，未命中岛内 2s toast。
7 fixture 用例 + 真机 hyprctl 测试，15/15 绿。

### Sprint 4 验证记录（真机，2026-12-01）

三个语义裁定（对齐 Swift 原版）：
1. Allow 也写 stdout（`behavior:"allow"` + updatedInput），"仅阻断决定写
   stdout" 解释为「仅 directive 响应写 stdout，acknowledged 不写」；
2. 超时档位（45s/1h/24h）在 hook CLI 侧；服务端仅断连释放 pending，
   迟到 resolve 走 "no longer active" no-op；
3. 审批按钮语义 Deny=secondary / Allow Once=primary（warning 色 #d98c26）。

真机 E2E（注入 fixtures/claude/permission-request.json → oi-hooks 阻塞 →
socket 写 resolvePermission envelope）：
- **Deny 闭环**：hook exit 0，stdout `behavior:"deny"` + message 逐字节
  对齐 docs/hooks.md 的 Claude Code 协议形状；
- **Allow 闭环**：stdout `behavior:"allow"` + updatedInput==toolInput；
- **断链 fail-open**：审批等待中 pkill oi-app → hook 立即 exit 0、零 stdout
  （agent 永不卡死）；45s 超时档位由单测覆盖（tier 常数断言 +
  OPEN_ISLAND_HOOK_TIMEOUT_SECS 只缩不涨）；
- **审批链路两个真 bug（E2E 揪出）**：
  a. 死客户端无界阻塞写 + 全局锁 → 整桥卡死（bounded write 修复）；
  b. serve_client 阻塞读持客户端锁 → directive 永远送不到空闲 hook
     （poll 门控非阻塞读修复）。b 是 a 之下 directive 不可达的最终根因。

验证缺口：真实 UI 点击 Allow/Deny 留用户验收（headless 无法合成点击）；
Codex 阻断路径只接了协议位与 golden，真机验证按计划放 S6。

### 反馈修复轮 2（2026-12-01，用户真机体验反馈）

用户原话：「点击药丸后，会展示当前的 agent 会话；然后刘海屏会消失；而每个
会话的信息展示又有间隔，导致鼠标也不好挪过去。」拆成三个修复：

**① 展开全程岛形不消失**（fix: continuous island visibility）
- 剪影本就由 ADR-7 morph path 逐帧插值、从不消失；空窗出在**内容层**：
  药丸 0.18s 立即淡出、面板延迟 0.12s 才开始淡入，且旧代码在 0.36s 后
  `display:none` 卸载——display:none 重入会让 webkit 整段跳过 transition，
  时序不确定。
- 修复：交叉淡入改**重叠时序**——被揭示层延迟 0.06s，严格小于对侧
  0.18s 淡出时长（面板开始淡入时药丸必然还有可见内容，反之亦然）；
  内容层永久驻留，卸载定时器删除。新增 `morph start expand/collapse`
  probe 与既有 settle probe 一起构成真机时序证据链。

**② 移除「指针离开自动收起」**（fix: drop pointer-leave dismissal）
- 入口清单变更：~~指针离开（150ms 宽限）~~ 移除；保留 Esc / 点击外部
  （island-blur，宽限抑制保留）/ 关闭按钮（+ 行跳转成功 reason=jump
  自动收起）。ADR-8 已同步修订。
- island-blur 抑制在 ADR-9 两条宽限（展开 settle 后 900ms、面板内
  pointerdown 后 400ms）之外新增更强的一条：**指针仍在 surface 矩形内
  （`body` 的 `:hover`）→ 忽略 blur**。真实的外部点击必然先把光标移出
  input region（`:hover` 随 pointerleave 清除）再触发焦点变化，因此
  「hover 中收到 blur」只能是 GTK 焦点抖动。每条抑制都有独立 probe 行。

**③ 行间隔鼠标迁移断裂**（fix: rows mouse-traversable）
- 会话行原为 `margin: 0 8px` 通栏内缩——行框外的 8px 竖向条带 hover
  高亮与可点 affordance 双双缺席，加上分区头 `padding: 10px 16px 4px`
  的透明带，鼠标跨行时反复进出「没东西可点」区。
- 修复：行改**通栏**（`margin: 0`、`padding: 5px 16px`，文字对齐 16px
  不变），行间零纵向 margin 紧贴堆叠，hover 热区 = 整个面板宽 × 整行高，
  无缝可跨；分区头紧凑化 `7px 16px 3px`。
- input region 确认：展开态推送的就是整个面板矩形 `set_island_bounds
  expanded=true rect=420xH at (0,0)`（`measureOpenRect` 全宽全高），
  行间隙对应的透明像素也在命中区内。

验证：headless DOM-shim 39 断言全绿（morph 逐帧 path 非空且持续插值、
两次展开 fade 都真实运行、pointer-leave 不再触发收起、`:hover` 中 blur
被抑制、blur 出 hover 且过宽限仍正常收起、Esc / 关闭按钮收起、CSS 重叠
不变式 `0.06 ≤ 0.18` 双向成立、行通栏/分区头紧凑、row DOM 跨快照复用）；
`node --check` + `cargo test -p oi-app` + 重建后真机注入 permission-request
渲染见 ui-render。真机点击链路（展开/收起/跨行移动鼠标）留用户验收。

### 反馈修复轮 3A：锁屏隐藏（2026-12-01，P0 隐私修复）

layer-shell 的 `overlay` 层级可能盖在锁屏界面上，不能依赖 z-order 保护会话
内容。`oi-app` 新增 `oi-lock-watcher` 线程，隐藏整个 layer surface：

- **主通道**：启动时从 `XDG_SESSION_ID` 取 session id；缺失时只执行一次
  `loginctl list-sessions --no-legend`，按当前 uid 优先选择图形 seat。之后每
  2s 执行 `loginctl show-session <id> -p LockedHint --value`，`yes` 表示锁定。
- **备用通道**：同一个 2s 周期直接扫 `/proc/<pid>/comm`，精确匹配
  `hyprlock` / `swaylock` / `gtklock` / `waylock` / `i3lock` / `xlock`，不 fork
  `pgrep`。两个信号是 OR 关系；hint 清除且锁屏进程消失才恢复。loginctl 在已报
  `yes` 后若瞬时读失败，保持隐藏（fail closed）。
- **幂等与重绘**：首次检查在初始 `window.show()` 之前，避免已锁定时启动仍漏
  一帧；之后只有 locked 状态变化才调度 GTK `hide()` / `show()`。隐藏期间
  `session-snapshot` 不再 emit，恢复并完成 `show()` 后立即重推最新 reducer
  快照。状态切换日志为 `session locked → hiding island` /
  `session unlocked → restoring island`。

真机验证（session 2）：直接调用 logind 的
`org.freedesktop.login1.Session.SetLockedHint(true)` 后，`loginctl show-session 2
-p LockedHint --value` 返回 `yes`，一个轮询周期内 `hyprctl layers` 中
`namespace: open-island` 从 1 变 0；设回 `false` 后从 0 恢复 1，日志出现一对
锁定/恢复 probe，恢复后出现新的 `ui-render`。另以 comm 恰为 `hyprlock` 的临时
进程验证备用通道：LockedHint 保持 `no` 时仍隐藏，进程退出后恢复。

注意：本机没有响应 `Session.Lock` 的锁屏客户端，因此 `loginctl lock-session 2`
虽 exit 0，但**不会自行把 LockedHint 置 yes**（它只是通知会话锁屏）；真机测试须
直接调用 `SetLockedHint`，对象路径为 `/org/freedesktop/login1/session/_32`。

### 反馈修复轮 3B/C：悬停闪烁与面板背景（2026-12-01）

**闪烁根因**不是 collapsed-pill hover spring（展开态处理器已禁用），而是
`renderSections()` 每次快照先执行 `sectionsEl.textContent = ""`，再把缓存行全部
append 回去。`rowCache` 虽保存了节点，但清空/重挂仍让行反复离开文档，打断
`:hover`、重启 background transition；phase/presence 原来还包含在 cache key 中，
普通的 running→completed 也会重建整行。旧真机日志同时出现同内容下
`153↔155` / `114↔116` 的 bounds 抖动和连续 GTK blur，说明 DOM 重排又在反复
重设 input region/keyboard mode，放大了可见闪烁。

修复为**有序、原地 reconciliation**：section header 与 row 都按键缓存，目标位置
相同则完全不做节点搬动；仅真实增删/排序时 insert/move/remove。行 key 只保留
card/row 结构差异，phase、presence、dot、文字与 age 全部原地更新。相同 bounds 由
`pushBounds` 去重，不再发起 GTK 调用。新增 `row-hover enter/leave` 以及悬停中快照
的 `row-hover preserved … inserts=0 moves=0 removes=0` probe；若行仍被摘掉则记录
`row-hover interrupted`。

**背景覆盖**：新增 `.panel-surface::before` 墨色 `#0d0d0f` + 发丝线背景，铺满
header、滚动区和 footer；其 x/width/bottom-radius 与 SVG morph 每帧共享同一 rect，
但内容布局固定 420px，避免为背景而压缩内容、反过来干扰高度测量。

验证：Chromium 真实 DOM/CSS 无头回归 14 断言全绿——悬停后连续 8 次相同快照保持
同一行且 section 顶层 childList 变更为 0、bounds 新增调用为 0；running→completed
仍复用行且 pulse/class 正确；背景计算色为 `rgb(13,13,15)`、宽 420px、高度等于完整
面板并包含左右发丝线。所有前端脚本通过 `node --check`。

---

## Sprint 5 — 完成卡 + 通知模式（2026-12-02）

### ADR-9：完成通知是事件负载，不是 completed 状态的重复投影

`PillSnapshot` 新增一次性 `completionNotices`。bridge 在执行命令前记录已完成会话，
只给本次 broadcast 中**新进入 completed 且 `isInterrupt != true`** 的事件生成通知；
30s age refresh、重复 Stop 和 SessionEnd interrupt 均不重复弹卡。通知顺序保持事件
broadcast 顺序，多个会话由 webview 排队。

摘要优先级对齐 `AgentSession.completionAssistantMessageText`：Codex / Claude /
OpenCode metadata 的 `lastAssistantMessage` 优先，session `summary` 兜底；空串与
`Completed` 使用卡内默认「完成」。通知负载独立于普通列表行，后续 30s 快照不会重放。

### ADR-10：独立瞬态 surface + FIFO，不覆盖旧卡

- 完成卡与手动会话列表是两个内容层，共享既有 420px morph 壳和 input region；
  列表的 pointer-leave 收起仍然不存在。完成卡自己监听 `pointerenter`，指针一进入
  即提前收起；否则每张卡各自计时 10s。
- **多会话采用 FIFO**。mac 当前实现并未排队：未悬停时新通知会替换旧通知，悬停时只
  暂缓替换。本 Sprint 任务明确要求连续完成不互相覆盖，因此这里有意改为依次展示；
  用户手动打开列表期间到达的通知也等待列表关闭。
- Markdown 使用固定版本 `marked@12.0.2` + `DOMPurify@3.2.4` 的 minified UMD，
  vendor 在 `linux/ui/vendor/`，继续无构建链。DOMPurify 使用显式标签/属性白名单，
  禁止 script/iframe/object/embed/form 等节点；事件属性不在白名单，图片也不放行，
  避免摘要触发远程资源请求。标题、列表、代码块、引用和表格有基础样式，不做高亮主题。
- 完成事件复用审批的 `popPill`：同一个 `spring.js` Spring(response 0.3,
  dampingFraction 0.5)，scale 1.04；没有完成卡专属 CSS 弹跳动画。
- 真机发现 WebKit morph 的 rAF 未自然 settle，导致收起完成后队列永远等待。现有
  `animateRect` 增加 watchdog（展开 1200ms、收起 450ms）：只在驱动未结束时提交目标
  rect 并执行原 onDone，仍由原 Spring/TimingCurve 驱动动画，不新增第二套动画。

### Sprint 5 验证记录

- `node --test linux/ui/tests/done-card.test.js`：7/7。无头 DOM shim 断言标题/列表/
  代码块 DOM、白名单配置、10s 定时、pointerenter 提前收、FIFO、手动列表期间等待、
  interrupt/重复事件不弹、默认「完成」。全部前端及 vendor JS 通过 `node --check`。
- `cargo test --manifest-path linux/Cargo.toml`：93 passed / 0 failed / 1 ignored
  （既有真机 jump 测试）。仅有既有 unused/dead-code/unreachable-pattern warnings。
- 真机经 `oi-hooks --source claude` 连续注入 Markdown、第二会话完成和 interrupt。
  `ui-render` 首卡为 `headings=1 lists=1 codeBlocks=1 scripts=0 handlers=0`；首卡
  `reason=timeout` 收起后才出现第二卡，两卡均有 `completion popping … scale=1.04`，
  第二卡同样 10s 收起；日志无任何 `s5-final-interrupt` 卡片/present 记录。
- 真机日志：`/tmp/open-island-s5-final.log`。oi-app 已用最终构建重启并保持运行。

验证缺口：hover 提前收由无头 DOM 测试覆盖，未用真实指针自动化复测；最终视觉、
长 Markdown 滚动和 watchdog 兜底后的观感留用户验收。

---

## Sprint 6 — 活性、发现、跳转与安装器（2026-12-02）

### ADR-11：PID 强匹配 + `/proc` 上下文兜底，两轮未命中判死

hook 连接通过 `SO_PEERCRED` 得到 CLI peer PID，再取其父 PID 绑定 agent 会话，避免
为协议增加私有字段。活性扫描读取 `/proc/<pid>/{cmdline,comm,cwd,fd/0}`；重启后无
PID 绑定时，依次使用 session/transcript 直接命中和唯一 TTY+CWD。OpenCode 无法唯一
映射且仍有活跃进程时保守保活。reducer 第一轮 miss 保留，第二轮将 hook 会话标记
ended 或发现会话标记 dead，再清理不可见行；普通 hook 事件会复活并清零计数。

### ADR-12：发现是 stale restore，不是伪造生命周期事件

Claude `~/.claude/projects` 与 Codex `~/.codex/sessions` 均递归扫描 24h 内、按
mtime 降序最近 40 个 JSONL，64KiB BufReader 逐行 fold，支持无尾换行和跨 64KiB
单行。Claude 排除 subagents、要求 cwd；Codex 要求 session_meta id/cwd，过滤 desktop
和 guardian review，并折叠 prompt/function_call/task_complete。恢复通过独立
`restore_discovered` 合入，保留 stale、非 hook-managed，不发完成通知，也不覆盖较新
或等待审批的 live 状态。

### ADR-13：多路复用器先选 pane，再聚焦宿主窗口

runtime context 补 `TMUX_PANE/TMUX`、精确 tmux target、`WEZTERM_PANE`、
`KITTY_WINDOW_ID` 和 Zellij pane:session。tmux 先 switch-client/select-window/
select-pane，再用 client TTY 找宿主；WezTerm 走 `wezterm cli`，VS Code 系走直接参数
数组 `code -r`，Zellij 走 pane→tab。Hyprland 0.56.2 的 dispatcher 已切 Lua：
`hl.dsp.*` 仅构造对象，必须 `hl.dispatch(...)` 执行；旧
`hyprctl dispatch focuswindow address:…` 在本机报 Lua 语法错误，已替换。

### ADR-14：安装器只在实际变更时备份和写入

`oi-hooks install|uninstall --source …` 支持 Claude、Codex、OpenCode。JSON 合并仅
删除自身 managed hook，保留 foreign hooks；Codex 仅四事件并维护 `[features] hooks`。
manifest 记录文件/原始插件和 feature 所有权，重复安装不会丢失卸载还原信息。OpenCode
fork 使用 `$XDG_RUNTIME_DIR/open-island/bridge.sock`（fallback `/run/user/<uid>`），
保留 v1 `server()`、v2 `id + setup(ctx)`、execution 边界与去重。

### Sprint 6 验证记录

- **全量回归**：`cargo test` 106 passed / 0 failed / 3 ignored（三个真机跳转测试）；
  完成卡 DOM 7/7、OpenCode 双 API 27/27、全部 JS `node --check` 通过；三 agent
  CLI install→uninstall 临时目录端到端断言通过。
- **活性**：独立 Claude 测试进程绑定固定 session/PID，`kill -9` 后两轮日志出现
  `liveness changed=["11111111-…"]`，`ui-render` 从两个格子变为一个，其他会话保留。
- **发现**：真实重启 `discovery restored=40 scanned=40`，随后活性协调保留可匹配
  进程；恢复无完成通知。Codex rollout 由 fixture 覆盖，本机起初无 rollout。
- **跳转**：Ghostty 直跳 ignored 真机测试通过；Ghostty+tmux 测试从 window 1 切到
  `oi-s6-20261202:2.1`，日志 `tier=3 … tty_pids=3`，目标 window active，宿主聚焦成功。
- **安装器**：默认 Claude、GLM Claude、Codex、OpenCode 第二次安装全部 `changed=false`；
  Claude 每目录 14 个 managed hook，默认配置保留 3 个 event-sound；Codex 仅四事件。
  临时目录单测覆盖卸载恢复，真实配置均生成时间戳备份。
- **OpenCode**：双 API harness 27 项全过；真实 `opencode run` 虽因免费额度结束，
  插件已交付 `openCode:running`、Stop/完成卡和活性清理，链路成立。
- **Codex 缺口**：CLI 0.172.0，`codex login status` = `Not logged in`，且无本地
  provider；真实权限请求闭环未执行，不能宣称通过。已有 socket/指令 golden 与集成测试。

验证缺口：VS Code `code -r` 未真机执行；WezTerm/Zellij 未安装，仅实现与解析测试；
Codex 真机审批及 Codex rollout 重启恢复待登录后补。MVP 六项主链路已实现，Claude /
OpenCode 与 Ghostty 主路径可验收，但完整三 agent 真机矩阵尚差上述项目。按任务要求
未创建 `linux-v0.1.0` tag。

---

## 后续反馈：恢复展开列表 pointer-leave（2026-12-02）

用户明确要求恢复「鼠标离开展开岛 → 自动收起回药丸」。初版曾在 `panel-surface`
监听 DOM pointerenter/pointerleave，但真机无效；最终改为 GTK crossing 事件驱动。
离开计时 300ms；回入、展开重入及其他收起入口都会取消 pending timer，展开 settle 前
不启用。完成卡继续使用自己的 pointerenter 提前收规则，待审批卡不套用离开计时器；
点击外部、Esc、✕ 和 jump 收起路径未改。

无头 DOM shim + fake clock 覆盖：划出 299ms 不收、300ms 以 `reason=pointer-leave`
收起；划出 100ms 回入后不再收；展开中不收；完成卡/待审批卡不受影响。连同既有完成卡
测试共 12/12 通过，前端脚本 `node --check` 通过。真机 rebuild/restart 后保持运行。

### 真机根因与 GTK crossing 修复

协调者用 wlr virtual-pointer 实测：行 enter/leave 是重排引发的假事件，移出 input
region 后 WebKitGTK 不派发面板 DOM pointerleave，`body:hover` 也粘滞为 true。因此
DOM 不是 layer surface 指针位置的可靠真相源。修复在 GTK window 连接
enter-notify-event/leave-notify-event，更新 `SurfaceState.pointer_inside` 并 emit
`island-pointer-entered` / `island-pointer-left`；JS 的 300ms/回入/settle/审批/list
规则全部由这两个事件驱动。`island-blur` 也在 Rust 发出前用同一 GTK 状态过滤，
不再读取粘滞的 `:hover`。

真实 `vpointer expand-leave` 日志依次出现 `panel open reason=pill-click`、
`GTK pointer left`、`GTK pointer-left state=open surface=list`、
`pointer-leave grace=300ms`、`panel closed reason=pointer-leave`。另行执行 pill 点击
与移出点击路径，展开/收起正常；完成卡的 completion-hover 语义也未回归。新增 sticky
DOM hover 不吞真实 blur 的 shim 回归，相关测试总计 13/13。

### 反馈修复轮 6（2026-12-02）：完成卡三缺陷（用户「列表不收起/悬浮只剩一个 session」）

**根因（E2E 实锤，工具 work/vpointer 虚拟指针 + /tmp/oi-buground.log 五组实验）**：
WebKitGTK 在 layer surface 上的 DOM 指针事件族第三次翻车（前两次：island-blur 的
:hover 粘滞、panel pointerleave 不派发）——done-card 的 cardEl pointerenter 在
指针从未触碰时也会触发（实验 C2：陈旧 DOM 指针状态 + 内容重渲染重派事件）。
叠加：pump() 不看指针位置，用户悬停浏览列表时完成卡插队盖掉列表（surfaceMode
切到 completion 又挡住 pointer-leave 收起——两个用户症状同源）；closing 状态
若 morph 未 settle 且 surfaceClosed 缺失会永久卡死。

**修复（d746fc5 / 8622e6b / edc614f）**：
1. 完成卡 hover 提前收改由 island-pointer-entered（GDK crossing，compositor
   真相）驱动，仅在卡 present 期间监听；删除 DOM pointerenter 监听；
2. pump() 指针守卫：GTK 侧指针在岛面内 → 队列等待（probe：completion pump
   deferred reason=pointer-inside），指针离岛事件触发重试——浏览列表时不再被插队；
3. 僵尸自愈保险丝：active 卡无 timer 无进展超 12s → collapse + surfaceClosed
   ("zombie-recovery") 复位；
4. 审计确认 Esc/island-blur 在 completion surface 本就生效，无需放开。

**验证**：node --check 全过；node --test 19/19；cargo test 106 passed。
真机 E2E#1（C2 回归）通过：远端注入的卡活满 10s 走 reason=timeout，无秒收。
E2E#2-4（hover 提前收/指针在岛不插队/expand-leave 回归）被环境级虚拟指针
失效阻塞（Hyprland 会话级输入投递问题，真实鼠标不受影响，重启合成器可解，
未征得用户同意不重启）——逻辑由 19 项 shim 覆盖，留用户真鼠标验收。

**遗留**：vpointer 虚拟指针自 23:24 起不被合成器投递（cursorpos 移动但
surface 零事件，WAYLAND_DEBUG 双实例复证）——记录为环境问题待查。

### 反馈修复轮 7（2026-12-03）：面板高度自愈（用户「展示不全」）

**根因（真机日志实锤）**：同一内容（completed:2, list=2）两次展开测量出
420x178 与 420x153 两种高度——展开瞬间的首次测量与 WebKit 行布局存在竞
态，短的那次把最后一行切掉。无头 Chromium 布局台架（work/layouttest/
harness.html，rAF 以 timer 驱动）复现并验证修复。

**修复**：面板高度改为跟踪内容实际布局高度——expand 后双 rAF 复测 +
ResizeObserver 观察 #sections/完成卡，高度变化即 retarget（<1px 静默）；
每次 retarget 打 `panel retarget from=… to=…` 探针。台架：4 行长摘要
→ 231px（36+181+10+4 精确匹配）。

### 反馈修复轮 8（2026-12-03）：settle 转移（用户快速点击偶发故障）

**用户复现**：开多个 claude 会话 → 点药丸出列表 → hover 列表 → 在药丸原位
多点几次（不同位置）→ 偶发面板半透明/文字浮空/裁切。虚拟指针压力复现 +
DOM 自检探针（每次快照自动吐 dom state 行）定位：

**根因**：轮 7 的高度自愈引入——retarget 在展开动画中途 cancel 掉动画器，
展开的 settle 回调（置 state="open"、武装收起入口）随之陪葬 → 状态机永卡
"opening"（pointer-leave 失效、交叉淡变悬半态）。

**修复**：被中断展开的 settle 转交给打断者动画器，其 finish 时执行；反转
语义保留（collapse 侧互不继承 settle）；链式 retarget 收敛为单次 settle。
5 个新 shim 测试（转移/watchdog 路径/两种反转次序/settle 恰好一次）+ 压力
E2E 三轮循环干净。诊断武器：dom state 探针常驻（含 surf/sections/rows/
scroll/pill 可见性），后续「展示不全」类报告可直接对时刻查 DOM 真相。

### 反馈修复轮 10（2026-12-03）：面板背景与动画解耦（用户「裸行浮空/头部闪烁」）

**根因（三症状同源）**：展开态的墨色底依赖每帧重写的 morph 机制（#island-path
的 d + .panel-surface 的 style.height/--surface-*），叠加 `will-change:
opacity` 形成永久合成层且每帧被 resize——WebKitGTK 无法重绘被 resize 的
合成层 backing store，只有后续变脏的区域（行 hover 卡、✕ hover 态）画得
出来，墨色底与头部持续透明（= 裸行浮空在壁纸上、只剩 ✕ 按钮）；行 hover
重绘还迫使整层重光栅化（= 头部闪烁）。DOM 层 rows/surf 实为恒定（r9 日志
佐证），行数忽 1 忽 2 是部分绘制假象。

**修复（28904ac / 8d50dd8）**：
1. 新增 #panel-backdrop——永不合成的纯墨色层（z1、420 宽、底部 r22）：
   settle 时以像素一致的 rect 显示（含轮 8 settle-transfer 路径），collapse
   开始即隐藏，高度只在 settle 时写一次（不逐帧）；dom state 探针新增
   back= 字段作真机证据；
2. 移除 .panel-surface 的 will-change: opacity（过渡期间照常合成，结束后
   回归普通绘制，行 hover 只弄脏行矩形）。

**验证**：node --test 34/34（10 个新 backdrop 测试）；Chromium 布局台架：
backdrop rect=420x153 @y=0 覆盖 header、5 次相同快照 rows 恒为 [2,2,2,2,2]、
will-change 已移除；cargo test 106 绿。真机 vpointer E2E 因合成器虚拟指针
投递再次失效未跑（时好时坏的环境问题，DOM 真相与台架已覆盖），留用户
验收：hover 展开应恒为完整面板（SESSIONS 头+计数+✕ 常在）、行间移动头部
不闪、行数稳定。

**仓库事故记录**：并行 Claude 会话于 08:40 提交 b21fe4a（GPL license 头）
误卷入开发中文件，已无破坏性拆分并以原信息重建为 a42c95d。教训：同一
worktree 内并行 agent 会话会互相卷提交——后续并行会话务必分开 worktree。

### 反馈修复轮 11（2026-12-03）：动画窗口空底（用户「药丸消失/闪烁」）

**用户验收标准（逐字）**：「鼠标离开药丸，焦点在 session 列表时，药丸不要
消失。只有鼠标焦点离开刘海屏（包括 session 列表），收敛到药丸。整个过程，
刘海屏都不会消失！」——即：指针在岛内任何位置（药丸区/头部/行/行间隙）岛
完整可见；只有指针完全离开展开矩形 + 300ms 宽限才收起；全程岛形剪影无
空窗，含 morph 动画期间。

**根因（动画窗口空底）**：轮 10 把 #panel-backdrop 的生命周期限定为
「expand settle 时显示、collapse 开始即隐藏、收缩 retarget 立即 clamp」。
稳态修复成立（r10 日志 back=114px 恒定），但三个**过渡窗口**里的墨色底依
然缺席：

1. 展开 morph 窗口（~0.42s spring）：backdrop 隐藏，墨色全靠每帧重写的
   SVG path + 正在交叉淡入的 .panel-surface::before——该 0.18s 内 surface
   是合成层且逐帧被 resize，正是轮 10 定义的 WebKitGTK 丢墨条件；
2. 收缩 morph 窗口（~0.3s）：collapse 开始即隐藏 backdrop，同上；
3. 增长 retarget 窗口（快照到达/高度自愈）：backdrop 停在旧高度，增长条
   带只靠 morph 墨。

用户从药丸位置挪向列表行时恰横穿这些窗口 → 顶部区域（原药丸位、现面板头
部）闪烁/透明。「药丸消失」即此空窗。轮 8 的 settle 转移、轮 10 的稳态解耦
都各自正确，但都只覆盖稳态端点，没覆盖端点之间的帧。

**修复（backdrop 全程常驻）**：
1. **首帧显示**：expand(list) 在 morph 第一帧即 showBackdrop(currentRect())
   ——写入此刻 SVG 正在绘制的矩形（含 x/w/h/r 四值），像素一致、无跳变；
2. **逐帧跟随**：applyRect 内统一 trackBackdrop(rect)——backdrop 的
   left/width/height/底圆角随插值矩形逐帧写入（整数去重：值未变不写）。
   写策略评估：对**永不合成**的纯色层（无 transform/opacity/will-change/
   transition），每帧几何写 = 主线程布局+实心重绘，恰是可靠路径（轮 10 修
   复本身依赖的同一性质）；「每 3 帧/Δ>8px 节流」会让增长边留未盖条带、
   收缩边向下 poke，「锚定起点+结束校正」偏差等于全程行程——两者都重新打
   开它们要关的空窗，故弃用。border-radius 必须写规范化形式（0px 0px 22px
   22px）否则浏览器重序列化导致去重失效；
3. **settle 才隐藏**：collapse 开始不再隐藏；closed settle 时 applyRect
   (CLOSED) 先把 SVG 落到药丸矩形、backdrop 同帧隐藏——双向像素一致，
   收缩全程 0.3s 内深色底常在；收缩 retarget 的 clampBackdropDown 删除
   （lockstep 跟随既不 poke 也无未盖条带）；
4. 真机证据：showBackdrop/hideBackdrop 的出现/隐藏转移探针
   （backdrop shown rect=… / backdrop hidden）与既有 morph start/panel
   open/closed、dom state back= 行组成完整时间线；
5. completion 面维持轮 10 语义（自带墨，不骑 backdrop）。

**验证**：node --test 37/37（重写 3 个轮 10 生命周期断言，新增动画帧不变
式/收缩期保留/pointer-leave 全程墨色/探针括弧等）；Chromium 布局台架：
expand 采样 [38→153] 12 帧全 shown+几何匹配，collapse 采样
[closing:178…38] 11 帧全 shown+匹配、closed: 3 帧全 HIDDEN、0 违例，
ROUND11 VERDICT 绿（顺带修复台架老化判定在收起后读取的假警报）；真机
vpointer E2E 与用户验收步骤见下方。
