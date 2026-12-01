//! The clip strip (`strip`): its filters and orders against a plain model of random timelines, and the selectors of agents against the filters.
use pn_base::*;
use pn_commands::strip::{self, Filter, Order};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Arc;

struct Rng(u64);
impl Rng {
    fn n(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n as u64) as usize
    }
    fn one<T: Clone>(&mut self, v: &[T]) -> T {
        v[self.n(v.len())].clone()
    }
    fn chance(&mut self, pct: usize) -> bool {
        self.n(100) < pct
    }
}
const CAMERAS: [&str; 4] = ["", "NIKON Z f", "ILCE-7RM5", "Osmo Pocket 4"];
const SPACES: [&str; 4] = ["nlog", "slog3-sgamut3cine", "dlogm", ""];
const COLORS: [LabelColor; 4] = [LabelColor::None, LabelColor::Pink, LabelColor::Teal, LabelColor::Green];
fn flags(r: &mut Rng) -> Vec<LabelColor> {
    let n = r.n(3);
    flags_of((0..n).map(|_| r.one(&COLORS)).collect::<Vec<_>>())
}
fn project(r: &mut Rng) -> Project {
    let mut p = Project::default();
    let rates = [FrameRate::new(25, 1), FrameRate::new(24000, 1001), FrameRate::new(60, 1)];
    let media: Vec<Id> = (0..6)
        .map(|i| {
            let rate = r.one(&rates);
            let mut info = MediaInfo { duration: Time::SECOND * 600, color_space: r.one(&SPACES).into(), reel: r.one(&["", "A001", "B002"]).into(), ..Default::default() };
            if !r.chance(25) {
                info.start_tc = Some(r.n(30) as i64 * rate.nominal() as i64);
                info.tc_rate = Some(rate);
            }
            let cam = r.one(&CAMERAS);
            if !cam.is_empty() {
                info.meta.insert("camera.model".into(), cam.into());
            }
            p.add_media(MediaItem { name: format!("M{i}"), path: format!("/m{i}.mov"), info, flags: flags(r), color_space_override: if r.chance(20) { "rec709".into() } else { String::new() }, ..Default::default() })
        })
        .collect();
    let mut q = Sequence { name: "T".into(), rate: rates[0], ..Default::default() };
    for t in 0..3 {
        let mut clips = vec![];
        let mut at = Time::ZERO;
        for _ in 0..r.n(9) {
            at += Time::SECOND * r.n(3) as i64;
            let kind = r.one(&[ClipKind::Media, ClipKind::Media, ClipKind::Media, ClipKind::Generator, ClipKind::Adjustment]);
            let mut c = Clip { id: p.new_id(), kind, start: at, dur: Time::SECOND, src_in: Time::SECOND * r.n(20) as i64, label: r.one(&COLORS), flags: flags(r), ..Default::default() };
            match kind {
                ClipKind::Media => c.media = r.one(&media),
                ClipKind::Generator => c.generator = "solid".into(),
                _ => {}
            }
            let mut n = Node { id: p.new_id(), ..Default::default() };
            let mut g = match r.n(7) {
                0 => None,
                1 => Some(vec![]),
                2 => Some(vec![("exposure", 0.3)]),
                3 => Some(vec![("saturation", 1.4)]),
                4 => Some(vec![("qual_on", 1.0)]),
                // not a value that does anything by itself
                5 => Some(vec![("qual_inout", 0.5)]),
                _ => {
                    n.windows.push(Window { id: p.new_id(), ..Default::default() });
                    Some(vec![])
                }
            }
            .map(|v| {
                for (k, x) in v {
                    n.params.set_f(schemas::node(), k, x).unwrap();
                }
                Grade { output: n.id, nodes: vec![n], ..Default::default() }
            });
            if let Some(g) = g.as_mut().filter(|_| r.chance(15)) {
                // curves are a grade, too
                g.nodes[0].curves.get_mut(CurveKind::Y).push([0.5, 0.6]);
            }
            c.grade = g.map(Arc::new);
            at += c.dur;
            clips.push(Arc::new(c));
        }
        q.video.push(Arc::new(Track { id: p.new_id(), clips, muted: t == 1 && r.chance(40), ..Default::default() }));
    }
    let id = p.add_sequence(q);
    p.active_sequence = id;
    p
}
/// What a person would say is graded, from the clip itself.
fn graded(c: &Clip) -> bool {
    let Some(g) = &c.grade else { return false };
    let n = &g.nodes[0];
    let set = |k: &str| !n.params.is_default(k);
    set("exposure") || set("saturation") || set("qual_on") || !n.windows.is_empty() || !n.curves.get(CurveKind::Y).is_empty()
}
fn every(p: &Project) -> Vec<Filter> {
    let mut v = vec![Filter::All, Filter::Ungraded, Filter::Graded, Filter::Windows, Filter::Flag(None)];
    v.extend(COLORS.map(Filter::Label));
    v.extend(COLORS[1..].iter().map(|c| Filter::Flag(Some(*c))));
    v.extend(CAMERAS.map(|c| Filter::Camera(c.into())));
    v.extend(p.media.values().map(|m| Filter::Space(m.color_space().into())));
    v
}
#[test]
fn filters_are_the_model() {
    let mut kept = std::collections::BTreeMap::<String, usize>::new();
    for seed in 0..200 {
        let mut r = Rng(seed * 7919 + 1);
        let p = project(&mut r);
        let q = p.active().unwrap().clone();
        // the programme: what lies on tracks that are seen, by time, lower tracks first
        let mut all: Vec<&ClipRef> = vec![];
        for k in 0..20 {
            for t in q.video.iter().filter(|t| !t.muted) {
                all.extend(t.clips.iter().filter(|c| c.start == Time::SECOND * k));
            }
        }
        let late: Vec<&ClipRef> = q.video.iter().filter(|t| !t.muted).flat_map(|t| &t.clips).filter(|c| c.start >= Time::SECOND * 20).collect();
        for f in every(&p) {
            let (got, total) = strip::shots(&p, &q, &f, Order::Record);
            assert_eq!(total, all.len() + late.len());
            let media = |c: &Clip| p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media);
            let wants = |c: &Clip| match &f {
                Filter::All => true,
                Filter::Graded => graded(c),
                Filter::Ungraded => !graded(c),
                Filter::Windows => c.grade.as_ref().is_some_and(|g| !g.nodes[0].windows.is_empty()),
                Filter::Label(l) => c.label == *l,
                Filter::Flag(None) => !c.flags.is_empty() || media(c).is_some_and(|m| !m.flags.is_empty()),
                Filter::Flag(Some(x)) => c.flags.contains(x) || media(c).is_some_and(|m| m.flags.contains(x)),
                Filter::Camera(x) => media(c).and_then(|m| m.info.meta.get("camera.model")).map_or("", String::as_str) == x,
                Filter::Space(x) => media(c).is_some_and(|m| {
                    let s = if m.color_space_override.is_empty() { &m.info.color_space } else { &m.color_space_override };
                    if s.is_empty() { x == "rec709" } else { s == x }
                }),
            };
            let want: Vec<Id> = all.iter().filter(|c| wants(c)).map(|c| c.id).collect();
            let ids: Vec<Id> = got.iter().map(|x| x.clip.id).filter(|i| !late.iter().any(|c| c.id == *i)).collect();
            assert_eq!(ids, want, "seed {seed} {f:?}");
            let n_late = late.iter().filter(|c| wants(c)).count();
            assert_eq!(got.len() - ids.len(), n_late, "seed {seed} {f:?}");
            // numbers are those of the programme, whatever is left out
            assert!(got.iter().all(|x| all.get(x.number - 1).is_none_or(|c| c.id == x.clip.id)), "seed {seed} {f:?}");
            *kept.entry(format!("{f:?}")).or_default() += got.len();
        }
    }
    assert!(kept.values().all(|n| *n > 20), "every filter had something to keep: {kept:?}");
}
#[test]
fn source_order_is_that_of_the_recordings() {
    let mut moved = 0;
    for seed in 0..200 {
        let mut r = Rng(seed * 104729 + 3);
        let p = project(&mut r);
        let q = p.active().unwrap().clone();
        let (rec, _) = strip::shots(&p, &q, &Filter::All, Order::Record);
        let (src, _) = strip::shots(&p, &q, &Filter::All, Order::Source);
        let set = |v: &[strip::Shot]| v.iter().map(|x| (x.clip.id, x.number, x.track)).collect::<BTreeSet<_>>();
        assert_eq!(set(&rec), set(&src), "the same clips with the same numbers");
        // timecode of the first frame that is used, in seconds as they are written
        let at = |c: &Clip| -> Option<f64> {
            let m = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media)?;
            let Some(tc) = m.info.start_tc else { return Some(c.src_in.secs() * m.info.tc_rate.map_or(1.0, |r| r.fps() / r.nominal() as f64)) };
            let r = m.info.tc_rate.unwrap();
            Some((tc as f64 + c.src_in.secs() * r.fps()) / r.nominal() as f64)
        };
        for w in src.windows(2) {
            match (at(&w[0].clip), at(&w[1].clip)) {
                (Some(a), Some(b)) => assert!(a <= b + 1e-4, "seed {seed}: {a} before {b}"),
                (None, Some(_)) => panic!("seed {seed}: what was not recorded stands before a recording"),
                (None, None) => assert!(w[0].number < w[1].number, "they keep the order of the programme"),
                _ => {}
            }
        }
        moved += (rec.iter().zip(&src).any(|(a, b)| a.clip.id != b.clip.id)) as usize;
    }
    assert!(moved > 100, "{moved}");
}
/// Agents get the same sets by selectors, and the same order.
#[test]
fn agents_get_what_the_strip_shows() {
    let (mut some, mut none) = (0, 0);
    for seed in 0..40 {
        let mut r = Rng(seed * 31 + 5);
        let p = project(&mut r);
        let q = p.active().unwrap().clone();
        let app = App::new(Engine::with(Document::new(p.clone())));
        let call = |a: Value| app.call(&Ctx::none(), "timeline_get", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}")).json;
        let visible: Vec<Id> = strip::shots(&p, &q, &Filter::All, Order::Record).0.iter().map(|x| x.clip.id).collect();
        let name = |c: LabelColor| json!(c).as_str().unwrap().to_string();
        for f in every(&p) {
            let sel = match &f {
                Filter::All => "all".to_string(),
                Filter::Graded => "graded".into(),
                Filter::Ungraded => "ungraded".into(),
                Filter::Label(c) => format!("label:{}", name(*c)),
                Filter::Flag(None) => "flag:any".into(),
                Filter::Flag(Some(c)) => format!("flag:{}", name(*c)),
                Filter::Camera(c) if !c.is_empty() => format!("camera:{c}"),
                Filter::Space(s) => format!("space:{s}"),
                _ => continue,
            };
            let (want, _) = strip::shots(&p, &q, &f, Order::Source);
            let want: Vec<String> = want.iter().map(|x| format!("clip:{}", x.clip.id)).collect();
            let a = json!({"clips": [sel], "events": "source", "limit": 5000});
            let o = match app.call(&Ctx::none(), "timeline_get", a) {
                Ok(o) => o.json,
                // what fits nothing is said, not answered with everything
                Err(e) => {
                    assert!(want.is_empty() && format!("{e:#}").contains("matched no clips"), "seed {seed} {sel}: {e:#}");
                    none += 1;
                    continue;
                }
            };
            let got: Vec<&str> = o["source_order"].as_array().unwrap().iter().map(|x| x["clip"].as_str().unwrap()).collect();
            assert_eq!(got, want, "seed {seed} {sel}");
            some += 1;
        }
        let o = call(json!({"events": "source", "limit": 5000}));
        assert_eq!(o["source_order"].as_array().unwrap().len(), visible.len());
    }
    assert!(some > 300 && none > 40, "{some} {none}");
}
