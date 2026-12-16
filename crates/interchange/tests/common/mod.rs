//! Random timelines, and comparison of timelines without regard to ids.
#![allow(dead_code)]
use pn_base::*;
use pn_interchange::*;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

/// splitmix64
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// 0..n
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    /// a..=b
    pub fn range(&mut self, a: i64, b: i64) -> i64 {
        a + (self.next() % (b - a + 1) as u64) as i64
    }
    pub fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
    pub fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len())]
    }
    pub fn f(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * (self.next() % 10_001) as f32 / 10_000.0
    }
}
pub const RATES: [FrameRate; 8] = [
    FrameRate::new(24000, 1001),
    FrameRate::new(24, 1),
    FrameRate::new(25, 1),
    FrameRate::new(30000, 1001),
    FrameRate::new(30, 1),
    FrameRate::new(50, 1),
    FrameRate::new(60000, 1001),
    FrameRate::new(60, 1),
];
/// What the generator may use.
#[derive(Copy, Clone, Debug, Default)]
pub struct Can {
    pub audio: bool,
    pub gaps: bool,
    pub dissolves: bool,
    /// Transitions placed anywhere on the cut, and from or to nothing.
    pub free_transitions: bool,
    /// Other transitions than dissolves.
    pub kinds: bool,
    pub speed: bool,
    pub any_speed: bool,
    pub reverse: bool,
    pub freeze: bool,
    pub ramps: bool,
    pub disabled: bool,
    /// Comments, fields of media, subclips.
    pub records: bool,
    pub markers: bool,
    pub clip_markers: bool,
    pub chapters: bool,
    pub clip_notes: bool,
    /// Disabled parameters and keyframes.
    pub switched_off: bool,
    pub labels: bool,
    pub titles: bool,
    pub nested: bool,
    pub multicam: bool,
    pub subtitles: bool,
    pub transform: bool,
    pub keys: bool,
    pub levels: bool,
    pub fades: bool,
    pub grades: bool,
    pub effects: bool,
    pub tracks: bool,
    pub settings: bool,
    /// Sources at rates other than the timeline's, source in points between frames.
    pub mixed_rates: bool,
    pub unlinked: bool,
    /// Enough source around every clip for its transitions.
    pub handles: bool,
}
impl Can {
    pub const ALL: Can = Can {
        audio: true,
        gaps: true,
        dissolves: true,
        free_transitions: true,
        kinds: true,
        speed: true,
        any_speed: true,
        reverse: true,
        freeze: true,
        ramps: true,
        disabled: true,
        records: true,
        markers: true,
        clip_markers: true,
        chapters: true,
        clip_notes: true,
        switched_off: true,
        labels: true,
        titles: true,
        nested: true,
        multicam: true,
        subtitles: true,
        transform: true,
        keys: true,
        levels: true,
        fades: true,
        grades: true,
        effects: true,
        tracks: true,
        settings: true,
        mixed_rates: true,
        unlinked: true,
        handles: false,
    };
}
pub const LABELS: [LabelColor; 6] =
    [LabelColor::None, LabelColor::Orange, LabelColor::Teal, LabelColor::Olive, LabelColor::Chocolate, LabelColor::Violet];
const NAMES: [&str; 6] = ["A001_C002", "采访 01", "B-roll & <more>", "\"quoted\" 'name'", "drone", "é 日本語 😀"];

pub fn media(p: &mut Project, rng: &mut Rng, rate: FrameRate, i: usize) -> Id {
    let video_rate = rate;
    let dur = video_rate.from_frame(20_000);
    let drop = video_rate == FrameRate::new(30000, 1001) && rng.chance(50);
    let video = VideoStream {
        codec: "h264".into(),
        width: 3840,
        height: 2160,
        coded_w: 3840,
        coded_h: 2160,
        par: 1.0,
        rate: video_rate,
        frames: 20_000,
        duration: dur,
        bit_depth: 10,
        chroma: 422,
        ..Default::default()
    };
    let audio = AudioStream { codec: "pcm".into(), sample_rate: 48000, channels: 2, bit_depth: 24, duration: dur, ..Default::default() };
    let tc = rng.chance(70).then(|| video_rate.nominal() * 3600 * rng.range(1, 5) + rng.range(0, 500));
    let info = MediaInfo {
        container: "mov".into(),
        duration: dur,
        video: vec![video],
        audio: vec![audio],
        start_tc: tc,
        tc_rate: tc.map(|_| video_rate),
        drop_frame: drop && tc.is_some(),
        reel: format!("R{i:03}"),
        ..Default::default()
    };
    let name = format!("clip {i:02} {}.mov", ["é", "中", "x"][i % 3]);
    p.add_media(MediaItem {
        name: name.clone(),
        path: format!("/Volumes/Media & Co/day 1/{name}"),
        info,
        offline: true,
        ..Default::default()
    })
}
fn speed(rng: &mut Rng, can: Can) -> f64 {
    if can.any_speed && rng.chance(30) {
        rng.pick(&[0.973, 1.234_567_8, 1001.0 / 1000.0, 0.07])
    } else {
        rng.pick(&[2.0, 0.5, 1.5, 0.25, 4.0, 1.0 / 3.0, 25.0 / 24.0])
    }
}
fn text(rng: &mut Rng) -> String {
    rng.pick(&["", "note", "第 2 条 & more", "line one\nline two"]).into()
}

