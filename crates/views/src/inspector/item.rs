//! Sections of everything that is not a clip: media, bins, timelines, tracks, buses, markers, transitions, jobs, looks, project.
use super::fx;
use super::grid::{Grid, Head, Tab, columns, labelled, pinned};
use super::nodes;
use crate::objects::{Edge, Kind, Obj, fx_schema, preset_name};
use crate::params::{Params, Table, look};
use crate::session::Session;
use pn_base::{FrameRate, Id as ObjId, Time};
use pn_model::*;
use pn_ui::i18n::{Entry, pick, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("item.file", "File", "文件"),
    ("item.usage", "Use", "使用"),
    ("item.used", "Used", "次数"),
    ("item.parts", "Parts", "用到的部分"),
    ("item.links", "Path and proxy", "路径与代理"),
    ("item.needs_lut", "Only with the pipeline LUT", "仅在管线为 LUT 时有效"),
    ("item.created", "Created", "创建时间"),
    ("item.firmware", "Firmware", "固件"),
    ("item.unread", "Pictures not read", "未读取的画面"),
    ("item.reader", "Read by", "读取方式"),
    ("item.reader_extension", "{name} (media extension)", "{name}（媒体扩展）"),
    ("item.decoder", "Decoded by", "解码方式"),
    ("item.processor", "RAW processor", "RAW 处理器"),
    ("item.processor_none", "None on this Mac", "本机没有"),
    ("item.profile", "Picture profile", "图片配置"),
    ("item.recording", "Recording format", "录制格式"),
    ("item.picture", "Picture", "画面"),
    ("item.sound", "Sound", "声音"),
    ("item.camera", "Camera", "摄影机"),
    ("item.codec", "Codec", "编码"),
    ("item.size", "Size", "尺寸"),
    ("item.rate", "Frame rate", "帧率"),
    ("item.depth", "Depth", "位深"),
    ("item.bitrate", "Bit rate", "码率"),
    ("item.range", "Levels", "电平范围"),
    ("item.dynamic", "Dynamic HDR metadata", "动态 HDR 元数据"),
    ("item.duration", "Duration", "时长"),
    ("item.timecode", "Timecode", "时间码"),
    ("item.reel", "Reel", "卷号"),
    ("item.container", "Container", "封装"),
    ("item.bytes", "File size", "文件大小"),
    ("item.path", "Path", "路径"),
    ("item.make", "Make", "厂商"),
    ("item.model", "Model", "型号"),
    ("item.lens", "Lens", "镜头"),
    ("item.iso", "ISO", "ISO"),
    ("item.shutter", "Shutter", "快门"),
    ("item.aperture", "Aperture", "光圈"),
    ("item.focal", "Focal length", "焦距"),
    ("item.wb", "White balance", "白平衡"),
    ("item.date", "Recorded", "拍摄时间"),
    ("item.gps", "Location", "位置"),
    ("item.detected", "Detected", "检测结果"),
    ("item.evidence", "Evidence", "依据"),
    ("item.certain", "{n} % certain", "{n} % 可信"),
    ("item.uncertain", "Input colour space uncertain", "输入色彩空间不确定"),
    ("item.vfr", "variable", "可变"),
    ("item.interlaced", "interlaced", "隔行"),
    ("item.full", "Full range", "全范围"),
    ("item.video", "Video range", "视频范围"),
    ("item.sound_n", "{ch} ch · {hz} kHz · {bits}", "{ch} 声道 · {hz} kHz · {bits}"),
    ("item.track_n", "Track {n}", "轨道 {n}"),
    ("item.items", "Items", "项目数"),
    ("item.clips", "Clips", "片段数"),
    ("item.tracks", "Tracks", "轨道"),
    ("item.came", "Exported from", "导出自"),
    ("item.dolby", "Dolby Vision metadata", "杜比视界元数据"),
    ("item.preset", "Size preset", "尺寸预设"),
    ("item.custom", "Custom", "自定"),
    ("item.pixels", "Pixel preset", "像素预设"),
    ("item.pixels_square", "Square", "方形"),
    ("item.pixels_hd", "HD anamorphic", "HD 变形"),
    ("item.pixels_15", "Anamorphic 1.5×", "变形 1.5×"),
    ("item.pixels_2", "Anamorphic 2×", "变形 2×"),
    ("item.swap", "Swap width and height", "交换宽高"),
    ("item.colour_of", "Project", "项目"),
    ("item.view", "Viewer", "查看器"),
    ("item.cameras", "Camera rules", "摄影机规则"),
    ("item.no_cameras", "No cameras in this project yet", "此项目中还没有摄影机素材"),
    ("item.rule", "Transform", "转换"),
    ("item.rule_lut", "LUT", "LUT"),
    ("item.rule_default", "Project setting", "按项目设置"),
    ("item.rule_n", "{n} clips", "{n} 个素材"),
    ("item.saving", "Saving and playback", "存储与播放"),
    ("item.autosave", "Autosave", "自动存储"),
    ("item.on_after", "After {n} s", "{n} 秒后"),
    ("item.off", "Off", "关"),
    ("item.proxies", "Proxies", "代理"),
    ("item.settings", "Application settings", "应用设置"),
    ("item.with_proxy", "{n} of {of} with a proxy", "{of} 个中 {n} 个有代理"),
    ("item.position", "Position", "位置"),
    ("item.job_timeline", "Timeline", "时间线"),
    ("item.job_range", "Range", "范围"),
    ("item.job_preset", "Preset", "预设"),
    ("item.look_space", "Built in", "内置"),
    ("item.lut_title", "Title", "标题"),
    ("item.lut_input", "Input", "输入"),
    ("item.category", "Category", "类别"),
    ("item.parameters", "Parameters", "参数"),
    ("item.no_transition", "No transition here", "此处没有转场"),
    ("inspector.sound_fades", "Sound fades", "声音淡化"),
    ("item.quality", "Quality", "画质"),
    ("item.q_score", "Score", "总分"),
    ("item.q_sharpness", "Sharpness", "清晰度"),
    ("item.q_exposure", "Exposure", "曝光"),
    ("item.q_shake", "Shake", "抖动"),
    ("item.q_flaws", "Flaws", "缺陷"),
    ("item.q_best", "Best frames", "最佳帧"),
    ("item.shot_size", "Shot size", "景别"),
    ("item.shot_people", "People", "人数"),
    ("item.shot_colors", "Dominant colours", "主色"),
    ("size.extreme_wide", "extreme wide", "大远景"),
    ("size.wide", "wide", "全景"),
    ("size.medium_wide", "medium wide", "中全景"),
    ("size.medium", "medium", "中景"),
    ("size.medium_close", "medium close-up", "中近景"),
    ("size.close", "close-up", "特写"),
    ("size.extreme_close", "extreme close-up", "大特写"),
    ("item.heard", "Heard", "听到的内容"),
    ("item.exact", "Accuracy", "精确度"),
    ("item.not_exact", "Small squares may differ a little; make ProRes of it where that counts", "小方块可能略有出入；要求精确时请先转为 ProRes"),
    ("item.unheard", "Not heard", "未播放"),
    ("item.unheard_chain", "Other parts of this chained file: {what}", "串接文件中的其他部分：{what}"),
    ("item.priming", "Codec padding", "编码填充"),
    ("item.priming_n", "{before} samples before and {behind} behind, taken off", "首 {before}、尾 {behind} 个采样,已去除"),
    ("item.priming_unknown", "{before} samples of the decoder taken off; what the encoder added is not in the file", "已去除解码器的 {before} 个采样;文件未记录编码器的填充"),
    ("item.slate_production", "Slate: production", "场记板:片名"),
    ("item.slate_roll", "Slate: roll", "场记板:卷号"),
    ("item.slate_scene", "Slate: scene", "场记板:场"),
    ("item.slate_shot", "Slate: shot", "场记板:镜号"),
    ("item.slate_take", "Slate: take", "场记板:次"),
    ("item.slate_camera", "Slate: camera", "场记板:机位"),
    ("item.look_mix", "Strength", "强度"),
    ("flaw.blurred", "blurred", "模糊"),
    ("flaw.motion_blurred", "motion blur", "运动模糊"),
    ("flaw.underexposed", "underexposed", "曝光不足"),
    ("flaw.overexposed", "overexposed", "曝光过度"),
    ("flaw.shaky", "shaky", "抖动"),
    ("flaw.eyes_closed", "eyes closed", "闭眼"),
    ("flaw.empty", "nothing to see", "画面空白"),
    ("flaw.none", "none", "无"),
];
pub fn show(g: &mut Grid, ui: &mut Ui, s: &mut Session, kind: Kind, objs: &[Obj]) {
    match kind {
        Kind::Media => media(g, ui, s, objs),
        Kind::File => {
            if let Some(m) = s.source_item() {
                facts(g, ui, &m, false);
            }
        }
        Kind::Timeline => timeline(g, ui, s, objs),
        Kind::Project => project(g, ui, s),
        Kind::Track => track(g, ui, s, objs),
        Kind::Bus => bus(g, ui, s, objs),
        Kind::Transition => super::transition::show(g, ui, s, objs, false),
        Kind::Job => job(g, ui, s, objs),
        Kind::Bin => bin(g, ui, s, objs),
        Kind::Marker | Kind::Still => {
            let mut own = Params::own(s, objs, |_| true);
            let mut sizing = if kind == Kind::Still { Params::table(s, objs, Table::Sizing, |_| true) } else { None };
            for p in [&mut own, &mut sizing].into_iter().flatten() {
                all_groups(g, ui, s, p, "item");
            }
            for p in [own, sizing].into_iter().flatten() {
                p.apply(ui, s);
            }
        }
        Kind::Cut => cut(g, ui, s, objs),
        Kind::Gap => super::gap::show(g, ui, s),
        Kind::Lut | Kind::Preset => library(g, ui, s, objs),
        _ => {}
    }
}
/// Every group of a table as a section of its own.
fn all_groups(g: &mut Grid, ui: &mut Ui, s: &mut Session, p: &mut Params, key: &str) {
    p.with_ui(ui);
    for group in p.groups() {
        let k = format!("{key}/{group}");
        g.plain_group(ui, s, p, group, Head::new(&k));
    }
}

