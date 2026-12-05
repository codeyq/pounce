//! `audio_process op=field_mix` (aud-ambisonics): the sound fields of a timeline mixed into one, written as AmbiX (a CAF file whose channel layout
//! says so) or decoded for loudspeakers with height (5.1.4, 7.1.4, a WAV file); `pn_audio::field_mix` says how it is made.
use super::*;
use pn_audio::field_mix::{self, Out as As};
use std::sync::Arc;

pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let order = a.f64("order").unwrap_or(3.0);
    ensure!([1.0, 2.0, 3.0].contains(&order), "order is 1, 2 or 3 (the channels of AmbiX: 4, 9 or 16), not {order}");
    let order = order as usize;
    let out = match a.str("as").unwrap_or("ambix") {
        "ambix" => As::Ambix(order),
        "5.1.4" => As::Surround514(order),
        "7.1.4" => As::Surround714(order),
        x => bail!("as: {x} is none of ambix, 5.1.4, 7.1.4"),
    };
    let path = std::path::PathBuf::from(a.str("path").context("path: the file to write (.caf of AmbiX, .wav of 5.1.4 or 7.1.4)")?);
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let want = if matches!(out, As::Ambix(_)) { "caf" } else { "wav" };
    ensure!(
        ext == want,
        "{} is written into a .{want} file, not '{}'",
        if want == "caf" { "AmbiX" } else { "a layout with height" },
        path.display()
    );
    ensure!(a.bool("overwrite") == Some(true) || !path.exists(), "{} is there already; overwrite=true replaces it", path.display());
    // the rules of every file that a command writes: never onto recordings or the project, nothing replaced that was not agreed to
    let there = pn_base::Seen::of(&path);
    crate::files::may_put(app, a, &path)?;
    let fields =
        p.media.values().filter(|m| (0..m.info.audio.len() as u32).any(|s| pn_audio::sound_field::field_of(m, s).is_some())).count();
    let (in_it, left) = field_mix::heard(&p, &seq);
    let (f, t) = super::audio::range_of(app, a, &seq)?;
    let rate = seq.sample_rate;
    let (from, to) = (f.to_scale(rate as i64), t.to_scale(rate as i64));
    let seq_ref = p.seq(seq.id).cloned().context("timeline")?;
    let assets: Arc<dyn pn_audio::Assets> = app.engine.sound.assets.clone();
    let taken = if a.bool("overwrite") == Some(true) { pn_base::Taken::OnlyOrFail(there) } else { pn_base::Taken::Fail };
    pn_engine::plugins::needed(&p, &seq_ref).context("nothing was written")?;
    let made = field_mix::write(&path, &p, &seq_ref, rate, (from, to), out, assets, taken, &mut |x| {
        (c.progress)(x, "mixing the sound fields");
        !(c.cancelled)()
    })?;
    crate::files::remember(app, &made);
    let layout = match out {
        As::Ambix(n) => format!("ambisonic {n}"),
        As::Surround514(_) => "5.1.4".into(),
        As::Surround714(_) => "7.1.4".into(),
    };
    let mut o = json!({"path": made, "channels": out.channels(), "layout": layout, "order": order, "from": time_json(&seq, f), "to": time_json(&seq, t)});
    if left > 0 {
        o["left_out"] = json!(left);
        o["note"] = json!(format!(
            "{left} clips of sound that are no sound field are not in it; param_set field_on=true puts a clip into it, field_azimuth and field_elevation say where"
        ));
    }
    // (written all the same, and said: whoever asks for it may be making the file of a timeline that has none yet)
    if in_it == 0 {
        o["note"] = json!(format!(
            "'{}' has no recording of a sound field on it ({fields} in the project) and no clip that was put into one: what was written is silent; media_set values.sound_field (Inspector › Audio › Sound field) says what a file of 4, 9 or 16 channels is, param_set field_on=true puts a clip into the field",
            seq.name
        ));
    }
    Ok(o.into())
}
