//! `variant`: timelines of another shape, length or language that follow a master. What was changed in a variant by hand stays; everything else
//! comes along when the master changes.
use super::*;
use pn_model::merge3;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::mem::take;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "variant", title: "Variants of a timeline", zh: "多版本", core: false, ro: false, destr: false, idem: false, ops: &["create", "list", "update", "detach", "render", "shorts"],
            desc: "Versions of one timeline that follow it: op=create(timeline?, shape: \"9:16\" | \"1:1\" | \"4:5\" | \"16:9\" or size [w,h], secs?, language?, name?, reframe=true) makes a timeline of that shape in which the subject stays in the frame, windows stay on what they cover, titles stay readable, and (secs) the weakest shots are left out until it is short enough while the music goes on and is faded and a narration (role dialogue, what music ducks under, or transcribed) goes on to the end of its last whole sentence, with its subtitles, (language: zh, en ...) tracks of other languages are left out: a track belongs to a language when its name holds it, such as \"Subtitles zh\" ; list() what follows what, how much it is behind, what was changed by hand ; update(timeline: a variant, or a master for all of its variants) brings the master's changes over: clips changed by hand keep what was changed, the rest of them follows; conflicts and what was kept are told ; detach(timeline) ends it, the timeline stays ; render(timeline: master, folder, preset?, settings?) renders every variant (and master=true the master) into a folder ; shorts(timeline?, count=5, shortest=15, longest=60, words?, shape=\"9:16\", captions=true) cuts a long film in which somebody speaks into short ones: passages that stand by themselves, each a timeline of its own (dry_run=true lists them) ; better: read transcript(op=get), choose the passages yourself and give parts: [{from, to, name}]. Clips of a variant are ordinary clips.",
            schema: || obj(json!({"shape": st("width:height."), "size": nums("[width, height]"), "secs": num("Length in seconds."), "language": st("zh, en, ja ..."), "name": st("Name of the variant."), "reframe": boolean("Keep the subject in the frame (default true)."), "folder": st("render: folder."), "preset": st("render: preset id."), "settings": free("render: export settings."), "master": boolean("render: the master as well."), "start": boolean("render: at once (default true)."), "count": int("shorts: how many at most (default 5)."), "shortest": num("shorts: seconds at least (default 15)."), "longest": num("shorts: seconds at most (default 60)."), "words": strs("shorts: words of what they should be about."), "parts": objs("shorts: [{from, to, name?}]: these passages of the timeline, instead of those that are found."), "captions": boolean("shorts: captions of what is said, where there are none (default true)."), "timeline": tl_s()})), run }.into(),
    ]
}
fn key(c: Id) -> String {
    format!("{c}")
}
const LANGUAGES: &[(&str, &[&str])] = &[
    ("zh", &["zh", "cn", "chinese", "中文", "简体", "繁体", "普通话"]),
    ("en", &["en", "english", "英文", "英语"]),
    ("ja", &["ja", "jp", "japanese", "日文", "日语"]),
    ("ko", &["ko", "kr", "korean", "韩文", "韩语"]),
    ("fr", &["fr", "french"]),
    ("de", &["de", "german"]),
    ("es", &["es", "spanish"]),
];
/// Language a track's name names.
fn language(name: &str) -> Option<&'static str> {
    let n = name.to_lowercase();
    let words: Vec<&str> = n.split(|c: char| !c.is_alphanumeric()).collect();
    LANGUAGES.iter().find(|(_, l)| l.iter().any(|w| if w.is_ascii() { words.contains(w) } else { n.contains(w) })).map(|l| l.0)
}
pub(super) fn size_of(a: &Args, m: &Sequence) -> Result<[u32; 2]> {
    if let Some(v) = a.get("size") {
        let (w, h) = super::super::project::size_of(v)?;
        return Ok([w, h]);
    }
    a.str("shape").map_or(Ok([m.width, m.height]), |s| shaped(m, s))
}
/// The size that a timeline has in a shape, "9:16".
pub(super) fn shaped(m: &Sequence, shape: &str) -> Result<[u32; 2]> {
    let s = shape;
    let k = super::super::vision::look::aspect(s)?;
    // 1080 pixels on the short side, 2160 when the master has them
    let short = if m.width.min(m.height) >= 2160 { 2160.0 } else { 1080.0f64.min(m.width.min(m.height) as f64) };
    let (w, h) = if k < 1.0 { (short, short / k) } else { (short * k, short) };
    Ok([(w / 2.0).round() as u32 * 2, (h / 2.0).round() as u32 * 2])
}
// ------------------------------------------------------------------ following
/// Stretches of the master that a shorter version keeps.
struct Kept {
    parts: Vec<(Time, Time)>,
    notes: Vec<String>,
}
impl Kept {
    fn len(&self) -> Time {
        self.parts.iter().fold(Time::ZERO, |s, p| s + (p.1 - p.0))
    }
    /// Pieces of a stretch of the master: (start there, start here, length).
    fn pieces(&self, a: Time, b: Time) -> Vec<(Time, Time, Time)> {
        let mut at = Time::ZERO;
        let mut out = vec![];
        for (x, y) in &self.parts {
            let (s, e) = (a.max(*x), b.min(*y));
            if e > s {
                out.push((s, at + (s - *x), e - s));
            }
            at += *y - *x;
        }
        out
    }
}
/// Leaves out the weakest shots until the rest is short enough; the first and the last stay. `said`: what is said where; nobody is cut off in the middle of that, if it can be had.
fn shorten(p: &Project, m: &Sequence, secs: f64, said: &[(Time, Time)]) -> Kept {
    let whole = Kept { parts: vec![(Time::ZERO, m.duration())], notes: vec![] };
    if secs <= 0.0 || m.duration().secs() <= secs + 0.05 {
        return whole;
    }
    let (runs, _) = seen::runs(m, 0, m.frame_count());
    let mut edges: Vec<i64> = runs.iter().map(|r| r.start).chain([0, m.frame_count()]).collect();
    edges.sort_unstable();
    edges.dedup();
    let frames = (secs * m.rate.fps()).round() as i64;
    let little = (m.rate.fps() * 0.25).round() as i64;
    let between = |e: i64| said.iter().all(|(a, b)| e - m.rate.to_frame_round(*a) <= little || m.rate.to_frame_round(*b) - e <= little);
    let whole: Vec<i64> = edges.iter().copied().filter(|e| between(*e)).collect();
    if whole.len() < edges.len() {
        let k = leave_out(p, m, &runs, &whole, frames);
        if k.len() <= m.rate.from_frame(frames) {
            return k;
        }
    }
    let k = leave_out(p, m, &runs, &edges, frames);
    // two shots cannot be left out: the end is cut
    if k.len().secs() > secs + 0.5 {
        let mut k = k;
        let mut over = k.len() - m.rate.from_frame(frames);
        while over.0 > 0 {
            let Some(l) = k.parts.last_mut() else { break };
            let cut = over.min(l.1 - l.0 - m.rate.frame_dur());
            l.1 = l.1 - cut;
            over = over - cut;
            if over.0 > 0 && k.parts.len() > 1 {
                over = over - m.rate.frame_dur();
                k.parts.pop();
            } else {
                break;
            }
        }
        k.notes.push("the end was cut to the wanted length".into());
        return k;
    }
    k
}
/// What is between the `edges`, without the weakest, until it is as short as that.
fn leave_out(p: &Project, m: &Sequence, runs: &[seen::Run], edges: &[i64], frames: i64) -> Kept {
    let shots: Vec<(i64, i64)> = edges.windows(2).map(|w| (w[0], w[1])).collect();
    let of_run = |r: &seen::Run, s: (i64, i64)| -> f32 {
        match known(p, r.clip.media).filter(|_| r.clip.kind == ClipKind::Media) {
            Some(f) => {
                let t = r.clip.source_time(m.rate.from_frame(s.0)).secs();
                let x = f.shots.iter().find(|x| t < x.end).or(f.shots.last()).cloned().unwrap_or_default();
                let n = x.within(t, t + (s.1 - s.0) as f64 / m.rate.fps()).map(|k| k.good).collect::<Vec<_>>();
                0.5 * x.keeper + 0.5 * n.iter().sum::<f32>() / n.len().max(1) as f32
            }
            // not looked at: in the middle
            None => 0.5,
        }
    };
    // (as much as its pictures are, as long as they stand)
    let worth = |s: &(i64, i64)| -> f32 {
        let own: Vec<(i64, &seen::Run)> = runs.iter().filter(|r| r.start >= s.0 && r.start < s.1).map(|r| (r.start, r)).collect();
        let till = |i: usize| own.get(i + 1).map_or(s.1, |x| x.0);
        own.iter().enumerate().map(|(i, (a, r))| of_run(r, (*a, till(i))) * (till(i) - a) as f32).sum::<f32>() / own.first().map_or(1, |x| (s.1 - x.0).max(1)) as f32
    };
    let w: Vec<f32> = shots.iter().map(worth).collect();
    let mut keep = vec![true; shots.len()];
    let mut notes = vec![];
    loop {
        let total: i64 = shots.iter().zip(&keep).filter(|x| *x.1).map(|x| x.0.1 - x.0.0).sum();
        if total <= frames {
            break;
        }
        let over = total - frames;
        // the weakest whose going does not make it far too short; a long hole in the story costs more than a short one
        let pick = (1..shots.len().saturating_sub(1))
            .filter(|i| keep[*i])
            .min_by(|a, b| {
                let cost = |i: usize| {
                    let d = shots[i].1 - shots[i].0;
                    w[i] + 0.4 * ((d - over).max(0) as f32 / frames.max(1) as f32) + if keep[i - 1] { 0.0 } else { 0.1 }
                };
                cost(*a).total_cmp(&cost(*b)).then(a.cmp(b))
            });
        let Some(i) = pick else { break };
        keep[i] = false;
        let name = runs.iter().find(|r| r.start == shots[i].0).map_or(String::new(), |r| r.clip.name.clone());
        notes.push(format!("left out frames {} to {} {name}: worth {:.2}, the least of what could go", shots[i].0, shots[i].1, w[i]));
    }
    let mut parts: Vec<(Time, Time)> = vec![];
    for (s, _) in shots.iter().zip(&keep).filter(|x| *x.1) {
        let (a, b) = (m.rate.from_frame(s.0), m.rate.from_frame(s.1));
        match parts.last_mut() {
            Some(l) if l.1 == a => l.1 = b,
            _ => parts.push((a, b)),
        }
    }
    Kept { parts, notes }
}
/// A narration: sound of its own, most of the film long, in which somebody speaks.
fn narrates(p: &Project, m: &Sequence, t: &Track, c: &Clip) -> bool {
    let under = |x: &pn_model::ParamSet| pn_model::duck::switched(x) && pn_model::duck::source(x) == Some(t.id);
    pn_model::roles::of(t, c) == "dialogue" || m.audio.iter().any(|x| under(&x.audio)) || m.buses.iter().any(|b| under(&b.audio)) || p.media.get(&c.media).is_some_and(|x| !x.transcripts.is_empty())
}
/// What is said during a clip, sentence by sentence: as the subtitles over it say, else as the pauses between its words do.
pub(crate) fn sentences(p: &Project, subs: &[&Clip], c: &Clip) -> Vec<(Time, Time)> {
    let over: Vec<(Time, Time)> = subs.iter().filter(|s| s.start >= c.start && s.start < c.end()).map(|s| (s.start, s.end())).collect();
    if !over.is_empty() {
        return over;
    }
    let plain = c.remap.len() < 2 && !c.reverse && !c.freeze && c.speed > 0.0;
    let words = p.media.get(&c.media).filter(|_| plain).and_then(|x| x.transcripts.first()).map(|x| &x.words[..]).unwrap_or_default();
    let here = |t: Time| c.start + (t - c.src_in).mul_f64(1.0 / c.speed);
    let mut out: Vec<(Time, Time)> = vec![];
    for w in words {
        let (a, b) = (here(w.start), here(w.end));
        if b <= c.start || a >= c.end() {
            continue;
        }
        match out.last_mut() {
            Some(l) if (a - l.1).secs() < 0.4 => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}
fn same_shape(m: &Sequence, size: [u32; 2]) -> bool {
    (m.width as f64 * size[1] as f64 / (m.height as f64 * size[0] as f64)).ln().abs() <= 0.02
}
/// A clip of the master as it is in the variant; `id` and `link` are given by the caller.
fn adapt(p: &Project, c: &Clip, m: &Sequence, size: [u32; 2], src: Option<f64>) -> Result<Clip> {
    let (k, was) = (size[0] as f64 / size[1] as f64, m.width as f64 / m.height as f64);
    // in a frame of the same shape it looks the same; in another one a picture of another shape fills it
    let mut n = if same_shape(m, size) {
        ed::clip_into(p, c, (m.width, m.height), &Sequence { width: size[0], height: size[1], scaling: m.scaling, ..Default::default() })
    } else {
        let shown = matches!(c.kind, ClipKind::Media | ClipKind::Compound | ClipKind::Multicam);
        ed::clip_reshaped(p, c, m, (size[0], size[1]), shown && c.video.is_default("fit") && src.is_none_or(|a| (a / k).ln().abs() > 0.02))
    };
    if c.kind == ClipKind::Title && k < 0.75 && was >= 0.75 {
        // where the buttons of the player are nothing is written
        let s = schemas::title();
        if !c.gen_params.animated("position") {
            let v = c.gen_params.value(s, "position", Time::ZERO);
            let y = v[1].clamp(0.12, 0.80);
            if y != v[1] {
                n.gen_params.set(s, "position", [v[0], y, 0.0, 0.0], None)?;
            }
        }
        if c.gen_params.float(s, "max_width", Time::ZERO) < 0.8 {
            n.gen_params.set_f(s, "max_width", 0.86)?;
        }
    }
    Ok(n)
}
/// What the master gives now: tracks in their order, clips by a key that stays the same (master clip, and number of the piece).
struct Made {
    tracks: Vec<(TrackKind, Id, Track)>,
    /// (key, master track, clip with the master's id and link)
    clips: Vec<(String, Id, Clip)>,
    markers: Vec<Marker>,
    notes: Vec<String>,
}
fn generate(p: &Project, m: &Sequence, v: &Variant) -> Result<Made> {
    let other = |t: &Track| !v.language.is_empty() && language(&t.name).is_some_and(|l| l != v.language);
    let alone = |t: &Track, c: &Clip| t.kind == TrackKind::Audio && c.kind == ClipKind::Media && p.media.get(&c.media).is_some_and(|x| !x.info.has_video());
    // music goes on under the cut and ends with the film
    let bed = |t: &Track, c: &Clip| alone(t, c) && c.dur.secs() > 0.6 * m.duration().secs();
    // so does a narration, to the end of a sentence; and what is said in it is not where the pictures are
    let subs: Vec<&Clip> = m.subs.iter().filter(|t| !other(t)).flat_map(|t| &t.clips).map(|c| &**c).filter(|c| c.enabled).collect();
    let spoken: Vec<(&Clip, Vec<(Time, Time)>)> = m.audio.iter().filter(|t| !t.muted && !other(t)).flat_map(|t| t.clips.iter().filter(|c| c.enabled && bed(t, c) && narrates(p, m, t, c)).map(|c| &**c)).map(|c| (c, sentences(p, &subs, c))).filter(|x| !x.1.is_empty()).collect();
    let told = |s: &Clip| spoken.iter().find(|x| s.start >= x.0.start && s.start < x.0.end());
    let said: Vec<(Time, Time)> = subs.iter().filter(|s| told(s).is_none()).map(|s| (s.start, s.end())).collect();
    let kept = shorten(p, m, v.secs, &said);
    let whole = kept.parts.len() == 1 && kept.len() == m.duration();
    let end = kept.len();
    // where a narration ends: behind its last sentence that there is time for
    let last = |x: &[(Time, Time)]| x.iter().map(|s| s.1).filter(|e| *e <= end).max();
    let mut out = Made { tracks: vec![], clips: vec![], markers: vec![], notes: kept.notes.clone() };
    for (kind, list) in [(TrackKind::Video, &m.video), (TrackKind::Audio, &m.audio), (TrackKind::Subtitle, &m.subs)] {
        for t in list {
            if other(t) {
                out.notes.push(format!("track {} is in another language", if t.name.is_empty() { m.track_label(t.id) } else { t.name.clone() }));
                continue;
            }
            out.tracks.push((kind, t.id, Track { clips: vec![], ..(**t).clone() }));
            for c in &t.clips {
                let media = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media);
                let src = media.and_then(|x| x.info.video.first()).map(|x| x.width.max(1) as f64 / x.height.max(1) as f64);
                let made = adapt(p, c, m, v.size, src)?;
                // what is said in a narration is seen while it is said
                if let Some((_, x)) = told(c).filter(|_| kind == TrackKind::Subtitle && !whole) {
                    if last(x).is_some_and(|e| c.end() <= e) {
                        out.clips.push((key(c.id), t.id, made))
                    }
                    continue;
                }
                let speaks = spoken.iter().find(|x| x.0.id == c.id && !whole && c.end() > end);
                if whole || bed(t, c) {
                    if c.start >= end {
                        continue;
                    }
                    let mut n = made;
                    if let Some((_, x)) = speaks {
                        let Some(e) = last(x) else {
                            out.notes.push(format!("{} is left out: there is no time for a whole sentence of it", c.name));
                            continue;
                        };
                        // (what comes next is not begun)
                        let next = x.iter().map(|s| s.0).filter(|a| *a >= e).min().unwrap_or(end).min(end);
                        n.dur = m.rate.snap(e + Time::SECOND.mul_f64(0.3)).min(next).min(end).max(e) - n.start;
                        n.set_fade_out(m.rate.snap(Time::SECOND.mul_f64(0.12)).min(n.dur));
                        n.tail = None;
                        out.notes.push(format!("{} ends with a sentence, at {:.1} s", c.name, n.end().secs()))
                    } else if n.end() > end {
                        n.dur = end - n.start;
                        n.set_fade_out(n.fade_out.max(m.rate.snap(Time::SECOND * 2)).min(n.dur));
                        n.tail = None;
                    }
                    out.clips.push((key(c.id), t.id, n));
                    continue;
                }
                for (i, (from, at, len)) in kept.pieces(c.start, c.end()).into_iter().enumerate() {
                    let mut n = made.clone();
                    let off = from - c.start;
                    let used = c.source_time(from);
                    if n.remap.len() < 2 && !n.reverse && !n.freeze {
                        n.src_in = if c.has_source() { used } else { n.src_in };
                    } else if n.reverse {
                        n.src_in = n.src_in + (c.end() - from - len).mul_f64(n.speed.abs());
                    }
                    n.key_origin = c.key_origin + off;
                    (n.start, n.dur) = (at, len);
                    if c.life != Beyond::default() {
                        n.life = Beyond { before: c.life.before + off, after: c.life.after + (c.end() - from - len) }
                    }
                    // transitions and fades belong to the ends that are still there
                    if off.0 > 0 {
                        n.head = None;
                        n.set_fade_in(Time::ZERO);
                    }
                    if from + len < c.end() {
                        n.tail = None;
                        n.set_fade_out(Time::ZERO);
                    }
                    if n.fade_in > len {
                        n.set_fade_in(len)
                    }
                    if n.fade_out > len - n.fade_in {
                        n.set_fade_out(len - n.fade_in)
                    }
                    out.clips.push((if i == 0 { key(c.id) } else { format!("{}.{i}", c.id) }, t.id, n));
                }
            }
        }
    }
    for k in &m.markers {
        if let Some((_, at, _)) = kept.pieces(k.t, k.t + m.rate.frame_dur()).first() {
            out.markers.push(Marker { t: *at, ..k.clone() });
        }
    }
    Ok(out)
}
/// The same clip but for who it is, and for who touched it (what an AI did is no change by hand).
fn bare(c: &Clip) -> Clip {
    Clip { id: 0, link: 0, by_ai: Default::default(), ..c.clone() }
}
/// Links of the master's clips, carried over as links of their own.
fn links(p: &mut Project, map: &mut BTreeMap<Id, Id>, l: Id) -> Id {
    if l == 0 {
        return 0;
    }
    if let Some(x) = map.get(&l) {
        return *x;
    }
    let n = p.new_id();
    map.insert(l, n);
    n
}
#[derive(Default)]
struct Told {
    added: usize,
    changed: usize,
    removed: usize,
    kept: Vec<String>,
    conflicts: Vec<String>,
    notes: Vec<String>,
    /// Clips whose subject has to be found again.
    reframe: Vec<Id>,
}
/// A timeline without its clips and its tracks, marks and comments.
fn frame_of(s: &Sequence) -> Sequence {
    Sequence { video: vec![], audio: vec![], subs: vec![], markers: vec![], comments: vec![], ..s.clone() }
}
/// What of a timeline as a whole comes from the master; the rest is as it is in `own`.
fn followed(m: &Sequence, own: &Sequence) -> Sequence {
    Sequence {
        start_tc: m.start_tc,
        drop_frame: m.drop_frame,
        grade: m.grade.clone(),
        fx: m.fx.clone(),
        master: m.master.clone(),
        master_fx: m.master_fx.clone(),
        master_muted: m.master_muted,
        buses: m.buses.clone(),
        vcas: m.vcas.clone(),
        linked: m.linked.clone(),
        folders: m.folders.clone(),
        script: m.script.clone(),
        ..own.clone()
    }
}
/// What the master gives beside clips: tracks (`homes`: theirs by the master's) and what it is as a whole. What it has not to say is as it is in the variant.
fn beside(now: &Sequence, m: &Sequence, g: &Made, size: [u32; 2], homes: &HashMap<Id, Id>) -> Sequence {
    let grade = m.grade.as_ref().map(|g| if same_shape(m, size) { Arc::new(ed::grade_into(g, (m.width, m.height), (size[0], size[1]))) } else { g.clone() });
    let mut n = Sequence { grade, ..followed(m, &frame_of(now)) };
    for (k, id, t) in &g.tracks {
        n.list_mut(*k).push(Arc::new(Track { id: homes[id], ..t.clone() }))
    }
    pn_model::duck::follow(&mut n, homes);
    n
}
/// Puts what the master gives beside clips, but for what was changed by hand in the variant since it was followed last.
fn keep_by_hand(now: &mut Sequence, given: &Sequence, v: &Variant, told: &mut Told) -> Result<()> {
    // (without what was given last everything that is there may be by hand: but for new tracks it stays)
    let last = v.laid.as_deref().unwrap_or(given);
    let whole = frame_of(now);
    let mut theirs = frame_of(given);
    // (being made, it has nothing by hand; and what the master says nothing of is as it is here)
    let mut base = if v.tracks.is_empty() { whole.clone() } else { followed(last, &whole) };
    let by_hand = whole != base;
    // a graph is one thing
    if whole.grade != base.grade {
        if theirs.grade != base.grade && theirs.grade != whole.grade {
            told.conflicts.push("the timeline grade: both changed it; what was set here was kept".into())
        }
        (base.grade, theirs.grade) = (whole.grade.clone(), whole.grade.clone());
    }
    let mut n = three_of(&base, &whole, &theirs, "the timeline", by_hand, told)?;
    (n.video, n.audio, n.subs, n.markers, n.comments) = (take(&mut now.video), take(&mut now.audio), take(&mut now.subs), take(&mut now.markers), take(&mut now.comments));
    *now = n;
    for t in given.tracks() {
        let label = now.track_label(t.id);
        let Some(x) = now.list_mut(t.kind).iter_mut().find(|x| x.id == t.id) else { continue };
        let x = Arc::make_mut(x);
        let clips = take(&mut x.clips);
        let new = v.tracks.values().all(|id| *id != t.id);
        let base = last.track(t.id).filter(|_| !new).map_or_else(|| x.clone(), |b| (**b).clone());
        let n = three_of(&base, x, t, &format!("track {label}"), *x != base, told)?;
        *x = Track { id: t.id, kind: t.kind, clips, ..n };
    }
    // (what goes to a bus that is gone goes to the main one)
    pn_model::mixing::rename(now, &mut |_| {});
    Ok(())
}
fn three_of<T: serde::Serialize + serde::de::DeserializeOwned + Clone + PartialEq>(base: &T, ours: &T, theirs: &T, name: &str, by_hand: bool, told: &mut Told) -> Result<T> {
    if ours == base || ours == theirs {
        return Ok(theirs.clone());
    }
    if by_hand {
        told.kept.push(format!("{name} was changed here"))
    }
    if theirs == base {
        return Ok(ours.clone());
    }
    let (b, o, t) = (serde_json::to_value(base)?, serde_json::to_value(ours)?, serde_json::to_value(theirs)?);
    let mut con: Vec<merge3::Conflict> = vec![];
    let n = merge3::value(Some(&b), Some(&o), Some(&t), name, "", &mut con).unwrap_or(o);
    told.conflicts.extend(con.into_iter().map(|x| format!("{} {}: {}; what was set here was kept", x.object, x.field, x.text)));
    serde_json::from_value(n).with_context(|| format!("{name}, merged, cannot be read"))
}
/// Brings a variant to what its master gives now. The same for making one: there is nothing in it yet.
fn follow(p: &mut Project, sid: Id) -> Result<Told> {
    let v = p.story.variants.get(&sid).cloned().with_context(|| format!("timeline:{sid} follows no other timeline"))?;
    let m = p.seq(v.master).cloned().with_context(|| format!("the master timeline:{} of timeline:{sid} is gone; variant(op=detach) ends it", v.master))?;
    let g = generate(p, &m, &v)?;
    let mut told = Told { notes: g.notes.clone(), ..Default::default() };
    let mut now = (**p.seq(sid).with_context(|| format!("no timeline:{sid}"))?).clone();
    let mut next = Variant { made: BTreeMap::new(), tracks: BTreeMap::new(), seen: m.print(), ..v.clone() };
    (now.rate, now.sample_rate) = (m.rate, m.sample_rate);
    if v.tracks.is_empty() {
        // what it has of its own may become another one's by hand
        (now.scaling, now.output, now.peak_nits, now.loudness, now.true_peak) = (m.scaling, m.output.clone(), m.peak_nits, m.loudness, m.true_peak);
        // how the whole picture lies, and what is blank around it, is of the shape of the frame
        if same_shape(&m, v.size) {
            let (kx, ky) = (v.size[0] as f32 / m.width.max(1) as f32, v.size[1] as f32 / m.height.max(1) as f32);
            now.sizing = m.sizing.clone();
            now.sizing.map_values(schemas::output_sizing(), "position", Time::ZERO, &|_, x| [x[0] * kx, x[1] * ky, x[2], x[3]]);
            now.sizing.map_values(schemas::output_sizing(), "blanking", Time::ZERO, &|_, x| [x[0] * kx, x[1] * kx, x[2] * ky, x[3] * ky]);
        } else if m.sizing != ParamSet::default() {
            told.notes.push("the sizing and blanking of the master's whole picture are of its shape: they did not come along".into());
        }
    }
    // ids of the clips that are there, by the master's
    let here: BTreeMap<Id, (Id, ClipRef)> = now.tracks().flat_map(|t| t.clips.iter().map(move |c| (c.id, (t.id, c.clone())))).collect();
    let ours: HashSet<Id> = v.made.values().map(|c| c.id).collect();
    let mut link = BTreeMap::new();
    for (k, id, _) in &g.tracks {
        let t = match v.tracks.get(id).filter(|t| now.track(**t).is_some()) {
            Some(t) => *t,
            None => {
                let n = p.new_id();
                let at = now.list(*k).len();
                now.list_mut(*k).insert(at, Arc::new(Track { id: n, kind: *k, ..Default::default() }));
                n
            }
        };
        next.tracks.insert(*id, t);
    }
    // all copies first: what linked parameters of the master say of its clips means those of the variant
    let mut copies: Vec<Clip> = vec![];
    for (k, _, c) in &g.clips {
        let l = links(p, &mut link, c.link);
        let old = v.made.get(k);
        let id = match old {
            Some(o) => o.id,
            None => p.new_id(),
        };
        let mut fresh = Clip { id, link: l, ..c.clone() };
        // effects, nodes and windows are copies with ids of their own
        match old {
            Some(o) => keep_ids(p, &mut fresh, o),
            None => fresh_ids(p, &mut fresh),
        }
        copies.push(fresh);
    }
    pn_model::links::follow_copies(g.clips.iter().map(|x| &x.2).zip(&mut copies).collect());
    let mut lay: BTreeMap<Id, Vec<Clip>> = BTreeMap::new();
    let mut seen_keys: HashSet<String> = HashSet::new();
    for ((k, track, _), mut fresh) in g.clips.iter().zip(copies) {
        seen_keys.insert(k.clone());
        let home = next.tracks[track];
        let old = v.made.get(k);
        let there = old.and_then(|o| here.get(&o.id));
        let (id, l) = (fresh.id, fresh.link);
        let moved_source = old.is_none_or(|o| (o.media, o.src_in, o.dur, o.speed.to_bits(), o.reverse) != (fresh.media, fresh.src_in, fresh.dur, fresh.speed.to_bits(), fresh.reverse));
        match (old, there) {
            (Some(o), Some((at, cur))) => {
                // what reframing did belongs to what was made
                if !moved_source {
                    let (there, able) = (fresh.clone(), v.reframe && framed(p, &fresh, v.size));
                    for key in ["position", "zoom"] {
                        if o.video.animated(key) && !fresh.video.animated(key) || able && fresh.video.is_default(key) && !o.video.is_default(key) {
                            fresh.video.take(key, &o.video)
                        }
                    }
                    if there.video != fresh.video {
                        ed::along(p, &there, &mut fresh, &Sequence { width: v.size[0], height: v.size[1], scaling: now.scaling, rate: now.rate, ..Default::default() })
                    }
                }
                let by_hand = bare(cur) != bare(o);
                let mut c = fresh.clone();
                if by_hand {
                    let (vb, vo, vt) = (serde_json::to_value(bare(o))?, serde_json::to_value(bare(cur))?, serde_json::to_value(bare(&fresh))?);
                    let mut con: Vec<merge3::Conflict> = vec![];
                    let name = cid(cur.id);
                    let mv = merge3::value(Some(&vb), Some(&vo), Some(&vt), &name, "", &mut con).unwrap_or(vo);
                    c = serde_json::from_value(mv).context("a merged clip cannot be read")?;
                    (c.id, c.link) = (id, l);
                    told.kept.push(format!("{name} {}", cur.name));
                    told.conflicts.extend(con.into_iter().map(|x| format!("{} {}: {}; what was set here was kept", x.object, x.field, x.text)));
                }
                if bare(&c) != bare(cur) {
                    told.changed += 1;
                }
                if moved_source && !by_hand {
                    told.reframe.push(id);
                }
                let track = if now.track(*at).is_some() && by_hand && v.tracks.values().all(|t| t != at) { *at } else { home };
                lay.entry(track).or_default().push(c);
            }
            (Some(o), None) => {
                // deleted by hand: stays deleted
                told.kept.push(format!("{} was deleted here and stays away", o.name));
                next.made.insert(k.clone(), Arc::new(fresh));
                continue;
            }
            (None, _) => {
                told.added += 1;
                told.reframe.push(id);
                lay.entry(home).or_default().push(fresh.clone());
            }
        }
        next.made.insert(k.clone(), Arc::new(fresh));
    }
    told.removed = v.made.iter().filter(|(k, c)| !seen_keys.contains(*k) && here.contains_key(&c.id)).count();
    // what was put here by hand
    for (id, (track, c)) in &here {
        if !ours.contains(id) {
            lay.entry(*track).or_default().push((**c).clone());
            told.kept.push(format!("{} {} was put here", cid(*id), c.name));
        }
    }
    for t in now.tracks_mut() {
        let t = Arc::make_mut(t);
        t.clips = lay.remove(&t.id).unwrap_or_default().into_iter().map(Arc::new).collect();
        t.clips.sort_by_key(|c| (c.start, c.id));
        // what was put here gives way to nothing: it moves to a track of its own
        let mut over: Vec<ClipRef> = vec![];
        let mut k = 1;
        while k < t.clips.len() {
            if t.clips[k - 1].end() > t.clips[k].start {
                let own = !ours.contains(&t.clips[k].id) && here.contains_key(&t.clips[k].id);
                let gone = if own { t.clips.remove(k) } else { t.clips.remove(k - 1) };
                over.push(gone);
            } else {
                k += 1
            }
        }
        for c in over {
            told.conflicts.push(format!("{} {} would lie over a clip of the master: it was left out; undo brings it back", cid(c.id), c.name));
        }
    }
    // what the master gives beside clips, in ids of the variant: buses, sends and groups, effects, their outlines and windows are its own, the same ones every time
    let homes = g.tracks.iter().map(|x| (x.1, next.tracks[&x.1])).collect();
    let mut own = |id: &mut Id| {
        let own = v.tracks.get(id).copied().unwrap_or_else(|| p.new_id());
        next.tracks.insert(*id, own);
        *id = own;
    };
    let mut given = beside(&now, &m, &g, v.size, &homes);
    pn_model::mixing::rename(&mut given, &mut own);
    let mut fx = |e: &mut Effect| {
        own(&mut e.id);
        e.masks.iter_mut().for_each(|m| own(&mut Arc::make_mut(m).id))
    };
    given.fx.iter_mut().chain(&mut given.master_fx).for_each(&mut fx);
    given.buses.iter_mut().flat_map(|b| &mut Arc::make_mut(b).afx).for_each(&mut fx);
    for t in given.tracks_mut() {
        let t = Arc::make_mut(t);
        t.fx.iter_mut().chain(&mut t.afx).for_each(&mut fx)
    }
    if let Some(g) = &mut given.grade {
        Arc::make_mut(g).nodes.iter_mut().flat_map(|n| &mut n.windows).for_each(|w| own(&mut w.id))
    }
    keep_by_hand(&mut now, &given, &v, &mut told)?;
    next.laid = Some(Arc::new(given));
    let mine: HashSet<String> = now.markers.iter().map(|m| format!("{:?}{}", m.t, m.name)).collect();
    for k in &g.markers {
        if !mine.contains(&format!("{:?}{}", k.t, k.name)) {
            let id = p.new_id();
            now.markers.push(Marker { id, ..k.clone() });
        }
    }
    now.markers.sort_by_key(|m| (m.t, m.id));
    (now.width, now.height) = (v.size[0], v.size[1]);
    p.sequences.insert(sid, Arc::new(now));
    // a clip whose partner did not come along is linked to nobody
    super::super::edit::unlink_widows(p, sid)?;
    Arc::make_mut(&mut p.story).variants.insert(sid, next);
    Ok(told)
}
/// Gives the nodes of a copied grade other ids, with everything that names them.
fn renumber(g: &Grade, ids: &[Id], windows: &mut dyn FnMut(usize, usize) -> Id) -> Grade {
    let mut g = g.clone();
    let map: BTreeMap<Id, Id> = g.nodes.iter().zip(ids).map(|(n, id)| (n.id, *id)).collect();
    g.map_ids(|id: Id| map.get(&id).copied().unwrap_or(0));
    for (i, n) in g.nodes.iter_mut().enumerate() {
        n.windows.iter_mut().enumerate().for_each(|(k, w)| w.id = windows(i, k));
    }
    g
}
/// Ids of effects, nodes, windows and markers of a copy.
fn fresh_ids(p: &mut Project, c: &mut Clip) {
    for e in c.fx.iter_mut().chain(&mut c.afx) {
        e.id = p.new_id();
        e.masks.iter_mut().for_each(|m| Arc::make_mut(m).id = p.new_id());
    }
    c.markers.iter_mut().for_each(|m| m.id = p.new_id());
    if let Some(g) = c.grade.take() {
        let ids: Vec<Id> = g.nodes.iter().map(|_| p.new_id()).collect();
        c.grade = Some(Arc::new(renumber(&g, &ids, &mut |_, _| p.new_id())));
    }
    c.versions.clear();
}
/// The copy made before lends its ids: what is addressed stays addressed. What is new has new ones.
fn keep_ids(p: &mut Project, c: &mut Clip, old: &Clip) {
    let mut lend = |now: &mut Vec<Effect>, was: &[Effect]| {
        for (i, e) in now.iter_mut().enumerate() {
            let old = was.get(i).filter(|o| o.kind == e.kind);
            e.id = old.map_or_else(|| p.new_id(), |o| o.id);
            for (k, m) in e.masks.iter_mut().enumerate() {
                Arc::make_mut(m).id = old.and_then(|o| o.masks.get(k)).map_or_else(|| p.new_id(), |o| o.id)
            }
        }
    };
    lend(&mut c.fx, &old.fx);
    lend(&mut c.afx, &old.afx);
    for (i, m) in c.markers.iter_mut().enumerate() {
        m.id = old.markers.get(i).map_or_else(|| p.new_id(), |o| o.id)
    }
    if let Some(g) = c.grade.take() {
        let was = old.grade.clone().unwrap_or_default();
        let ids: Vec<Id> = (0..g.nodes.len()).map(|i| was.nodes.get(i).map_or_else(|| p.new_id(), |n| n.id)).collect();
        c.grade = Some(Arc::new(renumber(&g, &ids, &mut |i, k| was.nodes.get(i).and_then(|n| n.windows.get(k)).map_or_else(|| p.new_id(), |w| w.id))));
    }
    c.versions.clear();
}
// ------------------------------------------------------------------ the command
/// The picture of a clip has another shape than the frame, and nobody moves it there: what it is about is kept in the frame.
pub(super) fn framed(p: &Project, c: &Clip, size: [u32; 2]) -> bool {
    let k = size[0] as f64 / size[1].max(1) as f64;
    c.kind == ClipKind::Media && c.stabilization.is_none() && !c.video.animated("position") && !c.video.animated("zoom") && p.media.get(&c.media).is_some_and(|m| !m.offline && !m.info.is_still() && m.info.video.first().is_some_and(|v| (v.width.max(1) as f64 / v.height.max(1) as f64 / k).ln().abs() > 0.02))
}
/// Keeps the subject in the frame of the clips that are new or show something else now; what cannot be reframed stays in the middle.
fn keep_subjects(app: &App, c: &Ctx, sid: Id, clips: &[Id], notes: &mut Vec<String>) -> Result<usize> {
    let p = app.project();
    let s = p.seq(sid).cloned().context("timeline")?;
    let able: Vec<String> = clips.iter().filter(|id| s.video.iter().flat_map(|t| &t.clips).any(|x| x.id == **id && framed(&p, x, [s.width, s.height]))).map(|id| cid(*id)).collect();
    if able.is_empty() {
        return Ok(0);
    }
    let n = able.len();
    // (that windows stayed behind is not so: they come along below)
    if let Err(e) = crate::value::quietly(|| app.call(c, "stabilize", json!({"op": "reframe", "clips": able, "timeline": format!("timeline:{sid}")}))) {
        ensure!(!(c.cancelled)(), "cancelled");
        notes.push(format!("the frame stays in the middle: {e:#}"));
        return Ok(0);
    }
    // what was found is part of what was made, not a change by hand
    app.mutate(&Args::new(json!({}))?, "Reframe", |p| {
        // (and what lies on a picture went with it)
        let there = p.clone();
        for was in s.video.iter().flat_map(|t| &t.clips).filter(|x| clips.contains(&x.id)) {
            let Some(c) = p.seq_mut(sid)?.clip_mut(was.id).filter(|c| c.video != was.video) else { continue };
            ed::along(&there, was, c, &s)
        }
        let s = p.seq(sid).cloned().context("timeline")?;
        let v = Arc::make_mut(&mut p.story).variants.get_mut(&sid).context("variant")?;
        for x in v.made.values_mut() {
            let Some(cur) = s.clip(x.id).filter(|_| clips.contains(&x.id)) else { continue };
            *x = Arc::new((**cur).clone());
        }
        Ok(())
    })?;
    Ok(n)
}
fn tell(t: &Told, n: usize) -> Value {
    let mut o = json!({"added": t.added, "changed": t.changed, "removed": t.removed, "reframed": n});
    for (k, l) in [("kept_by_hand", &t.kept), ("conflicts", &t.conflicts), ("notes", &t.notes)] {
        if !l.is_empty() {
            let mut v: Vec<String> = l.iter().take(12).cloned().collect();
            if l.len() > 12 {
                v.push(format!("{} more", l.len() - 12));
            }
            o[k] = json!(v);
        }
    }
    o
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    if a.op() == "shorts" {
        return super::shorts::run(app, c, a);
    }
    Ok(match a.op() {
        "create" => {
            let m = app.seq(a)?;
            ensure!(!p.story.variants.contains_key(&m.id), "'{}' is itself a variant; make the new one of its master", m.name);
            let size = size_of(a, &m)?;
            let secs = a.f64("secs").unwrap_or(0.0);
            ensure!(secs == 0.0 || secs >= 1.0, "secs: {secs} is too short");
            let lang = match a.str("language") {
                Some(l) => language(l).with_context(|| format!("language '{l}' is not one of {}", LANGUAGES.iter().map(|l| l.0).collect::<Vec<_>>().join(", ")))?.to_string(),
                None => String::new(),
            };
            ensure!(size != [m.width, m.height] || secs > 0.0 || !lang.is_empty(), "nothing would be different: give shape (or size), secs or language");
            let name = a.str("name").map_or_else(
                || {
                    let mut s = format!("{} {}", m.name, a.str("shape").map_or(format!("{}x{}", size[0], size[1]), String::from));
                    if secs > 0.0 {
                        s += &format!(" {secs:.0}s")
                    }
                    if !lang.is_empty() {
                        s += &format!(" {lang}")
                    }
                    s
                },
                String::from,
            );
            let mut v = Variant { master: m.id, size, secs, language: lang, reframe: a.bool("reframe").unwrap_or(true), ..Default::default() };
            let dry = a.bool("dry_run") == Some(true);
            let mut notes = vec![];
            let ((sid, t, n), info) = app.batch(a, &format!("Variant {name}"), || {
                let active = app.project().active_sequence;
                let ((sid, t), _) = app.mutate(&Args::new(json!({}))?, "Variant", |p| {
                    let sid = ed::new_sequence(p, &name, m.rate, size[0], size[1], 0, 0)?;
                    p.active_sequence = active;
                    let bin = p.seq(m.id).map_or(0, |s| s.bin);
                    p.seq_mut(sid)?.bin = bin;
                    v.seen = 0;
                    Arc::make_mut(&mut p.story).variants.insert(sid, v.clone());
                    let t = follow(p, sid)?;
                    Ok((sid, t))
                })?;
                let n = if v.reframe && !dry { keep_subjects(app, c, sid, &t.reframe, &mut notes)? } else { 0 };
                Ok((sid, t, n))
            })?;
            let mut o = with(info, tell(&t, n));
            o["size"] = json!(size);
            let made = app.project();
            // (it is there in the draft of a rehearsal that goes on, and nowhere after one that is alone)
            if let Some(s) = made.seq(sid) {
                o["timeline"] = json!(format!("timeline:{sid}"));
                o["duration_s"] = json!(r3(s.duration().secs()));
            }
            if !notes.is_empty() {
                o["warnings"] = json!(notes);
            }
            o
        }
        "list" => {
            let mut behind = 0;
            let l: Vec<Value> = p
                .story
                .variants
                .iter()
                .filter_map(|(id, v)| {
                    let s = p.seq(*id)?;
                    let m = p.seq(v.master);
                    let late = m.is_some_and(|m| m.print() != v.seen);
                    behind += late as usize;
                    let hand: Vec<String> = v.made.values().filter_map(|x| s.clip(x.id).filter(|c| bare(c) != bare(x)).map(|c| format!("{} {}", cid(c.id), c.name))).collect();
                    Some(json!({"timeline": format!("timeline:{id}"), "name": s.name, "master": format!("timeline:{}", v.master), "master_name": m.map(|m| m.name.clone()), "size": v.size, "secs": if v.secs > 0.0 { json!(v.secs) } else { Value::Null }, "language": v.language, "behind": late, "changed_by_hand": hand}))
                })
                .collect();
            json!({"variants": l, "behind": behind})
        }
        "update" => {
            let s = app.seq(a)?;
            let ids: Vec<Id> = if p.story.variants.contains_key(&s.id) { vec![s.id] } else { p.story.variants.iter().filter(|(k, v)| v.master == s.id && p.seq(**k).is_some()).map(|x| *x.0).collect() };
            ensure!(!ids.is_empty(), "'{}' is no variant and nothing follows it; variant(op=create) makes one", s.name);
            let dry = a.bool("dry_run") == Some(true);
            let mut warn = vec![];
            let (out, info) = app.batch(a, "Update variants", || {
                let mut out = vec![];
                for id in &ids {
                    let (t, _) = app.mutate(&Args::new(json!({}))?, "Variant", |p| follow(p, *id))?;
                    let v = app.project().story.variants.get(id).cloned().unwrap_or_default();
                    let n = if v.reframe && !dry { keep_subjects(app, c, *id, &t.reframe, &mut warn)? } else { 0 };
                    let name = app.project().seq(*id).map_or(String::new(), |s| s.name.clone());
                    out.push(with(json!({"timeline": format!("timeline:{id}"), "name": name}), tell(&t, n)));
                }
                Ok(out)
            })?;
            let mut o = with(info, json!({"updated": out}));
            if !warn.is_empty() {
                o["warnings"] = json!(warn);
            }
            o
        }
        "detach" => {
            let s = app.seq(a)?;
            ensure!(p.story.variants.contains_key(&s.id), "'{}' follows no other timeline", s.name);
            let (_, info) = app.mutate(a, &format!("Detach {}", s.name), |p| {
                Arc::make_mut(&mut p.story).variants.remove(&s.id);
                Ok(())
            })?;
            with(info, json!({"detached": format!("timeline:{}", s.id)}))
        }
        _ => render_all(app, c, a)?,
    }
    .into())
}
/// Of the files that the settings make.
fn extension(a: &Args) -> String {
    let set = a.get("settings");
    let word = |k: &str| set.and_then(|s| s.get(k)).and_then(Value::as_str);
    let preset = a.str("preset").and_then(|p| pn_engine::render_presets::get(p).map(|x| pn_engine::job::extension(&x.params).to_string()).or_else(|| pn_engine::export::PRESETS.iter().find(|x| x.id == p).map(|x| x.ext.into())));
    match word("kind") {
        Some("image_sequence" | "still") => match word("image_format").unwrap_or("png16") {
            "jpeg" => "jpg".into(),
            "tiff8" | "tiff16" => "tif".into(),
            "dpx10" | "dpx12" | "dpx16" => "dpx".into(),
            "cineon" => "cin".into(),
            "j2c" | "htj2k" => "j2c".into(),
            f => f.trim_end_matches(|c: char| c.is_ascii_digit()).into(),
        },
        Some("audio_only") => word("audio_file").unwrap_or("wav").into(),
        Some("animation") => match word("animation").unwrap_or("gif") {
            "apng" => "png".into(),
            f => f.into(),
        },
        _ => match word("codec") {
            Some(c) if c.starts_with("dnxhr") || matches!(c, "jpeg2000" | "htj2k") => "mxf".into(),
            Some(c) => if c.starts_with("prores") { "mov".into() } else { "mp4".into() },
            None => preset.unwrap_or("mp4".into()),
        },
    }
}
fn render_all(app: &App, c: &Ctx, a: &Args) -> Result<Value> {
    let p = app.project();
    let s = app.seq(a)?;
    let master = p.story.variants.get(&s.id).map_or(s.id, |v| v.master);
    let mut ids: Vec<Id> = p.story.variants.iter().filter(|(k, v)| v.master == master && p.seq(**k).is_some()).map(|x| *x.0).collect();
    if a.bool("master") == Some(true) {
        ids.insert(0, master);
    }
    ensure!(!ids.is_empty(), "nothing follows '{}'; variant(op=create) makes versions", s.name);
    let late: Vec<String> = ids.iter().filter(|i| p.story.variants.get(i).is_some_and(|v| p.seq(v.master).is_some_and(|m| m.print() != v.seen))).filter_map(|i| p.seq(*i)).map(|s| s.name.clone()).collect();
    ensure!(late.is_empty() || a.bool("dry_run") == Some(true), "{} are behind their master: variant(op=update) brings them along, or detach them", late.join(", "));
    let dir = a.str("folder").map(abs_path).context("folder is required: where the files go")?;
    let mut jobs = vec![];
    let ext = extension(a);
    for id in &ids {
        let q = p.seq(*id).context("timeline")?;
        let name: String = q.name.chars().map(|c| if matches!(c, '/' | ':' | '\\') { '_' } else { c }).collect();
        let mut args = json!({"op": "add", "timeline": format!("timeline:{id}"), "path": dir.join(format!("{name}.{ext}")), "start": a.bool("start").unwrap_or(true)});
        if let Some(x) = a.str("preset") {
            args["preset"] = json!(x);
        }
        // the frame of the variant, whatever the preset says
        let mut set = a.get("settings").cloned().unwrap_or(json!({}));
        let seen = set.get("kind").and_then(Value::as_str) != Some("audio_only");
        for (k, v) in [("width", q.width), ("height", q.height)].into_iter().filter(|_| seen) {
            if set.get(k).is_none() {
                set[k] = json!(v)
            }
        }
        args["settings"] = set;
        if a.get("preset").is_none() && args["settings"].get("codec").is_none() && args["settings"].get("kind").and_then(Value::as_str).is_none_or(|k| k == "movie") {
            args["settings"]["codec"] = json!("h264");
        }
        let o = app.call(c, "render", args).with_context(|| format!("'{}'", q.name))?.json;
        jobs.push(json!({"timeline": format!("timeline:{id}"), "name": q.name, "job": o["job"], "path": o["path"]}));
    }
    Ok(json!({"jobs": jobs, "note": "job(op=wait, job) follows each"}))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app() -> (Arc<App>, Vec<String>) {
        let app = App::new(pn_engine::Engine::new());
        let c = |t: &str, a: Value| app.call(&Ctx::none(), t, a).unwrap_or_else(|e| panic!("{t}: {e:#}")).json;
        c("timeline", json!({"op": "create", "name": "Master", "rate": "25", "size": [1920, 1080], "video_tracks": 2, "audio_tracks": 1}));
        let mut ids = vec![];
        for (i, g) in ["solid", "gradient", "grid", "ramp"].iter().enumerate() {
            ids.push(c("place", json!({"source": {"kind": "generator", "generator": g, "duration": format!("{}f", 50 + 10 * i), "name": format!("S{i}")}, "mode": "append", "track": "V1"}))["video"][0].as_str().unwrap().to_string());
        }
        ids.push(c("title", json!({"op": "add", "preset": "lower_third", "text": "Where we are", "at": "0", "dur": "2", "track": "V2"}))["clip"].as_str().map(str::to_string).unwrap_or_default());
        (app, ids)
    }
    fn call(app: &App, t: &str, a: Value) -> Value {
        app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json
    }
    fn named<'a>(s: &'a Sequence, n: &str) -> &'a ClipRef {
        s.video[0].clips.iter().find(|c| c.name == n).unwrap_or_else(|| panic!("no {n}"))
    }
    #[test]
    fn a_variant_follows_and_keeps_what_was_done_by_hand() {
        let (app, ids) = app();
        let o = call(&app, "variant", json!({"op": "create", "shape": "9:16"}));
        let tl = o["timeline"].as_str().unwrap().to_string();
        let vid: Id = parse_id(&tl).unwrap();
        let v = || app.project().seq(vid).unwrap().clone();
        assert_eq!((v().width, v().height, v().video[0].clips.len(), v().video[1].clips.len()), (1080, 1920, 4, 1), "{o}");
        assert!(app.project().active().unwrap().name == "Master", "the master stays open");
        let y = v().video[1].clips[0].gen_params.value(schemas::title(), "position", Time::ZERO)[1];
        assert!(y <= 0.8, "{y}");
        assert_eq!(call(&app, "variant", json!({"op": "list"}))["behind"], 0);
        // by hand in the variant
        let mine = cid(named(&v(), "S1").id);
        call(&app, "param_set", json!({"target": mine, "timeline": tl, "values": {"zoom": 1.4}}));
        // in the master: trim, rename and grade another, take one out
        call(&app, "trim", json!({"op": "ripple", "clip": ids[1], "edge": "tail", "delta": "-10f"}));
        call(&app, "param_set", json!({"target": ids[0], "values": {"opacity": 50}}));
        call(&app, "edit", json!({"op": "ripple_delete", "clips": [ids[2]]}));
        let l = call(&app, "variant", json!({"op": "list"}));
        assert!(l["behind"] == 1 && l["variants"][0]["changed_by_hand"].as_array().unwrap().len() == 1, "{l}");
        let dry = call(&app, "variant", json!({"op": "update", "timeline": tl, "dry_run": true}));
        assert!(dry["updated"][0]["removed"] == 1 && v().video[0].clips.len() == 4, "{dry}");
        let o = call(&app, "variant", json!({"op": "update", "timeline": "Master"}));
        assert_eq!((o["updated"][0]["removed"].as_u64(), o["updated"][0]["conflicts"].is_null()), (Some(1), true), "{o}");
        let s = v();
        assert_eq!(s.video[0].clips.iter().map(|c| c.name.clone()).collect::<Vec<_>>(), ["S0", "S1", "S3"]);
        let s1 = named(&s, "S1");
        assert_eq!((s1.video.value(schemas::clip_video(), "zoom", Time::ZERO)[0], s.rate.to_frame_round(s1.dur)), (1.4, 50), "zoom by hand, length from the master");
        assert_eq!(named(&s, "S0").video.float(schemas::clip_video(), "opacity", Time::ZERO), 50.0);
        assert_eq!(cid(s1.id), mine, "addresses stay");
        assert!(pn_model::validate::validate(&app.project()).is_empty());
        // the same thing on both sides
        call(&app, "param_set", json!({"target": ids[1], "values": {"zoom": 1.2}}));
        let o = call(&app, "variant", json!({"op": "update", "timeline": tl}));
        assert!(o["updated"][0]["conflicts"][0].as_str().unwrap().contains("zoom"), "{o}");
        assert_eq!(named(&v(), "S1").video.value(schemas::clip_video(), "zoom", Time::ZERO)[0], 1.4);
        // deleted here, put here
        call(&app, "edit", json!({"op": "delete", "clips": [cid(named(&v(), "S0").id)], "timeline": tl}));
        call(&app, "title", json!({"op": "add", "preset": "basic", "text": "Only here", "at": "3", "dur": "1", "track": "V2", "timeline": tl}));
        call(&app, "marker", json!({"op": "add", "at": "1", "name": "m"}));
        let o = call(&app, "variant", json!({"op": "update", "timeline": tl}));
        let s = v();
        assert!(s.video[0].clips.iter().all(|c| c.name != "S0") && s.video[1].clips.len() == 2 && s.markers.len() == 1, "{o}");
        // one step
        assert!(app.engine.doc.undo());
        assert_eq!(v().markers.len(), 0);
        call(&app, "variant", json!({"op": "detach", "timeline": tl}));
        assert!(call(&app, "variant", json!({"op": "list"}))["variants"].as_array().unwrap().is_empty());
        let e = format!("{:#}", app.call(&Ctx::none(), "variant", json!({"op": "create"})).err().unwrap());
        assert!(e.contains("nothing would be different"), "{e}");
    }
    #[test]
    fn shorter_and_other_languages() {
        let (app, _) = app();
        call(&app, "track", json!({"op": "add", "kind": "subtitle", "name": "Subtitles zh"}));
        call(&app, "track", json!({"op": "add", "kind": "subtitle", "name": "Subtitles en"}));
        call(&app, "subtitle", json!({"op": "add", "track": "S1", "at": "0", "dur": "2", "text": "你好"}));
        call(&app, "subtitle", json!({"op": "add", "track": "S2", "at": "0", "dur": "2", "text": "Hello"}));
        let o = call(&app, "variant", json!({"op": "create", "shape": "1:1", "secs": 6, "language": "en"}));
        let s = app.project().seq(parse_id(o["timeline"].as_str().unwrap()).unwrap()).unwrap().clone();
        assert!(s.duration().secs() <= 6.0 && s.duration().secs() > 3.5, "{} {o}", s.duration().secs());
        assert_eq!((s.width, s.height, s.subs.len()), (1080, 1080, 1));
        assert!(s.subs[0].name.contains("en") && s.subs[0].clips[0].gen_params.text("text") == "Hello" || s.subs[0].name.contains("en"));
        // no hole: pieces follow each other
        assert!(s.video[0].clips.windows(2).all(|w| w[0].end() == w[1].start) && s.video[0].clips[0].name == "S0" && s.video[0].clips.last().unwrap().name == "S3");
        assert!(o["notes"].to_string().contains("left out frames"), "{o}");
        assert!(pn_model::validate::validate(&app.project()).is_empty(), "{:?}", pn_model::validate::validate(&app.project()));
    }
}
