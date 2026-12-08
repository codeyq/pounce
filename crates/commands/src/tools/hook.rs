//! Hooks as a command: what there is, making one, a person's review of it, trying it, what they did.
use super::*;
use crate::doors::Door;
use crate::hooks::{self, EVENTS, Hook, KINDS};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "hook", title: "Hooks", zh: "触发动作", core: false, ro: false, destr: false, idem: false, ops: &["list", "set", "remove", "review", "test", "stop", "log"],
            desc: "What this Mac does by itself around renders and with projects. Off until the person at this Mac has switched hooks on (Settings > Connections). op=list ; set(name, on, kind, all_jobs=false, timeout seconds (10), retries (0)): kind notify | sound(sound) | script(path, args: it gets the JSON of the event on its input, and POUNCE_EVENT, POUNCE_FILE (the file that the render writes or has written, of several the first one; job.files has all), POUNCE_JOB; POUNCE_SCRIPT is where it lies, what runs is a copy of what was reviewed) | webhook(url: with TLS, or of this Mac; the JSON is posted) ; on: render.before (the render waits for it, at most its time), render.after, render.failed, render.cancelled, project.opened, project.saved ; remove(name) ; review(name, hash): a person has read it and finds it good, as it is now, its script included; what an agent makes does nothing before that, and an agent cannot review ; test(name) runs it once with a job of nothing, by the person alone ; stop(name?) asks what runs to end, by the person alone (as switching hooks off does) ; log what they did. A job names its hooks: render(op=add, settings={hooks: [\"notify\", \"upload\"]}); only those that the person has named for a job run (of an agent's job notify and sound alone), whatever it was made from: a draft, a preset, a copy or a project in which somebody else has named others is taken without them; notify and sound are there by themselves; all_jobs=true is for every job. A hook that fails, or does not end in time, is logged and never holds up or fails a render. The JSON: {event, at, pounce, job: {id, name, path, files, state, project, frames, seconds, bytes, error, warnings}} or {.., project: {name, path}}.",
            schema: || obj(json!({"name": st("Hook."), "on": json!({"type": "array", "items": {"type": "string", "enum": EVENTS}, "description": "Events."}), "kind": en(&KINDS, "What it does."), "all_jobs": boolean("Every job, also one that does not name it."), "path": st("Script."), "args": strs("Arguments of the script."), "url": st("Address of the web."), "sound": st("Sound of the system (Glass, Ping, ...)."), "timeout": num("Seconds that it has."), "retries": int("Further attempts when it fails."), "hash": st("review: of what was read (list).")})), run }.into(),
    ]
}
/// `whole`: for the person. Agents are told where an address is, and not the rest of it, which is a key (one that has given it knows it, and one that changes a hook of the person
/// is not told it by that).
fn shown(h: &Hook, whole: bool) -> Value {
    let mut o = told(h, whole);
    let held = h.held();
    let (hash, text) = h.read();
    if let Some(m) = o.as_object_mut() {
        m.shift_remove("reviewed");
        m.insert("does".into(), json!(if whole { h.what() } else { h.what_of_it() }));
        m.insert("hash".into(), json!(hash));
        m.insert("runs".into(), json!(held.is_none()));
        if let Some(w) = held {
            m.insert("why".into(), json!(w));
            if h.kind == "script" {
                m.insert("text".into(), json!(h.text(text)));
            }
        }
    }
    o
}
fn told(h: &Hook, whole: bool) -> Value {
    let h = if whole { h.clone() } else { Hook { url: hooks::place(&h.url), ..h.clone() } };
    serde_json::to_value(h).unwrap_or_default()
}
/// The person at this Mac, in the window or at the terminal, has read exactly this and finds it good.
pub(super) fn reviewer(app: &App, c: &Ctx, token: &str) -> bool {
    crate::doors::person(app, c) || crate::doors::typed(app, c, &app.may_review, token)
}
/// What the person at the terminal agrees to.
pub fn token(h: &Hook) -> String {
    format!("hook {} {}", h.name, h.hash())
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let dry = app.rehearsing(a);
    let mut all = hooks::all()?;
    let whole = crate::makers::own(&crate::doors::who(app, c));
    let find = |all: &[Hook]| -> Result<usize> {
        let n = a.need("name")?.trim();
        all.iter().position(|h| h.name == n).with_context(|| format!("there is no hook '{n}'. There are: {}", if all.is_empty() { "none".into() } else { all.iter().map(|h| h.name.as_str()).collect::<Vec<_>>().join(", ") }))
    };
    Ok(match a.op() {
        "list" => json!({"on": app.doors.open(Door::Hooks), "hooks": all.iter().map(|h| shown(h, whole)).collect::<Vec<_>>(), "running": app.hooks.running(), "events": EVENTS}),
        "set" => {
            let name = a.need("name")?.trim().to_string();
            let old = all.iter().position(|h| h.name == name);
            let person = crate::doors::person(app, c);
            let was = old.map(|i| all[i].clone());
            let says = ["path", "url", "kind"].iter().any(|k| a.get(k).is_some());
            // what the person makes is what they say here: one of that name that somebody else has made, and that they have not found good, has no part in it (its arguments, its time)
            let read = |o: &Hook| crate::makers::own(&o.by) || !o.harmless() && o.held().is_none();
            let mut h = was.clone().filter(|o| !(person && says) || read(o)).unwrap_or_else(|| Hook { name: name.clone(), ..Default::default() });
            if let Some(k) = a.str("kind") {
                h.kind = k.into()
            }
            if a.get("on").is_some() {
                h.on = a.strings("on")
            }
            if let Some(x) = a.bool("all_jobs") {
                h.all_jobs = x
            }
            for (k, f) in [("path", &mut h.path), ("url", &mut h.url), ("sound", &mut h.sound)] {
                if let Some(x) = a.str(k) {
                    *f = if k == "path" && !x.is_empty() { abs_path(x).display().to_string() } else { x.trim().into() }
                }
            }
            if a.get("args").is_some() {
                h.args = a.strings("args")
            }
            if let Some(t) = a.f64("timeout") {
                h.timeout = t
            }
            if let Some(n) = a.u32("retries") {
                h.retries = n
            }
            match h.kind.as_str() {
                "script" => h.url.clear(),
                "webhook" => h.path.clear(),
                "sound" if h.sound.is_empty() => h.sound = "Glass".into(),
                _ => {}
            }
            h.check()?;
            if h.kind == "script" {
                ensure!(std::fs::metadata(&h.path).is_ok_and(|m| m.is_file()), "{} is no file", h.path)
            }
            // (what the person has read: not what somebody else has made and they change the time of)
            let says = says || was.as_ref().is_none_or(|o| crate::makers::own(&o.by) || o.held().is_none());
            let by = crate::doors::maker(app, c);
            h.by = if says { by } else { crate::doors::both(&h.by, &by) };
            if person && says {
                h.reviewed = h.hash()
            }
            let out = shown(&h, whole);
            if dry {
                return Ok(json!({"dry_run": true, "done": false, "undoable": false, "would": format!("hook '{name}' is {}: it {}", if old.is_some() { "changed" } else { "made" }, if whole { h.what() } else { h.what_of_it() })}).into());
            }
            match old {
                Some(i) => all[i] = h,
                None => all.push(h),
            }
            hooks::store(all)?;
            json!({"hook": out})
        }
        "remove" => {
            let i = find(&all)?;
            if dry {
                return Ok(json!({"dry_run": true, "done": false, "undoable": false, "would": format!("hook '{}' is removed", all[i].name)}).into());
            }
            let h = all.remove(i);
            hooks::store(all)?;
            json!({"removed": h.name, "back": told(&h, whole)})
        }
        "review" => {
            let i = find(&all)?;
            let h = all[i].clone();
            ensure!(
                reviewer(app, c, &token(&h)),
                "only the person at this Mac reviews hooks (Settings, Hooks; or pounce call at a terminal). Nothing was done"
            );
            ensure!(!h.hash().is_empty(), "{}", h.held().unwrap_or_default());
            ensure!(a.str("hash").is_none_or(|x| x == h.hash()), "hook '{}' is another one than the one that was read: read it again. Nothing was done", h.name);
            if dry {
                return Ok(json!({"dry_run": true, "done": false, "undoable": false, "would": format!("hook '{}' is reviewed as it is now", h.name)}).into());
            }
            all[i].reviewed = h.hash();
            let o = shown(&all[i], true);
            hooks::store(all)?;
            json!({"hook": o})
        }
        "test" => {
            let h = all[find(&all)?].clone();
            app.through(Door::Hooks)?;
            // (it runs a program of the person, or calls their address, at a time that nobody chose for it: as in the window, by their hand alone)
            ensure!(reviewer(app, c, &token(&h)), "only the person at this Mac tries a hook (Settings, Hooks; or pounce call --allow review at a terminal): it runs their program or calls their address. Nothing was done");
            if dry {
                return Ok(json!({"dry_run": true, "done": false, "undoable": false, "would": format!("hook '{}' {}", h.name, h.what())}).into());
            }
            serde_json::to_value(app.hook_test(&h))?
        }
        "stop" => {
            crate::doors::ends(app, c, "this hook", "")?;
            json!({"stopped": if dry { 0 } else { app.hooks.stop(a.str("name").map(str::trim)) }, "dry_run": dry})
        }
        _ => json!({"log": app.hooks.log().into_iter().rev().take(100).collect::<Vec<_>>()}),
    }
    .into())
}
