//! Why a file of the colour layer (a LUT, a CDL, a CLF) or a colour space of one's own is refused, in the words and the language of the interface.
//! (What stands at the beginning of a line is said of anything: `said::take` finds it behind every context, so a line begins with words of its own.)
use crate::said::Line;

pub(crate) const REFUSED: &[Line] = &[
    // ACES Metadata Files (grade op=amf_export, op=amf_import)
    ("{} shows no recording: an ACES Metadata File is of one", "The clip shows no recording: an ACES Metadata File is of one", "片段没有录制的素材：ACES 元数据文件针对素材"),
    ("this is no ACES metadata file: it begins with {}", "It is no ACES Metadata File", "不是 ACES 元数据文件"),
    ("the file has no pipeline", "The ACES Metadata File says nothing of a picture", "ACES 元数据文件没有说明任何画面"),
    ("in the AMF a correction has no {}", "A correction of the file has no {0}", "文件中的校正缺少 {0}"),
    ("in the AMF {} has to be three numbers, not '{}'", "{0} of a correction has to be three numbers", "校正的 {0} 须为三个数"),
    ("in the AMF {} has to be {} {}, not '{}'", "A number of {0} of a correction is out of range", "校正的 {0} 有数值超出范围"),
    ("in the AMF Saturation has to be a number of at least 0", "The saturation of a correction has to be a number of at least 0", "校正的饱和度须为不小于 0 的数"),
    ("Dolby Vision 8.4 is HLG with metadata of its own, and this render is not HLG: choose the output Rec.2100 HLG", "Dolby Vision 8.4 needs the output Rec.2100 HLG", "杜比视界 8.4 需要 Rec.2100 HLG 输出"),
    // a colour chart as a display shows it (grade op=chart display)
    ("clip:{} is not shown by the rendering of Pounce: {}", "This clip is not shown by the rendering of Pounce: use Match colour chart", "此片段不是由 Pounce 的渲染显示的：请使用“匹配色卡”"),
    ("a look is a cube of ACEScct", "This table is no look of ACES", "此表不是 ACES 风格"),
    ("Dolby Vision 8.4 is H.265 of 10 bits", "Dolby Vision 8.4 needs the codec H.265 10-bit", "杜比视界 8.4 需要 H.265 10 位编码"),
    // dynamic HDR metadata (color_manage op=hdr10plus, op=hdrvivid; renders that carry it)
    ("metadata of ST 2094-40 is made from pictures only by tools of adopters", "Making metadata of ST 2094-40 from pictures needs an agreement of its holder that Pounce does not have: what a file or a source has is carried", "由画面生成 ST 2094-40 元数据需要其持有方的协议，Pounce 没有：只传递文件或素材已有的元数据"),
    ("metadata of HDR Vivid is made from pictures under the patents", "Making metadata of HDR Vivid from pictures needs patents and a certification that Pounce does not have: what a file or a source has is carried", "由画面生成 HDR Vivid 元数据需要 Pounce 所没有的专利与认证：只传递文件或素材已有的元数据"),
    ("{}: metadata of ST 2094-40 is a .json file, of HDR Vivid an .xml file", "Metadata of ST 2094-40 is a .json file, of HDR Vivid an .xml file", "ST 2094-40 元数据是 .json 文件，HDR Vivid 元数据是 .xml 文件"),
    ("{} is of {}, and this render is {}: choose an output of PQ{}", "{0} is of {1}, and this render is {2}: choose an output of PQ{3}", "{0} 只用于 {1}，本次渲染为 {2}：请选择 PQ{3} 输出"),
    ("dynamic HDR metadata is carried by pictures of H.265 in one .mov or .mp4 movie", "Dynamic HDR metadata is carried by H.265 in one .mov or .mp4 movie", "动态 HDR 元数据只能由单个 .mov 或 .mp4 影片中的 H.265 画面携带"),
    ("dynamic_hdr=file needs dynamic_hdr_file", "Choose the file of the dynamic metadata", "请选择动态元数据文件"),
    ("reads a medium or a file: media or path, not both", "Read a medium or a file, not both", "读取素材或文件，不能两者兼有"),
    ("media is media:<id>, not '{}'", "A medium is media:<id>, not {0}", "素材应写作 media:<id>，而不是 {0}"),
    ("there is no media:{}; media_get lists them", "There is no media item {0}", "没有媒体 {0}"),
    ("which metadata: path (a movie, or a .{} file of it) or media", "Choose a movie, a .{0} file or a medium", "请选择影片、.{0} 文件或素材"),
    ("{} is a file of {}, not of {}", "{0} is a file of {1}, not of {2}", "{0} 是 {1} 的文件，不是 {2} 的"),
    ("the JSON file has every frame: {} of {} frames have metadata of {}", "The JSON file has every frame: only {0} of {1} frames have metadata of {2}", "JSON 文件包含每一帧：{1} 帧中只有 {0} 帧有 {2} 元数据"),
    ("metadata of {} is written as a .{} file", "Metadata of {0} is written as a .{1} file", "{0} 元数据写为 .{1} 文件"),
    ("dynamic metadata is read of HEVC; the pictures of this file are {}", "Dynamic metadata is read of H.265; this file is {0}", "动态元数据只从 H.265 读取；此文件为 {0}"),
    ("no pictures in the file", "There are no pictures in the file", "文件中没有画面"),
    ("a frame without its sample", "A frame of the file is damaged", "文件中有一帧已损坏"),
    ("not of SMPTE ST 2094-40 (country 0xB5, provider 0x003C, 0x0001, application 4)", "It is not metadata of ST 2094-40", "不是 ST 2094-40 元数据"),
    ("not of HDR Vivid (country 0x26, terminal_provide_code 0x0004)", "It is not metadata of HDR Vivid", "不是 HDR Vivid 元数据"),
    ("system_start_code {}: T/UWA 005.1-2022 has the fields of 0x01", "This version of HDR Vivid ({0}) is carried, not read", "此版本的 HDR Vivid（{0}）只传递，不读取"),
    ("the metadata ends before its last field", "The metadata is cut short", "元数据不完整"),
    ("an access unit whose lengths do not add up", "A picture of the movie is damaged", "影片中有一帧画面已损坏"),
    ("<{}>: not a file of the dynamic metadata of HDR Vivid", "It is no file of the dynamic metadata of HDR Vivid", "不是 HDR Vivid 动态元数据文件"),
    ("frames from {}: a frame is said twice", "The file says a frame twice, from frame {0} on", "文件从第 {0} 帧起有重复的帧"),
    ("frames from {}: no <dynamic_metadata>", "The frames from {0} on have no metadata", "从第 {0} 帧起没有元数据"),
    ("frames from {}", "The metadata of the frames from {0} on cannot be read", "无法读取第 {0} 帧起的元数据"),
    ("frames {} to {} of {}", "Frames {0} to {1} lie beyond the {2} frames of the file", "第 {0} 至 {1} 帧超出文件的 {2} 帧"),
    ("{} frames", "The file has too many frames: {0}", "文件帧数过多：{0}"),
    ("<{}> has no {}", "<{0}> has no {1}", "<{0}> 缺少 {1}"),
    ("a gain of colour saturation \"{}\"", "A gain of colour saturation cannot be read: {0}", "无法读取饱和度增益：{0}"),
    ("{} is {}: it has {} bits, at most {}", "{0} is {1}: it has {2} bits, at most {3}", "{0} 为 {1}：它只有 {2} 位，最大 {3}"),
    ("a grid of {} × {} has {} values", "A grid of the metadata has the wrong number of values", "元数据中的网格数值个数不对"),
    ("num_windows is 0", "The metadata has no window", "元数据没有窗口"),
    ("{} windows: 1 to 3", "{0} windows: 1 to 3", "{0} 个窗口：应为 1 到 3"),
    ("every window but the first has an ellipse, and every one light and a tone", "A window of the metadata is incomplete", "元数据中的窗口不完整"),
    ("{} percentiles: at most 15", "{0} percentiles: at most 15", "{0} 个百分位：最多 15"),
    ("{} anchors: at most 15", "{0} anchors: at most 15", "{0} 个锚点：最多 15"),
    ("the JSON file holds one window, this frame has {}", "The JSON file holds one window, this frame has {0}", "JSON 文件只容纳一个窗口，此帧有 {0} 个"),
    ("{} windows; the JSON file has no places of windows, so it holds one", "The JSON file holds one window, not {0}", "JSON 文件只容纳一个窗口，而不是 {0} 个"),
    ("SceneInfo[{}]: {}", "Frame {0} of the JSON file: {1}", "JSON 文件第 {0} 帧：{1}"),
    ("MaxScl has three values", "MaxScl has three values", "MaxScl 应有三个值"),
    ("DistributionIndex and DistributionValues are not as many", "DistributionIndex and DistributionValues are not as many", "DistributionIndex 与 DistributionValues 个数不同"),
    ("a percentage above 127", "A percentage is above 127", "百分比超过 127"),
    ("a tool has a name", "A tool has a name", "工具需要名称"),
    ("not JSON", "It is not JSON", "不是 JSON"),
    ("no SceneInfo: not a file of ST 2094-40 metadata", "It is no file of ST 2094-40 metadata", "不是 ST 2094-40 元数据文件"),
    ("{} is not a whole number", "{0} is not a whole number", "{0} 不是整数"),
    ("system_start_code {}: the fields of 0x01 are written", "Only version 1 of HDR Vivid is written", "只写入 HDR Vivid 版本 1"),
    ("terminal_provide_oriented_code {}: 0x0005 to 0x0008", "The version of HDR Vivid is 1 to 4", "HDR Vivid 版本应为 1 到 4"),
    ("{} sets of tone mapping: one or two", "{0} sets of tone mapping: one or two", "{0} 组色调映射：应为一或两组"),
    ("{} intervals of the cubic spline: one or two", "{0} intervals of the cubic spline: one or two", "{0} 段三次样条：应为一或两段"),
    ("3Spline_TH_enable_MB is there in modes 0 and 2 alone", "3Spline_TH_enable_MB is there in modes 0 and 2 alone", "3Spline_TH_enable_MB 只用于模式 0 和 2"),
    ("{} gains of colour saturation: at most 7", "{0} gains of colour saturation: at most 7", "{0} 个饱和度增益：最多 7 个"),
    // any LUT
    ("LUT file too large", "The file is too large for a LUT: up to 256 MB can be read", "文件太大：LUT 文件最大 256 MB"),
    ("unsupported LUT format .{}", "Files .{0} cannot be read as a LUT", "不支持 .{0} 格式的 LUT"),
    ("LUT files are written as .cube and .clf, not as .{}", "A LUT is written as .cube or .clf, not as .{0}", "LUT 可写为 .cube 或 .clf，不支持 .{0}"),
    ("too many LUT entries", "The LUT has too many entries", "LUT 条目过多"),
    ("unsupported LUT size: 1D tables have 2 to 65536 entries, 3D tables 2 to 256 per side", "A 1D table has 2 to 65536 entries, a 3D table 2 to 256 a side", "1D 表应有 2 到 65536 个条目，3D 表每边 2 到 256 个"),
    ("LUT is truncated: {} of {} entries are missing", "The LUT is cut short: {0} of {1} entries are missing", "LUT 不完整：{1} 个条目中缺少 {0} 个"),
    ("LUT is truncated: {} of {} entries", "The LUT is cut short: it has {0} of {1} entries", "LUT 不完整：{1} 个条目中只有 {0} 个"),
    ("the LUT is empty", "The LUT is empty", "LUT 是空的"),
    ("line {}: expected 3 numbers", "Line {0} must hold 3 numbers", "第 {0} 行应有 3 个数值"),
    ("line {}: expected 3 or 4 numbers", "Line {0} must hold 3 or 4 numbers", "第 {0} 行应有 3 或 4 个数值"),
    ("line {}: bad {}", "Line {0}: the value of {1} cannot be read", "第 {0} 行：无法读取 {1} 的值"),
    ("line {}: '{}' is not understood", "Line {0} is not understood: {1}", "无法理解第 {0} 行：{1}"),
    ("the {} says {} is the largest value but holds {}", "The largest value is said to be {1}, and the table holds {2}", "标明的最大值为 {1}，表中却有 {2}"),
    ("the table holds {} entries, no cube", "The table has {0} entries: that is no cube", "表中有 {0} 个条目，不是立方表"),
    ("the .{} holds {} entries, {} a side are {}", "The table has {1} entries: {2} a side are {3}", "表中有 {1} 个条目，每边 {2} 个应为 {3} 个"),
    // .cube
    ("not a .cube LUT (no LUT_1D_SIZE / LUT_3D_SIZE)", "It is no .cube LUT: it does not say its size", "不是 .cube LUT：没有标明大小"),
    ("DOMAIN_MAX must exceed DOMAIN_MIN", "DOMAIN_MAX must be above DOMAIN_MIN", "DOMAIN_MAX 必须大于 DOMAIN_MIN"),
    ("the end of {} must exceed its start", "The end of {0} must be above its start", "{0} 的终点必须大于起点"),
    // .3dl, .spi3d, .spi1d
    ("bad .3dl table ({} rows)", "The table of the .3dl cannot be read: {0} rows are no cube", "无法读取 .3dl 的表：{0} 行不是立方表"),
    ("a .3dl holds at most 16-bit values", "The values of a .3dl have at most 16 bits", ".3dl 的数值最多 16 位"),
    ("bad .spi3d size", "The size of the .spi3d cannot be read: 2 to 256 a side", "无法读取 .spi3d 的大小：每边应为 2 到 256"),
    ("bad .spi1d: the end of From must exceed its start", "The end of From must be above its start", "From 的终点必须大于起点"),
    ("bad .spi1d: {} entries", "A .spi1d has 2 to 65536 entries, not {0}", ".spi1d 应有 2 到 65536 个条目，现有 {0} 个"),
    // Pandora, Panasonic
    ("only 3D tables are read: {}", "Only 3D tables can be read", "只能读取 3D 表"),
    ("only format lut is read: {}", "Only the format lut can be read", "只能读取 lut 格式"),
    ("the file says {} entries and holds {}", "{0} entries are said to be in it, and it has {1}", "标明有 {0} 个条目，实际有 {1} 个"),
    ("the file does not say how many values there are (out)", "The file does not say how many values there are (out)", "文件没有标明数值的数量（out）"),
    ("a .vlt holds values from 0 to 4095", "The values of a .vlt are 0 to 4095", ".vlt 的数值为 0 到 4095"),
    // CDL
    ("line {}: {} is '{}', it has to be three numbers", "Line {0} must hold three numbers, not {2}", "第 {0} 行应为三个数值，而不是 {2}"),
    ("line {}: Saturation{} is '{}', it has to be a number of at least 0", "Line {0}: the saturation is a number of at least 0, not {2}", "第 {0} 行：饱和度应不小于 0，而不是 {2}"),
    ("line {}: {} is '{}', it has to be above {}", "Line {0}: the numbers must be above {3}, not {2}", "第 {0} 行：数值应大于 {3}，而不是 {2}"),
    ("line {}: {} is '{}', it has to be at least {}", "Line {0}: the numbers must be at least {3}, not {2}", "第 {0} 行：数值应不小于 {3}，而不是 {2}"),
    ("line {}: {} is '{}', it has to be {} {}", "Line {0}: {2} is out of range", "第 {0} 行：{2} 超出范围"),
    ("no ColorCorrection found", "The file holds no colour correction", "文件中没有色彩校正"),
    // CLF
    ("not a CLF file: no ProcessList", "It is no CLF file: it has no list of processes", "不是 CLF 文件：没有处理列表"),
    ("the ProcessList is empty", "The list of processes is empty", "处理列表是空的"),
    ("a process '{}' is not read", "The process {0} cannot be read", "无法读取处理 {0}"),
    ("a comment in it does not end", "A comment in the file does not end", "文件中有未结束的注释"),
    ("an element ends that has not begun: {}", "An element ends that has not begun: {0}", "元素没有开始就结束了：{0}"),
    ("a tag in it does not end", "A tag in the file does not end", "文件中有未结束的标签"),
    ("a tag in it has no name", "A tag in the file has no name", "文件中有没有名称的标签"),
    ("the value of {} has no quotes", "The value of {0} has no quotes", "{0} 的值没有引号"),
    ("the value of {} does not end", "The value of {0} does not end", "{0} 的值没有结束"),
    ("the element {} does not end", "The element {0} does not end", "元素 {0} 没有结束"),
    ("the element {} is empty", "The element {0} is empty", "元素 {0} 是空的"),
    ("the value of {} is no number: {}", "The value of {0} is no number: {1}", "{0} 的值不是数值：{1}"),
    ("the list holds '{}', which is no number", "The list holds {0}, which is no number", "列表中的 {0} 不是数值"),
    ("the value of {} is {}: 8i, 10i, 12i, 16i, 16f and 32f are known", "{0} is {1}: 8i, 10i, 12i, 16i, 16f and 32f can be read", "{0} 为 {1}：只能读取 8i、10i、12i、16i、16f 和 32f"),
    ("the process {} has no Array", "{0} has no array", "{0} 没有数组"),
    ("the Array of {} has no dim", "The array of {0} does not say its size", "{0} 的数组没有标明大小"),
    ("a camera Log needs linSideBreak", "A camera log needs linSideBreak", "摄影机 Log 需要 linSideBreak"),
    ("the style {} needs an exponent", "The style {0} needs an exponent", "样式 {0} 需要指数"),
    ("the exponent {} and the offset {} of {} make no curve", "The exponent {0} and the offset {1} make no curve", "指数 {0} 和偏移 {1} 构不成曲线"),
    ("the style '{}' of {} is not known", "The style {0} of {1} is not known", "不支持 {1} 的样式 {0}"),
    ("Range: maxInValue must exceed minInValue", "The end of the range must be above its start", "范围的终点必须大于起点"),
    ("Matrix: dim {} with {} numbers: 3 3 and 3 4 are known", "A matrix has 3 x 3 or 3 x 4 numbers, not {1}", "矩阵应为 3 x 3 或 3 x 4 个数值，现有 {1} 个"),
    ("LUT1D: dim {} with {} numbers", "The 1D table has {1} numbers: that is not its size", "1D 表有 {1} 个数值，与其大小不符"),
    ("LUT1D: {} entries: 2 to 65536 are read", "A 1D table has 2 to 65536 entries, not {0}", "1D 表应有 2 到 65536 个条目，现有 {0} 个"),
    ("LUT1D rawHalfs is not read", "A 1D table of raw half floats cannot be read", "无法读取 rawHalfs 的 1D 表"),
    ("LUT1D over half floats has 65536 entries, not {}", "A 1D table over half floats has 65536 entries, not {0}", "按半精度浮点索引的 1D 表应有 65536 个条目，现有 {0} 个"),
    ("LUT3D: dim {}: the same size three times, and 3", "A 3D table has the same size in all three directions", "3D 表的三个方向大小应相同"),
    ("LUT3D: {} numbers for {} a side", "The 3D table has {0} numbers: that is not {1} a side", "3D 表有 {0} 个数值，与每边 {1} 个不符"),
    ("ASC_CDL {} is three numbers", "{0} of the CDL is three numbers", "CDL 的 {0} 应为三个数值"),
    ("an ASC_CDL with a 0 cannot be turned round", "A CDL with a 0 cannot be turned round", "含有 0 的 CDL 无法反转"),
    // colour spaces of one's own
    ("a number of the curve is not finite", "A number of the curve is none", "曲线中有无效的数值"),
    ("gamma {} is out of range: 0.1 to 10", "The gamma is 0.1 to 10, not {0}", "Gamma 应为 0.1 到 10，而不是 {0}"),
    ("offset {} is out of range: 0 to 1", "The offset is 0 to 1, not {0}", "偏移应为 0 到 1，而不是 {0}"),
    ("the line of the curve has a slope above 0 and ends at a cut of 0 to 1", "The line of the curve has a slope above 0 and ends between 0 and 1", "曲线的直线段斜率应大于 0，并在 0 到 1 之间结束"),
    ("the curve jumps at its cut by {}: the line and the power do not meet at {}", "The curve jumps by {0} at {1}: the line and the power do not meet", "曲线在 {1} 处跳变 {0}：直线与幂函数不相接"),
    ("the curve jumps at its cut by {}: the line and the logarithm do not meet at {}", "The curve jumps by {0} at {1}: the line and the logarithm do not meet", "曲线在 {1} 处跳变 {0}：直线与对数不相接"),
    ("a, c and e of the curve are above 0: it rises", "a, c and e of the curve must be above 0", "曲线的 a、c、e 必须大于 0"),
    ("there is no logarithm at the cut: a * cut + b is {}", "There is no logarithm at the cut: a x cut + b is {0}", "切点处没有对数：a x cut + b 为 {0}"),
    ("the curve has {} at code 1", "The curve gives {0} at white", "曲线在白点处为 {0}"),
    ("the curve does not rise at code {}", "The curve does not rise at {0}", "曲线在 {0} 处没有上升"),
    ("the curve does not go back to where it came from: code {} becomes {}", "The curve cannot be turned round: {0} becomes {1}", "曲线无法反转：{0} 变为 {1}"),
    ("'{}' is no id: 2 to 40 small letters, digits and dashes, a letter first", "{0} cannot be an identifier: 2 to 40 small letters, digits and dashes, a letter first", "{0} 不能作为标识：2 到 40 个小写字母、数字或短横线，以字母开头"),
    ("'{}' means something else", "The identifier {0} means something else", "标识 {0} 另有含义"),
    ("'{}' is a space that Pounce has", "Pounce has a colour space {0} already", "Pounce 已有色彩空间 {0}"),
    ("a space has a name of up to 80 characters", "A colour space has a name of up to 80 characters", "色彩空间名称最多 80 个字符"),
    ("the chromaticity of {} is none: x {} y {}", "x {1} y {2} is no chromaticity", "x {1} y {2} 不是有效的色度坐标"),
    ("the chromaticity of {} has y 0: it is no light", "A chromaticity with y 0 is no light", "y 为 0 的色度坐标不是光"),
    ("the white point ({}, {}) is no white", "The white point {0}, {1} is no white", "白点 {0}, {1} 不是白色"),
    ("the three primaries lie on a line", "The three primaries lie on a line", "三个原色在一条直线上"),
    ("the white point ({}, {}) is not inside of the triangle of the primaries", "The white point {0}, {1} is not between the primaries", "白点 {0}, {1} 不在三原色的三角形内"),
    ("these primaries and this white make no space", "These primaries and this white make no colour space", "这些原色和白点构不成色彩空间"),
    ("cameras clip at a scene light of 0.18 to 1000 (clip)", "A camera clips at a scene light of 0.18 to 1000", "摄影机的截止亮度应为 0.18 到 1000"),
    ("more than {} colour spaces of one's own were seen since Pounce was started: start it again", "More than {0} colour spaces of your own were used since Pounce was started: start it again", "Pounce 启动后已用过超过 {0} 个自定义色彩空间，请重新启动"),
    ("the LUT {} is no curve: a 1D LUT with 16 entries or more", "{0} is no curve: choose a 1D LUT with 16 entries or more", "{0} 不是曲线，请选择至少 16 个条目的 1D LUT"),
    ("the LUT {} is no curve: its three channels differ", "{0} is no curve: its three channels differ", "{0} 不是曲线：三个通道不同"),
    ("to_linear does not rise", "The LUT to linear light does not rise", "转换到线性光的 LUT 没有上升"),
    ("no curve", "The LUT is no curve that can be computed", "该 LUT 不是可计算的曲线"),
    ("the curve of to_linear is none that Pounce can compute (a power, a line and a power, a line and a logarithm): the nearest one is {} away", "The LUT is no curve that can be computed: the nearest one is {0} away", "该 LUT 不是可计算的曲线：最接近的相差 {0}"),
    ("the two LUTs do not go back and forth: light {} becomes code {}, which is light {}", "The two LUTs do not undo each other: light {0} comes back as {2}", "两个 LUT 不能互相还原：亮度 {0} 变回 {2}"),
    // sizing
    ("a still has no time: its sizing has no keyframes", "A still has no keyframes", "静帧没有关键帧"),
    ("sizing: an object of {} is expected, not {}", "That is no sizing", "不是可用的尺寸设置"),
    ("a clip has two: position, zoom, rotation {}", "A clip has two sizings: choose Edit or Input", "片段有两种尺寸：请选择剪辑或输入"),
    ("sizing is of nodes, timelines and stills", "Nodes, timelines and stills are sized", "节点、时间线和静帧才有尺寸"),
    ("sizing has {}, blanking (of a timeline) and key_moves (of a node), not '{}'", "Sizing has no {1}", "尺寸没有 {1}"),
    ("there is no sizing preset '{}' of your own", "There is no preset {0} of your own", "没有自己的预设 {0}"),
    ("there is no sizing preset '{}'. Presets: {}", "There is no preset {0}", "没有预设 {0}"),
    ("there is a sizing preset '{}' already: overwrite replaces it", "There is a preset {0} already", "已有预设 {0}"),
    ("place: '{}' is none. Places: {}", "There is no place {0}", "没有位置 {0}"),
    ("{} sizing is of {}", "That has no sizing of this place", "它没有这种尺寸"),
    ("'{}' comes with Pounce and stays", "{0} comes with Pounce and stays", "{0} 是自带预设，不能移除"),
    ("a preset needs a name", "A preset needs a name", "预设需要名称"),
    ("a preset is of one object", "Choose one object for a preset", "预设只能来自一个对象"),
    ("nothing is sized there: there is nothing to keep", "Nothing is sized here", "这里没有尺寸设置"),
    ("'{}' is blanking alone, which is of the timeline: place=output", "{0} is blanking alone: that is of the output", "{0} 只有遮幅，适用于输出"),
    ("{} is of the picture inside of its own frame, and {} has none of its own{}", "An adjustment clip has no picture of its own: size the clips below", "调整片段没有自己的画面：请设置下方片段的尺寸"),
    ("at: {} is in none of its clips", "None of its clips is at this time", "它的片段都不在这个时间"),
    ("{} is of the mask of an outline; window:{} is a shape{}", "That is of outlines: a shape has its softness", "此参数适用于轮廓，形状请用柔化"),
    ("{} is of the keyframes of {}, and {} has none{}", "It has no such keyframes yet", "还没有这种关键帧"),
    // mattes
    ("'{}' is no media item: matte \"media:7\"", "That is not in the media pool", "它不在媒体池中"),
    ("a matte lies on the picture of a clip: nodes of a timeline and of groups have none", "Nodes of clips have mattes, not those of a timeline or a group", "只有片段的节点可用外部遮罩，时间线和分组的节点不行"),
    ("'{}' (media:{}) has no picture", "{0} has no picture", "{0} 没有画面"),
    ("kind=matte needs media: the picture or clip of the pool that is the key (or media_set values.mattes attaches one to the recording)", "Choose a picture for the matte", "请选择作为遮罩的画面"),
    ("node {} is no corrector: connect the key of a matte node to it", "Correctors have mattes: connect the key of a matte node", "校正节点才有遮罩：请连接遮罩节点的键"),
    ("media is of kind=matte", "A matte has its own kind of node", "遮罩有专门的节点"),
    // the key as the transparency
    ("node {} is no corrector: it has no key", "This node has no key", "这个节点没有键控"),
    ("the transparency is that of a clip: a timeline and a group have none", "Only a clip has a transparency, not a timeline or a group", "只有片段才有透明度，时间线和分组没有"),
    ("clip:{} has no grade", "The clip has no grade", "片段没有调色"),
    ("clip:{} has no node {}", "The grade has no such node", "调色中没有这个节点"),
    ("none of the nodes of clip:{} has a key{}", "No node of the clip has a key", "片段中没有带键控的节点"),
    ("none of the nodes of clip:{} is its transparency", "No key is the transparency of the clip", "没有键用作片段的透明度"),
    // charts
    ("clip:{} shows no recording: a chart is solved on the light of a camera", "A colour chart is matched on footage", "只能在拍摄素材上匹配色卡"),
    ("at: that is not in clip:{}", "That time is not in the clip", "这个时间不在片段内"),
    ("no {} is found in the picture of clip:{}{}", "No colour chart is found in the picture: go to a frame that shows it large", "画面中找不到色卡，请移到色卡够大的一帧"),
    ("the patches say nothing: they are all alike there", "The patches are all alike", "色块全都一样"),
    ("what lies there is not this chart{}", "What lies there is not this chart", "该处不是这种色卡"),
    // keys of curves and outlines
    ("at is of points: values have keyframes of their own {}", "Values have keyframes of their own", "数值有自己的关键帧"),
    ("window:{} has no points of its own: window_convert makes a curve of it", "The window has no points: convert it to a curve", "此窗口没有点：请先转换为曲线"),
    ("window:{} has no points: center, size and rotation have keyframes of their own{}", "The window has no points: convert it to a curve", "此窗口没有点：请先转换为曲线"),
    ("an outline has at least three corners, a curve two points with their handles", "An outline has at least three corners, a curve two points", "多边形至少三个角，曲线至少两个点"),
    ("{} is no number: a key holds what is there at that moment {}", "The key holds what is there: it takes no number", "关键帧记录当时的形状，不接受数值"),
    ("shapes are of nodes and of windows", "Nodes and windows have shapes", "只有节点和窗口有形状"),
    ("nothing is set in the node: there is nothing that a keyframe would hold", "Nothing is set in the node", "节点中没有任何设置"),
    ("there are {} shapes already", "There are too many shapes already", "形状数量已达上限"),
    // warps
    ("points[{}]: [from, from, to, to] takes a colour to another{}", "That is no point of a warp", "不是可用的扭曲点"),
    ("points[{}]: hue 0 to 1 and saturation 0 to 1", "Hue and saturation lie between 0 and 1", "色相和饱和度范围为 0 到 1"),
    ("points[{}]: chroma -1 to 1 and lightness 0 to 1.5", "Chroma lies between -1 and 1, lightness between 0 and 1.5", "色度范围为 -1 到 1，亮度范围为 0 到 1.5"),
    ("node {} is no corrector: colours are warped by correctors", "Colours are warped by correctors", "只有校正节点可以扭曲颜色"),
    ("a warp has at most {} points and pins of one plane, this would be {}", "A plane has at most {0} points and pins", "一个平面最多 {0} 个点"),
    // tracks and outlines
    ("window:{} is an outline: it follows its subject by itself", "An outline follows its subject by itself", "轮廓会自动跟随主体"),
    ("{} feature(s) are left in the region: leave fewer out, or add some", "Too few features are left: leave fewer out", "剩余的特征点太少：请少排除一些"),
    ("leave_out: {}", "That is no place to leave out", "不是可排除的位置"),
    ("frame_mode needs center [x, y], factor or angle{}", "Nothing is moved in this frame", "当前帧没有任何改动"),
    ("text: say what is to be found{}", "Say what is to be found: person, dog, car", "请输入要查找的内容：人、狗、汽车"),
    ("nothing stands out from the background in the frame {}", "Nothing stands out from the background in this frame", "此帧没有从背景中突出的物体"),
    ("nothing in the frame {} is called '{}'; what stands there is called {}; point=[x, y] picks one whatever it is called", "Nothing here is called {1}. Here are: {2}", "这里没有“{1}”。画面中有：{2}"),
    ("window:{} belongs to several clips: strokes are painted over the pictures of one{}", "The window belongs to several clips: paint in the grade of one", "此窗口属于多个片段：请在单个片段的调色中涂抹"),
    ("window:{} is no outline: its shape is changed with {}", "Only outlines are painted over", "只有轮廓可以涂抹"),
    ("points: at most {} of one stroke", "The stroke is too long", "笔触过长"),
    ("window:{} has {} strokes already: paint_clear takes them away", "There are too many strokes: clear them first", "笔触过多：请先清除"),
    ("window:{} has no strokes{}", "Nothing was painted over this mask", "此遮罩没有笔触"),
    ("the words of the classifier: {}", "The classifier of the system cannot be asked", "无法使用系统的识别功能"),
    // a matte that is rendered
    ("matte_of: {} is no address; use none or a node (node:<clip>/<node>)", "That is no node", "它不是节点"),
    ("matte_of is the key of one node through the whole range{}", "A matte is one file: choose a single clip instead of one for every clip", "遮罩为单个文件：请不要逐片段输出"),
];