/// A project with one timeline, its id returned.
pub fn project(rng: &mut Rng, can: Can) -> (Project, Id) {
    let mut p = Project { name: "test".into(), uuid: "0".into(), ..Default::default() };
    let rate = rng.pick(&RATES);
    p.default_rate = rate;
    (p.default_w, p.default_h) = (1920, 1080);
    let medias: Vec<Id> = (0..4)
        .map(|i| {
            let r = if can.mixed_rates && rng.chance(40) { rng.pick(&RATES) } else { rate };
            media(&mut p, rng, r, i)
        })
        .collect();
    let id = timeline(&mut p, rng, can, rate, &medias, 0);
    if can.records {
        for m in &medias {
            let m = p.media_mut(*m).unwrap();
            m.good = rng.chance(30);
            if rng.chance(40) {
                m.fields.insert("scene".into(), "12".into());
            }
            if rng.chance(20) {
                m.limit = Some([Time::ZERO, m.info.duration]);
            }
        }
        if rng.chance(40) {
            let n = p.sequences[&id].frame_count().max(1);
            let c = Comment { uid: "c1".into(), t: rate.from_frame(rng.range(0, n)), text: text(rng), author: "A".into(), shapes: vec![Drawing { points: vec![[0.5, 0.5]], ..Default::default() }], ..Default::default() };
            p.seq_mut(id).unwrap().comments.push(c);
        }
    }
    (p, id)
}
fn timeline(p: &mut Project, rng: &mut Rng, can: Can, rate: FrameRate, medias: &[Id], depth: usize) -> Id {
    let drop = can.settings && rate.is_ntsc() && rate.nominal() % 30 == 0 && rng.chance(50);
    let mut s = Sequence {
        name: format!("Timeline {depth} {}", rng.pick(&NAMES)),
        rate,
        width: 1920,
        height: 1080,
        drop_frame: drop,
        ..Default::default()
    };
    if can.settings {
        s.start_tc = rate.from_frame(rng.pick(&[0, rate.nominal() * 3600, 12_345]));
        s.sample_rate = rng.pick(&[48_000, 96_000]);
        s.mark_in = rng.chance(30).then(|| rate.from_frame(10));
    }
    let (nv, na) = (rng.range(1, 3) as usize, if can.audio { rng.range(1, 3) as usize } else { 0 });
    let mut video: Vec<Vec<Clip>> = vec![vec![]; nv];
    let mut audio: Vec<Vec<Clip>> = vec![vec![]; na];
    for v in 0..nv {
        let mut at = 0i64;
        for _ in 0..rng.range(1, 6) {
            if can.gaps && rng.chance(30) {
                at += rng.range(1, 40);
            }
            let frames = rng.range(12, 120);
            let mut c = clip(p, rng, can, rate, medias, depth, at, frames);
            c.id = p.new_id();
            // sound of the same source on the audio track of the same index, when there is room
            if v < na && c.has_source() && rng.chance(70) && audio[v].last().is_none_or(|l| l.end() <= c.start) {
                let mut a = Clip {
                    video: ParamSet::default(),
                    fx: vec![],
                    grade: None,
                    id: p.new_id(),
                    gen_params: ParamSet::default(),
                    markers: vec![],
                    note: String::new(),
                    fade_in: Time::ZERO,
                    fade_out: Time::ZERO,
                    ..c.clone()
                };
                levels(rng, can, &mut a);
                fades(rng, can, &mut a, rate);
                if !can.unlinked || rng.chance(80) {
                    c.link = p.new_id();
                    a.link = c.link;
                }
                audio[v].push(a);
            }
            at += frames;
            video[v].push(c);
        }
        joins(rng, can, rate, &mut video[v], false);
    }
    for a in &mut audio {
        joins(rng, can, rate, a, true);
    }
    s.video = video.into_iter().enumerate().map(|(i, clips)| track(p, rng, can, TrackKind::Video, i, clips)).collect();
    s.audio = audio.into_iter().enumerate().map(|(i, clips)| track(p, rng, can, TrackKind::Audio, i, clips)).collect();
    if can.subtitles && depth == 0 {
        let mut clips = vec![];
        let mut at = 0;
        for i in 0..rng.range(1, 5) {
            at += rng.range(0, 30);
            let frames = rng.range(20, 60);
            let mut c = Clip {
                id: p.new_id(),
                kind: ClipKind::Title,
                name: format!("sub {i}"),
                start: rate.from_frame(at),
                dur: rate.from_frame(at + frames) - rate.from_frame(at),
                ..Default::default()
            };
            c.gen_params.set_text("text", rng.pick(&["Hello", "两行\n字幕", "a < b & c"]));
            at += frames;
            clips.push(c);
        }
        s.subs = vec![track(p, rng, can, TrackKind::Subtitle, 0, clips)];
    }
    if can.markers {
        for i in 0..rng.range(0, 4) {
            s.markers.push(Marker {
                comment: String::new(),
                shapes: vec![],
                id: p.new_id(),
                t: rate.from_frame(i * 37),
                dur: rate.from_frame(if rng.chance(40) { 25 } else { 0 }),
                name: format!("mark {i}"),
                note: text(rng).replace('\n', " "),
                color: if can.labels { rng.pick(&LABELS) } else { LabelColor::Blue },
                off: false,
                keywords: if can.records && rng.chance(30) { vec!["take".into(), "laugh".into()] } else { vec![] },
                // (where a format holds it, its name is the title)
                chapter: if can.chapters && rng.chance(40) { Some(Box::new(Chapter { title: if can.records { text(rng).trim().replace('\n', " ") } else { String::new() }, thumb: rate.from_frame(rng.range(0, 20)) })) } else { None },
                cue: None,
                others: None,
            });
        }
    }
    p.add_sequence(s)
}
fn track(p: &mut Project, rng: &mut Rng, can: Can, kind: TrackKind, i: usize, clips: Vec<Clip>) -> TrackRef {
    let letter = ["V", "A", "S"][kind as usize];
    let mut t = Track {
        id: p.new_id(),
        kind,
        name: format!("{letter}{}", i + 1),
        clips: clips.into_iter().map(Arc::new).collect(),
        ..Default::default()
    };
    if can.tracks {
        if rng.chance(40) {
            t.name = rng.pick(&NAMES).into();
        }
        t.muted = rng.chance(20);
        t.locked = rng.chance(20);
        t.label = rng.pick(&LABELS);
        if kind == TrackKind::Audio && rng.chance(40) {
            t.audio.set_f(schemas::track_audio(), "volume", -3.5).unwrap();
        }
    }
    Arc::new(t)
}
fn clip(p: &mut Project, rng: &mut Rng, can: Can, rate: FrameRate, medias: &[Id], depth: usize, at: i64, frames: i64) -> Clip {
    let start = rate.from_frame(at);
    let mut c = Clip { start, dur: rate.from_frame(at + frames) - start, name: rng.pick(&NAMES).into(), ..Default::default() };
    let roll = rng.below(100);
    if can.titles && roll < 15 {
        c.kind = ClipKind::Title;
        c.gen_params.set_text("text", rng.pick(&["Title", "标题\n第二行", "<b> & \"x\""]));
        c.gen_params.set_f(schemas::title(), "size", rng.pick(&[48.0, 96.0, 60.5])).unwrap();
        c.gen_params.set_f(schemas::title(), "italic", rng.below(2) as f32).unwrap();
    } else if can.nested && roll < 25 && depth == 0 {
        let inner = Can { subtitles: false, nested: false, multicam: false, ..can };
        (c.kind, c.sequence) = (ClipKind::Compound, timeline(p, rng, inner, rate, medias, depth + 1));
        c.src_in = rate.from_frame(rng.range(0, 10));
    } else if can.multicam && roll < 30 && depth == 0 {
        let inner = Can { subtitles: false, nested: false, multicam: false, titles: false, ..can };
        let id = timeline(p, rng, inner, rate, medias, depth + 1);
        p.seq_mut(id).unwrap().multicam = true;
        (c.kind, c.sequence, c.angle) = (ClipKind::Multicam, id, 0);
    } else {
        c.media = rng.pick(medias);
        let own = p.media[&c.media].info.video[0].rate;
        let grid = if can.mixed_rates { rng.pick(&[own, rate]) } else { rate };
        c.src_in = grid.from_frame(rng.range(if can.handles { 400 } else { 0 }, 5000));
        if can.freeze && rng.chance(8) {
            c.freeze = true;
        } else if can.ramps && rng.chance(8) {
            let d = c.dur;
            c.remap = vec![
                RemapPoint { t: Time::ZERO, src: c.src_in, interp: Interp::Linear, ..Default::default() },
                RemapPoint { t: d / 2, src: c.src_in + d, interp: Interp::Hold, ..Default::default() },
                RemapPoint { t: d, src: c.src_in + d * 2, interp: Interp::Linear, ..Default::default() },
            ];
        } else {
            if can.speed && rng.chance(25) {
                c.speed = speed(rng, can);
            }
            c.reverse = can.reverse && rng.chance(15);
        }
    }
    c.enabled = !(can.disabled && rng.chance(12));
    if can.labels {
        c.label = rng.pick(&LABELS);
    }
    if can.clip_notes && rng.chance(30) {
        c.note = text(rng);
    }
    if can.clip_markers && rng.chance(30) {
        c.markers.push(Marker {
            comment: String::new(),
            shapes: vec![],
            id: p.new_id(),
            t: rate.from_frame(rng.range(0, 10)),
            dur: rate.from_frame(rng.pick(&[0, 3])),
            name: "clip mark".into(),
            note: text(rng).replace('\n', " "),
            color: LabelColor::Blue,
            off: false,
            keywords: if can.records && rng.chance(30) { vec!["take".into()] } else { vec![] },
            chapter: None,
            cue: None,
            others: None,
        });
    }
    transform(rng, can, &mut c, rate);
    fades(rng, can, &mut c, rate);
    if can.grades && rng.chance(25) {
        let id = p.new_id();
        let mut n = Node { id, label: "base".into(), ..Default::default() };
        n.params.set_f(schemas::node(), "exposure", rng.f(-1.0, 1.0)).unwrap();
        c.grade = Some(Arc::new(Grade { nodes: vec![n], output: id, ..Default::default() }));
    }
    if can.effects && rng.chance(20) {
        c.fx.push(Effect::new(p.new_id(), "some_effect"));
    }
    c
}
fn transform(rng: &mut Rng, can: Can, c: &mut Clip, rate: FrameRate) {
    if !can.transform {
        return;
    }
    let s = schemas::clip_video();
    let v = &mut c.video;
    if rng.chance(40) {
        v.set(s, "position", [rng.f(-500., 500.), rng.f(-300., 300.), 0., 0.], None).unwrap();
    }
    if rng.chance(40) {
        let z = rng.f(0.2, 3.0);
        v.set(s, "zoom", [z, z, 0., 0.], None).unwrap();
    }
    if rng.chance(30) {
        v.set_f(s, "rotation", rng.f(-180., 180.)).unwrap();
    }
    if rng.chance(20) {
        v.set(s, "crop", [rng.f(0., 100.), rng.f(0., 100.), rng.f(0., 50.), rng.f(0., 50.)], None).unwrap();
    }
    if rng.chance(30) {
        v.set_f(s, "opacity", rng.f(0., 99.)).unwrap();
    }
    if rng.chance(15) {
        v.set_f(s, "blend", rng.pick(&[0., 1., 3., 4., 5.])).unwrap();
    }
    if can.keys && rng.chance(30) {
        let k = |f: i64, a: f32, b: f32| Keyframe::vec(rate.from_frame(f), [a, b, 0., 0.]);
        v.set_keys(s, "position", vec![k(0, 0., 0.), k(5, rng.f(-100., 100.), 12.5), k(11, 30., -40.)]).unwrap();
        v.set_keys(s, "opacity", vec![Keyframe::new(rate.from_frame(1), 0.0), Keyframe::new(rate.from_frame(9), rng.f(1., 100.))]).unwrap();
    }
    if can.switched_off {
        let off = rng.pick(&["position", "rotation", "opacity", "blend"]);
        if rng.chance(30) && !v.is_default(off) {
            v.set_off(s, off, true).unwrap();
        }
        if let Some(keys) = v.keys("opacity").filter(|_| rng.chance(30)) {
            let mut keys = keys.to_vec();
            keys[0].off = true;
            v.set_keys(s, "opacity", keys).unwrap();
        }
    }
}
fn levels(rng: &mut Rng, can: Can, c: &mut Clip) {
    if !can.levels {
        return;
    }
    let s = schemas::clip_audio();
    if rng.chance(50) {
        c.audio.set_f(s, "volume", rng.f(-30., 10.)).unwrap();
    }
    if rng.chance(30) {
        c.audio.set_f(s, "pan", rng.f(-100., 100.)).unwrap();
    }
}
fn fades(rng: &mut Rng, can: Can, c: &mut Clip, rate: FrameRate) {
    if can.fades && rng.chance(25) {
        c.fade_in = rate.from_frame(3);
        c.fade_out = rate.from_frame(rng.pick(&[0, 4]));
    }
}
fn kind(rng: &mut Rng, can: Can, audio: bool) -> String {
    match (audio, can.kinds && rng.chance(50)) {
        (true, _) => "audio_fade".into(),
        (false, false) => "cross_dissolve".into(),
        (false, true) => rng.pick(&["wipe", "push", "dip_to_color", "iris", "clock_wipe", "whip_pan", "film_dissolve", "barn_door"]).into(),
    }
}
/// Transitions that stay inside their clips.
fn joins(rng: &mut Rng, can: Can, rate: FrameRate, clips: &mut [Clip], audio: bool) {
    if !can.dissolves {
        return;
    }
    for i in 0..clips.len() {
        let touches = i > 0 && clips[i - 1].end() == clips[i].start;
        // a nested timeline need not be longer than the clip of it
        let nested = can.handles && (clips[i].is_nested() || touches && clips[i - 1].is_nested());
        if nested || !rng.chance(35) || !(touches || can.free_transitions) {
            continue;
        }
        let frames = rng.pick(&[2i64, 4, 6]);
        let before = if can.free_transitions { rng.range(0, frames) } else { 0 };
        let dur = rate.from_frame(frames);
        let align = (rate.from_frame(before).0 as f64 / dur.0 as f64) as f32;
        clips[i].head =
            Some(Transition { kind: kind(rng, can, audio), dur, align: if touches { align } else { 0.5 }, off: can.switched_off && rng.chance(15), ..Default::default() });
    }
    if let Some(l) = clips.last_mut().filter(|_| can.free_transitions && rng.chance(30)) {
        l.tail = Some(Transition { kind: kind(rng, can, audio), dur: rate.from_frame(4), align: 0.5, ..Default::default() });
    }
}

