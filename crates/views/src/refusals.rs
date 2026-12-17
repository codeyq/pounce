//! Why an edit is refused, in the words and the language of the interface: the sentences of the edits themselves (`pn-model::edit` and the commands
//! that a drag or a key runs). A plate beside the pointer shows nothing else: `said::plate` looks here too, and the test below reads the sources, so
//! that no sentence is without its words.
use crate::said::Line;

pub(crate) const REFUSED: &[Line] = &[
    // speed
    ("'{}' would need {} frames but only {} are free on {}: ripple, or keep the duration", "{0} needs {1} frames, {3} has room for {2}", "{0} 需要 {1} 帧，{3} 上只有 {2} 帧的空间"),
    ("'{}' would be moved into '{}' on {}: unlink the clips, or change them without ripple", "{0} would move into {1} on {2}", "{0} 会移入 {2} 上的 {1}"),
    ("not enough media in '{}' for {} frames at speed {}: {} available, use at most {}", "{0} has {3} frames at this speed, {1} are needed", "{0} 在此速度下只有 {3} 帧，需要 {1} 帧"),
    ("the ramp runs out of media: it needs {} to {} of 0 to {}", "The ramp needs media to {1}, there is media to {2}", "变速曲线需要素材到 {1}，素材只到 {2}"),
    ("ramp point {} is outside the media (0 to {})", "A ramp point lies outside of the media", "变速点超出素材"),
    ("ramp point time {} is out of range", "A ramp point lies too far away", "变速点的时间超出范围"),
    ("two ramp points at {}", "Two ramp points at the same time", "两个变速点在同一时间"),
    ("the last ramp point must lie behind the clip's head", "The ramp ends before the clip begins", "变速曲线在片段开始前就结束了"),
    ("a speed ramp needs at least two points", "A speed ramp needs two points", "变速曲线至少需要两个点"),
    ("speed {} is out of range: use {} to {} (1 = 100 %)", "Speed from 1 % to 10 000 %", "速度范围为 1 % 到 10000 %"),
    ("speed must be within 0.01..100", "Speed from 1 % to 10 000 %", "速度范围为 1 % 到 10000 %"),
    ("speed must not be 0: freeze the clip instead", "The speed cannot be 0: freeze the clip", "速度不能为 0，请改用冻结"),
    ("percent {} is out of range: 1 to 10000", "Speed from 1 % to 10 000 %", "速度范围为 1 % 到 10000 %"),
    ("{} is {} %: the speed must be within 1 % and 10000 %", "Speed from 1 % to 10 000 %", "速度范围为 1 % 到 10000 %"),
    ("{} '{}' is no footage in motion: it has no speed", "{1} is not footage and has no speed", "{1} 不是动态素材，没有速度"),
    ("{} '{}' has no frame rate: give speed or percent", "{1} has no frame rate", "{1} 没有帧率"),
    ("{} '{}' plays backwards: make the ramp forwards (speed op=set, reverse=false)", "{1} plays backwards: no ramp goes there", "{1} 为倒放，不能使用变速曲线"),
    ("there is no music with a beat on the timeline: {}", "There is no music with a clear beat on the timeline", "时间线上没有节拍清楚的音乐"),
    ("words are three: what height, speed and distance are called", "Three words are needed: height, speed and distance", "需要三个词：高度、速度、距离"),
    ("at most {} minutes at once; say which with from and to", "At most {0} minutes at once: mark a part of the timeline", "一次最多 {0} 分钟：先在时间线上标出一段"),
    ("'{}' is no audio spectrum", "“{0}” is not an audio spectrum", "“{0}”不是音频频谱"),
    ("target: the main output, a track or a clip of the timeline", "Only sound of the timeline can be shown", "只能显示时间线里的声音"),
    ("values: an audio spectrum has no '{}', it has {}", "An audio spectrum has no “{0}”", "音频频谱没有“{0}”这一项"),
    ("there is no sound from {} to {}", "There is no sound from {0} to {1}", "{0} 到 {1} 没有声音"),
    ("parts[{}] has no {}: where it begins and ends in the timeline", "Say where each part begins and ends", "请说明每一段的起止时间"),
    ("parts: at most {} at once", "At most {0} parts at once", "一次最多 {0} 段"),
    ("parts[{}]: {} to {} is not in the timeline", "{1} to {2} is not in the timeline", "{1} 到 {2} 不在时间线里"),
    ("count: 1 to {}", "From 1 to {0}", "1 到 {0}"),
    ("shortest and longest: from 3 to 600 seconds, the longest at least a fifth longer", "Lengths go from 3 to 600 seconds, and the longest has to be longer than the shortest", "时长在 3 到 600 秒之间，最长要大于最短"),
    ("nothing that is said in '{}' is written down: transcribe(op=create) first, or say which parts", "“{0}” has no transcript yet: transcribe it first", "“{0}”还没有转写，先转写语音"),
    ("nothing that is said in '{}' stands by itself for {} to {} seconds", "“{0}” has no passage of {1} to {2} seconds that stands by itself", "“{0}”里没有 {1} 到 {2} 秒、能独立成段的内容"),
    ("no timeline was made", "No timeline was made", "没有建立时间线"),
    ("zoom: from 1.1 to 4 times as close, not {}", "From 1.1 to 4 times as close", "放大 1.1 到 4 倍"),
    ("nothing happens in one place for long enough: this is for recordings of a screen, in which somebody types or points at something", "Nothing to zoom in on: this is for screen recordings in which somebody types or points at something", "没有可推近的地方：用于有打字或点击操作的录屏"),
    ("'{}' is no recording and no photo", "“{0}” is neither a recording nor a photo", "“{0}”不是拍摄的画面或照片"),
    ("text: the words", "Type the words first", "先输入文字"),
    ("dur: at least half a second", "At least half a second", "至少半秒"),
    ("preset: of a photo with depth one of {}", "A 3D photo can be one of {0}", "立体照片可以用 {0}"),
    ("amount: how much more what is in front grows, from 1.02 to 1.5, not {}", "From 1.02 to 1.5", "1.02 到 1.5"),
    ("{} '{}' is no photo", "“{1}” is not a photo", "“{1}”不是照片"),
    ("{} '{}' is too short to move", "“{1}” is too short to move", "“{1}”太短，动不起来"),
    ("nobody and nothing stands out in these photos", "Nobody and nothing stands out in these photos", "这些照片里找不到突出的人或物"),
    ("nothing was copied", "Nothing was copied", "没有复制任何内容"),
    ("nobody and nothing stands out in '{}'", "Nobody and nothing stands out in “{0}”", "“{0}”里找不到突出的人或物"),
    ("there are {} chapters: at most {} have room", "{0} chapters are too many: at most {1} have room", "章节太多（{0} 个），最多放得下 {1} 个"),
    ("text: there is nothing to say", "Write what is said first", "请先写下要说的内容"),
    ("text: {} letters; a film is made of at most {}", "The text has {0} letters; at most {1} make a film", "文字有 {0} 个字，最多 {1} 个"),
    ("there are no pictures to show: import recordings or photos first", "Import recordings or photos first", "先导入素材或照片"),
    ("speed: {} %; {} to {} % of the voice's own", "The speed goes from {1} to {2} %", "语速在 {1} 到 {2}% 之间"),
    ("the voice {} changes its sample rate in the middle of the text", "The voice {0} cannot be used for this", "不能用“{0}”这个声音"),
    ("the voice {} has no sound for this text", "The voice {0} cannot say this text: choose one of its language", "“{0}”读不出这段文字，请选对应语言的声音"),
    ("none of these clips has flight data: a drone writes it in a .SRT file beside the recording, when Video Subtitles are on in its app", "There is no flight data: turn on Video Subtitles in the app of the drone, and keep the .SRT file beside the video", "没有飞行数据：拍摄前在大疆的应用里打开“视频字幕”，并把 .SRT 文件和视频放在一起"),
    ("these clips do not say this of their flight", "The flight data of these clips does not say this", "这些片段的飞行数据里没有这一项"),
    ("show: '{}' is none of {}", "{0} is not a value of the flight", "飞行数据里没有 {0}"),
    ("text: who it is (a second line: what they are)", "Type a name first", "先输入名字"),
    ("dur: from 0.5 to 30 seconds, not {}", "From 0.5 to 30 seconds", "时长为 0.5 到 30 秒"),
    ("{} is not in {} '{}', which lies from {} to {}", "The playhead is not on {2}", "播放头不在 {2} 上"),
    ("nothing was frozen", "The picture could not be frozen", "画面无法定格"),
    ("no recording is seen at {}", "No recording is seen there", "那里没有拍摄的画面"),
    ("{} photos are cut into pieces at once at the most; these are {}", "At most {0} photos at once", "一次最多 {0} 张照片"),
    ("{} by {} are {} pieces: from 2 to {}", "From 2 to {3} pieces", "可以切成 2 到 {3} 张"),
    ("shape: '{}' is none: that of a piece, 1:1, 4:5, 3:4", "{0} is no aspect", "{0} 不是比例"),
    ("within: {}, the longer side of all pieces together, from 64 to 16384", "From 64 to 16384 pixels", "64 到 16384 像素"),
    ("{} is not in the film", "The playhead is not in the film", "播放头不在影片里"),
    ("dur: from 1 to 10 seconds, not {}", "From 1 to 10 seconds", "时长为 1 到 10 秒"),
    ("the film is too short for a photo that moves", "The film is too short", "影片太短"),
    ("50 photos at once at the most; these are {}", "At most 50 photos at once", "一次最多 50 张照片"),
    ("nothing stands out of '{}'", "Nothing stands out of {0}", "{0} 里没有可以抠出来的主体"),
    ("no face is seen in '{}'", "No face is seen in {0}", "{0} 里没有看到人脸"),
    ("clip:{}: nobody is seen in it for long enough", "Nobody is seen for long enough", "画面里看到人的时间太短"),
    ("clip:{}: whoever is in it stays as large as they are: go towards them or away from them while you record", "The person stays the same size: move the camera towards them or away while you record", "人物大小没有变化：拍摄时镜头要靠近或远离人物"),
    ("clip:{} is stabilised: what it shows is not where its source says; remove the stabilisation first", "Remove the stabilisation first", "请先移除稳定"),
    ("the clip shows nothing", "The clip shows nothing", "片段没有画面"),
    ("the ramp would be shorter than two frames", "The ramp would be shorter than two frames", "变速曲线会短于两帧"),
    ("{} begins at {}: it cannot end at {}", "It cannot end before it begins", "不能在开始之前结束"),
    ("{} cannot reach {}: the next clip begins at {}", "The next clip is in the way", "后一个片段挡住了"),
    ("nothing follows {} on {}: name the time it should end at (to)", "Nothing follows on this track", "此轨道后面没有片段"),
    ("segments: a ramp has {}", "The ramp is not possible", "变速曲线不可用"),
    ("a ramp has 2 to 64 segments, {} were given", "A ramp has 2 to 64 segments", "变速曲线有 2 到 64 段"),
    ("ramp takes one clip, {} were given", "A ramp goes on one clip", "变速曲线一次只能用于一个片段"),
    ("'to' fits one clip, {} were given", "This goes on one clip", "一次只能用于一个片段"),
    ("part {} is out of range: above 0, at most 1", "A part of the ramp is out of range", "变速曲线的一段超出范围"),
    ("the parts add up to {}: they have to add up to 1", "The parts of the ramp do not add up", "变速曲线各段之和不完整"),
    ("no ramp '{}'", "There is no such ramp", "没有这个变速曲线"),
    ("'{}' has a speed ramp or is frozen: its length follows from that, reset its speed or keep the speed", "{0} has a speed ramp or is frozen: reset its speed first", "{0} 有变速曲线或已冻结，请先重置速度"),
    ("'{}' has a speed ramp or is frozen: its speed cannot be kept for another source", "{0} has a speed ramp or is frozen: its speed cannot be kept", "{0} 有变速曲线或已冻结，无法保留速度"),
    ("{} is not inside '{}' ({} to {})", "Not inside of {1}", "不在 {1} 之内"),
    ("no clip of group:{} is at {} in '{}': keys of a group count from the start of each of its clips, so at lies in one of them", "No clip of the group is there", "此处没有该组的片段"),
    // lengths, edges, moves
    ("'{}' would be {} frames long: a clip keeps at least one frame", "A clip keeps at least one frame", "片段至少保留一帧"),
    ("edits at different times, or starts and ends, cannot be extended with a ripple together: what follows would move twice; extend them one by one, or with mode=roll", "These edits are at different times: extend them one by one, or without a ripple", "这些剪辑点不在同一时间，请逐个延伸，或不用波纹"),
    ("clip:{} would move twice: two of the edits take it along; trim them one after the other, or with linked=false", "An edge would move twice: trim these one after the other", "有一个边缘会被移动两次，请逐个修剪"),
    ("clips that start or end at different times cannot be extended with ripple together: extend them one by one", "These clips end at different times: extend them one by one", "这些片段的边缘不在同一时间，请逐个延伸"),
    ("fx:{} is off: switch it on first", "This effect is off: switch it on first", "此效果已关闭，请先打开"),
    ("{} of fx:{} is not open: one on a clip is open while the clip plays; stop what plays in another timeline", "{0} is not open yet: the plug-in of a clip is open while the clip plays", "{0} 尚未打开：片段上的插件在片段播放时打开"),
    ("{} does not open its window", "{0} does not open its window", "{0} 没有打开它的窗口"),
    ("{} of fx:{} is still being opened; ask again when it is", "{0} is still being opened: open its window when it is", "{0} 仍在打开，请稍后再打开它的窗口"),
    ("{} of fx:{} could not be opened; op=look says more", "{0} could not be opened", "无法打开 {0}"),
    ("{} has no window of its own; its parameters are set with param_set target=fx:{}", "{0} has no window of its own", "{0} 没有自己的窗口"),
    ("the two clips do not touch", "The two clips do not touch", "两个片段不相接"),
    ("name the clip on at least one side of the edit", "There is no clip at this edit", "此剪辑点没有片段"),
    ("'{}' cannot move {} tracks down from {}", "There is no track that far down", "下方没有那么多轨道"),
    ("clips can be moved by overwrite or insert only", "Clips are moved by overwrite or insert", "片段只能以覆盖或插入方式移动"),
    ("the range must start at 0 or later and be at least one frame long", "The range must be a frame long at least", "范围至少要有一帧"),
    ("the ranges overlap", "The ranges overlap", "范围重叠"),
    ("{} and {} are locked and hold members of different groups: unlock one of them, or unlink its clip", "{0} and {1} are locked: unlock one of them", "{0} 与 {1} 已锁定，请先解锁其一"),
    ("the timeline would be {} long: the limit is {}", "A timeline is at most {1} long", "时间线最长 {1}"),
    ("the time does not fall inside any of the given clips", "The playhead is not inside of the clips", "播放头不在这些片段内"),
    ("swap needs two clips of one track", "Choose two clips of one track", "请选择同一轨道上的两个片段"),
    ("'{}' and '{}' are linked to each other: unlink them first", "{0} and {1} are linked to each other", "{0} 与 {1} 相互链接，请先取消链接"),
    ("'{}' and '{}' cannot be swapped: there is no room for what is linked to them on {}", "No room on {2} for what is linked to them", "{2} 上没有放置其链接片段的空间"),
    ("swap needs two adjacent clips", "Choose two clips that touch", "请选择两个相接的片段"),
    ("time must not be negative{}", "Not before the start of the timeline", "不能早于时间线开头"),
    ("there is no timecode {} at {}", "There is no timecode {0}", "没有时间码 {0}"),
    ("the timeline has no in point", "There is no in point", "没有入点"),
    ("{} is of pictures: clip:{} is sound", "This is sound, not a picture", "这是声音，不是画面"),
    ("it has no medium", "It has no media", "没有对应的素材"),
    ("'{}' does not say what ISO it was shot with; raw_exposure is in stops", "{0} does not say its ISO: use the exposure", "{0} 没有记录 ISO，请用曝光"),
    ("'{}' has no RAW processor on this Mac: the media extension of its camera's maker brings one, installed with the maker's application; until then Pounce develops it", "This Mac has no RAW processor for {0}: the camera maker's media extension, installed with its application, brings one; until then Pounce develops it", "本机没有 {0} 的 RAW 处理器：相机厂商的媒体扩展会随其应用程序一起安装并提供；在此之前由 Pounce 显影"),
    ("the RAW processor of a media extension for '{}' is switched off: switch it on in System Settings, General, Login Items & Extensions, and open Pounce again", "The RAW processor for {0} is switched off: switch it on in System Settings, General, Login Items & Extensions, then open Pounce again", "{0} 的 RAW 处理器已关闭：请在系统设置的通用、登录项与扩展中打开它，然后重新打开 Pounce"),
    ("'{}' is not developed by the RAW processor of macOS", "{0} cannot be developed by the RAW processor of macOS", "{0} 无法由 macOS 的 RAW 处理器显影"),
    ("'{}' has {} frames a second: film was spread over the fields of 29.97", "{0} has {1} fps: pulldown is of 29.97", "{0} 是 {1} 帧/秒，下拉只用于 29.97"),
    ("'{}' has no pulldown: {}", "{0} has no pulldown", "{0} 没有下拉"),
    ("no 3:2 pulldown was found in '{}': no fields repeat every five frames, it changes, or too little moves; pulldown can be set as {}", "No pulldown was found in {0}", "{0} 中没有找到下拉"),
    ("the timeline has no out point", "There is no out point", "没有出点"),
    // placing
    ("four points do not agree: the source is {} frames long, the range {}; fit the speed, or leave one of the four points out", "Four points: the source has {0} frames, the range {1}", "四点不一致：源 {0} 帧，范围 {1} 帧"),
    ("not enough sound in '{}' before the picture: {} frames needed, {} available", "{0}: {1} frames of sound needed before the picture, {2} available", "{0}：画面之前需要 {1} 帧声音，只有 {2} 帧"),
    ("not enough sound in '{}' behind the picture: {} frames needed, {} available", "{0}: {1} frames of sound needed behind the picture, {2} available", "{0}：画面之后需要 {1} 帧声音，只有 {2} 帧"),
    ("the marks of the sound leave nothing of it", "The marks of the sound leave nothing of it", "声音的入出点之间没有内容"),
    ("the sound would begin before the start of the timeline", "The sound would begin before the timeline", "声音会早于时间线开头"),
    ("no track is the destination of '{}': choose one for its picture or its sound", "{0} has no destination: choose a track for it", "{0} 没有目标轨道，请先指定"),
    ("a subtitle track is no destination of a source", "A subtitle track takes no source", "字幕轨道不能接收素材"),
    ("a source has at most 64 tracks of a kind", "A source has at most 64 tracks of a kind", "素材每类最多 64 条轨道"),
    ("the timeline range must be longer than 0", "The range is empty", "范围为空"),
    ("fit to fill needs a timeline range", "Mark in and out on the timeline first", "请先在时间线上标记入出点"),
    ("not enough media before the out point of '{}': {} needed, {} available", "{0}: {1} frames needed before the out point, {2} available", "{0}：出点前需要 {1} 帧，只有 {2} 帧"),
    ("source in {} is outside '{}' ({} to {})", "The in point lies outside of {1}", "入点超出 {1}"),
    ("source out {} must be after the in point and inside '{}' ({} to {})", "The out point lies outside of {1}", "出点超出 {1}"),
    ("the source range of '{}' is shorter than one frame of this timeline", "{0} is shorter than one frame here", "{0} 不足一帧"),
    ("the length of '{}' is unknown: give a source out point", "The length of {0} is unknown: mark an out point", "{0} 的长度未知，请标记出点"),
    ("the duration must be positive", "The length must be a frame at least", "时长至少要有一帧"),
    ("duration must be longer than 0", "The length must be a frame at least", "时长至少要有一帧"),
    ("length must be longer than 0", "The length must be a frame at least", "时长至少要有一帧"),
    ("nothing to place: '{}' has no {}", "{0} has nothing to place here", "{0} 没有可放置的内容"),
    ("'{}' has no video stream {} (it has {})", "{0} has no such picture", "{0} 没有这个画面流"),
    ("'{}' has no sound stream {} (it has {})", "{0} has no such sound", "{0} 没有这个声音流"),
    ("'{}' cannot be placed here: it shows this timeline", "{0} shows this timeline: it cannot lie in it", "{0} 使用了本时间线，不能放在其中"),
    ("'{}' cannot be placed here: timelines can lie inside each other {} deep at most", "Timelines lie in each other {1} deep at most", "时间线最多嵌套 {1} 层"),
    ("timeline '{}' is empty", "{0} is empty", "{0} 为空"),
    ("no generator '{}'{}", "There is no such generator", "没有这个生成器"),
    ("no title preset '{}'{}", "There is no such title", "没有这个标题"),
    ("damaged title preset", "The title preset is damaged", "标题预设已损坏"),
    ("no composition with id {}", "The composition does not exist any more", "合成已不存在"),
    ("nested in {}", "{0} shows this timeline", "{0} 使用了此时间线"),
    ("no timeline with id {}", "The timeline does not exist any more", "时间线已不存在"),
    ("no media {}; list with media_get", "The media item does not exist any more", "媒体已不存在"),
    ("the project changed while placing; try again", "The project changed meanwhile: do it again", "项目刚刚发生变化，请重试"),
    ("a timeline has at most {} tracks of a kind", "A timeline has at most {0} tracks of a kind", "时间线每类最多 {0} 条轨道"),
    ("track index {} is out of range (0 to {})", "There is no such place for a track", "没有这个轨道位置"),
    ("track {} is not a {} track", "Track {0} is of another kind", "轨道 {0} 类型不符"),
    // replacing
    ("'{}' does not cover the slot of '{}' when {} lies at {}: {}", "{0} does not cover the place of {1}", "{0} 不足以填满 {1} 的位置"),
    ("'{}' has no video to replace '{}' with", "{0} has no picture for {1}", "{0} 没有可替换 {1} 的画面"),
    ("a subtitle has no source to replace", "A subtitle has no source", "字幕没有素材可替换"),
    ("source time {} is outside of '{}' ({} to {})", "The source playhead lies outside of {1}", "源播放头超出 {1}"),
    // gaps
    ("a gap cannot be shorter than 0", "A gap cannot be shorter than nothing", "空隙不能短于零"),
    ("fill takes one gap, or one on a video and one on an audio track with the same times", "Fill one gap, or one of picture and sound with the same times", "一次填充一个空隙，或时间相同的画面与声音空隙"),
    ("no gap given", "No gap is chosen", "没有选中空隙"),
    ("subtitles are added, not placed: subtitle(op=add)", "Subtitles are added, not placed", "字幕请用添加，不能放置"),
    ("the gap on {} begins where the timeline begins: there is no clip to trim", "No clip lies before this gap", "此空隙前面没有片段"),
    ("the gaps on {} do not have the same times: fill them one by one", "The gaps do not have the same times: fill them one by one", "这些空隙时间不同，请逐个填充"),
    ("the source fills {} of the {} of the gap: use how=speed, or place", "The source is shorter than the gap: {0} of {1}", "素材短于空隙：{0} / {1}"),
    ("the source has more sound than the gap has tracks: give one stream, or use place", "The source has more sound than the gap has tracks", "素材的声音流多于空隙的轨道"),
    ("there is no gap before a clip at {} on {}", "There is no gap here", "这里没有空隙"),
    ("there is no such gap on {} any more", "The gap is gone", "空隙已不存在"),
    ("nothing was changed: {}", "Nothing was changed: {0}", "没有任何改动：{0}"),
    // clipboard, attributes
    ("the clipboard does not hold Pounce clips", "The clipboard holds no clips", "剪贴板中没有片段"),
    ("the clipboard is empty{}", "The clipboard is empty", "剪贴板为空"),
    ("the clipboard lacks the composition of '{}'", "The clipboard lacks a part of {0}", "剪贴板缺少 {0} 的内容"),
    ("the clipboard lacks the media of '{}'", "The clipboard lacks the media of {0}", "剪贴板缺少 {0} 的媒体"),
    ("the clipboard lacks the timeline of '{}'", "The clipboard lacks a part of {0}", "剪贴板缺少 {0} 的内容"),
    ("clips can be pasted by overwrite, insert, append or place on top", "Clips cannot be pasted like that", "片段不能这样粘贴"),
    ("pasting here would need {} track {}", "There is no such track to paste on", "没有可粘贴的轨道"),
    ("the copied clips have no {} to take attributes from", "The copied clip has nothing for these clips", "拷贝的片段没有可用于这些片段的属性"),
    ("no {} track has auto-select: switch one on, or name the track", "No track has auto-select: switch it on for one", "没有开启自动选择的轨道，请先开启一条"),
    // markers
    ("a marker of '{}' lies in it: from {} to {}", "The marker stays inside of {0}", "标记只能位于 {0} 之内"),
    ("a marker must lie between 0 and {}", "Not before the start of the timeline", "不能早于时间线开头"),
    ("marker {} exists already", "The marker exists already", "标记已存在"),
    ("the picture of a chapter must lie between 0 and {}", "The picture must lie in the timeline", "画面必须位于时间线内"),
    ("a chapter begins at a marker of the timeline, not at one of a clip: add one with marker(op=add, at, role=chapter)", "A chapter begins at a marker of the timeline, not at one of a clip", "章节从时间线标记开始，片段标记不能作章节"),
    ("the picture of a chapter is one of the timeline, which ends at {}", "The timeline ends at {0}", "时间线在 {0} 结束"),
    ("the range is empty, {} to {}", "The range is empty", "范围为空"),
    ("title and thumbnail are those of a chapter, and this marker is none: role=chapter makes it one", "The marker is no chapter", "该标记不是章节"),
    ("a cue is a marker of the timeline, not of a clip: its time is that of the timeline", "A cue of ADR is a marker of the timeline, not of a clip", "补录提示是时间线标记，不能是片段标记"),
    ("character is of a cue, and this marker is none: role=cue makes it one", "The marker is no cue of ADR", "该标记不是补录提示"),
    ("a cue has its own range: marker, or at and until", "A cue has its own range", "补录提示有自己的范围"),
    ("head: [yaw, pitch, roll] in degrees, yaw and roll -180 to 180, pitch -90 to 90", "The head turns from -180° to 180°, and from -90° to 90° up and down", "头部转向为 -180° 到 180°，俯仰为 -90° 到 90°"),
    ("no marker behind {}", "No marker behind", "后面没有标记"),
    ("no marker before {}", "No marker before", "前面没有标记"),
    // sound of its own recorder
    ("'{}' cannot be its own external sound", "{0} cannot be its own external sound", "{0} 不能作为自己的外录声音"),
    ("'{}' has no external sound{}", "{0} has no external sound", "{0} 没有外录声音"),
    ("'{}' has no picture to keep sound with", "{0} has no picture", "{0} 没有画面"),
    ("the clock of '{}' cannot run at {}: 1 is the same speed", "The clock of {0} cannot run like that", "{0} 的时钟不能这样运行"),
    // transitions
    ("'{}' is not {} transition. Valid: {}", "{0} does not go here", "{0} 不能用于此处"),
    ("'{}' has no pan: a track, a bus or the master have one", "{0} has no pan", "{0} 没有声像"),
    ("{} has no pan", "{0} has no pan", "{0} 没有声像"),
    ("width: 0 to 100, not {}", "A width is 0 to 100", "宽度为 0 到 100"),
    ("{} is no picture: give a clip on a video track, or window:5", "{0} is no picture", "{0} 不是画面"),
    ("nothing of clip:{} lies between {} and {}", "Nothing of the clip lies in that time", "该时间段内没有此片段"),
    ("follow_edits goes alone: it is for all tracks of the timeline", "This switch is for all tracks", "此开关作用于所有轨道"),
    ("follow_edits: true or false", "Choose on or off", "请选择开或关"),
    ("object: window:<id> (a grade window) or clip:<id> (a picture), not '{}'", "{0} cannot be followed", "无法跟随 {0}"),
    ("'{}' is not a window", "{0} is not a window", "{0} 不是窗口"),
    ("{} belongs to the grade of the timeline or of a group: only the window of a clip is at a place of the frame that follows", "Only the window of a clip can be followed", "只能跟随片段调色的窗口"),
    ("'{}' is not a clip", "{0} is not a clip", "{0} 不是片段"),
    ("there is no look of captions '{}'", "There is no caption style like that", "没有这样的字幕样式"),
    ("there is no subtitle track {}: a look of captions is made from one (track:S1)", "A caption style is made from a subtitle track", "字幕样式取自字幕轨道"),
    ("'{}' is not a transition of sound. Sound has audio_fade{}, with its shape in values {}", "Sound has a crossfade only", "声音只有交叉淡化"),
    ("a transition needs a positive duration and an alignment from 0 to 1", "A transition needs a length", "转场需要时长"),
    ("a transition needs a positive length", "A transition needs a length", "转场需要时长"),
    ("transition vanished", "The transition is gone", "转场已不存在"),
    ("no transition there{}", "There is no transition here", "这里没有转场"),
    ("there is no transition at {}", "There is no transition here", "这里没有转场"),
    ("{} is a transition of {} and does not fit {}, which is {}", "{0} does not go on {2}", "{0} 不能用于 {2}"),
    ("these clips touch no other clip: there is no cut{}", "These clips touch no other clip", "这些片段没有与其他片段相接"),
    ("'{}' (media:{}) has no picture", "{0} has no picture", "{0} 没有画面"),
    ("no video track", "There is no video track", "没有视频轨道"),
    ("no edit", "There is no edit here", "这里没有剪辑点"),
    // keyframes and values
    ("{} has no curve: it needs two keyframes", "A curve needs two keyframes", "曲线需要两个关键帧"),
    ("{} has steps: no curve goes between them", "{0} has steps and no curve", "{0} 为阶梯值，没有曲线"),
    ("a preset is all of it: no interp, ease or handles beside it", "An ease by name has no handles", "预设缓动没有手柄"),
    ("{} has nothing that could be repeated: it needs two keyframes", "Repeating needs two keyframes", "循环需要两个关键帧"),
    ("{} has steps: it has no ease", "{0} has steps and no ease", "{0} 为阶梯值，没有缓动"),
    ("{} has steps: it has nowhere to go on from", "{0} has steps and cannot go on", "{0} 为阶梯值，不能累进"),
    ("{} follows a motion path: {} has no progress along one", "{0} follows a motion path, which has no such ease", "{0} 沿运动路径移动，不能用这种缓动"),
    ("mode is loop, ping_pong, relative or stay", "This is no way of repeating", "没有这种循环方式"),
    ("preset '{}': one of {}", "There is no ease {0}", "没有缓动 {0}"),
    // edits and clips by direction
    ("select needs clips (selectors or phrases), nearest (edit or clip), edits ([{clip, edge}]) or a range (from, to)", "Nothing is asked for", "没有指定要选择的内容"),
    ("clips or a range (from, to, tracks), not both", "Clips or a range, not both", "片段或范围，不能同时使用"),
    ("at or a range (from, to, tracks), not both", "A time or a range, not both", "时间或范围，不能同时使用"),
    ("{} is of a range: from, to, tracks", "Only with a range", "只能与范围一起使用"),
    ("nothing lies in this range on {}", "Nothing lies in this range", "范围内没有片段"),
    ("a range needs 'from'", "The range has no beginning", "范围没有起点"),
    ("a range needs 'to'", "The range has no end", "范围没有终点"),
    ("{} would have to be made, and new_tracks is false: name tracks that are there and not locked (track, audio_track) or make them targets", "A track would have to be made", "需要新建轨道"),
    ("values must be an object, {start_timecode: \"01:00:00:00\"}", "The settings are not readable", "设置无法读取"),
    ("no such setting", "There is no such setting", "没有这个设置"),
    ("{} is given twice, as an argument and in values", "{0} is given twice", "{0} 指定了两次"),
    ("scaling is one of {}, not {}", "There is no such scaling", "没有这种缩放方式"),
    ("no such timeline", "The timeline is gone", "时间线已不存在"),
    ("where from? Give one of nearest (edit or clip), edits ([{clip, edge}]) and clips", "Nothing is asked for", "没有指定要选择的内容"),
    ("{} is one of {}, not '{}'", "There is no such choice", "没有这个选项"),
    ("kind and av are of edits: a clip is all of it", "Only edit points have sides", "只有剪辑点分两侧"),
    ("there is no clip on these tracks of '{}'", "There is no clip on these tracks", "这些轨道上没有片段"),
    ("there is no edit on these tracks of '{}'", "There is no edit on these tracks", "这些轨道上没有剪辑点"),
    // the eyedropper of the qualifier
    ("{}: a place in the frame is two numbers, [x, y], not {}", "This is no place in the picture", "这不是画面中的位置"),
    ("{}: {} is outside of the frame: it goes from 0 to 1, from the top left", "This lies outside of the picture", "位置在画面之外"),
    ("points: there is no place in it", "Nothing was swept", "没有划过任何位置"),
    ("clip:{} is not there at that time: {} is outside of it ({} to {})", "The clip is not at the playhead", "播放头处没有这个片段"),
    ("node:{}/{} is no corrector: it has no key", "This node has no key", "这个节点没有键控"),
    ("that place is transparent: there is no picture to pick from", "There is no picture here, it is transparent", "这里是透明的，没有画面"),
    ("{} of {} places are transparent: there is no picture to pick from", "A part of it is transparent: no picture there", "其中有透明的部分，没有画面"),
    ("clip:{} on {} is {}: there is no picture to pick from", "There is no picture on {1}", "{1} 上没有画面"),
    ("no node:{}/{}", "The node is gone", "节点已不存在"),
    ("'{}' is not a node", "This is no node", "这不是节点"),
    ("there is no picture to pick from", "There is no picture", "没有画面"),
    ("pick needs xy (a place), patch (two corners, [x, y, x, y]) or points (a sweep)", "Pick a place in the picture", "请在画面中选取位置"),
    ("no corrector node", "The grade has no node that could be set", "调色中没有可设置的节点"),
    ("mode is {}", "This is no way of picking", "没有这种取色方式"),
    // the last change of a grade, done to others
    ("the last change of clip:{} ('{}') cannot be rippled so: it got a grade as a whole{}", "The last change ({1}) was a whole grade: copy that to the others", "上次更改（{1}）是整个调色，请直接复制调色"),
    ("the last change of clip:{} ('{}') cannot be rippled so: its grade was taken away{}", "The last change ({1}) took the grade away: reset the others as well", "上次更改（{1}）移除了调色，请重置其他片段"),
    ("the last change of clip:{} ('{}') cannot be rippled so: its grade went off or on as a whole{}", "The last change ({1}) switched the whole grade: switch the others as well", "上次更改（{1}）开关了整个调色，请同样开关其他片段"),
    ("the last change of clip:{} ('{}') cannot be rippled so: its nodes were added, removed or connected{}", "The last change ({1}) was of the graph, not of a value: append the node instead", "上次更改（{1}）是节点图而不是数值，请改用附加节点"),
    ("the last change of clip:{} ('{}') cannot be rippled so: windows of node {} were taken away{}", "The last change ({1}) took windows away: which of the others is meant cannot be told", "上次更改（{1}）移除了窗口，无法判断其他片段中对应哪一个"),
    ("the last change of clip:{} ('{}') cannot be rippled so: a curve ({}) has no {}", "A curve can only become the same: ripple the change itself", "曲线没有差值，请直接波及更改"),
    ("the last change of clip:{} ('{}') cannot be rippled so: the outline of a window has no {}", "An outline can only become the same: ripple the change itself", "窗口轮廓没有差值，请直接波及更改"),
    ("the last change of clip:{} ('{}') cannot be rippled so: {} got another expression{}", "An expression can only become the same: ripple the change itself", "表达式没有差值，请直接波及更改"),
    ("the last change of clip:{} ('{}') cannot be rippled so: {} moves or moved{}", "A value with keyframes can only become the same: ripple the change itself", "带关键帧的数值没有差值，请直接波及更改"),
    ("the last change of clip:{} ('{}') cannot be rippled so: {} was 0{}", "{2} was 0, nothing is a percentage of that: ripple it as an offset", "{2} 原为 0，没有百分比，请按差值波及"),
    ("the last change of clip:{} ('{}') cannot be rippled so: {}", "The last change ({1}) cannot be done to others in this way", "上次更改（{1}）不能这样用于其他片段"),
    ("these clips use the version '{}' that clip:{} uses: what was changed there is changed in all of them already", "These clips share {0} and have this change already", "这些片段共用 {0}，已有此更改"),
    ("nothing in the history has changed {} of clip:{}{}", "Nothing in the history has changed this grade", "历史中没有更改过这个调色"),
    ("nothing in the history has changed the grade of one of these clips{}", "Nothing in the history has changed the grade of these clips", "历史中没有更改过这些片段的调色"),
    ("'{}' is not a node: use node:<clip>/<node>", "This is no node", "这不是节点"),
    ("none of these clips has what was changed in clip:{} ('{}'){}", "None of these clips has the node or window that was changed", "这些片段都没有对应的节点或窗口"),
    ("clip:{} is where the change is{}", "Choose the clips that should follow as well", "请同时选择要跟随的片段"),
    ("no clip of this timeline is in group:{}", "No clip of this timeline is in the group", "本时间线没有片段在此分组中"),
    ("clip:{} has no grade, so no node that could be put behind others", "The clip has no grade yet", "片段还没有调色"),
    ("clip:{} has no node at the end of its grade: name one", "Choose a node", "请选择节点"),
    ("node {} joins or splits others: by itself it is nothing to append", "This node joins or splits branches: by itself it does nothing", "这个节点合并或拆分分支，单独没有作用"),
    ("node is of clip:{} and from is clip:{}: give one of them", "The node is of another clip", "节点属于另一个片段"),
    ("node {}: of which clip? Give from with it, or its address, node:<clip>/<node>", "Choose a node", "请选择节点"),
    ("whose node? Give its address, node:<clip>/<node>, or from (a clip)", "Choose a node", "请选择节点"),
    ("the last change was of several of these clips (clip:{}, clip:{}){}", "The last change was of several of these clips at once", "上次更改同时作用于其中多个片段"),
    ("{} is no clip of the timeline: what changed in the grade of a timeline or a group is seen in all of it", "The grade of a timeline or a group is seen in all of it already", "时间线或分组的调色已作用于全部"),
    ("mode of op=ripple is exact, offset, percentage or append, not {}", "There is no such way to ripple", "没有这种波及方式"),
    // nodes
    ("an outline has at most {} {}, this one has {}: simplify it", "An outline has at most {0} points: simplify it", "轮廓最多 {0} 个点，请先简化"),
    ("clip:{} is sound: a grade is of a picture", "Sound has no grade", "声音没有调色"),
    ("the grade has a cycle", "The grade runs in a circle", "调色节点成环"),
    ("the graph output has no key input", "The output has no key", "输出没有键控输入"),
    ("this connection would make a cycle", "This would run in a circle", "这样连接会成环"),
    ("this would make a cycle", "This would run in a circle", "这样会成环"),
    ("a {} cannot be put on a wire", "This node cannot be put on a wire", "这个节点不能放到连线上"),
    ("no nodes to take out", "Choose nodes first", "请先选择节点"),
    ("a {} cannot be taken off its wires: remove it", "This node joins branches: remove it instead", "这个节点连接分支，只能删除"),
    ("a node cannot change places with itself", "Choose two nodes", "请选择两个节点"),
    ("a {} cannot change its place: it joins branches", "This node joins branches and stays in its place", "这个节点连接分支，不能换位"),
    ("these nodes cannot change places: one of them has its key from behind the other", "One of these nodes has its key from behind the other", "其中一个节点的键控来自另一个之后"),
    ("the nodes are of different kinds", "The nodes are of different kinds", "节点类型不同"),
    ("node vanished", "The node is gone", "节点已不存在"),
    ("the graph itself is no node", "Choose a node", "请选择节点"),
    // compound nodes and layers
    ("no compound node or layer with id {} in this grade", "There is no compound node or layer {0}", "没有复合节点或节点层 {0}"),
    ("node {} stands in {}, and graph says {}: nodes of one graph", "Node {0} stands in {1}, not in {2}", "节点 {0} 位于 {1}，不在 {2}"),
    ("node {} is a layer: its nodes are in a graph of their own (graph: {})", "Node {0} is a layer: its nodes are in a graph of their own", "节点 {0} 是节点层：它的节点在自己的节点图中"),
    ("node {} stands in {} and node {} in {}: these are nodes of one graph", "Nodes {0} and {2} stand in different graphs: choose nodes of one graph", "节点 {0} 和 {2} 位于不同的节点图：请选择同一节点图中的节点"),
    ("no nodes to make a compound node of: name them with nodes", "Choose nodes first", "请先选择节点"),
    ("compound nodes stand at most {} deep inside each other: this one would be deeper", "Compound nodes go at most {0} deep inside each other", "复合节点最多嵌套 {0} 层"),
    ("node {} takes its key from node {}, which stays outside: take that in too, or take the key away", "Node {0} takes its key from node {1}, which stays outside: take that in too, or take the key away", "节点 {0} 的键来自留在外面的节点 {1}：请把它也放进来，或去掉这个键"),
    ("the nodes read {}: a compound node reads one picture", "The nodes read {0}: a compound node reads one picture", "这些节点读取 {0}：复合节点只读取一个画面"),
    ("node {} takes its key from node {}: take that out, or the key away", "Node {0} takes its key from node {1}: leave that out, or take the key away", "节点 {0} 的键来自节点 {1}：请不要放入它，或去掉这个键"),
    ("{} are read outside: a compound node gives one picture", "{0} are read outside: a compound node gives one picture", "{0} 都在外面被读取：复合节点只给出一个画面"),
    ("nothing outside reads these nodes and they end in {}: a compound node gives one picture", "Nothing outside reads these nodes and they end in {0}: a compound node gives one picture", "外面没有读取这些节点，它们结束于 {0}：复合节点只给出一个画面"),
    ("node {} is no compound node", "Node {0} is no compound node", "节点 {0} 不是复合节点"),
    ("node {} is a layer: remove it, or move its nodes into the first graph", "Node {0} is a layer: remove it, or move its nodes into the first graph", "节点 {0} 是节点层：请移除它，或把它的节点移到第一个节点图"),
    ("compound node {} is off: switch it on first, or remove it", "Compound node {0} is off: switch it on first, or remove it", "复合节点 {0} 已关闭：请先打开，或移除它"),
    ("a grade has at most {} graphs, the first one and {} layers: this one has them", "A grade has at most {0} graphs: the first one and {1} layers", "一个调色最多有 {0} 个节点图：第一个和 {1} 个节点层"),
    ("index {}: the first graph stays below the layers, which are 2 to {}", "The first graph stays below the layers: choose a place from 2 to {1}", "第一个节点图始终在节点层之下：请选择 2 到 {1} 之间的位置"),
    ("node {} is no layer of this grade", "Node {0} is no layer", "节点 {0} 不是节点层"),
    ("node {} is a layer: copy the nodes of its graph", "Node {0} is a layer: copy the nodes of its graph", "节点 {0} 是节点层：请拷贝它节点图中的节点"),
    ("graph: a compound node or a layer, by its id, not {}", "Choose a compound node or a layer by its id, not {0}", "请用编号选择复合节点或节点层，而不是 {0}"),
    ("graph: there is no compound node or layer {} in it", "There is no compound node or layer {0}", "没有复合节点或节点层 {0}"),
    ("index: the place that the layer goes to, 2 (right over the first graph) to 8", "Choose the place that the layer goes to: 2 to 8", "请指定节点层的位置：2 到 8"),
    ("no clip, timeline or group with id {}", "It is gone", "已不存在"),
    ("the clips are in {} groups: one name is not enough for their copies", "The clips are in several groups: one name is not enough", "这些片段属于多个分组，一个名称不够"),
    ("no clip {}", "The clip is gone", "片段已不存在"),
    ("no group with id {}", "The group is gone", "分组已不存在"),
    ("{} is one number: a path needs a place", "{0} is one number and has no path", "{0} 是单个数值，没有路径"),
    ("{}: the key at {} is not inside of a clip", "The keyframe lies outside of the clip", "关键帧超出片段"),
    ("{}: expected a number, not {}", "This is no number", "这不是数字"),
    ("{}: bad duration {}", "This is no length", "这不是时长"),
    ("duck_source: {} cannot duck under itself; use another audio track", "{0} cannot duck under itself", "{0} 不能对自己闪避"),
    ("effects can be added to clips, tracks, buses, the master, {}", "No effects go here", "这里不能添加效果"),
    ("not a generator clip", "This is no generator", "这不是生成器"),
    ("clip:{} is not a title", "This is no title", "这不是标题"),
    ("subtitle end must be after start", "A subtitle ends after it begins", "字幕的结束须晚于开始"),
    ("there is no node {}", "The node does not exist any more", "节点已不存在"),
    ("clip:{} has no node {}; nodes: {}", "The node does not exist any more", "节点已不存在"),
    ("comp:{} has no node {}; nodes: {}", "The node does not exist any more", "节点已不存在"),
    ("no window", "The window does not exist any more", "窗口已不存在"),
    ("no fx:{}", "The effect does not exist any more", "效果已不存在"),
    ("no bus:{}", "The bus does not exist any more", "总线已不存在"),
    ("no such bus", "The bus does not exist any more", "总线已不存在"),
    ("no comp:{}", "The composition does not exist any more", "合成已不存在"),
    ("no group:{}", "The group does not exist any more", "组已不存在"),
    ("no media:{}", "The media item does not exist any more", "媒体已不存在"),
    ("no send:{}", "The send does not exist any more", "发送已不存在"),
    ("clip:{} is in timeline:{}", "The clip lies in another timeline", "片段在另一条时间线中"),
    // marks
    ("sound_out must be after sound_in (in {} s, out {} s); give both, or \"\" for one to clear it", "The sound's out point must lie behind its in point", "声音出点须在声音入点之后"),
    ("sound_out must be after sound_in", "The sound's out point must lie behind its in point", "声音出点须在声音入点之后"),
    ("the {} mark lies outside of '{}' ({} s)", "The mark lies outside of {1}", "标记点超出 {1}"),
    // what has no effect, or nowhere to go
    ("a clip is at least a frame long", "A clip is at least a frame long", "片段至少为一帧"),
    ("dtrack {}: {} is on {}, the top one is {}: at most one new track is made on the way{}", "At most one new track is made above {3}", "{3} 之上最多新建一条轨道"),
    ("the time does not fall inside any of the given clips: {} is not inside {}", "The time is in none of these clips", "该时间不在这些片段之内"),
    ("there is nothing to split at {}: no clip lies there{}", "There is no clip here", "这里没有片段"),
    ("preserve_pitch is of sound, and no sound goes along with clip:{}; nothing was done", "No sound goes along with this clip", "没有与此片段一同变速的声音"),
    ("freeze takes one clip, and {} of these {} show a picture at {}", "One clip is frozen at a time", "一次只能冻结一个片段"),
    ("{}: the axes of {} have one list of keyframes; {}", "The axes have one list of keyframes: Separate axes gives each its own", "各轴共用一组关键帧：用“分离各轴”让每个轴各有一组"),
    ("{} of {} cannot have keys{}", "This value cannot have keyframes", "此数值不能加关键帧"),
    ("{} of {} has no keys, so there is none to set at a time{}", "This value has no keyframes", "此数值没有关键帧"),
    ("at {} is outside of {} ({} to {}): {}", "The playhead is outside of {1}", "播放头在 {1} 之外"),
    ("'{}' has no effects: clips, tracks and master have them", "{0} has no effects", "{0} 没有效果"),
    ("no subtitles found{}", "No subtitles found", "没有找到字幕"),
    ("no transition at {}: {}", "There is no transition here", "这里没有转场"),
    ("{}: expected number from {} to {}, got {}", "Allowed {1} to {2}", "允许 {1} 到 {2}"),
    ("there is no timeline yet", "There is no timeline yet", "还没有时间线"),
    ("a keyframe would be before the start of the timeline", "A keyframe would be before the start of the timeline", "有关键帧会落在时间线起点之前"),
    ("two keyframes of {} would be in one place{}", "Two keyframes would be in one place", "两个关键帧会落在同一处"),
    // the gesture itself
    ("no gesture", "The gesture has ended", "此手势已结束"),
];

