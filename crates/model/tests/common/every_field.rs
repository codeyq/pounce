//! `rich`: a project that uses every part of the model (tests/validate.rs, and the guard of what 0.4 keeps of it).
#![allow(unused_imports, dead_code)]
use crate::common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::validate::*;
use pn_model::vector::{ShapeOp, VPoint, VShape, VState};
use pn_model::*;
use std::sync::Arc;

fn f(n: i64) -> Time { R24.from_frame(n) }
/// A project that uses every part of the model.
pub fn rich() -> (Project, Id) {
    // ids that no other number looks like (`every_id_moves`)
    let mut g = Rig::counting_from(R24, 7_000_000);
    let s = g.s;
    g.p.uuid = "0123456789abcdef".into();
    g.p.color.contrast = 1.2;
    let (a, b) = (g.put(0, 0, 100), g.put(100, 300, 400));
    g.put_v(40, 500, 600, "V2");
    let mut x = Transition { kind: "matte_wipe".into(), dur: f(12), ..Default::default() };
    transition::set_picture(&mut x, Some(g.m));
    set_transition(&mut g.p, s, b.0, true, Some(x)).unwrap();
    set_speed(&mut g.p, s, a.0, 1.0 / 3.0, true, true, false, true).unwrap();
    for (kind, generator) in [(ClipKind::Title, "lower_third"), (ClipKind::Generator, "grid"), (ClipKind::Adjustment, "")] {
        place(&mut g.p, s, &SourceSpec { kind, generator: generator.into(), ..Default::default() }, PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    }
    let n = add_node(&mut g.p, s, b.0, NodeType::Corrector, 0, true, false).unwrap();
    mutate_grade(&mut g.p, s, b.0, |x| {
        // (how much of its light above white a photo shows on an HDR display: in the pipeline of the grade, which says nothing else)
        x.pipeline.hdr = Some(1.5);
        let x = x.node_mut(n).unwrap();
        x.params.set(schemas::node(), "gain", [1.1, 1.0, 0.9, 1.0], None)?;
        x.params.add_key(schemas::node(), "exposure", Keyframe::new(f(3), 0.1).with(Interp::Bezier))?;
        x.params.add_key(schemas::node(), "exposure", Keyframe::new(f(9), -0.3).with(Interp::Hold))?;
        x.curves.y = vec![[0.0, 0.1], [0.3, 0.35], [1.0, 1.0]];
        x.pos = [0.1, 1.0 / 3.0];
        Ok(())
    }).unwrap();
    // characters that look different
    let title = g.p.seq(s).unwrap().tracks().flat_map(|t| &t.clips).find(|c| c.kind == ClipKind::Title).unwrap().id;
    g.p.clip_mut(s, title).unwrap().runs = vec![
        TextRun { font: "Songti SC".into(), weight: Some(900.0), italic: Some(true), size: Some(1.5), color: Some([1.0, 0.5, 0.0, 1.0]), stroke_color: Some([0.0, 0.0, 0.0, 1.0]), highlight: Some([1.0, 1.0, 0.0, 0.5]), tracking: Some(40.0), baseline: Some(0.2), features: "palt".into(), underline: Some(true), strike: Some(false), emphasis: Some(true), combine: Some(true), image: "/pictures/logo.png".into(), ..TextRun::over(0, 2) },
        TextRun { ruby: "xìngmíng".into(), ..TextRun::over(0, 2) },
    ];
    add_marker(&mut g.p, s, Marker { t: f(10), dur: f(5), name: "标记".into(), chapter: Some(Box::new(Chapter { title: "One".into(), thumb: f(2) })), cue: Some(Box::new(Cue { character: "ANNA".into(), of: 0 })), ..Default::default() }).unwrap();
    add_subtitle(&mut g.p, s, None, f(10), f(50), "字幕").unwrap();
    make_compound(&mut g.p, s, &[b.0, b.1], "nested").unwrap();
    let mc = make_multicam(&mut g.p, &[g.m, g.m], &[Time::ZERO, Time(7)], "cam", R24).unwrap();
    place(&mut g.p, s, &SourceSpec { kind: ClipKind::Multicam, sequence: mc, ..Default::default() }, PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    let p = &mut g.p;
    // a version that belongs to the source
    let named = share_version(p, s, a.0, "Day").unwrap();
    p.media_mut(g.m).unwrap().default_grade = named;
    let id = p.new_id();
    p.bins.push(Bin { id, name: "bin".into(), ..Default::default() });
    p.media_mut(g.m).unwrap().bin = id;
    let id = p.new_id();
    p.groups.push(GradeGroup { id, name: "g".into(), version: "one".into(), versions: vec![GroupVersion { name: "one".into(), ..Default::default() }], ..Default::default() });
    p.clip_mut(s, a.0).unwrap().group = id;
    // effects of what is no clip
    let wide = |p: &mut Project| {
        let mut x = Effect::new(p.new_id(), "gaussian_blur");
        x.params.set(schemas::video_fx("gaussian_blur").unwrap(), "radius", [12.0, 0.0, 0.0, 0.0], None).unwrap();
        vec![x]
    };
    let (one, two, three) = (wide(p), wide(p), wide(p));
    let track = p.seq(s).unwrap().video[0].id;
    p.groups.last_mut().unwrap().fx = one;
    p.track_mut(s, track).unwrap().fx = two;
    p.seq_mut(s).unwrap().fx = three;
    let (id, grade) = (p.new_id(), default_grade(p));
    p.stills.push(Still { id, name: "still".into(), grade: Arc::new(grade), ..Default::default() });
    let id = p.new_id();
    p.queue.push(RenderJob { id, name: "job".into(), mark_in: Some(f(3)), ..Default::default() });
    // deliverables, and a configuration of colours
    (p.color.ocio, p.color.ocio_display, p.color.ocio_view, p.color.ocio_looks) = ("/m/config.ocio".into(), "sRGB".into(), "Film".into(), "Warm".into());
    p.targets.push(trims::Target { name: "HDR".into(), output: "pq".into(), peak_nits: Some(1000.0), paper_white: Some(203.0), gamut_limit: "p3".into(), drt: "filmic".into() });
    let trim = |sizing: bool| {
        let mut t = trims::Trim { target: "HDR".into(), ..Default::default() };
        t.params.set(schemas::node(), "exposure", [0.5, 0.0, 0.0, 0.0], None).unwrap();
        if sizing {
            t.sizing.set(schemas::output_sizing(), "rotation", [5.0, 0.0, 0.0, 0.0], None).unwrap();
        }
        Arc::new(t)
    };
    (p.seq_mut(s).unwrap().target, p.seq_mut(s).unwrap().trims) = ("HDR".into(), vec![trim(true)]);
    p.clip_mut(s, a.0).unwrap().trims = vec![trim(false)];
    p.ui = serde_json::json!({"tabs": [1, null, 0.1], "x": {"y": null}});
    // what another program keeps with a timeline, a track, a clip
    let theirs = || Some(Arc::new(serde_json::json!({"Other Editor": {"rating": 3, "tags": ["a", null]}})));
    p.clip_mut(s, a.0).unwrap().others = theirs();
    let track = p.seq(s).unwrap().video[0].id;
    p.track_mut(s, track).unwrap().others = theirs();
    p.seq_mut(s).unwrap().others = theirs();
    // what is said
    let words = vec![Word::new(f(0), f(9), "Hello,"), Word { speaker: 1, confidence: 0.5, edited: true, ..Word::new(f(9), f(20), "world.") }];
    let speakers = vec![Speaker { id: 1, name: "Anna".into(), label: LabelColor::Teal }];
    let m = p.media_mut(g.m).unwrap();
    m.transcripts = vec![Arc::new(Transcript { stream: 1, language: "en".into(), source: "apple".into(), fingerprint: 7, speakers, words }), Arc::new(Transcript { language: "ja".into(), ..Default::default() })];
    m.measured = vec![Arc::new(pn_model::heard::Heard { stream: 1, fingerprint: 7, levels: vec![0, 9, 255], beats: vec![(f(1), 0), (f(9), 1)] })];
    let sight = |k: i64, places: &[(i64, f32)]| seen::Sight { from: f(k), to: f(k + 9), text: "EXIT 出口".into(), sure: 0.75, places: places.iter().map(|p| seen::Place { t: f(p.0), at: [p.1, 0.25, 0.125, 0.0625] }).collect() };
    m.seen = vec![Arc::new(seen::Seen { source: "apple".into(), fingerprint: 7, sights: vec![sight(0, &[(0, 0.5)]), sight(3, &[(3, 0.5), (8, 0.25)])], ..Default::default() }), Arc::new(seen::Seen { kind: seen::What::Things, ..Default::default() })];
    let id = p.new_id();
    p.scores = Arc::new(vec![pn_model::score::Score { id, name: "s".into(), notes: vec![pn_model::score::Note { t: f(1), dur: f(2), channel: 3, note: 60, velocity: 100 }], controls: vec![pn_model::score::Control { t: f(2), channel: 1, number: 7, value: 99 }] }]);
    p.writing = pn_model::writing::Writing { fonts: vec!["Menlo".into()], words: vec!["Pounce".into()] };
    p.networks.insert("detail".into(), Network { id: "somebody.detail".into(), name: "Somebody's".into(), sha256: "00ff".into() });
    // the word of people about their voices
    let id = p.new_id();
    p.consents.push(Consent { id, who: "Ann Example".into(), agreed: true, when: "2026-12-01".into(), purpose: "the film".into(), voice: "ann.voice".into(), written_by: "person".into(), written: 1_764_576_000 });
    let m = p.media_mut(g.m).unwrap();
    // what is written beside the cut
    (m.good, m.limit) = (true, Some([f(0), f(2000)]));
    m.flags = vec![LabelColor::Green, LabelColor::Pink];
    m.fields.insert("scene".into(), "12".into());
    p.notes = "n".into();
    p.vars.insert("client".into(), "ACME".into());
    p.folders = Folders { media: "Media".into(), proxies: "P".into(), stills: "S".into(), renders: "R".into(), cache: "C".into(), shots: vec!["Shots".into()] };
    p.snapshots.push(Snapshot { uid: "s1".into(), name: "first".into(), note: "x".into(), author: "A".into(), at: 9, hash: "0".into(), state: serde_json::json!({"a": null}).into() });
    p.handoffs.push(Handoff { uid: "h1".into(), name: "out".into(), at: 8 });
    let q = p.seq_mut(s).unwrap();
    let shapes = vec![Drawing { kind: DrawingKind::Arrow, points: vec![[0.1, 0.1], [0.5, 0.5]], color: "#ffffff".into(), width: 3.0 }];
    let replies = vec![Reply { uid: "r1".into(), author: "B".into(), at: 6, text: "done".into() }];
    q.comments.push(Comment { uid: "c1".into(), t: f(10), dur: f(2), author: "A".into(), at: 5, text: "darker".into(), resolved: true, resolved_by: "B".into(), shapes, replies });
    let t = Arc::make_mut(&mut q.subs[0]);
    t.language = "zh-Hans".into();
    Arc::make_mut(&mut t.clips[0]).words = vec![CaptionWord { t: f(0), dur: f(8), text: "字".into() }, CaptionWord { t: f(8), dur: f(8), text: "幕".into() }];
    settings(&mut g.p, s);
    assert_eq!(validate(&g.p), Vec::<String>::new());
    (g.p.begun(), s)
}
/// Every field that has a default has another value somewhere.
fn settings(p: &mut Project, s: Id) {
    let look = ColorPipeline { mode: PipelineMode::Lut, lut: "/l/a.cube".into(), lut_input: "slog3".into(), lut_output: "srgb".into(), lut_mix: 0.5, look: "/l/b.cube".into(), look_mix: 0.25, hdr: Some(0.5), late_blue: false };
    p.camera_rules.push(CameraRule { matches: "nlog".into(), pipeline: look.clone() });
    p.lut_dirs.push("/l".into());
    p.luts.push(LutFile { path: "/l/a.cube".into(), content: u64::MAX });
    p.spaces.push(pn_model::own_spaces::OwnSpace { id: "mine@0123456789ab".into(), def: serde_json::json!({"id": "mine"}) });
    p.default_chosen = true;
    p.color.contrast = 1.2;
    p.default_pixels = (pn_model::pixels::Pixels { columns: 0, num: 4, den: 3 }).mended(p.default_w);
    p.default_sample_rate = 96_000;
    p.default_scaling = 2;
    let id = p.new_id();
    p.queue.push(RenderJob { id, sequence: s, preset: "p".into(), renamed: "r".into(), held: true, mark_out: Some(f(9)), ..Default::default() });
    p.draft = RenderJob { name: "next".into(), ..Default::default() };
    p.raw = Develop { exposure: -50, ..Default::default() };
    p.burn = [("burn_top".to_string(), "{clip}".to_string())].into();
    (p.color.gamut_limit, p.color.white, p.color.sdr_to_hdr, p.color.hdr_to_sdr, p.color.gamut_compress) = ("p3".into(), "d60".into(), "expand".into(), "bt2408".into(), true);
    (p.color.viewer_lut, p.color.feed_lut, p.color.scopes_lut, p.color.output_lut) = ("/l/a.cube".into(), "/l/b.cube".into(), "/l/c.cube".into(), "/l/d.cube".into());
    (p.color.broadcast_safe, p.color.broadcast_show) = ("preferred".into(), true);
    let (parent, id) = (p.bins[0].id, p.new_id());
    p.bins.push(Bin { id, parent, name: "smart".into(), query: "x".into(), trash: true, off: true, order: 4, ..Default::default() });
    let m = p.media_mut(*p.media.keys().next().unwrap()).unwrap();
    (m.rating, m.channel_mode, m.exposure, m.order) = (3, 2, 0.5, 1.5);
    (m.keywords, m.color_space_override, m.range_override, m.proxy_path, m.pipeline) = (vec!["k".into()], "slog3".into(), Some(true), "/p.mov".into(), look.clone());
    (m.mark_in, m.mark_out, m.info.start_tc, m.info.tc_rate) = (Some(f(1)), Some(f(9)), Some(86400), Some(R24));
    m.info.members = Members([0, 7, u64::MAX].into());
    m.info.tracks = vec![TrackRole { track: 3, role: "depth".into(), codec: "hevc".into() }];
    m.info.video[0].spatial = true;
    m.info.video[0].stereo = Some(pn_model::around::Stereo { baseline: 19_240, field_of_view: 63_400, disparity: 250, hero: 2 });
    m.info.video[0].projection = "equirect".into();
    (m.sound_in, m.sound_out) = (Some(f(2)), Some(f(8)));
    m.channel_order = vec![2, 1];
    m.info.video[0].tags = ColorTags { log_transfer: "x".into(), max_cll: 1000.0, max_fall: 400.0, master_max: 1000.0, master_min: 0.005, ..Default::default() };
    let develop = Develop { space: RawSpace::Slog3, gamut: pn_model::decode::RawGamut::Ap1, exposure: 50, iso: 800, kelvin: 5600, tint: -5, clip_highlights: true, noise: Some(20), sharpness: Some(30), lens: Some(false), reduce: 2, demosaic: pn_model::decode::Demosaic::Fine, curve_out: true, processor: pn_model::decode::RawProcessor::System };
    let m = p.media_mut(*p.media.keys().next().unwrap()).unwrap();
    m.decode = Decode { pictures: Pictures::Auto, numbered: Numbered::Run, rate: Some(R24), alpha: AlphaMode::Straight, par: 13_333, long_side: 4000, part: 2, turn: 90, start_tc: Some(90_000), conform: Some(R24), raw: develop, deinterlace: pn_model::decode::Deinterlace::Blend, field_order: pn_model::decode::FieldOrder::Top, pulldown: 3, over: Default::default(), around: pn_model::around::Around::Fisheye, eye: 0, gain: false, field: pn_model::SoundField::Fuma, fisheye_fov: 1900, right_eye: Some(pn_model::around::RightEye { media: m.id, offset: Time(3) }) };
    m.mattes = vec![pn_model::mattes::Attached { media: m.id, channel: "red".into(), offset: Some(-3) }];
    m.grew = Some(pn_model::Grew { was: Time(1), wait: Time(2) });
    m.growing = true;
    p.stills[0].sizing.set(schemas::reference_sizing(), "zoom", [1.2, 1.2, 0.0, 0.0], None).unwrap();
    (p.stills[0].album, p.stills[0].source_clip, p.stills[0].frame) = ("a".into(), p.sequences[&s].video[0].clips[0].id, (640, 480));
    // a timeline of its own, so that tests find the other one as it was made
    let t = new_sequence(p, "settings", R24, 640, 480, 2, 1).unwrap();
    let media = SourceSpec { media: *p.media.keys().next().unwrap(), src_out: Some(f(100)), want_video: true, want_audio: true, ..Default::default() };
    let made = place(p, t, &media, PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    let (mark, fx, bin) = (p.new_id(), p.new_id(), p.bins[0].id);
    let within = [("long".to_string(), 2048.0)].into();
    let photos = PhotoJob { clips: vec![made.video[0]], format: "heic".into(), within, quality: Some(0.8), space: "p3".into(), sharpen: "screen".into(), sharpness: Some(40.0), metadata: "camera".into(), location: true, artist: "A".into(), copyright: "C".into(), watermark: "W".into(), watermark_position: "bottom_right".into(), watermark_size: Some(10.0), watermark_opacity: Some(50.0), border: "white".into(), border_shape: "3:4".into(), border_words: "{camera}".into(), name: "n".into(), hdr: Some(false), again: true, overwrite: true };
    let id = p.new_id();
    p.queue.push(RenderJob { id, sequence: t, preset: "photo".into(), photos: Some(photos), ..Default::default() });
    let c = p.clip_mut(t, made.video[0]).unwrap();
    (c.stream, c.flags, c.by_frame, c.way) = (1, vec![LabelColor::Pink, LabelColor::Teal], true, 1);
    c.looked = Some(Arc::new(pn_model::looked::Looked { kinds: vec![pn_model::looked::Kind { kind: "faces".into(), parts: vec![[Time::ZERO, f(50)]], of: "1".into() }] }));
    c.markers.push(Marker { id: mark, t: f(3), name: "in the clip".into(), ..Default::default() });
    let q = p.seq_mut(t).unwrap();
    (q.bin, q.drop_frame, q.auto) = (bin, true, true);
    // gapless: V1 of this one begins at 0 and has no gaps
    q.gapless = true;
    (q.album, q.sphere, q.stereo, q.vr180) = (true, true, true, true);
    let a1 = Arc::make_mut(&mut q.audio[0]);
    a1.audio.set_f(schemas::track_audio(), "volume", -6.0).unwrap();
    a1.afx.push(Effect::new(fx, "reverb"));
    let mut grade = default_grade(p);
    let (n, w, e, a, x) = (p.new_id(), p.new_id(), p.new_id(), p.new_id(), p.new_id());
    let outline = Outline { of: OutlineOf::EachPerson, at: Some([0.5, 0.5]), frame: 3, first: 1, last: 50, size: 512, quad: Some([[0.1, 0.1], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]]), who: vec![(1, [0.5, 0.5])], listed: true, way: 1 };
    let window = Window { id: w, kind: WindowType::Matte, name: "w".into(), disabled: true, invert: true, op: MaskOp::Subtract, points: vec![[0.1, 0.2]], outline: Some(outline), paint: vec![Arc::new(MaskStroke { points: vec![[0.5, 0.5]], press: vec![0.5], kept: "1".into(), flow: 0.5, pressed_at: Some([0.5, 0.5]), pressed_with: 0.02, meant: [2, 2], ..Default::default() })], on_picture: 2.5, ..Default::default() };
    let line = || vec![[0.0, 0.1], [1.0, 0.9]];
    let curves = Curves { y: line(), r: line(), g: line(), b: line(), hue_hue: line(), hue_sat: line(), hue_lum: line(), lum_sat: line(), sat_sat: line(), sat_lum: line() };
    grade.nodes.push(Node { id: n, kind: NodeType::Fx, label: "l".into(), hides: "person:1".into(), color: LabelColor::Pink, enabled: false, inputs: vec![grade.output], key_in: grade.output, curves, windows: vec![window], lut: "/l/c.cube".into(), lut_mix: 0.5, fx: "glow".into(), strokes: vec![KeyStroke { sub: true, colors: vec![[0.1, 0.2, 0.3]] }], shared: "n".into(), shared_at: Time(7), locked: true, late_blue: true, warp: vec![WarpPoint { from: [0.1, 0.5], to: [0.2, 0.5], ..Default::default() }], ..Default::default() });
    (grade.output, grade.pipeline) = (n, look);
    let version = Arc::new(default_grade(p));
    let ids: Vec<Id> = (0..8).map(|_| p.new_id()).collect();
    let set = |t: &'static ParamSchema, v: f32| {
        let mut x = ParamSet::default();
        x.set(t, if t.find("level").is_some() { "level" } else { "volume" }, [v; 4], None).unwrap();
        x
    };
    let q = p.seq_mut(t).unwrap();
    q.automation_follows = true;
    q.main_format = ChannelFormat::Surround51;
    (q.off, q.master_muted, q.mark_in, q.mark_out, q.start_tc) = (true, true, Some(f(1)), Some(f(90)), f(100));
    (q.sound_in, q.sound_out) = (Some(f(2)), Some(f(80)));
    q.master.set(schemas::track_audio(), "volume", [-3.0; 4], None).unwrap();
    q.master_fx.push(Effect::new(x, "eq"));
    q.grade = Some(Arc::new(Grade { name: "timeline".into(), ..Default::default() }));
    let c = Arc::make_mut(&mut Arc::make_mut(&mut q.video[0]).clips[0]);
    c.channel_order = vec![2, 0];
    c.input = pn_model::camera_rules::Reading { space: "nlog".into(), full: Some(true), alpha: AlphaMode::Straight, raw: Some(Develop { exposure: -100, noise: Some(5), ..Default::default() }), over: [("text:Title".to_string(), "Hello".to_string())].into() };
    c.burn = [("watermark".to_string(), "x".to_string())].into();
    (c.enabled, c.freeze, c.preserve_pitch, c.retime, c.key_origin, c.angle, c.channel_mode) = (false, true, false, RetimeMode::Blend, f(1), 2, 1);
    (c.fade_in, c.fade_out, c.label, c.note) = (f(2), f(3), LabelColor::Teal, "note".into());
    (c.fade_in_part, c.fade_out_part) = (Beyond { before: f(1), after: f(4) }, Beyond { before: f(5), after: f(2) });
    c.life = Beyond { before: f(6), after: f(7) };
    c.data = Some(Arc::new(pn_model::data_of::DataOf { path: "/t/people.csv".into(), key: "id".into(), row: "k1".into(), encoding: "gb18030".into(), index: 2, count: 3, over: c.id, fields: [("text".to_string(), "{Name}".to_string())].into() }));
    c.off_with = c.id;
    c.by_ai = [("an agent".to_string(), ["cut".to_string()].into())].into();
    c.tail = Some(Transition { dur: f(4), align: 1.0, off: true, ..Default::default() });
    c.stabilization = Some(Box::new(Stabilize { first: 1, last: 90, measured: StabModel::Perspective, readout: StabReadout::Ms(9.5), focal: Some(24.5), sync: Some(-3.25), model: StabModel::Translation, smooth: 0.5, lock: true, max_zoom: 1.3, adaptive: true, rolling_shutter: false }));
    (c.grade, c.versions) = (Some(Arc::new(grade)), vec![version]);
    c.fx.push(Effect { enabled: false, ..Effect::new(e, "glow") });
    let c = Arc::make_mut(&mut Arc::make_mut(&mut q.audio[0]).clips[0]);
    c.audio.set(schemas::clip_audio(), "volume", [-6.0; 4], None).unwrap();
    c.afx.push(Effect::new(a, "eq"));
    c.flow = Flow { range: FlowRange::Large, quality: FlowQuality::Best };
    c.remap = vec![RemapPoint { t: f(0), src: f(0), interp: Interp::Bezier, ease: [0.3, 0.1, 0.7, 0.9] }, RemapPoint { t: f(100), src: f(90), interp: Interp::Hold, ..Default::default() }];
    let (bus, out, group, send, e) = (ids[0], ids[1], ids[2], ids[3], ids[4]);
    let feed = Feed { out: bus, sends: vec![SendTo { id: send, bus: out, params: set(schemas::send(), -3.0) }], vca: group, format: ChannelFormat::Mono, auto: AutoMode::Touch, ..Default::default() };
    q.buses = vec![
        Arc::new(Bus { id: bus, name: "voices".into(), label: LabelColor::Teal, muted: true, solo: true, audio: set(schemas::track_audio(), -6.0), afx: vec![Effect::new(e, "eq")], feed: Feed { sends_only: true, vca: group, ..Default::default() } }),
        Arc::new(Bus { id: out, name: "room".into(), ..Default::default() }),
    ];
    q.vcas = vec![Vca { id: group, name: "all".into(), params: set(schemas::vca(), -1.0), ..Default::default() }];
    q.script = "[00:00:05:00] text".into();
    q.notes = "second cut".into();
    q.pixels = (pn_model::pixels::Pixels { columns: 0, num: 4, den: 3 }).mended(q.width);
    q.sizing.set(schemas::output_sizing(), "zoom", [1.2, 1.2, 0.0, 0.0], None).unwrap();
    (q.scaling, q.output, q.peak_nits, q.loudness, q.true_peak) = (1, "pq".into(), Some(600.0), Some(-16.0), Some(-2.0));
    let of = q.audio[0].id;
    pn_model::duck::set_source(&mut Arc::make_mut(&mut q.audio[0]).audio, Some(of));
    for k in [pn_model::duck::GATE_KEY, pn_model::duck::COMP_KEY] {
        pn_model::duck::set_named(&mut Arc::make_mut(&mut q.audio[0]).audio, k, Some(of));
        pn_model::duck::set_named(&mut Arc::make_mut(&mut q.buses[0]).audio, k, Some(of));
    }
    pn_model::duck::set_source(&mut Arc::make_mut(&mut q.buses[0]).audio, Some(of));
    Arc::make_mut(&mut q.audio[0]).feed = feed;
    let (link, folder, layer) = (ids[5], ids[6], ids[7]);
    q.linked = vec![pn_model::Linked { id: link, name: "pair".into(), off: true, members: vec![of, bus], params: vec!["volume".into(), "eq".into()], still: 3 }];
    q.folders = vec![pn_model::mixing::Folder { id: folder, name: "speech".into(), label: LabelColor::Teal, closed: true }];
    Arc::make_mut(&mut q.audio[0]).folder = folder;
    q.audio.push(Arc::new(Track { id: layer, kind: TrackKind::Audio, name: "take 2".into(), feed: Feed { layer_of: of, ..Default::default() }, folder, ..Default::default() }));
    let made = q.video[0].clips[0].clone();
    let follows = Variant { master: t, size: [1080, 1920], secs: 15.0, language: "en".into(), reframe: true, tracks: [(q.video[0].id, q.video[1].id)].into(), made: [(made.id.to_string(), made.clone()), (format!("{}.1", made.id), made)].into(), laid: Some(Arc::new(Sequence { markers: vec![], ..(*q).clone() })), seen: 0 };
    (q.angle_sound, q.sound_angle) = (AngleSound::Follow, 1);
    let c = Arc::make_mut(&mut Arc::make_mut(&mut q.video[0]).clips[0]);
    (c.angle_grade, c.grade_off, c.take, c.conform_lock) = (AngleGrade::Replace, true, 1, true);
    c.role = "dialogue".into();
    let other = Take { media: c.media, sequence: s, stream: 1, angle: 1, name: "b".into(), src_in: f(5), dur: f(50), key_origin: f(1), speed: 2.0, reverse: true, freeze: true, rating: 4, note: "n".into(), ..Default::default() };
    c.takes = vec![other, Take { media: c.media, name: c.name.clone(), dur: c.dur, ..Default::default() }];
    let before = q.video[0].clips[0].clone();
    let k = Arc::make_mut(&mut q.video[1]);
    (k.locked, k.muted, k.solo, k.sync_lock, k.target, k.height, k.label) = (true, true, true, false, false, 80.0, LabelColor::Pink);
    k.auto_select = false;
    k.style.set(schemas::title(), "tracking", [5.0; 4], None).unwrap();
    p.story = Arc::new(Story { recipes: [("r".to_string(), serde_json::json!({"steps": [{"args": null}]}))].into(), variants: [(s, follows)].into() });
    p.renew(&[s]);
    let m = *p.media.keys().next().unwrap();
    let sound = SyncedSound { media: m, at: f(3), speed: 1.0001, replace: false, method: "waveform".into(), confidence: 0.9, ..Default::default() };
    let m = p.media_mut(m).unwrap();
    (m.original, m.original_in, m.photo, m.synced) = (Some(before.clone()), Some(f(3)), Some(before), vec![sound]);
    compositions(p, t, s);
    p.by_ai = [("an agent".to_string(), ["settings".to_string()].into())].into();
    let q = p.seq_mut(s).unwrap();
    (q.position_lock, q.markers_stay) = (true, true);
    q.came = Some(Arc::new(came::Came { project: "Cut.prproj".into(), program: "Premiere Pro".into(), file: "Cut.xml".into() }));
    q.dolby = Some(Arc::new(came::Carried { name: "cm.xml".into(), text: "<DolbyLabsMDF version=\"4.0.2\"/>\r\n".into() }));
    let anchor = q.video[0].clips[0].id;
    // a clip off V1, connected to the first of V1
    let off = q.video.iter_mut().skip(1).chain(q.audio.iter_mut()).find(|t| !t.clips.is_empty()).expect("a clip off V1");
    Arc::make_mut(&mut Arc::make_mut(off).clips[0]).connected = Connection { to: anchor, at: f(2) };
    q.guides = vec![drawn::Guide { upright: true, at: 0.25, color: LabelColor::Green, locked: true }];
    if let Some(m) = q.markers.first_mut() {
        m.shapes = vec![records::Drawing { kind: records::DrawingKind::Arrow, points: vec![[0.1, 0.2], [0.3, 0.4]], color: "#0080ff".into(), width: 9.0 }];
        m.comment = "c1".into();
    }
    q.by_ai = [("an agent".to_string(), ["grade".to_string()].into())].into();
    Arc::make_mut(&mut q.video[0]).by_ai = [("an agent".to_string(), ["fx".to_string()].into())].into();
    let c = Arc::make_mut(&mut Arc::make_mut(&mut q.video[0]).clips[0]);
    (c.keys_go, c.keys_from) = (KeysGo::Edges, Some(Arc::new(KeysFrom { base: Time(1 << 30), len: c.dur, shared: true, go: KeysGo::Edges, keys: vec![(Time(5), Time(7), false)] })));
    p.media_fields = vec![drawn::FieldDef { name: "Shoot day".into(), kind: drawn::FieldKind::Choice, choices: vec!["1".into(), "2".into()] }];
    let q = p.seq_mut(s).unwrap();
    Arc::make_mut(&mut q.video[1]).position_lock = true;
    p.renew(&[s]);
}
/// Two compositions with a group, outlines that move, letters of their own, and expressions that name one of everything.
fn compositions(p: &mut Project, s: Id, t: Id) {
    let media = *p.media.keys().next().unwrap();
    let run = TextRun { from: 1, to: 3, font: "Arial".into(), weight: Some(700.0), italic: Some(true), size: Some(1.5), color: Some([1.0, 0.0, 0.0, 1.0]), ..Default::default() };
    let outline = |id: Id| {
        let corners = |d: f32| [[0.1, 0.1], [0.9, 0.1], [0.5, 0.8]].map(|c: [f32; 2]| VPoint { feather: [1.0, 2.0], ..VPoint::corner(c[0] + d, c[1]) }).to_vec();
        let states = vec![VState { t: f(0), interp: Interp::Hold, points: corners(0.0), expand: 2.0 }, VState { t: f(9), interp: Interp::Bezier, points: corners(0.1), expand: -3.0 }];
        Arc::new(VShape { id, name: "o".into(), off: true, open: true, op: ShapeOp::Subtract, invert: true, opacity: 0.5, states })
    };
    let new = |kind: &str| NewNode { kind: kind.into(), ..Default::default() };
    let comp = new_comp(p, "inside");
    let loader = add_comp_node(p, comp, &NewNode { media, label: "plate".into(), ..new("media") }).unwrap();
    let other = add_comp_node(p, comp, &NewNode { sequence: t, ..new("timeline") }).unwrap();
    let text = add_comp_node(p, comp, &new("text")).unwrap();
    let mask = add_comp_node(p, comp, &new("mask.path")).unwrap();
    let light = add_comp_node(p, comp, &new("grade")).unwrap();
    let merge = add_comp_node(p, comp, &new("merge")).unwrap();
    for (a, b, port) in [(loader, light, 0), (light, merge, 0), (text, merge, 1), (merge, 0, 0)] {
        connect_comp_nodes(p, comp, a, b, port).unwrap()
    }
    let id = p.new_id();
    let curves = Curves { y: vec![[0.0, 0.1], [1.0, 0.9]], ..Default::default() };
    mutate_comp(p, comp, |_, c| {
        (c.light, c.duration, c.intro, c.outro) = (CompLight::Scene, f(100), f(10), f(20));
        c.find_mut(loader).unwrap().src_in = f(3);
        c.find_mut(other).unwrap().drop_zone = true;
        c.find_mut(other).unwrap().enabled = false;
        c.find_mut(text).unwrap().runs = vec![run.clone()];
        c.find_mut(mask).unwrap().shapes = vec![outline(id)];
        let n = c.find_mut(light).unwrap();
        (n.curves, n.lut, n.lut_mix) = (curves, "/l/n.cube".into(), 0.5);
        Ok(())
    })
    .unwrap();
    let group = group_comp_nodes(p, comp, &[light], "group").unwrap();
    instance_comp_node(p, comp, mask, None).unwrap();
    add_node_version(p, comp, mask, "second").unwrap();
    set_mark(p, comp, 0, &comp::GraphNote { kind: comp::GraphNoteKind::Underlay, text: "sky".into(), rect: [0.0, 0.0, 300.0, 200.0], color: "blue".into(), ..Default::default() }).unwrap();
    let how = publish(p, comp, merge, "opacity", "how much").unwrap();
    set_published(p, comp, 0, &how, &PublishedAs { page: Some("Look".into()), range: Some(Some([0.0, 50.0])), ..Default::default() }).unwrap();
    mutate_comp(p, comp, |_, c| {
        c.find_mut(merge).unwrap().keep = true;
        Ok(())
    })
    .unwrap();
    mutate_comp(p, comp, |_, c| {
        c.published[0].name_zh = "多少".into();
        c.template = Some(Arc::new(comp::FromTemplate { id: "5-a".into(), name: "Card".into(), version: 3 }));
        Ok(())
    })
    .unwrap();
    // a clip that is one, an effect that is one, a title with letters of their own
    let end = p.seq(s).unwrap().duration();
    let spec = SourceSpec { kind: ClipKind::Comp, comp, want_video: true, src_out: Some(f(50)), ..Default::default() };
    let clip = place(p, s, &spec, PlaceMode::Append, end, None, None, None).unwrap().video[0];
    let (fx, m) = (p.new_id(), p.new_id());
    let on = p.seq(s).unwrap().video[0].clips[0].id;
    let node = p.seq(s).unwrap().clip(on).and_then(|c| c.grade.as_ref().map(|g| g.nodes[0].id));
    let title = p.seq(t).unwrap().tracks().flat_map(|t| &t.clips).find(|c| c.kind == ClipKind::Title).map(|c| c.id);
    let mut soft = ParamSet::default();
    soft.set(schemas::window(), "softness", [5.0; 4], None).unwrap();
    let c = p.clip_mut(s, on).unwrap();
    c.fx.push(Effect { comp, masks: vec![outline(m)], mask_params: soft, light: Some(found_light::FoundLight { light: 0.45, of: 12345 }), ..Effect::new(fx, "comp") });
    if let Some(x) = title {
        p.clip_mut(t, x).unwrap().runs.push(run);
    }
    // expressions: by clip, effect, title, generator, node, composition; relative ones too
    let mut text = format!("@clip:{on}.opacity / 2 + @comp:{comp}/{merge}.opacity + @fx:{fx}.x + @this.rotation");
    if let Some(n) = node {
        text += &format!(" + @node:{on}/{n}.gain")
    }
    if let Some(x) = title {
        text += &format!(" + @title:{x}.size + @generator:{x}.size")
    }
    let c = p.clip_mut(s, clip).unwrap();
    c.video.set_link(schemas::clip_video(), "opacity", &text).unwrap();
    mutate_comp(p, comp, |_, c| c.find_mut(merge).unwrap().params.set_link(comp_kinds::kind("merge").unwrap().schema, "opacity", &format!("@comp/{loader}.start + @clip.rotation"))).unwrap();
    assert!(p.comp(comp).unwrap().find(group).unwrap().inner.is_some());
    // a layer over the first graph of a grade, and a node in it
    let graded = p.seq(t).unwrap().video[0].clips[0].id;
    pn_model::edit::compound::add_layer(p, t, graded, pn_model::edit::GraphOf::In(0), None).unwrap();
    // (nothing is placed after this)
    Arc::make_mut(&mut p.seq_mut(s).unwrap().video[1]).source = 2;
    p.seq_mut(s).unwrap().decompose = true;
}
