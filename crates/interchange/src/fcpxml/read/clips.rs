//! What one story element puts on the timeline.
use super::*;

impl<'x> Reader<'_, 'x, '_> {
    pub(super) fn adjust_picture(&mut self, e: &Element, c: &mut Clip, size: Option<(u32, u32)>, start: Time, story: &Story) {
        let at = format!("'{}'", c.name);
        // the scaling mode decides what percentages of the picture mean
        let mode = match e.child("adjust-conform").and_then(|x| x.get("type")) {
            Some("fill") => 1,
            Some("none") => 3,
            _ => 0,
        };
        let sizes = Sizes::new(story.size, size, mode);
        let local = Local { start, origin: c.key_origin, frame: story.rate.frame_dur() };
        for x in e.elements().filter(|x| x.name.starts_with("adjust-")) {
            let audio = [
                "adjust-volume",
                "adjust-panner",
                "adjust-loudness",
                "adjust-noiseReduction",
                "adjust-humReduction",
                "adjust-EQ",
                "adjust-matchEQ",
                "adjust-voiceIsolation",
            ]
            .contains(&x.name.as_str());
            if !audio && !adjust::read_video(x, c, &sizes, local, &at, &mut self.imp.notes) && !disabled(x) {
                self.imp.notes.dropped(&format!("<{}>", x.name), &at);
            }
        }
    }
    pub(super) fn adjust_sound(&mut self, e: &Element, c: &mut Clip, start: Time, story: &Story) {
        let at = format!("'{}'", c.name);
        let local = Local { start, origin: c.key_origin, frame: story.rate.frame_dur() };
        for x in e.elements() {
            let known = match x.name.as_str() {
                "adjust-volume" | "adjust-panner" => adjust::read_audio(x, c, local, &at, &mut self.imp.notes),
                "adjust-loudness"
                | "adjust-noiseReduction"
                | "adjust-humReduction"
                | "adjust-EQ"
                | "adjust-matchEQ"
                | "adjust-voiceIsolation" => false,
                "mute" => false,
                _ => true,
            };
            if !known {
                self.imp.notes.dropped(&format!("<{}>", x.name), &at);
            }
        }
    }
    pub(super) fn base_clip(&self, e: &Element, fallback: &str, t0: Time, dur: Time) -> Clip {
        Clip { name: e.get("name").unwrap_or(fallback).into(), enabled: !disabled(e), start: t0, dur, ..Default::default() }
    }

