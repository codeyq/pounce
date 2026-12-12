<p align="center"><a href="README.md">English</a> · <b>简体中文</b></p>

# Pounce

**AI 来剪，你来微调，每一步都能回放。**

Pounce 是 macOS 上的 AI 原生剪辑软件，剪辑、调色、音频、照片都在一个软件里。你说要什么，AI 直接在项目里动手，你接着改。

![剪辑页侧边的助手，刚剪掉一段采访里的停顿](docs/images/assistant-zh.jpg)

## 怎么用

1. **说出来。** 在窗口侧边告诉助手要做什么，或者从 Claude Code、Claude Desktop、Cursor、Codex 连进来。
2. **自己微调。** AI 做的和你手动做的是同一种编辑：剪辑点、节点、关键帧、音量都能接着改；它为一句话做的所有事，可以一步撤销。
3. **回放。** 一步一步看点哪里、改了什么，顺便学会这个软件。

可以这样说：

> 把这段采访里的停顿剪掉，加上字幕
>
> 按第一个镜头的颜色，把后面的镜头配齐
>
> 再做一个竖屏版，人物保持在画面中间
>
> 检查一遍成片：有没有过曝、黑帧，响度对不对

![调色页的回放：箭头画出蒙版拖到哪里，旁边的卡片说明怎么做](docs/images/replay-zh.jpg)

## 亮点

- **整个软件 AI 都能用。** 窗口里做的事都由命令完成，人、脚本和 AI 用的是同一套。
- **AI 看得见自己的成果。** 它能取画面、看示波器和响度，做完自己检查。
- **回放，跟着做。** AI 做过的事在窗口里用副本重演，可以停在某一步自己做一遍。
- **指哪问哪。** 按住 `⌥⌘` 点窗口里的任何东西：卡片说明这是什么、怎么用，也可以当场问助手，或让它来做。
- **你说了算。** 替换或删除文件之前会先问你；编辑可以先试运行，也可以撤销；成片可以写明 AI 做了什么（内容凭证）。
- **素材留在你的 Mac 上。** 助手只收到它要看的文字和单张画面，收不到你的录像。
- **专业的底子。** Rust 和 Metal 写成，4K60 10 位播放，相机 Log、ACES、HDR、DCP、IMF。界面有英语、中文、日语、韩语、西班牙语、法语和德语。

![指着两个镜头，标上①②，在卡片里说“把①调成②的颜色”](docs/images/point-zh.jpg)

助手通过你自己安装的 Claude Code 运行，用量算在你自己的 Claude 订阅里：[怎么设置](docs/manual/zh-CN/assistant.md)。不用助手，Pounce 一样能用。

## 安装

需要 macOS 15 以上、Apple 芯片的 Mac，没有 Intel 版。