// ------------------------------------------------------------------ media
fn media(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    let mut own = Params::own(s, objs, |_| true);
    let Some(p) = own.as_mut() else { return };
    pinned(g, ui, s, &mut [&mut *p]);
    let Some(Obj::Media(id)) = objs.first() else { return };
    let Some(m) = s.f.p.media.get(id).cloned() else { return };
    let video = m.info.has_video();
    if g.on(Tab::Metadata) {
        g.plain_group(ui, s, p, "general", Head::new("media/general"));
        g.plain_group(ui, s, p, "take", Head::new("media/take"));
        super::custom::media(g, ui, s, objs);
    }
    if objs.len() == 1 && g.on(Tab::Audio) {
        super::multicam::media(g, ui, s, &m);
    }
    if g.on(Tab::Video) && video {
        lut_rows(p);
        let one = objs.len() == 1;
        g.group(ui, s, p, "color", Head::new("media/color"), &[], |g, ui, s, _| {
            if one {
                evidence(g, ui, &m);
                doubt(g, ui, s, &m);
            }
        });
        // only what applies to the file has rows: alpha, pixel aspect, the rate of a sequence, layers and pages, camera RAW
        g.plain_group(ui, s, p, "raw", Head::new("media/raw"));
        g.plain_group(ui, s, p, "decode", Head::new("media/decode").closed());
    }
    if g.on(Tab::Audio) && m.info.has_audio() {
        g.plain_group(ui, s, p, "audio", Head::new("media/audio"));
    }
    if g.on(Tab::Metadata) {
        g.plain_group(ui, s, p, "notes", Head::new("media/notes"));
    }
    let first = judged_first(ui, &m);
    if objs.len() == 1 {
        if first {
            quality(g, ui, s, &m);
        }
        sights(g, ui, s, &m);
        facts(g, ui, &m, false);
    }
    if objs.len() == 1 && video {
        crate::scenes::section(g, ui, s, &m);
    }
    if g.on(Tab::Metadata) || g.on(Tab::Video) {
        crate::best_takes::section(g, ui, s, &m);
    }
    if objs.len() == 1 && g.on(Tab::Metadata) {
        usage(g, ui, s, &m);
    }
    if g.on(Tab::Metadata) {
        g.plain_group(ui, s, p, "files", Head { title: tr("item.links").text, ..Head::new("media/files").closed() });
        g.buttons(ui, &["media.show", "media.relink"]);
    }
    if objs.len() == 1 && !first {
        quality(g, ui, s, &m);
    }
    if let Some(p) = own {
        p.apply(ui, s);
    }
}
/// How often it is used, and which parts of it (in its own timecode).
fn usage(g: &mut Grid, ui: &mut Ui, s: &mut Session, m: &MediaItem) {
    let all = crate::verbs::media::Uses::now(s);
    let n = all.counts.get(&m.id).copied().unwrap_or(0);
    let r = m.info.tc_rate.or(m.info.video.first().map(|v| v.rate)).unwrap_or_default();
    let tc = |t: Time| r.timecode(r.to_frame_round(t) + m.info.start_tc.unwrap_or(0), m.info.drop_frame);
    let mut rows = vec![("count".to_string(), tr("item.used").text.to_string(), format!("×{n}"))];
    if let Some(u) = all.parts.get(&m.id) {
        let more = u.shown.len().saturating_sub(MOST_RANGES);
        for (i, (a, b)) in u.shown.iter().take(MOST_RANGES).enumerate() {
            rows.push((format!("r{i}"), if i == 0 { tr("item.parts").text.to_string() } else { String::new() }, format!("{} – {}", tc(*a), tc(*b))));
        }
        if more > 0 {
            rows.push(("more".into(), String::new(), format!("+{more}")));
        }
    }
    owned(g, ui, "media/usage", tr("item.usage").text, false, &rows);
}
const MOST_RANGES: usize = 12;
/// The transform of a LUT has an effect only when the pipeline is one.
fn lut_rows(p: &mut Params) {
    if p.v("mode")[0] as usize != 2 && !p.mixed("mode") {
        p.without_effect(&["lut_input", "lut_output", "lut_mix"], tr("item.needs_lut").text);
    }
}
/// What was detected and why.
fn evidence(g: &mut Grid, ui: &mut Ui, m: &MediaItem) {
    let i = &m.info;
    let name = if i.color_space.is_empty() { "Rec.709".to_string() } else { pn_color::input_space(&i.color_space).map_or(i.color_space.clone(), |s| crate::said::space(s).to_string()) };
    g.fact(ui, "detected", tr("item.detected").text, &name);
    // the same rows whatever is known and whenever it was found
    let reason = if i.color_reason.is_empty() { tr("colour.no_evidence").text.to_string() } else { crate::said::evidence(&i.color_reason) };
    g.fact(ui, "evidence", tr("item.evidence").text, &reason);
    let certain = trf("item.certain", &[("n", &format!("{:.0}", i.color_confidence * 100.0))]);
    let certain = match () {
        _ if !m.color_space_override.is_empty() => tr("colour.chosen").text.to_string(),
        _ if i.color_confidence <= 0.0 => "—".into(),
        _ if i.color_confidence < pn_commands::doubt::UNSURE => format!("{} · {certain}", tr("item.uncertain")),
        _ => certain,
    };
    g.fact(ui, "certain", "", &certain);
}
/// What else it may be, where that is uncertain.
fn doubt(g: &mut Grid, ui: &mut Ui, s: &mut Session, m: &std::sync::Arc<MediaItem>) {
    if !g.plain(tr("item.uncertain").text) {
        return;
    }
    let w = ui.avail().w - 2.0 * dim::PAD;
    let h = crate::doubt::height(ui, s, m, w);
    if h > 0.0 {
        let r = ui.alloc_fill(h).inset2(dim::PAD, 0.0);
        crate::doubt::show(ui, s, r, m);
    }
}
fn bytes(n: u64) -> String {
    match n {
        n if n >= 1_000_000_000 => num!("{:.2} GB", n as f64 / 1e9),
        n if n >= 1_000_000 => num!("{:.1} MB", n as f64 / 1e6),
        n => format!("{:.0} KB", n as f64 / 1e3),
    }
}
fn codec_name(id: &str) -> String {
    match id {
        "h264" => "H.264".into(),
        "hevc" => "HEVC".into(),
        "av1" => "AV1".into(),
        "vp9" => "VP9".into(),
        "prores_422_proxy" => "ProRes 422 Proxy".into(),
        "prores_422_lt" => "ProRes 422 LT".into(),
        "prores_422" => "ProRes 422".into(),
        "prores_422_hq" => "ProRes 422 HQ".into(),
        "prores_4444" => "ProRes 4444".into(),
        "prores_4444_xq" => "ProRes 4444 XQ".into(),
        "prores_raw" => "ProRes RAW".into(),
        "cinemadng" => "CinemaDNG".into(),
        "prores_raw_hq" => "ProRes RAW HQ".into(),
        "aac" => "AAC".into(),
        x if x.starts_with("pcm") => x.to_uppercase().replace('_', " "),
        x => pn_media::adapters::slot(x).map_or_else(|| x.to_uppercase(), |s| s.name.into()),
    }
}
/// Known names of metadata; everything else is listed with its own.
const META: &[(&str, &str)] = &[
    ("camera.make", "item.make"),
    ("camera.model", "item.model"),
    ("recording", "item.recording"),
    ("lens", "item.lens"),
    ("iso", "item.iso"),
    ("shutter", "item.shutter"),
    ("aperture", "item.aperture"),
    ("focal_length", "item.focal"),
    ("white_balance", "item.wb"),
    ("date", "item.date"),
    ("gps", "item.gps"),
    ("picture_profile", "item.profile"),
    ("firmware", "item.firmware"),
    ("creation_time", "item.created"),
    // (pn_media::UNREAD: a file whose pictures are not read, and why)
    ("picture.unread", "item.unread"),
];
/// What was found by looking at the picture (`media_analyze`).
const QUALITY: &[(&str, &str)] = &[
    ("quality.score", "item.q_score"),
    ("quality.sharpness", "item.q_sharpness"),
    ("quality.exposure", "item.q_exposure"),
    ("quality.shake", "item.q_shake"),
    ("quality.flaws", "item.q_flaws"),
    ("shot.size", "item.shot_size"),
    ("shot.people", "item.shot_people"),
    ("shot.colors", "item.shot_colors"),
    ("slate.production", "item.slate_production"),
    ("slate.roll", "item.slate_roll"),
    ("slate.scene", "item.slate_scene"),
    ("slate.shot", "item.slate_shot"),
    ("slate.take", "item.slate_take"),
    ("slate.camera", "item.slate_camera"),
];
const BEST: &str = "quality.best_frames";
fn size(s: &str) -> &str {
    let k = match s {
        "extreme_wide" => "size.extreme_wide",
        "wide" => "size.wide",
        "medium_wide" => "size.medium_wide",
        "medium" => "size.medium",
        "medium_close" => "size.medium_close",
        "close" => "size.close",
        "extreme_close" => "size.extreme_close",
        _ => return s,
    };
    tr(k).text
}
fn flaw(f: &str) -> &str {
    let k = match f {
        "blurred" => "flaw.blurred",
        "motion_blurred" => "flaw.motion_blurred",
        "underexposed" => "flaw.underexposed",
        "overexposed" => "flaw.overexposed",
        "shaky" => "flaw.shaky",
        "eyes_closed" => "flaw.eyes_closed",
        "empty" => "flaw.empty",
        "none" => "flaw.none",
        _ => return f,
    };
    tr(k).text
}
/// Where the quality of the media that is shown stands, and the height its results have been given.
#[derive(Default)]
struct Judged {
    media: ObjId,
    first: bool,
    room: f32,
}
fn judged_id() -> Id {
    Id::new("inspector.judged")
}
/// Another target is shown: the next media item is seen for the first time.
pub fn forget(ui: &mut Ui) {
    ui.remove_state::<Judged>(judged_id());
}
/// Known quality comes before the facts, and so does what is asked for here: it has its room from then on. What somebody else finds while the
/// item is shown stands at the end, where it moves nothing.
fn judged_first(ui: &mut Ui, m: &MediaItem) -> bool {
    let running = crate::verbs::vision::judging(ui, m.id).is_some();
    let known = QUALITY.iter().any(|q| m.info.meta.contains_key(q.0)) || m.info.meta.contains_key(BEST);
    let j = ui.state::<Judged>(judged_id());
    if j.media != m.id {
        *j = Judged { media: m.id, first: known, room: 0.0 };
    }
    if running {
        j.first = true;
        // five scores and a row of best frames
        j.room = 6.0 * dim::ROW + 28.0;
    }
    j.first
}
/// Scores and best frames of a media item; a best frame opens in the source viewer.
fn quality(g: &mut Grid, ui: &mut Ui, s: &mut Session, m: &MediaItem) {
    if !g.on(Tab::Metadata) && !g.on(Tab::Video) || !m.info.has_video() || m.info.is_still() {
        return;
    }
    let task = crate::verbs::vision::judging(ui, m.id);
    let rows: Vec<(&str, &str, String)> = QUALITY
        .iter()
        .filter_map(|(k, name)| {
            let v = m.info.meta.get(*k)?;
            let v = match *k {
                "shot.size" => v.split(", ").map(size).collect::<Vec<_>>().join(", "),
                "quality.flaws" => v.split(", ").map(flaw).collect::<Vec<_>>().join(", "),
                _ => v.clone(),
            };
            Some((*k, *name, v))
        })
        .collect();
    let best: Vec<f64> = m.info.meta.get(BEST).into_iter().flat_map(|v| v.split(' ')).filter_map(|t| t.parse().ok()).collect();
    if rows.is_empty() && best.is_empty() && task.is_none() {
        return;
    }
    let title = tr("item.quality").text;
    let o = g.head(ui, &Head { key: "media/quality", title, ..Default::default() }, false);
    if !o.open {
        return;
    }
    ui.push_scope("media/quality");
    let top = ui.avail().y;
    for (k, name, v) in &rows {
        g.fact(ui, &k.replace('.', "_"), tr(name).text, v);
    }
    if let Some(t) = &task {
        let r = ui.alloc_fill(28.0).inset2(dim::PAD, 3.0);
        crate::verbs::vision::progress(ui, t, r);
    }
    if !best.is_empty() && g.plain(tr("item.q_best").text) {
        g.shown += 1;
        let rate = m.info.video.first().map_or(FrameRate::default(), |v| v.rate);
        let start = m.info.start_tc.unwrap_or(0);
        let mut r = Rect::default();
        for (n, t) in best.into_iter().enumerate() {
            let t = Time::from_secs(t);
            let full = rate.timecode(rate.to_frame_round(t) + start, m.info.drop_frame);
            // hours and minutes that are zero take room and say nothing
            let mut name = full.as_str();
            while name.len() > 5 && name.starts_with("00:") {
                name = &name[3..];
            }
            let w = ui.draw.text.width(name, T11.weight(500)).ceil() + 14.0;
            if n == 0 || r.w < w {
                let row = ui.alloc_fill(dim::ROW);
                r = labelled(ui, row, if n == 0 { tr("item.q_best").text } else { "" });
            }
            let cap = format!("{name}##best{n}");
            if Button::new(cap.as_str()).small().at(r.cut_l(w.min(r.w)).mid_strip(18.0)).show(ui).clicked {
                s.show_source(m.id);
                s.app.engine.source.seek(t, false);
            }
            r.cut_l(4.0);
        }
    }
    let room = ui.state::<Judged>(judged_id()).room;
    let used = ui.avail().y - top;
    ui.space((room - used).max(0.0) + 6.0);
    ui.pop_scope();
}
/// Text and things in the pictures, in the order of time; a press goes there in the source viewer. While something is looked for in the pool: where that is.
fn sights(g: &mut Grid, ui: &mut Ui, s: &mut Session, m: &MediaItem) {
    const MOST: usize = 60;
    if !g.on(Tab::Metadata) && !g.on(Tab::Video) || m.seen.is_empty() || !g.head(ui, &Head { title: tr("seen.title").text, ..Head::new("media/seen") }, false).open {
        return;
    }
    let sought = &s.media.sought;
    let any = !sought.is_empty() && m.sights().any(|(k, x)| sought.of(k, x) > 0);
    let mut v: Vec<(Time, String)> = m.sights().filter(|(k, x)| if any { sought.of(*k, x) > 0 } else { !x.everywhere() }).map(|(_, x)| (x.from, x.text.clone())).collect();
    v.sort();
    let t = ui.theme;
    if v.is_empty() {
        return g.hint(ui, tr("seen.none").text, t.text_2);
    }
    let rate = m.info.video.first().map_or(FrameRate::default(), |v| v.rate);
    let mut go = None;
    ui.push_scope("media/seen");
    for (n, (at, text)) in v.iter().take(MOST).enumerate() {
        let mut r = ui.alloc_fill(dim::ROW).inset2(dim::PAD, 0.0);
        let tc = rate.timecode(rate.to_frame_round(*at) + m.info.start_tc.unwrap_or(0), m.info.drop_frame);
        let w = ui.draw.text.width(&tc, T11.weight(500)).ceil() + 14.0;
        if Button::new(format!("{tc}##seen{n}").as_str()).small().at(r.cut_l(w).mid_strip(18.0)).show(ui).clicked {
            go = Some(*at)
        }
        r.cut_l(6.0);
        ui.draw.text_elided(r, text, T11, t.text_1, Align::Left, Elide::End);
    }
    ui.pop_scope();
    if v.len() > MOST {
        g.hint(ui, &trf("seen.more", &[("n", &(v.len() - MOST).to_string())]), t.text_2);
    }
    if let Some(at) = go {
        s.show_source(m.id);
        s.app.engine.source.seek(at, false);
    }
}
/// Of no use to people.
const HIDDEN: &[&str] = &["ftyp", "video_level", "major_brand", "compatible_brands", "sound.kind", "sound.heard", "sound.unheard", "sound.priming", "video.dynamic_hdr", "video.not_exact", "reader"];
/// Who reads a file that Pounce does not read itself: macOS, or a media extension by its name (media `imp/avf.rs`).
fn reader(v: &str) -> String {
    match v.strip_suffix(" (a media extension)") {
        Some(name) => trf("item.reader_extension", &[("name", name)]),
        None => v.replace("AVFoundation", "macOS"),
    }
}
/// The media extension that decodes its pictures; nothing where the system's own decoders or Pounce's do.
fn decoder(m: &MediaItem) -> String {
    let v = m.info.video.first();
    v.and_then(|v| pn_media::decoder_extension(&v.codec, &v.fourcc)).map_or(String::new(), |name| trf("item.reader_extension", &[("name", &name)]))
}
/// Of a movie of a sensor that macOS decodes: the RAW processor of macOS for it, which `raw_processor` chooses.
fn processor(m: &MediaItem) -> String {
    let Some(v) = m.info.video.first().filter(|v| v.raw && v.codec.starts_with("prores_raw")) else { return String::new() };
    match pn_media::processor_of_codec(&v.fourcc) {
        ("extension", name) => trf("item.reader_extension", &[("name", &name)]),
        ("system", _) => "macOS".into(),
        _ => tr("item.processor_none").text.to_string(),
    }
}
/// The formats of dynamic HDR metadata by the names of their standards.
fn dynamic(ids: &str) -> String {
    let name = |id: &str| pn_model::dynamic_hdr::Kind::ALL.iter().find(|k| k.id() == id).map_or(id.to_string(), |k| k.name().to_string());
    ids.split(", ").filter(|x| !x.is_empty()).map(name).collect::<Vec<_>>().join(", ")
}
/// "decoder 529, encoder 576 and 1000" (or "encoder unknown") in words of the window.
fn priming(v: &str) -> String {
    let n: Vec<i64> = v.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
    match n[..] {
        [d, a, b] => trf("item.priming_n", &[("before", &(d + a).to_string()), ("behind", &(b - d).max(0).to_string())]),
        [d] => trf("item.priming_unknown", &[("before", &d.to_string())]),
        _ => v.into(),
    }
}
/// "of a chained file: 3.0 s (vorbis 44100 Hz 1 ch); 1 damaged" in words of the window.
fn unheard(v: &str) -> String {
    let what = v.trim_start_matches("of a chained file: ").replace(" damaged", pick(" damaged", " 个已损坏")).replace(" ch", pick(" channels", " 声道")).replace(" s (", pick(" s (", " 秒 ("));
    trf("item.unheard_chain", &[("what", &what)])
}
/// "speech 82 %, music 12 %" in words of the window.
fn heard(v: &str) -> String {
    let one = |p: &str| match p.split_once(' ') {
        Some((k, n)) => {
            let k = match k {
                "speech" => pick("speech", "人声"),
                "music" => pick("music", "音乐"),
                "crowd" => pick("crowd", "人群"),
                "effects" => pick("effects", "音效"),
                "silence" => pick("silence", "静音"),
                k => return format!("{k} {n}"),
            };
            format!("{k} {n}")
        }
        None => p.to_string(),
    };
    v.split(", ").map(one).collect::<Vec<_>>().join(pick(", ", "、"))
}
/// Everything that is known about a media file. `in_clip`: closed sections.
pub fn facts(g: &mut Grid, ui: &mut Ui, m: &MediaItem, in_clip: bool) {
    let i = &m.info;
    let key = |k: &str| if in_clip { format!("clip/{k}") } else { format!("media/{k}") };
    if let (Some(v), true) = (i.video.first(), g.on(Tab::Metadata) || g.on(Tab::Video) && !in_clip) {
        let size = if (v.coded_w, v.coded_h) != (v.width, v.height) && v.coded_w > 0 { format!("{} × {}  ({} × {})", v.width, v.height, v.coded_w, v.coded_h) } else { format!("{} × {}", v.width, v.height) };
        let rate = format!("{}{}", rate_name(v.rate), if v.vfr { format!(" · {}", tr("item.vfr")) } else { String::new() });
        let chroma = match v.chroma {
            0 if v.raw => "RAW".to_string(),
            0 => "RGB".to_string(),
            c => format!("{}:{}:{}", c / 100, c / 10 % 10, c % 10),
        };
        let depth = format!("{} bit · {chroma}{}", v.bit_depth, if v.interlaced { format!(" · {}", tr("item.interlaced")) } else { String::new() });
        let rows = [
            ("codec", "item.codec", format!("{} {}", codec_name(&v.codec), v.profile).trim().to_string()),
            ("size", "item.size", size),
            ("rate", "item.rate", rate),
            ("depth", "item.depth", depth),
            ("range", "item.range", tr(if v.tags.full_range { "item.full" } else { "item.video" }).text.to_string()),
            ("bitrate", "item.bitrate", if v.bitrate > 0.0 { format!("{:.0} Mb/s", v.bitrate / 1e6) } else { String::new() }),
            // what its first picture carries (color_manage op=hdr10plus | hdrvivid reads every one)
            ("dynamic", "item.dynamic", dynamic(i.meta.get("video.dynamic_hdr").map_or("", String::as_str))),
            ("exact", "item.exact", if i.meta.contains_key("video.not_exact") { tr("item.not_exact").text.to_string() } else { String::new() }),
        ];
        section(g, ui, &key("picture"), tr("item.picture").text, in_clip, &rows);
    }
    if !i.audio.is_empty() && (g.on(Tab::Metadata) || g.on(Tab::Audio) && !in_clip) {
        let rows: Vec<(String, String, String)> = i
            .audio
            .iter()
            .enumerate()
            .map(|(n, a)| {
                let name = if i.audio.len() > 1 { trf("item.track_n", &[("n", &(n + 1).to_string())]) } else { tr("item.codec").text.to_string() };
                let bits = if a.bit_depth > 0 { format!("{} {} bit", codec_name(&a.codec), a.bit_depth) } else { codec_name(&a.codec) };
                let hz = num!("{}", pn_model::params::num(a.sample_rate as f32 / 1000.0));
                (format!("a{n}"), name, trf("item.sound_n", &[("ch", &a.channels.to_string()), ("hz", &hz), ("bits", &bits)]))
            })
            .chain(i.meta.get("sound.priming").map(|v| ("priming".to_string(), tr("item.priming").text.to_string(), priming(v))))
            .chain(i.meta.get("sound.heard").map(|v| ("heard".to_string(), tr("item.heard").text.to_string(), heard(v))))
            .chain(i.meta.get("sound.unheard").map(|v| ("unheard".to_string(), tr("item.unheard").text.to_string(), unheard(v))))
            .collect();
        owned(g, ui, &key("sound"), tr("item.sound").text, in_clip, &rows);
    }
    if g.on(Tab::Metadata) {
        let mut rows: Vec<(String, String, String)> = vec![];
        for (k, name) in META {
            if let Some(v) = i.meta.get(*k) {
                rows.push((k.replace('.', "_"), tr(name).text.to_string(), v.clone()));
            }
        }
        for (k, v) in i.meta.iter().filter(|(k, _)| META.iter().chain(QUALITY).all(|m| m.0 != k.as_str()) && k.as_str() != BEST && !HIDDEN.contains(&k.as_str())) {
            rows.push((k.replace('.', "_"), k.replace(['.', '_'], " "), v.clone()));
        }
        owned(g, ui, &key("camera"), tr("item.camera").text, in_clip, &rows);
        let r = i.tc_rate.or(i.video.first().map(|v| v.rate)).unwrap_or_default();
        let dur = i.video.first().map_or(i.duration, |v| if v.duration.0 > 0 { v.duration } else { i.duration });
        let rows = [
            ("name", "item.file", pn_base::file_name(&m.path).to_string()),
            ("container", "item.container", i.container.to_uppercase()),
            ("reader", "item.reader", i.meta.get("reader").map_or(String::new(), |v| reader(v))),
            ("decoder", "item.decoder", decoder(&m)),
            ("processor", "item.processor", processor(&m)),
            ("duration", "item.duration", r.timecode(r.to_frame(dur), false)),
            ("timecode", "item.timecode", i.start_tc.map(|f| r.timecode(f, i.drop_frame)).unwrap_or_default()),
            ("reel", "item.reel", i.reel.clone()),
            ("bytes", "item.bytes", if i.file_size > 0 { bytes(i.file_size) } else { String::new() }),
            ("folder", "item.path", m.path.clone()),
        ];
        section(g, ui, &key("file"), tr("item.file").text, in_clip, &rows);
    }
}
fn rate_name(r: FrameRate) -> String {
    let f = r.fps();
    if (f - f.round()).abs() < 1e-6 { format!("{f:.0}") } else { num!("{}", format!("{f:.3}").trim_end_matches('0')) }
}
fn section(g: &mut Grid, ui: &mut Ui, key: &str, title: &str, closed: bool, rows: &[(&str, &'static str, String)]) {
    let v: Vec<(String, String, String)> = rows.iter().map(|r| (r.0.to_string(), tr(r.1).text.to_string(), r.2.clone())).collect();
    owned(g, ui, key, title, closed, &v);
}
fn owned(g: &mut Grid, ui: &mut Ui, key: &str, title: &str, closed: bool, rows: &[(String, String, String)]) {
    let any = rows.iter().any(|r| !r.2.is_empty() && (g.plain(&r.1) || g.plain(&r.2)));
    if !any {
        return;
    }
    let o = g.head(ui, &Head { key, title, closed, ..Default::default() }, false);
    g.shown += 1;
    if !o.open {
        return;
    }
    ui.push_scope(key);
    for (k, name, v) in rows {
        g.fact(ui, k, name, v);
    }
    ui.space(6.0);
    ui.pop_scope();
}
fn bin(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    let mut own = Params::own(s, objs, |_| true);
    if let Some(p) = &mut own {
        all_groups(g, ui, s, p, "bin");
    }
    if let [Obj::Bin(i)] = objs {
        let n = match s.media.automatic.get(i) {
            Some(n) => *n,
            None => s.f.p.media.values().filter(|m| m.bin == *i).count() + s.f.p.sequences.glances().filter(|q| q.bin == *i).count(),
        };
        g.fact(ui, "items", tr("item.items").text, &n.to_string());
        let q = s.f.p.bins.iter().find(|b| b.id == *i).map(|b| b.query.clone()).unwrap_or_default();
        if !q.is_empty() {
            super::rules::rules(g, ui, s, *i, &q);
        }
    }
    if let Some(p) = own {
        p.apply(ui, s);
    }
}

// ------------------------------------------------------------------ timeline, project
/// Families of docs/FORMATS.md: (family, sizes).
pub const SIZES: &[(&str, &str, &[(u32, u32)])] = &[
    ("HD", "HD", &[(1280, 720), (1920, 1080)]),
    ("2K", "2K", &[(2048, 1080), (2048, 1152), (2560, 1440), (2688, 1512), (2720, 1530)]),
    ("4K", "4K", &[(3840, 2160), (3840, 1600), (4096, 1716), (3840, 2880)]),
    ("DCI", "DCI", &[(4096, 2160), (2048, 1080), (4096, 1716)]),
    ("5K – 8K", "5K – 8K", &[(5120, 2880), (5120, 2700), (5312, 2988), (5760, 3240), (6144, 3456), (7680, 4320), (8192, 4320)]),
    ("Vertical and social", "竖屏与社交", &[(1080, 1920), (2160, 3840), (1512, 2688), (1080, 1350), (1080, 1080), (2160, 2160), (1920, 1920)]),
];
/// Shape of a frame in words.
fn shape(w: u32, h: u32) -> String {
    let r = w as f32 / h.max(1) as f32;
    for (x, name) in [(16.0 / 9.0, "16:9"), (9.0 / 16.0, "9:16"), (1.0, "1:1"), (4.0 / 5.0, "4:5"), (4.0 / 3.0, "4:3"), (17.0 / 9.0, "17:9")] {
        if (r - x).abs() < 0.012 {
            return name.into();
        }
    }
    num!("{r:.2}:1")
}
/// Size as a choice from the families, with width and height swapped at once.
fn size_presets(g: &mut Grid, ui: &mut Ui, s: &mut Session, target: &str, size: (u32, u32), name: &str) {
    let label = tr("item.preset");
    if !g.plain(label.text) {
        return;
    }
    g.shown += 1;
    let r = ui.alloc_fill(dim::ROW);
    if !ui.builds(r) {
        return;
    }
    let mut v = labelled(ui, r, label.text);
    let (mut items, mut sizes) = (vec![], vec![]);
    for (en, zh, l) in SIZES {
        for x in *l {
            if !sizes.contains(x) {
                items.push(Choice::new(look::intern(&format!("{}x{}", x.0, x.1)), look::intern(&format!("{} × {}  {}", x.0, x.1, shape(x.0, x.1)))).sub(pick(en, zh)));
                sizes.push(*x);
            }
        }
    }
    let at = sizes.iter().position(|x| *x == size);
    if at.is_none() {
        // says what is there; nothing to choose
        items.push(Choice::new("custom", tr("item.custom").text));
        sizes.push(size);
    }
    let mut i = at.unwrap_or(sizes.len() - 1);
    let b = v.cut_r(22.0);
    v.cut_r(4.0);
    let o = Dropdown::new(Caption::keyed("size_preset", label.text), &items).searchable().at(v.mid_strip(dim::CTL)).show(ui, &mut i);
    let w = IconButton::new("rotate", tr("item.swap")).small().at(b.centered(20.0, 20.0)).show(ui);
    let to = if w.clicked {
        Some((size.1, size.0))
    } else if o.changed {
        Some(sizes[i])
    } else {
        None
    };
    if let Some((w, h)) = to {
        let l = format!("{} · {name}", tr("item.size"));
        s.run(ui, "param_set", json!({"target": target, "values": {"size": [w, h]}, "label": l}));
    }
}
/// Shapes of pixels with a name; any other is typed below (C-25).
fn pixel_presets(g: &mut Grid, ui: &mut Ui, s: &mut Session, target: &str, aspect: (u32, u32), name: &str) {
    let label = tr("item.pixels");
    if !g.plain(label.text) {
        return;
    }
    g.shown += 1;
    let r = ui.alloc_fill(dim::ROW);
    if !ui.draw.visible(r) && !ui.recording() {
        return;
    }
    let v = labelled(ui, r, label.text);
    let said = |id: &str| match id {
        "square" => tr("item.pixels_square").text,
        "hd_anamorphic" => tr("item.pixels_hd").text,
        "anamorphic_1.5" => tr("item.pixels_15").text,
        "anamorphic_2" => tr("item.pixels_2").text,
        "ntsc" => "NTSC 4:3",
        "ntsc_wide" => "NTSC 16:9",
        "pal" => "PAL 4:3",
        _ => "PAL 16:9",
    };
    let named = pn_model::pixels::NAMED;
    let mut items: Vec<Choice> = named.iter().map(|n| Choice::new(n.0, said(n.0)).sub(look::intern(&format!("{}:{}", n.1, n.2)))).collect();
    let at = named.iter().position(|n| (n.1, n.2) == aspect);
    if at.is_none() {
        items.push(Choice::new("custom", tr("item.custom").text).sub(look::intern(&pn_model::pixels::said(aspect))));
    }
    let mut i = at.unwrap_or(items.len() - 1);
    let o = Dropdown::new(Caption::keyed("pixel_preset", label.text), &items).at(v.mid_strip(dim::CTL)).show(ui, &mut i);
    if let Some(n) = named.get(i).filter(|_| o.changed) {
        let l = format!("{} · {name}", label.text);
        s.run(ui, "param_set", json!({"target": target, "values": {"pixel_aspect": n.1 as f64 / n.2 as f64}, "label": l}));
    }
}
fn timeline(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    let Some(Obj::Timeline(id)) = objs.first().cloned() else { return };
    let mut own = Params::own(s, objs, |_| true);
    let active = s.seq().is_some_and(|q| q.id == id);
    let mut master = if active && objs.len() == 1 { Params::table(s, objs, Table::Main, |_| true) } else { None };
    let mut color = Params::own(s, &[Obj::Project], |d| matches!(d.id, "drt" | "drt_contrast" | "paper_white" | "sdr_to_hdr" | "hdr_to_sdr" | "gamut_limit" | "white" | "gamut_compress" | "broadcast_safe" | "broadcast_show"));
    let mut sizing = if active && objs.len() == 1 { Params::table(s, objs, Table::Sizing, |_| true) } else { None };
    for p in [&mut own, &mut master, &mut color, &mut sizing].into_iter().flatten() {
        p.with_ui(ui);
    }
    {
        let mut sets: Vec<&mut Params> = [&mut own, &mut master].into_iter().flatten().collect();
        pinned(g, ui, s, &mut sets);
    }
    let seq = s.f.p.seq(id).cloned();
    // what is being looked through comes first
    if objs.len() == 1 {
        crate::settle::section(g, ui, s, id);
    }
    if let Some(p) = &mut own {
        g.plain_group(ui, s, p, "general", Head::new("timeline/general"));
        if g.on(Tab::Video) {
            let one = objs.len() == 1;
            let q = seq.clone();
            g.group(ui, s, p, "format", Head::new("timeline/format"), &[], |g, ui, s, _| {
                if let (Some(q), true) = (q, one) {
                    size_presets(g, ui, s, &format!("timeline:{}", q.id), q.stored(), &q.name);
                    pixel_presets(g, ui, s, &format!("timeline:{}", q.id), q.pixel_aspect(), &q.name);
                    g.fact(ui, "duration", tr("item.duration").text, &q.rate.timecode(q.frame_count(), q.drop_frame));
                    let n = |v: &Vec<TrackRef>| v.len();
                    g.fact(ui, "tracks", tr("item.tracks").text, &format!("V{}  A{}  S{}", n(&q.video), n(&q.audio), n(&q.subs)));
                    g.fact(ui, "clips", tr("item.clips").text, &q.tracks().map(|t| t.clips.len()).sum::<usize>().to_string());
                    if let Some(c) = &q.came {
                        g.fact(ui, "came", tr("item.came").text, &format!("{} · {}", c.project, c.program));
                    }
                    if let Some(d) = &q.dolby {
                        g.fact(ui, "dolby", tr("item.dolby").text, &d.name);
                    }
                }
            });
        }
        if g.on(Tab::Audio) {
            g.plain_group(ui, s, p, "audio", Head::new("timeline/audio"));
        }
    }
    if g.on(Tab::Video) {
        // its own, and what it has from the project
        if let Some(p) = &mut own {
            g.plain_group(ui, s, p, "color", Head::new("timeline/color"));
        }
        if active && objs.len() == 1 {
            crate::trims::section(g, ui, s, &[Obj::Timeline(id)]);
        }
        if let Some(p) = &mut color {
            g.plain_group(ui, s, p, "color", Head { note: tr("item.colour_of").text, ..Head::new("timeline/project_color").closed() });
        }
        if let Some(p) = &mut sizing {
            g.group(ui, s, p, "output_sizing", Head::new("timeline/output_sizing").closed(), &[], |g, ui, s, _| {
                let name = tr("sizing.preset").text;
                if g.plain(name) {
                    g.shown += 1;
                    let r = ui.alloc_fill(dim::ROW);
                    if ui.builds(r) {
                        let v = labelled(ui, r, name);
                        crate::desk::sizing::chooser(ui, s, v, 3, &[Obj::Timeline(id)]);
                    }
                }
            });
        }
        if active && objs.len() == 1 {
            fx::picture(g, ui, s, &Obj::Timeline(id));
        }
        if active {
            overlays(g, ui, s);
        }
        if let Some(p) = &mut own {
            g.plain_group(ui, s, p, "notes", Head::new("timeline/notes").closed());
        }
    }
    if g.on(Tab::Audio) {
        if let Some(p) = &mut master {
            strip(g, ui, s, p);
        }
        if active {
            fx::strip(g, ui, s, &Obj::Bus(0));
        }
    }
    if g.on(Tab::Nodes) && active {
        nodes::timeline(g, ui, s, id);
    }
    for p in [own, master, color, sizing].into_iter().flatten() {
        p.apply(ui, s);
    }
}
/// Overlays that belong to the frame (viewer state, not part of the project).
fn overlays(g: &mut Grid, ui: &mut Ui, s: &Session) {
    let _ = s;
    let ids = ["viewer.safe", "viewer.guides"];
    if g.modified || !ids.iter().any(|i| g.hit(&ui.cmds.label(i))) {
        return;
    }
    let o = g.head(ui, &Head { key: "timeline/view", title: tr("item.view").text, closed: true, ..Default::default() }, false);
    g.shown += 1;
    if !o.open {
        return;
    }
    for id in ids {
        let r = ui.alloc_fill(dim::ROW);
        let name = ui.cmds.label(id);
        let v = labelled(ui, r, &name);
        let mut on = ui.cmds.is_on(id);
        if Toggle::new(Caption::keyed(id, &name)).bare().at(v.left_strip(26.0).mid_strip(dim::CTL)).show(ui, &mut on).changed {
            ui.run(id);
        }
    }
    ui.space(6.0);
}
fn project(g: &mut Grid, ui: &mut Ui, s: &mut Session) {
    let mut own = Params::own(s, &[Obj::Project], |_| true);
    let Some(p) = own.as_mut() else { return };
    pinned(g, ui, s, &mut [&mut *p]);
    opening(g, ui, s);
    let px = s.f.p.default_pixels;
    let (w, h) = (px.map_or(s.f.p.default_w, |x| x.columns), s.f.p.default_h);
    let name = s.f.p.name.clone();
    g.plain_group(ui, s, p, "general", Head::new("project/general"));
    g.group(ui, s, p, "defaults", Head::new("project/defaults"), &[], |g, ui, s, _| {
        size_presets(g, ui, s, "project", (w, h), &name);
        pixel_presets(g, ui, s, "project", px.map_or((1, 1), |x| (x.num, x.den)), &name);
    });
    g.plain_group(ui, s, p, "color", Head::new("project/color"));
    lut_rows(p);
    g.plain_group(ui, s, p, "pipeline", Head::new("project/pipeline"));
    cameras(g, ui, s);
    g.plain_group(ui, s, p, "raw", Head::new("project/raw").closed());
    g.plain_group(ui, s, p, "files", Head::new("project/files").closed());
    super::custom::project(g, ui, s);
    saving(g, ui, s);
    if let Some(p) = own {
        p.apply(ui, s);
    }
}
/// Spaces of the material with the cameras that recorded them, and the rule for each (G-84).
fn cameras(g: &mut Grid, ui: &mut Ui, s: &mut Session) {
    let title = tr("item.cameras").text;
    let mut v: Vec<(String, Vec<String>, usize)> = vec![];
    for m in s.f.p.media.values().filter(|m| m.info.has_video() && !m.info.is_still()) {
        let sp = m.color_space().to_string();
        let cam = m.info.camera().to_string();
        match v.iter_mut().find(|x| x.0 == sp) {
            Some(x) => {
                x.2 += 1;
                if !cam.is_empty() && !x.1.contains(&cam) {
                    x.1.push(cam);
                }
            }
            None => v.push((sp, if cam.is_empty() { vec![] } else { vec![cam] }, 1)),
        }
    }
    v.sort_by_key(|x| std::cmp::Reverse(x.2));
    if !g.plain(title) && !v.iter().any(|x| g.plain(&x.1.join(" "))) {
        return;
    }
    let o = g.head(ui, &Head { key: "project/cameras", title, ..Default::default() }, false);
    g.shown += 1;
    if !o.open {
        return;
    }
    if v.is_empty() {
        g.hint(ui, tr("item.no_cameras").text, ui.theme.text_3);
    }
    ui.push_scope("cameras");
    for (space, cams, n) in v {
        camera(ui, s, &space, &cams, n);
    }
    ui.space(6.0);
    ui.pop_scope();
}
fn camera(ui: &mut Ui, s: &mut Session, space: &str, cams: &[String], n: usize) {
    let t = ui.theme;
    ui.push_scope(space);
    let rule = s.f.p.camera_rules.iter().find(|r| r.matches == space || r.matches.strip_prefix("model:").is_some_and(|m| cams.iter().any(|c| c.to_ascii_lowercase().contains(&m.to_ascii_lowercase()))));
    let key = rule.map_or(space.to_string(), |r| r.matches.clone());
    let (mode, lut) = rule.map_or((PipelineMode::Inherit, String::new()), |r| (r.pipeline.mode, r.pipeline.lut.clone()));
    // what it is
    let mut l = ui.alloc_fill(20.0).inset2(dim::PAD, 0.0);
    let count = trf("item.rule_n", &[("n", &n.to_string())]);
    let w = ui.draw.text.width(&count, T10).ceil();
    ui.draw.text_in(l.cut_r(w), &count, T10, t.text_3, Align::Right);
    l.cut_r(6.0);
    let name = pn_color::input_space(space).map_or(space.to_string(), |s| crate::said::space(s).to_string());
    let text = if cams.is_empty() { name.clone() } else { format!("{name} · {}", cams.join(", ")) };
    ui.draw.text_elided(l, &text, T11, t.text_1, Align::Left, Elide::End);
    // what is done with it
    let r = ui.alloc_fill(dim::ROW);
    let c = labelled(ui, r, tr("item.rule").text);
    let modes = [
        Choice::new("inherit", tr("item.rule_default").text),
        Choice::new("managed", look::choice_name("managed")),
        Choice::new("lut", "LUT"),
        Choice::new("bypass", look::choice_name("bypass")),
    ];
    let mut i = mode as usize;
    let (luts, cur) = look::list(look::Pick::Luts, &lut, "", Some(s));
    let o = Dropdown::new(Caption::keyed("mode", tr("item.rule").text), &modes).at(c.mid_strip(dim::CTL)).show(ui, &mut i);
    if o.changed {
        set_rule(ui, s, &key, modes[i].key, if i == 2 && lut.is_empty() { luts.get(1).map(|c| c.key) } else { None }, &name);
    }
    if mode == PipelineMode::Lut {
        let r = ui.alloc_fill(dim::ROW);
        let c = labelled(ui, r, tr("item.rule_lut").text);
        let (mut i, mut hover) = (cur, None);
        let o = Dropdown::new(Caption::keyed("lut", tr("item.rule_lut").text), luts).searchable().at(c.mid_strip(dim::CTL)).show_preview(ui, &mut i, &mut hover);
        let args = |i: usize| json!({"op": "rule_set", "match": key, "mode": "lut", "lut": luts.get(i).map_or("", |c| c.key)});
        if let Some(h) = hover.filter(|h| *h > 0) {
            s.hover_preview(ui, &format!("LUT · {}", luts[h].text), "camera.lut", "color_manage", args(h));
        }
        if o.changed && i > 0 {
            let mut a = args(i);
            a["label"] = json!(format!("LUT · {name}"));
            s.run(ui, "color_manage", a);
        }
    }
    ui.space(2.0);
    ui.pop_scope();
}
fn set_rule(ui: &mut Ui, s: &mut Session, key: &str, mode: &str, lut: Option<&str>, name: &str) {
    use crate::browser::colour;
    let label = format!("{} · {name}", tr("item.rule"));
    if mode == "inherit" {
        s.run(ui, "color_manage", json!({"op": "rule_remove", "match": key, "label": label}));
        return;
    }
    let mut v = json!({"mode": mode});
    if let Some(l) = lut {
        v["lut"] = json!(l);
        v["lut_input"] = json!("auto");
    }
    let k = pn_engine::looks::CameraKey { model: String::new(), space: key.into() };
    let (tool, args) = if key.starts_with("model:") {
        let mut a = v.clone();
        a["op"] = json!("rule_set");
        a["match"] = json!(key);
        a["label"] = json!(label);
        ("color_manage", a)
    } else {
        colour::transform(&s.f.p, &[], Some(&k), &v, &label)
    };
    s.run(ui, tool, args);
}
/// Autosave and proxies are settings of the application; the project shows what they are.
fn saving(g: &mut Grid, ui: &mut Ui, s: &mut Session) {
    let title = tr("item.saving").text;
    let auto = if s.prefs.autosave { trf("item.on_after", &[("n", &format!("{:.0}", s.prefs.autosave_secs))]) } else { tr("item.off").text.to_string() };
    let of = s.f.p.media.values().filter(|m| m.info.has_video()).count();
    let n = s.f.p.media.values().filter(|m| !m.proxy().is_empty()).count();
    let prox = trf("item.with_proxy", &[("n", &n.to_string()), ("of", &of.to_string())]);
    let rows = [("autosave".to_string(), tr("item.autosave").text.to_string(), auto), ("proxies".into(), tr("item.proxies").text.into(), prox)];
    owned(g, ui, "project/saving", title, true, &rows);
    if g.is_open(ui, "project/saving", true) && g.plain(title) {
        let r = ui.alloc_fill(dim::ROW);
        let name = ui.cmds.label("toggle.proxy");
        let v = labelled(ui, r, &name);
        let mut on = ui.cmds.is_on("toggle.proxy");
        if Toggle::new(Caption::keyed("toggle.proxy", &name)).bare().at(v.left_strip(26.0).mid_strip(dim::CTL)).show(ui, &mut on).changed {
            ui.run("toggle.proxy");
        }
        let r = ui.alloc_fill(30.0);
        let settings = Button::new(tr("item.settings")).icon("settings");
        let (b, w) = (r.inset2(dim::PAD, 4.0), settings.wide(ui).max(156.0));
        if settings.at(b.left_strip(w.min(b.w))).show(ui).clicked {
            ui.run("app.settings");
        }
    }
}
/// What was repaired when the project was opened; the list is the one of the message then.
fn opening(g: &mut Grid, ui: &mut Ui, s: &mut Session) {
    let rows = crate::notes::facts(s);
    owned(g, ui, "project/opening", tr("notes.opening").text, false, &rows);
    if !rows.is_empty() && g.is_open(ui, "project/opening", false) && g.plain(tr("notes.opening").text) {
        let r = ui.alloc_fill(30.0);
        if Button::new(tr("notes.show")).icon("info").at(r.inset2(dim::PAD, 4.0).left_strip(156.0)).show(ui).clicked {
            ui.run("notes.show");
        }
    }
}

// ------------------------------------------------------------------ tracks, buses
/// Channel strip: every group of the table.
fn strip(g: &mut Grid, ui: &mut Ui, s: &mut Session, p: &mut Params) {
    for group in p.groups() {
        let k = format!("strip/{group}");
        let h = Head::new(&k);
        let open = group == "fader" || p.modified(Some(group)) || p.group_enable(group).is_some_and(|i| p.value(i).v[0] > 0.5);
        g.plain_group(ui, s, p, group, if open { h } else { h.closed() });
    }
}
fn track(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    let sound: Vec<Obj> = objs.iter().filter(|o| matches!(o, Obj::Track(i) if s.seq().and_then(|q| q.track(*i)).is_some_and(|t| t.kind == TrackKind::Audio))).cloned().collect();
    let mut own = Params::own(s, objs, |d| d.group != "routing" || objs.len() > 1 && matches!(d.id, "format" | "automation"));
    let words = |o: &Obj| if let Obj::Track(i) = o { s.seq()?.track(*i).filter(|t| t.kind == TrackKind::Subtitle).map(|t| t.id) } else { None };
    let subs: Vec<pn_base::Id> = objs.iter().filter_map(words).collect();
    let captions = !subs.is_empty() && subs.len() == objs.len();
    let mut st = if sound.len() == objs.len() { Params::table(s, &sound, Table::Main, |_| true) } else { None };
    // (what they say is each one's own)
    let mut style = if captions { Params::table(s, objs, Table::Main, |d| d.id != "text") } else { None };
    for p in [&mut own, &mut st, &mut style].into_iter().flatten() {
        p.with_ui(ui);
    }
    {
        let mut sets: Vec<&mut Params> = [&mut own, &mut st, &mut style].into_iter().flatten().collect();
        pinned(g, ui, s, &mut sets);
    }
    if let Some(p) = &mut own {
        all_groups(g, ui, s, p, "track");
    }
    if captions {
        let shown = subs.iter().filter_map(|t| super::title::spoken(s, *t)).collect();
        super::title::looks(g, ui, s, &subs, shown);
    }
    if let ([Obj::Track(i)], Some(q)) = (objs, s.seq().cloned()) {
        if let Some(t) = q.track(*i) {
            g.fact(ui, "clips", tr("item.clips").text, &t.clips.len().to_string());
            g.fact(ui, "duration", tr("item.duration").text, &q.rate.timecode(q.rate.to_frame(t.end()), q.drop_frame));
        }
        fx::picture(g, ui, s, &Obj::Track(*i));
    }
    if let Some(p) = &mut style {
        super::title::style(g, ui, s, p);
    }
    if g.on(Tab::Audio) {
        match &sound[..] {
            // graphs and meters as long as nothing is filtered
            [Obj::Track(i)] if g.find.is_empty() && !g.modified && st.is_some() => {
                g.shown += 1;
                crate::audio::section::strip(ui, s, *i);
            }
            _ => {
                if let Some(p) = &mut st {
                    strip(g, ui, s, p);
                }
                if let [o] = &sound[..] {
                    let o = o.clone();
                    fx::strip(g, ui, s, &o);
                }
            }
        }
    }
    for p in [own, st, style].into_iter().flatten() {
        p.apply(ui, s);
    }
}
fn bus(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    let mut p = Params::table(s, objs, Table::Main, |_| true);
    if let Some(p) = &mut p {
        p.with_ui(ui);
        pinned(g, ui, s, &mut [&mut *p]);
        match objs {
            [Obj::Bus(i)] if g.find.is_empty() && !g.modified => {
                g.shown += 1;
                crate::audio::section::strip(ui, s, *i);
            }
            [o] => {
                let o = o.clone();
                strip(g, ui, s, p);
                fx::strip(g, ui, s, &o);
            }
            _ => strip(g, ui, s, p),
        }
    }
    if let Some(p) = p {
        p.apply(ui, s);
    }
}

// ------------------------------------------------------------------ cuts
fn cut(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    let [Obj::Cut(i, e)] = objs else { return };
    let Some(q) = s.seq().cloned() else { return };
    let Some(c) = q.clip(*i) else { return };
    let t: Time = if *e == Edge::Head { c.start } else { c.end() };
    g.fact(ui, "position", tr("item.position").text, &q.rate.timecode(q.rate.to_frame(t + q.start_tc), q.drop_frame));
    let has = if *e == Edge::Head { c.head.is_some() } else { c.tail.is_some() };
    if has {
        let v = [Obj::Transition(*i, *e)];
        super::transition::show(g, ui, s, &v, false);
    } else {
        g.hint(ui, tr("item.no_transition").text, ui.theme.text_3);
        g.buttons(ui, &["transition.add", "transition.toggle"]);
    }
}

// ------------------------------------------------------------------ jobs
fn job(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    let Some(Obj::Job(id)) = objs.first().cloned() else { return };
    if objs.len() == 1 && g.find.is_empty() && !g.modified && g.tab == Tab::All {
        g.shown += 1;
        crate::queue::sections(ui, s, id);
        return;
    }
    let mut p = Params::table(s, objs, Table::Main, |_| true);
    let j = pn_engine::job::job(&s.f.p, id);
    let Some(j) = j else { return };
    let Some(p) = p.as_mut() else { return };
    p.with_ui(ui);
    pinned(g, ui, s, &mut [&mut *p]);
    // what does not apply to the chosen format is left out
    let kind = p.v("kind")[0] as usize;
    let coded = p.v("codec")[0] as usize;
    let skip: Vec<&str> = {
        let mut v: Vec<&str> = vec![];
        if g.find.is_empty() && !g.modified {
            match kind {
                0 => v.extend(["image_format", "exr_compression", "exr_float"]),
                1 | 3 => v.extend(["container", "codec", "bitrate_mbps", "quality", "all_intra", "gop_secs", "b_frames", "faststart", "rate_control", "profile", "level", "pixel_aspect", "best_quality", "parallel", "two_passes"]),
                _ => v.extend(["image_format", "codec", "size", "fit", "rate", "bitrate_mbps", "quality"]),
            }
            if kind == 0 && coded != 0 {
                v.extend(["profile", "level"]);
            }
            // (VC-3 from 14 on: MXF alone)
            if kind != 0 || coded < 14 {
                v.push("mxf_pattern");
            }
            // (JPEG 2000 and HTJ2K, 19 and 20 of the codecs, 11 and 12 of the pictures)
            if !(kind == 0 && coded >= 19 || matches!(kind, 1 | 3) && p.v("image_format")[0] as usize >= 11) {
                v.push("j2k_bits");
            }
            // (a DCP's own rows where the package is one; the rows that it decides where it is)
            let package = if kind == 0 { p.v("package")[0] as usize } else { 0 };
            if package != 1 {
                v.extend(["dcp_standard", "dcp_format", "reel_minutes", "subtitle_font", "encrypt"]);
            }
            if !matches!(package, 1 | 2) {
                v.extend(["content_kind", "base_package"]);
            }
            if package < 3 {
                v.extend(["master_package", "store_provider", "store_title", "store_textless"]);
            }
            if kind != 0 {
                v.push("package");
            }
            if kind != 0 || package != 0 {
                v.extend(["credentials", "credentials_name"]);
            } else if p.v("credentials")[0] == 0.0 {
                v.push("credentials_name");
            }
            if kind == 0 && coded >= 4 {
                v.extend(["bitrate_mbps", "quality", "all_intra", "gop_secs", "b_frames", "rate_control", "best_quality", "two_passes"]);
            }
            // dynamic HDR metadata is carried by movies of H.265 (`pn_model::schemas_job::CODECS`), its file when it comes from one
            if kind != 0 || !(1..=3).contains(&coded) {
                v.extend(["dynamic_hdr", "dynamic_hdr_file"]);
            } else if p.v("dynamic_hdr")[0] as usize != 2 {
                v.push("dynamic_hdr_file");
            }
        }
        v
    };
    g.group(ui, s, p, "file", Head::new("job/file"), &skip, |g, ui, s, _| job_facts(g, ui, s, &j));
    for (group, tab, closed) in [("video", Tab::Video, false), ("color", Tab::Video, true), ("audio", Tab::Audio, false), ("burn", Tab::Video, true), ("advanced", Tab::Video, true)] {
        let sound = kind == 2 && tab == Tab::Video && group != "video";
        if g.on(tab) && !(sound && g.find.is_empty()) {
            let k = format!("job/{group}");
            let h = Head::new(&k);
            g.group(ui, s, p, group, if closed { h.closed() } else { h }, &skip, |_, _, _, _| {});
        }
    }
    p.flush(ui, s);
}
fn job_facts(g: &mut Grid, ui: &mut Ui, s: &mut Session, j: &RenderJob) {
    let q = pn_engine::job::sequence(&s.f.p, j).cloned();
    if let Some(q) = &q {
        g.fact(ui, "timeline", tr("item.job_timeline").text, &q.name);
        if let Ok((a, b)) = pn_engine::job::range(j, q) {
            let tc = |f: i64| q.rate.timecode(f + q.rate.to_frame(q.start_tc), q.drop_frame);
            g.fact(ui, "range_of", tr("item.job_range").text, &format!("{} – {}", tc(a), tc(b)));
        }
    }
    g.fact(ui, "preset", tr("item.job_preset").text, &j.preset);
}

// ------------------------------------------------------------------ library
fn library(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    let Some(o) = objs.first() else { return };
    let resolved = if let Obj::Preset(x) = o { Some(crate::browser::apply::resolve(x)) } else { None };
    match o {
        Obj::Lut(f) => {
            let lib = s.app.engine.looks.library_seen(&s.f.p);
            let known = lib.as_ref().and_then(|l| l.files.iter().find(|x| *x.path == **f));
            let name = |k: &'static str| tr(k).text.to_string();
            let mut rows = vec![("name".to_string(), name("item.file"), crate::browser::colour::lut_name(f))];
            // a file has these rows before it was read
            if known.is_some() || !f.starts_with("builtin:") {
                let or = |v: Option<String>| v.filter(|v| !v.is_empty()).unwrap_or("—".into());
                rows.push(("title".into(), name("item.lut_title"), or(known.map(|x| x.title.clone()))));
                rows.push(("size".into(), name("item.size"), or(known.map(|x| x.size_text()))));
                rows.push(("input".into(), name("item.lut_input"), or(known.and_then(|x| pn_color::input_space(x.input)).map(|s| crate::said::space(s).to_string()))));
            }
            rows.push(("path".into(), name("item.path"), if f.starts_with("builtin:") { name("item.look_space") } else { f.to_string() }));
            owned(g, ui, "look/file", tr("item.file").text, false, &rows);
            // the strength it is applied with
            if !g.modified && g.hit(tr("item.look_mix").text) {
                const D: ParamDesc = ParamDesc::float("mix", "").range(0.0, 100.0).def(100.0);
                let d = ParamDesc { name: tr("item.look_mix").text, unit: "%", decimals: Some(0), ..D };
                let mut v = pn_engine::library::shelf().mix(f) * 100.0;
                let was = v;
                let r = ui.alloc_fill(dim::ROW);
                let mut c = labelled(ui, r, d.name);
                let n = c.cut_r(44.0);
                crate::browser::pool::card_slider(ui, rect(c.x, c.y, c.w - 6.0, c.h).mid_strip(dim::CTL), &d, &mut v);
                ui.draw.text_in(n, &format!("{v:.0} %"), N11, ui.theme.text_2, Align::Right);
                if v != was {
                    crate::verbs::media::set_mix(s, ui, f, v / 100.0);
                }
            }
            g.buttons(ui, &["object.open"]);
        }
        Obj::Preset(x) => {
            let (base, values) = resolved.clone().unwrap_or_default();
            let (k, id) = base.split_once(':').unwrap_or(("", &base));
            let sch = match k {
                "afx" => schemas::audio_fx(id),
                "fx" => fx_schema(id),
                "transition" => schemas::transition(id),
                "generator" => schemas::generator(id),
                "title" => Some(schemas::title()),
                _ => None,
            };
            if let Some(sc) = sch {
                let names: Vec<&str> = sc.defs.iter().map(crate::params::param_name).collect();
                let mut rows = vec![
                    ("category".to_string(), tr("item.category").text.to_string(), fx::category(sc.category)),
                    ("parameters".into(), tr("item.parameters").text.into(), names.join(", ")),
                ];
                // a stack: its effects, in their order
                let shelf = pn_engine::library::shelf();
                if let Some(o) = shelf.own(x).filter(|o| !o.parts.is_empty()) {
                    let l: Vec<String> = o.parts.iter().map(|p| crate::objects::preset_name(&format!("{k}:{}", p.base))).collect();
                    rows.push(("effects".into(), tr("fx.title").text.into(), l.join(", ")));
                }
                // what one's own preset has that is not as delivered
                for (k, v) in &values {
                    let d = sc.defs.iter().find(|d| d.id == k);
                    let keyed = |v: &serde_json::Value| v.get("keys").and_then(|k| k.as_array()).map(|a| a.len());
                    let text = match keyed(v).or_else(|| v.get("axes")?.as_array().map(|a| a.iter().filter_map(keyed).sum())) {
                        Some(n) => format!("◆ {n}"),
                        None => v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()),
                    };
                    rows.push((k.clone(), d.map_or(k.clone(), |d| crate::params::param_name(d).to_string()), text));
                }
                owned(g, ui, "preset/about", preset_name(x).as_str(), false, &rows);
                g.buttons(ui, &["object.open"]);
            }
        }
        _ => {}
    }
    let _ = s;
}
/// Width of the label column, for panels that line up with the Inspector.
pub fn label_width(r: Rect) -> f32 {
    columns(r).0.w
}
/// Number of media items that use a bin (helper of the browser).
pub fn in_bin(p: &Project, b: ObjId) -> usize {
    p.media.values().filter(|m| m.bin == b).count()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn padding_is_told_in_words() {
        crate::strings::register();
        assert_eq!(priming("decoder 529, encoder 576 and 1105"), "1105 samples before and 576 behind, taken off");
        assert!(priming("decoder 529, encoder unknown").starts_with("529 samples of the decoder taken off; what the encoder added is not in the file"));
        assert_eq!(priming("else"), "else");
    }
    #[test]
    fn who_reads_a_file_is_told_in_words() {
        crate::strings::register();
        assert_eq!((reader("AVFoundation"), reader("Acme Raw (a media extension)")), ("macOS".to_string(), "Acme Raw (media extension)".to_string()));
    }
    /// Who decodes and develops a movie of a sensor is said as this Mac has it; of what has no RAW nothing is said.
    #[test]
    fn who_decodes_and_develops_a_file_is_told_in_words() {
        crate::strings::register();
        let item = |codec: &str, fourcc: &str, raw: bool| MediaItem { info: MediaInfo { video: vec![VideoStream { codec: codec.into(), fourcc: fourcc.into(), raw, ..Default::default() }], ..Default::default() }, ..Default::default() };
        let raw = item("prores_raw", "aprn", true);
        let said = match pn_media::processor_of_codec("aprn") {
            ("extension", name) => format!("{name} (media extension)"),
            ("system", _) => "macOS".into(),
            _ => "None on this Mac".into(),
        };
        assert_eq!((processor(&raw), processor(&item("prores_422_hq", "apch", false))), (said, String::new()));
        let d = pn_media::decoder_extension("prores_raw", "aprn").map_or(String::new(), |n| format!("{n} (media extension)"));
        assert_eq!((decoder(&raw), decoder(&item("h264", "avc1", false))), (d, String::new()));
    }
}
