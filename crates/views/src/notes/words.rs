//! What the model says about a damaged project file, in the words and the language of the interface: the object, where it is, what was changed
//! (G-85). `pn_model::load` writes sentences with addresses, for agents; every one of them has words here (a test reads its source).
use crate::objects::{Obj, fx_schema, schema_name};
use crate::params::look::param_name;
use crate::said::{Line, fill, parts, take};
use pn_base::Id;
use pn_model::params::{ParamDef, ParamSchema};
use pn_model::{Clip, Project, Sequence, schemas};
use pn_ui::i18n::{Lang, lang, pick};
use std::collections::HashMap;
use std::sync::OnceLock;

/// What was done to an object, or what is wrong with it. An empty English text: as it was said.
const ABOUT: &[Line] = &[
    ("what it was made of cannot be read, it cannot be reset", "What it was made of cannot be read: it cannot be reset", "原来的内容无法读取，不能重置"),
    (
        "its right eye, media {}, is not in the project (a version before 8, 0.4, does not know pairs and may have removed it there): this recording is shown in both eyes",
        "its right eye, media {0}, is not in the project (a version before 8, 0.4, does not know pairs and may have removed it there): this recording is shown in both eyes",
        "它的右眼素材 {0} 不在项目中（8 之前的版本 0.4 不认识双眼素材，可能在那里将其删除）：两眼都显示这段素材",
    ),
    (
        "{} was longer than {} bytes, the rest is cut off",
        "{0} was longer than {1} bytes, the rest is cut off",
        "{0}超过 {1} 字节，多出的部分已截去",
    ),
    ("{} had keyframes at impossible times, they are gone", "{0}: keyframes at impossible times are gone", "{0}：时间不可能的关键帧已移除"),
    (
        "{} held another kind of value, it has its default",
        "{0} held another kind of value, it has its default",
        "{0}：值的类型不对，已恢复默认",
    ),
    ("{} had {} numbers, it has {}", "{0} had {1} numbers, it has {2}", "{0}有 {1} 个数，现为 {2} 个"),
    ("{} had keyframes outside its limits ({} to {})", "{0}: keyframes were outside {1} to {2}", "{0}：关键帧超出 {1} 至 {2}，已收回"),
    ("{} was {}, it is {} (limits {} to {})", "{0} was {1}, it is {2} ({3} to {4})", "{0}原为 {1}，现为 {2}（范围 {3} 至 {4}）"),
    (
        "its {} '{}' is unknown, the space it works in stands in for it, here and in {} more",
        "{0} “{1}” is unknown, the node's own space is used, here and in {2} more",
        "{0}“{1}”不认识，按节点自身的空间处理，另有 {2} 处",
    ),
    (
        "its {} '{}' is unknown, the space it works in stands in for it",
        "{0} “{1}” is unknown, the node's own space is used",
        "{0}“{1}”不认识，按节点自身的空间处理",
    ),
    (
        "its {} '{}' is unknown, {} stands in for it, here and in {} more",
        "{0} “{1}” is unknown, shown as {2}, here and in {3} more",
        "{0}“{1}”不认识，按 {2} 显示，另有 {3} 处",
    ),
    ("its {} '{}' is unknown, {} stands in for it", "{0} “{1}” is unknown, shown as {2}", "{0}“{1}”不认识，按 {2} 显示"),
    ("its colour space '{}' is not in the library, the definition that it carries is used", "colour space “{0}” is not in the library, the one that the project carries is used", "色彩空间“{0}”不在资料库中，使用项目自带的定义"),
    ("its colour space '{}' is another one in the library, the project keeps its own until one is chosen", "colour space “{0}” is another one in the library, the project keeps its own until one is chosen", "资料库中的色彩空间“{0}”定义不同，选定之前项目沿用自带的定义"),
    ("its colour space '{}' cannot be read from it: {}", "colour space “{0}” cannot be read from the project: {1}", "无法从项目中读取色彩空间“{0}”：{1}"),
    ("{} colour spaces that it carried were none or stood there twice: {}", "{0} colour spaces that it carried were none or stood there twice: {1}", "项目自带的 {0} 个色彩空间无效或重复：{1}"),
    ("it carried {} colour spaces, {} of them are kept", "it carried {0} colour spaces, {1} of them are kept", "项目自带 {0} 个色彩空间，保留 {1} 个"),
    ("its {} '{}' is unknown, it has no effect", "{0} “{1}” is unknown, it has no effect", "{0}“{1}”不认识，没有作用"),
    ("its picture tracks are not in the file", "", "画面轨道不在文件里"),
    ("its sound tracks are not in the file", "", "声音轨道不在文件里"),
    ("its media are not in the file", "", "媒体不在文件里"),
    ("its clips are not in the file", "", "片段不在文件里"),
    ("the nodes of a grade are not in the file", "The nodes of a grade are not in the file", "调色的节点不在文件里"),
    ("its {} is not in the file, it has its default", "{0} is not in the file, it has its default", "{0}不在文件里，已用默认值"),
    ("its start is not in the file; it is behind everything, on a track 'Recovered'", "", "起点不在文件里，已移到末尾的轨道“Recovered”"),
    (
        "{} picture clip(s) that sound is linked to are not in the file, of {}",
        "{0} pictures that sound is linked to are not in the file: {1}",
        "{0} 个与声音链接的画面片段不在文件里：{1}",
    ),
    (
        "{} sound clip(s) that pictures are linked to are not in the file, of {}",
        "{0} sounds that pictures are linked to are not in the file: {1}",
        "{0} 个与画面链接的声音片段不在文件里：{1}",
    ),
    (
        "{} had {} numbers, it has {}: the others are the usual ones",
        "{0} had {1} numbers of {2}: the others are the usual ones",
        "{0}只有 {1} 个数，应有 {2} 个，其余已用默认值",
    ),
    ("{} is empty, it has its default", "{0} was empty, it has its default", "{0}为空，已恢复默认"),
    ("{} is no number, it has its default", "{0} was no number, it has its default", "{0}不是数字，已恢复默认"),
    ("{} is no number, it counts as {}", "{0} was no number, it counts as {1}", "{0}不是数字，按 {1} 处理"),
    ("{}: its keyframes were not in order", "{0}: keyframes were not in order", "{0}：关键帧次序不对，已排好"),
    (
        "{} stands in the file several times, the last one counts",
        "{0} stood in the file several times, the last one counts",
        "{0}在文件里出现多次，以最后一个为准",
    ),
    ("its {} had {} bytes, {} are left", "{0} had {1} bytes, {2} are left", "{0}有 {1} 字节，保留 {2}"),
    ("its in and out points were impossible, they are gone", "", "入点和出点不可能成立，已清除"),
    ("what its photos are no larger than had sizes that there are not; they went", "", "照片的尺寸上限里有不存在的尺寸，已去掉"),
    ("had the id {}, which is none; it has {}", "Had no identity, it has a new one", "没有有效的编号，已换新编号"),
    (
        "had the id {}, which another object has; it has {}",
        "Shared its identity with another object, it has a new one",
        "与另一对象编号相同，已换新编号",
    ),
    ("was also called {}", "Was filed under another identity", "登记的编号不一致，已统一"),
    ("another node has its id, it has {}", "Shared its identity with another node, it has a new one", "与另一节点编号相同，已换新编号"),
    ("had no id of its own, it has {}", "Had no identity of its own, it has a new one", "没有自己的编号，已换新编号"),
    ("its bin is not there, it lies outside", "", "所在素材箱不存在，已移到外面"),
    ("lay in itself, it lies outside", "", "曾放在自己里面，已移到外面"),
    ("lay in a bin that is not there, it lies outside", "", "所在素材箱不存在，已移到外面"),
    ("its frame rate was {}, it is {}, and its clips begin with its frames", "", "帧率原为 {0}，现为 {1}，片段已对齐到帧"),
    ("its {} columns of {}x{} did not fit its width, they are {}", "Its {0} columns of {1}:{2} pixels did not fit its width: they are {3}", "{1}:{2} 像素的 {0} 列与宽度不符，现为 {3} 列"),
    ("its pixels were {}x{} with {} columns, they are square", "Its pixels were {0}:{1} with {2} columns: they are square", "像素原为 {0}:{1}、{2} 列，现为方形像素"),
    ("was {}x{}, it is {}x{} (16 to 16384, even)", "Was {0} × {1}, it is {2} × {3}", "画面尺寸原为 {0} × {1}，现为 {2} × {3}"),
    ("its sample rate was {}, it is 48000", "", "采样率原为 {0}，现为 48000"),
    ("its markers were not in order", "", "标记次序不对，已排好"),
    ("it was a chapter, which markers of clips are not", "", "片段标记不能作章节，已去掉"),
    ("it was a cue of ADR, which markers of clips are not", "", "片段标记不能作补录提示，已去掉"),
    ("its clips were not in order", "", "片段次序不对，已排好"),
    ("was filed as another kind", "Was filed as another kind of track", "登记为另一种轨道，已更正"),
    (
        "lay over the clip before it, it is on a track 'Recovered'",
        "Overlapped the clip before it, now on the track “Recovered”",
        "与前一片段重叠，已移到轨道“Recovered”",
    ),
    (
        "does not fit there, it is on a track 'Recovered'",
        "Did not fit there, now on the track “Recovered”",
        "原来的位置放不下，已移到轨道“Recovered”",
    ),
    (
        "began at {}, where nothing can lie; it is behind everything, on a track 'Recovered'",
        "Began at {0}, where nothing can lie; now at the end, on the track “Recovered”",
        "起点 {0} 不可能成立，已移到末尾的轨道“Recovered”",
    ),
    ("began at {}, what lay before 0 is cut off", "", "起点为 {0}，0 之前的部分已剪去"),
    ("reached to {}, it ends at the limit of a timeline", "", "终点为 {0}，现止于时间线的上限"),
    ("its length was {}, it is {}", "", "长度原为 {0}，现为 {1}"),
    ("lay between two frames, it begins at {}", "", "落在两帧之间，现从 {0} 开始"),
    ("its fades did not fit, they are {} and {}", "", "淡入淡出放不下，现为 {0} 和 {1}"),
    ("its speed was {}, it runs backwards at {}", "", "速度原为 {0}，现为倒放 {1}"),
    ("its speed was 0, it is 1", "Its speed was 0, it is 100 %", "速度原为 0，现为 100 %"),
    ("points of its speed ramp were impossible or not in order", "", "变速曲线的点不可能成立或次序不对，已整理"),
    ("curves of its speed ramp were impossible, they are the usual ones", "", "变速曲线的缓动不可能成立，已改为默认"),
    ("its transition had no possible length, it is gone", "", "转场的长度不可能成立，已移除"),
    ("its transitions or fades did not fit, they are shorter", "", "转场或淡入淡出放不下，已缩短"),
    ("its grade group is not there, it is in none", "", "所属调色组不存在，已移出"),
    ("settings of its stabilisation were impossible, they are the usual ones", "", "稳定的设置不可能成立，已恢复默认"),
    ("points of a curve were impossible", "", "曲线的点不可能成立，已收回"),
    ("points of a curve were not in order", "", "曲线的点次序不对，已排好"),
    ("had {} inputs, it has {}", "", "有 {0} 个输入，现为 {1} 个"),
    (
        "node {} was connected to node {}, which is not there",
        "A node was connected to one that is not there",
        "有节点连到不存在的节点，已断开",
    ),
    (
        "the key of node {} was connected to node {}, which is not there",
        "A key was connected to a node that is not there",
        "有节点的键连到不存在的节点，已断开",
    ),
    (
        "the output was connected to node {}, which is not there",
        "The output was connected to a node that is not there",
        "输出连到不存在的节点，已断开",
    ),
    ("node {} read itself, that connection is cut", "A node read itself, that connection is cut", "有节点连到自己，已断开"),
    ("its outline was impossible", "", "轮廓不可能成立，已收回"),
    ("points of its warp were impossible", "", "颜色扭曲的点不可能成立，已收回"),
    ("its warp had {} points, it has {}", "Its warp had {0} points, it has {1}", "颜色扭曲有 {0} 个点，保留 {1} 个"),
    ("more curves than keys can be", "More curves than keyframes can be, the rest is gone", "曲线多于关键帧的上限，其余已去除"),
    ("more outlines than keys can be", "More outlines than keyframes can be, the rest is gone", "轮廓多于关键帧的上限，其余已去除"),
    ("strokes over its mask were impossible", "", "遮罩笔触不可能成立，已去除"),
    ("what it follows was impossible", "", "跟随的范围不可能成立，已收回"),
    (
        "contained itself through '{}'; those clips show an empty timeline",
        "Contained itself through {0}; those clips show an empty timeline",
        "经“{0}”包含了自己，这些片段现显示空时间线",
    ),
    ("showed angle {}, the last one is {}", "", "机位为 {0}，最后一个是 {1}"),
    ("its linked clip is not there, it is unlinked", "", "链接的片段不存在，已取消链接"),
    ("was linked to another timeline, it is linked here only", "", "链接到另一时间线，现只在本时间线内链接"),
    ("had {} streams of pictures, 256 are left", "", "有 {0} 路画面，保留 256 路"),
    ("had {} streams of sounds, 256 are left", "", "有 {0} 路声音，保留 256 路"),
    ("was turned by {} degrees, it is not turned", "", "旋转了 {0} 度，已归零"),
    ("was turned by {} degrees by hand, and is as its file says", "", "手动旋转了 {0} 度，已按文件显示"),
    ("its frame rate was {}, it counts as 24", "", "帧率原为 {0}，按 24 处理"),
    ("the range of the subclip was empty, all of the media is its", "", "子片段的范围是空的，现为整个媒体"),
    (
        "{} of its transcripts had words that are none or stood twice, that is gone",
        "{0} transcripts had words that are none or stood twice, that is gone",
        "{0} 份转写里有无效或重复的内容，已移除",
    ),
    ("what was measured of its sound had {}, that is gone", "what was measured of its sound was none, it is measured again", "对其声音的测量结果无效，将重新测量"),
    ("what is seen in its pictures had {}, that is gone", "some of what is seen in its pictures was impossible, that is gone", "画面内容中有无效的条目，已移除"),
    ("comments stood at impossible times or had drawings that are none", "", "批注的时间或图形不可能成立，已整理"),
    ("guides that lie far outside were left out", "", "远离画面的参考线已移除"),
    ("trims that move, or are there twice, were left out", "", "带关键帧或重复的版本修整已移除"),
    ("shapes that cannot be drawn were left out", "", "无法绘制的图形已移除"),
    ("fields of one's own without a name, or of one name, were left out", "", "没有名称或重名的自定义字段已移除"),
    (
        "{} connections of its mixer were impossible, they are gone",
        "{0} connections of its mixer were impossible, they are gone",
        "调音台有 {0} 处连接不可能成立，已断开",
    ),
    (
        "{} of its looks of characters were impossible, they are gone",
        "{0} looks of its characters were impossible, they are gone",
        "有 {0} 处字符样式不可能成立，已移除",
    ),
    ("showed take {} of {}, it shows the first", "", "选用第 {0} 个备选，共 {1} 个，现用第一个"),
    (
        "{} of its takes began or ran at impossible values",
        "{0} of its takes began or ran at impossible values",
        "{0} 个备选的起点或速度不可能成立，已收回",
    ),
    (
        "{} of its nodes, wires or published parameters were impossible, they are put right or gone",
        "{0} of its nodes, wires or published parameters were impossible",
        "有 {0} 处节点、连线或发布的参数不可能成立，已整理",
    ),
    (
        "{} followed itself through a link, its own value stands again",
        "{0} followed itself through a link, its own value stands again",
        "{0}经链接跟随了自己，链接已移除",
    ),
    ("{} was {}, it is {}", "{0} was {1}, it is {2}", "{0}原为 {1}，现为 {2}"),
    // refused
    ("its timelines are not in the file", "", "时间线不在文件里"),
    ("its frame rate is not in the file", "", "帧率不在文件里"),
    ("its frame rate is {}, and no timeline can have that", "", "帧率为 {0}，时间线不支持"),
    ("it has {} tracks of a kind, at most {} are possible", "", "同类轨道有 {0} 条，最多 {1} 条"),
    ("clips without a possible place do not fit behind the others", "", "没有可能位置的片段在末尾也放不下"),
    ("{} clips lie over each other", "", "{0} 个片段互相重叠"),
    ("timelines lie in each other {} deep below it, at most {} can be opened", "", "其中时间线嵌套 {0} 层，最多 {1} 层"),
];
/// Sentences without an object of their own.
const WHOLE: &[Line] = &[
    ("words and fonts that stood there twice are gone", "Words and fonts that stood there twice are gone", "重复的词与字体已移除"),
    ("notes that cannot be are gone", "Notes of a MIDI file that cannot be are gone", "MIDI 中不可能的音符已移除"),
    ("the counter of ids was {}, it is {}", "The numbering inside the project was wrong and is corrected", "项目内部的编号不一致，已更正"),
    (
        "the identity of the project was damaged: it has a new one, so the steps and versions kept under the old one are not found",
        "",
        "项目的标识已损坏，已换新的，旧标识下的步骤和版本找不到了",
    ),
    ("the frame rate of new timelines was {}, it is {}", "", "新时间线的帧率原为 {0}，现为 {1}"),
    (
        "the size of new timelines was {}x{}, it is {}x{}",
        "The size of new timelines was {0} × {1}, it is {2} × {3}",
        "新时间线的画面尺寸原为 {0} × {1}，现为 {2} × {3}",
    ),
    ("the {} columns of {}x{} of new timelines did not fit their width, they are {}", "The {0} columns of {1}:{2} pixels of new timelines did not fit their width: they are {3}", "新时间线 {1}:{2} 像素的 {0} 列与宽度不符，现为 {3} 列"),
    ("the pixels of new timelines were {}x{} with {} columns, they are square", "The pixels of new timelines were {0}:{1} with {2} columns: they are square", "新时间线的像素原为 {0}:{1}、{2} 列，现为方形像素"),
    ("the sample rate of new timelines was {}, it is 48000", "", "新时间线的采样率原为 {0}，现为 48000"),
    ("there is no timeline to open", "", "没有可打开的时间线"),
    (
        "'{}' is the open timeline: the one that was is not there",
        "{0} is the open timeline: the one that was is not there",
        "原来打开的时间线不存在，现打开“{0}”",
    ),
    (
        "media {} is not in the file: {} clip(s) such as '{}' use media {}, which is offline",
        "Its media is not in the file and counts as offline (clips: {1})",
        "媒体不在文件里，按离线处理（{1} 个片段）",
    ),
    (
        "timeline {} is not in the file: {} clip(s) use the empty timeline {} '{}'",
        "Is not in the file, its clips show an empty timeline (clips: {1})",
        "不在文件里，{1} 个片段现显示空时间线",
    ),
    (
        "composition {} is not in the file: {} clip(s) or effect(s) such as of '{}' use the empty composition {}",
        "A composition is not in the file, what used it has an empty one (uses: {1})",
        "合成不在文件里，{1} 处使用现为空合成",
    ),
    ("a workflow or what a timeline follows was damaged and has been put right", "", "有流程或时间线的跟随关系已损坏，已修复"),
    ("a bin, grade group, still or render job was damaged and has been put right", "", "有素材箱、调色组、静帧或渲染任务已损坏，已修复"),
    ("the project was damaged and has been put right", "", "项目已损坏，已修复"),
    ("and {} more like these ({})", "{0} more of the same kind", "另有 {0} 处同类"),
    // without effect
    (
        "{} clip(s) were stabilised by an earlier version whose result was only in the cache: stabilise them again",
        "{0} clips were stabilised by an earlier version; stabilise them again",
        "{0} 个片段由较早的版本稳定，请重新稳定",
    ),
    (
        "{} expression(s) said contrast or saturation of a node as the factor of 0.4 (1 = as it is): they are written in the numbers of now (0 = as it is, -100 = none) and give what they gave: {}",
        "{0} expressions said contrast or saturation of a node as the factor of 0.4; they are written in the numbers of now and give what they gave: {1}",
        "{0} 个表达式按 0.4 的倍数表示节点的对比度或饱和度，现已改写为当前的数值，结果不变：{1}",
    ),
    (
        "a version before 8 (0.4) saved this film: {} expression(s) on contrast or saturation of a node are in its numbers there, and are written in the numbers of now again: {}",
        "A version before 8 (0.4) saved this film: {0} expressions on contrast or saturation of a node are in its numbers there and are written in the numbers of now again: {1}",
        "此影片由 8 之前的版本（0.4）存储过：其中 {0} 个关于节点对比度或饱和度的表达式按该版本的数值书写，现已重新改写为当前的数值：{1}",
    ),
    (
        "somebody else saved this film since this version did (a version before 8, 0.4, or another program): {} DNG(s) that were made there are developed as there, with their tone curve taken out of the light above white: {}",
        "Somebody else saved this film since (a version before 8, 0.4, or another program): {0} DNGs made there are developed as there, their tone curve taken out of the light above white: {1}",
        "此影片之后由 8 之前的版本（0.4）或别的程序存储过：在那里加入的 {0} 个 DNG 按那里的方式冲洗，色调曲线从白色以上的光中去除：{1}",
    ),
    (
        "somebody else saved this film since this version did (a version before 8, 0.4, or another program): {} photo(s) that were placed there keep the frame of their album for their perspective and effects, as there: {}",
        "Somebody else saved this film since (a version before 8, 0.4, or another program): {0} photos placed there keep the frame of their album for perspective and effects, as there: {1}",
        "此影片之后由 8 之前的版本（0.4）或别的程序存储过：在那里放入的 {0} 张照片的透视和效果沿用相册的画幅，与那里一致：{1}",
    ),
    (
        "somebody else saved this film since this version did (a version before 8, 0.4, or another program): {} of its snapshots hold what was made there, and are restored as it looked there",
        "Somebody else saved this film since (a version before 8, 0.4, or another program): {0} of its snapshots hold what was made there and are restored as it looked there",
        "此影片之后由 8 之前的版本（0.4）或别的程序存储过：其中 {0} 个快照含有在那里加入的内容，恢复时与那里所见一致",
    ),
    (
        "this film has no note of the version that wrote it (a copy without its attributes, or written anew by a version before 8, 0.4, with Save As or Duplicate, or by another program), and what was made where it was written cannot be told from what this version made; {} DNG(s) that hold a tone curve are developed as this version develops them, those of them that were made in 0.4 had the curve taken out of the light above white there: {}",
        "This film has no note of the version that wrote it (a copy without its attributes, or written anew by a version before 8, 0.4, with Save As or Duplicate, or by another program), and what was made where it was written cannot be told from what this version made. {0} DNGs that hold a tone curve are developed as this version develops them; those made in 0.4 had the curve taken out of the light above white there: {1}",
        "此影片没有写入它的版本所留的记号（复制时丢了附加属性，或由 8 之前的版本 0.4 用“另存为”“复制”、或由别的程序重新写出），在写它的地方加入的内容无法与本版本加入的区分。{0} 个含色调曲线的 DNG 按本版本的方式冲洗；其中在 0.4 加入的，在那里色调曲线是从白色以上的光中去除的：{1}",
    ),
    (
        "this film has no note of the version that wrote it (a copy without its attributes, or written anew by a version before 8, 0.4, with Save As or Duplicate, or by another program), and what was made where it was written cannot be told from what this version made; {} photo(s) of albums size their perspective and effects by the photo, as this version does, those of them that were placed in 0.4 went by the frame of their album there: {}",
        "This film has no note of the version that wrote it (a copy without its attributes, or written anew by a version before 8, 0.4, with Save As or Duplicate, or by another program), and what was made where it was written cannot be told from what this version made. {0} photos of albums size their perspective and effects by the photo, as this version does; those placed in 0.4 went by the frame of their album there: {1}",
        "此影片没有写入它的版本所留的记号（复制时丢了附加属性，或由 8 之前的版本 0.4 用“另存为”“复制”、或由别的程序重新写出），在写它的地方加入的内容无法与本版本加入的区分。相册中 {0} 张照片的透视和效果按照片本身计算，与本版本一致；其中在 0.4 放入的，在那里沿用相册的画幅：{1}",
    ),
    (
        "this unsaved work may have been made by an older Pounce (0.4, or 0.5.0) and is shown as this version shows it: {} DNG(s) in it look otherwise in 0.4, which took their tone curve out of the light above white: {}",
        "This unsaved work may have been made by an older Pounce (0.4, or 0.5.0) and is shown as this version shows it: {0} DNGs in it look otherwise in 0.4, which took their tone curve out of the light above white: {1}",
        "这份未存储的工作可能由较早的 Pounce（0.4 或 0.5.0）所做，现按本版本的方式显示：其中 {0} 个 DNG 在 0.4 中看起来不同，那里将其色调曲线从白色以上的光中去除：{1}",
    ),
    (
        "this unsaved work may have been made by an older Pounce (0.4, or 0.5.0) and is shown as this version shows it: {} photo(s) in it look otherwise in 0.4, where their perspective and effects went by the frame of their album: {}",
        "This unsaved work may have been made by an older Pounce (0.4, or 0.5.0) and is shown as this version shows it: {0} photos in it look otherwise in 0.4, where perspective and effects went by the frame of their album: {1}",
        "这份未存储的工作可能由较早的 Pounce（0.4 或 0.5.0）所做，现按本版本的方式显示：其中 {0} 张照片在 0.4 中看起来不同，那里透视和效果按相册的画幅计算：{1}",
    ),
    (
        "{} recording(s) that this version showed as fisheyes were given another projection by a version before 8 (0.4), which counts now: {}",
        "{0} recordings that this version showed as fisheyes were given another projection by a version before 8 (0.4), which counts now: {1}",
        "{0} 个本版本按鱼眼显示的素材，在 8 之前的版本（0.4）中被设为另一种投影，现以该投影为准：{1}",
    ),
    (
        "{} of them follow a parameter that is said in another scale than their own and may give a little otherwise than in 0.4; look at them: {}",
        "{0} of them follow a parameter in another scale and may give a little otherwise than in 0.4; look at them: {1}",
        "其中 {0} 个跟随另一种数值的参数，结果可能与 0.4 略有不同，请检查：{1}",
    ),
    (
        "{} job(s) of the render queue had no range of their own and followed the marks, now each has the one that the marks give: {}",
        "{0} jobs of the render queue followed the marks, they have a range of their own now: {1}",
        "渲染队列中有 {0} 个任务原来随出入点变化，现已按当前出入点固定各自的范围：{1}",
    ),
    (
        "{} document(s) in grey with a colour profile are drawn by the tone curve of their profile now, and look a little otherwise than when the project was saved: {}",
        "{0} documents in grey with a colour profile are drawn by the tone curve of their profile now and look a little different: {1}",
        "{0} 个带色彩配置文件的灰度文档现在按配置文件的色调曲线显示，看起来与存储时略有不同：{1}",
    ),
    (
        "{} recording(s) of a sound field are decoded for the loudspeakers of their track now, and sound a little otherwise than when the project was saved: {}",
        "{0} recordings of a sound field are decoded for the loudspeakers of their track now and sound a little different: {1}",
        "{0} 个声场录音现在按轨道的扬声器布局解码，听起来与存储时略有不同：{1}",
    ),
    (
        "{} media have masks of skin, hair, clothes or parts of a face, which are found otherwise now: one that has to be made again may look otherwise than when the project was saved: {}",
        "{0} media have masks of skin, hair, clothes or parts of a face. A mask that has to be made again may look different: {1}",
        "{0} 个素材带有皮肤、头发、衣服或五官的蒙版，重新生成后可能与存储时略有不同：{1}",
    ),
    ("made by a newer Pounce (format {}, this one writes {})", "Made by a newer version", "由较新版本创建"),
    (
        "{} window(s) are of a kind this version does not know: kept in the file, without effect",
        "{0} windows of an unknown kind have no effect, they stay in the file",
        "{0} 个窗口的类型此版本不认识，保留在文件里，没有作用",
    ),
    (
        "kept in the file but without effect, because this version does not know it: {}",
        "Unknown to this version, kept in the file without effect: {0}",
        "此版本不认识，保留在文件里，没有作用：{0}",
    ),
    (
        "timelines lie inside each other more than {} deep, the innermost are not shown: {}",
        "",
        "时间线嵌套超过 {0} 层，最里面的不显示：{1}",
    ),
    (
        "{} media from beside the project, where this copy of it has them, not from their old place: {}",
        "Media taken from beside the project, not from their old place ({0}): {1}",
        "{0} 个媒体取自项目旁边，不再取自原位置：{1}",
    ),
    (
        "{} media from their old place, another recording of that name lies beside the project: {}",
        "Media taken from their old place, another recording of that name lies beside the project ({0}): {1}",
        "{0} 个媒体仍取自原位置，项目旁边的同名文件是另一段素材：{1}",
    ),
    // refused
    ("the file holds {} objects, a project at most {}", "", "文件有 {0} 个对象，项目最多 {1} 个"),
    ("the file holds {} values, a project at most {}", "", "文件有 {0} 个数值，项目最多 {1} 个"),
    ("the file has {} MB, a project at most {}", "", "文件有 {0} MB，项目最多 {1} MB"),
    ("an object has the id {}, which leaves no room for new ones", "", "有对象的编号为 {0}，无法再添加对象"),
    ("the project has {} grade groups, at most {} are possible", "", "有 {0} 个调色组，最多 {1} 个"),
    ("the project cannot be put right: {}", "The project cannot be put right", "项目无法修复"),
    ("not a Pounce project", "", "不是 Pounce 项目"),
    ("not a valid project file: EOF {}", "The file is not complete", "文件不完整"),
    ("not a valid project file: {} at line {} column {}", "Not readable at line {1}", "第 {1} 行无法读取"),
    ("not a valid project file{}", "Not a project file", "不是项目文件"),
];
/// Why a value cannot be read.
const WHY: &[Line] = &[
    ("invalid type: {}, expected {}", "{0} instead of {1}", "应为{1}，文件里是{0}"),
    ("invalid value: {}, expected {}", "{0} is not possible", "不可能是{0}"),
    ("invalid length {}, expected {}", "{0} values, there should be {1}", "有 {0} 个值，应为 {1}"),
    ("missing field `{}`", "Missing", "缺少"),
    ("unknown variant `{}`{}", "{0} is unknown", "不认识“{0}”"),
];
/// Values as the model names them, and fields of the file.
const NOUNS: &[(&str, &str, &str)] = &[
    ("meta", "metadata", "元数据"),
    ("name", "name", "名称"),
    ("notes", "notes", "备注"),
    ("note", "note", "备注"),
    ("search", "search", "搜索条件"),
    ("query", "search", "搜索条件"),
    ("album", "album", "相册"),
    ("path", "path", "路径"),
    ("proxy's path", "proxy's path", "代理路径"),
    ("colour space", "colour space", "色彩空间"),
    ("camera rule", "camera rule", "摄影机规则"),
    ("auto", "automatic rate and size", "自动的帧率和画面尺寸"),
    ("output colour space", "output colour space", "输出色彩空间"),
    ("working colour space", "working colour space", "工作色彩空间"),
    ("input colour space", "input colour space", "输入色彩空间"),
    ("colour space of a node", "colour space of a node", "节点的色彩空间"),
    ("display transform", "display transform", "显示变换"),
    ("gamut limit", "gamut limit", "色域限制"),
    ("white", "white of the picture", "画面白点"),
    ("mapping of SDR into HDR", "mapping of SDR into HDR", "HDR 中的 SDR"),
    ("mapping of HDR into SDR", "mapping of HDR into SDR", "SDR 中的 HDR"),
    ("LUT input", "LUT input", "LUT 输入"),
    ("LUT output", "LUT output", "LUT 输出"),
    ("LUT folder", "LUT folder", "LUT 文件夹"),
    ("LUT", "LUT", "LUT"),
    ("language", "language", "语言"),
    ("label of a node", "label of a node", "节点标签"),
    ("type of a node", "type of a node", "节点类型"),
    ("mix of a LUT", "mix of a LUT", "LUT 混合"),
    ("place of a node", "place of a node", "节点位置"),
    ("start of a loader", "start of a loader", "载入节点的起点"),
    ("published parameter", "published parameter", "发布的参数"),
    ("template", "template", "模板"),
    ("generator", "generator", "生成器"),
    ("transition", "transition", "转场"),
    ("type", "type", "类型"),
    ("kind", "type", "类型"),
    ("label", "label", "标签"),
    ("effect", "effect", "效果"),
    ("grade's name", "grade's name", "调色名称"),
    ("window's name", "window's name", "窗口名称"),
    ("keyword", "keyword", "关键词"),
    ("title", "title", "标题"),
    ("character", "character", "角色"),
    ("picture", "picture", "画面"),
    ("container", "container", "封装"),
    ("reel", "reel", "卷名"),
    ("evidence", "evidence", "识别依据"),
    ("metadata", "metadata", "元数据"),
    // (what a job of photos writes)
    ("format", "format", "格式"),
    ("quality", "quality", "质量"),
    ("sharpening", "sharpening", "锐化"),
    ("sharpness", "sharpness", "锐化程度"),
    ("artist", "artist", "作者"),
    ("copyright", "copyright", "版权"),
    ("watermark", "watermark", "水印"),
    ("place of the watermark", "place of the watermark", "水印位置"),
    ("size of the watermark", "size of the watermark", "水印大小"),
    ("opacity of the watermark", "opacity of the watermark", "水印不透明度"),
    ("border", "border", "边框"),
    ("shape of the border", "shape of the border", "边框的形状"),
    ("words on the border", "words on the border", "边框上的文字"),
    ("names of files", "names of files", "文件名"),
    ("codec", "codec", "编码"),
    ("role of a track", "role of a track", "轨道用途"),
    ("display peak", "display peak", "显示峰值"),
    ("reference white", "reference white", "参考白"),
    ("contrast", "display contrast", "显示对比度"),
    ("scaling", "scaling", "缩放方式"),
    ("loudness target", "loudness target", "响度目标"),
    ("true peak limit", "true peak limit", "真峰值上限"),
    ("time", "time", "时间"),
    ("length", "length", "长度"),
    ("dur", "length", "长度"),
    ("duration", "length", "长度"),
    ("first timecode", "first timecode", "起始时间码"),
    ("start_tc", "first timecode", "起始时间码"),
    ("height", "height", "高度"),
    ("width", "width", "宽度"),
    ("speed", "speed", "速度"),
    ("source in", "source in", "源入点"),
    ("src_in", "source in", "源入点"),
    ("origin of keyframes", "origin of keyframes", "关键帧起点"),
    ("key_origin", "origin of keyframes", "关键帧起点"),
    ("place of its transition", "place of its transition", "转场位置"),
    ("mix of its LUT", "mix of its LUT", "LUT 混合"),
    ("mix of its look", "mix of its look", "风格混合"),
    ("HDR amount", "HDR amount", "HDR 强度"),
    ("place in the graph", "place in the graph", "在节点图中的位置"),
    ("rating", "rating", "评分"),
    ("exposure", "exposure", "曝光"),
    ("place in its bin", "place in its bin", "在素材箱中的次序"),
    ("confidence", "confidence", "把握"),
    ("range", "range", "范围"),
    ("size", "size", "画面尺寸"),
    ("shape of pixels", "shape of pixels", "像素形状"),
    ("number of frames", "number of frames", "帧数"),
    ("bit depth", "bit depth", "位深"),
    ("bit rate", "bit rate", "码率"),
    ("light level", "light level", "亮度值"),
    ("sample rate", "sample rate", "采样率"),
    ("sample_rate", "sample rate", "采样率"),
    ("number of channels", "number of channels", "声道数"),
    ("start", "start", "起点"),
    ("rate", "frame rate", "帧率"),
    ("id", "identity", "编号"),
    ("next_id", "counter of identities", "编号的计数"),
    ("origins", "origin of identities", "编号的来源"),
    ("fade_in", "fade in", "淡入"),
    ("fade_out", "fade out", "淡出"),
    ("clips", "clips", "片段"),
    ("markers", "markers", "标记"),
    ("video", "video", "视频"),
    ("audio", "audio", "音频"),
    ("grade", "grade", "调色"),
    ("sequences", "timelines", "时间线"),
    ("media", "media", "媒体"),
    ("info", "facts of the recording", "录制信息"),
    ("color", "colour settings", "色彩设置"),
    ("inputs", "inputs", "输入"),
    ("output", "output", "输出"),
    ("active_sequence", "open timeline", "打开的时间线"),
];
/// What stands in a file in place of a value.
const KINDS: &[(&[&str], &str, &str)] = &[
    (&["string", "a string", "str"], "text", "文字"),
    (&["boolean", "a boolean", "bool"], "yes or no", "是或否"),
    (
        &["integer", "floating point", "a number", "f32", "f64", "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "usize"],
        "a number",
        "数字",
    ),
    (&["null", "unit", "Option"], "nothing", "空值"),
    (&["sequence", "a sequence", "an array", "a tuple", "tuple"], "a list", "列表"),
    (&["map", "a map", "struct"], "fields", "一组字段"),
];

/// Something that was repaired, has no effect or cannot be read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    pub icon: &'static str,
    /// The object, as people name it.
    pub name: String,
    /// Where it is: track and timeline.
    pub at: String,
    pub what: String,
    pub goal: Option<Goal>,
    /// The sentence is known here.
    pub known: bool,
}
impl Said {
    pub fn line(&self) -> String {
        if self.name.is_empty() { self.what.clone() } else { format!("{} · {}", self.name, self.what) }
    }
}
/// Where a press on an object leads.
#[derive(Clone, Debug, PartialEq)]
pub struct Goal {
    /// The timeline to open first; 0: none.
    pub timeline: Id,
    pub obj: Obj,
    pub node: Option<Id>,
}
/// The words before a sentence that name its object.
#[derive(Clone, Debug, Default, PartialEq)]
struct Head {
    /// clip, track, timeline, media, bin, group, still, job, comp, object, project.
    kind: &'static str,
    id: Option<Id>,
    name: String,
    track: String,
    timeline: String,
    marker: String,
    node: Option<Id>,
    label: String,
    window: bool,
    effect: Option<String>,
    /// A bus of a timeline; empty: one of its buses, groups or sends.
    bus: Option<String>,
}

