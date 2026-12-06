//! Settings of a render job (GT-1 Job). Ids and choice order are part of the file format and of MCP: append only. The exporter reads them by
//! id (`pn_engine::export::ExportSettings::from_params`), presets are sets of these values.
use crate::params::ParamDef;
use crate::schemas::{ch, f, int, on, txt, v2};

pub const KINDS: &[&str] = &["movie", "image_sequence", "audio_only", "still", "animation"];
pub const CONTAINERS: &[&str] = &["mp4", "mov", "webm", "mkv", "m3u8", "mxf"];
pub const CODECS: &[&str] = &["h264", "hevc", "hevc10", "hevc42210", "prores422_proxy", "prores422_lt", "prores422", "prores422_hq", "prores4444", "prores4444_xq", "av1", "av1_10", "vp9", "vp9_10", "dnxhr_lb", "dnxhr_sq", "dnxhr_hq", "dnxhr_hqx", "dnxhr_444", "jpeg2000", "htj2k"];
pub const IMAGE_FORMATS: &[&str] = &["png8", "png16", "jpeg", "heic", "tiff8", "tiff16", "exr", "dpx10", "dpx12", "dpx16", "cineon", "j2c", "htj2k"];
pub const RATES: &[&str] = &["timeline", "12", "15", "18", "23.976", "24", "25", "29.97", "30", "47.952", "48", "50", "59.94", "60", "100", "119.88", "120", "12.5", "5", "8", "10"];
pub const AUDIO_CODECS: &[&str] = &["none", "aac", "alac", "pcm16", "pcm24", "pcm32f", "opus"];
pub const RATE_CHANGES: &[&str] = &["time", "frames"];
pub const SAMPLE_RATES: &[&str] = &["44100", "48000", "88200", "96000", "22050", "32000", "176400", "192000"];
/// How a picture of another shape fills the frame that is written.
pub const FITS: &[&str] = &["fit", "fill", "stretch", "inside"];
/// What a render does about media that cannot be decoded.
pub const DAMAGED: &[&str] = &["fail", "conceal"];
pub const RANGES: &[&str] = &["in_out", "all"];
/// What becomes of transparent places.
pub const ALPHAS: &[&str] = &["none", "straight", "premultiplied"];
/// Pictures that move in one file.
pub const ANIMATIONS: &[&str] = &["gif", "apng", "webp", "heics"];
pub const DITHERS: &[&str] = &["diffusion", "ordered", "none"];
/// One file, or one for every clip.
pub const MODES: &[&str] = &["single", "individual"];
/// The mix, every audio track as a stream of its own, or both; the same with buses, and with what tracks are for (`mixing::role`).
pub const STREAMS: &[&str] = &["main", "tracks", "main_and_tracks", "buses", "main_and_buses", "roles", "main_and_roles"];
/// How an MXF file is made: pictures and sound in one (OP1a), or a file for each (OP-Atom).
pub const MXF_PATTERNS: &[&str] = &["op1a", "op_atom"];
/// Bits of a sample of JPEG 2000 (auto: 10 of films, 12 of pictures).
pub const J2K_BITS: &[&str] = &["auto", "8", "10", "12", "16"];
/// A movie as a file, or as a package of files for a cinema (DCP: a folder of track files and their documents).
pub const PACKAGES: &[&str] = &["none", "dcp", "imf", "film5", "mmc"];
/// The DCP of SMPTE (ST 429-2) or of Interop, the package that came before it.
pub const DCP_STANDARDS: &[&str] = &["smpte", "interop"];
/// What a timeline of both eyes writes into a file of one picture a frame (`pn_render::EYES`): the eye that a flat picture shows (of HEVC both, as MV-HEVC),
/// one of them, or both in one picture.
pub const EYES: &[&str] = &["shown", "left", "right", "side_by_side", "top_bottom", "anaglyph"];
/// The containers of ST 429-2 Table 1: 2K or 4K, flat 1.85, scope 2.39, full 1.90.
pub const DCP_FORMATS: &[&str] = &["2k_flat", "2k_scope", "2k_full", "4k_flat", "4k_scope", "4k_full"];
/// ContentKind of ST 429-7 Table 2 (the common ones).
pub const DCP_KINDS: &[&str] = &["feature", "trailer", "short", "teaser", "test", "advertisement", "transitional", "rating", "policy", "psa"];
/// The last two with a loss that is not seen.
pub const EXR: &[&str] = &["zip", "zips", "piz", "rle", "none", "dwaa", "dwab"];
/// How many encoders share a movie; auto: as many as the Mac has.
pub const PARALLEL: &[&str] = &["off", "auto", "2", "4"];
pub const RATE_CONTROLS: &[&str] = &["variable", "constant"];
/// Of H.264; H.265 has the one of its depth.
pub const PROFILES: &[&str] = &["auto", "baseline", "main", "high"];
pub const LEVELS: &[&str] = &["auto", "3.1", "4.0", "4.1", "4.2", "5.0", "5.1", "5.2"];
/// What the display could show that the picture was graded on (HDR10).
pub const MASTERS: &[&str] = &["p3_d65", "bt2020", "bt709"];
/// What is done when the name of a file is taken.
pub const COLLISIONS: &[&str] = &["ask", "number", "replace", "skip"];
pub const PLACES: &[&str] = &["top_left", "top", "top_right", "left", "center", "right", "bottom_left", "bottom", "bottom_right"];

