//! `grade op=amf_export` and `op=amf_import` (cm-aces): what a clip is seen through as an ACES Metadata File, and such a file put on clips. What a project has of ACES is
//! set with `color_manage` (science, aces_output, gamut_compress).
use super::*;
use pn_color::{aces_ids as ids, cdl as files_of_cdl};
use pn_interchange::amf::{self, Amf, Look, Recording, Transform};
use pn_interchange::cdl::Cdl;
use pn_model::edit as ed;
use std::path::PathBuf;

/// "2026-12-01T08:00:00Z"
fn now() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    // days since 1970 -> the date of the Gregorian calendar, years counted from March
    let z = s.div_euclid(86_400) + 719_468;
    let (era, of) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let year = (of - of / 1460 + of / 36_524 - of / 146_096) / 365;
    let day = of - (365 * year + year / 4 - year / 100);
    let m = (5 * day + 2) / 153;
    let (d, m) = (day - (153 * m + 2) / 5 + 1, if m < 10 { m + 3 } else { m - 9 });
    let t = s.rem_euclid(86_400);
    format!("{:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", year + era * 400 + (m <= 2) as i64, t / 3600, t / 60 % 60, t % 60)
}
/// The codes that looks of grades are of: a table of them holds light of every brightness.
const LOOK_SPACE: &str = "acescct";
fn stem(f: &std::path::Path) -> String {
    f.file_stem().map_or_else(|| "ACES".into(), |s| s.to_string_lossy().into_owned())
}
fn space_id(space: &str) -> String {
    pn_color::find_space(space).map_or(space, |s| s.id).to_string()
}
/// What the recording is called in the file: its file, or of pictures by number all of them.
fn recording(m: &MediaItem) -> Recording {
    let name = std::path::Path::new(&m.path).file_name().map_or(String::new(), |f| f.to_string_lossy().into_owned());
    let first = m.info.meta.get("sequence.first").and_then(|x| x.parse::<u64>().ok());
    let (Some(first), "image_sequence") = (first, m.info.container.as_str()) else { return Recording::File(name) };
    // the last run of digits is the number
    let end = name.rfind(|c: char| c.is_ascii_digit()).map_or(0, |i| i + 1);
    let begin = name[..end].rfind(|c: char| !c.is_ascii_digit()).map_or(0, |i| i + 1);
    let last = first + m.info.video.first().map_or(1, |v| v.frames.max(1) as u64) - 1;
    Recording::Pictures(format!("{}{}{}", &name[..begin], "#".repeat(end - begin), &name[end..]), first, last)
}
/// Where a file beside an AMF goes. Whoever says `overwrite` was asked about the AMF alone: what lies there is replaced only where it is the one that the AMF of before names; else
/// this one has a number.
fn free(a: &Args, amf: &std::path::Path, name: &str, text: &str) -> PathBuf {
    let before = pn_base::bounded::text(amf, pn_base::bounded::DOCUMENT).ok().and_then(|t| amf::read(t.as_bytes()).ok());
    let its = |f: &std::path::Path, is: &str| {
        let named = before.iter().flat_map(|b| b.input.iter().chain(b.looks.iter().map(|l| &l.is)));
        named.into_iter().any(|t| t.sha256 == is && f.file_name().is_some_and(|n| n.to_string_lossy() == t.file.trim_start_matches("./")))
    };
    let at = |n: usize| amf.with_file_name(if n == 1 { format!("{name}.clf") } else { format!("{name} {n}.clf") });
    if a.bool("overwrite") != Some(true) {
        return at(1);
    }
    let fits = |f: &PathBuf| match pn_base::bounded::text(f, pn_base::bounded::DOCUMENT) {
        Ok(t) => t == text || its(f, &pn_engine::hash::sha256(t.as_bytes())),
        Err(_) => std::fs::symlink_metadata(f).is_err(),
    };
    (1..1000).map(at).find(fits).unwrap_or_else(|| at(1))
}
pub(super) fn export(app: &App, a: &Args, seq: &SequenceRef) -> Result<Out> {
    let p = app.project();
    let id = a.clip("clip", app, seq)?;
    let c = seq.clip(id).context("no such clip")?.clone();
    let m = p.read_by(&c).filter(|m| m.info.has_video()).with_context(|| format!("{} shows no recording: an ACES Metadata File is of one", cid(id)))?;
    let path = crate::files::target(a, &["amf"])?;
    let def = crate::reasons::space(m.color_space())?;
    let mut input = Transform { description: def.name.into(), id: ids::input_id(def.id).unwrap_or_default(), ..Default::default() };
    // a camera that the ACES project has no transform for: one in a file beside it, which others read too
    let mut beside = None;
    if input.id.is_empty() {
        let text = pn_color::clf::input_transform(def);
        let f = free(a, &path, &format!("{}.{}", stem(&path), def.id), &text);
        (input.file, input.sha256) = (f.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned()), pn_engine::hash::sha256(text.as_bytes()));
        beside = Some((f, text))
    }
    let mut f = Amf {
        created: now(),
        version: [2, 0, 0],
        clip: Some(amf::Clip { name: c.name.clone(), is: recording(&m) }),
        input: Some(input),
        ..Default::default()
    };
    if p.color.gamut_compress {
        f.looks.push(Look { is: Transform { description: "Reference gamut compression".into(), id: ids::compression_id(), ..Default::default() }, ..Default::default() })
    }
    // (work goes on behind what brings light into its gamut)
    f.work = Some(f.looks.len());
    let mut o = json!({});
    // the grade: as one correction where it is one in a space that ACES corrects in, else as a look in a file beside it
    let (node, cdl) = leaves::cdl(&p, &c);
    let ways = ids::working_ids(&space_id(&p.color.working)).filter(|_| leaves::is_cdl(&p, &c));
    let (mut look, mut told) = (None, None);
    match ways {
        Some([into, back]) if cdl != files_of_cdl::Cdl::default() => f.looks.push(Look { is: Transform { description: "Grade".into(), ..Default::default() }, cdl: Some(Cdl { slope: cdl.slope, offset: cdl.offset, power: cdl.power, sat: cdl.sat }), into, back, ..Default::default() }),
        None if leaves::graded(&p, &c) => {
            leaves::luts_are_there(&p, &c)?;
            let (mut bare, left) = leaves::of_lut(&p, seq, &c);
            bare.input.space = LOOK_SPACE.into();
            let l = super::view::bake_clip_lut(app, seq, &bare, 33, Some(LOOK_SPACE))?;
            let text = pn_color::clf::aces_look(&l, &c.name)?;
            let b = free(a, &path, &format!("{}.look", stem(&path)), &text);
            let is = Transform { description: "Grade".into(), file: file_name(&b.to_string_lossy()).into(), sha256: pn_engine::hash::sha256(text.as_bytes()), ..Default::default() };
            f.looks.push(Look { is, ..Default::default() });
            told = Some(left);
            look = Some((b, text))
        }
        _ => {}
    }
    leaves::over(&p, seq, &c, told).tell(&mut o);
    let color = p.color_of(seq);
    match super::color::aces_output(&color).and_then(ids::output_id) {
        Some(id) => f.output = Some(Transform { id, ..Default::default() }),
        None => crate::value::warn("no output transform is in the file: the project renders by none that the ACES project has a name for (color_manage op=set, values: {aces_output: ...}; op=spaces lists them)".to_string()),
    }
    // (what is there already as it would be written stays)
    let there = |b: &PathBuf, text: &str| a.bool("overwrite") == Some(true) && pn_base::bounded::text(b, pn_base::bounded::DOCUMENT).is_ok_and(|t| t == text);
    for (b, _) in beside.iter().chain(&look).filter(|x| !there(&x.0, &x.1)) {
        crate::files::may_put(app, a, b)?
    }
    crate::makers::look_of(&p, &c);
    crate::files::put(app, a, &path, &amf::write(&f))?;
    for (key, x) in [("input_file", &beside), ("look_file", &look)] {
        if let Some((b, text)) = x {
            if !there(b, text) {
                crate::files::put(app, a, b, text.as_bytes())?
            }
            o[key] = json!(b)
        }
    }
    let of = |t: &Option<Transform>| t.as_ref().map(|t| t.said().to_string());
    (o["path"], o["clip"], o["input"], o["output"]) = (json!(path), json!(cid(id)), json!(of(&f.input)), json!(of(&f.output)));
    o["correction"] = json!(f.looks.iter().any(|l| l.cdl.is_some()).then_some(node).flatten());
    Ok(o.into())
}
/// A file that an AMF names, in its own folder or below it: nothing else of the disk is read because a file says so.
fn named(amf: &std::path::Path, name: &str) -> Result<PathBuf> {
    let rel = std::path::Path::new(name.strip_prefix("file:").unwrap_or(name).trim_start_matches("./"));
    ensure!(!name.is_empty() && rel.components().all(|c| matches!(c, std::path::Component::Normal(_))), "'{name}' lies outside of its folder");
    Ok(amf.parent().context("no folder")?.join(rel))
}
/// The correction of a look that names one in another file.
fn correction(path: &std::path::Path, l: &Look) -> Result<Cdl> {
    let list = files_of_cdl::parse(&pn_base::bounded::text(&named(path, &l.is.file)?, pn_base::bounded::DOCUMENT)?)?;
    let c = list.iter().find(|x| x.0 == l.correction).with_context(|| format!("{} has no correction '{}'", l.is.file, l.correction))?;
    Ok(Cdl { slope: c.1.slope, offset: c.1.offset, power: c.1.power, sat: c.1.sat })
}
/// What a look is here.
enum Step {
    Cdl(Cdl, &'static str),
    /// Of light of ACES2065-1, and the name that it has in the library.
    File(pn_color::clf::Chain, String),
}
/// A look of an AMF that is a file (CLF) beside it.
fn look_file(path: &std::path::Path, l: &Look) -> Result<Step> {
    let f = named(path, &l.is.file)?;
    let text = pn_base::bounded::text(&f, pn_base::bounded::DOCUMENT)?;
    let sha = pn_engine::hash::sha256(text.as_bytes());
    if !l.is.sha256.is_empty() && l.is.sha256 != sha {
        crate::value::warn(format!("{} is another file than the one that the AMF was written with", l.is.file))
    }
    let chain = pn_color::clf::Chain::parse(&text)?;
    Ok(Step::File(chain, format!("{} {}", stem(&f), &sha[..8])))
}
/// The look as a LUT of the codes that nodes work on, in the library.
fn in_library(app: &App, a: &Args, chain: &pn_color::clf::Chain, name: &str, working: &str) -> Result<String> {
    let s = pn_color::space(working);
    let (to, back) = (s.gamut.to(pn_color::Gamut::Ap0), pn_color::Gamut::Ap0.to(s.gamut));
    let f = pn_base::support_dir().join("LUTs").join("ACES").join(format!("{name} {working}.cube"));
    if !f.is_file() && !app.rehearsing(a) {
        let l = pn_color::Lut::from_fn(65, name, |c| back.apply(chain.apply(to.apply(c.map(|v| s.tf.decode(v as f64))))).map(|v| s.tf.encode(v) as f32));
        std::fs::create_dir_all(f.parent().context("no folder")?)?;
        // (what came there meanwhile is the same: the name has what is in it)
        pn_base::write_output(&f, l.to_cube().as_bytes(), pn_base::Taken::Number)?;
        crate::makers::file_kept("LUTs", &f, &[]);
    }
    Ok(f.to_string_lossy().into_owned())
}
pub(super) fn import(app: &App, a: &Args, seq: &SequenceRef) -> Result<Out> {
    let path = abs_path(a.need("path")?);
    let f = amf::read(pn_base::bounded::text(&path, pn_base::bounded::DOCUMENT)?.as_bytes())?;
    let clips = crate::applies::pictures(seq, a.need_clips("clips", app, seq)?)?;
    let whole = a.bool("project").unwrap_or(true);
    let warn = |s: String| crate::value::warn(s);
    // the light of the recording: by its name; a transform in a file by what it is called
    let mut input = None;
    if let Some(t) = &f.input {
        let by_name = || pn_color::spaces().into_iter().find(|s| s.name == t.description).map(|s| s.id);
        match ids::input(&t.id) {
            _ if t.applied => warn("the file says that the pictures are ACES light already (its input transform is applied): the colour space of the clips stays as it was found".into()),
            Some(x) => {
                if x.stands_in {
                    warn(format!("{} is read as {}, which is nearest to it", t.said(), x.is))
                }
                input = Some(x.is)
            }
            None => {
                input = by_name();
                if input.is_none() {
                    warn(format!("the input transform {} is not known here: the colour space of the clips stays", t.said()))
                }
            }
        }
    }
    let output = f.output.as_ref().filter(|_| whole).and_then(|t| {
        let x = ids::output(&t.id);
        match x {
            _ if t.applied => warn(format!("the pictures have their output transform already, says the file ({}): that of the project stays", t.said())),
            None => warn(format!("the output transform {} is not known here: that of the project stays", t.said())),
            Some(x) if x.stands_in => warn(format!("{} is not here: the one of ACES 2.0 for the same display, {}, is in its place", t.said(), x.is.id)),
            _ => {}
        }
        x.filter(|_| !t.applied)
    });
    let mut compress = false;
    let (mut left, mut steps) = (vec![], vec![]);
    for l in &f.looks {
        let what = || [&l.is.description, &l.is.id, &l.is.file].into_iter().find(|s| !s.is_empty()).cloned().unwrap_or_else(|| "without a name".into());
        if l.is.applied {
            warn(format!("a look is in the pictures already, says the file: {}", what()));
            continue;
        }
        if ids::is_compression(&l.is.id) {
            compress = true;
            continue;
        }
        // (where a correction works: the way back is always said, the way into it not where it is there already)
        let space = || {
            [&l.back, &l.into].into_iter().find_map(|i| ids::working(i)).unwrap_or_else(|| {
                warn(format!("{}: nothing that is known here says where the correction works; it works in ACEScct", what()));
                "acescct"
            })
        };
        let step = match (&l.cdl, l.correction.is_empty(), l.is.file.is_empty()) {
            (Some(c), _, _) => Ok(Step::Cdl(*c, space())),
            (None, false, _) => correction(&path, l).map(|c| Step::Cdl(c, space())),
            (None, true, false) => look_file(&path, l),
            (None, true, true) => Err(anyhow!("it is not known here")),
        };
        match step {
            Ok(x) => steps.push((x, what())),
            Err(e) => {
                warn(format!("a look is not applied, {e:#}: {}", what()));
                left.push(what())
            }
        }
    }
    if compress && !whole {
        warn("the gamut compression of the file is a setting of the project, which was left as it is".into())
    }
    let aces = |s: &&str| matches!(*s, "acescct" | "acescc" | "acescg");
    let corrections = || steps.iter().filter_map(|s| if let Step::Cdl(c, space) = &s.0 { Some((c, *space)) } else { None });
    // all corrections in the space of the first, so that they are what they say; the others in their own
    let working = corrections().map(|c| c.1).find(aces);
    let was = space_id(&app.project().color.working);
    let now = match working {
        _ if !whole => was,
        Some(w) => w.into(),
        None if aces(&was.as_str()) => was,
        None => "acescct".into(),
    };
    // looks of files as LUTs of what the nodes work on
    let mut luts = vec![];
    for (x, what) in &steps {
        luts.push(match x {
            Step::File(chain, name) if !pn_color::find_space(&now).is_some_and(|s| s.cat == pn_color::Category::Linear) => in_library(app, a, chain, name, &now)?,
            Step::File(..) => {
                warn(format!("a look is not applied, its table needs a logarithmic space of work and the project works in {now}: {what}"));
                left.push(what.clone());
                String::new()
            }
            Step::Cdl(..) => String::new(),
        })
    }
    let ((), info) = app.mutate(a, "AMF", |p| {
        if whole {
            let c = &mut p.color;
            super::color::science(c, Some(&json!("aces")), None)?;
            if let Some(w) = working {
                c.working = w.into()
            }
            c.gamut_compress |= compress;
            if let Some(x) = output {
                super::color::set_aces_output(c, x.is);
                c.white = String::new()
            }
        }
        for id in &clips {
            if let Some(s) = input {
                let c = p.clip_mut(seq.id, *id)?;
                if c.kind == ClipKind::Media {
                    c.input.space = s.into()
                }
            }
            for ((x, what), lut) in steps.iter().zip(&luts) {
                if matches!(x, Step::File(..)) && lut.is_empty() {
                    continue;
                }
                let new = p.new_id();
                ed::mutate_grade(p, seq.id, *id, |g| {
                    let free = g.nodes.len() == 1 && g.nodes[0].kind == NodeType::Corrector && g.nodes[0].params.is_empty() && !g.nodes[0].bends() && g.nodes[0].lut.is_empty() && g.output == g.nodes[0].id;
                    if !free {
                        let pos = g.nodes.iter().map(|n| n.pos).fold([0.0, 0.0], |a, b| if b[0] > a[0] { b } else { a });
                        g.nodes.push(Node { id: new, inputs: vec![g.output], pos: [pos[0] + 160.0, pos[1]], ..Default::default() });
                        g.output = new
                    }
                    let n = g.nodes.last_mut().context("no node")?;
                    n.label = what.clone();
                    match x {
                        Step::Cdl(c, space) => {
                            pn_interchange::cdl::put(n, c)?;
                            if *space != now {
                                n.params.set_text("node_space", space)
                            }
                        }
                        Step::File(..) => (n.lut, n.lut_mix) = (lut.clone(), 1.0),
                    }
                    Ok(())
                })?
            }
        }
        Ok(())
    })?;
    if let Some((_, s)) = corrections().find(|c| c.1 != now && c.0.sat != 1.0) {
        warn(format!("a correction works in {s} and the project in {now}: its saturation is that of the project's space"))
    }
    let said = json!({
        "of": f.clip.map(|c| c.name), "aces": f.version.map(|v| v.to_string()).join("."), "input": input, "corrections": corrections().count(), "looks": luts.iter().filter(|l| !l.is_empty()).count(), "gamut_compression": compress && whole, "output": output.map(|x| x.is.id), "left_out": left,
    });
    Ok(with(info, json!({"read": said})).into())
}
