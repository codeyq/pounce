//! Invariants, repair of damaged files, file round trips.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::serialize::*;
use pn_model::load::settle;
use pn_model::validate::*;
use pn_model::vector::{ShapeOp, VPoint, VShape, VState};
use pn_model::*;
use std::sync::Arc;

fn f(n: i64) -> Time { R24.from_frame(n) }
/// A project that uses every part of the model.
fn rich() -> (Project, Id) {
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
    add_marker(&mut g.p, s, Marker { t: f(10), dur: f(5), name: "标记".into(), chapter: Some(Chapter { title: "One".into(), thumb: f(2) }), cue: Some(Cue { character: "ANNA".into(), of: 0 }), ..Default::default() }).unwrap();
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
    let id = p.new_id();
    p.scores = Arc::new(vec![pn_model::score::Score { id, name: "s".into(), notes: vec![pn_model::score::Note { t: f(1), dur: f(2), channel: 3, note: 60, velocity: 100 }], controls: vec![pn_model::score::Control { t: f(2), channel: 1, number: 7, value: 99 }] }]);
    p.writing = pn_model::writing::Writing { fonts: vec!["Menlo".into()], words: vec!["Pounce".into()] };
    let m = p.media_mut(g.m).unwrap();
    // what is written beside the cut
    (m.good, m.limit) = (true, Some([f(0), f(2000)]));
    m.flags = vec![LabelColor::Green, LabelColor::Pink];
    m.fields.insert("scene".into(), "12".into());
    p.notes = "n".into();
    p.vars.insert("client".into(), "ACME".into());
    p.folders = Folders { media: "Media".into(), proxies: "P".into(), stills: "S".into(), renders: "R".into(), cache: "C".into(), shots: vec!["Shots".into()] };
    p.snapshots.push(Snapshot { uid: "s1".into(), name: "first".into(), note: "x".into(), author: "A".into(), at: 9, hash: "0".into(), state: Arc::new(serde_json::json!({"a": null})) });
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
    let look = ColorPipeline { mode: PipelineMode::Lut, lut: "/l/a.cube".into(), lut_input: "slog3".into(), lut_output: "srgb".into(), lut_mix: 0.5, look: "/l/b.cube".into(), look_mix: 0.25 };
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
    (p.color.viewer_lut, p.color.feed_lut, p.color.scopes_lut) = ("/l/a.cube".into(), "/l/b.cube".into(), "/l/c.cube".into());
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
    let develop = Develop { space: RawSpace::Slog3, gamut: pn_model::decode::RawGamut::Ap1, exposure: 50, iso: 800, kelvin: 5600, tint: -5, clip_highlights: true, noise: Some(20), sharpness: Some(30), lens: Some(false), reduce: 2, demosaic: pn_model::decode::Demosaic::Fine };
    let m = p.media_mut(*p.media.keys().next().unwrap()).unwrap();
    m.decode = Decode { pictures: Pictures::Auto, numbered: Numbered::Run, rate: Some(R24), alpha: AlphaMode::Straight, par: 13_333, long_side: 4000, part: 2, turn: 90, start_tc: Some(90_000), conform: Some(R24), raw: develop, deinterlace: pn_model::decode::Deinterlace::Blend, field_order: pn_model::decode::FieldOrder::Top, pulldown: 3, over: Default::default(), around: pn_model::around::Around::HalfEquirect, eye: 0, field: pn_model::SoundField::Fuma };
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
    let c = p.clip_mut(t, made.video[0]).unwrap();
    (c.stream, c.flags) = (1, vec![LabelColor::Pink, LabelColor::Teal]);
    c.markers.push(Marker { id: mark, t: f(3), name: "in the clip".into(), ..Default::default() });
    let q = p.seq_mut(t).unwrap();
    (q.bin, q.drop_frame, q.auto) = (bin, true, true);
    // gapless: V1 of this one begins at 0 and has no gaps
    q.gapless = true;
    (q.album, q.sphere, q.stereo) = (true, true, true);
    let a1 = Arc::make_mut(&mut q.audio[0]);
    a1.audio.set_f(schemas::track_audio(), "volume", -6.0).unwrap();
    a1.afx.push(Effect::new(fx, "reverb"));
    let mut grade = default_grade(p);
    let (n, w, e, a, x) = (p.new_id(), p.new_id(), p.new_id(), p.new_id(), p.new_id());
    let outline = Outline { of: OutlineOf::EachPerson, at: Some([0.5, 0.5]), frame: 3, first: 1, last: 50, size: 512, quad: Some([[0.1, 0.1], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]]) };
    let window = Window { id: w, kind: WindowType::Matte, name: "w".into(), disabled: true, invert: true, op: MaskOp::Subtract, points: vec![[0.1, 0.2]], outline: Some(outline), paint: vec![Arc::new(MaskStroke { points: vec![[0.5, 0.5]], ..Default::default() })], on_picture: 2.5, ..Default::default() };
    let line = || vec![[0.0, 0.1], [1.0, 0.9]];
    let curves = Curves { y: line(), r: line(), g: line(), b: line(), hue_hue: line(), hue_sat: line(), hue_lum: line(), lum_sat: line(), sat_sat: line(), sat_lum: line() };
    grade.nodes.push(Node { id: n, kind: NodeType::Fx, label: "l".into(), color: LabelColor::Pink, enabled: false, inputs: vec![grade.output], key_in: grade.output, curves, windows: vec![window], lut: "/l/c.cube".into(), lut_mix: 0.5, fx: "glow".into(), strokes: vec![KeyStroke { sub: true, colors: vec![[0.1, 0.2, 0.3]] }], shared: "n".into(), shared_at: Time(7), locked: true, warp: vec![WarpPoint { from: [0.1, 0.5], to: [0.2, 0.5], ..Default::default() }], ..Default::default() });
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
    c.data = Some(Arc::new(pn_model::data_of::DataOf { path: "/t/people.csv".into(), key: "id".into(), row: "k1".into(), fields: [("text".to_string(), "{Name}".to_string())].into() }));
    c.off_with = c.id;
    c.tail = Some(Transition { dur: f(4), align: 1.0, off: true, ..Default::default() });
    c.stabilization = Some(Stabilize { first: 1, last: 90, measured: StabModel::Perspective, readout: StabReadout::Ms(9.5), focal: Some(24.5), sync: Some(-3.25), model: StabModel::Translation, smooth: 0.5, lock: true, max_zoom: 1.3, adaptive: true, rolling_shutter: false });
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
    let q = p.seq_mut(s).unwrap();
    (q.position_lock, q.markers_stay) = (true, true);
    let anchor = q.video[0].clips[0].id;
    // a clip off V1, connected to the first of V1
    let off = q.video.iter_mut().skip(1).chain(q.audio.iter_mut()).find(|t| !t.clips.is_empty()).expect("a clip off V1");
    Arc::make_mut(&mut Arc::make_mut(off).clips[0]).connected = Connection { to: anchor, at: f(2) };
    q.guides = vec![drawn::Guide { upright: true, at: 0.25, color: LabelColor::Green, locked: true }];
    if let Some(m) = q.markers.first_mut() {
        m.shapes = vec![records::Drawing { kind: records::DrawingKind::Arrow, points: vec![[0.1, 0.2], [0.3, 0.4]], color: "#0080ff".into(), width: 9.0 }];
    }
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
/// What `rich` does not have.
const ABSENT: [&str; 0] = [];
/// `offline` is a fact about this machine, not about the project.
fn online(mut p: Project) -> Project { p.media.values_mut().for_each(|m| Arc::make_mut(m).offline = false); p }
fn reload(p: &Project) -> Project { online(project_from_str(&project_bytes(p, None).unwrap(), None).unwrap()) }
#[test]
fn files_are_lossless_and_byte_identical() {
    let (p, _) = rich();
    let q = reload(&p);
    assert!(q == p);
    assert_eq!(project_bytes(&p, None).unwrap(), project_bytes(&q, None).unwrap());
    let mut r = p.clone();
    repair(&mut r);
    assert!(r == p, "repair leaves a sound project alone");
}
/// A field that is not in `rich` is not in the tests that use it: damage, round trips, ids.
#[test]
fn rich_has_every_field() {
    let (p, _) = rich();
    let text = project_bytes(&p, Some(std::path::Path::new("/m"))).unwrap();
    let missing: Vec<&str> = pn_model::foreign::field_names().into_iter().filter(|n| !text.contains(&format!("\"{n}\":"))).collect();
    assert_eq!(missing, ABSENT, "use it in `rich`");
}
/// The fields of a type as its file has them.
fn fields<T: serde::de::DeserializeOwned>() -> Vec<&'static str> {
    use serde::de::{Deserializer, Error, Visitor, value};
    struct Names<'a>(&'a mut Vec<&'static str>);
    impl<'de> Deserializer<'de> for Names<'_> {
        type Error = value::Error;
        fn deserialize_any<V: Visitor<'de>>(self, _: V) -> Result<V::Value, value::Error> { Err(value::Error::custom("names only")) }
        fn deserialize_struct<V: Visitor<'de>>(self, _: &'static str, f: &'static [&'static str], _: V) -> Result<V::Value, value::Error> {
            self.0.extend(f);
            Err(value::Error::custom("names only"))
        }
        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf option unit unit_struct newtype_struct seq
            tuple tuple_struct map enum identifier ignored_any
        }
    }
    let mut out = vec![];
    let _ = T::deserialize(Names(&mut out));
    out
}
/// Values like this one that are not it: another number, another word, one thing inside of it changed.
fn others(v: &serde_json::Value) -> Vec<serde_json::Value> {
    use serde_json::{Value, json};
    match v {
        Value::Bool(b) => vec![json!(!b)],
        Value::Number(n) => match n.as_i64() {
            Some(i) => vec![json!(i + 1), json!(i + 16), json!(i - 1)],
            None => vec![json!(n.as_f64().unwrap_or(0.0) * 0.5 + 0.1)],
        },
        Value::String(s) => vec![json!(format!("{s}x")), json!("25"), json!("teal")],
        Value::Array(l) => l.iter().take(1).flat_map(others).map(|x| Value::Array([x].into_iter().chain(l[1..].iter().cloned()).collect())).collect(),
        // the names of things first: an id that is another one is another thing
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().filter(|k| *k != "id").collect();
            keys.sort_by_key(|k| (*k != "name", !m[*k].is_number()));
            let with = |k: &String, x: Value| Value::Object(m.iter().map(|(n, y)| (n.clone(), if n == k { x.clone() } else { y.clone() })).collect());
            keys.into_iter().take(3).flat_map(|k| others(&m[k]).into_iter().take(2).map(move |x| with(k, x))).collect()
        }
        Value::Null => vec![],
    }
}
/// What is not looked at when it changes alone, and why nothing that opening would repair can come in by it.
const NOT_JUDGED: &[(&str, &str, &str)] = &[
    ("timeline", "others", "what another program keeps there: any JSON, which nothing here reads"),
    ("track", "others", "the same"),
    ("clip", "others", "the same"),
    ("project", "origins", "noted by the document, not by an edit: who gave which number is no part of what a project is"),
    ("project", "format", "written by the program, not by an edit"),
    ("project", "version", "written by the program, not by an edit"),
    ("project", "minor", "written by the program, not by an edit"),
    ("project", "uuid", "the session's own (`stamp_edit`)"),
    ("project", "next_id", "`id.room` looks at it at every edit"),
    ("project", "active_sequence", "`something_open` chooses one; `validate` refuses what is not there"),
    ("project", "default_chosen", "no rule: every value of its type is one that a file may hold"),
    ("project", "vars", "no rule: every value of its type is one that a file may hold"),
    ("project", "raw", "no rule: every value of its type is one that a file may hold"),
    ("project", "burn", "no rule: every value of its type is one that a file may hold"),
    ("project", "folders", "no rule: every value of its type is one that a file may hold"),
    ("project", "snapshots", "no rule: every value of its type is one that a file may hold"),
    ("project", "handoffs", "no rule: every value of its type is one that a file may hold"),
    ("project", "story", "no rule: every value of its type is one that a file may hold"),
    ("project", "ui", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "id", "filed under its key; `validate` refuses what is not there"),
    ("timeline", "bin", "`validate` refuses what is not there"),
    ("timeline", "drop_frame", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "auto", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "multicam", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "angle_sound", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "sound_angle", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "decompose", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "off", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "album", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "sphere", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "stereo", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "master_muted", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "main_format", "a format that a main output cannot have is stereo: `ChannelFormat::pairs`"),
    ("timeline", "automation_follows", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "script", "no rule: every value of its type is one that a file may hold"),
    ("track", "kind", "tracks stay in their list; `validate` refuses what is not there"),
    ("track", "folder", "a folder that is not there: `validate` refuses it"),
    ("track", "label", "no rule: every value of its type is one that a file may hold"),
    ("track", "locked", "no rule: every value of its type is one that a file may hold"),
    ("track", "muted", "no rule: every value of its type is one that a file may hold"),
    ("track", "solo", "no rule: every value of its type is one that a file may hold"),
    ("track", "sync_lock", "no rule: every value of its type is one that a file may hold"),
    ("track", "target", "no rule: every value of its type is one that a file may hold"),
    ("clip", "off_with", "no rule: every value of its type is one that a file may hold"),
    ("track", "position_lock", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "markers_stay", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "gapless", "no rule: a timeline with gaps on V1 is made gapless at its next edit, and switching it in is refused while V1 has any"),
    ("clip", "connected", "no rule: a connection to a clip that is not there, or not on V1, is made anew where the clip lies at the next edit"),
    ("timeline", "position_lock", "no rule: every value of its type is one that a file may hold"),
    ("track", "auto_select", "no rule: every value of its type is one that a file may hold"),
    ("track", "source", "no rule: every value of its type is one that a file may hold"),
    ("clip", "link", "`validate` refuses what is not there (and links of one timeline)"),
    ("clip", "media", "`validate` refuses what is not there"),
    ("clip", "group", "`validate` refuses what is not there"),
    ("clip", "sequence", "`validate` refuses what is not there; how deep timelines lie in each other is counted when one of these changes"),
    ("clip", "comp", "`validate` refuses what is not there; how deep timelines lie in each other is counted when one of these changes"),
    ("clip", "fade_in_part", "its place: `placed` looks at it at every edit that changes a clip"),
    ("clip", "fade_out_part", "its place: `placed` looks at it at every edit that changes a clip"),
    ("clip", "life", "its place: `placed` looks at it at every edit that changes a clip"),
    ("clip", "stream", "no rule: every value of its type is one that a file may hold"),
    ("clip", "angle_grade", "no rule: every value of its type is one that a file may hold"),
    ("clip", "conform_lock", "no rule: every value of its type is one that a file may hold"),
    ("clip", "grade_off", "no rule: every value of its type is one that a file may hold"),
    ("clip", "enabled", "no rule: every value of its type is one that a file may hold"),
    ("clip", "label", "no rule: every value of its type is one that a file may hold"),
    ("clip", "flags", "no rule: every value of its type is one that a file may hold"),
    ("clip", "reverse", "no rule: every value of its type is one that a file may hold"),
    ("clip", "freeze", "no rule: every value of its type is one that a file may hold"),
    ("clip", "preserve_pitch", "no rule: every value of its type is one that a file may hold"),
    ("clip", "retime", "no rule: every value of its type is one that a file may hold"),
    ("clip", "flow", "no rule: every value of its type is one that a file may hold"),
    ("clip", "channel_mode", "no rule: every value of its type is one that a file may hold"),
    ("clip", "channel_order", "no rule: a place may name any channel; one that the source does not have is silent"),
    ("clip", "role", "no rule: every value of its type is one that a file may hold"),
    ("project", "targets", "no rule: every value of its type is one that a file may hold"),
    ("timeline", "target", "no rule: a name that no target has is none"),
    ("clip", "keys_go", "no rule: every value of its type is one that a file may hold"),
    ("clip", "keys_from", "what is impossible is repaired and told (keys_go.rs); every length that it can be is one that a file may hold"),
    ("clip", "data", "no rule: every value of its type is one that a file may hold"),
    ("clip", "words", "no rule: every value of its type is one that a file may hold"),
    ("clip", "burn", "no rule: every value of its type is one that a file may hold"),
];
/// `load/judge.rs` names by hand what it compares: a field that is missing there is stored unseen. Every field of a clip, a track, a timeline and
/// the project is changed alone (to its default, or in its first element); an edit that does only this is looked at, or the field stands in
/// `NOT_JUDGED`.
#[test]
fn every_field_that_an_edit_changes_is_judged() {
    use serde_json::Value;
    let (p, _) = rich();
    let v: Value = serde_json::from_str(&project_bytes(&p, None).unwrap()).unwrap();
    let read = |v: &Value| serde_json::from_value::<Project>(v.clone()).unwrap();
    let b = read(&v);
    let count = |a: &Project| {
        let n = load::looked();
        let _ = load::beyond(&b, a);
        load::looked() - n
    };
    let still = count(&read(&v));
    let mut places: Vec<(&str, String)> = vec![("project", String::new())];
    for (k, s) in v["sequences"].as_object().unwrap() {
        places.push(("timeline", format!("/sequences/{k}")));
        for l in ["video", "audio", "subs"] {
            for (i, t) in s[l].as_array().into_iter().flatten().enumerate() {
                places.push(("track", format!("/sequences/{k}/{l}/{i}")));
                places.extend((0..t["clips"].as_array().map_or(0, Vec::len)).map(|c| ("clip", format!("/sequences/{k}/{l}/{i}/clips/{c}"))));
            }
        }
    }
    let all = [("project", fields::<Project>()), ("timeline", fields::<Sequence>()), ("track", fields::<Track>()), ("clip", fields::<Clip>())];
    let (mut bad, mut judged): (Vec<String>, usize) = (vec![], 0);
    for (kind, names) in &all {
        assert!(names.len() > 10, "{kind}: {names:?}");
        for f in names {
            let not = NOT_JUDGED.iter().find(|n| (n.0, n.1) == (*kind, *f));
            let at: Vec<&String> = places.iter().filter(|p| p.0 == *kind && v.pointer(&p.1).is_some_and(|o| o.get(*f).is_some())).map(|p| &p.1).collect();
            if at.is_empty() && not.is_none() {
                bad.push(format!("{kind}.{f}: `rich` has none"));
                continue;
            }
            // one place where it counts is enough: some have a field only beside another one
            let (mut other, mut seen) = (false, false);
            for at in at {
                for x in others(&v.pointer(at).unwrap()[*f]).into_iter().map(Some).chain([None]) {
                    let mut w = v.clone();
                    let o = w.pointer_mut(at).unwrap().as_object_mut().unwrap();
                    match x {
                        Some(x) => drop(o.insert(f.to_string(), x)),
                        None => drop(o.remove(*f)),
                    }
                    let Ok(a) = serde_json::from_value::<Project>(w) else { continue };
                    other |= a != b;
                    seen |= a != b && count(&a) != still;
                }
            }
            if !other && not.is_none() {
                bad.push(format!("{kind}.{f}: nothing that was tried makes it another one"));
                continue;
            }
            match (seen, not) {
                (true, None) => judged += 1,
                (false, Some(_)) => {}
                (true, Some(n)) => bad.push(format!("{kind}.{f}: is looked at, and stands in NOT_JUDGED: {}", n.2)),
                (false, None) => bad.push(format!("{kind}.{f}: changes unseen")),
            }
        }
    }
    println!("{judged} fields are judged, {} are not", NOT_JUDGED.len());
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// Every id of a project moves when it is taken into another one: a forgotten one would name something else there.
#[test]
fn every_id_moves() {
    let (mut p, _) = rich();
    p.snapshots.clear();
    let fresh = p.up_to_date().len();
    merge::shift_ids(&mut p, 1_000_000_000);
    assert_eq!(validate(&p), Vec::<String>::new());
    assert_eq!((fresh, p.up_to_date().len()), (1, 1), "a variant follows its master under other ids");
    let text = project_bytes(&p, None).unwrap();
    let left: Vec<&str> = text.lines().filter(|l| l.split(|c: char| !c.is_ascii_digit()).any(|n| n.len() == 7 && n.starts_with("7000"))).collect();
    assert!(left.is_empty(), "{left:?}");
}
#[test]
fn every_animated_value_survives() {
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 0, 100);
    let s = g.s;
    let c = g.p.clip_mut(s, v).unwrap();
    for d in schemas::clip_video().defs {
        let whole = |x: f32| if d.ty.discrete() { x.ceil() } else { x };
        let k = |n: i64, x: f32| Keyframe { t: f(n), v: [whole(x), 0.7, 0.1, 9.0], interp: if n == 0 { Interp::Linear } else { Interp::Bezier }, ease: [0.1, 0.2, 0.3, 0.4], off: n == 5, h: [[0.0; 4]; 2], gathered: false };
        c.video.add_key(schemas::clip_video(), d.id, k(0, 0.25)).unwrap();
        c.video.add_key(schemas::clip_video(), d.id, k(5, 0.1)).unwrap();
        c.video.set_keys(schemas::clip_video(), d.id, vec![k(7, 0.3), k(3, 1.0 / 3.0)]).unwrap();
    }
    c.gen_params.set_text("text", "x");
    assert!(reload(&g.p) == g.p);
    let c = g.p.clip_mut(s, v).unwrap();
    for d in schemas::clip_video().defs { c.video.clear_keys(schemas::clip_video(), d.id, f(4)) }
    assert!(reload(&g.p) == g.p);
}
#[test]
fn numbers_that_are_not_finite_do_not_cost_the_file() {
    let (mut p, s) = rich();
    // (of another timeline: the one that is open stays as it is)
    let g = p.sequences.values().filter(|x| x.id != s).flat_map(|s| s.tracks()).flat_map(|t| &t.clips).find(|c| c.grade.is_some()).unwrap().id;
    let q = p.sequences.values().find(|x| x.clip(g).is_some()).unwrap().id;
    mutate_grade(&mut p, q, g, |x| { x.nodes[0].pos = [f32::NAN, f32::INFINITY]; Ok(()) }).unwrap();
    p.media.values_mut().for_each(|m| Arc::make_mut(m).exposure = f32::NAN);
    let r = reload(&p);
    assert_eq!(r.sequences[&q].clip(g).unwrap().grade.as_ref().unwrap().nodes[0].pos, [0.0, 0.0]);
    assert!(r.media.values().all(|m| m.exposure == 0.0) && r.ui == p.ui && r.queue == p.queue);
    assert!(validate(&r).is_empty() && r.sequences[&s] == p.sequences[&s]);
}
type Damage = (&'static str, fn(&mut Project, Id));
fn clip_at(p: &mut Project, s: Id, i: usize) -> &mut Clip { let t = Arc::make_mut(&mut p.seq_mut(s).unwrap().video[0]); Arc::make_mut(&mut t.clips[i]) }
fn mixed(p: &mut Project) -> &mut Sequence { let id = *p.sequences.iter().find(|s| !s.1.buses.is_empty()).unwrap().0; p.seq_mut(id).unwrap() }
trait A1 { fn feed_mut_of_a1(&mut self) -> &mut Feed; }
impl A1 for Sequence { fn feed_mut_of_a1(&mut self) -> &mut Feed { &mut Arc::make_mut(&mut self.audio[0]).feed } }
fn some_media(p: &mut Project) -> &mut MediaItem { let id = *p.media.iter().find(|m| !m.1.transcripts.is_empty()).unwrap().0; p.media_mut(id).unwrap() }
fn transcript(p: &mut Project) -> &mut Transcript { Arc::make_mut(&mut some_media(p).transcripts[0]) }
const DAMAGE: &[Damage] = &[
    ("overlap", |p, s| clip_at(p, s, 1).start = Time(0)),
    ("no duration", |p, s| clip_at(p, s, 0).dur = Time(0)),
    ("starts before 0", |p, s| clip_at(p, s, 0).start = Time(-R24.frame_dur().0)),
    ("frame grid", |p, s| clip_at(p, s, 2).start += Time(5)),
    ("bad speed", |p, s| clip_at(p, s, 0).speed = f64::NAN),
    ("negative source", |p, s| clip_at(p, s, 0).src_in = Time(-4)),
    ("out of range", |p, s| clip_at(p, s, 0).key_origin = Time(i64::MIN / 2)),
    ("fades longer", |p, s| clip_at(p, s, 0).fade_in = Time::SECOND * 900),
    ("bad part of a fade", |p, s| clip_at(p, s, 0).fade_in_part = Beyond { before: Time(5), after: Time::ZERO }),
    ("bad part of a fade", |p, s| { let c = clip_at(p, s, 0); (c.fade_out, c.fade_out_part) = (c.dur / 2, Beyond { before: Time::ZERO, after: Time(-5) }) }),
    ("bad part of its life", |p, s| clip_at(p, s, 0).life = Beyond { before: Time::ZERO, after: Time(-5) }),
    ("missing media", |p, s| clip_at(p, s, 0).media = 5_000),
    ("missing timeline", |p, s| { let c = clip_at(p, s, 0); (c.kind, c.sequence) = (ClipKind::Compound, 5_000) }),
    ("bad link", |p, s| clip_at(p, s, 0).link = u64::MAX),
    ("missing grade group", |p, s| clip_at(p, s, 0).group = 77_777),
    ("bad effect id", |p, s| clip_at(p, s, 0).fx = vec![Effect::new(0, "glow"), Effect::new(0, "glow")]),
    ("bad transition", |p, s| clip_at(p, s, 0).head = Some(Transition { align: f32::NAN, ..Default::default() })),
    ("transition longer", |p, s| clip_at(p, s, 0).tail = Some(Transition { dur: Time::SECOND * 900, ..Default::default() })),
    ("unsorted speed ramp", |p, s| clip_at(p, s, 0).remap = vec![RemapPoint { t: Time(5), src: Time(0), interp: Interp::Linear, ..Default::default() }, RemapPoint { t: Time(1), src: Time(0), interp: Interp::Linear, ..Default::default() }]),
    ("is used by", |p, s| { let id = clip_at(p, s, 0).id; clip_at(p, s, 1).id = id }),
    ("is used by", |p, s| { let id = p.seq_mut(s).unwrap().video[0].id; p.seq_mut(s).unwrap().markers[0].id = id }),
    ("not below next_id", |p, _| p.next_id = 2),
    ("node graph has a cycle", |p, s| {
        let g = Grade { nodes: vec![Node { id: 1, inputs: vec![2], ..Default::default() }, Node { id: 2, inputs: vec![1], ..Default::default() }], output: 2, ..Default::default() };
        clip_at(p, s, 0).grade = Some(Arc::new(g));
    }),
    ("missing node", |p, s| clip_at(p, s, 0).grade = Some(Arc::new(Grade { nodes: vec![Node { id: 1, inputs: vec![9], ..Default::default() }], output: 8, ..Default::default() }))),
    ("bad node id", |p, s| clip_at(p, s, 0).grade = Some(Arc::new(Grade { nodes: vec![Node { id: 1, ..Default::default() }, Node { id: 1, ..Default::default() }], output: 1, ..Default::default() }))),
    ("too many inputs", |p, s| clip_at(p, s, 0).grade = Some(Arc::new(Grade { nodes: vec![Node { id: 1, inputs: vec![0, 0], ..Default::default() }], output: 1, ..Default::default() }))),
    ("wrong list", |p, s| { let t = &mut p.seq_mut(s).unwrap().audio[0]; Arc::make_mut(t).kind = TrackKind::Video }),
    ("contains itself", |p, s| { let c = clip_at(p, s, 0); (c.kind, c.sequence) = (ClipKind::Compound, s) }),
    ("active timeline", |p, _| p.active_sequence = 9_999),
    ("bad format", |p, s| p.seq_mut(s).unwrap().rate = FrameRate::new(29733, 1000)),
    ("bad format", |p, s| p.seq_mut(s).unwrap().rate = FrameRate::new(0, 0)),
    ("missing bin", |p, s| p.seq_mut(s).unwrap().bin = 9_999),
    ("no way to the root", |p, _| { let b = p.bins[0].id; p.bins[0].parent = b }),
    ("marker time", |p, s| p.seq_mut(s).unwrap().markers[0].t = Time(-5)),
    ("missing take", |p, _| { let s = mixed(p); let c = Arc::make_mut(&mut Arc::make_mut(&mut s.video[0]).clips[0]); c.take = 9 }),
    ("missing bus", |p, _| mixed(p).feed_mut_of_a1().out = 9_999),
    ("bad send id", |p, _| mixed(p).feed_mut_of_a1().sends[0].id = 0),
    ("missing group", |p, _| mixed(p).feed_mut_of_a1().vca = 9_999),
    ("feeds itself", |p, _| { let s = mixed(p); let id = s.buses[1].id; Arc::make_mut(&mut s.buses[1]).feed.out = id }),
    ("is used by", |p, _| { let s = mixed(p); let id = s.buses[0].id; Arc::make_mut(&mut s.buses[1]).id = id }),
    ("bad comment", |p, s| p.seq_mut(s).unwrap().comments[0].t = Time(-5)),
    ("bad comment", |p, s| p.seq_mut(s).unwrap().comments[0].shapes.push(Drawing::default())),
    ("empty range", |p, _| some_media(p).limit = Some([f(9), f(9)])),
    ("overlap", |p, _| transcript(p).words[0].end = f(15)),
    ("transcript of media", |p, _| { let m = some_media(p); m.transcripts[1] = m.transcripts[0].clone() }),
    ("transcript of media", |p, _| transcript(p).words[1].speaker = 4),
    ("spans two timelines", |p, s| {
        let link = clip_at(p, s, 0).link;
        let other = *p.sequences.keys().find(|k| **k != s).unwrap();
        for t in p.seq_mut(other).unwrap().tracks_mut() { for c in &mut Arc::make_mut(t).clips { Arc::make_mut(c).link = link } }
    }),
];
#[test]
fn damage_is_reported_and_repaired() {
    for (what, damage) in DAMAGE {
        let (mut p, s) = rich();
        damage(&mut p, s);
        let errors = validate(&p);
        assert!(errors.iter().any(|e| e.contains(what)), "{what}: {errors:?}");
        let clips = |p: &Project| p.sequences.values().flat_map(|s| s.tracks()).map(|t| t.clips.len()).sum::<usize>();
        let n = clips(&p);
        if p.sequences[&s].rate.num == 0 {
            // which rate it was can only be guessed
            assert!(settle(&mut p, true).unwrap_err().to_string().contains("frame rate"), "{what}");
            continue;
        }
        let mut old = p.clone();
        let notes = settle(&mut p, true).unwrap();
        assert!(!notes.is_empty(), "{what}");
        // what is left of the former repair makes it sound too
        repair(&mut old);
        assert_eq!(validate(&old), Vec::<String>::new(), "{what}");
        assert_eq!(validate(&p), Vec::<String>::new(), "{what}");
        assert_eq!(clips(&p), n, "{what}: no clip is lost");
        // what is repaired can be edited and saved
        assert!(reload(&p) == online(p.clone()), "{what}");
        split(&mut p, s, f(30), &[], true).unwrap();
        assert_eq!(validate(&p), Vec::<String>::new(), "{what}");
    }
    // everything at once
    let (mut p, s) = rich();
    for (_, damage) in DAMAGE.iter().filter(|d| !d.0.contains("format")) { damage(&mut p, s) }
    settle(&mut p, true).unwrap();
    assert_eq!(validate(&p), Vec::<String>::new());
    assert_eq!(settle(&mut p, true).unwrap(), Vec::<String>::new(), "once is enough");
}
#[test]
fn files_that_are_not_projects_are_refused() {
    for bad in ["", "{", "[]", "{}", r#"{"format":"other"}"#, r#"{"format":"pounce","version":99}"#, r#"{"format":"pounce","version":1,"media":7}"#] {
        assert!(project_from_str(bad, None).is_err(), "{bad}");
    }
    let p = project_from_str(r#"{"format":"pounce","version":1}"#, None).unwrap();
    assert!(validate(&p).is_empty());
}
/// Random damage to the JSON text: loading either fails cleanly or gives a sound project.
#[test]
fn damaged_json_never_breaks_anything() {
    let (p, _) = rich();
    let good: serde_json::Value = serde_json::from_str(&project_bytes(&p, None).unwrap()).unwrap();
    let mut x = 0x1234_5678_9abc_def1u64;
    let mut rnd = move |n: usize| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x >> 20) as usize % n.max(1) };
    fn walk<'a>(v: &'a mut serde_json::Value, rnd: &mut dyn FnMut(usize) -> usize) -> &'a mut serde_json::Value {
        let n = match v { serde_json::Value::Object(o) => o.len(), serde_json::Value::Array(a) => a.len(), _ => 0 };
        if n == 0 || rnd(9) == 0 { return v }
        let i = rnd(n);
        match v {
            serde_json::Value::Object(o) => walk(o.values_mut().nth(i).unwrap(), rnd),
            serde_json::Value::Array(a) => walk(&mut a[i], rnd),
            _ => unreachable!(),
        }
    }
    let (mut loaded, mut direct, tries) = (0, 0, if cfg!(debug_assertions) { 600 } else { 4_000 });
    for i in 0..tries {
        let mut v = good.clone();
        for _ in 0..1 + rnd(4) {
            let junk = [serde_json::json!(-1), serde_json::json!(0), serde_json::json!(1), serde_json::json!(u64::MAX), serde_json::json!(i64::MIN), serde_json::json!(i64::MAX), serde_json::json!(1e300), serde_json::json!(null), serde_json::json!([]), serde_json::json!({}), serde_json::json!(""), serde_json::json!(true), serde_json::json!(29400000), serde_json::json!(3)];
            let at = walk(&mut v, &mut rnd);
            match at {
                serde_json::Value::Array(a) if !a.is_empty() && rnd(2) == 0 => { let k = rnd(a.len()); let c = a[k].clone(); if rnd(2) == 0 { a.push(c) } else { a.remove(k); } }
                serde_json::Value::Object(o) if !o.is_empty() && rnd(2) == 0 => { let k = o.keys().nth(rnd(o.len())).unwrap().clone(); o.remove(&k); }
                _ => *at = junk[rnd(junk.len())].clone(),
            }
        }
        let Ok(q) = project_from_str(&v.to_string(), None) else { continue };
        loaded += 1;
        if let Some(p) = pn_model::foreign::open_known(&v.to_string()) {
            direct += 1;
            let mut c = look_closer(&v.to_string()).unwrap();
            assert_eq!(p.foreign.notes, c.foreign.notes, "try {i}: {v}");
            // looked at closely a default that is written out is also remembered
            c.foreign = p.foreign.clone();
            assert!(p == c, "try {i}: read directly and closely\n{v}");
        }
        let errors = validate(&q);
        assert!(errors.is_empty(), "try {i}: {errors:?}\n{v}");
        let (q, mut r) = (online(q.clone()), reload(&q));
        let (a, b) = (project_bytes(&q, None).unwrap(), project_bytes(&r, None).unwrap());
        let at = a.lines().zip(b.lines()).position(|(x, y)| x != y).unwrap_or(0);
        let near = |s: &str| s.lines().skip(at.saturating_sub(12)).take(30).collect::<Vec<_>>().join("\n");
        assert!(a == b, "try {i}:\n{}\n-----\n{}\n{:?}\n{v}", near(&a), near(&b), q.foreign);
        // what was put right is said once
        r.foreign = q.foreign.clone();
        assert!(q == r, "try {i}: equal bytes, different values\n{v}");
    }
    assert!(loaded > tries / 20 && direct > 10, "{loaded} of {tries} loaded, {direct} directly");
}

/// Every field of a project comes back by undo from a state that was put away (core-undo).
#[test]
fn every_field_comes_back_by_undo() {
    let (p, _) = rich();
    let first = p.clone();
    let d = pn_model::Document::new(p);
    d.set_undo_limits(pn_model::UndoLimits { window: 0, packed: 0, block: 1, ..Default::default() });
    for k in 0..3 {
        d.edit("Notes", "", |p| {
            p.notes = format!("{k}");
            Ok(())
        })
        .unwrap();
    }
    let r = d.undo_room();
    assert!(r.window <= 2 && r.files > 0 && r.whole == 0, "{r:?}");
    while d.undo() {}
    assert_eq!(d.position().0, 0);
    let mut back = pn_model::Project::clone(&d.snapshot());
    back.uuid = first.uuid.clone();
    assert!(back == first);
    assert_eq!(pn_model::serialize::project_value(&back).unwrap(), pn_model::serialize::project_value(&first).unwrap());
}
