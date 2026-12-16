mod common;
use common::*;
use pn_base::*;
use pn_interchange::*;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const CAN: Can = Can {
    records: false,
    switched_off: false,
    kinds: false,
    labels: false,
    grades: false,
    effects: false,
    tracks: false,
    markers: false,
    unlinked: false,
    handles: true,
    ..Can::ALL
};

/// Without what the format does not have; placement of transitions in frames.
fn known(mut v: Value) -> Value {
    let rate: FrameRate = serde_json::from_value(v["rate"].clone()).unwrap();
    for k in ["mark_in", "mark_out"] {
        v.as_object_mut().unwrap().remove(k);
    }
    v["markers"] = Value::Null;
    if v["multicam"] == true {
        v["sample_rate"] = Value::Null;
    }
    for list in ["video", "audio", "subs"] {
        let tracks = v[list].as_array_mut().unwrap();
        while tracks.last().is_some_and(|t| t["clips"].as_array().unwrap().is_empty()) {
            tracks.pop();
        }
        for t in tracks {
            t.as_object_mut().unwrap().remove("name");
            let clips = t["clips"].as_array_mut().unwrap();
            for i in 0..clips.len() {
                let at = |c: &Value| (c["start"].as_i64().unwrap(), c["start"].as_i64().unwrap() + c["dur"].as_i64().unwrap());
                let touches = i > 0 && at(&clips[i - 1]).1 == at(&clips[i]).0;
                let c = &mut clips[i];
                for side in ["head", "tail"] {
                    let Some(h) = c.get_mut(side).and_then(Value::as_object_mut) else { continue };
                    let before = Time(h["dur"].as_i64().unwrap()).mul_f64(h["align"].as_f64().unwrap());
                    h.insert("align".into(), json!(if touches && side == "head" { rate.to_frame_round(before) } else { 0 }));
                }
                for m in c.get_mut("markers").and_then(Value::as_array_mut).into_iter().flatten() {
                    m["color"] = Value::Null;
                }
                if list == "subs" {
                    c["name"] = Value::Null;
                }
                if c["sequence"].is_object() {
                    c["sequence"] = known(c["sequence"].take());
                }
            }
        }
    }
    v
}
/// Retimed sources may move by a few billionths of a second.
fn close(a: &Value, b: &Value, path: &str) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => x
            .keys()
            .chain(y.keys().filter(|k| !x.contains_key(*k)))
            .find_map(|k| close(x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null), &format!("{path}.{k}"))),
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            x.iter().zip(y).enumerate().find_map(|(i, (p, q))| close(p, q, &format!("{path}[{i}]")))
        }
        (Value::Number(x), Value::Number(y)) if path.ends_with(".src_in") && (x.as_i64().unwrap() - y.as_i64().unwrap()).abs() <= 8 => None,
        (Value::Number(x), Value::Number(y))
            if path.ends_with(".speed") && (x.as_f64().unwrap() / y.as_f64().unwrap() - 1.0).abs() < 1e-9 =>
        {
            None
        }
        _ => diff(a, b, path),
    }
}
/// Sound clips of nests without sound do not come back (and are reported).
fn silent_nests(p: &Project) -> bool {
    let silent = |id: Id| p.seq(id).is_some_and(|n| n.audio.iter().all(|t| t.clips.is_empty()));
    p.sequences.values().flat_map(|s| &s.audio).flat_map(|t| &t.clips).any(|c| c.is_nested() && silent(c.sequence))
}
#[test]
fn round_trip_of_everything_the_format_has() {
    for seed in seeds(400) {
        let mut rng = Rng(seed);
        let (p, id) = project(&mut rng, CAN);
        if silent_nests(&p) {
            let (_, w) = export(&p, id, Format::Fcpxml, &ExportOptions::default()).unwrap();
            assert!(w.iter().any(|w| w.what.contains("that have no sound")), "{w:?}");
            continue;
        }
        let (q, back, _, report) = round_trip(&p, id, Format::Fcpxml);
        if let Some(d) = close(&known(canonical(&p, id)), &known(canonical(&q, back)), "") {
            panic!("seed {seed}: {d}");
        }
        assert!(report.warnings.is_empty(), "seed {seed}: {:?}", report.warnings);
    }
}

const RESOURCES: &str = r##"<resources>
    <format id="r1" name="FFVideoFormat1080p24" frameDuration="100/2400s" width="1920" height="1080" colorSpace="1-1-1 (Rec. 709)"/>
    <format id="r2" name="FFVideoFormat3840x2160p24"/><format id="r9" frameDuration="100/2500s" width="1920" height="1080"/><format id="r10" name="FFVideoFormatRateUndefined" width="3000" height="2000"/>
    <asset id="a1" name="A001" uid="X" start="36000s" duration="100s" hasVideo="1" format="r2" hasAudio="1" videoSources="1" audioSources="1" audioChannels="2" audioRate="48000"><media-rep kind="proxy-media" src="file:///p.mov"/><media-rep kind="original-media" sig="S" src="file:///Volumes/M/A%20001.mov"><bookmark>x</bookmark></media-rep><metadata><md key="com.apple.proapps.studio.reel" value="REEL7"/><md key="com.apple.proapps.mio.cameraName" value="Zf"/></metadata></asset>
    <asset id="a2" name="Song" start="0s" duration="300s" hasAudio="1" audioSources="1" audioChannels="2" audioRate="44.1k"><media-rep src="./Media/song.wav"/></asset>
    <asset id="a3" name="Dual" start="0s" duration="60s" hasVideo="1" format="r9" hasAudio="1" audioSources="1" audioChannels="4" audioRate="48000"><media-rep src="file:///d.mxf"/></asset>
    <asset id="a4" name="Photo" start="0s" duration="0s" hasVideo="1" format="r10"><media-rep src="file:///photo.jpg"/></asset>
    <effect id="e1" name="Cross Dissolve" uid="FxPlug:4731E73A"/><effect id="e2" name="Audio Crossfade" uid="FFAudioTransition"/><effect id="e3" name="Basic Title" uid=".../Basic Title.moti"/><effect id="e4" name="Star Wipe" uid="x"/><effect id="e5" name="Color Adjustments" uid="FFColorAdjustments"/><effect id="e6" name="Custom" uid=".../Solids/Custom.motn"/>
    <media id="m1" name="Nest"><sequence format="r1" duration="10s" tcStart="0s" tcFormat="NDF"><spine><asset-clip ref="a1" offset="0s" name="in nest" start="36005s" duration="10s"/></spine></sequence></media>
    <media id="m2" name="Cam"><multicam format="r1" tcStart="0s" tcFormat="NDF"><mc-angle name="Wide" angleID="W"><asset-clip ref="a1" offset="0s" name="w" duration="50s"/></mc-angle><mc-angle name="Close" angleID="C"><gap name="Gap" offset="0s" duration="1s"/><asset-clip ref="a3" offset="1s" name="c" duration="40s" srcEnable="video"/></mc-angle></multicam></media>
  </resources>"##;
