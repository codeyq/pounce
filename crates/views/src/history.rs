//! History panel (7.5): every step with time, actor, name and object. Hovering previews the picture of that state, pressing goes there; going
//! back and forth is undone by pressing the row one came from. The second tab holds the restore points kept on disk.
use crate::files::clock;
use crate::session::Session;
use crate::status::bytes;
use pn_base::{Rect, rect, vec2};
use pn_commands::versions::{self, Point};
use pn_model::{HistoryItem, UndoNews, UndoRoom};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use std::collections::HashMap;
use std::time::Instant;

pub const STRINGS: &[Entry] = &[
    ("history.steps", "Steps", "步骤"),
    ("history.points", "Restore points", "还原点"),
    ("history.empty", "No changes yet", "还没有更改"),
    ("history.no_points", "No restore points yet · they are kept when the project is saved", "还没有还原点 · 存储项目时保留"),
    ("history.keep", "Keep a restore point", "保留还原点"),
    ("history.kept", "Restore point kept", "已保留还原点"),
    ("history.restore", "Bring back", "恢复"),
    ("history.new", "New project", "新建项目"),
    ("history.start", "As it was opened", "打开时的状态"),
    ("history.earlier", "Earlier: restore points", "更早的状态：还原点"),
    ("history.you", "You", "你"),
    ("history.agent", "Agent", "智能体"),
    ("history.command_line", "Command line", "命令行"),
    ("history.hint", "Press to go to this step · press the step you came from to return", "按下前往此步 · 按下原来的步骤返回"),
    ("history.before", "Before {t}", "{t} 之前"),
    ("history.filter", "Steps of agents", "智能体的步骤"),
    ("history.go", "Go to this step", "回到此步"),
    ("history.here", "This is the current step", "当前就在这一步"),
    ("history.take_back", "Take back this step alone", "只撤销此步"),
    ("history.not_done", "It is not done at the moment", "目前没有执行这一步"),
    ("history.first", "Nothing is before it", "之前没有步骤"),
    ("history.gone", "{n} older steps are gone: {why}", "{n} 个较早的步骤已不在：{why}"),
    ("history.lost", "{n} steps could not be read back: {why}", "{n} 个步骤无法读回：{why}"),
    ("history.full", "Older steps stay in memory, the disk takes none: {why}", "较早的步骤暂留内存，无法写入磁盘：{why}"),
    ("history.told_full", "Older steps cannot be put on the disk ({why}): they stay in memory, and the oldest go when it is too much", "较早的步骤无法写入磁盘（{why}）：暂留内存，放不下时最早的会被丢弃"),
    ("history.told_lost", "The state after {t} cannot be read back and is no longer in the history ({why})", "“{t}”之后的状态无法读回，已不在历史记录中（{why}）"),
    ("history.not_agent", "Only of what an agent did since Pounce was started", "只适用于本次启动后智能体的操作"),
    ("history.undone_kept", "Undone steps of {who} were kept among the restore points", "{who} 已撤销的步骤已保留在还原点中"),
    ("history.undone_unsaved", "Undone steps of {who} were kept as work that is in no file", "{who} 已撤销的步骤已保留为未存储的工作"),
];

