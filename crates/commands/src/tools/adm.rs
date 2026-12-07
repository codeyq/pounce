//! audio_bus op=objects: the timeline as a bed and objects in a file of the Audio Definition Model (ITU-R BS.2076), what it would have in it, and such a file as
//! a timeline (`pn_audio::objects`).
use super::*;
use pn_adm::{Kind, Loudness};
use pn_audio::{Mixer, RenderOpts, objects, wide};
use std::path::PathBuf;
use std::sync::Arc;

pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    ensure!(a.str("path").is_none() || a.str("media").is_none(), "reads a medium or writes a file: media or path, not both");
    ensure!(a.str("layout").is_none() || a.str("media").is_none(), "layout is for a file that is written, not with media");
    if a.str("media").is_some() {
        return open(app, a);
    }
    let layout = a.str("layout");
    let seq = app.seq(a)?;
    let p = app.project();
    let rate = seq.sample_rate;
    let (f, t) = super::audio::range_of(app, a, &seq)?;
    let range = (f.to_scale(rate as i64), t.to_scale(rate as i64));
    let assets: Arc<dyn pn_audio::Assets> = app.engine.sound.assets.clone();
    let Some(path) = a.str("path").map(abs_path) else {
        if let Some(l) = layout {
            let made = wide::Wide::new(&p, &seq, rate, range, assets, l)?;
            return Ok(json!({"layout": l, "items": items(&made.scene()), "channels": made.channels(), "from": time_json(&seq, f), "to": time_json(&seq, t)}).into());
        }
        let made = objects::Objects::new(&p, &seq, rate, range, assets)?;
        return Ok(
            json!({"items": items(made.scene()), "channels": made.channels(), "from": time_json(&seq, f), "to": time_json(&seq, t)}).into(),
        );
    };
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    ensure!(ext == "wav", "beds and objects are written into a .wav file, not '{}'", path.display());
    let over = a.bool("overwrite") == Some(true);
    ensure!(over || !path.exists(), "{} is there already; overwrite=true replaces it", path.display());
    let there = pn_base::Seen::of(&path);
    crate::files::may_put(app, a, &path)?;
    pn_engine::plugins::needed(&p, &seq).context("nothing was written")?;
    let taken = if over { pn_base::Taken::OnlyOrFail(there) } else { pn_base::Taken::Fail };
    // (of what is heard: the bed and the objects on the loudspeakers of the main output)
    let loud = loudness(app, c, &p, &seq, rate, range)?;
    let mut told = |x| {
        (c.progress)(0.5 + 0.5 * x, "writing objects");
        !(c.cancelled)()
    };
    let (made, scene) = match layout {
        Some(l) => wide::write(&path, &p, &seq, rate, range, 24, l, Some(loud), assets, taken, &mut told)?,
        None => objects::write(&path, &p, &seq, rate, range, 24, Some(loud), assets, taken, &mut told)?,
    };
    crate::files::remember(app, &made);
    let mut o = json!({"path": made, "items": items(&scene), "loudness": loud.integrated, "true_peak": loud.max_true_peak, "from": time_json(&seq, f), "to": time_json(&seq, t)});
    let set = |p: &ParamSet, fx: &[Effect]| !p.is_empty() || !fx.is_empty();
    if set(&seq.master, &seq.master_fx) || seq.buses.iter().any(|b| set(&b.audio, &b.afx)) {
        o["note"] = json!(
            "what works on the main output is not in the file, and what works on buses is not on the objects: a renderer makes the mix of them later"
        )
    }
    Ok(o.into())
}
/// What somebody would read of a programme.
fn items(s: &pn_adm::Scene) -> Value {
    let secs = |n: u64| (n as f64 / s.rate as f64 * 1000.0).round() / 1000.0;
    s.items
        .iter()
        .map(|x| {
            let mut o = json!({"name": x.name, "from_s": secs(x.start), "to_s": secs(x.end)});
            match &x.kind {
                Kind::Bed { speakers } => o["bed"] = json!(speakers.iter().map(|s| s.label()).collect::<Vec<_>>()),
                Kind::Object { blocks } => {
                    let r = |v: f64| (v * 10.0).round() / 10.0;
                    let b = blocks.first().copied().unwrap_or_default();
                    o["object"] = json!({"azimuth": r(b.azimuth), "elevation": r(b.elevation), "spread": r(b.width), "moves": blocks.iter().any(|b| b.jump.is_none())})
                }
            }
            o
        })
        .collect()
}
fn loudness(app: &App, c: &Ctx, p: &ProjectRef, s: &SequenceRef, rate: u32, range: (i64, i64)) -> Result<Loudness> {
    let s = p.seq(s.id).cloned().context("timeline")?;
    let mut m = Mixer::new(rate);
    let (mut buf, mut at, mut peak) = (vec![0.0f32; 2 * rate as usize], range.0, 0.0f32);
    let mut last = Default::default();
    while at < range.1 {
        ensure!(!(c.cancelled)(), "cancelled");
        let n = ((range.1 - at) as usize).min(rate as usize);
        let f = m.render(p, &s, at, &mut buf[..2 * n], &*app.engine.sound.assets, &RenderOpts::offline());
        peak = f.true_peak.iter().fold(peak, |m, v| m.max(*v));
        last = f.loudness;
        at += n as i64;
        (c.progress)(0.5 * (at - range.0) as f64 / (range.1 - range.0) as f64, "measuring");
    }
    // (nothing was heard: nothing is said)
    let say = |v: f32| (v > -100.0).then_some((v as f64 * 10.0).round() / 10.0);
    Ok(Loudness {
        integrated: say(last.integrated),
        range: Some((last.range as f64 * 10.0).round() / 10.0),
        max_true_peak: say(20.0 * peak.max(1e-9).log10()),
        max_momentary: say(last.max_momentary),
        max_short: say(last.max_short_term),
    })
}
/// A file with beds and objects as a timeline of its own.
fn open(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let m = a.str("media").unwrap_or("");
    let id = crate::args::parse_id(m).with_context(|| format!("media is media:<id>, not '{m}'"))?;
    let m = p.media.get(&id).cloned().with_context(|| format!("there is no media:{id}; media_get lists them"))?;
    let found =
        pn_adm::file::read_file(&abs_path(&m.path)).map_err(|e| anyhow!("beds and objects of '{}' make no sense: {e:#}", m.name))?;
    let scene = found.scene.with_context(|| {
        format!("'{}' says nothing of beds and objects: it is a recording of {} channels", m.name, found.format.channels)
    })?;
    ensure!(
        !scene.items.is_empty(),
        "'{}' has no bed and no object that could be played{}",
        m.name,
        found.notes.iter().map(|n| format!("; {n}")).collect::<String>()
    );
    let like = app.seq(a).ok();
    let (out, info) = app.mutate(a, "Open beds and objects", |p| {
        let mut ids = vec![];
        let (main, tracks) = objects::tracks(&scene, found.format.channels, id, &mut || {
            ids.push(p.new_id());
            *ids.last().unwrap_or(&0)
        });
        let mut s = Sequence {
            name: if scene.name.is_empty() { m.name.clone() } else { scene.name.clone() },
            rate: like.as_ref().map_or(FrameRate::new(25, 1), |s| s.rate),
            sample_rate: scene.rate,
            main_format: main,
            ..Default::default()
        };
        for (name, format, clip) in tracks {
            s.audio.push(Arc::new(Track {
                id: p.new_id(),
                kind: TrackKind::Audio,
                name,
                clips: vec![Arc::new(clip)],
                feed: Feed { format, ..Default::default() },
                ..Default::default()
            }));
        }
        let n = p.add_sequence(s);
        p.active_sequence = n;
        Ok(json!({"timeline": format!("timeline:{n}"), "items": items(&scene), "main_format": main.id()}))
    })?;
    let mut o = with(info, out);
    if !found.notes.is_empty() {
        o["left_out"] = json!(found.notes)
    }
    if let Some(l) = scene.loudness.and_then(|l| l.integrated) {
        o["loudness"] = json!(l)
    }
    Ok(o.into())
}