// ------------------------------------------------------------------ reading
fn number<'a>(s: &'a str, word: &str) -> Option<(Id, &'a str)> {
    let r = s.strip_prefix(word)?.strip_prefix(' ')?;
    let n = r.find(|c: char| !c.is_ascii_digit()).unwrap_or(r.len());
    Some((r[..n].parse().ok()?, &r[n..]))
}
fn quoted(s: &str) -> Option<&str> {
    s.strip_prefix('\'')?.strip_suffix('\'')
}
fn head(s: &str) -> Option<Head> {
    let (mut h, mut s) = (Head::default(), s);
    loop {
        if let Some(r) = s.strip_prefix("window of ") {
            (h.window, s) = (true, r);
        } else if let Some(r) = number(s, "window").and_then(|x| x.1.strip_prefix(" of ")) {
            (h.window, s) = (true, r);
        } else if let Some((n, r)) = number(s, "node") {
            let (label, r) = match r.strip_prefix(" '") {
                Some(q) => q.split_once("' of ")?,
                None => ("", r.strip_prefix(" of ")?),
            };
            (h.node, h.label, s) = (Some(n), label.into(), r);
        } else if let Some((k, r)) = s.strip_prefix("effect '").and_then(|r| r.split_once("' of ")) {
            (h.effect, s) = (Some(k.into()), r);
        } else if let Some((b, r)) = s.strip_prefix("bus '").and_then(|r| r.split_once("' of ")) {
            (h.bus, s) = (Some(b.into()), r);
        } else if let Some(r) = ["a bus, group or send of ", "a bus of ", "a group of "].iter().find_map(|w| s.strip_prefix(w)) {
            (h.bus, s) = (Some(String::new()), r);
        } else if let Some(r) = s.strip_prefix("an effect of ") {
            (h.effect, s) = (Some(String::new()), r);
        } else {
            break;
        }
    }
    if let Some((a, b)) = s.rsplit_once(", marker '") {
        (h.marker, s) = (b.strip_suffix('\'')?.into(), a);
    }
    if s == "the project" {
        h.kind = "project";
        return Some(h);
    }
    if let Some(r) = s.strip_prefix("track ") {
        let (t, q) = r.split_once(" of ")?;
        (h.kind, h.track, h.timeline) = ("track", t.into(), quoted(q)?.into());
        return Some(h);
    }
    if let Some((id, mut r)) = number(s, "clip") {
        (h.kind, h.id) = ("clip", Some(id));
        if let Some((a, q)) = r.rsplit_once(" of '").filter(|x| x.1.ends_with('\'')) {
            (r, h.timeline) = (a, q[..q.len() - 1].into());
        }
        if let Some((a, t)) = r.rsplit_once(" on track ") {
            (r, h.track) = (a, t.into());
        }
        if !r.is_empty() {
            h.name = quoted(r.strip_prefix(' ')?)?.into();
        }
        return Some(h);
    }
    for (word, kind) in [
        ("timeline", "timeline"),
        ("media", "media"),
        ("bin", "bin"),
        ("grade group", "group"),
        ("still", "still"),
        ("render job", "job"),
        ("composition", "comp"),
        ("object", "object"),
    ] {
        let (id, r) = match number(s, word) {
            Some((id, r)) => (Some(id), r),
            None => match s.strip_prefix(word) {
                Some(r) => (None, r),
                None => continue,
            },
        };
        let name = match r.strip_prefix(' ') {
            Some(q) => quoted(q),
            None => (r.is_empty() && id.is_some()).then_some(""),
        };
        let Some(name) = name else { continue };
        (h.kind, h.id, h.name) = (kind, id, name.into());
        return Some(h);
    }
    None
}
/// A name as the model shortens it.
fn same(full: &str, said: &str) -> bool {
    said.strip_suffix('…').map_or(full == said, |s| full.starts_with(s))
        || full.chars().take(40).map(|c| if c.is_control() { ' ' } else { c }).eq(said.chars())
}
fn find_clip<'a>(p: &'a Project, h: &Head) -> Option<(&'a Sequence, &'a Clip)> {
    // (timelines that are not read are read only where the timeline is named so, or, without a name, where their text has the clip's id or its name)
    let home_glance = |q: &pn_model::timelines::Glance| h.timeline.is_empty() || same(&q.name, &h.timeline);
    let said = serde_json::to_string(h.name.trim_end_matches('…')).unwrap_or_default();
    let said = said.trim_end_matches('"').to_string();
    let id = h.id;
    let near: Vec<Id> = p.sequences.read_where(|g, has| home_glance(g) && (id.is_some_and(|i| has(&format!("\"id\": {i},"))) || !h.name.is_empty() && has(&said))).map(|q| q.id).collect();
    let all = || near.iter().filter_map(|i| p.seq(*i)).flat_map(|q| q.tracks().flat_map(|t| &t.clips).map(move |c| (&**q, &**c)));
    let named = |c: &Clip| h.name.is_empty() || same(&c.name, &h.name);
    let home = |q: &Sequence| h.timeline.is_empty() || same(&q.name, &h.timeline);
    // the id may be the one it had before it was given another
    all()
        .find(|(q, c)| Some(c.id) == h.id && named(c) && home(q))
        .or_else(|| all().find(|(q, c)| !h.name.is_empty() && named(c) && home(q)))
        .or_else(|| all().find(|(_, c)| Some(c.id) == h.id))
}
fn find_track<'a>(p: &'a Project, h: &Head) -> Option<(&'a Sequence, Id)> {
    let near: Vec<Id> = p.sequences.read_where(|g, _| same(&g.name, &h.timeline)).map(|q| q.id).collect();
    let q = near.iter().filter_map(|i| p.seq(*i)).find(|q| same(&q.name, &h.timeline) && q.tracks().any(|t| q.track_label(t.id) == h.track))?;
    Some((q, q.tracks().find(|t| q.track_label(t.id) == h.track)?.id))
}
/// What kind of object has this id.
fn kind_of(p: &Project, id: Id) -> Option<&'static str> {
    Some(match () {
        _ if p.media.contains_key(&id) => "media",
        _ if p.sequences.contains_key(&id) => "timeline",
        _ if p.bins.iter().any(|b| b.id == id) => "bin",
        _ if p.stills.iter().any(|x| x.id == id) => "still",
        _ if p.groups.iter().any(|g| g.id == id) => "group",
        _ if p.queue.iter().any(|j| j.id == id) => "job",
        _ if p.comps.contains_key(&id) => "comp",
        _ if p.sequences.having_id(id).any(|q| q.clip(id).is_some()) => "clip",
        _ => return None,
    })
}
/// The object in the open project, its name and where it is.
fn locate(p: &Project, h: &Head) -> Said {
    let mut out = Said { icon: "info", name: h.name.clone(), ..Default::default() };
    let goal = |timeline: Id, obj: Obj| Some(Goal { timeline, obj, node: None });
    let by = |id: Id, name: &str| h.id.map_or(same(name, &h.name), |i| i == id);
    let mut kind = h.kind;
    if kind == "object" {
        kind = h.id.and_then(|i| kind_of(p, i)).unwrap_or("object");
    }
    match kind {
        "clip" => {
            out.icon = "film";
            out.at = [h.track.as_str(), h.timeline.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            if let Some((q, c)) = find_clip(p, h) {
                let track = q.tracks().find(|t| t.clips.iter().any(|x| x.id == c.id)).map_or(String::new(), |t| q.track_label(t.id));
                (out.name, out.at) = (c.name.clone(), format!("{track} · {}", q.name));
                out.goal = goal(q.id, Obj::Clip(c.id));
                if let (Some(g), Some(n)) = (&mut out.goal, h.node) {
                    g.node = c.grade.as_ref().and_then(|g| g.node(n)).map(|n| n.id);
                }
            }
        }
        "track" => {
            (out.icon, out.name, out.at) = ("track_height", h.track.clone(), h.timeline.clone());
            out.goal = find_track(p, h).and_then(|(q, t)| goal(q.id, Obj::Track(t)));
        }
        "timeline" => {
            out.icon = "timeline";
            if let Some(q) = p.sequences.glances().find(|q| by(q.id, &q.name)).and_then(|g| p.seq(g.id)) {
                out.name = q.name.clone();
                let m = q.markers.iter().find(|m| !h.marker.is_empty() && same(&m.name, &h.marker));
                out.goal = goal(q.id, m.map_or(Obj::Timeline(q.id), |m| Obj::Marker(m.id)));
            }
        }
        "media" => {
            out.icon = "film";
            if let Some(m) = p.media.values().find(|m| by(m.id, &m.name)) {
                (out.name, out.goal) = (m.name.clone(), goal(0, Obj::Media(m.id)));
            }
        }
        "bin" => {
            out.icon = "bin";
            if let Some(b) = p.bins.iter().find(|b| by(b.id, &b.name)) {
                (out.name, out.goal) = (b.name.clone(), goal(0, Obj::Bin(b.id)));
            }
        }
        "still" => {
            out.icon = "gallery";
            if let Some(x) = p.stills.iter().find(|x| by(x.id, &x.name)) {
                (out.name, out.goal) = (x.name.clone(), goal(0, Obj::Still(x.id)));
            }
        }
        "job" => {
            out.icon = "render";
            if let Some(j) = p.queue.iter().find(|j| by(j.id, &j.name)) {
                (out.name, out.goal) = (j.name.clone(), goal(0, Obj::Job(j.id)));
            }
            if out.name.is_empty() {
                out.name = pick("Render settings", "渲染设置").into();
            }
        }
        "group" => {
            out.icon = "group";
            if let Some(g) = p.groups.iter().find(|g| by(g.id, &g.name)) {
                out.name = g.name.clone();
                // a group is seen on its clips
                let all = p.sequences.having_id(g.id).flat_map(|q| q.tracks().flat_map(|t| &t.clips).map(move |c| (q.id, c)));
                out.goal = all.into_iter().find(|(_, c)| c.group == g.id).and_then(|(q, c)| goal(q, Obj::Clip(c.id)));
            }
        }
        "comp" => {
            out.icon = "composite";
            if let Some(c) = p.comps.values().find(|c| by(c.id, &c.name)) {
                out.name = c.name.clone();
                // it is seen on what uses it
                out.goal = p.comp_users(c.id).first().and_then(|(q, k)| goal(*q, Obj::Clip(*k)));
            }
        }
        "project" => (out.icon, out.name, out.goal) = ("project", p.name.clone(), goal(0, Obj::Project)),
        _ => {}
    }
    if out.name.is_empty() {
        out.name = match kind {
            "clip" => pick("Clip", "片段"),
            "timeline" => pick("Timeline", "时间线"),
            "media" => pick("Media", "媒体"),
            "bin" => pick("Bin", "素材箱"),
            "still" => pick("Still", "静帧"),
            "group" => pick("Grade group", "调色组"),
            "comp" => pick("Composition", "合成"),
            _ => pick("Object", "对象"),
        }
        .into();
    }
    out
}

// ------------------------------------------------------------------ words
fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}
/// Every parameter by its id; where several tables have it, the first.
fn params() -> &'static HashMap<&'static str, &'static ParamDef> {
    static ALL: OnceLock<HashMap<&'static str, &'static ParamDef>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut v: Vec<&'static ParamSchema> =
            vec![schemas::clip_video(), schemas::clip_audio(), schemas::title(), schemas::track_audio(), schemas::job(), schemas::node()];
        v.extend([schemas::window(), schemas::layer(), schemas::transform_node()]);
        v.extend(schemas::VIDEO_FX.iter().chain(schemas::AUDIO_FX).chain(schemas::TRANSITIONS).chain(schemas::GENERATORS));
        let mut m = HashMap::new();
        v.iter().flat_map(|s| s.defs).for_each(|d| _ = m.entry(d.id).or_insert(d));
        m
    })
}
/// A value or a field of an object, as people name it.
fn noun(s: &str, effect: Option<&str>) -> String {
    if let Some(n) = NOUNS.iter().find(|n| n.0 == s) {
        return pick(n.1, n.2).into();
    }
    let own = effect.and_then(fx_schema).and_then(|f| f.defs.iter().find(|d| d.id == s));
    if let Some(d) = own.or_else(|| params().get(s).copied()) {
        return param_name(d).into();
    }
    // a way through the file: what it leads to
    let keys = |s: &str| s.split('.').filter(|k| !k.is_empty() && k.parse::<u64>().is_err()).map(String::from).collect::<Vec<_>>();
    match keys(s).last() {
        Some(k) if k != s => noun(k, effect),
        _ => s.to_string(),
    }
}
fn say(table: &[Line], text: &str, effect: Option<&str>) -> Option<String> {
    table.iter().find_map(|(p, en, zh)| {
        let names = p.starts_with("{}") || p.starts_with("its {}");
        let parts = parts(p, text)?;
        // the sentence "its …" is meant by its own words, not by a value's
        if p.starts_with("{} was") && parts[0].contains(' ') && !NOUNS.iter().any(|n| n.0 == parts[0]) {
            return None;
        }
        let parts: Vec<String> =
            parts.iter().enumerate().map(|(i, x)| if i == 0 && names { noun(x, effect) } else { x.to_string() }).collect();
        Some(capital(&match (lang(), en.is_empty()) {
            (Lang::En, true) => text.to_string(),
            _ => fill(&crate::said::line(p, en, zh), &parts),
        }))
    })
}
/// A note of the model about the open project.
pub fn note(p: &Project, text: &str) -> Said {
    let project = || locate(p, &Head { kind: "project", ..Default::default() });
    if let Some(what) = say(WHOLE, text, None) {
        let new = |pattern: &str, i: usize| take(pattern, text).and_then(|v| v.get(i)?.parse::<Id>().ok());
        let h = |kind: &'static str, id: Id| locate(p, &Head { kind, id: Some(id), ..Default::default() });
        let at = if let Some(id) = new("media {} is not in the file: {} clip(s) such as '{}' use media {}, which is offline", 3) {
            h("media", id)
        } else if let Some(id) =
            new("composition {} is not in the file: {} clip(s) or effect(s) such as of '{}' use the empty composition {}", 3)
        {
            h("comp", id)
        } else if let Some(id) = new("timeline {} is not in the file: {} clip(s) use the empty timeline {} '{}'", 2) {
            h("timeline", id)
        } else if text.ends_with("the one that was is not there") {
            h("timeline", p.active_sequence)
        } else if text.starts_with("and ") {
            Said { icon: "more", ..Default::default() }
        } else {
            project()
        };
        return Said { what, known: true, ..at };
    }
    if let Some(h) = text.strip_suffix(" was damaged and has been put right").and_then(head) {
        return Said { what: pick("Was damaged and has been put right", "已损坏，已修复").into(), known: true, ..locate(p, &h) };
    }
    for (i, _) in text.match_indices(": ") {
        let (Some(mut h), body) = (head(&text[..i]), &text[i + 2..]) else { continue };
        let Some(what) = say(ABOUT, body, h.effect.as_deref()) else { continue };
        // the object has another id now; with an effect or a window in front it is theirs
        let new = body.contains(" id ").then(|| body.rsplit(' ').next()?.parse::<Id>().ok()).flatten();
        if let Some(new) = new.filter(|_| !h.window && h.effect.is_none() && h.bus.is_none() && h.marker.is_empty()) {
            match h.node {
                Some(_) => h.node = Some(new),
                None if h.kind != "track" => h.id = Some(new),
                None => {}
            }
        }
        let mut out = locate(p, &h);
        (out.what, out.known) = (inside(&h, what), true);
        return out;
    }
    Said { what: capital(text), ..project() }
}
/// The part of the object that is meant, before what is said of it.
fn inside(h: &Head, what: String) -> String {
    let mut v: Vec<String> = vec![];
    if !h.marker.is_empty() {
        v.push(format!("{} {}", pick("Marker", "标记"), h.marker));
    }
    if h.node.is_some() {
        v.push(if h.label.is_empty() { pick("Node", "节点").into() } else { h.label.clone() });
    }
    if h.window {
        v.push(pick("Window", "窗口").into());
    }
    if let Some(b) = &h.bus {
        v.push(if b.is_empty() { pick("Mixer", "调音台").into() } else { format!("{} {b}", pick("Bus", "总线")) });
    }
    if let Some(e) = &h.effect {
        v.push(fx_schema(e).map_or(pick("Effect", "效果").to_string(), |s| schema_name(s).into()));
    }
    v.push(what);
    v.join(" · ")
}
/// What stands in a file, or should: a kind of value.
fn kind(s: &str) -> String {
    let is = |w: &str| s == w || s.strip_prefix(w).is_some_and(|r| r.starts_with(' '));
    let k = KINDS.iter().find(|k| k.0.iter().any(|w| is(w)));
    // the value itself, when it is short: string "fast", integer `5`
    let own = s.split_once(['"', '`']).map(|x| x.1.trim_end_matches(['"', '`'])).filter(|v| !v.is_empty() && v.chars().count() <= 24);
    match (k, own) {
        (Some(k), Some(v)) => format!("{}{}“{v}”", pick(k.1, k.2), pick(" ", "")),
        (Some(k), None) => pick(k.1, k.2).into(),
        (None, _) => s.trim_matches(['`', '"']).into(),
    }
}
/// Why a project file was refused: the object, the field, the reason. None: not for what is in the file.
pub fn refusal(e: &str) -> Option<Said> {
    let e = e.split(pn_commands::refused::WAY_OUT).next().unwrap_or(e).trim();
    let named = |h: &Head, what: String| {
        // the project is not there to ask; a name is all that the file says
        let p = Project { name: pick("Project", "项目").into(), ..Default::default() };
        Said { what: inside(h, what), goal: None, known: true, ..locate(&p, h) }
    };
    if let Some((_, rest)) = e.split_once("project file is damaged") {
        let rest = rest.strip_prefix(": ").unwrap_or(rest);
        for (i, _) in rest.match_indices(": ") {
            let Some(h) = head(&rest[..i]) else { continue };
            let (field, why) = rest[i + 2..].split_once(": ").unwrap_or(("", &rest[i + 2..]));
            return Some(named(&h, unreadable(field, why)));
        }
        return Some(named(&Head { kind: "project", ..Default::default() }, unreadable("", rest)));
    }
    let mut rest = e;
    loop {
        if let Some(what) = say(WHOLE, rest, None) {
            return Some(Said { icon: "project", what, known: true, ..Default::default() });
        }
        for (i, _) in rest.match_indices(": ") {
            if let (Some(h), Some(what)) = (head(&rest[..i]), say(ABOUT, &rest[i + 2..], None)) {
                return Some(named(&h, what));
            }
        }
        rest = rest.split_once(": ")?.1;
    }
}
fn unreadable(field: &str, why: &str) -> String {
    let known = WHY.iter().find_map(|(p, en, zh)| {
        let parts: Vec<String> = parts(p, why)?.iter().map(|x| kind(x)).collect();
        let field = if p.starts_with("missing") {
            [field, &parts[0]].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(".")
        } else {
            field.into()
        };
        Some((field, if lang() == Lang::En && en.is_empty() { why.to_string() } else { fill(&crate::said::line(p, en, zh), &parts) }))
    });
    let (field, words) = known.unwrap_or_else(|| (field.to_string(), why.to_string()));
    if field.is_empty() { words } else { capital(&format!("{} · {words}", noun(&field, None))) }
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_ui::i18n::set_thread_lang;

    /// Sentences in a source file: what `format!` writes, with a number in place of every value.
    fn sentences(src: &str) -> Vec<String> {
        let mut out = vec![];
        let mut rest = src;
        while let Some(i) = rest.find('"') {
            let body = &rest[i + 1..];
            let mut end = 0;
            let b = body.as_bytes();
            while end < b.len() && b[end] != b'"' {
                end += if b[end] == b'\\' { 2 } else { 1 };
            }
            let text = &body[..end.min(body.len())];
            rest = body.get(end + 1..).unwrap_or("");
            let mut s = String::new();
            let mut depth = 0;
            for c in text.chars() {
                match c {
                    '{' => {
                        depth += 1;
                        s.push('7');
                    }
                    '}' => depth -= 1,
                    _ if depth == 0 => s.push(c),
                    _ => {}
                }
            }
            out.push(s);
        }
        out
    }
    /// Every sentence that the model writes about a damaged file has words here.
    #[test]
    fn the_model_is_understood() {
        set_thread_lang(Some(Lang::Zh));
        let load = include_str!("../../../model/src/load.rs");
        let body = &load[load.find("// the text").unwrap_or(0)..];
        let mut missing = vec![];
        let mut seen = 0;
        for s in sentences(body) {
            // what is said of an object, after its name
            let Some(what) = s.strip_prefix("7: ").or(s.split_once(" of '7': ").map(|x| x.1)).or(s.split_once(" '7': ").map(|x| x.1))
            else {
                continue;
            };
            // the parts that vary: what a value is called, why, a parameter's own sentence
            if ["7", "7 7", "7 was 7, it is 7", "7, it lies outside"].contains(&what) {
                continue;
            }
            seen += 1;
            let what = what
                .replace("had the id 7, 7; it has 7", "had the id 7, which is none; it has 7")
                .replace("7 streams of 7", "7 streams of sounds");
            let what =
                what.replace("7 was connected", "node 7 was connected").replace("is no number, it 7", "is no number, it counts as 7");
            if say(ABOUT, &what, None).is_none() {
                missing.push(what);
            }
        }
        // and about media that lies beside the project
        let beside: Vec<String> = sentences(include_str!("../../../model/src/beside.rs")).into_iter().filter(|s| s.starts_with("7 media ")).collect();
        assert_eq!(beside.len(), 2, "{beside:?}");
        let queue: Vec<String> = sentences(include_str!("../../../model/src/queue.rs")).into_iter().filter(|s| s.contains("job(s)")).collect();
        assert_eq!(queue.len(), 1, "{queue:?}");
        // and about expressions in the numbers of 0.4
        let numbers: Vec<String> = sentences(include_str!("../../../model/src/older_numbers.rs")).into_iter().filter(|s| s.contains("expression(s)") || s.contains("of them follow")).collect();
        assert_eq!(numbers.len(), 3, "{numbers:?}");
        // and about what somebody else made in a film since this version saved it
        let since: Vec<String> = sentences(include_str!("../../../model/src/older.rs")).into_iter().filter(|s| s.starts_with("somebody else saved this film") || s.starts_with("this film has no note") || s.starts_with("this unsaved work")).collect();
        assert_eq!(since.len(), 7, "{since:?}");
        // and about a fisheye that a version before 8 gave another projection
        let fish: Vec<String> = sentences(include_str!("../../../model/src/decode.rs")).into_iter().filter(|s| s.contains("fisheyes were given")).collect();
        assert_eq!(fish.len(), 1, "{fish:?}");
        for s in beside.into_iter().chain(queue).chain(numbers).chain(since).chain(fish) {
            if say(WHOLE, &s, None).is_none() {
                missing.push(s);
            }
        }
        for (text, want) in [
            ("7 was longer than 7 bytes, the rest is cut off", true),
            ("7 had keyframes at impossible times, they are gone", true),
            ("7 held another kind of value, it has its default", true),
            ("7 had 7 numbers, it has 7", true),
            ("7 was 7, it is 7 (limits 7 to 7)", true),
            ("7 had keyframes outside its limits (7 to 7)", true),
            ("lay in itself, it lies outside", true),
            ("its output colour space 'foo' is unknown, Rec.709 Gamma 2.4 stands in for it", true),
            ("its colour space 'foo' is unknown, Rec.709 Gamma 2.4 stands in for it, here and in 7 more", true),
            ("its colour space 'foo' is not in the library, the definition that it carries is used", true),
            ("its colour space 'foo' is another one in the library, the project keeps its own until one is chosen", true),
            ("its colour space 'foo' cannot be read from it: why", true),
            ("7 colour spaces that it carried were none or stood there twice: foo", true),
            ("it carried 7 colour spaces, 7 of them are kept", true),
            ("its camera rule 'foo' is unknown, it has no effect", true),
            ("its input colour space 'foo' is unknown, the space it works in stands in for it", true),
            ("nobody says this", false),
        ] {
            if say(ABOUT, text, None).is_some() != want {
                missing.push(text.into());
            }
        }
        assert!(missing.is_empty() && seen > 45, "{seen}: {missing:#?}");
        set_thread_lang(None);
    }
    /// Values by the names that the model has for them.
    #[test]
    fn values_have_names() {
        set_thread_lang(Some(Lang::Zh));
        let load = include_str!("../../../model/src/load.rs");
        let mut missing = vec![];
        for l in load.lines().filter(|l| {
            ["cut(", "clamp(", "clamp_time("].iter().any(|f| l.trim_start().trim_start_matches("for k in ").contains(f))
                && l.trim_end().ends_with(");")
        }) {
            // (the name is the last argument; where that is a name of a list, the list is below)
            let Some(name) = Some(l.trim_end().trim_end_matches(';').trim_end_matches(')')).filter(|x| x.ends_with('"')).and_then(|x| x.rsplit('"').nth(1)).filter(|n| n.len() < 30 && !n.contains('{')) else { continue };
            if NOUNS.iter().all(|n| n.0 != name) {
                missing.push(name.to_string());
            }
        }
        // the lists of texts
        for name in
            ["name", "album", "path", "generator", "note", "LUT", "effect", "proxy's path", "colour space", "notes", "container", "reel", "format", "quality", "sharpening", "sharpness", "metadata", "artist", "copyright", "watermark", "place of the watermark", "size of the watermark", "opacity of the watermark", "border", "shape of the border", "words on the border", "names of files"]
        {
            assert!(load.contains(&format!("\"{name}\")")) && NOUNS.iter().any(|n| n.0 == name), "{name}");
        }
        assert!(missing.is_empty(), "{missing:?}");
        set_thread_lang(None);
    }
    #[test]
    fn heads() {
        let h = |s: &str| head(s).unwrap_or_else(|| panic!("{s}"));
        let c = h("clip 12 'Bob's of 'x'' on track V1 of 'Main'");
        assert_eq!(
            (c.kind, c.id, c.name.as_str(), c.track.as_str(), c.timeline.as_str()),
            ("clip", Some(12), "Bob's of 'x'", "V1", "Main")
        );
        assert_eq!(h("clip 12 on track A2 of 'Main'").track, "A2");
        assert_eq!(h("clip 12 'x' of 'Main'").timeline, "Main");
        assert_eq!(h("clip 12 'x'").name, "x");
        let n = h("window 9 of node 5 'sky' of clip 12 'x' on track V1 of 'Main'");
        assert!(n.window && n.node == Some(5) && n.label == "sky" && n.id == Some(12));
        assert_eq!(h("effect 'blur' of track A1 of 'Main'").effect.as_deref(), Some("blur"));
        assert_eq!(h("timeline 5 'Main', marker 'one'").marker, "one");
        assert_eq!(h("bin 'Day 1'").name, "Day 1");
        let b = h("effect 'eq' of bus 'voices' of timeline 5 'Main'");
        assert!(b.effect.as_deref() == Some("eq") && b.bus.as_deref() == Some("voices") && b.id == Some(5));
        assert_eq!(h("a bus, group or send of timeline 5 'Main'").bus.as_deref(), Some(""));
        let c = h("node 8 of composition 7 'graph'");
        assert!(c.kind == "comp" && c.node == Some(8) && c.id == Some(7) && c.name == "graph");
        assert_eq!(
            (h("bin 7").id, h("grade group 3 'g'").kind, h("the project").kind, h("object 4").id),
            (Some(7), "group", "project", Some(4))
        );
        assert!(head("something else").is_none() && head("binary").is_none());
    }
    #[test]
    fn refusals_in_both_languages() {
        let e = format!(
            "project file is damaged: object 12 'C0001': speed: invalid type: string \"fast\", expected f64{}",
            pn_commands::refused::WAY_OUT
        );
        for (l, want) in
            [(Lang::Zh, "C0001 · 速度 · 应为数字，文件里是文字“fast”"), (Lang::En, "C0001 · Speed · text “fast” instead of a number")]
        {
            set_thread_lang(Some(l));
            assert_eq!(refusal(&e).unwrap().line(), want);
        }
        set_thread_lang(Some(Lang::Zh));
        let r = |e: &str| refusal(e).map(|s| s.line());
        assert_eq!(
            r("timeline 5 'Main': its frame rate is 7/3, and no timeline can have that").as_deref(),
            Some("Main · 帧率为 7/3，时间线不支持")
        );
        assert_eq!(r("not a valid project file: EOF while parsing a list at line 3 column 4").as_deref(), Some("文件不完整"));
        assert_eq!(r("not a valid project file: expected value at line 3 column 4").as_deref(), Some("第 3 行无法读取"));
        assert_eq!(r("project file is damaged: object 3 'x': missing field `dur`").as_deref(), Some("x · 长度 · 缺少"));
        assert_eq!(r("cannot open /x/y: Permission denied"), None);
        set_thread_lang(None);
    }
}
