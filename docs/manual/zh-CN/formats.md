# 格式与相机

[English](../formats.md) · [目录](index.md)

Pounce 不绑定任何一种尺寸或帧率。下面的表说明能读、能写并经过测试的内容；详细列表是 [FORMATS.md](../../FORMATS.md)。

相机和格式的名称是其所有者的商标，只说明兼容什么。Pounce 与这些厂商没有关联。

## 各相机的实际情况

有五个来源优先。其中四个**还没有检查过原机素材**：Nikon Zf、Sony A7R V、DJI Osmo Pocket 4、DJI Mini 4 Pro。Pounce 对这些文件的了解来自公开文档、开源实现，以及相近机型的素材（其中有 Sony ILCE-7M3、DJI Neo 2、Mavic 3 Pro）。测试用的是编码、尺寸、帧率和元数据相同的生成素材。Apple ProRes 用 Apple 自己的软件写出的文件测试；iPhone 的素材没有逐个检查过。

所以请先看你的相机的第一个片段：检查器里的“输入色彩空间”写明识别成什么、依据是什么、有多大把握。不对就在那里设定，再用摄影机规则对所有片段生效。

| 相机 | 模式 | 识别 |
|---|---|---|
| Nikon Zf | 4K 到 60、FHD 到 120；H.265 10 位与 8 位、H.264 | N-Log（推断，把握 0.6）、HLG、SDR |
| Sony A7R V | 8K 到 25、4K 到 60、FHD 到 120；H.265 与 H.264，4:2:0 与 4:2:2，全帧内 | S-Log3、S-Log2、HLG、S-Cinetone |
| DJI Osmo Pocket 4 | 4K 到 60，120 与 240 为慢动作，FHD，竖拍；H.265 10 位 | D-Log、HDR、普通 |
| DJI Mini 4 Pro | 4K 到 60 与 100、FHD 到 200、竖拍 2.7K；H.265、H.264 | D-Log M（近似）、HLG、普通 |
| iPhone 及其他 ProRes 相机 | 1080p 到 4K 120；ProRes 与 H.265 | Apple Log、Apple Log 2、HLG、杜比视界 8.4（基础层）、可变帧率 |

DJI 的低分辨率副本（LRF）和其他相机放在旁边的副本，画面帧一致时会找到并用作代理。分段的录制（GoPro 分段、DJI 的 4 GB 分段、AVCHD、P2）是一个媒体。厂商对录制格式有名称的（XAVC S、XAVC Intra、XDCAM HD422、XF-AVC、AVC-Intra 等），检查器会显示。

相机竖着、倒着或镜像录制的素材按原意显示，尺寸也是那样。媒体的“旋转”在此基础上再转（见[媒体](media.md)）。

## 读取

