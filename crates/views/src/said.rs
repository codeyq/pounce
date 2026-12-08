//! What Pounce says when something cannot be done, in the words and the language of the interface (G-85). The command layer speaks to agents, in
//! English and with addresses; here its messages become sentences for people. Also: why a colour space was recognised.
use pn_ui::i18n::{Entry, Lang, lang};
use std::borrow::Cow;

pub const STRINGS: &[Entry] = &[
    ("said.not_done", "{what} was not done", "{what}没有完成"),
    ("said.this", "This", "此操作"),
    ("said.whole", "As a compound clip it would differ: {why}", "作为复合片段会有变化：{why}"),
    ("said.whole_comp", "As a composition it would look different: {why}", "作为合成画面会有变化：{why}"),
    ("said.more", "{why} (and {n} more)", "{why}（另有 {n} 处）"),
    ("said.anyway", "Make it anyway", "仍然制作"),
    ("said.needs_name", "A name is needed: it stays as it was", "需要名称：保持原来的"),
    ("said.log", "Log", "日志"),
    ("said.impossible", "Not possible here", "这里不能这样做"),
    ("said.in_log", "The log says why", "原因见日志"),
    ("said.on", "{what}: on", "{what}：开"),
    ("said.off", "{what}: off", "{what}：关"),
    ("said.nothing", "{what}: nothing to do here", "{what}：这里没有可做的"),
];
/// (message with {} for what varies, English, 中文). {0}, {1} … are the parts in their order.
pub(crate) type Line = (&'static str, &'static str, &'static str);
const ERRORS: &[Line] = &[
    // (before the general sentences that they would be read as)
    ("no picture to go by: clip:{} is damaged there ({}){}", "The recording is damaged there: choose another place", "此处的录制已损坏，请选择其他位置"),
    ("the job {} of {} cannot be read: nothing was allowed", "The job cannot be read: nothing was allowed", "无法读取该任务，未作任何授权"),
    ("a piece of it is damaged", "A piece of it is damaged", "有一部分已损坏"),
    ("a code table of it is damaged", "A code table of it is damaged", "其中的码表已损坏"),
    ("a picture of {} by {} where the file says {} by {}", "A picture is {0} by {1}, where the file says {2} by {3}", "画面为 {0} x {1}，文件标明为 {2} x {3}"),
    ("pictures of JPEG 2000 without a coder", "There is no coder for JPEG 2000", "没有 JPEG 2000 编码器"),
    ("a box of the movie header is damaged", "The header of the movie is damaged", "影片的文件头已损坏"),
    ("a message that is no JSON", "A message cannot be read", "收到的消息无法读取"),
    ("the library's note of a graphic is damaged", "What the library knows of a graphic is damaged", "资料库中图形的记录已损坏"),
    ("the picture of frame {} is damaged; start from another one", "The picture of frame {0} is damaged: start from another one", "第 {0} 帧的画面已损坏，请从其他帧开始"),
    ("no movie header (moov): the recording is incomplete or the file is damaged", "The recording is incomplete, or the file is damaged", "录制不完整，或文件已损坏"),
    ("a table of the camera profile is damaged", "A table of the camera profile is damaged", "相机配置文件中的表已损坏"),
    ("the tone curve of the camera profile is damaged", "The tone curve of the camera profile is damaged", "相机配置文件的色调曲线已损坏"),
    ("the style of a subtitle track is that of all its subtitles{}", "The style of a subtitle track has no keyframes: one subtitle has them", "字幕轨道的样式不能设关键帧，单条字幕可以"),
    ("text: every subtitle has its own{}", "Every subtitle has a text of its own", "每条字幕有自己的文字"),
    ("surface: colours are shown in the viewer or on the feed, not on {}", "Colours are shown in the viewer or on the feed", "颜色只能显示在查看器或视频输出上"),
    ("pixel_aspect must be 0 (as the file says) or from 0.1 to 4, not {}", "0 (as the file says), or 0.1 to 4", "可填 0（按文件）或 0.1 到 4"),
    ("offset: {} frames is not a number of frames", "This is not a number of frames", "这不是有效的帧数"),
    ("'{}' of {} has no variant '{}': {}", "{0} has no variant {2}", "{0} 没有变体 {2}"),
    ("the main output has no '{}'; it has {}", "The main output has no {0}", "主输出没有 {0}"),
    ("snapshot '{}' is damaged", "The snapshot {0} is damaged", "快照 {0} 已损坏"),
    ("that bin is in the Trash", "That bin is in the Trash", "该素材箱在废纸篓中"),
    ("the preset '{}' is damaged", "The preset {0} is damaged", "预设 {0} 已损坏"),
    ("the macro '{}' is damaged", "The macro {0} is damaged", "宏 {0} 已损坏"),
    ("the timeline of job:{} is not there any more", "The timeline of the job is not there any more", "该任务的时间线已不存在"),
    ("the clips of track {} are locked in place{}", "Clips on {0} are locked in place", "轨道 {0} 的片段位置已锁定"),
    ("the clips of this timeline are locked in place{}", "The clips of this timeline are locked in place", "此时间线的片段位置已锁定"),
    ("{} on {} is linked to a clip on {}, whose clips are locked in place{}", "{0} is linked to a clip on {2}, where clips are locked in place", "{0} 与轨道 {2} 上位置已锁定的片段链接"),
    ("{} is locked in place, and it is the targeted {} track{}", "Clips on {0} are locked in place; open it or make another track the target", "轨道 {0} 的片段位置已锁定；请解除，或把其他轨道设为目标"),
    ("{} is locked in place, and one of the sounds goes there{}", "Clips on {0} are locked in place, and one of the sounds goes there", "轨道 {0} 的片段位置已锁定，而其中一路声音要放在那里"),
    ("the track of {} is locked: unlock it to edit it", "The track is locked", "轨道已锁定"),
    ("the file has {} corrections for clips called '{}' {}", "The corrections in the file cannot be told apart by name", "文件中的校正无法按名称区分"),
    ("nobody says anything in '{}'{}", "Nobody says anything here yet: transcribe the sound first", "这里还没有文字：请先转写声音"),
    ("nobody says anything there", "Nobody says anything there", "那里没有人说话"),
    ("no speech found", "No speech was found", "没有找到说话声"),
    ("'{}' has no transcript{}", "{0} has no transcript yet", "{0} 还没有转写文本"),
    ("the transcript of '{}' has {} corrected words{}", "{0} has {1} corrected words; they are kept", "{0} 中有 {1} 个更正过的词，已保留"),
    ("speech recognition has not been allowed yet{}", "Speech recognition has not been allowed yet", "尚未允许语音识别"),
    ("speech recognition was not allowed{}", "Speech recognition is off for Pounce: System Settings › Privacy & Security", "语音识别未对 Pounce 开启：系统设置 › 隐私与安全性"),
    ("speech recognition is forbidden{}", "Speech recognition is forbidden on this Mac", "此 Mac 禁止使用语音识别"),
    ("{} is not on this Mac: add it in System Settings{}", "{0} is not on this Mac: System Settings › Keyboard › Dictation", "本机没有 {0}：系统设置 › 键盘 › 听写"),
    ("'{}' at {} would lie over '{}' at {}", "{0} would lie over {2}", "{0} 会与 {2} 重叠"),
    ("there is no subtitle track", "There is no subtitle track", "没有字幕轨道"),
    ("'clips' matched no clips{}", "No clip is selected", "没有选中片段"),
    ("'clips' matched nothing{}", "No clip is selected", "没有选中片段"),
    ("'{}' matched no clips{}", "No clip is selected", "没有选中片段"),
    ("'clips' is an empty list{}", "No clip is selected", "没有选中片段"),
    ("'{}' is an empty list and names nothing{}", "Nothing is chosen for this", "没有选中任何对象"),
    ("no clips given", "No clip is selected", "没有选中片段"),
    ("no clips to group", "No clip is selected", "没有选中片段"),
    ("no video clip given", "No video clip is selected", "没有选中视频片段"),
    ("no active timeline{}", "There is no timeline", "没有时间线"),
    ("no timeline", "There is no timeline", "没有时间线"),
    ("no clip to replace at {}", "No clip to replace at the playhead", "播放头处没有可替换的片段"),
    ("no clip:{}", "The clip does not exist any more", "片段已不存在"),
    ("no clip with id {}", "The clip does not exist any more", "片段已不存在"),
    ("no such clip", "The clip does not exist any more", "片段已不存在"),
    ("no such track", "The track does not exist any more", "轨道已不存在"),
    ("no such node{}", "The node does not exist any more", "节点已不存在"),
    ("no node with id {}", "The node does not exist any more", "节点已不存在"),
    ("no such window", "The window does not exist any more", "窗口已不存在"),
    ("no such marker", "The marker does not exist any more", "标记已不存在"),
    ("no marker{}", "The marker does not exist any more", "标记已不存在"),
    ("{} is open in {} (process {} on {}, since {}); nothing was written{}", "{1} on {3} has the project open since {4}", "{3} 上的 {1} 从 {4} 起打开着项目"),
    ("{} is open in {} (process {}, since {}); nothing was written{}", "{1} has the project open since {3}", "{1} 从 {3} 起打开着项目"),
    ("{} is open in {}; nothing was written{}", "{1} has the project open", "项目在 {1} 中打开"),
    ("{} has {} names (hard links){}", "{0} has {1} names; saving would separate them", "{0} 有 {1} 个名字，存储会把它们分开"),
    ("{} is not there any more: it was deleted, or moved to another volume, and its folder {} is gone as well{}", "The file and its folder are not there any more", "文件和它所在的文件夹都已不在"),
    ("{} is in the Trash, and its folder {} is gone as well{}", "The file is in the Trash and its folder is gone", "文件在废纸篓里，所在的文件夹也已不在"),
    ("{} is not there any more{}", "The file is not there any more (deleted, or moved to another disk)", "文件已不在原处（被删除，或移到了其他磁盘）"),
    ("{} is in the Trash{}", "The file is in the Trash", "文件在废纸篓里"),
    ("{} was renamed to {}, which is not followed (another file is in its place){}", "The file was renamed to {1}, and another file is in its place", "文件已改名为 {1}，原处是另一个文件"),
    ("{} was renamed to {}, which is not followed{}", "The file was renamed to {1}, which is no project's name", "文件已改名为 {1}，这不是项目文件名"),
    ("{} is another project now ('{}'){}", "Another project is in this place now: {1}", "这个位置现在是另一个项目：{1}"),
    ("{} changed on disk{}", "The file was changed by another program", "文件已被其他程序更改"),
    ("cannot write into {}: {}, where files run by themselves{}", "Files run by themselves in {0}: choose another folder", "{0} 中的文件会自行运行：请选择其他文件夹"),
    ("cannot write {}: {}, where files run by themselves{}", "Files run by themselves where {0} would lie: choose another place", "{0} 所在位置的文件会自行运行：请选择其他位置"),
    ("cannot write into {}: plug-ins are installed there{}", "{0} holds plug-ins: choose another folder", "{0} 用于存放插件：请选择其他文件夹"),
    ("cannot write {}: plug-ins are installed there{}", "{0} would lie among plug-ins: choose another place", "{0} 会放在插件文件夹中：请选择其他位置"),
    ("cannot write into {}: it is inside {}, which belongs to another application{}", "{1} belongs to another application: choose another folder", "{1} 属于其他应用：请选择其他文件夹"),
    ("cannot write {}: it is inside {}, which belongs to another application{}", "{1} belongs to another application: choose another folder", "{1} 属于其他应用：请选择其他文件夹"),
    ("cannot write into {}: an agent writes into the folder of the project{}", "Agents have not been given {0}", "{0} 尚未交给智能体使用"),
    ("cannot write {}: an agent writes into the folder of the project{}", "The folder of {0} has not been given to agents", "{0} 所在的文件夹尚未交给智能体使用"),
    ("only the person at this Mac takes a folder of plug-ins away ({}), in the settings (Settings > Plug-ins): films use what lies in it. Nothing was changed", "Take the folder away in Settings, Plug-ins", "请在“设置 · 插件”中移除该文件夹"),
    ("cannot write {}: it is media of this project{}", "{0} is media of this project", "{0} 是本项目的媒体"),
    ("cannot write {}: it is the proxy of{}", "{0} is a proxy of this project", "{0} 是本项目的代理"),
    ("cannot write {}: it is the open project{}", "{0} is the open project", "{0} 是打开的项目"),
    ("cannot write {}: this project uses it{}", "This project uses {0}", "本项目正在使用 {0}"),
    ("cannot write {}: it lies in the {}", "{0} lies among recordings and stays", "{0} 与素材放在一起，不会被替换"),
    ("cannot write {}: it is in {}", "{0} is in a folder that Pounce keeps for itself", "{0} 在 Pounce 自用的文件夹中"),
    ("cannot save to {}: it is {}", "{0} cannot be replaced by the project", "项目不能替换 {0}"),
    ("{} is an effect for sound, {}", "{0} is an effect for sound", "{0} 是音频效果"),
    ("{} is an effect for pictures, {}", "{0} is an effect for pictures", "{0} 是视频效果"),
    ("that place is clipped ({}", "That place is clipped, its colour is gone: pick a darker one", "该处已过曝，颜色已丢失：请点较暗的地方"),
    ("that place is too dark to say{}", "That place is too dark to say what colour the light has", "该处太暗，看不出光的颜色"),
    ("that place is too dark to be white{}", "That place is too dark to be white", "该处太暗，不能作为白色"),
    ("that place is too light to be black{}", "That place is too light to be black", "该处太亮，不能作为黑色"),
    ("that place is empty or black{}", "That place is empty or black: it says nothing about the light", "该处为空或全黑，说明不了光的颜色"),
    ("there is no picture at that place", "There is no picture at that place", "该处没有画面"),
    ("there is no picture to pick from", "There is no picture to pick from", "没有可以取色的画面"),
    ("no such still{}", "The still does not exist any more", "静帧已不存在"),
    ("timelines lie in each other {} deep below it, at most {} can be opened", "Timelines lie inside each other {0} deep, {1} are possible", "时间线互相嵌套 {0} 层，最多 {1} 层"),
    ("no clip there{}", "There is no clip here", "这里没有片段"),
    ("{} is beyond the end of '{}' ({}){}", "{0} is behind the end of {1}", "{0} 在 {1} 的结尾之后"),
    ("no such bin", "The bin does not exist any more", "素材箱已不存在"),
    ("no job:{}", "The job does not exist any more", "任务已不存在"),
    ("no media with id {}", "The media item does not exist any more", "媒体已不存在"),
    ("no track with id {}", "The track does not exist any more", "轨道已不存在"),
    ("no track {}. Tracks: {}", "There is no track {0}", "没有轨道 {0}"),
    ("no transition on that edge", "There is no transition here", "这里没有转场"),
    ("no version {}", "There is no such version", "没有这个版本"),
    ("no keyframe{}", "There is no keyframe here", "这里没有关键帧"),
    ("{} has no keyframe there", "There is no keyframe here", "这里没有关键帧"),
    ("no subtitle track", "There is no subtitle track", "没有字幕轨道"),
    ("no subtitles found", "No subtitles found", "没有找到字幕"),
    ("no {} track is targeted{}", "No target track; click a track's name to make it one", "没有目标轨道；点按轨道名设为目标"),
    ("{} is locked, and it is the targeted {} track{}", "{0} is locked; unlock it or click another track's name to make it the target", "{0} 已锁定；请解锁，或点按其他轨道名设为目标"),
    ("{} is locked, and one of the sounds goes there{}", "{0} is locked, and one of the sounds goes there", "{0} 已锁定，而其中一路声音要放在那里"),
    (
        "no gap on {} can be closed: sync-locked tracks have clips in them",
        "{0}: other sync-locked tracks have clips there",
        "{0}：同步锁定的其他轨道在此处有片段",
    ),
    ("no free tracks", "No track is free here", "这里没有空闲的轨道"),
    ("track {} is locked{}", "Track {0} is locked", "轨道 {0} 已锁定"),
    ("{} on {} is linked to a clip on {}, which is locked{}", "{0} is linked to a clip on locked {2}", "{0} 与已锁定轨道 {2} 上的片段链接"),
    ("{} is locked{}", "{0} is locked", "{0} 已锁定"),
    (
        "not enough media in '{}': {} frames needed, {} available from the in point",
        "{0}: {1} frames needed, {2} available",
        "{0}：需要 {1} 帧，入点后只有 {2} 帧",
    ),
    ("cannot trim to {}: {}", "Cannot trim that far", "无法修剪到那里"),
    ("cannot extend to {}: {}", "Cannot extend that far", "无法延伸到那里"),
    ("cannot join: {}", "The clips do not continue each other here", "这里的两个片段不是直通剪辑"),
    ("cannot paste before the start of the timeline", "Not before the start of the timeline", "不能早于时间线开头"),
    ("cannot place before the start of the timeline", "Not before the start of the timeline", "不能早于时间线开头"),
    ("'{}' has no source range to slip", "{0} has no media to slip", "{0} 没有可滑移的素材"),
    ("'{}' has no speed: it is not footage", "{0} is not footage and has no speed", "{0} 不是素材，没有速度"),
    ("'{}' is retimed: set it to 100 % first", "{0} is retimed; set it to 100 % first", "{0} 已变速，请先恢复 100 %"),
    ("'{}' is offline{}", "{0} is offline", "{0} 离线"),
    ("'{}' has no moving picture", "{0} has no moving picture", "{0} 没有活动画面"),
    ("{} has no moving picture", "{0} has no moving picture", "{0} 没有活动画面"),
    ("'{}' has no sound", "{0} has no sound", "{0} 没有声音"),
    ("'{}' has no angle {}: it has {}", "{0} has no angle {1}", "{0} 没有机位 {1}"),
    ("'{}' has {}, which would be lost: reset that first", "{0} has {1}, which would be lost", "{0} 有拆分后会丢失的设置，先把它重置"),
    ("'{}' is not a compound clip", "{0} is not a compound clip", "{0} 不是复合片段"),
    ("'{}' is not a multicam clip", "{0} is not a multicam clip", "{0} 不是多机位片段"),
    ("'{}' is not a multicam timeline", "{0} is not a multicam timeline", "{0} 不是多机位时间线"),
    ("{} clips show angle {}: switch them to another one first", "{0} clips show angle {1}; switch them first", "{0} 个片段正在使用机位 {1}，请先切换"),
    ("'{}' and '{}' of angle '{}' were recorded at the same time{}", "{0} and {1} were recorded at the same time: they need angles of their own", "{0} 与 {1} 录制时间重叠，需要各自的机位"),
    ("'{}' and its recording '{}' both have {} settings{}", "{0} and its recording both have settings of their own: reset one of them", "{0} 与其机位素材都有设置，请先重置其一"),
    ("'{}' and its recording '{}' both have keyframes{}", "{0} and its recording both have keyframes: remove those of one", "{0} 与其机位素材都有关键帧，请先清除其一"),
    ("angle {} of '{}' recorded nothing here", "Angle {0} recorded nothing here", "机位 {0} 在此处没有录制"),
    ("nothing to put together: {}", "The recordings do not match: {0}", "素材无法对齐：{0}"),
    ("nothing matches '{}': {}", "Nothing matches {0}", "没有能与 {0} 对齐的内容"),
    ("nothing was attached: {}", "Nothing matches: {0}", "没有能匹配的内容：{0}"),
    ("switching by voice needs the sound of at least two angles{}", "Cutting by voice needs the sound of at least two angles, or faces that can be seen", "按声音切换需要至少两个机位有声音，或能看见人脸"),
    ("switching by voice needs sound: no angle of '{}' has any", "Cutting by voice needs sound: no angle of {0} has any", "按声音切换需要声音：{0} 的机位都没有声音"),
    ("{} is locked and has clips behind the edit, which could not follow{}", "{0} is locked: what lies there could not follow", "{0} 已锁定，上面的内容无法跟随"),
    ("'{}' plays every track of '{}' as one sound, which one clip of it cannot: choose another sound for it before flattening", "{0} plays every track of {1} as one sound: choose another sound for it before flattening", "{0} 把 {1} 的所有音轨作为一个声音播放：先为它另选声音，再平展"),
    ("takes one edit with keep_sync{}", "A ripple that keeps sync trims one edit at a time", "波纹保同步一次只能修剪一个剪辑点"),
    ("take {} '{}' is too short for this place{}", "Take {0} is too short for this place", "第 {0} 条太短，放不满此处"),
    ("the source of take {} '{}' is no longer in the project", "The media of take {0} was removed", "第 {0} 条的素材已移除"),
    ("'{}' has no takes", "{0} has no takes", "{0} 没有备选条次"),
    ("take {} is in use: choose another one first", "Take {0} is in use", "第 {0} 条正在使用"),
    ("'{}' has no sound for '{}'{}", "{0} has no sound for {1}", "{0} 没有可用于 {1} 的声音"),
    ("'{}' has not enough media to slip by {}: move it instead", "{0} has not enough media to slip that far", "{0} 的素材不足以滑移这么多"),
    ("'{}' belongs {} before the start of the timeline{}", "{0} belongs before the start of the timeline", "{0} 应位于时间线开头之前"),
    ("'{}' belongs from {} to {} on {}, where {}", "There is no room for {0} where it belongs ({1} on {3})", "{0} 应在的位置（{3} {1}）已有内容"),
    ("'{}' cannot be pasted here: the timeline would contain itself", "{0}: a timeline cannot contain itself", "{0}：时间线不能包含自己"),
    ("'{}' cannot be placed here: it would contain itself", "{0}: a timeline cannot contain itself", "{0}：时间线不能包含自己"),
    ("'{}' does not apply here", "{0} does not apply here", "{0} 不适用于这里"),
    ("'{}' cannot be set{}", "{0} cannot be set here", "{0} 不能在这里设置"),
    ("{} cannot be animated", "This value cannot be animated", "此数值不能设关键帧"),
    ("{}: {} is out of range", "Out of range", "超出范围"),
    ("{} must be between {} and {}", "Allowed {1} to {2}", "允许 {1} 到 {2}"),
    ("only clips on video tracks have a grade", "Only video clips have a grade", "只有视频片段可以调色"),
    ("audio clips have no grade{}", "Only video clips have a grade", "只有视频片段可以调色"),
    ("only video can be frozen", "Only video can be frozen", "只有视频可以冻结"),
    ("only correctors and effects have windows", "This node has no windows", "此节点不能添加窗口"),
    ("clip:{} has no grade yet{}", "The clip has no grade yet", "片段还没有调色"),
    ("clip:{} has no grade to save", "The clip has no grade yet", "片段还没有调色"),
    ("no grade copied{}", "No grade has been copied", "还没有拷贝调色"),
    ("no nodes to paste", "No nodes have been copied", "还没有拷贝节点"),
    ("choose a LUT first", "Choose a LUT first", "先选择 LUT"),
    ("mode=lut needs a lut", "Choose a LUT first", "先选择 LUT"),
    ("choose parallel or layer{}", "Parallel or layer", "选择并行或叠层"),
    ("a {} has no key input", "This node has no key input", "此节点没有键输入"),
    ("a {} takes at most {} inputs", "The mixer has no free input", "混合器没有空闲的输入"),
    ("a node cannot be put between itself", "A node cannot be put between itself", "节点不能连到自己"),
    ("select at least two clips to link", "Select two clips or more", "至少选择两个片段"),
    ("a subtitle needs a start of at least 0 and a positive duration", "A subtitle needs a duration", "字幕需要时长"),
    ("a speed ramp needs at least two points", "A speed ramp needs two points", "变速曲线至少需要两个点"),
    ("a marker must lie between 0 and {}", "Outside the timeline", "超出时间线"),
    ("a project needs a name", "A name is needed", "需要名称"),
    ("a timeline needs a name", "A name is needed", "需要名称"),
    ("a bin needs a name", "A name is needed", "需要名称"),
    ("a clip needs a name", "A name is needed", "需要名称"),
    ("a media item needs a name", "A name is needed", "需要名称"),
    ("a version needs a name of its own", "Another version has this name", "已有同名版本"),
    ("a bin cannot be inside itself", "A bin cannot be inside itself", "素材箱不能放进自己"),
    ("a smart bin shows what matches its search; nothing can be put into it", "Nothing can be put into a smart bin", "不能放入智能素材箱"),
    ("out must be after in{}", "Out must be after In", "出点必须在入点之后"),
    ("'to' must be after 'from'{}", "The end must be after the start", "结尾必须在开头之后"),
    ("from must be before to", "The end must be after the start", "结尾必须在开头之后"),
    ("a freeze frame needs at least one frame", "At least one frame", "至少一帧"),
    ("a gap needs a start of at least 0 and at least one frame", "At least one frame", "至少一帧"),
    ("'{}' is shorter than one frame", "Shorter than one frame", "短于一帧"),
    ("{} exists; pass overwrite=true{}", "{0} exists already", "{0} 已存在"),
    ("{} is being written by '{}' (job:{}); {}", "{0} is being written", "正在写入 {0}"),
    ("job:{} is being rendered; cancel it to change it", "The job is being rendered", "任务正在渲染"),
    ("job:{} has not been started{}", "The job has not been started", "任务还没有开始"),
    ("nothing waits in the queue{}", "Nothing waits in the queue", "队列中没有等待的任务"),
    ("its timeline is gone; choose another one", "The timeline of the job does not exist any more", "任务的时间线已不存在"),
    ("{} is not empty; choose another folder", "{0} is not empty", "{0} 不是空文件夹"),
    ("{} needs {} GB but only {} GB are free", "{0}: {1} GB needed, {2} GB free", "{0}：需要 {1} GB，只有 {2} GB 可用"),
    ("cannot write {}: {}", "{0} cannot be written", "无法写入 {0}"),
    ("cannot open {}: {}", "{0} cannot be opened", "无法打开 {0}"),
    ("cannot open {}", "{0} cannot be opened", "无法打开 {0}"),
    ("cannot create {}{}", "{0} cannot be created", "无法创建 {0}"),
    ("cannot copy {}{}", "{0} cannot be copied", "无法拷贝 {0}"),
    ("project file is damaged{}", "The project file is damaged", "项目文件已损坏"),
    ("{} is damaged{}", "{0} is damaged", "{0} 已损坏"),
    ("not a Pounce project", "Not a Pounce project", "不是 Pounce 项目"),
    ("not a valid project file{}", "Not a Pounce project", "不是 Pounce 项目"),
    ("project was saved by a newer Pounce{}", "Made by a newer version", "由较新版本创建"),
    ("project has never been saved{}", "The project has no file yet", "项目还没有文件"),
    ("nothing to undo: {} older steps are gone ({})", "Nothing to undo: {0} older steps are gone", "没有可撤销的操作：{0} 个较早的步骤已不在"),
    ("nothing to undo", "Nothing to undo", "没有可撤销的操作"),
    ("the state after '{}' cannot be read back and is no longer in the history{}", "The state after {0} cannot be read back and is no longer in the history", "“{0}”之后的状态无法读回，已不在历史记录中"),
    ("only {} MB are free on the disk", "Only {0} MB are free on the disk", "磁盘只剩 {0} MB"),
    ("the file of older steps has {} bytes instead of {}", "Its file is not whole", "它的文件不完整"),
    ("the file of older steps is damaged", "Its file is damaged", "它的文件已损坏"),
    ("they cannot be kept in a smaller form", "They take too much memory", "占用的内存太多"),
    ("nothing to redo", "Nothing to redo", "没有可重做的操作"),
    ("nothing to measure{}", "Nothing to measure", "没有可测量的内容"),
    ("nothing measured", "Nothing to measure", "没有可测量的内容"),
    ("it is silent", "It is silent", "没有声音"),
    ("its volume has keyframes", "Its volume has keyframes", "音量已有关键帧"),
    ("none of the {} clips can be normalised: {}", "The volume of these clips cannot be changed", "这些片段的音量不能调整"),
    ("project changed: expected revision {}", "The project changed meanwhile; try again", "项目刚刚有更改，请重试"),
    ("the edit would corrupt the project{}", "This edit is not possible here", "这里不能这样编辑"),
    ("'{}' would break the project: {}", "This edit is not possible here", "这里不能这样编辑"),
    // what no project can hold (`pn_model::load::beyond`)
    ("out of range: {}: its name has {} bytes, at most {} are possible{}", "The name is too long (at most {2} bytes)", "名称太长，最多 {2} 字节"),
    ("out of range: {}: its note has {} bytes, at most {} are possible{}", "The note is too long (at most {2} bytes)", "备注太长，最多 {2} 字节"),
    ("out of range: {}: its {} has {} bytes, at most {} are possible{}", "This is too long (at most {3} bytes)", "内容太长，最多 {3} 字节"),
    ("out of range: {}: {} has more than {} bytes{}", "The text is too long (at most {2} bytes)", "文本太长，最多 {2} 字节"),
    ("out of range: {}: {} is {}, possible are {} to {}; nothing was changed", "Allowed {3} to {4}", "允许 {3} 到 {4}"),
    ("not applied: '{}'{}, for which this was started, is not open any more; {}", "Not applied: “{0}” is not open any more", "未应用：“{0}”已不再打开"),
    ("{} {}s are called '{}': {}; name one by its id. Nothing was changed", "{0} objects are called “{2}”", "有 {0} 个对象叫“{2}”"),
    ("out of range: {} is {}, possible are {} to {}; nothing was changed", "Allowed {2} to {3}", "允许 {2} 到 {3}"),
    ("out of range: {}", "This value is not possible here", "这里不能用这个值"),
    ("'{}': {} is out of range: {} of at most {} ({} s) is possible{}", "At most {3}", "最长 {3}"),
    ("{}: a key at {} s is out of range{}", "No keyframe can lie there", "关键帧不能在那里"),
    ("{}: expected a number, not '{}'", "'{1}' is no number", "“{1}”不是数字"),
    ("{} must be {} to {}, not {}", "Allowed {1} to {2}", "允许 {1} 到 {2}"),
    ("cancelled{}", "Cancelled", "已取消"),
    ("damaged clipboard{}", "What is on the clipboard cannot be read", "剪贴板内容无法读取"),
    ("invalid render settings: {}", "These render settings do not go together", "这些渲染设置不能组合"),
    ("'{}' cannot be written; formats: {}", "{0} cannot be written", "不能写入 {0}"),
    ("media is missing", "The media is missing", "缺少媒体"),
    ("media:{} of clip:{} is missing", "The media is missing", "缺少媒体"),
    ("'{}': its media is gone", "{0}: the media is missing", "{0}：缺少媒体"),
    ("{}: '{}' is not a frame rate{}", "{1} is no frame rate", "{1} 不是帧率"),
    ("'{}' is not a frame rate{}", "{0} is no frame rate", "{0} 不是帧率"),
    ("{}/{} fps cannot be a timeline rate{}", "This is no rate for a timeline", "时间线不支持此帧率"),
    ("drop frame needs 29.97 or 59.94{}", "Drop frame needs 29.97 or 59.94", "丢帧时间码需要 29.97 或 59.94"),
    ("frame size {} is out of range{}", "This frame size is not possible", "不支持此画面尺寸"),
    ("nothing was recognised at {}", "Nothing was recognised there", "那里没有识别到内容"),
    ("clip:{} is not stabilised yet{}", "The clip is not stabilised yet", "片段还没有稳定"),
    ("'{}' is not an audio track", "{0} is not an audio track", "{0} 不是音频轨道"),
    ("no LUT at {}", "The LUT was not found", "找不到 LUT"),
    ("internal error{}", "An internal error; nothing was changed", "内部错误，没有更改"),
    ("no gesture", "Interrupted", "已中断"),
    ("nothing changed", "Nothing changed", "没有变化"),
    ("{}: {} cannot duck under itself{}", "{1} cannot duck under itself", "{1} 不能以自己触发闪避"),
    ("{}: {} cannot be its own key{}", "{1} is its own key already", "{1} 本来就以自己为侧链"),
    ("{}: {} cannot {}", "{1} cannot do that", "{1} 不能这样"),
    ("'{}' has no subtitles", "{0} has no subtitles", "{0} 没有字幕"),
    ("{} '{}' is a preset of {}; nothing was done", "{1} does not fit here: it is a preset of {2}", "{1} 不适用于这里"),
];
/// Why a colour space was recognised (pn_demux::detect).
const EVIDENCE: &[Line] = &[
    (
        "{} CaptureGammaEquation={}, CaptureColorPrimaries={}: the maker publishes no formula of this curve, its own LUT is right",
        "",
        "{0} CaptureGammaEquation={1}，CaptureColorPrimaries={2}：厂商没有公布这条曲线的公式，用其官方 LUT 才准确",
    ),
    ("{}: the maker publishes no formula of this curve, its own LUT is right", "", "{0}：厂商没有公布这条曲线的公式，用其官方 LUT 才准确"),
    (
        "{} 10-bit with BT.2020 primaries and no HLG transfer: N-Log (the file has no plain picture-mode tag)",
        "",
        "{0} 10 bit，BT.2020 原色，没有 HLG 标记：N-Log（文件没有明确的画面模式标记）",
    ),
    (
        "{} 10-bit tagged {}: SDR picture mode assumed. The file has no plain picture-mode tag; choose N-Log if the picture looks flat",
        "",
        "{0} 10 bit，标记 {1}：假定为 SDR 画面模式。文件没有明确的画面模式标记，画面发灰时请选 N-Log",
    ),
    ("{} 8-bit: Nikon records N-Log and HLG only in 10-bit", "", "{0} 8 bit：尼康只在 10 bit 下记录 N-Log 和 HLG"),
    ("Nikon Picture Control {}", "", "尼康优化校准 {0}"),
    ("Nikon: HLG transfer tag", "", "尼康：HLG 传递函数标记"),
    ("Nikon NCTG ColorSpace=BT.2100", "", "尼康元数据 ColorSpace=BT.2100"),
    ("DJI {}: HLG transfer tag", "", "大疆 {0}：HLG 传递函数标记"),
    (
        "DJI {} 10-bit HEVC without HLG tag: this model records 10-bit only in D-Log M or HLG (tagged {})",
        "",
        "大疆 {0} 10 bit HEVC，没有 HLG 标记：此机型只在 D-Log M 或 HLG 下记录 10 bit（标记 {1}）",
    ),
    ("D-Log M is an approximation: DJI publishes no formula", "", "D-Log M 是近似：大疆没有公布公式"),
    ("DJI {} 8-bit: normal colour (D-Log M and HLG are 10-bit)", "", "大疆 {0} 8 bit：普通色彩（D-Log M 和 HLG 为 10 bit）"),
    (
        "DJI {} 8-bit tagged {}: normal colour (D-Cinelike looks the same in the file)",
        "",
        "大疆 {0} 8 bit，标记 {1}：普通色彩（D-Cinelike 在文件里看不出区别）",
    ),
    (
        "DJI {} 10-bit tagged {}: the file does not say which colour mode was used (Normal or {}); DJI tags log footage as BT.709. Set the input to {} if the picture looks flat",
        "",
        "大疆 {0} 10 bit，标记 {1}：文件没有说明色彩模式（普通或 {2}）；大疆把 Log 素材也标为 BT.709。画面发灰时请把输入设为 {3}",
    ),
    ("DJI metadata ({}): default colour mode", "", "大疆元数据（{0}）：默认色彩模式"),
    ("DJI metadata ({}): D-Cinelike (flat Rec.709 look)", "", "大疆元数据（{0}）：D-Cinelike（平淡的 Rec.709 风格）"),
    ("DJI metadata ({}): colour mode {} ({})", "", "大疆元数据（{0}）：色彩模式 {1}（{2}）"),
    ("DJI metadata ({}): colour look {}", "", "大疆元数据（{0}）：色彩风格 {1}"),
    ("DJI metadata ({}): {}", "", "大疆元数据（{0}）：{1}"),
    (
        "DJI .SRT color_md=d_cinelike (a flat Rec.709 look, not a log curve)",
        "",
        "大疆 .SRT color_md=d_cinelike（平淡的 Rec.709 风格，不是 Log）",
    ),
    ("DJI .SRT color_md={} is unknown", "", "大疆 .SRT 的 color_md={0} 未知"),
    ("DJI .SRT color_md={}", "", "大疆 .SRT color_md={0}"),
    ("DJI ColorGammaSxS={} is unknown", "", "大疆 ColorGammaSxS={0} 未知"),
    ("DJI ColorGammaSxS={}", "", "大疆 ColorGammaSxS={0}"),
    ("DJI dbcm={} ({})", "", "大疆 dbcm={0}（{1}）"),
    (
        "a Pocket 4 has no D-Log2; if this is of a Pocket 4P, set the input to D-Log2",
        "",
        "Pocket 4 没有 D-Log2；如果是 Pocket 4P 拍的，请把输入设为 D-Log2",
    ),
    (
        "{} with BT.2020 matrix and unspecified transfer: Apple Log (the log extension is missing)",
        "",
        "{0}，BT.2020 矩阵且没有传递函数：Apple Log（缺少 Log 扩展）",
    ),
    ("QuickTime log transfer function '{}' is unknown", "", "QuickTime 的 Log 传递函数“{0}”未知"),
    ("QuickTime log transfer function '{}'", "", "QuickTime 的 Log 传递函数“{0}”"),
    ("{} CaptureGammaEquation={}, CaptureColorPrimaries={}", "", "{0} CaptureGammaEquation={1}，CaptureColorPrimaries={2}"),
    (
        "{} CaptureGammaEquation={} (S-Cinetone is a display-referred Rec.709 look)",
        "",
        "{0} CaptureGammaEquation={1}（S-Cinetone 是显示参考的 Rec.709 风格）",
    ),
    ("{} CaptureGammaEquation={}", "", "{0} CaptureGammaEquation={1}"),
    ("unusual gamut, S-Gamut3.Cine assumed", "", "色域少见，假定为 S-Gamut3.Cine"),
    ("S-Log1 has no own entry, S-Log2 is the closest", "", "没有 S-Log1，用最接近的 S-Log2"),
    ("unknown gamma, Rec.709 assumed", "", "曲线未知，假定为 Rec.709"),
    ("MXF picture descriptor: ARRI private transfer label, LogC4 assumed", "", "MXF 画面描述：ARRI 私有传递函数标签，假定为 LogC4"),
    ("MXF picture descriptor: {}", "", "MXF 画面描述：{0}"),
    ("Canon acquisition metadata: {}", "", "佳能采集元数据：{0}"),
    ("Canon CNLG: log gamma off", "", "佳能 CNLG：Log 曲线关闭"),
    ("Canon CNLG: {}", "", "佳能 CNLG：{0}"),
    ("camera XML CaptureGamma={}, CaptureGamut={}", "", "摄影机 XML CaptureGamma={0}，CaptureGamut={1}"),
    ("camera XML CaptureGamma={}", "", "摄影机 XML CaptureGamma={0}"),
    ("Fujifilm VideoRecordingMode=Normal (film simulation, Rec.709)", "", "富士 VideoRecordingMode=Normal（胶片模拟，Rec.709）"),
    ("Fujifilm VideoRecordingMode={} ({} assumed)", "", "富士 VideoRecordingMode={0}（假定为 {1}）"),
    ("Fujifilm VideoRecordingMode={}", "", "富士 VideoRecordingMode={0}"),
    ("the GP-Log grey point depends on the firmware", "", "GP-Log 的灰点随固件而变"),
    ("GoPro PTCL={}", "", "GoPro 元数据 PTCL={0}"),
    ("GP-Log2 (Mission 1 series)", "", "GP-Log2（Mission 1 系列）"),
    ("ARRI ColorGammaSxS={}", "", "ARRI 元数据 ColorGammaSxS={0}"),
    ("Gen 5 assumed", "", "假定为 Gen 5"),
    ("ProRes RAW: sensor data, developed into this space", "", "ProRes RAW：传感器数据，显影到这个色彩空间"),
    // (projects from before say it)
    ("ProRes RAW: sensor data, developed to linear light on decode", "", "ProRes RAW：传感器数据，解码时显影为线性光"),
    ("Blackmagic RAW decodes to Blackmagic Film Gen 5", "", "Blackmagic RAW 解码为 Blackmagic Film Gen 5"),
    // (before the pattern that it would match: the first that matches is taken)
    ("the MXF descriptor says the levels of video range, the stream full range", "", "MXF 描述符写明视频范围的电平，码流标记为全范围"),
    ("the {} says {}", "", "{0}标记为 {1}"),
    ("but {} says {}", "", "但“{0}”表示 {1}"),
    ("no colour tags or camera metadata: Rec.709 assumed", "", "没有色彩标记，也没有摄影机元数据：假定为 Rec.709"),
    ("{} colour tags {}: wide gamut with an unspecified curve, possibly log", "", "{0}色彩标记 {1}：广色域，曲线未注明，可能是 Log"),
    ("{} colour tags {} (SD colorimetry treated as Rec.709)", "", "{0}色彩标记 {1}（标清色度按 Rec.709 处理）"),
    ("{} colour tags {}: X'Y'Z' of digital cinema (SMPTE ST 428-1)", "", "{0}色彩标记 {1}：数字电影的 X'Y'Z'（SMPTE ST 428-1）"),
    (
        "{} colour tags {}: XYZ with transfer {}, which Pounce does not have: read as X'Y'Z' of SMPTE ST 428-1",
        "",
        "{0}色彩标记 {1}：XYZ 配传递特性 {2}，Pounce 没有这条曲线：按 SMPTE ST 428-1 的 X'Y'Z' 读取",
    ),
    ("{} colour tags {}", "", "{0}色彩标记 {1}"),
    (
        "cameras often tag log footage this way, check the input if the picture looks flat",
        "",
        "摄影机常这样标记 Log 素材，画面发灰时请检查输入",
    ),
    ("file name contains '{}' (no better evidence)", "", "文件名含“{0}”（没有更好的依据）"),
    ("DPX transfer characteristic {}", "", "DPX 传递特性 {0}"),
    ("Cineon files hold film log", "", "Cineon 文件存的是胶片 Log"),
    // stills
    ("OpenEXR header", "", "OpenEXR 文件头"),
    ("written by Pounce", "", "由 Pounce 写出"),
    (
        "color profile {}: a frame of a BT.709 movie, with the codes of that movie and read like it (macOS itself shows this profile with gamma 1.961)",
        "",
        "色彩描述文件 {0}：BT.709 影片的一帧，编码值与影片相同，按影片读取（macOS 自己以伽马 1.961 显示此描述文件）",
    ),
    ("unknown color profile {}, converted", "", "未知的色彩描述文件 {0}，已转换"),
    ("color profile {}", "", "色彩描述文件 {0}"),
    ("untagged image", "", "图片没有色彩标记"),
    // JPEG 2000 (media/src/imp/j2c.rs)
    ("a profile of digital cinema: X'Y'Z' of SMPTE ST 428-1", "", "数字电影的规格：SMPTE ST 428-1 的 X'Y'Z'"),
    ("the colour space of its JP2 header ({})", "", "JP2 文件头所写的色彩空间（{0}）"),
    ("a codestream says nothing of its colours: sRGB assumed", "", "码流没有写明色彩：假定为 sRGB"),
    ("drawn by the system", "", "由系统绘制"),
    ("camera RAW, developed into this space", "", "相机 RAW，显影到此色彩空间"),
    ("32 bits a channel are linear light", "", "每通道 32 位，为线性光"),
    // ranges
    ("code values span the full range although the stream is flagged video range", "", "编码值占满全范围，而码流标记为视频范围"),
    ("code values are video range although the stream is flagged full range", "", "编码值为视频范围，而码流标记为全范围"),
    ("container says full range", "", "容器标记为全范围"),
    ("container says video range", "", "容器标记为视频范围"),
    (
        "AVC-Intra in MXF without its levels: video range, although its stream is flagged full range (as P2 cameras, Avid and Premiere write it)",
        "",
        "MXF 中的 AVC-Intra 没有写明电平：按视频范围读取，虽然码流标记为全范围（P2 摄影机、Avid 和 Premiere 都这样写）",
    ),
    ("container says {} range, the stream {} range (stream used)", "", "容器标记为{0}范围，码流标记为{1}范围（以码流为准）"),
    ("no colour information{}", "", "没有色彩信息"),
    ("the gamut is not Cinema Gamut, check the input", "", "色域不是 Cinema Gamut，请检查输入"),
    // (projects from before say it)
    (
        "{}: Blackmagic has published the formula of Gen 5 only, which is shown; the LUT for this camera is right",
        "",
        "{0}：Blackmagic 只公布了 Gen 5 的公式，按它显示；用此机型的 LUT 才准确",
    ),
];
/// Words inside evidence.
const PARTS: &[(&str, &str)] = &[
    ("Sony sidecar XML", "索尼附带 XML"),
    ("Sony NRTM", "索尼 NRTM"),
    ("Sony acquisition metadata", "索尼采集元数据"),
    ("MXF picture descriptor", "MXF 画面描述"),
    ("file", "文件"),
    ("container", "容器"),
    ("full", "全"),
    ("video", "视频"),
    ("stream", "码流"),
    ("frame header", "帧头"),
    ("Apple device", "苹果设备"),
    ("unspecified", "未注明"),
    ("other", "其他"),
    ("log", "Log"),
    ("H.264", "H.264"),
    ("HEVC", "HEVC"),
    ("ProRes", "ProRes"),
];
/// Parts of `text` where `pattern` has {}.
pub(crate) fn take<'a>(pattern: &str, text: &'a str) -> Option<Vec<&'a str>> {
    let mut bits = pattern.split("{}");
    let mut rest = text.strip_prefix(bits.next()?)?;
    let mut out = vec![];
    let tail: Vec<&str> = bits.collect();
    for (i, b) in tail.iter().enumerate() {
        let at = if b.is_empty() && i + 1 == tail.len() {
            rest.len()
        } else if i + 1 == tail.len() {
            // the end of the pattern is the end of the text
            rest.len().checked_sub(b.len()).filter(|n| rest.is_char_boundary(*n) && rest.ends_with(b))?
        } else {
            rest.find(b)?
        };
        out.push(&rest[..at]);
        rest = &rest[at + b.len()..];
    }
    rest.is_empty().then_some(out)
}
/// The words of a line in the language of the interface. A line without English of its own shows the message itself in English; in the other
/// languages its pattern, numbered, is its English.
pub(crate) fn line(p: &str, en: &'static str, zh: &'static str) -> String {
    match lang() {
        Lang::Zh => zh.into(),
        Lang::En => if en.is_empty() { zh } else { en }.into(),
        l if en.is_empty() => {
            let p = numbered(p);
            pn_ui::i18n::listed(l, &p, zh).map_or(p, str::to_string)
        }
        l => pn_ui::i18n::in_lang(l, en, zh).into(),
    }
}
/// "{} is {}" as "{0} is {1}".
pub(crate) fn numbered(p: &str) -> String {
    let mut o = String::with_capacity(p.len() + 4);
    for (i, part) in p.split("{}").enumerate() {
        if i > 0 {
            o += &format!("{{{}}}", i - 1);
        }
        o += part;
    }
    o
}
/// The parts as a person reads them: a number is written as the language writes it, a name stays. That it is a name the message says: it stands in
/// quotation marks, is a path, or follows the word of something that has names or versions.
pub(crate) fn parts<'a>(pattern: &str, text: &'a str) -> Option<Vec<Cow<'a, str>>> {
    const NAMED: [&str; 11] = ["'", "version ", "FBX ", "bus ", "buses: ", "track ", "template ", "format ", "format: ", "named ", "."];
    let named = |before: &str| NAMED.iter().any(|n| before.ends_with(n));
    Some(take(pattern, text)?.into_iter().zip(pattern.split("{}")).map(|(p, before)| if named(before) { p.into() } else { pn_ui::i18n::number(p) }).collect())
}
pub(crate) fn fill(words: &str, parts: &[String]) -> String {
    pn_ui::i18n::fill(words, |k| parts.get(k.parse::<usize>().ok()?).map(String::as_str))
}
pub(crate) fn find(table: &[Line], text: &str, word: impl Fn(&str) -> String) -> Option<String> {
    table.iter().find_map(|(p, en, zh)| {
        let parts: Vec<String> = parts(p, text)?.iter().map(|x| word(x)).collect();
        Some(fill(&line(p, en, zh), &parts))
    })
}
/// What is said to agents behind what a person is told.
const TO_AGENTS: [&str; 9] = [". Valid", ". Use ", ". Did you mean", ". Similar", ". List with", ". There are", "; use ", "; list with", "; valid"];
/// English that says something: a sentence, not a name or a list of names. (What has no words here is one in no other language.)
fn prose(p: &str) -> bool {
    const LITTLE: [&str; 46] = [
        "a", "an", "the", "is", "are", "was", "were", "be", "has", "have", "had", "not", "no", "cannot", "can", "could", "does", "do", "did", "must", "may", "needs", "it", "its", "that", "this", "which", "with", "without", "of", "to",
        "in", "at", "on", "for", "from", "by", "only", "than", "there", "such", "missing", "expected", "invalid", "unexpected", "nothing",
    ];
    // (a file is called as it is called)
    let file = p.starts_with(['/', '~']) || p.rsplit_once('.').is_some_and(|(_, e)| (2..=5).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric()));
    let words: Vec<&str> = p.split_whitespace().map(|w| w.trim_matches([',', '.', ';', ':', '(', ')', '\'', '"'])).filter(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_lowercase() || matches!(c, '-' | '\''))).collect();
    !file && words.len() > 2 && words.iter().filter(|w| LITTLE.contains(w)).count() > 1
}
/// The words of a line without its last part, where a reason stands there behind a colon or in brackets.
fn unexplained(words: &str, hole: &str) -> Option<String> {
    let end = |c: char| matches!(c, ')' | '）' | '.' | '。');
    let before = words.trim_end_matches(end).strip_suffix(hole)?;
    let t = before.trim_end_matches([' ', '\u{a0}', '\u{202f}']);
    let t = t.strip_suffix([':', '：', '(', '（'])?.trim_end_matches([' ', '\u{a0}', '\u{202f}']);
    // (what only leads there goes too: "…, there are: ")
    let t = match t.rsplit_once(['，', '；', ',', ';']) {
        Some((a, b)) if b.split_whitespace().count() < 3 && b.chars().count() < 16 => a,
        _ => t,
    };
    (!t.is_empty()).then(|| t.to_string())
}
/// The sentence for people of a refusal, whole in the language that is shown. What its parts say in English (the reason inside of a reason) has its own words or is
/// left out; where the sentence is none without it, it is not said at all.
fn refusal(table: &[Line], text: &str) -> Option<String> {
    table.iter().find_map(|(p, en, zh)| {
        let found = parts(p, text)?;
        // (a sentence that begins with a name does not begin with what was being done, and to which file, "could not import: /a/b.af: b.af is …": the reason is looked at alone)
        let doing = |(head, cause): (&str, &str)| around(head) || head.starts_with('/') && (p.starts_with("{}: {}") || parts(p, cause).is_some());
        if p.starts_with("{}") && text.split_once(": ").is_some_and(doing) {
            return None;
        }
        let mut words = line(p, en, zh);
        let mut said = Vec::with_capacity(found.len());
        for (i, (x, before)) in found.iter().zip(p.split("{}")).enumerate() {
            let hole = format!("{{{i}}}");
            // (what stands in quotation marks is a name, unless there is more than one thing in them)
            let named = before.ends_with('\'') && !x.contains("' ");
            let x = if named { x } else { TO_AGENTS.iter().filter_map(|a| x.find(a)).min().map_or(&**x, |n| &x[..n]) };
            let plain = !words.contains(&hole) || named || lang() == Lang::En || !x.contains(' ');
            // (a reason has its own words)
            match if plain { None } else { error(x) } {
                Some(t) => said.push(t),
                None if plain || !prose(x) => said.push(in_units(short(x)).into_owned()),
                // (one word is the name of something, and says nothing alone: "sky: …")
                None if p.split("{}").flat_map(str::split_whitespace).count() < 2 => return None,
                None => {
                    words = unexplained(&words, &hole)?;
                    said.push(String::new())
                }
            }
        }
        Some(fill(&words, &said))
    })
}
/// The link of an error chain that says what was being done.
fn around(head: &str) -> bool {
    [crate::refusals_deep::AROUND, crate::refusals_exchange::AROUND].into_iter().flatten().any(|l| take(l.0, head).is_some())
}
/// An amount with its unit as the language calls it ("8 stops").
fn in_units(p: &str) -> Cow<'_, str> {
    const UNITS: [(&str, &str); 4] = [("stops", "档"), ("frames", "帧"), ("seconds", "秒"), ("pixels", "像素")];
    let unit = p.rsplit_once(' ').filter(|x| x.0.ends_with(|c: char| c.is_ascii_digit())).and_then(|(n, u)| Some((n, UNITS.iter().find(|x| x.0 == u)?)));
    unit.map_or(p.into(), |(n, (en, zh))| format!("{n} {}", pn_ui::i18n::pick(en, zh)).into())
}
/// A name that was emptied: it stays what it was, and that is said. (What has none of its own yet has nothing to keep.)
pub fn needs_name(s: &mut crate::session::Session, ui: &mut pn_ui::prelude::Ui, typed: &str, was: &str) -> bool {
    use pn_ui::prelude::{Toast, ToastKind};
    let needs = typed.trim().is_empty() && !was.is_empty();
    if needs {
        s.toast(ui, Toast::new(ToastKind::Warn, pn_ui::i18n::tr("said.needs_name").text));
    }
    needs
}
/// Why a compound clip would differ from what it is made of (`edit::make_compound_with`).
const WHOLE: &[Line] = &[
    ("{} lies between its clips and stays outside", "{0} lies between the clips and stays outside", "{0} 夹在这些片段之间，留在外面"),
    ("{} lies over the pictures and under the subtitles of it, and stays outside", "{0} lies between its pictures and its subtitles", "{0} 夹在画面和字幕之间，留在外面"),
    ("{} lies under a part of it and {} over another, and both stay outside", "{0} lies under a part of it and {1} over another", "{0} 在一部分之下，{1} 在另一部分之上"),
    ("{} works on what is behind the pictures, and inside there is nothing", "{0} works on what is behind the pictures, and inside there is nothing", "{0} 作用于画面后面的内容，复合片段里没有"),
    ("{} works on {}, which stays outside", "{0} works on {1}, which stays outside", "{0} 作用于留在外面的 {1}"),
    ("the effects of {} work on what is on that track alone", "The effects of {0} work on what is on that track alone", "{0} 的轨道效果只作用于该轨道的画面"),
    ("{} ducks under {}, where clip:{} stays outside", "{0} ducks under {1}, part of which stays outside", "{0} 按 {1} 闪避，而 {1} 有片段留在外面"),
    ("{} ducks under {}, whose sound goes inside", "{0} ducks under {1}, whose sound goes inside", "{0} 按 {1} 闪避，而 {1} 的声音进了里面"),
    ("clip:{} stays outside, on {}, whose gate, dynamics or effects work on it and on what goes inside as one", "The gate, dynamics or effects of {1} work on these clips and the ones beside them as one", "{1} 的噪声门、动态或效果同时作用于这些片段和相邻片段"),
    ("the transition between clip:{} and clip:{} {}", "A transition to a neighbour that stays outside cannot stay as it is", "与留在外面的相邻片段之间的转场无法保持原样"),
    ("clip:{} is held at the end of its media in a transition at the edge", "A transition at the edge holds the last picture of its media", "边缘的转场停在素材的最后一帧"),
];
/// The first reason in words, and how many more there are.
fn whole(e: &str) -> Option<String> {
    const OF: [(&str, &str); 2] = [("as a compound clip this would look or sound different: ", "said.whole"), ("as a composition this would look different: ", "said.whole_comp")];
    let (list, of) = OF.iter().find_map(|o| Some((e.split_once(o.0)?.1, o.1)))?;
    let list = list.split(". force=true").next()?;
    let all: Vec<&str> = list.split("; ").collect();
    let name = |p: &str| p.split_once(" on ").filter(|x| x.0.starts_with("clip:")).map_or(p, |x| x.1).to_string();
    let first = find(WHOLE, all[0], name).unwrap_or_else(|| all[0].to_string());
    let w = pn_ui::i18n::trf(of, &[("why", &first)]);
    Some(if all.len() > 1 { pn_ui::i18n::trf("said.more", &[("why", &w), ("n", &(all.len() - 1).to_string())]) } else { w })
}
/// All sentences, in the order in which they are tried. (Those of working together are more particular than what they are like.)
const TABLES: [&[Line]; 17] = [crate::refusals_others::REFUSED, crate::refusals_together::REFUSED, crate::refusals_outside::REFUSED, crate::refusals_devices::REFUSED, crate::refusals_hand::REFUSED, ERRORS, crate::refusals_photo::REFUSED, crate::refusals::REFUSED, crate::refusals_cut::REFUSED, crate::refusals_more::REFUSED, crate::refusals_rest::REFUSED, crate::refusals_made::REFUSED, crate::refusals_deep::REFUSED, crate::refusals_colour::REFUSED, crate::refusals_formulas::REFUSED, crate::refusals_exchange::REFUSED, crate::refusals_outside::LAST];
/// What of an error chain says why, as a sentence for people. None: not known here.
pub fn error(e: &str) -> Option<String> {
    if let Some(w) = whole(e) {
        return Some(w);
    }
    let mut rest = e.trim();
    loop {
        if let Some(t) = TABLES.iter().find_map(|l| refusal(l, rest)) {
            return Some(match system(e) {
                Some(w) => format!("{t}{}{w}", pn_ui::i18n::pick(": ", "：")),
                None => t,
            });
        }
        // from the context to the cause
        let Some((_, cause)) = rest.split_once(": ") else { break };
        rest = cause;
    }
    // what it was done to, where the cause has no words of its own
    let mut rest = e.trim();
    loop {
        let (head, cause) = rest.split_once(": ").map_or((rest, None), |(h, c)| (h, Some(c)));
        if let Some(t) = refusal(crate::refusals_deep::AROUND, head).or_else(|| refusal(crate::refusals_exchange::AROUND, head)) {
            return Some(match system(e) {
                Some(w) => format!("{t}{}{w}", pn_ui::i18n::pick(": ", "：")),
                None => t,
            });
        }
        rest = cause?;
    }
}
/// Reasons of the system, by their number (errno). It names them in English, also in a Chinese interface.
const SYSTEM: &[(&[i32], &str, &str)] = &[
    (&[1, 13], "no permission", "没有权限"),
    (&[2], "it is not there", "文件或文件夹不存在"),
    (&[5, 6, 19, 57], "the disk does not answer", "磁盘没有响应"),
    (&[17], "it exists already", "已存在同名文件"),
    (&[20, 21], "it is a folder, or lies in no folder", "位置不对"),
    (&[28, 69], "the disk is full", "磁盘已满"),
    (&[30], "the disk is read-only", "磁盘是只读的"),
    (&[24], "too many open files", "打开的文件太多"),
    (&[60, 64, 65], "the server does not answer", "服务器没有响应"),
    (&[63], "the name is too long", "名称太长"),
];
fn system(e: &str) -> Option<&'static str> {
    // (`output::changeable`)
    for (said, en, zh) in [("it is locked (operation not permitted)", "the file is locked", "文件已锁定"), ("it is read-only (its permissions)", "the file is read-only", "文件是只读的")] {
        if e.contains(said) {
            return Some(pn_ui::i18n::pick(en, zh));
        }
    }
    let n: i32 = e.rsplit_once("(os error ")?.1.split(')').next()?.parse().ok()?;
    let s = SYSTEM.iter().find(|s| s.0.contains(&n))?;
    Some(pn_ui::i18n::pick(s.1, s.2))
}
/// Why a file could not be written, where its path is named already.
pub fn why(e: &str) -> String {
    system(e).map(String::from).unwrap_or_else(|| told(e))
}
/// Why something was not done, whole in the language that is shown: what has no words here is in the log, as it was said.
pub fn told(e: &str) -> String {
    match error(e).or_else(|| system(e).map(String::from)) {
        Some(t) => t,
        // (words of the language itself: of a file, of a person, or said here already)
        None if lang() == Lang::En || e.is_empty() || !prose(e) => e.to_string(),
        None => {
            static SAID: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(vec![]);
            let mut l = SAID.lock().unwrap_or_else(|x| x.into_inner());
            if l.len() < 200 && !l.iter().any(|x| x == e) {
                pn_base::logw!("said", "{e}");
                l.push(e.to_string())
            }
            pn_ui::i18n::tr("said.in_log").text.into()
        }
    }
}
/// Who has the project open, in words.
pub fn holder(h: &str) -> String {
    const WHO: &[Line] = &[
        ("{} (process {} on {}, since {})", "{0} on {2} (since {3})", "{2} 上的 {0}（{3} 起）"),
        ("{} (process {} on {})", "{0} on {2}", "{2} 上的 {0}"),
        ("{} (process {}, since {})", "{0} (since {2})", "{0}（{2} 起）"),
        ("{} (process {})", "{0}", "{0}"),
    ];
    find(WHO, h, str::to_string).unwrap_or_else(|| h.to_string())
}
/// A path as people name it.
fn short(p: &str) -> &str {
    // (a command by its name)
    match crate::registry::CMDS.iter().find(|d| d.id == p) {
        Some(d) => d.name(),
        None if p.starts_with('/') => pn_base::file_name(p),
        None => p,
    }
}
/// The words for a plate beside the pointer, which has no room for more.
pub fn plate(e: &str) -> String {
    error(e).unwrap_or_else(|| if lang() != Lang::En { pn_ui::i18n::tr("said.impossible").text.into() } else { e.to_string() })
}
/// Name of a colour space.
pub fn space(d: &pn_color::SpaceDef) -> &'static str {
    pn_ui::i18n::pick(d.name, d.zh())
}
/// Why a colour space was recognised.
pub fn evidence(e: &str) -> String {
    let l = lang();
    if l == Lang::En {
        return e.to_string();
    }
    let one = |p: &str| PARTS.iter().find(|x| x.0 == p).map_or(p, |x| pn_ui::i18n::pick(x.0, x.1)).to_string();
    let word = |p: &str| p.split('/').map(one).collect::<Vec<_>>().join("/");
    let (v, mut out) = (e.split("; ").collect::<Vec<_>>(), vec![]);
    let mut i = 0;
    while i < v.len() {
        // what one source says against another
        if let Some([a, b]) = take("but {} says {}", v[i]).as_deref() {
            let b = pn_color::input_space(b).map_or(b.to_string(), |d| space(d).to_string());
            out.extend(EVIDENCE.iter().find(|l| l.0 == "but {} says {}").map(|l| fill(&line(l.0, l.1, l.2), &[evidence(a), b])));
            i += 1;
            continue;
        }
        // (a sentence may have a semicolon in itself)
        let whole = (2..=v.len() - i).rev().find_map(|n| {
            let l: Vec<Line> = EVIDENCE.iter().filter(|l| l.0.matches("; ").count() == n - 1).copied().collect();
            Some((n, find(&l, &v[i..i + n].join("; "), word)?))
        });
        let (n, t) = whole.unwrap_or_else(|| (1, find(EVIDENCE, v[i], word).unwrap_or_else(|| v[i].to_string())));
        out.push(t);
        i += n;
    }
    out.join(if matches!(l, Lang::Zh | Lang::Ja) { "；" } else { "; " })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_ui::i18n::set_thread_lang;
    #[test]
    fn patterns() {
        assert_eq!(take("a {} b {}", "a 1 b 2"), Some(vec!["1", "2"]));
        assert_eq!(take("{} is locked{}", "track V1 is locked: unlock it"), Some(vec!["track V1", ": unlock it"]));
        assert_eq!(take("no clip:{}", "no clip:7 in this timeline"), Some(vec!["7 in this timeline"]));
        assert_eq!(take("x", "xy"), None);
        assert_eq!(take("'{}' has no sound", "'片段' has no sound"), Some(vec!["片段"]));
    }
    /// What a message says is a number is written as the language writes it; a name stays as it was given.
    #[test]
    fn names_stay_and_numbers_follow_the_language() {
        set_thread_lang(Some(Lang::De));
        for (e, want) in [
            ("'5.1' is offline", "5.1"),
            ("'24.12' is offline", "24.12"),
            ("cannot open /a/1.5: gone", "1.5"),
            ("version 6.1 of FBX: 7.0 and later are read", "6.1"),
            ("/a/b needs 1.5 GB but only 0.25 GB are free", "1,5 GB"),
            ("/a/b needs 1.5 GB but only 0.25 GB are free", "0,25 GB"),
            ("exposure must be -8 to 8.5 stops, not 9.5", "8,5"),
        ] {
            let said = error(e).unwrap_or_default();
            assert!(said.contains(want), "{e}: {said}");
        }
        set_thread_lang(None);
    }
    #[test]
    fn errors_in_both_languages() {
        for (l, want) in [(Lang::Zh, "没有选中片段"), (Lang::En, "No clip is selected")] {
            set_thread_lang(Some(l));
            assert_eq!(error("'clips' matched no clips. Use ids like \"clip:12\"").as_deref(), Some(want));
            assert_eq!(error("ops[0] (edit) failed; nothing was applied: no clips given").as_deref(), Some(want));
            assert_eq!(error("fx: 'clips' is an empty list and names nothing; leave it out for what is meant without it, or name what is meant").as_deref(), Some(want));
        }
        for (l, want) in [(Lang::Zh, "没有选中任何对象"), (Lang::En, "Nothing is chosen for this")] {
            set_thread_lang(Some(l));
            assert_eq!(error("render: 'jobs' is an empty list and names nothing; leave it out for what is meant without it, or name what is meant").as_deref(), Some(want));
        }
        set_thread_lang(Some(Lang::Zh));
        assert_eq!(
            error("not enough media in 'C003': 24 frames needed, 10 available from the in point").as_deref(),
            Some("C003：需要 24 帧，入点后只有 10 帧")
        );
        for (e, zh) in [
            ("out of range: timeline 5 'x': its name has 5000 bytes, at most 4096 are possible; nothing was changed", "名称太长，最多 4096 字节"),
            ("out of range: clip 8 'a: b' on track V1 of 'T': text has more than 1048576 bytes; nothing was changed", "文本太长，最多 1048576 字节"),
            ("out of range: media 1 'm': exposure is 9, possible are -8 to 8; nothing was changed", "允许 -8 到 8"),
            ("exposure must be -8 to 8 stops, not 9.3e18", "允许 -8 到 8 档"),
            ("out of range: clip 8 'x' on track V1 of 'T': fades fit into their clip; nothing was changed", "这里不能用这个值"),
        ] {
            assert_eq!(error(e).as_deref(), Some(zh), "{e}");
        }
        assert_eq!(error("something new"), None);
        set_thread_lang(None);
    }
    /// Languages of the interface but English.
    const OTHERS: [Lang; 6] = [Lang::Zh, Lang::Ja, Lang::Ko, Lang::De, Lang::Es, Lang::Fr];
    /// Three words in a row that the English sentence has too.
    fn english(said: &str, e: &str) -> bool {
        let words = |s: &str| -> Vec<String> { s.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').filter(|w| w.len() > 1 && w.starts_with(|c: char| c.is_ascii_alphabetic())).map(str::to_lowercase).collect() };
        let (a, b) = (words(said), words(e));
        a.windows(3).any(|w| b.windows(3).any(|x| x == w))
    }
    /// A refusal is whole in the language that is shown: what agents are told besides, and reasons that have no words here, are not in it; a reason that has words is. Names stay.
    #[test]
    fn no_refusal_is_half_english() {
        for e in [
            "unknown parameter 'sise' in title. Valid: text, font, weight, italic, size",
            "unknown parameter 'sise' in clip_video",
            "unknown parameter 'sise' for clip:12. Use param_get(target, all=true) to list them.",
            "unknown parameter(s) sise for this target. Did you mean size. Use param_get(target, all=true) to list them.",
            "ops[0] (param_set) failed; nothing was applied: unknown parameter 'sise' in title. Valid: text, font, weight, italic, size",
        ] {
            for l in OTHERS.into_iter().chain([Lang::En]) {
                set_thread_lang(Some(l));
                let t = why(e);
                assert!(t.contains("sise") && !t.contains("Valid") && !t.contains("param_get") && !t.contains("weight") && !t.contains("title"), "{l:?}: {t}");
            }
        }
        // (a part that is said ends where agents are told something)
        for l in OTHERS.into_iter().chain([Lang::En]) {
            set_thread_lang(Some(l));
            let t = why("value of sise. Valid: 1, 2, 3");
            assert!(t.contains("sise") && !t.contains("Valid") && !t.contains('3'), "{l:?}: {t}");
        }
        for e in ["nothing was changed: the other one is not there at all", "it cannot be loaded: there is no such thing in the file", "sky: what it needs is not there", "this is of no use to anybody and has no words here"] {
            for l in OTHERS {
                set_thread_lang(Some(l));
                assert!(!english(&why(e), e) && !why(e).is_empty(), "{l:?}: {}", why(e));
                assert!(!english(&told(e), e), "{l:?}: {}", told(e));
            }
        }
        set_thread_lang(Some(Lang::En));
        assert_eq!(why("this is of no use to anybody and has no words here"), "this is of no use to anybody and has no words here");
        set_thread_lang(Some(Lang::Zh));
        for (e, zh) in [
            ("unknown parameter 'sise' in title. Valid: text, font", "这里没有参数 sise"),
            ("nothing was changed: no clips given", "没有选中片段"),
            ("could not import: /Users/x/a b/Poster.afphoto: Poster.afphoto is a document that only Affinity reads: export it there as PSD, which keeps its layers, or as PDF, SVG or TIFF, and import that file", "Poster.afphoto 是 Affinity 文档"),
            ("nothing was changed: the other one is not there at all", "没有任何改动"),
            ("this is of no use to anybody and has no words here", "原因见日志"),
            ("'the long way to the sea in a day' is offline", "the long way to the sea in a day"),
            ("素材已损坏", "素材已损坏"),
            ("E-1204", "E-1204"),
        ] {
            assert!(why(e).contains(zh) && (zh.contains(' ') || !english(&why(e), e)), "{e}: {}", why(e));
        }
        set_thread_lang(None);
    }
    /// What was being done, and to which file, is said before a reason to agents: a person is told the reason, as it is said alone, and nothing of the two is run together.
    #[test]
    fn a_reason_is_the_same_behind_what_was_being_done() {
        let (mut all, mut bad) = (0, vec![]);
        for l in [Lang::En, Lang::Zh, Lang::De] {
            set_thread_lang(Some(l));
            for (p, ..) in TABLES.iter().copied().flatten() {
                let e = p.replace("{}", "N.mov");
                let Some(alone) = error(&e) else { continue };
                for before in ["could not import: /Users/x/a b/N.mov: ", "importing N.mov: "] {
                    all += 1;
                    let behind = error(&format!("{before}{e}")).unwrap_or_default();
                    // (another sentence may name the file; none has a piece of what was being done in it)
                    let pieces = ["could", "import", "无法导入", "importiert", "/", "/Users", "a b"];
                    if behind != alone && (behind.is_empty() || behind.starts_with(' ') || pieces.iter().any(|x| behind.contains(x) && !alone.contains(x))) {
                        bad.push(format!("{l:?} {before}{e}\n    {alone}\n    {behind}"))
                    }
                }
            }
        }
        set_thread_lang(None);
        assert!(all > 5000 && bad.is_empty(), "{} of {all}\n{}", bad.len(), bad.into_iter().take(60).collect::<Vec<_>>().join("\n"));
    }
    /// The same of every sentence there is: whatever stands in it where no name does, a sentence of English is not passed on.
    #[test]
    fn no_sentence_passes_english_on() {
        const REASON: &str = "what is not there cannot be of any use to it";
        let (mut all, mut bad) = (0, vec![]);
        for l in OTHERS {
            set_thread_lang(Some(l));
            for (p, ..) in TABLES.iter().copied().flatten() {
                let n = p.matches("{}").count();
                for k in 0..n {
                    let mut i = 0;
                    let e = p.split("{}").map(|b| { i += 1; if i > n { b.to_string() } else { format!("{b}{}", if i - 1 == k && !b.ends_with('\'') { REASON } else { "7" }) } }).collect::<String>();
                    all += 1;
                    if error(&e).is_some_and(|t| english(&t, REASON)) {
                        bad.push(format!("{l:?} {p}: {}", error(&e).unwrap_or_default()))
                    }
                }
            }
        }
        set_thread_lang(None);
        bad.sort();
        bad.dedup();
        assert!(all > 5000 && bad.is_empty(), "{all}\n{}", bad.join("\n"));
    }
    #[test]
    fn the_system_and_other_computers_in_both_languages() {
        let denied = "cannot write /a/v.pounce: Permission denied (os error 13)";
        for (e, en, zh) in [
            ("cannot write /a/v.pounce: it is read-only (its permissions); it stays as it is until they are changed", "the file is read-only", "文件是只读的"),
            ("cannot write /a/v.pounce: it is locked (operation not permitted); it stays as it is until it is unlocked", "the file is locked", "文件已锁定"),
        ] {
            for (l, w) in [(Lang::En, en), (Lang::Zh, zh)] {
                set_thread_lang(Some(l));
                assert!(why(e).contains(w), "{}", why(e));
            }
        }
        let held = "/a/v.pounce is open in Pounce (process 1 on Other-Mac, since 2026-11-26 05:40:42); nothing was written. project(op=save_as) …";
        for (l, w, e, h, who) in [
            (Lang::Zh, "没有权限", "无法写入 v.pounce：没有权限", "Other-Mac 上的 Pounce 从 2026-11-26 05:40:42 起打开着项目", "Other-Mac 上的 Pounce（2026-11-26 05:40:42 起）"),
            (Lang::En, "no permission", "v.pounce cannot be written: no permission", "Pounce on Other-Mac has the project open since 2026-11-26 05:40:42", "Pounce on Other-Mac (since 2026-11-26 05:40:42)"),
        ] {
            set_thread_lang(Some(l));
            assert_eq!((why(denied).as_str(), error(denied).as_deref()), (w, Some(e)));
            assert_eq!((why(held).as_str(), error(held).as_deref()), (h, Some(h)));
            assert_eq!(holder("Pounce (process 1 on Other-Mac, since 2026-11-26 05:40:42)"), who);
        }
        set_thread_lang(Some(Lang::Zh));
        assert_eq!(error("project file is damaged: object 5 'x': dur: y").as_deref(), Some("项目文件已损坏"));
        assert_eq!(holder("somebody"), "somebody");
        set_thread_lang(None);
    }
    #[test]
    fn evidence_in_chinese() {
        set_thread_lang(Some(Lang::Zh));
        let e = evidence("NIKON Z f 10-bit with BT.2020 primaries and no HLG transfer: N-Log (the file has no plain picture-mode tag)");
        assert!(e.starts_with("NIKON Z f 10 bit") && !e.contains("primaries"), "{e}");
        let e = evidence("Sony NRTM CaptureGammaEquation=s-log3-cine, CaptureColorPrimaries=s-gamut3-cine");
        assert_eq!(e, "索尼 NRTM CaptureGammaEquation=s-log3-cine，CaptureColorPrimaries=s-gamut3-cine");
        let e = evidence("DJI metadata (dvtm_pm320.proto): D-Log M; but file colour tags 1-1-1 says rec709");
        assert!(e.starts_with("大疆元数据") && e.contains("；但"), "{e}");
        let e = evidence("DJI metadata (dvtm_Mini4_Pro.proto): D-Log M; D-Log M is an approximation: DJI publishes no formula");
        assert!(e.ends_with("；D-Log M 是近似：大疆没有公布公式"), "{e}");
        let d = pn_color::find_space("dlogm").unwrap();
        assert_eq!(space(d), "DJI D-Log M（近似）");
        set_thread_lang(Some(Lang::En));
        assert_eq!(space(d), "DJI D-Log M (approximation)");
        assert!(evidence("D-Log M is an approximation: DJI publishes no formula").contains("approximation"));
        set_thread_lang(None);
    }
    /// The texts of a source that are sentences of evidence, with X for what varies: those in the lines with one of these marks, or in a part of it.
    fn written(src: &str, marks: &[&str]) -> Vec<String> {
        let src = src.split("#[cfg(test)]").next().unwrap_or("");
        let (mut out, mut why) = (vec![], String::new());
        for l in src.lines().filter(|l| marks.iter().any(|m| l.contains(m)) && !["ensure!(", "bail!(", "context("].iter().any(|x| l.contains(x)) && !l.trim_start().starts_with("//")) {
            // (the first ones are the space, how sure it is, a name, the range)
            let (mut from, mut depth, mut commas, mut quoted) = (0, 0, 0, false);
            for (call, before) in [("f.add(", 3), ("f.add_range(", 4), ("f.add2(", 5)] {
                let Some(i) = l.find(call).map(|i| i + call.len()) else { continue };
                for (k, c) in l[i..].char_indices() {
                    match c {
                        '"' => quoted = !quoted,
                        '(' | '{' if !quoted => depth += 1,
                        ')' | '}' if !quoted => depth -= 1,
                        ',' if !quoted && depth == 0 => {
                            commas += 1;
                            if commas == before {
                                from = i + k;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            }
            for text in l[from..].split('"').skip(1).step_by(2) {
                let (mut t, mut depth, mut name) = (String::new(), 0, String::new());
                for c in text.chars() {
                    match c {
                        '{' => (depth, name) = (depth + 1, String::new()),
                        '}' => {
                            depth -= 1;
                            t += match name.as_str() {
                                "why" => &why,
                                "src" => "MXF picture descriptor",
                                _ => "X",
                            }
                        }
                        c if depth == 0 => t.push(c),
                        c => name.push(c),
                    }
                }
                if l.contains("why = ") && !t.starts_with(',') {
                    why = t.clone();
                }
                let t = t.trim_start_matches("; ").to_string();
                // (a part of a sentence, names of curves, and one that is put together below)
                if t.contains(' ') && !t.contains(" / ") && t.chars().any(|c| c.is_ascii_lowercase()) && !t.starts_with(',') && t != "but X says X" {
                    out.push(t)
                }
            }
        }
        out
    }
    /// Why a picture is read as it is: every sentence that is written of movies, stills, layers, drawings and RAW has words in Chinese, and stays as it is in English.
    #[test]
    fn reasons_of_colour_in_both_languages() {
        let (stills, layers) = (include_str!("../../media/src/imp/image.rs"), include_str!("../../media/src/imp/layers.rs"));
        let (from, to) = (stills.find("fn vector_facts").unwrap(), stills.find("/// EXIF in the vocabulary").unwrap());
        let more = stills.find("fn because").unwrap();
        let more = &stills[more..more + stills[more..].find("\n}").unwrap()];
        let parts = [
            (70, written(include_str!("../../demux/src/detect.rs"), &["f.add(", "f.add_range(", "f.add2(", "f.note(", "why = ", "gamut = if", "reason += "])),
            (8, written(&stills[from..to], &[""])),
            (1, written(more, &["let more", "format!("]).into_iter().map(|t| if t.starts_with(':') { format!("color profile X{t}") } else { t.replace("XX", "X") }).collect()),
            (1, written(layers, &["f.reason"])),
        ];
        let mut bad = vec![];
        for (least, v) in &parts {
            assert!(v.len() >= *least, "the sources are read: {v:#?}");
            for t in v.iter().filter(|t| !PARTS.iter().any(|p| p.0 == t.as_str())) {
                set_thread_lang(Some(Lang::En));
                if evidence(t) != *t {
                    bad.push(format!("{t}: in English {}", evidence(t)))
                }
                set_thread_lang(Some(Lang::Zh));
                let z = evidence(t);
                // (names stay as they are; a sentence in English does not)
                let words: Vec<bool> = z.split(' ').map(|w| w.len() > 1 && w.chars().all(|c| c.is_ascii_lowercase() || c == ',')).collect();
                let same = |c: &str| c.contains(' ') && t.split("; ").any(|x| x == c);
                if !z.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)) || z.split('；').any(same) || words.windows(2).any(|w| w[0] && w[1]) {
                    bad.push(format!("{t}: in Chinese {z}"))
                }
            }
        }
        // what one source says against another, in the words of both
        let e = "DJI metadata (dvtm.proto): D-Log M; but stream colour tags 1-1-1 says rec709";
        if evidence(e) != "大疆元数据（dvtm.proto）：D-Log M；但“码流色彩标记 1-1-1”表示 Rec.709 Gamma 2.4 (BT.1886)" {
            bad.push(evidence(e))
        }
        set_thread_lang(None);
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
