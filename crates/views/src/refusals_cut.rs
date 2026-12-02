//! Why the cutting room refuses: tracks in order, changes that are taken over, roles, close-ups, the pace, what is drawn on markers, fields of one's own and lists of
//! metadata, in the words and the language of the interface.
use crate::said::Line;

pub(crate) const REFUSED: &[Line] = &[
    // a target that is locked, or whose clips are locked in place
    ("{} is {}, and it is the targeted {} track: unlock {}, target another one, or name the track", "{0} is locked: unlock it or make another track the target", "{0} 已锁定，请解锁或把其他轨道设为目标"),
    ("{} is {}, and one of the sounds goes there: unlock {}, or name another track for the first one", "{0} is locked, and one of the sounds goes there", "{0} 已锁定，而其中一路声音要放在那里"),
    // tracks in order
    ("none of these clips is a picture: tracks of pictures are put in order", "None of these clips is a picture", "这些片段都不是画面"),
    ("'{}' is no picture: tracks of pictures are put in order", "{0} is not a picture", "{0} 不是画面"),
    ("'{}' is a multicam timeline: its tracks are its angles", "{0} is a multicam timeline: its tracks are its angles", "{0} 是多机位时间线，轨道就是机位"),
    // what another timeline has
    ("'{}' has {} frames a second and '{}' {}: timelines of one rate are brought together", "{0} and {2} have different frame rates", "{0} 与 {2} 帧率不同"),
    ("'{}' is taken over as a whole: {}", "It is taken over as a whole", "只能整体采用"),
    ("{} is not empty: take over what becomes of its clips as well", "{0} is not empty: take over the changes of its clips as well", "{0} 不是空的，请同时采用其片段的更改"),
    ("'{}' goes to {}, which is not there: take over its track as well (+track:{})", "{0} goes to a track that is not here: take that over as well", "{0} 所在的轨道这里没有，请同时采用该轨道"),
    ("'{}' shows {} there, and here {}: nothing was taken over. A bin that is written to a file there (bin_file op=export) brings it here", "{0} shows {1} there and something else here: nothing was taken over", "{0} 在那个项目里使用的是 {1}，在这里对应的是别的内容：没有采用任何更改"),
    ("'{}' shows media that is not in this project (media:{})", "{0} shows media that is not in this project", "{0} 使用的媒体不在本项目中"),
    ("'{}' and '{}' would lie over each other on {} at {}: take over both, or neither", "{0} and {1} would lie over each other: take over both, or neither", "{0} 与 {1} 会重叠，请全部采用或都不采用"),
    ("a value of '{}' follows '{}', which is not there: take over that as well (+clip:{})", "A value of {0} follows {1}, which is not here: take that over as well", "{0} 的值跟随 {1}，但这里没有它，请同时采用"),
    ("there is no change '{}' between the two. There are: {}", "That difference is gone", "该差异已不存在"),
    ("from is this timeline as it is now", "It is this timeline as it is now", "这就是时间线的当前状态"),
    ("no timeline:{} in {}. Timelines there: {}", "The timeline is not in that state of the project", "该状态的项目中没有此时间线"),
    // roles
    ("the name of a role has at most 40 characters", "The name of a role has at most 40 characters", "角色名称最多 40 个字符"),
    ("the name of a role has no comma, colon, semicolon, quote or slash", "The name of a role has no comma, colon, semicolon, quote or slash", "角色名称不能含逗号、冒号、分号、引号或斜杠"),
    ("none of the clips of '{}' has the role '{}'; there are {}", "No clip of {0} has the role {1}", "{0} 中没有角色为 {1} 的片段"),
    ("'{}' is no role", "{0} is no role", "{0} 不是角色"),
    // close-ups and the pace
    ("'{}' is sound", "{0} is sound", "{0} 是声音"),
    ("{} is not inside of '{}' ({} to {})", "That time is not in {1}", "该时间不在 {1} 中"),
    ("nothing of '{}' is left behind {}", "Nothing of {0} is left behind that time", "{0} 在该时间之后没有内容"),
    ("no face was found in '{}' at {}: choose another frame, or give point=[x, y] (parts of the frame)", "No face was found in {0} here: choose another frame", "此处 {0} 中没有找到人脸，请换一帧"),
    ("there is no picture at {}", "There is no picture at {0}", "{0} 处没有画面"),
    ("'{}' has no picture", "{0} has no picture", "{0} 没有画面"),
    ("'{}' has no timecode", "{0} has no timecode", "{0} 没有时间码"),
    ("'{}' was not recorded at the time of {}. There were: {}", "{0} was not recorded at this time", "{0} 当时没有录制"),
    ("only a recording has a timecode: source is media", "Only a recording has a timecode", "只有录制的素材有时间码"),
    ("none of the clips of '{}' was recorded at the time of '{}'", "No clip of {0} was recorded at the time of {1}", "{0} 中没有与 {1} 同时录制的片段"),
    ("long ({} s) is less than short ({} s): a shot would be both", "Long shots begin below short ones: a shot would be both", "长镜头的起点低于短镜头的上限"),
    // folders that are watched
    ("{} is not watched", "{0} is not watched", "没有监视 {0}"),
    // what is drawn
    ("a marker has at most {} shapes, not {}", "A marker has at most {0} shapes", "一个标记最多 {0} 个图形"),
    ("nothing is drawn on this marker: marker(op=annotate)", "Nothing is drawn on this marker", "该标记上没有批注"),
    ("a guide is at {}: a part of the frame, -1 to 2", "A guide lies in the frame or near it", "参考线须在画面内或附近"),
    ("a timeline has at most {} guides, not {}", "A timeline has at most {0} guides", "一条时间线最多 {0} 条参考线"),
    // fields of one's own, lists
    ("'{}' is a date, year-month-day, and '{}' is none", "{0} is a date, year-month-day: {1} is none", "{0} 是日期（年-月-日），{1} 不是"),
    ("'{}' is yes or no, and '{}' is neither", "{0} is yes or no: {1} is neither", "{0} 为是或否，{1} 不是"),
    ("'{}' is a number, and '{}' is none", "{0} is a number: {1} is none", "{0} 是数字，{1} 不是"),
    ("'{}' is one of {}, and not '{}'", "{0} is one of {1}: {2} is none of them", "{0} 只能是 {1}，{2} 不是"),
    ("'{}' cannot be the name of a field: letters, digits and _ only, a letter first", "{0} cannot be the name of a field: letters, digits and _ only, a letter first", "{0} 不能作为字段名：只能用字母、数字和 _，以字母开头"),
    ("'{}' is a word of Pounce", "{0} is a word of Pounce", "{0} 是 Pounce 的用词"),
    ("a choice needs choices", "Give the choices, between commas", "请填写选项，以逗号分隔"),
    ("choices are of kind choice", "Choices are of kind Choice", "选项只用于选项类型"),
    ("'{}' cannot be a {}: {} say otherwise; mend those first", "{0} has values that do not fit: {2}", "{0} 已有不合规的值：{2}"),
    ("a project has at most 100 fields of its own", "A project has at most 100 fields of its own", "项目最多 100 个自定义字段"),
    ("there is no field '{}' of one's own. Fields: {}", "There is no field {0}", "没有字段 {0}"),
    ("the list has no column by which its rows are found: {}; it has {}", "The list has no column of file names, clip names, timecodes or reels", "列表中没有文件名、片段名、时间码或卷号"),
    ("the list is written as .csv, not {}", "The list is written as .csv", "列表须存为 .csv"),
    ("match: the list has no column '{}'; it has {}", "The list has no column {0}", "列表中没有列 {0}"),
    ("{} of line {}: {}; nothing was written (dry_run=true shows all)", "Line {1}: {2}", "第 {1} 行：{2}"),
    ("the list is empty", "The list is empty", "列表为空"),
];
