//! Synthetic projects: large, deep, graded. Deterministic, no media files needed.
use crate::stats::Rng;
use pn_base::*;
use pn_model::schemas;
use pn_model::*;
use std::sync::Arc;

pub const R60: FrameRate = FrameRate::new(60, 1);

/// How much a node does.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Nodes {
    /// Balance, lift/gain, contrast, saturation.
    Light,
    /// Light plus a luma curve, a hue curve, an HDR zone; every second node also a qualifier and a window.
    Rich,
}
impl Nodes {
    pub fn name(self) -> &'static str {
        if self == Nodes::Light { "light" } else { "rich" }
    }
}
/// A serial grade of `n` nodes.
pub fn grade(p: &mut Project, n: usize, kind: Nodes, lut: &str) -> Grade {
    let s = schemas::node();
    let mut g = Grade::default();
    let mut last = 0;
    for k in 0..n {
        let mut x = Node { id: p.new_id(), inputs: vec![last], ..Default::default() };
        let mut set = |id: &str, v: [f32; 4]| x.params.set(s, id, v, None).expect("node parameter");
        set("exposure", [0.3, 0., 0., 0.]);
        set("gain", [1.05, 1.0, 0.95, 1.0]);
        set("lift", [0.0, 0.0, 0.01, 0.0]);
        set("saturation", [1.1, 0., 0., 0.]);
        set("contrast", [1.08, 0., 0., 0.]);
        if kind == Nodes::Rich {
            set("hdr_light", [0.1, 0.0, -0.4, 1.0]);
            if k % 2 == 1 {
                set("qual_on", [1.0, 0., 0., 0.]);
                set("qual_hue", [0.1, 0.2, 0.05, 0.0]);
                x.windows.push(Window { id: p.new_id(), ..Default::default() });
            }
            x.curves.y = vec![[0.0, 0.0], [0.3, 0.27], [0.6, 0.64], [1.0, 1.0]];
            x.curves.hue_sat = vec![[0.1, 0.6], [0.5, 0.45], [0.8, 0.55]];
        }
        if k + 1 == n && !lut.is_empty() {
            x.lut = lut.into();
        }
        last = x.id;
        g.nodes.push(x);
    }
    g.output = last;
    g
}
/// A camera clip of `w`×`h` in S-Log3, 60 fps, 600 frames.
pub fn media(p: &mut Project, path: &str, w: u32, h: u32, space: &str) -> Id {
    let v = VideoStream {
        width: w,
        height: h,
        coded_w: w,
        coded_h: h,
        rate: R60,
        frames: 600,
        duration: Time::SECOND * 10,
        bit_depth: 10,
        chroma: 420,
        par: 1.0,
        codec: "hevc".into(),
        ..Default::default()
    };
    let info = MediaInfo { video: vec![v], duration: Time::SECOND * 10, color_space: space.into(), range_hint: -1, ..Default::default() };
    p.add_media(MediaItem { name: file_name(path).into(), path: path.into(), info, ..Default::default() })
}
/// What one layer of a small timeline carries.
#[derive(Clone)]
pub struct LayerSpec {
    pub nodes: usize,
    pub kind: Nodes,
    pub lut: String,
    /// Scaled down and moved, as a picture in picture.
    pub pip: bool,
    pub space: &'static str,
}
impl Default for LayerSpec {
    fn default() -> LayerSpec {
        LayerSpec { nodes: 0, kind: Nodes::Light, lut: String::new(), pip: false, space: "slog3-sgamut3cine" }
    }
}
/// One timeline of `w`×`h` with stacked clips of one second. `edit` may change each clip.
pub fn layers(w: u32, h: u32, specs: &[LayerSpec], edit: impl Fn(&mut Project, usize, &mut Clip)) -> (ProjectRef, SequenceRef) {
    let mut p = Project::default();
    let mut tracks = vec![];
    for (i, l) in specs.iter().enumerate() {
        let m = media(&mut p, &format!("/synthetic/{i}.mov"), w, h, l.space);
        let mut c = Clip { id: p.new_id(), media: m, dur: Time::SECOND, ..Default::default() };
        if l.pip {
            let s = schemas::clip_video();
            c.video.set(s, "zoom", [0.4, 0.4, 0., 0.], None).expect("zoom");
            c.video.set(s, "position", [i as f32 * 0.04 * w as f32, 0.03 * h as f32, 0., 0.], None).expect("position");
        }
        if l.nodes > 0 {
            c.grade = Some(Arc::new(grade(&mut p, l.nodes, l.kind, &l.lut)));
        }
        edit(&mut p, i, &mut c);
        let id = p.new_id();
        tracks.push(Arc::new(Track { id, clips: vec![Arc::new(c)], ..Default::default() }));
    }
    let id = p.add_sequence(Sequence { width: w, height: h, rate: R60, video: tracks, ..Default::default() });
    let p = Arc::new(p);
    let s = p.seq(id).expect("sequence").clone();
    (p, s)
}