    /// `asset-clip`, or a `video` or `audio` component.
    pub(super) fn media_clip(&mut self, e: &'x Element, a: &Asset, t0: Time, start: Time, dur: Time, lane: i64, story: &mut Story) -> Own {
        let map = self.mapping(e, story.rate, a.format.rate);
        self.media_places(e, a, &map, t0, start, dur, lane, story)
    }
    pub(super) fn media_places(
        &mut self,
        e: &'x Element,
        a: &Asset,
        map: &Mapping,
        t0: Time,
        start: Time,
        dur: Time,
        lane: i64,
        story: &mut Story,
    ) -> Own {
        let mut own = Own::default();
        let enable = e.get("srcEnable").unwrap_or("all");
        let component = e.name.as_str();
        let picture = a.video && component != "audio" && enable != "audio";
        let sound = !a.streams.is_empty() && component != "video" && enable != "video";
        let link = self.next_link();
        let mut base = self.base_clip(e, &a.source.name, t0, dur);
        base.link = link;
        if picture {
            let mut c = base.clone();
            c.stream = e.get("srcID").and_then(parse_i64).filter(|_| component == "video").map_or(0, |i| i.clamp(1, 64) as u32 - 1);
            if a.still {
                c.retime = map.mode
            } else {
                self.place_source(&mut c, map, start, a.start, a.format.rate)
            }
            self.adjust_picture(e, &mut c, a.format.size, start, story);
            self.attach(&mut c, a, false);
            own.places.push(self.push(story, Kind::Picture, lane, "", c, enable == "video"));
        }
        if sound {
            // a J or L cut: the sound has times of its own
            let s0 = time(e, "audioStart").unwrap_or(start);
            let d0 = time(e, "audioDuration").filter(|d| d.0 > 0).unwrap_or(dur);
            let at = t0 + (s0 - start);
            let components: Vec<&Element> =
                e.all("audio-channel-source").filter(|s| !disabled(s) && s.get("active").and_then(parse_bool) != Some(false)).collect();
            let muted = components.is_empty() && e.child("audio-channel-source").is_some();
            let role = e.get("audioRole").or(e.get("role")).unwrap_or("");
            let whole = components.is_empty() && !muted;
            let mut list: Vec<(Option<&Element>, u32, u8, String)> = vec![];
            for s in &components {
                for (stream, mode) in channel_choice(s.get("srcCh").unwrap_or(""), &a.streams) {
                    list.push((Some(s), stream, mode, s.get("role").unwrap_or(role).into()));
                }
            }
            if whole && component == "audio" && e.get("srcCh").is_some() {
                list.extend(
                    channel_choice(e.get("srcCh").unwrap_or(""), &a.streams).into_iter().map(|(s, m)| (None, s, m, role.to_string())),
                );
            } else if whole {
                let one = e.get("srcID").and_then(parse_i64).filter(|_| component == "audio").map(|i| i.clamp(1, 64) as u32 - 1);
                list.extend((0..a.streams.len() as u32).filter(|s| one.is_none_or(|o| o == *s)).map(|s| (None, s, 0, role.to_string())));
            }
            for (source, stream, mode, role) in list {
                let mut c = Clip { start: at, dur: d0, stream, channel_mode: mode, ..base.clone() };
                self.place_source(&mut c, map, s0, a.start, a.format.rate);
                self.adjust_sound(e, &mut c, s0, story);
                if let Some(s) = source {
                    self.adjust_sound(s, &mut c, s0, story);
                }
                self.attach(&mut c, a, true);
                own.places.push(self.push(story, Kind::Sound, lane, &role, c, enable == "audio"));
            }
        }
        if !picture && !sound {
            self.imp.notes.dropped("a clip without picture and sound", &base.name);
        }
        own
    }
    pub(super) fn attach(&mut self, c: &mut Clip, a: &Asset, audio: bool) {
        let mut s = a.source.clone();
        if audio {
            s.audio_streams = s.audio_streams.max(c.stream + 1);
        } else {
            s.video_streams = s.video_streams.max(c.stream + 1);
        }
        let points = c.remap.iter().map(|r| r.src);
        let (x, y) = if c.remap.len() > 1 {
            (points.clone().min().unwrap_or_default(), points.max().unwrap_or_default())
        } else {
            (c.src_in, c.src_in + c.source_span())
        };
        s.uses(x.max(Time::ZERO), y.max(Time::ZERO));
        c.media = self.imp.source(s);
    }
    pub(super) fn mapping(&mut self, e: &Element, seq: FrameRate, media: Option<FrameRate>) -> Mapping {
        let mode = |s: Option<&str>| match s {
            Some("frame-blending") => RetimeMode::Blend,
            Some(s) if s.starts_with("optical-flow") => RetimeMode::OpticalFlow,
            _ => RetimeMode::Nearest,
        };
        let mut m = Mapping { points: vec![], smooth: false, conform: 1.0, mode: RetimeMode::Nearest, pitch: true };
        if let Some(c) = e.child("conform-rate") {
            m.mode = mode(c.get("frameSampling"));
            let stated = c.get("srcFrameRate").and_then(|r| CONFORM.iter().find(|x| x.0 == r)).map(|x| x.1);
            if c.get("scaleEnabled").and_then(parse_bool) != Some(false) {
                m.conform = stated.or(media).map_or(1.0, |r| conform_ratio(r, seq));
            }
        }
        if let Some(t) = e.child("timeMap") {
            m.mode = mode(t.get("frameSampling"));
            m.pitch = t.get("preservesPitch").and_then(parse_bool) != Some(false);
            let mut points: Vec<(Time, Time)> = t.all("timept").filter_map(|p| Some((time(p, "time")?, time(p, "value")?))).collect();
            points.sort_by_key(|p| p.0);
            points.dedup_by_key(|p| p.0);
            m.smooth = points.len() > 2 && t.all("timept").any(|p| p.get("interp") != Some("linear"));
            if points.len() > 1 {
                m.points = points;
            }
        }
        m
    }
    /// Source, speed and ramp of a clip whose first frame is at element time `start`; `origin` is the element time of the first source frame.
    pub(super) fn place_source(&mut self, c: &mut Clip, m: &Mapping, start: Time, origin: Time, rate: Option<FrameRate>) {
        (c.retime, c.preserve_pitch) = (m.mode, m.pitch);
        if m.points.is_empty() {
            c.speed = m.conform;
            let s = start.mul_f64(m.conform);
            c.src_in = if s >= origin {
                s - origin
            } else {
                self.imp.notes.assumed("a start before the asset begins counts from its first frame", &c.name);
                s
            };
            return;
        }
        let src = |v: Time| v.mul_f64(m.conform) - origin;
        let (first, last) = (m.points[0], m.points[m.points.len() - 1]);
        if m.points.iter().all(|p| p.1 == first.1) {
            (c.freeze, c.src_in) = (true, src(first.1).max(Time::ZERO));
            return;
        }
        let (dt, dv) = (last.0 - first.0, last.1 - first.1);
        let line = |t: Time| scale(t - first.0, dv, dt).map(|v| first.1 + v);
        if m.points.iter().all(|p| line(p.0).is_some_and(|v| (v - p.1).abs().0 <= 4)) {
            c.speed = time_ratio(dv.abs(), dt) * m.conform;
            c.reverse = dv.0 < 0;
            let Some(at) = line(start).filter(|_| SPEEDS.contains(&c.speed)) else {
                self.imp.notes.repaired("a speed that is out of range: played at normal speed", &c.name);
                (c.speed, c.reverse, c.src_in) = (1.0, false, src(first.1).max(Time::ZERO));
                return;
            };
            let low = if c.reverse { src(at) - c.source_span() } else { src(at) };
            // rational times lose a fraction of a frame's billionth: back to the frame
            let near = rate.into_iter().map(|r| r.snap(low)).find(|s| (*s - low).abs().0 <= 8);
            c.src_in = near.unwrap_or(low);
            return;
        }
        if m.smooth {
            self.imp.notes.approximated("smoothed speed changes: read as straight pieces", &c.name);
        }
        let mut points: Vec<RemapPoint> =
            m.points.iter().map(|p| RemapPoint { t: c.key_origin + (p.0 - start), src: src(p.1), interp: Interp::Linear, ..Default::default() }).collect();
        // a jump within a flick is a held value
        for i in (1..points.len().saturating_sub(1)).rev() {
            if points[i + 1].t - points[i].t <= Time(2) && points[i].src == points[i - 1].src {
                points[i - 1].interp = Interp::Hold;
                points.remove(i);
            }
        }
        c.remap = points;
        c.src_in = c.source_time(c.start).max(Time::ZERO);
    }
    pub(super) fn generator(&mut self, e: &Element, name: &str, t0: Time, dur: Time, lane: i64, story: &mut Story) -> (Own, Time) {
        let wanted = name.to_lowercase();
        let found = schemas::GENERATORS.iter().find(|g| {
            g.en.eq_ignore_ascii_case(name) || (["custom", "solid", "color"].iter().any(|w| wanted.contains(w)) && g.id == "solid")
        });
        let mut own = Own::default();
        match found {
            Some(g) => {
                let mut c = Clip { kind: ClipKind::Generator, generator: g.id.into(), ..self.base_clip(e, name, t0, dur) };
                self.adjust_picture(e, &mut c, None, time(e, "start").unwrap_or_default(), story);
                self.imp.notes.approximated(&format!("generator '{name}': its settings are the defaults"), &c.name);
                own.places.push(self.push(story, Kind::Picture, lane, "", c, false));
            }
            None => self.imp.notes.dropped(&format!("generator '{name}'"), e.get("name").unwrap_or("")),
        }
        (own, dur)
    }
    pub(super) fn text(&mut self, e: &Element, t0: Time, start: Time, dur: Time, lane: i64, story: &mut Story) -> Own {
        let caption = e.name == "caption";
        let mut c = Clip { kind: ClipKind::Title, ..self.base_clip(e, "", t0, dur) };
        let at = format!("'{}'", c.name);
        title::read(e, &mut c, story.size, caption, &at, &mut self.imp.notes);
        if !caption {
            if e.get("ref").and_then(|r| self.effects.get(r)).is_some_and(|n| !n.to_lowercase().contains("basic title")) {
                self.imp.notes.approximated("title templates: read as plain titles", &at);
            }
            self.adjust_picture(e, &mut c, None, start, story);
        }
        let role = e.get("role").unwrap_or("").to_string();
        let n = self.push(story, if caption { Kind::Caption } else { Kind::Picture }, lane, &role, c, false);
        Own { places: vec![n], ..Default::default() }
    }
    pub(super) fn nested_clip(
        &mut self,
        e: &'x Element,
        n: &Nested,
        t0: Time,
        start: Time,
        dur: Time,
        lane: i64,
        story: &mut Story,
    ) -> Own {
        let multicam = e.name == "mc-clip";
        let map = self.mapping(e, story.rate, None);
        let enable = e.get("srcEnable").unwrap_or("all");
        let mut base = Clip {
            kind: if multicam { ClipKind::Multicam } else { ClipKind::Compound },
            sequence: n.handle,
            ..self.base_clip(e, "", t0, dur)
        };
        base.link = self.next_link();
        self.place_source(&mut base, &map, start, n.start, None);
        let source = |what: &str| e.all("mc-source").find(|s| [what, "all"].contains(&s.get("srcEnable").unwrap_or("all")));
        let angle =
            |s: Option<&Element>| s.and_then(|s| s.get("angleID")).and_then(|id| n.angles.iter().position(|a| a == id)).unwrap_or(0) as u32;
        let chosen = |what: &str| !multicam || e.child("mc-source").is_none() || source(what).is_some();
        let mut own = Own::default();
        if n.picture && enable != "audio" && chosen("video") {
            let mut c = Clip { angle: if multicam { angle(source("video")) } else { 0 }, ..base.clone() };
            let looks = if multicam { source("video").unwrap_or(e) } else { e };
            self.adjust_picture(looks, &mut c, Some(n.size), start, story);
            own.places.push(self.push(story, Kind::Picture, lane, "", c, enable == "video"));
        }
        if n.sound && enable != "video" && chosen("audio") {
            let s0 = time(e, "audioStart").unwrap_or(start);
            let d0 = time(e, "audioDuration").filter(|d| d.0 > 0).unwrap_or(dur);
            let mut c =
                Clip { angle: if multicam { angle(source("audio")) } else { 0 }, start: t0 + (s0 - start), dur: d0, ..base.clone() };
            if s0 != start || d0 != dur {
                self.place_source(&mut c, &map, s0, n.start, None);
            }
            self.adjust_sound(e, &mut c, s0, story);
            if e.child("audio-role-source").is_some_and(|r| r.elements().next().is_some() || disabled(r)) {
                self.imp.notes.dropped("settings of audio roles in a compound clip", &c.name);
            }
            own.places.push(self.push(story, Kind::Sound, lane, "", c, enable == "audio"));
        }
        own
    }
    /// `clip` and `sync-clip`: what they contain, cut to their range, on the timeline itself.
    pub(super) fn container(&mut self, e: &'x Element, t0: Time, start: Time, dur: Time, lane: i64, story: &mut Story) -> Own {
        let contents: Vec<&Element> = e.elements().filter(|c| lane_of(c) == 0 && is_story(&c.name)).collect();
        let map = self.mapping(e, story.rate, None);
        let first = story.places.len();
        if map.points.is_empty() && map.conform == 1.0 {
            for c in &contents {
                let at = t0 + (time(c, "offset").unwrap_or_default() - start);
                self.item(c, at, lane, story);
            }
        } else {
            for c in &contents {
                self.retimed_content(c, &map, e, t0, start, dur, lane, story);
            }
        }
        // the parts of one clip move together
        let link = self.next_link();
        let (a, b) = (t0, t0 + dur);
        let silent = |id: &str| {
            e.all("sync-source").find(|s| s.get("sourceID") == Some(id)).is_some_and(|s| {
                s.child("audio-role-source").is_some()
                    && s.all("audio-role-source").all(|r| r.get("active").and_then(parse_bool) == Some(false))
            })
        };
        let (no_own, no_connected) = (silent("storyline"), silent("connected"));
        let mut kept: Vec<Place> = vec![];
        for mut p in story.places.drain(first..) {
            let connected = p.lane != lane;
            if p.kind == Kind::Sound {
                if if connected { no_connected } else { no_own } {
                    continue;
                }
                // sound inside a clip belongs to it, wherever it is anchored
                p.lane = lane;
            }
            if trim(&mut p.clip, a, b) {
                p.clip.link = link;
                p.clip.enabled &= !disabled(e);
                kept.push(p);
            }
        }
        story.places.extend(kept);
        let mut own = Own { places: (first..story.places.len()).collect(), ..Default::default() };
        self.container_looks(e, &own, t0, start, story);
        own.places.sort_by_key(|n| (story.places[*n].kind != Kind::Picture, *n));
        own
    }
    /// A leaf inside a retimed container: the container's map leads into the leaf's source.
    pub(super) fn retimed_content(
        &mut self,
        c: &'x Element,
        outer: &Mapping,
        e: &'x Element,
        t0: Time,
        start: Time,
        dur: Time,
        lane: i64,
        story: &mut Story,
    ) {
        let offset = time(c, "offset").unwrap_or_default();
        let asset = c.get("ref").and_then(|r| self.assets.get(r)).cloned();
        let leaf = matches!(c.name.as_str(), "asset-clip" | "video" | "audio") && c.child("timeMap").is_none();
        let Some(a) = asset.filter(|_| leaf) else {
            self.imp.notes.approximated("speed changes of clips with complex content: played at normal speed", e.get("name").unwrap_or(""));
            self.item(c, t0 + (offset - start), lane, story);
            return;
        };
        let inner = time(c, "start").unwrap_or(a.start);
        let mut map = outer.clone();
        if map.points.is_empty() {
            // a conformed rate is a map of two points
            map.points = vec![(start, start.mul_f64(outer.conform)), (start + dur, (start + dur).mul_f64(outer.conform))];
        }
        map.points.iter_mut().for_each(|p| p.1 = p.1 - offset + inner);
        map.conform = 1.0;
        self.media_places(c, &a, &map, t0, start, dur, lane, story);
        for x in c.elements().filter(|x| lane_of(x) != 0 && matches!(x.name.as_str(), "audio" | "video" | "asset-clip")) {
            // components anchored to the leaf run with it
            let Some(b) = x.get("ref").and_then(|r| self.assets.get(r)).cloned() else { continue };
            let (o, i) = (time(x, "offset").unwrap_or_default(), time(x, "start").unwrap_or(b.start));
            let mut m = outer.clone();
            m.points = map.points.iter().map(|p| (p.0, p.1 - o + i)).collect();
            m.conform = 1.0;
            self.media_places(x, &b, &m, t0, start, dur, lane + lane_of(x), story);
        }
    }
    /// Adjustments of a container apply to the clips it became.
    pub(super) fn container_looks(&mut self, e: &Element, own: &Own, t0: Time, start: Time, story: &mut Story) {
        let adjusted = e.elements().any(|x| x.name.starts_with("adjust-"));
        let pictures = own.places.iter().filter(|n| story.places[**n].kind == Kind::Picture).count();
        if adjusted && pictures > 1 {
            self.imp.notes.approximated("adjustments of a clip with several pictures: applied to each", e.get("name").unwrap_or(""));
        }
        for &n in &own.places {
            let mut c = std::mem::take(&mut story.places[n].clip);
            let local = start + (c.start - t0);
            if story.places[n].kind == Kind::Sound {
                self.adjust_sound(e, &mut c, local, story)
            } else {
                self.adjust_picture(e, &mut c, None, local, story)
            }
            if let Some(name) = e.get("name").filter(|x| !x.is_empty()) {
                c.name = name.into();
            }
            story.places[n].clip = c;
        }
    }
}
/// "1001/24000s" as a rate.
pub(super) fn frame_rate(s: &str) -> Option<FrameRate> {
    let (n, d) = s.trim().trim_end_matches('s').split_once('/').unwrap_or((s.trim().trim_end_matches('s'), "1"));
    let (n, d) = (n.trim().parse::<u64>().ok().filter(|n| *n > 0)?, d.trim().parse::<u64>().ok().filter(|d| *d > 0)?);
    let g = crate::exact::gcd(n, d);
    let r = FrameRate::new(i32::try_from(d / g).ok()?, i32::try_from(n / g).ok()?);
    crate::build::sane_rate(r).then_some(r)
}
/// Media that nearly has the timeline's rate (or twice it) is played at that rate.
pub(super) fn conform_ratio(media: FrameRate, seq: FrameRate) -> f64 {
    let ratio = |k: f64| seq.fps() * k / media.fps();
    let best = [1.0, 2.0, 0.5].map(ratio).into_iter().min_by(|a, b| (a - 1.0).abs().total_cmp(&(b - 1.0).abs())).unwrap_or(1.0);
    if (best - 1.0).abs() > 0.05 { 1.0 } else { best }
}
/// "1, 2" as (stream, channel mode) choices.
pub(super) fn channel_choice(list: &str, streams: &[u32]) -> Vec<(u32, u8)> {
    let wanted: BTreeSet<u32> = list.split(',').filter_map(|c| c.trim().parse().ok()).filter(|c| (1..=256).contains(c)).collect();
    let mut out = vec![];
    let mut base = 0;
    for (i, n) in streams.iter().enumerate() {
        let here: Vec<u32> = wanted.iter().filter(|c| **c > base && **c <= base + n).map(|c| c - base - 1).collect();
        base += n;
        if here.is_empty() {
            continue;
        }
        if here.len() as u32 == *n || (here.len() > 1 && *n <= 2) {
            out.push((i as u32, 0));
        } else {
            out.extend(here.into_iter().map(|c| (i as u32, [1, 2].get(c as usize).copied().unwrap_or((4 + c).min(255) as u8))));
        }
    }
    if out.is_empty() && !streams.is_empty() { vec![(0, 0)] } else { out }
}
/// Cuts a clip to [a, b); false = nothing left.
pub(super) fn trim(c: &mut Clip, a: Time, b: Time) -> bool {
    let head = (a - c.start).max(Time::ZERO);
    let tail = (c.end() - b).max(Time::ZERO);
    if c.dur - head - tail <= Time::ZERO {
        return false;
    }
    let forward = !c.freeze && c.remap.len() < 2;
    if forward && !c.reverse {
        c.src_in += head.mul_f64(c.speed);
    }
    if forward && c.reverse {
        c.src_in += tail.mul_f64(c.speed);
    }
    c.start += head;
    c.key_origin += head;
    c.dur -= head + tail;
    true
}