| | |
|---|---|
| H.264 | 8 位 4:2:0，10 位 4:2:0 与 4:2:2；隔行也可，包括 AVC-Intra 50、100、200，XAVC Intra 与 Long，XF-AVC。隔行的 10 位和 4:2:2 由 Pounce 在处理器上解码：播放不流畅时请生成代理 |
| H.265 | 8 与 10 位 4:2:0，10 位 4:2:2 与 4:4:4，Alpha；12 位用软件解码 |
| ProRes | 全部类型，含 Alpha |
| ProRes RAW、RAW HQ | 由 Pounce 显影，可调曝光、色温、色调、高光；用生成文件测量过，还没有用真实素材。装有 macOS 的 RAW 处理器（相机厂商的媒体扩展）时，可在检查器的 **RAW 显影方式** 中改用它；还没有用装好的处理器试过 |
| AV1、VP9 | 8、10、12 位，4:0:0 到 4:4:4；芯片能解就用芯片，否则用处理器 |
| CinemaDNG | 写明帧率或时间码的序列，8 到 16 位，无压缩或无损压缩，带卷号；由 Pounce 显影，设置与 ProRes RAW 相同；其他传感器和有损的由 macOS 显影；用生成文件测量过，还没有用真实素材 |
| MPEG-4 Simple Profile、Motion JPEG | 8 位 |
| MPEG-2 | 4:2:0 与 4:2:2：XDCAM 与 XDCAM HD422、HDV、节目流与传输流 |
| DV | DV、DVCPRO、DVCPRO 50；DVCPRO HD 需系统有解码器 |
| 无压缩 | MOV：v210、2vuy、yuvs。AVI：v210、UYVY、YUY2、I420、YV12、RGB（1 到 32 位）|
| DNxHD、DNxHR | 4:2:2、4:4:4 与 RGB，8 到 12 位，由 Pounce 解码，含 Alpha（写在行内的 Alpha 只用生成的文件试过） |
| 无损 | FFV1（MKV、MOV、AVI；8 到 16 位）、QuickTime Animation（1 到 32 位，灰度，带透明）与 MXF 里的 DNxUncompressed（8 到 16 位的 Y'CbCr；8 到 16 位、半精度浮点与浮点的 RGB；带 Alpha；只用生成的文件试过；不读取的打包方式在打开文件时说明）由 Pounce 解码；TGA；每个采样保持原样 |
| Photo-JPEG | 由 macOS 解码 |
| CineForm | 10 位 4:2:2（隔行也可），12 位 RGB 与 RGBA，在 MOV 和 AVI 里，由 Pounce 解码；播放为 `1/2` 时按一半尺寸解码；用生成的文件和 GoPro 的示例片段试过，还没有用相机录制的素材 |
| JPEG 2000、HTJ2K | 在 MXF 里（包括 DCP 和 IMF 的画面文件），以及码流文件（`.j2c`、`.j2k`、`.jph`、`.jhc`、`.jp2`）：RGB、YCbCr 4:4:4、4:2:2 与 4:2:0、数字影院的 X'Y'Z'（色彩空间为 DCDM X'Y'Z'，SMPTE ST 428-1，与其他输入一样转换），8 到 16 位，无损与有损，由 Pounce 解码；播放为 `1/2` 时按一半尺寸解码 |
| 照片与图像 | JPEG、PNG、TIFF、HEIC、EXR、DPX（8 到 16 位）、Cineon，相机 RAW（NEF、ARW、DNG 及 macOS 能显影的其他格式），PSD 与 PSB、SVG、PDF |
| 序列 | 编号的图片，作为静帧或一个片段；最多十个缺号会写明 |
| 动画 | GIF、APNG、WebP；Lottie（`.json`、`.lottie`），带透明，文字与颜色可在检查器中更改；不绘制的内容见[剪辑详解](editing.md#lottie-动画) |
| 声音 | AAC、USAC（xHE-AAC）、PCM 16 位到 32 位浮点、µ-law、A-law、ALAC、MP3、FLAC、Opus、Vorbis、AC-3、E-AC-3；可在影片、Ogg、CAF 里，或单独成文件；8 到 192 kHz，单声道到 7.1 |
| 封装 | MOV、MP4、M4V、MXF（OP1a、OP-Atom）、MKV、WebM、Ogg、MTS、M2TS、AVI、WAV、BWF、RF64、AIFF、CAF |
| 隔行 | 50i 与 59.94i，可选反交错方式；能找出下拉 |
| 三维内容（合成） | FBX 7.0 及以后、OBJ 及 MTL、PLY、glTF 与 GLB、USD（usda、usdc、usdz）、Alembic（Ogawa）；见[合成](compositions.md) |

芯片不能解码时，AV1 和 VP9 很占处理器：4K60 的 VP9 无法实时播放，请做代理。`pounce call app_info '{"topic":"media_extensions"}'` 写明本机每种编码由什么解码。

## 写出

见[交付](deliver.md)的“能写什么”。

## 尺寸与帧率

- 时间线每边 16 到 16384 像素，高清到 8K，竖屏、方形、变形宽银幕（片段和时间线的像素宽高比）。
- 时间线最高每秒 120 帧；源测试到 240。23.976、29.97 等分数帧率是精确的。可变帧率按时间跟随，从不靠数帧。
- 一条时间线可以有各种帧率的源；每个片段选最近帧、帧混合或光流。

什么能实时播放取决于机器。在 M4 Pro 的 Mac 上，带调色的 4K60 播放流畅；8K60 不行，长 GOP 的 8K 跳转需要四分之一到半秒。请用代理（生成代理），或降低播放分辨率（顶栏的 `1/1`）。

## 不支持

| 内容 | 原因 |
|---|---|
| Blackmagic RAW | 需要厂商的解码器，Pounce 和 macOS 都没有 |
| Nikon N-RAW（NEV）与 R3D NE | 同上。请用相机的 H.265、ProRes 或 N-Log 录制 |
| RED R3D | 同上 |
| ARRIRAW、Canon Cinema RAW Light、X-OCN、VariCam RAW、Phantom Cine | 需要厂商的解码器，Pounce 没有。请用 ProRes 或相机的 Log 录制 |
| DNxHR 4:2:0、Motion JPEG B、AVI 里的 RLE | 还没做；打开时会写明 |
| CineForm RAW 与 3D | 还没做 |
| DVCPRO HD | Pounce 没有解码器；Apple 的专业视频格式或系统媒体扩展可能提供 |
| 带 B 帧、四分之一像素运动或 MPEG 量化的 MPEG-4（DivX、Xvid） | 没有解码器；打开时拒绝并说明原因 |
| VP8 | 还没做 |
| DTS 音频 | 没有解码器；请转换为 WAV 或 FLAC |
| Affinity 文档 | 请在其中导出为 PSD（保留图层）、PDF、SVG 或 TIFF |
| Premiere Pro、DaVinci Resolve、Final Cut Pro、Media Composer 及其他剪辑软件的项目 | “导入时间线”会说明应在其中导出什么（FCPXML、AAF、OpenTimelineIO、XML 或 EDL）。见[交付](deliver.md)的“其他软件” |
| 加密的剪映、CapCut 草稿 | 请在原软件中导出字幕（SRT）和成片 |
| 把深度 OpenEXR 作为片段 | 还没做；[合成](compositions.md)可以读取 |
| 使用 Macintosh 标准颜色、文件只写明而未携带颜色表的 2、4 或 8 位 QuickTime Animation | 还没做；打开时会写明 |
| HLS（.m3u8）作为素材、MXF 里的 CinemaDNG | 还没做 |
| 加密或受保护的媒体 | 还没做 |

macOS 的媒体扩展如果能解码其中某种编码，装好并打开后也许可用；RAW 格式没有试过。哪个媒体扩展读取、解码和显影一个文件，显示在检查器的“文件”下（**读取方式**、**解码方式**、**RAW 处理器**）。

Pounce 读不了的素材，请先用厂商自己的程序转成 ProRes。

下一章：[排查问题与已知限制](troubleshooting.md)。
