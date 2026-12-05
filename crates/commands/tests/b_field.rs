//! aud-ambisonics, a recording whose file does not say that it is a sound field: Decode › Sound field says it (auto, AmbiX, FuMa, N3D), and it is
//! heard as one, decoded where its source was; one step of undo; refused with words where no stream has the channels of one.
mod common;
use common::*;
use pn_audio::field::{Format, channels, sh, to_ambix};
use pn_base::Time;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SR: u32 = 48_000;
/// A second of noise from a direction (degrees) as a field of an order, written in a format, in a WAV that says nothing of its channels.
fn wav(d: &Path, name: &str, order: usize, az: f64, format: Format) -> PathBuf {
    let c = channels(order);
    let mut y = vec![0.0; c];
    sh(order, az.to_radians(), 0.0, &mut y);
    // what is written is that format: the inverse of its conversion into AmbiX, found channel by channel
    let mut g = vec![0f32; c];
    for k in 0..c {
        let mut e = vec![0f32; c];
        e[k] = 1.0;
        let mut o = vec![0f32; c];
        to_ambix(format, order, &e, &mut o);
        // each channel of the format goes to one of AmbiX with a gain
        let (at, gain) = o.iter().enumerate().find(|x| *x.1 != 0.0).map(|(i, v)| (i, *v)).unwrap();
        g[k] = (y[at] / gain as f64) as f32;
    }
    let mut r = pn_audio::dsp::math::Rng(11);
    let x: Vec<f32> = (0..SR as usize)
        .flat_map(|_| {
            let v = r.gauss() * 0.1;
            g.clone().into_iter().map(move |k| k * v)
        })
        .collect();
    let p = d.join(format!("{name}.wav"));
    pn_audio::offline::write_wav(&p, SR, c as u32, 32, &x).unwrap();
    p
}
fn import(k: &Kit, f: &Path) -> String {
    k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string()
}
/// Energy of each channel of the main output of 5.1 (L R C LFE Ls Rs) over the middle of the second.
fn heard(k: &Kit) -> Vec<f64> {
    let p = k.p();
    let s = p.active().unwrap().clone();
    let mut m = pn_audio::Mixer::new(SR);
    let n = SR as usize / 2;
    let mut out = vec![0.0; n * 6];
    m.render_bed(&p, &s, (SR / 4) as i64, &mut out, &*k.app.engine.sound.assets, &pn_audio::RenderOpts::offline());
    (0..6).map(|c| out.iter().skip(c).step_by(6).map(|v| (*v as f64).powi(2)).sum()).collect()
}
/// Direction of the energy vector of 5.1, degrees to the left.
fn direction(e: &[f64]) -> f64 {
    let at = [Some(30.0), Some(-30.0), Some(0.0), None, Some(110.0), Some(-110.0)];
    let (mut x, mut y) = (0.0, 0.0);
    for (k, a) in at.iter().enumerate() {
        let Some(a) = a else { continue };
        x += e[k] * f64::to_radians(*a).cos();
        y += e[k] * f64::to_radians(*a).sin();
    }
    y.atan2(x).to_degrees()
}
fn off(a: f64, b: f64) -> f64 {
    ((a - b + 540.0) % 360.0 - 180.0).abs()
}
fn field(k: &Kit, m: &str) -> String {
    let p = k.p();
    let id: pn_base::Id = m.trim_start_matches("media:").parse().unwrap();
    serde_json::to_value(p.media[&id].decode.field).unwrap().as_str().unwrap().into()
}

#[test]
fn a_field_that_the_file_does_not_name_is_said_and_heard() {
    for (format, said, order) in [(Format::FuMa, "fuma", 1), (Format::AmbiX, "ambix", 2), (Format::N3D, "n3d", 3)] {
        let k = empty(&format!("b-field-said-{said}"));
        k.ok("timeline", json!({"op": "create", "name": "T", "rate": 25}));
        let f = wav(&k.dir, said, order, 110.0, format);
        let m = import(&k, &f);
        let p = k.p();
        let id: pn_base::Id = m.trim_start_matches("media:").parse().unwrap();
        let layout = p.media[&id].info.audio[0].layout.clone();
        assert!(!layout.starts_with("ambisonic"), "the file says {layout}");
        assert_eq!(p.media[&id].sound_layout(0), layout, "auto is what the file says");
        k.ok("track", json!({"op": "set", "track": "master", "values": {"format": "5.1"}}));
        k.ok("track", json!({"op": "set", "track": "A1", "values": {"format": "5.1"}}));
        k.ok("place", json!({"source": {"media": m}, "mode": "overwrite", "at": 0, "audio_track": "A1"}));
        let before = heard(&k);
        // what the file is
        k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"sound_field": said}}));
        assert_eq!(field(&k, &m), said);
        let p = k.p();
        assert_eq!(p.media[&id].sound_layout(0), pn_model::MediaItem::clone(&p.media[&id]).sound_layout(0));
        assert!(
            pn_audio::sound_field::field_of(&p.media[&id], 0) == Some((order, format)),
            "{said}: {:?}",
            pn_audio::sound_field::field_of(&p.media[&id], 0)
        );
        let e = heard(&k);
        let d = direction(&e);
        assert!(off(d, 110.0) < 5.0, "{said} order {order}: heard at {d:.1} degrees, {e:?}");
        assert!(e[3] == 0.0, "the LFE stays silent");
        // as four channels in a row it was elsewhere
        assert!(off(direction(&before), 110.0) > 20.0, "before: {:.1}", direction(&before));
        // one step back
        k.ok("history", json!({"op": "undo"}));
        assert_eq!(field(&k, &m), "auto");
        k.ok("history", json!({"op": "redo"}));
        assert_eq!(field(&k, &m), said);
    }
}

