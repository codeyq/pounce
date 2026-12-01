# 快捷键

[English](../keys.md) · [目录](index.md)

本页由 `tools/gen_manual.py` 从命令表生成，列出全部命令和默认的键。没有默认键的命令在菜单和命令面板（`⌘K`）里；每条命令都可以自己设键。

- `⌘K` 打开命令面板，输入中文或英文名称即可找到并执行任何命令。
- 按住 `⌘/` 显示屏幕上每样东西的名称和快捷键。
- 键位可以在“设置”的“快捷键”中更改、搜索、存成文件；另有 Premiere Pro、Final Cut Pro、DaVinci Resolve 风格的键位。
- 符号：`⌘` Command，`⌥` Option，`⌃` Control，`⇧` Shift，`⌫` 退格，`↩` 回车，`⎋` Esc，`⇥` Tab，`↖` Home，`↘` End。

## 按住时另有作用的键

轻按是表中的命令，按住则是下面的作用，松开即止。

| 键 | 命令 | 按住时 |
|---|---|---|
| `B` | 分割 | 按下即在指针处分割片段 |
| `T` | 波纹修剪 | 拖动任何边缘都作波纹修剪 |
| `Y` | 滑移 | 拖动片段任何位置都作滑移 |
| `U` | 滑动 | 拖动片段任何位置都作滑动 |
| `⇧X` | 选择范围 | 在轨道上拖动选择一段时间 |
| `⇧N` | 链接选择 | 不带链接，拖动途中也有效 |
| `Z` | 适合窗口 | 拖出方框，放大到方框 |
| `Space` | 播放 / 停止 | 拖动以移动视图 |
| `'` | 取色 | 在查看器中按下，为主体取色 |
| `C` | 比较 | 按住时与参考比较 |
| `P` | 旁路全部 | 按住时看不含调色与特效的画面 |
| `H` | 显示键 | 按住时看主体的键 |
| `⌘/` | 快捷键一览 | 显示屏幕上所有名称与快捷键 |

## 对象与选择

| 键 | 命令 | 标识 |
|---|---|---|
| `⌘A` | 全选 | `selection.all` |
| `⇧⌘A` | 取消选择 | `selection.none` |
| `⎋` | 取消 / 上一级 | `selection.up` |
| `⇧↑` | 向前扩选 | `selection.extendPrev` |
| `⇧↓` | 向后扩选 | `selection.extendNext` |
| `⇧P` | 选择最近的剪辑点 | `selection.nearestEdit` |
| `⇧D` | 选择最近的片段 | `selection.nearestClip` |
| `⇧⌘↓` | 从这里向后全选（本轨） | `selection.forward` |
| `⇧⌘↑` | 从这里向前全选（本轨） | `selection.back` |
| `⌥⌘↓` | 从这里向后全选（所有轨道） | `selection.forwardAll` |
| `⌥⌘↑` | 从这里向前全选（所有轨道） | `selection.backAll` |
| `⌥↑` | 选择移到上方轨道 | `selection.above` |
| `⌥↓` | 选择移到下方轨道 | `selection.below` |
| `⇧H` | 剪辑点：两侧 / 出 / 入 | `selection.side` |
| `⌥H` | 剪辑点：画面和声音 / 画面 / 声音 | `selection.av` |
| `⇧R` | 恢复上次的选择 | `selection.restore` |
| `⇥` | 下一个参数 | `param.next` |
| `⇧⇥` | 上一个参数 | `param.prev` |
| `↩` | 重命名 / 编辑值 | `object.edit` |
| `⌘↩` | 打开 | `object.open` |
| `⌫` | 移除 | `object.remove` |
| `⇧⌫` | 移除并闭合 | `object.removeClose` |
| `D` | 启用 / 停用 | `object.enable` |
| `S` | 独奏 | `object.solo` |
| `R` | 重置 | `object.reset` |
| `⌘X` | 剪切 | `object.cut` |
| `⌘C` | 拷贝 | `object.copy` |
| `⌘V` | 粘贴 | `object.paste` |
| `⇧⌘V` | 插入粘贴 | `object.pasteInsert` |
| `⌥⌘V` | 粘贴到所选 | `object.pasteOnto` |
| `⌥↩` | 按数值移动 / 修剪 | `clip.byNumber` |
| `⌘D` | 复制一份 | `object.duplicate` |
| `[` | 微移向后 | `object.nudgeBack` |
| `]` | 微移向前 | `object.nudgeForward` |
| `⇧[` | 精细后移 | `object.nudgeBackFine` |
| `⇧]` | 精细前移 | `object.nudgeForwardFine` |
| `⌘[` | 步进后移 | `object.nudgeBackStepped` |
| `⌘]` | 步进前移 | `object.nudgeForwardStepped` |
| `⇧⌘/` | 为什么 | `object.why` |
| `⌥⌘C` | 拷贝地址 | `object.address` |
| `M` | 添加标记 | `marker.add` |
| `A` | 设定关键帧 | `keyframe.set` |
| `⌥K` | 关键帧行 | `keyframe.rows` |

