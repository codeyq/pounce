//! `qc`: looks at the finished pictures of a timeline the way a careful assistant would, and says what is wrong, where, and with which picture as
//! proof.
use super::*;
use pn_media::Image as Img;
use pn_render::RenderOpts;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "qc", title: "Quality check", zh: "质量检查", core: false, ro: true, destr: false, idem: true, ops: &["visual", "scan", "flash", "verify", "pace", "spelling"],
            desc: "op=spelling(clips?, languages?, guesses?, limit?) words of titles, subtitles, compositions and animations that no dictionary of their language has (subtitles in that of their track; else what this person reads, and English), what might be meant, fonts that are not installed or may not be used (title op=font_set); words that are right all the same: title op=words ; op=pace(long? seconds, short?, from?, to?): what is seen as shots (what lies on top; titles and adjustments are none, a cut that shows on neither), and which of them are long, short, jump cuts (the same recording and framing at another time of it) or repeated (pictures of it are in another shot too) ; op=visual(timeline?, from?, to?, since_rev?, clips?, limits?) looks at every frame for black, flash and frozen and at five pictures of every shot for the rest (looked_at says which frames, pass_means what pass says), and finds: media that are not there (no_picture), clipped highlights and crushed blacks that the footage does not have, colour casts, colours outside of the output's gamut, black and frozen pictures, flashes, and steps of light and colour between shots; verdict pass, findings (what, where, value, limit, what to do) and numbered evidence pictures. since_rev looks only at what was changed after a revision. Pictures that are dark or colourful on purpose (titles, night, sunset) are judged against their own footage: a finding says what it compares with. op=scan(timeline? or path or media, from?, to?, rules?, limits?) one pass over every picture and every sample of a timeline or a file: black, flash and frozen pictures, gaps, media that are not there, clips of a few frames, clipping, silence, phase, illegal levels (EBU R 103), captions, footage shown twice (in a file: single pictures); limits {black, black_s, flash, still, frozen_s, short, silence_db, silence_s, phase, phase_s, levels, duplicate_s}. op=flash(timeline? or path or media, from?, to?, suggest=true) flashes and patterns that may harm viewers with photosensitive epilepsy, by Rec. ITU-R BT.1702-3: more than three flashes in a second on more than a quarter of the screen, changes to or from a saturated red, sequences longer than five seconds (a caution), regular stripes; every passage with where, how many, how much of the screen, and dim: the share of its light with which it would be clean and, for a timeline, the call that was tried and makes it so (report list=flashes writes it as a file). op=verify(path or job, timeline?, from?, to?, checksum?, limits?) decodes a finished movie or sound file again and compares it with the job that wrote it, or with a timeline, or only with itself: it opens, every picture decodes, frames, duration, size, rate, codec and its bits, bit rate, container, tags, texts, timecode, the pictures of the timeline in their places, its sound sample by sample (every channel in windows of 50 ms: exchanged, silent, turned, louder or softer, gaps, pops), A/V offset, loudness, the faults of a scan that the timeline has not, xxHash64 and MD5; pass, checks (found, expected, places), looked_at (what was compared, and not). Changes nothing.",
            schema: || obj(json!({"limit": int("spelling: words that are told at most (500)."), "languages": strs("spelling: \"en\", \"de\", ... instead of those that are found."), "guesses": boolean("spelling: what might be meant (default true)."), "profile": en(&["spelling"], "The same as op=spelling."), "long": dur_s("pace: longer is long (default 10 s)."), "short": dur_s("pace: shorter is short (default 8f)."), "from": time_s(), "to": time_s(), "clips": clips_s(), "since_rev": int("Only shots changed after this revision."), "images": boolean("Evidence pictures (default true)."), "limits": free("visual: {clip: % of pixels, crush, cast, gamut, black, light, colour}; scan, verify: as described."), "path": st("A movie or sound file."), "media": st("scan: media:7."), "job": st("verify: job:12, what it has written and was to write."), "rules": strs("scan: only these."), "suggest": boolean("flash: how much darker (default true)."), "checksum": st("verify: xxHash64 or MD5 that it should have."), "timeline": tl_s()})), run }.into(),
    ]
}
/// Limits; shares in percent of the pixels.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Limits {
    /// Clipped pixels more than the ungraded picture has.
    clip: f32,
    crush: f32,
    /// How far greys may move away from where the footage has them, OKLab: about two steps that can just be seen.
    cast: f32,
    gamut: f32,
    /// Lightness (OKLab) below which a picture counts as black.
    black: f32,
    light: f32,
    colour: f32,
}
impl Default for Limits {
    fn default() -> Self {
        Limits { clip: 4.0, crush: 15.0, cast: 0.018, gamut: 2.0, black: 0.03, light: 0.22, colour: 0.10 }
    }
}
struct Measured {
    frame: i64,
    img: Img,
    lab: [f32; 3],
    span: [f32; 2],
    high: f32,
    low: f32,
    gamut: f32,
}
/// None: media are missing from the picture, the field that stands for them has no numbers.
fn measure(app: &App, seq: &SequenceRef, frame: i64, size: (u32, u32), bypass: bool) -> Result<std::result::Result<Measured, String>> {
    let o = RenderOpts { bypass_grades: bypass, ..RenderOpts::new(size.0, size.1) };
    let img = match super::super::view::real(super::super::view::shot(app, seq, seq.rate.from_frame(frame), &o)?) {
        Ok(i) => i,
        Err(e) => return Ok(Err(e.to_string())),
    };
    let s = super::super::view::stats_of(app, &img)?;
    let (lab, span) = seen::tint(app, &img);
    Ok(Ok(Measured { frame, lab, span, high: s.luma.clipped_high_pct.max((s.r.clipped_high_pct + s.g.clipped_high_pct + s.b.clipped_high_pct) / 3.0), low: dark(&img), gamut: s.gamut.outside_709_pct.max(0.0), img }))
}
/// Share in percent of pixels in which nothing can be told apart: all channels within a twentieth of black.
fn dark(img: &Img) -> f32 {
    let n = img.px.iter().filter(|p| p[0].max(p[1]).max(p[2]) < 0.05).count();
    n as f32 * 100.0 / img.px.len().max(1) as f32
}
/// Where what is neutral in the footage was and where it is in the finished picture (median OKLab a, b), and whether there is enough of it to tell.
/// The neutral pixels are found in the picture before the grade: after a strong cast none would be left to look at. Without them the whole picture
/// speaks: then the first value is 0 and the second how far it moved.
fn cast(app: &App, base: &Img, now: &Img) -> ([f32; 2], [f32; 2], bool) {
    let space = pn_color::space(&app.project().color_shown().output);
    let to = space.gamut.to(pn_color::Gamut::Rec709);
    let lab = |p: &[f32; 4]| pn_vision::stats::oklab(to.apply([0, 1, 2].map(|k| space.tf.decode(p[k].clamp(0.0, 1.0) as f64))));
    let (mut was, mut own, mut all): (Vec<[f32; 2]>, Vec<[f32; 2]>, Vec<[f32; 2]>) = (vec![], vec![], vec![]);
    for (p, q) in base.px.iter().zip(&now.px).step_by(5) {
        let (u, v) = (lab(p), lab(q));
        // what is black or blown after the grade has no colour left
        if !(0.08..0.97).contains(&v[0]) {
            continue;
        }
        let d = [(v[1] - u[1]) as f32, (v[2] - u[2]) as f32];
        all.push(d);
        if (0.25..0.93).contains(&u[0]) && u[1].hypot(u[2]) < 0.045 {
            was.push([u[1] as f32, u[2] as f32]);
            own.push([v[1] as f32, v[2] as f32]);
        }
    }
    let m = |v: &mut Vec<[f32; 2]>, k: usize| {
        let h = v.len() / 2;
        if v.is_empty() { 0.0 } else { v.select_nth_unstable_by(h, |x, y| x[k].total_cmp(&y[k])).1[k] }
    };
    let neutral = own.len() * 12 > all.len();
    if neutral { ([m(&mut was, 0), m(&mut was, 1)], [m(&mut own, 0), m(&mut own, 1)], true) } else { ([0.0; 2], [m(&mut all, 0), m(&mut all, 1)], false) }
}
fn difference(a: &Img, b: &Img) -> f32 {
    let n = a.px.len().min(b.px.len()).max(1) as f32;
    a.px.iter().zip(&b.px).map(|(p, q)| (0..3).map(|k| (p[k] - q[k]).abs()).sum::<f32>()).sum::<f32>() / n / 3.0
}
/// Looked for in every frame, by the rules of `scan`.
const EVERY: [&str; 3] = ["black", "flash", "frozen"];
/// Judged in some pictures of every shot.
const SOME: [&str; 7] = ["no_picture", "clipped", "crushed", "cast", "gamut", "light_jump", "colour_jump"];
struct Finding {
    what: &'static str,
    clip: Vec<Id>,
    frame: i64,
    value: f64,
    limit: f64,
    text: String,
    /// Frames shown as proof.
    proof: Vec<i64>,
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "scan" => return super::qc_scan::run(app, c, a),
        "flash" => return super::qc_flash::run(app, c, a),
        "verify" => return super::qc_verify::run(app, c, a),
        "pace" => return super::qc_pace::run(app, a),
        "spelling" => return super::super::spelling::run(app, c, a),
        _ => {}
    }
    let seq = app.seq(a)?;
    ensure!(seq.frame_count() > 0, "'{}' is empty", seq.name);
    let known = serde_json::to_value(Limits::default())?;
    let lim: Limits = match a.get("limits") {
        Some(v) => {
            for k in v.as_object().into_iter().flat_map(|o| o.keys()) {
                ensure!(known.get(k).is_some(), "limits: there is no '{k}'. Limits: {}", known.as_object().map_or(String::new(), |o| o.keys().cloned().collect::<Vec<_>>().join(", ")));
            }
            serde_json::from_value(v.clone()).context("limits are numbers")?
        }
        None => Limits::default(),
    };
    let f = |t: Option<Time>, d: i64| t.map_or(d, |t| seq.rate.to_frame_round(t)).clamp(0, seq.frame_count());
    let (from, to) = crate::there::range(app, a, &seq)?;
    let (from, to) = (f(from, 0), f(to, seq.frame_count()));
    ensure!(to > from, "nothing to look at: the range is empty");
    let (mut runs, gaps) = seen::runs(&seq, from, to);
    let all = runs.clone();
    let mut about = String::from("the whole range");
    if a.get("clips").is_some() {
        let want = a.need_clips("clips", app, &seq)?;
        runs.retain(|r| want.contains(&r.clip.id));
        about = format!("{} clips", runs.len());
    }
    if let Some(rev) = a.i64("since_rev") {
        let changed = app.together.changed_clips(u64::try_from(rev).unwrap_or(0), app.engine.doc.revision(), seq.id)?;
        runs.retain(|r| changed.contains(&r.clip.id));
        about = format!("{} shots changed after revision {rev}", runs.len());
    }
    let (w, h) = pn_engine::Engine::fit_size(&seq, 384, 384);
    let mut found: Vec<Finding> = vec![];
    for g in gaps.iter().filter(|_| a.get("clips").is_none() && a.get("since_rev").is_none()) {
        found.push(Finding { what: "black", clip: vec![], frame: g.0, value: (g.1 - g.0) as f64, limit: 0.0, text: format!("nothing is seen for {} frames", g.1 - g.0), proof: vec![g.0] });
    }
    let p = app.project();
    let n = runs.len();
    // every frame of what is asked about, and beside it nothing
    let mut spans: Vec<(i64, i64)> = vec![];
    if a.get("clips").is_none() && a.get("since_rev").is_none() {
        spans.push((from, to))
    } else {
        for r in &runs {
            match spans.last_mut().filter(|s| s.1 >= r.start) {
                Some(s) => s.1 = s.1.max(r.end),
                None => spans.push((r.start, r.end)),
            }
        }
    }
    let every: i64 = spans.iter().map(|s| s.1 - s.0).sum();
    let mut faults = vec![];
    for (i, s) in spans.iter().enumerate() {
        let of = super::qc_scan::Subject { project: p.clone(), seq: seq.clone(), range: *s, file: None };
        faults.extend(super::qc_scan::faults(app, &of, &Default::default(), &EVERY, &|x, what| {
            (c.progress)(0.5 * (i as f64 + x) / spans.len() as f64, what);
            !(c.cancelled)()
        })?);
    }
    let mut looked: Vec<i64> = vec![];
    for (i, r) in runs.iter().enumerate() {
        ensure!(!(c.cancelled)(), "cancelled");
        (c.progress)(0.5 + 0.5 * i as f64 / n.max(1) as f64, "looking at shots");
        let id = r.clip.id;
        let len = r.end - r.start;
        // the first and the last frame, and what lies between
        let mut at: Vec<i64> = [0.0, 0.25, 0.5, 0.75].iter().map(|k| r.start + (len as f64 * k) as i64).chain([r.end - 1]).collect();
        at.dedup();
        looked.extend(&at);
        let m: std::result::Result<Vec<Measured>, (i64, String)> = {
            let l = at.iter().map(|f| Ok((*f, measure(app, &seq, *f, (w, h), false)?))).collect::<Result<Vec<_>>>()?;
            l.into_iter().map(|(f, m)| m.map_err(|e| (f, e))).collect()
        };
        let m = match m {
            Ok(m) => m,
            Err((frame, text)) => {
                found.push(Finding { what: "no_picture", clip: vec![id], frame, value: 1.0, limit: 0.0, text, proof: vec![frame] });
                continue;
            }
        };
        let mid = m.len() / 2;
        let dark: Vec<&Measured> = m.iter().filter(|x| x.lab[0] < lim.black && x.span[1] < lim.black * 2.0).collect();
        let faded = r.clip.fade_in.0 > 0 || r.clip.fade_out.0 > 0 || r.clip.head.is_some() || r.clip.tail.is_some() || r.clip.video.animated("opacity");
        if !dark.is_empty() && !(faded && dark.len() < m.len()) {
            found.push(Finding { what: "black", clip: vec![id], frame: dark[0].frame, value: dark[0].lab[0] as f64, limit: lim.black as f64, text: format!("black in {} of {} looked-at pictures", dark.len(), m.len()), proof: vec![dark[0].frame] });
        }
        if r.clip.kind != ClipKind::Media {
            continue;
        }
        // frozen: the source moves on and the picture does not; before the grade, which may leave little to see
        let still = p.media.get(&r.clip.media).is_none_or(|m| m.info.is_still());
        let Ok(base) = measure(app, &seq, m[mid].frame, (w, h), true)? else { continue };
        if !still && !r.clip.freeze && len >= 12 && m.len() >= 4 && dark.is_empty() {
            let (Ok(x), Ok(y)) = (measure(app, &seq, m[0].frame, (w, h), true)?, measure(app, &seq, m[m.len() - 1].frame, (w, h), true)?) else { continue };
            let d = difference(&x.img, &base.img).max(difference(&base.img, &y.img));
            if d < 0.0012 {
                found.push(Finding { what: "frozen", clip: vec![id], frame: r.start, value: d as f64, limit: 0.0012, text: format!("the picture does not change in {len} frames, the footage runs"), proof: vec![r.start, r.end - 1] });
            }
        }
        // against its own footage: what was bright or dark before the grade is no fault of the grade
        let high = m.iter().map(|x| x.high).fold(0.0, f32::max);
        if m[mid].high - base.high > lim.clip {
            found.push(Finding { what: "clipped", clip: vec![id], frame: m[mid].frame, value: m[mid].high as f64, limit: (base.high + lim.clip) as f64, text: format!("{:.1} % of the pixels are clipped white, {:.1} % before the grade; lower gain or highlights of its node", m[mid].high, base.high), proof: vec![m[mid].frame] });
        } else if high - base.high > 3.0 * lim.clip {
            let x = m.iter().max_by(|a, b| a.high.total_cmp(&b.high)).unwrap();
            found.push(Finding { what: "clipped", clip: vec![id], frame: x.frame, value: x.high as f64, limit: (base.high + 3.0 * lim.clip) as f64, text: format!("{:.1} % of the pixels are clipped white at this frame", x.high), proof: vec![x.frame] });
        }
        if m[mid].low - base.low > lim.crush {
            found.push(Finding { what: "crushed", clip: vec![id], frame: m[mid].frame, value: m[mid].low as f64, limit: (base.low + lim.crush) as f64, text: format!("{:.1} % of the pixels are black or nearly, {:.1} % before the grade; raise lift or shadows", m[mid].low, base.low), proof: vec![m[mid].frame] });
        }
        let (was, v, neutral) = cast(app, &base.img, &m[mid].img);
        let (before, after) = (was[0].hypot(was[1]), v[0].hypot(v[1]));
        let move_ = [v[0] - was[0], v[1] - was[1]];
        let d = move_[0].hypot(move_[1]);
        // a balance brings greys clearly nearer to neutral; anything else that moves them visibly is a cast. Without greys the whole picture speaks
        if if neutral { d > lim.cast && after > 0.6 * before } else { d > lim.cast } {
            let v = move_;
            let dir = match (v[0].abs() > v[1].abs(), v[0] > 0.0, v[1] > 0.0) {
                (true, true, _) => "magenta",
                (true, false, _) => "green",
                (false, _, true) => "yellow (warm)",
                _ => "blue (cold)",
            };
            found.push(Finding { what: "cast", clip: vec![id], frame: m[mid].frame, value: d as f64, limit: lim.cast as f64, text: if neutral { format!("greys moved to {dir} by {d:.3}: {before:.3} from neutral before the grade, {after:.3} after; temp and tint of its node") } else { format!("the whole picture moved to {dir} by {d:.3} against the footage (it has no greys to tell by); temp and tint of its node") }, proof: vec![m[mid].frame] });
        }
        if m[mid].gamut > lim.gamut && m[mid].gamut > base.gamut + lim.gamut {
            found.push(Finding { what: "gamut", clip: vec![id], frame: m[mid].frame, value: m[mid].gamut as f64, limit: lim.gamut as f64, text: format!("{:.1} % of the pixels are outside of Rec.709, {:.1} % before the grade; less saturation", m[mid].gamut, base.gamut), proof: vec![m[mid].frame] });
        }
        // flash: one looked-at picture unlike its neighbours on both sides
        for k in 1..m.len().saturating_sub(1) {
            let (x, y, z) = (&m[k - 1], &m[k], &m[k + 1]);
            if (y.lab[0] - x.lab[0]).abs() > 0.3 && (y.lab[0] - z.lab[0]).abs() > 0.3 && (x.lab[0] - z.lab[0]).abs() < 0.1 {
                found.push(Finding { what: "flash", clip: vec![id], frame: y.frame, value: (y.lab[0] - x.lab[0]) as f64, limit: 0.3, text: "one picture is far brighter or darker than the pictures around it".into(), proof: vec![x.frame, y.frame, z.frame] });
            }
        }
        // to the shot before, when it is not a transition
        if let Some(q) = all.iter().position(|x| x.clip.id == id && x.start == r.start).and_then(|k| k.checked_sub(1)).map(|k| &all[k]).filter(|q| q.end == r.start && q.clip.kind == ClipKind::Media) {
            let soft = r.clip.head.is_some() || q.clip.tail.is_some();
            if !soft {
                let Ok(before) = measure(app, &seq, q.end - 1, (w, h), false)? else { continue };
                let (dl, dc) = ((before.lab[0] - m[0].lab[0]).abs(), (before.lab[1] - m[0].lab[1]).hypot(before.lab[2] - m[0].lab[2]));
                if dl > lim.light || dc > lim.colour {
                    let what = if dl > lim.light { "light_jump" } else { "colour_jump" };
                    let (v, l) = if dl > lim.light { (dl, lim.light) } else { (dc, lim.colour) };
                    found.push(Finding { what, clip: vec![q.clip.id, id], frame: r.start, value: v as f64, limit: l as f64, text: format!("at the cut lightness steps by {dl:.2} and colour by {dc:.3}; grade(op=match) brings them together, or it is meant (another scene)"), proof: vec![q.end - 1, r.start] });
                }
            }
        }
    }
    for f in faults {
        // what is found already is not told twice
        if found.iter().any(|x| x.what == f.rule && ((f.from..f.to).contains(&x.frame) || x.clip.is_empty() && x.frame <= f.from && f.to <= x.frame + x.value as i64)) {
            continue;
        }
        let clip: Vec<Id> = runs.iter().filter(|r| r.start < f.to && f.from < r.end).map(|r| r.clip.id).collect();
        // (a hole is told as one)
        if clip.is_empty() && f.rule != "black" {
            continue;
        }
        found.push(Finding { what: f.rule, clip, frame: f.from, value: f.value, limit: f.limit, text: format!("{} ({} of the frames from {})", f.text, f.to - f.from, f.from), proof: vec![f.from, (f.from - 1).max(from)] });
    }
    found.sort_by_key(|x| x.frame);
    let images = if a.bool("images").unwrap_or(true) { proof(app, &seq, &found)? } else { vec![] };
    let list: Vec<Value> = found
        .iter()
        .enumerate()
        .map(|(i, x)| json!({"n": i + 1, "what": x.what, "clips": x.clip.iter().map(|c| cid(*c)).collect::<Vec<_>>(), "at": tc(&seq, seq.rate.from_frame(x.frame)), "frame": x.frame, "value": r3(x.value), "limit": r3(x.limit), "text": x.text}))
        .collect();
    let mut kinds: std::collections::BTreeMap<&str, usize> = Default::default();
    found.iter().for_each(|x| *kinds.entry(x.what).or_default() += 1);
    Ok(Out { json: json!({"pass": found.is_empty(), "looked_at": {
        "what": about, "frames": every, "of": to - from, "every_frame": EVERY,
        "pictures": {"looked_at": looked.len(), "of": every, "for": SOME, "frames": looked.iter().take(400).collect::<Vec<_>>()},
    }, "pass_means": format!("nothing was found: {} in every frame of what was looked at, the rest in {} pictures of it (the first and the last of every shot and three between); qc(op=scan) judges levels in every frame", EVERY.join(", "), looked.len()), "shots": n, "findings": list, "by_kind": kinds, "limits": lim, "rev": app.engine.doc.revision()}), images })
}
/// One sheet: every finding with its pictures in a row, numbered.
fn proof(app: &App, seq: &SequenceRef, found: &[Finding]) -> Result<Vec<Image>> {
    use super::super::view;
    let mut tiles = vec![];
    let (w, h) = pn_engine::Engine::fit_size(seq, 320, 320);
    for (i, x) in found.iter().enumerate().take(12) {
        for f in x.proof.iter().take(2) {
            let mut img = view::shot(app, seq, seq.rate.from_frame(*f), &RenderOpts::new(w, h))?.image;
            glyphs::draw(&mut img, &format!("{} {}", i + 1, x.what.replace('_', " ")), 0, 0, glyphs::dot_for(h * 2).max(1));
            tiles.push(img);
        }
        if x.proof.len() == 1 {
            tiles.push(Img { w, h, px: vec![[0.1, 0.1, 0.1, 1.0]; (w * h) as usize], color_space: tiles.last().map_or(String::new(), |t| t.color_space.clone()) });
        }
    }
    if tiles.is_empty() {
        return Ok(vec![]);
    }
    let img = view::tile(&tiles, 4, 4);
    Ok(vec![view::pack(&img, &Args::new(json!({}))?, "findings by number; two pictures each where two are compared".into())?])
}
