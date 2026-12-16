//! What came otherwise, or not at all, when a document of another application was read or written (E-3, G-85): the number in a message, the list
//! behind it. `pn_interchange` and `pn_commands` write the sentences, in English; every one of them has Chinese words here (a test reads their source).
use super::words::Said;
use crate::said::{fill, parts, take};
use pn_model::schemas;
use pn_ui::i18n::{Entry, Lang, lang, tr, trf};

pub const STRINGS: &[Entry] = &[
    ("notes.read", "{name}: {n} differences from the file", "{name}：与文件有 {n} 处不同"),
    ("notes.read_one", "{name}: one difference from the file", "{name}：与文件有 1 处不同"),
    ("notes.wrote", "{name}: {n} differences from the timeline", "{name}：与时间线有 {n} 处不同"),
    ("notes.wrote_one", "{name}: one difference from the timeline", "{name}：与时间线有 1 处不同"),
    ("notes.wrote_about", "The timeline itself is unchanged.", "时间线本身没有更改。"),
    ("notes.graded", "{name}: {n} differences from the grade", "{name}：与调色有 {n} 处不同"),
    ("notes.graded_one", "{name}: one difference from the grade", "{name}：与调色有 1 处不同"),
    ("notes.graded_about", "The grade itself is unchanged.", "调色本身没有更改。"),
    ("notes.not_written", "Left out", "未写出"),
    ("notes.read_none", "Nothing was read or written otherwise than it is.", "读取或写出的内容没有不同。"),
    ("notes.read_about", "The file itself is unchanged.", "文件本身没有更改。"),
    ("notes.dropped", "Left out", "未导入"),
    ("notes.approximated", "Approximated", "近似"),
    ("notes.private", "Pounce only", "仅 Pounce"),
    ("notes.assumed", "Assumed", "假定"),
    ("notes.mended", "Repaired", "修正"),
];
/// How `pn_interchange` begins a line, and what it is called here.
const OUTCOMES: &[(&str, &str, &str)] = &[
    ("not carried over: ", "notes.dropped", "warning"),
    ("approximated: ", "notes.approximated", "info"),
    ("only Pounce reads this back: ", "notes.private", "info"),
    ("assumed: ", "notes.assumed", "info"),
    ("repaired: ", "notes.mended", "info"),
];
const WHAT: &[(&str, &str)] = &[
    ("<{}>", "<{0}>"),
    ("<{}> of an event", "事件中的 <{0}>"),
    ("ASS event '{}'", "ASS 事件“{0}”"),
    ("ASS style field '{}'", "ASS 样式字段“{0}”"),
    ("LRC tag '{}'", "LRC 标签“{0}”"),
    ("OTIO object '{}'", "OTIO 对象“{0}”"),
    ("OTIO object {}", "OTIO 对象 {0}"),
    ("Premiere graphics: only their text is read", "Premiere 图形：只读取文字"),
    ("Resolve {} setting '{}'", "Resolve {0} 的设置“{1}”"),
    ("SubRip coordinates", "SubRip 坐标"),
    ("WebVTT regions", "WebVTT 区域"),
    ("\"-->\" in a caption: written as an arrow", "字幕中的“-->”：写成箭头"),
    ("stickers", "贴纸"),
    ("groups of clips", "片段编组"),
    ("media outside of the folder of the draft: not looked for", "草稿文件夹之外的媒体：没有查找"),
    ("a clip shorter than one frame or before the timeline", "不足一帧或在时间线之前的片段"),
    ("a clip starts before the timeline: its head was trimmed", "片段始于时间线之前：已剪去开头"),
    ("a clip whose asset is missing", "找不到素材的片段"),
    ("a clip whose compound media is missing", "找不到复合片段内容的片段"),
    ("a clip whose timeline is missing", "找不到时间线的片段"),
    ("a clip with impossible times", "时间不可能的片段"),
    ("a clip without a usable position", "没有可用位置的片段"),
    ("a clip without a usable range", "没有可用范围的片段"),
    ("a clip without media", "没有媒体的片段"),
    ("a clip without picture and sound", "既无画面又无声音的片段"),
    ("a crop that leaves nothing", "裁切后不剩画面的裁切"),
    ("a disabled transition", "停用的转场"),
    ("a frame rate no timeline can have: the nearest standard rate is used", "时间线不支持的帧率：使用最接近的标准帧率"),
    ("a generator without an effect", "没有效果的生成器"),
    ("a marker without a usable range", "没有可用范围的标记"),
    ("a project without a sequence", "没有序列的项目"),
    ("a search folder cannot be read", "无法读取的搜索文件夹"),
    ("a setting that is not a number", "不是数字的设置"),
    ("a speed ramp of another application: its average speed is used", "其他软件的变速：使用平均速度"),
    ("a speed that is out of range: played at normal speed", "超出范围的速度：以正常速度播放"),
    ("a start before the asset begins counts from its first frame", "早于素材开头的入点：从素材第一帧算起"),
    ("a time effect without a speed", "没有速度的时间效果"),
    ("a timeline contains itself: that clip was removed", "时间线包含自己：已移除该片段"),
    ("a transition after its clip: ends at the clip instead", "转场在片段之后：改为止于片段"),
    ("a transition before its clip: starts at the clip instead", "转场在片段之前：改为始于片段"),
    ("a transition between gaps", "空隙之间的转场"),
    ("a transition longer than its clips: shortened", "比片段长的转场：已缩短"),
    ("a transition shorter than one frame", "不足一帧的转场"),
    ("a transition that is not at a cut", "不在剪切点上的转场"),
    ("a transition without a duration", "没有时长的转场"),
    ("a transition without start and end", "没有起止的转场"),
    ("a truncated block at the end", "末尾不完整的数据块"),
    ("a value that no project can hold", "项目无法容纳的值"),
    ("adjustments of a clip with several pictures: applied to each", "含多个画面的片段的调整：应用于每一个"),
    ("alternatives of an audition", "试演片段的其他选择"),
    ("an FCPXML version that is not 1.8 to 1.14 is read as 1.14", "非 1.8 至 1.14 的 FCPXML 版本：按 1.14 读取"),
    ("an edit between two frames: moved to the nearest frame", "不在帧上的剪辑点：移到最近的帧"),
    ("an effect without its first line comes from the event before it", "缺少第一行的效果：接自前一事件"),
    ("an unknown transition: a dissolve is used", "不认识的转场：使用叠化"),
    ("an unknown transition: the nearest known one is used", "不认识的转场：使用最接近的转场"),
    ("animated caption style '{}'", "带动画的字幕样式“{0}”"),
    ("blend mode '{}'", "混合模式“{0}”"),
    ("blend mode {}", "混合模式 {0}"),
    ("blocks that are not captions", "不是字幕的段落"),
    ("caption alignment: written by place only", "字幕对齐：只按位置写出"),
    ("caption animations other than fades", "淡入淡出以外的字幕动画"),
    ("caption backgrounds: written as a plain box with even padding", "字幕背景：写成边距均匀的方框"),
    ("caption class '{}'", "字幕类“{0}”"),
    ("caption lines counted in lines: placed by height", "按行数定位的字幕：按高度放置"),
    ("caption placement '{}'", "字幕位置“{0}”"),
    ("caption places: written as top or bottom", "字幕位置：写成顶部或底部"),
    ("caption positions: written as one of nine places", "字幕位置：写成九个位置之一"),
    ("caption positions outside of the picture: written at its edge", "画面之外的字幕位置：写在画面边缘"),
    ("caption weights: written as bold or plain", "字幕字重：写成粗体或常规"),
    ("caption shadows: written as an even, hard offset", "字幕阴影：写成均匀的硬偏移"),
    ("caption style 'size' of all captions", "所有字幕的样式“size”"),
    ("caption style '{}'", "字幕样式“{0}”"),
    ("caption times", "字幕时间"),
    ("captions before zero", "零点之前的字幕"),
    ("captions of other tracks", "其他轨道的字幕"),
    ("captions of a hidden track are meant", "按写出隐藏轨道的字幕处理"),
    ("disabled captions", "停用的字幕"),
    ("grades of clips inside compound clips", "复合片段内各片段的调色"),
    ("disabled markers", "停用的标记"),
    ("disabled transitions", "停用的转场"),
    ("transforms of captions", "单条字幕的位置、大小与透明度"),
    ("captions before the timeline", "时间线之前的字幕"),
    ("captions that come later: there is no time to send them before", "稍晚出现的字幕：来不及提前发送"),
    ("captions too short to be sent", "太短而无法发送的字幕"),
    ("codes that are none", "无效的代码"),
    ("letters that closed captions do not have", "隐藏字幕没有的字符"),
    ("letters that the STL table does not have", "STL 字符表没有的字符"),
    ("lines of a caption from the fifth on", "字幕第五行起的各行"),
    ("lines of more than 32 letters: broken", "超过 32 个字符的行：折行"),
    ("lines of more than 36 letters: teletext cuts them", "超过 36 个字符的行：图文电视会截断"),
    ("lines without a time code", "没有时间码的行"),
    ("subtitle tracks from the third on (closed captions hold two)", "第三条起的字幕轨道（隐藏字幕只容纳两条）"),
    ("time codes are those of the timeline", "时间码按时间线的时间码理解"),
    ("times: written in 25 frames a second", "时间：按每秒 25 帧写出"),
    ("captions of several lines: joined", "多行字幕：合并为一行"),
    ("captions that end before they start", "结束早于开始的字幕"),
    ("captions with timecodes that do not exist", "时间码不存在的字幕"),
    ("captions with times that are not times", "时间无效的字幕"),
    ("captions without an end", "没有结束时间的字幕"),
    ("captions that are not shown", "不显示的字幕"),
    ("captions whose region is not there", "所在区域未显示的字幕"),
    ("animation of captions", "字幕的动画"),
    ("upright lines from left to right: they stand from right to left", "从左到右排列的竖排字幕：按从右到左显示"),
    ("captions that are pictures", "图片字幕"),
    ("the colour '{}'", "颜色“{0}”"),
    ("positions of regions that are none", "无效的区域位置"),
    ("captions without a time", "没有时间的字幕"),
    ("text after an empty line belongs to the caption above it", "空行之后的文字归入上一条字幕"),
    ("captions without text", "没有文字的字幕"),
    ("captions without text or length", "没有文字或长度的字幕"),
    ("characters that XML cannot hold", "XML 无法容纳的字符"),
    ("characters that the STL table does not define", "STL 字符表中没有的字符"),
    ("clip markers: they become timeline markers", "片段标记：成为时间线标记"),
    ("colour spaces that are not in the library: the definitions in the file are used", "资料库里没有的色彩空间：使用文件自带的定义"),
    ("colour spaces of which the library has others of the name: those of the file are used", "资料库里同名但不同的色彩空间：使用文件中的"),
    ("colour spaces that are not known here: others stand in for them", "这里未知的色彩空间：由其他空间代替"),
    ("chapters on clips: they are markers", "片段上的章节：成为标记"),
    ("chapters: a title, the name of the marker is left out", "章节：写入标题，标记名称省略"),
    ("chapters: they are written as markers", "章节：写成标记"),
    ("clip markers: they read back as timeline markers", "片段标记：再次读入时成为时间线标记"),
    ("clips of another size without scale: shown at 100 % of their own pixels", "尺寸不同且没有缩放的片段：按自身像素 100 % 显示"),
    ("clips outside of timelines: added as media", "时间线之外的片段：作为媒体加入"),
    ("clips without a file (multiclips, offline effects)", "没有文件的片段（多机位片段、离线效果）"),
    ("color decisions (ASC CDL): import them as CDL", "颜色决定（ASC CDL）：请作为 CDL 导入"),
    ("color decisions that cannot be read", "无法读取的颜色决定"),
    ("column '{}'", "“{0}”列"),
    ("comments before the first event", "第一个事件之前的注释"),
    ("composite mode '{}'", "合成模式“{0}”"),
    ("compositions and expressions that name objects of the project they were made in", "引用了原项目对象的合成和表达式"),
    ("compound media without content", "没有内容的复合媒体"),
    ("connected clips inside a multicam angle", "机位中的连接片段"),
    ("crop mode '{}'", "裁切模式“{0}”"),
    ("cue setting '{}'", "字幕设置“{0}”"),
    ("curved or held speed ramps: written as straight pieces", "曲线或保持的变速：写成直线段"),
    ("curved speed ramps: written as straight pieces", "曲线变速：写成直线段"),
    ("different horizontal and vertical zoom: the horizontal one is written", "横竖缩放不同：写出横向缩放"),
    ("different shapes of fade in and fade out: the first is used for both", "淡入与淡出形状不同：都使用前者"),
    ("different source and record lengths mean a speed change", "源长度与录制长度不同：视为变速"),
    ("disabled Resolve effect '{}'", "停用的 Resolve 效果“{0}”"),
    ("disabled and hidden clips", "停用和隐藏的片段"),
    ("eased keyframes with sloped handles", "手柄倾斜的缓动关键帧"),
    ("eased keyframes with their own curve: written as standard ease", "自定曲线的缓动关键帧：写成标准缓动"),
    ("effect '{}'", "效果“{0}”"),
    ("empty lines inside a caption: left out", "字幕中的空行：略去"),
    ("events with timecodes that do not exist at {} fps", "时间码在 {0} fps 下不存在的事件"),
    ("events without channels", "没有通道的事件"),
    ("events without length", "没有长度的事件"),
    ("fades longer than the clip: shortened", "比片段长的淡变：已缩短"),
    ("fades on clips with animated opacity", "不透明度带动画的片段上的淡变"),
    ("fades: written as opacity keyframes", "淡变：写成不透明度关键帧"),
    ("filter '{}'", "滤镜“{0}”"),
    ("frame size is odd: the even size below it is used", "画幅为奇数：使用小一的偶数"),
    ("frame size out of range: the project size is used", "画幅超出范围：使用项目画幅"),
    ("further kinds of warnings", "其他种类的提示"),
    ("generator '{}'", "生成器“{0}”"),
    ("generator '{}': its settings are the defaults", "生成器“{0}”：设置为默认值"),
    ("generator '{}': read as a title", "生成器“{0}”：作为标题读取"),
    ("hold keyframes: the value is held by a second key", "保持关键帧：用第二个关键帧保持数值"),
    ("image sequences: kept as offline media with the file pattern", "图像序列：按文件名样式保留为离线媒体"),
    ("justified text: centered", "两端对齐的文字：居中"),
    ("keyframes at impossible times: moved", "时间不可能的关键帧：已移动"),
    ("keyframes between frames: moved to the nearest frame", "不在帧上的关键帧：移到最近的帧"),
    ("length of a reversed source is unknown: its in point is read forward", "倒放素材的长度未知：入点按正向读取"),
    ("lines outside of the sections", "段落之外的行"),
    ("lines that are not understood", "无法理解的行"),
    ("lines without a time", "没有时间的行"),
    ("logarithmic fade", "对数淡入淡出"),
    ("marker colors without an equal label color", "没有对应标签颜色的标记颜色"),
    ("marker colors: the nearest label color is used", "标记颜色：使用最接近的标签颜色"),
    ("markers before the timeline", "时间线之前的标记"),
    ("markers between frames: moved to the nearest frame", "不在帧上的标记：移到最近的帧"),
    ("markers outside of the timeline", "时间线之外的标记"),
    ("markers outside the timeline or with a wrong timecode", "时间线之外或时间码错误的标记"),
    ("markers that end before they start", "结束早于开始的标记"),
    ("markers of nested timelines", "嵌套时间线的标记"),
    ("markers with a time that is not one or before the timeline", "时间无效或在时间线之前的标记"),
    ("markers without a color: written as blue", "没有颜色的标记：写成蓝色"),
    ("media could not be probed: its properties are taken from the document", "媒体无法检测：属性取自文件"),
    ("media found by its name alone: nothing else says that it is the same recording", "只凭名称找到的媒体：没有其他依据表明是同一段录制"),
    ("media lengths between frames: rounded", "不在帧上的媒体长度：已取整"),
    ("media not probed: its properties are taken from the document", "媒体未检测：属性取自文件"),
    (
        "media of the same name is another recording (timecode, length or size differ): not used",
        "同名媒体是另一段录制（时间码、长度或画幅不同）：未使用",
    ),
    ("media reference '{}'", "媒体引用“{0}”"),
    ("media without a file: written with a path that does not exist", "没有文件的媒体：写出不存在的路径"),
    ("media without timecode: written from 00:00:00:00", "没有时间码的媒体：从 00:00:00:00 写出"),
    ("metadata of other applications larger than {} KB", "其他软件的元数据超过 {0} KB"),
    ("more than 256 tracks of one kind", "同类轨道超过 256 条"),
    ("more than a million clips", "片段超过一百万个"),
    ("motion lines that are not understood", "无法理解的运动行"),
    ("nested timelines: only their place is in the list", "嵌套时间线：列表中只有位置"),
    ("no frame rate in the document: the project's is used", "文件没有帧率：使用项目帧率"),
    ("no frame rate in the format: the project's is used", "格式没有帧率：使用项目帧率"),
    ("no frame rate in the sequence: the project's is used", "序列没有帧率：使用项目帧率"),
    ("notes of elements without a clip", "没有片段的元素的备注"),
    ("object tracking", "对象跟踪"),
    ("optical flow: written as frame blending", "光流：写成帧混合"),
    ("overlapping captions: each ends where the next begins", "重叠的字幕：止于下一条开始处"),
    ("overlapping captions: they need several subtitle tracks", "重叠的字幕：需要多条字幕轨道"),
    ("overlapping clips: moved to a track above", "重叠的片段：移到上方轨道"),
    ("overlapping events: the later one wins", "重叠的事件：以后者为准"),
    ("override tag '\\{}'", "覆盖标签“\\{0}”"),
    ("pixel aspect ratio of the sequence", "序列的像素宽高比"),
    ("place of the caption style: moved to where margins can put it", "字幕样式的位置：移到边距可及处"),
    ("regions not measured in percent, cells or pixels", "不以百分比、单元格或像素度量的区域"),
    ("rows of kind '{}'", "“{0}”类型的行"),
    ("rows without a name", "没有名称的行"),
    ("rows without a usable place and length", "没有可用位置和长度的行"),
    ("ruby annotations", "注音标注"),
    ("scroll and banner effects", "滚动和横幅效果"),
    ("search folders hold too many files: the rest was not searched", "搜索文件夹中文件过多：其余未搜索"),
    ("setting '{}' that is not a number", "不是数字的设置“{0}”"),
    ("settings of audio roles in a compound clip", "复合片段中音频角色的设置"),
    ("several files match equally: the first is used", "多个文件同样匹配：使用第一个"),
    ("several media items match equally: the first is used", "多个媒体同样匹配：使用第一个"),
    ("several speakers in one caption: the first is kept", "一条字幕有多位说话人：保留第一位"),
    ("smoothed speed changes: read as straight pieces", "平滑的变速：按直线段读取"),
    ("source in point before the start of the media: moved to its start", "源入点早于媒体开头：移到开头"),
    ("source in points between frames: rounded", "不在帧上的源入点：已取整"),
    ("sources of another frame rate: their timecode is counted at the timeline rate", "帧率不同的源：时间码按时间线帧率计算"),
    ("speaker names", "说话人姓名"),
    ("speed changes of clips with complex content: played at normal speed", "内容复杂的片段的变速：以正常速度播放"),
    ("speed out of range: set to the nearest possible", "速度超出范围：设为最接近的可用值"),
    ("speeds that are not numbers: 100 %", "不是数字的速度：100 %"),
    ("stretched scaling: written as fitted", "拉伸缩放：写成适合"),
    ("strokes of captions with a background", "带背景的字幕的描边"),
    ("struck out captions", "带删除线的字幕"),
    ("style property '{}'", "样式属性“{0}”"),
    ("style rules that do not select a class", "不选择类的样式规则"),
    ("styles of parts of a caption", "字幕局部的样式"),
    ("surround panning", "环绕声声像"),
    ("tabs and line ends in a value: written as spaces", "值中的制表符和换行：写成空格"),
    ("teletext control codes", "图文电视控制码"),
    ("text before the first caption", "第一条字幕之前的文字"),
    ("text encoding", "文字编码"),
    ("text with several styles: the first one is used for all of it", "多种样式的文字：全部使用第一种"),
    ("the last line lasts five seconds", "最后一行持续五秒"),
    ("the list states no frame rate", "列表没有写明帧率"),
    ("a source counts its frames otherwise than the list", "某个源的帧计数方式与列表不同"),
    ("sound without timecode: the list does not say which part of it is heard, it plays from its beginning", "没有时间码的声音：列表未说明使用哪一段，从开头播放"),
    ("the log states no frame rate", "日志没有写明帧率"),
    (
        "the media at the stated path is not the recording the document describes: it is used",
        "所写路径的媒体不是文件描述的录制：仍使用它",
    ),
    ("timecodes before the start of the timeline count from its first frame", "早于时间线开头的时间码：从第一帧算起"),
    ("timecodes that do not exist at their frame rate", "在其帧率下不存在的时间码"),
    ("times in frames without a frame rate: 30 per second, as TTML says", "以帧计的时间没有帧率：按 TTML 规定每秒 30 帧"),
    ("times inside a caption", "字幕内部的时间"),
    ("times of single words", "单个词的时间"),
    ("timestamp map of a stream segment", "流片段的时间戳映射"),
    ("title colors finer than 8 bits", "精度高于 8 位的标题颜色"),
    ("title setting '{}' that is not a number", "不是数字的标题设置“{0}”"),
    ("title setting '{}'", "标题设置“{0}”"),
    ("title settings that are not numbers", "不是数字的标题设置"),
    ("title templates: read as plain titles", "标题模板：作为普通标题读取"),
    ("title weights other than 400 and 600: written as plain or bold", "400 与 600 以外的字重：写成常规或粗体"),
    ("title weights without a name: written as the nearest", "没有名称的字重：写成最接近的"),
    ("too many captions at one time", "同一时间的字幕过多"),
    ("too many clips overlap", "重叠的片段过多"),
    ("track effects", "轨道效果"),
    ("track kind '{}': read as video", "轨道类型“{0}”：作为视频读取"),
    ("track markers", "轨道标记"),
    ("trim of a whole timeline", "整条时间线的修剪"),
    ("underlined captions", "带下划线的字幕"),
    ("unknown colors: left out", "不认识的颜色：略去"),
    ("unknown header lines", "不认识的标头行"),
    ("vector drawings", "矢量图形"),
    ("volume above +12 dB: other applications limit it", "高于 +12 dB 的音量：其他软件会限制"),
    ("volume keyframes: the format interpolates gain, not decibels", "音量关键帧：该格式按增益而非分贝插值"),
    ("a frame rate that xmeml cannot name", "xmeml 无法写明的帧率"),
    ("adjustment clips", "调整片段"),
    ("anchor points", "锚点"),
    ("audio channel choice", "音频声道的选择"),
    ("audio crossfades", "音频交叉淡变"),
    ("audio effects", "音频效果"),
    ("audio fades", "音频淡变"),
    ("audio tracks", "音频轨道"),
    ("audio tracks above A4", "A4 以上的音频轨道"),
    ("blend modes", "混合模式"),
    ("buses, sends and fader groups", "总线、发送和推子编组"),
    ("captions of a multicam timeline", "多机位时间线的字幕"),
    ("captions of other subtitle tracks", "其他字幕轨道的字幕"),
    ("choice of media stream", "媒体流的选择"),
    ("clip labels", "片段标签"),
    ("clip markers", "片段标记"),
    ("clip notes", "片段备注"),
    ("roles of clips", "片段角色"),
    ("drawings on markers", "标记上的批注"),
    ("what keyframes do with trims", "关键帧的修剪策略"),
    ("clip pan", "片段声像"),
    ("clip volume", "片段音量"),
    ("comments", "批注"),
    ("notes of the timeline", "时间线的备注"),
    ("gapless storyline", "无间隙主线"),
    ("cues of ADR", "补录提示"),
    ("compound clips", "复合片段"),
    ("constant speed changes", "匀速变速"),
    ("crop keyframes", "裁切关键帧"),
    ("crop softness", "裁切柔化"),
    ("crops", "裁切"),
    ("curves and repeats of keyframes: written as keyframes of every frame", "关键帧的曲线和循环：按每帧写成关键帧"),
    ("curves of a grade", "调色的曲线"),
    ("layers of a grade", "调色的节点层"),
    ("layers of a grade: written as one correction", "调色的节点层：合并写成一个校正"),
    ("disabled clips", "停用的片段"),
    ("disabled parameters and keyframes", "停用的参数和关键帧"),
    ("dissolves", "溶解"),
    ("eased keyframes", "缓动关键帧"),
    ("edits between frames", "不在帧上的剪辑点"),
    ("effects inside grades", "调色中的效果"),
    ("fade curves", "淡变曲线"),
    ("fields and good takes of media", "媒体的字段和好条"),
    ("flips", "翻转"),
    ("freeze frames", "定格"),
    ("generators", "生成器"),
    ("grade groups", "调色分组"),
    ("grade versions", "调色版本"),
    ("grades", "调色"),
    ("layers of grades: as one correction (ASC_SOP, ASC_SAT)", "调色的节点层：合并写成一个校正（ASC_SOP、ASC_SAT）"),
    ("grades: only what a CDL can say is written (ASC_SOP, ASC_SAT)", "调色：只写出 CDL 能表达的内容（ASC_SOP、ASC_SAT）"),
    ("grading control '{}'", "调色控制“{0}”"),
    ("a LUT of {} points is up to {} ΔE2000 from the grade", "{0} 点的 LUT 与调色最多相差 {1} ΔE2000"),
    ("hidden tracks", "隐藏的轨道"),
    ("muted tracks", "静音的轨道"),
    ("subtitles", "字幕"),
    ("clips without a medium", "没有素材的片段"),
    ("titles, generators and adjustment clips", "字幕标题、生成器与调整片段"),
    ("faders that move", "有自动化的推子"),
    ("pans and effects of tracks", "轨道的声像与特效"),
    ("effects of sound", "声音特效"),
    ("fades between sounds that touch: the sound before ends under it", "相接声音之间的淡变：前一声音在其下结束"),
    ("transitions of other kinds: a dissolve", "其他种类的转场：改为叠化"),
    ("speeds that change: their mean", "变化的速度：取平均值"),
    ("compound clips: one track of what is in them", "复合片段：只取其中一条轨道"),
    ("transitions that reach beyond their recording: shorter, or left out", "超出素材范围的转场：缩短或略去"),
    ("transitions that meet inside a clip shorter than both: the second one shorter", "在比两者都短的片段内相遇的转场：后一个缩短"),
    ("transitions that meet inside a clip shorter than both: for others the second one shorter", "在比两者都短的片段内相遇的转场：在其他软件中后一个缩短"),
    ("curves of fades, and fades over cuts", "淡变的曲线，以及跨过剪切点的淡变"),
    ("eased or held speed changes: as straight pieces, the source at every frame as it was", "缓变或保持的变速：写成直线段，每一帧的源画面与原来相同"),
    ("dissolves over a sound that goes on: straight", "同一声音延续处的交叉淡化：线性"),
    ("transitions between two frames: their exact places", "位于两帧之间的转场：其确切位置"),
    ("dissolves that meet inside a short clip, and the ends of a part that lie in dissolves or fades: as they are heard, one sound", "在短片段内相遇的交叉淡化，以及落在交叉淡化或淡变中的区段两端：按所听到的写成一段声音"),
    ("sources between two frames: the nearest", "位于两帧之间的源位置：取最近的帧"),
    ("speed of sounds: as it is for pictures", "声音的速度：按画面方式写出"),
    ("pan keyframes: where they begin", "声像关键帧：取起始值"),
    ("sounds that stand still", "定格的声音"),
    ("cuts of pictures between two frames: the nearest", "位于两帧之间的画面剪切点：取最近的帧"),
    ("wipes of other kinds: a plain one", "其他种类的擦除：改为普通擦除"),
    ("kinds and settings of transitions", "转场的种类和设置"),
    ("colors, keywords, drawings and chapters of markers", "标记的颜色、关键词、批注和章节"),
    ("faders of tracks: in the levels of their clips", "轨道推子：写入片段的音量"),
    ("markers without a rate", "没有速率的标记"),
    ("markers beyond the first 100,000", "前 100,000 个之后的标记"),
    ("tracks that play the channels of one recording, without names of their own: one track", "播放同一素材各声道、没有自己名称的轨道：合为一条"),
    ("channels of one track that go their own ways: a track each", "同一轨道的声道各不相同：各成一条轨道"),
    ("sound alone was asked for", "只要求了声音"),
    ("tracks without a rate", "没有速率的轨道"),
    ("tracks that are neither picture nor sound", "既非画面也非声音的轨道"),
    ("effects", "特效"),
    ("alternatives that are not chosen", "未选用的备选"),
    ("segments of other kinds", "其他种类的片段"),
    ("clips of packages that are not there", "缺少素材包的片段"),
    ("sounds that are combined into one clip: the first of them", "合并在一个片段中的声音：取第一个"),
    ("layers inside of one track: the uppermost", "一条轨道内的图层：取最上层"),
    ("the document does not say its frame rate", "文件未注明帧率"),
    ("packages that lead back to themselves", "相互引用的素材包"),
    ("hidden or muted tracks", "隐藏或静音的轨道"),
    ("hidden or muted tracks: their clips are disabled", "隐藏或静音的轨道：其片段已停用"),
    ("hidden tracks: their clips are disabled", "隐藏的轨道：其片段已停用"),
    ("hold keyframes", "保持关键帧"),
    ("keyframes of a grade: the values at the start of the clip are written", "调色的关键帧：写出片段开头的数值"),
    ("keyframes of single axes: written as keyframes of the whole, of every frame", "各轴单独的关键帧：按每帧写成整体的关键帧"),
    ("lens distortion", "镜头畸变"),
    ("turning along the path", "沿路径转向"),
    ("links between clips", "片段之间的链接"),
    ("links between clips that are not parts of one source", "不属于同一源的片段之间的链接"),
    ("links between picture and sound that are separate events", "作为单独事件的画面与声音之间的链接"),
    ("LUTs of nodes", "节点的 LUT"),
    ("LUTs, looks and transforms of clips", "片段的 LUT、风格和转换"),
    ("marker colors", "标记颜色"),
    ("marker durations", "标记时长"),
    ("marker notes", "标记备注"),
    ("markers of a multicam timeline", "多机位时间线的标记"),
    ("markers of a timeline without clips", "没有片段的时间线的标记"),
    ("master bus processing", "母版总线处理"),
    ("media color and exposure settings", "媒体的色彩和曝光设置"),
    ("mono mixes: written as all channels", "单声道混合：写成全部声道"),
    ("mono mixes: written as stereo", "单声道混合：写成立体声"),
    ("more than 999 events: some readers refuse them", "超过 999 个事件：有些软件不接受"),
    ("mosaics and blurs: what they hide is seen", "马赛克和模糊：遮住的内容会被看到"),
    ("motion blur", "运动模糊"),
    ("multicam clips", "多机位片段"),
    ("multicam clips: written as nested timelines that show the chosen angle", "多机位片段：写成显示所选机位的嵌套时间线"),
    ("recorded tracks of multicam clips: the first one is written", "多机位片段所录的音轨：只写出第一条"),
    ("names of audio tracks", "音频轨道的名称"),
    ("names of subtitle tracks", "字幕轨道的名称"),
    ("notes of sound clips that are part of a picture clip", "属于画面片段的声音片段的备注"),
    ("opacity", "不透明度"),
    ("opacity keyframes", "不透明度关键帧"),
    ("other keyframes", "其他关键帧"),
    ("other nodes of a grade", "调色的其他节点"),
    ("other transitions", "其他转场"),
    ("pan keyframes", "声像关键帧"),
    ("pitch and yaw", "俯仰与偏航"),
    ("pitch shift", "变调"),
    ("pitch that follows speed", "随速度变化的音高"),
    ("placement of transitions on the cut", "转场在剪切点上的位置"),
    ("position", "位置"),
    ("prompter text", "提词文本"),
    ("resize filters", "缩放滤镜"),
    ("choices of optical flow", "光流设置"),
    ("retime processing", "变速处理方式"),
    ("reversed clips", "倒放的片段"),
    ("rotation", "旋转"),
    ("sample rate of a multicam timeline", "多机位时间线的采样率"),
    ("sample rate that FCPXML cannot name: 48 kHz is written", "FCPXML 无法写明的采样率：写成 48 kHz"),
    ("scaling modes", "缩放方式"),
    ("soloed tracks", "独奏的轨道"),
    ("sound clips of nested timelines that have no sound", "没有声音的嵌套时间线的声音片段"),
    ("sound of more than two channels: the first two are written", "超过两个声道的声音：写出前两个"),
    ("sound that is not linked to the picture of the same source: reads back linked", "未与同源画面链接的声音：再次读入时成为链接"),
    ("speed ramps", "变速曲线"),
    ("speed ramps: other applications see the average speed", "变速曲线：其他软件看到平均速度"),
    ("speed ramps: the average speed is written", "变速曲线：写出平均速度"),
    ("stabilization", "稳定"),
    ("subclips", "子片段"),
    ("subtitle styling", "字幕样式"),
    ("subtitle tracks", "字幕轨道"),
    ("takes", "备选条次"),
    ("the grade of a group: written as the clip's own", "分组的调色：写成片段自己的调色"),
    ("the grade of the timeline", "时间线的调色"),
    ("the offset wheel beside gamma: folded in before the power", "与中灰并用的偏移轮：在幂之前并入"),
    ("timeline grade", "时间线调色"),
    ("timeline in and out points", "时间线入点和出点"),
    ("timeline markers", "时间线标记"),
    ("timeline markers: attached to the clip under them", "时间线标记：附到其下的片段"),
    ("timeline start timecode", "时间线起始时间码"),
    ("title accent lines", "标题装饰线"),
    ("title animation", "标题动画"),
    ("title backgrounds", "标题背景"),
    ("title font and layout", "标题字体和版式"),
    ("title shadows", "标题阴影"),
    ("title strokes", "标题描边"),
    ("titles", "标题"),
    ("track audio processing", "轨道音频处理"),
    ("track labels", "轨道标签"),
    ("track locks, targets and sync locks", "轨道锁定、目标和同步锁"),
    ("track names", "轨道名称"),
    ("transform keyframes", "变换关键帧"),
    ("transition settings", "转场设置"),
    ("transitions longer than 255 frames: some readers refuse them", "超过 255 帧的转场：有些软件不接受"),
    ("transitions that are neither dissolves nor wipes: other applications see dissolves", "既非溶解也非擦除的转场：其他软件看到溶解"),
    ("transitions that do not play", "不播放的转场"),
    ("transitions that other applications may not know", "其他软件可能不认识的转场"),
    ("transitions without enough source frames: shortened", "源帧不足的转场：已缩短"),
    ("transitions without source frames", "没有源帧的转场"),
    ("video effects", "视频效果"),
    ("video fades", "视频淡变"),
    ("volume keyframes", "音量关键帧"),
    ("what a gate or compressor listens to", "噪声门或压缩器的侧链来源"),
    ("what a track ducks under", "轨道闪避所依据的轨道"),
    ("windows of a grade", "调色的窗口"),
    ("windows of a grade: the node counts for the whole picture", "调色的窗口：节点作用于整个画面"),
    ("wipes", "擦除"),
    ("zoom", "缩放"),
    // of bins
    ("its colour settings (those of this project apply)", "其色彩设置（使用本项目的设置）"),
    ("recipes (those of this project with their names apply)", "工作流（使用本项目的同名工作流）"),
    ("transcripts of media that are here with their own words", "此处已有自己文字的媒体的转写"),
    ("{} setting '{}'", "{0} 的设置“{1}”"),
];
/// What the file is compared with.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum Against {
    /// It was read.
    #[default]
    File,
    /// It was written from a timeline, its subtitles among them.
    Timeline,
    /// It was written from a grade.
    Grade,
}
/// What a document brought, or took along: its name, and the lines of `pn_interchange`.
#[derive(Clone, Debug, Default)]
pub struct Read {
    pub name: String,
    pub said: Vec<Said>,
    /// How many things, not kinds of things.
    n: usize,
    side: Against,
}
impl Read {
    pub fn new(name: &str, lines: &[&str], side: Against) -> Read {
        let parts: Vec<(Said, usize)> = lines.iter().map(|l| line(l, side)).collect();
        Read { name: name.into(), n: parts.iter().map(|x| x.1).sum(), said: parts.into_iter().map(|x| x.0).collect(), side }
    }
    pub fn title(&self) -> String {
        let (one, many) = match self.side {
            Against::File => ("notes.read_one", "notes.read"),
            Against::Timeline => ("notes.wrote_one", "notes.wrote"),
            Against::Grade => ("notes.graded_one", "notes.graded"),
        };
        match self.n {
            1 => trf(one, &[("name", &self.name)]),
            n => trf(many, &[("name", &self.name), ("n", &n.to_string())]),
        }
    }
    pub fn about(&self) -> &'static str {
        tr(match self.side {
            Against::File => "notes.read_about",
            Against::Timeline => "notes.wrote_about",
            Against::Grade => "notes.graded_about",
        })
        .text
    }
}
/// "not carried over: grade (2×, first: V1 'a')": what became of it, what it is, where, and how many there are.
fn line(text: &str, side: Against) -> (Said, usize) {
    let (outcome, rest) = OUTCOMES.iter().find_map(|o| Some((o, text.strip_prefix(o.0)?))).unwrap_or((&OUTCOMES[0], text));
    let (what, tail) = split(rest);
    let (count, first) = match tail.split_once('×') {
        Some((n, more)) => match n.parse::<usize>() {
            Ok(n) => (n, more.strip_prefix(", first: ").unwrap_or("")),
            Err(_) => (1, tail),
        },
        None => (1, tail),
    };
    let at = match (count, first.is_empty()) {
        (0 | 1, _) => first.to_string(),
        (n, true) => format!("{n}×"),
        (n, false) => format!("{n}× · {first}"),
    };
    let known = lang() == Lang::En || words(what).is_some();
    let what = words(what).unwrap_or_else(|| what.to_string());
    let name = if side != Against::File && outcome.1 == "notes.dropped" { "notes.not_written" } else { outcome.1 };
    (Said { icon: outcome.2, name: tr(name).text.into(), at, what, goal: None, known }, count.max(1))
}
/// What it is, and what stands behind it in brackets: some of the sentences have brackets of their own.
fn split(rest: &str) -> (&str, &str) {
    let whole = |t: &str| WHAT.iter().any(|w| !w.0.ends_with("{}") && take(w.0, t).is_some());
    if whole(rest) {
        return (rest, "");
    }
    let Some(inner) = rest.strip_suffix(')') else { return (rest, "") };
    // from the first bracket that leaves a sentence that is known
    let at: Vec<usize> = inner.match_indices(" (").map(|x| x.0).collect();
    let known = at.iter().copied().find(|i| whole(&rest[..*i]));
    match known.or(at.first().copied()) {
        Some(i) => (&rest[..i], &inner[i + 2..]),
        None => (rest, ""),
    }
}
/// In the language of the interface; None: it has no words.
fn words(what: &str) -> Option<String> {
    let (w, parts) = WHAT.iter().find_map(|w| Some((w, parts(w.0, what)?)))?;
    // a control of a grade by its own name
    let named = |p: &str| if w.0.starts_with("grading control") { schemas::node().defs.iter().find(|d| d.en == p).map_or(p, |d| pn_ui::i18n::pick(d.en, d.zh)) } else { p }.to_string();
    let parts: Vec<String> = parts.iter().map(|p| named(p)).collect();
    Some(if lang() == Lang::En { what.to_string() } else { fill(&crate::said::line(w.0, "", w.1), &parts) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_ui::i18n::set_thread_lang;
    #[test]
    fn lines_are_taken_apart() {
        crate::strings::register();
        set_thread_lang(Some(Lang::Zh));
        let of = |t: &str| {
            let (s, n) = line(t, Against::File);
            (s.name, s.what, s.at, n)
        };
        let is = |a: &str, b: &str, c: &str, n: usize| (a.to_string(), b.to_string(), c.to_string(), n);
        assert_eq!(of("not carried over: track markers"), is("未导入", "轨道标记", "", 1));
        assert_eq!(of("not carried over: effect 'a (b)' (3×, first: V1 'x (y)')"), is("未导入", "效果“a (b)”", "3× · V1 'x (y)'", 3));
        assert_eq!(of("assumed: text encoding (utf-8)"), is("假定", "文字编码", "utf-8", 1));
        assert_eq!(of("assumed: text encoding (EUC-KR, 97 %)"), is("假定", "文字编码", "EUC-KR, 97 %", 1));
        assert_eq!(of("repaired: track markers (12×)"), is("修正", "轨道标记", "12×", 12));
        let own = "clips without a file (multiclips, offline effects)";
        assert_eq!(of(&format!("not carried over: {own}")).1, "没有文件的片段（多机位片段、离线效果）");
        assert_eq!(of(&format!("not carried over: {own} (2×, first: a)")), is("未导入", "没有文件的片段（多机位片段、离线效果）", "2× · a", 2));
        // not known: as it was said
        assert_eq!(of("not carried over: nobody says this (x)"), is("未导入", "nobody says this", "x", 1));
        set_thread_lang(None);
    }
    /// Every sentence that is said of reading and writing has words here.
    #[test]
    fn the_readers_and_writers_are_understood() {
        fn files(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    files(&p, out)
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("notes.rs") {
                    out.push(p)
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut all = vec![root.join("commands/src/tools/leaves.rs")];
        files(&root.join("interchange/src"), &mut all);
        let (mut seen, mut missing) = (0, vec![]);
        // a literal up to its end, with a value in the place of what varies
        let literal = |s: &str| {
            let (mut said, mut it) = (String::new(), s.chars());
            while let Some(c) = it.next().filter(|c| *c != '"') {
                said.push(if c == '\\' { it.next().unwrap_or(' ') } else { c })
            }
            let (mut text, mut hole) = (String::new(), false);
            for c in said.chars() {
                match c {
                    '{' => (hole, text) = (true, text + "7"),
                    '}' => hole = false,
                    c if !hole => text.push(c),
                    _ => {}
                }
            }
            text
        };
        for f in all {
            let text = std::fs::read_to_string(&f).unwrap();
            let body = text.split("#[cfg(test)]").next().unwrap();
            let mut say = |t: String| {
                seen += 1;
                if words(&t).is_none() {
                    missing.push(format!("{}: {t}", f.display()))
                }
            };
            for call in [".dropped(", ".approximated(", ".assumed(", ".repaired(", ".add(", ".add_many("] {
                for (i, _) in body.match_indices(call) {
                    let rest = body[i + call.len()..].trim_start();
                    let rest = rest.split_once("Outcome::").filter(|x| x.0.len() < 8 && call.starts_with(".add")).map_or(rest, |x| x.1.split_once(',').map_or("", |y| y.1.trim_start()));
                    let rest = rest.strip_prefix("&format!(").map_or(rest, str::trim_start);
                    if let Some(s) = rest.strip_prefix('"') {
                        say(literal(s))
                    }
                }
            }
            // features of a timeline, and sentences that have a name
            for l in body.lines().map(str::trim) {
                let feature = f.ends_with("audit.rs") && l.ends_with("\",") && l.split_once(" = \"").is_some_and(|x| x.0.chars().all(char::is_alphanumeric));
                let named = l.starts_with("const ") && l.contains(": &str = \"") && (f.ends_with("leaves.rs") || f.ends_with("resolved.rs"));
                if feature || named {
                    say(literal(l.split_once(" = \"").unwrap().1))
                }
            }
        }
        assert!(missing.is_empty() && seen > 290, "{seen}: {missing:#?}");
        // in Chinese: every one has as many parts as its sentence
        for (en, zh) in WHAT {
            let n = en.matches("{}").count();
            assert!((0..n).all(|i| zh.contains(&format!("{{{i}}}"))) && !zh.contains(&format!("{{{n}}}")), "{en}: {zh}");
        }
    }
}