/// A working project: `clips` clips on 8 video and 8 audio tracks, linked in pairs, 200 media, varied parameters, keyframes, grades,
/// transitions and markers, with the proportions of an edited documentary.
pub fn project(clips: usize) -> Project {
    let mut p = Project { name: format!("Bench {clips}"), uuid: "0123456789abcdef0123456789abcdef".into(), ..Default::default() };
    let mut r = Rng::new(7);
    let medias: Vec<Id> = (0..200)
        .map(|i| {
            let id = media(
                &mut p,
                &format!("/Volumes/Shoot/Day {}/A{:03}_C{:03}_0427.MOV", i / 40 + 1, i / 10, i % 10),
                3840,
                2160,
                "slog3-sgamut3cine",
            );
            let m = p.media_mut(id).expect("media");
            for (k, v) in [
                ("camera.make", "Sony"),
                ("camera.model", "ILCE-7RM5"),
                ("lens", "FE 24-70mm F2.8 GM II"),
                ("iso", "800"),
                ("date", "2026-11-24T10:11:12+08:00"),
            ] {
                m.info.meta.insert(k.into(), v.into());
            }
            m.info.color_reason = "Sony NRTM CaptureGammaEquation=s-log3-cine".into();
            m.info.audio.push(AudioStream {
                track: 2,
                codec: "pcm".into(),
                sample_rate: 48000,
                channels: 2,
                bit_depth: 24,
                duration: Time::SECOND * 10,
                ..Default::default()
            });
            id
        })
        .collect();
    // not to be copied: clips share these grades with their node ids, which are unique in a sound project (opening gives new ones)
    let looks: Vec<Arc<Grade>> =
        (0..24).map(|i| Arc::new(grade(&mut p, 1 + i % 4, if i % 3 == 0 { Nodes::Rich } else { Nodes::Light }, ""))).collect();
    const PAIRS: usize = 8;
    let (vs, aus) = (schemas::clip_video(), schemas::clip_audio());
    let (mut video, mut audio): (Vec<Track>, Vec<Track>) = (vec![], vec![]);
    for i in 0..PAIRS {
        let id = p.new_id();
        video.push(Track { id, name: format!("V{}", i + 1), ..Default::default() });
        let id = p.new_id();
        audio.push(Track { id, kind: TrackKind::Audio, name: format!("A{}", i + 1), ..Default::default() });
    }
    let mut at = [Time::ZERO; PAIRS];
    for k in 0..clips / 2 {
        let t = k % PAIRS;
        let frames = 30 + r.below(240) as i64;
        let dur = R60.from_frame(frames);
        let link = p.new_id();
        let m = medias[r.below(medias.len() as u64) as usize];
        let mut v = Clip {
            id: p.new_id(),
            link,
            media: m,
            name: format!("A{k:05}"),
            start: at[t],
            dur,
            src_in: R60.from_frame(r.below(200) as i64),
            ..Default::default()
        };
        if k % 3 == 0 {
            v.video.set(vs, "zoom", [1.0 + r.f64() as f32 * 0.2, 1.0, 0., 0.], None).expect("zoom");
        }
        if k % 7 == 0 {
            for j in 0..4 {
                v.video
                    .add_key(vs, "position", Keyframe::vec(R60.from_frame(j * 12), [j as f32 * 20.0, -(j as f32) * 5.0, 0., 0.]))
                    .expect("key");
            }
            v.video.add_key(vs, "opacity", Keyframe::new(Time::ZERO, 0.0).with(Interp::Bezier)).expect("key");
            v.video.add_key(vs, "opacity", Keyframe::new(R60.from_frame(20), 100.0)).expect("key");
        }
        if k % 2 == 0 {
            v.grade = Some(looks[r.below(looks.len() as u64) as usize].clone());
        }
        if k % 11 == 0 && at[t] > Time::ZERO {
            v.head = Some(Transition { dur: R60.from_frame(20), ..Default::default() });
        }
        if k % 29 == 0 {
            v.markers.push(Marker { id: p.new_id(), t: R60.from_frame(5), name: "check focus".into(), ..Default::default() });
        }
        let mut a = Clip {
            id: p.new_id(),
            link,
            media: m,
            name: v.name.clone(),
            start: v.start,
            dur,
            src_in: v.src_in,
            fade_in: R60.from_frame(2),
            fade_out: R60.from_frame(2),
            ..Default::default()
        };
        if k % 4 == 0 {
            a.audio.set_f(aus, "volume", -3.0 - r.f64() as f32 * 6.0).expect("volume");
        }
        at[t] = at[t] + dur + if k % 5 == 0 { R60.from_frame(6) } else { Time::ZERO };
        video[t].clips.push(Arc::new(v));
        audio[t].clips.push(Arc::new(a));
    }
    let mut s = Sequence {
        name: "Cut 1".into(),
        rate: R60,
        video: video.into_iter().map(Arc::new).collect(),
        audio: audio.into_iter().map(Arc::new).collect(),
        ..Default::default()
    };
    for i in 0..60 {
        s.markers.push(Marker { id: p.new_id(), t: R60.from_frame(i * 600), name: format!("Scene {i}"), ..Default::default() });
    }
    p.add_sequence(s);
    p
}
/// Ids of the main sequence and of a clip in the middle of its first track.
pub fn middle(p: &Project) -> (Id, Id) {
    let s = p.active().expect("active sequence");
    let t = &s.video[0];
    (s.id, t.clips[t.clips.len() / 2].id)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projects_are_valid_and_deterministic() {
        let (a, b) = (project(1000), project(1000));
        assert_eq!(a, b);
        let s = a.active().unwrap();
        assert_eq!(s.tracks().map(|t| t.clips.len()).sum::<usize>(), 1000);
        assert!(pn_model::validate::validate(&a).is_empty(), "{:?}", pn_model::validate::validate(&a));
        for t in s.tracks() {
            assert!(t.clips.windows(2).all(|w| w[0].end() <= w[1].start));
        }
        let (p, q) = layers(3840, 2160, &vec![LayerSpec { nodes: 4, kind: Nodes::Rich, ..Default::default() }; 3], |_, _, _| {});
        assert_eq!((p.media.len(), q.video.len()), (3, 3));
    }
}