没有默认键：打开或解锁挡住的、重新输入、结束独奏、移除属性、标签颜色、旗标 · 橙色、旗标 · 杏色、旗标 · 黄色、旗标 · 青柠、旗标 · 橄榄、旗标 · 绿色、旗标 · 青色、旗标 · 藏青、旗标 · 蓝色、旗标 · 紫色、旗标 · 紫罗兰、旗标 · 粉色、旗标 · 棕褐、旗标 · 米色、旗标 · 棕色、旗标 · 巧克力、清除旗标、备注、添加片段标记、章节、用播放头处的画面、拷贝章节文字、只显示此参数、线性、保持、缓入、缓出、缓入缓出、贝塞尔、自由曲线、运动路径、回拉、弹跳、弹性、弹簧、循环关键帧、往返循环、累进循环。

## 时间与播放

| 键 | 命令 | 标识 |
|---|---|---|
| `Space` | 播放 / 停止 | `play.toggle` |
| `⇧Space` | 反向播放 | `play.reverse` |
| `J` | 反向穿梭 | `play.shuttleBack` |
| `K` | 停止 | `play.stop` |
| `⇧K` | 停止并返回 | `play.return` |
| `⌃J` | 再播一次 | `play.again` |
| `L` | 正向穿梭 | `play.shuttleForward` |
| `⇧L` | 半速试听 | `play.half` |
| `⌃L` | 快速审片 | `play.review` |
| `←` | 上一帧 | `step.back` |
| `→` | 下一帧 | `step.forward` |
| `⇧←` | 后退十分之一帧 | `step.backFine` |
| `⇧→` | 前进十分之一帧 | `step.forwardFine` |
| `⌘←` | 后退一秒 | `step.backStepped` |
| `⌘→` | 前进一秒 | `step.forwardStepped` |
| `I` | 入点 | `mark.in` |
| `O` | 出点 | `mark.out` |
| `X` | 标记范围 | `mark.extent` |
| `⌥X` | 清除入出点 | `mark.clear` |
| `/` | 前后播放 | `play.around` |
| `⇧/` | 播放入出点 | `play.inOut` |
| `⌘L` | 循环 | `play.loop` |

没有默认键：减速播放、加速播放、声音入点、声音出点、搓擦声音。

## 前往

| 键 | 命令 | 标识 |
|---|---|---|
| `↑` | 上一个 | `selection.prev` |
| `↓` | 下一个 | `selection.next` |
| `⌘↑` | 第一个 | `selection.first` |
| `⌘↓` | 最后一个 | `selection.last` |
| `⌥←` | 返回上一处 | `go.back` |
| `⌥→` | 前往下一处 | `go.forward` |
| `F` | 匹配源画面 | `go.source` |
| `⇧F` | 在素材池中显示 | `go.reveal` |
| `=` | 跳转到时间码 | `go.timecode` |
| `⇧=` | 前移时间码 | `go.timecodePlus` |
| `-` | 后移时间码 | `go.timecodeMinus` |
| `⇧I` | 到入点 | `go.in` |
| `⇧O` | 到出点 | `go.out` |
| `↖` | 到开头 | `go.start` |
| `↘` | 到结尾 | `go.end` |
| `⇧M` | 下一个标记 | `marker.next` |
| `⌥M` | 上一个标记 | `marker.prev` |
| `⇧A` | 下一个关键帧 | `keyframe.next` |
| `⌥A` | 上一个关键帧 | `keyframe.prev` |

