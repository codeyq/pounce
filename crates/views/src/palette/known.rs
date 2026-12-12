//! Words that people bring along: what other programs call a thing, and what the glossary rules out as its name (ui-spec 9.1, "Never"). They find
//! the command or the thing in the palette and are never shown as its name (G-70, G-71).
use super::*;

/// The key of what is found (a command, `generator:…`, `fx:…`, `app.…`), and the words that find it, separated by commas. No word is the name of
/// another thing of Pounce: that one is found by it ("cut" is Cut, "split" is Split, "wipe" a transition).
pub const KNOWN: &[(&str, &str)] = &[
    // writing files of the work: one verb, render (and save for other files)
    ("job.quick", "export, export media, export film, export movie, export video, deliver, share, 导出, 导出影片, 导出视频"),
    ("job.add", "export, add to render queue, queue export, 导出, 添加到渲染队列"),
    ("page.deliver", "export, deliver, render page, 导出, 交付页面"),
    ("job.renderAll", "export all, render queue, 导出全部"),
    ("photo.export", "export photos, export, save photos, border, frame, 导出照片, 导出, 边框, 水印边框"),
    ("photo.collage", "collage, grid, montage of photos, 拼图, 九宫格, 长图"),
    ("frame.live", "live photo, motion photo, moving photo, 实况照片, 动态照片, live图"),
    ("photo.privacy", "blur faces, mosaic, anonymise, number plates, 打码, 马赛克, 隐私, 人脸模糊"),
    ("photo.cutout", "cut out, remove background, transparent, sticker, 抠图, 去背景, 透明背景, 贴纸"),
    ("photo.document", "passport photo, visa photo, headshot, avatar, 证件照, 一寸照, 二寸照, 护照, 签证, 头像, 换背景"),
    ("photo.gallery", "web gallery, website, html, portfolio, share online, 网页相册, 网页, 作品集"),
    ("photo.tiles", "grid, tiles, nine pictures, carousel, 九宫格, 切图, 朋友圈"),
    // editing
    ("object.removeClose", "ripple delete, extract, delete and close gap, 波纹删除, 提取"),
    ("object.remove", "lift, delete, 删除, 提升"),
    ("object.reset", "clear, 清除"),
    ("cut.split", "blade, razor, add edit, 刀片, 剃刀, 添加编辑"),
    ("place.onTop", "connect, connect clip, overlay, 连接片段"),
    ("place.overwritePicture", "video only, drag video only, 仅视频, 仅拖动视频"),
    ("place.overwriteSound", "audio only, drag audio only, 仅拖动音频"),
    ("clip.compound", "nest, nested sequence, fusion clip, 嵌套, 嵌套序列"),
    ("clip.speed", "retime, time remapping, speed duration, 变速, 时间重映射"),
    ("transition.add", "dissolve, 溶解"),
    ("marker.add", "markers, add marker, 标记点"),
    ("timeline.new", "new sequence, sequence, 新建序列, 序列"),
    ("timeline.settings", "sequence settings, 序列设置"),
    ("media.import", "footage, import footage, 素材文件, 导入素材"),
    ("bin.new", "new folder, folder, 新建文件夹"),
    ("project.new", "new library, new event, library, event, 库, 新建资源库, 资源库"),
    ("panel.browser", "media pool, assets, project panel, 媒体池"),
    ("media.syncSound", "dual system, sync audio, merge clips, 同步音频, 合并片段"),
    ("media.relink", "missing, missing media, offline, 丢失, 媒体脱机"),
    ("media.proxies", "optimised media, optimized media, 优化媒体"),
    ("subtitle.dub", "dub, dubbing, voice over, read subtitles aloud, text to speech, 配音, 字幕配音, 朗读字幕, 翻译配音"),
    ("subtitle.fromSpeech", "auto captions, captions, closed captions, speech to text, 自动字幕, 语音转字幕"),
    ("transcript.create", "speech-to-text, speech to text, transcription, captions, 语音转文字"),
    ("take.add", "audition, 试演"),
    ("title.add", "text, essential graphics, 基本图形"),
    ("generator:adjustment", "adjustment layer, 调整图层"),
    ("fx:vocal_remover", "vocal remover, remove vocals, karaoke, instrumental, backing track, acapella, centre channel, 去人声, 消除人声, 伴奏, 卡拉OK, 提取人声, 清唱"),
    ("fx:harmony", "harmony, harmonizer, backing vocals, second voice, choir, 和声, 和声器, 和音, 伴唱"),
    ("fx:pitch_correct", "pitch correction, tune vocals, vocal tuning, in tune, off key, 修音, 音准, 校音, 自动修音, 电音"),
    ("fx:voice_changer", "voice changer, change voice, robot voice, chipmunk, monster voice, 变声, 变声器, 机器人声音, 萝莉音, 大叔音"),
    ("generator:solid", "solid, matte, colour matte, color matte, 颜色遮罩"),
    // colour
    ("still.grab", "snapshot, grab still, 快照"),
    ("viewer.bypass", "original, before after, 原图"),
    ("viewer.compare", "split screen, b side, before after, 对比"),
    ("viewer.controls", "gizmo, 控件"),
    ("viewer.key", "alpha, 键区, show matte"),
    ("pipeline.show", "colour management, color management, idt, odt, tone mapping, 色彩管理, 色调映射"),
    ("window.circle", "power window, shape, 遮罩形状"),
    ("node.add", "serial node, correction, chain, 处理链, 串行节点"),
    ("grade.group", "set, 整组, 编组, group clips, shared node"),
    ("grade.auto", "auto tone, auto color, auto colour, 自动色调"),
    ("page.color", "lumetri, color page, 颜色页"),
    // sound
    ("panel.mixer", "audio mixer, audio track mixer, fairlight, fader channel, 音轨混合器, 混音器"),
    ("page.audio", "essential sound, fairlight, 基本声音"),
    // photos
    ("object.duplicate", "virtual copy, 虚拟副本"),
    ("page.photo", "develop, library module, lightroom, 修改照片, 图库"),
    ("photo.negative", "negative, film scan, invert film, orange mask, 负片, 底片, 胶片扫描, 反转"),
    ("photo.mergeTrails", "star trails, startrails, night sky, 星轨, 星空"),
    ("photo.mergeLong", "long exposure, slow shutter, silky water, 慢门, 长曝光, 丝滑流水"),
    ("photo.mergeEmpty", "remove tourists, remove people, crowd, 去除路人, 去掉游客"),
    ("photo.group", "stack, stacks, auto stack, 堆叠"),
    ("photo.follow", "tethered capture, tethered shooting, tether, 联机"),
    // the application
    ("app.settings", "preferences, options, 偏好设置, 首选项"),
    ("object.enable", "bypass, mute, mute clip, reject, 旁路, 拒绝, 已拒, 排除, held, 搁置"),
    ("object.solo", "isolate, 隔离"),
    ("toggle.skim", "hover scrub, 悬停擦洗"),
    ("agent.panel", "assistant, bot, 助手"),
    ("panel.assistant", "chat, copilot"),
    ("track.add", "add layer, new track, 添加图层"),
];
/// What finds the thing of this key besides its names: each word whole, as a name is found, and its pinyin; not by initials, which are of names alone.
pub fn words(key: &str) -> Option<String> {
    let (_, w) = KNOWN.iter().find(|k| k.0 == key)?;
    let mut o = String::from("\n");
    for x in w.split(',').map(str::trim) {
        o.push_str(&x.to_lowercase());
        o.push('\n');
        if let Some(l) = latin(x).split(' ').next().filter(|l| !l.is_empty()) {
            o.push_str(l);
            o.push('\n')
        }
    }
    Some(o)
}