// ---- comparison
/// A timeline as JSON with every id replaced by what it refers to.
pub fn canonical(p: &Project, id: Id) -> Value {
    let Some(s) = p.seq(id) else { return Value::Null };
    let mut s = (**s).clone();
    s.id = 0;
    s.bin = 0;
    for m in &mut s.markers {
        m.id = 0;
    }
    let mut v = serde_json::to_value(&s).unwrap();
    let mut links = BTreeMap::new();
    for (key, list) in [("video", &s.video), ("audio", &s.audio), ("subs", &s.subs)] {
        v[key] = list.iter().map(|t| canonical_track(p, t, &mut links)).collect();
    }
    v
}
fn canonical_track(p: &Project, t: &Track, links: &mut BTreeMap<Id, usize>) -> Value {
    let mut t = t.clone();
    t.id = 0;
    let clips = std::mem::take(&mut t.clips);
    let mut v = serde_json::to_value(&t).unwrap();
    v["clips"] = clips.iter().map(|c| canonical_clip(p, c, links)).collect();
    v
}
fn canonical_clip(p: &Project, c: &Clip, links: &mut BTreeMap<Id, usize>) -> Value {
    let mut c = c.clone();
    c.id = 0;
    for m in &mut c.markers {
        m.id = 0;
    }
    for e in c.fx.iter_mut().chain(&mut c.afx) {
        e.id = 0;
    }
    for g in c.grade.iter_mut().chain(&mut c.versions) {
        let g = Arc::make_mut(g);
        let map: BTreeMap<Id, Id> = g.nodes.iter().enumerate().map(|(i, n)| (n.id, i as Id + 1)).collect();
        let to = |id: Id| map.get(&id).copied().unwrap_or(0);
        g.output = to(g.output);
        for n in &mut g.nodes {
            n.id = to(n.id);
            n.inputs.iter_mut().for_each(|i| *i = to(*i));
        }
    }
    if c.link != 0 {
        let n = links.len() + 1;
        c.link = *links.entry(c.link).or_insert(n) as Id;
    }
    let (media, seq) = (std::mem::take(&mut c.media), std::mem::take(&mut c.sequence));
    let mut v = serde_json::to_value(&c).unwrap();
    v["media"] = p.media_item(media).map_or(Value::Null, |m| json!([m.name, m.path]));
    v["sequence"] = canonical(p, seq);
    v
}
/// Where two values differ first.
pub fn diff(a: &Value, b: &Value, path: &str) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let keys: std::collections::BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            keys.into_iter().find_map(|k| diff(x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null), &format!("{path}.{k}")))
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            x.iter().zip(y).enumerate().find_map(|(i, (p, q))| diff(p, q, &format!("{path}[{i}]")))
        }
        _ if a == b => None,
        _ => Some(format!("{path}: {} ≠ {}", short(a), short(b))),
    }
}
fn short(v: &Value) -> String {
    v.to_string().chars().take(300).collect()
}
#[track_caller]
pub fn assert_same(a: &Value, b: &Value, what: &str) {
    if let Some(d) = diff(a, b, "") {
        panic!("{what}: {d}");
    }
}
/// Exports, imports into an empty project with the same defaults, and returns that project, its timeline and both reports.
pub fn round_trip(p: &Project, id: Id, f: Format) -> (Project, Id, Vec<Warning>, ImportReport) {
    let (files, out) = export(p, id, f, &ExportOptions::default()).unwrap_or_else(|e| panic!("export {f:?}: {e:#}"));
    let again = export(p, id, f, &ExportOptions::default()).unwrap();
    assert_eq!(files, again.0, "{f:?} is not deterministic");
    let mut q = Project { default_rate: p.default_rate, default_w: p.default_w, default_h: p.default_h, ..Default::default() };
    let r = import(&mut q, &files[0].1, f.id(), &ImportOptions::default())
        .unwrap_or_else(|e| panic!("import {f:?}: {e:#}\n{}", String::from_utf8_lossy(&files[0].1)));
    check(&q);
    (q, r.sequences[0], out, r)
}
/// Everything the model promises that a reader could get wrong.
pub fn check(p: &Project) {
    assert_eq!(validate::validate(p), Vec::<String>::new());
    let mut ids = std::collections::HashSet::new();
    let mut fresh = |id: Id| {
        assert!(id != 0 && id < p.next_id, "id {id} of {}", p.next_id);
        assert!(ids.insert(id), "id {id} is used twice");
    };
    p.media.keys().chain(p.sequences.keys()).for_each(|i| fresh(*i));
    for s in p.sequences.values() {
        s.markers.iter().for_each(|m| fresh(m.id));
        for t in s.tracks() {
            fresh(t.id);
            t.afx.iter().for_each(|e| fresh(e.id));
            let mut at = Time::ZERO;
            for c in &t.clips {
                fresh(c.id);
                c.markers.iter().for_each(|m| fresh(m.id));
                c.fx.iter().chain(&c.afx).for_each(|e| fresh(e.id));
                c.grade.iter().chain(&c.versions).flat_map(|g| &g.nodes).for_each(|n| fresh(n.id));
                assert!(c.start >= at && c.dur.0 > 0, "{} {:?}: overlap or empty", s.name, c.name);
                at = c.end();
                if t.kind != TrackKind::Audio {
                    assert_eq!((s.rate.snap(c.start), s.rate.snap(c.end())), (c.start, c.end()), "{:?} is off the grid", c.name);
                }
                assert!(c.speed.is_finite() && c.speed > 0.0 && c.src_in.0 >= 0, "{:?}", c.name);
                assert!(c.fade_in + c.fade_out <= c.dur && c.remap.len() != 1);
                match c.kind {
                    ClipKind::Media => assert!(p.media.contains_key(&c.media), "{:?} has no media", c.name),
                    ClipKind::Compound | ClipKind::Multicam => assert!(p.sequences.contains_key(&c.sequence)),
                    _ => assert_eq!((c.media, c.sequence), (0, 0)),
                }
                for tr in c.head.iter().chain(&c.tail) {
                    assert!(tr.dur.0 > 0 && (0.0..=1.0).contains(&tr.align));
                }
            }
        }
    }
}
/// How many seeds to run: POUNCE_FUZZ overrides.
pub fn seeds(default: u64) -> std::ops::Range<u64> {
    0..std::env::var("POUNCE_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}
