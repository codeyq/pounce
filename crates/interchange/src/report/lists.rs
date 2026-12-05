//! What the lists say.
use super::{Ale, Table, col, num};
use crate::clock::Clock;
use crate::labels;
use pn_base::*;
use pn_model::*;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Lists that can be made, with what they say.
pub const LISTS: &[(&str, &str, &str)] = &[
    ("events", "Edit index: every event of a timeline with source and record timecode, speed, transition, effects", "剪辑表"),
    ("shots", "Shot list: the pictures that are seen, in order, with their recordings, cameras and a still", "镜头表"),
    ("markers", "Markers of the timeline and of its clips", "标记表"),
    ("comments", "Comments with their answers", "批注表"),
    ("media", "Media of the project with what cameras and people wrote about them", "媒体表"),
    ("effects", "Effects, transitions, speed changes and grades, clip by clip", "效果表"),
    ("music", "Music cue sheet: title, composer, publisher, start, duration, use", "音乐清单"),
    ("captions", "Captions with their times", "字幕表"),
    ("vfx", "Count sheet of VFX pulls: every shot with its plate, handles, slate, the frames of the cut, version, and a still", "VFX 抽片清单"),
    ("flashes", "Flashes and patterns that may harm viewers with photosensitive epilepsy (ITU-R BT.1702-3), with a still", "光敏风险表"),
];
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Folders of files too, not only their names.
    pub paths: bool,
    /// Sound that counts as music: these tracks. Empty: tracks whose name says so, and media with the keyword "music".
    pub music: Vec<Id>,
    /// Only events of these tracks; empty = all picture and sound tracks.
    pub tracks: Vec<Id>,
    /// Rows for gaps between picture clips.
    pub gaps: bool,
}
fn label(l: LabelColor) -> String {
    if l == LabelColor::None { String::new() } else { labels::id(l).into() }
}
fn file(m: &MediaItem, paths: bool) -> String {
    if paths { m.path.clone() } else { file_name(&m.path).to_string() }
}
fn secs(t: Time) -> String {
    format!("{:.3}", t.secs())
}
fn plain(x: f64) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}
/// Source timecode of a moment of a recording.
pub fn source_tc(m: &MediaItem, t: Time) -> String {
    let r = m.info.tc_rate.or(m.info.video.first().map(|v| v.rate)).unwrap_or_default();
    r.timecode(m.info.start_tc.unwrap_or(0) + r.to_frame(t), m.info.drop_frame)
}
/// The heading of an ALE of a timeline, or of the project.
fn ale(rate: FrameRate, height: u32, sample_rate: u32) -> Option<Ale> {
    Some(Ale { head: crate::table::ale_head(rate, height, sample_rate), rows: vec![] })
}
/// The label of an event in its recording; of what is none of a recording, where it stands.
fn place_of(s: &Sequence, e: &Event, m: Option<&MediaItem>) -> [String; 2] {
    let clock = Clock::of(s);
    match (e.clip, m) {
        (Some(c), Some(m)) => {
            let (a, b) = c.source_range();
            [source_tc(m, a), source_tc(m, b)]
        }
        _ => [e.start, e.start + e.dur].map(|t| clock.label(s.rate.to_frame_round(t))),
    }
}
fn head(p: &Project, s: &Sequence, what: &str) -> Table {
    Table { title: format!("{} · {what}", s.name), about: vec![format!("{} · {} · {}x{} · {} fps", p.name, Clock::of(s).label(0), s.width, s.height, s.rate)], ale: ale(s.rate, s.height, s.sample_rate), ..Default::default() }
}
/// An event of a timeline: a clip, or a gap.
#[derive(Clone, Debug, PartialEq)]
pub struct Event<'a> {
    pub track: &'a Track,
    pub clip: Option<&'a Clip>,
    pub start: Time,
    pub dur: Time,
    /// Continuous with the clip before it.
    pub through: bool,
    /// Shows frames that another event of the timeline shows too.
    pub repeated: bool,
}
/// Clips that go on where the one before them ends: the same recording, the same speed, no transition.
pub fn through(l: &Clip, r: &Clip) -> bool {
    if l.end() != r.start || l.kind != ClipKind::Media || r.kind != ClipKind::Media || l.media != r.media || l.stream != r.stream {
        return false;
    }
    if r.head.as_ref().is_some_and(|h| !h.off) || l.freeze || r.freeze || l.remap.len() > 1 || r.remap.len() > 1 || l.speed != r.speed || l.reverse != r.reverse {
        return false;
    }
    let near = |a: Time, b: Time| (a - b).abs().0 < 64;
    if l.reverse { near(l.src_in, r.source_range().1) } else { near(r.src_in, l.source_range().1) }
}
/// Everything on the tracks, in the order of time; picture above sound.
pub fn events<'a>(s: &'a Sequence, o: &Options) -> Vec<Event<'a>> {
    let mut v = vec![];
    for t in s.video.iter().chain(&s.audio).filter(|t| o.tracks.is_empty() || o.tracks.contains(&t.id)) {
        let mut at = Time::ZERO;
        for (i, c) in t.clips.iter().enumerate() {
            if o.gaps && t.kind == TrackKind::Video && c.start > at {
                v.push(Event { track: t, clip: None, start: at, dur: c.start - at, through: false, repeated: false });
            }
            at = c.end();
            let th = t.adjacent_prev(i).is_some_and(|l| through(l, c));
            v.push(Event { track: t, clip: Some(c), start: c.start, dur: c.dur, through: th, repeated: false });
        }
    }
    // the same frames twice, on tracks of one kind
    let mut spans: HashMap<(TrackKind, Id), Vec<(Time, Time, usize)>> = HashMap::new();
    for (i, e) in v.iter().enumerate() {
        if let Some(c) = e.clip.filter(|c| c.kind == ClipKind::Media) {
            let (a, b) = c.source_range();
            spans.entry((e.track.kind, c.media)).or_default().push((a, b.max(a + Time(1)), i));
        }
    }
    let mut twice: HashSet<usize> = HashSet::new();
    for l in spans.values_mut() {
        l.sort();
        let mut open: Vec<(Time, usize)> = vec![];
        for (a, b, i) in l.iter() {
            open.retain(|o| o.0 > *a);
            for o in &open {
                // a picture and its own sound are not a repetition; neither are two sides of one cut
                twice.extend([o.1, *i]);
            }
            open.push((*b, *i));
        }
    }
    for i in twice {
        v[i].repeated = true;
    }
    let order = |t: &Track| (t.kind != TrackKind::Video) as u8;
    v.sort_by(|x, y| (x.start, order(x.track), x.track.id).cmp(&(y.start, order(y.track), y.track.id)));
    v
}
fn speed(c: &Clip) -> String {
    if c.kind != ClipKind::Media && !c.is_nested() {
        return String::new();
    }
    if c.freeze {
        "freeze".into()
    } else if c.remap.len() > 1 {
        "ramp".into()
    } else {
        format!("{}%", plain(if c.reverse { -c.speed } else { c.speed } * 100.0))
    }
}
fn kind(c: &Clip) -> &'static str {
    match c.kind {
        ClipKind::Media => "media",
        ClipKind::Title => "title",
        ClipKind::Generator => "generator",
        ClipKind::Adjustment => "adjustment",
        ClipKind::Compound => "compound",
        ClipKind::Multicam => "multicam",
        ClipKind::Comp => "composition",
    }
}
fn transition(t: &Option<Transition>, r: FrameRate) -> String {
    t.as_ref().filter(|t| !t.off).map_or(String::new(), |t| format!("{} {}f", schemas::transition(&t.kind).map_or(t.kind.as_str(), |s| s.en), r.to_frame_round(t.dur)))
}
fn effects_of(c: &Clip) -> String {
    let v = c.fx.iter().filter(|e| e.enabled).map(|e| schemas::video_fx(&e.kind).map_or(e.kind.as_str(), |s| s.en));
    let a = c.afx.iter().filter(|e| e.enabled).map(|e| schemas::audio_fx(&e.kind).map_or(e.kind.as_str(), |s| s.en));
    v.chain(a).collect::<Vec<_>>().join(", ")
}
pub fn events_table(p: &Project, s: &Sequence, list: &[Event], o: &Options) -> Table {
    let clock = Clock::of(s);
    let mut t = head(p, s, "Events");
    t.columns = vec![
        num("event", "#", "编号", 4),
        col("track", "Track", "轨道", 5),
        col("id", "Clip", "片段", 9),
        col("name", "Name", "名称", 18),
        col("kind", "Kind", "类型", 8),
        col("media", "File", "文件", 18),
        col("reel", "Reel", "卷号", 8),
        num("src_in", "Source In", "源入点", 11),
        num("src_out", "Source Out", "源出点", 11),
        num("rec_in", "Record In", "录制入点", 11),
        num("rec_out", "Record Out", "录制出点", 11),
        num("frames", "Frames", "帧数", 6),
        num("speed", "Speed", "速度", 7),
        col("transition", "Transition", "转场", 14),
        col("effects", "Effects", "效果", 14),
        col("label", "Label", "标签", 7),
        col("flags", "Remarks", "备注", 12),
        col("note", "Note", "注释", 14),
    ];
    for (i, e) in list.iter().enumerate() {
        let (a, b) = (s.rate.to_frame_round(e.start), s.rate.to_frame_round(e.start + e.dur));
        let c = e.clip;
        let m = c.filter(|c| c.kind == ClipKind::Media).and_then(|c| p.media.get(&c.media));
        let (x, y) = c.map(|c| c.source_range()).unwrap_or_default();
        let mut flags = vec![];
        if c.is_none() {
            flags.push("gap");
        }
        if c.is_some_and(|c| !c.enabled) || e.track.muted {
            flags.push("disabled");
        }
        if m.is_some_and(|m| m.offline) {
            flags.push("offline");
        }
        if e.through {
            flags.push("through");
        }
        if e.repeated {
            flags.push("repeated");
        }
        if let Some(a) = &mut t.ale {
            let [x, y] = place_of(s, e, m.map(|m| &**m));
            a.rows.push([c.map_or("gap".into(), |c| c.name.clone()), s.track_label(e.track.id), x, y]);
        }
        t.rows.push(vec![
            (i + 1).to_string(),
            s.track_label(e.track.id),
            c.map_or(String::new(), |c| format!("clip:{}", c.id)),
            c.map_or(String::new(), |c| c.name.clone()),
            c.map_or("gap", kind).into(),
            m.map_or(String::new(), |m| file(m, o.paths)),
            m.map_or(String::new(), |m| m.field("reel").to_string()),
            m.map_or(String::new(), |m| source_tc(m, x)),
            m.map_or(String::new(), |m| source_tc(m, y)),
            clock.label(a),
            clock.label(b),
            (b - a).to_string(),
            c.map_or(String::new(), speed),
            c.map_or(String::new(), |c| transition(&c.head, s.rate)),
            c.map_or(String::new(), effects_of),
            c.map_or(String::new(), |c| label(c.label)),
            flags.join(", "),
            c.map_or(String::new(), |c| c.note.clone()),
        ]);
    }
    t
}
/// The pictures that are seen, in the order in which they begin.
pub fn shots<'a>(list: Vec<Event<'a>>) -> Vec<Event<'a>> {
    list.into_iter().filter(|e| e.track.kind == TrackKind::Video && !e.track.muted && e.clip.is_some_and(|c| c.enabled && c.kind != ClipKind::Adjustment)).collect()
}
pub fn shots_table(p: &Project, s: &Sequence, list: &[Event], o: &Options) -> Table {
    let clock = Clock::of(s);
    let mut t = head(p, s, "Shots");
    t.columns = vec![
        num("shot", "Shot", "镜号", 5),
        col("name", "Name", "名称", 18),
        col("track", "Track", "轨道", 5),
        num("rec_in", "Record In", "录制入点", 11),
        num("rec_out", "Record Out", "录制出点", 11),
        num("frames", "Frames", "帧数", 6),
        num("seconds", "Seconds", "秒", 8),
        num("src_in", "Source In", "源入点", 11),
        num("src_out", "Source Out", "源出点", 11),
        num("speed", "Speed", "速度", 7),
        col("media", "File", "文件", 18),
        col("reel", "Reel", "卷号", 8),
        col("scene", "Scene", "场", 6),
        col("take", "Take", "次", 6),
        col("camera", "Camera", "摄影机", 12),
        col("lens", "Lens", "镜头", 12),
        col("iso", "ISO", "感光度", 6),
        col("shutter", "Shutter", "快门", 8),
        col("date", "Date", "日期", 12),
        col("size", "Size", "尺寸", 9),
        col("rate", "Rate", "帧率", 7),
        col("codec", "Codec", "编码", 10),
        col("label", "Label", "标签", 7),
        col("note", "Note", "注释", 14),
        col("id", "Clip", "片段", 9),
    ];
    for (i, e) in list.iter().enumerate() {
        let Some(c) = e.clip else { continue };
        let m = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media);
        let v = m.and_then(|m| m.info.video.first());
        let (a, b) = (s.rate.to_frame_round(e.start), s.rate.to_frame_round(e.start + e.dur));
        let (x, y) = c.source_range();
        let field = |k: &str| m.map_or(String::new(), |m| m.field(k).to_string());
        let meta = |k: &str| m.and_then(|m| m.info.meta.get(k)).cloned().unwrap_or_default();
        if let Some(a) = &mut t.ale {
            let [x, y] = place_of(s, e, m.map(|m| &**m));
            a.rows.push([c.name.clone(), s.track_label(e.track.id), x, y]);
        }
        t.rows.push(vec![
            (i + 1).to_string(),
            c.name.clone(),
            s.track_label(e.track.id),
            clock.label(a),
            clock.label(b),
            (b - a).to_string(),
            secs(e.dur),
            m.map_or(String::new(), |m| source_tc(m, x)),
            m.map_or(String::new(), |m| source_tc(m, y)),
            speed(c),
            m.map_or(String::new(), |m| file(m, o.paths)),
            field("reel"),
            field("scene"),
            field("take"),
            field("camera"),
            meta("lens"),
            meta("iso"),
            meta("shutter"),
            meta("date"),
            v.map_or(String::new(), |v| format!("{}x{}", v.width, v.height)),
            v.filter(|_| m.is_some_and(|m| !m.info.is_still())).map_or(String::new(), |v| v.rate.to_string()),
            v.map_or(String::new(), |v| v.codec.clone()),
            label(c.label),
            c.note.clone(),
            format!("clip:{}", c.id),
        ]);
    }
    t
}
/// A marker with its time in the timeline and the clip it is on.
pub struct Mark<'a> {
    pub at: Time,
    pub marker: &'a Marker,
    pub clip: Option<(&'a Track, &'a Clip)>,
}
pub fn marks(s: &Sequence) -> Vec<Mark<'_>> {
    let mut v: Vec<Mark> = s.markers.iter().map(|m| Mark { at: m.t, marker: m, clip: None }).collect();
    for t in s.tracks() {
        for c in &t.clips {
            v.extend(c.markers.iter().map(|m| Mark { at: c.start + m.t - c.key_origin, marker: m, clip: Some((t, c)) }));
        }
    }
    v.sort_by_key(|m| (m.at, m.marker.id));
    v
}
pub fn markers_table(p: &Project, s: &Sequence, list: &[Mark]) -> Table {
    let clock = Clock::of(s);
    let mut t = head(p, s, "Markers");
    t.columns = vec![
        num("n", "#", "编号", 4),
        col("id", "Marker", "标记", 10),
        num("in", "In", "入点", 11),
        num("out", "Out", "出点", 11),
        num("frames", "Frames", "帧数", 6),
        col("name", "Name", "名称", 18),
        col("note", "Note", "备注", 34),
        col("color", "Color", "颜色", 8),
        col("clip", "Clip", "片段", 14),
        col("keywords", "Keywords", "关键词", 14),
    ];
    for (i, m) in list.iter().enumerate() {
        let (a, n) = (s.rate.to_frame_round(m.at), s.rate.to_frame_round(m.marker.dur));
        if let Some(x) = &mut t.ale {
            x.rows.push([m.marker.name.clone(), m.clip.map_or("V1".into(), |(t, _)| s.track_label(t.id)), clock.label(a), clock.label(a + n)]);
        }
        t.rows.push(vec![
            (i + 1).to_string(),
            format!("marker:{}", m.marker.id),
            clock.label(a),
            clock.label(a + n),
            n.to_string(),
            m.marker.name.clone(),
            m.marker.note.clone(),
            label(m.marker.color),
            m.clip.map_or(String::new(), |(t, c)| format!("{} {}", s.track_label(t.id), c.name)),
            m.marker.keywords.join(", "),
        ]);
    }
    t
}
fn day(unix: u64) -> String {
    if unix == 0 { String::new() } else { sys::local_time(unix as i64) }
}
pub fn comments_table(p: &Project, s: &Sequence, list: &[&Comment]) -> Table {
    let clock = Clock::of(s);
    let mut t = Table { ale: None, ..head(p, s, "Comments") };
    t.columns = vec![
        num("n", "#", "编号", 4),
        num("tc", "Timecode", "时间码", 11),
        num("frame", "Frame", "帧", 7),
        col("status", "Status", "状态", 8),
        col("author", "Author", "作者", 10),
        col("text", "Comment", "批注", 40),
        col("replies", "Replies", "回复", 30),
        col("drawn", "Drawn", "图示", 6),
        col("date", "Date", "日期", 16),
        col("id", "Id", "编号", 12),
    ];
    for (i, c) in list.iter().enumerate() {
        let a = s.rate.to_frame(c.t);
        t.rows.push(vec![
            (i + 1).to_string(),
            clock.label(a),
            a.to_string(),
            if c.resolved { "resolved".into() } else { "open".into() },
            c.author.clone(),
            c.text.clone(),
            c.replies.iter().map(|r| if r.author.is_empty() { r.text.clone() } else { format!("{}: {}", r.author, r.text) }).collect::<Vec<_>>().join("\n"),
            if c.shapes.is_empty() { String::new() } else { c.shapes.len().to_string() },
            day(c.at),
            c.uid.clone(),
        ]);
    }
    t
}
pub fn media_table(p: &Project, only: Option<&HashSet<Id>>, o: &Options) -> Table {
    let used = pn_model::use_counts(p);
    let trash = p.trashed_bins();
    let mut own: Vec<&String> = p.media.values().flat_map(|m| m.fields.keys()).filter(|k| !["scene", "shot", "take", "camera", "reel"].contains(&k.as_str())).collect();
    own.sort();
    own.dedup();
    let mut t = Table { title: format!("{} · Media", p.name), about: vec![], ale: ale(p.default_rate, p.default_h, p.default_sample_rate), ..Default::default() };
    t.columns = vec![
        col("id", "Item", "素材", 9),
        col("name", "Name", "名称", 18),
        col("file", "File", "文件", 18),
        col("bin", "Bin", "素材箱", 10),
        num("duration", "Seconds", "秒", 8),
        num("start", "Start", "起始时间码", 11),
        col("reel", "Reel", "卷号", 8),
        col("scene", "Scene", "场", 6),
        col("shot", "Shot", "镜", 6),
        col("take", "Take", "次", 6),
        col("camera", "Camera", "摄影机", 12),
        col("size", "Size", "尺寸", 9),
        col("rate", "Rate", "帧率", 7),
        col("codec", "Codec", "编码", 10),
        col("space", "Colour", "色彩空间", 12),
        col("sound", "Sound", "声音", 10),
        num("rating", "Rating", "评分", 5),
        col("good", "Good", "可用", 5),
        col("label", "Label", "标签", 7),
        col("keywords", "Keywords", "关键词", 14),
        num("used", "Used", "使用", 5),
        col("offline", "Missing", "缺失", 6),
        col("notes", "Notes", "备注", 16),
        col("own", "Fields", "字段", 14),
    ];
    let mut list: Vec<&MediaItem> = p.media.values().map(|m| &**m).filter(|m| !trash.contains(&m.bin) && only.is_none_or(|o| o.contains(&m.id))).collect();
    list.sort_by(|a, b| (&a.name, a.id).cmp(&(&b.name, b.id)));
    for m in list {
        let v = m.info.video.first();
        if let Some(x) = &mut t.ale {
            let channels: u32 = m.info.audio.iter().map(|a| a.channels.max(1)).sum();
            let tracks = v.map_or(String::new(), |_| "V".into()) + &(1..=channels.min(64)).map(|n| format!("A{n}")).collect::<String>();
            x.rows.push([m.name.clone(), tracks, source_tc(m, Time::ZERO), source_tc(m, m.info.duration)]);
        }
        t.rows.push(vec![
            format!("media:{}", m.id),
            m.name.clone(),
            file(m, o.paths),
            p.bins.iter().find(|b| b.id == m.bin).map_or(String::new(), |b| b.name.clone()),
            secs(m.info.duration),
            m.info.start_tc.map_or(String::new(), |_| source_tc(m, Time::ZERO)),
            m.field("reel").into(),
            m.field("scene").into(),
            m.field("shot").into(),
            m.field("take").into(),
            m.field("camera").into(),
            v.map_or(String::new(), |v| format!("{}x{}", v.width, v.height)),
            v.filter(|_| !m.info.is_still()).map_or(String::new(), |v| v.rate.to_string()),
            v.map(|v| v.codec.clone()).or(m.info.audio.first().map(|a| a.codec.clone())).unwrap_or_default(),
            if v.is_some() { m.color_space().into() } else { String::new() },
            m.info.audio.iter().map(|a| format!("{} ch {}", a.channels, a.sample_rate)).collect::<Vec<_>>().join(", "),
            m.rating.to_string(),
            if m.good { "yes".into() } else { String::new() },
            label(m.label),
            m.keywords.join(", "),
            used.get(&m.id).copied().unwrap_or(0).to_string(),
            if m.offline { "missing".into() } else { String::new() },
            m.notes.clone(),
            own.iter().filter_map(|k| m.fields.get(*k).map(|v| format!("{k}={v}"))).collect::<Vec<_>>().join(", "),
        ]);
    }
    t
}
fn values(s: &ParamSet, d: Option<&'static ParamSchema>) -> String {
    let Some(d) = d else { return String::new() };
    s.iter()
        .filter_map(|v| {
            let def = d.def(&v.id)?;
            if v.keys.as_ref().is_some_and(|k| !k.is_empty()) {
                return Some(format!("{} animated", def.en));
            }
            let x = match &v.text {
                Some(t) => file_name(t).to_string(),
                None => value_json(def, &v.v).to_string().replace('"', ""),
            };
            Some(format!("{} {x}{}", def.en, if def.unit.is_empty() { String::new() } else { format!(" {}", def.unit) }))
        })
        .collect::<Vec<_>>()
        .join(", ")
}
pub fn effects_table(p: &Project, s: &Sequence) -> Table {
    let clock = Clock::of(s);
    let mut t = Table { ale: None, ..head(p, s, "Effects") };
    t.columns = vec![
        num("n", "#", "编号", 4),
        num("in", "Record In", "录制入点", 11),
        num("out", "Record Out", "录制出点", 11),
        col("track", "Track", "轨道", 5),
        col("clip", "Clip", "片段", 18),
        col("what", "What", "项目", 10),
        col("name", "Name", "名称", 16),
        col("values", "Values", "参数", 44),
        col("on", "State", "状态", 6),
    ];
    let mut rows: Vec<(Time, Vec<String>)> = vec![];
    for tr in s.video.iter().chain(&s.audio) {
        for c in &tr.clips {
            let mut add = |at: Time, end: Time, what: &str, name: &str, vals: String, on: bool| {
                let l = |t: Time| clock.label(s.rate.to_frame_round(t));
                rows.push((at, vec![String::new(), l(at), l(end), s.track_label(tr.id), c.name.clone(), what.into(), name.into(), vals, if on { String::new() } else { "off".into() }]));
            };
            for (x, at, head) in [(&c.head, c.start, true), (&c.tail, c.end(), false)] {
                if let Some(x) = x {
                    let before = if head { x.dur.mul_f64(x.align as f64) } else { x.dur };
                    let d = schemas::transition(&x.kind);
                    add(at - before, at - before + x.dur, "transition", d.map_or(x.kind.as_str(), |d| d.en), values(&x.params, d), !x.off);
                }
            }
            if !matches!(speed(c).as_str(), "" | "100%") {
                add(c.start, c.end(), "speed", &speed(c), String::new(), true);
            }
            for e in &c.fx {
                let d = schemas::video_fx(&e.kind);
                add(c.start, c.end(), "effect", d.map_or(e.kind.as_str(), |d| d.en), values(&e.params, d), e.enabled);
            }
            for e in &c.afx {
                let d = schemas::audio_fx(&e.kind);
                add(c.start, c.end(), "sound effect", d.map_or(e.kind.as_str(), |d| d.en), values(&e.params, d), e.enabled);
            }
            let v = values(&c.video, Some(schemas::clip_video()));
            if !v.is_empty() {
                add(c.start, c.end(), "transform", "", v, true);
            }
            if let Some(st) = &c.stabilization {
                add(c.start, c.end(), "stabilised", "", format!("smooth {} s, largest zoom {}", plain(st.smooth), plain(st.max_zoom)), true);
            }
            if let Some(g) = &c.grade {
                let on: Vec<u64> = pn_model::edit::compound::on(g).map(|n| n.id).collect();
                for (i, n) in g.nodes.iter().enumerate() {
                    let mut v = values(&n.params, Some(n.schema()));
                    for (have, what) in [(!n.lut.is_empty(), format!("LUT {}", file_name(&n.lut))), (!n.windows.is_empty(), format!("{} windows", n.windows.len())), (n.curves != Curves::default(), "curves".to_string())] {
                        if have {
                            v = if v.is_empty() { what } else { format!("{v}, {what}") };
                        }
                    }
                    if !v.is_empty() {
                        let name = if n.label.is_empty() { format!("node {}", i + 1) } else { n.label.clone() };
                        add(c.start, c.end(), "grade", &name, v, on.contains(&n.id));
                    }
                }
            }
        }
    }
    rows.sort_by_key(|r| r.0);
    t.rows = rows.into_iter().enumerate().map(|(i, (_, mut r))| {
        r[0] = (i + 1).to_string();
        r
    }).collect();
    t
}
/// Does this track carry music?
fn musical(t: &Track) -> bool {
    let n = t.name.to_lowercase();
    ["music", "score", "音乐", "配乐", "bgm", "mx"].iter().any(|w| n.contains(w))
}
/// Music as it is heard: cuts of one recording that follow each other on a track are one cue.
pub fn music_table(p: &Project, s: &Sequence, o: &Options) -> Table {
    let clock = Clock::of(s);
    let mut t = Table { ale: None, ..head(p, s, "Music cue sheet") };
    t.columns = vec![
        num("cue", "Cue", "序号", 4),
        col("title", "Title", "曲名", 20),
        col("composer", "Composer", "作曲", 16),
        col("artist", "Artist", "演唱/演奏", 14),
        col("publisher", "Publisher", "出版", 14),
        col("label", "Label", "厂牌", 12),
        col("code", "ISRC", "ISRC", 12),
        num("in", "In", "入点", 11),
        num("out", "Out", "出点", 11),
        num("duration", "Duration", "时长", 8),
        col("use", "Use", "用途", 12),
        col("track", "Track", "轨道", 5),
        col("file", "File", "文件", 16),
    ];
    let solo = s.audio.iter().any(|t| t.solo);
    let mut cues: Vec<(Time, Time, &Track, &MediaItem)> = vec![];
    for tr in s.audio.iter().filter(|t| !t.muted && (!solo || t.solo)) {
        let whole = if o.music.is_empty() { musical(tr) } else { o.music.contains(&tr.id) };
        let mut last: Option<usize> = None;
        for c in tr.clips.iter().filter(|c| c.enabled && c.kind == ClipKind::Media) {
            let Some(m) = p.media.get(&c.media) else { continue };
            let word = |w: &str| m.keywords.iter().any(|k| k.eq_ignore_ascii_case(w) || k == "音乐");
            if !whole && !(o.music.is_empty() && word("music")) {
                last = None;
                continue;
            }
            match last {
                Some(i) if cues[i].3.id == m.id && c.start - cues[i].1 <= s.rate.frame_dur() => cues[i].1 = c.end(),
                _ => {
                    cues.push((c.start, c.end(), tr, m));
                    last = Some(cues.len() - 1);
                }
            }
        }
    }
    cues.sort_by_key(|c| (c.0, c.2.id));
    // both channels of one recording on two tracks are one cue
    cues.dedup_by(|b, a| a.3.id == b.3.id && a.0 == b.0 && a.1 == b.1);
    for (i, (a, b, tr, m)) in cues.iter().enumerate() {
        let f = |k: &str| m.field(k).to_string();
        let title = Some(f("title")).filter(|t| !t.is_empty()).unwrap_or_else(|| m.name.clone());
        let d = (*b - *a).secs();
        t.rows.push(vec![
            (i + 1).to_string(),
            title,
            f("composer"),
            f("artist"),
            f("publisher"),
            f("label"),
            f("isrc"),
            clock.label(s.rate.to_frame_round(*a)),
            clock.label(s.rate.to_frame_round(*b)),
            format!("{}:{:02}", (d as i64) / 60, (d.round() as i64) % 60),
            f("use"),
            s.track_label(tr.id),
            file(m, o.paths),
        ]);
    }
    t
}
pub fn captions_table(p: &Project, s: &Sequence) -> Table {
    let clock = Clock::of(s);
    let mut t = Table { ale: None, ..head(p, s, "Captions") };
    t.columns = vec![num("n", "#", "编号", 4), col("track", "Track", "轨道", 5), num("in", "In", "入点", 11), num("out", "Out", "出点", 11), num("seconds", "Seconds", "秒", 7), num("cps", "Letters/s", "字/秒", 7), col("text", "Text", "文字", 50)];
    for tr in &s.subs {
        for c in &tr.clips {
            let text = c.gen_params.text("text");
            let n = text.chars().filter(|c| !c.is_whitespace()).count();
            let l = |x: Time| clock.label(s.rate.to_frame_round(x));
            t.rows.push(vec![(t.rows.len() + 1).to_string(), s.track_label(tr.id), l(c.start), l(c.end()), secs(c.dur), plain(n as f64 / c.dur.secs().max(1e-3)), text.into()]);
        }
    }
    t
}
/// How often each reel is used, for pulls.
pub fn reels(p: &Project, s: &Sequence) -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    for c in s.tracks().flat_map(|t| &t.clips).filter(|c| c.kind == ClipKind::Media) {
        if let Some(x) = p.media.get(&c.media) {
            *m.entry(x.field("reel").to_string()).or_default() += 1;
        }
    }
    m
}
