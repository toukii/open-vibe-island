# Open Island — Linux port (Wayland / Hyprland)

Linux 版 Open Island 的全部代码。macOS（Swift Package）零改动、零耦合：复用手段只有
`docs/hooks.md` 协议文档与 Swift 测试 fixtures（见 `docs/linux-port.md` ADR）。

当前状态：**Sprint 0 壳 spike** —— layer-shell 顶部居中药丸（静态视觉），无数据链路。

## 目录

```
linux/
├── Cargo.toml                     # cargo workspace
├── crates/
│   ├── oi-app/src-tauri/          # Tauri v2 壳（本 spike）
│   │   ├── src/platform/          # ★ layer-shell 隔离模块（含退化模式）
│   │   └── tauri.conf.json
│   ├── oi-core/                   # S1 并行开发中（暂无 manifest）
│   └── oi-hooks/                  # S1 并行开发中（暂无 manifest）
└── ui/                            # 静态前端（S0 纯 HTML/CSS；S2 起换 Svelte+Vite）
```

> workspace `members` 里 oi-core / oi-hooks 暂被注释：它们的 Cargo.toml 由 S1
> 并行开发落地，manifest 出现后请恢复这两行（见 `Cargo.toml` 内注释）。

## 构建与运行

系统依赖（Arch 包名）：

| 包 | 用途 |
|---|---|
| `webkit2gtk-4.1` | Tauri v2 的 webview（GTK3 系） |
| `gtk3` | webview 的 GTK 运行时 |
| `gtk-layer-shell` | **GTK3 版** layer-shell 库（pkg-config 名 `gtk-layer-shell-0`） |
| `base-devel` / `cargo` | 工具链 |

```sh
cd linux
cargo run -p oi-app                      # layer-shell 模式（默认）
cargo run -p oi-app -- --degraded-layer  # 退化模式（兜底 A，见下）
```

### gtk-layer-shell 安装的两种方式

1. **系统安装（推荐给终端用户）**：`sudo pacman -S gtk-layer-shell`。
2. **用户态提取（无需 sudo）**——S0 spike 用的是这种：从 Arch 镜像下载包并解压到家目录：

   ```sh
   curl -fsSLO https://stable-mirror.omarchy.org/extra/os/x86_64/gtk-layer-shell-<ver>-x86_64.pkg.tar.zst
   tar --zstd -xf gtk-layer-shell-*.pkg.tar.zst -C ~/.local --strip-components=1
   # 包内 .pc 文件带着原始 prefix=/usr，必须改指向用户前缀，否则链接期找不到库：
   sed -i 's|^prefix=/usr$|prefix='"$HOME"'/.local|' ~/.local/lib/pkgconfig/gtk-layer-shell-0.pc
   ```

   之后构建/运行都要带：

   ```sh
   export PKG_CONFIG_PATH="$HOME/.local/lib/pkgconfig"
   export LD_LIBRARY_PATH="$HOME/.local/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
   ```

   注意：不要装成 `gtk4-layer-shell`——那是 GTK4 系，与 webkit2gtk-4.1（GTK3）不通用。

## Layer-shell 接入方案（结论）

**手动绑定**：`gtk-layer-shell` Rust crate（0.8，绑 GTK3 版 C 库）直接作用在
Tauri `WebviewWindow::gtk_window()` 返回的 `GtkWindow` 上，全部胶水在
`src-tauri/src/platform/layer_shell.rs`（约 60 行）。未使用社区插件
`tauri-plugin-layer-shell`：无人维护且我们只需要 init + layer + anchor + margin
五个调用，自己持有更可控（也便于把平台代码隔离在单一模块，`oi-core` 不感知）。

关键调用序（`--degraded-layer` 或 init 失败时走 `apply_degraded_top_center`）：

```rust
gtk_window.init_layer_shell();          // 必须在 GdkWindow realize 之前
gtk_window.set_namespace("open-island"); // hyprctl layers 可见
gtk_window.set_layer(Layer::Overlay);    // 置顶（高于 top 层的 bar）
gtk_window.set_exclusive_zone(-1);       // 不占 exclusive 空间、不被其他条挤动
gtk_window.set_keyboard_mode(KeyboardMode::None); // 永不抢键盘焦点
gtk_window.set_anchor(Edge::Top, true);
gtk_window.set_margin(Edge::Left, (output_w - 340) / 2);
```

