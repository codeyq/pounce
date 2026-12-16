//! What a grade as a file leaves out (E-3), by name and count: as exports of timelines say it.
use super::*;
use pn_model::edit as ed;
use pn_color as pc;
use pn_interchange::{Outcome, Warning, cdl};
use pn_model::schemas::fx_flags::{ANIMATES, GENERATIVE, PIXELWISE, TEMPORAL};

/// One line for each kind, in order of the first.
#[derive(Default)]
pub(super) struct Leaves(Vec<Warning>);
impl Leaves {
    fn add(&mut self, outcome: Outcome, what: impl Into<String>, n: usize, at: &str) {
        let what = what.into();
        if n == 0 {
            return;
        }
        match self.0.iter_mut().find(|w| w.outcome == outcome && w.what == what) {
            Some(w) => w.count += n,
            None => self.0.push(Warning { outcome, what, count: n, first: at.into() }),
        }
    }
    fn dropped(&mut self, what: impl Into<String>, n: usize, at: &str) {
        self.add(Outcome::Dropped, what, n, at)
    }
    /// A table of a file that is farther from its grade than one can see (color-lut-export): of how many points, and by how much at most.
    pub(super) fn far(&mut self, n: usize, worst: f64) {
        // (rounded up: one of 1.04 is not "up to 1.0")
        let up = (worst * 10.0).ceil() / 10.0;
        self.add(Outcome::Approximated, format!("a LUT of {n} points is up to {up:.1} ΔE2000 from the grade"), 1, "")
    }
    /// Into an answer; nothing when all of it was written.
    pub fn tell(self, o: &mut Value) {
        if !self.0.is_empty() {
            o["warnings"] = json!(self.0.iter().map(|w| w.to_string()).collect::<Vec<_>>())
        }
    }
}
const KEYS: &str = "keyframes of a grade: the values at the start of the clip are written";
fn control(id: &str) -> String {
    format!("grading control '{}'", schemas::node().def(id).map_or(id, |d| d.en))
}
fn place(c: &Clip) -> String {
    format!("{} '{}'", cid(c.id), c.name)
}
/// Values of a node that do something, with their names.
fn set(n: &Node) -> impl Iterator<Item = &str> {
    n.params.iter().filter(|v| !n.params.is_off(&v.id) && (v.keys.is_some() || !n.params.is_default(&v.id))).map(|v| &*v.id)
}
/// One of the graphs that a clip is graded by.
pub(super) struct Part<'a> {
    /// As it is rendered: one graph, with compound nodes and layers as what they do.
    grade: std::borrow::Cow<'a, Grade>,
    layers: usize,
    /// What its nodes are addressed under: the clip, or the group.
    owner: String,
    /// " of the group 'Look' (after)"; nothing for the clip's own.
    of: String,
}
impl<'a> Part<'a> {
    fn of(g: &'a Grade, owner: String, of: String) -> Self {
        Part { grade: ed::compound::flat(g), layers: ed::compound::on(g).filter(|n| g.layers.contains(&n.id)).count(), owner, of }
    }
}
/// What a clip is graded by, in the order of the picture: its group's grade before, its own nodes, its group's grade after.
pub(super) fn parts<'a>(p: &'a Project, c: &'a Clip) -> Vec<Part<'a>> {
    let group = p.groups.iter().find(|g| c.group != 0 && g.id == c.group);
    let side = |side: &str, g: &'a GradeGroup, x: &'a Option<Arc<Grade>>| x.as_deref().map(|x| Part::of(x, format!("group:{}", g.id), format!(" of the group '{}' ({side})", g.name)));
    let own = c.own_grade().map(|g| Part::of(g, c.id.to_string(), String::new()));
    let before = group.and_then(|g| side("before", g, &g.pre));
    before.into_iter().chain(own).chain(group.and_then(|g| side("after", g, &g.post))).collect()
}
impl Part<'_> {
    /// The nodes on the way to the output, in the order of the picture.
    fn reached(&self) -> Vec<&Node> {
        let mut on: std::collections::HashSet<Id> = Default::default();
        let mut todo = vec![self.grade.output];
        while let Some(n) = todo.pop().and_then(|i| self.grade.node(i)) {
            if on.insert(n.id) {
                todo.extend(n.inputs.iter().chain([&n.key_in]).copied().filter(|i| *i != 0))
            }
            todo.retain(|i| !on.contains(i));
        }
        let order = pn_model::edit::topo_order(&self.grade).unwrap_or_default();
        order.iter().filter(|i| on.contains(i)).filter_map(|i| self.grade.node(*i)).collect()
    }
    /// Those that change it: on, and not neutral.
    fn used(&self) -> Vec<&Node> {
        self.reached().into_iter().filter(|n| n.enabled && does(n) && !ed::compound::is_made(n.id)).collect()
    }
}
fn does(n: &Node) -> bool {
    n.kind == NodeType::Fx || set(n).next().is_some() || n.bends() || !n.lut.is_empty()
}
/// What the group of a clip does to its picture, in words; None: nothing.
pub(super) fn of_group(p: &Project, c: &Clip) -> Option<String> {
    let g = p.groups.iter().find(|g| c.group != 0 && g.id == c.group)?;
    let sides: Vec<String> = [("before", &g.pre), ("after", &g.post)]
        .into_iter()
        .filter_map(|(side, x)| {
            let x = Part::of(x.as_deref()?, String::new(), String::new());
            let mut names: Vec<String> = vec![];
            for n in x.used() {
                let mut add = |s: String| if !names.contains(&s) { names.push(s) };
                set(n).for_each(|id| add(schemas::node().def(id).map_or(id, |d| d.en).to_string()));
                (n.bends()).then(|| add("curves".into()));
                (!n.windows.is_empty()).then(|| add("windows".into()));
                (!n.lut.is_empty()).then(|| add(format!("LUT {}", n.lut)));
                (n.kind == NodeType::Fx).then(|| add(format!("effect {}", n.fx)));
            }
            let more = names.len().saturating_sub(8);
            names.truncate(8);
            if more > 0 {
                names.push(format!("{more} more"))
            }
            (!names.is_empty()).then(|| format!("{side}: {}", names.join(", ")))
        })
        .collect();
    (!sides.is_empty()).then(|| format!("the group '{}' (group:{}) grades it too ({})", g.name, g.id, sides.join("; ")))
}
/// A grade was taken from clips: what is taken is their own nodes; of which a group does the rest is said.
pub(super) fn group_is_not_taken(p: &Project, c: &Clip, what: &str) {
    if let Some(g) = of_group(p, c).filter(|_| pn_model::actor() != "person") {
        crate::value::warn(format!("{what} clip:{}'s own nodes; {g}, which is not in it", c.id))
    }
}
/// The same of attributes from the clipboard.
pub(super) fn pasted(p: &Project, clipboard: &Value) {
    let of = clipboard["clips"].as_array().into_iter().flatten().find(|i| i["track"] != "audio").map(|i| &i["clip"]);
    if let Some(c) = of.filter(|_| clipboard["project"] == *p.uuid) {
        let c = Clip { id: c["id"].as_u64().unwrap_or(0), group: c["group"].as_u64().unwrap_or(0), ..Default::default() };
        group_is_not_taken(p, &c, "what is pasted are")
    }
}
/// Clips got another grade of their own: their group goes on.
pub(super) fn group_goes_on(p: &Project, clips: &[Id]) {
    if pn_model::actor() == "person" {
        return;
    }
    let mut seen: Vec<Id> = vec![];
    for c in clips.iter().filter_map(|id| p.sequences.having_id(*id).find_map(|s| s.clip(*id))) {
        if let Some(g) = of_group(p, c).filter(|_| !seen.contains(&c.group)) {
            seen.push(c.group);
            let n = clips.iter().filter_map(|id| p.sequences.having_id(*id).find_map(|s| s.clip(*id))).filter(|k| k.group == c.group).count();
            crate::value::warn(format!("clip:{}{}: {g}, and goes on with it", c.id, if n > 1 { format!(" and {} more", n - 1) } else { String::new() }))
        }
    }
}
/// The correction of a clip, and the nodes that it is of: all of them where they are one CDL together, else the first corrector of its own that does
/// something, else the first of its group's before, else after.
pub(super) fn cdl(p: &Project, c: &Clip) -> (Option<String>, pc::cdl::Cdl) {
    let all = parts(p, c);
    if let [x] = &all[..]
        && let Some(d) = whole(p, &x.grade)
    {
        let nodes: Vec<String> = x.used().iter().map(|n| format!("node:{}/{}", x.owner, n.id)).collect();
        return (Some(nodes.join(", ")).filter(|n| !n.is_empty()), pc::cdl::Cdl { slope: d.slope, offset: d.offset, power: d.power, sat: d.sat });
    }
    let mut order: Vec<&Part> = all.iter().filter(|x| x.of.is_empty()).collect();
    order.extend(all.iter().filter(|x| !x.of.is_empty()));
    let hit = order.iter().find_map(|x| Some((x, x.used().into_iter().find(|n| n.kind == NodeType::Corrector)?)));
    match hit {
        Some((x, n)) => (Some(format!("node:{}/{}", x.owner, n.id)), super::color::node_cdl(n)),
        None => (None, Default::default()),
    }
}
/// All that grades a clip is one CDL.
pub(super) fn is_cdl(p: &Project, c: &Clip) -> bool {
    matches!(&parts(p, c)[..], [x] if whole(p, &x.grade).is_some())
}
/// The whole grade as a CDL, in the space that the project works in.
pub(super) fn whole(p: &Project, g: &Grade) -> Option<cdl::Cdl> {
    let grey = pn_render::grade::pivot_auto(pc::space(&p.color.working)) as f64;
    cdl::whole(g, Some(grey))
}
/// Clips inside of a compound or multicam clip that have a grade.
fn graded_inside(p: &Project, c: &Clip, seen: &mut Vec<Id>) -> usize {
    if !c.is_nested() || seen.contains(&c.sequence) {
        return 0;
    }
    seen.push(c.sequence);
    let Some(s) = p.seq(c.sequence) else { return 0 };
    let own = parts_do(s.grade.as_deref());
    own as usize + s.video.iter().flat_map(|t| &t.clips).map(|k| parts(p, k).iter().any(|x| !x.used().is_empty()) as usize + graded_inside(p, k, seen)).sum::<usize>()
}
/// LUT files that something is made with, and what is wrong with them.
fn faults(all: Vec<String>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for l in all {
        if let Some(why) = pn_engine::needs::lut_fault(&l).filter(|_| !out.iter().any(|o| o.0 == l)) {
            out.push((l, why))
        }
    }
    out
}
fn luts_in(x: &Part) -> Vec<String> {
    x.used().into_iter().flat_map(|n| [n.lut.clone(), if n.kind == NodeType::Fx && n.fx == "lut" { n.params.text("path").to_string() } else { String::new() }]).collect()
}
fn luts_of(p: &Project, c: &Clip) -> Vec<(String, String)> {
    let m = p.read_by(c).filter(|_| c.kind == ClipKind::Media);
    let pipe = p.resolve_pipeline(c.own_grade().map(|g| &**g), m.as_deref());
    let mut all: Vec<String> = vec![pipe.lut.to_string(), pipe.look.to_string()];
    all.extend(parts(p, c).iter().flat_map(luts_in));
    all.extend(c.fx.iter().filter(|f| f.enabled && f.kind == "lut").map(|f| f.params.text("path").to_string()));
    // the nodes of compositions, as `pn_engine::needs` looks at them
    for n in pn_engine::carry::needs::comps_of(p, c).into_iter().filter_map(|g| p.comp(g)).flat_map(|g| g.all_nodes()).filter(|n| n.enabled) {
        all.push(n.lut.to_string());
        if n.kind == "fx.lut" {
            all.push(n.params.text("path").to_string())
        }
    }
    faults(all)
}
/// The clips, and those inside of what they show.
fn inside<'a>(p: &'a Project, clips: impl IntoIterator<Item = &'a ClipRef>) -> Vec<&'a ClipRef> {
    let mut out: Vec<&ClipRef> = clips.into_iter().collect();
    let (mut i, mut seen) = (0, vec![]);
    while let Some(c) = out.get(i).copied() {
        i += 1;
        if c.is_nested() && !seen.contains(&c.sequence) {
            seen.push(c.sequence);
            out.extend(p.seq(c.sequence).into_iter().flat_map(|s| &s.video).flat_map(|t| &t.clips).filter(|c| c.enabled))
        }
    }
    out
}
/// What was looked at is shown without LUTs that are not there: which, and where. "What" was done with it: "measured".
pub(super) fn without_luts<'a>(p: &'a Project, clips: impl IntoIterator<Item = &'a ClipRef>, what: &str) {
    if pn_model::actor() == "person" {
        return;
    }
    let mut by: Vec<((String, String), Vec<Id>)> = vec![];
    for c in inside(p, clips) {
        for l in luts_of(p, c) {
            match by.iter_mut().find(|b| b.0 == l) {
                Some(b) => b.1.push(c.id),
                None => by.push((l, vec![c.id])),
            }
        }
    }
    for ((l, why), c) in by {
        let more = if c.len() > 1 { format!(" and {} more", c.len() - 1) } else { String::new() };
        crate::value::warn(format!("the LUT {l} {why}: clip:{}{more} {what} without it; lut(op=import) or choose another one", c[0]))
    }
}
/// What lies at a time of a timeline, and its own grade.
pub(super) fn without_luts_at(p: &Project, s: &Sequence, t: Time, what: &str) {
    let at: Vec<&ClipRef> = s.video.iter().filter_map(|x| x.at(t)).map(|x| x.1).filter(|c| c.enabled && t < c.end()).collect();
    without_luts(p, at, what);
    let own = s.grade.as_deref().map(|g| luts_in(&Part::of(g, String::new(), String::new()))).unwrap_or_default();
    for (l, why) in faults(own).into_iter().filter(|_| pn_model::actor() != "person") {
        crate::value::warn(format!("the LUT {l} {why}: '{}' (timeline:{}) {what} without it; lut(op=import) or choose another one", s.name, s.id))
    }
}
/// A file would be made without them.
pub(super) fn luts_are_there(p: &Project, c: &Clip) -> Result<()> {
    if let Some((l, why)) = luts_of(p, c).first() {
        bail!("the LUT {l} {why}: what is made of clip:{} would be without it; lut(op=import) or choose another one. Nothing was written", c.id)
    }
    Ok(())
}
/// Something grades the clip: its own nodes, or its group's.
pub(super) fn graded(p: &Project, c: &Clip) -> bool {
    parts(p, c).iter().any(|x| !x.used().is_empty())
}
fn parts_do(g: Option<&Grade>) -> bool {
    g.is_some_and(|g| !Part::of(g, String::new(), String::new()).used().is_empty())
}
/// What a colour decision list cannot say: one correction of slope, offset, power and saturation.
pub(super) fn of_cdl(p: &Project, s: &Sequence, clips: &[&ClipRef]) -> Leaves {
    let mut out = Leaves::default();
    for c in clips {
        let at = &place(c);
        let taken = cdl(p, c).0;
        let all = matches!(&parts(p, c)[..], [x] if whole(p, &x.grade).is_some());
        for x in parts(p, c) {
            let of = &x.of;
            if all {
                out.add(Outcome::Approximated, format!("layers of a grade{of}: written as one correction"), x.layers, at)
            } else {
                out.dropped(format!("layers of a grade{of}"), x.layers, at)
            }
            for n in x.used().into_iter().filter(|_| !all) {
                if taken.as_deref() == Some(&*format!("node:{}/{}", x.owner, n.id)) {
                    for id in set(n).filter(|id| !cdl::CARRIED.contains(id)) {
                        out.dropped(control(id) + of, 1, at)
                    }
                    if n.params.iter().any(|v| v.keys.is_some() && cdl::CARRIED.contains(&&*v.id)) {
                        out.add(Outcome::Approximated, KEYS, 1, at)
                    }
                    if !n.params.is_default("offset") && !n.params.is_default("gamma") {
                        out.add(Outcome::Approximated, "the offset wheel beside gamma: folded in before the power", 1, at)
                    }
                } else if of.is_empty() {
                    out.dropped("other nodes of a grade", 1, at);
                    continue;
                } else {
                    for id in set(n) {
                        out.dropped(control(id) + of, 1, at)
                    }
                    out.dropped(format!("effects inside grades{of}"), (n.kind == NodeType::Fx) as usize, at);
                }
                out.dropped(format!("curves of a grade{of}"), (n.bends()) as usize, at);
                out.dropped(format!("windows of a grade{of}"), n.windows.len(), at);
                out.dropped(format!("LUTs of nodes{of}"), !n.lut.is_empty() as usize, at);
            }
        }
        out.dropped("LUTs, looks and transforms of clips", c.own_grade().is_some_and(|g| g.pipeline != ColorPipeline::default()) as usize, at);
        out.dropped("video effects", c.fx.iter().filter(|f| f.enabled).count(), at);
        out.dropped("grades of clips inside compound clips", graded_inside(p, c, &mut vec![s.id]), at);
    }
    out.dropped("the grade of the timeline", parts_do(s.grade.as_deref()) as usize, &s.name);
    out
}
/// Grading controls that look at the place of a pixel, or at its neighbours in space or time.
fn local(id: &str) -> bool {
    matches!(id, "texture" | "clarity" | "dehaze" | "grain" | "mid_detail" | "key_blur" | "qual_clean" | "qual_grow" | "qual_inout" | "qual_clip" | "position" | "zoom" | "rotation" | "pitch" | "yaw" | "flip_h" | "flip_v" | "key_moves" | "matte" | "matte_channel" | "matte_offset") || ["blur", "sharpen", "mist", "nr_"].iter().any(|x| id.starts_with(x))
}
/// Switches of a correction that make what they switch go by how bright or how colourful it is around a place (`pn_render`'s `Work::Around`: highlights and
/// shadows that keep white and black, tones as they are seen, even slices of the colour mixer; the key of a photograph as it is seen, without its grain), and
/// what they switch: they do so only when one of that is set.
const AROUND: [(&str, &[&str]); 4] = [
    ("keep_ends", &["highlights", "shadows"]),
    ("tone_seen", &["highlights", "shadows"]),
    ("slice_even", &["slice_red", "slice_skin", "slice_yellow", "slice_green", "slice_cyan", "slice_blue", "slice_magenta", "slice_purple"]),
    ("qual_seen", &["qual_on"]),
];
/// Those of a node that go by what is around a place.
fn by_around(n: &Node) -> Vec<&'static str> {
    let set: Vec<&str> = set(n).collect();
    AROUND.iter().filter(|(x, of)| set.contains(x) && of.iter().any(|o| set.contains(o))).map(|x| x.0).collect()
}
fn colour_alone(fx: &str) -> bool {
    schemas::video_fx(fx).is_some_and(|s| s.flags & PIXELWISE != 0 && s.flags & (TEMPORAL | GENERATIVE | ANIMATES) == 0)
}
/// What is seen over the grade of a clip where it lies, beside what `of_lut` has told: adjustments above it, and where its grade is a correction alone, its effects and the
/// grade of the timeline. The grade of its group is in the file, as if it were the clip's.
pub(super) fn over(p: &Project, s: &Sequence, c: &Clip, told: Option<Leaves>) -> Leaves {
    let at = &place(c);
    let mut out = told.unwrap_or_else(|| {
        let mut out = Leaves::default();
        out.dropped("video effects", c.fx.iter().filter(|f| f.enabled).count(), at);
        out.dropped("the grade of the timeline", parts_do(s.grade.as_deref()) as usize, &s.name);
        out
    });
    let above = s.video.iter().skip_while(|t| !t.clips.iter().any(|k| k.id == c.id)).skip(1).filter(|t| !t.muted).flat_map(|t| &t.clips);
    if let Some(g) = p.groups.iter().find(|g| c.group != 0 && g.id == c.group && of_group(p, c).is_some()) {
        out.add(Outcome::Approximated, "the grade of a group: written as the clip's own", 1, &g.name)
    }
    let works = |k: &&ClipRef| k.kind == ClipKind::Adjustment && k.enabled && k.start < c.end() && k.end() > c.start && (k.fx.iter().any(|f| f.enabled) || graded(p, k));
    out.dropped("adjustment clips", above.filter(works).count(), at);
    out
}
/// A clip with all that grades it, its own nodes and those of its group, without what a LUT cannot hold, and what that is.
pub(super) fn of_lut(p: &Project, s: &Sequence, c: &Clip) -> (Clip, Leaves) {
    let mut out = Leaves::default();
    let (mut k, at) = (c.clone(), &place(c));
    out.dropped("video effects", k.fx.iter().filter(|f| f.enabled).count(), at);
    k.fx.clear();
    let bare = |g: &mut Arc<Grade>, of: &str, out: &mut Leaves| {
        let works: Vec<Id> = Part::of(g, String::new(), String::new()).reached().into_iter().map(|n| n.id).collect();
        for n in &mut Arc::make_mut(g).nodes {
            let on = n.enabled && works.contains(&n.id);
            let gone: Vec<String> = set(n).filter(|id| n.kind == NodeType::Corrector && local(id)).map(str::to_string).collect();
            for id in gone {
                // (a radius without what it is the radius of does nothing)
                if on && !matches!(&*id, "sharpen_radius" | "nr_radius" | "nr_mode" | "nr_blend" | "nr_motion" | "nr_range" | "nr_frames") {
                    out.dropped(control(&id) + of, 1, at)
                }
                n.params.reset(&id)
            }
            // a table of colours knows nothing of what is around a place: what goes by it is written as of the place alone
            for id in if n.kind == NodeType::Corrector { by_around(n) } else { vec![] } {
                if on {
                    out.dropped(format!("{}, which goes by what is around a place{of}", control(id)), 1, at)
                }
                n.params.reset(id)
            }
            if on {
                out.dropped(format!("windows of a grade{of}: the node counts for the whole picture"), n.windows.len(), at);
                if n.params.iter().any(|v| v.keys.is_some()) {
                    out.add(Outcome::Approximated, format!("keyframes of a grade{of}: the values at the start of the clip are written"), 1, at)
                }
            }
            n.windows.clear();
            if n.kind == NodeType::Fx && !colour_alone(&n.fx) {
                out.dropped(format!("effects inside grades{of}"), on as usize, at);
                n.enabled = false
            }
        }
    };
    if let Some(g) = k.grade.as_mut() {
        bare(g, "", &mut out)
    }
    let mut q = p.clone();
    if let Some(g) = q.groups.iter_mut().find(|g| c.group != 0 && g.id == c.group) {
        let name = g.name.clone();
        for (side, x) in [("before", &mut g.pre), ("after", &mut g.post)] {
            if let Some(x) = x {
                bare(x, &format!(" of the group '{name}' ({side})"), &mut out)
            }
        }
    }
    k.grade = pn_model::edit::effective_grade(&q, &k);
    k.group = 0;
    out.dropped("the grade of the timeline", parts_do(s.grade.as_deref()) as usize, &s.name);
    (k, out)
}