#[cfg(test)]
pub(crate) mod tests {
    use crate::said;
    use pn_ui::i18n::{Lang, set_thread_lang};

    /// The sources of everything that a drag or a key of the timeline runs.
    const SOURCES: &[(&str, &str)] = &[
        ("arrange", include_str!("../../model/src/edit/arrange.rs")),
        ("attributes", include_str!("../../model/src/edit/attributes.rs")),
        ("auto_select", include_str!("../../model/src/edit/auto_select.rs")),
        ("clipboard", include_str!("../../model/src/edit/clipboard.rs")),
        ("durations", include_str!("../../model/src/edit/durations.rs")),
        ("gaps", include_str!("../../model/src/edit/gaps.rs")),
        ("gapless", include_str!("../../model/src/edit/gapless.rs")),
        ("multicam_gaps", include_str!("../../model/src/edit/multicam_gaps.rs")),
        ("handles", include_str!("../../model/src/edit/handles.rs")),
        ("marks", include_str!("../../model/src/edit/marks.rs")),
        ("place", include_str!("../../model/src/edit/place.rs")),
        ("points", include_str!("../../model/src/edit/points.rs")),
        ("primitives", include_str!("../../model/src/edit/primitives.rs")),
        ("replace", include_str!("../../model/src/edit/replace.rs")),
        ("retime", include_str!("../../model/src/edit/retime.rs")),
        ("ripple", include_str!("../../model/src/edit/ripple.rs")),
        ("source", include_str!("../../model/src/edit/source.rs")),
        ("synced", include_str!("../../model/src/edit/synced.rs")),
        ("tracks", include_str!("../../model/src/edit/tracks.rs")),
        ("transaction", include_str!("../../model/src/edit/transaction.rs")),
        ("trim", include_str!("../../model/src/edit/trim.rs")),
        ("trim_set", include_str!("../../model/src/edit/trim_set.rs")),
        ("tools/edit", include_str!("../../commands/src/tools/edit.rs")),
        ("tools/markers", include_str!("../../commands/src/tools/markers.rs")),
        ("tools/params", include_str!("../../commands/src/tools/params.rs")),
        ("key_pick", include_str!("../../commands/src/key_pick.rs")),
        ("tools/grade_ripple", include_str!("../../commands/src/tools/grade_ripple.rs")),
        ("grade", include_str!("../../model/src/edit/grade.rs")),
        ("tools/transitions", include_str!("../../commands/src/tools/transitions.rs")),
        ("tools/color", include_str!("../../commands/src/tools/color.rs")),
        ("tools/media", include_str!("../../commands/src/tools/media.rs")),
        ("tools/mixer", include_str!("../../commands/src/tools/mixer.rs")),
        ("tools/automate", include_str!("../../commands/src/tools/automate.rs")),
        ("tools/render", include_str!("../../commands/src/tools/render.rs")),
        ("tools/audio", include_str!("../../commands/src/tools/audio.rs")),
        ("tools/luts", include_str!("../../commands/src/tools/luts.rs")),
        ("tools/retime", include_str!("../../commands/src/tools/everyday/retime.rs")),
        ("tools/flight", include_str!("../../commands/src/tools/flight.rs")),
        ("tools/chapter_bar", include_str!("../../commands/src/tools/chapter_bar.rs")),
        ("tools/script_film", include_str!("../../commands/src/tools/story/script_film.rs")),
        ("tools/spectrum", include_str!("../../commands/src/tools/spectrum.rs")),
        ("tools/shorts", include_str!("../../commands/src/tools/story/shorts.rs")),
        ("tools/screen", include_str!("../../commands/src/tools/vision/screen.rs")),
        ("tools/front", include_str!("../../commands/src/tools/vision/front.rs")),
        ("tools/dolly", include_str!("../../commands/src/tools/vision/dolly.rs")),
        ("tools/live_photo", include_str!("../../commands/src/tools/live_photo.rs")),
        ("tools/cutout", include_str!("../../commands/src/tools/photo/cutout.rs")),
        ("tools/document", include_str!("../../commands/src/tools/photo/document.rs")),
        ("tools/tiles", include_str!("../../commands/src/tools/photo/tiles.rs")),
        ("tools/introduce", include_str!("../../commands/src/tools/introduce.rs")),
    ];
    /// The project, its bins and snapshots, titles, multicam clips and takes, and what is done every day.
    const REST: &[(&str, &str)] = &[
        ("tools/project", include_str!("../../commands/src/tools/project.rs")),
        ("tools/snapshots", include_str!("../../commands/src/tools/snapshots.rs")),
        ("tools/bins", include_str!("../../commands/src/tools/bins.rs")),
        ("tools/inplace", include_str!("../../commands/src/tools/inplace.rs")),
        ("tools/proxies", include_str!("../../commands/src/tools/proxies.rs")),
        ("tools/takes", include_str!("../../commands/src/tools/takes.rs")),
        ("tools/sync", include_str!("../../commands/src/tools/sync.rs")),
        ("tools/multicam", include_str!("../../commands/src/tools/multicam.rs")),
        ("tools/multicam/gaps", include_str!("../../commands/src/tools/multicam/gaps.rs")),
        ("tools/multicam/originals", include_str!("../../commands/src/tools/multicam/originals.rs")),
        ("tools/switcher", include_str!("../../commands/src/tools/switcher.rs")),
        ("tools/align_frame", include_str!("../../commands/src/tools/align_frame.rs")),
        ("tools/speech/cut/script", include_str!("../../commands/src/tools/speech/cut/script.rs")),
        ("tools/packages", include_str!("../../commands/src/tools/packages.rs")),
        ("tools/manage", include_str!("../../commands/src/tools/manage.rs")),
        ("tools/objects", include_str!("../../commands/src/tools/objects.rs")),
        ("tools/pickers", include_str!("../../commands/src/tools/pickers.rs")),
        ("tools/compare", include_str!("../../commands/src/tools/compare.rs")),
        ("tools/chart", include_str!("../../commands/src/tools/chart.rs")),
        ("tools/texts", include_str!("../../commands/src/tools/texts.rs")),
        ("tools/places", include_str!("../../commands/src/tools/places.rs")),
        ("tools/index", include_str!("../../commands/src/tools/index.rs")),
        ("tools/curves", include_str!("../../commands/src/tools/curves.rs")),
        ("tools/titles", include_str!("../../commands/src/tools/titles.rs")),
        ("tools/presets", include_str!("../../commands/src/tools/presets.rs")),
        ("tools/attributes", include_str!("../../commands/src/tools/attributes.rs")),
        ("tools/sounds", include_str!("../../commands/src/tools/sounds.rs")),
        ("tools/everyday/build", include_str!("../../commands/src/tools/everyday/build.rs")),
        ("tools/everyday/crop", include_str!("../../commands/src/tools/everyday/crop.rs")),
        ("tools/everyday/fades", include_str!("../../commands/src/tools/everyday/fades.rs")),
        ("tools/everyday/flags", include_str!("../../commands/src/tools/everyday/flags.rs")),
        ("tools/everyday/gap", include_str!("../../commands/src/tools/everyday/gap.rs")),
        ("tools/everyday/matching", include_str!("../../commands/src/tools/everyday/matching.rs")),
        ("tools/everyday/nudge", include_str!("../../commands/src/tools/everyday/nudge.rs")),
        ("tools/everyday/pan", include_str!("../../commands/src/tools/everyday/pan.rs")),
        ("tools/everyday/playback", include_str!("../../commands/src/tools/everyday/playback.rs")),
        ("tools/everyday/replace", include_str!("../../commands/src/tools/everyday/replace.rs")),
        ("tools/everyday/stills", include_str!("../../commands/src/tools/everyday/stills.rs")),
        ("tools/everyday/table", include_str!("../../commands/src/tools/everyday/table.rs")),
        ("tools/everyday/versus", include_str!("../../commands/src/tools/everyday/versus.rs")),
    ];
    const MORE: &[&str] = &["tools/color", "tools/media", "tools/mixer", "tools/automate", "tools/render", "tools/audio", "tools/luts"];
    /// Arguments that are missing or no arguments: the interface sends none of these, only a call written by hand does. (beginning, end)
    const CALLS: &[(&str, &str)] = &[
        // values of mattes
        ("channel 'X' is none", ""), ("mattes: X is no media", ""), ("offset: X is no number", ""),
        ("type=custom takes", ""), ("path goes with type=shader", ""), ("media goes with a template", ""),
        ("nodes: X is not a node id", ""),
        ("X is not the timeline of this call", ""), ("values: a stack of", ""), ("bad ", ""), ("unknown ", ""), ("give ", ""), ("edits need", ""), ("edits[", ""), ("items need", ""), ("items[", ""), ("is needed", ""), ("none of these is a compound", ""), ("no other clip shows what these", ""), ("points need", ""), ("segments need", ""), ("needs ", ""),
        ("", " is required"), ("", " is required: \"media:7\" or {}"), ("", "must be true/false"), ("timeline is required for", ""), ("source.X is ", ""), ("track: what is placed", ""), ("offsets: one for each", ""), ("several media are called", ""),
        ("points: interp must", ""), ("null takes every key", ""), ("X: keys have times of their own", ""), ("X: expected up to", ""), ("index is required", ""), ("X: a relative value", ""),
        ("X: X is not a duration in a unit", ""), ("keywords: expected texts", ""), ("X. force=true", ""), ("until (X) is not behind", ""), ("there is no transition 'X'. Similar", ""), ("", "must be a word"), ("", "needs delta or to"), ("values ", ""), ("op=", ""),
        ("'at' is required", ""), ("activate needs", ""), ("extend needs", ""), ("move needs", ""), ("split needs", ""), ("set needs", ""), ("set_source needs", ""), ("ramp needs", ""),
        ("source must be", ""), ("source.media is required", ""), ("duration and dur", ""), ("duration sets the length", ""), ("in, out and duration", ""), ("in, out and fill", ""), ("speed, percent, fps", ""),
        ("range is for one source", ""), ("range says where", ""), ("'smooth' is out of range", ""), ("the label color goes", ""), ("the main output has no", ""), ("the main output is mono", ""), ("the main output has two channels", ""), ("channels is one of", ""), ("history is of stereo", ""), ("state is base64", ""), ("copy it where?", ""),
        ("replace where?", ""), ("to: cut", ""), ("align: start", ""), ("handles: freeze", ""), ("duration is a number", ""), ("channel_mode 0..11", ""), ("'X' names nothing here", ""),
        ("'X': use node:", ""), ("X: a key has 't'", ""), ("no X:X", ""), ("this version does not know nodes", ""), ("fx is required", ""), ("'X' is not an edit; use", ""),
        ("'X' is not a media item; values", ""), ("media:X is not in this project", ""), ("X timelines are named", ""), ("no timeline named", ""), ("there is no preset", ""),
        ("there is a transition preset named", ""), ("there are several subtitle tracks", ""), ("track X holds no subtitles", ""), ("no transition like that", ""), ("X is a preset of a", ""),
        ("arrange is ", ""), ("guides cannot be read", ""), ("X is for mode=close_up", ""), ("clip and at (or range) both", ""), ("clip says where it goes", ""), ("'X' is a caption: nothing is placed", ""), ("angle is for mode", ""), ("mode is content", ""), ("mode is required: content", ""), ("target is required: a clip (clip:12) or a sel", ""), ("shapes is required: ", ""),
        ("'X' is not a transition of", ""), ("a copy at the same time would put its linked", ""),
    ];
    /// The same for the sources of grades, media, renders and sound.
    const CALLS_MORE: &[(&str, &str)] = &[
        ("params: 'X' is not a control", ""), ("name is empty", ""), ("strokes: ", ""), ("monitor_lut", ""), ("format and levels are of action", ""), ("action of video_out", ""), ("method=palette", ""), ("version is of science", ""), ("version: 2.0", ""), ("science must be", ""), ("aces_output: ", ""), ("X: true or false", ""),
        ("patches are those of", ""), ("patches[", ""), ("chart: ", ""), ("chart=custom", ""), ("white: d65", ""), ("display: ", ""), ("quad: ", ""),
        ("no built-in LUT", ""), ("drt must be", ""), ("alike goes with", ""), ("X: expected", ""), ("no timeline:X", ""), ("targets is", ""), ("windows is empty", ""), ("nodes is empty", ""), ("positions", ""), ("params is empty", ""),
        ("custom must be an object", ""), ("paths are imported now", ""), ("X is for watch", ""), ("stop is for watch", ""), ("wait is for", ""), ("X is not watched: media_import", ""), ("paths is required: files", ""), ("'X' is a X, not X", ""), ("there is no field 'X' of one's own; there are", ""), ("node X: of which clip?", ""), ("from must be", ""), ("lut is required", ""), ("no media", ""), ("def is required", ""), ("file is a path", ""), ("match is a", ""), ("no corrector", ""), ("windows: not", ""),
        ("after must be", ""), ("before must be", ""), ("before puts", ""), ("X; nothing was done", ""), ("of takes effects", ""), ("label_color:", ""), ("codec=X is an animation", ""), ("node must be", ""), ("no clip", ""), ("no such media", ""), ("no window:", ""), ("X must be", ""), ("no X", ""), ("enabled: expected", ""), ("source: expected", ""), ("label: expected", ""), ("lut: expected", ""), ("'ids' is", ""), ("'ids': X", ""),
        ("'X': X: names nothing", ""), ("fields: no", ""), ("range must be", ""), ("X is a list of channels", ""), ("a bin of a camera", ""), ("keywords must be", ""), ("exposure in stops", ""), ("meta must be", ""), ("no bin X", ""),
        ("sources is required", ""), ("source is required", ""), ("'to' is required", ""), ("which bus?", ""), ("automation is one of", ""), ("format is one of", ""), ("1 to 200000 points", ""), ("targets is required", ""), ("points is required", ""),
        ("a point is", ""), ("a point's value", ""), ("mode: touch", ""), ("a time", ""), ("normalize takes", ""), ("name the jobs", ""), ("hooks: ", ""), ("; ", ""), ("missing 'job'", ""), ("cannot read X as a job", ""),
    ];
    /// What is made of media, and what the calls of all tools share.
    const MADE: &[(&str, &str)] = &[
        ("model/expr", include_str!("../../model/src/expr.rs")),
        ("tools/dynamic_hdr", include_str!("../../commands/src/tools/dynamic_hdr.rs")),
        ("engine/dynamic_hdr", include_str!("../../engine/src/dynamic_hdr.rs")),
        ("model/dynamic_hdr", include_str!("../../model/src/dynamic_hdr.rs")),
        ("dynamic_hdr/st2094_40", include_str!("../../model/src/dynamic_hdr/st2094_40.rs")),
        ("dynamic_hdr/vivid", include_str!("../../model/src/dynamic_hdr/vivid.rs")),
        ("demux/dynamic", include_str!("../../demux/src/dynamic.rs")),
        ("model/links", include_str!("../../model/src/links.rs")),
        ("model/heard", include_str!("../../model/src/heard.rs")),
        ("model/score", include_str!("../../model/src/score.rs")),
        ("tools/formulas", include_str!("../../commands/src/tools/formulas.rs")),
        ("tools/comp_space", include_str!("../../commands/src/tools/comp_space.rs")),
        ("tools/vision/solve", include_str!("../../commands/src/tools/vision/solve.rs")),
        ("three/solve", include_str!("../../three/src/solve.rs")),
        ("tools/title_data", include_str!("../../commands/src/tools/title_data.rs")),
        ("tools/title_slots", include_str!("../../commands/src/tools/title_slots.rs")),
        ("tools/spelling", include_str!("../../commands/src/tools/spelling.rs")),
        ("edit/cleanup", include_str!("../../model/src/edit/cleanup.rs")),
        ("edit/compare", include_str!("../../model/src/edit/compare.rs")),
        ("model/roles", include_str!("../../model/src/roles.rs")),
        ("model/drawn", include_str!("../../model/src/drawn.rs")),
        ("tools/by_code", include_str!("../../commands/src/tools/by_code.rs")),
        ("tools/closeup", include_str!("../../commands/src/tools/closeup.rs")),
        ("tools/story/qc_pace", include_str!("../../commands/src/tools/story/qc_pace.rs")),
        ("edit/comp", include_str!("../../model/src/edit/comp.rs")),
        ("tools/ingest", include_str!("../../commands/src/tools/ingest.rs")),
        ("ingest_presets", include_str!("../../engine/src/ingest_presets.rs")),
        ("tools/sheet", include_str!("../../commands/src/tools/sheet.rs")),
        ("tools/frame_own", include_str!("../../commands/src/tools/frame_own.rs")),
        ("tools/view", include_str!("../../commands/src/tools/view.rs")),
        ("tiles", include_str!("../../commands/src/tiles.rs")),
        ("assistants", include_str!("../../commands/src/assistants.rs")),
        ("chat", include_str!("../../commands/src/chat/mod.rs")),
        ("doors", include_str!("../../commands/src/doors.rs")),
        ("hooks", include_str!("../../commands/src/hooks.rs")),
        ("scripts", include_str!("../../commands/src/scripts/mod.rs")),
        ("scripts/intents", include_str!("../../commands/src/scripts/intents.rs")),
        ("control", include_str!("../../commands/src/control/mod.rs")),
        ("control/map", include_str!("../../commands/src/control/map.rs")),
        ("control/aim", include_str!("../../commands/src/control/aim.rs")),
        ("control/osc", include_str!("../../commands/src/control/osc.rs")),
        ("control/keys", include_str!("../../commands/src/control/keys.rs")),
        ("tools/device", include_str!("../../commands/src/tools/device.rs")),
        ("tools/hook", include_str!("../../commands/src/tools/hook.rs")),
        ("tools/script", include_str!("../../commands/src/tools/script.rs")),
        ("tools/away", include_str!("../../commands/src/tools/away.rs")),
        ("tools/capture", include_str!("../../commands/src/tools/capture.rs")),
        ("tools/live_grade", include_str!("../../commands/src/tools/live_grade.rs")),
        ("tools/tether", include_str!("../../commands/src/tools/tether.rs")),
        ("tools/cards", include_str!("../../commands/src/tools/cards.rs")),
        ("tools/calibrate", include_str!("../../commands/src/tools/calibrate.rs")),
        ("calibration", include_str!("../../commands/src/calibration.rs")),
        ("difference", include_str!("../../commands/src/difference.rs")),
        ("strip", include_str!("../../commands/src/strip.rs")),
        ("rights", include_str!("../../commands/src/rights.rs")),
        ("heard", include_str!("../../commands/src/heard.rs")),
        ("applies", include_str!("../../commands/src/applies.rs")),
        ("refused", include_str!("../../commands/src/refused.rs")),
        ("recent", include_str!("../../commands/src/recent.rs")),
        ("edit/align", include_str!("../../model/src/edit/align.rs")),
        ("edit/build", include_str!("../../model/src/edit/build.rs")),
        ("edit/locked", include_str!("../../model/src/edit/locked.rs")),
        ("edit/multicam", include_str!("../../model/src/edit/multicam.rs")),
        ("edit/nest", include_str!("../../model/src/edit/nest.rs")),
        ("edit/range", include_str!("../../model/src/edit/range.rs")),
        ("edit/refit", include_str!("../../model/src/edit/refit.rs")),
        ("edit/set_source", include_str!("../../model/src/edit/set_source.rs")),
        ("edit/shared", include_str!("../../model/src/edit/shared.rs")),
        ("edit/sound", include_str!("../../model/src/edit/sound.rs")),
        ("edit/shared_nodes", include_str!("../../model/src/edit/shared_nodes.rs")),
        ("recorded", include_str!("../../model/src/recorded.rs")),
        ("tools/sizing", include_str!("../../commands/src/tools/sizing.rs")),
        ("tools/warp", include_str!("../../commands/src/tools/warp.rs")),
        ("tools/shape_keys", include_str!("../../commands/src/tools/shape_keys.rs")),
        ("mattes", include_str!("../../model/src/mattes.rs")),
        ("tools/shared_nodes", include_str!("../../commands/src/tools/shared_nodes.rs")),
        ("tools/node_presets", include_str!("../../commands/src/tools/node_presets.rs")),
        ("tools/auto_key", include_str!("../../commands/src/tools/auto_key.rs")),
        ("edit/swap", include_str!("../../model/src/edit/swap.rs")),
        ("edit/takes", include_str!("../../model/src/edit/takes.rs")),
        ("edit/whole", include_str!("../../model/src/edit/whole.rs")),
        ("tools/everyday/length", include_str!("../../commands/src/tools/everyday/length.rs")),
        ("tools/diagnostics", include_str!("../../commands/src/tools/diagnostics.rs")),
        ("lib", include_str!("../../commands/src/lib.rs")),
        ("value", include_str!("../../commands/src/value.rs")),
        ("reasons", include_str!("../../commands/src/reasons.rs")),
        ("peaks", include_str!("../../commands/src/peaks.rs")),
        ("tools/comp", include_str!("../../commands/src/tools/comp.rs")),
        ("tools/comp_more", include_str!("../../commands/src/tools/comp_more.rs")),
        ("tools/key_tables", include_str!("../../commands/src/tools/key_tables.rs")),
        ("tools/comp_own", include_str!("../../commands/src/tools/comp_own.rs")),
        ("tools/comp_io", include_str!("../../commands/src/tools/comp_io.rs")),
        ("tools/graphics", include_str!("../../commands/src/tools/graphics.rs")),
        ("tools/title_templates", include_str!("../../commands/src/tools/title_templates.rs")),
        ("tools/subtitles", include_str!("../../commands/src/tools/subtitles.rs")),
        ("tools/templates", include_str!("../../commands/src/tools/templates.rs")),
        ("tools/library", include_str!("../../commands/src/tools/library.rs")),
        ("tools/collage", include_str!("../../commands/src/tools/collage.rs")),
        ("tools/screen", include_str!("../../commands/src/tools/screen.rs")),
        ("tools/found", include_str!("../../commands/src/tools/found.rs")),
        ("tools/macros", include_str!("../../commands/src/tools/macros.rs")),
        ("tools/usage", include_str!("../../commands/src/tools/usage.rs")),
        ("tools/review", include_str!("../../commands/src/tools/review.rs")),
        ("tools/speech", include_str!("../../commands/src/tools/speech.rs")),
        ("tools/produce", include_str!("../../commands/src/tools/produce.rs")),
        ("tools/separate", include_str!("../../commands/src/tools/separate.rs")),
        ("tools/adm", include_str!("../../commands/src/tools/adm.rs")),
        ("ducking", include_str!("../../commands/src/ducking.rs")),
        ("tools/vision", include_str!("../../commands/src/tools/vision.rs")),
        ("tools/manager", include_str!("../../commands/src/tools/manager.rs")),
        ("tools/variables", include_str!("../../commands/src/tools/variables.rs")),
        ("tools/conform", include_str!("../../commands/src/tools/conform.rs")),
        ("tools/settings_files", include_str!("../../commands/src/tools/settings_files.rs")),
        ("tools/plugins", include_str!("../../commands/src/tools/plugins.rs")),
        ("tools/plug", include_str!("../../commands/src/tools/plug.rs")),
        ("engine/plug", include_str!("../../engine/src/plug.rs")),
        ("tools/palette", include_str!("../../commands/src/tools/palette.rs")),
        ("tools/cache", include_str!("../../commands/src/tools/cache.rs")),
        ("tools/interchange", include_str!("../../commands/src/tools/interchange.rs")),
        ("tools/record", include_str!("../../commands/src/tools/record.rs")),
        ("tools/foley", include_str!("../../commands/src/tools/foley.rs")),
        ("tools/repair", include_str!("../../commands/src/tools/repair.rs")),
        ("tools/points", include_str!("../../commands/src/tools/points.rs")),
        ("tools/decode", include_str!("../../commands/src/tools/decode.rs")),
        ("tools/prefs", include_str!("../../commands/src/tools/prefs.rs")),
        ("tools/sound_kinds", include_str!("../../commands/src/tools/sound_kinds.rs")),
        ("tools/soundings", include_str!("../../commands/src/tools/soundings.rs")),
        ("tools/analyze", include_str!("../../commands/src/tools/analyze.rs")),
        ("tools/release", include_str!("../../commands/src/tools/release.rs")),
        ("tools/patch", include_str!("../../commands/src/tools/patch.rs")),
        ("tools/leaves", include_str!("../../commands/src/tools/leaves.rs")),
        ("tools/pictures", include_str!("../../commands/src/tools/pictures.rs")),
        ("tools/subtitles/edit", include_str!("../../commands/src/tools/subtitles/edit.rs")),
        ("tools/subtitles/make", include_str!("../../commands/src/tools/subtitles/make.rs")),
        ("tools/subtitles/convert", include_str!("../../commands/src/tools/subtitles/convert.rs")),
        ("edit/layers", include_str!("../../model/src/edit/layers.rs")),
        ("edit/warp", include_str!("../../model/src/edit/warp.rs")),
        ("tools/samples", include_str!("../../commands/src/tools/samples.rs")),
        ("tools/matching", include_str!("../../commands/src/tools/matching.rs")),
        ("tools/room", include_str!("../../commands/src/tools/room.rs")),
        ("tools/folders", include_str!("../../commands/src/tools/folders.rs")),
        ("tools/warp_marks", include_str!("../../commands/src/tools/warp_marks.rs")),
        ("tools/checkerboard", include_str!("../../commands/src/tools/checkerboard.rs")),
        ("tools/story/apply", include_str!("../../commands/src/tools/story/apply.rs")),
        ("tools/story/assemble", include_str!("../../commands/src/tools/story/assemble.rs")),
        ("tools/story/bins", include_str!("../../commands/src/tools/story/bins.rs")),
        ("tools/story/eval", include_str!("../../commands/src/tools/story/eval.rs")),
        ("tools/story/glyphs", include_str!("../../commands/src/tools/story/glyphs.rs")),
        ("tools/story/mod", include_str!("../../commands/src/tools/story/mod.rs")),
        ("tools/story/preview", include_str!("../../commands/src/tools/story/preview.rs")),
        ("tools/story/qc", include_str!("../../commands/src/tools/story/qc.rs")),
        ("tools/story/qc_scan", include_str!("../../commands/src/tools/story/qc_scan.rs")),
        ("tools/story/qc_verify", include_str!("../../commands/src/tools/story/qc_verify.rs")),
        ("tools/story/recipe", include_str!("../../commands/src/tools/story/recipe.rs")),
        ("tools/story/reel", include_str!("../../commands/src/tools/story/reel.rs")),
        ("tools/story/search", include_str!("../../commands/src/tools/story/search.rs")),
        ("tools/story/seen", include_str!("../../commands/src/tools/story/seen.rs")),
        ("tools/story/summary", include_str!("../../commands/src/tools/story/summary.rs")),
        ("tools/story/variant", include_str!("../../commands/src/tools/story/variant.rs")),
        ("tools/speech/cut", include_str!("../../commands/src/tools/speech/cut.rs")),
        ("tools/speech/listen", include_str!("../../commands/src/tools/speech/listen.rs")),
        ("tools/speech/read", include_str!("../../commands/src/tools/speech/read.rs")),
        ("tools/vision/attach", include_str!("../../commands/src/tools/vision/attach.rs")),
        ("tools/vision/face", include_str!("../../commands/src/tools/vision/face.rs")),
        ("tools/vision/live", include_str!("../../commands/src/tools/vision/live.rs")),
        ("tools/vision/look", include_str!("../../commands/src/tools/vision/look.rs")),
        ("tools/vision/mask", include_str!("../../commands/src/tools/vision/mask.rs")),
        ("tools/vision/privacy", include_str!("../../commands/src/tools/vision/privacy.rs")),
        ("tools/vision/stabilize", include_str!("../../commands/src/tools/vision/stabilize.rs")),
        ("tools/vision/track", include_str!("../../commands/src/tools/vision/track.rs")),
        ("tools/immersive", include_str!("../../commands/src/tools/immersive.rs")),
        ("tools/photo", include_str!("../../commands/src/tools/photo.rs")),
        ("tools/photo/queued", include_str!("../../commands/src/tools/photo/queued.rs")),
        ("tools/layers", include_str!("../../commands/src/tools/layers.rs")),
        ("vision/gyro", include_str!("../../vision/src/gyro.rs")),
        ("vision/perforations", include_str!("../../vision/src/perforations.rs")),
        ("undo", include_str!("../../commands/src/undo.rs")),
        ("nested", include_str!("../../commands/src/nested.rs")),
        ("keyed", include_str!("../../commands/src/keyed.rs")),
        ("there", include_str!("../../commands/src/there.rs")),
        ("pattern", include_str!("../../commands/src/pattern.rs")),
        ("sound_file", include_str!("../../commands/src/sound_file.rs")),
        ("responses", include_str!("../../commands/src/responses.rs")),
        ("versions", include_str!("../../commands/src/versions.rs")),
        ("bound", include_str!("../../commands/src/bound.rs")),
        ("files", include_str!("../../commands/src/files.rs")),
        ("together", include_str!("../../commands/src/together.rs")),
    ];
    /// The same for the rest.
    const CALLS_REST: &[(&str, &str)] = &[
        ("'path' is empty", ""), ("monitoring has no", ""), ("name must be a string", ""), ("notes is text", ""), ("monitoring is X", ""), ("lut_dirs", ""),
        ("start_timecode is a text", ""), ("no bin:X", ""), ("cannot read X", ""), ("attach needs", ""), ("prefer is proxy", ""), ("auto needs", ""),
        ("take is required", ""), ("media is required", ""), ("no edits given", ""), ("the edit of clip:X needs", ""), ("take is a number", ""),
        ("rating is -1", ""), ("every edit needs", ""), ("max_offset is X", ""), ("least is X", ""), ("distances are metres", ""),
        ("media:X is given twice", ""), ("mode of attach", ""), ("mode of align", ""), ("by is required", ""), ("'X': X is not a number", ""),
        ("angles[X] needs", ""), ("rules.X is X", ""), ("angle is required", ""), ("clip is required", ""), ("every cut needs", ""), ("rules: min_shot", ""),
        ("X is not an angle", ""), ("no timeline X", ""), ("X: X", ""), ("handles is required", ""), ("'X': cannot read X", ""), ("to_playhead needs", ""),
        ("'none' is no flag", ""), ("'colors' is required", ""), ("name clips (clips)", ""), ("'gaps' is required", ""), ("trim needs", ""),
        ("fill needs", ""), ("X is not a gap", ""), ("'cuts' is required", ""), ("how=X is for", ""), ("nudge needs", ""), ("'X': the edge is", ""),
        ("X is not an edit point", ""), ("'X' names no edge", ""), ("'X': unknown key", ""), ("'X': X and X are two ways", ""), ("'X' needs w", ""),
        ("'X' is a part of the frame", ""), ("bypass needs", ""), ("loop needs", ""), ("scrub needs", ""), ("'source' is required", ""),
        ("align=playhead needs", ""), ("'cells' is required", ""), ("good must be", ""), ("a cell needs", ""), ("the cell of X", ""), ("X is a text", ""),
        ("output: expected", ""), ("xy is the place", ""), ("xy: two numbers", ""), ("metrics: there is no", ""), ("'X' is not a still", ""),
        ("'X' is not a time", ""), ("'id' is required", ""), ("'values' is required", ""), ("'text' is required", ""), ("'X' is no remark", ""),
        ("no track X; tracks", ""), ("'X' is no label colour", ""), ("handles: ", ""), ("runs[X]", ""), ("say where with", ""), ("clips: which titles", ""),
        ("values: ", ""), ("lines: at least", ""), ("width: a share", ""), ("chars: [from", ""), ("size: 'X' is not", ""), ("runs: a list", ""),
        ("with: the text", ""), ("cannot read X as media", ""), ("position: one of", ""), ("path is the file of one preset", ""), ("'ids' is required", ""), ("'to' is required", ""), ("X: cannot use X", ""),
        ("kind is text, number", ""), ("match: rows are found", ""), ("'timeline:X' is no address", ""), ("from is required: another", ""),
        ("remove_attributes needs", ""), ("'X' is no attribute", ""), ("'X' stands in add", ""),
    ];
    /// The same for what is made of media. (What is said to who reads a state, a plan, a recipe or an address is said to a program only.)
    const CALLS_MADE: &[(&str, &str)] = &[
        // probes, cameras on a cable, capture cards
        ("setting: X", ""), ("steps: -100", ""), ("action: ", ""), ("preroll: 0", ""), ("batch takes list", ""), ("list X: X", ""), ("area: 1", ""), ("set: X", ""), ("patch: ", ""), ("yxy: ", ""), ("points: X", ""), ("read takes one of", ""), ("X: three numbers", ""), ("name is required, or a calibration", ""),
        // values of photographs and of mattes
        ("exclude names entries of a review", ""), ("X X is outside of X..X", ""), ("size: [width, height] of the frame", ""), ("within is empty", ""), ("within: X", ""), ("within.X: X", ""), ("quality X is outside", ""), ("format 'X' is none", ""),
        ("crop: [x, y", ""), ("crop: {", ""), ("aspect: ", ""), ("ids: 'X' is no photo", ""),
        // control surfaces, hooks, scripts: what a call that is written by hand says wrongly, and what is answered to who sends OSC, lines or links
        ("X is for controls of", ""), ("either control, or learn", ""), ("seconds: ", ""), ("learn: stop", ""), ("an address of OSC", ""), ("control: ", ""), ("either param or command", ""), ("a name of more than 200", ""),
        ("param is the address of a parameter (", ""), ("a key is written as", ""), ("args is an object", ""), ("min, max and step", ""), ("min and max are", ""), ("it was made by a newer", ""), ("X has X numbers", ""), ("mode is one of X, not", ""), ("control is like", ""),
        ("strips count from", ""), ("there is no command 'X'", ""), ("'X' is no parameter", ""), ("X has no parameter 'X'", ""), ("X is before the beginning", ""), ("goto takes", ""), ("protocol: mcu", ""), ("'X' is no word of", ""), ("nothing listens to", ""),
        ("where to: ", ""), ("a number is expected", ""), ("play takes a speed", ""), ("X is no time of", ""), ("the message is cut", ""), ("too much in one", ""), ("an address begins", ""), ("the types of the arguments", ""), ("a number that is none", ""),
        ("an argument of type", ""), ("a text without", ""), ("a text that is none", ""), ("name: up to 60 letters, no comma", ""), ("kind: X", ""), ("on: at least", ""), ("there is no event", ""), ("timeout: ", ""), ("retries: ", ""), ("path: the script", ""),
        ("args: up to", ""), ("sound: X", ""), ("X; a person reviews", ""), ("the arguments are", ""), ("give code", ""), ("XX. X commands", ""), ("'X' is no source: display", ""), ("X: a file from the root", ""), ("X has no 'X'; it takes", ""), ("X: a text", ""),
        ("X needs X", ""), ("X stands twice", ""), ("the link is no text", ""), ("a link", ""), ("a % in the link", ""), ("lang: python", ""),
        // formulas, tables, animations, fonts (the first is either of two sentences, which have words)
        ("X 'X'", ""), ("remove takes the expression", ""), ("check asks what", ""), ("index is 0 to X", ""), ("index says which", ""), ("file is of", ""), ("params: ", ""), ("X: source is needed", ""), ("target names X", ""),
        ("expr is a text", ""), ("mapping", ""), ("rows: ", ""), ("X; columns", ""), ("X, row X", ""), ("row X: X", ""), ("X, clip:X", ""), ("clip:X: X", ""), ("clip:X has no fields", ""), ("fonts: names", ""), ("say favourite", ""),
        ("kind is effect, transition", ""), ("kind is title, generator", ""), ("password: at least", ""), ("give target or clips", ""), ("no comp:X", ""),
        ("tracks is required (", ""), ("passes is of a loop", ""), ("size is a power of two", ""), ("within is from", ""), ("edge is head", ""), ("samples: 1 to", ""),
        ("to is not needed: the samples", ""), ("channels is both", ""), ("to is required, or samples", ""), ("kinds is empty", ""), ("kinds: 'X' is none", ""), ("amounts: ", ""), ("too short", ""), ("ref is a clip of sound", ""), ("X: [left, right]", ""),
        ("signal is ", ""), ("name: 1 to 60", ""), ("to is both, left", ""), ("channels: two different", ""), ("folder:X X", ""), ("a warp marker holds what", ""), ("X is required: a time of the timeline inside", ""), ("layer is required (", ""),
        ("close_up takes the shot", ""), ("synced_angle takes a", ""), ("no media:X", ""), ("source is required: ", ""), ("out must be after in", ""), ("scale is X: how much", ""), ("point is two parts", ""), ("nothing to place", ""),
        ("sizing has X, X (of a timeline)", ""), ("X is given twice", ""), ("target is required: X", ""), ("target is required: a clip (place edit or input)", ""),
        ("range: 0.02 to 2", ""), ("points[X]: X", ""), ("xy: [x, y] of the frame", ""), ("plane: hue_sat", ""), ("mode: replace or add", ""), ("param is required: without it only", ""), ("param is required (without it", ""),
        ("points: the stroke", ""), ("radius: 0.0005 to 1", ""), ("center: where the middle", ""), ("factor: 0.05 to 20", ""), ("angle: degrees, -3600", ""),
        ("rules[X]", ""), ("X.transform does not", ""), ("X is an object, ", ""), ("also is a list", ""), ("proxy does not", ""), ("a preset of an ingest has no", ""),
        ("values.", ""), ("kind: one of", ""),
        ("a rating is -1", ""), ("a transition into clip:X", ""), ("no bundle 'X'", ""), ("no report 'X'", ""), ("X works outside of", ""), ("X cannot run inside", ""), ("X. expect_rev", ""), ("X (besides", ""), ("timeline must be an id", ""), ("draft lost", ""), ("a draft is already", ""), ("no gesture is open", ""), ("fields=peaks", ""), ("ids is required", ""), ("X: one number is not", ""), ("X: no component", ""), ("an empty name names", ""), ("X: 'X'", ""), ("start_timecode: ", ""), ("X is required: 0 to", ""),
        ("count or every", ""), ("every: a time", ""), ("contact_sheet shows", ""), ("X times for X media", ""), ("clips are for with", ""), ("ids are for with", ""), ("reference is for", ""), ("clips are shown at their middle", ""), ("at is one time", ""), ("ids is an empty list", ""), ("offset X", ""), ("before and after stand", ""), ("frame_sheet ", ""), ("frame_save takes", ""), ("node is the address", ""), ("with is versions", ""), ("ids: X is no still", ""), ("crop is ", ""), ("crop X is outside", ""), ("space: ", ""), ("width must be", ""), ("overlays: ", ""), ("crop, space, node", ""), ("frame: X", ""), ("reference: 'X'", ""), ("no track", ""), ("key is the address", ""), ("it is no JSON", ""), ("it ends inside", ""), ("it has X twice", ""), ("its X is no object", ""), ("it names its servers", ""), ("it has texts of several", ""), ("it is no plain JSON", ""), ("no way ", ""), ("filter: 'X'", ""), ("'X' is no colour of a label", ""), ("no right 'X'", ""), ("X is not thereX", ""), ("X; nothing was done", ""), 
        ("'number' is required", ""), ("at_xy is", ""), ("place: a place in the list", ""), ("lines is required", ""), ("lines: every line", ""), ("note is required", ""), ("on: true or false", ""), ("range: [from", ""), ("rect is [x", ""), ("give at_xy", ""), ("edits need", ""), ("op=reverse needs", ""), ("op=sheet needs", ""), ("param is required", ""),
        ("a point has p", ""), ("feather is", ""), ("port: ", ""), ("pos is", ""), ("bin: there is", ""), ("a composition has no property", ""),
        ("a node has no property", ""), ("shape must be", ""), ("points are numbers", ""), ("media must be an id", ""), ("'positions' is required", ""),
        ("a position is", ""), ("'points' is required", ""), ("points are [x", ""), ("an id like", ""), ("name: a text", ""), ("light must be", ""),
        ("label: a text", ""), ("enabled: true", ""), ("lut: a path", ""), ("lut_mix: a number", ""), ("stream: a number", ""), ("drop_zone: ", ""),
        ("pos: [x", ""), ("'shape' is the id", ""), ("X: not a node id", ""), ("X: 'X' is not a node id", ""), ("'X' is not a node id", ""),
        ("'X' names no parameter", ""), ("'X' is not an effect", ""), ("media: X", ""), ("no kind 'X'", ""), ("rules: an object", ""), ("X is a number", ""),
        ("'X' is not a key like", ""), ("there is no X X", ""), ("'X' is neither fx", ""), ("step X", ""), ("'X' cannot be the name of a parameter", ""),
        ("X: there is no 'X'; they have", ""), ("steps must be", ""), ("params must be", ""), ("'ids' and 'names'", ""), ("'ids' and 'rating'", ""),
        ("rating is 0 to 5", ""), ("shapes cannot be read", ""), ("'X' is no marker colour", ""), ("X: there is no word", ""), ("type is required", ""),
        ("dur is required", ""), ("from is required", ""), ("X: each point is", ""), ("clip:X X", ""), ("ids: cannot read", ""),
        ("'X' is a text, not X", ""), ("number is required", ""), ("a picture", ""), ("decode is full", ""), ("path needs a folder", ""),
        ("track is required", ""), ("'X' is no kind of problem", ""), ("four_point goes", ""), ("range is an object", ""), ("'X' has no X: X", ""),
        ("X X for the person at this Mac", ""), ("the person at this Mac was not asked", ""), ("'keys' is required", ""), ("X; nothing was kept", ""),
        ("no setting 'X'", ""), ("rate is 16000", ""), ("eject needs", ""), ("'X' is no X track of a source", ""), ("clips: which subtitles", ""),
        ("to: edits or speech", ""), ("within: 0 to 10", ""), ("region: one of", ""), ("X (X): X", ""), ("tracks: X stands there twice", ""),
        ("missing 'by'", ""), ("preset: there is no", ""), ("texts: X", ""), ("glossary: ", ""), ("provider: there is no 'X'", ""), ("cuts[X]", ""),
        ("beds[X]", ""), ("secs: X is outside", ""), ("pace: X is outside", ""), ("lines[X]", ""), ("limits: there is no", ""), ("limits are numbers", ""),
        ("kinds: there is no", ""), ("there is no suite", ""), ("no task fits", ""), ("there is no task", ""), ("task X", ""), ("X bytes are more than", ""),
        ("there is no rule 'X'. Rules: X", ""), ("checksum: ", ""), ("path or job is required", ""), ("'X' is no recipe id", ""), ("no call between", ""),
        ("'X' is not sound, there is nothing", ""), ("'recipe' is required", ""), ("recipe 'X' (X)", ""), ("check 'X'", ""), ("'X' is no run", ""),
        ("there is no X (finished", ""), ("X: seconds of the tape", ""), ("like: 'X' is neither", ""), ("like: there is no media", ""),
        ("like: 'X' is no source time", ""), ("folder is required", ""), ("language 'X' is not one of", ""), ("longest: 0.1", ""), ("pad: 0 to 10", ""),
        ("words: ", ""), ("missing 'before'", ""), ("a span needs", ""), ("spans: ", ""), ("before: the number of a word", ""), ("items: each needs", ""),
        ("missing 'speaker'", ""), ("color: 'X' is not a label", ""), ("offset: [x", ""), ("points: one place", ""), ("points: give", ""), ("target: ", ""),
        ("aspect: 'X' is not", ""), ("files: which masks", ""), ("point: [x", ""), ("no box", ""), ("the review has no entry", ""), ("'X' is no review", ""),
        ("clip:X of the review", ""), ("a known readout time", ""), ("rolling_shutter: 'X' is not", ""), ("write: 'X' is not one", ""), ("X. X", ""),
        ("X: 'X' is an empty list", ""), ("X: 'X' is empty and names", ""), ("X (audio_file", ""), ("ir: no media", ""), ("ir: expected", ""),
        ("clip:X 'X': X; nothing", ""), ("objects is required", ""), ("seconds: X is outside", ""), ("no active timeline", ""), ("since is required", ""),
        ("revision X is", ""), ("X is not an address", ""), ("'X' is not an address", ""), ("'X' names no clip", ""), ("there is no X", ""),
        ("'X': the stretch is", ""),
    ];
    /// Sentences of `ensure!`, `bail!` and `context` in a source, with X for what varies.
    fn sentences(src: &str) -> Vec<String> {
        sentences_of(src, &["ensure!(", "bail!(", "anyhow!(", ".context(", ".with_context("])
    }
    /// The same of other calls than these.
    pub(crate) fn sentences_of(src: &str, keys: &[&str]) -> Vec<String> {
        let src = src.split("#[cfg(test)]").next().unwrap_or("");
        let code: String = src.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
        let mut out = vec![];
        for key in keys {
            for (i, _) in code.match_indices(key) {
                let body = &code[i + key.len()..];
                // to the bracket that closes it; texts inside
                let (mut depth, mut text, mut found, mut chars) = (1, None::<String>, None::<String>, body.chars().peekable());
                while let Some(c) = chars.next() {
                    match (&mut text, c) {
                        (Some(t), '\\') => match chars.next() {
                            Some('\n') => while chars.peek().is_some_and(|c| c.is_whitespace()) { chars.next(); },
                            Some('"') => t.push('"'),
                            Some(_) | None => t.push(' '),
                        },
                        (Some(_), '"') => {
                            let t = text.take().unwrap();
                            if found.is_none() && t.contains(' ') {
                                found = Some(t)
                            }
                        }
                        (Some(t), c) => t.push(c),
                        (None, '"') => text = Some(String::new()),
                        (None, '\'') if chars.clone().nth(1) == Some('\'') => {
                            chars.next();
                            chars.next();
                        }
                        (None, '(' | '[' | '{') => depth += 1,
                        (None, ')' | ']' | '}') => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                let Some(t) = found else { continue };
                // what stands in braces varies; doubled braces are braces
                let (mut s, mut d) = (String::new(), 0);
                let t = t.replace("{{", "\u{1}").replace("}}", "\u{2}");
                for c in t.chars() {
                    match c {
                        '{' => {
                            d += 1;
                            if d == 1 {
                                s.push('X')
                            }
                        }
                        '}' => d -= 1,
                        '\u{1}' if d == 0 => s.push('{'),
                        '\u{2}' if d == 0 => s.push('}'),
                        c if d == 0 => s.push(c),
                        _ => {}
                    }
                }
                out.push(s);
            }
        }
        out
    }
    /// No line of these tables is hidden behind a more general one before it: what it says is what is read.
    #[test]
    fn no_words_are_hidden() {
        let mut bad = vec![];
        for (p, en, zh) in [crate::refusals_photo::REFUSED, crate::refusals_cut::REFUSED, crate::refusals_more::REFUSED, crate::refusals_rest::REFUSED, crate::refusals_made::REFUSED, crate::refusals_deep::REFUSED, crate::refusals_colour::REFUSED, crate::refusals_together::REFUSED, crate::refusals_formulas::REFUSED, crate::refusals_exchange::REFUSED, crate::refusals_devices::REFUSED, crate::refusals_outside::REFUSED, crate::refusals_outside::LAST, crate::refusals_hand::REFUSED, crate::refusals_others::REFUSED].concat() {
            let n = p.matches("{}").count();
            let words: Vec<String> = (0..n).map(|i| format!("Q{i}")).collect();
            let s = p.split("{}").enumerate().map(|(i, b)| if i < n { format!("{b}Q{i}") } else { b.to_string() }).collect::<String>();
            for (lang, want) in [(Lang::En, if en.is_empty() { zh } else { en }), (Lang::Zh, zh)] {
                set_thread_lang(Some(lang));
                let got = said::error(&s);
                set_thread_lang(None);
                if got.as_deref() != Some(&*said::fill(want, &words)) {
                    bad.push(format!("{s}: {got:?}"))
                }
            }
        }
        assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.join("\n"));
    }
    /// Every sentence with which an edit of the timeline refuses has words in both languages: no plate says English in a Chinese interface, or an
    /// agent's sentence to a person.
    #[test]
    fn every_refusal_has_its_words() {
        crate::strings::register();
        let mut missing = vec![];
        let mut known = 0;
        let all = SOURCES.iter().map(|x| (x, 0)).chain(REST.iter().map(|x| (x, 1))).chain(MADE.iter().map(|x| (x, 2)));
        for ((name, src), part) in all {
            let all = sentences(src);
            for s in all {
                let s = if s.starts_with("X") && s.contains("the source is X frames long") { format!("{}{}", pn_model::edit::DISAGREE, &s[1..]) } else { s };
                let call = CALLS.iter().chain(CALLS_MORE.iter().filter(|_| part > 0 || MORE.contains(name))).chain(CALLS_REST.iter().filter(|_| part > 0)).chain(CALLS_MADE.iter().filter(|_| part > 1)).any(|(a, b)| s.starts_with(a) && s.ends_with(b) && !(a.is_empty() && b.is_empty()));
                set_thread_lang(Some(Lang::Zh));
                let zh = said::error(&s);
                set_thread_lang(Some(Lang::En));
                let en = said::error(&s);
                // and in every other language, its own words
                let others: Vec<(Lang, Option<String>)> = Lang::ALL[2..].iter().map(|l| {
                    set_thread_lang(Some(*l));
                    (*l, said::error(&s))
                }).collect();
                set_thread_lang(None);
                match (zh, en) {
                    (Some(z), Some(e)) => {
                        known += 1;
                        let han = z.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
                        assert!(han, "{name}: '{s}' has no Chinese: {z}");
                        for (l, w) in others {
                            if w.as_deref().is_none_or(|w| w == e && e.split(' ').count() > 2) {
                                missing.push(format!("{name}: '{s}' in {}: {w:?}", l.code()))
                            }
                        }
                        if e.contains("op=") || e.contains("clip:") {
                            missing.push(format!("{name}: {s} (speaks to an agent: {e})"))
                        }
                    }
                    _ if call => {}
                    _ => missing.push(format!("{name}: {s}")),
                }
            }
        }
        assert!(known > 150, "the test reads the sources: {known}");
        assert!(missing.is_empty(), "{} sentences without words:\n{}", missing.len(), missing.join("\n"));
    }
    /// A refusal of colour may be made in one place and said in another (`let why = …`, `Some(format!(…))`, then `"{why}; nothing was done"`): these reasons
    /// have words too, also with what is said behind them, and what a part of the colour page says by itself.
    #[test]
    fn every_reason_of_colour_has_its_words() {
        const REASONS: &[(&str, &str)] = &[
            ("applies", include_str!("../../commands/src/applies.rs")),
            ("printer", include_str!("../../commands/src/printer.rs")),
            ("tools/color", include_str!("../../commands/src/tools/color.rs")),
            ("tools/objects", include_str!("../../commands/src/tools/objects.rs")),
            ("tools/pickers", include_str!("../../commands/src/tools/pickers.rs")),
            ("tools/attributes", include_str!("../../commands/src/tools/attributes.rs")),
            ("tools/luts", include_str!("../../commands/src/tools/luts.rs")),
            ("tools/conform", include_str!("../../commands/src/tools/conform.rs")),
        ];
        // told to a program after it was done, as a warning: it has an effect only with something else; and no reason but a place
        const LATER: &[&str] = &["X is off", "X is X, which has no gain", "X at its X"];
        let (mut bad, mut known) = (vec![], 0);
        for (name, src) in REASONS {
            let mut all = sentences_of(src, &["Some(format!(", ".then(|| format!(", "let why = format!(", "then(|| {"]);
            if *name == "printer" {
                all.extend(sentences(src));
            }
            for s in all.into_iter().filter(|s| !LATER.iter().any(|l| s.starts_with(l))) {
                // a thing of its own beside another that is said with it
                for e in [s.clone(), format!("{s}; nothing was done"), format!("ops[0] (color_manage) failed; nothing was applied: {s}; nothing was done")] {
                    let words = [Lang::Zh, Lang::En].map(|l| {
                        set_thread_lang(Some(l));
                        let w = said::error(&e);
                        set_thread_lang(None);
                        w
                    });
                    match words {
                        [Some(z), Some(w)] => {
                            known += 1;
                            let han = |s: &str| s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
                            if !han(&z) || han(&w) || ["op=", "clip:", "nothing was done", "track:"].iter().any(|x| w.contains(x) || z.contains(x)) {
                                bad.push(format!("{name}: {e} says {z} and {w}"))
                            }
                        }
                        w => bad.push(format!("{name}: {e}: {w:?}")),
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.join("\n"));
        assert!(known > 60, "the test reads the sources: {known}");
    }
    #[test]
    fn the_speed_command_in_both_languages() {
        let e = "'c12' would need 126 frames but only 120 are free on V1: ripple, or keep the duration";
        for (l, want) in [(Lang::Zh, "c12 需要 126 帧，V1 上只有 120 帧的空间"), (Lang::En, "c12 needs 126 frames, V1 has room for 120")] {
            set_thread_lang(Some(l));
            assert_eq!(said::plate(e), want);
        }
        set_thread_lang(None);
    }
}