fn document(spine: &str, sequence: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><!DOCTYPE fcpxml><fcpxml version="1.11">{RESOURCES}<library location="file:///L.fcpbundle/"><event name="E" uid="U"><project name="My Film" uid="P" modDate="2026-01-01 00:00:00 +0000"><sequence format="r1" duration="60s" tcStart="3600s" tcFormat="NDF" audioLayout="stereo" audioRate="48k" {sequence}><spine>{spine}</spine></sequence></project>
        <asset-clip name="A001" ref="a1" duration="100s"><keyword start="0s" duration="2s" value="sea, sky"/></asset-clip></event></library></fcpxml>"#
    )
}
fn read(spine: &str) -> (Project, SequenceRef, ImportReport) {
    let mut p = Project { default_w: 1920, default_h: 1080, ..Default::default() };
    let o = ImportOptions { base_dir: Some("/proj".into()), ..Default::default() };
    let r = import(&mut p, document(spine, "").as_bytes(), "fcpxml", &o).unwrap_or_else(|e| panic!("{e:#}"));
    check(&p);
    let s = p.seq(r.sequences[0]).unwrap().clone();
    (p, s, r)
}
fn frames(s: &Sequence, t: &Track) -> Vec<(i64, i64, i64, String)> {
    t.clips
        .iter()
        .map(|c| (s.rate.to_frame_round(c.start), s.rate.to_frame_round(c.dur), s.rate.to_frame_round(c.src_in), c.name.clone()))
        .collect()
}
fn own(list: &[(i64, i64, i64, &str)]) -> Vec<(i64, i64, i64, String)> {
    list.iter().map(|x| (x.0, x.1, x.2, x.3.to_string())).collect()
}

