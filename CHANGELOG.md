# Changelog / 更新记录

## 0.4.0 (preview) — 2026-12-04

- New: a page for photos: albums, developing camera RAW and other photos, masks, repairs, bursts developed as one, HDR and panoramas out of several photos, noise reduction, export with presets. 新增照片页：相册，相机 RAW 和其他照片的调整，蒙版，修复，连拍一起调整，多张合成 HDR 和全景，降噪，按预设导出。
- New: packages for cinemas and masters (DCP, IMF), MXF with VC-3 and JPEG 2000; reads CineForm, JPEG 2000, FFV1 and files that are still being written; OpenFX and VST3 plug-ins. 新增：影院包和母版（DCP、IMF），VC-3 与 JPEG 2000 的 MXF；能读 CineForm、JPEG 2000、FFV1 和仍在写入的文件；OpenFX 和 VST3 插件。
- New: control surfaces (MIDI, and OSC from programs on this Mac), timecode in and out, ADR, sound fields, recording of the screen and cameras; a gapless storyline, multicam clips of switcher recordings, timelines made after a script, layers of grades, deep compositing; the interface in Japanese, Korean, Spanish, French and German. 新增：控制设备（MIDI，以及本机程序的 OSC）、时间码收发、补录对白、声场、录屏与摄像头录制；无间隙主线，由切换台录制生成的多机位，按剧本生成时间线，调色节点层，深度图像合成；日语、韩语、西班牙语、法语和德语界面。
- Fixed: a delivery with compositions or 3D titles could contain colours or a draft quality from what had been seen in the viewer before (0.3.0 and earlier): films delivered with them should be rendered again. An agent records the microphone only after you have allowed it. 修正：带节点合成或三维标题的成片，可能混进之前在查看器里看过的颜色或草稿画质（0.3.0 及更早版本），这类成片请重新导出；智能体要用麦克风录音，须先经你允许。
- A preview; not notarised by Apple; known limits: [troubleshooting](docs/manual/troubleshooting.md). 预览版；没有经过苹果公证；已知限制见[手册](docs/manual/zh-CN/troubleshooting.md)。

## 0.3.0 (preview) — 2026-12-03

- New: 3D text and 3D scenes with materials, projection and camera tracking; particles; composition, title and transition templates; relight, face retouching, object removal, dust and frame repair, surface tracking; AI frame interpolation and upscaling; expressions, modifiers and Lottie animations. 新增：三维文字和三维场景（材质、投射、摄像机跟踪）；粒子；合成、标题和转场模板；重新打光、人脸精修、物体移除、除尘与换帧、曲面跟踪；AI 补帧和超分辨率；表达式、修饰器和 Lottie 动画。
- Photos are graded and cropped with the same nodes as video, in albums with batch export; 360 video and spatial video of both eyes; several projects open at once; timelines compared and merged, stacked timelines, render in place, a cache manager, grades traced between timelines and trims for several masters. 照片用和视频同一套节点调色、裁剪，有相册和批量导出；360 视频和双眼空间视频；多个工程同时打开；时间线比较与合并、堆叠时间线、原位渲染、缓存管理、跨时间线调色迁移、多母版修整。
- Reads AV1, VP9 and CinemaDNG, Opus, Vorbis, AC-3 and other sound, the depth of Cinematic mode, external mattes and layered images; exports AV1, VP9, WebM and MKV. 能读 AV1、VP9、CinemaDNG，Opus、Vorbis、AC-3 等声音，电影效果模式的景深，外部遮罩和分层图像；能导出 AV1、VP9、WebM、MKV。
- Photoshop documents in grey with a colour profile now follow the tone curve of their profile; a project of before that uses them says so once when it is opened. 带色彩配置的灰度 Photoshop 文档现在按配置的色调曲线显示；用到它们的旧工程打开时会提示一次。
- A preview: 534 of 707 planned functions, not all release checks passed; not notarised by Apple; known limits: [troubleshooting](docs/manual/troubleshooting.md). 预览版：计划的 707 项完成 534 项，没有整体过发布检查；没有公证；已知限制见[手册](docs/manual/zh-CN/troubleshooting.md)。

## 0.2.0 (preview) — 2026-12-02

- New: compositions with a node editor (paint, shapes, warps, generators, Cryptomatte); a trim editor, roles, annotations and an index of the timeline; title shapes, callouts and templates; colour slices, warps, channel nodes, shared nodes; effects by estimated depth and stylised looks; layers, groups, warp markers and matching of sound; patches of finished movies, MP3, conforming and plates. 新增：节点合成（绘制、形状、变形、生成器、Cryptomatte）；修剪编辑器、角色、批注、时间线索引；标题图形、标注和模板；色彩切片与扭曲、通道节点、共享节点；按估算深度的特效和艺术风格；声音的叠层、编组、变形标记和匹配；局部替换成片、MP3、套底、抽片。
- Reads DPX sequences, alpha of DNxHD and DNxHR, and interlaced 10-bit H.264 (AVC-Intra, XAVC; tried on generated files). 能读 DPX 序列、DNxHD 和 DNxHR 的透明通道、10 位隔行 H.264（AVC-Intra、XAVC，只用生成的文件试过）。
- Fixed: two cards copied into one folder could mix up their companion files; stabilising, reframing, tracking and masks were a quarter turn off on recordings that were turned by hand; a loop could stop showing pictures after some minutes. 修正：两张卡拷进同一文件夹时附属文件可能弄混；手动旋转过的素材，稳定、重构图、跟踪和遮罩差 90°；循环播放几分钟后画面可能停住。
- The DNxHD and DNxHR decoder is under the LGPL 2.1 or later; 0.1.0 named another licence by mistake. DNxHD、DNxHR 解码器采用 LGPL 2.1 或更新版本；0.1.0 误写了别的许可。
- A preview: 488 of 707 planned functions, not all release checks passed; not notarised by Apple; known limits: [troubleshooting](docs/manual/troubleshooting.md). 预览版：计划的 707 项完成 488 项，没有整体过发布检查；没有公证；已知限制见[手册](docs/manual/zh-CN/troubleshooting.md)。

## 0.1.0 (preview) — 2026-11-30

First release. macOS 15 or later on Apple silicon. 首个发布，需要 macOS 15 以上、Apple 芯片。

- Edit, colour, sound and deliver up to 4K60; logs of Nikon, Sony, DJI and Apple; an MCP server for AI agents. 剪辑、调色、声音和交付，最高 4K60；Nikon、Sony、DJI、Apple 的 Log；给 AI 的 MCP 接口。
- A preview: 377 of 707 planned functions, not all release checks passed. 预览版：计划的 707 项完成 377 项，没有整体过发布检查。
- Not notarised by Apple: allow it once in System Settings, Privacy & Security. 没有公证：第一次在“系统设置 › 隐私与安全性”里放行。
- Known limits: [troubleshooting](docs/manual/troubleshooting.md). 已知限制见[手册](docs/manual/zh-CN/troubleshooting.md)。