/// Files with the subtitles beside the movie, one per language.
pub const EMBEDS: &[&str] = &["timed_text", "webvtt", "closed_captions"];
/// (the last ones are those of broadcasters and platforms, by the names of the subtitle formats)
pub const SIDECARS: &[&str] = &["none", "srt", "vtt", "ttml", "ass", "scc", "stl", "imsc", "ebutt", "ebuttd", "itt"];

/// Where the dynamic HDR metadata of a movie comes from (`pn_engine::dynamic_hdr::Carry`).
pub const DYNAMIC: &[&str] = &["none", "source", "file", "dv84"];

/// Files with sound alone.
pub const SOUND_FILES: &[&str] = &["wav", "aiff", "m4a", "flac", "mp3"];

pub(crate) static JOB: [ParamDef; 115] = [
    txt("file_name", "File name", "文件名", "file"),
    txt("location", "Location", "存储位置", "file"),
    ch("range", "Render range", "渲染范围", RANGES, 0, "file"),
    ch("kind", "Format", "格式", KINDS, 0, "video"),
    ch("container", "Container", "封装", CONTAINERS, 0, "video"),
    ch("codec", "Codec", "编码", CODECS, 2, "video"),
    ch("image_format", "Image format", "图像格式", IMAGE_FORMATS, 1, "video"),
    v2("size", "Frame size", "画面尺寸", [0., 0.], [0., 16384.], [0., 8192.], "px", "video"),
    ch("fit", "Scaling", "缩放方式", FITS, 0, "video"),
    ch("rate", "Frame rate", "帧率", RATES, 0, "video"),
    f("bitrate_mbps", "Bit rate", "码率", 0., [0., 4000.], [0., 200.], "Mb/s", "video"),
    f("quality", "Quality", "质量", 75., [0., 100.], [0., 100.], "%", "video"),
    txt("color_space", "Output", "输出", "color"),
    txt("target", "Target", "交付版本", "color"),
    on("full_range", "Full range", "全范围", false, "color"),
    on("excursions", "Keep sub-black and super-white", "保留超黑超白", false, "color"),
    f("peak_nits", "Peak luminance", "峰值亮度", 0., [0., 10000.], [0., 4000.], "nits", "color"),
    int("tag_primaries", "Primaries tag", "原色标记", 0., [0., 22.], "color"),
    int("tag_transfer", "Transfer tag", "传递函数标记", 0., [0., 18.], "color"),
    int("tag_matrix", "Matrix tag", "矩阵标记", 0., [0., 14.], "color"),
    on("bypass_grades", "Without grades", "不含调色", false, "color"),
    ch("audio", "Audio codec", "音频编码", AUDIO_CODECS, 1, "audio"),
    int("audio_bitrate_kbps", "Audio bit rate", "音频码率", 320., [32., 640.], "audio"),
    ch("audio_channels", "Channels", "声道", &["mono", "stereo", "5.1", "7.1", "timeline"], 1, "audio"),
    ch("sample_rate", "Sample rate", "采样率", SAMPLE_RATES, 1, "audio"),
    on("loudness_on", "Loudness", "响度", false, "audio"),
    f("loudness_lufs", "Target Loudness", "目标响度", -14., [-60., 0.], [-30., -10.], "LUFS", "audio"),
    f("true_peak", "Ceiling", "上限", -1., [-24., 0.], [-12., 0.], "dBTP", "audio"),
    on("burn_subtitles", "Burn in subtitles", "烧录字幕", true, "burn"),
    on("burn_timecode", "Burn in timecode", "烧录时间码", false, "burn"),
    on("burn_annotations", "Burn in annotations", "烧录画面批注", false, "burn"),
    on("all_intra", "All intra", "全帧内编码", false, "advanced"),
    // 0 = as the codec likes it
    f("gop_secs", "Keyframe interval", "关键帧间隔", 1., [0., 60.], [0., 5.], "s", "advanced"),
    on("b_frames", "B-frames", "B 帧", true, "advanced"),
    on("timecode_track", "Timecode track", "时间码轨道", true, "advanced"),
    on("faststart", "Index at the start", "索引前置", true, "advanced"),
    on("use_proxies", "Use proxies", "使用代理", false, "advanced"),
    txt("title", "Title", "标题", "advanced"),
    // one "key=value" per line
    txt("metadata", "Metadata", "元数据", "advanced"),
    ch("damaged", "Damaged pictures", "损坏画面", DAMAGED, 0, "advanced"),
    on("embed_subtitles", "Subtitle tracks in the file", "内嵌字幕轨道", false, "burn"),
    ch("sidecar", "Subtitle files", "字幕文件", SIDECARS, 0, "burn"),
    ch("alpha", "Alpha", "Alpha 通道", ALPHAS, 0, "video"),
    ch("animation", "Animation", "动图格式", ANIMATIONS, 0, "video"),
    int("loops", "Loops (0 = for ever)", "循环次数（0 = 无限）", 0., [0., 65535.], "video"),
    int("colors", "Colours", "颜色数", 256., [2., 256.], "video"),
    ch("dither", "Dithering", "抖动", DITHERS, 0, "video"),
    ch("mode", "Files", "文件", MODES, 0, "file"),
    int("handles", "Handles", "余量帧数", 0., [0., 1000.], "file"),
    on("source_size", "Size and rate of the source", "源尺寸与帧率", false, "file"),
    ch("audio_tracks", "Audio streams", "音频流", STREAMS, 0, "audio"),
    // texts with words in braces (`pn_engine::burnin::TOKENS`)
    txt("burn_top_left", "Text top left", "左上文字", "burn"),
    txt("burn_top", "Text top", "顶部文字", "burn"),
    txt("burn_top_right", "Text top right", "右上文字", "burn"),
    txt("burn_bottom_left", "Text bottom left", "左下文字", "burn"),
    txt("burn_bottom", "Text bottom", "底部文字", "burn"),
    txt("burn_bottom_right", "Text bottom right", "右下文字", "burn"),
    f("burn_size", "Text size", "文字大小", 34., [8., 400.], [12., 80.], "pt@1080", "burn"),
    // a text, or the path of a picture
    txt("watermark", "Watermark", "水印", "burn"),
    ch("watermark_position", "Watermark position", "水印位置", PLACES, 8, "burn"),
    f("watermark_size", "Watermark size", "水印大小", 12., [1., 100.], [2., 50.], "%", "burn"),
    f("watermark_opacity", "Watermark opacity", "水印不透明度", 60., [0., 100.], [0., 100.], "%", "burn"),
    on("chapters", "Chapters", "章节", false, "advanced"),
    txt("cover", "Cover picture", "封面图片", "advanced"),
    // HDR10; 0 = measured, or that of the display the output is made for
    f("max_cll", "MaxCLL", "最高内容亮度 MaxCLL", 0., [0., 10000.], [0., 4000.], "nits", "color"),
    f("max_fall", "MaxFALL", "最高帧均亮度 MaxFALL", 0., [0., 10000.], [0., 1000.], "nits", "color"),
    f("master_max", "Mastering peak", "母版显示峰值", 0., [0., 10000.], [0., 4000.], "nits", "color"),
    f("master_min", "Mastering black", "母版显示黑位", 0., [0., 5.], [0., 0.1], "nits", "color"),
    ch("master_display", "Mastering display", "母版显示原色", MASTERS, 0, "color"),
    ch("collision", "When the name is taken", "重名时", COLLISIONS, 0, "file"),
    on("use_kept", "Use render cache", "使用渲染缓存", false, "advanced"),
    on("without_watermark", "Without the timeline's watermark", "不含时间线水印", false, "burn"),
    ch("audio_file", "Sound file", "声音文件", SOUND_FILES, 0, "audio"),
    // "" = the main output, "track:12", "bus:5"
    txt("audio_of", "Sound of", "声音来自", "audio"),
    // "" = all that show, "track:12"
    txt("burn_track", "Subtitles to burn in", "烧录哪条字幕", "burn"),
    ch("embed_as", "Subtitle tracks as", "字幕轨道格式", EMBEDS, 0, "burn"),
    // clips and groups that have a version of this name are rendered with it
    txt("grade_version", "Grade version", "调色版本", "color"),
    // "dialogue, music": clips of these roles alone; "" = all
    txt("roles", "Only roles", "仅角色", "advanced"),
    // "zh, Narration=en": of the main output, and of streams by their names
    txt("audio_languages", "Languages of audio streams", "音频流语言", "audio"),
    // what the project and its clips say (`burns`), where the job has nothing of its own
    on("burn_project", "Burn-ins of the project", "烧录项目叠加信息", false, "burn"),
    // variable: an average where a bit rate is said, else the same quality everywhere
    ch("rate_control", "Rate control", "码率控制", RATE_CONTROLS, 0, "advanced"),
    ch("profile", "Profile", "编码档次", PROFILES, 0, "advanced"),
    ch("level", "Level", "编码级别", LEVELS, 0, "advanced"),
    // width of a pixel over its height; 0 = that of the timeline
    f("pixel_aspect", "Pixel aspect", "像素宽高比", 0., [0., 4.], [0., 2.], "×", "video"),
    on("best_quality", "Highest quality", "最高质量", false, "advanced"),
    ch("exr_compression", "OpenEXR compression", "OpenEXR 压缩", EXR, 0, "video"),
    on("exr_float", "OpenEXR of 32 bits", "OpenEXR 32 位浮点", false, "video"),
    ch("parallel", "Encoders at once", "并行编码器", PARALLEL, 0, "advanced"),
    // an average bit rate is shared out among the pictures by what a first pass finds
    on("two_passes", "Two passes", "两遍编码", false, "advanced"),
    // "" = the picture, "node:12/1": the key of that node as a black and white picture
    txt("matte_of", "Matte of a node", "输出节点的遮罩", "color"),
    // the file that is there keeps everything but the pictures of the range, which come in from this one of its own on
    on("patch", "Patch the file that is there", "局部替换现有文件", false, "advanced"),
    int("patch_at", "First picture that is replaced", "从第几帧起替换", 0., [0., 100_000_000.], "advanced"),
    // pictures that nothing has changed are taken from their recording as they are
    on("passthrough", "Copy what is untouched", "直通未改动的画面", false, "advanced"),
    // "notify, upload": names of hooks of the Mac that renders, between commas (what they do is never in a project)
    txt("hooks", "Hooks", "触发动作", "file"),
    // what is said of every picture of HEVC for displays that map its light (SMPTE ST 2094-40, HDR Vivid): of the sources, or of a file
    ch("dynamic_hdr", "Dynamic HDR metadata", "动态 HDR 元数据", DYNAMIC, 0, "color"),
    // a .json file of ST 2094-40 or an .xml file of HDR Vivid, from the first frame of the range on
    txt("dynamic_hdr_file", "Dynamic metadata file", "动态元数据文件", "color"),
    ch("mxf_pattern", "MXF operational pattern", "MXF 操作模式", MXF_PATTERNS, 0, "advanced"),
    // a package for cinemas: what it is, its picture, what it holds, reels, the font of its subtitles, the package that it supplements
    ch("package", "Package", "封装", PACKAGES, 0, "file"),
    ch("dcp_standard", "DCP standard", "DCP 标准", DCP_STANDARDS, 0, "file"),
    ch("dcp_format", "DCP picture", "DCP 画面", DCP_FORMATS, 0, "file"),
    ch("content_kind", "Content kind", "内容类型", DCP_KINDS, 0, "file"),
    int("reel_minutes", "Reel length (minutes)", "卷长（分钟）", 0., [0., 60.], "file"),
    txt("subtitle_font", "Subtitle font", "字幕字体", "file"),
    txt("base_package", "Supplement to", "补充于", "file"),
    // where the rate is that of the timeline, 0.1 % faster or slower: as long as the timeline, or every frame once with its sound
    ch("rate_change", "At another rate", "改变帧率时", RATE_CHANGES, 0, "video"),
    // packages for stores: the IMF master that they are made of, and what a person has from the store
    txt("master_package", "Master", "母版", "file"),
    txt("store_provider", "Provider (from the store)", "提供方简称（商店分配）", "file"),
    txt("store_title", "Film number (from the store)", "影片编号（商店分配）", "file"),
    on("store_textless", "No burnt-in text", "画面无烧录文字", true, "file"),
    // JPEG 2000 and HTJ2K, as a film in MXF or as pictures
    ch("j2k_bits", "JPEG 2000 depth", "JPEG 2000 位深", J2K_BITS, 0, "advanced"),
    // LUTs, fonts, colour spaces, OpenColorIO configurations and networks that are not on this Mac: something else stands in for them and that is said, or nothing is rendered
    on("refuse_missing", "Stop if something is missing", "缺少内容时停止", false, "advanced"),
    // the movie says what an AI did to it (C2PA); the name that the person wants in it, or none
    on("credentials", "Content credentials", "内容凭证", false, "advanced"),
    txt("credentials_name", "Name in the credentials", "凭证中的署名", "advanced"),
    // a DCP that opens with a key delivery message alone
    on("encrypt", "Encrypted", "加密", false, "file"),
    // of a timeline of both eyes; side by side and above each other: each eye in half of the frame
    ch("eyes", "Both eyes", "双眼画面", EYES, 0, "video"),
];
