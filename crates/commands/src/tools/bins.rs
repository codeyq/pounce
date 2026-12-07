//! Bins as files: a bin with everything in it, taken to another project. What is in the file is a project of its own (the same format, so that
//! every rule for reading one applies), with only what the bin holds and what that needs; what comes in is merged like any project.
use super::*;
use pn_engine::carry::needs;
use pn_model::{merge, serialize};
use crate::files::BIN;
use std::collections::BTreeSet;
use std::path::Path;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "bin_file", title: "Bins as files", zh: "素材箱文件", core: false, ro: false, destr: false, idem: false, ops: &["export", "import", "contents"],
            desc: "A bin taken to another project, with the bins in it. op=export(bin, path) writes a .pouncebin file: the bins, their media (what is known of them: names, marks, ratings, notes, colour; the recordings stay where they are), their timelines and compositions, and what those need from elsewhere in the project (nested timelines, media, compositions, grade groups, colour spaces of one's own) ; contents(path) what is in such a file, nothing changes ; import(path, parent?) puts its bins into this project as one step: ids never collide, media that are here already (the same file, used the same way) are used again and stay in the bin they are in; recordings that are not where they were are offline until they are relinked. A smart bin takes its search along, not what it shows. Render jobs, snapshots and colour settings of the project are not in the file.",
            schema: || obj(json!({"bin": st("Bin id or name."), "path": st("The .pouncebin file."), "parent": st("Bin that the imported ones go into (default: the main one)."), "overwrite": boolean("Replace a file that exists.")})), run }.into(),
    ]
}
/// The bin and the bins below it.
fn below(p: &Project, bin: Id) -> BTreeSet<Id> {
    let mut seen = BTreeSet::from([bin]);
    loop {
        let more: Vec<Id> = p.bins.iter().filter(|b| seen.contains(&b.parent) && !seen.contains(&b.id)).map(|b| b.id).collect();
        if more.is_empty() {
            return seen;
        }
        seen.extend(more);
    }
}
/// A project with the bin and what it needs. What lies in other bins here lies in this one there.
pub(super) fn alone(p: &Project, bin: Id) -> Result<Project> {
    let root = p.bins.iter().find(|b| b.id == bin).with_context(|| format!("no bin:{bin}"))?;
    ensure!(!root.trash, "the Trash is not saved to a file");
    let bins = below(p, bin);
    let own: Vec<Id> = p.sequences.values().filter(|s| bins.contains(&s.bin)).map(|s| s.id).collect();
    let comps: BTreeSet<Id> = p.comps.values().filter(|c| bins.contains(&c.bin)).map(|c| c.id).collect();
    let media: BTreeSet<Id> = p.media.values().filter(|m| bins.contains(&m.bin)).map(|m| m.id).collect();
    of_these(p, &root.name, bin, bins, own, comps, media)
}
/// A project with these things of the pool and what they need.
pub(super) fn some(p: &Project, items: &[String]) -> Result<Project> {
    let (mut bins, mut own, mut comps, mut media) = (BTreeSet::new(), vec![], BTreeSet::new(), BTreeSet::new());
    for x in items {
        let (kind, id) = x.split_once(':').and_then(|(k, i)| Some((k, i.parse::<Id>().ok()?))).with_context(|| format!("'{x}' is no address: use media:7, timeline:3, bin:2 or comp:4"))?;
        match kind {
            "media" if p.media.contains_key(&id) => drop(media.insert(id)),
            "timeline" if p.sequences.contains_key(&id) => own.push(id),
            "comp" if p.comps.contains_key(&id) => drop(comps.insert(id)),
            "bin" if p.bins.iter().any(|b| b.id == id && !b.trash) => bins.extend(below(p, id)),
            _ => bail!("there is no {x} that can be copied"),
        }
    }
    own.extend(p.sequences.values().filter(|s| bins.contains(&s.bin) && s.bin != 0).map(|s| s.id).filter(|i| !own.contains(i)).collect::<Vec<_>>());
    comps.extend(p.comps.values().filter(|c| c.bin != 0 && bins.contains(&c.bin)).map(|c| c.id));
    media.extend(p.media.values().filter(|m| m.bin != 0 && bins.contains(&m.bin)).map(|m| m.id));
    of_these(p, &p.name, 0, bins, own, comps, media)
}
fn of_these(p: &Project, name: &str, bin: Id, bins: BTreeSet<Id>, own: Vec<Id>, mut comps: BTreeSet<Id>, mut media: BTreeSet<Id>) -> Result<Project> {
    let mut timelines = if own.is_empty() { Default::default() } else { needs::reached(p, &own) };
    // compositions show media and timelines; those may hold compositions again
    loop {
        let shown: Vec<Id> = comps.iter().filter_map(|c| p.comp(*c)).flat_map(|c| c.sources().1).collect();
        let roots: Vec<Id> = timelines.iter().copied().chain(shown).collect();
        if roots.is_empty() {
            break;
        }
        let t = needs::reached(p, &roots);
        let c: BTreeSet<Id> = comps.iter().copied().chain(needs::comps(p, &t.iter().copied().collect::<Vec<_>>())).collect();
        if (t.len(), c.len()) == (timelines.len(), comps.len()) {
            break;
        }
        (timelines, comps) = (t, c);
    }
    // an empty list would mean every timeline
    if !timelines.is_empty() {
        media.extend(needs::uses(p, &timelines.iter().copied().collect::<Vec<_>>()).into_keys());
    }
    media.extend(comps.iter().filter_map(|c| p.comp(*c)).flat_map(|c| c.sources().0));
    // the sounds, the mattes and the right eyes beside them, and beside those
    loop {
        let beside = |m: &MediaItem| m.synced.iter().map(|s| s.media).chain(m.mattes.iter().map(|a| a.media)).chain(m.decode.right_eye.map(|e| e.media)).collect::<Vec<_>>();
        let with: Vec<Id> = media.iter().filter_map(|m| p.media.get(m)).flat_map(|m| beside(m)).filter(|i| !media.contains(i)).collect();
        if with.is_empty() {
            break;
        }
        media.extend(with);
    }
    let groups: BTreeSet<Id> = timelines.iter().filter_map(|t| p.seq(*t)).flat_map(|s| s.tracks()).flat_map(|t| &t.clips).map(|c| c.group).filter(|g| *g != 0).collect();
    let home = |b: &mut Id| {
        if !bins.contains(b) {
            *b = bin
        }
    };
    let mut q = Project {
        next_id: p.next_id,
        uuid: String::new(),
        name: name.into(),
        default_rate: p.default_rate,
        color: p.color.clone(),
        bins: p.bins.iter().filter(|b| bins.contains(&b.id)).map(|b| Bin { parent: if b.id == bin || !bins.contains(&b.parent) { 0 } else { b.parent }, ..b.clone() }).collect(),
        groups: p.groups.iter().filter(|g| groups.contains(&g.id)).cloned().collect(),
        ..Default::default()
    };
    for m in media.iter().filter_map(|m| p.media.get(m)) {
        let mut m = m.clone();
        if !bins.contains(&m.bin) {
            home(&mut Arc::make_mut(&mut m).bin)
        }
        q.media.insert(m.id, m);
    }
    for s in timelines.iter().filter_map(|t| p.seq(*t)) {
        let mut s = s.clone();
        if !bins.contains(&s.bin) {
            home(&mut Arc::make_mut(&mut s).bin)
        }
        q.sequences.insert(s.id, s);
    }
    for c in comps.iter().filter_map(|c| p.comp(*c)) {
        let mut c = c.clone();
        if !bins.contains(&c.bin) {
            home(&mut Arc::make_mut(&mut c).bin)
        }
        q.comps.insert(c.id, c);
    }
    // the colour spaces of one's own that it names
    pn_model::own_spaces::settle(&mut q);
    let bad = pn_model::validate::validate(&q);
    ensure!(bad.is_empty(), "this cannot be taken alone: {}", bad.iter().take(3).cloned().collect::<Vec<_>>().join("; "));
    Ok(q)
}
/// The bins that a file brings, at the top.
fn read(f: &Path) -> Result<Project> {
    ensure!(BIN.contains(&file_ext(&f.to_string_lossy()).as_str()), "{} is no file of a bin: its name ends in .pouncebin; projects come in with project_package(op=merge)", f.display());
    let q = serialize::load_project(f).with_context(|| format!("cannot read {}", f.display()))?;
    ensure!(q.bins.iter().any(|b| b.parent == 0 && !b.trash), "there is no bin in {}", f.display());
    Ok(q)
}
fn counts(q: &Project) -> Value {
    json!({"bins": q.bins.len(), "media": q.media.len(), "timelines": q.sequences.len(), "compositions": q.comps.len(), "offline": q.media.values().filter(|m| m.offline).count()})
}
/// Takes the bins of a file into `p`, below `parent`. Returns what came, and the bins at its top.
pub(super) fn take(p: &mut Project, q: Project, parent: Id) -> (merge::Absorbed, Vec<Id>) {
    let r = merge::absorb(p, q, "");
    // they come in a bin of their own: theirs go where they are wanted, and that one again
    let wrap = r.bin;
    let tops: Vec<Id> = p.bins.iter().filter(|b| b.parent == wrap).map(|b| b.id).collect();
    for b in p.bins.iter_mut().filter(|b| b.parent == wrap) {
        b.parent = parent
    }
    let at = tops.first().copied().unwrap_or(parent);
    for m in p.media.values_mut().filter(|m| m.bin == wrap) {
        Arc::make_mut(m).bin = at
    }
    for s in p.sequences.values_mut().filter(|s| s.bin == wrap) {
        Arc::make_mut(s).bin = at
    }
    for c in p.comps.values_mut().filter(|c| c.bin == wrap) {
        Arc::make_mut(c).bin = at
    }
    p.bins.retain(|b| b.id != wrap);
    // two of one name side by side are told apart
    for t in &tops {
        let names: BTreeSet<String> = p.bins.iter().filter(|b| b.parent == parent && b.id != *t).map(|b| b.name.clone()).collect();
        if let Some(b) = p.bins.iter_mut().find(|b| b.id == *t && names.contains(&b.name)) {
            b.name = (2..).map(|n| format!("{} {n}", b.name)).find(|n| !names.contains(n)).unwrap_or_default()
        }
    }
    (r, tops)
}
/// What is said of the colour spaces of one's own in what comes; the settings of the file do not come.
pub(super) fn spaces_told(q: &Project) -> Vec<String> {
    let mut r = q.clone();
    (r.color, r.camera_rules) = (Default::default(), vec![]);
    (r.queue, r.draft) = (vec![], Default::default());
    crate::spaces_came::lines(&pn_model::own_spaces::taken_with(&q.spaces, &pn_model::own_spaces::of_project(&r)))
}
/// "2 recipes (…)", as files of other applications say it.
pub(super) fn left_out(l: &str) -> String {
    let n = l.split_once(' ').and_then(|(n, what)| Some((n.parse::<usize>().ok()?, what)));
    let (count, what) = n.unwrap_or((1, l));
    pn_interchange::Warning { outcome: pn_interchange::Outcome::Dropped, what: what.into(), count, first: String::new() }.to_string()
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    Ok(match a.op() {
        "export" => {
            let bin = media::bin_of(&p, a.get("bin").context("'bin' is required")?)?;
            let f = crate::files::target(a, BIN)?;
            let q = alone(&p, bin)?;
            let text = serialize::project_bytes(&q, f.parent())?;
            crate::files::put(app, a, &f, text.as_bytes())?;
            super::ograf::not_along(&q);
            with(counts(&q), json!({"path": f, "bytes": text.len(), "name": q.name}))
        }
        "contents" => {
            let q = read(&abs_path(a.need("path")?))?;
            let of = |b: Id| (q.media.values().filter(|m| m.bin == b).count(), q.sequences.values().filter(|s| s.bin == b).count());
            let rows: Vec<Value> = q.bins.iter().map(|b| {
                let (m, t) = of(b.id);
                json!({"bin": b.id, "parent": b.parent, "name": b.name, "query": b.query, "media": m, "timelines": t})
            }).collect();
            with(counts(&q), json!({"name": q.name, "list": rows}))
        }
        _ => {
            let f = abs_path(a.need("path")?);
            let q = read(&f)?;
            let parent = a.get("parent").map(|v| media::place_of(&p, v)).transpose()?.unwrap_or(0);
            ensure!(p.bins.iter().find(|b| b.id == parent).is_none_or(|b| b.query.is_empty() && !b.trash), "bins go into ordinary bins, not into a smart bin or the Trash");
            let name = q.name.clone();
            let told = spaces_told(&q);
            let ((r, tops), info) = app.mutate(a, &format!("Import bin {name}"), |p| Ok(take(p, q, parent)))?;
            let offline: Vec<String> = app.project().media.values().filter(|m| m.offline && r.media_added.contains(&m.id)).map(|m| mid(m.id)).collect();
            with(info, json!({"bins": tops.iter().map(|b| format!("bin:{b}")).collect::<Vec<_>>(), "timelines": r.timelines.iter().map(|i| format!("timeline:{i}")).collect::<Vec<_>>(), "media_added": r.media_added.iter().map(|i| mid(*i)).collect::<Vec<_>>(), "media_shared": r.media_shared, "offline": offline, "warnings": r.left_out.iter().map(|l| left_out(l)).chain(told).collect::<Vec<_>>()}))
        }
    }
    .into())
}