/// Once per pass: what is to be known of the history.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    // steps that were undone and that another step dropped: where they are kept
    if let Some(k) = s.app.engine.doc.undone_news() {
        let names = k.who.iter().map(|w| who(w).1).collect::<Vec<_>>().join(", ");
        let t = Toast::new(ToastKind::Info, trf(if k.film { "history.undone_kept" } else { "history.undone_unsaved" }, &[("who", &names)]));
        s.toast(ui, if k.film { t.action(tr("doc.show_history").text, "project.versions") } else { t.action(tr("notes.show").text, "unsaved.show") });
    }
    let text = match s.app.engine.doc.undo_news() {
        None => return,
        Some(UndoNews::Full(why)) => trf("history.told_full", &[("why", &crate::said::why(&why))]),
        Some(UndoNews::Lost { label, why }) => trf("history.told_lost", &[("t", &localise(&label)), ("why", &crate::said::why(&why))]),
    };
    s.toast(ui, Toast::new(ToastKind::Warn, text));
}
/// What is not in the list, and why.
fn missing(r: &UndoRoom) -> Vec<String> {
    let mut v = vec![];
    let mut say = |key: &'static str, n: usize, why: &str| {
        if n > 0 {
            v.push(trf(key, &[("n", &n.to_string()), ("why", &crate::said::why(why))]))
        }
    };
    say("history.lost", r.lost, &r.lost_why);
    say("history.full", !r.full.is_empty() as usize, &r.full);
    say("history.gone", r.gone, &r.why);
    v
}
#[derive(Default)]
pub struct History {
    tab: usize,
    agents: bool,
    rev: u64,
    items: Vec<HistoryItem>,
    /// What steps of agents touched, by serial.
    objects: HashMap<u64, String>,
    points: Option<(Instant, u64, Vec<Point>)>,
    named: crate::snapshots::Snapshots,
    /// Projects in the files of restore points that were looked at.
    read: Option<crate::bg::Bg<std::path::PathBuf, pn_model::ProjectRef>>,
    shown: usize,
    /// Place of the step whose menu is open, and its serial.
    menu: Option<(usize, u64)>,
}
/// Who did it, and the icon that says so.
pub fn who(actor: &str) -> (&'static str, String) {
    match actor.split_once(':') {
        Some(("agent", c)) => ("agent", c.to_string()),
        _ if actor == "cli" => ("terminal", tr("history.command_line").text.into()),
        _ => ("user", tr("history.you").text.into()),
    }
}
/// Words the command layer uses for steps that nobody named: agents and scripts.
const WORDS: &[(&str, &str)] = &[
    ("Add to queue", "加入队列"),
    ("Develop", "调整照片"),
    ("Forget places", "清除拍摄地点"),
    ("Pulse to the beat", "卡点放大"),
    ("Sound of the film", "胶片的声音"),
    ("Set places", "设定拍摄地点"),
    ("Shake to the beat", "卡点抖动"),
    ("Tag photos", "标记照片"),
    ("New mask", "新建蒙版"),
    ("Change mask", "修改蒙版"),
    ("Another result", "另一个结果"),
    ("Edit media", "修改素材"),
    ("Move to bin", "移到素材箱"),
    ("Join the group", "加入分组"),
    ("Leave the group", "离开分组"),
    ("Answer", "回复批注"),
    ("Bring work home", "带回修改"),
    ("Change comment", "修改批注"),
    ("Change snapshot", "修改快照"),
    ("Comments to markers", "批注转为标记"),
    ("Markers to comments", "标记转为批注"),
    ("Open comment again", "重新打开批注"),
    ("Remove comment", "移除批注"),
    ("Resolve comment", "解决批注"),
    ("Take comments", "收回批注"),
    ("Comment", "批注"),
    ("Conform", "套底"),
    ("Consolidate media", "整合媒体"),
    ("Extract sound", "提取声音"),
    ("Fields", "拍摄字段"),
    ("Fill titles", "填写标题"),
    ("Folders", "工作文件夹"),
    ("Hand off", "代理交接"),
    ("Keywords", "关键词"),
    ("Lift limits", "解除范围限制"),
    ("Link event", "指定素材"),
    ("Map locations", "映射路径"),
    ("Merge", "合并"),
    ("Move media", "移动媒体"),
    ("Move to the Trash", "移到废纸篓"),
    ("Rating", "评分"),
    ("Remove media", "移除素材"),
    ("Remove snapshot", "移除快照"),
    ("Rename clips", "重命名片段"),
    ("Rename keyword", "重命名关键词"),
    ("Rename media", "重命名素材"),
    ("Repair project", "修复项目"),
    ("Restore timeline", "恢复时间线"),
    ("Snapshot", "快照"),
    ("Live grade", "实时调色"),
    ("Subclip range", "子片段范围"),
    ("Subclip", "子片段"),
    ("Transcode media", "转码素材"),
    ("Unite media", "合并重复素材"),
    ("Preset", "预设"),
    ("Word", "变量"),
    ("Apply still", "应用静帧"),
    ("Attach proxies", "连接代理"),
    ("Attach proxy", "连接代理"),
    ("Auto grade", "自动平衡"),
    ("Batch", "批处理"),
    ("Colour management", "色彩管理"),
    ("Compound", "复合片段"),
    ("Copy node", "拷贝节点"),
    ("Swap channels", "交换通道"),
    ("Window convert", "窗口转为曲线"),
    ("Curve", "曲线"),
    ("Detach proxy", "断开代理"),
    ("Grab still", "抓取静帧"),
    ("Grade version", "调色版本"),
    ("Keyframes", "关键帧"),
    ("LUT", "LUT"),
    ("Markers", "标记"),
    ("Match grade", "匹配调色"),
    ("Normalise main", "总线响度归一化"),
    ("Normalise", "音量归一化"),
    ("Place", "放置"),
    ("Project settings", "项目设置"),
    ("Relink", "重新链接"),
    ("Remove finished", "移除已完成"),
    ("Remove from queue", "移除任务"),
    ("Render job", "任务设置"),
    ("Disable job", "停用任务"),
    ("Enable job", "启用任务"),
    ("Remove still", "移除静帧"),
    ("Reset node", "重置节点"),
    ("Restore version", "恢复版本"),
    ("Go back to an earlier state", "回到之前的状态"),
    ("Revert to saved", "恢复到上次存储"),
    ("Set still", "设置静帧"),
    ("Speed", "速度"),
    ("Split at cuts", "在剪切点分割"),
    ("Subtitles", "字幕"),
    ("Characters", "文字样式"),
    ("Readings", "注音"),
    ("Find and replace", "查找替换"),
    ("Fit titles", "标题适配"),
    ("Watermark", "水印"),
    ("Transcribe", "转写语音"),
    ("Speakers", "说话人"),
    ("Correct transcript", "更正文本"),
    ("Remove transcript", "移除文本"),
    ("Import transcript", "导入文本"),
    ("Mark words", "标记文字"),
    ("Delete words", "移除文字"),
    ("Move words", "移动文字"),
    ("Place words", "放置文字"),
    ("Remove fillers", "移除口头禅"),
    ("Shorten pauses", "缩短停顿"),
    ("Remove silence", "移除静音"),
    ("Assemble", "生成粗剪"),
    ("Captions from speech", "从语音生成字幕"),
    ("Word times", "逐词时间"),
    ("Pair subtitles", "配对双语字幕"),
    ("Unpair subtitles", "取消双语配对"),
    ("Fix subtitles", "修正字幕"),
    ("Split subtitle", "拆分字幕"),
    ("Merge subtitles", "合并字幕"),
    ("Shift subtitles", "移动字幕"),
    ("Snap subtitles", "吸附字幕"),
    ("Subtitle style", "字幕样式"),
    ("Subtitle language", "字幕语言"),
    ("Title", "标题"),
    ("Tracks", "轨道"),
    ("Transcode", "转码"),
    ("Transition", "转场"),
    ("Trim to playhead", "修剪到播放头"),
    ("Sizing preset", "尺寸预设"),
    ("Reset sizing", "重置尺寸"),
    ("Warp", "颜色扭曲"),
    ("Node keyframe add", "为节点加关键帧"),
    ("Node keyframe remove", "移除节点关键帧"),
    ("Node keyframe clear", "清除节点关键帧"),
    ("Node matte", "外部遮罩"),
    ("Correct track", "修正跟踪"),
    ("Track window", "跟踪窗口"),
    ("Clear tracking", "清除跟踪"),
    ("Outline window", "轮廓窗口"),
    ("Make outlines again", "重新制作轮廓"),
    ("Window around the subject", "主体窗口"),
    ("Paint over mask", "涂抹遮罩"),
    ("Clear mask strokes", "清除遮罩笔触"),
    ("Shared node", "共享节点"),
    ("Node preset", "节点预设"),
    ("Record keyframes", "录制关键帧"),
    ("Set", "设置"),
    ("Grade", "调色"),
    ("Node", "节点"),
    ("Window", "窗口"),
    ("Effect", "效果"),
    ("Keyframe", "关键帧"),
    ("Timeline", "时间线"),
    ("Import", "导入"),
    ("Group", "分组"),
    ("Trim", "修剪"),
    ("split", "分割"),
    ("delete", "移除"),
    ("ripple delete", "移除并闭合"),
    ("lift", "提取"),
    ("extract", "抽出"),
    ("move", "移动"),
    ("copy", "拷贝"),
    ("duplicate", "复制"),
    ("paste", "粘贴"),
    ("cut", "剪切"),
    ("join", "接合"),
    ("enable", "启用"),
    ("disable", "停用"),
    ("link", "链接"),
    ("unlink", "取消链接"),
    ("rename", "重命名"),
    ("label", "标签"),
    ("close gap", "闭合空隙"),
    ("close all gaps", "闭合全部空隙"),
    ("insert gap", "插入空隙"),
    ("swap", "交换"),
    ("freeze", "冻结帧"),
    ("nudge", "微移"),
    ("paste attributes", "粘贴属性"),
    ("add", "添加"),
    ("remove", "移除"),
    ("clear", "清除"),
    ("reset", "重置"),
    ("reorder", "排序"),
    ("set", "设置"),
    ("apply", "应用"),
    ("look", "风格"),
    ("create", "新建"),
    ("from media", "从素材新建"),
    ("activate", "打开"),
    ("ripple", "波纹"),
    ("roll", "滚动"),
    ("slip", "滑移"),
    ("slide", "滑动"),
    ("ease", "插值"),
    ("edit", "编辑"),
    ("Align eyes", "对齐双眼"),
    ("Align clips", "对齐片段"),
    ("Automatic mix", "自动混音"),
    ("Automation", "自动化"),
    ("Bounce in place", "原位并轨"),
    ("Build replays", "制作回放"),
    ("Chapters", "章节"),
    ("Close-up", "自动特写"),
    ("Collage", "拼贴"),
    ("Flight data", "飞行数据"),
    ("Audio spectrum", "音频频谱"),
    ("Chapter bar", "章节进度条"),
    ("Film from text", "文稿成片"),
    ("Cut into shorts", "切成短视频"),
    ("Introduction", "定格介绍"),
    ("Dolly zoom", "希区柯克变焦"),
    ("Zoom in on screen", "录屏推近"),
    ("Cut out subject", "抠出主体"),
    ("Text behind subject", "文字放到人物后面"),
    ("3D photo", "立体照片"),
    ("Speed to the beat", "跟音乐变速"),
    ("Collapse group", "合并分组到片段"),
    ("Colour chart", "色卡"),
    ("Composition", "合成"),
    ("Connect", "连接"),
    ("Copy photos", "拷入照片"),
    ("Crop", "裁切"),
    ("Cues from subtitles", "由字幕生成补录提示"),
    ("Dynamic trim", "动态修剪"),
    ("Fades", "淡入淡出"),
    ("Find dead pixels", "查找坏点"),
    ("Find text and things", "查找画面文字与物体"),
    ("Flags", "旗标"),
    ("Flatten multicam", "平展多机位"),
    ("Follow a surface", "跟踪表面"),
    ("Graphic", "图形"),
    ("Guides", "参考线"),
    ("Import metadata", "导入元数据"),
    ("Judge quality", "评估画质"),
    ("Layer", "图层"),
    ("Lock conform", "锁定套底"),
    ("Make multicam clip", "制作多机位片段"),
    ("Mark for replay", "标记回放"),
    ("Measure sound", "测量声音"),
    ("New album", "新建相册"),
    ("Palette", "配色"),
    ("Pan and zoom", "平移缩放"),
    ("Picture in picture", "画中画"),
    ("Plug-in settings", "插件设置"),
    ("Point colour", "点颜色"),
    ("Film negative", "负片转正"),
    ("Dub subtitles", "字幕配音"),
    ("Prompter text", "提词文本"),
    ("Record", "录制"),
    ("Reframe", "自动重构图"),
    ("Remove expression", "移除表达式"),
    ("Remove stabilisation", "移除稳定"),
    ("Render in place", "原位渲染"),
    ("Repair", "修复"),
    ("Reverse keyframes", "反转关键帧"),
    ("Revert to original", "恢复原片段"),
    ("Sample the screen", "取样幕布"),
    ("Say again", "重新说出"),
    ("Smart bins", "智能素材箱"),
    ("Sound onto frames", "声音对齐到帧"),
    ("Split layers", "拆分图层"),
    ("Split multicam at gaps", "按断点拆分多机位"),
    ("Straighten lines", "拉直线条"),
    ("Subclips of scenes", "按镜头生成子片段"),
    ("Subtitles to titles", "字幕转为标题"),
    ("Template", "模板"),
    ("Timecode from LTC", "从 LTC 读取时间码"),
    ("Titles from table", "由表格生成标题"),
    ("Titles to subtitles", "标题转为字幕"),
    ("Trace grades", "迁移调色"),
    ("Undo what the assistant did", "撤销助手的操作"),
    ("White balance", "白平衡"),
    ("Wipe by what passes", "由经过的物体划像"),
    ("Add angle", "添加机位"),
    ("Add graphic", "添加图形"),
    ("Add sound", "添加声音"),
    ("Add to album", "加入相册"),
    ("Align script", "对齐剧本"),
    ("Animation texts and colours", "动画的文字与颜色"),
    ("Append node", "追加节点"),
    ("Apply difference", "应用差异"),
    ("As the camera showed it", "相机画面"),
    ("Attach sound", "附加声音"),
    ("Attach to motion", "附着到运动"),
    ("Audio type", "音频类型"),
    ("Auto tone", "自动光线"),
    ("Automation follows edits", "自动化跟随剪辑"),
    ("Automation mode", "自动化模式"),
    ("Batch fades", "批量淡化"),
    ("Beats", "节拍"),
    ("Bounce", "并轨"),
    ("Change voice", "更换声音"),
    ("Checkerboard", "分轨交错"),
    ("Choose a network", "选择模型"),
    ("Choose take", "选择录音"),
    ("Classify sound", "声音分类"),
    ("Clean up tracks", "清理轨道"),
    ("Clear automation", "清除自动化"),
    ("Colour space of the library", "使用资料库的色彩空间"),
    ("Composition of its own", "独立合成"),
    ("Compound clip to multicam", "复合片段转为多机位"),
    ("Corrected transcript", "修正转写文本"),
    ("Cover for privacy", "隐私打码"),
    ("Detach sound", "分离声音"),
    ("Duplicate photos", "复制照片"),
    ("Dust stamp", "除尘修补"),
    ("Edit angle", "修改机位"),
    ("Edit media table", "修改素材表"),
    ("Extend clip", "延长片段"),
    ("Face of effect", "特效的人脸"),
    ("Foley", "拟音"),
    ("Fonts that may be used", "允许使用的字体"),
    ("Forget words", "忘记词语"),
    ("Frames as they were", "恢复原帧"),
    ("Generate", "生成"),
    ("Grade of the angle", "机位调色"),
    ("Group photos", "照片分组"),
    ("Group version", "分组版本"),
    ("Import Dolby Vision metadata", "导入杜比视界元数据"),
    ("Import switcher recording", "导入切换台录制"),
    ("Input LUT", "输入 LUT"),
    ("Join angles", "合并机位"),
    ("Key", "调性"),
    ("Key as transparency", "键作为透明度"),
    ("Keyframe policy", "关键帧跟随"),
    ("Learn noise", "学习噪声"),
    ("Lens profile", "镜头配置"),
    ("Link camera originals", "链接原始素材"),
    ("Make multicam clips", "制作多机位片段"),
    ("Mask of clip", "片段遮罩"),
    ("Mask of effect", "特效遮罩"),
    ("Match sound", "匹配声音"),
    ("Measure light", "测量亮度"),
    ("Move external sound", "移动外录声音"),
    ("Multicam sound", "多机位声音"),
    ("Music to length", "音乐配合时长"),
    ("Name people", "为人物命名"),
    ("Name shots", "为镜头命名"),
    ("Notes of an instrument", "乐器音符"),
    ("Nudge sound", "微移声音"),
    ("Open beds and objects", "打开声床与对象"),
    ("Pair eyes", "双眼配对"),
    ("Pan follows", "声像跟随"),
    ("Patch 360", "修补全景"),
    ("Photos and albums", "照片与相册"),
    ("Pick key", "拾取键控颜色"),
    ("Plug-in preset", "插件预设"),
    ("Promote layer", "采用图层"),
    ("Read sidecars", "读取附属文件"),
    ("Release titles", "标题脱离数据"),
    ("Remove Dolby Vision metadata", "移除杜比视界元数据"),
    ("Remove angle", "移除机位"),
    ("Remove point colour", "移除点颜色"),
    ("Repair frames", "修复帧"),
    ("Repair samples", "修复采样"),
    ("Replace media", "替换素材"),
    ("Separate dialogue", "分离对白"),
    ("Shared version", "共享版本"),
    ("Show no target", "不显示目标"),
    ("Speak text", "朗读文字"),
    ("Split compounds", "拆分复合片段"),
    ("Switch angle", "切换机位"),
    ("Switch by voice", "按声音切换机位"),
    ("Sync comments", "同步批注"),
    ("Synced angle", "同步机位"),
    ("Synchronise angles", "同步各机位"),
    ("Take over a catalogue", "导入照片目录"),
    ("Take over changes", "采用更改"),
    ("Take photos out", "移出照片"),
    ("Template version", "模板版本"),
    ("Timecode overlay", "按时间码叠加"),
    ("Timeline to multicam", "时间线转为多机位"),
    ("Timeline with handles", "带余量的时间线"),
    ("Titles from clips", "由片段生成标题"),
    ("To zero crossings", "对齐过零点"),
    ("Track camera", "跟踪摄影机"),
    ("Track mask", "跟踪遮罩"),
    ("Track node", "跟踪节点"),
    ("Track to parameters", "跟踪数据写入参数"),
    ("Translate subtitles", "翻译字幕"),
    ("Trim: extend", "延伸编辑点"),
    ("Uncover", "取消打码"),
    ("Unlock conform", "解锁套底"),
    ("Unpair eyes", "取消双眼配对"),
    ("Update titles", "更新标题"),
    ("Update variants", "更新版本"),
    ("VFX versions", "特效镜头版本"),
    ("Words that are right", "认可的词语"),
    ("From", "来自"),
    ("Restore", "恢复"),
    ("Variant", "版本"),
    ("Make cover", "制作封面"),
    ("Mark covers", "标出封面"),
    ("Punch in", "口播推近"),
    ("Add music", "添加配乐"),
    ("Before and after", "前后对比"),
    ("Add sounds", "添加音效"),
    ("Detach", "脱离"),
    ("Recipe", "工作流"),
    ("Field", "字段"),
    ("Remove attributes", "移除属性"),
    ("Align frame", "对齐到画面"),
    ("Distribute frame", "在画面中分布"),
    ("set range", "设置范围"),
    ("clear range", "清除范围"),
    ("settings", "设置"),
    ("cleanup", "清理"),
    ("resize", "改变长度"),
    ("extend", "延伸"),
    ("set source", "设置源范围"),
    ("dynamic", "动态"),
    ("set curve", "曲线"),
    ("cdl set", "设置 CDL"),
    ("cdl import", "导入 CDL"),
    ("auto", "自动"),
    ("pick", "取色"),
    ("pick white", "取白点"),
    ("pick grey", "取灰点"),
    ("pick black", "取黑点"),
    ("match", "匹配"),
    ("pipeline", "管线"),
    ("load", "载入"),
    ("disconnect", "断开"),
    ("insert", "插入"),
    ("copy to", "拷贝到"),
    ("share", "共享"),
    ("lock", "锁定"),
    ("preset apply", "应用预设"),
    ("alpha out", "透明输出"),
    ("decompose", "拆解"),
    ("convert", "转换"),
    ("collapse", "合并"),
    ("loop", "循环"),
    ("smooth", "平滑"),
    ("scale", "缩放"),
    ("reverse", "反转"),
    ("separate", "分离"),
    ("expression", "表达式"),
    ("modifier", "修改器"),
    ("measure", "测量"),
    ("sample", "取样"),
    ("stamp", "修补"),
    ("dead pixels", "坏点"),
    ("new", "新建"),
    ("Import media", "导入媒体"),
    ("Photographed", "拍摄照片"),
];
/// A name of the command layer in the language of the interface.
pub fn localise(l: &str) -> String {
    let lang = pn_ui::i18n::lang();
    if lang == Lang::En || !l.is_ascii() {
        return l.into();
    }
    let word = |w: &str| WORDS.iter().find(|x| x.0 == w).or_else(|| WORDS.iter().find(|x| x.0.eq_ignore_ascii_case(w))).map(|x| pn_ui::i18n::pick(x.0, x.1));
    if let Some(z) = word(l) {
        return z.into();
    }
    let Some((head, rest)) = l.split_once([' ', ':']) else { return l.into() };
    let Some(h) = word(head) else { return l.into() };
    let rest = rest.trim().replace('_', " ");
    let param = |id: &str| {
        let id = id.trim();
        let tables = [
            pn_model::schemas::clip_video(),
            pn_model::schemas::clip_audio(),
            pn_model::schemas::node(),
            pn_model::schemas::track_audio(),
            pn_model::schemas::title(),
            pn_model::schemas::window(),
            pn_model::schemas::output_sizing(),
        ];
        let d = tables.iter().find_map(|t| t.defs.iter().find(|d| d.id.replace('_', " ") == id || d.id == id));
        d.map_or(id.to_string(), |d| crate::params::param_name(d).to_string())
    };
    let r = if head == "Set" {
        rest.split(',').map(param).collect::<Vec<_>>().join(if matches!(lang, Lang::Zh | Lang::Ja) { "、" } else { ", " })
    } else {
        word(&rest).map_or(rest.clone(), str::to_string)
    };
    format!("{h} {r}")
}
/// The same where all of it has words in that language.
pub fn known(l: &str) -> Option<String> {
    let z = localise(l);
    let left = |w: &str| z.split_whitespace().any(|x| x == w);
    (pn_ui::i18n::lang() == Lang::En || !l.is_ascii() || !l.split([' ', ':', '_', ',']).filter(|w| w.len() > 1).any(left)).then_some(z)
}
/// Name of a step as it stands in lists: agents are named first (7.6).
pub fn step_name(e: &HistoryItem) -> String {
    let l = match e.label.as_str() {
        "Open" => tr("history.start").text.to_string(),
        "New project" => tr("history.new").text.to_string(),
        l => localise(l),
    };
    if e.actor.starts_with("agent:") { format!("{} · {l}", tr("history.agent").text) } else { l }
}
impl History {
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        let tabs = [
            Choice { icon: "history", ..Choice::from(tr("history.steps")) },
            Choice { icon: "versions", ..Choice::from(tr("history.points")) },
        ];
        let mut tab = s.win.history_tab.take().unwrap_or(self.tab);
        let mut keep = false;
        let mut agents = self.agents;
        let first = tab == 0;
        let filter = self.agents;
        Panel::new("history", tr("panel.history"))
            .tabs(&tabs, &mut tab)
            .tools(|ui| {
                if first {
                    if IconButton::new("agent", tr("history.filter")).on(filter).show(ui).clicked {
                        agents = !agents;
                    }
                } else if IconButton::new("plus", tr("history.keep")).show(ui).clicked {
                    keep = true;
                }
                IconButton::cmd("edit.redo").show(ui);
                IconButton::cmd("edit.undo").show(ui);
            })
            .show(ui, area, |ui| {
                let r = ui.area();
                if first { self.steps(ui, s, r) } else { self.kept(ui, s, r) }
            });
        (self.tab, self.agents) = (tab, agents);
        if keep {
            s.files.keep_point();
            self.points = None;
        }
    }
    fn steps(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        let t = ui.theme;
        let doc = s.app.engine.doc.clone();
        if self.rev != s.f.rev || self.items.is_empty() {
            self.rev = s.f.rev;
            self.items = doc.history();
            self.objects.clear();
            for o in s.app.activity.log().iter().filter(|o| o.changed()) {
                let mut names: Vec<String> =
                    o.objects.iter().filter_map(|a| crate::host::parse(s, a)).map(|o| s.name(&o)).filter(|n| !n.is_empty()).collect();
                names.dedup();
                if let Some(n) = names.first() {
                    let more = if names.len() > 1 { format!(" +{}", names.len() - 1) } else { String::new() };
                    self.objects.insert(o.after, format!("{n}{more}"));
                }
            }
        }
        if self.items.len() < 2 {
            EmptyState { icon: "history", text: tr("history.empty").text, hint: "", cmds: &[] }.show(ui, area);
            return;
        }
        let cur = self.items.iter().position(|e| e.current).unwrap_or(0);
        let show: Vec<usize> =
            (0..self.items.len()).rev().filter(|i| !self.agents || *i == cur || self.items[*i].actor.starts_with("agent:")).collect();
        // keep the current step in view when it changes
        let at = show.iter().position(|i| *i == cur);
        let reveal = (self.shown != cur).then_some(at).flatten();
        self.shown = cur;
        let (mut go, mut menu) = (None, None);
        // below the oldest step
        let missing = missing(&doc.undo_trouble());
        // and what was before the film was opened
        let earlier = !self.agents && !self.points_of(s).is_empty();
        let mut back = false;
        VirtualList::new("steps", show.len() + missing.len() + earlier as usize, 24.0).reveal(reveal).show(ui, area, |ui, row, r| {
            let Some(i) = show.get(row).copied() else {
                let Some(text) = missing.get(row - show.len()) else {
                    let id = ui.make_id("earlier");
                    let o = ui.press_row("history", r, id);
                    let lit = ui.row_fill(r, false, o.hovered, false);
                    ui.draw.icon(rect(r.x + 14.0, r.y, 14.0, r.h), "versions", 14.0, t.promote_if(t.text_3, lit));
                    let text = tr("history.earlier").text;
                    ui.draw.text_elided(rect(r.x + 34.0, r.y, (r.w - 44.0).max(0.0), r.h), text, T11, t.promote_if(t.text_3, lit), Align::Left, Elide::End);
                    ui.node(id, "earlier", r, Role::Row, text, |_| {});
                    back |= o.clicked;
                    return;
                };
                let id = ui.make_id(("missing", row - show.len()));
                let o = ui.interact(r, id, Sense::HOVER);
                ui.draw.text_elided(rect(r.x + 34.0, r.y, (r.w - 44.0).max(0.0), r.h), text, T11, t.warn, Align::Left, Elide::End);
                ui.tooltip(&o, text, None, None);
                ui.node(id, ("missing", row - show.len()), r, Role::Text, text, |_| {});
                return;
            };
            let e = &self.items[i];
            let id = ui.make_id(("step", e.serial));
            let o = ui.press_row("history", r, id);
            let on = i == cur;
            let later = i > cur;
            let lit = ui.row_fill(r, on, o.hovered, false);
            if on {
                ui.draw.slit(vec2(r.x + 6.0, r.cy()), 2.5, 12.0, t.accent, None);
            }
            let ink = if later {
                t.text_4
            } else if on {
                t.text_1
            } else {
                t.text_2
            };
            let (icon, by) = who(&e.actor);
            ui.draw.icon(
                rect(r.x + 14.0, r.y, 14.0, r.h),
                icon,
                14.0,
                t.promote_if(if icon == "agent" { t.info } else { t.text_3 }, lit && icon != "agent"),
            );
            let time = clock(e.at);
            let w = ui.draw.text.width(&time, N10).ceil();
            ui.draw.text_in(rect(r.r() - 10.0 - w, r.y, w, r.h), &time, N10, t.promote_if(t.text_3, lit), Align::Right);
            // which agent it was, in words: there may be several
            let mut end = r.r() - 18.0 - w;
            if icon != "user" {
                let bw = ui.draw.text.width(&by, N10).ceil().min(96.0);
                let b = rect(end - bw, r.y, bw, r.h);
                ui.draw.text_elided(b, &by, N10, t.promote_if(t.text_3, lit), Align::Right, Elide::End);
                ui.node(Id::NONE, ("by", i), b, Role::Text, &by, |_| {});
                end = b.x - 8.0;
            }
            let mut name = step_name(e);
            if let Some(o) = self.objects.get(&e.serial).filter(|o| e.actor.starts_with("agent:") && !name.contains(o.as_str())) {
                name = format!("{name} · {o}");
            }
            ui.draw.text_elided(
                rect(r.x + 34.0, r.y, (end - r.x - 34.0).max(0.0), r.h),
                &name,
                T11,
                t.promote_if(ink, lit),
                Align::Left,
                Elide::End,
            );
            let n = format!("{by} · {}", pn_ui::i18n::local_time(e.at as i64));
            ui.tooltip(&o, &name, None, Some(&n));
            ui.node(id, ("step", i), r, Role::Row, &name, |nd| {
                nd.value(format!("{by}, {time}")).flag(Flags::SELECTED, on).flag(Flags::OFF, later).addr = format!("step:{i}");
            });
            // (the one that has the keyboard is looked at like the one under the pointer)
            if o.hovered || ui.walks() && ui.has_focus(o.id) {
                ui.set_hint(tr("history.hint").text);
                if !on && !ui.pointer_busy() {
                    if let Some(p) = doc.state(i) {
                        let n = trf("history.before", &[("t", &name)]);
                        s.hover_state(ui, if later { &name } else { &n }, p);
                    }
                }
            }
            if o.clicked && !on {
                go = Some(i);
            }
            if o.right_clicked {
                menu = Some((i, e.serial));
            }
        });
        if back {
            s.win.history_tab = Some(1);
            ui.relayout()
        }
        let mid = ui.make_id("menu");
        if menu.is_some() {
            self.menu = menu;
            ui.open_context_menu(mid);
        }
        if let Some((i, _)) = self.menu.filter(|m| ui.popup_open(mid) && self.items.get(m.0).is_some_and(|e| e.serial == m.1)) {
            match self.step_menu(ui, s, mid, i, cur).as_deref() {
                Some("history.go") => go = Some(i),
                Some("history.replay") if s.driven => ui.held_back("the person at this Mac opens a replay: it stands over their work"),
                Some("history.replay") => crate::replay::show_serial(s, self.items[i].serial),
                Some("history.take_back") => {
                    s.run(ui, "history", serde_json::json!({"op": "revert", "index": i, "expect_rev": self.rev}));
                }
                Some("object.address") => ui.plat.set_clipboard_text(&format!("step:{i}")),
                _ => {}
            }
        }
        if let Some(i) = go {
            s.go_step(ui, i, self.rev);
        }
    }
    /// The restore points, as they were a moment ago.
    fn points_of(&mut self, s: &Session) -> Vec<Point> {
        let fresh = self.points.as_ref().is_some_and(|p| p.0.elapsed().as_secs() < 2 && p.1 == s.f.rev);
        if !fresh {
            self.points = Some((Instant::now(), s.f.rev, versions::points(&s.f.p)));
        }
        self.points.as_ref().map(|p| p.2.clone()).unwrap_or_default()
    }
    /// What can be done with a step: be there, or undo it alone and keep what came after.
    fn step_menu(&self, ui: &mut Ui, s: &Session, mid: Id, i: usize, cur: usize) -> Option<String> {
        let name = step_name(&self.items[i]);
        let go = (i == cur).then(|| tr("history.here").text);
        let back = if i == 0 { Some(tr("history.first").text) } else { (i > cur).then(|| tr("history.not_done").text) };
        let own = Menu::new()
            .item("history.go", tr("history.go").text)
            .icon("history")
            .unavailable(go)
            .item("history.take_back", tr("history.take_back").text)
            .icon("undo")
            .unavailable(back)
            .item("history.replay", tr("replay.open_step").text)
            .icon("play")
            .unavailable((!crate::replay::has_serial(s, self.items[i].serial)).then(|| tr("history.not_agent").text));
        // a step is no part of the project: it has no verbs and nothing to explain
        let none = |_: &str| Err(tr("reason.not_for").text.to_string());
        let mut m = crate::kinds::menu(ui, s, &crate::Obj::Step(i as u32), &name, &format!("step:{i}"), &none, own);
        m.items.retain(|x| x.id != "object.why");
        ui.context_menu_at(mid, || m)
    }
    fn kept(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        let t = ui.theme;
        let area = self.named.section(ui, s, area);
        let v = self.points_of(s);
        if v.is_empty() {
            EmptyState { icon: "versions", text: tr("history.no_points").text, hint: "", cmds: &[] }.show(ui, area);
            return;
        }
        let mut go = None;
        VirtualList::new("points", v.len(), 28.0).show(ui, area, |ui, i, r| {
            let p = &v[i];
            let id = ui.make_id("point");
            let o = ui.interact(r, id, Sense::CLICK);
            let lit = ui.row_fill(r, false, o.hovered, false);
            ui.draw.icon(rect(r.x + 10.0, r.y, 14.0, r.h), "versions", 14.0, t.promote_if(t.text_3, lit));
            let name = pn_ui::i18n::local_time(p.at as i64);
            let size = bytes(p.bytes);
            let w = ui.draw.text.width(&size, N10).ceil();
            let label = tr("history.restore");
            let bw = ui.draw.text.width(label.text, T11.weight(500)).ceil() + 16.0;
            let b = rect(r.r() - bw - 6.0, r.cy() - 9.0, bw, 18.0);
            ui.draw.text_elided(
                rect(r.x + 30.0, r.y, (b.x - w - 12.0 - r.x - 30.0).max(0.0), r.h),
                &name,
                N11,
                t.promote_if(t.text_2, lit),
                Align::Left,
                Elide::End,
            );
            ui.draw.text_in(rect(b.x - w - 8.0, r.y, w, r.h), &size, N10, t.promote_if(t.text_3, lit), Align::Right);
            if Button::new(label).ghost().small().at(b).show(ui).clicked {
                go = Some(p.clone());
            }
            ui.tooltip(&o, &name, None, Some(&p.path.to_string_lossy()));
            ui.node(id, "point", r, Role::Row, &name, |n| {
                n.value(size.clone());
            });
            if o.double_clicked {
                go = Some(p.clone());
            }
            // the pointer rests on it: its file is read in the background, and shown when it is there
            if o.hovered && !ui.pointer_busy() && s.rests_on(ui, &format!("point/{}", p.id)) {
                let (file, home) = (p.path.clone(), std::path::PathBuf::from(&s.f.p.path));
                let read = self.read.get_or_insert_with(|| crate::bg::Bg::new("pounce.points", 1, 2));
                let (state, there) = read.get(&p.path, p.at, &ui.waker(), move || Ok(std::sync::Arc::new(pn_model::serialize::load_as(&file, &home)?)));
                if let Some(x) = state.filter(|_| there) {
                    s.hover_state(ui, &name, x);
                }
            }
        });
        if let Some(p) = go {
            crate::notes::restore(s, ui, &p, v.len() > 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::WORDS;
    /// Sources of a folder without their tests.
    fn sources(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
        for f in std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()) {
            let name = f.file_name().unwrap().to_string_lossy().to_string();
            if f.is_dir() && name != "tests" {
                sources(&f, out)
            } else if name.ends_with(".rs") && name != "tests.rs" {
                let s = std::fs::read_to_string(&f).unwrap();
                out.push((f.display().to_string(), s.split("#[cfg(test)]").next().unwrap_or("").to_string()))
            }
        }
    }
    /// What agents and scripts do stands in the history, the toasts of undo and the history of photos, under the name that the command gives it: every one of these has words.
    #[test]
    fn steps_of_commands_have_words() {
        let mut all = vec![];
        for c in ["commands", "engine"] {
            sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(c).join("src"), &mut all)
        }
        let has = |w: &str| WORDS.iter().any(|x| x.0.eq_ignore_ascii_case(w));
        // (names that are the same everywhere)
        let known = |l: &str| has(l) || ["AMF", "OpenColorIO"].contains(&l) || l.split_once([' ', ':']).is_some_and(|(h, r)| has(h) && has(&r.trim().replace('_', " ")));
        let (mut seen, mut missing) = (0, vec![]);
        for (file, s) in &all {
            for (i, call) in ["mutate(", "mutate_key(", ".batch(", "doc.edit("].iter().flat_map(|c| s.match_indices(c)) {
                // what stands before the closure that does it
                let rest = &s[i + call.len()..];
                let head = &rest[..rest.find('|').unwrap_or(rest.len())];
                if head.len() > 240 || head.contains("fn ") || head.contains("format!") {
                    continue;
                }
                for l in head.split('"').skip(1).step_by(2).filter(|l| l.starts_with(|c: char| c.is_ascii_uppercase())) {
                    seen += 1;
                    if !known(l) {
                        missing.push(format!("{l} ({})", file.rsplit('/').next().unwrap_or("")))
                    }
                }
            }
        }
        assert!(seen > 250, "only {seen} were found");
        assert!(missing.is_empty(), "no words for: {missing:#?}");
    }
}
