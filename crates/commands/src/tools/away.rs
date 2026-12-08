//! Agents of other machines as a command: where they reach Pounce, pairing one by its code, removing one.
use super::*;
use crate::doors::Door;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "remote", title: "Remote agents", zh: "远程智能体", core: false, ro: false, destr: false, idem: false, ops: &["state", "approve", "refuse", "forget"],
            desc: "Agents of other machines: the MCP endpoint over TLS 1.3, for devices that the person has paired. Off until the person at this Mac has switched it on (Settings > Connections, prefs mcp.remote); an agent cannot. op=state address, fingerprint and file of the certificate, paired devices, devices that wait (with the address that the key is sent to) ; approve(code, scopes): the person types the code that the device shows, and says what it may do: read, edit, render, files, delete (default read, edit) ; refuse(request) ; forget(device) it is not paired any more and what it has open ends, also while remote agents are off. All but state are the person's. A device finds the rest at /.well-known/oauth-protected-resource (RFC 9728): the device grant (RFC 8628) and the authorization code with PKCE; its calls are those of an agent \"remote NAME\".",
            schema: || obj(json!({"code": secret("Code that the device shows."), "scopes": json!({"type": "array", "items": {"type": "string", "enum": ["read", "edit", "render", "files", "delete"]}, "description": "What it may do."}), "request": st("Pairing that waits."), "device": st("Paired device.")})), run }.into(),
    ]
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let host = app.remote.read().clone();
    let on = app.doors.open(Door::Remote);
    if a.op() == "state" {
        let place = host.as_ref().and_then(|h| h.place());
        let mut o = json!({
            "on": on,
            "devices": host.as_ref().map(|h| h.kept()).unwrap_or_default().iter().map(|d| json!({"device": d.id, "name": d.name, "from": d.from, "scopes": d.scopes, "paired": d.paired, "used": d.used})).collect::<Vec<_>>(),
            "waiting": host.as_ref().map(|h| h.waiting()).unwrap_or_default().iter().map(|d| json!({"request": d.id, "name": d.name, "from": d.from, "scopes": d.scopes, "seconds_left": d.seconds_left, "key_goes_to": if d.to.is_empty() { &d.from } else { &d.to }})).collect::<Vec<_>>(),
        });
        if let Some((url, print, file)) = place {
            o["url"] = json!(url);
            o["fingerprint"] = json!(print);
            o["certificate"] = json!(file)
        }
        return Ok(o.into());
    }
    ensure!(crate::doors::person(app, c), "{} is the person's at this Mac (Settings, Remote agents): an agent cannot do it, nor ask for it, nor a program of the command line. Nothing was done", a.op());
    // (one that is taken off comes in no more: nothing has to be open for that)
    if a.op() != "forget" {
        app.through(Door::Remote)?
    }
    let h = host.context("the application does not listen: its window is not open")?;
    Ok(match a.op() {
        "approve" => {
            let mut s = a.strings("scopes");
            if s.is_empty() {
                s = vec!["read".into(), "edit".into()]
            }
            if app.rehearsing(a) {
                return Ok(json!({"dry_run": true, "done": false, "undoable": false, "would": "the device that shows this code is paired"}).into());
            }
            json!({"paired": h.approve(a.need("code")?, &s)?, "scopes": s})
        }
        "refuse" => {
            ensure!(h.refuse(a.need("request")?), "no device waits under this name");
            json!({"refused": true})
        }
        _ => {
            let id = a.need("device")?;
            let name = h.kept().into_iter().find(|d| d.id == id || d.name == id).map(|d| d.name);
            ensure!(h.forget(id), "there is no such device");
            if let Some(n) = name {
                app.forget_agent(&n)
            }
            json!({"forgotten": true})
        }
    }
    .into())
}