窗口在 `tauri.conf.json` 里 `"visible": false`，setup 钩子里完成上述配置后才
`window.show()`——既满足 layer-shell 对 realize 时机的要求，也避免闪烁。

## 水平居中方案（风险 R2，已定案）

zwlr-layer-shell **没有居中 gravity**：只 anchor TOP 时 surface 靠 output 左缘。

**采用**：anchor TOP + 依据 output 逻辑宽度算 `margin-left = (W_out - W_window)/2`。
- 输出宽度取 GDK monitor geometry（Wayland 下是逻辑像素），与 layer-shell
  margin 单位一致；
- 读不到 monitor 时 margin 退化为 0（靠左但不崩溃）。

**弃用**：anchor LEFT+RIGHT 把 surface 拉满 output 宽、webview 内部居中——
整条顶部带都会成为点击目标，真实岛的命中区必须只有药丸本身。

已知局限（风险 R9，按计划推迟到 S7）：分辨率切换 / 多显示器不会自动重算 margin；
scale≠1 时 GDK geometry 与物理像素的换算需要验证。

## 退化模式（兜底 A，`--degraded-layer`）

layer-shell 不可用（非 wlroots 系合成器、库缺失、init 失败）或显式传参时：

- 普通无边框透明窗口：`always_on_top + skipTaskbar + focus:false`，顶部居中
  （`current_monitor` 几何计算，见 `platform/layer_shell.rs`）。
- 已知缺陷（风险 R8）：z 序在全屏窗口之下、理论上可被聚焦。跨 workspace 常驻
  建议配合 Hyprland 窗口规则（`~/.config/hypr/` 里追加）：

  ```ini
  windowrulev2 = float, pin, noborder, norounding, nofocus, class:^(open-island)$
  ```

- 此模式是用户环境异常时的自救开关，也是 layer-shell 路线彻底失败时的临时出口
  （ADR 记录触发条件）。

## 验证（Sprint 0 已执行）

见 `docs/linux-port.md` 的 Sprint 0 ADR「验证记录」小节。

## 网络注意事项（CN 环境）

仓库不携带镜像配置。如 crates.io 直连过慢，可临时放置 `linux/.cargo/config.toml`：

```toml
[source.crates-io]
replace-with = "rsproxy-sparse"

[source.rsproxy-sparse]
registry = "sparse+https://rsproxy.cn/index/"
```

构建完成后删除该文件，避免把它带进提交。

## Sprint 2 运行与验证基线（2026-12-01）

### 运行

```sh
export PKG_CONFIG_PATH="$HOME/.local/lib/pkgconfig"   # 构建：gtk-layer-shell 的 .pc 在 ~/.local
export LD_LIBRARY_PATH="$HOME/.local/lib"             # 运行：同上，libgtk-layer-shell.so.0
export XDG_RUNTIME_DIR=/run/user/$(id -u) WAYLAND_DISPLAY=wayland-1
cd linux && cargo run -p oi-app
```

### 常驻 RSS 基线（已知代价，R7）

- debug 构建常驻 RSS ≈ **173 MB**（webkit webview 为主），release 构建待 S7 复测。

### Hooks 注册说明

- managed hooks（`oi-hooks --source claude`）注册于两处：
  1. `~/.claude/settings.json`（标准路径）
  2. `~/.local/state/omarchy/agents/accounts/claude/glm/settings.json`
     —— omarchy 通过 `CLAUDE_CONFIG_DIR` 把 claude 指到 per-account 配置，
     实际生效的是这一处；两者均已备份 `*.bak-open-island-s2`。
- **PermissionRequest 刻意未注册**（S2 无审批 UI，注册会使 claude 阻塞到
  超时）；S4 落审批闭环时补。
- 事件清单：UserPromptSubmit / SessionStart / SessionEnd / Stop /
  StopFailure / SubagentStart / SubagentStop / Notification(*) /
  PreToolUse(*) / PostToolUse(*)。
