//! Sequences, storylines, anchored items, markers.
use super::*;

impl<'x> Reader<'_, 'x, '_> {
    pub(super) fn timeline(&mut self, name: &str, e: &'x Element, main: bool) -> Nested {
        let handle = self.imp.reserve();
        self.timeline_into(handle, name, e, main)
    }
    pub(super) fn settings(&mut self, name: &str, e: &Element) -> Sequence {
        let format = e.get("format").and_then(|f| self.formats.get(f)).copied().unwrap_or_default();
        if format.rate.is_none() {
            self.imp.notes.assumed("no frame rate in the format: the project's is used", name);
        }
        let rate = format.rate.unwrap_or(self.imp.rate);
        let (width, height) = format.size.unwrap_or(self.imp.size);
        let sample_rate =
            e.get("audioRate").and_then(|r| r.trim_end_matches('k').parse::<f64>().ok()).map_or(48_000, |k| (k * 1000.0) as u32);
        let start_tc = time(e, "tcStart").unwrap_or_default().max(Time::ZERO);
        Sequence {
            name: name.into(),
            rate,
            width,
            height,
            sample_rate,
            start_tc,
            drop_frame: e.get("tcFormat") == Some("DF") && can_drop(rate),
            notes: e.child("note").map(|n| n.text().to_string()).unwrap_or_default(),
            ..Default::default()
        }
    }
    pub(super) fn timeline_into(&mut self, handle: Id, name: &str, e: &'x Element, main: bool) -> Nested {
        let mut seq = self.settings(name, e);
        if main && !self.imp.opts.name.is_empty() {
            seq.name = self.imp.opts.name.clone();
        }
        let mut story = Story { rate: seq.rate, size: (seq.width, seq.height), ..Default::default() };
        if let Some(spine) = e.child("spine") {
            // offsets count from the timecode of the sequence; some writers count from zero
            let first = spine.elements().find_map(|c| time(c, "offset"));
            let base = if first.is_none_or(|f| f >= seq.start_tc) { seq.start_tc } else { Time::ZERO };
            self.spine(spine, Time::ZERO, base, 0, &mut story);
        }
        seq.markers = std::mem::take(&mut story.markers);
        let nested = Nested {
            handle,
            start: seq.start_tc,
            size: (seq.width, seq.height),
            picture: story.places.iter().any(|p| p.kind == Kind::Picture),
            sound: story.places.iter().any(|p| p.kind == Kind::Sound),
            angles: vec![],
        };
        self.imp.set(handle, Draft { seq, main, ..tracks(story.places) });
        nested
    }
    /// The timeline behind a `media` resource, read once. What it uses is read before it, the innermost first, so that however many lie in each
    /// other, none is read within the reading of another.
    pub(super) fn nested(&mut self, id: &str) -> Option<Nested> {
        if let Some(n) = self.nested.get(id) {
            return Some(n.clone());
        }
        let (&id, &e) = self.media.get_key_value(id)?;
        let mut open = vec![self.enter(id, e)];
        while let Some((id, e, handle, uses)) = open.last_mut() {
            let next = uses.pop().filter(|u| !self.nested.contains_key(*u)).and_then(|u| self.media.get_key_value(u));
            match next {
                Some((&u, &x)) => open.push(self.enter(u, x)),
                None if uses.is_empty() => {
                    let (id, e, handle) = (*id, *e, *handle);
                    open.pop();
                    let n = self.compound(handle, e);
                    self.nested.insert(id.into(), n);
                }
                None => {}
            }
        }
        self.nested.get(id).cloned()
    }
    /// A `media` resource that is read next: known before its content is, so that a timeline inside itself ends here. The last is the first that it
    /// uses.
    fn enter(&mut self, id: &'x str, e: &'x Element) -> (&'x str, &'x Element, Id, Vec<&'x str>) {
        let handle = self.imp.reserve();
        self.nested.insert(id.into(), Nested { handle, picture: true, sound: true, size: self.imp.size, ..Default::default() });
        let (mut uses, mut todo) = (vec![], vec![e]);
        while let Some(e) = todo.pop() {
            if matches!(e.name.as_str(), "ref-clip" | "mc-clip") {
                uses.extend(e.get("ref"))
            }
            // of an audition only the first is read
            let first = if e.name == "audition" { 1 } else { usize::MAX };
            let n = todo.len();
            todo.extend(e.elements().filter(|c| first > 1 || is_story(&c.name)).take(first));
            todo[n..].reverse();
        }
        uses.reverse();
        (id, e, handle, uses)
    }
    fn compound(&mut self, handle: Id, e: &'x Element) -> Nested {
        let name = e.get("name").unwrap_or("Compound");
        match (e.child("sequence"), e.child("multicam")) {
            (Some(s), _) => self.timeline_into(handle, name, s, false),
            (None, Some(m)) => self.multicam(handle, name, m),
            _ => {
                self.imp.notes.dropped("compound media without content", name);
                self.imp.set(
                    handle,
                    Draft { seq: Sequence { name: name.into(), rate: self.imp.rate, ..Default::default() }, ..Default::default() },
                );
                Nested { handle, size: self.imp.size, ..Default::default() }
            }
        }
    }
    /// One picture and one sound track per angle.
    pub(super) fn multicam(&mut self, handle: Id, name: &str, e: &'x Element) -> Nested {
        let mut seq = self.settings(name, e);
        seq.multicam = true;
        let mut d = Draft::default();
        let mut angles = vec![];
        for a in e.all("mc-angle").take(64) {
            let label = a.get("name").unwrap_or("");
            let mut story = Story { rate: seq.rate, size: (seq.width, seq.height), ..Default::default() };
            let base = a
                .elements()
                .find_map(|c| time(c, "offset"))
                .filter(|f| *f >= seq.start_tc && seq.start_tc.0 > 0)
                .map_or(Time::ZERO, |_| seq.start_tc);
            self.spine(a, Time::ZERO, base, 0, &mut story);
            let mut v = TrackDraft::new(TrackKind::Video, label);
            let mut s = TrackDraft::new(TrackKind::Audio, label);
            relink(&mut story.places);
            for p in story.places {
                match p.kind {
                    Kind::Picture if p.lane == 0 => add(&mut v, p),
                    Kind::Sound if s.clips.iter().all(|c| c.end() <= p.clip.start || c.start >= p.clip.end()) => add(&mut s, p),
                    _ => self.imp.notes.dropped("connected clips inside a multicam angle", format!("{name}: {label}")),
                }
            }
            d.video.push(v);
            d.audio.push(s);
            angles.push(a.get("angleID").unwrap_or("").to_string());
        }
        let n = Nested {
            handle,
            start: seq.start_tc,
            size: (seq.width, seq.height),
            picture: true,
            sound: d.audio.iter().any(|t| !t.clips.is_empty()),
            angles,
        };
        self.imp.set(handle, Draft { seq, ..d });
        n
    }

