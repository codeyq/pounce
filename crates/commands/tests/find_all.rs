//! What is found in timelines is what a scan of every clip, gap, marker, comment and caption finds: names and metadata, flags, gaps, missing media, the same
//! frames twice.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
struct Rng(u64);
impl Rng {
    fn n(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
    fn of<'a>(&mut self, v: &[&'a str]) -> &'a str {
        v[self.n(v.len() as u64) as usize]
    }
}
/// Words that stand nowhere but where they are put.
const WORDS: [&str; 6] = ["kestrel", "Ostrich", "heron", "沙丘", "marabou", "quetzal"];
fn project(r: &mut Rng) -> Project {
    let mut p = Project { name: "P".into(), ..Default::default() };
    let mut media = vec![];
    for i in 0..6 {
        let v = VideoStream { rate: R, duration: f(400), width: 1920, height: 1080, frames: 400, ..Default::default() };
        let a = AudioStream { sample_rate: 48000, channels: 2, duration: f(400), ..Default::default() };
        let mut m = MediaItem { name: format!("m{i}.mov"), path: format!("/nowhere/m{i}.mov"), info: MediaInfo { duration: f(400), video: vec![v], audio: vec![a], ..Default::default() }, offline: r.n(3) == 0, rating: r.n(6) as i8, ..Default::default() };
        if r.n(2) == 0 {
            m.keywords.push(r.of(&WORDS).into())
        }
        if r.n(3) == 0 {
            m.notes = format!("a note of {}", r.of(&WORDS))
        }
        if r.n(2) == 0 {
            m.flags = vec![[LabelColor::Pink, LabelColor::Green][r.n(2) as usize]]
        }
        media.push(p.add_media(m));
    }
    for t in 0..3 {
        let mut s = Sequence { name: if r.n(3) == 0 { format!("cut of {}", r.of(&WORDS)) } else { format!("t{t}") }, width: 1920, height: 1080, rate: R, ..Default::default() };
        for k in 0..5 {
            let kind = if k < 2 { TrackKind::Video } else if k < 4 { TrackKind::Audio } else { TrackKind::Subtitle };
            let (mut at, mut clips) = (0, vec![]);
            for _ in 0..3 + r.n(6) {
                at += if r.n(2) == 0 { 0 } else { r.n(30) as i64 };
                let len = 5 + r.n(60) as i64;
                let mut c = Clip { id: p.new_id(), start: f(at), dur: f(len), name: if r.n(5) == 0 { r.of(&WORDS).to_lowercase() } else { "c".into() }, note: if r.n(6) == 0 { r.of(&WORDS).into() } else { String::new() }, ..Default::default() };
                match kind {
                    TrackKind::Subtitle => {
                        c.kind = ClipKind::Title;
                        c.gen_params.set_text("text", &format!("says {}", r.of(&WORDS)));
                        (c.name, c.note) = ("s".into(), String::new());
                    }
                    _ => {
                        (c.media, c.src_in) = (media[r.n(6) as usize], f(r.n(300) as i64));
                        c.speed = [1.0, 1.0, 1.0, 2.0, 0.5][r.n(5) as usize];
                        c.reverse = r.n(8) == 0;
                        if kind == TrackKind::Video && r.n(7) == 0 {
                            (c.kind, c.media, c.src_in, c.speed, c.reverse) = (ClipKind::Title, 0, Time::ZERO, 1.0, false);
                            c.gen_params.set_text("text", r.of(&WORDS));
                        }
                        if r.n(6) == 0 {
                            c.markers.push(Marker { id: p.new_id(), t: f(1), dur: Time::ZERO, name: r.of(&WORDS).into(), note: String::new(), color: LabelColor::Blue, ..Default::default() })
                        }
                    }
                }
                if kind != TrackKind::Subtitle && r.n(6) == 0 {
                    c.flags = vec![[LabelColor::Pink, LabelColor::Olive][r.n(2) as usize]]
                }
                at += len;
                clips.push(Arc::new(c));
            }
            let track = Arc::new(Track { id: p.new_id(), kind, clips, ..Default::default() });
            match kind {
                TrackKind::Video => s.video.push(track),
                TrackKind::Audio => s.audio.push(track),
                _ => s.subs.push(track),
            }
        }
        for _ in 0..r.n(5) {
            s.markers.push(Marker { id: p.new_id(), t: f(r.n(200) as i64), dur: Time::ZERO, name: if r.n(2) == 0 { r.of(&WORDS).into() } else { "x".into() }, note: if r.n(3) == 0 { r.of(&WORDS).into() } else { String::new() }, color: LabelColor::Orange, ..Default::default() })
        }
        p.add_sequence(s);
    }
    p
}
type Found = BTreeSet<(String, Id, String, i64)>;
fn asked(app: &App, a: Value) -> Found {
    let mut a = a;
    a["op"] = json!("find");
    a["limit"] = json!(5000);
    let o = app.call(&Ctx::none(), "timeline_index", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}")).json;
    let n = o["found"].as_array().unwrap().len();
    assert_eq!(o["count"], n);
    let v: Found = o["found"].as_array().unwrap().iter().map(|x| (x["kind"].as_str().unwrap().to_string(), x["timeline"].as_str().unwrap()[9..].parse().unwrap(), x["id"].as_str().unwrap_or("").to_string() + x["track"].as_str().unwrap_or(""), x["frame"].as_i64().unwrap())).collect();
    assert_eq!(v.len(), n, "nothing twice");
    v
}
fn every(p: &Project, f: &mut dyn FnMut(&Sequence, &Track, &Clip)) {
    for s in p.sequences.values() {
        for t in s.video.iter().chain(&s.audio).chain(&s.subs) {
            t.clips.iter().for_each(|c| f(s, t, c))
        }
    }
}
fn fr(s: &Sequence, t: Time) -> i64 {
    s.rate.to_frame_round(t)
}
#[test]
fn what_is_found_is_what_a_scan_finds() {
    let mut r = Rng(5);
    let mut seen = std::collections::BTreeMap::<String, usize>::new();
    for case in 0..60 {
        let p = project(&mut r);
        let app = App::new(Engine::with(Document::new(p.clone())));
        // (a project that is opened looks for its media: what is missing is what is said here)
        let p = app.project();
        let mut check = |what: &str, got: Found, want: Found| {
            *seen.entry(what.to_string()).or_default() += want.len();
            assert_eq!(got, want, "{case}: {what}");
        };
        let key = |s: &Sequence, t: &Track, c: &Clip| (s.id, format!("clip:{}{}", c.id, s.track_label(t.id)), fr(s, c.start));
        for w in WORDS {
            let low = w.to_lowercase();
            let has = |x: &str| x.to_lowercase().contains(&low);
            let mut want = Found::new();
            every(&p, &mut |s, t, c| {
                let (a, b, n) = key(s, t, c);
                if t.kind == TrackKind::Subtitle {
                    if has(c.gen_params.text("text")) {
                        want.insert(("caption".into(), a, b, n));
                    }
                    return;
                }
                let m = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media);
                let own = has(&c.name) || has(&c.note) || c.kind == ClipKind::Title && has(c.gen_params.text("text")) || c.markers.iter().any(|k| has(&k.name) || has(&k.note));
                if own || m.is_some_and(|m| has(&m.name) || has(&m.notes) || m.keywords.iter().any(|k| has(k))) {
                    want.insert(("clip".into(), a, b, n));
                }
                for k in c.markers.iter().filter(|k| has(&k.name) || has(&k.note)) {
                    want.insert(("marker".into(), s.id, format!("marker:{}", k.id), fr(s, c.start) + 1 + fr(s, k.t - f(1))));
                }
            });
            for s in p.sequences.values() {
                if has(&s.name) {
                    want.insert(("timeline".into(), s.id, format!("timeline:{}", s.id), 0));
                }
                for k in s.markers.iter().filter(|k| has(&k.name) || has(&k.note)) {
                    want.insert(("marker".into(), s.id, format!("marker:{}", k.id), fr(s, k.t)));
                }
            }
            check("words", asked(&app, json!({"text": w})), want);
        }
        // gaps: frames of a picture track before its end that nothing covers, as runs
        let mut want = Found::new();
        for s in p.sequences.values() {
            for t in &s.video {
                let end = t.clips.iter().map(|c| fr(s, c.end())).max().unwrap_or(0);
                let covered: BTreeSet<i64> = t.clips.iter().flat_map(|c| fr(s, c.start)..fr(s, c.end())).collect();
                for n in (0..end).filter(|n| !covered.contains(n) && (*n == 0 || covered.contains(&(n - 1)))) {
                    want.insert(("gap".into(), s.id, s.track_label(t.id), n));
                }
            }
        }
        check("gaps", asked(&app, json!({"what": ["gaps"]})), want);
        // missing media; flags of a clip, or of its media
        let item = |c: &Clip| p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media).cloned();
        for what in ["offline", "flagged"] {
            let mut want = Found::new();
            every(&p, &mut |s, t, c| {
                let is = if what == "offline" { item(c).is_some_and(|m| m.offline) } else { !c.flags.is_empty() || item(c).is_some_and(|m| !m.flags.is_empty()) };
                if is {
                    let (a, b, n) = key(s, t, c);
                    want.insert((what.into(), a, b, n));
                }
            });
            check(what, asked(&app, json!({"what": [what]})), want);
        }
        let mut want = Found::new();
        every(&p, &mut |s, t, c| {
            if t.kind != TrackKind::Subtitle && (c.flags.contains(&LabelColor::Olive) || item(c).is_some_and(|m| m.flags.contains(&LabelColor::Olive))) {
                let (a, b, n) = key(s, t, c);
                want.insert(("clip".into(), a, b, n));
            }
        });
        check("flag:olive", asked(&app, json!({"text": "flag:olive", "what": ["clips"]})), want);
        let mut want = Found::new();
        every(&p, &mut |s, t, c| {
            if item(c).is_some_and(|m| m.rating >= 2 && (m.flags.contains(&LabelColor::Pink) || c.flags.contains(&LabelColor::Pink))) {
                let (a, b, n) = key(s, t, c);
                want.insert(("clip".into(), a, b, n));
            }
        });
        check("flag:pink", asked(&app, json!({"text": "flag:pink rating:>=2", "what": ["clips"]})), want);
        // the same frames twice, on tracks of one kind of one timeline
        let mut want = Found::new();
        for s in p.sequences.values() {
            for kind in [TrackKind::Video, TrackKind::Audio] {
                let all: Vec<(&TrackRef, &ClipRef)> = s.tracks().filter(|t| t.kind == kind).flat_map(|t| t.clips.iter().map(move |c| (t, c))).filter(|x| x.1.kind == ClipKind::Media).collect();
                for (i, (t, c)) in all.iter().enumerate() {
                    let (a, b) = c.source_range();
                    let twice = all.iter().enumerate().any(|(k, (_, o))| {
                        let (x, y) = o.source_range();
                        k != i && o.media == c.media && a < y && x < b
                    });
                    if twice {
                        let (a, b, n) = key(s, t, c);
                        want.insert(("repeated".into(), a, b, n));
                    }
                }
            }
        }
        check("repeated", asked(&app, json!({"what": ["repeated"]})), want.clone());
        // with words both count
        let w = WORDS[case % 6];
        let mut named = Found::new();
        for x in asked(&app, json!({"text": w, "what": ["clips"]})) {
            let y = ("repeated".to_string(), x.1, x.2, x.3);
            if want.contains(&y) {
                named.insert(y);
            }
        }
        check("repeated, with a word", asked(&app, json!({"text": w, "what": ["repeated"]})), named);
        // of one timeline
        let one = *p.sequences.keys().next().unwrap();
        let got = asked(&app, json!({"what": ["repeated"], "timeline": format!("timeline:{one}")}));
        check("of one timeline", got, want.into_iter().filter(|x| x.1 == one).collect());
    }
    assert!(seen.values().all(|n| *n > 60), "{seen:?}");
}