#[cfg(test)]
mod tests {
    use crate::said;
    use pn_base::{Context, Result};
    use pn_color::{Lut, cdl};
    use pn_ui::i18n::{Lang, set_thread_lang};

    /// ui-l10n, "every error": files that a person brings along and that are wrong, read as the program reads them, with what it says around the cause: why, in both
    /// languages. (That no sentence lacks its words, `refusals_deep` reads off the sources.)
    #[test]
    fn refusals_of_colour_files_have_words() {
        crate::strings::register();
        let dir = std::env::temp_dir().join(format!("pn-refusals-colour-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lut = |name: &str, text: &str| -> Result<()> {
            let f = dir.join(name);
            std::fs::write(&f, text)?;
            Lut::load(&f).map(drop).with_context(|| format!("{} cannot be used as a LUT", f.display()))
        };
        let grade = |_: &str, text: &str| cdl::parse(text).map(drop);
        let clf = |t: &str| format!("<ProcessList id=\"a\" compCLFversion=\"3\">{t}</ProcessList>");
        let clf = [
            clf("<Nope/>"),
            clf("<Log style=\"strange\"/>"),
            clf("<Matrix inBitDepth=\"32f\" outBitDepth=\"32f\"><Array dim=\"2 2\">1 0 0 1</Array></Matrix>"),
            clf("<Matrix inBitDepth=\"9i\" outBitDepth=\"32f\"><Array dim=\"3 3\">1 0 0 0 1 0 0 0 1</Array></Matrix>"),
            clf("<Matrix inBitDepth=\"32f\" outBitDepth=\"32f\"><Array dim=\"3 3\">1 0 0 0 eins 0 0 0 1</Array></Matrix>"),
            clf("<Matrix inBitDepth=\"32f\" outBitDepth=\"32f\"/>"),
            "<ProcessList id=\"a\"><Log".into(),
            clf("<Log style=\"log2\">"),
        ];
        let cc = |t: &str| format!("<ColorCorrection id=\"A001\">\n<SOPNode>{t}</SOPNode></ColorCorrection>");
        let cc = [cc("<Slope>1 1</Slope>"), cc("<Slope>1 -1 1</Slope>"), cc("<Power>1 0 1</Power>"), cc("<Saturation>-1</Saturation>"), "<x/>".to_string()];
        type Read<'a> = &'a dyn Fn(&str, &str) -> Result<()>;
        let cases: [(Read, &str, &str, &str, &str); 25] = [
            (&lut, "a.cube", "LUT_3D_SIZE 2\n0 0 0\n", "The LUT is cut short: it has 1 of 8 entries", "LUT 不完整：8 个条目中只有 1 个"),
            (&lut, "b.cube", "LUT_1D_SIZE 2\n0 0 0\n1 1\n", "Line 3 must hold 3 numbers", "第 3 行应有 3 个数值"),
            (&lut, "c.cube", "LUT_3D_SIZE two\n", "Line 1: the value of LUT_3D_SIZE cannot be read", "第 1 行：无法读取 LUT_3D_SIZE 的值"),
            (&lut, "d.cube", "hello\n", "It is no .cube LUT: it does not say its size", "不是 .cube LUT：没有标明大小"),
            (&lut, "e.cube", "LUT_1D_SIZE 2\nDOMAIN_MIN 1 1 1\nDOMAIN_MAX 0 0 0\n0 0 0\n1 1 1\n", "DOMAIN_MAX must be above DOMAIN_MIN", "DOMAIN_MAX 必须大于 DOMAIN_MIN"),
            (&lut, "f.cube", "LUT_3D_SIZE 999\n", "A 1D table has 2 to 65536 entries, a 3D table 2 to 256 a side", "1D 表应有 2 到 65536 个条目，3D 表每边 2 到 256 个"),
            (&lut, "g.txt", "x", "Files .txt cannot be read as a LUT", "不支持 .txt 格式的 LUT"),
            (&lut, "h.3dl", "0 0 0\n1 1 1\n2 2 2\n", "The table of the .3dl cannot be read: 3 rows are no cube", "无法读取 .3dl 的表：3 行不是立方表"),
            (&lut, "i.spi3d", "SPILUT 1.0\n3 3\n2 2 2\n0 0 0 0 0 0\n", "The LUT is cut short: 7 of 8 entries are missing", "LUT 不完整：8 个条目中缺少 7 个"),
            (&lut, "j.spi1d", "From 1 0\n{\n0\n1\n}\n", "The end of From must be above its start", "From 的终点必须大于起点"),
            (&lut, "k.vlt", "LUT_3D_SIZE 2\n0 0 0\n", "The table has 1 entries: 2 a side are 8", "表中有 1 个条目，每边 2 个应为 8 个"),
            (&lut, "l.mga", "channel 1d\n", "Only 3D tables can be read", "只能读取 3D 表"),
            (&lut, "m.clf", &clf[0], "The process Nope cannot be read", "无法读取处理 Nope"),
            (&lut, "n.clf", &clf[1], "The style strange of Log is not known", "不支持 Log 的样式 strange"),
            (&lut, "o.clf", &clf[2], "A matrix has 3 x 3 or 3 x 4 numbers, not 4", "矩阵应为 3 x 3 或 3 x 4 个数值，现有 4 个"),
            (&lut, "p.clf", &clf[3], "Matrix inBitDepth is 9i: 8i, 10i, 12i, 16i, 16f and 32f can be read", "Matrix inBitDepth 为 9i：只能读取 8i、10i、12i、16i、16f 和 32f"),
            (&lut, "q.clf", &clf[4], "The list holds eins, which is no number", "列表中的 eins 不是数值"),
            (&lut, "r.clf", &clf[5], "Matrix has no array", "Matrix 没有数组"),
            (&lut, "s.clf", &clf[6], "The element ProcessList does not end", "元素 ProcessList 没有结束"),
            (&lut, "t.clf", &clf[7], "The element Log does not end", "元素 Log 没有结束"),
            (&grade, "u.cc", &cc[0], "Line 2 must hold three numbers, not 1 1", "第 2 行应为三个数值，而不是 1 1"),
            (&grade, "v.cc", &cc[1], "Line 2: the numbers must be at least 0, not 1 -1 1", "第 2 行：数值应不小于 0，而不是 1 -1 1"),
            (&grade, "w.cc", &cc[2], "Line 2: the numbers must be above 0, not 1 0 1", "第 2 行：数值应大于 0，而不是 1 0 1"),
            (&grade, "x.cc", &cc[3], "Line 2: the saturation is a number of at least 0, not -1", "第 2 行：饱和度应不小于 0，而不是 -1"),
            (&grade, "y.cc", &cc[4], "The file holds no colour correction", "文件中没有色彩校正"),
        ];
        let mut bad = vec![];
        for (read, name, text, en, zh) in cases {
            let e = format!("{:#}", read(name, text).expect_err(name));
            for (lang, want) in [(Lang::En, en), (Lang::Zh, zh)] {
                set_thread_lang(Some(lang));
                let got = said::error(&e);
                set_thread_lang(None);
                if got.as_deref() != Some(want) {
                    bad.push(format!("{name}: {e}: says {got:?}, not {want}"))
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}
