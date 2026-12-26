<img src="design/B0.png" alt="知返" width="96">

# 知返 · Zhifan

Rust + GPUI 独立开发版，工具栏使用 B0 红底白字斜排图标。原有 Pasto 客户端与数据保持独立。支持本地构建 Debian 开发包和手动导入 Pasto JSON。

[Windows 和 macOS 测试包](https://github.com/60ke/zhifan/actions/workflows/native.yml) · [全部设计稿](design/README.md) · [Pasto 旧版](https://github.com/60ke/zhifan/tree/legacy/pasto)

### 当前运行截图

![Linux X11 实测](design/runtime.png)

[全部历史](design/runtime-history.png) · [多选整理](design/runtime-selection.png) · [浮岛实测](design/runtime-island.png) · [夜航实测](design/runtime-night.png) · [右侧栏实测](design/runtime-side.png) · [历史窗口设置](design/runtime-settings.png) · [快捷面板设置](design/runtime-settings-compact.png)

### 三款主题设计目标

| 雾白 | 浮岛 | 夜航 |
| --- | --- | --- |
| ![雾白](design/fog-panel.png) | ![浮岛](design/island-panel.png) | ![夜航](design/night-panel.png) |

## 启动

在本目录使用 Rust 1.94 和 Cargo。Linux 需要 Vulkan 驱动、中文字体和开发库。Debian 系可安装 build-essential、pkg-config、libxcb1-dev、libxkbcommon-dev、libxkbcommon-x11-dev、libwayland-dev 和 libssl-dev。Wayland 写回 PNG 另需 wl-clipboard。

```sh
cargo run --locked
```

安装后用 `zhifan --help` 查看命令，用 `zhifan --version` 查看版本。两者都无需图形桌面，也不会创建历史数据库。文件名以短横线开头时请加 `./` 前缀。

- 每次启动默认暂停。点「开启记录」后再复制。忽略开启时已有内容和连续相同内容。连续快速复制仍可能漏记。支持非空文本（至多 256 KiB）与静态 PNG（至多 8 MiB、1200 万像素）。
- 临时收集资料时，在[设置的「记录与粘贴」](design/runtime-timed-settings.png)里直接点「1 分钟」「15 分钟」或「1 小时」即可开始限时记录。Linux 托盘中也可以点「只记录…」。[面板](design/runtime-timed-panel.png)显示本地结束时间，可随时提前暂停。限时和普通记录只能在暂停时开启。
- 到期或提前暂停后，需要手动重新开启，重启应用也会保持暂停。限时只控制自动采集，不清除已保存的内容。到期时仍未送达的剪贴板数据不会补记。Wayland 下暂停记录会中断正在等待的剪贴板传输，丢弃已收到的片段。重新开启时会跳过当前剪贴板，下一次复制才开始记录。系统时间向前调整可能导致提前结束。
- Linux 在 `$XDG_DATA_HOME/zhifan/history.db`（默认 `~/.local/share/zhifan/history.db`）明文保存，暂停后仍保留历史。默认永久保留，无法可靠识别敏感信息，复制密码前请暂停。
- 自动记录会检查来源应用提供的隐私标记。X11 和 Wayland 识别部分 KDE、KeePassXC 标记，macOS 检查隐藏、临时及自动生成等粘贴板类型，Windows 检查禁止监控及禁止进入历史的格式。来源应用可能不提供标记，剪贴板也可能在读取期间变化。X11 无法取得格式列表时会跳过本次采集。X11 在识别出隐私标记后，会忽略该来源窗口的后续轮询，直到检测到剪贴板所有权重新声明或发生变化。缺少 XFixes 时，可能要等到切换来源窗口才恢复该来源的采集。「手动保存」是主动操作，暂停时仍可用，也不会过滤上述标记。
- X11 下，有些应用更新剪贴板文本时不会发送通知。为识别这类变化，开启或恢复记录时，知返可能读取当时已有的文本并定期比较。后台只保留本次会话的临时指纹，清空用于比较的初始文本和相同文本的字符串缓冲区，不把这些内容送进界面缓存或写入历史。检测到不同的有效内容后会丢弃初始指纹。此处理不清除系统剪贴板，也无法保证系统和其他进程中没有副本。
- 暂停时点「手动保存」可将当前剪贴板单独保存到本地，之后仍保持暂停。列表聚焦时也可按 Ctrl+Shift+V（macOS 可用 ⌘⇧V）。手动保存会明文写入新记录，请先确认内容。
- 滚轮按时间平滑滚动，触控板按像素跟随，点击或拖动定位条跳转。搜索正文或标签，用 `#设计` 精确匹配标签。也可以[组合标签和关键词](#搜索正文与标签)。「全部历史」打开独立列表，可筛选文本、图片、有标签、已共享和无标签记录。卡片支持收藏、编辑、标签和另存。图片可编辑说明和标签。
- 在[筛选结果](design/runtime-results.png)点「定位」，或在列表和预览中按 L，可在当前窗口的[完整历史](design/runtime-location.png)查看同一条记录前后的内容。定位不会写入剪贴板。按 Esc 或点「返回结果」可恢复关键词、收藏和类型条件，并重新选中原记录。知返会尽量恢复这条记录在窗口中的相对位置，即使期间插入了新记录或窗口大小发生变化。编辑后仍符合筛选条件的记录也会保留位置。新搜索会结束定位。返回时会核对原记录的身份。如果原记录已删除、被同编号的新记录替换或不再匹配，知返会取消等待中的复制。请先重新选择再按回车。
- 历史窗口足够宽时，设置分两栏展示。快捷面板和窄窗口通过「外观」「记录」「数据」「共享」切换。外观缩略图以 16∶9 屏幕示意停靠位置和尺寸，实际效果以当前屏幕为准。
- 主题可选雾白、浮岛、夜航。模糊效果取决于桌面合成器。上下停靠使用横排，左右使用纵排。在面板或历史窗口中打开设置，都可以调整浮动面板。厚度可选 22%、29%（默认）和 35%，沿边长度可选 60%、80% 和 100%（默认）。缩短后沿屏幕边缘居中，小屏幕会限制最小尺寸以保留操作区。
- 每次唤醒快捷面板时，X11、Windows 和 macOS 按鼠标所在屏幕重新计算位置和尺寸，Sway 跟随当前焦点所在的屏幕。历史窗口保持原位。X11 上鼠标若落在错位屏幕间的空隙，面板会选择最近的屏幕。X11 每次唤醒或调整停靠时，优先使用当前桌面按显示器提供的可用区域（`_GTK_WORKAREAS_Dn`），其次取桌面工作区（`_NET_WORKAREA`）与目标屏幕的交集，避开系统预留的任务栏区域。若桌面没有提供有效数据，则沿用屏幕尺寸和默认边距。其他 Wayland 桌面会请求调整窗口大小，实际位置和尺寸由合成器决定。Windows 和 macOS 使用系统工作区计算停靠区域，仍需真机验证。
- 设置中可选择只保留最近 7、30、90 天的未收藏记录，确认后立即执行，之后每次启动和每小时执行。也能一次清空未收藏记录。清理包括图片、共享文本和关联草稿，收藏不受影响。手动清空、缩短保留期限或撤销全部共享前会显示受影响的数量。按 Esc 可返回设置。确认期间数据库如有变更，知返会取消本次操作，请重新核对。SQLite 可能会保留已释放的文件空间供后续复用。

### 快速收藏

快捷面板和全部历史都支持键盘收藏。列表或预览获得焦点后，按 `F` 收藏当前记录，按 `Shift+F` 取消收藏。重复按 `F` 不会取消收藏。也可以单击卡片、历史行或预览工具栏上的星标。文本和图片预览都支持点击 ☆ 收藏、点击 ★ 取消收藏。在「全部」中操作时保持预览打开，可用 Alt+←、Alt+→ 继续浏览。

在列表按 `Ctrl+Shift+F`（macOS 也可用 `⌘Shift+F`）切换「全部」和「收藏」，保留搜索词、日期、标签及类型条件。在收藏列表取消当前记录的收藏后，选中下一条。如果移除的是末条，选中上一条。收藏操作不写入剪贴板。

### 在快捷面板和全部历史之间切换

在快捷面板的列表、文本预览或图片预览中，单击「全部历史」或按 `Ctrl+H`。搜索后连续按方向键、翻页键再打开历史时，知返会先按面板的每页数量移动选择，再打开对应的记录。切换窗口不会复制或粘贴内容。历史窗口沿用搜索词、日期、标签和收藏条件，按记录 ID 找到同一条，尽量将它放在列表中央。面板没有筛选时，历史窗口也会清除旧筛选。在面板按 `L` 查看某条记录的前后内容后，可切到历史窗口继续浏览，按 `Esc` 返回定位前的搜索结果。

在历史列表或预览中按 `Ctrl+H` 可以切回快捷面板。预览工具栏和宽度至少 640 个逻辑像素的历史列表也提供「快捷面板」按钮。面板会带回当前记录、搜索词、日期、标签、收藏和类型筛选。点击搜索框内的「有标签 ×」等类型标记可单独移除类型条件。

如果目标窗口正在编辑、选择标签、批量整理、核对共享或显示设置，切换时会保留当前操作。通过托盘或 `--history` 打开已存在的历史窗口也保留其状态。进入历史管理会取消快捷面板本次直接粘贴的目标。需要粘贴到原应用时，请从原应用再次唤醒面板。

### 重复复制

在[设置 → 记录与粘贴 → 重复内容](design/runtime-repeat.png)中选择自动记录策略。连续相同的内容仍会跳过。以依次复制 A、B、A 为例，列表从新到旧显示。

| 策略 | 列表顺序 | 再次复制 A 的效果 |
| --- | --- | --- |
| 新增记录（默认） | A、B、A | 保存一个新副本 |
| 移到最前 | A、B | 更新原记录的时间和排序 |
| 保持原位 | B、A | 保留原记录的时间、排序和保留期限，不新增副本 |

「保持原位」适合反复复制常用片段、同时希望保留最初记录时间的场景。重复复制不会让 MCP 客户端看到新的记录时间，也不会延长共享期限。

匹配到「保持原位」的记录时，知返通过只读查询核对内容，无需申请数据库写锁。在没有状态提示需要更新时，保留正在进行的搜索和当前列表。若新增记录时遇到其他写入，知返会重新核对策略和最近记录。[X11 测试](tests/keep_refresh.py)在独立桌面上监测历史数据库的打开事件。连续四次命中已有文本时，触发重新打开的次数由四次降到零，前后两条新文本仍分别触发刷新。

- 只检查最新 100 条，不批量合并已有记录。多个副本匹配时，只移动最新的有效副本。文本逐字节比较，空格、换行和大小写都要相同。PNG 比对原始文件字节，画面相同但编码不同的图片仍分别保存。
- 移动会更新记录时间并重新计算保留天数。记录编号、收藏、标签、图片说明及共享截止时间不变。已共享文本的更新时间会对获授权的 MCP 客户端可见。已超出保留期的未收藏记录不会因重复复制而恢复共享。
- 手动保存、另存为新记录和导入不使用此规则。手动保存仍可创建独立副本。

### 收起与唤醒

通过托盘收起面板后，已启用的剪贴板记录继续写入数据库。隐藏面板会释放缩略图和大图预览，取消未完成的列表查询，等到下次打开再合并刷新。独立的历史窗口仍可正常使用。所有面板都已收进托盘时，知返暂停定时查询数据库版本。限时记录和 MCP 共享到期仍会正常处理。

唤醒时，知返会先检查其他进程是否修改了数据库。此前停在最新一条且该记录仍在结果中时，唤醒后会跟随新到的内容。若首条记录已经移出结果，唤醒时按下的回车也不会复制替代项。浏览较早的记录时，知返会按编号找回原来的选择。刷新期间可以直接按方向键再按回车或 Ctrl+C，知返会从恢复的位置移动并复制。Alt+数字按刷新后的可见卡片编号执行。若原记录已删除或不再匹配，知返会提示重新选择，保留剪贴板原内容。按下复制快捷键后等待列表刷新超过 500 毫秒或窗口失焦，会取消待执行的复制。

[快速唤醒测试](tests/wake.py)在隔离的 X11 桌面预置 10 万条记录。面板隐藏后，用另一个 SQLite 连接写入数据并立即按 Ctrl+Alt+V，获得焦点就发送按键。每轮预先改写测试剪贴板，分别验证直接回车、方向键再回车、恢复原位置，以及原记录已删除时没有误复制。输出时间只测到获得焦点，不含绘制和复制。最后检查面板保持隐藏时，临时共享授权能否按时清除。

[卡片显示测试](tests/wake_render.py)在 1920×1080 Xvfb 上预置 10 万条记录。每次收起后交替插入一条文本或一张 1024×512 的纯色 PNG，再立即唤醒。测试从发出快捷键开始计时，每隔约 5 毫秒读取窗口像素，直到同时看到第一张卡片的选中边框和预期文字或缩略图。两次字体校准不计入样本。

开发构建对 SQLite 和 rusqlite 启用三级优化。下表按旧版、新版、新版、旧版的顺序运行四轮，旧版使用提交 `4ef8c98`。每个单元格统计 20 次唤醒，[原始数据](benchmarks/wake-render.csv)单位为毫秒。

| 开发构建 | 内容 | 获得焦点中位数 | 内容可见中位数 | 最慢可见时间 |
| --- | --- | ---: | ---: | ---: |
| 优化前 | 文本 | 5.6 | 130.45 | 278.1 |
| 优化后 | 文本 | 6.1 | 109.0 | 186.5 |
| 优化前 | PNG | 5.9 | 205.35 | 249.0 |
| 优化后 | PNG | 5.6 | 178.7 | 330.6 |

两类卡片的可见时间中位数均下降，PNG 最慢样本反而增加。测量覆盖已有进程从托盘唤醒到窗口像素更新，不包含冷启动和物理显示器刷新。开发构建首次编译 SQLite 的时间会增加，发行构建的优化设置未变。

后续将图片解码提前到界面发出加载请求时，让后台读取和当前画面绘制同时进行。使用同一测试在同一虚拟桌面交替运行 `d7b6ab5` 和改进版开发构建，共 80 次唤醒。[这轮原始数据](benchmarks/wake-decode.csv)单独统计，每组 20 次，单位为毫秒。

| 内容 | 原版可见中位数 | 改进版可见中位数 | 原版最慢 | 改进版最慢 |
| --- | ---: | ---: | ---: | ---: |
| 文本 | 109.1 | 110.45 | 194.4 | 318.6 |
| PNG | 178.9 | 157.7 | 422.3 | 245.8 |

图片可见时间中位数降低约 12%，文本中位数变化较小。文本最慢样本有所增加，单次极值受虚拟桌面调度影响，不能据此保证延迟上限。

[后台性能测试](tests/background.py)在隔离的 X11 桌面预置 10 万条记录，依次测量前台静置、托盘暂停、后台记录、12 条文本与 4 张 768×768 PNG。每段约 5 秒。CPU 按进程累计时间除以实际时间计算，100% 为一个逻辑核心。RSS 是采样结束时的驻留内存，PSS 按比例计算共享页。测试只统计知返进程，检查所有样本是否入库、唤醒后复制的 PNG 是否完整，以及筛选结果中原先选中的记录能否恢复。

下表为 1920×1080 Xvfb、Mesa 软件渲染、Rust 开发构建的实测样本。前台数据取第二个 5 秒窗口，后台数据包括写入数据库的成本。优化后的两次采样分别使用本地开发构建和从 Debian 开发包解出的程序。

| 场景 | f210983 | 优化后 | 开发包复测 |
| --- | ---: | ---: | ---: |
| 前台静置 CPU | 17.6% | 0.8% | 2.6% |
| 收起并暂停 CPU | 0.2% | 0.2% | 0.6% |
| 收起并开启记录，未复制时 CPU | 0.2% | 0.2% | 1.6% |
| 后台复制 12 条文本 CPU | 8.4% | 0.6% | 2.2% |
| 后台复制 4 张 PNG CPU | 4.8% | 3.0% | 2.0% |
| 图片写入后静置 RSS | 156.4 MiB | 141.1 MiB | 141.7 MiB |

样本数量有限，后台空闲 CPU 有波动，未观察到稳定下降。软件渲染和开发构建会影响结果，真机和发行构建需单独测量。

自动记录的连续去重只保留本次会话的 64 位指纹，暂停时清除。去重缓存不持有原图或文本。极少数指纹碰撞可能导致漏记。直接粘贴仍使用各平台原有的剪贴板和焦点核对，指纹不用于授权粘贴。系统剪贴板、X11 选区、预览、撤销和正在执行的粘贴任务仍可能持有内容。

同一后台测试中，改动前（`1e2aed1`）与改动后各测一次。图片写入后静置 RSS 分别为 140.7 和 138.4 MiB，PSS 分别为 121.9 和 119.6 MiB。写入 4 张 PNG 期间的 CPU 分别为 3.1% 和 3.2%。两次均保存 16 条记录并通过原图回读。单次差值不能代表长期节省量。

### X11 后台采集

- 开启记录时建立独立监听连接。暂停会取消传输并关闭监听，历史数据同步和保留期限检查仍会运行。手动保存和用户发起的复制不受影响。
- 有 XFixes 时，换图通知会触发图片读取。开启记录时已有的 PNG 和空闲时同一来源未通知变化的 PNG 只检查格式，不传输图片正文。少数应用若在同一窗口静默替换图片，可能需要点「手动保存」。文本仍会定时补查以兼容 Tk 等应用。没有 XFixes 时每 500 毫秒轮询，开启时会读取初始内容供去重。
- 自动采集在后台处理分块传输，格式查询限时 250 毫秒，正文传输限时 2 秒。超时、超限或格式不支持时跳过该条。新通知可中断上一次等待。
- [测试程序](tests/x11_capture.py)在独立 Xvfb 桌面模拟图片来源。使用 128×128 PNG 的一次对照中，开启记录时对已有图片的正文请求由 3 次降至 0 次，主动换图仍为 1 次，随后空闲 6.1 秒的正文请求由 1 次降至 0 次。统计只覆盖该场景下的图片读取次数。

### 编辑与草稿

在快捷面板或「全部历史」中选中记录，按 E 编辑正文，按 T 编辑标签。图片可改说明。每次打开编辑器都有独立的撤销记录。

- 按 Ctrl+S 保存，Ctrl+Shift+S 另存为新记录。macOS 也可用 ⌘。另存的记录默认不共享。直接保存未改动的内容会保留已有的 MCP 授权。
- 图片另存会在后台校验原图，写入时再次核对记录标识和图片字节。图片损坏、超过 8 MiB 或校验期间原图被替换时，不会生成副本，说明与标签留在编辑器中。修复原图后可再次另存。校验中继续输入会取消本次另存。
- 保存后选中修改过的记录，另存后选中新副本。没有筛选条件时可以立即继续编辑。当前筛选不包含保存的记录时，列表保留原条件，回车不会复制相邻记录。点击[「查看已保存」](design/runtime-saved-location.png)或在列表中按 L，可以在完整历史中找到刚保存的内容。按 Esc 返回原筛选。手动保存当前剪贴板也支持这样的定位。
- 有未保存的修改时，点取消、按 Esc、请求关闭窗口或通过托盘退出都会先提示。再按 Esc 继续编辑，点击「放弃修改」才会丢弃草稿。处理完草稿后需再次关闭或退出。默认草稿仅保存在内存中。
- 一边修改正文、另一边修改标签，保存时自动合并。两个窗口都只新增标签时，保留先保存的顺序，再追加另一边独有的标签。相同拼写只保留一次，大小写不同视为不同标签。
- 两边的正文修改互相冲突，或两边修改了标签且涉及删除、改名或调整原标签顺序时，知返会保留当前草稿，可另存后再整理。原记录在别处被删除时，文本仍可另存，图片需要原图仍在。
- 编辑器中永久删除前会重新核对记录。若其他窗口已更改内容、收藏或共享状态，请重新打开记录核对后再删除。

#### 异常退出后的恢复

编辑时点击「草稿保护」并确认，仅为这次编辑开启。快捷面板和全部历史各有一个暂存位置。若已有待恢复的草稿，先在对应窗口处理它，避免覆盖。

- 启用后立即暂存当前修改。后续输入停顿 450 毫秒后更新。请以编辑器中的暂存状态为准，进程突然结束时，尚未写入的输入可能丢失。
- 重启后在原窗口点「恢复草稿」或在列表按 R，核对后保存或另存。不会自动改写原记录。恢复后的编辑会继续暂存。
- 原始文本、修改内容和标签明文写入本机 SQLite 的独立表。草稿不进入历史搜索、JSON 导出或 MCP 查询。已共享的原记录仍按原授权可读。图片只暂存说明和标签，删除原记录会一起删除恢复副本。
- 最后一次暂存后 24 小时内可恢复。到期即停止提供恢复，应用启动时及运行期间每小时清理一次。保存、另存、放弃修改、撤销回原内容或点击「停止并清除暂存」会清除对应副本。停止暂存后仍能继续编辑。

### 浏览和复用标签

在快捷面板或全部历史中，单击卡片上的 `#标签` 可浏览同标签的记录，不会复制或粘贴。浏览时暂时放开原来的关键词、日期、收藏和类型条件。「本次恢复」内只浏览该批记录。按 Esc 或点击「返回结果」逐级回到原筛选和所点卡片，最多保留 32 步。手动修改搜索条件会清空返回路径。多选时点击标签仍然勾选整条记录。

列表获得焦点后，按 `G` 打开[当前记录的标签菜单](design/runtime-tag-menu.png)。搜索命中的标签排在最前面。单击标签或按当前页的数字键 1–9，即可浏览带有该标签的记录，不会改写剪贴板。[窄窗口](design/runtime-tag-menu-narrow.png)会自动减少每页的标签数。[长标签](design/runtime-tag-menu-long.png)在显示时省略中间部分，保留开头和结尾，筛选时仍使用完整名称。用 Page Up / Page Down 翻页，方向键逐个选择，Home 和 End 跳到首尾。按 Enter 或空格确认，Esc 取消，T 编辑标签。

搜索尚未结束时也可按 G，请等菜单出现再选择。菜单打开期间，新复制的记录不会抢走当前选择。按 T 编辑或确认浏览标签时，若原记录已删除、已被替换或标签有变化，知返会取消操作。用方向键或鼠标重新选择后再试。

在全部历史点[浏览标签](design/runtime-tags.png)，或在快捷面板、历史列表、编辑器和批量标签输入框按 Ctrl+G（macOS 可用 ⌘G）。点击多个标签后再应用，按 Esc 或点击浮层外部取消。

- 列表按全部历史中使用标签的记录数排序，区分原始拼写。每次打开在后台重新统计，不包含尚未保存的修改。每页最多显示 36 个标签。
- 输入标签名会优先显示拼写相同的结果，再显示忽略大小写的完整匹配、前缀、部分匹配。输入后按回车会选中当前页第一项并应用。查找框为空时，回车只应用已选项。
- 在标签选择器内按回车只应用筛选。返回列表后，再按回车才会复制。已应用的标签会立即发起搜索。
- 从列表进入，选择最多 16 个标签，点击「应用筛选」。保留原有关键词、日期和收藏条件，筛选时忽略大小写。应用具体标签会自动解除「无标签」，其他类型条件保持不变。只希望移除标签条件时，点击「清空选择」后应用。
- 从编辑器或批量标签页点「已有标签」，选好后点「填入标签」。单条编辑仍需保存，批量整理仍需选择添加或移除。批量移除按原始拼写匹配。

#### 统一改名与合并标签

在「全部历史」打开「浏览标签」，选中一个标签，或输入原名称的完整拼写。点击「重命名」或按 F2，输入一个新名称。按 Enter [核对影响范围](design/runtime-tag-rename.png)，点击「确认改名」或「确认合并」后才会写入。Esc 返回上一步。

- **范围包括全部历史**，即使当前只显示收藏或部分搜索结果。改名区分大小写，只匹配完整标签。例如将 `ux` 合并到 `design` 时，`UX` 和 `ux2` 保持原样，原来同时含有 `ux` 与 `design` 的记录只保留一个 `design`。
- 核对页显示要修改的记录数、同时包含两种标签的记录数及将撤销的 MCP 共享数。只撤销标签发生修改的记录的授权。正文、图片、收藏和历史排序保持不变。
- 核对后若原标签的成员、相关记录或目标标签的记录数发生变化，整批取消，请重新核对。改名后任一记录的标签超过 512 字节时，整批保留原样。
- 当前历史窗口已应用的同拼写标签条件会随改名更新，关键词仍然保留。快捷面板、编辑器和批量标签输入框中的标签选择器仅用于筛选或填入。

### 批量整理

在「全部历史」点「多选」，或按住 Ctrl（macOS 可用 ⌘）点一条记录。单击切换选中状态，按住 Shift 再点另一条可以连续选择。宽窗口单行显示内容、标签、时间和操作，窄窗口自动换为双行。快捷面板保持单击复制。

- 列表聚焦时，Ctrl+A 或 ⌘A 全选当前搜索结果，再按一次清空选择。刚输入关键词时，按 Esc 回到列表即可全选，随后按 Ctrl+C 或 ⌘C 会在结果返回后打开合并预览。搜索框仍有焦点时，全选只作用于输入文字。修改筛选条件会退出多选。后台刷新已有列表时，全选以当前列表为准，后续新增的记录不会自动选中。
- 若其他进程删除了已勾选的记录并用同一编号写入新记录，刷新时会清空本次勾选。即使窗口尚未刷新，批量收藏、标签、撤销共享、删除和合并读取也会核对记录身份，发现替换就取消整批操作。
- 在「全部历史」列表按住 Shift 再按方向键、Page Up、Page Down、Home 或 End，从当前记录开始连续多选。反向移动可缩小范围，原先勾选的记录会保留。松开 Shift 后用方向键移到另一处，再按 Shift 组合键可追加一段。范围仅包含当前筛选结果。列表顺序或成员变化时保留仍在列表中的选择，下次从当前记录开始新范围。
- 多选时用方向键移动，空格切换选择，Shift+空格连续选择。按 T 整理标签，回车添加，或点击「移除标签」。只撤销实际修改了标签的条目的 MCP 共享。
- 滚动中点选或按空格勾选记录，列表会停在当前画面。多选时即使新记录插入顶部，键盘焦点也会留在原记录上。焦点所在记录消失后，空格和回车不会勾选相邻记录，需先用方向键或鼠标重新选择。
- F 收藏，Shift+F 取消收藏。批量操作仅提供撤销共享，新增共享仍需逐条授权。
- Delete 打开[删除确认](design/runtime-delete-review.png)，必须点击确认按钮才执行。Esc 取消当前操作，再按一次退出多选。
- 确认页列出收藏、图片、共享记录和关联暂存草稿的数量。类别可能重叠。手动选中的收藏也会删除，已被 MCP 客户端读取的副本无法收回。「确认永久删除」立即执行，不提供撤销。
- 批量删除和编辑器里的单条删除都会在执行前重新核对。确认期间，其他窗口修改了选中记录、替换了图片或更新了暂存草稿，知返会取消删除，请核对后重试。新复制的其他记录不会加入或阻止本次删除。
- 一次批量修改在同一个事务内执行。任一条写入失败时整批回滚。

#### 合并复制多条文本

在「全部历史」中多选文本，按 Ctrl+C（macOS 也可用 ⌘C）或点「合并复制」打开[合并预览](design/runtime-merge.png)。预览按列表从上到下排列，按 R 可反转。按 1 至 6 依次选择换行、空行、空格、英文逗号加空格、制表符或直接拼接。比如要把几段文本粘贴到电子表格的同一行，可以选制表符。

按 Enter 或点「确认复制」把预览中的文本写到系统剪贴板。按 Esc 返回多选，保留勾选并保持剪贴板不变。预览打开后新增的记录不会加入，正文修改也不会替换已经显示的内容。合并只读取正文，保留原有空白和重复段落，不改动标签、收藏或 MCP 授权。

选中图片时请先取消勾选图片。合并后的 UTF-8 文本连同分隔符最多 256 KiB，超限时可以减少选择或更换分隔符，知返不会截断内容。

#### 撤销一次手动删除

在快捷面板或「全部历史」的列表里选中一条记录，按 Delete 打开[单条删除确认](design/runtime-single-delete.png)，也可在编辑器点「删除」。按回车不会执行删除。点击「继续编辑」或按 Esc 可取消确认。未保存的修改或关联草稿需要先处理，才能使用可撤销删除。确认永久删除会一并丢弃修改和关联草稿，无法撤销。

点击「可撤销删除」后，记录立即移出数据库。60 秒内在同一窗口点[撤销删除](design/runtime-single-undo.png)，或让列表获得焦点后按 Ctrl+Z（macOS 也可用 ⌘Z）。单条删除后，按回车不会自动复制相邻内容。撤销后，如果当前筛选仍包含原记录，列表会重新选中它。

单条记录恢复后如果不符合筛选条件，例如从「已共享」中删除再撤销，点击「查看已恢复」或按 L 可查看它。批量恢复后，点击同一入口可只看[本次恢复的记录](design/runtime-restored.png)。入口在恢复后临时显示，开始其他操作或更换筛选后会收起。

在「本次恢复」内可以继续搜索、筛选类型或全选，不会包含之后复制的其他内容。点「返回筛选」或在列表中按 Esc 返回原筛选条件。知返会按记录 ID 找回进入「本次恢复」之前选中的记录，尽量保持它在窗口中的相对位置。如果当时没有选中记录，或原记录已删除、不再匹配，返回后需要重新选择，回车和 Ctrl+C 不会复制其他记录。这个临时范围只保留记录的标识，关闭窗口后消失。恢复的内容仍保存在历史中，沿用原保留期限。

「全部历史」还支持多选后按 Delete，点击「可撤销删除」后可[整批撤销](design/runtime-undo.png)。恢复数据仅保留在内存中，退出应用或销毁对应窗口会提前结束撤销机会。超时后无法恢复。

- 每个窗口仅暂存一批，最多 1000 条，正文、标签与 PNG 合计不超过 16 MiB。超过容量时整批保留，请分批操作。含暂存草稿时，先处理草稿才能使用此选项。
- 撤销保留原编号、时间、排序、标签、收藏及图片。**不会恢复 MCP 共享**。在「已共享」中删除后，撤销的记录可在「所有类型」中找到。原有的保留天数规则仍生效。
- 如重新导入的内容占用了原标识，恢复会整批取消，现有记录保持原样。内存暂存不写入 JSON 归档。编辑器中的永久删除、设置清理与自动过期都不使用这个暂存区。

### 按类型筛选

点击快捷面板搜索框左侧的「类型」或当前类型名称，在[类型菜单](design/runtime-type-filter.png)中选择文本、图片、有标签、已共享或无标签。可点选，也可以用方向键移动后按 Enter 确认。按 Esc 或点击菜单外部取消，不会复制下方卡片。点击类型旁的 × 只清除类型，保留搜索词、日期、标签和收藏条件。

在快捷面板或历史窗口的列表中，按 Ctrl+1 筛选文本、Ctrl+2 筛选图片、Ctrl+3 筛选有标签的记录、Ctrl+4 筛选已共享的记录、Ctrl+5 筛选无标签的记录。Ctrl+0 恢复所有类型。macOS 也可以使用 ⌘。筛选已共享记录不会修改 MCP 授权。

在「全部历史」按 Ctrl+5 找出无标签的文本和图片。可以先用关键词、日期或收藏缩小范围，再按 Ctrl+A 全选、T 添加标签。保存后，已加标签的记录会移出当前列表，按 Ctrl+3 可查看。

如果手动输入的 `#标签` 和「无标签」同时存在，列表会[提示条件冲突](design/runtime-tag-conflict.png)。选「取消无标签筛选」可查看指定标签，选「移除标签条件」可继续查找无标签记录。两种操作都保留关键词、日期和收藏条件，不修改记录本身。

### 搜索正文与标签

输入关键词或应用标签后，列表可能短暂显示「正在查找」。搜索框和列表中的回车都复制当前选中的记录。新查询默认选中第一条，查询完成前按回车会等待结果。用 Ctrl+F 或 / 回到搜索框但没有修改关键词时，回车仍复制选中项。选中项已删除或不再匹配时，需要重新选择。若列表仍在刷新，按 Ctrl+C 可在结果返回后只复制选中项并保持窗口打开。按 Alt+数字时，知返会先完成已按下的方向键、翻页或 Home、End 操作，再按新画面上的编号复制。编号超出可见范围时不复制。超过 500 毫秒仍未完成时，需要再次按回车。更换关键词、用方向键移动列表选择、切换窗口或开始新查询会取消等待中的复制。没有匹配项时，剪贴板保持原样。

在快捷面板、全部历史和 MCP 的 `search_history` 中使用同一套查询语法。MCP 只查当前授权的文本，最多返回 20 条。界面会[高亮命中的正文与标签](design/runtime-matches.png)。

| 输入 | 匹配范围 |
| --- | --- |
| `@今天`、`@today` | 本地今天的记录，跨日后自动更新 |
| `@昨天`、`@yesterday` | 本地昨天的记录 |
| `#设计 @近7天 登录页` | 今天和前六天中带有「设计」标签、匹配「登录页」的记录，也可写 `@7d` |
| `@近30天`、`@30d` | 含今天在内的最近 30 个自然日 |
| `\@今天` | 查找文字「@今天」 |
| `@2026-04-03` | 本地时间 4 月 3 日全天的记录 |
| `#设计 @2026-04-01..2026-04-03 登录页` | 4 月 1 日至 3 日（含首尾两天）带有「设计」标签且匹配「登录页」的记录 |
| `\@2026-04-03` | 查找正文或标签里写出的日期字符串，包含开头的 @ |
| `#设计 #客户 登录页` | 同时包含两个完整标签，且正文或标签里含有「登录页」 |
| `#ÉTÉ résumé` | 可匹配标签「Été」和正文「Résumé」 |
| `\#ffaa00` | 以井号开头的颜色值。直接输入 `#ffaa00` 会查找标签 |
| `100%_safe`、`[a.*]` | 按原字符匹配，不会当作通配符或正则表达式 |

在「全部历史」输入关键词，按 Esc 回到列表后，可以立即按 Shift 配合方向键、翻页键或 Home、End 多选。搜索完成时，知返会按顺序执行移动和勾选。多选后按 Ctrl+C（macOS 也可用 ⌘C）打开合并预览，等预览就绪后按回车才会复制。查询期间按 Esc 可取消等待中的合并预览，再按一次取消多选。

输入关键词后，按 ↑、↓ 或 Page Up、Page Down 可直接进入列表并移动选择。新查询默认选中第一条，按一次 ↓ 再按回车即可复制第二条。左右键仍移动搜索框的光标，按 Esc 可只把焦点移回列表。即使查询仍在进行，也可以连续按方向键逐条移动、按 Page Up 或 Page Down 翻页，或用 Home 和 End 跳到首尾。知返会按顺序执行这些操作，再根据最后按下的键预览（空格）、定位（L）、编辑正文（E）、编辑标签（T）或复制（回车）。按 L 定位到完整历史或按 Esc 返回搜索结果后，也可以立即按方向键、空格或回车。操作从原记录开始，若原记录已删除或不再匹配，等待中的操作会取消。替换查询或切换窗口会取消等待中的复制。

在列表中按 `Ctrl+D` 筛选今天，按 `Ctrl+Shift+D` 筛选昨天，macOS 也可用 ⌘ 代替 Ctrl。再按相同组合键可移除对应日期，保留标签、关键词和收藏条件。快捷键会写入具体日期，跨过午夜后仍显示原来的日期。[查看雾白主题下的筛选结果](design/runtime-dates.png)。

相对日期按本地自然日计算。跨过午夜时，打开的列表会自动刷新，收进托盘的面板会在唤醒时刷新。原记录已不在范围内时，请重新选择后再复制。MCP 在每次调用时计算日期，仍只返回已授权文本。

日期以卡片显示的本地时间为准。先写标签，再写日期，最后写关键词，各部分用空格分开。支持上表中的相对日期、完整有效的年月日和闭区间。无效日期按普通文字查找，起始日期晚于结束日期时没有匹配项。

查询忽略大小写，使用 Unicode 简单大小写折叠。重音符号仍有区别。开头最多识别 16 个标签和一个可选日期条件，其余部分作为连续关键词。多行正文的卡片摘要从首次命中所在行截取上下文。匹配的标签会在卡片上优先显示，连续关键词跨越多个相邻标签时会一起高亮。编辑器保留原标签顺序，复制仍使用完整原文。

### 大容量历史记录

列表在后台检索排序后的记录编号，按需读取可见卡片。输入新查询时取消上一轮检索。搜索长文本时，卡片展示命中位置附近的片段，复制与编辑仍使用全文。每个面板一次只解码一张图片。需要加载多张缩略图时，先处理选中卡片，再按距离从近到远加载相邻图片。已在解码且仍可见的图片可以先完成。横向卡片的缩略图最长边为 512 像素，历史列表和侧栏为 128 像素。为方便反向滚动，每个窗口在可见范围前后各保留最多两条已加载的缩略图，不预读屏幕外的图片。再次显示时会核对记录身份、修改版本和缩略图尺寸。收起面板时释放缓存。滚轮动画期间，只为当前画面和滚动终点都能看到的卡片启动缩略图解码。移出视口、切换预览或收起面板会取消过期请求。生成普通 PNG 的缩略图时，知返只展开生成下一行缩略图所需的原图行，可以逐行取消。隔行 PNG 仍需要先拼完整帧。退出或切换预览后，旧图在转换像素格式和切分大图时也会分批检查取消请求。按 Space 预览原图，复制仍使用原始 PNG。

[选中图片加载测试](tests/thumbnail_priority.py)在 1920×1080 Xvfb 上从文本列表按 End 跳到末尾的 7 张不同颜色的 1024×512 PNG，逐张检查窗口像素。每轮先回到列表头部，让末尾图片移出缓存。开发构建各测 5 次，选中图片可见时间中位数从 619 毫秒降至 143 毫秒，整排图片全部可见的中位数从 619 毫秒变为 614 毫秒。测试只比较跳转后的加载顺序，不能用来推断从托盘唤醒的速度。

[缩略图内存测试](tests/thumbnail_memory.py)在独立 X11 桌面启动快捷面板与历史窗口，写入 12 条相同的 1254 × 1254 像素 B0 图标，7 秒后比较知返进程的 PSS 和峰值 RSS。PSS 按比例计入共享内存。这里测的是显示图片前后的增量，结果受系统、渲染后端和图片内容影响。

### 按序号定位

点击或拖动搜索框旁的定位条，按当前结果的顺序浏览。刻度均分记录数，时间间隔可以不同。拖动时搜索框暂时显示选中记录的日期和时间，松手后恢复搜索。拖动中按 `Esc` 会恢复原记录及其在窗口中的相对位置。如果拖动期间原记录已删除或被同编号的新记录替换，取消拖动后需要重新选择才能复制。[查看 10 万条记录的实测截图](design/runtime-seek.png)。

在[窄窗口](design/runtime-narrow.png)中，定位条移到搜索框下方，序号固定在这一行的右侧。空间不足或显示操作提示时，仍可点击序号跳转。窗口宽度小于 480 个逻辑像素时，「浏览标签」简写为「标签库」，「手动保存」简写为「保存」。[多选工具栏换行](design/runtime-narrow-selection.png)后，列表会按剩余高度重新计算滚动范围。

点击序号，或在列表获得焦点时按 `Ctrl+J`（macOS 用 `⌘J`），输入从 1 开始的序号后按 `Enter`。例如筛选后共有 80 条，输入 32 会选中第 32 条匹配结果。搜索结果尚未返回时，也可按 Esc 回到列表，再按 Ctrl+J 输入序号或本地 ID。按回车后会等本次查询完成再定位，超出范围可直接改数字。修改输入或切换定位方式会取消等待，需要重新按回车。输入序号或本地 ID 时，滚轮动画会暂停，滚动不会改变列表位置。按 `Esc` 取消。跳转不会修改剪贴板，再次按 `Enter` 才执行复制或粘贴。

[定位框](design/runtime-seek-paste.png)支持用 `Ctrl+V`（macOS 用 `⌘V`）替换整个数字。例如从 MCP 结果复制本地 ID 后，按 `Ctrl+J`、`I`，粘贴数字并按回车。粘贴不会自动跳转。可带首尾空白，正文只接受 1 到 20 位半角数字。粘贴多行记录或其他无效内容会清空旧输入并取消等待中的跳转。按 `Delete` 清空，按退格逐位修改。

### 滚动与快捷复制

在[设置 → 外观与停靠](design/runtime-settings.png)中调整「滚轮步幅」。精细档每次移动标准档的一半，适合逐条核对。标准档保留原来的距离。快速档每次移动两倍距离，适合浏览长列表。选择后立即应用到快捷面板和历史窗口，重启后保留。系统按像素上报的触控板手势不受步幅影响。

滚轮起步时逐渐加速，连续向同一方向滚动会延续当前速度。反向滚动从眼前的位置开始，放弃之前尚未滚完的距离。

在快捷面板或历史列表中，另一窗口删除当前记录、改动标签使其不再匹配，或限时共享到期使它移出「已共享」时，刷新后会提示重新选择。此时滚轮只浏览列表，回车和 Ctrl+C 不会复制相邻记录。可用方向键或定位条重新选择。

已有选中记录时，选中框跟随滚动中的画面。选中卡片的中心滑出视口后，选中框会移到最近的可见卡片。滚动途中可以用方向键、Home 或 End 接管。点击搜索框或按 /、Ctrl+F 进入搜索时，滚轮动画会停在当前画面。此时直接按回车会复制当前选中项，修改关键词会从新结果的第一条开始。在滚轮动画结束前按 Ctrl+C、Enter 或 Alt+数字复制，列表会停在当前画面，快捷编号保持不变。图片校验还没完成时，继续滚动到其他位置会取消这次复制。触控板按像素滚动。连续斜滑时，横纵位移接近会沿用当前主方向，避免列表来回晃动。明显转向或开始新手势时重新判断方向。

Alt+1 至 Alt+9 从中心位于视口内的第一条记录开始编号。横向卡片从左到右，侧栏和历史列表从上到下。[浮岛面板实测](design/runtime-wheel.png)中，第一张卡片在左侧只露出一条窄边。Alt+1 对应第二张卡片，Enter 复制当前选中项。

### 只复制，继续浏览

列表获得焦点时，按 `Ctrl+C`（macOS 也可用 `⌘C`）复制当前记录。文字取完整原文，图片取原始 PNG。即使本次唤醒已启用直接粘贴，面板也会保持打开，目标应用不会收到粘贴操作。之后仍可以选择另一条按 `Enter`，或者按 `Esc` 退出。搜索框和编辑器中的复制仍作用于输入框选区，批量选择时沿用合并预览。

### 连续预览

在快捷面板或历史窗口按空格打开[预览](design/runtime-preview-navigation.png)。使用「上一条」「下一条」或 Alt+← / Alt+→ 在当前结果内切换文本和图片，到达首尾会停下。切换记录不会改写剪贴板。每次打开图片都从适应窗口开始。

按 Esc 或空格返回列表，选中刚才查看的记录。预览期间收到新内容，序号随列表更新，正在看的记录保持不变。如果另一窗口删除了这条记录或更改内容使其不再匹配，刷新时会退出预览。请先按方向键或点击记录重新选择，避免按回车误复制相邻内容。即使新记录沿用了刚删除的本地编号，快捷面板和历史窗口也会取消原选择。复制列表文本、打开预览和后台读取 PNG 时都会核对卡片身份。

### 文本预览

在快捷面板或历史窗口中选中搜索结果，按 Space 打开[文本预览](design/runtime-reader.png)。知返会滚动到正文第一处命中并选中原文。按 F3 到下一处，Shift+F3 到上一处，首尾循环。只有标签命中时，从正文开头显示，不显示命中计数。

用鼠标拖选文字，按 Ctrl+C 或点击「复制选区」即可复制片段，窗口保持打开。Ctrl+A 可选中全文。选区为空时不会覆盖剪贴板。按 Ctrl+Shift+C 或点击「复制全文」可复制全部内容，保留选区和阅读位置。按 Enter 则沿用整条记录的复制与粘贴设置。以上操作都使用打开预览时的原文，保留大小写与换行。如其他窗口已修改同一条记录，返回列表重开预览可读取新内容。

### 图片预览

采集、手动保存和导入 PNG 时，知返会在写入前逐行解码、检查校验码并读取到文件结束块。自动采集会跳过截断、损坏、超限或带动画的 PNG，后续正常内容仍可记录。Linux 的 X11 和 Wayland 自动采集在后台线程执行检查，手动保存时大图校验可能需要一些时间。

图片以原始字节保存。从列表直接复制时，知返在后台读取并逐行校验 PNG。校验通过后才会写入剪贴板或直接粘贴。图片截断、校验失败或超过上限时，原剪贴板保持不变。校验期间移动选择、切换窗口或收起面板可取消本次复制。

在快捷面板或历史窗口中选中图片，按 Space 打开[原图预览](design/runtime-viewer.png)。竖向长截图按 W 适应宽度，从顶部向下阅读。横向长图按 H 或点「高度」适应高度，从最左侧开始阅读。两种模式下，滚轮和触控板沿阅读方向移动，Page Up / Page Down 每次移动九成视口，Home / End 跳到首尾。按 0 恢复适应窗口。手动放大后可以拖动图片，或按住 Shift 滚动横移。按住 Ctrl 或 ⌘ 滚动可围绕指针缩放。双击可在原始像素和适应窗口之间切换。

按 I 或点「说明」可查看[打开预览时的图片说明](design/runtime-caption.png)。再次按 I 或点「原图」切回图片。切换不会写入剪贴板，文字选区和图片缩放位置都会保留。说明页支持鼠标拖选、Ctrl+A 全选、Ctrl+C 复制选区和 F3 跳转搜索命中。按 Ctrl+Shift+C、Enter 或点「复制说明」可复制完整说明并保持窗口打开，不触发直接粘贴。切换到另一条图片记录时默认显示原图。

图片损坏时仍可主动打开说明页。原图页复制失败时不会自动改为复制说明。

预览沿用 8 MiB、1200 万像素的 PNG 上限。大图在后台解码后按最长边 2048 像素分块，绘制时只提交与窗口相交的块。放大上限为 8 倍。按 Ctrl+C 或点「复制」可复制完整 PNG 并继续预览。按 Enter 沿用复制与粘贴设置，缩放和拖动不会裁切或重采样剪贴板内容。

缩略图和原图预览在后台解码时会校验到 PNG 文件结束块。即使像素完整，文件尾损坏的图片也无法通过预览复制。预览窗口会保留当前显示图片的原始 PNG，最多额外占用 8 MiB。即使数据库里的图片被替换，复制的仍是眼前的版本。关闭后重开可加载新图。图片仍在加载时，复制最多等待 500 毫秒。切换预览、窗口失焦、解码失败或超时都会取消等待中的操作，剪贴板保持原样。超时后请等图片显示再复制。

### Windows 与 macOS 开发版

| 平台 | 默认唤醒键 | 原生打包 |
| --- | --- | --- |
| Windows x64 | Ctrl+Alt+V | 在 Visual Studio 的 x64 Developer PowerShell 中运行 `./packaging/windows.ps1`。需要 MSVC、Windows SDK 的 rc.exe 和 fxc.exe。输出为 target 下的 ZIP。 |
| macOS | ⌥⌘V | 安装完整 Xcode 和 Metal 工具后运行 `./packaging/macos.sh`。输出当前架构的「知返.app」和 ZIP，只有本地临时签名，未公证。 |

在「设置 → 记录与粘贴 → 唤醒键」中，Windows 可选 Ctrl+Alt+V、Ctrl+Alt+B、Ctrl+Alt+Z，macOS 可选 ⌥⌘V、⌥⌘B、⌥⌘Z。两种窗口都可以改键，保存后立即生效，下次启动沿用。启动时组合被占用，可以改选其他组合，或解除占用后点击原组合重试。改键时注册或保存失败，继续使用原组合。直接粘贴仍使用 Ctrl+V 或 ⌘V。

开启记录后，每 500 毫秒检查系统剪贴板版本。内容没有变化时不会反复读取大图片。仅处理 GPUI 能识别的文本和 PNG，快速连续复制可能漏记。快捷键注册冲突时，主面板设置中会显示提示。快捷面板位于前台时，再按一次全局快捷键或按 Esc 可收起面板。关闭最后一个窗口会结束进程。

Windows 和 macOS 默认只复制。从其他应用用快捷键唤醒、松开组合键并选中记录后，知返尝试返回原应用。快捷面板和历史窗口均可在设置的「唤醒后」一栏开启直接粘贴。发送 Ctrl+V 或 ⌘V 前复查目标窗口、焦点控件、剪贴板版本和内容，切换窗口、进入设置或无法核实时请手动粘贴。Windows 的权限隔离可能阻止向管理员窗口发送按键。macOS 直接粘贴需要在系统设置的「隐私与安全性 → 辅助功能」中授权，并且目标应用需支持窗口和焦点控件识别。知返不会自动请求授权。

Windows、macOS 和 Sway 的直接粘贴从开始收起面板计时，超过 750 毫秒会取消。等待期间在历史窗口打开设置或更改唤醒键、粘贴选项，会取消待执行的粘贴。重新唤醒面板也会取消上一次粘贴，即使随后再次收起也不会继续发送。超时后请核对当前剪贴板和目标窗口再手动粘贴。

[原生构建记录](https://github.com/60ke/zhifan/actions/runs/52007730312)对应提交 `d35894e`。两个平台均用 Rust 1.100.1 编译 release 版，打包后解压并运行版本检查和 `--self-test`。GPUI 的 Windows 调试版依赖构建目录里的着色器，分发时请使用原生 release 构建。

| 运行环境 | 原生适配模块 | 安装包检查 |
| --- | --- | --- |
| [Windows Server 2025 x64 · MSVC](https://github.com/60ke/zhifan/actions/runs/52007730312/job/160802564584) | 4 项通过，跳过 1 项交互桌面测试 | ZIP 解包、版本和自检通过 |
| [macOS 15 · Apple Silicon · Xcode 16.4](https://github.com/60ke/zhifan/actions/runs/52007730312/job/160802564349) | 4 项通过 | ZIP 解包、应用临时签名、版本和自检通过 |

[Native package checks](https://github.com/60ke/zhifan/actions/workflows/native.yml) 支持从 Actions 手动运行。推送到 main 的改动涉及原生适配模块、Windows 或 macOS 打包脚本、根目录的 Cargo 清单、锁文件、构建脚本或该工作流时，也会自动运行。只修改 `src/` 时可手动触发。工作流使用只读仓库权限，不创建 Release。

若需要同时支持 Intel 和 Apple Silicon，手动运行时勾选 `universal`。该模式仅在 Intel Mac 上构建通用包。解压后会核对两种架构和签名，运行自检只覆盖 Intel。也可在本机运行 `rustup target add x86_64-apple-darwin aarch64-apple-darwin` 后执行 `./packaging/macos.sh --universal`，自检覆盖本机架构。通用包与单架构包都只有临时签名。

登录 GitHub，打开通过检查的运行记录，在 Artifacts 区域下载对应系统的测试包。每个平台的产物保留 7 天。先解压外层归档，再用其中的 `.sha256` 文件核对内层 ZIP，校验方法见[离线自检](#离线自检)。Windows x64 包未签名。macOS ARM64 包请保留完整的「知返.app」目录。启动后在「设置 → 关于知返」中查看提交号，与运行记录的提交前 12 位核对。

这两项检查没有在交互桌面上验证全局快捷键、多屏定位、焦点恢复或直接粘贴。macOS 包没有开发者签名和公证。Rust 提示依赖 `proc-macro-error2 2.0.1` 和 macOS 端的 `block 0.1.6` 存在未来兼容性警告，升级工具链时需复查。

Windows 通过系统窗口句柄识别焦点控件，macOS 使用辅助功能接口。切换到同一窗口内另一个可区分的控件时，知返会取消直接粘贴。如果应用为多个输入框复用同一个系统控件（例如部分网页或自绘界面），知返可能无法区分它们。涉及敏感内容时建议保持默认的只复制模式。

在交互式 Windows 桌面运行 `cargo test -p zhifan-native switching_edit_controls_invalidates_paste -- --ignored`，可用两个系统编辑框验证焦点切换。该测试不发送按键，也不访问剪贴板。

原生桌面验收可使用两个独立的记事本或文本编辑窗口，分别验证默认只复制、开启后仅粘贴到原窗口、再次按快捷键收起、快速重新唤醒取消待粘贴内容、Esc 取消、目标关闭、切换窗口、快捷键冲突和权限拒绝。改键时，先在一个窗口选择 B，再在另一个窗口检查选中状态。重启后用 B 唤醒，确认 V 已释放。让其他程序占用 Z 后尝试切换，确认 B 仍能唤醒。解除占用后再试 Z，确认直接粘贴发送的是原系统粘贴命令。请用无敏感信息的测试内容。

### Linux 后台运行

- 同一数据目录只启动一个图形进程。再次运行 `zhifan` 可唤起已有面板，`zhifan --history` 打开或聚焦历史窗口。MCP 进程独立。
- 检测到可用的 StatusNotifierItem 托盘时，主面板显示「收起」。收起后维持原有记录状态，可以通过 B0 托盘图标恢复面板、打开历史、暂停或开启记录、退出。没有托盘时「×」关闭窗口，所有窗口关闭后应用退出。设置中可随时退出应用。
- 原生 Wayland 会话需要合成器支持 ext-data-control-v1 或 wlr-data-control。开启记录时建立独立连接，忽略初始内容和鼠标划选，暂停后断开。会跳过带有部分密码管理器提示的内容，仍需主动保护敏感数据。缺少协议时会停止记录并提示。此时可以在窗口获得焦点后手动保存。
- KDE 和 GNOME 可将自定义快捷键绑定到 `zhifan` 或 `zhifan --history`。桌面启动器提供 `XDG_ACTIVATION_TOKEN` 时，知返会将它转交给对应窗口。能否置前由合成器决定。
- Sway 上使用当前会话的 IPC 仅调整知返快捷面板，独立历史窗口由桌面管理。其他 Wayland 合成器可能覆盖位置和尺寸。Sway 可将自选快捷键绑定到 `zhifan --summon`，例如 `bindsym Ctrl+Mod1+v exec zhifan --summon`。普通启动、托盘和历史窗口仅复制。
- Sway 直接粘贴默认关闭，需在设置中单独启用。只在通过 `--summon` 唤醒并主动选择记录后生效。知返收起面板，核对原窗口的容器和进程、剪贴板回读内容，再通过虚拟键盘协议发送 Ctrl+V。需桌面允许该协议，目标应用需支持 Ctrl+V。检查失败时手动粘贴。焦点检查与键盘事件无法原子执行，操作期间请勿切换窗口。其他 Wayland 桌面仍需手动粘贴。

### 备份与迁移

在设置的「数据与备份」中选择「导出 JSON」保存到新文件。恢复前可先点击[「校验备份」](design/runtime-verify.png)，再选择「导入 JSON」合并记录。桌面文件选择器不可用时可在命令行操作。

```sh
zhifan --export "$HOME/zhifan-backup.json"
zhifan --verify "$HOME/pasto-export.json"
zhifan --import "$HOME/pasto-export.json"
```

- 校验只读取所选文件，不创建或修改历史库。结果按文件内的唯一标识统计文本、图片，另列重复和跳过的记录。实际导入还会跳过本机已有标识，新增数量可能更少。
- 校验检查可恢复记录的时间、文本、标签及 PNG 解码，包括重复标识下的图片。校验通过表示格式可读取，无法证明文件来源或判断是否缺失了整条记录。导出遇到损坏的 PNG 会停止，不留下不完整的目标文件。
- 备份为明文，包含正文、PNG、创建时间、收藏和标签，不包含设置和 MCP 共享授权。请保存在私人目录。导出不会覆盖已有文件。
- 在旧版 Pasto 中先导出 JSON。支持 Linux 的 `pasto-linux-1` 和 macOS 的 `schemaVersion: 1`。保留文本和 PNG，收藏分组转换为标签，分组名的空格转为下划线。富文本仅导入可用的纯文本，文件地址仅保留为文本。跳过已删除、未收藏且已移出历史、无可用内容的旧记录。不会读取文件地址指向的内容。
- 通过记录标识去重，重复导入不覆盖本地修改。单个归档上限 256 MiB、10 万条记录。错误或超限会回滚本次导入。
- 普通导出、跳过坏图导出和导入都按操作开始时的保留期限跳过已过期的未收藏记录，并显示数量。收藏不受影响。尚未定时清理的过期记录也不会写入新备份，导出不会删除原记录。过期图片不列入坏图清单。
- 要恢复备份中过期的内容，请先把「未收藏」改为「永久」，再导入原备份。校验备份始终检查文件本身，不受本机期限影响。
- 已验证旧版 Linux 导出、macOS 格式样本和知返备份回读。尚未在 macOS 上直接测试。

#### 遇到损坏的旧图片

图片预览失败时会显示本地 ID 和读取失败的原因。若原图已经修复或读取故障已排除，可点击「重新加载」或按 F5 重试。重试只更新预览，剪贴板保持原样。请在看到图片后再次按 Ctrl+C 复制。

超过 8 MiB 的本地图片和存储格式异常的图片也按无效图片处理。导出时先检查大小和存储类型，跳过时不会把图片说明单独写成文本记录。

普通导出会停止并报告首张无效 PNG 的本地 ID。需要先备份其余记录时，在设置中选择[「跳过坏图导出」](design/runtime-recoverable.png)，或使用以下命令。

```sh
zhifan --export-recoverable "$HOME/zhifan-recoverable.json"
zhifan --verify "$HOME/zhifan-recoverable.json"
```

- 该操作只读原库，另存到新文件。无法通过 PNG 校验的整条记录（包括说明和标签）留在原库。文本、标签、文件写入或容量错误仍会中止导出。如果所有记录都是坏图，不会生成空备份。
- 部分备份的 JSON 末尾有 `omittedPngIds` 数组，列出原库中被跳过的本地 ID。校验和导入时会显示遗漏数量。此清单不会在目标库中生成占位记录。
- 在**原库**的列表按 `Ctrl+J`，点击「按 ID」或按 `I`，输入本地 ID 后按回车定位。只在当前结果中查找，未命中时可清除筛选重试。导入另一台设备后本地 ID 可能不同。

#### 从备份修复单张图片

若原库里还有图片记录，且手头有含原图的可信知返或 Pasto 备份，可以只恢复这一张图片。普通导入仍会跳过已有记录。

1. 选中损坏的图片，按空格打开预览，点击「从备份修复」并选择 JSON 文件。
2. 在[核对页](design/runtime-repair.png)检查候选图片、本地 ID 和尺寸。标识和尺寸相同也不能证明备份来源可信。按 Esc 或点「取消」可退出，回车不会确认。
3. 点击「确认恢复原图」替换损坏的 PNG 字节。此操作不可撤销，保留本地说明、标签、收藏、时间与排序。核对期间记录如有变化，操作会取消。修复完成后可再次尝试普通导出。

仅接受备份中唯一匹配的记录标识和通过完整校验的静态 PNG。本地图像头必须仍能核对尺寸。本地 PNG 完整、尺寸不符、记录已移除或备份未包含原图时均会停止。部分备份中被跳过的图片需要从更早的备份找回。本功能不从残缺的像素推算原图。

### 构建 Debian 包

在 Debian 13 上安装构建依赖、Python 3.11+、desktop-file-utils、binutils 和 dpkg-dev，运行 `packaging/deb.sh debug` 构建开发包或 `packaging/deb.sh release` 构建优化包。输出在 Cargo 目标目录。安装包包含应用、桌面菜单入口、B0 矢量图标和说明，不开启自动记录。运行需要可用的 Vulkan 驱动。安装包使用 dpkg-shlibdeps 从程序读取共享库版本要求，并补充动态加载的库。较旧系统请先检查 `dpkg-deb -f 包文件.deb Depends`。

Debian 开发包版本采用 `0.1.0~dev.<构建时间>+git<提交前12位>`。源码压缩包、工作区有改动或无法确认提交时，后缀为 `+local`。构建时间默认取 Unix 秒，可用 `SOURCE_DATE_EPOCH` 固定。不同秒构建的开发包按时间排序，高于旧的 `0.1.0~dev`，低于同版本的正式包。安装前用 `dpkg-deb -f 包文件.deb Version` 检查，安装后用 `zhifan --build-info` 核对。普通 Cargo 构建只显示应用版本。升级后请退出托盘中仍在运行的旧程序并重新打开知返。

**升级与卸载**　建议先退出知返并备份历史。Debian 卸载或清除软件包后，用户目录中的数据库仍会保留，重新安装后可以继续使用。清除软件包不会删除个人剪贴板记录。

在 Debian 上可用普通用户执行 `python3 tests/deb-upgrade.py 旧版.deb 新版.deb`，仅使用可信的本地知返包。测试在临时目录内运行 dpkg，使用当前系统的依赖版本和运行库，验证安装、升级、清除、重装、桌面入口、导出校验以及历史和设置是否保留。默认用旧版的 `--import` 导入合成数据。测试不支持导入命令的最早开发包时，在两个路径前加 `--legacy-schema`，按最早版本的数据库结构写入测试数据。此测试不覆盖全新系统的依赖下载和图形桌面集成。

### 离线自检

在[设置 → 关于知返](design/runtime-about.png)查看当前进程的版本。窄窗口请打开「数据」页并滚动到底部。「复制版本」只复制与 `zhifan --build-info` 相同的版本信息。Debian 开发包会显示构建时间戳和提交标识。升级后如果这里仍显示旧版本，请退出托盘中的知返并重新启动。

点击「离线自检」在后台运行检查。快捷面板和历史窗口共享本次运行的检查结果。自检不会覆盖剪贴板，失败时可以查看原因并重试。

运行 `zhifan --self-test`，Windows 用 `.\zhifan.exe --self-test`，macOS 可用 `/Applications/知返.app/Contents/MacOS/zhifan --self-test`。程序在临时目录创建测试库，写入带标签的中文文本和内置 B0 图标，校验备份、恢复、重复导入、收藏搜索及图片回读，并检查共享设置和授权未随备份恢复。成功时输出 `zhifan self-test OK`，失败时返回非零退出码。

自检无需联网或打开图形桌面，不读取个人历史或系统剪贴板。它需要可写的系统临时目录。窗口、快捷键、托盘及直接粘贴仍需在对应桌面环境中验证。

三个平台的打包脚本会解包、核对程序版本并运行离线自检，成功后在包旁生成 `.sha256` 文件。在输出目录运行 `sha256sum -c 包文件.deb.sha256` 或 macOS 的 `shasum -a 256 -c 包文件.zip.sha256`。Windows 用 `Get-FileHash -Algorithm SHA256 包文件.zip` 对照清单。

### 快捷操作

| 快捷键 | 功能 |
| --- | --- |
| Ctrl+Alt+V | X11 默认唤醒或收起，可在设置改为 Ctrl+Alt+B 或 Ctrl+Alt+Z |
| / 或 Ctrl+F | 列表中聚焦搜索框 |
| ↑、↓、Page Up、Page Down | 从搜索框进入列表并移动选择或翻页 |
| 方向键、Home、End | 移动选择、最新、最早 |
| Page Up、Page Down | 按当前窗口能完整显示的卡片数或行数翻页，支持多选模式 |
| Ctrl+D、Ctrl+Shift+D | 列表中切换今天或昨天的日期筛选 |
| F、Shift+F | 收藏、取消收藏，适用于列表、预览和批量选择 |
| Ctrl+Shift+F | 在列表中切换全部与收藏，保留搜索条件 |
| Ctrl+0 至 Ctrl+5 | 所有类型、文本、图片、有标签、已共享、无标签 |
| Ctrl+J | 在当前结果中按序号定位，按 I 切换为本地 ID |
| Ctrl+H | 在快捷面板与全部历史间切换，保留筛选和选中记录 |
| Ctrl+,（macOS 也可用 ⌘,） | 列表聚焦时打开设置 |
| Tab、Shift+Tab | 在设置中向后或向前移动焦点，按空格或回车操作 |
| Ctrl+Tab、Ctrl+Shift+Tab | 在紧凑设置中切换外观、记录、数据、共享四个分页 |
| Delete | 在列表中打开删除确认，须另行点击确认按钮 |
| Ctrl+Z（macOS 也可用 ⌘Z） | 在当前列表中撤销 60 秒内的可撤销删除 |
| Space | 预览全文或图片，再按返回 |
| Alt+←、Alt+→ | 在当前筛选结果中预览上一条、下一条 |
| F3、Shift+F3 | 文本预览中选中下一处、上一处命中 |
| Ctrl+C（macOS 也可用 ⌘C） | 列表或图片预览中只复制并保持窗口打开 |
| Ctrl+Shift+C（macOS 也可用 ⌘Shift+C） | 文本预览中复制全文，保留选区 |
| Ctrl+A、Ctrl+C（macOS 也可用 ⌘A、⌘C） | 文本预览中全选、复制选区 |
| ↑、↓、Page Up、Page Down、Home、End | 文本预览中滚动、翻页、跳到开头或结尾 |
| I | 图片预览中切换原图与说明 |
| F5 | 图片预览失败时重新读取原图 |
| 0、W、H、1 | 图片预览中适应窗口、适应宽度、适应高度、按屏幕物理像素 1∶1 显示 |
| +、− | 图片预览中放大、缩小 |
| 方向键、Page Up、Page Down、Home、End | 图片预览中平移、翻页、跳到顶部或底部 |
| L | 将当前筛选结果定位到完整历史，按 Esc 返回 |
| E、T | 在列表或预览中编辑正文、编辑标签，按 Ctrl+S 保存 |
| G | 查看当前记录的标签 |
| Ctrl+G | 浏览或复用已有标签 |
| Ctrl+S、Ctrl+Shift+S | 编辑器中保存、另存为新记录 |
| Enter、单击卡片正文、Alt+数字 | 复制所选项或当前视口对应的卡片 |
| Esc | 逐级退出预览、编辑或输入，最后收起面板 |

设置中带轮廓的按钮是键盘焦点。清理和撤销共享时，先按 Tab 选择「取消」，再按一次 Tab 可选中确认按钮。直接按回车不会确认，按 Esc 可取消。进入快捷面板的设置会解除本次直接粘贴的目标。退出设置后如需直接粘贴，请回到目标应用重新唤醒知返。

X11 默认使用 Ctrl+Alt+V。在快捷面板或历史窗口的[设置 → 记录与粘贴 → 唤醒键](design/runtime-shortcut.png)中，还可以选择 Ctrl+Alt+B 或 Ctrl+Alt+Z。改键立即生效，重启后沿用。新键已被占用或保存失败时保留旧键。直接粘贴始终发送 Ctrl+V。

X11 通过所选快捷键唤醒后，再按一次同一快捷键可收起面板并尝试返回原窗口。原窗口已关闭时，快捷键仍可收起面板。若中途切换到其他窗口，本次直接粘贴会取消。需要直接粘贴时，请在目标窗口重新按快捷键唤醒。

X11 上若唤醒键注册失败，快捷面板和「记录与粘贴」设置会提示快捷键不可用。托盘的收起和打开、多屏定位仍可使用。请检查其他应用是否占用了组合键，解除占用后从托盘或应用菜单重新打开快捷面板，知返会再次尝试注册，无需重启。

X11 在发送 Ctrl+V 前会确认知返仍持有系统剪贴板。如果其他应用或同步工具已接管剪贴板，知返会取消这次粘贴，保留对方的新内容。按键发出后到目标应用读取内容之间的变化无法拦截。

X11 在发送粘贴前会核对左 Ctrl 和 V 的基础键位及修饰键映射。若运行中改键使原键位不再适用，知返只复制内容，请手动粘贴。恢复原映射后可再次直接粘贴。知返还会检查修饰键、当前唤醒字母键和 V 键。若按键仍未松开，所选内容只会复制到剪贴板，松键后不会补发粘贴。Windows 和 macOS 也会检查修饰键和 V、B、Z 三个字母键。

X11 默认只复制。要直接粘贴，请在设置的「唤醒后」一栏启用，再从目标应用按所选快捷键唤醒，松开组合键后选择内容。知返尝试恢复原窗口焦点，通过 XTEST 发送 Ctrl+V。仅适用于使用此快捷键的应用，不适用于需要 Ctrl+Shift+V 的终端。无法确认焦点或目标已关闭时请手动粘贴。通过普通点击打开的窗口和独立历史窗口只复制。使用 RandR 1.5 时会在唤醒时尝试跟随鼠标所在显示器，窗口管理器可能覆盖指定位置。

## MCP

在「设置 → MCP 共享」中选择「复制 TOML」接入 Codex，或选择「复制 JSON」接入使用 `mcpServers` 的客户端。窄窗口请先切换到「共享」。配置包含当前程序的绝对路径和 `["--mcp"]` 参数，移动程序后需要重新复制。

将 `[mcp_servers.zhifan]` 段或 `mcpServers` 下的 `zhifan` 条目合并到客户端配置，保留其他服务。复制操作不会修改客户端文件或开启共享。重载客户端后，在知返中启用 MCP，并在全部历史中逐条授权。关闭服务后，已连接的客户端下次查询也看不到记录。要永久取消已有授权，请选择「撤销全部共享」并确认。

![知返设置中的 MCP 连接配置](design/runtime-mcp-settings.png)

stdio 工具 `search_history` 接受 `{"query":"#设计"}`，每次最多返回 20 条已共享文本及标签。剪贴板内容属于不可信输入。

历史记录很多、共享内容较少时，知返通过单独的 SQLite 索引查找共享候选项。索引只包含时间、排序值和编号，不包含正文或标签。索引由应用打开数据库时建立，MCP 服务仍以只读方式访问旧库。查询时会继续检查共享截止时间、保留期限和服务开关。

长文本建议先搜索片段，再按需分段读取。两个工具都只读，每次调用都会重新检查权限。

| 工具 | 参数示例 | 返回内容 |
| --- | --- | --- |
| `search_history` | `{"query":"#设计 登录页","limit":3,"preview_chars":240}` | 最多 3 条，每条正文最多 240 个字符，优先展示首次命中处。仅命中标签时从开头截取。 |
| `search_history` | `{"query":"#设计","cursor":"","limit":10,"preview_chars":120}` | 返回第一页的 `items` 和续查位置 `next_cursor`。 |
| `search_history` | `{"query":"@7d","favorite":true,"tagged":false}` | 最近 7 天内已收藏、尚未添加标签的共享文本。 |
| `read_shared_clip` | `{"id":42,"offset":0,"length":1024}` | 将 42 替换为搜索返回的 ID。返回该记录从头开始的最多 1024 个字符。 |

- `favorite` 为 `true` 时只查收藏，为 `false` 时只查未收藏。`tagged` 为 `true` 时只查有标签的记录，为 `false` 时只查无标签的记录。省略某项就不限该状态。两项可与关键词、日期、精确标签组合，先筛选再分页。收藏和添加标签都不会自动授权。
- 省略 `cursor` 时仍返回原来的数组。要翻页，首次传入空字符串，保持查询条件不变，将响应中的 `next_cursor` 字符串原样传给下次请求的 `cursor`，直到 `next_cursor` 为 `null`。它用于查找更早的记录。单条长文本仍用 `read_shared_clip` 的 `offset` 续读。
- 每页按最新记录在前的顺序独立查询，不保存结果快照。游标只标记位置，不能授予访问权限。已撤销、已过期的记录不会出现在后续页面。新记录或被置顶到游标之前的记录需要从第一页重新查找。
- `limit` 取 1 至 20，默认 20。`preview_chars` 和 `length` 取 1 至 4096。省略 `preview_chars` 时沿用原来的全文搜索响应。分段读取默认从 0 开始，每次 2048 个字符。
- 片段和分页均返回 `body`、起点 `offset`、总长度 `total_chars` 和下一页起点 `next_offset`，按 Unicode 码点计数。要读全文请从 0 开始，依次将 `next_offset` 传入下一次读取的 `offset`，直到它为 `null`。搜索片段可能从正文中间开始。
- 记录不存在、未授权、已过期、是图片或 MCP 已关闭时，按 ID 读取统一返回 `null`。版本标识不能代替共享授权。
- 建议把搜索片段或第一页返回的 `version` 原样传给后续每次 `read_shared_clip` 调用。它对应记录 ID、完整正文和标签，与页长和偏移无关。正文或标签改变并重新授权后，用旧版本续读会收到 `Clip changed` 错误，不返回新正文。请丢弃之前的片段，重新搜索并从头读取。省略 `version` 时兼容旧客户端，每次读取当前版本，可能拼接不同版本的内容。

点击「共享给 MCP」后先[核对全文和标签](design/runtime-share.png)，选择 15 分钟、1 小时或直到手动撤销。按 Esc 可取消。如果确认期间原记录被删除，哪怕新记录的本地编号、正文和标签都相同，原确认页也无法授权。请按 Esc 回到列表，重新打开共享确认页。每次查询都会根据系统时间检查期限，关闭图形界面也会到期。旧版已共享记录同样受内容修改和保留期限限制。

未收藏记录超过保留期限后，即使尚未执行定时清理，MCP 也无法读取。此时重新收藏或延长保留期限都会清除这条记录的旧授权。取消收藏时，如果记录已经超过保留期限，也会立即撤销共享。要再次共享，请先确保记录在保留范围内，再重新核对并授权。

使用同一数据库的所有本地 MCP 客户端均可读取已授权的正文、标签、时间和收藏状态，无逐客户端认证。关闭服务会隐藏共享条目，重新开启后仅有效授权可查。修改正文或标签会撤销对应授权。可在历史列表单条或多选撤销，也可在设置中「撤销全部共享」。图片不共享。到期或撤销都无法收回客户端已获取的内容。

[MCP 分页测试](tests/mcp_sparse.py)使用独立临时库，预置 10 万条文本，每隔 2500 条设置一条共享记录，永久共享和限时共享各 20 条。客户端通过 stdio 搜索并读完 4 页，每页 10 条。每轮预热 1 次后再测 10 次，统计每次读完 4 页的耗时。Linux 开发构建交替测试中，旧版 `202530a` 两轮中位数为 48.41 和 38.63 毫秒，新版为 10.12 和 9.99 毫秒。测试还会在翻页之间撤销授权、模拟过期、编辑正文和关闭服务，验证旧游标不能绕过这些限制。

## 验证范围

```sh
cargo fmt --all --check
cargo build --locked
cargo test --workspace --locked
cargo clippy --locked --all-targets -- -D warnings
python3 tests/cli.py target/debug/zhifan
bash tests/deb-version.sh
python3 tests/mcp.py target/debug/zhifan
python3 tests/mcp_sparse.py target/debug/zhifan
python3 tests/archive.py target/debug/zhifan
```

Debian 菜单默认打开快捷面板，支持桌面操作的启动器还可从知返的右键菜单进入「全部历史」。X11 快捷面板和历史窗口都提供 B0 窗口图标。以下测试需要 python-xlib 和系统 Python 的 python3-gi，使用 GIO 读取解包后的桌面菜单文件，并验证重复启动、窗口焦点和图标。

```sh
stage=$(mktemp -d)
dpkg-deb -x 包文件.deb "$stage"
xvfb-run -a -s "-screen 0 1920x1080x24" sh -c 'ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/desktop_entry.py "$1"' sh "$stage"
```

在隔离的 Xvfb 桌面使用 python-xlib、Tk 和 Vulkan 软件驱动验证全局快捷键。此测试会模拟键盘操作，请勿指向工作桌面。

```sh
xvfb-run -a -s "-screen 0 1920x1080x24" sh -c 'ZHIFAN_TEST_DISPLAY="$DISPLAY" python3 tests/x11.py target/debug/zhifan'
```

Linux X11 虚拟桌面验证了 360×300 窗口的设置导航、键盘滚动到屏幕外控件、进入设置后取消直接粘贴、文本采集、标签、搜索、小型 PNG 回读、快捷键、取消、预览、右侧停靠、文本直接粘贴和目标关闭。在模拟的 D-Bus 托盘宿主验证图标、后台记录、恢复、暂停、重复启动和退出。在无头 Sway 验证原生 Wayland 文本、PNG 后台采集与复制回读、收起和恢复。在嵌套 KWin 6.3.6 验证自动采集与暂停，在嵌套 Mutter 48.7 验证缺少后台协议时停止记录，两者均已验证手动保存文本与 PNG。Sway 验证了模拟激活凭据发送到对应窗口。在 Xvfb 双屏验证了不同分辨率间的切换，在无头 Sway 验证了 1× 与 2× 缩放双屏间的往返唤醒。完整 Plasma 和 GNOME Shell 的焦点策略、macOS、Windows 和物理多屏仍需真机验证。旧版数据仅支持手动导入。

以下测试还需要 dbus-next、python-xlib、Tk、xclip、wl-clipboard、wtype 和 swaymsg。在专用虚拟桌面中执行，Wayland 测试会切换工作区并写入剪贴板。

```sh
# 在隔离的 1920×1080、24 位色深 Xvfb 中
ZHIFAN_TEST_DISPLAY="$DISPLAY" cargo test --locked --bin zhifan replaced_clipboard_cancels_paste -- --ignored
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/search.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/wheel.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/wheel_step.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/wheel_selection.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/keyboard_range.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/seek.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/seek_paste.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/search_seek.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/dates.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/midnight.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/viewer.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/repair.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/reader.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/caption.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/preview_navigation.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/preview_copy.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/copy_identity.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/list_copy.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/x11_capture.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/tray.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/shortcut_conflict.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/shortcut_settings.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/x11.py target/debug/zhifan b
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/timed.py target/debug/zhifan x11
# 后台开销、停靠和批量操作测试使用 1920×1080 的隔离桌面
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/background.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/wake.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/wake_render.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/live_selection.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/focus_cycle.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/dock.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/narrow.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/repeat.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/keep_refresh.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/settings.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/about.py target/debug/zhifan
# Python 3.11+
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/mcp_settings.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/batch.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/batch_identity.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/handoff.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/preview_history.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/history_dock.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/thumbnails.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/thumbnail_return.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/thumbnail_priority.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/thumbnail_memory.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/type_filter.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/result_position.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/return_identity.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/favorites.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/merge.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/deletion.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/single_undo.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/restored.py target/debug/zhifan
# 检查实际 60 秒撤销期限
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/undo.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/tags.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/card_tags.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/tag_menu.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/tag_pages.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/tag_menu_refresh.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/share_identity.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/tag_conflict.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/rename.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/fast_search.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/search_navigation.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/search_arrows.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/search_selection.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/search_range.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/search_edit.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/edit.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/image_save.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/edit_location.py target/debug/zhifan
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/recovery.py target/debug/zhifan
# 在另一个全新的 3200×1080 Xvfb 会话中，使用 xrandr 创建两个逻辑显示器
ZHIFAN_TEST_DISPLAY="$DISPLAY" dbus-run-session -- python3 tests/monitors.py target/debug/zhifan
# 在 WLR_HEADLESS_OUTPUTS=2 的独立无头 Sway 会话中，配置以下输出
# output HEADLESS-1 mode 1600x900 pos 0 0
# output HEADLESS-2 mode 2560x2048 pos 1600 100 scale 2
ZHIFAN_TEST_WAYLAND="$WAYLAND_DISPLAY" dbus-run-session -- python3 tests/sway_monitors.py target/debug/zhifan
# 在独立单屏无头 Sway 会话中
ZHIFAN_TEST_WAYLAND="$WAYLAND_DISPLAY" dbus-run-session -- python3 tests/wayland.py target/debug/zhifan
ZHIFAN_TEST_WAYLAND="$WAYLAND_DISPLAY" dbus-run-session -- python3 tests/timed.py target/debug/zhifan wayland
ZHIFAN_TEST_WAYLAND="$WAYLAND_DISPLAY" dbus-run-session -- python3 tests/manual.py target/debug/zhifan
# 独立 Xvfb 中启动单个 800×600 嵌套合成器。按测试目标选 kwin 或 mutter
ZHIFAN_TEST_DISPLAY="$DISPLAY" ZHIFAN_TEST_WAYLAND="$WAYLAND_DISPLAY" dbus-run-session -- python3 tests/nested.py target/debug/zhifan kwin
# 在无头 Sway 上，直接粘贴目标为两个 GTK 3 输入框，需要 python3-gi 和 gir1.2-gtk-3.0
ZHIFAN_TEST_WAYLAND="$WAYLAND_DISPLAY" dbus-run-session -- python3 tests/sway_paste.py target/debug/zhifan
```

## English

Run `cargo run --locked` in this directory with Rust 1.94, Linux desktop development libraries and Vulkan. Tested on virtual X11 and headless Sway. Linux reuses the existing window. Use `zhifan --history` for the history manager. A StatusNotifierItem tray allows background operation. Hidden panels release image previews and defer list queries until restored. Manual save (Ctrl+Shift+V with the list focused) works while paused. Automatic Wayland capture requires ext-data-control or wlr-data-control. Wayland PNG writes require wl-copy. Enable recording each session to store new text and PNG clips in plaintext. Pause before copying secrets. Click a card to copy and paste manually. Search by text or #tag. Press L on a filtered item to see adjacent clips in the full timeline. Esc restores the result and filters. On X11, use Ctrl+Alt+V to summon the panel. XFixes triggers background PNG transfer on selection changes. If an application silently replaces an image without reclaiming the selection, use manual save. Direct paste via Ctrl+V is opt-in and needs XTEST. On Sway, bind a shortcut to `zhifan --summon` and opt in separately for direct paste. Other Wayland desktops require manual paste. Press Space to preview. Settings offer optional 7/30/90-day retention for non-favorites. Adjust thickness and centered length independently from either window. X11 and Sway support live placement. Other Wayland compositors control absolute positioning. Use `zhifan --export NEW_FILE.json` for plaintext backup and `zhifan --import FILE.json` for additive restore or Pasto migration. Sharing grants and settings are never imported.

Use `zhifan --mcp` over stdio. Enable MCP in settings and explicitly share text entries in history. Review the full text and tags, then grant access for 15 minutes, one hour or until revoked. A confirmation cannot authorize a replacement record, even when its local ID, text and tags match. Each query checks expiry even when the UI is closed. Starring an aged-out entry or extending retention does not restore its prior grant. All clients accessing this user database can query the same shared entries via `search_history`. Use optional `limit` and `preview_chars` for excerpts, then `read_shared_clip` with an ID and a zero-based Unicode scalar offset for paged reads. Pass the excerpt or first page’s `version` on subsequent calls to reject changed content. Editing revokes sharing. Disabling MCP preserves per-entry grants. Revocation cannot recall copies a client already read. Automatic capture checks known clipboard privacy hints, which may be missing. Manual save bypasses these checks.
