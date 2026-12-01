//! `qc op=scan`: one pass over a timeline or a file, all rules (out-qc).
use super::*;
use crate::scan::{self, Fault, Limits, RULES};

/// Faults of one answer at most; the others are counted.
const MOST: usize = 200;
/// Hours that are looked at in one call, at most: every picture of them is kept in mind.
pub(super) const HOURS: f64 = 6.0;
/// What is scanned: frames [from, to) of a timeline of the project, or a file as a timeline of its own.
pub(super) struct Subject {
    pub project: ProjectRef,
    pub seq: SequenceRef,
    pub range: (i64, i64),
    pub file: Option<MediaItem>,
}
impl Subject {
    pub fn fps(&self) -> f64 {
        self.seq.rate.fps().max(1.0)
    }
    pub fn times(&self) -> (Time, Time) {
        let r = self.seq.rate;
        (r.from_frame(self.range.0), r.from_frame(self.range.1).min(self.seq.duration().max(Time(1))))
    }
    pub fn at(&self, f: i64) -> Value {
        json!(tc(&self.seq, self.seq.rate.from_frame(f)))
    }
}
/// A range of a programme, by from and to in seconds, frames or timecode of it.
fn ranged(a: &Args, app: &App, q: &SequenceRef, file: bool) -> Result<(i64, i64)> {
    let (from, to) = if file { (a.dur("from", q.rate)?, a.dur("to", q.rate)?) } else { crate::there::range(app, a, q)? };
    let all = q.frame_count();
    let f = |t: Option<Time>, d: i64| t.map_or(d, |t| q.rate.to_frame_round(t)).clamp(0, all);
    let r = (f(from, 0), f(to, all));
    ensure!(r.1 > r.0, "nothing to look at: the range is empty");
    let h = q.rate.from_frame(r.1 - r.0).secs() / 3600.0;
    ensure!(h <= HOURS, "{h:.1} hours are too much for one scan, at most {HOURS}: from and to name a part of it");
    Ok(r)
}
/// A timeline (default: the active one), a media item, or a file.
pub(super) fn subject(app: &App, a: &Args) -> Result<Subject> {
    ensure!([a.get("path"), a.get("media"), a.get("timeline")].iter().flatten().count() <= 1, "give path, media or timeline, one of them");
    let path = match (a.str("path"), a.get("media")) {
        (Some(p), _) => Some(abs_path(p)),
        (_, Some(_)) => {
            let (id, p) = (a.id("media")?, app.project());
            let m = p.media.get(&id).with_context(|| format!("no media:{id}"))?;
            Some(std::path::PathBuf::from(&m.path))
        }
        _ => None,
    };
    let Some(path) = path else {
        let seq = app.seq(a)?;
        ensure!(seq.frame_count() > 0, "'{}' is empty", seq.name);
        let range = ranged(a, app, &seq, false)?;
        return Ok(Subject { project: app.project(), seq, range, file: None });
    };
    ensure!(path.is_file(), "{} is not there", path.display());
    let (m, project, seq) = scan::file(app, &path).with_context(|| format!("{} cannot be read", path.display()))?;
    let range = ranged(a, app, &seq, true)?;
    Ok(Subject { project, seq, range, file: Some(m) })
}
pub(super) fn limits(a: &Args) -> Result<Limits> {
    let known = serde_json::to_value(Limits::default())?;
    let Some(v) = a.get("limits") else { return Ok(Limits::default()) };
    for k in v.as_object().into_iter().flat_map(|o| o.keys()) {
        ensure!(known.get(k).is_some(), "limits: there is no '{k}'. Limits of a scan: {}", known.as_object().map_or(String::new(), |o| o.keys().cloned().collect::<Vec<_>>().join(", ")));
    }
    serde_json::from_value(v.clone()).context("limits are numbers")
}
/// The rules that were asked for; without any, all.
fn rules(a: &Args) -> Result<Vec<&'static str>> {
    let want = a.strings("rules");
    for r in &want {
        ensure!(RULES.iter().any(|x| x.0 == r), "there is no rule '{r}'. Rules: {}", RULES.map(|x| x.0).join(", "));
    }
    Ok(RULES.iter().map(|r| r.0).filter(|r| want.is_empty() || want.iter().any(|w| w == r)).collect())
}
const SEEN: [&str; 4] = ["black", "flash", "frozen", "levels"];
const HEARD: [&str; 3] = ["clipping", "silence", "phase"];
/// Whether something should be heard.
fn sounds(p: &Project, q: &Sequence) -> bool {
    q.audio.iter().filter(|t| !t.muted).flat_map(|t| &t.clips).any(|c| c.enabled && (c.is_nested() || p.media.get(&c.media).is_some_and(|m| m.info.has_audio())))
}
/// Everything that is wrong with it. `told`: how far it is, 0 to 1, of what.
pub(super) fn faults(app: &App, s: &Subject, lim: &Limits, want: &[&str], told: &dyn Fn(f64, &str) -> bool) -> Result<Vec<Fault>> {
    let (p, q, r) = (&s.project, &s.seq, s.range);
    let has = |l: &[&str]| l.iter().any(|x| want.contains(x));
    let pictures = (q.video.iter().any(|t| !t.clips.is_empty())) && (has(&SEEN) || s.file.is_some() && has(&["offline", "duplicate", "short"]));
    let hears = !q.audio.is_empty() && has(&HEARD);
    let share = if pictures && hears { 0.85 } else if pictures { 1.0 } else { 0.0 };
    let (runs, gaps) = seen::runs(q, r.0, r.1);
    let shown = scan::Shown { runs, gaps };
    let mut v = scan::laid(p, q, &shown, r, lim);
    v.extend(scan::inside(p, q, r, lim));
    if s.file.is_some() {
        // a file has no clips: what it lacks is seen
        v.clear()
    }
    if pictures {
        let far = |x: f64| told(x * share, "looking at every picture");
        let l = if s.file.is_some() { scan::looks(&app.engine, p, q, r, &far)? } else { scan::looks_in(&app.engine, p, q, r, "", &scan::known(p, q, &shown), &far)? };
        let still = scan::stands(p, &shown);
        // a file may hold a still picture too, for as long as it likes: one that never moves is one
        let never = s.file.is_some() && l.iter().skip(1).all(|x| x.change < lim.still);
        v.extend(scan::seen(&l, r.0, s.fps(), lim, &|f| never || still.iter().any(|x| (x.0..x.1).contains(&f))));
        if s.file.is_some() {
            v.extend(scan::repeated(&l, r.0, lim));
            v.extend(scan::shots(&l, r.0, lim))
        } else {
            v.extend(scan::dips(&l, r.0, s.fps(), &shown.runs.iter().map(|x| (x.start, x.end)).collect::<Vec<_>>()));
            // what a transition does is meant
            let made = scan::made(q);
            v.retain(|f| !(matches!(f.rule, "flash" | "black") && made.iter().any(|m| f.from >= m.0 - 1 && f.to <= m.1 + 1)))
        }
    }
    if hears {
        let h = scan::sounds(&app.engine, p, q, s.times(), &mut |_| {}, &|x| told(share + x * (1.0 - share), "listening to every sample"))?;
        v.extend(scan::listened(&h, r.0, s.fps(), lim, sounds(p, q)))
    }
    if s.file.is_none() && want.contains(&"captions") {
        for (id, from, to, kind, value, limit) in super::super::subtitles::faults(q) {
            let (a, b) = (q.rate.to_frame_round(from), q.rate.to_frame_round(to));
            if a < r.1 && b > r.0 {
                v.push(Fault::new("captions", a, b, value, limit, format!("{kind}: {value} (limit {limit})")).of(&[id]))
            }
        }
    }
    if let Some(m) = s.file.as_ref().filter(|_| want.contains(&"captions")) {
        let path = std::path::Path::new(&m.path);
        for (n, t) in pn_media::words(path).map(|w| w.streams).unwrap_or_default().iter().enumerate().filter(|t| t.1.readable) {
            for (from, to, kind, value, limit) in super::super::subtitles::faults_of(&pn_media::cues(path, n as u32)?, &t.language, q.rate) {
                let (a, b) = (q.rate.to_frame_round(from), q.rate.to_frame_round(to));
                if a < r.1 && b > r.0 {
                    v.push(Fault::new("captions", a, b, value, limit, format!("subtitles {} {}: {kind}: {value} (limit {limit})", n + 1, t.language)))
                }
            }
            // one that stands longer than the movie is seen no more
            for (a, b, _) in pn_media::cues(path, n as u32)? {
                if q.rate.to_frame_round(a) >= q.frame_count() {
                    v.push(Fault::new("captions", q.frame_count() - 1, q.frame_count(), a.secs(), q.duration().secs(), format!("subtitles {}: one begins at {:.2} s, behind the end ({:.2} s)", n + 1, a.secs(), b.secs())))
                }
            }
        }
    }
    // (what one of them says of another one counts whether it is asked for or not)
    let mut v = scan::settled(v);
    v.retain(|f| want.contains(&f.rule));
    Ok(v)
}
pub(super) fn list(s: &Subject, v: &[Fault]) -> Value {
    let one = |f: &Fault| {
        let mut o = json!({"rule": f.rule, "at": s.at(f.from), "frame": f.from, "frames": f.to - f.from, "value": r3(f.value), "limit": r3(f.limit), "text": f.text});
        if !f.clips.is_empty() {
            o["clips"] = f.clips.iter().map(|c| cid(*c)).collect()
        }
        o
    };
    v.iter().take(MOST).map(one).collect()
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let (lim, want) = (limits(a)?, rules(a)?);
    let s = subject(app, a)?;
    let v = faults(app, &s, &lim, &want, &|x, what| {
        (c.progress)(x, what);
        !(c.cancelled)()
    })?;
    let mut by: std::collections::BTreeMap<&str, usize> = Default::default();
    v.iter().for_each(|f| *by.entry(f.rule).or_default() += 1);
    let mut o = json!({
        "pass": v.is_empty(), "looked_at": {"frames": s.range.1 - s.range.0, "from": s.at(s.range.0), "seconds": r3((s.range.1 - s.range.0) as f64 / s.fps())},
        "rules": want, "faults": list(&s, &v), "by_rule": by, "limits": lim,
    });
    match &s.file {
        Some(m) => o["path"] = json!(m.path),
        None => (o["timeline"], o["rev"]) = (json!(format!("timeline:{}", s.seq.id)), json!(app.engine.doc.revision())),
    }
    if v.len() > MOST {
        o["more"] = json!(format!("{} faults more; from and to, or rules, show them", v.len() - MOST))
    }
    Ok(o.into())
}