    /// Elements one after the other; element time `base` is timeline time `at`.
    pub(super) fn spine(&mut self, e: &'x Element, at: Time, base: Time, lane: i64, story: &mut Story) {
        let mut pos = base;
        let mut row: Vec<(Own, bool)> = vec![];
        let mut joints: Vec<(usize, &Element, Time)> = vec![];
        for c in e.elements() {
            if c.name == "transition" {
                // between this element and the next; without an offset it is centered on the edit
                let d = time(c, "duration").unwrap_or_default();
                let offset = time(c, "offset").unwrap_or(pos - d / 2);
                joints.push((row.len(), c, at + (offset - base)));
                continue;
            }
            if lane_of(c) != 0 || !is_story(&c.name) {
                continue;
            }
            let offset = time(c, "offset").unwrap_or(pos);
            let own = self.item(c, at + (offset - base), lane, story);
            pos = base + (own.end - at);
            row.push((own, c.name == "gap"));
        }
        for (i, t, start) in joints {
            let Some(d) = time(t, "duration").filter(|d| d.0 > 0) else {
                self.imp.notes.dropped("a transition without a duration", start.clock());
                continue;
            };
            let left = i.checked_sub(1).and_then(|j| row.get(j)).filter(|x| !x.1);
            let right = row.get(i).filter(|x| !x.1);
            let Some(((own, _), cut)) = right.map(|r| (r, r.0.start)).or(left.map(|l| (l, l.0.end))) else {
                self.imp.notes.dropped("a transition between gaps", start.clock());
                continue;
            };
            let (picture, sound) = (t.child("filter-video"), t.child("filter-audio"));
            let name = picture
                .or(sound)
                .and_then(|f| f.get("name").or(f.get("ref").and_then(|r| self.effects.get(r)).copied()))
                .or(t.get("name"))
                .unwrap_or("");
            let theirs = picture.and_then(|f| transitions::from_final_cut(self.uids.get(f.get("ref")?)?));
            let (before, after) = ((cut - start).max(Time::ZERO), (start + d - cut).max(Time::ZERO));
            for &n in &own.places {
                let audio = story.places[n].kind == Kind::Sound;
                if if audio { sound.is_none() && picture.is_some() } else { picture.is_none() && sound.is_some() } {
                    continue;
                }
                let (tr, same) = match theirs.clone().filter(|_| !audio) {
                    Some(t) => (t, true),
                    None => transitions::from_name(name, audio),
                };
                if !same && !audio {
                    self.imp
                        .notes
                        .approximated("an unknown transition: the nearest known one is used", format!("'{name}' at {}", cut.clock()));
                }
                story.places[n].cuts.push(Cut { at: cut, before, after, tr, told: false });
            }
        }
    }
    /// One story element at timeline time `t0`, with everything anchored to it.
    pub(super) fn item(&mut self, e: &'x Element, t0: Time, lane: i64, story: &mut Story) -> Own {
        if story.places.len() > MAX_PLACES {
            self.imp.notes.dropped("more than a million clips", "");
            return Own { start: t0, end: t0, ..Default::default() };
        }
        let mut start = time(e, "start");
        let dur = time(e, "duration").filter(|d| d.0 >= 0);
        let name = e.get("name").unwrap_or("");
        let (mut own, dur) = match e.name.as_str() {
            "gap" => {
                for m in e.elements().filter(|m| is_marker(&m.name)) {
                    story.markers.extend(read_marker(m, story.rate, |t| t0 + (t - start.unwrap_or_default())));
                }
                if let Some(n) = e.value("note") {
                    self.imp.notes.dropped("notes of elements without a clip", n);
                }
                (Own::default(), dur.unwrap_or_default())
            }
            "asset-clip" | "video" | "audio" => match e.get("ref").and_then(|r| self.assets.get(r)).cloned() {
                Some(a) => {
                    // an omitted start is the start of the asset
                    let s = start.unwrap_or(a.start);
                    start = Some(s);
                    let d = dur.unwrap_or((a.start + a.duration - s).max(Time::ZERO));
                    (self.media_clip(e, &a, t0, s, d, lane, story), d)
                }
                None => {
                    let what = e.get("ref").and_then(|r| self.effects.get(r)).copied();
                    match what {
                        Some(g) => self.generator(e, g, t0, dur.unwrap_or_default(), lane, story),
                        None => {
                            self.imp.notes.dropped("a clip whose asset is missing", name);
                            (Own::default(), dur.unwrap_or_default())
                        }
                    }
                }
            },
            "title" | "caption" => {
                let d = dur.unwrap_or_default();
                (self.text(e, t0, start.unwrap_or_default(), d, lane, story), d)
            }
            "ref-clip" | "mc-clip" => match e.get("ref").and_then(|r| self.nested(r)) {
                Some(n) => {
                    let s = start.unwrap_or(n.start);
                    start = Some(s);
                    let d = dur.unwrap_or_default();
                    (self.nested_clip(e, &n, t0, s, d, lane, story), d)
                }
                None => {
                    self.imp.notes.dropped("a clip whose compound media is missing", name);
                    (Own::default(), dur.unwrap_or_default())
                }
            },
            "clip" | "sync-clip" => {
                let d = dur.unwrap_or_default();
                (self.container(e, t0, start.unwrap_or_default(), d, lane, story), d)
            }
            "audition" => {
                let mut takes = e.elements().filter(|c| is_story(&c.name));
                let first = takes.next();
                if takes.next().is_some() {
                    self.imp.notes.dropped("alternatives of an audition", first.and_then(|c| c.get("name")).unwrap_or(""));
                }
                return first.map_or(Own { start: t0, end: t0, ..Default::default() }, |c| self.item(c, t0, lane, story));
            }
            "spine" => {
                self.spine(e, t0, Time::ZERO, lane, story);
                let end = story.places.iter().map(|p| p.clip.end()).max().unwrap_or(t0);
                return Own { start: t0, end, ..Default::default() };
            }
            other => {
                self.imp.notes.dropped(&format!("<{other}>"), name);
                (Own::default(), dur.unwrap_or_default())
            }
        };
        (own.start, own.end) = (t0, t0 + dur);
        let s = start.unwrap_or_default();
        if e.name != "gap" {
            self.marks(e, &own, s, story);
        }
        // what is anchored counts in this element's time
        for c in e.elements().filter(|c| lane_of(c) != 0 && is_story(&c.name)) {
            let at = t0 + (time(c, "offset").unwrap_or(s) - s);
            self.item(c, at, (lane + lane_of(c)).clamp(-MAX_LANE, MAX_LANE), story);
        }
        own
    }
    /// Markers and notes of an element go to its first clip.
    pub(super) fn marks(&mut self, e: &Element, own: &Own, start: Time, story: &mut Story) {
        let rate = story.rate;
        for m in e.elements().filter(|m| is_marker(&m.name)) {
            // chapters are the film's
            let first = own.places.first().filter(|_| m.name != "chapter-marker");
            match first {
                Some(&n) => {
                    let c = &mut story.places[n].clip;
                    c.markers.extend(read_marker(m, rate, |t| c.key_origin + (t - start)));
                }
                None => story.markers.extend(read_marker(m, rate, |t| own.start + (t - start))),
            }
        }
        for x in e.elements() {
            let what = match x.name.as_str() {
                "filter-video" | "filter-audio" => {
                    format!("effect '{}'", x.get("name").or(x.get("ref").and_then(|r| self.effects.get(r)).copied()).unwrap_or(""))
                }
                "filter-video-mask" => "masked effects".into(),
                "keyword" | "rating" | "analysis-marker" | "hidden-clip-marker" => format!("<{}> in a timeline", x.name),
                "note" if x.text().is_empty() => continue,
                "note" => match own.places.first() {
                    Some(&n) => {
                        story.places[n].clip.note = x.text().into();
                        continue;
                    }
                    None => "notes of elements without a clip".into(),
                },
                _ => continue,
            };
            if !disabled(x) {
                self.imp.notes.dropped(&what, e.get("name").unwrap_or(""));
            }
        }
    }
    pub(super) fn push(&mut self, story: &mut Story, kind: Kind, lane: i64, role: &str, clip: Clip, half: bool) -> usize {
        story.places.push(Place { kind, lane, role: role.into(), clip, cuts: vec![], half });
        story.places.len() - 1
    }
    pub(super) fn next_link(&mut self) -> Id {
        self.link += 1;
        self.link
    }
}
pub(super) fn is_story(name: &str) -> bool {
    matches!(
        name,
        "gap"
            | "asset-clip"
            | "video"
            | "audio"
            | "title"
            | "caption"
            | "ref-clip"
            | "mc-clip"
            | "clip"
            | "sync-clip"
            | "audition"
            | "spine"
            | "live-drawing"
    )
}
pub(super) fn is_marker(name: &str) -> bool {
    matches!(name, "marker" | "chapter-marker")
}
pub(super) fn read_marker(m: &Element, rate: FrameRate, at: impl Fn(Time) -> Time) -> Option<Marker> {
    let t = time(m, "start")?;
    let dur = time(m, "duration").filter(|d| *d > rate.frame_dur() + Time(2)).unwrap_or_default();
    let color = match (m.name.as_str(), m.get("completed").and_then(parse_bool)) {
        ("chapter-marker", _) => LabelColor::Orange,
        (_, Some(false)) => LabelColor::Pink,
        (_, Some(true)) => LabelColor::Green,
        _ => LabelColor::None,
    };
    Some(Marker {
        t: at(t),
        dur,
        name: m.get("value").unwrap_or("").into(),
        note: m.get("note").unwrap_or("").into(),
        color,
        chapter: (m.name == "chapter-marker").then(|| Box::new(Chapter { title: String::new(), thumb: time(m, "posterOffset").unwrap_or_default() })),
        ..Default::default()
    })
}