#[test]
fn another_convention_is_heard_elsewhere_and_a_stereo_file_is_none() {
    let k = empty("b-field-other");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": 25}));
    let f = wav(&k.dir, "fuma", 1, 90.0, Format::FuMa);
    let m = import(&k, &f);
    k.ok("place", json!({"source": {"media": m}, "mode": "overwrite", "at": 0, "audio_track": "A1"}));
    k.ok("track", json!({"op": "set", "track": "master", "values": {"format": "5.1"}}));
    k.ok("track", json!({"op": "set", "track": "A1", "values": {"format": "5.1"}}));
    k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"sound_field": "fuma"}}));
    let right = direction(&heard(&k));
    assert!(off(right, 90.0) < 5.0, "FuMa as FuMa: {right:.1}");
    // the same channels read as AmbiX: Y is taken for Z, the source goes up and is heard in front
    k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"sound_field": "ambix"}}));
    let wrong = direction(&heard(&k));
    assert!(off(wrong, 90.0) > 45.0, "FuMa as AmbiX: {wrong:.1}");
    // what the media says of it, and its choices
    let g = k.ok("param_get", json!({"target": m, "params": ["sound_field"]}));
    assert!(g.to_string().contains("ambix"), "{g}");
    // a stereo file has nothing that could be a field
    let st = k.dir.join("stereo.wav");
    pn_audio::offline::write_wav(&st, SR, 2, 16, &vec![0.0; 2 * SR as usize]).unwrap();
    let s = import(&k, &st);
    let e = k.no("media_set", json!({"op": "set", "ids": [s], "values": {"sound_field": "fuma"}}));
    assert!(e.contains("4, 9 or 16 channels"), "{e}");
    let _ = (Time::ZERO, Arc::new(()));
}

/// `audio_process op=field_mix`: the fields of the timeline as AmbiX into a CAF file, or for 7.1.4 into a WAV; what it refuses, with words.
#[test]
fn the_field_mix_is_written_by_command() {
    let k = empty("b-field-mix");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": 25}));
    let caf = k.dir.join("mix.caf");
    let o = k.ok("audio_process", json!({"op": "field_mix", "path": caf, "to": "1s"}));
    assert!(o["note"].as_str().is_some_and(|n| n.contains("no recording of a sound field") && n.contains("silent")), "{o}");
    std::fs::remove_file(&caf).unwrap();
    let f = wav(&k.dir, "ambix", 2, 30.0, Format::AmbiX);
    let m = import(&k, &f);
    k.ok("place", json!({"source": {"media": m}, "mode": "overwrite", "at": 0, "audio_track": "A1"}));
    k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"sound_field": "ambix"}}));
    let o = k.ok("audio_process", json!({"op": "field_mix", "path": caf, "order": 2}));
    assert_eq!((o["channels"].as_u64(), o["layout"].as_str(), o.get("left_out")), (Some(9), Some("ambisonic 2"), None), "{o}");
    let i = pn_media::probe(&caf).unwrap();
    assert_eq!((i.audio[0].layout.as_str(), i.audio[0].channels), ("ambisonic 2", 9));
    let e = k.no("audio_process", json!({"op": "field_mix", "path": caf, "order": 2}));
    assert!(e.contains("overwrite=true"), "{e}");
    let e = k.no("audio_process", json!({"op": "field_mix", "path": k.dir.join("mix.wav")}));
    assert!(e.contains(".caf"), "{e}");
    let e = k.no("audio_process", json!({"op": "field_mix", "path": caf, "order": 4, "overwrite": true}));
    assert!(e.contains("1 to 3"), "{e}");
    // for loudspeakers with height, and a stereo file beside it that is told
    let st = k.dir.join("stereo.wav");
    pn_audio::offline::write_wav(&st, SR, 2, 16, &vec![0.1; 2 * SR as usize]).unwrap();
    let s = import(&k, &st);
    if k.p().active().unwrap().audio.len() < 2 {
        k.ok("track", json!({"op": "add", "kind": "audio"}));
    }
    k.ok("place", json!({"source": {"media": s}, "mode": "overwrite", "at": 0, "audio_track": "A2"}));
    let wav = k.dir.join("mix.wav");
    let o = k.ok("audio_process", json!({"op": "field_mix", "path": wav, "as": "7.1.4"}));
    assert_eq!((o["channels"].as_u64(), o["left_out"].as_u64()), (Some(12), Some(1)), "{o}");
    assert_eq!(pn_media::probe(&wav).unwrap().audio[0].channels, 12);
}