没有默认键：在时间线中查找、下一处使用。

## 剪辑

| 键 | 命令 | 标识 |
|---|---|---|
| `B` | 分割 | `cut.split` |
| `⇧B` | 全部轨道分割 | `cut.splitAll` |
| `⌥B` | 合并直通剪辑 | `cut.join` |
| `Q` | 修剪头到播放头 | `trim.head` |
| `W` | 修剪尾到播放头 | `trim.tail` |
| `⌥Q` | 修剪头（留空隙） | `trim.headOpen` |
| `⌥W` | 修剪尾（留空隙） | `trim.tailOpen` |
| `E` | 延伸剪辑点 | `trim.extend` |
| `⇧E` | 延伸剪辑点（波纹） | `trim.extendRipple` |
| `⌥E` | 延伸剪辑点（留空隙） | `trim.extendOpen` |
| `T` | 波纹修剪 | `trim.ripple` |
| `Y` | 滑移 | `trim.slip` |
| `U` | 滑动 | `trim.slide` |
| `⇧X` | 选择范围 | `range.pick` |
| `⌥⌫` | 移除范围 | `range.remove` |
| `⌥⇧⌫` | 移除范围并闭合 | `range.removeClose` |
| `⌘T` | 添加转场 | `transition.add` |
| `⇧⌘T` | 剪切 / 叠化 / 平滑剪切 | `transition.toggle` |
| `⌥⌘L` | 链接 / 取消链接 | `clip.link` |
| `⌘R` | 速度 | `clip.speed` |
| `⌥F` | 冻结帧 | `clip.freeze` |
| `⌃G` | 制作复合片段 | `clip.compound` |
| `⌃⇧G` | 拆分复合片段 | `clip.decompose` |
| `1` | 切到机位 1 | `angle.1` |
| `2` | 切到机位 2 | `angle.2` |
| `3` | 切到机位 3 | `angle.3` |
| `4` | 切到机位 4 | `angle.4` |
| `5` | 切到机位 5 | `angle.5` |
| `6` | 切到机位 6 | `angle.6` |
| `7` | 切到机位 7 | `angle.7` |
| `8` | 切到机位 8 | `angle.8` |
| `9` | 切到机位 9 | `angle.9` |
| `⌃1` | 目标轨道 V1 | `target.v1` |
| `⌃2` | 目标轨道 V2 | `target.v2` |
| `⌃3` | 目标轨道 V3 | `target.v3` |
| `⌃4` | 目标轨道 V4 | `target.v4` |
| `⌃5` | 目标轨道 V5 | `target.v5` |
| `⌃6` | 目标轨道 V6 | `target.v6` |
| `⌃7` | 目标轨道 V7 | `target.v7` |
| `⌃8` | 目标轨道 V8 | `target.v8` |
| `⌃⌥1` | 目标轨道 A1 | `target.a1` |
| `⌃⌥2` | 目标轨道 A2 | `target.a2` |
| `⌃⌥3` | 目标轨道 A3 | `target.a3` |
| `⌃⌥4` | 目标轨道 A4 | `target.a4` |
| `⌃⌥5` | 目标轨道 A5 | `target.a5` |
| `⌃⌥6` | 目标轨道 A6 | `target.a6` |
| `⌃⌥7` | 目标轨道 A7 | `target.a7` |
| `⌃⌥8` | 目标轨道 A8 | `target.a8` |
| `⌃T` | 添加标题 | `title.add` |

