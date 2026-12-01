mod common;
use common::*;
use pn_base::*;
use pn_interchange::*;
use pn_model::*;
use serde_json::{Value, json};

const CAN: Can = Can {
    records: false,
    chapters: false,
    switched_off: false,
    nested: false,
    multicam: false,
    subtitles: false,
    ramps: false,
    fades: false,
    grades: false,
    effects: false,
    handles: true,
    ..Can::ALL
};
/// Without what the format does not have; transition placement in frames.
fn known(mut v: Value, rate: FrameRate) -> Value {
    for list in ["video", "audio"] {
        for t in v[list].as_array_mut().unwrap() {
            for k in ["name", "label", "audio"] {
                t.as_object_mut().unwrap().remove(k);
            }
            for c in t["clips"].as_array_mut().unwrap() {
                for side in ["head", "tail"] {
                    let Some(h) = c.get_mut(side).and_then(Value::as_object_mut) else { continue };
                    let dur = Time(h["dur"].as_i64().unwrap());
                    let before = dur.mul_f64(h["align"].as_f64().unwrap());
                    h.insert("align".into(), json!(rate.to_frame_round(before)));
                }
                if let Some(n) = c.get_mut("sequence").filter(|n| n.is_object()) {
                    let r: FrameRate = serde_json::from_value(n["rate"].clone()).unwrap();
                    *n = known(n.take(), r);
                }
            }
        }
        // empty tracks above the last clip say nothing
    }
    v["subs"] = Value::Null;
    v
}
fn placed(mut v: Value) -> Value {
    // a transition from nothing has no place on a cut
    for list in ["video", "audio"] {
        for t in v[list].as_array_mut().unwrap() {
            let clips = t["clips"].as_array_mut().unwrap();
            for i in 0..clips.len() {
                let at = |c: &Value| (c["start"].as_i64().unwrap(), c["start"].as_i64().unwrap() + c["dur"].as_i64().unwrap());
                let touches = i > 0 && at(&clips[i - 1]).1 == at(&clips[i]).0;
                if !touches && clips[i].get("head").is_some() {
                    clips[i]["head"]["align"] = json!(0);
                }
                if clips[i].get("tail").is_some() {
                    clips[i]["tail"]["align"] = json!(0);
                }
            }
        }
    }
    v
}
#[test]
fn round_trip_of_everything_the_format_has() {
    for (round, can) in [(0, CAN), (1, Can { nested: true, dissolves: false, ..CAN })] {
        for seed in seeds(150) {
            let mut rng = Rng(seed + round * 10_000);
            let (p, id) = project(&mut rng, can);
            let (q, back, _, report) = round_trip(&p, id, Format::Xmeml);
            let rate = p.seq(id).unwrap().rate;
            assert_same(
                &placed(known(canonical(&p, id), rate)),
                &placed(known(canonical(&q, back), rate)),
                &format!("round {round} seed {seed}"),
            );
            assert!(report.warnings.is_empty(), "seed {seed}: {:?}", report.warnings);
        }
    }
}

const RATE: &str = "<rate><timebase>24</timebase><ntsc>TRUE</ntsc></rate>";
fn read(text: &str) -> (Project, Id, ImportReport) {
    let mut p = Project { default_w: 1920, default_h: 1080, ..Default::default() };
    let r = import(&mut p, text.as_bytes(), "xml", &ImportOptions::default()).unwrap_or_else(|e| panic!("{e:#}"));
    check(&p);
    (p, r.sequences[0], r)
}
fn sequence(video: &str, audio: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><!DOCTYPE xmeml><xmeml version="4"><sequence id="sequence-1" TL.SQHeaderWidth="236" MZ.WorkInPoint="0"><uuid>x</uuid><duration>500</duration>{RATE}<name>Cut &amp; Go</name>
        <media><video><format><samplecharacteristics>{RATE}<width>1920</width><height>1080</height><anamorphic>FALSE</anamorphic><pixelaspectratio>square</pixelaspectratio></samplecharacteristics></format>{video}</video>
        <audio><numOutputChannels>2</numOutputChannels><format><samplecharacteristics><depth>16</depth><samplerate>48000</samplerate></samplecharacteristics></format>{audio}</audio></media>
        <timecode>{RATE}<string>01:00:00:00</string><frame>86400</frame><displayformat>NDF</displayformat></timecode>
        <marker><comment>look</comment><name>M1</name><in>10</in><out>20</out><pproColor>4281740498</pproColor></marker></sequence></xmeml>"#
    )
}
const FILE: &str = r#"<file id="file-1"><name>A001.mov</name><pathurl>file://localhost/Volumes/Raw%20Media/A001.mov</pathurl><rate><timebase>24</timebase><ntsc>TRUE</ntsc></rate><duration>2400</duration><timecode><rate><timebase>24</timebase><ntsc>TRUE</ntsc></rate><string>02:00:00:00</string><frame>172800</frame><displayformat>NDF</displayformat><reel><name>A001R</name></reel></timecode><media><video><samplecharacteristics><width>3840</width><height>2160</height></samplecharacteristics></video><audio><samplecharacteristics><depth>24</depth><samplerate>48000</samplerate></samplecharacteristics><channelcount>2</channelcount></audio></media></file>"#;