#[test]
fn storyline_lanes_and_roles() {
    let (p, s, r) = read(
        r#"<asset-clip ref="a1" offset="3600s" name="first" duration="5s" audioRole="dialogue">
             <title ref="e3" lane="2" offset="36001s" name="T" start="3600s" duration="2s"><param name="Position" key="9999/999166631/999166633/1/100/101" value="0 -270"/><text><text-style ref="ts1">Hello</text-style><text-style ref="ts2"> there</text-style></text><text-style-def id="ts1"><text-style font="Avenir" fontSize="90" fontFace="Bold Italic" fontColor="1 0 0 1" alignment="left"/></text-style-def><text-style-def id="ts2"><text-style font="Avenir" fontSize="20"/></text-style-def></title>
             <asset-clip ref="a2" lane="-1" offset="36002s" name="song" start="10s" duration="20s" audioRole="music.music-1"><adjust-volume amount="-12dB"><param name="amount"><fadeIn type="easeIn" duration="1s"/><fadeOut type="linear" duration="2s"/></param></adjust-volume></asset-clip>
             <video ref="a4" lane="1" offset="36003s" name="photo" start="3600s" duration="3s"/>
             <caption lane="3" offset="36001s" name="c" start="3600s" duration="1s" role="iTT?captionFormat=ITT.en"><text placement="top"><text-style ref="cs1">Line 1
Line 2</text-style></text><text-style-def id="cs1"><text-style font=".AppleSystemUIFont" fontSize="13" fontFace="Regular" fontColor="1 1 1 1" italic="1" backgroundColor="0 0 0 1"/></text-style-def></caption>
             <marker start="36001s" duration="100/2400s" value="m" note="n"/><chapter-marker start="36002s" duration="1s" value="ch" posterOffset="1200/2400s"/>
           </asset-clip>
           <transition name="Cross Dissolve" offset="3604.5s" duration="1s"><filter-video ref="e1" name="Cross Dissolve"/><filter-audio ref="e2" name="Audio Crossfade"/></transition>
           <asset-clip ref="a1" offset="3605s" name="second" start="36010s" duration="5s" enabled="0" audioRole="dialogue"><filter-video ref="e5" name="Color Adjustments"/></asset-clip>
           <gap name="Gap" offset="3610s" start="3600s" duration="2s"><spine lane="1" offset="3600s"><asset-clip ref="a1" offset="0s" name="s1" start="36020s" duration="1s" srcEnable="video"/><transition offset="3/4s" duration="1/2s"><filter-video ref="e4"/></transition><asset-clip ref="a1" offset="1s" name="s2" start="36030s" duration="1s" srcEnable="video"/></spine><marker start="3601s" duration="100/2400s" value="on gap"/></gap>
           <asset-clip ref="a3" offset="3612s" name="dual" start="5s" duration="4s" audioStart="4s" audioDuration="6s"><conform-rate scaleEnabled="0" srcFrameRate="25"/><audio-channel-source srcCh="1" role="dialogue.boom-1"/><audio-channel-source srcCh="2" role="dialogue.lav-2"><adjust-volume amount="3dB"/></audio-channel-source><audio-channel-source srcCh="3, 4" enabled="0"/></asset-clip>"#,
    );
    let f = |t: Time| s.rate.to_frame_round(t);
    assert_eq!((s.name.as_str(), s.rate, f(s.start_tc)), ("My Film", FrameRate::new(24, 1), 86400));
    assert_eq!(frames(&s, &s.video[0]), own(&[(0, 120, 0, "first"), (120, 120, 240, "second"), (288, 96, 120, "dual")]));
    let c = &s.video[0].clips;
    let head = c[1].head.as_ref().unwrap();
    assert_eq!((f(head.dur), head.align, c[1].enabled), (24, 0.5, false));
    assert_eq!(
        c[0].markers.iter().map(|m| (f(m.t), f(m.dur), m.name.as_str(), m.color)).collect::<Vec<_>>(),
        [(24, 0, "m", LabelColor::None)]
    );
    let marks: Vec<_> = s.markers.iter().map(|m| (f(m.t), m.name.as_str(), m.color, m.chapter.clone().map(|c| f(c.thumb)))).collect();
    assert_eq!(marks, [(48, "ch", LabelColor::Orange, Some(12)), (264, "on gap", LabelColor::None, None)], "a chapter and a marker on a gap are those of the timeline");
    // lane 1: the photo, then the connected storyline
    assert_eq!(frames(&s, &s.video[1]), own(&[(72, 72, 0, "photo"), (240, 24, 480, "s1"), (264, 24, 720, "s2")]));
    assert_eq!(s.video[1].clips[2].head.as_ref().map(|h| f(h.dur)), Some(12));
    let t = &s.video[2].clips[0];
    let tv = |k: &str| t.gen_params.value(schemas::title(), k, Time::ZERO);
    assert_eq!((f(t.start), f(t.dur), t.gen_params.text("text"), t.gen_params.text("font")), (24, 48, "Hello there", "Avenir"));
    assert_eq!(
        (tv("size")[0], tv("weight")[0], tv("italic")[0], tv("align")[0], tv("position")[..2].to_vec(), tv("color")[..2].to_vec()),
        (90.0, 700.0, 1.0, 0.0, vec![0.5, 0.75], vec![1.0, 0.0])
    );
    // embedded sound with its crossfade, the second voice of the camera, the song
    assert_eq!(frames(&s, &s.audio[0])[..2], own(&[(0, 120, 0, "first"), (120, 120, 240, "second")])[..]);
    assert_eq!(s.audio[0].clips[1].head.as_ref().map(|h| (h.kind.as_str(), f(h.dur))), Some(("audio_fade", 24)));
    assert!(s.audio[0].clips[0].link != 0 && s.audio[0].clips[0].link == c[0].link);
    let dual: Vec<_> = s
        .audio
        .iter()
        .flat_map(|t| &t.clips)
        .filter(|a| a.name == "dual")
        .map(|a| (f(a.start), f(a.dur), f(a.src_in), a.channel_mode, a.link == c[2].link))
        .collect();
    assert_eq!(dual, [(264, 144, 96, 1, true), (264, 144, 96, 2, true)], "a J cut of two voices");
    let song = s.audio.iter().flat_map(|t| &t.clips).find(|a| a.name == "song").unwrap();
    assert_eq!(
        (
            f(song.start),
            f(song.dur),
            f(song.src_in),
            f(song.fade_in),
            f(song.fade_out),
            song.audio.float(schemas::clip_audio(), "volume", Time::ZERO)
        ),
        (48, 480, 240, 24, 48, -12.0)
    );
    assert!(s.audio.iter().any(|t| t.name == "Music"));
    let cap = &s.subs[0].clips[0];
    assert_eq!(
        (f(cap.start), f(cap.dur), cap.gen_params.text("text"), cap.gen_params.value(schemas::title(), "italic", Time::ZERO)[0]),
        (24, 24, "Line 1\nLine 2", 1.0)
    );
    let m = p.media_item(c[0].media).unwrap();
    assert_eq!(
        (m.path.as_str(), m.info.start_tc, m.info.reel.as_str(), m.info.video[0].width, m.info.camera(), &m.keywords[..]),
        ("/Volumes/M/A 001.mov", Some(864_000), "REEL7", 3840, "Zf", &["sea".to_string(), "sky".into()][..])
    );
    assert_eq!(p.media.values().find(|m| m.name == "song.wav").unwrap().path, "/proj/Media/song.wav");
    assert!(p.media.values().find(|m| m.name == "photo.jpg").unwrap().info.is_still());
    for what in ["several styles", "Color Adjustments"] {
        assert!(r.warnings.iter().any(|w| w.what.contains(what)), "{what}: {:?}", r.warnings);
    }
}
#[test]
fn retiming() {
    let (p, s, r) = read(
        r#"<asset-clip ref="a1" offset="3600s" name="half" start="4s" duration="4s"><timeMap frameSampling="optical-flow" preservesPitch="0"><timept time="0s" value="36000s" interp="smooth2"/><timept time="200s" value="36100s" interp="smooth2"/></timeMap></asset-clip>
           <asset-clip ref="a1" offset="3604s" name="back" start="10s" duration="4s"><timeMap><timept time="0s" value="36100s" interp="linear"/><timept time="50s" value="36000s" interp="linear"/></timeMap></asset-clip>
           <asset-clip ref="a1" offset="3608s" name="hold" start="0s" duration="2s"><timeMap><timept time="0s" value="36007s" interp="linear"/><timept time="2s" value="36007s" interp="linear"/></timeMap></asset-clip>
           <asset-clip ref="a1" offset="3610s" name="ramp" start="1s" duration="4s"><timeMap><timept time="0s" value="36000s" interp="smooth2"/><timept time="3s" value="36003s" interp="smooth2"/><timept time="5s" value="36013s" interp="smooth2"/></timeMap></asset-clip>
           <asset-clip ref="a3" offset="3614s" name="conformed" start="2s" duration="2s" srcEnable="video"><conform-rate srcFrameRate="25"/></asset-clip>"#,
    );
    let f = |t: Time| s.rate.to_frame_round(t);
    let c = &s.video[0].clips;
    assert_eq!((c[0].speed, f(c[0].src_in), c[0].retime, c[0].preserve_pitch), (0.5, 48, RetimeMode::OpticalFlow, false));
    assert_eq!((c[1].speed, c[1].reverse, f(c[1].src_in)), (2.0, true, 24 * (80 - 8)), "from 80 s backwards");
    assert_eq!((c[2].freeze, f(c[2].src_in)), (true, 7 * 24));
    assert_eq!((c[3].remap.len(), f(c[3].source_time(c[3].start)), f(c[3].source_time(c[3].start + Time::SECOND * 3))), (3, 24, 24 * 8));
    assert!((c[4].speed - 0.96).abs() < 1e-12);
    assert_eq!(c[4].src_in, Time::from_secs(1.92), "25 fps played at 24");
    // the sound is retimed with its picture
    assert_eq!(
        s.audio[0].clips.iter().map(|a| (a.speed, a.reverse, a.freeze, a.remap.len())).collect::<Vec<_>>(),
        [(0.5, false, false, 0), (2.0, true, false, 0), (1.0, false, true, 0), (1.0, false, false, 3)]
    );
    assert!(r.warnings.iter().any(|w| w.what.contains("smoothed speed")), "{:?}", r.warnings);
    let _ = p;
}
#[test]
fn adjustments() {
    let (_, s, r) = read(
        r#"<asset-clip ref="a1" offset="3600s" name="moved" start="36002s" duration="4s" srcEnable="video">
             <adjust-crop mode="trim"><trim-rect left="10" bottom="5"/></adjust-crop><adjust-conform type="fill"/>
             <adjust-transform position="-10 10" scale="-0.5 0.5" rotation="30" anchor="0 10"><param name="position"><keyframeAnimation><keyframe time="36002s" value="-5 10" interp="easeOut"/><keyframe time="36004s" value="10 20" interp="easeIn"/></keyframeAnimation></param></adjust-transform>
             <adjust-blend amount="0.5" mode="10 (Screen)"><param name="amount"><fadeIn duration="1s"/></param></adjust-blend><adjust-stabilization type="automatic"/></asset-clip>
           <asset-clip ref="a1" offset="3604s" name="cropped" duration="4s" srcEnable="video"><adjust-crop mode="crop"><crop-rect left="0" top="0" right="88.8888888888889" bottom="50"/></adjust-crop></asset-clip>
           <asset-clip ref="a1" offset="3608s" name="burns" duration="4s" srcEnable="video"><adjust-crop mode="pan"><pan-rect/><pan-rect left="44.4444444444444" right="44.4444444444444" top="25" bottom="25"/></adjust-crop></asset-clip>
           <video ref="e6" offset="3612s" name="Custom" duration="2s"/>"#,
    );
    let f = |t: Time| s.rate.to_frame_round(t);
    let sv = schemas::clip_video();
    let c = &s.video[0].clips;
    let v = |c: &Clip, k: &str, t: Time| c.video.value(sv, k, t);
    let k = c[0].video.keys("position").unwrap();
    assert_eq!(
        k.iter().map(|k| (f(k.t), k.v[0], k.v[1], k.interp)).collect::<Vec<_>>(),
        [(0, -54.0, -108.0, Interp::Bezier), (48, 108.0, -216.0, Interp::Linear)]
    );
    assert_eq!(k[0].ease, EASE_DEFAULT);
    assert_eq!(
        (
            v(&c[0], "zoom", Time::ZERO)[..2].to_vec(),
            v(&c[0], "flip_h", Time::ZERO)[0],
            v(&c[0], "rotation", Time::ZERO)[0],
            v(&c[0], "anchor", Time::ZERO)[1]
        ),
        (vec![0.5, 0.5], 1.0, -30.0, -108.0)
    );
    assert_eq!(
        (
            v(&c[0], "crop", Time::ZERO),
            v(&c[0], "opacity", Time::ZERO)[0],
            v(&c[0], "blend", Time::ZERO)[0],
            v(&c[0], "fit", Time::ZERO)[0],
            f(c[0].fade_in),
            v(&c[0], "fade_curve", Time::ZERO)[0]
        ),
        ([108.0, 0.0, 0.0, 54.0], 50.0, 4.0, 1.0, 24, 2.0)
    );
    // the top left quarter fills the frame
    assert_eq!(
        (v(&c[1], "zoom", Time::ZERO)[0], v(&c[1], "anchor", Time::ZERO)[..2].iter().map(|x| x.round()).collect::<Vec<_>>()),
        (2.0, vec![-480.0, -270.0])
    );
    let z = c[2].video.keys("zoom").unwrap();
    assert_eq!(z.iter().map(|k| (f(k.t), k.v[0])).collect::<Vec<_>>(), [(0, 1.0), (96, 2.0)]);
    for what in ["adjust-stabilization", "generator 'Custom'"] {
        assert!(r.warnings.iter().any(|w| w.what.contains(what)), "{what}: {:?}", r.warnings);
    }
}
#[test]
fn containers() {
    let (p, s, r) = read(
        r#"<clip name="classic" offset="3600s" start="36004s" duration="4s" tcFormat="NDF"><adjust-transform scale="2 2"/><video ref="a1" offset="36000s" start="36000s" duration="100s"><audio ref="a1" lane="-1" offset="36000s" start="36000s" duration="100s" role="dialogue" srcCh="1, 2"/></video><marker start="36005s" duration="1s" value="in clip"/></clip>
           <sync-clip name="synced" offset="3604s" start="2s" duration="4s"><spine><asset-clip ref="a1" offset="0s" name="cam" start="36010s" duration="20s" audioRole="dialogue"><asset-clip ref="a2" lane="-1" offset="36011s" name="rec" start="0s" duration="10s" audioRole="dialogue"/></asset-clip></spine><sync-source sourceID="storyline"><audio-role-source role="dialogue" active="0"/></sync-source></sync-clip>
           <ref-clip ref="m1" offset="3608s" name="nest" start="1s" duration="4s"><adjust-blend amount="0.25"/></ref-clip>
           <mc-clip ref="m2" offset="3612s" name="multi" start="3s" duration="4s"><mc-source angleID="C" srcEnable="video"><adjust-transform scale="1.5 1.5"/></mc-source><mc-source angleID="W" srcEnable="audio"/></mc-clip>
           <audition offset="3616s"><asset-clip ref="a1" name="take 1" duration="2s" srcEnable="video"/><asset-clip ref="a1" name="take 2" duration="2s"/></audition>
           <clip name="slow" offset="3618s" start="0s" duration="4s"><timeMap><timept time="0s" value="0s" interp="linear"/><timept time="40s" value="20s" interp="linear"/></timeMap><video ref="a1" offset="0s" start="36000s" duration="20s"/></clip>"#,
    );
    let f = |t: Time| s.rate.to_frame_round(t);
    let sv = schemas::clip_video();
    let c = &s.video[0].clips;
    assert_eq!(
        frames(&s, &s.video[0]),
        own(&[
            (0, 96, 96, "classic"),
            (96, 96, 288, "synced"),
            (192, 96, 24, "nest"),
            (288, 96, 72, "multi"),
            (384, 48, 0, "take 1"),
            (432, 96, 0, "slow")
        ])
    );
    assert_eq!((c[0].video.value(sv, "zoom", Time::ZERO)[0], f(c[0].markers[0].t - c[0].key_origin), c[5].speed), (2.0, 24, 0.5));
    let a: Vec<_> = s.audio[0]
        .clips
        .iter()
        .map(|a| (f(a.start), f(a.dur), f(a.src_in), a.kind, a.link != 0 && c.iter().any(|v| v.link == a.link)))
        .collect();
    // recorder sound instead of the camera's, the wide angle's sound under the close picture
    assert_eq!(
        a,
        [
            (0, 96, 96, ClipKind::Media, true),
            (96, 96, 24, ClipKind::Media, true),
            (192, 96, 24, ClipKind::Compound, true),
            (288, 96, 72, ClipKind::Multicam, true)
        ]
    );
    assert_eq!((c[3].kind, c[3].angle, s.audio[0].clips[3].angle), (ClipKind::Multicam, 1, 0));
    let n = p.seq(c[3].sequence).unwrap();
    assert_eq!((n.multicam, n.video.len(), n.audio.len(), n.video[1].clips.len(), n.video[0].name.as_str()), (true, 2, 2, 1, "Wide"));
    assert_eq!((c[2].kind, c[2].video.value(sv, "opacity", Time::ZERO)[0]), (ClipKind::Compound, 25.0));
    assert!(r.warnings.iter().any(|w| w.what.contains("audition")), "{:?}", r.warnings);
}
#[test]
fn hostile_documents() {
    let huge = "<gap offset=\"3600s\" duration=\"1s\">".repeat(120) + &"</gap>".repeat(120);
    for spine in [
        r#"<asset-clip ref="zz" duration="1s"/>"#,
        r#"<asset-clip ref="a1" offset="99999999999999s" duration="1s"/><asset-clip ref="a1" duration="-5s"/><asset-clip ref="a1" duration="1/0s"/>"#,
        r#"<asset-clip ref="a1" offset="3600s" duration="1s"><timeMap><timept time="0s" value="0s"/><timept time="1/705600000s" value="35000000s"/></timeMap></asset-clip>"#,
        r#"<asset-clip ref="a1" offset="3600s" start="-40000s" duration="10s"><adjust-transform position="1e300 x" scale="0 0" rotation="NaN"><param name="scale"><keyframeAnimation><keyframe time="x" value="1"/><keyframe time="1s" value="inf inf"/></keyframeAnimation></param></adjust-transform><adjust-crop mode="crop"><crop-rect left="500" right="500" top="500" bottom="500"/></adjust-crop><adjust-volume amount="-infdB"/></asset-clip>"#,
        r#"<title ref="e3" duration="1s"><text><text-style ref="none"/></text></title><caption duration="1s"/><mc-clip ref="m2" duration="1s"><mc-source angleID="nope"/></mc-clip>"#,
        r#"<transition duration="1s"/><transition duration="0s"/><gap duration="1s"/><transition offset="3600s" duration="100s"/>"#,
        r#"<asset-clip ref="a1" offset="3600s" duration="1s"><asset-clip ref="a1" lane="99999999999" offset="36000s" duration="1s"/><asset-clip ref="a1" lane="-99999999999" offset="36000s" duration="1s"/></asset-clip>"#,
        &huge,
        "",
    ] {
        read(spine);
    }
    // compound media inside itself
    let doc = r#"<fcpxml version="1.10"><resources><format id="f" frameDuration="1/25s"/><media id="m" name="loop"><sequence format="f"><spine><ref-clip ref="m" offset="0s" duration="1s"/></spine></sequence></media></resources><project name="p"><sequence format="f"><spine><ref-clip ref="m" offset="0s" duration="1s"/></spine></sequence></project></fcpxml>"#;
    let mut p = Project::default();
    let r = import(&mut p, doc.as_bytes(), "", &ImportOptions::default()).unwrap();
    check(&p);
    assert!(r.warnings.iter().any(|w| w.what.contains("contains itself")), "{:?}", r.warnings);
    for bad in ["<fcpxml version='1.10'/>", "<xmeml/>", "<fcpxml><project></fcpxml>"] {
        let mut q = Project::default();
        assert!(import(&mut q, bad.as_bytes(), "fcpxml", &ImportOptions::default()).is_err());
        assert_eq!(q, Project::default());
    }
}

