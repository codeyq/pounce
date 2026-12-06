//! `qc op=flash`: flashes and patterns that may harm, of a timeline or a file (out-flash-test); the numbers are `crate::flashes`. Every passage that is found
//! comes with how much darker it has to be, and for a timeline with the calls that make it so: they are tried first, on a copy that nobody sees.
use super::qc_scan::{Subject, subject};
use super::*;
use crate::flashes::{Kind, Risk, Seen, Watch};
use pn_color::{Gamut, Transfer};
use pn_media::Image as Img;
use pn_render::RenderOpts;

/// Passages of one answer at most.
const MOST: usize = 100;
/// Of these the calls are tried.
const TRIED: usize = 8;
/// Longest side of the picture that is looked at.
const SIDE: u32 = 256;
pub(super) const GUIDE: &str = "Rec. ITU-R BT.1702-3 (11/2023), Annex 1; saturated red as WCAG 2.2";

/// What the screen shows of code values, as the Recommendation assumes it (Annex 2): SDR 200 cd/m² with the gamma of BT.1886, HLG 1000 cd/m², PQ as it is.
#[derive(Clone, Copy)]
struct Screen {
    tf: Transfer,
    to709: pn_color::Mat3,
    luma: [f64; 3],
}
impl Screen {
    fn of(gamut: Gamut, tf: Transfer) -> Screen {
        Screen { tf, to709: gamut.to(Gamut::Rec709), luma: gamut.luma() }
    }
    fn hdr(&self) -> bool {
        matches!(self.tf, Transfer::Pq | Transfer::Hlg)
    }
    fn name(&self) -> &'static str {
        match self.tf {
            Transfer::Pq => "PQ, 10000 cd/m²",
            Transfer::Hlg => "HLG, 1000 cd/m²",
            _ => "SDR, 200 cd/m²",
        }
    }
    /// Light in cd/m² of Rec.709's primaries.
    fn light(&self, p: &[f32; 4]) -> [f32; 3] {
        let v = [p[0], p[1], p[2]].map(|v| (v as f64).clamp(0.0, 1.0));
        let l = match self.tf {
            Transfer::Pq => v.map(|v| {
                let e = v.powf(1.0 / 78.84375);
                10000.0 * ((e - 0.8359375).max(0.0) / (18.8515625 - 18.6875 * e)).powf(1.0 / 0.1593017578125)
            }),
            Transfer::Hlg => {
                let e = v.map(|v| if v <= 0.5 { v * v / 3.0 } else { (((v - 0.55991073) / 0.17883277).exp() + 0.28466892) / 12.0 });
                let y: f64 = (0..3).map(|k| e[k] * self.luma[k]).sum();
                e.map(|e| 1000.0 * e * y.max(1e-9).powf(0.2))
            }
            _ => v.map(|v| 200.0 * v.powf(2.4)),
        };
        self.to709.apply(l).map(|x| x as f32)
    }
    fn seen(&self, img: &Img, k: f32, colour: f32) -> Seen {
        let px: Vec<[f32; 3]> = img
            .px
            .iter()
            .map(|p| {
                let l = self.light(p).map(|v| v * k);
                let y = 0.2126390 * l[0] + 0.7151687 * l[1] + 0.0721923 * l[2];
                l.map(|v| y + (v - y) * colour)
            })
            .collect();
        Seen::of(img.w as usize, img.h as usize, &px)
    }
}
/// The screen for which a subject is made: a timeline for its output, a file as it says itself.
fn screen(s: &Subject) -> Screen {
    match &s.file {
        None => {
            let x = pn_color::space(&s.project.color_of(&s.seq).output);
            Screen::of(x.gamut, x.tf)
        }
        Some(m) => {
            let t = m.info.video.first().map(|v| v.tags.clone()).unwrap_or_default();
            let gamut = match t.primaries {
                9 => Gamut::Rec2020,
                12 => Gamut::P3D65,
                11 => Gamut::P3Dci,
                _ => Gamut::Rec709,
            };
            Screen::of(gamut, match t.transfer {
                16 => Transfer::Pq,
                18 => Transfer::Hlg,
                _ => Transfer::Gamma24,
            })
        }
    }
}
/// A picture, or why there is none: what stands in its place is not judged.
fn picture(app: &App, s: &Subject, frame: i64) -> Result<std::result::Result<Img, String>> {
    let (w, h) = pn_engine::Engine::fit_size(&s.seq, SIDE, SIDE);
    let o = RenderOpts::new(w, h);
    let p = app.engine.picture(&pn_render::Plan::build(&s.project, &s.seq, s.seq.rate.from_frame(frame), &o))?;
    Ok(match p.whole() {
        Ok(()) => Ok(p.image),
        Err(e) => Err(format!("{e:#}")),
    })
}
/// Frames without a picture: from, to, why.
type Gone = Vec<(i64, i64, String)>;
/// Everything that is found in a range of frames; frames of the programme.
fn risks(app: &App, s: &Subject, told: &dyn Fn(f64) -> bool) -> Result<(Vec<Risk>, Gone)> {
    let (screen, (from, to)) = (screen(s), s.range);
    let (mut w, mut gone) = (Watch::new(s.fps(), screen.hdr()), Gone::new());
    let mut last = Seen::of(64, 36, &[[0.0; 3]; 64 * 36]);
    for f in from..to {
        ensure!(told((f - from) as f64 / (to - from).max(1) as f64), "cancelled");
        match picture(app, s, f)? {
            Ok(p) => last = screen.seen(&p, 1.0, 1.0),
            Err(why) => match gone.last_mut().filter(|g| g.1 == f && g.2 == why) {
                Some(g) => g.1 = f + 1,
                None => gone.push((f, f + 1, why)),
            },
        }
        // (where there is none, the one before it stands)
        w.add(&last);
    }
    Ok((w.risks().into_iter().map(|r| Risk { from: r.from + from as usize, to: r.to + from as usize, ..r }).collect(), gone))
}
fn near(s: &Subject, r: &Risk) -> (i64, i64) {
    let second = s.fps().round() as i64;
    ((r.from as i64 - second).max(s.range.0), (r.to as i64 + second).min(s.range.1))
}
/// What a passage needs: the share of its light, or of its colour, with which it is none any more. None: darkness alone does not do it.
fn enough(app: &App, s: &Subject, r: &Risk, told: &dyn Fn() -> bool) -> Result<Option<(f32, f32)>> {
    let (screen, (a, b)) = (screen(s), near(s, r));
    let mut pics = vec![];
    for f in a..b.min(a + (s.fps() * 20.0) as i64) {
        ensure!(told(), "cancelled");
        if let Ok(p) = picture(app, s, f)? {
            pics.push((f, p))
        }
    }
    // (the passage alone gets darker, at once: what its edges do is seen as well)
    let clean = |k: f32, c: f32| {
        let mut w = Watch::new(s.fps(), screen.hdr());
        for (f, p) in &pics {
            let inside = *f >= r.from as i64 && *f < r.to as i64;
            w.add(&if inside { screen.seen(p, k, c) } else { screen.seen(p, 1.0, 1.0) });
        }
        !w.risks().iter().any(|x| x.kind == r.kind)
    };
    let red = r.kind == Kind::Red;
    let at = |v: f32| if red { clean(1.0, v) } else { clean(v, 1.0) };
    if !at(0.02) {
        return Ok(None);
    }
    let (mut lo, mut hi) = (0.02f32, 1.0f32);
    for _ in 0..7 {
        let m = (lo * hi).sqrt();
        if at(m) { lo = m } else { hi = m }
    }
    // (a little on the safe side)
    let v = (lo * 0.95 * 100.0).floor() / 100.0;
    Ok(Some(if red { (1.0, v) } else { (v, 1.0) }))
}
/// The calls that make a passage of a timeline darker or paler, when they have been tried and it is clean: an adjustment clip over it.
fn calls(app: &App, c: &Ctx, s: &Subject, r: &Risk, (light, colour): (f32, f32)) -> Result<Option<(Value, Vec<f32>)>> {
    let q = &s.seq;
    let at = |f: i64| json!(format!("{}f", f));
    let (a, b) = (r.from as i64, r.to as i64);
    let tl = format!("timeline:{}", q.id);
    let ops = |stops: f32, sat: f32| {
        json!([
            {"tool": "place", "args": {"source": {"kind": "adjustment", "duration": at(b - a), "name": "Flash"}, "mode": "on_top", "at": at(a), "timeline": tl}},
            {"tool": "grade_node", "args": {"op": "add", "clip": "$0.video.0"}},
            {"tool": "param_set", "args": {"target": "$1.address", "values": {"exposure": stops, "saturation": spoken(sat)}}},
        ])
    };
    // light of a display and light of the scene are not the same: a quarter of a stop more until it is clean
    let mut stops = if light < 1.0 { (light.log2() * 4.0).floor() / 4.0 } else { 0.0 };
    let mut sat = colour;
    for _ in 0..10 {
        ensure!(!(c.cancelled)(), "cancelled");
        let mut all = ops(stops, sat);
        let (x, y) = near(s, r);
        all.as_array_mut().into_iter().for_each(|v| v.push(json!({"tool": "qc", "args": {"op": "flash", "from": at(x), "to": at(y), "timeline": tl, "suggest": false}})));
        let o = app.call(c, "batch", json!({"ops": all, "dry_run": true}))?;
        let clean = o.json["results"][3]["passages"].as_array().is_some_and(|v| !v.iter().any(|p| p["kind"] == r.kind.id()));
        if clean {
            let v = if r.kind == Kind::Red { vec![0.0, sat] } else { vec![stops, 1.0] };
            return Ok(Some((json!({"tool": "batch", "args": {"ops": ops(stops, sat), "label": "Flashes"}}), v)));
        }
        if r.kind == Kind::Red { sat = (sat - 0.1).max(0.0) } else { stops -= 0.5 }
    }
    Ok(None)
}
/// A share of the colour as the saturation of a node is spoken (G-52a): 0.8 is −20.
fn spoken(share: f32) -> f64 {
    pn_model::spoken::of("node", "saturation").show(share as f64)
}
fn words(s: &Subject, r: &Risk) -> String {
    let secs = (r.to - r.from) as f64 / s.fps();
    let area = r.area * 100.0;
    match r.kind {
        Kind::Flash => format!("up to {} flashes in a second on {area:.0} % of the screen; three on a quarter of it are allowed", r.count),
        Kind::Red => format!("up to {} changes to or from a saturated red in a second, as flashes, on {area:.0} % of the screen; three on a quarter of it are allowed", r.count),
        Kind::Long => format!("flashes on {area:.0} % of the screen for {secs:.1} s; no second has more than three, but a sequence longer than five seconds may be a risk"),
        Kind::Pattern => format!("{} pairs of light and dark stripes on {area:.0} % of the screen for {secs:.1} s; more than five pairs are allowed on 40 % of it standing, on a quarter of it turning, swinging or flashing", r.count),
    }
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let s = subject(app, a)?;
    let suggest = a.bool("suggest").unwrap_or(true);
    let share = if suggest { 0.7 } else { 1.0 };
    let go = |x: f64, what: &str| {
        (c.progress)(x, what);
        !(c.cancelled)()
    };
    let (found, gone) = risks(app, &s, &|x| go(x * share, "looking at every picture"))?;
    let (runs, _) = seen::runs(&s.seq, s.range.0, s.range.1);
    let mut list = vec![];
    for (i, r) in found.iter().take(MOST).enumerate() {
        let clips: Vec<Id> = if s.file.is_some() { vec![] } else { runs.iter().filter(|x| x.start < r.to as i64 && (r.from as i64) < x.end).map(|x| x.clip.id).collect() };
        let mut o = json!({"kind": r.kind.id(), "risk": if r.kind == Kind::Long { "caution" } else { "fail" }, "at": s.at(r.from as i64), "frame": r.from, "frames": r.to - r.from, "area_percent": r3(r.area as f64 * 100.0), "text": words(&s, r)});
        o[if r.kind == Kind::Pattern { "pairs" } else { "flashes_a_second" }] = json!(r.count);
        if !clips.is_empty() {
            o["clips"] = clips.iter().map(|c| cid(*c)).collect()
        }
        if suggest {
            (c.progress)(share + (1.0 - share) * i as f64 / found.len().min(MOST) as f64, "how much darker");
            let need = enough(app, &s, r, &|| !(c.cancelled)())?;
            o["dim"] = match need {
                None => json!({"text": "no darkness or paleness alone makes this clean: slow it down, cover it or cut it"}),
                Some((light, colour)) => {
                    let mut d = if r.kind == Kind::Red { json!({"saturation": r3(spoken(colour)), "text": format!("with {:.0} % of its colour it would be clean", colour * 100.0)}) } else { json!({"light": r3(light as f64), "stops": r3(light.log2() as f64), "text": format!("with {:.0} % of its light it would be clean", light * 100.0)}) };
                    // (in a draft the calls cannot be tried: the factor alone)
                    if s.file.is_none() && i < TRIED && !in_draft() {
                        match calls(app, c, &s, r, (light, colour)) {
                            Ok(Some((call, v))) => {
                                (d["call"], d["tried"]) = (call, json!(true));
                                (d["exposure"], d["saturation"]) = (json!(r3(v[0] as f64)), json!(r3(spoken(v[1]))));
                            }
                            Ok(None) => d["tried"] = json!(false),
                            Err(e) if (c.cancelled)() => return Err(e),
                            Err(e) => d["not_tried"] = json!(format!("{e:#}")),
                        }
                    }
                    d
                }
            };
        }
        list.push(o)
    }
    let mut by: std::collections::BTreeMap<&str, usize> = Default::default();
    found.iter().for_each(|r| *by.entry(r.kind.id()).or_default() += 1);
    let mut o = json!({
        "pass": gone.is_empty() && found.iter().all(|r| r.kind == Kind::Long), "caution": found.iter().any(|r| r.kind == Kind::Long), "passages": list, "by_kind": by,
        "looked_at": {"frames": s.range.1 - s.range.0, "from": s.at(s.range.0), "seconds": r3((s.range.1 - s.range.0) as f64 / s.fps()), "screen": screen(&s).name()},
        "guidance": GUIDE, "pass_means": "nothing that the guidance names was found; it is no proof that a picture harms nobody",
    });
    match &s.file {
        Some(m) => o["path"] = json!(m.path),
        None => (o["timeline"], o["rev"]) = (json!(format!("timeline:{}", s.seq.id)), json!(app.engine.doc.revision())),
    }
    if !gone.is_empty() {
        o["no_picture"] = gone.iter().take(MOST).map(|g| json!({"at": s.at(g.0), "frame": g.0, "frames": g.1 - g.0, "text": g.2})).collect()
    }
    if found.len() > MOST {
        o["more"] = json!(format!("{} passages more; from and to show them", found.len() - MOST))
    }
    Ok(o.into())
}
/// The same as a list for people (`report list=flashes`), with the times of the pictures.
pub(crate) fn table(app: &App, c: &Ctx, a: &Args) -> Result<(pn_interchange::report::Table, Vec<Time>)> {
    use pn_interchange::report::{col, num};
    let s = subject(app, &Args::new(json!({"timeline": a.get("timeline").cloned().unwrap_or_else(|| json!(format!("timeline:{}", app.project().active_sequence)))}))?)?;
    let (found, gone) = risks(app, &s, &|x| {
        (c.progress)(x, "looking at every picture");
        !(c.cancelled)()
    })?;
    let mut t = pn_interchange::report::Table { title: format!("{} · flashes and patterns", s.seq.name), ..Default::default() };
    t.about = vec![GUIDE.into(), format!("{} · {} frames", screen(&s).name(), s.range.1 - s.range.0), if found.is_empty() && gone.is_empty() { "nothing was found".into() } else { format!("{} passages", found.len()) }];
    t.columns = vec![num("n", "No.", "序号", 5), num("in", "In", "入点", 11), num("out", "Out", "出点", 11), col("kind", "Kind", "种类", 10), col("risk", "Risk", "风险", 8), num("count", "A second / pairs", "每秒次数／条纹对数", 10), num("area", "Area %", "面积 %", 8), col("text", "What", "说明", 60)];
    let tcs = |f: usize| s.seq.rate.timecode(f as i64 + s.seq.rate.to_frame(s.seq.start_tc), s.seq.drop_frame);
    for (i, r) in found.iter().enumerate() {
        t.rows.push(vec![(i + 1).to_string(), tcs(r.from), tcs(r.to), r.kind.id().into(), if r.kind == Kind::Long { "caution" } else { "fail" }.into(), format!("{}", r.count), format!("{:.0}", r.area * 100.0), words(&s, r)]);
    }
    for g in &gone {
        t.rows.push(vec![(t.rows.len() + 1).to_string(), tcs(g.0 as usize), tcs(g.1 as usize), "no picture".into(), "not judged".into(), String::new(), String::new(), g.2.clone()]);
    }
    Ok((t, found.iter().map(|r| ((r.from + r.to) / 2) as i64).chain(gone.iter().map(|g| g.0)).map(|f| s.seq.rate.from_frame(f)).collect()))
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Table 1 of the Recommendation (Annex 2): code values of 10 bits, and cd/m².
    #[test]
    fn light_of_a_screen() {
        for (code, sdr, pq, hlg) in [(64.0, 0.0, 0.0, 0.0), (200.0, 2.29, 1.11, 3.06), (400.0, 20.06, 27.05, 26.83), (520.0, 41.74, 113.17, 56.04), (700.0, 92.75, 789.06, 175.64), (860.0, 158.93, 4233.32, 552.13), (940.0, 200.0, 10000.0, 1000.0)] {
            let v = ((code - 64.0) / 876.0) as f32;
            for (tf, want) in [(Transfer::Gamma24, sdr), (Transfer::Pq, pq), (Transfer::Hlg, hlg)] {
                let l = Screen::of(Gamut::Rec709, tf).light(&[v, v, v, 1.0]);
                assert!(l.iter().all(|x| (*x as f64 - want).abs() <= want * 0.003 + 0.01), "{code} {tf:?}: {l:?}, {want}");
            }
        }
    }
}
