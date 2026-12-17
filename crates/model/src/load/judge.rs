//! The other side of opening (I-5, I-9): what an edit stores is what a file may hold. The rules are the same ones; here nothing is put right,
//! an edit that opening would have to repair is refused before it is stored. The cost is that of what the edit changed.
use super::*;

/// Why `after` would not come back from its file as it is, object by object: only what `before` did not already have. Both are sound
/// (`validate`); empty = the edit may be stored.
pub fn beyond(before: &Project, after: &Project) -> Vec<String> {
    let mut j = Judge { b: before, a: after, known: after.minor <= FORMAT_MINOR, out: vec![] };
    j.project();
    j.media();
    j.others();
    j.comps();
    j.timelines();
    j.out.truncate(SHOW);
    j.out
}
thread_local! { static LOOKED: Cell<usize> = const { Cell::new(0) }; }
/// How often something was looked at on this thread: shows in tests that a field is judged.
#[doc(hidden)]
pub fn looked() -> usize {
    LOOKED.with(Cell::get)
}
struct Judge<'a> {
    b: &'a Project,
    a: &'a Project,
    known: bool,
    out: Vec<String>,
}
impl Judge<'_> {
    /// What the pass would change of an object.
    fn look(&self, f: impl FnOnce(&mut Load)) -> Vec<String> {
        LOOKED.with(|l| l.set(l.get() + 1));
        let mut n = Notes { judge: Some(vec![]), ..Default::default() };
        let mut load = Load {
            n: &mut n,
            known: self.known,
            used: HashSet::default(),
            next: 0,
            media: HashMap::default(),
            timelines: HashMap::default(),
            comps: HashMap::default(),
            groups: HashSet::default(),
            bins: HashSet::default(),
        };
        f(&mut load);
        let mut found = n.judge.unwrap_or_default();
        // a name that came with the file is copied and cut with what has it
        if found.iter().any(|x| x.0 == "color.id") {
            let had: Vec<String> = crate::colour_ids::unknown(self.b).iter().map(|u| unknown_name(u.what, &u.id)).collect();
            let came: Vec<String> = self.a.foreign.came.iter().map(|n| format!(" '{}' is unknown", crate::load::short(n))).collect();
            found.retain(|x| x.0 != "color.id" || !had.iter().any(|h| x.1.ends_with(&**h)) && !came.iter().any(|c| x.1.ends_with(&**c)));
        }
        found.into_iter().map(|x| x.1).collect()
    }
    /// Names what is new of it; `old` = what was found before the edit.
    fn say(&mut self, found: Vec<String>, old: impl FnOnce(&Self) -> Vec<String>, who: impl FnOnce() -> String) {
        if found.is_empty() {
            return;
        }
        let old = old(self);
        let mut new: Vec<String> = found.into_iter().filter(|x| !old.contains(x)).collect();
        // once, although a clip and a version of its grade say the same
        let mut said = HashSet::default();
        new.retain(|x| said.insert(x.clone()));
        if !new.is_empty() {
            let who = who();
            self.out.extend(new.into_iter().map(|x| format!("{who}: {x}")));
        }
    }

    fn project(&mut self) {
        let (a, b) = (self.a, self.b);
        let same = a.name == b.name
            && a.notes == b.notes
            && (a.default_rate, a.default_w, a.default_h, a.default_sample_rate, a.default_scaling, a.default_pixels)
                == (b.default_rate, b.default_w, b.default_h, b.default_sample_rate, b.default_scaling, b.default_pixels)
            && a.color == b.color
            && a.camera_rules == b.camera_rules
            && a.lut_dirs == b.lut_dirs
            && a.luts == b.luts
            && a.spaces == b.spaces
            && a.draft == b.draft
            && a.media_fields == b.media_fields
            && a.scores == b.scores
            && a.writing == b.writing
            && a.networks == b.networks
            && a.consents == b.consents;
        if !same {
            let own = |p: &Project| Project { media: Default::default(), sequences: Default::default(), comps: Default::default(), ..p.clone() };
            let look = |j: &Self, p: &Project| j.look(|l| l.project(&mut own(p)));
            let found = look(self, a);
            self.say(found, |j| look(j, b), || "the project".into());
        }
        if on("id.next") && a.next_id >= MAX_ID - (1 << 32) && a.next_id > b.next_id {
            self.out.push("the project: there is no room for more objects".into());
        }
        if on("groups.count") && a.groups.len() > MAX_GROUPS && a.groups.len() > b.groups.len() {
            self.out.push(format!("the project: at most {MAX_GROUPS} grade groups are possible"));
        }
    }
    fn media(&mut self) {
        if self.a.media.same(&self.b.media) {
            return;
        }
        for (id, m) in &self.a.media {
            let old = self.b.media.get(id);
            if old.is_some_and(|o| Arc::ptr_eq(o, m)) {
                continue;
            }
            let look = |j: &Self, m: &MediaItem| {
                j.look(|l| {
                    let mut m = m.clone();
                    media_values(l.n, &mut m, &String::new);
                    m.grades.iter_mut().for_each(|g| l.grade(g, false, &String::new));
                })
            };
            let found = look(self, m);
            self.say(found, |j| old.map_or(vec![], |o| look(j, o)), || format!("media {id} '{}'", short(&m.name)));
        }
    }
    fn others(&mut self) {
        let (a, b) = (self.a, self.b);
        fn old<T>(l: &[T], i: usize, id: impl Fn(&T) -> Id, is: Id) -> Option<&T> {
            l.get(i).filter(|x| id(x) == is).or_else(|| l.iter().find(|x| id(x) == is))
        }
        for (i, x) in a.bins.iter().enumerate() {
            let o = old(&b.bins, i, |x| x.id, x.id);
            if o.is_none_or(|o| (&o.name, &o.query) != (&x.name, &x.query)) {
                let look = |j: &Self, x: &Bin| {
                    j.look(|l| {
                        cut(l.n, &mut x.name.clone(), NAME, &String::new, "name");
                        cut(l.n, &mut x.query.clone(), TEXT, &String::new, "search");
                    })
                };
                let found = look(self, x);
                self.say(found, |j| o.map_or(vec![], |o| look(j, o)), || format!("bin {} '{}'", x.id, short(&x.name)));
            }
        }
        let look = |j: &Self, g: &Arc<Grade>| j.look(|l| l.grade(&mut g.clone(), false, &String::new));
        for (i, x) in a.groups.iter().enumerate() {
            let o = old(&b.groups, i, |x| x.id, x.id);
            let who = || format!("grade group {} '{}'", x.id, short(&x.name));
            if o.is_none_or(|o| o.name != x.name) {
                let found = self.look(|l| cut(l.n, &mut x.name.clone(), NAME, &String::new, "name"));
                self.say(found, |_| vec![], who);
            }
            let mut graphs = vec![(&x.pre, o.and_then(|o| o.pre.as_ref())), (&x.post, o.and_then(|o| o.post.as_ref()))];
            for (i, v) in x.versions.iter().enumerate() {
                let was = o.and_then(|o| o.versions.get(i));
                if was.is_none_or(|w| w.name != v.name) {
                    let found = self.look(|l| cut(l.n, &mut v.name.clone(), NAME, &String::new, "name"));
                    self.say(found, |_| vec![], who);
                }
                graphs.extend([(&v.pre, was.and_then(|w| w.pre.as_ref())), (&v.post, was.and_then(|w| w.post.as_ref()))]);
            }
            for (g, was) in graphs {
                let Some(g) = g.as_ref().filter(|g| !was.is_some_and(|w| Arc::ptr_eq(w, g))) else { continue };
                let found = look(self, g);
                self.say(found, |j| was.map_or(vec![], |w| look(j, w)), who);
            }
        }
        for (i, x) in a.stills.iter().enumerate() {
            let o = old(&b.stills, i, |x| x.id, x.id);
            let grade = !o.is_some_and(|o| Arc::ptr_eq(&o.grade, &x.grade));
            if grade || o.is_none_or(|o| (&o.name, &o.album, &o.image_path, o.time, &o.sizing) != (&x.name, &x.album, &x.image_path, x.time, &x.sizing)) {
                let look = |j: &Self, x: &Still| {
                    j.look(|l| {
                        for (s, what) in [(&x.name, "name"), (&x.album, "album"), (&x.image_path, "path")] {
                            cut(l.n, &mut s.clone(), NAME, &String::new, what);
                        }
                        clamp_time(l.n, "timeline.markers", &mut x.time.clone(), -MAX_T, MAX_T, &String::new, "time");
                        l.params(&mut x.sizing.clone(), Some(schemas::reference_sizing()), &String::new);
                        if grade {
                            l.grade(&mut x.grade.clone(), false, &String::new);
                        }
                    })
                };
                let found = look(self, x);
                self.say(found, |j| o.map_or(vec![], |o| look(j, o)), || format!("still {} '{}'", x.id, short(&x.name)));
            }
        }
        for (i, x) in a.queue.iter().enumerate() {
            let o = old(&b.queue, i, |x| x.id, x.id);
            if o != Some(x) {
                let look = |j: &Self, x: &RenderJob| j.look(|l| job(l.n, &mut x.clone(), j.known));
                let found = look(self, x);
                self.say(found, |j| o.map_or(vec![], |o| look(j, o)), || format!("render job {} '{}'", x.id, short(&x.name)));
            }
        }
    }
    fn comps(&mut self) {
        for (id, c) in &self.a.comps {
            let old = self.b.comps.get(id);
            if old.is_some_and(|o| Arc::ptr_eq(o, c)) {
                continue;
            }
            let look = |j: &Self, c: &crate::comp::Comp| {
                let mut own = c.clone();
                j.look(|l| {
                    cut(l.n, &mut own.name, NAME, &String::new, "name");
                    l.comp(&mut own, &String::new)
                })
            };
            let found = look(self, c);
            self.say(found, |j| old.map_or(vec![], |o| look(j, o)), || format!("composition {id} '{}'", short(&c.name)));
        }
    }
    fn timelines(&mut self) {
        // ids that belong to changed objects, after and before
        let (mut new, mut old): (Vec<Id>, Vec<Id>) = (vec![], vec![]);
        // clips that came from another timeline
        let (mut elsewhere, mut asked): (Option<HashMap<Id, &ClipRef>>, usize) = (None, 0);
        let (a, b) = (self.a, self.b);
        // what compositions load lies in a timeline too
        let mut nested = a.comps.iter().any(|(k, c)| !b.comps.get(k).is_some_and(|o| Arc::ptr_eq(o, c)) && !c.sources().1.is_empty());
        // (what neither has read is as the file has it: `timelines`)
        for (id, s) in a.sequences.changed_pairs(&b.sequences) {
            let o = b.sequences.get(id);
            if o.is_some_and(|o| Arc::ptr_eq(o, s)) {
                continue;
            }
            self.timeline(s, o);
            // clips that came from another track of it
            let (mut mine, mut wanted): (Option<HashMap<Id, &ClipRef>>, usize) = (None, 0);
            let mixer = |s: &Sequence| s.master_fx.iter().chain(&s.fx).chain(s.buses.iter().flat_map(|b| &b.afx)).map(|e| e.id).collect::<Vec<Id>>();
            new.extend(mixer(s));
            old.extend(o.iter().flat_map(|o| mixer(o)));
            for kind in [TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle] {
                let list = s.list(kind);
                if on("track.count") && list.len() > MAX_TRACKS && o.is_none_or(|o| o.list(kind).len() < list.len()) {
                    self.out.push(format!("timeline {id} '{}': at most {MAX_TRACKS} tracks of a kind are possible", short(&s.name)));
                }
                for (i, t) in list.iter().enumerate() {
                    let was = o.and_then(|o| o.list(kind).get(i).filter(|w| w.id == t.id).or_else(|| o.tracks().find(|w| w.id == t.id)));
                    if was.is_some_and(|w| Arc::ptr_eq(w, t)) {
                        continue;
                    }
                    let at = || format!("track {}{} of '{}'", letter(kind), i + 1, short(&s.name));
                    self.track(t, was, &at);
                    new.extend(t.afx.iter().chain(&t.fx).map(|e| e.id));
                    old.extend(was.iter().flat_map(|w| w.afx.iter().chain(&w.fx)).map(|e| e.id));
                    // both lists are in time order: nearly every clip is found beside the last one
                    let mut rest = was.map_or(&[][..], |w| &w.clips[..]);
                    for c in &t.clips {
                        let mut from = rest.iter().take(8).position(|x| x.id == c.id).map(|n| {
                            let x = &rest[n];
                            rest = &rest[n + 1..];
                            x
                        });
                        if from.is_some_and(|x| Arc::ptr_eq(x, c)) {
                            continue;
                        }
                        // a new one was nowhere before
                        if from.is_none() && c.id < b.next_id {
                            let own = || o.into_iter().flat_map(|o| o.tracks()).flat_map(|t| &t.clips);
                            wanted += 1;
                            // (one or two are looked for as they come)
                            from = match &mut mine {
                                None if wanted <= 8 => own().find(|x| x.id == c.id),
                                e => e.get_or_insert_with(|| own().map(|c| (c.id, c)).collect()).get(&c.id).copied(),
                            };
                        }
                        if from.is_none() && c.id < b.next_id {
                            // (of timelines that are not read only those that have its number can have it)
                            let there = |id: Id| b.sequences.having_id(id).flat_map(|s| s.tracks()).flat_map(|t| &t.clips).find(|x| x.id == id);
                            let read = || b.sequences.loaded().flat_map(|(_, s)| s.tracks()).flat_map(|t| &t.clips);
                            asked += 1;
                            from = match &mut elsewhere {
                                None if asked <= 8 => there(c.id),
                                e => e.get_or_insert_with(|| read().map(|c| (c.id, c)).collect()).get(&c.id).copied().or_else(|| there(c.id)),
                            };
                        }
                        self.clip(s.rate, kind, c, from, &at);
                        nested |= c.is_nested() && from.is_none_or(|o| o.sequence != c.sequence);
                        nested |= comps_of(c).next().is_some() && from.is_none_or(|o| !comps_of(o).eq(comps_of(c)));
                        ids_of(c, from, &mut new);
                        from.iter().for_each(|x| ids_of(x, Some(c), &mut old));
                    }
                }
            }
        }
        self.ids(new, &old);
        let deep = || depths(a).into_iter().filter(|d| d.1 > MAX_DEPTH).max_by_key(|d| d.1);
        if let Some((id, d)) = (nested && on("clip.deep")).then(deep).flatten() {
            let name = a.sequences.get(&id).map_or(String::new(), |s| short(&s.name));
            self.out.push(format!("timeline {id} '{name}': timelines lie in each other {d} deep, possible are {MAX_DEPTH}"));
        }
    }
    fn timeline(&mut self, s: &Sequence, o: Option<&SequenceRef>) {
        let same = o.is_some_and(|o| {
            let form = |s: &Sequence| (s.width, s.height, s.sample_rate, s.start_tc, s.mark_in, s.mark_out, s.sound_in, s.sound_out);
            o.name == s.name
                && o.notes == s.notes
                && form(o) == form(s)
                && (o.scaling, o.pixels, &o.output, o.peak_nits, o.loudness, o.true_peak) == (s.scaling, s.pixels, &s.output, s.peak_nits, s.loudness, s.true_peak)
                && o.markers == s.markers
                && o.grade == s.grade
                && o.master == s.master
                && o.sizing == s.sizing
                && o.trims == s.trims
                && o.master_fx == s.master_fx
                && o.fx == s.fx
                && o.comments == s.comments
                && o.guides == s.guides
                && o.buses == s.buses
                && o.vcas == s.vcas
                && o.linked == s.linked
                && o.folders == s.folders
                && o.audio.len() == s.audio.len()
                && o.audio.iter().zip(&s.audio).all(|(x, y)| Arc::ptr_eq(x, y) || x.feed == y.feed)
        });
        if same {
            return;
        }
        let look = |j: &Self, s: &Sequence| {
            // all of it but its clips: only `same` above names fields one by one
            let mut own = Sequence {
                video: vec![],
                subs: vec![],
                // what its strips go to
                audio: s.audio.iter().map(|t| Arc::new(Track { id: t.id, kind: t.kind, feed: t.feed.clone(), ..Default::default() })).collect(),
                ..s.clone()
            };
            j.look(|l| {
                cut(l.n, &mut own.name, NAME, &String::new, "name");
                l.timeline_values(&mut own, &String::new);
                l.mixer_values(&mut own, &String::new);
            })
        };
        let found = look(self, s);
        self.say(found, |j| o.map_or(vec![], |o| look(j, o)), || format!("timeline {} '{}'", s.id, short(&s.name)));
    }
    fn track(&mut self, t: &Track, o: Option<&TrackRef>, at: &dyn Fn() -> String) {
        let same =
            o.is_some_and(|o| (&o.name, &o.language, &o.audio, &o.style, &o.afx, &o.fx) == (&t.name, &t.language, &t.audio, &t.style, &t.afx, &t.fx) && o.height == t.height);
        if same {
            return;
        }
        let look = |j: &Self, t: &Track| {
            let mut own = Track { clips: vec![], ..t.clone() };
            j.look(|l| l.track_values(&mut own, &String::new))
        };
        let found = look(self, t);
        self.say(found, |j| o.map_or(vec![], |o| look(j, o)), at);
    }
    fn clip(&mut self, rate: FrameRate, kind: TrackKind, c: &Clip, o: Option<&ClipRef>, at: &dyn Fn() -> String) {
        if placed(c, kind, rate) && o.is_some_and(|o| same_values(o, c)) {
            return;
        }
        let look = |j: &Self, c: &Clip, o: Option<&ClipRef>| {
            let mut own = c.clone();
            // a grade that is shared is the one it was
            if let (Some(g), Some(x)) = (&own.grade, o.and_then(|o| o.grade.as_ref()))
                && Arc::ptr_eq(g, x)
            {
                own.grade = None;
            }
            let was: &[Arc<Grade>] = o.map_or(&[], |o| &o.versions);
            own.versions.retain(|g| !was.iter().any(|w| Arc::ptr_eq(g, w)));
            j.look(|l| {
                cut(l.n, &mut own.name, NAME, &String::new, "name");
                l.clip(&mut own, &String::new);
                l.time(&mut own, kind, rate, false, &String::new);
            })
        };
        let found = look(self, c, o);
        self.say(found, |j| o.map_or(vec![], |o| look(j, o, None)), || format!("clip {} '{}' on {}", c.id, short(&c.name), at()));
    }
    /// Nodes, windows and effects have ids of their own, as clips have: those of changed objects are new, or they had them.
    fn ids(&mut self, mut new: Vec<Id>, old: &[Id]) {
        new.sort_unstable();
        let mut odd: HashSet<Id> = new.windows(2).filter(|w| w[0] == w[1]).map(|w| w[0]).collect();
        let had: HashSet<Id> = old.iter().copied().collect();
        odd.extend(new.iter().copied().filter(|id| *id < self.b.next_id && !had.contains(id)));
        if odd.is_empty() || !on("id") {
            return;
        }
        // who has them: everything, because it is rare
        let mut n: HashMap<Id, usize> = HashMap::default();
        let p = self.a;
        let mut all: Vec<Id> = p.media.keys().chain(p.sequences.keys()).copied().collect();
        all.extend(p.bins.iter().map(|x| x.id).chain(p.groups.iter().map(|x| x.id)).chain(p.stills.iter().map(|x| x.id)));
        all.extend(p.queue.iter().map(|x| x.id));
        all.extend(p.groups.iter().flat_map(|g| &g.fx).map(|e| e.id));
        // (of timelines that are not read those that have one of these numbers)
        for s in self.a.sequences.having_ids(odd.iter().copied().collect()) {
            all.extend(s.markers.iter().map(|m| m.id));
            all.extend(s.master_fx.iter().chain(&s.fx).chain(s.buses.iter().flat_map(|b| &b.afx)).map(|e| e.id));
            for t in s.tracks() {
                all.extend(t.afx.iter().chain(&t.fx).map(|e| e.id).chain([t.id]));
                t.clips.iter().for_each(|c| ids_of(c, None, &mut all));
                all.extend(t.clips.iter().flat_map(|c| c.markers.iter().map(|m| m.id).chain([c.id])));
            }
        }
        all.into_iter().filter(|id| odd.contains(id)).for_each(|id| *n.entry(id).or_default() += 1);
        let mut twice: Vec<Id> = n.into_iter().filter(|x| x.1 > 1).map(|x| x.0).collect();
        twice.sort_unstable();
        self.out.extend(twice.into_iter().map(|id| format!("node, window or effect {id}: several objects have this id")));
    }
}
/// Ids of what a clip holds; a grade that it shares with `other` is left out.
fn ids_of(c: &Clip, other: Option<&ClipRef>, out: &mut Vec<Id>) {
    out.extend(c.fx.iter().chain(&c.afx).map(|e| e.id));
    let shared = other.and_then(|o| o.grade.as_ref());
    if let Some(g) = c.grade.as_ref().filter(|g| !shared.is_some_and(|s| Arc::ptr_eq(g, s))) {
        out.extend(g.nodes.iter().flat_map(|n| std::iter::once(n.id).chain(n.windows.iter().map(|w| w.id))));
    }
}
/// Everything that has a range but the place, which nearly every edit changes and which costs nothing to look at.
fn same_values(a: &Clip, b: &Clip) -> bool {
    let nums = |c: &Clip| (c.speed, c.src_in, c.key_origin, c.kind, c.angle);
    nums(a) == nums(b)
        && a.name == b.name
        && a.generator == b.generator
        && a.runs == b.runs
        && (&a.takes, a.take) == (&b.takes, b.take)
        && a.note == b.note
        && a.shared == b.shared
        && a.input == b.input
        && a.remap == b.remap
        && (&a.head, &a.tail) == (&b.head, &b.tail)
        && a.markers == b.markers
        && (&a.video, &a.audio, &a.gen_params) == (&b.video, &b.audio, &b.gen_params)
        && (&a.fx, &a.afx) == (&b.fx, &b.afx)
        && same_grades(a.grade.as_slice(), b.grade.as_slice())
        && same_grades(&a.versions, &b.versions)
        && a.stabilization == b.stabilization
        && a.trims == b.trims
}
fn same_grades(a: &[Arc<Grade>], b: &[Arc<Grade>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| Arc::ptr_eq(x, y) || x == y)
}
