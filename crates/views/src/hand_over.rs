//! Films that leave for a platform, a cinema or another Mac, by hand: the page of a platform with the film and its words in hand, a key for the device of a cinema, a job
//! for the Macs that render for a shared folder. Everything goes through the command `deliver`. A page is opened by the person's own press, and nothing is sent to it.
use crate::session::Session;
use pn_base::{Id, *};
use pn_engine::looks;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::path::PathBuf;

pub const STRINGS: &[Entry] = &[
    ("hand.not_done", "Select a job that is rendered", "请选择已渲染完成的任务"),
    ("hand.one_job", "Select one job of the queue", "请选择队列中的一个任务"),
    ("hand.not_locked", "Select a rendered package that is encrypted", "请选择已渲染完成的加密数字电影包"),
    ("hand.platform", "Platform", "平台"),
    ("hand.title", "Title", "标题"),
    ("hand.copy_title", "Copy title", "拷贝标题"),
    ("hand.copy_text", "Copy text and chapters", "拷贝简介与章节"),
    ("hand.show", "Show in Finder", "在访达中显示"),
    ("hand.cover", "Cover: {name}", "封面：{name}"),
    ("hand.cover_proposed", "Cover: {name} (a picture of the movie)", "封面：{name}（取自影片的画面）"),
    ("hand.show_cover", "Show cover in Finder", "在访达中显示封面"),
    ("hand.sends_nothing", "Pounce sends nothing. Sign in on the page and choose the movie there.", "Pounce 不会上传任何内容。请在网页上登录并自行选择影片。"),
    ("hand.open", "Open {host}", "打开 {host}"),
    ("hand.persons", "pages of the web are opened by the person's own hand", "网页只能由本人亲手打开"),
    ("hand.persons_key", "keys of films are given by the person's own hand", "影片密钥只能由本人亲手发放"),
    ("hand.from", "From", "开始"),
    ("hand.until", "Until", "结束"),
    ("hand.device", "Certificate: {name}", "证书：{name}"),
    ("hand.save_key", "Save key…", "存储密钥…"),
    ("hand.key_saved", "Key for {name} saved", "已存储 {name} 的密钥"),
    ("hand.sent", "{name} waits for other Macs", "{name} 已交给其他 Mac 等待渲染"),
];
#[derive(Default)]
pub struct Panels {
    certificate: Option<(String, Ticket<Vec<PathBuf>>)>,
    save: Option<(Value, Ticket<Option<PathBuf>>)>,
    folder: Option<(Id, Ticket<Vec<PathBuf>>)>,
}
/// What its popover holds.
pub enum Hand {
    Upload { job: Id, service: usize, title: String, text: String, movie: String, cover: String, proposed: bool },
    /// `device`: as its certificate names it, and the file beside it.
    Key { package: String, certificate: String, device: String, from: String, until: String },
}
/// The one job that is selected, where there is one.
fn one(s: &Session) -> Option<Id> {
    match s.selected_jobs()[..] {
        [id] if id != 0 => Some(id),
        _ => None,
    }
}
fn made(s: &Session) -> Option<(Id, String)> {
    let id = one(s)?;
    s.job_status(id).filter(|x| x.state == pn_model::JobState::Done).map(|x| (id, x.path.clone()))
}
/// A package that opens with keys.
fn locked(s: &Session) -> Option<String> {
    let (id, path) = made(s)?;
    let j = s.job(id)?;
    let set = pn_engine::export::ExportSettings::from_params(&j.params).ok()?;
    (path.ends_with(".dcp") && set.dcp.encrypt).then_some(path)
}
pub fn update(s: &Session, ui: &mut Ui) {
    let need = |ok: bool, why: &'static str| if ok { Ok(()) } else { Err(tr(why).text) };
    ui.cmds.enable("job.upload", need(made(s).is_some(), "hand.not_done"));
    ui.cmds.enable("job.key", need(locked(s).is_some(), "hand.not_locked"));
    ui.cmds.enable("job.otherMacs", need(one(s).is_some(), "hand.one_job"));
}
fn in_hand(s: &mut Session, ui: &mut Ui, job: Id, service: usize) -> Option<Hand> {
    let o = s.run(ui, "deliver", json!({"op": "upload", "job": format!("job:{job}"), "service": looks::UPLOADS[service].id}))?.json;
    let text = |k: &str| o[k].as_str().unwrap_or("").to_string();
    let proposed = o["cover_proposed"] == json!(true);
    Some(Hand::Upload { job, service, title: text("title"), text: text("text"), movie: text("movie"), cover: text("cover"), proposed })
}
/// The commands; false when it is none of them.
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
    match id {
        "job.upload" => {
            if let Some(h) = made(s).and_then(|(id, _)| in_hand(s, ui, id, 0)) {
                crate::verbs::object::open_hand(ui, h)
            }
        }
        "job.key" => {
            // (who operates the window for an agent gives no key: the command asks the person)
            if s.driven {
                ui.held_back(tr("hand.persons_key").text)
            } else if let Some(p) = locked(s) {
                let panel = OpenPanel::file().types(&["pem", "crt", "cer", "der"]).title(ui.cmds.label(id));
                s.win.hand_over.certificate = Some((p, ui.plat.open_panel(panel)))
            }
        }
        "job.otherMacs" => {
            if let Some(j) = one(s) {
                let panel = OpenPanel::folder().title(ui.cmds.label(id));
                s.win.hand_over.folder = Some((j, ui.plat.open_panel(panel)))
            }
        }
        _ => return false,
    }
    ui.relayout();
    true
}
/// Once per pass: answers of system panels; this Mac renders for others as the settings say.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    if s.real {
        s.app.follow_nodes(&s.prefs.render_folder)
    }
    let p = &mut s.win.hand_over;
    if let Some(v) = p.certificate.as_ref().and_then(|t| t.1.poll()) {
        let package = p.certificate.take().map(|t| t.0).unwrap_or_default();
        if let Some(c) = v.first() {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
            let day = |n: i64| sys::local_time(now + n * 86400)[..10].to_string();
            // (the device as its certificate names it; the file beside it)
            let device = match pn_engine::cinema::device(&c) {
                Ok((device, _)) => format!("{device} · {}", file_name(&c.to_string_lossy())),
                Err(_) => file_name(&c.to_string_lossy()).to_string(),
            };
            let h = Hand::Key { package, certificate: c.to_string_lossy().into(), device, from: format!("{} 00:00", day(0)), until: format!("{} 00:00", day(7)) };
            crate::verbs::object::open_hand(ui, h);
        }
        ui.relayout();
    }
    let p = &mut s.win.hand_over;
    if let Some(v) = p.save.as_ref().and_then(|t| t.1.poll()) {
        let a = p.save.take().map(|t| t.0);
        if let (Some(mut a), Some(f)) = (a, v) {
            // (the panel asked whether an existing file is replaced)
            (a["to"], a["overwrite"]) = (json!(f), json!(true));
            if let Some(o) = s.run(ui, "deliver", a) {
                s.toast(ui, Toast::new(ToastKind::Ok, trf("hand.key_saved", &[("name", o.json["device"].as_str().unwrap_or(""))])))
            }
        }
    }
    let p = &mut s.win.hand_over;
    if let Some(v) = p.folder.as_ref().and_then(|t| t.1.poll()) {
        let job = p.folder.take().map_or(0, |t| t.0);
        if let Some(d) = v.first() {
            if s.run(ui, "deliver", json!({"op": "dispatch", "job": format!("job:{job}"), "folder": d})).is_some() {
                let name = s.job(job).map(|j| j.name.clone()).unwrap_or_default();
                s.toast(ui, Toast::new(ToastKind::Ok, trf("hand.sent", &[("name", &name)])))
            }
        }
    }
}
fn line(ui: &mut Ui, key: &'static str, text: &str, ink: Color) {
    let w = ui.avail().w;
    let h = ui.draw.text.wrap(text, T11, w).height;
    let r = ui.alloc_fill(h + 6.0);
    Label::new(text).wrap(0).color(ink).at(r).show(ui);
    ui.node(pn_ui::prelude::Id::NONE, key, r, Role::Text, text, |_| {});
}
/// True: it is done.
pub fn pop(s: &mut Session, ui: &mut Ui, h: &mut Hand, fresh: bool) -> bool {
    let t = ui.theme;
    match h {
        Hand::Upload { job, service, title, text, movie, cover, proposed } => {
            let (job, was) = (*job, *service);
            let items: Vec<Choice> = looks::UPLOADS.iter().map(|u| Choice::new(u.id, u.name)).collect();
            let d = ParamDesc { plain: true, ..ParamDesc::choice("platform", tr("hand.platform").text, &items) };
            for a in ui.param_row(&d, &ParamVal { addr: "hand.platform", ..ParamVal::scalar(was as f32) }) {
                if let ParamAct::Set { v, phase: EditPhase::End | EditPhase::Once, .. } = a {
                    *service = (v[0] as usize).min(looks::UPLOADS.len() - 1)
                }
            }
            let f = TextField::new(Caption::keyed("title", tr("hand.title").text)).placeholder(tr("hand.title").text).fill().held().show(ui, title);
            if f.cancelled {
                return true;
            }
            ui.space(6.0);
            line(ui, "text", text, t.text_2);
            line(ui, "movie", file_name(movie), t.text_3);
            if !cover.is_empty() {
                line(ui, "cover", &trf(if *proposed { "hand.cover_proposed" } else { "hand.cover" }, &[("name", file_name(cover))]), t.text_3);
            }
            for (key, what) in [("hand.copy_title", 0), ("hand.copy_text", 1), ("hand.show", 2), ("hand.show_cover", 3)] {
                if what == 3 && cover.is_empty() {
                    continue;
                }
                if Button::new(tr(key)).small().fill().show(ui).clicked {
                    match what {
                        0 => ui.plat.set_clipboard_text(title),
                        1 => ui.plat.set_clipboard_text(text),
                        2 => ui.plat.reveal(std::path::Path::new(movie)),
                        _ => ui.plat.reveal(std::path::Path::new(cover)),
                    }
                }
                ui.space(4.0);
            }
            line(ui, "note", tr("hand.sends_nothing").text, t.text_2);
            let page = looks::UPLOADS[*service].page;
            if Button::new(trf("hand.open", &[("host", page.host())]).as_str()).fill().tip(page.url()).show(ui).clicked {
                // (whoever operates the window for an agent opens nothing)
                if s.driven {
                    ui.held_back(tr("hand.persons").text);
                    return false;
                }
                crate::browser::colour::open_page(ui, page);
                return true;
            }
            let _ = job;
            false
        }
        Hand::Key { package, certificate, device, from, until } => {
            line(ui, "device", &trf("hand.device", &[("name", device)]), t.text_2);
            if fresh {
                let id = ui.id_of("from");
                ui.set_focus(id, true)
            }
            for (id, key, v) in [("from", "hand.from", &mut *from), ("until", "hand.until", &mut *until)] {
                if TextField::new(Caption::keyed(id, tr(key).text)).placeholder(tr(key).text).fill().held().show(ui, v).cancelled {
                    return true;
                }
                ui.space(6.0);
            }
            if Button::new(tr("hand.save_key")).fill().show(ui).clicked {
                if s.driven {
                    ui.held_back(tr("hand.persons_key").text);
                    return false;
                }
                let name = format!("KDM_{}_{}.xml", file_stem(package), file_stem(certificate));
                let panel = SavePanel { title: ui.cmds.label("job.key"), name, extensions: vec!["xml".into()], ..Default::default() };
                s.win.hand_over.save = Some((json!({"op": "kdm", "path": package, "cert": certificate, "window": [from, until]}), ui.plat.save_panel(panel)));
                return true;
            }
            false
        }
    }
}