/// A mono file is put into a sound field by its parameters, on a bus that is one, and is heard there; every step is one of undo; keys, refusals and the
/// field mix by command.
#[test]
fn a_clip_is_put_into_a_sound_field_by_command() {
    let k = empty("b-field-placed");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": 25}));
    let mut r = pn_audio::dsp::math::Rng(12);
    let x: Vec<f32> = (0..SR as usize).map(|_| r.gauss() * 0.1).collect();
    let f = k.dir.join("step.wav");
    pn_audio::offline::write_wav(&f, SR, 1, 32, &x).unwrap();
    let m = import(&k, &f);
    k.ok("track", json!({"op": "set", "track": "master", "values": {"format": "5.1"}}));
    k.ok("place", json!({"source": {"media": m}, "mode": "overwrite", "at": 0, "audio_track": "A1"}));
    let c = format!("clip:{}", k.p().active().unwrap().audio[0].clips[0].id);
    // its place alone is told to wait for the switch, and changes nothing
    let was = heard(&k);
    let o = k.ok("param_set", json!({"target": c, "values": {"field_azimuth": -100}}));
    assert!(o.to_string().contains("field_on"), "{o}");
    assert_eq!(heard(&k), was);
    // a bus that is a field, the track a stereo one
    let b = k.ok("audio_bus", json!({"op": "add", "name": "Field", "format": "ambisonic", "sources": ["A1"]}));
    k.ok("param_set", json!({"target": c, "values": {"field_on": true}}));
    let d = direction(&heard(&k));
    assert!(off(d, -100.0) < 5.0, "{d:.1}");
    k.ok("history", json!({"op": "undo"}));
    assert!(off(direction(&heard(&k)), 0.0) < 1.0, "not put anywhere it is ahead");
    k.ok("history", json!({"op": "redo"}));
    // keyed, up and wide
    for at in [0.0, 0.8] {
        k.ok("keyframe", json!({"op": "add", "target": c, "param": "field_azimuth", "at": at, "value": 60}));
    }
    k.ok("param_set", json!({"target": c, "values": {"field_elevation": 20, "field_spread": 30}}));
    let d = direction(&heard(&k));
    assert!(off(d, 60.0) < 5.0, "{d:.1}");
    // its direction says where it is, not its pan; it is no recording that could be turned
    assert!(k.no("param_set", json!({"target": c, "values": {"pan": 50}})).contains("field_azimuth"));
    assert!(k.no("param_set", json!({"target": c, "values": {"field_yaw": 50}})).contains("field_on=true"));
    assert!(k.ok("audio_bus", json!({"op": "list"}))["buses"][0]["format"] == "ambisonic", "{b}");
    assert!(k.no("track", json!({"op": "set", "track": "A1", "values": {"format": "ambisonic"}})).contains("format is one of"));
    assert!(k.no("track", json!({"op": "set", "track": "master", "values": {"format": "ambisonic"}})).contains("main output"));
    // in the field mix, on and off its bus
    let caf = k.dir.join("mix.caf");
    let o = k.ok("audio_process", json!({"op": "field_mix", "path": caf, "order": 1}));
    assert!(o.get("left_out").is_none() && o.get("note").is_none(), "{o}");
    k.ok("param_set", json!({"target": c, "values": {"field_on": false}}));
    k.ok("audio_bus", json!({"op": "route", "source": "A1", "to": "main"}));
    let o = k.ok("audio_process", json!({"op": "field_mix", "path": caf, "order": 1, "overwrite": true}));
    assert!(o["left_out"] == 1 && o["note"].as_str().is_some_and(|n| n.contains("field_on=true")), "{o}");
}
