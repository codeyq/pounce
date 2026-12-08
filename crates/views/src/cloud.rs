//! A film in a folder that a service keeps in step, in the window (collab-cloud): File › Work together › Files in the cloud says what of the film is here, in the cloud, or only on
//! this Mac, and offers the step that is left to do, with what it costs. Everything goes through `collab op=cloud`.
use crate::session::Session;
use crate::win::Ask;
use parking_lot::Mutex;
use pn_base::*;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("cloud.kept", "The film is kept in step by {name}.", "影片由 {name} 同步。"),
    ("cloud.not_kept", "The film lies in no folder that a known service keeps in step.", "影片不在已知同步服务的文件夹中。"),
    ("cloud.far", "Recordings in the cloud: {n}, {size}. Without a network they stay there, and their clips show proxies.", "{n} 个素材在云端，共 {size}。没有网络时它们会留在云端，片段将显示代理。"),
    ("cloud.coming", "Recordings on their way: {n}.", "{n} 个素材正在下载。"),
    ("cloud.gone", "Recordings that are not here: {n}.", "{n} 个素材不在本机。"),
    ("cloud.only_here", "Recordings outside of the folder: {n}, {size}. Others do not have them.", "{n} 个素材不在该文件夹中，共 {size}：其他人没有这些素材。"),
    ("cloud.copies", "Copies from two computers writing at once: {n}. Bringing them in needs no network.", "两台电脑同时写入，产生了 {n} 个副本。合入副本不需要网络。"),
    ("cloud.all_here", "All recordings are here.", "所有素材都在本机。"),
    ("cloud.title", "Files in the cloud", "云端文件"),
    ("cloud.not_now", "Not now", "暂不"),
    ("cloud.bring", "Download {size}", "下载 {size}"),
    ("cloud.join", "Bring in the copies", "合入副本"),
    ("cloud.joined", "The copies are in the film", "副本已合入影片"),
    ("cloud.not_joined", "A copy could not be brought in: it is not all here yet, or nobody knows where it parted from the film. Work together › Merge with file joins it by hand", "有副本未能合入：尚未下载完整，或无法确定它与影片的分歧点。可用“协同工作 › 与文件合并”手动合并"),
];
type Answer = Arc<Mutex<Option<std::result::Result<Value, String>>>>;
#[derive(Default)]
pub struct Cloud {
    came: Answer,
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if id != "project.cloud" {
        return false;
    }
    if crate::verbs::acts(phase) {
        let (app, here, wake, out) = (s.app.clone(), s.app.here(), ui.waker(), s.win.cloud.came.clone());
        let who = app.activity.operated_by();
        sys::spawn("pounce.cloud.look", sys::Qos::UserInitiated, move || {
            let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
            let r = app.activity.for_driver(who, || app.for_project(&here, || app.call(&c, "collab", json!({"op": "cloud"})))).map(|o| o.json).map_err(|e| format!("{e:#}"));
            *out.lock() = Some(r);
            wake.wake()
        });
    }
    true
}
/// What is said of a film, and the step that is left to do.
fn said(o: &Value) -> (String, Option<&'static str>) {
    let n = |k: &str| o[k]["files"].as_u64().unwrap_or(0);
    let size = |k: &str| crate::status::bytes(o[k]["bytes"].as_u64().unwrap_or(0));
    let mut v = vec![match o["kept_by"].as_str() {
        Some(k) => trf("cloud.kept", &[("name", k)]),
        None => tr("cloud.not_kept").text.to_string(),
    }];
    let copies = o["copies"].as_array().into_iter().flatten().filter(|c| c["joined"] == false).count();
    if copies > 0 {
        v.push(trf("cloud.copies", &[("n", &copies.to_string())]))
    }
    for (k, key) in [("in_the_cloud", "cloud.far"), ("only_here", "cloud.only_here")] {
        if n(k) > 0 {
            v.push(trf(key, &[("n", &n(k).to_string()), ("size", &size(k))]))
        }
    }
    for (k, key) in [("coming", "cloud.coming"), ("not_here", "cloud.gone")] {
        if n(k) > 0 {
            v.push(trf(key, &[("n", &n(k).to_string())]))
        }
    }
    if n("in_the_cloud") + n("coming") + n("not_here") == 0 {
        v.push(tr("cloud.all_here").text.into())
    }
    let step = |k: &str| o["steps"].as_array().into_iter().flatten().any(|s| s["step"] == k);
    (v.join("\n"), if step("join") { Some("join") } else if step("bring") { Some("bring") } else { None })
}
/// Once per pass: what the command answered.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    let Some(r) = s.win.cloud.came.lock().take() else { return };
    let o = match r {
        Ok(o) => o,
        Err(e) => return s.refused(ui, "collab", None, &e),
    };
    let (body, step) = said(&o);
    let bytes = o["in_the_cloud"]["bytes"].as_u64().unwrap_or(0);
    let Some(step) = step else { return s.toast(ui, Toast::new(ToastKind::Info, body)) };
    let proceed = if step == "join" { tr("cloud.join").text.to_string() } else { trf("cloud.bring", &[("size", &crate::status::bytes(bytes))]) };
    s.win.ask.push_back(Ask {
        key: "cloud",
        secret: String::new(),
        title: tr("cloud.title").text.into(),
        body,
        safe: tr("cloud.not_now").text.into(),
        proceed: proceed.clone(),
        then: Box::new(move |s, ui| {
            if step == "join" {
                join(s, ui, None)
            } else {
                crate::verbs::media::background(s, ui, &proceed, "download", "collab", json!({"op": "cloud", "step": "bring", "bytes": bytes}));
            }
        }),
        otherwise: None,
        cancel: None,
    });
    ui.relayout()
}
fn join(s: &mut Session, ui: &mut Ui, prefer: Option<&'static str>) {
    let mut a = json!({"op": "cloud", "step": "join"});
    if let Some(p) = prefer {
        a["prefer"] = json!(p)
    }
    let Some(o) = s.run(ui, "collab", a) else { return };
    let all = o.json["joined"].as_array().cloned().unwrap_or_default();
    if let Some(c) = all.iter().find(|j| j["conflicts"].is_array()) {
        s.win.ask.push_back(Ask {
            key: "merge",
            secret: String::new(),
            title: tr("merge.both").text.into(),
            body: crate::both::changed(&s.f.p, &c["conflicts"]),
            safe: tr("merge.mine").text.into(),
            proceed: tr("merge.theirs").text.into(),
            then: Box::new(|s, ui| join(s, ui, Some("theirs"))),
            otherwise: Some(Box::new(|s, ui| join(s, ui, Some("mine")))),
            cancel: Some(Box::new(|_, _| {})),
        });
        return;
    }
    let ok = all.iter().all(|j| j["done"] == true);
    s.toast(ui, Toast::new(if ok { ToastKind::Ok } else { ToastKind::Warn }, tr(if ok { "cloud.joined" } else { "cloud.not_joined" }).text.to_string()))
}
