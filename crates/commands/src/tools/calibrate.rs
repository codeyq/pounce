//! `device op=calibrate` (hw-probe): colours are shown on a display, what a probe says of them is typed or read of a file, a LUT makes the display what it should be, and a report says how
//! near it came.
use super::*;
use crate::calibration::{self, Kept, Now, SURFACES};
use pn_color::calibrate::{self as cal, Model, Reading, Target, files};
use pn_color::{Lut, find_space};
use pn_interchange::report::Kind;
use pn_interchange::report::calibration as book;
pub use pn_interchange::report::calibration::zh_name;

const ACTIONS: [&str; 12] = ["state", "list", "start", "show", "read", "measure", "patches", "build", "use", "report", "stop", "remove"];
/// Points a side that a LUT can have.
const POINTS: [u32; 3] = [17, 33, 65];
/// How much of the picture a colour fills, in hundredths.
const AREA: f64 = 18.0;

fn round(x: f64, n: i32) -> f64 {
    let k = 10f64.powi(n);
    (x * k).round() / k
}
fn said(s: &cal::Summary) -> Value {
    json!({"colours": s.colours, "de_mean": round(s.mean, 3), "de_max": round(s.max, 3), "worst": cal::name(s.worst), "white_nits": round(s.white, 2), "black_nits": round(s.black, 4), "white_xy": [round(s.white_xy.0, 4), round(s.white_xy.1, 4)], "kelvin": s.kelvin.round(), "gamma": s.gamma.map(|g| round(g, 3))})
}
fn kept(k: &Kept) -> Value {
    json!({"name": k.name, "space": k.space, "set": k.set, "readings": k.readings.len(), "lut": k.lut, "before": k.before().as_ref().map(said), "after": k.after().as_ref().map(said)})
}
fn state(app: &App) -> Value {
    let Some(n) = app.calibration.now() else { return json!({"on": false}) };
    let p = &n.patches;
    let read = p.len() - n.left();
    let lacks = cal::lacks(&n.kept.readings);
    let mut o = kept(&n.kept);
    o["on"] = json!(true);
    o["surface"] = json!(n.surface);
    o["phase"] = json!(if n.check { "check" } else { "measure" });
    o["patch"] = p.get(n.at).map_or(Value::Null, |x| json!({"number": n.at + 1, "of": p.len(), "name": x.name, "rgb": x.code.map(|v| round(v, 6)), "read": n.read[n.at]}));
    o["read"] = json!(read);
    o["left"] = json!(p.len() - read);
    if !n.check {
        o["missing"] = json!(lacks)
    }
    o
}
fn on(app: &App) -> Result<Now> {
    app.calibration.now().context("no display is being calibrated: device(op=calibrate, action=start, name)")
}
/// The one that is meant: by its name, or the one that goes on.
fn meant(app: &App, a: &Args) -> Result<Kept> {
    match a.str("name").map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => app.calibration.now().map(|x| x.kept).filter(|k| k.name == n).map_or_else(|| calibration::get(n), Ok),
        None => Ok(on(app).context("name is required, or a calibration that goes on")?.kept),
    }
}
fn three(a: &Args, key: &str) -> Result<Option<[f64; 3]>> {
    let Some(v) = a.get(key) else { return Ok(None) };
    let v: Vec<f64> = v.as_array().map(|v| v.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
    Ok(Some(<[f64; 3]>::try_from(v).ok().with_context(|| format!("{key}: three numbers"))?))
}
/// A calibration that the person has begun, or looks through, is of their display: nobody else changes it. (An agent measures a display under a name of its own.)
fn may_change(app: &App, c: &Ctx, k: &Kept) -> Result<()> {
    let p = app.project();
    let shown = [&p.color_shown().viewer_lut, &p.color_shown().feed_lut, &p.color_shown().scopes_lut].into_iter().any(|l| !k.lut.is_empty() && *l == k.lut);
    ensure!(crate::doors::person(app, c) || !k.theirs && !shown, "the calibration '{}' is of the person's display: they change it. Another name begins one of your own. Nothing was done", k.name);
    Ok(())
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Value> {
    let cals = &app.calibration;
    let person = crate::doors::person(app, c);
    let action = a.str("action").unwrap_or("state");
    if matches!(action, "read" | "measure" | "build") {
        may_change(app, c, &on(app)?.kept)?
    }
    Ok(match action {
        "state" => state(app),
        "list" => json!({"calibrations": calibration::all().iter().map(kept).collect::<Vec<_>>(), "sets": cal::SETS.map(|s| json!({"set": s, "colours": cal::patches(s).len()}))}),
        "start" => {
            let name = a.need("name")?.trim().to_string();
            let file = calibration::file_of(&name)?;
            let surface = a.str("surface").unwrap_or("viewer");
            ensure!(SURFACES.contains(&surface), "surface: colours are shown in the viewer or on the feed, not on {surface}");
            let area = a.f64("area").unwrap_or(AREA);
            ensure!((1.0..=100.0).contains(&area), "area: 1 to 100, hundredths of the picture");
            let there = file.is_file();
            let again = a.bool("overwrite") == Some(true);
            ensure!(!there || again || a.str("set").is_none(), "a calibration is called '{name}' already: without set it goes on, with overwrite=true it is begun anew");
            let was = there.then(|| calibration::get(&name)).transpose().ok().flatten();
            if let Some(k) = &was {
                may_change(app, c, k)?
            }
            let k = if there && !again {
                calibration::get(&name)?
            } else {
                let p = app.project();
                let sp = Target::space(&p.color_shown().output)?;
                if there {
                    // (what was read is kept, out of the list)
                    calibration::remove(&name)?
                }
                let set = a.str("set").unwrap_or("standard");
                ensure!(cal::SETS.contains(&set), "set: {}", cal::SETS.join(", "));
                // (the LUT of the one that it takes the place of is its own)
                let own = was.map(|w| if w.lut.is_empty() { w.own } else { w.lut }).unwrap_or_default();
                Kept { theirs: person, own, ..calibration::fresh(&name, sp.id, set) }
            };
            k.save()?;
            cals.set(Some(Now::new(k, surface, area / 100.0)));
            state(app)
        }
        "stop" => {
            on(app)?;
            cals.set(None);
            state(app)
        }
        "show" => {
            let mut n = on(app)?;
            let p = n.patches.len();
            let i = a.i64("patch").context("patch: the number of a colour")?;
            ensure!((1..=p as i64).contains(&i), "patch: 1 to {p}");
            n.at = i as usize - 1;
            cals.set(Some(n));
            state(app)
        }
        "read" => {
            let mut n = on(app)?;
            let before = (three(a, "xyz")?, three(a, "yxy")?, a.str("readings"));
            match before {
                (Some(l), None, None) => typed(&mut n, l)?,
                (None, Some(v), None) => {
                    ensure!(v[2] > 0.0 && v[1] > 0.0 && v[1] + v[2] <= 1.0 || v[0] == 0.0, "yxy: the light Y in cd/m² and the chromaticity x, y, not {v:?}");
                    typed(&mut n, cal::from_yxy(v))?
                }
                (None, None, Some(f)) => {
                    let f = abs_path(f);
                    let b = match pn_base::bounded::read(&f, files::MOST) {
                        Err(e) if e.kind() == std::io::ErrorKind::FileTooLarge => bail!("{} is too large for a file of readings", f.display()),
                        r => r.with_context(|| format!("{} cannot be read", f.display()))?,
                    };
                    let all = files::parse(&String::from_utf8_lossy(&b)).with_context(|| format!("{}", f.display()))?;
                    all.into_iter().for_each(|r| n.put(r))
                }
                _ => bail!("read takes one of xyz ([X, Y, Z] in cd/m²), yxy ([Y, x, y]) or readings (a file)"),
            }
            n.next();
            n.kept.save()?;
            cals.set(Some(n));
            state(app)
        }
        // a probe that Pounce reads by itself: every colour that is left
        "measure" => {
            let n = on(app)?;
            let lut = n.check.then(|| Lut::load(std::path::Path::new(&n.kept.lut))).transpose()?;
            let all: Vec<usize> = (0..n.read.len()).filter(|i| !n.read[*i]).collect();
            let name = cals.with_probe(|probe| {
                for (k, i) in all.iter().enumerate() {
                    ensure!(!(c.cancelled)(), "cancelled");
                    let mut n = on(app)?;
                    n.at = *i;
                    let code = n.patches[*i].code;
                    cals.set(Some(n.clone()));
                    let sent = lut.as_ref().map_or(code, |l| l.sample(code.map(|v| v as f32)).map(f64::from));
                    n.put(Reading { code, light: cal::sensible(probe.read(sent)?)? });
                    n.kept.save()?;
                    cals.set(Some(n));
                    (c.progress)((k + 1) as f64 / all.len() as f64, "measuring")
                }
                Ok(probe.name())
            })?;
            let mut o = state(app);
            o["probe"] = json!(name);
            o
        }
        "patches" => patches(app, a)?,
        "build" => {
            let mut n = on(app)?;
            let points = a.i64("points").unwrap_or(33);
            ensure!(POINTS.iter().any(|p| *p as i64 == points), "points: {}", POINTS.map(|p| p.to_string()).join(", "));
            let m = Model::fit(&n.kept.readings)?;
            let sp = Target::space(&n.kept.space)?;
            let most = m.most(sp.space.gamut.white());
            let white = a.f64("nits").unwrap_or(most);
            ensure!(white > 0.0 && white <= most * 1.0005, "nits: with the white of {} this display has up to {most:.1} cd/m², not {white}", sp.name);
            let t = Target::new(sp, white, m.black());
            let l = m.lut(&t, points as usize, &format!("{} · {}", n.kept.name, sp.name));
            let dir = calibration::luts();
            std::fs::create_dir_all(&dir)?;
            let f = dir.join(format!("{}.cube", n.kept.name));
            let cube = l.to_cube();
            // (a LUT of the person's own that is called so is not written over)
            let own = [&n.kept.lut, &n.kept.own].into_iter().map(std::path::PathBuf::from).find(|x| x.parent() == Some(&*dir) && x.is_file());
            let same = own.as_ref().is_some_and(|x| *x == std::path::Path::new(&n.kept.lut) && pn_base::bounded::read(x, 64 << 20).is_ok_and(|b| b == cube.as_bytes()));
            let f = match own {
                Some(x) if same => x,
                Some(x) => pn_base::output::write_own(&x, cube.as_bytes(), pn_base::output::Taken::Replace)?,
                None => pn_base::output::write_own(&f, cube.as_bytes(), pn_base::output::Taken::Number)?,
            };
            pn_render::luts::LutStore::global().look_again();
            // what was read with the LUT is right as long as it is this one; what was read with another is kept, out of the list
            if !same && !n.kept.checked.is_empty() {
                calibration::aside(&n.kept)?;
                n.kept.checked.clear()
            }
            (n.kept.lut, n.kept.points, n.kept.white, n.kept.black) = (f.to_string_lossy().into_owned(), points as u32, t.white, t.black);
            n.begin(true);
            n.kept.save()?;
            let beyond: Vec<String> = n.patches.iter().filter(|p| m.corrected(&t, p.code).1 > 1.0).map(|p| p.name.clone()).collect();
            cals.set(Some(n));
            let mut o = state(app);
            o["target"] = json!({"space": sp.name, "white_nits": round(white, 2), "black_nits": round(t.black[1], 4), "most_nits": round(most, 2)});
            // what the display has no light for, whatever the codes
            o["cannot_show"] = json!(beyond);
            o
        }
        "use" => {
            let k = meant(app, a)?;
            ensure!(!k.lut.is_empty(), "'{}' has no LUT yet: device(op=calibrate, action=build)", k.name);
            let surface = a.str("surface").map_or_else(|| app.calibration.now().map_or("viewer".into(), |n| n.surface), str::to_string);
            let (out, is) = (find_space(&app.project().color_shown().output), find_space(&k.space));
            ensure!(out.map(|d| d.id) == is.map(|d| d.id), "'{}' was made for {}, and the output of the project is {}: its colours would be wrong", k.name, is.map_or("?", |d| d.name), out.map_or("?", |d| d.name));
            let mut to = json!({});
            to[&surface] = json!(k.lut);
            app.call(c, "color_manage", json!({"op": "set", "values": {"monitor_lut": to}}))?;
            // (the person looks through it from now on)
            if person && !k.theirs {
                match cals.now().filter(|n| n.kept.name == k.name) {
                    Some(mut n) => {
                        n.kept.theirs = true;
                        n.kept.save()?;
                        cals.set(Some(n))
                    }
                    None => Kept { theirs: true, ..k.clone() }.save()?,
                }
            }
            json!({"surface": surface, "lut": k.lut})
        }
        "report" => {
            let k = meant(app, a)?;
            let path = crate::files::target(a, crate::files::LISTS)?;
            let kind = Kind::of(&file_ext(&path.to_string_lossy())).filter(|k| *k != Kind::Ale).context("a report is written as .pdf, .html, .csv, .tsv or .json")?;
            let zh = a.str("language") == Some("zh");
            crate::files::put(app, a, &path, &book::table(&facts(&k)?, zh).write(kind, zh, Default::default())?)?;
            let mut o = kept(&k);
            o["path"] = json!(path);
            o
        }
        "remove" => {
            ensure!(crate::doors::person(app, c), "a calibration is of the person's display: they remove it. Nothing was done");
            let name = a.need("name")?.trim().to_string();
            calibration::remove(&name)?;
            if cals.now().is_some_and(|n| n.kept.name == name) {
                cals.set(None)
            }
            json!({"removed": name})
        }
        x => bail!("action: {}, not {x}", ACTIONS.join(", ")),
    })
}
/// What was typed of the colour that is shown.
fn typed(n: &mut Now, l: [f64; 3]) -> Result<()> {
    let p = n.patches.get(n.at).cloned().context("no colour is shown")?;
    n.put(Reading { code: p.code, light: cal::sensible(l)? });
    Ok(())
}
/// The colours as pictures and as lists, for a program or a box that shows them itself. While the LUT is looked at, the pictures have it in them.
fn patches(app: &App, a: &Args) -> Result<Value> {
    let k = meant(app, a)?;
    let check = !k.lut.is_empty();
    let all = k.patches(check);
    let dir = abs_path(a.need("folder")?);
    ensure!(dir.parent().is_some_and(std::path::Path::is_dir), "the folder {} is not there", dir.parent().unwrap_or(&dir).display());
    ensure!(std::fs::symlink_metadata(&dir).is_err() || a.bool("overwrite") == Some(true), "{} is there already; overwrite=true writes into it", dir.display());
    let lut = check.then(|| Lut::load(std::path::Path::new(&k.lut))).transpose()?;
    let list = dir.join("colours.csv");
    crate::files::may_put(app, a, &list)?;
    pn_base::ground::folder(&dir)?;
    for (i, p) in all.iter().enumerate() {
        let sent = lut.as_ref().map_or(p.code.map(|v| v as f32), |l| l.sample(p.code.map(|v| v as f32)));
        let img = pn_media::Image { w: 1920, h: 1080, px: vec![[sent[0], sent[1], sent[2], 1.0]; 1920 * 1080], color_space: k.space.clone() };
        let b = pn_media::encode_said(img, pn_media::ImageFormat::Png16, 1.0, None, None)?;
        crate::files::put(app, a, &dir.join(format!("{:04}.png", i + 1)), &b)?
    }
    crate::files::put(app, a, &list, files::table_of(&all).as_bytes())?;
    crate::files::put(app, a, &dir.join("colours.txt"), files::cgats_of(&all).as_bytes())?;
    Ok(json!({"folder": dir, "pictures": all.len(), "lists": ["colours.csv", "colours.txt"], "corrected": check}))
}
/// What a report says.
fn facts(k: &Kept) -> Result<book::Facts> {
    let before = k.before().context("nothing was read yet: white is missing")?;
    let after = k.after();
    let sp = Target::space(&k.space)?;
    let figures = |s: &cal::Summary| book::Figures { colours: s.colours, mean: s.mean, max: s.max, worst: cal::name(s.worst), white: s.white, black: s.black, white_xy: s.white_xy, kelvin: s.kelvin, gamma: s.gamma };
    let (target, rows) = if after.is_some() { (k.target()?, &k.checked) } else { (Target::new(sp, before.white, cal::mean(&k.readings, [0.0; 3]).unwrap_or_default()), &k.readings) };
    let names = k.patches(after.is_some());
    let row = |r: &Reading| {
        let want = target.light(r.code);
        let name = names.iter().find(|p| cal::near(p.code, r.code, cal::NEAR)).map_or_else(|| cal::name(r.code), |p| p.name.clone());
        book::Row { name, rgb: r.code, want: (want[1], cal::xy(want)), read: (r.light[1], cal::xy(r.light)), de: target.off(r) }
    };
    Ok(book::Facts {
        name: k.name.clone(),
        begun: pn_base::sys::local_time(k.begun).get(..16).unwrap_or("").replace('T', " "),
        target: sp.name.into(),
        curve: if sp.space.tf == pn_color::Transfer::Gamma24 { "BT.1886" } else { sp.name }.into(),
        white: sp.space.gamut.white(),
        before: figures(&before),
        after: after.as_ref().map(figures),
        of: if after.is_some() { names.len() } else { 0 },
        lut: file_name(&k.lut).into(),
        points: k.points,
        rows: rows.iter().map(row).collect(),
    })
}
