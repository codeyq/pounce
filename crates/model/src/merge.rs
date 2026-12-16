//! Projects that come together: another project taken into this one, and one that was worked on elsewhere coming home.
use crate::comp::{Comp, CompRef};
use crate::expr::Who;
use crate::model::*;
use crate::params::ParamSet;
use crate::story::Variant;
use crate::transcript::Transcript;
use pn_base::*;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Adds `by` to every id of a project: two projects then have none in common.
pub fn shift_ids(p: &mut Project, by: Id) {
    map_ids(p, &|id| {
        if *id != 0 {
            *id += by
        }
    });
    p.next_id += by;
    p.origins.shift(by);
}
/// Ids of `from` and above go up.
fn move_new_ids(p: &mut Project, from: Id, by: Id) {
    map_ids(p, &|id| {
        if *id >= from {
            *id += by
        }
    });
    p.next_id += by;
}
pub(crate) type Up<'a> = &'a dyn Fn(&mut Id);
/// The same object when nothing changed.
fn changed<T: Clone + PartialEq>(x: &mut Arc<T>, f: impl FnOnce(&mut T)) {
    let mut n = T::clone(x);
    f(&mut n);
    if n != **x {
        *x = Arc::new(n);
    }
}
/// What the expressions of linked parameters name.
fn map_links(s: &mut ParamSet, up: Up) {
    let new = |mut id: Id| {
        up(&mut id);
        id
    };
    s.map_links(&|e| {
        e.mapped(&|w| match w {
            Who::This | Who::OwnClip | Who::Timeline => w,
            Who::OwnNode(n) => Who::OwnNode(new(n)),
            Who::Clip(c) => Who::Clip(new(c)),
            Who::Fx(f) => Who::Fx(new(f)),
            Who::Title(c) => Who::Title(new(c)),
            Who::Generator(c) => Who::Generator(new(c)),
            Who::Node(c, n) => Who::Node(new(c), new(n)),
            Who::Comp(c, n) => Who::Comp(new(c), new(n)),
            Who::Track(t) => Who::Track(new(t)),
            Who::Score(s) => Who::Score(new(s)),
        })
    })
}
fn map_grade(g: &mut Arc<Grade>, up: Up) {
    changed(g, |g| {
        up(&mut g.output);
        g.layers.iter_mut().for_each(up);
        for n in &mut g.nodes {
            up(&mut n.id);
            up(&mut n.key_in);
            up(&mut n.inside);
            up(&mut n.output);
            n.inputs.iter_mut().for_each(up);
            map_links(&mut n.params, up);
            n.windows.iter_mut().for_each(|w| up(&mut w.id));
            if let Some(mut m) = crate::mattes::matte(n) {
                up(&mut m);
                crate::mattes::set_matte(n, Some(m))
            }
        }
    })
}
pub(crate) fn map_comp(c: &mut CompRef, up: Up) {
    changed(c, |c| {
        up(&mut c.id);
        up(&mut c.bin);
        up(&mut c.output);
        c.published.iter_mut().for_each(|x| up(&mut x.node));
        for n in &mut c.nodes {
            up(&mut n.id);
            up(&mut n.media);
            up(&mut n.sequence);
            n.inputs.iter_mut().for_each(up);
            map_links(&mut n.params, up);
            n.shapes.iter_mut().for_each(|s| changed(s, |s| up(&mut s.id)));
            up(&mut n.instance);
            for v in &mut n.versions {
                let v = Arc::make_mut(v);
                map_links(&mut v.params, up);
                v.shapes.iter_mut().for_each(|s| changed(s, |s| up(&mut s.id)))
            }
            n.inner.iter_mut().for_each(|g| map_comp(g, up));
        }
        c.marks.iter_mut().for_each(|m| up(&mut m.id));
        for n in c.made.iter_mut().flat_map(|m| Arc::make_mut(m)) {
            up(&mut n.id);
            up(&mut n.media);
            up(&mut n.sequence);
            n.inputs.iter_mut().for_each(up);
            map_links(&mut n.params, up);
        }
    })
}
/// Media that its loaders show.
fn loaders(c: &mut CompRef, up: Up) {
    changed(c, |c| {
        for n in &mut c.nodes {
            up(&mut n.media);
            n.inner.iter_mut().for_each(|g| loaders(g, up));
        }
        c.made.iter_mut().flat_map(|m| Arc::make_mut(m)).for_each(|n| up(&mut n.media));
    })
}
/// Loaders of these media show nothing any more.
pub fn unload_media(p: &mut Project, ids: &[Id]) {
    p.comps.values_mut().for_each(|c| {
        loaders(c, &|id| {
            if ids.contains(id) {
                *id = 0
            }
        })
    })
}
/// Its loaders show nothing any more: they are to be filled.
pub fn unload(c: &mut CompRef) {
    loaders(c, &|id| *id = 0)
}
/// Compositions a clip shows: as its picture, and as effects.
pub fn comps_of(c: &Clip) -> impl Iterator<Item = Id> {
    [c.comp].into_iter().chain(c.fx.iter().map(|f| f.comp)).filter(|i| *i != 0).chain(c.transition_comps())
}
/// The same with what can stand in their place: takes have none, the clips that media were rendered from may.
fn comps_kept(p: &Project) -> std::collections::BTreeSet<Id> {
    let clips = p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips);
    let before = p.media.values().flat_map(|m| m.original.iter().chain(&m.photo));
    clips.chain(before).chain(p.story.variants.values().flat_map(|v| v.made.values())).flat_map(|c| comps_of(c)).collect()
}
/// With the track that a plug-in of a track or a bus listens to.
fn map_sound_effect(e: &mut Effect, up: Up) {
    up(&mut e.id);
    if let Some(mut of) = crate::duck::fx_key(e) {
        up(&mut of);
        crate::duck::set_named(&mut e.params, crate::duck::FX_KEY, Some(of))
    }
}
fn map_effect(e: &mut Effect, up: Up) {
    up(&mut e.id);
    up(&mut e.comp);
    map_links(&mut e.params, up);
    e.masks.iter_mut().for_each(|m| changed(m, |m| up(&mut m.id)))
}
pub(crate) fn map_clip(c: &mut ClipRef, up: Up) {
    changed(c, |c| {
        for id in [&mut c.id, &mut c.link, &mut c.media, &mut c.sequence, &mut c.group, &mut c.comp, &mut c.off_with, &mut c.connected.to] {
            up(id);
        }
        if let Some(d) = c.data.as_mut().filter(|d| d.over != 0) {
            changed(d, |d| up(&mut d.over))
        }
        for t in &mut c.takes {
            up(&mut t.media);
            up(&mut t.sequence);
        }
        map_links(&mut c.video, up);
        map_links(&mut c.gen_params, up);
        c.fx.iter_mut().chain(&mut c.afx).for_each(|e| map_effect(e, up));
        c.transition_comps_mut().for_each(|i| up(i));
        if crate::samples::has(&c.afx) {
            let to = |mut i: Id| {
                up(&mut i);
                Some(i)
            };
            crate::samples::renamed(&mut c.afx, &mut |i| to(i), &mut |i| to(i));
        }
        crate::transition::map_driven(c, &mut |mut i| {
            up(&mut i);
            Some(i)
        });
        c.markers.iter_mut().for_each(|m| up(&mut m.id));
        c.grade.iter_mut().chain(&mut c.versions).for_each(|g| map_grade(g, up));
    })
}
fn map_feed(f: &mut crate::Feed, up: Up) {
    up(&mut f.out);
    up(&mut f.vca);
    up(&mut f.layer_of);
    for s in &mut f.sends {
        up(&mut s.id);
        up(&mut s.bus);
    }
}
/// The tracks that a strip listens to, which are named by their ids.
fn map_duck(p: &mut ParamSet, up: Up) {
    for (k, _) in crate::duck::LISTENS {
        if let Some(mut of) = crate::duck::named(p, k) {
            up(&mut of);
            crate::duck::set_named(p, k, Some(of))
        }
    }
}
/// What an item of the pool names: the clip that it was rendered from, sound that was recorded with it, mattes, the right eye.
fn map_item(m: &mut MediaItem, up: Up) {
    m.original.iter_mut().chain(&mut m.photo).for_each(|c| map_clip(c, up));
    m.synced.iter_mut().for_each(|s| up(&mut s.media));
    m.mattes.iter_mut().for_each(|s| up(&mut s.media));
    m.decode.right_eye.iter_mut().for_each(|r| up(&mut r.media));
}
/// Media that something of the film names besides its pool, and what those name themselves: found by the one list of the places where ids stand.
pub fn named_media(p: &Project) -> std::collections::BTreeSet<Id> {
    let found = std::cell::RefCell::new(std::collections::BTreeSet::new());
    let see = |id: &mut Id| {
        if p.media.contains_key(id) {
            found.borrow_mut().insert(*id);
        }
    };
    map_ids(&mut Project { media: Default::default(), ..p.clone() }, &see);
    let mut asked = std::collections::BTreeSet::new();
    loop {
        let next: Vec<Id> = found.borrow().difference(&asked).copied().collect();
        if next.is_empty() {
            return found.into_inner();
        }
        for id in next {
            asked.insert(id);
            map_item(&mut MediaItem::clone(&p.media[&id]), &see)
        }
    }
}
/// Shows every id of a project to `up`: the one list of the places where ids stand (`every_id_moves` looks for forgotten ones).
pub(crate) fn map_ids(p: &mut Project, up: Up) {
    let fresh = p.up_to_date();
    for mut m in std::mem::take(&mut p.media).into_inner().into_values() {
        changed(&mut m, |m| {
            up(&mut m.id);
            up(&mut m.bin);
            map_item(m, up)
        });
        p.media.insert(m.id, m);
    }
    for mut c in std::mem::take(&mut p.comps).into_values() {
        map_comp(&mut c, up);
        p.comps.insert(c.id, c);
    }
    for b in &mut p.bins {
        up(&mut b.id);
        up(&mut b.parent);
    }
    up(&mut p.active_sequence);
    for s in &mut p.stills {
        up(&mut s.id);
        up(&mut s.source_clip);
        map_grade(&mut s.grade, up);
    }
    for g in &mut p.groups {
        up(&mut g.id);
        g.graphs_mut().for_each(|g| map_grade(g, up));
        g.fx.iter_mut().for_each(|e| map_effect(e, up));
    }
    for j in p.queue.iter_mut().chain([&mut p.draft]) {
        up(&mut j.id);
        up(&mut j.sequence);
        j.photos.iter_mut().flat_map(|x| &mut x.clips).for_each(up);
    }
    for mut s in std::mem::take(&mut p.sequences).into_values() {
        changed(&mut s, |s| map_sequence(s, up));
        p.sequences.insert(s.id, s);
    }
    let new = |mut id: Id| {
        up(&mut id);
        id
    };
    changed(&mut p.story, |s| {
        s.variants = std::mem::take(&mut s.variants).into_iter().map(|(k, v)| (new(k), map_variant(v, up))).collect();
    });
    changed(&mut p.scores, |s| s.iter_mut().for_each(|s| up(&mut s.id)));
    // (the word of people about their voices: nothing names a record, but its number is one of the project's)
    p.consents.iter_mut().for_each(|c| up(&mut c.id));
    p.renew(&fresh.into_iter().map(new).collect::<Vec<_>>());
}
/// What names these media names others from now on: clips, takes, sounds beside pictures, originals of rendered clips, variants.
pub fn redirect_media(p: &mut Project, to: &BTreeMap<Id, Id>) {
    if to.is_empty() {
        return;
    }
    let fresh = p.up_to_date();
    // numbers are unique in a project: what is one of these is a media item wherever it stands
    let up = |id: &mut Id| {
        if let Some(n) = to.get(id) {
            *id = *n
        }
    };
    for m in p.media.values_mut() {
        changed(m, |m| map_item(m, &up));
    }
    // (of timelines that are not read, those whose text has one of their numbers)
    let named: Vec<Id> = p.sequences.having_ids(to.keys().copied().collect()).map(|s| s.id).collect();
    for k in &named {
        if let Some(s) = p.sequences.get_mut(k) {
            changed(s, |s| s.tracks_mut().for_each(|t| changed(t, |t| t.clips.iter_mut().for_each(|c| map_clip(c, &up)))));
        }
    }
    p.comps.values_mut().for_each(|c| loaders(c, &up));
    changed(&mut p.story, |s| s.variants.values_mut().flat_map(|v| v.made.values_mut()).for_each(|c| map_clip(c, &up)));
    p.renew(&fresh);
}
pub(crate) fn map_sequence(s: &mut Sequence, up: Up) {
    map_frame(s, up);
    for t in s.tracks_mut() {
        changed(t, |t| t.clips.iter_mut().for_each(|c| map_clip(c, up)))
    }
}
/// A timeline without its clips.
pub(crate) fn map_frame(s: &mut Sequence, up: Up) {
    up(&mut s.id);
    up(&mut s.bin);
    s.markers.iter_mut().for_each(|m| up(&mut m.id));
    s.grade.iter_mut().for_each(|g| map_grade(g, up));
    s.master_fx.iter_mut().for_each(|e| up(&mut e.id));
    s.fx.iter_mut().for_each(|e| map_effect(e, up));
    for b in &mut s.buses {
        changed(b, |b| {
            up(&mut b.id);
            map_duck(&mut b.audio, up);
            b.afx.iter_mut().for_each(|e| map_sound_effect(e, up));
            map_feed(&mut b.feed, up);
        })
    }
    s.vcas.iter_mut().for_each(|v| {
        up(&mut v.id);
        up(&mut v.vca);
    });
    s.folders.iter_mut().for_each(|f| up(&mut f.id));
    s.linked.iter_mut().for_each(|l| {
        up(&mut l.id);
        l.members.iter_mut().for_each(up);
    });
    s.went.map_ids(up);
    for t in s.tracks_mut() {
        changed(t, |t| {
            up(&mut t.id);
            map_duck(&mut t.audio, up);
            t.afx.iter_mut().for_each(|e| map_sound_effect(e, up));
            t.fx.iter_mut().for_each(|e| map_effect(e, up));
            map_feed(&mut t.feed, up);
            up(&mut t.folder);
        })
    }
}
fn map_variant(mut v: Variant, up: Up) -> Variant {
    let new = |mut id: Id| {
        up(&mut id);
        id
    };
    up(&mut v.master);
    v.tracks = v.tracks.into_iter().map(|(a, b)| (new(a), new(b))).collect();
    // the key is the clip of the master, with the number of the piece behind it
    let key = |k: String| match k.split_once('.') {
        Some((id, n)) => id.parse().map(|i| format!("{}.{n}", new(i))).unwrap_or(k),
        None => k.parse().map(|i| new(i).to_string()).unwrap_or(k),
    };
    if let Some(s) = &mut v.laid {
        changed(s, |s| map_sequence(s, up))
    }
    v.made = v.made.into_iter().map(|(k, mut c)| {
        map_clip(&mut c, up);
        (key(k), c)
    }).collect();
    v
}
/// Media that came from the same file.
fn same_file(a: &MediaItem, b: &MediaItem) -> bool {
    a.path == b.path || a.info.fingerprint != 0 && a.info.fingerprint == b.info.fingerprint && a.info.file_size == b.info.file_size
}
/// Two items that stand for each other: the same file, judged and used the same way.
pub(crate) fn alike(a: &MediaItem, b: &MediaItem) -> bool {
    same_file(a, b)
        && (a.limit, a.range_override, a.exposure, a.channel_mode, &a.channel_order) == (b.limit, b.range_override, b.exposure, b.channel_mode, &b.channel_order)
        && a.color_space_override == b.color_space_override
        && a.pipeline == b.pipeline
        && a.decode == b.decode
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Absorbed {
    pub timelines: Vec<Id>,
    pub media_added: Vec<Id>,
    /// Media that were there already.
    pub media_shared: usize,
    pub bin: Id,
    /// What stays away, in words.
    pub left_out: Vec<String>,
}
/// The photos of another project that are here: the same file, and developed the same way (or on one side not at all). A photo that is developed otherwise is a second copy, which
/// it stays.
fn same_photos(p: &Project, other: &Project) -> BTreeMap<Id, Id> {
    let (ours, theirs) = (crate::edit::PhotoLooks::new(p), crate::edit::PhotoLooks::new(other));
    let stills: Vec<_> = p.media.values().filter(|m| m.info.is_still()).collect();
    let mut taken = std::collections::HashSet::new();
    let mut out = BTreeMap::new();
    for m in other.media.values().filter(|m| m.info.is_still()) {
        let look = theirs.get(m.id);
        let is = |x: &&&Arc<MediaItem>| alike(x, m) && look.as_ref().is_none_or(|l| !taken.contains(&x.id) && ours.get(x.id).is_none_or(|o| o.is(l)));
        if let Some(x) = stills.iter().find(is) {
            if look.is_some() {
                taken.insert(x.id);
            }
            out.insert(m.id, x.id);
        }
    }
    out
}
/// Takes the timelines, media, stills and groups of another project into this one, in a bin of their own. Ids never collide; media that are
/// here already (the same file, used the same way) are used again.
pub fn absorb(p: &mut Project, mut other: Project, name: &str) -> Absorbed {
    let mut out = Absorbed::default();
    let unknown: Vec<String> = crate::colour_ids::unknown(&other).into_iter().map(|u| u.id).collect();
    let by = p.next_id.max(1);
    shift_ids(&mut other, by);
    let fresh = other.up_to_date();
    p.next_id = p.next_id.max(other.next_id);
    let mut same = same_photos(p, &other);
    let bin = p.new_id();
    out.bin = bin;
    p.bins.push(Bin { id: bin, name: name.into(), ..Default::default() });
    for mut b in other.bins {
        // what was in the other one's trash stays there
        if b.trash {
            b.trash = false;
            b.off = true;
        }
        if b.parent == 0 {
            b.parent = bin;
        }
        p.bins.push(b);
    }
    for f in std::mem::take(&mut other.media_fields) {
        if crate::drawn::field(p, &f.name).is_none() {
            p.media_fields.push(f)
        }
    }
    let shown: std::collections::HashSet<Id> = p.sequences.albums().flat_map(|q| &q.video).flat_map(|t| &t.clips).map(|c| c.media).collect();
    let mut heard = 0;
    for m in other.media.into_inner().into_values() {
        let is = same.get(&m.id).copied();
        if let Some(x) = p.media.values_mut().find(|x| is.map_or_else(|| !m.info.is_still() && alike(x, &m), |i| i == x.id)) {
            same.insert(m.id, x.id);
            out.media_shared += 1;
            // (as it was developed when it left its last album)
            if m.photo.is_some() && x.photo.is_none() && !shown.contains(&x.id) {
                Arc::make_mut(x).photo = m.photo.clone()
            }
            // what was heard in it comes along where nothing was heard here
            let here = |t: &Transcript| x.transcripts.iter().position(|o| (o.stream, &o.language) == (t.stream, &t.language));
            let new: Vec<_> = m.transcripts.iter().filter(|t| here(t).is_none()).cloned().collect();
            heard += m.transcripts.iter().filter(|t| here(t).is_some_and(|i| x.transcripts[i] != **t)).count();
            if !new.is_empty() {
                Arc::make_mut(x).transcripts.extend(new);
            }
            let measured: Vec<_> = m.measured.iter().filter(|h| !x.measured.iter().any(|o| o.stream == h.stream)).cloned().collect();
            if !measured.is_empty() {
                Arc::make_mut(x).measured.extend(measured);
            }
            let seen: Vec<_> = m.seen.iter().filter(|s| !x.seen.iter().any(|o| o.kind == s.kind)).cloned().collect();
            if !seen.is_empty() {
                let x = Arc::make_mut(x);
                x.seen.extend(seen);
                x.seen.sort_by_key(|s| s.kind as u8);
            }
            // sound that was recorded with it, where none is known here
            if x.synced.is_empty() && !m.synced.is_empty() {
                Arc::make_mut(x).synced = m.synced.clone();
            }
            if x.mattes.is_empty() && !m.mattes.is_empty() {
                Arc::make_mut(x).mattes = m.mattes.clone();
            }
            continue;
        }
        let mut m = MediaItem::clone(&m);
        if m.bin == 0 {
            m.bin = bin;
        }
        out.media_added.push(m.id);
        p.media.insert(m.id, Arc::new(m));
    }
    for s in other.sequences.into_values() {
        let mut s = Sequence::clone(&s);
        if s.bin == 0 {
            s.bin = bin;
        }
        out.timelines.push(s.id);
        p.sequences.insert(s.id, Arc::new(s));
    }
    for c in other.comps.into_values() {
        let mut c = Comp::clone(&c);
        if c.bin == 0 {
            c.bin = bin;
        }
        p.comps.insert(c.id, Arc::new(c));
    }
    p.stills.extend(other.stills);
    p.groups.extend(other.groups);
    let mut recipes = 0;
    changed(&mut p.story, |s| {
        for (k, v) in &other.story.recipes {
            match s.recipes.get(k) {
                None => drop(s.recipes.insert(k.clone(), v.clone())),
                Some(o) => recipes += (o != v) as usize,
            }
        }
        for (k, v) in &other.story.variants {
            s.variants.insert(*k, v.clone());
        }
    });
    changed(&mut p.scores, |s| s.extend(other.scores.iter().cloned()));
    redirect_media(p, &same);
    p.renew(&fresh);
    remember(p, &other.luts);
    crate::own_spaces::remember(p, &other.spaces);
    crate::own_spaces::came(p, unknown);
    // deliverables that its clips are trimmed for, where nothing here has their name
    for t in &other.targets {
        if p.target(&t.name).is_none() && p.targets.len() < crate::trims::MOST {
            p.targets.push(t.clone())
        }
    }
    if p.active_sequence == 0 {
        p.active_sequence = other.active_sequence;
    }
    let mut left = |n: usize, what: &str| {
        if n > 0 {
            out.left_out.push(format!("{n} {what}"));
        }
    };
    left(other.camera_rules.iter().filter(|r| !p.camera_rules.contains(r)).count(), "camera rules (the rules of this project apply)");
    left(heard, "transcripts of media that are here with their own words");
    left(recipes, "recipes (those of this project with their names apply)");
    left(other.queue.len(), "render jobs");
    left(other.snapshots.len(), "snapshots");
    if other.color != p.color {
        out.left_out.push("its colour settings (those of this project apply)".into());
    }
    out
}

/// What LUTs held when they were chosen, of those that nothing is known of here.
fn remember(p: &mut Project, luts: &[LutFile]) {
    for l in luts {
        if p.luts.iter().all(|x| x.path != l.path) {
            p.luts.push(l.clone())
        }
    }
}

// ------------------------------------------------------------------ coming home
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Returned {
    /// Timelines whose work came home.
    pub updated: Vec<Id>,
    pub added: Vec<Id>,
    pub removed: Vec<Id>,
    /// Timelines that were changed on both sides: the returned one is beside it, (here, returned).
    pub beside: Vec<(Id, Id)>,
    pub media_added: Vec<Id>,
    /// Things that both sides changed: what is here was kept.
    pub kept: Vec<String>,
}
/// A project that left as `base`, was worked on elsewhere (`theirs`) and comes home to `ours`. What only one side changed is taken from that
/// side; a timeline that both changed comes beside the one that is here. Media stay linked to the files that are here.
pub fn come_home(ours: &mut Project, base: &Project, mut theirs: Project) -> Returned {
    let mut out = Returned::default();
    // ids that the other side gave out since it left may mean something else here by now
    let clash = ours.next_id > base.next_id;
    let offset = if clash { ours.next_id - base.next_id } else { 0 };
    let given = theirs.next_id;
    if offset > 0 {
        move_new_ids(&mut theirs, base.next_id, offset);
    }
    if theirs.next_id > ours.next_id {
        ours.origins.adopt(&theirs.origins, base.next_id, given, offset);
        ours.next_id = theirs.next_id
    }
    // media: what was judged about them travels, the files are those that are here
    for (id, t) in &theirs.media {
        match (ours.media.get(id).cloned(), base.media.get(id)) {
            (Some(o), b) => {
                let mut n = MediaItem::clone(t);
                (n.path, n.proxy_path, n.info, n.replaced, n.offline) = (o.path.clone(), o.proxy_path.clone(), o.imported().clone(), None, o.offline);
                // sound and pictures are those of the original
                let was = b.map(|b| {
                    let mut b = MediaItem::clone(b);
                    (b.path, b.proxy_path, b.info, b.replaced, b.offline) = (o.path.clone(), o.proxy_path.clone(), o.imported().clone(), None, o.offline);
                    b
                });
                let (changed, mine) = (was.as_ref() != Some(&n), was.as_ref() != Some(&*o));
                if changed && mine && n != *o {
                    out.kept.push(format!("media:{id} {}", o.name));
                } else if changed && n != *o {
                    ours.media.insert(*id, Arc::new(n));
                }
            }
            // removed here meanwhile, but still in use there
            (None, Some(_)) | (None, None) => {
                out.media_added.push(*id);
                ours.media.insert(*id, t.clone());
            }
        }
    }
    for b in &theirs.bins {
        if !ours.bins.iter().any(|x| x.id == b.id) {
            ours.bins.push(b.clone());
        }
    }
    for f in &theirs.media_fields {
        if crate::drawn::field(ours, &f.name).is_none() {
            ours.media_fields.push(f.clone())
        }
    }
    for g in &theirs.groups {
        match (ours.groups.iter().position(|x| x.id == g.id), base.groups.iter().find(|x| x.id == g.id)) {
            (None, _) => ours.groups.push(g.clone()),
            (Some(i), Some(b)) if b != g => {
                if ours.groups[i] == *b || ours.groups[i] == *g {
                    ours.groups[i] = g.clone();
                } else {
                    out.kept.push(format!("grade group '{}'", ours.groups[i].name));
                }
            }
            _ => {}
        }
    }
    for s in &theirs.stills {
        if !ours.stills.iter().any(|x| x.id == s.id) {
            ours.stills.push(s.clone());
        }
    }
    if theirs.scores.iter().any(|s| !ours.scores.iter().any(|x| x.id == s.id)) {
        let mine = ours.scores.clone();
        Arc::make_mut(&mut ours.scores).extend(theirs.scores.iter().filter(|s| !mine.iter().any(|x| x.id == s.id)).cloned())
    }
    for f in &theirs.writing.fonts {
        if !ours.writing.fonts.contains(f) && !base.writing.fonts.contains(f) {
            ours.writing.fonts.push(f.clone())
        }
    }
    theirs.writing.words.iter().filter(|w| !base.writing.knows(w)).for_each(|w| drop(ours.writing.teach(w, true)));
    // a network that was chosen there, where nobody has chosen another one here
    for f in theirs.networks.keys().chain(base.networks.keys()).collect::<std::collections::BTreeSet<_>>() {
        let (o, t, b) = (ours.networks.get(f), theirs.networks.get(f), base.networks.get(f));
        match t {
            _ if t == b || o == t => {}
            _ if o != b => out.kept.push(format!("the network for {f}")),
            Some(n) => _ = ours.networks.insert(f.clone(), n.clone()),
            None => _ = ours.networks.remove(f),
        }
    }
    // the word of people: what was written down there and is not here comes, what was taken back there goes, and what both changed stays as it is here
    for c in &theirs.consents {
        let (o, b) = (ours.consents.iter().position(|x| x.id == c.id), base.consents.iter().find(|x| x.id == c.id));
        match (o, b) {
            (None, None) => ours.consents.push(c.clone()),
            // (both wrote one down under the same number: theirs is another one)
            (Some(i), None) if ours.consents[i] != *c => {
                let id = ours.new_id();
                ours.consents.push(Consent { id, ..c.clone() })
            }
            (Some(i), Some(b)) if ours.consents[i] == *b && c != b => ours.consents[i] = c.clone(),
            (Some(i), Some(b)) if ours.consents[i] != *b && c != b && ours.consents[i] != *c => out.kept.push(format!("the record that {} agreed", c.who)),
            _ => {}
        }
    }
    for b in base.consents.iter().filter(|b| !theirs.consents.iter().any(|t| t.id == b.id)) {
        match ours.consents.iter().position(|o| o.id == b.id) {
            Some(i) if ours.consents[i] == *b => _ = ours.consents.remove(i),
            Some(_) => out.kept.push(format!("the record that {} agreed", b.who)),
            None => {}
        }
    }
    // (in the order in which they were written down, here and there: the last one written decides)
    crate::decisions::in_order(ours);
    remember(ours, &theirs.luts);
    crate::own_spaces::remember(ours, &theirs.spaces);
    crate::own_spaces::came(ours, crate::colour_ids::unknown(&theirs).into_iter().map(|u| u.id).collect::<Vec<_>>());
    if theirs.color != base.color {
        if ours.color == base.color {
            ours.color = theirs.color.clone();
        } else if ours.color != theirs.color {
            out.kept.push("colour settings".into());
        }
    }
    for (id, t) in &theirs.sequences {
        match (ours.sequences.get(id).cloned(), base.sequences.get(id)) {
            (None, None) => {
                ours.sequences.insert(*id, t.clone());
                out.added.push(*id);
            }
            (Some(o), Some(b)) if o == *b || o == *t => {
                if o != *t {
                    ours.sequences.insert(*id, t.clone());
                    out.updated.push(*id);
                }
            }
            (Some(_), Some(b)) if t == b => {}
            // deleted here, worked on there: work is never lost
            (None, Some(b)) if t != b => {
                ours.sequences.insert(*id, t.clone());
                out.added.push(*id);
            }
            (None, Some(_)) => {}
            (Some(o), _) => {
                // both sides went on: the returned one comes beside, with ids of its own
                let mut n = Sequence::clone(t);
                n.id = ours.new_id();
                n.name = format!("{} (returned)", o.name);
                fresh(ours, &mut n);
                out.beside.push((*id, n.id));
                ours.sequences.insert(n.id, Arc::new(n));
            }
        }
    }
    for (id, b) in &base.sequences {
        if !theirs.sequences.contains_key(id) && ours.sequences.get(id).is_some_and(|o| o == b) {
            // nested elsewhere: it stays
            let used = ours.sequences.values().any(|s| s.tracks().any(|t| t.clips.iter().any(|c| c.is_nested() && c.sequence == *id)));
            if !used {
                ours.sequences.remove(id);
                out.removed.push(*id);
            }
        }
    }
    changed(&mut ours.story, |s| {
        three_way(&mut s.recipes, &base.story.recipes, &theirs.story.recipes, |k| out.kept.push(format!("recipe {k}")));
        three_way(&mut s.variants, &base.story.variants, &theirs.story.variants, |k| out.kept.push(format!("what timeline:{k} follows")));
    });
    three_way(&mut ours.comps, &base.comps, &theirs.comps, |k| out.kept.push(format!("composition comp:{k}")));
    // removed on one side and still shown on the other: work is never lost
    for id in comps_kept(ours) {
        if !ours.comps.contains_key(&id) {
            if let Some(c) = theirs.comps.get(&id).or_else(|| base.comps.get(&id)) {
                ours.comps.insert(id, c.clone());
            }
        }
    }
    if !ours.sequences.contains_key(&ours.active_sequence) {
        ours.active_sequence = ours.sequences.keys().next().copied().unwrap_or(0);
    }
    out
}
/// What only the other side changed is taken from there; `kept` hears what both did.
fn three_way<K: Ord + Clone, V: Clone + PartialEq>(ours: &mut BTreeMap<K, V>, base: &BTreeMap<K, V>, theirs: &BTreeMap<K, V>, mut kept: impl FnMut(&K)) {
    for k in base.keys().chain(theirs.keys().filter(|k| !base.contains_key(k))) {
        let (b, t) = (base.get(k), theirs.get(k));
        if t == b || ours.get(k) == t {
            continue;
        }
        if ours.get(k) != b {
            kept(k);
            continue;
        }
        match t {
            Some(t) => drop(ours.insert(k.clone(), t.clone())),
            None => drop(ours.remove(k)),
        }
    }
}
/// New ids for everything in a copied timeline (its own is given already).
pub fn fresh(p: &mut Project, s: &mut Sequence) {
    let before: Vec<ClipRef> = s.tracks().flat_map(|t| &t.clips).cloned().collect();
    s.markers.iter_mut().for_each(|m| m.id = p.new_id());
    if let Some(g) = s.grade.take() {
        s.grade = Some(Arc::new(crate::edit::fresh_grade(p, &g)));
    }
    s.master_fx.iter_mut().for_each(|e| e.id = p.new_id());
    s.picture_fx_mut().for_each(|e| crate::edit::fresh_fx(p, e));
    crate::mixing::fresh(p, s);
    let mut links: BTreeMap<Id, Id> = BTreeMap::new();
    let mut now = std::collections::HashMap::new();
    for t in s.tracks_mut() {
        let t = Arc::make_mut(t);
        let was = std::mem::replace(&mut t.id, p.new_id());
        now.insert(was, t.id);
        t.afx.iter_mut().for_each(|e| e.id = p.new_id());
        for c in &mut t.clips {
            let c = Arc::make_mut(c);
            crate::edit::fresh_ids(p, c);
            if c.link != 0 {
                c.link = *links.entry(c.link).or_insert_with(|| p.new_id());
            }
        }
    }
    crate::duck::follow(s, &now);
    crate::links::follow_tracks(s, &now);
    crate::links::follow_timeline(&before, s);
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::validate::validate;
    fn project() -> Project {
        let mut p = Project { name: "P".into(), ..Default::default() };
        let b = p.new_id();
        p.bins.push(Bin { id: b, name: "day 1".into(), ..Default::default() });
        let m = p.add_media(MediaItem { name: "m".into(), path: "/m".into(), bin: b, ..Default::default() });
        let g = Grade { nodes: vec![Node { id: p.new_id(), windows: vec![Window { id: p.new_id(), ..Default::default() }], ..Default::default() }], ..Default::default() };
        let gid = p.new_id();
        p.groups.push(GradeGroup { id: gid, name: "g".into(), pre: Some(Arc::new(g.clone())), post: None, ..Default::default() });
        let l = p.new_id();
        let clip = |p: &mut Project| Clip { id: p.new_id(), link: l, media: m, group: gid, dur: FrameRate::default().from_frame(50), grade: Some(Arc::new(g.clone())), fx: vec![Effect::new(p.new_id(), "glow")], markers: vec![Marker { id: p.new_id(), ..Default::default() }], ..Default::default() };
        let (v, a) = (clip(&mut p), clip(&mut p));
        let t = |p: &mut Project, k, c| Arc::new(Track { id: p.new_id(), kind: k, clips: vec![Arc::new(c)], ..Default::default() });
        let (v, a) = (t(&mut p, TrackKind::Video, v), t(&mut p, TrackKind::Audio, a));
        let mk = Marker { id: p.new_id(), ..Default::default() };
        let s = p.add_sequence(Sequence { name: "cut".into(), bin: b, video: vec![v], audio: vec![a], markers: vec![mk], ..Default::default() });
        let n = Clip { id: p.new_id(), kind: ClipKind::Compound, sequence: s, dur: FrameRate::default().from_frame(20), ..Default::default() };
        let n = t(&mut p, TrackKind::Video, n);
        p.add_sequence(Sequence { name: "outer".into(), video: vec![n], ..Default::default() });
        let st = p.new_id();
        p.stills.push(Still { id: st, name: "s".into(), grade: Arc::new(g), ..Default::default() });
        assert_eq!(validate(&p), Vec::<String>::new());
        p
    }
    /// What a composition was made of goes along: its ids, media and timelines are the new ones.
    #[test]
    fn what_compositions_were_made_of_goes_up_too() {
        let mut p = project();
        let s = *p.sequences.iter().find(|s| s.1.name == "cut").unwrap().0;
        let clip = p.sequences[&s].video[0].clips[0].id;
        let (_, c) = crate::edit::comp_of_clips(&mut p, s, &[clip], "").unwrap();
        let before = p.comps[&c].clone();
        let mut q = p.clone();
        shift_ids(&mut q, 1000);
        assert_eq!(validate(&q), Vec::<String>::new());
        let g = q.comps[&(c + 1000)].clone();
        assert_eq!(g.made.as_ref().unwrap().iter().map(|n| (n.id, n.media)).collect::<Vec<_>>(), before.made.as_ref().unwrap().iter().map(|n| (n.id + 1000, n.media + 1000)).collect::<Vec<_>>());
        crate::edit::reset_comp(&mut q, c + 1000).unwrap();
        assert_eq!(q.comps[&(c + 1000)].nodes, g.nodes);
        // a loader whose media are gone shows nothing, also when it is made again
        let m = before.nodes[0].media;
        unload_media(&mut p, &[m]);
        assert_eq!(p.comps[&c].made.as_ref().unwrap()[0].media, 0);
    }
    /// Every number that is an id went up: what is left of the old ones is found by shifting back.
    #[test]
    fn ids_go_up_everywhere() {
        let p = project();
        let mut q = p.clone();
        shift_ids(&mut q, 1000);
        assert_eq!(validate(&q), Vec::<String>::new());
        let min = q.media.keys().chain(q.sequences.keys()).min().copied().unwrap();
        assert!(min > 1000 && q.next_id == p.next_id + 1000);
        // all numbers below `id`, `media`, `link` … in the text are above 1000
        let v = serde_json::to_value(&q).unwrap();
        fn look(v: &serde_json::Value, key: &str, bad: &mut Vec<String>) {
            match v {
                serde_json::Value::Object(o) => o.iter().for_each(|(k, x)| look(x, k, bad)),
                serde_json::Value::Array(a) => a.iter().for_each(|x| look(x, key, bad)),
                serde_json::Value::Number(n) if ["id", "media", "link", "sequence", "group", "bin", "parent", "active_sequence", "inputs", "key_in", "source_clip"].contains(&key) => {
                    if n.as_u64().is_some_and(|x| x != 0 && x < 1000) {
                        bad.push(format!("{key} {n}"))
                    }
                }
                _ => {}
            }
        }
        let mut bad = vec![];
        look(&v, "", &mut bad);
        assert_eq!(bad, Vec::<String>::new());
    }
    #[test]
    fn another_project_is_taken_in() {
        let mut p = project();
        let before = p.clone();
        let mut o = project();
        o.name = "other".into();
        let mut x = MediaItem::clone(o.media.values().next().unwrap());
        x.path = "/other.mov".into();
        x.id = o.new_id();
        o.add_media(x);
        o.camera_rules.push(CameraRule { matches: "nlog".into(), ..Default::default() });
        let r = absorb(&mut p, o, "other");
        assert_eq!(validate(&p), Vec::<String>::new());
        assert_eq!((r.timelines.len(), r.media_added.len(), r.media_shared), (2, 1, 1));
        assert_eq!(p.sequences.len(), 4);
        assert!(r.left_out.iter().any(|l| l.contains("camera rules")));
        // what was here is as it was
        for (k, s) in &before.sequences {
            assert_eq!(p.sequences[k], *s);
        }
        // the shared clip uses the media that was here
        let m = *before.media.keys().next().unwrap();
        let s = &p.sequences[&r.timelines[0]];
        assert!(s.tracks().all(|t| t.clips.iter().all(|c| c.media == m)));
        assert!(p.bins.iter().any(|b| b.id == r.bin && b.name == "other"));
    }
    #[test]
    fn work_comes_home() {
        let base = project();
        let ids: Vec<Id> = base.sequences.keys().copied().collect();
        let rename = |p: &mut Project, id: Id, n: &str| p.seq_mut(id).unwrap().name = n.into();
        // elsewhere: one timeline renamed, media named by the package, a new marker
        let mut theirs = base.clone();
        rename(&mut theirs, ids[0], "cut 2");
        let mid = theirs.new_id();
        theirs.seq_mut(ids[0]).unwrap().markers.push(Marker { id: mid, t: Time::SECOND, ..Default::default() });
        for m in theirs.media.values_mut() {
            let m = Arc::make_mut(m);
            m.path = "/elsewhere/proxy.mov".into();
            m.rating = 4;
        }
        // here: untouched
        let mut ours = base.clone();
        let r = come_home(&mut ours, &base, theirs.clone());
        assert_eq!((r.updated.as_slice(), r.beside.len(), r.kept.len()), (&ids[..1], 0, 0));
        let m = ours.media.values().next().unwrap();
        assert_eq!((m.path.as_str(), m.rating), ("/m", 4), "judged there, the file is here");
        assert_eq!(validate(&ours), Vec::<String>::new());
        // here: the same timeline changed, and ids given out meanwhile
        let mut ours = base.clone();
        rename(&mut ours, ids[0], "cut mine");
        let id = ours.new_id();
        ours.seq_mut(ids[0]).unwrap().markers.push(Marker { id, ..Default::default() });
        let r = come_home(&mut ours, &base, theirs);
        assert_eq!(validate(&ours), Vec::<String>::new());
        assert_eq!((r.updated.len(), r.beside.len()), (0, 1));
        assert_eq!(ours.sequences[&ids[0]].name, "cut mine");
        assert_eq!(ours.sequences[&r.beside[0].1].name, "cut mine (returned)");
        assert_eq!(ours.sequences[&r.beside[0].1].markers.len(), 2);
    }
    /// The right eye of a recording of both eyes is a media item: it goes along when ids go up, and when another item takes its place
    /// (Unite media). A job of photos names its photos.
    #[test]
    fn the_right_eye_and_the_photos_of_a_job_go_along() {
        let mut p = project();
        let left = *p.media.keys().next().unwrap();
        let mut r = MediaItem::clone(&p.media[&left]);
        (r.id, r.path) = (p.new_id(), "/r".into());
        let right = p.add_media(r.clone());
        (r.id, r.path) = (p.new_id(), "/r copy".into());
        let copy = p.add_media(r);
        Arc::make_mut(p.media.get_mut(&left).unwrap()).decode.right_eye = Some(crate::around::RightEye { media: right, offset: Time(7) });
        let (s, clip) = p.sequences.values().find(|s| s.name == "cut").map(|s| (s.id, s.video[0].clips[0].id)).unwrap();
        let id = p.new_id();
        p.queue.push(RenderJob { id, sequence: s, photos: Some(PhotoJob { clips: vec![clip], ..Default::default() }), ..Default::default() });
        let eye = |p: &Project, m: Id| p.media[&m].decode.right_eye.map(|r| (r.media, r.offset));
        let mut q = p.clone();
        shift_ids(&mut q, 1000);
        assert_eq!(eye(&q, left + 1000), Some((right + 1000, Time(7))));
        assert_eq!(q.queue[0].photos.as_ref().unwrap().clips, [clip + 1000]);
        redirect_media(&mut p, &[(right, copy)].into());
        assert_eq!(eye(&p, left), Some((copy, Time(7))));
    }
    #[test]
    fn unchanged_work_changes_nothing() {
        let base = project();
        let mut ours = base.clone();
        assert_eq!(come_home(&mut ours, &base, base.clone()), Returned::default());
        assert_eq!(ours, base);
    }
}