没有默认键：关闭空隙、关闭全部空隙、插入空隙、标记空隙、填充空隙、变速填充空隙、切出范围、与下一片段交换、与上一片段交换、按场景分割、按场景分割，余量定格、全部剪辑点添加转场、转场从剪辑点开始、转场居中于剪辑点、转场在剪辑点结束、选中素材余量不足的转场、转场适配素材余量、修剪片段补足余量、全部替换为此转场、设为默认转场、倒放、变速填满空隙、慢速开始、慢速结束、加速、快速进入、快速离开、子弹时间、英雄时刻、蒙太奇、缓慢推近、缓慢拉远、平移向左、平移向右、平移向上、平移向下、推近左侧、推近右侧、平移缩放：匀速、平移缩放：缓入、平移缩放：缓出、平移缩放：缓入缓出、平移缩放框、交换起止、移除平移缩放、裁切为 2.39:1、裁切为 1.85:1、裁切为 4:3、裁切为 1:1、裁切为 9:16、裁切固定于画面、移除裁切、缩小到左上、缩小到右上、缩小到左下、缩小到右下、拼贴、左右并排、上下排列、制作画面或声音有变化的复合片段、制作多机位片段、自动分组建多机位、重新同步机位、按声音切机位、声音跟随机位、调色替换机位、平展多机位、同步外录声音、解除外录声音、对齐片段、下一条次、上一条次、加为备选条次、定稿条次、稳定、移除稳定、水平翻转、垂直翻转、淡入、淡出、声音后移十分之一帧、声音前移十分之一帧、声音内容后移、声音内容前移、声音入点后移、声音入点前移、声音出点后移、声音出点前移、声音对齐到帧、添加轨道、锁定 / 解锁、同步锁、自动选择、添加字幕、从语音生成字幕、修正字幕、拆分字幕、合并字幕、字幕吸附到剪辑点、字幕吸附到语音、此后字幕提前一帧、此后字幕推后一帧、移除口头禅、缩短停顿、标记找到的词、生成粗剪。

## 放置素材

| 键 | 命令 | 标识 |
|---|---|---|
| `,` `F9` | 插入 | `place.insert` |
| `⌥,` | 插入到最近切点 | `place.nearest` |
| `.` `F10` | 覆盖 | `place.overwrite` |
| `⇧,` | 追加 | `place.append` |
| `⇧.` `F12` | 叠加 | `place.onTop` |
| `\` `F11` | 替换 | `place.replace` |
| `⇧\` | 适配填充 | `place.fit` |
| `⌥.` | 波纹覆盖 | `place.rippleOverwrite` |

没有默认键：按播放头替换。

## 调色

| 键 | 命令 | 标识 |
|---|---|---|
| `G` | 抓取静帧 | `still.grab` |
| `V` | 新建版本 | `version.new` |
| `⇧V` | 下一个版本 | `version.next` |
| `⌥V` | 上一个版本 | `version.prev` |
| `⌥N` | 添加节点 | `node.add` |
| `⌥⇧N` | 在前面添加节点 | `node.addBefore` |
| `⌥P` | 添加并行节点 | `node.addParallel` |
| `⌥O` | 添加外部节点 | `node.addOutside` |
| `⌥L` | 添加图层节点 | `node.addLayer` |
| `;` | 套用上一片段调色 | `grade.fromPrev` |
| `⇧;` | 套用前两片段调色 | `grade.fromPrev2` |
| `'` | 取色 | `pick.color` |
| `⇧T` | 向前跟踪 | `track.forward` |
| `⌥T` | 向后跟踪 | `track.backward` |
| `⇧1` | 应用收藏 1 | `favourite.1` |
| `⇧2` | 应用收藏 2 | `favourite.2` |
| `⇧3` | 应用收藏 3 | `favourite.3` |
| `⇧4` | 应用收藏 4 | `favourite.4` |
| `⇧5` | 应用收藏 5 | `favourite.5` |
| `⇧6` | 应用收藏 6 | `favourite.6` |
| `⇧7` | 应用收藏 7 | `favourite.7` |
| `⇧8` | 应用收藏 8 | `favourite.8` |
| `⇧9` | 应用收藏 9 | `favourite.9` |
| `⌥⇧1` | 将调色存为收藏 1 | `memory.1` |
| `⌥⇧2` | 将调色存为收藏 2 | `memory.2` |
| `⌥⇧3` | 将调色存为收藏 3 | `memory.3` |
| `⌥⇧4` | 将调色存为收藏 4 | `memory.4` |
| `⌥⇧5` | 将调色存为收藏 5 | `memory.5` |
| `⌥⇧6` | 将调色存为收藏 6 | `memory.6` |
| `⌥⇧7` | 将调色存为收藏 7 | `memory.7` |
| `⌥⇧8` | 将调色存为收藏 8 | `memory.8` |
| `⌥⇧9` | 将调色存为收藏 9 | `memory.9` |

