//! Grades of one edit for the clips of another (color-trace): clips that show the same recording are found by timecode, by name or by how their pictures
//! look, every one with the rule that found it and what else it could be; a person chooses among these, and all of it is one step.
use super::*;
use crate::scan::{self, Look};
use conform::day;
use pn_model::edit as ed;
use std::collections::BTreeMap;

pub(super) const RULES: &[&str] = &["timecode", "name", "similarity"];
/// Pictures this alike show the same thing; from the second on nobody has to look.
const ALIKE: f32 = 0.93;
const SURE: f32 = 0.985;
/// Candidates that are told of a clip.
const TOLD: usize = 8;

/// A clip of the edit that the grades come from, as it fits another one.
#[derive(Clone)]
struct Fit {
    clip: Id,
    /// The higher the better; what differs less than `NEAR` fits equally well.
    rank: f64,
    /// Seconds of the recording that both show.
    overlap: f64,
    alike: Option<f32>,
    sure: bool,
    /// The clock alone says it, and no word of which recording it is: nobody takes it unasked.
    blind: bool,
}
const NEAR: f64 = 1e-3;
fn low(s: &str) -> String {
    file_stem(s).to_lowercase()
}
/// What names the recording of a clip.
struct Of<'a> {
    p: &'a Project,
    c: &'a Clip,
    m: Option<&'a MediaItem>,
    names: Vec<String>,
    reel: String,
    /// Seconds of its recording, and of the day where it has a timecode.
    source: (f64, f64),
    tc: Option<(f64, f64)>,
}
impl<'a> Of<'a> {
    fn new(p: &'a Project, c: &'a Clip) -> Of<'a> {
        let m = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media).map(|m| &**m);
        let (a, b) = c.source_range();
        let mut names: Vec<String> = m.map(|m| vec![low(&m.path), low(&m.name)]).unwrap_or_default();
        names.retain(|n| !n.is_empty());
        names.dedup();
        Of { p, c, m, names, reel: m.map(|m| m.field("reel").to_lowercase()).unwrap_or_default(), source: (a.secs(), b.secs()), tc: m.and_then(|m| day(m, a).zip(day(m, b))) }
    }
    /// 2: the same recording; 1: one of its names, or its reel.
    fn who(&self, o: &Of) -> u8 {
        let same = match (self.m, o.m) {
            (Some(a), Some(b)) => (std::ptr::eq(self.p, o.p) && a.id == b.id) || !a.path.is_empty() && a.path == b.path,
            (None, None) => std::ptr::eq(self.p, o.p) && self.c.sequence != 0 && self.c.sequence == o.c.sequence,
            _ => false,
        };
        // (a reel alone is many recordings: its timecode says which)
        match () {
            _ if same => 2,
            _ if self.names.iter().any(|n| o.names.contains(n)) => 1,
            _ if !self.reel.is_empty() && (self.reel == o.reel || o.names.contains(&self.reel)) || !o.reel.is_empty() && self.names.contains(&o.reel) => 1,
            _ => 0,
        }
    }
    /// Seconds of the recording that both show, below zero how far they are apart; by the timecode of the day, or where it is one recording by its own time.
    fn shared(&self, o: &Of, same: bool) -> Option<f64> {
        let of = |a: (f64, f64), b: (f64, f64)| a.1.min(b.1) - a.0.max(b.0);
        match (self.tc, o.tc) {
            (Some(a), Some(b)) => Some(of(a, b)),
            _ if same => Some(of(self.source, o.source)),
            _ => None,
        }
    }
    /// Whether one camera made both: by its model, and by its number where both have one. None: nothing is said of it.
    fn camera(&self, o: &Of) -> Option<bool> {
        let of = |m: &MediaItem, k: &str| m.info.meta.get(k).map(|v| v.trim().to_lowercase()).filter(|v| !v.is_empty());
        let (a, b) = (self.m?, o.m?);
        let both = |k: &str| of(a, k).zip(of(b, k)).map(|(x, y)| x == y);
        match (both("camera.model"), both("camera.serial")) {
            (Some(false), _) | (_, Some(false)) => Some(false),
            (_, Some(true)) => Some(true),
            _ => None,
        }
    }
    /// Nothing speaks against its being the recording that its name says: as long, as far as both say it.
    fn as_long(&self, o: &Of) -> bool {
        let long = |m: Option<&MediaItem>| m.map_or(0.0, |m| if m.info.is_still() { 0.0 } else { m.info.duration.secs() });
        let (a, b) = (long(self.m), long(o.m));
        a <= 0.0 || b <= 0.0 || (a - b).abs() <= 1.0
    }
    /// Seconds between what the heads of both show, where that can be told.
    fn later(&self, o: &Of) -> Option<f64> {
        let (a, b) = (self.c.source_time(self.c.start).secs(), o.c.source_time(o.c.start).secs());
        match (self.tc, o.tc) {
            // (as far apart as they are by the day)
            (Some(x), Some(y)) => Some((y.0 - x.0) + (b - o.source.0) - (a - self.source.0)),
            _ if self.who(o) == 2 => Some(b - a),
            _ => None,
        }
    }
}
/// The arguments that are of it alone.
pub(super) fn args() -> Value {
    json!({"from_seq": st("trace: the timeline whose grades are taken, timeline:3, or timeline:3@/path/of/a.pounce."),
        "to_seq": st("trace: the timeline that gets them (default the active one)."),
        "rules": json!({"type": "array", "items": {"type": "string", "enum": RULES}, "description": "trace: by what clips are found, the first that is sure (default timecode, name)."}),
        "choose": json!({"type": "array", "items": {"type": "object"}, "description": "trace: [{clip, from}] chosen by hand, from: null leaves the clip as it is."})})
}
/// What is compared by looking: three pictures of a clip, as the recording has them.
struct Looks<'a> {
    app: &'a App,
    seen: BTreeMap<(usize, Id, i64), Option<Look>>,
}
impl Looks<'_> {
    fn of(&mut self, p: &ProjectRef, c: &Clip) -> Vec<Look> {
        let Some(m) = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media) else { return vec![] };
        let (a, b) = c.source_range();
        let app = self.app;
        [0.25, 0.5, 0.75].iter().filter_map(|k| {
            let t = a + (b - a).mul_f64(*k);
            let key = (std::sync::Arc::as_ptr(p) as usize, m.id, t.0);
            self.seen.entry(key).or_insert_with(|| {
                let s = pn_render::RenderOpts::new(192, 108);
                view::media_frame(app, p, m, t, &s).ok().filter(|x| x.whole().is_ok()).map(|x| scan::look(&x.image, None).0)
            }).clone()
        }).collect()
    }
}
/// How alike two clips are: their likest pictures.
fn likeness(a: &[Look], b: &[Look]) -> Option<f32> {
    a.iter().flat_map(|x| b.iter().filter_map(move |y| scan::alike(x, y))).max_by(f32::total_cmp)
}
/// The grade of a clip without the numbers of its nodes: what two of them have in common.
fn content(c: &Clip) -> (Option<Grade>, Id) {
    (c.grade.as_deref().map(|g| differ::counted(g).0), c.group)
}
/// Fits by one rule, the best first.
/// `has`: the edit of the other one shows the recording of this one itself.
fn by(rule: &str, from: &[Of], to: &Of, has: &dyn Fn(&Of) -> bool, looks: &mut dyn FnMut(&Of, &Of) -> Option<f32>) -> Vec<Fit> {
    let mut v: Vec<Fit> = from.iter().filter_map(|f| {
        let who = f.who(to);
        let shared = f.shared(to, who == 2);
        let frame = 0.5 / 25.0;
        match rule {
            // the same moment of the same recording; without a word of which recording it is, of the same day
            "timecode" => {
                let n = shared.filter(|n| *n > frame)?;
                let blind = who == 0 && f.reel.is_empty() && to.reel.is_empty() && f.m.is_some() && to.m.is_some();
                // (another camera is another recording, the same one at the same moment is the same; and so is one whose edits have both)
                let one = if blind { f.camera(to) } else { None };
                if blind && (one == Some(false) || one.is_none() && has(f)) {
                    return None;
                }
                let sure = who > 0 || one == Some(true);
                (who > 0 || blind).then(|| Fit { clip: f.c.id, rank: who as f64 * 1e6 + n, overlap: n, alike: None, sure, blind: !sure })
            }
            "name" => {
                let called = !f.c.name.is_empty() && f.m.is_some() && to.m.is_some() && low(&f.c.name) == low(&to.c.name);
                if who == 0 && !called {
                    return None;
                }
                // what is shown of it, or is nearest
                let n = shared.unwrap_or(0.0).min(0.0);
                Some(Fit { clip: f.c.id, rank: who as f64 * 1e6 + n, overlap: shared.unwrap_or(0.0).max(0.0), alike: None, sure: who > 0 && shared.map_or(who == 2 || f.as_long(to), |n| n > 0.0), blind: false })
            }
            _ => {
                let k = looks(f, to).filter(|k| *k >= ALIKE)?;
                Some(Fit { clip: f.c.id, rank: k as f64, overlap: shared.unwrap_or(0.0).max(0.0), alike: Some(k), sure: k >= SURE, blind: false })
            }
        }
    }).collect();
    v.sort_by(|a, b| b.rank.total_cmp(&a.rank));
    v
}
/// The timeline, and the project that it is in, of "timeline:3" or "timeline:3@/path/of/a.pounce".
fn edit(app: &App, s: &str) -> Result<(ProjectRef, SequenceRef, bool)> {
    let (what, file) = s.split_once('@').map_or((s, None), |(a, b)| (a, Some(b)));
    let id = parse_id(what.trim()).with_context(|| format!("'{s}' is no timeline: timeline:3, or timeline:3@/path/of/a/project.pounce"))?;
    let (p, own) = match file {
        None => (app.project(), true),
        Some(f) => (std::sync::Arc::new(differ::project(app, f.trim())?), false),
    };
    let q = p.seq(id).cloned().with_context(|| format!("no {what}; timelines: {}", p.sequences.values().map(|q| format!("timeline:{} {}", q.id, q.name)).collect::<Vec<_>>().join(", ")))?;
    Ok((p, q, own))
}
/// Clips of the picture that can be graded, in the order of time.
fn shown(q: &Sequence) -> Vec<&Clip> {
    let mut v: Vec<&Clip> = q.video.iter().flat_map(|t| &t.clips).filter(|c| matches!(c.kind, ClipKind::Media | ClipKind::Compound | ClipKind::Multicam)).map(|c| &**c).collect();
    v.sort_by_key(|c| c.start);
    v
}
pub(super) fn trace(app: &App, x: &Ctx, a: &Args) -> Result<Out> {
    if let Some(v) = a.get("choose").filter(|v| !v.is_null()) {
        ensure!(v.as_array().is_some_and(|l| l.iter().all(|c| c["clip"].is_string() || c["clip"].is_u64())), "choose: [{{clip, from}}, ...], not {v}");
    }
    let (from_p, from, own) = edit(app, a.need("from_seq")?)?;
    let p = app.project();
    let to = match a.str("to_seq") {
        Some(t) => p.seq(parse_id(t).with_context(|| format!("to_seq: '{t}' is no timeline (timeline:3)"))?).cloned().with_context(|| format!("no {t}"))?,
        None => app.seq(a)?,
    };
    ensure!(!(own && from.id == to.id), "from_seq and to_seq are the same timeline: nothing is traced");
    let mut rules = a.strings("rules");
    if rules.is_empty() {
        rules = vec!["timecode".into(), "name".into()]
    }
    rules.dedup();
    let asked: Option<Vec<Id>> = if a.get("clips").is_some() { Some(a.need_clips("clips", app, &to)?) } else { None };
    // what was chosen by hand
    let mut chosen: BTreeMap<Id, Option<Id>> = BTreeMap::new();
    for c in a.list("choose") {
        let id = |k: &str| c.get(k).filter(|v| !v.is_null()).map(|v| v.as_u64().or(v.as_str().and_then(parse_id)).with_context(|| format!("choose: '{k}' is no clip: {v}"))).transpose();
        let clip = id("clip")?.context("choose: {clip, from}: the clip is missing")?;
        ensure!(to.clip(clip).is_some(), "choose: no clip:{clip} in timeline:{}", to.id);
        let f = id("from")?;
        ensure!(f.is_none_or(|f| from.clip(f).is_some()), "choose: no clip:{} in timeline:{} that the grades come from", f.unwrap_or(0), from.id);
        chosen.insert(clip, f);
    }
    let sources: Vec<Of> = shown(&from).into_iter().map(|c| Of::new(&from_p, c)).collect();
    let locked: Vec<Id> = to.video.iter().filter(|t| t.locked).flat_map(|t| t.clips.iter().map(|c| c.id)).collect();
    let goals: Vec<&Clip> = shown(&to).into_iter().filter(|c| asked.as_ref().is_none_or(|v| v.contains(&c.id))).collect();
    let mut looks = Looks { app, seen: BTreeMap::new() };
    let all: Vec<Of> = shown(&to).into_iter().map(|c| Of::new(&p, c)).collect();
    let mut rows = vec![];
    // (clip, the clip that its grade comes from, seconds between their heads)
    let mut take: Vec<(Id, Id, Option<f64>)> = vec![];
    let (mut matched, mut none, mut to_choose, mut check) = (0, 0, 0, vec![]);
    for (i, c) in goals.iter().enumerate() {
        ensure!(!(x.cancelled)(), "cancelled");
        (x.progress)(i as f64 / goals.len().max(1) as f64, &c.name);
        let of = Of::new(&p, c);
        let mut found: Vec<(&str, Vec<Fit>)> = vec![];
        for r in &rules {
            // (looking at pictures is for what the words do not say)
            if found.iter().any(|f| f.1[0].sure) && r == "similarity" {
                continue;
            }
            let has = |f: &Of| all.iter().any(|t| t.who(f) == 2) || sources.iter().any(|s| s.who(&of) == 2);
            let v = by(r, &sources, &of, &has, &mut |f, t| {
                let (u, w) = (looks.of(&from_p, f.c), looks.of(&p, t.c));
                likeness(&u, &w)
            });
            if !v.is_empty() {
                found.push((RULES.iter().find(|x| *x == r).copied().unwrap_or(""), v))
            }
        }
        // the first rule that is sure, else the first that says anything
        let best = found.iter().position(|f| f.1[0].sure).or(if found.is_empty() { None } else { Some(0) });
        let hand = chosen.get(&c.id);
        let mut row = json!({"clip": cid(c.id), "name": c.name});
        let source = |id: Id| sources.iter().find(|s| s.c.id == id);
        let graded = |id: Id| from.clip(id).is_some_and(|c| c.grade.is_some() || own && c.group != 0);
        let mut candidates: Vec<(&str, &Fit)> = vec![];
        for (r, v) in &found {
            for f in v {
                if candidates.len() < TOLD && !candidates.iter().any(|c| c.1.clip == f.clip) {
                    candidates.push((r, f))
                }
            }
        }
        row["candidates"] = candidates.iter().map(|(r, f)| {
            let mut o = json!({"from": cid(f.clip), "name": source(f.clip).map(|s| &s.c.name), "at": source(f.clip).map(|s| tc(&from, s.c.start)), "rule": r, "overlap": (f.overlap * 1000.0).round() / 1000.0, "graded": graded(f.clip)});
            if let Some(k) = f.alike {
                o["alike"] = json!((k as f64 * 1000.0).round() / 1000.0)
            }
            o
        }).collect();
        // of several that fit equally well those with one grade are one
        let (state, pick) = match (hand, best) {
            (Some(None), _) => ("left", None),
            (Some(Some(f)), _) => ("chosen", Some(*f)),
            (None, None) => ("none", None),
            (None, Some(b)) => {
                let v = &found[b].1;
                let near = if found[b].0 == "similarity" { 0.02 } else { NEAR };
                let ties: Vec<&Fit> = v.iter().filter(|f| v[0].rank - f.rank <= near).collect();
                let first = from.clip(v[0].clip).map(|c| content(c));
                row["rule"] = json!(found[b].0);
                row["sure"] = json!(v[0].sure);
                if v[0].blind || ties.iter().any(|f| from.clip(f.clip).map(|c| content(c)) != first) { ("choose", None) } else { ("matched", Some(v[0].clip)) }
            }
        };
        row["state"] = json!(if locked.contains(&c.id) && pick.is_some() { "locked" } else { state });
        match (state, pick) {
            ("choose", _) => to_choose += 1,
            ("none", _) => none += 1,
            _ => matched += pick.is_some() as usize,
        }
        if let Some(f) = pick {
            row["from"] = json!(cid(f));
            row["graded"] = json!(graded(f));
            if state == "matched" && row["sure"] == false {
                check.push(cid(c.id))
            }
            // a clip without a grade has none to give
            if graded(f) && !locked.contains(&c.id) {
                let same = source(f).filter(|s| s.c.speed == c.speed && s.c.reverse == c.reverse && s.c.remap.is_empty() && c.remap.is_empty() && !c.freeze && !s.c.freeze);
                take.push((c.id, f, same.and_then(|s| s.later(&of)).map(|d| d / c.speed.max(1e-6) * if c.reverse { -1.0 } else { 1.0 })))
            }
        }
        rows.push(row)
    }
    let mut o = json!({"from": format!("timeline:{}", from.id), "to": format!("timeline:{}", to.id), "rules": rules, "clips": goals.len(), "matched": matched, "to_choose": to_choose, "unmatched": none, "check": check, "rows": rows});
    if take.is_empty() {
        o["traced"] = json!(0);
        return Ok(o.into());
    }
    let (mut groups, mut mattes) = (0, 0);
    let (_, info) = app.mutate(a, "Trace grades", |q| {
        (groups, mattes) = (0, 0);
        for (c, f, later) in &take {
            let src = from.clip(*f).context("the clip is gone")?;
            if let Some(g) = &src.grade {
                let mut g = Grade::clone(g);
                if !own {
                    // what the other project knows alone does not come along
                    g = ed::own_nodes(&g);
                    mattes += pn_model::mattes::without(&mut g);
                    let spaces = pn_model::own_spaces::definitions(&pn_model::own_spaces::of_one_grade(&g));
                    crate::spaces_came::with_grade(q, &g, &spaces)
                }
                let origin = src.key_origin + Time::from_secs(later.unwrap_or(0.0));
                ed::set_grade(q, to.id, &[*c], &g, Some(origin))?
            }
            if own && src.group != 0 {
                groups += 1;
                q.clip_mut(to.id, *c)?.group = src.group
            }
        }
        Ok(())
    })?;
    if mattes > 0 {
        crate::value::warn(format!("{mattes} external matte(s) are of the other project and do not come along"))
    }
    let head: Vec<String> = take.iter().filter(|t| t.2.is_none() && from.clip(t.1).and_then(|c| c.grade.as_ref()).is_some_and(|g| g.nodes.iter().any(|n| n.params.any_animated()))).map(|t| cid(t.0)).collect();
    if !head.is_empty() {
        o["keys_from_the_head"] = json!(head)
    }
    o["traced"] = json!(take.len());
    o["groups"] = json!(groups);
    Ok(with(info, o).into())
}