1. 从 [Releases](https://github.com/codeyq/pounce/releases) 下载 `Pounce-<版本>-macos-arm64.zip`。发布的都是预览版，没有整体过项目的发布检查。
2. 想核对的话：`shasum -a 256 -c Pounce-<版本>-macos-arm64.zip.sha256`
3. 解压，把 Pounce.app 拖进“应用程序”。
4. 打开。第一次 macOS 会拦住（临时签名，没有公证）：关掉提示，到“系统设置”的“隐私与安全性”，在 Pounce 那一行点“仍要打开”。只对你信得过的副本这样做。
5. 先退出正在运行的旧版本。重要的项目先另存一份：旧版本打开新文件时，不认识的字段按默认显示。

要卸载，删掉 Pounce.app。设置、资料库和缓存在 `~/Library/Application Support/Pounce` 和设置里写明的缓存文件夹，手册列出了每一处位置。

![剪辑页：素材池、查看器、检查器和时间线](docs/images/edit-zh.jpg)

**状态：开发中，还没到 1.0。** 计划里有 707 项功能，按剪辑师的使用频率排序。633 项完成，44 项做了一部分。另有 26 项需要他人的授权、封闭格式或硬件，提供的是替代做法，比如导出文件交给对方。按使用频率加权，完成 94.0%。“完成”是说定义里的每一句都有一条测试，它不成立时测试会失败；做了一部分的功能可能可用，但不作保证。发布的都是预览版，没有整体过项目的发布检查。按版本的更新见 [CHANGELOG.md](CHANGELOG.md)。

## 能做什么

| 方面 | 内容 |
|---|---|
| 媒体 | 存储卡拷贝与校验（xxHash、MHL）及拷贝预设、识别相机与 Log、规则智能素材箱、共享素材箱、自定义字段、检测镜头、按文字、画面和人物查找、按声音和时间码同步、多机位（包括切换台录制）；仍在写入的文件；录制屏幕和摄像头 |
| 剪辑 | 插入、覆盖、波纹、卷动、滑移、滑动、J/L 切、修剪编辑器、按数值修剪、变速曲线（也能跟着音乐）、卡点放大和抖动、定格介绍、文字在人物后面、抠像与贴纸、文稿成片、章节进度条、希区柯克变焦、录屏推近、无人机飞行数据、音频频谱、比较时间线、无间隙主线、多人共用一个项目、角色、画面批注、转场、标题（中文和日文排版）与模板、HTML 图形、字幕、转写文本、按剧本生成时间线、各轴独立曲线的关键帧、复合片段、稳定、自动重构图 |
| 特效与合成 | 约九十种特效、手绘遮罩、按估算深度的合成焦点与雾气、艺术风格、人脸车牌屏幕打码；由约 230 种节点组成的合成：抠像、绘制、形状、变形、渲染通道、深度图像、光流、Cryptomatte，以及自己编写的节点；OpenFX 插件 |
| 调色 | 相机 Log 的色彩管理、ACES 2.0，或自选 LUT，或都不用；DCTL 文件；节点图、共享节点与复合节点、节点层；一级、对数色轮、HDR 分区、曲线、色彩切片与扭曲、限定器、窗口、人物与物体轮廓、跟踪、镜头匹配、色卡、静帧、调色收藏、尺寸、CDL、示波、广播安全色 |
| 音频 | 混音台和总线，编组与联动，轨道文件夹与叠层，单声道、立体声、5.1、7.1 主输出，监听控制，自动化，均衡、动态、混响、修复、音高校正、按调和声、变声、去人声、识别调性、录音匹配、变形标记、自动闪避，响度测量与规整，声场，补录对白，文字转语音，字幕配音，时间码收发，Audio Unit 与 VST3 插件，静音切除，自带音效，自动配乐 |
| 照片 | 相册与智能相册、星级与标签、照片地图（拍摄地点来自相机、GPX 轨迹或手动设定）、相机 RAW 和其他照片的调整、连拍一起调整、天空、风景与人物及亮度和颜色范围的蒙版、修复与移除、多张合成 HDR、全景、星轨、慢门和去除路人，负片转正，网页相册，降噪、照片成片、立体照片、拼图、九宫格、证件照、抠图、人脸打码、参数边框、自动构图裁切、按预设导出 |
| 交付 | 队列；长视频切成短视频；封面；实况照片；H.264、HEVC、AV1、VP9、ProRes、VC-3、JPEG 2000，MP4、MOV、MXF、WebM、MKV、HLS，DCP 与 IMF 封装包，图像序列（PNG、TIFF、EXR、DPX、Cineon）、动图和声音文件（WAV、AIFF、M4A、FLAC、MP3）；SDR、PQ、HLG；直通未改动的画面、局部替换成片；EDL、FCPXML、OTIO、XML、剪映草稿、套底、视觉特效抽片；写完后核对文件，并检查闪烁 |
| 连接 | 控制设备（MIDI、转轮、控制器、OSC）、链接与 AppleScript、脚本、触发动作、远程智能体；默认全部关闭，由你开启 |

| 调色 | 音频 |
|---|---|
| ![调色页：镜头、查看器、节点、示波、色轮和曲线](docs/images/color-zh.jpg) | ![音频页：时间线、混音台、响度](docs/images/audio-zh.jpg) |

| 照片 | 交付 |
|---|---|
| ![照片页：相册、照片、调整和胶片条](docs/images/photo-zh.jpg) | ![交付页：队列、查看器和时间线](docs/images/deliver-zh.jpg) |

图是程序自己画的（没有开窗口），素材是为测试生成的，图里的文件名、相机和对话都是虚构的。照片是 raw.pixls.us 上以 CC0 发布的相机文件。

## 怎么搭的

```mermaid
flowchart LR
  subgraph callers [谁在用]
    W[窗口]
    C[命令行]
    A[AI，经 MCP]
  end
  R[命令登记表<br/>名字、参数、撤销、中英文]
  W --> R
  C --> R
  A --> R
  R --> E[引擎<br/>项目、撤销历史、队列、缓存]
  E --> M[模型<br/>不可变快照、精确时间]
  E --> D[解码<br/>封装由安全 Rust 解析，画面由 VideoToolbox]
  E --> G[渲染<br/>Metal、半精度浮点、色彩]
  E --> S[音频<br/>混音、时钟、效果]
  D --> G
  G --> V[查看器或文件]
  S --> V
```

一帧画面从文件到屏幕，全程不离开 GPU：

```mermaid
flowchart LR
  F[媒体文件] --> X[解封装<br/>内存安全] --> H[硬件解码] --> T[GPU 纹理<br/>不复制]
  T --> I[输入变换<br/>Log 到线性光] --> N[调色节点和特效] --> O[合成<br/>半精度浮点] --> Y[输出变换<br/>SDR、PQ、HLG] --> P[显示器或编码器]
```

各 crate 只朝一个方向依赖：

```mermaid
flowchart LR
  base --> model & color & gpu
  model --> demux & interchange
  demux & image & formats[avc、dnx、j2k、mxf、dcp 等] --> media
  model & color & gpu --> media
  media --> audio & vision
  vision --> render
  audio & render & interchange --> engine
  audio --> speech
  audio & vision --> story
  engine & speech & story --> commands
  gpu --> ui
  commands & ui --> views
  commands & mcp & views --> pounce
```

`unsafe` 只出现在系统的边界（Metal、VideoToolbox、CoreAudio、AppKit、文字排版、插件），以及调用 AV1 和 VP9 的库。Pounce 自己读取外部文件的代码全部禁用 `unsafe`。

## 相机和格式

优先支持 Nikon Z f、Sony A7R V、DJI Osmo Pocket 4、DJI Mini 4 Pro 和 Apple ProRes。Log 由文件的元数据识别；每个片段可以自选色彩管理、官方 LUT、风格或什么都不用。识别规则和 Log 曲线来自公开资料和自己生成的文件，其中几台相机的真机素材还没有测过。仓库里不含任何厂商的 LUT 或 SDK。把 `.cube` 放进 `~/Library/Application Support/Pounce/LUTs/<厂商>/`，程序会按文件内容核对是不是官方文件。不支持 Nikon N-RAW 和 RED R3D。

格式约定见 [docs/FORMATS.md](docs/FORMATS.md)：每边 16 到 16,384 像素，帧率 12 到 240（时间线到 120）。在一台 Apple M4 Pro 的 MacBook 上测得：4K60 时间线播放没有迟到的帧；带四个调色节点的 4K60 HEVC 10 位导出是实时的 1.5 倍。8K60 能读，但不能实时播放。别的 Mac 没有测。已知的限制见手册的[排障与已知限制](docs/manual/zh-CN/troubleshooting.md)。

## 使用手册

[docs/manual/zh-CN](docs/manual/zh-CN/index.md)（简体中文）和 [docs/manual](docs/manual/index.md)（English）：系统要求和安装、十分钟一部片子、六个页面、媒体、剪辑、特效、合成、调色、声音、照片、交付、连接、AI、命令行、[全部按键](docs/manual/zh-CN/keys.md)、格式和相机、排障和已知限制。没法试的部分（影片编码、录音、设备、插件窗口）依据程序的规格写。

## 给 AI 用

Pounce 自带 [MCP](https://modelcontextprotocol.io) 服务，列出 25 个工具，全部共 138 个。

```sh
claude mcp add pounce -- /Applications/Pounce.app/Contents/MacOS/pounce mcp
```

程序开着时接到正在编辑的项目，否则自己开一个无界面会话。改动可以先试运行（`dry_run`）、一步撤销、原子地批处理，并防止覆盖别人的改动（`expect_rev`）；智能体可以取帧、看示波和测量，自己检查结果。会伤到你文件的动作会被拒绝，或在程序里问你。

## 命令行

```sh
pounce                                   # 打开应用
pounce call timeline_get '{}' -p a.pounce
pounce run -p a.pounce < steps.jsonl     # 每行一个 {"tool": ..., "args": ...}
pounce render -p a.pounce --preset youtube_4k --out a.mp4
pounce tools                             # 全部命令
pounce probe clip.mov                    # 文件里有什么
```

## 构建

需要 macOS 15 以上、Apple Silicon、Xcode 命令行工具和 Rust 稳定版。着色器在运行时编译。

```sh
cargo build --release -p pounce
tools/bundle.sh dist out                 # out/Pounce.app，临时签名
cargo test -p pn-model                   # 按 crate 测试
```

自己编译的可以直接打开。有些测试需要生成的素材和硬件编码器，运行前先读 [docs/DEVELOPING.md](docs/DEVELOPING.md)（英文）。

## 更多

- [docs/manual/zh-CN](docs/manual/zh-CN/index.md)：使用手册
- [docs/PROJECT_FORMAT.md](docs/PROJECT_FORMAT.md)：项目文件格式
- [docs/FORMATS.md](docs/FORMATS.md)：保证支持的素材和交付格式
- [docs/manual/zh-CN/agents.md](docs/manual/zh-CN/agents.md)：MCP 服务，给写客户端的人
- [docs/DEVELOPING.md](docs/DEVELOPING.md)：构建和测试

## 许可

源码可见，MIT 加 Commons Clause：可以使用（包括商业使用）、修改和传播，但不允许出售这个软件本身。以 [LICENSE](LICENSE) 的正文为准。程序用到的第三方库及其许可证列在 [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md)，应用包里也有。其中 DNxHD、DNxHR 解码器（[crates/dnx](crates/dnx/NOTICE.md)）采用 LGPL 2.1 或更新版本。因为限制出售，这不是 OSI 认可的“开源”许可证。

Nikon、Sony、DJI、Apple、ProRes、RED 等名称是各自所有者的商标，这里只用来说明 Pounce 支持什么。Pounce 与它们没有关系。