没有默认键：共享版本、改为片段自己的版本、新片段用此版本、整理节点、提取节点、交换节点、与不含此节点比较、双向跟踪、停止跟踪、清除跟踪、圆形、矩形、多边形、曲线、渐变、转换为曲线、人物轮廓、物体轮廓、点选主体、椭圆轮廓、矩形轮廓、人脸轮廓、轮廓跟随画面、反转轮廓、移除轮廓、重新制作轮廓、配光 · 红 +、配光 · 红 −、配光 · 绿 +、配光 · 绿 −、配光 · 蓝 +、配光 · 蓝 −、配光 · 全部 +、配光 · 全部 −、交换红和绿、交换绿和蓝、交换红和蓝、拾取白点、拾取灰点、拾取黑点、自动调色、应用建议曝光、匹配参考、波及更改、按差值波及更改、按百分比波及更改、附加节点到其他片段、存为风格、存储为 LUT、存储为对数监看 LUT、存储 CDL、导入 CDL、加入分组、移出分组、合并分组到片段、添加特效、添加窗口。

## 音频

| 键 | 命令 | 标识 |
|---|---|---|
| `⌃⌘R` | 录音 | `audio.record` |
| `⌃⇧M` | 静音监听 | `audio.monitorMute` |

没有默认键：归一化、分析响度、重置响度测量、添加总线、录音准备、插件窗口。

## 显示、页面与面板

