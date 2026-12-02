//! `render op=patch`: pictures of the timeline in the place of others inside a movie that is there (out-patch). Everything that the pictures have to agree in is
//! taken from the movie; which of its pictures go is told by its timecode, or by `at`.
use super::*;
use pn_engine::export::tags_for;
use pn_engine::job as jobs;

/// The settings with which a timeline writes pictures like those of a movie.
/// `said`: what the call says itself.
fn like(v: &VideoStream, seq: &Sequence, p: &Project, said: &Value) -> Result<Value> {
    let codec = match (v.codec.as_str(), v.bit_depth, v.chroma) {
        ("h264", ..) => "h264",
        ("hevc", 8, _) => "hevc",
        ("hevc", _, 422) => "hevc42210",
        ("hevc", ..) => "hevc10",
        (c, ..) if c.starts_with("prores_") && !c.contains("raw") => match c {
            "prores_422_proxy" => "prores422_proxy",
            "prores_422_lt" => "prores422_lt",
            "prores_422" => "prores422",
            "prores_422_hq" => "prores422_hq",
            "prores_4444" => "prores4444",
            _ => "prores4444_xq",
        },
        (c, ..) => bail!("its pictures are {c}, which Pounce does not write"),
    };
    let mut o = json!({"kind": "movie", "codec": codec, "width": v.width, "height": v.height, "audio": "none", "all_intra": true, "full_range": v.tags.full_range});
    colours(v, seq, p, said, &mut o)?;
    if v.alpha {
        o["alpha"] = json!("straight");
    }
    Ok(o)
}
/// The colours of a movie as a timeline writes them. Where its tags name one space that is it; where they say nothing of primaries or transfer, or name several
/// spaces, it is the one that the timeline is delivered in, if that agrees with what they do say. Nothing is guessed.
fn colours(v: &VideoStream, seq: &Sequence, p: &Project, said: &Value, o: &mut Value) -> Result<()> {
    let tags = (v.tags.primaries, v.tags.transfer, v.tags.matrix);
    let untold = |x: u16| matches!(x, 0 | 2);
    let agrees = |of: (u16, u16, u16)| [(tags.0, of.0), (tags.1, of.1), (tags.2, of.2)].into_iter().all(|(t, o)| untold(t) || t == o);
    let mine = &p.color_of(seq).output;
    let ours = tags_for(pn_color::space(mine));
    let whole = !untold(tags.0) && !untold(tags.1) && !untold(tags.2);
    if let Some(s) = said["color_space"].as_str() {
        // somebody knows it: it only has to be no other one than the movie says
        let of = pn_color::find_space(s).map(|d| tags_for(d.space)).with_context(|| format!("there is no colour space '{s}'"))?;
        ensure!(agrees(of), "its colours are tagged {}/{}/{}, {s} is {}/{}/{}: the new pictures would have other colours than those beside them", tags.0, tags.1, tags.2, of.0, of.1, of.2);
    } else if !agrees(ours) {
        let named: Vec<&str> = pn_color::SPACES.iter().filter(|d| whole && d.cat == pn_color::Category::Display && tags_for(d.space) == tags).map(|d| d.id).collect();
        match named[..] {
            [one] => o["color_space"] = json!(one),
            [] if whole => bail!("its colours are tagged {}/{}/{}, which is no space that Pounce writes by itself: give color_space in settings", tags.0, tags.1, tags.2),
            [] => bail!("its colours are tagged {}/{}/{}, which does not say what they are, and the timeline is delivered in {mine} ({}/{}/{}), which is something else: give color_space in settings", tags.0, tags.1, tags.2, ours.0, ours.1, ours.2),
            _ => bail!("its colours are tagged {}/{}/{}, which is what {} are, and the timeline is delivered in {mine}: say with color_space in settings which of them it is", tags.0, tags.1, tags.2, named.join(", ")),
        }
    }
    // the new pictures say of themselves what those beside them say
    if !whole {
        o["tags"] = json!([tags.0, tags.1, tags.2])
    }
    Ok(())
}
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let path = abs_path(a.need("path")?);
    ensure!(path.is_file(), "{} is not there: patch needs the movie whose pictures are replaced", path.display());
    let name = path.display();
    if let Some(e) = pn_media::patch::problem(&path) {
        bail!("{e}")
    }
    let seq = app.seq(a)?;
    let p = app.project();
    let (n, tc) = pn_media::patch::facts(&path)?;
    let info = pn_media::probe(&path)?;
    let v = info.video.first().with_context(|| format!("{name} has no picture"))?;
    ensure!(v.rate == seq.rate, "{name} has {} frames a second, the timeline {}", v.rate, seq.rate);
    let (from, to) = crate::there::range(app, a, &seq)?;
    ensure!(from.is_some() && to.is_some(), "patch needs from and to: the range of the timeline whose pictures go into the movie");
    let j = RenderJob { sequence: seq.id, mark_in: from, mark_out: to, ..Default::default() };
    let (x, y) = jobs::range(&j, &seq)?;
    let first = match (a.i64("picture"), tc) {
        (Some(k), _) => k,
        (None, Some(t)) => x + seq.rate.to_frame_round(seq.start_tc) - t,
        (None, None) => bail!("{name} has no timecode: say with picture which of its pictures the range begins with (0 is the first)"),
    };
    ensure!(first >= 0 && first + (y - x) <= n as i64, "the range is pictures {first} to {} of {name}, which has {n}{}", first + (y - x), if a.get("picture").is_none() { "; its timecode says so, picture says another place" } else { "" });
    ensure!(a.bool("overwrite") == Some(true) || a.bool("dry_run") == Some(true), "patch changes {name}: pictures {first} to {} of it are replaced, nothing else; overwrite=true says that this is meant", first + (y - x));
    let mut set = like(v, &seq, &p, a.get("settings").unwrap_or(&Value::Null)).with_context(|| format!("{name} cannot be patched"))?;
    for (k, x) in a.get("settings").and_then(Value::as_object).into_iter().flatten() {
        set[k] = x.clone();
    }
    (set["patch"], set["patch_at"]) = (json!(true), json!(first));
    let mut m = serde_json::Map::new();
    for k in ["timeline", "from", "to", "start", "force", "name", "dry_run", "label", "expect_rev"] {
        if let Some(x) = a.get(k) {
            m.insert(k.into(), x.clone());
        }
    }
    // (asked what it would do, it asks for no leave)
    m.insert("overwrite".into(), json!(true));
    m.insert("op".into(), json!("add"));
    m.insert("path".into(), json!(path));
    m.insert("settings".into(), set);
    let o = render::add(app, &Args::new(Value::Object(m))?)?;
    Ok(with(o.json, json!({"patch": {"first_picture": first, "pictures": y - x, "of": n}})).into())
}
