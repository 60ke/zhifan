# 知返设计稿

以下为概念设计。请对照[实测界面](runtime.png)查看开发进度。图标原稿见 [B0](B0.png)，应用内使用[手绘矢量版](../assets/zhifan.svg)。

## 设置实测

[跳过坏图导出](runtime-recoverable.png)展示 58 条模拟记录中导出 57 条的结果。模拟文件选择器返回新文件路径，原库保留全部 58 条。

[雾白备份校验](runtime-verify.png)展示 56 条文本和 2 张 PNG 的检查结果。测试在 Linux 虚拟桌面使用模拟文件选择器和独立历史库。

## 横向卡片实测

[三主题定位条](runtime-timeline.png)依次为雾白、浮岛和夜航。三张均截自 1680 像素宽的快捷面板，定位到 11 月 23 日 14:32。点击时间可打开[日历](runtime-calendar.png)，也可在[窄窗口](runtime-calendar-narrow.png)按日期跳转。

[雾白日期筛选](runtime-dates.png)展示按昨天筛选后的 58 条模拟记录。日期写在搜索框内，定位条和快捷编号按筛选结果更新。

[浮岛定位条](runtime-seek.png)展示 10 万条模拟记录中拖到第 53,250 条时的界面。日期和时间复用搜索框的位置，卡片区保持原有高度。

## 历史窗口实测

[从备份修复单张图片](runtime-repair.png)展示本地 ID 58 对应的备份图片。使用模拟文件选择器和独立数据库，确认前可取消。

[浮岛标签改名](runtime-tag-rename.png)展示了将 ux 合并到 design 前的核对页。另见 [360 × 300 标签列表](runtime-tags-narrow.png)。

[夜航合并预览](runtime-merge.png)把四条设计记录按列表顺序排列，用空行分隔。在 [360 × 300 的窄窗口](runtime-merge-narrow.png)中也可以反转顺序、切换分隔符和确认复制。

[雾白文本预览](runtime-reader.png)展示了在长文中搜索 MCP 后的第一处命中。按 F3 切换到下一处，按 Ctrl+C 复制选区，按 Enter 复制全文。

[浮岛图片预览](runtime-viewer.png)展示了 B0 图标原稿。按 W 从长图顶部开始阅读，按 1 查看原始像素，按 0 返回全图。

[雾白双栏设置](runtime-settings.png) · [夜航紧凑设置](runtime-settings-compact.png) · [浮岛侧栏键盘焦点](runtime-settings-keys.png) · [旧版双窗口停靠设置](runtime-dock.png) · [单行列表](runtime-history.png) · [正文与标签高亮](runtime-matches.png) · [浏览标签](runtime-tags.png) · [多选整理](runtime-selection.png) · [删除前核对](runtime-delete-review.png) · [限时撤销](runtime-undo.png) · [MCP 全文确认与限时共享](runtime-share.png)

[筛选结果](runtime-results.png)中的第 3 条记录位于[完整历史](runtime-location.png)的第 10 条。[底部紧凑面板](runtime-compact-search.png)同样支持定位与预览。三张图均来自 Linux X11 实测，使用示例数据。

[限时记录设置](runtime-timed-settings.png)和[侧栏显示结束时间](runtime-timed-panel.png)来自浮岛主题的 Linux X11 实测。

[浮岛横向滚动](runtime-wheel.png)使用 10 万条示例记录。左边第一张卡片仅余窄边，选中框和 Alt+1 均落在第二张卡片上。

## 初选

- [纸色](paper.png)
- [彩色](spectrum.png)
- [雾白](fog.png)
- [浮岛](island.png)
- [夜航](night.png)

## 桌面占比

- [雾白桌面](fog-v1.png)
- [夜航桌面](night-v1.png)
- [浮岛桌面](island-v1.png)
- [雾白调整](fog-v2.png)
- [浮岛调整](island-v2.png)
- [夜航调整](night-v2.png)

## 横向卡片

- [夜航卡片](night-panel.png)
- [浮岛卡片](island-panel.png)
- [雾白卡片](fog-panel.png)

## 历史与设置

- [侧边栏](sidebar.png)
- [停靠设置](settings.png)
- [历史网格](history-grid.png)
- [搜索](search.png)
- [紧凑侧边栏](sidebar-dense.png)
- [历史列表](history-list.png)
- [编辑与标签](edit-tags.png)
- [MCP设置](mcp.png)

## 快捷操作

- [夜航编辑](night-edit.png)
- [浮岛标签](island-tags.png)
- [雾白编辑](fog-edit.png)

## 图标

- [B0图标](B0.png)