| 键 | 命令 | 标识 |
|---|---|---|
| `⌘W` | 关闭标签 | `tab.close` |
| `⌘F` | 查找 | `find.open` |
| `⇧G` | 下一张参考静帧 | `still.next` |
| `⌥G` | 上一张参考静帧 | `still.prev` |
| `Z` | 适合窗口 | `view.fit` |
| `⇧Z` | 缩放到对象 | `view.subject` |
| `⌥Z` | 实际大小 | `view.actual` |
| `⌘=` | 放大 | `view.zoomIn` |
| `⌘-` | 缩小 | `view.zoomOut` |
| `` ` `` | 最大化面板 | `view.maximize` |
| `C` | 比较 | `viewer.compare` |
| `⇧C` | 切换划像样式 | `viewer.wipe` |
| `⌥C` | 多画面 | `viewer.tiles` |
| `⌥⇧C` | 灯箱 | `viewer.lightbox` |
| `P` | 旁路全部 | `viewer.bypass` |
| `H` | 显示键 | `viewer.key` |
| `⌥1` | 安全框 | `viewer.safe` |
| `⌥2` | 参考线 | `viewer.guides` |
| `⌥3` | 伪色 | `viewer.falseColor` |
| `⌥4` | 峰值对焦 | `viewer.peaking` |
| `⌥5` | 斑马纹 | `viewer.zebra` |
| `⌥6` | 色域警告 | `viewer.gamut` |
| `⌥7` | 屏上控件 | `viewer.controls` |
| `⌥8` | 数据 | `viewer.data` |
| `⌥9` | 并排 | `viewer.beside` |
| `⇧⌘F` | 影院模式 | `viewer.cinema` |
| `N` | 吸附 | `toggle.snap` |
| `⇧N` | 链接选择 | `toggle.linked` |
| `⇧S` | 悬停扫视 | `toggle.skim` |
| `⌥⌘P` | 使用代理 | `toggle.proxy` |
| `⇧⌘=` | 增高轨道 | `track.taller` |
| `⇧⌘-` | 降低轨道 | `track.shorter` |
| `⌘1` | 媒体页 | `page.media` |
| `⌘2` | 剪辑页 | `page.edit` |
| `⌘3` | 调色页 | `page.color` |
| `⌘4` | 音频页 | `page.audio` |
| `⌘5` | 交付页 | `page.deliver` |
| `⌘0` | 上一个页面 | `page.last` |
| `⌥⌘1` | 浏览器面板 | `panel.browser` |
| `⌥⌘2` | 检查器面板 | `panel.inspector` |
| `⌥⌘3` | 时间线面板 | `panel.timeline` |
| `⌥⌘4` | 节点面板 | `panel.nodes` |
| `⌥⌘5` | 示波器面板 | `panel.scopes` |
| `⌥⌘6` | 关键帧面板 | `panel.keyframes` |
| `⌥⌘7` | 混音器面板 | `panel.mixer` |
| `⌥⌘8` | 队列面板 | `panel.queue` |
| `⌥⌘9` | 历史面板 | `panel.history` |
| `⌥⌘0` | 重置布局 | `layout.reset` |
| `⌃⌘F` | 全屏窗口 | `window.fullscreen` |
| `⌃⌘2` | 第二显示器窗口 | `window.second` |
| `⌃⌘A` | 智能体 | `agent.panel` |
| `⌥⌘=` | 放大界面 | `ui.larger` |
| `⌥⌘-` | 缩小界面 | `ui.smaller` |
| `⌘K` | 命令面板 | `app.palette` |
| `⌘,` | 设置 | `app.settings` |
| `⌘/` | 快捷键一览 | `app.shortcuts` |

没有默认键：显示静帧、显示方式、显示轨道内容、旁路调色、旁路特效、旁路合成、显示 RGB、显示红色通道、显示绿色通道、显示蓝色通道、显示亮度、显示透明通道、显示饱和度、显示节点输出、限值警告、波形、分量、矢量、直方图、色度图、示波器窗口、写自动化、播放分辨率、跟随、清除缓存、缓存范围、取消缓存范围、原位渲染、恢复原片段、响度面板、电平面板、成片面板、评判剪辑、制作竖版、制作方版、更新各版本、自动智能素材箱、人脸打码、管线、打开时间线、另一显示器上的画面、将设置存为预设、导入设置、导出设置、恢复默认设置、语言、帮助、诊断、日志文件、通知、关于 Pounce。

## 项目、媒体与渲染

| 键 | 命令 | 标识 |
|---|---|---|
| `⌘N` | 新建项目 | `project.new` |
| `⌘O` | 打开项目 | `project.open` |
| `⌘S` | 存储 | `project.save` |
| `⇧⌘S` | 存储副本 | `project.saveCopy` |
| `⇧⌘,` | 项目设置 | `project.settings` |
| `⇧⌘W` | 关闭项目 | `project.close` |
| `⌘I` | 导入媒体 | `media.import` |
| `⇧⌘N` | 新建素材箱 | `bin.new` |
| `⌥⌘N` | 新建时间线 | `timeline.new` |
| `⌘Z` | 撤销 | `edit.undo` |
| `⇧⌘Z` | 重做 | `edit.redo` |
| `⌥⌘G` | 前往文件夹 | `media.folder` |
| `⌘E` | 快速渲染 | `job.quick` |
| `⌥⌘E` | 加入队列 | `job.add` |
| `⇧⌘↩` | 渲染全部 | `job.renderAll` |
| `⇧⌘E` | 存储当前帧 | `frame.save` |

没有默认键：项目版本、归档项目、作为序列导入、将编号图片合为一个片段、重新链接、试听、转码、生成代理、附加代理、移除代理、拷贝并导入、重建波形、检测场景、评估画质、查找最佳帧、转写语音、区分说话人、存储转写文本、导入校对文本、允许语音识别…、创建子片段、逐帧播放、解除子片段限制、评分、用所选新建时间线、按名称新建时间线、按时间码新建时间线、新建带余量的时间线、时间线设置、导入时间线、存储时间线、导入素材箱、存储素材箱、连续素材带 · 按名称、连续素材带 · 按时间码、连续素材带 · 按机位、连续素材带 · 按时长、导入字幕、存储字幕、导入 LUT、重新链接 LUT、转换 LUT 格式、导入色彩空间、改用资料库的色彩空间、把项目的色彩空间存入资料库、推出、刷新、在访达中显示、渲染、取消渲染、暂停、继续、检查、拷贝日志、移除已完成、存储为渲染预设…、更新渲染预设、渲染预设名称与图标…、移除渲染预设、恢复渲染预设、导入渲染预设…、导出渲染预设…、存储联系表、存储标记处的静帧…、回到此步。
