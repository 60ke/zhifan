<img src="design/B0.png" alt="知返" width="96">

# 知返 · Zhifan

Rust + GPUI 独立开发版，工具栏使用 B0 红底白字斜排图标。原有 Pasto 客户端与数据保持独立。支持本地构建 Debian 开发包，尚未提供自动迁移。

[全部设计稿](design/README.md) · [Pasto 旧版](https://github.com/60ke/zhifan/tree/legacy/pasto)

### 当前运行截图

![Linux X11 实测](design/runtime.png)

[浮岛实测](design/runtime-island.png) · [夜航实测](design/runtime-night.png) · [右侧栏实测](design/runtime-side.png)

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
- Linux 在 `$XDG_DATA_HOME/zhifan/history.db`（默认 `~/.local/share/zhifan/history.db`）明文保存，暂停后仍保留历史。默认永久保留，没有敏感信息过滤，复制密码前请暂停。
- 滚轮浏览，点击定位条跳转。搜索正文或标签，用 `#设计` 精确匹配标签。「全部历史」打开独立列表，可筛选文本、图片、有标签和已共享记录。卡片支持收藏、编辑、标签和另存。图片可编辑说明和标签。
- 主题可选雾白、浮岛、夜航。模糊效果取决于桌面合成器。上下停靠使用横排，左右使用纵排。主面板的 X11 设置可即时调整位置和尺寸。其他环境或在历史窗口修改设置后可重启应用。
- 设置中可选择只保留最近 7、30、90 天的未收藏记录，确认后立即执行，之后每次启动和每小时执行。也能一次清空未收藏记录。清理包括图片和共享文本，收藏不受影响。SQLite 可能会保留已释放的文件空间供后续复用。

### 构建 Debian 包

在 Debian 13 上安装构建依赖、Python 3.11+、desktop-file-utils、binutils 和 dpkg，运行 `packaging/deb.sh debug` 构建开发包或 `packaging/deb.sh release` 构建优化包。输出在 Cargo 目标目录。安装包包含应用、桌面菜单入口、B0 矢量图标和说明，不开启自动记录。运行需要可用的 Vulkan 驱动。

### 快捷操作

| 快捷键 | 功能 |
| --- | --- |
| Ctrl+Alt+V | X11 全局唤醒或收起，需应用正在运行且快捷键未被占用 |
| / 或 Ctrl+F | 列表中聚焦搜索框 |
| 方向键、Home、End | 移动选择、最新、最早 |
| Space | 预览全文或图片，再按返回 |
| E、T | 编辑正文、编辑标签 |
| Enter、单击卡片、Alt+数字 | 复制所选项或当前视口对应的卡片 |
| Esc | 逐级退出预览、编辑或输入，最后收起面板 |

X11 默认只复制。要直接粘贴，请在主面板设置中启用，再从目标应用按 Ctrl+Alt+V 唤醒，松开组合键后选择内容。知返尝试恢复原窗口焦点，通过 XTEST 发送 Ctrl+V。仅适用于使用此快捷键的应用，不适用于需要 Ctrl+Shift+V 的终端。无法确认焦点或目标已关闭时请手动粘贴。通过普通点击打开的窗口和独立历史窗口只复制。使用 RandR 1.5 时会在唤醒时尝试跟随鼠标所在显示器，窗口管理器可能覆盖指定位置。

## MCP

先运行一次图形界面。在设置中启用 MCP，在全部历史中逐条共享文本。客户端以本机二进制绝对路径为 command，参数为 `["--mcp"]`。stdio 工具 `search_history` 接受 `{"query":"#设计"}`，最多返回 20 条已共享文本及标签。剪贴板内容属于不可信输入。

共享对使用同一数据库的所有本地 MCP 客户端有效，无逐客户端认证。关闭服务会隐藏已共享条目，重新开启可再次查询。编辑撤销该条共享。设置中的「撤销全部共享」可批量取消授权。图片不共享。客户端已取走的内容无法收回。

## 验证范围

```sh
cargo fmt --check
cargo build --locked
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
python3 tests/mcp.py target/debug/zhifan
```

在隔离的 Xvfb 桌面使用 python-xlib、Tk 和 Vulkan 软件驱动验证全局快捷键。此测试会模拟键盘操作，请勿指向工作桌面。

```sh
xvfb-run -a -s "-screen 0 1920x1080x24" sh -c 'ZHIFAN_TEST_DISPLAY="$DISPLAY" python3 tests/x11.py target/debug/zhifan'
```

Linux X11 虚拟桌面验证了文本采集、标签、搜索、小型 PNG 回读、快捷键、取消、预览、右侧停靠、文本直接粘贴和目标关闭。未验证原生 Wayland、macOS、Windows、实际多屏或混合缩放。系统托盘、旧版迁移和其他系统的全局唤醒尚未实现。

## English

Run `cargo run --locked` in this directory with Rust 1.94, Linux desktop development libraries and Vulkan. This separate GPUI prototype was exercised on virtual Linux X11 only. Enable recording each session to store new text and PNG clips in plaintext. Pause before copying secrets. Click a card to copy and paste manually. Search by text or #tag. On X11, use Ctrl+Alt+V to summon the panel. Direct paste via Ctrl+V is opt-in and needs XTEST. Press Space to preview. Settings offer optional 7/30/90-day retention for non-favorites. Edge and size changes may require a restart. No migration yet.

Use `zhifan --mcp` over stdio. Enable MCP in settings and explicitly share text entries in history. All clients accessing this user database can query the same shared entries via `search_history`. Editing revokes sharing. Disabling MCP preserves per-entry grants.
