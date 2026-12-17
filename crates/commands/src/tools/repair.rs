//! What is wrong with a project, and putting it right: structure, files it names, effects and fonts it needs.
use super::*;
use pn_engine::carry::{files_exist, needs};
use pn_model::places::Place;
use pn_model::validate;
use std::path::Path;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "project_check", title: "Check project", zh: "检查项目", core: false, ro: false, destr: false, idem: true, ops: &["report", "repair"],
            desc: "op=report: everything that is wrong with the open project, or with a project file (path) without opening it: structure (what opening the file would repair), media, proxies, LUTs, pictures, impulse responses and fonts that are missing, effects this version does not know, damaged snapshots, clips beyond the end of their media, comments behind the end. Every problem has a kind, the object, what is wrong and the call that puts it right. op=repair(kinds?) puts right what can be put right without a choice, as one undoable step, and tells each change; a file that is not open is not written to.",
            schema: || obj(json!({"path": st("Project file that is not open."), "kinds": strs("Only these kinds of problems: structure, proxy, effect, snapshot, beyond_media, comment.")})), run }.into(),
    ]
}
struct Problem {
    kind: &'static str,
    object: String,
    what: String,
    /// The call that helps, "" = op=repair does.
    help: String,
}
fn problem(kind: &'static str, object: impl Into<String>, what: impl Into<String>, help: impl Into<String>) -> Problem {
    Problem { kind, object: object.into(), what: what.into(), help: help.into() }
}
/// `structure`: what its structure was found to be.
fn look(p: &Project, structure: Vec<String>) -> Vec<Problem> {
    let mut v: Vec<Problem> = structure.into_iter().map(|e| problem("structure", "", e, "")).collect();
    // what was repaired when it was read comes first among the notes
    for u in pn_model::colour_ids::unknown(p) {
        v.push(problem("colour", "", u.line(), "it stays in the file; color_manage(op=spaces) lists what is known"));
    }
    let colour: Vec<String> = v.iter().filter(|x| x.kind == "colour").map(|x| x.what.clone()).collect();
    for n in p.foreign.notes[p.foreign.repairs().len()..].iter().filter(|n| !colour.contains(n)) {
        v.push(problem("newer", "", n.clone(), "open it with the Pounce that wrote it"));
    }
    let need = needs::needs(p);
    for m in p.media.values() {
        let used = need.uses.contains_key(&m.id);
        if !files_exist(m) {
            v.push(problem("media", mid(m.id), format!("{} is not at {}{}", m.name, m.path, if used { "" } else { " (no timeline uses it)" }), "media_relink(op=suggest)"));
        }
        if !m.proxy_path.is_empty() && !Path::new(&m.proxy_path).is_file() {
            v.push(problem("proxy", mid(m.id), format!("the proxy of {} is not there", m.name), ""));
        }
        if let Some([_, b]) = m.limit.filter(|l| l[1] > needs::length(m) && needs::length(m).0 > 0) {
            v.push(problem("beyond_media", mid(m.id), format!("the subclip {} ends at {} behind the end of its file", m.name, b.clock()), ""));
        }
    }
    for k in &need.missing_graphics {
        v.push(problem("graphic", "", format!("the template of the graphic {k} is not in the library of this Mac: it draws nothing"), "title(op=add, template=...) with the same template, or open the archive or the package that the project came in"));
    }
    for ((k, s), n) in pn_model::places::list(p) {
        let (kind, help) = match k {
            Place::Lut => ("lut", "lut(op=list), then grade or media settings name another one"),
            Place::Response => ("impulse_response", "fx(op=list), then param_set(target=fx:…, values={\"ir\": …}) names another one"),
            Place::Model => ("model", "comp(op=get), then param_set(target=comp:…, values={\"path\": …}) names another one"),
            Place::Picture => ("picture", "still(op=grab) again; the grade of the still is there"),
            Place::Config => ("ocio", "color_manage(op=ocio, config=...) names another one"),
            Place::Deep => ("deep", "comp(op=get), then param_set(target=comp:…, values={\"path\": …}) names others"),
            _ => continue,
        };
        if !Path::new(&s).is_file() && !pn_model::places::there(k, &s) {
            v.push(problem(kind, "", format!("{s} is not there ({n} uses)"), help));
        }
    }
    for f in need.fonts.iter().filter(|f| !f.installed) {
        v.push(problem("font", "", format!("the font {} is not installed ({} titles use it; another one stands in)", f.name, f.clips), "title(op=fonts), then title(op=set, values={\"font\": …})"));
    }
    for (i, e) in snapshots::problems(p) {
        v.push(problem("snapshot", p.snapshots[i].uid.clone(), e, ""));
    }
    for s in p.sequences.values() {
        for t in s.tracks() {
            for c in &t.clips {
                for (e, known) in c.fx.iter().map(|e| (e, schemas::video_fx(&e.kind).is_some())).chain(c.afx.iter().map(|e| (e, schemas::audio_fx(&e.kind).is_some()))) {
                    if !known {
                        v.push(problem("effect", cid(c.id), format!("the effect '{}' is not known to this version; it is kept and has no effect", e.kind), "fx(op=remove)"));
                    }
                }
                let Some(m) = p.media.get(&c.media).filter(|m| c.kind == ClipKind::Media && !m.info.is_still()) else { continue };
                let end = needs::length(m);
                let grid = m.info.video.first().map_or(Time::ZERO, |v| v.rate.frame_dur());
                if end.0 > 0 && c.source_range().1 > end + grid * 2 {
                    v.push(problem("beyond_media", cid(c.id), format!("{} shows {} behind the end of {} ({}); the last picture stands", c.name, (c.source_range().1 - end).clock(), m.name, end.clock()), format!("trim(op=resize, clip={}, edge=tail, to=…)", cid(c.id))));
                }
            }
        }
        let end = s.duration();
        for c in s.comments.iter().filter(|c| end.0 > 0 && c.t >= end) {
            v.push(problem("comment", format!("comment:{}", c.uid), format!("a comment stands at {} behind the end of {}", s.rate.timecode(s.rate.to_frame(c.t + s.start_tc), s.drop_frame), s.name), ""));
        }
    }
    v
}
fn said(v: &[Problem]) -> Vec<Value> {
    v.iter()
        .map(|p| {
            let mut o = json!({"kind": p.kind, "what": p.what});
            if !p.object.is_empty() {
                o["object"] = json!(p.object);
            }
            o["help"] = json!(if p.help.is_empty() { "project_check(op=repair)" } else { &p.help });
            o
        })
        .collect()
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let kinds = a.strings("kinds");
    const KINDS: &[&str] = &["structure", "proxy", "effect", "snapshot", "beyond_media", "comment"];
    if let Some(k) = kinds.iter().find(|k| !KINDS.contains(&k.as_str())) {
        bail!("'{k}' is no kind of problem: there is {}", KINDS.join(", "))
    }
    let want = |k: &str| kinds.is_empty() || kinds.iter().any(|x| x == k);
    if let Some(path) = a.str("path") {
        ensure!(a.op() == "report", "a file that is not open is not written to; open it (project op=open repairs it), then save it");
        let path = abs_path(path);
        let s = pn_base::bounded::text(&path, pn_base::bounded::PROJECT).with_context(|| format!("cannot read {}", path.display()))?;
        let mut p = pn_model::serialize::project_unrepaired(&s, path.parent())?;
        // what opening would put right, and say; or why it would not open it
        let known = p.minor <= FORMAT_MINOR;
        let (structure, refused) = match pn_model::load::settle(&mut p, known) {
            Ok(notes) => (p.foreign.repairs().iter().cloned().chain(notes).collect(), None),
            Err(e) => (vec![], Some(format!("{e:#}"))),
        };
        if let Some(e) = refused {
            let help = "project(op=versions) of a project with the same name, project_manager(op=library_restore) from a backup, or its autosave (project op=recover)";
            return Ok(json!({"path": path, "sound": false, "opens": false, "problems": said(&[problem("structure", "", e, help)])}).into());
        }
        let mut v = look(&p, structure);
        // a file is put right by opening it
        v.iter_mut().filter(|x| x.kind == "structure").for_each(|x| x.help = "opening it repairs it (project op=open), then save it".into());
        return Ok(json!({"path": path, "sound": v.is_empty(), "opens": true, "problems": said(&v)}).into());
    }
    app.of_what_is(|| repaired(app, a, &want))
}
/// (What is wrong is looked for before anything is put right: where somebody has edited meanwhile, it is looked for again.)
fn repaired(app: &App, a: &Args, want: &dyn Fn(&str) -> bool) -> Result<Out> {
    let p = app.project();
    let v = look(&p, validate::validate(&p));
    if a.op() == "report" {
        return Ok(json!({"sound": v.is_empty(), "problems": said(&v)}).into());
    }
    let mut done: Vec<String> = vec![];
    let mut draft = Project::clone(&p);
    if want("structure") && !validate::validate(&draft).is_empty() {
        validate::repair(&mut draft);
        done.extend(v.iter().filter(|x| x.kind == "structure").map(|x| x.what.clone()));
    }
    for x in v.iter().filter(|x| want(x.kind) && x.help.is_empty()) {
        match x.kind {
            "proxy" => {
                let id = parse_id(&x.object).unwrap_or(0);
                draft.media_mut(id)?.proxy_path.clear();
                done.push(format!("{}: {}; it was detached", x.object, x.what));
            }
            "beyond_media" => {
                let id = parse_id(&x.object).unwrap_or(0);
                let m = draft.media_mut(id)?;
                let end = needs::length(m);
                m.limit = m.limit.map(|[s, e]| [s, e.min(end)]).filter(|[s, e]| s < e);
                done.push(format!("{}: the subclip ends with its file", x.object));
            }
            "comment" => {
                let uid = x.object.trim_start_matches("comment:").to_string();
                let ids: Vec<Id> = draft.sequences.keys().copied().collect();
                for id in ids {
                    let s = draft.seq_mut(id)?;
                    let last = (s.duration() - s.rate.frame_dur()).max(Time::ZERO);
                    for c in s.comments.iter_mut().filter(|c| c.uid == uid && c.t > last) {
                        c.t = last;
                        done.push(format!("{}: it stands on the last frame", x.object));
                    }
                }
            }
            "snapshot" => {
                let uid = x.object.clone();
                if draft.snapshots.iter().any(|s| s.uid == uid) {
                    // (all of them at once: those that rest on one that cannot be read are told as differences to it)
                    let (stay, gone) = pn_model::named::sorted_out(&draft.snapshots);
                    draft.snapshots = stay;
                    done.push(format!("removed {} snapshots that cannot be read: {}", gone.len(), gone.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")));
                }
            }
            _ => {}
        }
    }
    if done.is_empty() {
        return Ok(json!({"repaired": [], "left": said(&v)}).into());
    }
    pn_base::fault::step("read");
    let (_, info) = app.mutate(a, "Repair project", |q| {
        crate::as_read(q.is_as(&p))?;
        *q = draft;
        Ok(())
    })?;
    let now = app.project();
    let left = look(&now, validate::validate(&now));
    Ok(with(info, json!({"repaired": done, "left": said(&left)})).into())
}
