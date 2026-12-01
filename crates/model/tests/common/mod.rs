//! Shared fixtures: footage, timelines and a one-line-per-track picture of a timeline.
#![allow(dead_code)]
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;

pub const RATES: [FrameRate; 6] = [
    FrameRate::new(24000, 1001),
    FrameRate::new(24, 1),
    FrameRate::new(25, 1),
    FrameRate::new(30000, 1001),
    FrameRate::new(60000, 1001),
    FrameRate::new(60, 1),
];
pub const R24: FrameRate = FrameRate::new(24, 1);

/// Footage with `frames` frames and `audio` mono streams.
pub fn footage(p: &mut Project, rate: FrameRate, frames: i64, audio: usize) -> Id {
    let duration = rate.from_frame(frames);
    let video = vec![VideoStream { codec: "h264".into(), width: 1920, height: 1080, rate, frames, duration, ..Default::default() }];
    let audio = (0..audio)
        .map(|i| AudioStream { track: i as u32 + 1, codec: "aac".into(), sample_rate: 48000, channels: 1, duration, ..Default::default() })
        .collect();
    let info = MediaInfo { duration, video, audio, ..Default::default() };
    let name = format!("clip{}.mov", p.media.len() + 1);
    p.add_media(MediaItem { path: format!("/m/{name}"), name, info, ..Default::default() })
}
pub fn song(p: &mut Project, secs: f64) -> Id {
    let duration = Time::from_secs(secs);
    let info = MediaInfo {
        duration,
        audio: vec![AudioStream { codec: "aac".into(), sample_rate: 48000, channels: 2, duration, ..Default::default() }],
        ..Default::default()
    };
    p.add_media(MediaItem { name: "song.wav".into(), path: "/m/song.wav".into(), info, ..Default::default() })
}
pub fn still(p: &mut Project) -> Id {
    let info = MediaInfo {
        video: vec![VideoStream { codec: "image".into(), width: 4000, height: 3000, frames: 1, ..Default::default() }],
        ..Default::default()
    };
    p.add_media(MediaItem { name: "photo.jpg".into(), path: "/m/photo.jpg".into(), info, ..Default::default() })
}
pub fn media(id: Id) -> SourceSpec {
    SourceSpec { media: id, ..Default::default() }
}
pub fn range(id: Id, rate: FrameRate, a: i64, b: i64) -> SourceSpec {
    SourceSpec { media: id, src_in: Some(rate.from_frame(a)), src_out: Some(rate.from_frame(b)), ..Default::default() }
}

/// A project with one timeline (2 video, 2 audio tracks) at `rate` and one A/V media of 1000 frames at the same rate.
pub struct Rig {
    pub p: Project,
    pub s: Id,
    pub m: Id,
    pub r: FrameRate,
}
impl Rig {
    pub fn new(r: FrameRate) -> Rig {
        Rig::counting_from(r, 1)
    }
    pub fn counting_from(r: FrameRate, first: Id) -> Rig {
        let mut p = Project { next_id: first, ..Default::default() };
        let m = footage(&mut p, r, 1000, 1);
        let s = new_sequence(&mut p, "T", r, 1920, 1080, 2, 2).unwrap();
        Rig { p, s, m, r }
    }
    pub fn f(&self, n: i64) -> Time {
        self.r.from_frame(n)
    }
    pub fn seq(&self) -> &Sequence {
        &self.p.sequences[&self.s]
    }
    pub fn track(&self, label: &str) -> &TrackRef {
        self.seq().tracks().find(|t| self.seq().track_label(t.id) == label).unwrap()
    }
    pub fn tid(&self, label: &str) -> Id {
        self.track(label).id
    }
    pub fn tm(&mut self, label: &str) -> &mut Track {
        let id = self.tid(label);
        self.p.track_mut(self.s, id).unwrap()
    }
    pub fn c(&self, id: Id) -> &ClipRef {
        self.seq().clip(id).unwrap()
    }
    /// Overwrites source frames [a, b) at timeline frame `at` on V1 + A1.
    pub fn put(&mut self, at: i64, a: i64, b: i64) -> (Id, Id) {
        self.put_on(at, a, b, "V1", "A1")
    }
    pub fn put_on(&mut self, at: i64, a: i64, b: i64, v: &str, au: &str) -> (Id, Id) {
        let (v, au, src, t) = (self.tid(v), self.tid(au), range(self.m, self.r, a, b), self.f(at));
        let x = place(&mut self.p, self.s, &src, PlaceMode::Overwrite, t, Some(v), Some(au), None).unwrap();
        (x.video[0], x.audio[0])
    }
    /// Video only.
    pub fn put_v(&mut self, at: i64, a: i64, b: i64, v: &str) -> Id {
        let (v, src, t) = (self.tid(v), SourceSpec { want_audio: false, ..range(self.m, self.r, a, b) }, self.f(at));
        place(&mut self.p, self.s, &src, PlaceMode::Overwrite, t, Some(v), None, None).unwrap().video[0]
    }
    /// Audio only.
    pub fn put_a(&mut self, at: i64, a: i64, b: i64, au: &str) -> Id {
        let (au, src, t) = (self.tid(au), SourceSpec { want_video: false, ..range(self.m, self.r, a, b) }, self.f(at));
        place(&mut self.p, self.s, &src, PlaceMode::Overwrite, t, None, Some(au), None).unwrap().audio[0]
    }
    /// "V1 0-100@0 100-150@20 | A1 ...": frames on the timeline @ first source frame shown (r = reversed, xN = speed, f = frozen).
    pub fn show(&self) -> String {
        show(&self.p, self.s)
    }
    #[track_caller]
    pub fn ok(&self) {
        let e = pn_model::validate::validate(&self.p);
        assert!(e.is_empty(), "{e:?}\n{}", self.show());
    }
    #[track_caller]
    pub fn is(&self, want: &str) {
        self.ok();
        assert_eq!(self.show(), want);
    }
}
pub fn show(p: &Project, seq: Id) -> String {
    let s = &p.sequences[&seq];
    let mut out = vec![];
    for t in s.tracks().filter(|t| !t.clips.is_empty()) {
        let mut l = s.track_label(t.id);
        for c in &t.clips {
            l += &format!(" {}-{}", s.rate.to_frame(c.start), s.rate.to_frame(c.end()));
            let rate = p.media.get(&c.media).and_then(|m| m.info.video.first()).map(|v| v.rate).unwrap_or(s.rate);
            if c.has_source() {
                l += &format!("@{}", rate.to_frame(c.source_time(c.start)))
            }
            if c.freeze {
                l += "f"
            }
            if c.reverse {
                l += "r"
            }
            if c.speed != 1.0 {
                l += &format!("x{}", c.speed)
            }
        }
        out.push(l);
    }
    out.join(" | ")
}