#[test]
fn as_premiere_writes_it() {
    let video = format!(
        r#"<track><clipitem id="clipitem-1"><masterclipid>masterclip-1</masterclipid><name>A001.mov</name><enabled>TRUE</enabled><duration>2400</duration>{RATE}<start>0</start><end>-1</end><in>100</in><out>212</out><alphatype>none</alphatype>{FILE}
            <filter><effect><name>Basic Motion</name><effectid>basic</effectid><effectcategory>motion</effectcategory><effecttype>motion</effecttype><mediatype>video</mediatype><pproBypass>false</pproBypass>
              <parameter authoringApp="PremierePro"><parameterid>scale</parameterid><name>Scale</name><valuemin>0</valuemin><valuemax>1000</valuemax><value>50</value></parameter>
              <parameter><parameterid>center</parameterid><name>Center</name><keyframe><when>100</when><value><horiz>0.25</horiz><vert>0</vert></value></keyframe><keyframe><when>124</when><value><horiz>0</horiz><vert>-0.125</vert></value></keyframe></parameter>
              <parameter><parameterid>rotation</parameterid><value>12</value></parameter><parameter><parameterid>antiflicker</parameterid><value>0</value></parameter></effect></filter>
            <filter><effect><name>Lumetri Color</name><effectid>AE.ADBE Lumetri</effectid><effectcategory>Color Correction</effectcategory><effecttype>filter</effecttype><mediatype>video</mediatype></effect></filter>
            <marker><name>in clip</name><comment/><in>110</in><out>-1</out></marker>
            <link><linkclipref>clipitem-1</linkclipref><mediatype>video</mediatype><trackindex>1</trackindex><clipindex>1</clipindex></link><link><linkclipref>clipitem-4</linkclipref><mediatype>audio</mediatype><trackindex>1</trackindex><clipindex>1</clipindex><groupindex>1</groupindex></link><link><linkclipref>clipitem-5</linkclipref><mediatype>audio</mediatype><trackindex>2</trackindex><clipindex>1</clipindex><groupindex>1</groupindex></link>
            <labels><label2>Iris</label2></labels></clipitem>
          <transitionitem>{RATE}<start>88</start><end>112</end><alignment>center</alignment><effect><name>Cross Dissolve</name><effectid>Cross Dissolve</effectid><effecttype>transition</effecttype><mediatype>video</mediatype></effect></transitionitem>
          <clipitem id="clipitem-2"><name>fast</name><enabled>FALSE</enabled><duration>1200</duration>{RATE}<start>-1</start><end>200</end><in>38</in><out>150</out><file id="file-1"/>
            <filter><effect><name>Time Remap</name><effectid>timeremap</effectid><effecttype>motion</effecttype><mediatype>video</mediatype><parameter><parameterid>variablespeed</parameterid><value>0</value></parameter><parameter><parameterid>speed</parameterid><value>200</value></parameter><parameter><parameterid>reverse</parameterid><value>FALSE</value></parameter><parameter><parameterid>frameblending</parameterid><value>TRUE</value></parameter></effect></filter></clipitem>
          <clipitem id="clipitem-3"><name>Nest</name><enabled>TRUE</enabled><duration>50</duration>{RATE}<start>210</start><end>240</end><in>5</in><out>35</out>
            <sequence id="sequence-2"><name>Nest</name><duration>50</duration>{RATE}<media><video><format><samplecharacteristics><width>1920</width><height>1080</height></samplecharacteristics></format><track><clipitem id="n1"><name>inner</name><duration>2400</duration>{RATE}<start>0</start><end>50</end><in>0</in><out>50</out><file id="file-1"/></clipitem></track></video></media></sequence>
            <filter><effect><name>Basic Motion</name><effectid>basic</effectid><mediatype>video</mediatype><parameter><parameterid>scale</parameterid><value>200</value></parameter><parameter><parameterid>center</parameterid><value><horiz>-0.5</horiz><vert>-0.5</vert></value></parameter></effect></filter></clipitem>
          <enabled>TRUE</enabled><locked>FALSE</locked></track>
        <track><clipitem id="clipitem-9"><name>Graphic</name><duration>1000</duration>{RATE}<start>20</start><end>60</end><in>107892</in><out>107932</out><file id="file-9"><name>Graphic</name><mediaSource>GraphicAndType</mediaSource></file><filter><effect><name>Opening title</name><effectid>GraphicAndType</effectid><effecttype>filter</effecttype><mediatype>video</mediatype></effect></filter></clipitem><enabled>FALSE</enabled><locked>TRUE</locked></track>"#
    );
    let item = |id: &str, index: u32| {
        format!(
            r#"<clipitem id="{id}" premiereChannelType="stereo"><name>A001.mov</name><enabled>TRUE</enabled><duration>2400</duration>{RATE}<start>0</start><end>100</end><in>100</in><out>200</out><file id="file-1"/><sourcetrack><mediatype>audio</mediatype><trackindex>{index}</trackindex></sourcetrack>
            <filter><effect><name>Audio Levels</name><effectid>audiolevels</effectid><mediatype>audio</mediatype><parameter><parameterid>level</parameterid><value>0.5</value></parameter></effect></filter>
            <link><linkclipref>clipitem-1</linkclipref></link><link><linkclipref>clipitem-4</linkclipref><groupindex>1</groupindex></link><link><linkclipref>clipitem-5</linkclipref><groupindex>1</groupindex></link></clipitem>"#
        )
    };
    let audio = format!(
        r#"<track currentExplodedTrackIndex="0" totalExplodedTrackCount="2" premiereTrackType="Stereo">{}<outputchannelindex>1</outputchannelindex></track><track currentExplodedTrackIndex="1" totalExplodedTrackCount="2" premiereTrackType="Stereo">{}<outputchannelindex>2</outputchannelindex></track>"#,
        item("clipitem-4", 1),
        item("clipitem-5", 2)
    );
    let (p, id, r) = read(&sequence(&video, &audio));
    let s = p.seq(id).unwrap();
    let f = |t: Time| s.rate.to_frame_round(t);
    assert_eq!((s.name.as_str(), s.rate, f(s.start_tc), s.markers.len()), ("Cut & Go", FrameRate::new(24000, 1001), 86400, 1));
    assert_eq!((f(s.markers[0].t), f(s.markers[0].dur), s.markers[0].note.as_str()), (10, 10, "look"));
    let c = &s.video[0].clips;
    let v: Vec<_> = c.iter().map(|c| (f(c.start), f(c.dur), f(c.src_in), c.speed, c.enabled)).collect();
    // the cut is in the middle of the dissolve; the retimed clip starts 2 × (38 + 12) source frames in
    assert_eq!(v, [(0, 100, 100, 1.0, true), (100, 100, 100, 2.0, false), (210, 30, 5, 1.0, true)]);
    let head = c[1].head.as_ref().unwrap();
    assert_eq!((f(head.dur), head.align, c[1].retime), (24, 0.5, RetimeMode::Blend));
    let sv = schemas::clip_video();
    // half size of a UHD picture is a fitted one
    assert_eq!(c[0].video.value(sv, "zoom", Time::ZERO)[..2], [1.0, 1.0]);
    let keys = c[0].video.keys("position").unwrap();
    assert_eq!(
        keys.iter().map(|k| (f(k.t), k.v[0], k.v[1])).collect::<Vec<_>>(),
        [(0, 960.0, 0.0), (24, 0.0, -270.0)],
        "offsets are fractions of the media size"
    );
    assert_eq!((c[0].video.float(sv, "rotation", Time::ZERO), f(c[0].markers[0].t), c[0].label), (12.0, 10, LabelColor::Chocolate));
    assert_eq!(
        (c[2].kind, c[2].video.value(sv, "position", Time::ZERO)[0], c[2].video.value(sv, "zoom", Time::ZERO)[0]),
        (ClipKind::Compound, 0.0, 2.0)
    );
    assert_eq!(c[1].video.value(sv, "zoom", Time::ZERO)[0], 2.0, "no motion filter: pixel for pixel");
    let t = &s.video[1];
    assert_eq!((t.muted, t.locked, t.clips[0].kind, t.clips[0].gen_params.text("text")), (true, true, ClipKind::Title, "Opening title"));
    assert_eq!((s.audio.len(), s.audio[0].clips.len()), (1, 1));
    let a = &s.audio[0].clips[0];
    assert_eq!((a.channel_mode, a.stream, a.link), (0, 0, c[0].link));
    assert!((a.audio.float(schemas::clip_audio(), "volume", Time::ZERO) + 6.0206).abs() < 1e-3 && a.link != 0);
    let m = p.media_item(c[0].media).unwrap();
    assert_eq!(
        (m.path.as_str(), m.info.start_tc, m.info.reel.as_str(), m.info.video[0].width, m.info.audio[0].channels),
        ("/Volumes/Raw Media/A001.mov", Some(172_800), "A001R", 3840, 2)
    );
    assert_eq!(p.media.len(), 1);
    for what in ["Lumetri", "Premiere graphics", "marker colors", "100 % of their own pixels"] {
        assert!(r.warnings.iter().any(|w| w.what.contains(what)), "{what}: {:?}", r.warnings);
    }
}
#[test]
fn as_final_cut_and_resolve_write_it() {
    let text = r#"<!DOCTYPE xmeml><xmeml version="5"><bin><name>Bin 1</name><children><clip id="c"><name>loose</name></clip><sequence><name>Seq</name><duration>400</duration><rate><timebase>25</timebase><ntsc>FALSE</ntsc></rate><media>
        <video><format><samplecharacteristics><width>1920</width><height>1080</height></samplecharacteristics></format><track>
          <transitionitem><start>0</start><end>10</end><alignment>start-black</alignment><effect><name>Cross Dissolve</name></effect></transitionitem>
          <clipitem id="A 0"><name>A</name><rate><timebase>25</timebase><ntsc>FALSE</ntsc></rate><duration>300</duration><start>-1</start><end>100</end><in>50</in><out>150</out><file id="A 1"><name>A.mov</name><pathurl>file:///clips/A.mov</pathurl><duration>300</duration><rate><timebase>25</timebase></rate><media><video><samplecharacteristics><width>1920</width><height>1080</height></samplecharacteristics></video><audio><channelcount>1</channelcount></audio><audio><channelcount>1</channelcount></audio></media></file>
            <compositemode>screen</compositemode>
            <filter><enabled>TRUE</enabled><start>0</start><end>300</end><effect><name>Opacity</name><effectid>opacity</effectid><mediatype>video</mediatype><parameter><name>opacity</name><parameterid>opacity</parameterid><interpolation><name>FCPCurve</name></interpolation>
              <keyframe><when>50</when><value>0</value></keyframe>
              <keyframe><when>60</when><value>17</value><outscale>0</outscale><outbez><horiz>9.5</horiz><vert>0</vert></outbez></keyframe>
              <keyframe><when>98</when><value>4</value><inscale>0</inscale><inbez><horiz>9.5</horiz><vert>-3.14159265358979</vert></inbez></keyframe></parameter></effect></filter>
            <filter><enabled>TRUE</enabled><effect><name>Crop</name><effectid>crop</effectid><parameter><parameterid>left</parameterid><value>10</value></parameter><parameter><parameterid>top</parameterid><value>25</value></parameter></effect></filter>
            <filter><enabled>FALSE</enabled><effect><name>Gaussian Blur</name><effectid>Gaussian Blur</effectid></effect></filter>
            <link><mediatype>video</mediatype><trackindex>1</trackindex><clipindex>1</clipindex></link><link><mediatype>audio</mediatype><trackindex>1</trackindex><clipindex>1</clipindex><groupindex>1</groupindex></link></clipitem>
          <clipitem id="R"><name>backwards</name><rate><timebase>25</timebase></rate><duration>150</duration><start>100</start><end>150</end><in>20</in><out>70</out><file id="A 1"/><filter><effect><effectid>timeremap</effectid><parameter><parameterid>speed</parameterid><value>-200</value></parameter><parameter><parameterid>reverse</parameterid><value>TRUE</value></parameter></effect></filter></clipitem>
          <clipitem id="V"><name>ramp</name><rate><timebase>25</timebase></rate><duration>300</duration><start>150</start><end>190</end><in>10</in><out>50</out><file id="A 1"/><filter><effect><effectid>timeremap</effectid><parameter><parameterid>variablespeed</parameterid><value>1</value></parameter><parameter><parameterid>graphdict</parameterid><keyframe><when>0</when><value>0</value></keyframe><keyframe><when>30</when><value>60.5</value></keyframe><keyframe><when>60</when><value>90.5</value></keyframe></parameter></effect></filter></clipitem>
          <generatoritem id="T"><name>Text</name><duration>250</duration><rate><timebase>25</timebase></rate><start>200</start><end>240</end><in>0</in><out>40</out><effect><name>Text</name><effectid>Text</effectid><effecttype>generator</effecttype><parameter><parameterid>str</parameterid><value>One&#13;Two</value></parameter><parameter><parameterid>fontsize</parameterid><value>48</value></parameter><parameter><parameterid>fontstyle</parameterid><value>3</value></parameter><parameter><parameterid>fontcolor</parameterid><value><alpha>255</alpha><red>255</red><green>0</green><blue>51</blue></value></parameter><parameter><parameterid>origin</parameterid><value><horiz>0</horiz><vert>0.25</vert></value></parameter></effect></generatoritem>
          <generatoritem id="S"><name>Slug</name><duration>10</duration><rate><timebase>25</timebase></rate><start>240</start><end>250</end><in>0</in><out>10</out><effect><effectid>Slug</effectid></effect></generatoritem>
          <clipitem id="M"><name>multi</name><start>260</start><end>270</end><in>0</in><out>10</out><multiclip/></clipitem>
          <clipitem id="B"><name>bad</name><start>-1</start><end>-1</end></clipitem>
        </track></video>
        <audio><track><clipitem id="x1"><name>A</name><rate><timebase>25</timebase></rate><start>0</start><end>100</end><in>50</in><out>150</out><file id="A 1"/><sourcetrack><mediatype>audio</mediatype><trackindex>2</trackindex></sourcetrack><filter><effect><effectid>audiopan</effectid><parameter><parameterid>pan</parameterid><value>-1</value></parameter></effect></filter></clipitem></track></audio>
        </media></sequence></children></bin></xmeml>"#;
    let (p, id, r) = read(text);
    let s = p.seq(id).unwrap();
    let f = |t: Time| s.rate.to_frame_round(t);
    let c = &s.video[0].clips;
    assert_eq!(c.iter().map(|c| (f(c.start), f(c.dur))).collect::<Vec<_>>(), [(0, 100), (100, 50), (150, 40), (200, 40)]);
    assert_eq!((f(c[0].head.as_ref().unwrap().dur), f(c[0].src_in)), (10, 50));
    let sv = schemas::clip_video();
    let k = c[0].video.keys("opacity").unwrap();
    assert_eq!(k.iter().map(|k| (f(k.t), k.v[0])).collect::<Vec<_>>(), [(0, 0.0), (10, 17.0), (48, 4.0)]);
    // the handles of the documentation are a quarter of the segment
    assert_eq!((k[0].interp, k[1].interp), (Interp::Linear, Interp::Bezier));
    assert!(
        (k[1].ease[0] - 0.25).abs() < 1e-5
            && (k[1].ease[2] - 0.75).abs() < 1e-5
            && k[1].ease[1] == 0.0
            && (k[1].ease[3] - 1.0).abs() < 1e-5,
        "{:?}",
        k[1].ease
    );
    assert_eq!(c[0].video.value(sv, "crop", Time::ZERO), [192.0, 0.0, 270.0, 0.0]);
    assert_eq!(c[0].video.float(sv, "blend", Time::ZERO), 4.0);
    // reversed items count from the end: 300 − 2 × 20 − 2 × 50
    assert_eq!((c[1].reverse, c[1].speed, f(c[1].src_in)), (true, 2.0, 160));
    assert_eq!(
        (c[2].remap.len(), f(c[2].source_time(c[2].start)), c[2].source_time(c[2].start + s.rate.from_frame(20))),
        (3, 20, s.rate.from_frame(121) / 2)
    );
    let t = &c[3];
    let tv = |k: &str| t.gen_params.value(schemas::title(), k, Time::ZERO);
    assert_eq!(
        (t.gen_params.text("text"), tv("size")[0], tv("italic")[0], tv("weight")[0], tv("color"), tv("position")[..2].to_vec()),
        ("One\nTwo", 48.0, 1.0, 400.0, [1.0, 0.0, 0.2, 1.0], vec![0.5, 0.75])
    );
    let a = &s.audio[0].clips[0];
    assert_eq!((a.stream, a.channel_mode, a.audio.float(schemas::clip_audio(), "pan", Time::ZERO)), (1, 0, -100.0), "second mono stream");
    assert!(a.link != 0 && a.link == c[0].link, "links by position");
    for what in ["without a file", "without a usable position"] {
        assert!(r.warnings.iter().any(|w| w.what.contains(what)), "{what}: {:?}", r.warnings);
    }
    assert!(!r.warnings.iter().any(|w| w.what.contains("Blur")), "a disabled filter does nothing");
}
#[test]
fn private_and_lost_features_are_reported() {
    let mut rng = Rng(3);
    let (p, id) = project(&mut rng, Can { handles: true, ..Can::ALL });
    let (files, w) = export(&p, id, Format::Xmeml, &ExportOptions::default()).unwrap();
    let mut q = Project::default();
    import(&mut q, &files[0].1, "xmeml", &ImportOptions::default()).unwrap();
    check(&q);
    let s = p.seq(id).unwrap();
    let any = |f: fn(&Clip) -> bool| s.tracks().flat_map(|t| &t.clips).any(|c| f(c));
    for (used, what) in [
        (any(|c| c.grade.is_some()), "grades"),
        (any(|c| !c.fx.is_empty()), "video effects"),
        (!s.subs.is_empty(), "subtitle tracks"),
        (any(|c| c.fade_in.0 > 0 && c.kind == ClipKind::Media), "fades"),
    ] {
        assert_eq!(used, w.iter().any(|x| x.what.contains(what)), "{what}: {w:?}");
    }
}
#[test]
fn hostile_documents() {
    let clip =
        |inner: &str| format!("<clipitem id='a'><name>a</name><start>0</start><end>10</end><in>0</in><out>10</out>{inner}</clipitem>");
    let seq = |id: &str, inner: &str| {
        format!("<sequence id='{id}'><name>{id}</name>{RATE}<media><video><track>{inner}</track></video></media></sequence>")
    };
    // a sequence inside itself, directly and through another
    let one = format!("<xmeml version='5'>{}{}</xmeml>", seq("s1", &clip("<sequence id='s2'/>")), seq("s2", &clip("<sequence id='s1'/>")));
    let (p, _, r) = read(&one);
    assert!(r.warnings.iter().any(|w| w.what.contains("contains itself")), "{:?}", r.warnings);
    assert_eq!(p.sequences.len(), 2);
    for odd in [
        "<start>0</start><end>99999999999999999999</end>",
        "<start>-9</start><end>10</end>",
        "<start>5</start><end>5</end>",
        "<start>1e9</start><end>2e9</end>",
        "<start>NaN</start><end>3</end>",
        "<start>0</start><end>10</end><in>-5</in><out>-7</out><file id='x'/>",
        "<start>0</start><end>10</end><in>999999999</in><out>1000000000</out><file id='x'><duration>-4</duration><rate><timebase>0</timebase></rate></file><filter><effect><effectid>timeremap</effectid><parameter><parameterid>speed</parameterid><value>1e300</value></parameter></effect></filter>",
        "<start>0</start><end>10</end><file/><filter><effect><effectid>basic</effectid><parameter><parameterid>scale</parameterid><value>1e39</value><keyframe><when>99999999999</when><value>1</value></keyframe></parameter></effect></filter><marker><in>-99999999999999</in></marker>",
        "<start>0</start><end>10</end><file/><pproTicksIn>99999999999999999999999999999999999999</pproTicksIn><filter><effect><effectid>timeremap</effectid><parameter><parameterid>speed</parameterid><value>-1e-9</value></parameter></effect></filter>",
    ] {
        read(&format!(
            "<xmeml version='5'>{}</xmeml>",
            seq("s", &format!("<clipitem id='a'><name>odd</name>{odd}</clipitem>{}", clip("<file id='f'><name>ok</name></file>")))
        ));
    }
    for bad in ["<xmeml version='5'/>", "<fcpxml/>", "<xmeml><sequence>", "<xmeml><project><children/></project></xmeml>"] {
        let mut p = Project::default();
        assert!(import(&mut p, bad.as_bytes(), "xmeml", &ImportOptions::default()).is_err(), "{bad}");
        assert_eq!(p, Project::default());
    }
}
