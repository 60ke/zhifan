<img src="design/B0.png" alt="知返" width="96">

# 知返 · Zhifan

Rust + GPUI 独立开发版，工具栏使用 B0 红底白字斜排图标。原有 Pasto 客户端与数据保持独立。没有安装包或自动迁移。

[全部设计稿](design/README.md) · [Pasto 旧版](https://github.com/60ke/zhifan/tree/legacy/pasto)

### 当前运行截图

![Linux X11 实测](design/runtime.png)

### 三款主题设计目标

| 雾白 | 浮岛 | 夜航 |
| --- | --- | --- |
| ![雾白](design/fog-panel.png) | ![浮岛](design/island-panel.png) | ![夜航](design/night-panel.png) |

## 启动

在本目录使用 Rust 1.94 和 Cargo。Linux 需要 Vulkan 驱动、中文字体和开发库。Debian 系可安装 build-essential、pkg-config、libxcb1-dev、libxkbcommon-dev、libxkbcommon-x11-dev、libwayland-dev 和 libssl-dev。Wayland 写回 PNG 另需 wl-clipboard。

```sh
cargo run --locked
```

- 每次启动默认暂停。点「开启记录」后再复制。每 500 毫秒读取一次，忽略开启时已有内容和连续相同内容，快速连续复制可能漏记。支持非空文本（至多 256 KiB）与 PNG（至多 8 MiB、1200 万像素）。
- Linux 在 `$XDG_DATA_HOME/zhifan/history.db`（默认 `~/.local/share/zhifan/history.db`）明文保存，暂停后仍保留历史。暂无限期清理或敏感信息过滤，复制密码前请暂停。
- 滚轮浏览，点击定位条跳转。搜索正文或标签，用 `#设计` 精确匹配标签。「全部历史」打开独立列表。卡片支持收藏、编辑、标签和另存。图片可编辑说明和标签。
- 列表聚焦时方向键选择，Home 回最新，E 编辑，T 编辑标签。单击内容或 Enter 复制，切到目标应用手动粘贴。Esc 退出编辑、离开输入框或最小化。
- 设置可选雾白、浮岛、夜航基础配色。重启应用后应用停靠位置和尺寸。上下为横排，左右为纵排，按主屏计算。窗口管理器可能覆盖指定位置。

## MCP

先运行一次图形界面。在设置中启用 MCP，在全部历史中逐条共享文本。客户端以本机二进制绝对路径为 command，参数为 `["--mcp"]`。stdio 工具 `search_history` 接受 `{"query":"#设计"}`，最多返回 20 条已共享文本及标签。剪贴板内容属于不可信输入。

共享对使用同一数据库的所有本地 MCP 客户端有效，无逐客户端认证。关闭服务会隐藏已共享条目，重新开启可再次查询。编辑撤销该条共享。图片不共享。客户端已取走的内容无法收回。

## 验证范围

```sh
cargo fmt --check
cargo build --locked
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
python3 tests/mcp.py target/debug/zhifan
```

Linux X11 虚拟桌面验证了文本采集、标签、搜索、复制及小型 PNG 回读。未验证原生 Wayland、macOS、Windows 或多显示器。没有全局快捷键、焦点恢复、直接粘贴或系统托盘。大规模历史和常驻资源占用尚未实测。

## English

Run `cargo run --locked` in this directory with Rust 1.94, Linux desktop development libraries and Vulkan. This separate GPUI prototype was exercised on virtual Linux X11 only. Enable recording each session to store new text and PNG clips in plaintext. Pause before copying secrets. Click a card to copy and paste manually. Search by text or #tag. Edge and size changes require a restart. No migration, global shortcut or direct paste yet.

Use `zhifan --mcp` over stdio. Enable MCP in settings and explicitly share text entries in history. All clients accessing this user database can query the same shared entries via `search_history`. Editing revokes sharing. Disabling MCP preserves per-entry grants.
