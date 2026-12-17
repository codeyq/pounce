//! What was done to a photo, on its way to others: copied, kept as a preset, or taken back. It goes the way of `photo op=edit`: light, colour and effects of a photo in
//! a set are those of the set, unless it is the photo alone that is meant; a crop, what was repaired and what was painted are of one photo. Which setting is in which
//! group is said in `settings`.
pub use super::settings::PARTS;
use super::settings::{self, RAW, USUAL};
use super::*;
use pn_model::edit::{GraphOf, NodeParts};
use std::collections::{BTreeMap, HashSet};

/// What was done to a photo, or to its set.
#[derive(Clone, Debug, Default, PartialEq)]
struct Look {
    /// The corrector of the whole photo; None: nothing was done.
    node: Option<Node>,
    /// Other nodes before and behind it, in their order: single colours, masks, what was made on the Color page.
    first: Vec<Node>,
    then: Vec<Node>,
    /// Masks that were painted: they are of the photo, also in a set.
    painted: Vec<Node>,
    /// The look that lies over all of it.
    over: ColorPipeline,
    /// What it begins by, and how much of that.
    profile: Option<(profile::Profile, f32)>,
    fx: Vec<Effect>,
    /// What was repaired: of the photo, also in a set.
    repaired: Vec<Effect>,
    /// In shares of the photo, and degrees clockwise.
    crop: Option<[f64; 4]>,
    turn: f64,
    /// How it lies else, what was done about its lens.
    lies: ParamSet,
    /// Null: as the file says.
    raw: BTreeMap<&'static str, Value>,
    media: Id,
    /// How a photo came in: nothing was done to it.
    came_in: bool,
}
fn whole(n: &Node) -> bool {
    n.kind == NodeType::Corrector && !parts::is_mask(n) && !point::is_point(n) && n.inside == 0 && !settings::began(n)
}
/// A mask that begins with a stroke of a brush.
fn is_painted(n: &Node) -> bool {
    parts::is_mask(n) && n.windows.first().is_some_and(|w| w.kind == WindowType::Matte && w.outline.is_none())
}
/// Masks that begin with a stroke, and their second ranges: these are of no use without them.
fn painted_of(v: &[Node]) -> std::collections::BTreeSet<Id> {
    v.iter().filter(|n| is_painted(n)).flat_map(|n| v.iter().filter(move |k| k.id == n.id || k.id == n.key_in && parts::is_second(k))).map(|n| n.id).collect()
}
fn is_repair(e: &Effect) -> bool {
    settings::of_effect(&e.kind) == Some("repair")
}
impl Look {
    fn of(s: &Sequence, c: &Clip, m: &MediaItem, set: Option<&GradeGroup>) -> Look {
        let (g, fx) = set.map_or((&c.grade, &c.fx), |g| (&g.post, &g.fx));
        // (in the order in which the picture goes through them)
        let all = |g: &Option<std::sync::Arc<Grade>>| -> Vec<Node> { g.as_ref().map_or(vec![], |g| pn_render::grade::topo(g).into_iter().filter(|n| n.inside == 0 && !settings::began(n)).cloned().collect()) };
        let mut then = all(g);
        let mut painted: Vec<Node> = vec![];
        if set.is_some() {
            painted = all(&c.grade);
            let brush = painted_of(&painted);
            painted.retain(|n| brush.contains(&n.id))
        }
        let i = then.iter().position(whole);
        let node = i.map(|i| then.remove(i));
        let first: Vec<Node> = then.drain(..i.unwrap_or(0)).collect();
        let brush = painted_of(&then);
        painted.extend(then.extract_if(.., |n| brush.contains(&n.id)));
        let l = Lies::of(s, c, m);
        let raw = RAW.iter().filter(|_| m.is_raw_photo()).filter_map(|r| Some((r.0, decode::get(m, r.0)?))).collect();
        // what its lens left at edges is of this photo
        let mut fx: Vec<Effect> = fx.iter().filter(|e| !is_repair(e)).cloned().collect();
        if set.is_none() && sets::has(c, sets::START).is_some() {
            let _ = effects::put_lens(&mut fx, &[], &Default::default());
        }
        Look {
            node,
            first,
            then,
            painted,
            over: c.grade.as_ref().map(|g| g.pipeline.clone()).unwrap_or_default(),
            profile: m.is_raw_photo().then(|| profile::now(c)),
            fx,
            repaired: c.fx.iter().filter(|e| is_repair(e)).cloned().collect(),
            crop: Some(l.crop),
            turn: l.turn,
            lies: c.video.clone(),
            raw,
            media: m.id,
            came_in: false,
        }
    }
    /// A grade that was saved, or the one of a still. (What was painted in the photo that it is from is of that one.)
    fn saved(g: &Grade, fx: Vec<Effect>) -> Look {
        let mut then: Vec<Node> = pn_render::grade::topo(g).into_iter().filter(|n| n.inside == 0 && !settings::began(n)).cloned().collect();
        let brush = painted_of(&then);
        then.retain(|n| !brush.contains(&n.id));
        let i = then.iter().position(whole);
        let node = i.map(|i| then.remove(i));
        let first = then.drain(..i.unwrap_or(0)).collect();
        Look { node, first, then, over: g.pipeline.clone(), fx: fx.into_iter().filter(|e| !is_repair(e)).collect(), ..Default::default() }
    }
    /// Nothing: a photo as it came in.
    fn none() -> Look {
        Look { raw: RAW.iter().map(|r| (r.0, Value::Null)).collect(), came_in: true, ..Default::default() }
    }
    /// Of the photo that was copied (edit op=copy), as it was then.
    fn copied(app: &App, alone: bool) -> Result<Look> {
        let v = app.clipboard();
        let one = v["clips"].as_array().and_then(|c| c.first()).filter(|_| v["pounce"] == "clips").context("no photo was copied: edit(op=copy, clips), or name the one to take settings from")?;
        let mut c: Clip = serde_json::from_value(one["clip"].clone())?;
        crate::value::pasted(&v);
        // (copied by 0.4.x: its expressions said contrast and saturation otherwise)
        // (also from a film of minor 8 that 0.4.x opened: what came without the expression of now)
        if let Some(g) = c.grade.as_mut() {
            pn_model::older_numbers::nodes_of_04(std::sync::Arc::make_mut(g).nodes.iter_mut(), &app.project(), Some(c.id));
        }
        let all = |k: &str| v[k].as_array().cloned().unwrap_or_default();
        let m = all("media").into_iter().find(|m| m["id"] == json!(c.media)).context("what was copied is no photo")?;
        let m: MediaItem = serde_json::from_value(m)?;
        ensure!(m.info.is_still(), "'{}' is no photo", m.name);
        let g = all("groups").into_iter().find(|g| !alone && c.group != 0 && g["id"] == json!(c.group)).map(serde_json::from_value::<GradeGroup>).transpose()?;
        crate::makers::taken_of(&c, g.as_ref(), &m);
        let frame: (u32, u32) = serde_json::from_value(v["frame"].clone()).unwrap_or((2160, 2160));
        Ok(Look::of(&Sequence { width: frame.0, height: frame.1, album: true, ..Default::default() }, &c, &m, g.as_ref()))
    }
}
/// The groups of settings that are meant.
fn parts(a: &Args, usual: &'static [&'static str]) -> Result<Vec<&'static str>> {
    let w = a.strings("what");
    if let Some(x) = w.iter().find(|x| *x != "all" && !PARTS.contains(&x.as_str())) {
        bail!("what: '{x}' is none of {}, all", PARTS.join(", "))
    }
    Ok(if w.is_empty() { usual.to_vec() } else { PARTS.iter().copied().filter(|p| w.iter().any(|x| x == p || x == "all")).collect() })
}
/// How the file of a photo is developed, as far as these groups say.
fn put_raw(p: &mut Project, c: &Clip, look: &Look, parts: &[&str]) -> Result<()> {
    let media = c.media;
    if !p.media.get(&media).is_some_and(|m| m.is_raw_photo()) {
        return Ok(());
    }
    let mut v: Vec<(&str, Value)> = look.raw.iter().filter(|x| settings::of_value(x.0).is_some_and(|g| parts.contains(&g))).map(|x| (*x.0, x.1.clone())).collect();
    // (a set came in with one white balance)
    if let Some([k, t]) = p.groups.iter().find(|g| look.came_in && c.group != 0 && g.id == c.group).and_then(|g| g.white).filter(|w| (2000.0..=50_000.0).contains(&w[0]) && w[1].abs() <= 150.0) {
        v.iter_mut().for_each(|x| match x.0 {
            "raw_temperature" => x.1 = json!(k),
            "raw_tint" => x.1 = json!(t),
            _ => {}
        })
    }
    if v.is_empty() {
        return Ok(());
    }
    let m = p.media_mut(media)?;
    // (a file that has no such thing stays as it is: one that Pounce made has no corrections of a lens left to switch)
    v.retain(|x| decode::get(m, x.0).is_some());
    v.iter().try_for_each(|(k, x)| decode::set_json(m, k, x))
}
/// How a photo lies in its frame, and what its clip has else of these groups.
fn put_lies(p: &mut Project, album: Id, clip: Id, look: &Look, parts: &[&str]) -> Result<()> {
    let s = p.seq(album).cloned().context("album")?;
    let m = p.media.get(&s.clip(clip).with_context(|| format!("clip:{clip}"))?.media).cloned().with_context(|| format!("the photo of clip:{clip}"))?;
    let frame = parts.contains(&"frame");
    let old = s.clip(clip).with_context(|| format!("clip:{clip}"))?;
    let before = Lies::of(&s, old, &m);
    let of = |id: &str| settings::of_clip(id).is_some_and(|g| parts.contains(&g)) && !["crop", "crop_stays"].contains(&id);
    let ids: HashSet<String> = old.video.iter().chain(look.lies.iter()).map(|v| v.id.to_string()).filter(|id| of(id)).collect();
    if ids.is_empty() && !frame {
        return Ok(());
    }
    let c = p.clip_mut(album, clip)?;
    ids.iter().for_each(|id| c.video.take(id, &look.lies));
    let l = Lies::of(&s, c, &m);
    let r = match (frame, look.crop) {
        // a part of a lying photo may reach beyond an upright one that is turned as far: then it is the largest of its shape
        (true, r) => {
            let r = r.unwrap_or([0.0, 0.0, 1.0, 1.0]);
            if l.holds(r, look.turn) { r } else { l.largest(r[2] * l.size.0 / (r[3] * l.size.1), look.turn, (0.5, 0.5)) }
        }
        (false, _) if l.bent != before.bent => Lies { crop: before.crop, ..l }.left_of(&before, before.turn),
        _ => return Ok(()),
    };
    Lies::of(&s, c, &m).set_crop(c, r)
}
/// Effects of these groups in place of those that are there.
fn put_fx(p: &mut Project, album: Id, clip: Id, set: Id, look: &Look, parts: &[&str]) -> Result<()> {
    let of = |e: &Effect| !is_repair(e) && settings::of_effect(&e.kind).is_some_and(|g| parts.contains(&g));
    // (each is one of its own there, with the outlines that it has)
    let mut t = Clip { fx: look.fx.iter().filter(|e| of(e)).cloned().collect(), ..Default::default() };
    ed::fresh_ids(p, &mut t);
    let own = p.seq(album).and_then(|s| s.clip(clip)).cloned();
    let there = own.as_ref().is_some_and(|c| c.fx.iter().any(of));
    let lens = own.filter(|c| set == 0 && parts.contains(&"lens") && sets::has(c, sets::START).is_some()).map(|c| effects::lens(&c.fx));
    let (ids, more) = ([p.new_id(), p.new_id()], [p.new_id()]);
    let alike = |c: &Clip| if set == 0 { c.id == clip } else { c.group == set };
    let grey = look.came_in && parts.contains(&"color") && p.seq(album).is_some_and(|s| of_album(p, s).iter().any(|c| alike(c) && settings::grey(p, c)));
    let fx = match set {
        0 if t.fx.is_empty() && !there && !grey => return Ok(()),
        0 => &mut p.clip_mut(album, clip)?.fx,
        g => &mut p.groups.iter_mut().find(|x| x.id == g).with_context(|| format!("no group:{g}"))?.fx,
    };
    fx.retain(|e| !of(e));
    fx.extend(t.fx);
    // what its camera showed in black and white came in so
    if grey {
        effects::set(fx, &more, &[(&"black_and_white".to_string(), &json!(100))])?
    }
    // what its lens does is of each photo: it goes nowhere and is not taken away
    lens.map_or(Ok(()), |v| effects::put_lens(fx, &ids, &v))
}
/// What was repaired in a photo is repaired in another one, and nothing else.
fn put_repairs(p: &mut Project, album: Id, clip: Id, look: &Look) -> Result<()> {
    let mut t = Clip { fx: look.repaired.clone(), ..Default::default() };
    ed::fresh_ids(p, &mut t);
    if !t.fx.is_empty() || p.seq(album).and_then(|s| s.clip(clip)).is_some_and(|c| c.fx.iter().any(is_repair)) {
        let c = p.clip_mut(album, clip)?;
        c.fx.retain(|e| !is_repair(e));
        // (before everything else that is done to the picture)
        c.fx.splice(0..0, t.fx);
    }
    Ok(())
}
/// A node with what it has of these groups, or without it. None: nothing of it is left. (A mask, a single colour and an effect are of one group each.)
fn share(n: &Node, parts: &[&str], with: bool) -> Option<Node> {
    // (who is covered in a photo is none of its settings: it goes to no other one, and stays in this one)
    if ed::is_cover(n) {
        return (!with).then(|| n.clone());
    }
    let is = |g: &str| parts.contains(&g) == with;
    let mine = settings::of_this(n);
    if !whole(n) {
        return (n.kind == NodeType::Corrector || n.kind == NodeType::Fx).then(|| mine.iter().all(|g| is(g))).unwrap_or(!with).then(|| n.clone());
    }
    let mut n = n.clone();
    let ids: Vec<String> = n.params.iter().map(|v| v.id.to_string()).collect();
    ids.iter().filter(|id| !settings::of_node(id).is_some_and(is)).for_each(|id| n.params.reset(id));
    if !is("light") {
        (n.curves, n.shapes) = Default::default()
    }
    if !is("color") {
        (n.lut, n.lut_mix, n.warp) = (String::new(), 1.0, vec![])
    }
    (!settings::of_this(&n).is_empty()).then_some(n)
}
/// A mask for other photos: what was painted in the one that it is from is painted in each of them.
fn repainted(n: &Node, from: Id, to: &[Id]) -> Node {
    let mut n = n.clone();
    for w in n.windows.iter_mut().filter(|w| !w.paint.is_empty()) {
        let mine: Vec<_> = w.paint.drain(..).filter(|s| s.media == 0 || s.media == from).collect();
        w.paint = to.iter().flat_map(|m| mine.iter().map(|s| std::sync::Arc::new(MaskStroke { media: *m, ..MaskStroke::clone(s) }))).take(MaskStroke::MOST).collect()
    }
    n
}
/// Nodes one behind the other, behind another one (0: the source).
fn chain(p: &mut Project, album: Id, owner: Id, of: GraphOf, behind: Id, nodes: &[Node]) -> Result<()> {
    let (mut at, mut now) = (behind, std::collections::HashMap::new());
    for n in nodes {
        at = ed::paste_nodes_in(p, album, owner, of, std::slice::from_ref(n), &[], Some(at))?[0];
        // (the second range of a mask comes before it)
        if let Some(k) = now.get(&n.key_in).copied() {
            ed::mutate_graph(p, album, owner, at, |g| { crate::there::node(g, at)?.key_in = k; Ok(()) })?
        }
        now.insert(n.id, at);
    }
    Ok(())
}
/// Parameters, curves, single colours and masks of the graph that is developed. `photos`: those whose files get what was painted.
fn put_nodes(p: &mut Project, album: Id, clip: Id, set: Id, look: &Look, parts: &[&str], photos: &[Id]) -> Result<()> {
    let of = |k: &str| parts.contains(&k);
    let ids: Vec<String> = schemas::node().defs.iter().filter(|d| settings::of_node(d.id).is_some_and(of)).map(|d| d.id.to_string()).collect();
    let more = |v: &[Node]| -> Vec<Node> { v.iter().filter_map(|n| share(n, parts, true)).map(|n| repainted(&n, look.media, photos)).collect() };
    let (first, mut then) = (more(&look.first), more(&look.then));
    if set == 0 {
        then.extend(more(&look.painted))
    }
    let there = match set {
        0 => p.seq(album).and_then(|s| s.clip(clip)).and_then(|c| c.grade.clone()),
        g => p.groups.iter().find(|x| x.id == g).and_then(|g| g.post.clone()),
    };
    // nothing that comes to nothing needs no grade
    if ids.is_empty() || there.is_none() && look.node.as_ref().and_then(|n| share(n, parts, true)).is_none() && first.is_empty() && then.is_empty() {
        return Ok(());
    }
    let (owner, main) = match set {
        0 => {
            ed::mutate_grade(p, album, clip, |_| Ok(()))?;
            let g = p.seq(album).and_then(|s| s.clip(clip)).and_then(|c| c.grade.clone()).context("no grade")?;
            let n = match g.nodes.iter().find(|n| whole(n)).map(|n| n.id) {
                Some(n) => n,
                // (behind what it began with)
                None => ed::add_node(p, album, clip, NodeType::Corrector, g.nodes.iter().rfind(|n| settings::began(n)).map_or(0, |n| n.id), false, false)?,
            };
            (clip, n)
        }
        g => (g, sets::shared(p, g)?),
    };
    let own = Node::default();
    let np = NodeParts { params: Some(ids), curves: of("light"), lut: of("color"), ..Default::default() };
    ed::as_copies(|| ed::mutate_graph(p, album, owner, main, |g| ed::copy_to_node(crate::there::node(g, main)?, look.node.as_ref().unwrap_or(&own), &np, Time::ZERO, &[])))?;
    // the others that are there are left without what is of these groups
    let g = ed::graph_of(p, album, owner, GraphOf::Node(main)).context("no grade")?;
    // (of everything that was done to it nothing is left, however it was wired)
    let bare = look.came_in && ["light", "color", "detail", "masks"].into_iter().all(of);
    for n in g.nodes.iter().filter(|n| n.id != main && n.inside == 0 && !settings::began(n)) {
        match share(n, parts, false).filter(|_| !bare || ed::is_cover(n)) {
            // (a mixer goes with the last but one of what it mixes)
            None if ed::graph_of(p, album, owner, GraphOf::Node(main)).is_some_and(|g| g.node(n.id).is_none()) => {}
            None => ed::remove_node(p, album, owner, n.id)?,
            Some(x) if x != *n => ed::as_copies(|| ed::mutate_graph(p, album, owner, n.id, |g| { *crate::there::node(g, n.id)? = x; Ok(()) }))?,
            _ => {}
        }
    }
    let before = ed::graph_of(p, album, owner, GraphOf::Node(main)).and_then(|g| g.node(main)?.inputs.first().copied()).unwrap_or(0);
    chain(p, album, owner, GraphOf::Node(main), before, &first)?;
    chain(p, album, owner, GraphOf::Node(main), main, &then)
}
/// What was painted in one photo of a set.
fn put_painted(p: &mut Project, album: Id, clip: &Clip, look: &Look) -> Result<()> {
    let there: Vec<Id> = p.seq(album).and_then(|s| s.clip(clip.id)).and_then(|c| c.grade.as_ref()).map_or(vec![], |g| g.nodes.iter().filter(|n| is_painted(n)).map(|n| n.id).collect());
    there.into_iter().try_for_each(|n| ed::remove_node(p, album, clip.id, n))?;
    if look.painted.is_empty() {
        return Ok(());
    }
    ed::mutate_grade(p, album, clip.id, |_| Ok(()))?;
    let last = p.seq(album).and_then(|s| s.clip(clip.id)).and_then(|c| c.grade.as_ref()).map_or(0, |g| g.output);
    let v: Vec<Node> = look.painted.iter().map(|n| repainted(n, look.media, &[clip.media])).collect();
    chain(p, album, clip.id, GraphOf::Node(last), last, &v)
}
/// The look that lies over photos, and what they begin by.
fn put_over(p: &mut Project, album: Id, clip: Id, look: &Look, parts: &[&str]) -> Result<()> {
    let (color, light) = (parts.contains(&"color"), parts.contains(&"light"));
    if color && (look.came_in || look.profile.is_some()) {
        profile::take(p, album, clip, look.profile.as_ref())?
    }
    let now = p.seq(album).and_then(|s| s.clip(clip)).and_then(|c| c.grade.as_ref()).map(|g| g.pipeline.clone()).unwrap_or_default();
    // (a profile is of a camera, the look is not)
    let over = if profile::of(&now).or(profile::of(&look.over)).is_some() { ColorPipeline { look: look.over.look.clone(), look_mix: look.over.look_mix, ..now.clone() } } else { look.over.clone() };
    let over = ColorPipeline { hdr: if light { look.over.hdr } else { now.hdr }, ..if color { over } else { now.clone() } };
    if now == over {
        return Ok(());
    }
    ed::mutate_grade(p, album, clip, |g| { g.pipeline = over; Ok(()) })
}
/// A photo that was made of another one gets what was done to that by itself, how it began included; the frame of each stays. `same`: it shows the same view, so that what lies
/// at a place of the one is at that place of the other.
pub(super) fn like(p: &mut Project, album: Id, from: Id, to: Id, same: bool) -> Result<()> {
    let s = p.seq(album).cloned().context("album")?;
    let c = s.clip(from).with_context(|| format!("clip:{from}"))?.clone();
    let mut look = Look::of(&s, &c, p.media.get(&c.media).with_context(|| format!("media:{}", c.media))?, None);
    if !same {
        // (what was found in all of the view is found in all of the new one)
        let placed = |n: &Node| n.windows.iter().any(|w| w.outline.as_ref().is_none_or(|o| o.at.is_some()));
        for v in [&mut look.then, &mut look.first] {
            v.retain(|n| !placed(n));
            // (a second range goes with its mask)
            let keys: Vec<Id> = v.iter().map(|n| n.key_in).collect();
            v.retain(|n| !parts::is_second(n) || keys.contains(&n.id))
        }
        look.painted.clear();
        look.repaired.clear()
    }
    for (label, v) in [sets::START, profile::NEUTRAL].into_iter().filter_map(|l| Some((l, sets::has(&c, l)?))) {
        sets::labelled(p, album, to, label, |n| {
            n.enabled = v.enabled;
            sets::same(n, &v)
        })?
    }
    let new = p.seq(album).and_then(|s| s.clip(to)).with_context(|| format!("clip:{to}"))?.clone();
    put_raw(p, &new, &look, &PARTS[..USUAL])?;
    put_fx(p, album, to, 0, &look, &PARTS[..USUAL])?;
    // what the lens left at edges is there as well
    if same && sets::has(&c, sets::START).is_some() {
        let ids = [p.new_id(), p.new_id()];
        effects::put_lens(&mut p.clip_mut(album, to)?.fx, &ids, &effects::lens(&c.fx))?
    }
    put_nodes(p, album, to, 0, &look, &PARTS[..USUAL], &[new.media])?;
    put_repairs(p, album, to, &look)?;
    ed::mutate_grade(p, album, to, |g| { g.pipeline = look.over.clone(); Ok(()) })
}
/// A photo looks otherwise than its set does: light, colour or detail of its own. (How it began, what evened it, its frame, what was painted or repaired in it are no difference.)
pub fn differs(p: &Project, c: &Clip) -> bool {
    let look = |g: &&'static str| !["masks", "frame", "repair"].contains(g);
    let node = |n: &Node| n.enabled && crate::strip::does(n) && settings::of_this(n).iter().any(|g| look(&g)) || parts::is_mask(n) && n.enabled && !is_painted(n) && !parts::is_second(n);
    let effect = |e: &Effect| e.enabled && !sets::began(c, e) && settings::of_effect(&e.kind).is_some_and(|g| look(&g));
    c.group != 0 && p.groups.iter().any(|g| g.id == c.group) && (c.grade.iter().flat_map(|g| &g.nodes).any(node) || c.fx.iter().any(effect))
}
/// A photo that comes into a set looks as the set does: light, colour and effects of its own go, and its file is developed as that of `like`. What is of one photo stays (its
/// frame, what was painted and repaired in it). The first photo of a new set (`like` itself) gives the set what it has.
pub(super) fn as_the_set(p: &mut Project, album: Id, clip: Id, like: Id, set: Id) -> Result<()> {
    let s = p.seq(album).cloned().context("album")?;
    let of = |id: Id| -> Result<(ClipRef, Look)> {
        let c = s.clip(id).with_context(|| format!("clip:{id}"))?.clone();
        let m = p.media.get(&c.media).with_context(|| format!("media:{}", c.media))?;
        Ok((c.clone(), Look::of(&s, &c, m, None)))
    };
    let (usual, (c, own), (_, like_)) = (&PARTS[..USUAL], of(clip)?, of(like)?);
    if clip == like {
        put_fx(p, album, clip, set, &own, usual)?;
        put_nodes(p, album, clip, set, &own, usual, &[c.media])?
    } else {
        put_raw(p, &c, &like_, usual)?;
        put_over(p, album, clip, &like_, usual)?
    }
    put_fx(p, album, clip, 0, &Look::default(), usual)?;
    put_nodes(p, album, clip, 0, &Look::default(), usual, &[c.media])?;
    put_painted(p, album, &c, &own)
}
/// A photo of a set has what the whole set had when it was like `then` (its clip, the frame of its album, its file, the set): how its file is developed, the look over it and
/// what it begins by. What is of one photo stays.
pub(super) fn with_the_set(p: &mut Project, album: Id, c: &Clip, (then, frame, m, set): (&Clip, (u32, u32), &MediaItem, &GradeGroup)) -> Result<()> {
    let look = Look::of(&Sequence { width: frame.0, height: frame.1, album: true, ..Default::default() }, then, m, Some(set));
    put_raw(p, c, &look, &PARTS[..USUAL])?;
    put_over(p, album, c.id, &look, &PARTS[..USUAL])
}
/// What another program did to a photo.
pub(super) struct Took<'a> {
    pub node: Node,
    pub masks: Vec<Node>,
    pub fx: Vec<Effect>,
    pub crop: [f64; 4],
    pub turn: f64,
    pub raw: &'a [(&'static str, Value)],
}
/// It takes the place of what was done to the photo by itself here; what was repaired stays, and how the photo began.
pub(super) fn took(p: &mut Project, album: Id, c: &Clip, t: Took) -> Result<()> {
    let mut lies = ParamSet::default();
    lies.set_f(schemas::clip_video(), "rotation", t.turn as f32)?;
    let look = Look { node: Some(t.node), then: t.masks, fx: t.fx, crop: Some(t.crop), turn: t.turn, lies, raw: t.raw.iter().cloned().collect(), media: c.media, ..Default::default() };
    let parts: Vec<&str> = PARTS.iter().copied().filter(|k| *k != "repair").collect();
    put_raw(p, c, &look, &parts)?;
    put_lies(p, album, c.id, &look, &parts)?;
    put_fx(p, album, c.id, 0, &look, &parts)?;
    put_nodes(p, album, c.id, 0, &look, &parts, &[c.media])
}
/// What was painted over the masks of a set in one photo is there in one that was made of it.
pub(super) fn paint_too(p: &mut Project, set: Id, from: Id, to: Id) {
    let Some(g) = p.groups.iter_mut().find(|g| g.id == set) else { return };
    g.graphs_mut().for_each(|g| ed::painted_too(g, from, to, false))
}
fn onto(app: &App, c: &Ctx, a: &Args, label: &str, look: &Look, parts: &[&'static str], first: &dyn Fn(&mut Project)) -> Result<Out> {
    let p0 = app.project();
    let list = photos(&p0, a)?;
    ensure!(!list.is_empty(), "there is no photo in it");
    let alone = a.bool("alone") == Some(true);
    let has = |k: &str| parts.contains(&k);
    // what is of one photo stays with those that are named
    let mates = if alone || parts.iter().all(|k| matches!(*k, "frame" | "repair")) { vec![] } else { sets::mates(&p0, &list) };
    let (_, info) = app.mutate(a, label, |p| {
        first(p);
        if look.came_in && has("frame") {
            on_its_side(p, &list, values::By::ZERO)?;
        }
        let mut done = HashSet::new();
        for (s, c) in &list {
            put_raw(p, c, look, parts)?;
            put_lies(p, s.id, c.id, look, parts)?;
            if has("repair") {
                put_repairs(p, s.id, c.id, look)?
            }
            let set = if alone { 0 } else { c.group };
            if set == 0 || done.insert(set) {
                let named: Vec<Id> = list.iter().filter(|x| x.1.id == c.id || set != 0 && x.1.group == set).map(|x| x.1.media).collect();
                put_fx(p, s.id, c.id, set, look, parts)?;
                put_nodes(p, s.id, c.id, set, look, parts, &named)?
            }
            if set != 0 && has("masks") {
                put_painted(p, s.id, c, look)?
            }
        }
        for (s, c) in list.iter().chain(&mates).filter(|_| has("color") || has("light")) {
            put_over(p, s.id, c.id, look, parts)?
        }
        // how camera RAW is developed is said in each of its files
        mates.iter().try_for_each(|x| put_raw(p, &x.1, look, parts))
    })?;
    if !app.rehearsing(a) && (has("masks") || has("frame")) {
        parts::find(app, c, &list.iter().chain(&mates).map(|x| (x.0.id, x.1.id)).collect::<Vec<_>>())
    }
    let mut o = json!({"photos": list.iter().map(|x| cid(x.1.id)).collect::<Vec<_>>(), "what": parts});
    if !mates.is_empty() {
        o["changed_with_their_group"] = json!(mates.iter().map(|x| cid(x.1.id)).collect::<Vec<_>>())
    }
    Ok(with(info, o).into())
}
/// Settings of another photo, or of the one that was copied.
pub(super) fn paste(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let alone = a.bool("alone") == Some(true);
    // what was saved says nothing of the lens and the frame of a photo
    const SAVED: [&str; 5] = ["light", "color", "detail", "effects", "masks"];
    let look = match a.str("from") {
        None => Look::copied(app, alone)?,
        Some(still) if still.starts_with("still:") => {
            let (p, id) = (app.project(), a.id("from")?);
            let s = p.stills.iter().find(|s| s.id == id).ok_or_else(|| crate::there::no_still(&p, id))?;
            let frame = photos(&p, a)?.first().map_or((2160, 2160), |x| (x.0.width, x.0.height));
            return onto(app, c, a, "Apply still", &Look::saved(&s.grade_for(frame), vec![]), &parts(a, &SAVED)?, &|_| ());
        }
        Some(path) if std::path::Path::new(path).extension().is_some_and(|e| e == color::SAVED_EXT) => {
            let (g, fx, spaces) = color::saved(path, &app.project())?;
            let look = Look::saved(&g, fx);
            return onto(app, c, a, "Apply grade", &look, &parts(a, &SAVED)?, &|p| crate::spaces_came::with_grade(p, &g, &spaces));
        }
        Some(from) => {
            let mut v = json!({"ids": [from]});
            if let Some(x) = a.get("album") {
                v["album"] = x.clone()
            }
            let p = app.project();
            let (s, c) = photos(&p, &Args::new(v)?)?.pop().with_context(|| format!("from: {from} is no photo of an album"))?;
            let m = p.media.get(&c.media).with_context(|| format!("media:{}", c.media))?;
            let set = p.groups.iter().find(|g| !alone && c.group != 0 && g.id == c.group);
            crate::makers::taken_of(&c, set, m);
            Look::of(&s, &c, m, set)
        }
    };
    onto(app, c, a, "Paste settings", &look, &parts(a, &PARTS[..USUAL])?, &|_| ())
}
/// As it came in. (What makes camera RAW look like the picture of its camera, and what evened a set, is how it came in.)
pub(super) fn reset(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    onto(app, c, a, "Reset photos", &Look::none(), &parts(a, PARTS)?, &|_| ())
}
/// A saved or copied grade on clips. Of a photo it is put over how that began (what its camera showed, the light that its set was evened to), and what was painted in it stays.
pub(in crate::tools) fn dress(p: &mut Project, seq: Id, clips: &[Id], g: &Grade, from: Option<Time>) -> Result<()> {
    let album = p.seq(seq).is_some_and(|s| s.album);
    let was: Vec<ClipRef> = clips.iter().filter(|_| album).filter_map(|c| p.seq(seq)?.clip(*c).cloned()).filter(|c| p.media.get(&c.media).is_some_and(|m| m.info.is_still())).collect();
    ed::set_grade(p, seq, clips, g, from)?;
    for c in was {
        let now = |p: &Project| p.seq(seq).and_then(|s| s.clip(c.id)).and_then(|c| c.grade.clone());
        for n in now(p).iter().flat_map(|g| &g.nodes).filter(|n| settings::began(n)) {
            ed::remove_node(p, seq, c.id, n.id)?
        }
        let old: Vec<Node> = c.grade.as_ref().map_or(vec![], |g| pn_render::grade::topo(g).into_iter().filter(|n| n.inside == 0).cloned().collect());
        let (began, rest): (Vec<Node>, Vec<Node>) = old.into_iter().partition(settings::began);
        chain(p, seq, c.id, GraphOf::Node(0), 0, &began)?;
        let last = now(p).map_or(0, |g| g.output);
        let brush = painted_of(&rest);
        chain(p, seq, c.id, GraphOf::Node(last), last, &rest.into_iter().filter(|n| brush.contains(&n.id)).collect::<Vec<_>>())?
    }
    Ok(())
}
/// What is kept of a photo for others: all that is done to it, by its set too. What was repaired, and what its lens left at edges, is of this photo.
pub(in crate::tools) fn kept(p: &Project, seq: &Sequence, c: &Clip) -> Result<(Option<Grade>, Vec<Effect>)> {
    let set = p.groups.iter().find(|g| c.group != 0 && g.id == c.group);
    let mut q = p.clone();
    if set.is_some_and(|g| g.pre.is_some() || g.post.is_some()) {
        // (of the photo what does nothing would stand before what the set does)
        let idle = |n: &&Node| whole(n) && **n == Node { id: n.id, pos: n.pos, inputs: n.inputs.clone(), ..Default::default() };
        for n in c.grade.iter().flat_map(|g| &g.nodes).filter(idle) {
            ed::remove_node(&mut q, seq.id, c.id, n.id)?
        }
        ed::collapse_groups(&mut q, seq.id, &[c.id])?;
    }
    let g = q.seq(seq.id).and_then(|s| s.clip(c.id)).and_then(|c| c.grade.as_deref().cloned());
    let mut fx: Vec<Effect> = set.map_or(vec![], |g| g.fx.clone());
    fx.retain(|e| !c.fx.iter().any(|x| x.kind == e.kind));
    fx.extend(c.fx.iter().filter(|e| !is_repair(e)).cloned());
    if sets::has(c, sets::START).is_some() {
        let _ = effects::put_lens(&mut fx, &[], &Default::default());
    }
    Ok((g, fx))
}
/// Effects that a saved grade brings along, in place of those of their kind.
pub(in crate::tools) fn dress_effects(p: &mut Project, seq: Id, clip: Id, fx: &[Effect]) -> Result<()> {
    let mut t = Clip { fx: fx.to_vec(), ..Default::default() };
    ed::fresh_ids(p, &mut t);
    let c = p.clip_mut(seq, clip)?;
    c.fx.retain(|e| !fx.iter().any(|x| x.kind == e.kind));
    c.fx.extend(t.fx);
    Ok(())
}
/// The project with a photo and its set as they came in, the frame of the photo as it is now: what "before" means.
pub fn before(p: &Project, album: Id, clip: Id) -> Result<Project> {
    let (mut q, look) = (p.clone(), Look::none());
    // (a lens that is set straight moves what is in the frame)
    let parts: Vec<&str> = PARTS.iter().copied().filter(|k| *k != "frame").collect();
    let c = p.seq(album).and_then(|s| s.clip(clip)).cloned().with_context(|| format!("clip:{clip}"))?;
    put_raw(&mut q, &c, &look, &parts)?;
    put_repairs(&mut q, album, clip, &look)?;
    put_fx(&mut q, album, clip, 0, &look, &parts)?;
    if let Some(g) = q.clip_mut(album, clip)?.grade.as_mut().map(std::sync::Arc::make_mut) {
        g.pipeline = ColorPipeline::default();
        // (who is covered is covered in it too)
        g.nodes.iter_mut().filter(|n| !settings::began(n) && !ed::is_cover(n)).for_each(|n| n.enabled = false)
    }
    if let Some(g) = q.groups.iter_mut().find(|g| c.group != 0 && g.id == c.group) {
        (g.pre, g.post, g.fx) = (None, None, vec![])
    }
    Ok(q)
}
/// Second ones of photos, each right behind it, in no set: they look the same and go their own way from there.
pub(super) fn double(app: &App, a: &Args) -> Result<Out> {
    let p0 = app.project();
    let list = photos(&p0, a)?;
    ensure!(!list.is_empty(), "there is no photo in it");
    let (made, info) = app.mutate(a, "Duplicate photos", |p| {
        let mut made = vec![];
        for (s, c0) in &list {
            let payload = ed::copy_clips(p, s.id, &[c0.id])?;
            let at = p.seq(s.id).and_then(|s| s.clip(c0.id)).map(|c| c.end()).with_context(|| format!("clip:{}", c0.id))?;
            let new = ed::paste_clips(p, s.id, &payload, at, ed::PlaceMode::Insert, 0)?;
            let id = *new.first().context("nothing was made")?;
            // the light that its file is developed for, how it is turned and what is said of it are its own as well
            let media = ed::second(p, c0.media);
            p.clip_mut(s.id, id)?.media = media;
            // the effects of the set become its own, as its light and colour do
            let fx = p.groups.iter().find(|g| c0.group != 0 && g.id == c0.group).map(|g| g.fx.clone()).unwrap_or_default();
            ed::collapse_groups(p, s.id, &[id])?;
            let mut t = Clip { fx, ..Default::default() };
            ed::fresh_ids(p, &mut t);
            let c = p.clip_mut(s.id, id)?;
            c.fx.extend(t.fx);
            // (what was painted in it, over the masks of its set as well)
            c.grade.iter_mut().chain(&mut c.versions).for_each(|g| ed::painted_too(g, c0.media, media, true));
            made.push((c0.id, id))
        }
        Ok(made)
    })?;
    Ok(with(info, json!({"photos": made.iter().map(|(of, id)| json!({"clip": cid(*id), "of": cid(*of)})).collect::<Vec<_>>()})).into())
}