/// Final Cut refuses a whole document when one transition lacks media beside its cut. None does, whatever the cuts were like, and what got shorter is
/// said; picture and sound that were one element stay one.
#[test]
fn transitions_never_lack_media() {
    let (mut shorter, mut gone, mut kept) = (0, 0, 0);
    for seed in seeds(300) {
        let mut rng = Rng(seed);
        let can = Can { handles: false, ..CAN };
        let (mut p, id) = project(&mut rng, can);
        // most clips begin near the beginning of their media, sound where its picture does
        let ids: Vec<(Id, Id, Id)> = p.seq(id).unwrap().tracks().flat_map(|t| &t.clips).map(|c| (c.id, c.media, c.link)).collect();
        for (c, m, link) in ids {
            let n = if link != 0 { link } else { rng.next() };
            if n % 4 == 0 || !p.media.contains_key(&m) {
                continue;
            }
            let rate = p.seq(id).unwrap().rate;
            let c = p.clip_mut(id, c).unwrap();
            if c.remap.is_empty() {
                c.src_in = rate.from_frame((n % 3) as i64);
            }
        }
        let (q, back, warnings, _) = round_trip(&p, id, Format::Fcpxml);
        let s = q.seq(back).unwrap();
        for t in s.video.iter().chain(&s.audio) {
            for (i, c) in t.clips.iter().enumerate() {
                let Some(h) = c.head.as_ref().filter(|_| t.adjacent_prev(i).is_some()) else { continue };
                let room = edit::Room::at(&q, s, c.id, true).unwrap();
                let n = s.rate.to_frame_round(h.dur);
                assert_eq!(
                    room.lacks(n, edit::frames_before(n, h.align as f64)),
                    (0, 0),
                    "seed {seed}: '{}' {room:?}, {n} at {}",
                    c.name,
                    h.align
                );
                kept += 1;
            }
        }
        let said = |what: &str| warnings.iter().filter(|w| w.what == what).map(|w| w.count).sum::<usize>();
        let was = |p: &Project, id: Id| {
            let s = p.seq(id).unwrap();
            let on = |t: &Track| {
                t.clips.iter().enumerate().filter(|(i, c)| c.head.as_ref().is_some_and(|h| !h.off) && t.adjacent_prev(*i).is_some()).count()
            };
            s.video.iter().chain(&s.audio).map(|t| on(t)).sum::<usize>()
        };
        let lost = said("transitions without source frames");
        // sound of nests without sound goes with its transitions, which is said elsewhere
        assert!(
            silent_nests(&p) || was(&p, id) >= was(&q, back) && was(&p, id) - was(&q, back) <= lost,
            "seed {seed}: {} to {}, {lost} said",
            was(&p, id),
            was(&q, back)
        );
        shorter += said("transitions without enough source frames: shortened");
        gone += lost;
    }
    println!("{kept} transitions written, {shorter} shortened, {gone} left out");
    assert!(kept > 200 && shorter > 50 && gone > 10);
}
/// A transition over picture and its sound is as long as their media, on frames, and they stay one element.
#[test]
fn picture_and_sound_are_shortened_alike() {
    let rate = FrameRate::new(25, 1);
    let f = |n: i64| rate.from_frame(n);
    let mut p = Project::default();
    let mut media = |picture: i64, sound: i64| {
        let v = VideoStream { rate, duration: f(picture), frames: picture, width: 64, height: 36, ..Default::default() };
        let a = AudioStream { sample_rate: 48000, channels: 2, duration: f(sound), ..Default::default() };
        let info = MediaInfo { duration: f(picture.max(sound)), video: vec![v], audio: vec![a], ..Default::default() };
        p.add_media(MediaItem { name: "m".into(), path: format!("/m{picture}.mov"), info, ..Default::default() })
    };
    let (ma, mb) = (media(108, 108), media(300, 300));
    let clip = |id, link, media, start, src, kind: &str| Clip {
        id,
        link,
        media,
        start: f(start),
        dur: f(100),
        src_in: f(src),
        head: (start > 0).then(|| Transition { kind: kind.into(), dur: f(24), ..Default::default() }),
        ..Default::default()
    };
    let track = |id, kind, k: &str, d: Id| {
        let clips = vec![clip(901 + d, 5, ma, 0, 0, k).into(), clip(903 + d, 6, mb, 100, 50, k).into()];
        std::sync::Arc::new(Track { id, kind, clips, ..Default::default() })
    };
    let s = Sequence {
        rate,
        width: 64,
        height: 36,
        video: vec![track(951, TrackKind::Video, "wipe", 0)],
        audio: vec![track(952, TrackKind::Audio, "audio_fade", 1)],
        ..Default::default()
    };
    let id = p.add_sequence(s);
    p.next_id = 2000;
    let (files, warnings) = export(&p, id, Format::Fcpxml, &ExportOptions::default()).unwrap();
    let text = String::from_utf8(files[0].1.clone()).unwrap();
    assert_eq!(text.matches("<transition ").count(), 1, "{text}");
    // 12 before the cut, 8 that there are after it
    assert!(text.contains(r#"offset="88/25s" duration="4/5s""#), "{text}");
    assert!(!text.contains("lane="), "the sound stays in its picture's clip: {text}");
    let w = warnings.iter().find(|w| w.what.contains("shortened")).unwrap();
    assert!(w.count == 2 && w.first.contains("20 of 24 frames"), "{w:?}");
    // an odd one is written on frames: what is shown before the cut is the smaller half
    let mut q = p.clone();
    for c in [903, 904] {
        q.clip_mut(id, c).unwrap().head.as_mut().unwrap().dur = f(7);
    }
    let text = String::from_utf8(export(&q, id, Format::Fcpxml, &ExportOptions::default()).unwrap().0[0].1.clone()).unwrap();
    assert!(text.contains(r#"offset="97/25s" duration="7/25s""#), "{text}");
}
/// Kinds that Final Cut has are its own, by the identifier that is the same in every language; the others are dissolves and named.
#[test]
fn kinds_are_final_cuts_own_where_it_has_them() {
    let rate = FrameRate::new(25, 1);
    let f = |n: i64| rate.from_frame(n);
    let mut p = Project::default();
    let v = VideoStream { rate, duration: f(900), frames: 900, width: 64, height: 36, ..Default::default() };
    let info = MediaInfo { duration: f(900), video: vec![v], ..Default::default() };
    let m = p.add_media(MediaItem { name: "m".into(), path: "/m.mov".into(), info, ..Default::default() });
    let kinds: [(&str, Value, &str); 12] = [
        ("cross_dissolve", json!({}), "Cross Dissolve"),
        ("dip_to_color", json!({}), "Fade To Color"),
        ("wipe", json!({}), "Wipe"),
        ("slide", json!({}), "Slide"),
        ("bands", json!({"pattern": "bands"}), "Band"),
        ("bands", json!({"pattern": "checkers"}), "Checker"),
        ("barn_door", json!({}), "Center"),
        ("clock_wipe", json!({}), "Clock"),
        ("iris", json!({"shape": "star"}), "Star"),
        ("whip_pan", json!({}), "Cross Dissolve"),
        ("bands", json!({"pattern": "blinds"}), "Cross Dissolve"),
        ("matte_wipe", json!({}), "Cross Dissolve"),
    ];
    let mut clips = vec![];
    for i in 0..=kinds.len() as i64 {
        let head = (i > 0).then(|| {
            let (kind, v, _) = &kinds[i as usize - 1];
            let mut t = Transition { kind: kind.to_string(), dur: f(10), ..Default::default() };
            for (k, x) in v.as_object().unwrap() {
                t.params.set_json(schemas::transition(kind).unwrap(), k, x, None).unwrap();
            }
            t
        });
        clips.push(std::sync::Arc::new(Clip {
            id: 700 + i as Id,
            media: m,
            start: f(i * 40),
            dur: f(40),
            src_in: f(100),
            head,
            ..Default::default()
        }));
    }
    let t = Track { id: 690, clips, ..Default::default() };
    let id = p.add_sequence(Sequence { rate, width: 64, height: 36, video: vec![t.into()], ..Default::default() });
    p.next_id = 2000;
    let (q, back, warnings, _) = round_trip(&p, id, Format::Fcpxml);
    let text = String::from_utf8(export(&p, id, Format::Fcpxml, &ExportOptions::default()).unwrap().0[0].1.clone()).unwrap();
    for (i, (kind, _, name)) in kinds.iter().enumerate() {
        let h = q.seq(back).unwrap().video[0].clips[i + 1].head.clone().unwrap();
        assert!(text.contains(&format!(r#"name="{name}""#)), "{name}: {text}");
        if *name != "Cross Dissolve" {
            let old = &p.seq(id).unwrap().video[0].clips[i + 1].head.clone().unwrap();
            assert_eq!((h.kind.as_str(), &h.params), (*kind, &old.params), "{name} comes back as what it was");
        }
    }
    // every loss has the name of the kind
    for what in [
        "Whip Pan becomes a cross dissolve",
        "Image Wipe becomes a cross dissolve",
        "Wipe becomes Final Cut's Wipe",
        "Dip to Color becomes Final Cut's Fade To Color",
    ] {
        assert!(warnings.iter().any(|w| w.what.contains(what) && !w.first.is_empty()), "{what}: {warnings:?}");
    }
    assert!(!warnings.iter().any(|w| w.what.contains("Cross Dissolve becomes")), "{warnings:?}");
    // a Final Cut that speaks Chinese
    let local = text.replace(r#"name="Wipe""#, r#"name="划像""#).replace(r#"name="Clock""#, r#"name="时钟""#);
    let mut p = Project::default();
    let r = import(&mut p, local.as_bytes(), "fcpxml", &ImportOptions::default()).unwrap();
    let s = p.seq(r.sequences[0]).unwrap();
    assert_eq!(
        (s.video[0].clips[3].head.as_ref().unwrap().kind.as_str(), s.video[0].clips[8].head.as_ref().unwrap().kind.as_str()),
        ("wipe", "clock_wipe")
    );
    assert!(!r.warnings.iter().any(|w| w.what.contains("unknown transition")), "{:?}", r.warnings);
}
/// agent-use 3: a loss is said once, what hides something by itself, and the clip of a phone is the recording it is.
#[test]
fn losses_are_said_once_and_by_name() {
    let mut p = Project { default_w: 1920, default_h: 1080, ..Default::default() };
    let rate = FrameRate::new(30, 1);
    // a phone: variable rate, with the time of day as timecode at the nominal rate
    let dir = std::env::temp_dir().join(format!("pounce-vfr-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.canonicalize().unwrap().join("IMG_0001.MOV");
    std::fs::write(&file, "x").unwrap();
    let own = FrameRate::new(2983, 100);
    let v = VideoStream { rate: own, vfr: true, frames: 298, width: 1920, height: 1080, duration: own.from_frame(298), ..Default::default() };
    let info = MediaInfo { duration: own.from_frame(298), video: vec![v], audio: vec![AudioStream { codec: "aac".into(), sample_rate: 48000, channels: 2, ..Default::default() }], start_tc: Some(14 * 3600 * 30 + 30 * 60 * 30), tc_rate: Some(rate), ..Default::default() };
    let m = p.add_media(MediaItem { name: "IMG_0001.MOV".into(), path: file.to_string_lossy().into(), info: info.clone(), ..Default::default() });
    let mut c = Clip { id: p.new_id(), media: m, name: "IMG_0001".into(), dur: rate.from_frame(60), src_in: rate.from_frame(30), ..Default::default() };
    let mut g = Grade::default();
    for (id, fx) in [(900, "mosaic"), (901, "film_grain")] {
        g.nodes.push(Node { id, fx: fx.into(), ..Default::default() })
    }
    let sound = Clip { id: p.new_id(), link: 77, ..c.clone() };
    c.link = 77;
    c.grade = Some(g.into());
    let mut t = Clip { id: p.new_id(), kind: ClipKind::Title, name: "T".into(), dur: rate.from_frame(60), ..Default::default() };
    for (k, v) in [("text", json!("x")), ("anim_in", json!("fade")), ("box", json!(true)), ("uppercase", json!(true))] {
        t.gen_params.set_json(schemas::title(), k, &v, None).unwrap();
    }
    let track = |p: &mut Project, kind, name: &str, clips: Vec<Clip>| Arc::new(Track { id: p.new_id(), kind, name: name.into(), clips: clips.into_iter().map(Arc::new).collect(), ..Default::default() });
    let video = vec![track(&mut p, TrackKind::Video, "Main", vec![c]), track(&mut p, TrackKind::Video, "", vec![t])];
    let audio = vec![track(&mut p, TrackKind::Audio, "Music", vec![sound]), track(&mut p, TrackKind::Audio, "Boom", vec![])];
    let subs = vec![track(&mut p, TrackKind::Subtitle, "English", vec![])];
    let s = Sequence { id: p.new_id(), name: "s".into(), rate, width: 1920, height: 1080, video, audio, subs, ..Default::default() };
    let id = p.add_sequence(s);
    let (files, w) = export(&p, id, Format::Fcpxml, &ExportOptions::default()).unwrap();
    let lines: Vec<&str> = w.iter().map(|x| x.what.as_str()).collect();
    for once in ["title animation", "title backgrounds", "title setting 'uppercase'", "mosaics and blurs: what they hide is seen", "effects inside grades", "grades", "track names", "names of audio tracks"] {
        assert_eq!(lines.iter().filter(|l| **l == once).count(), 1, "{once}: {lines:?}");
    }
    assert!(!lines.iter().any(|l| l.contains("anim_in") || l.contains("'box'") || l.contains("subtitle")), "{lines:?}");
    let names = w.iter().find(|x| x.what == "names of audio tracks").unwrap();
    assert!(names.count == 1 && format!("{names:?}").contains("Boom"), "{names:?}");
    // the project that wrote it, and another one that finds the file
    let probe = |_: &std::path::Path| Ok(info.clone());
    for q in [&mut p.clone(), &mut Project { default_w: 1920, default_h: 1080, ..Default::default() }] {
        let o = ImportOptions { probe: Some(&probe), ..Default::default() };
        let r = import(q, &files[0].1, "fcpxml", &o).unwrap();
        assert!(!r.warnings.iter().any(|x| x.what.contains("not the recording") || x.what.contains("another recording")), "{:?}", r.warnings);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
/// What a timeline has of its own goes where a format has a place for it: how pictures are scaled with each clip, the colour output with its format.
#[test]
fn what_a_timeline_has_of_its_own_is_written() {
    let mut p = Project::default();
    p.color.output = "rec709-g24".into();
    let m = common::media(&mut p, &mut Rng(1), FrameRate::new(24, 1), 0);
    let id = edit::new_sequence(&mut p, "Tall", FrameRate::new(24, 1), 1080, 1920, 1, 0).unwrap();
    let spec = edit::SourceSpec { media: m, src_out: Some(Time::SECOND), want_video: true, ..Default::default() };
    let made: Vec<Id> = (0..2).map(|_| edit::place(&mut p, id, &spec, edit::PlaceMode::Append, Time::ZERO, None, None, None).unwrap().video[0]).collect();
    p.clip_mut(id, made[1]).unwrap().video.set_f(schemas::clip_video(), "fit", 3.0).unwrap();
    {
        let s = p.seq_mut(id).unwrap();
        (s.scaling, s.output) = (1, "pq".into());
    }
    let fits = |p: &Project, id: Id| p.seq(id).unwrap().video[0].clips.iter().map(|c| c.video.float(schemas::clip_video(), "fit", Time::ZERO)).collect::<Vec<_>>();
    let (files, _) = export(&p, id, Format::Fcpxml, &ExportOptions::default()).unwrap();
    let text = String::from_utf8_lossy(&files[0].1).into_owned();
    assert!(text.contains("9-16-9 (Rec. 2020 PQ)") && !text.contains("Rec. 709"), "{text}");
    let (q, back, _, _) = round_trip(&p, id, Format::Fcpxml);
    assert_eq!(fits(&q, back), [1.0, 3.0]);
    let (files, _) = export(&p, id, Format::Xmeml, &ExportOptions::default()).unwrap();
    let mut fitted = p.clone();
    fitted.seq_mut(id).unwrap().scaling = 0;
    let (other, _) = export(&fitted, id, Format::Xmeml, &ExportOptions::default()).unwrap();
    assert_ne!(files, other, "XMEML has the size of the picture");
    // OpenTimelineIO has what Pounce has
    let (q, back, _, _) = round_trip(&p, id, Format::Otio);
    let s = q.seq(back).unwrap();
    assert_eq!((s.scaling, s.output.as_str(), s.video[0].clips[0].video.find("fit").is_none()), (1, "pq", true));
}

/// Chapters with their titles and the pictures that stand for them, anywhere on the timeline.
#[test]
fn chapters_come_back() {
    let mut seen = 0;
    for seed in seeds(40) {
        let mut rng = Rng(seed);
        let (p, id) = project(&mut rng, Can { markers: true, chapters: true, gaps: true, ..Can::default() });
        let s = &p.sequences[&id];
        let (files, _) = export(&p, id, Format::Fcpxml, &ExportOptions::default()).unwrap();
        let mut q = Project { sequences: Default::default(), active_sequence: 0, ..p.clone() };
        let r = import(&mut q, &files[0].1, "fcpxml", &ImportOptions::default()).unwrap();
        check(&q);
        let list = |s: &Sequence| pn_model::edit::chapters(s, Time::ZERO, Time::SECOND * 3600).into_iter().filter(|_| s.markers.iter().any(|m| m.chapter.is_some())).map(|c| (c.t, c.title, c.thumb, c.end)).collect::<Vec<_>>();
        assert_eq!(list(&q.sequences[&r.sequences[0]]), list(s), "seed {seed}");
        seen += list(s).len();
    }
    assert!(seen > 10, "{seen}");
    // a title of its own is what is written, and the name that is not is said
    let mut rng = Rng(3);
    let (mut p, id) = project(&mut rng, Can { gaps: true, ..Can::default() });
    let m = Marker { id: 99_999, name: "cut here".into(), t: Time::ZERO, chapter: Some(Box::new(Chapter { title: "Arrival".into(), thumb: Time::ZERO })), ..Default::default() };
    p.seq_mut(id).unwrap().markers = vec![m];
    let (files, warnings) = export(&p, id, Format::Fcpxml, &ExportOptions::default()).unwrap();
    assert!(String::from_utf8_lossy(&files[0].1).contains("value=\"Arrival\""));
    assert!(warnings.iter().any(|w| w.what.contains("the name of the marker is left out")), "{warnings:?}");
}
/// What tracks are for is said as roles, by the names that Final Cut gives them, and read back as tracks: voices, music and effects each on their own,
/// with the levels of their clips; titles and captions have theirs. The same in every version.
#[test]
fn roles_go_out_and_come_back() {
    let rate = FrameRate::new(25, 1);
    let f = |n: i64| rate.from_frame(n);
    let mut p = Project { default_rate: rate, default_w: 1920, default_h: 1080, ..Default::default() };
    let mut rng = Rng(11);
    let m = media(&mut p, &mut rng, rate, 0);
    let mut clip = |p: &mut Project, at: i64, name: &str, level: f32, link: Id| {
        let mut c = Clip { id: p.new_id(), media: m, name: name.into(), start: f(at), dur: f(50), src_in: f(400 + at), link, ..Default::default() };
        if level != 0.0 {
            c.audio.set_f(schemas::clip_audio(), "volume", level).unwrap();
        }
        Arc::new(c)
    };
    let link = p.new_id();
    let picture = Clip { audio: ParamSet::default(), ..(*clip(&mut p, 0, "talk", 0.0, link)).clone() };
    let voice = vec![clip(&mut p, 0, "talk", -3.0, link), clip(&mut p, 60, "alone", 2.5, 0)];
    let second = vec![clip(&mut p, 30, "boom", -6.0, 0)];
    let music = vec![clip(&mut p, 10, "song", -18.0, 0)];
    let effects = vec![clip(&mut p, 20, "door", 4.0, 0)];
    let mut title = Clip { id: p.new_id(), kind: ClipKind::Title, name: "T".into(), start: f(5), dur: f(20), ..Default::default() };
    title.gen_params.set_text("text", "谁 <is> it");
    let caption = |p: &mut Project, text: &str| {
        let mut c = Clip { id: p.new_id(), kind: ClipKind::Title, start: f(5), dur: f(20), ..Default::default() };
        c.gen_params.set_text("text", text);
        vec![Arc::new(c)]
    };
    let (zh, en) = (caption(&mut p, "你好"), caption(&mut p, "Hello"));
    let mut track = |kind, name: &str, clips| Arc::new(Track { id: p.new_id(), kind, name: name.into(), clips, ..Default::default() });
    let video = vec![track(TrackKind::Video, "V1", vec![Arc::new(picture)]), track(TrackKind::Video, "V2", vec![Arc::new(title)])];
    let audio = vec![track(TrackKind::Audio, "A1", voice), track(TrackKind::Audio, "A2", second), track(TrackKind::Audio, "Music", music), track(TrackKind::Audio, "Effects", effects)];
    let subs = vec![track(TrackKind::Subtitle, "中文", zh), track(TrackKind::Subtitle, "English", en)];
    let id = p.add_sequence(Sequence { name: "Roles".into(), rate, width: 1920, height: 1080, video, audio, subs, ..Default::default() });
    for v in FcpxmlVersion::ALL {
        let (files, w) = export(&p, id, Format::Fcpxml, &ExportOptions { fcpxml: v, ..Default::default() }).unwrap();
        assert!(!w.iter().any(|w| w.what.contains("names of audio tracks")), "{w:?}");
        let text = String::from_utf8(files[0].1.clone()).unwrap();
        assert!(text.contains(&format!("<fcpxml version=\"{}\"", v.text())), "{text}");
        let has = |s: &str, n: usize| assert_eq!(text.matches(s).count(), n, "{s} in {text}");
        // the voice is in the clip of its picture; what stands alone says what it is
        has("=\"dialogue.dialogue-1\"", 2);
        has("=\"dialogue.dialogue-2\"", 1);
        has("=\"music.music-3\"", 1);
        has("=\"effects.effects-4\"", 1);
        has("role=\"titles.titles-1\"", 1);
        has("role=\"中文?captionFormat=ITT.zh-Hans\"", 1);
        has("role=\"English?captionFormat=ITT.en\"", 1);
        let mut q = Project { default_w: 1920, default_h: 1080, ..Default::default() };
        let r = import(&mut q, text.as_bytes(), "fcpxml", &ImportOptions::default()).unwrap();
        check(&q);
        assert!(r.warnings.is_empty(), "{v:?}: {:?}", r.warnings);
        let s = q.seq(r.sequences[0]).unwrap();
        let heard = |s: &Sequence| -> Vec<(String, Vec<(String, i64, i64, i32)>)> {
            let level = |c: &Clip| (c.audio.float(schemas::clip_audio(), "volume", Time::ZERO) * 100.0).round() as i32;
            s.audio.iter().map(|t| (t.name.clone(), t.clips.iter().map(|c| (c.name.clone(), rate.to_frame(c.start), rate.to_frame(c.dur), level(c))).collect())).collect()
        };
        assert_eq!(heard(s), heard(p.seq(id).unwrap()), "{v:?}");
        let said = |s: &Sequence| -> Vec<(String, String)> { s.subs.iter().map(|t| (t.name.clone(), t.clips[0].gen_params.text("text").to_string())).collect() };
        let sorted = |mut v: Vec<(String, String)>| {
            v.sort();
            v
        };
        assert_eq!(sorted(said(s)), sorted(said(p.seq(id).unwrap())), "{v:?}");
        assert_eq!(s.video[1].clips[0].gen_params.text("text"), "谁 <is> it");
    }
    // the version that a document states is read, not guessed, and one that nobody knows is said
    for (v, known) in [("1.8", true), ("1.10", true), ("1.14", true), ("1.15", false), ("", false)] {
        let mut q = Project::default();
        let r = import(&mut q, document("", "").replace("version=\"1.11\"", &format!("version=\"{v}\"")).as_bytes(), "fcpxml", &ImportOptions::default()).unwrap();
        assert_eq!(!r.warnings.iter().any(|w| w.what.contains("not 1.8 to 1.14")), known, "{v}: {:?}", r.warnings);
    }
}
