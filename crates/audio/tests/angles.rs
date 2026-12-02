//! What is heard of a multicam clip (multi-audio): the table of its modes, tone by tone. Each channel that was recorded has a tone of its own.
mod common;
use common::*;
use pn_audio::{Assets, MemAsset, Mixer};
use pn_base::{Id, Time};
use pn_media::AudioAsset;
use pn_model::ChannelFormat::*;
use pn_model::edit::*;
use pn_model::*;
use std::collections::HashMap;
use std::sync::Arc;

const N: usize = SR as usize * 4;
/// What every stream of every recording sounds like.
#[derive(Default)]
struct Streams(HashMap<(Id, u32), Arc<dyn AudioAsset>>);
impl Assets for Streams {
    fn get(&self, m: &MediaItem, s: u32, _: u32) -> Option<Arc<dyn AudioAsset>> {
        self.0.get(&(m.id, s)).cloned()
    }
}
struct Kit {
    p: Project,
    assets: Streams,
    mc: Id,
}
fn media(p: &mut Project, assets: &mut Streams, streams: &[&[f64]]) -> Id {
    let id = p.new_id();
    let dur = Time::from_secs(4.0);
    let audio = streams.iter().map(|c| AudioStream { sample_rate: SR, channels: c.len() as u32, duration: dur, ..Default::default() }).collect();
    let video = vec![VideoStream { rate: pn_base::FrameRate::new(25, 1), duration: dur, width: 320, height: 180, frames: 100, ..Default::default() }];
    p.add_media(MediaItem { id, name: format!("m{id}"), path: format!("/mem/{id}.mov"), info: MediaInfo { duration: dur, audio, video, ..Default::default() }, ..Default::default() });
    for (i, c) in streams.iter().enumerate() {
        let tones: Vec<Vec<f32>> = c.iter().map(|hz| sine(*hz, 0.1, N)).collect();
        let data = (0..N).flat_map(|k| tones.iter().map(move |t| t[k])).collect();
        assets.0.insert((id, i as u32), Arc::new(MemAsset::new(SR, c.len() as u32, data)));
    }
    id
}
/// A: stereo, mono, mono (300 400 | 500 | 600); B: stereo (700 800); C: mono, mono (900 | 1000).
fn kit() -> Kit {
    let mut p = Project { next_id: 1000, ..Default::default() };
    let s = Sequence { id: 1, rate: pn_base::FrameRate::new(25, 1), video: vec![Arc::new(Track { id: 9, ..Default::default() })], ..Default::default() };
    p.add_sequence(s);
    let mut assets = Streams::default();
    let m = [media(&mut p, &mut assets, &[&[300.0, 400.0], &[500.0], &[600.0]]), media(&mut p, &mut assets, &[&[700.0, 800.0]]), media(&mut p, &mut assets, &[&[900.0], &[1000.0]])];
    let list: Vec<Angle> = m.iter().zip(["A", "B", "C"]).map(|(m, n)| Angle { name: n.into(), recordings: vec![Recording { media: *m, at: Time::ZERO, speed: 1.0 }] }).collect();
    let mc = make_multicam_of(&mut p, &list, &MulticamSpec { name: "mc".into(), ..Default::default() }).unwrap();
    Kit { p, assets, mc }
}
impl Kit {
    fn place(&mut self) -> (Id, Vec<Id>) {
        let src = SourceSpec { kind: ClipKind::Multicam, sequence: self.mc, ..Default::default() };
        let x = place(&mut self.p, 1, &src, PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
        (x.video[0], x.audio)
    }
    /// The mode of a clip that is there, as the command sets it.
    fn mode(&mut self, clip: Id, mode: AngleSound, angle: u32) {
        set_angle_sound(&mut self.p, 1, self.mc, &[clip], mode, Some(angle)).unwrap();
        let bad = pn_model::validate::validate(&self.p);
        assert!(bad.is_empty(), "{bad:?}");
    }
    /// Track (from 0), stream, angle of every sound clip.
    fn sounds(&self) -> Vec<(usize, u32, u32)> {
        let s = self.p.seq(1).unwrap();
        s.audio.iter().enumerate().flat_map(|(i, t)| t.clips.iter().map(move |c| (i, c.stream, c.angle))).collect()
    }
    fn heard(&self, from: f64) -> Vec<f32> {
        let p = Arc::new(self.p.clone());
        let s = p.seq(1).unwrap().clone();
        let mut m = Mixer::new(SR);
        let mut out = vec![0.0; SR as usize];
        m.render(&p, &s, (from * SR as f64) as i64, &mut out, &self.assets, &Rig::opts());
        out
    }
    fn bed(&self) -> Vec<f32> {
        let p = Arc::new(self.p.clone());
        let s = p.seq(1).unwrap().clone();
        let mut m = Mixer::new(SR);
        let n = s.main_format.channels();
        let mut out = vec![0.0; SR as usize / 2 * n];
        m.render_bed(&p, &s, 4800, &mut out, &self.assets, &Rig::opts());
        out
    }
    /// Only one track.
    fn solo(&mut self, track: Option<usize>) {
        for (i, t) in self.p.seq_mut(1).unwrap().audio.iter_mut().enumerate() {
            Arc::make_mut(t).muted = track.is_some_and(|x| x != i);
        }
    }
}
/// Gain of a tone (recorded at 0.1) in half a second of one channel.
fn gain(x: &[f32], hz: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let a = 2.0 * std::f64::consts::PI * hz * i as f64 / SR as f64;
        re += *v as f64 * a.cos();
        im += *v as f64 * a.sin();
    }
    2.0 * re.hypot(im) / x.len() as f64 / 0.1
}
const TONES: [f64; 8] = [300.0, 400.0, 500.0, 600.0, 700.0, 800.0, 900.0, 1000.0];
/// Every tone that is heard, with its gain left and right; nothing else is.
#[track_caller]
fn is(x: &[f32], want: &[(f64, f64, f64)], what: &str) {
    let (l, r) = (left(x), right(x));
    for hz in TONES {
        let (wl, wr) = want.iter().filter(|w| w.0 == hz).fold((0.0, 0.0), |a, w| (a.0 + w.1, a.1 + w.2));
        let (gl, gr) = (gain(&l, hz), gain(&r, hz));
        assert!((gl - wl).abs() < 0.01 && (gr - wr).abs() < 0.01, "{what}: {hz} Hz is {gl:.3} {gr:.3} instead of {wl} {wr}");
    }
}
/// The table: what each mode plays of which angle.
#[test]
fn the_tones_of_every_mode() {
    let a = [(300.0, 1.0, 0.0), (400.0, 0.0, 1.0)];
    let b = [(700.0, 1.0, 0.0), (800.0, 0.0, 1.0)];
    // one angle all the time, whichever is seen
    for (angle, want) in [(0u32, &a[..]), (1, &b[..]), (2, &[(900.0, 1.0, 1.0)][..])] {
        let mut k = kit();
        let (v, s) = k.place();
        k.mode(v, AngleSound::Locked, angle);
        switch_angles(&mut k.p, 1, v, &[(Time::from_secs(2.0), 1)], Switch::Picture, true).unwrap();
        for at in [0.5, 2.5] {
            is(&k.heard(at), want, &format!("locked to {angle} at {at} s"));
        }
        assert_eq!(k.sounds().len(), 1, "{s:?}");
    }
    // the angle that is seen
    let mut k = kit();
    let (v, _) = k.place();
    switch_angles(&mut k.p, 1, v, &[(Time::from_secs(2.0), 1)], Switch::Picture, true).unwrap();
    k.mode(v, AngleSound::Follow, 0);
    is(&k.heard(0.5), &a, "follow, A is seen");
    is(&k.heard(2.5), &b, "follow, B is seen");
    // all of them
    let mut k = kit();
    let (v, _) = k.place();
    k.mode(v, AngleSound::Mix, 0);
    let all: Vec<_> = a.iter().chain(&b).copied().chain([(900.0, 1.0, 1.0)]).collect();
    is(&k.heard(0.5), &all, "mix");
    // each recorded track on a track of its own
    let mut k = kit();
    let (v, _) = k.place();
    k.mode(v, AngleSound::Tracks, 0);
    assert_eq!(k.sounds(), [(0, 0, 0), (1, 1, 0), (2, 2, 0)]);
    for (track, want) in [(0, &a[..]), (1, &[(500.0, 1.0, 1.0)]), (2, &[(600.0, 1.0, 1.0)])] {
        k.solo(Some(track));
        is(&k.heard(0.5), want, &format!("tracks, the one on A{}", track + 1));
    }
    k.solo(None);
    is(&k.heard(0.5), &[a[0], a[1], (500.0, 1.0, 1.0), (600.0, 1.0, 1.0)], "tracks, together");
    // an angle with fewer: one clip, one with two: two; the clips that are not needed are gone
    k.mode(v, AngleSound::Tracks, 2);
    assert_eq!(k.sounds(), [(0, 0, 2), (1, 1, 2)]);
    is(&k.heard(0.5), &[(900.0, 1.0, 1.0), (1000.0, 1.0, 1.0)], "tracks of C");
    k.mode(v, AngleSound::Tracks, 1);
    assert_eq!(k.sounds(), [(0, 0, 1)]);
    k.mode(v, AngleSound::Tracks, 0);
    k.mode(v, AngleSound::Locked, 0);
    assert_eq!(k.sounds(), [(0, 0, 0)]);
    is(&k.heard(0.5), &a, "locked again");
}
/// An angle of two recordings of which the second one has fewer tracks: while it runs a further track is silent, and nothing is heard twice; all channels of it are its own.
#[test]
fn a_recording_with_fewer_tracks_is_not_heard_twice() {
    let mut p = Project { next_id: 1000, ..Default::default() };
    p.add_sequence(Sequence { id: 1, rate: pn_base::FrameRate::new(25, 1), video: vec![Arc::new(Track { id: 9, ..Default::default() })], ..Default::default() });
    let mut assets = Streams::default();
    let m = [media(&mut p, &mut assets, &[&[300.0, 400.0], &[500.0], &[600.0]]), media(&mut p, &mut assets, &[&[700.0, 800.0]])];
    let one = |k: usize, at: f64| Recording { media: m[k], at: Time::from_secs(at), speed: 1.0 };
    let list = vec![Angle { name: "A".into(), recordings: vec![one(0, 0.0), one(1, 4.0)] }];
    let mc = make_multicam_of(&mut p, &list, &MulticamSpec { name: "mc".into(), ..Default::default() }).unwrap();
    let mut k = Kit { p, assets, mc };
    let (v, _) = k.place();
    k.mode(v, AngleSound::Tracks, 0);
    assert_eq!(k.sounds(), [(0, 0, 0), (1, 1, 0), (2, 2, 0)]);
    is(&k.heard(0.5), &[(300.0, 1.0, 0.0), (400.0, 0.0, 1.0), (500.0, 1.0, 1.0), (600.0, 1.0, 1.0)], "the first recording");
    is(&k.heard(5.0), &[(700.0, 1.0, 0.0), (800.0, 0.0, 1.0)], "the second one, together");
    for track in [1, 2] {
        k.solo(Some(track));
        is(&k.heard(5.0), &[], &format!("the second one on A{}", track + 1));
    }
    k.solo(None);
    k.mode(v, AngleSound::Adaptive, 0);
    is(&k.heard(5.0), &[(700.0, 1.0, 0.0), (800.0, 0.0, 1.0)], "all channels of the second one");
}
/// All channels of an angle as those of one sound: on a track of every format what a file with as many channels does there; on one that keeps its channels
/// each is by itself.
#[test]
fn adaptive_has_every_channel() {
    let tones = [300.0, 400.0, 500.0, 600.0];
    for f in [Stereo, Mono, Adaptive, Surround51, Surround71] {
        let mut k = kit();
        let (v, _) = k.place();
        k.mode(v, AngleSound::Adaptive, 0);
        assert_eq!(k.sounds(), [(0, ALL_STREAMS, 0)]);
        Arc::make_mut(&mut k.p.seq_mut(1).unwrap().audio[0]).feed.format = f;
        let m = pn_audio::formats::matrix(4, f);
        let want: Vec<(f64, f64, f64)> = tones.iter().zip(&m).map(|(hz, g)| (*hz, g[0] as f64, g[1] as f64)).collect();
        assert!(f == Surround51 || f == Surround71 || want.iter().all(|w| w.1 + w.2 > 0.1), "{f:?}: no channel is lost");
        is(&k.heard(0.5), &want, &format!("adaptive on {f:?}"));
        // the stereo angle is itself
        k.mode(v, AngleSound::Adaptive, 1);
        if f != Mono {
            is(&k.heard(0.5), &[(700.0, 1.0, 0.0), (800.0, 0.0, 1.0)], &format!("adaptive, two channels on {f:?}"));
        }
    }
    let mut k = kit();
    let (v, _) = k.place();
    k.mode(v, AngleSound::Adaptive, 0);
    let s = k.p.seq_mut(1).unwrap();
    s.main_format = Surround71;
    Arc::make_mut(&mut s.audio[0]).feed.format = Surround71;
    let x = k.bed();
    for (c, hz) in [(0usize, 300.0), (1, 400.0), (2, 500.0), (3, 600.0)] {
        let one: Vec<f32> = x.iter().skip(c).step_by(8).copied().collect();
        for t in TONES {
            assert!((gain(&one, t) - if t == hz { 1.0 } else { 0.0 }).abs() < 0.01, "channel {}: {t} Hz is {:.3}", c + 1, gain(&one, t));
        }
    }
}
/// What is placed has the sounds of its mode at once; a reversed clip and one at half speed play them too.
#[test]
fn placed_and_retimed() {
    let mut k = kit();
    let s = k.p.seq_mut(k.mc).unwrap();
    (s.angle_sound, s.sound_angle) = (AngleSound::Tracks, 0);
    let (v, a) = k.place();
    assert_eq!((a.len(), k.sounds()), (3, vec![(0, 0, 0), (1, 1, 0), (2, 2, 0)]));
    let link = k.p.seq(1).unwrap().clip(v).unwrap().link;
    assert!(link != 0 && a.iter().all(|c| k.p.seq(1).unwrap().clip(*c).unwrap().link == link), "linked with the picture");
    for (reverse, speed) in [(true, 1.0), (false, 0.5)] {
        for id in &a {
            let c = k.p.clip_mut(1, *id).unwrap();
            (c.reverse, c.speed, c.preserve_pitch) = (reverse, speed, true);
        }
        k.solo(Some(1));
        let x = k.heard(0.5);
        let g = gain(&left(&x), 500.0);
        assert!((g - 1.0).abs() < 0.05, "reversed {reverse}, at {speed}: {g}");
        assert!(gain(&left(&x), 600.0) < 0.02 && gain(&left(&x), 300.0) < 0.02);
    }
    let mut k = kit();
    let s = k.p.seq_mut(k.mc).unwrap();
    (s.angle_sound, s.sound_angle) = (AngleSound::Adaptive, 0);
    assert_eq!((k.place().1.len(), k.sounds()), (1, vec![(0, ALL_STREAMS, 0)]));
}
/// Flattened, the recordings sound as the multicam clip did: each on its track; what one clip cannot play is refused.
#[test]
fn flattened_it_sounds_the_same() {
    for angle in [0, 2] {
        let mut k = kit();
        let (v, _) = k.place();
        k.mode(v, AngleSound::Tracks, angle);
        let before: Vec<Vec<f32>> = (0..3)
            .map(|t| {
                k.solo(Some(t));
                k.heard(0.5)
            })
            .collect();
        let a = k.p.seq(1).unwrap().audio.iter().flat_map(|t| t.clips.iter().map(|c| c.id)).collect::<Vec<_>>();
        flatten(&mut k.p, 1, &a).unwrap();
        let s = k.p.seq(1).unwrap();
        assert!(s.audio.iter().flat_map(|t| &t.clips).all(|c| c.kind == ClipKind::Media));
        assert!(pn_model::validate::validate(&k.p).is_empty());
        for (t, x) in before.iter().enumerate() {
            k.solo(Some(t));
            assert!(k.heard(0.5).iter().zip(x).all(|(a, b)| (a - b).abs() < 1e-4), "angle {angle}, A{}", t + 1);
        }
    }
    let mut k = kit();
    let (v, a) = k.place();
    k.mode(v, AngleSound::Adaptive, 0);
    let was = k.p.clone();
    let e = flatten(&mut k.p, 1, &a).unwrap_err().to_string();
    assert!(e.contains("plays every track of") && k.p == was, "{e}");
    // one track is all of them
    k.mode(v, AngleSound::Adaptive, 1);
    let x = k.heard(0.5);
    flatten(&mut k.p, 1, &a).unwrap();
    assert!(k.heard(0.5).iter().zip(&x).all(|(a, b)| (a - b).abs() < 1e-4));
}
/// A recording that comes to have other tracks is heard with them at once, though nothing on its timelines changed.
#[test]
fn another_recording_is_heard_with_its_tracks() {
    let mut k = kit();
    let (v, _) = k.place();
    k.mode(v, AngleSound::Tracks, 0);
    k.solo(Some(1));
    let p = Arc::new(k.p.clone());
    let mut m = Mixer::new(SR);
    let mut out = vec![0.0; SR as usize / 2];
    m.render(&p, &p.seq(1).unwrap().clone(), 0, &mut out, &k.assets, &Rig::opts());
    assert!((gain(&left(&out), 500.0) - 1.0).abs() < 0.05);
    // its second track is none that is heard by itself: the second one is the third
    let mut q = k.p.clone();
    let id = q.media.values().find(|m| m.info.audio.len() == 3).unwrap().id;
    Arc::make_mut(q.media.get_mut(&id).unwrap()).info.audio[1].layout = "ambisonic".into();
    let q = Arc::new(q);
    assert!(Arc::ptr_eq(q.seq(k.mc).unwrap(), p.seq(k.mc).unwrap()));
    m.render(&q, &q.seq(1).unwrap().clone(), SR as i64 / 4, &mut out, &k.assets, &Rig::opts());
    m.render(&q, &q.seq(1).unwrap().clone(), SR as i64 / 2, &mut out, &k.assets, &Rig::opts());
    let x = left(&out);
    assert!((gain(&x, 600.0) - 1.0).abs() < 0.05 && gain(&x, 500.0) < 0.05, "{} {}", gain(&x, 600.0), gain(&x, 500.0));
}
