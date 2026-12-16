//! Recordings and clips brought onto one clock (6.11): the verb does it at once, its popover says what was found and how, and another choice there does
//! it again in place of the first.
use crate::session::Session;
use parking_lot::Mutex;
use pn_base::{Id, Rect, rect};
use pn_commands::{Ctx, bound::Here};
use pn_ui::core::Id as WId;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::{Align, Caption, Checkbox, Choice, Color, Dropdown, Elide, PopupOpts, Role, Segmented, Side, T11, TextField, Toast, ToastKind, Ui, tr};
use serde_json::{Value, json};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("sync.method", "Found by", "同步方式"),
    ("sync.auto", "Sound, else timecode", "声音，其次时间码"),
    ("sync.waveform", "Sound", "声音"),
    ("sync.timecode", "Timecode", "时间码"),
    ("sync.in", "In points", "入点"),
    ("sync.out", "Out points", "出点"),
    ("sync.marker", "Markers", "标记"),
    ("sync.clap", "Clap of the slate", "场记板打板"),
    ("sync.start", "Beginnings", "起点"),
    ("sync.offset", "By hand", "手动"),
    ("sync.marker_name", "Name of the marker", "标记名称"),
    ("sync.seconds", "Second of the picture at which the sound begins", "声音从画面的第几秒开始"),
    ("sync.mode", "The picture's own sound", "画面自带的声音"),
    ("sync.replace", "Replaced", "替换"),
    ("sync.append", "Kept beside it", "保留并存"),
    ("sync.how", "Clips", "片段"),
    ("sync.move", "Move", "移动"),
    ("sync.slip", "Slip", "滑移"),
    ("sync.names", "Angles are named after", "机位命名依据"),
    ("sync.by_camera", "Camera", "相机"),
    ("sync.by_file", "File", "文件"),
    ("sync.by_reel", "Reel", "卷号"),
    ("sync.by_number", "Number", "编号"),
    ("sync.bin", "Originals into a bin", "将原素材移入素材箱"),
    ("sync.looking", "Comparing…", "正在比对…"),
    ("sync.nothing", "Nothing was changed", "没有任何改动"),
    ("sync.in_place", "Nothing had to move", "无需移动"),
    ("sync.more", "{n} more", "另有 {n} 个"),
];
const METHODS: [&str; 9] = ["auto", "waveform", "timecode", "clap", "in", "out", "marker", "start", "offset"];
const NAMES: [&str; 4] = ["camera", "file", "reel", "number"];
/// What is brought onto one clock.
#[derive(Clone)]
pub enum What {
    /// Pictures and sound files: the sound is kept with the pictures.
    Sound { pictures: Vec<Id>, sounds: Vec<Id> },
    /// Clips beside the one that stays.
    Clips { all: Vec<String>, lead: String },
    /// Recordings become the angles of a multicam clip.
    Angles { media: Vec<Id>, name: String },
    /// The angles of a multicam clip that is there.
    Again { clip: Id },
}
struct Run {
    task: crate::tasks::Task,
    out: Arc<Mutex<Option<std::result::Result<(Value, Option<u64>), String>>>>,
}
struct Pop {
    what: What,
    /// The command, and what it acts on.
    id: &'static str,
    of: String,
    method: usize,
    mode: usize,
    names: usize,
    bin: bool,
    marker: String,
    seconds: f64,
    here: Here,
    /// The step that the last choice made.
    serial: Option<u64>,
    run: Option<Run>,
    /// Chosen while another choice is still being looked at.
    next: bool,
    got: Option<Value>,
    err: Option<String>,
}
#[derive(Default)]
struct State {
    pop: Option<Pop>,
    anchor: Rect,
}
fn pop_id() -> WId {
    WId::new("sync.pop")
}
fn addr(v: &[Id]) -> Vec<String> {
    v.iter().map(|i| format!("media:{i}")).collect()
}
impl Pop {
    /// Which ways there are.
    fn methods(&self) -> Vec<&'static str> {
        METHODS.into_iter().filter(|m| match (&self.what, *m) {
            // what begins at which second can be said of one sound and one picture
            (What::Sound { pictures, sounds }, "offset") => pictures.len() == 1 && sounds.len() == 1,
            (_, "offset") => false,
            (What::Clips { .. } | What::Again { .. }, "start") => false,
            _ => true,
        }).collect()
    }
    fn call(&self, label: String) -> Option<(&'static str, Value)> {
        let m = self.methods()[self.method];
        let (tool, mut a) = match &self.what {
            What::Sound { pictures, sounds } => {
                let mut a = json!({"op": "attach", "ids": addr(pictures), "sounds": addr(sounds), "mode": (["replace", "append"][self.mode])});
                if m == "offset" {
                    a["offsets"] = json!([self.seconds]);
                }
                ("media_sync", a)
            }
            What::Clips { all, lead } => ("media_sync", json!({"op": "align", "clips": all, "reference": lead, "mode": (["move", "slip"][self.mode])})),
            What::Angles { media, name } => {
                let mut a = json!({"op": "create", "media": addr(media), "name": name, "names": (NAMES[self.names])});
                if self.bin {
                    a["bin"] = json!(name);
                }
                ("multicam", a)
            }
            What::Again { clip } => ("multicam", json!({"op": "resync", "clip": format!("clip:{clip}")})),
        };
        a["method"] = json!(m);
        if m == "marker" && !self.marker.trim().is_empty() {
            a["marker"] = json!(self.marker.trim());
        }
        a["label"] = json!(label);
        Some((tool, a))
    }
    /// Does it, in place of what the choice before did.
    fn start(&mut self, s: &mut Session, ui: &mut Ui) {
        if self.run.is_some() {
            self.next = true;
            return;
        }
        let name = ui.cmds.label(self.id);
        let Some((tool, args)) = self.call(format!("{name} · {}", self.of)) else { return };
        let doc = s.app.engine.doc.clone();
        if self.serial.take().is_some_and(|x| x == doc.position().1) {
            doc.undo();
            let p = doc.snapshot();
            (s.f.seq, s.f.p) = (p.active().cloned(), p);
        }
        (self.got, self.err) = (None, None);
        let out = Arc::new(Mutex::new(None));
        let (app, here, to) = (s.app.clone(), self.here.clone(), out.clone());
        let task = s.tasks.spawn(name, "sync", ui.waker(), move |t| {
            let ctx = Ctx { actor: "person", progress: &|f, n| t.progress(f as f32, n), cancelled: &|| t.cancelled() };
            let before = app.engine.doc.position().1;
            let r = app.for_project(&here, || app.call(&ctx, tool, args));
            let after = app.engine.doc.position().1;
            *to.lock() = Some(match r {
                Ok(o) => Ok((o.json, (after != before).then_some(after))),
                Err(e) => Err(format!("{e:#}")),
            });
            Ok(())
        });
        self.run = Some(Run { task, out });
    }
    /// "Sound kept with 2 items", for who has closed the popover.
    fn said(&self) -> Option<Toast> {
        if let Some(e) = &self.err {
            return Some(Toast::new(ToastKind::Error, crate::said::why(e)));
        }
        let v = self.got.as_ref()?;
        let n = |k: &str| v[k].as_array().map_or(0, |a| a.len()).to_string();
        let mut text = match &self.what {
            What::Sound { .. } => trf("mc.attached", &[("n", &n("items"))]),
            What::Clips { .. } => trf("mc.aligned", &[("n", &n("aligned")), ("m", &n("left"))]),
            What::Angles { name, .. } => trf("mc.made", &[("name", name), ("n", &n("angles"))]),
            What::Again { .. } => return None,
        };
        if let Some(u) = v["sync"]["unmatched"].as_array().filter(|u| !u.is_empty()) {
            text += " · ";
            text += &trf("mc.left_out", &[("n", &u.len().to_string()), ("why", &crate::said::why(u[0]["why"].as_str().unwrap_or("")))]);
        }
        Some(Toast::new(ToastKind::Ok, text))
    }
    /// What was found: name, where it lies, how that is known; and what was not, with its reason.
    fn rows(&self) -> (Vec<(String, String)>, Vec<(String, String)>) {
        let Some(v) = &self.got else {
            // of a refusal that names what it found nothing for: "nothing …: A.mov (it has no timecode), B.mov (…)"
            let named = self.err.as_deref().and_then(|e| e.strip_prefix("nothing ")?.split_once(": ")).map_or("", |x| x.1);
            let not = named.split("), ").filter_map(|x| x.trim_end_matches(')').split_once(" (")).map(|(n, w)| (n.to_string(), crate::said::why(w))).collect();
            return (vec![], not);
        };
        let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
        let (found, not, at) = match &self.what {
            What::Sound { .. } => (list(&v["items"]), list(&v["unmatched"]), "at_s"),
            What::Clips { .. } => (list(&v["aligned"]), list(&v["left"]), "by_s"),
            _ => (list(&v["sync"]["items"]), list(&v["sync"]["unmatched"]), "at_s"),
        };
        let text = |x: &Value| x["name"].as_str().unwrap_or("").to_string();
        let row = |x: &Value| {
            let how = tr(match x["method"].as_str().unwrap_or("") {
                "waveform" => "sync.waveform",
                "timecode" => "sync.timecode",
                "clap" => "sync.clap",
                "in" => "sync.in",
                "out" => "sync.out",
                "marker" => "sync.marker",
                "start" => "sync.start",
                _ => "sync.offset",
            });
            let sure = x["confidence"].as_f64().filter(|c| *c > 0.0 && *c < 1.0).map_or(String::new(), |c| format!(" · {:.0} %", c * 100.0));
            (text(x), pn_ui::num!("{:+.4} s · {}{sure}", x[at].as_f64().unwrap_or(0.0), how.text))
        };
        (found.iter().map(row).collect(), not.iter().map(|x| (text(x), crate::said::why(x["why"].as_str().unwrap_or("")))).collect())
    }
}
/// Does it by what is heard, else by timecode, and shows how that went.
pub fn open(s: &mut Session, ui: &mut Ui, id: &'static str, of: String, what: What) {
    let mut p = Pop { what, id, of, method: 0, mode: 0, names: 0, bin: false, marker: String::new(), seconds: 0.0, here: s.app.here(), serial: None, run: None, next: false, got: None, err: None };
    p.start(s, ui);
    let m = ui.input.mouse;
    let st = ui.state::<State>(pop_id());
    (st.pop, st.anchor) = (Some(p), rect(m.x, m.y, 0.0, 0.0));
    ui.close_popups();
    ui.open_popup(pop_id(), WId::NONE);
}
pub fn update(s: &mut Session, ui: &mut Ui) {
    let id = pop_id();
    let mut st = ui.remove_state::<State>(id).unwrap_or_default();
    let shown = ui.popup_open(id);
    let mut gone = false;
    if let Some(p) = &mut st.pop {
        let came = p.run.as_ref().and_then(|r| r.out.lock().take());
        if let Some(r) = came {
            p.run = None;
            match r {
                Ok((v, serial)) => (p.got, p.serial) = (Some(v), serial),
                Err(e) => p.err = Some(e),
            }
            let closed = !shown && !p.next;
            if let Some(t) = p.said().filter(|_| closed) {
                s.toast(ui, t);
            }
            if std::mem::take(&mut p.next) && shown {
                p.start(s, ui);
            }
            ui.repaint();
        }
        // stopped from the list of tasks
        if p.run.as_ref().is_some_and(|r| r.task.state() != crate::tasks::TaskState::Running && r.out.lock().is_none()) {
            p.run = None;
        }
        gone = !p.here.is(&s.app.engine.doc) || !shown && p.run.is_none();
        if shown && !gone {
            let o = PopupOpts::new(st.anchor, 340.0).side(Side::Below);
            ui.popup(id, &o, |ui| body(s, ui, p));
        }
    }
    if gone {
        st.pop = None;
        if shown {
            ui.close_popup(id);
        }
    }
    *ui.state::<State>(id) = st;
}
fn body(s: &mut Session, ui: &mut Ui, p: &mut Pop) {
    let t = ui.theme;
    let title = format!("{} · {}", ui.cmds.label(p.id), p.of);
    let r = ui.alloc_fill(16.0);
    ui.draw.text_elided(r, &title, T11.weight(600), t.text_2, Align::Left, Elide::Middle);
    ui.space(6.0);
    let mut again = false;
    let keys = p.methods();
    let names: Vec<Choice> = keys.iter().map(|m| Choice::new(m, tr(match *m {
        "auto" => "sync.auto",
        "waveform" => "sync.waveform",
        "timecode" => "sync.timecode",
        "clap" => "sync.clap",
        "in" => "sync.in",
        "out" => "sync.out",
        "marker" => "sync.marker",
        "start" => "sync.start",
        _ => "sync.offset",
    }).text)).collect();
    let r = ui.alloc_fill(22.0);
    again |= Dropdown::new(Caption::keyed("method", tr("sync.method").text), &names).at(r).show(ui, &mut p.method).changed;
    let m = keys[p.method.min(keys.len() - 1)];
    if m == "marker" {
        ui.space(6.0);
        again |= TextField::new(Caption::keyed("marker", tr("sync.marker_name").text)).placeholder(tr("sync.marker_name").text).fill().show(ui, &mut p.marker).ended;
    }
    if m == "offset" {
        ui.space(6.0);
        let name = tr("sync.seconds").text;
        let r = ui.alloc_fill(16.0);
        ui.draw.text_elided(r, name, T11, t.text_2, Align::Left, Elide::End);
        let r = ui.alloc_fill(22.0);
        let n = crate::number_field::Number::of("seconds", name, "media_sync", "offsets").soft(-60.0, 60.0).usual(0.0).decimals(3).unit("s");
        if let Some(x) = n.show(ui, r, Some(p.seconds)) {
            p.seconds = x.v.unwrap_or(0.0);
            again |= x.done
        }
    }
    ui.space(6.0);
    match &p.what {
        What::Sound { .. } | What::Clips { .. } => {
            let sound = matches!(p.what, What::Sound { .. });
            let items = if sound { [Choice::new("replace", tr("sync.replace").text), Choice::new("append", tr("sync.append").text)] } else { [Choice::new("move", tr("sync.move").text), Choice::new("slip", tr("sync.slip").text)] };
            let r = ui.alloc_fill(22.0);
            again |= Segmented::new(Caption::keyed("mode", tr(if sound { "sync.mode" } else { "sync.how" }).text), &items).at(r).show(ui, &mut p.mode).changed;
        }
        What::Angles { .. } => {
            let items = [Choice::new("camera", tr("sync.by_camera").text), Choice::new("file", tr("sync.by_file").text), Choice::new("reel", tr("sync.by_reel").text), Choice::new("number", tr("sync.by_number").text)];
            let r = ui.alloc_fill(22.0);
            again |= Segmented::new(Caption::keyed("names", tr("sync.names").text), &items).at(r).show(ui, &mut p.names).changed;
            ui.space(4.0);
            again |= Checkbox::new(tr("sync.bin")).show(ui, &mut p.bin).changed;
        }
        What::Again { .. } => {}
    }
    ui.space(8.0);
    let line = |ui: &mut Ui, key: &str, left: &str, right: &str, ink: Color| {
        let r = ui.alloc_fill(18.0);
        let w = (r.w * 0.45).round();
        ui.draw.text_elided(rect(r.x, r.y, w, r.h), left, T11, ui.theme.text_1, Align::Left, Elide::Middle);
        ui.draw.text_elided(rect(r.x + w + 8.0, r.y, r.w - w - 8.0, r.h), right, T11, ink, Align::Left, Elide::End);
        ui.node(WId::NONE, key, r, Role::Text, left, |n| {
            n.value(right.to_string());
        });
    };
    if let Some(run) = &p.run {
        let note = run.task.note();
        line(ui, "looking", tr("sync.looking").text, &note, t.text_3);
    } else if let Some(e) = &p.err {
        let not = p.rows().1;
        line(ui, "err", tr("sync.nothing").text, if not.is_empty() { crate::said::why(e) } else { String::new() }.as_str(), t.warn);
        for (i, (name, why)) in not.iter().take(8).enumerate() {
            line(ui, &format!("left.{i}"), name, why, t.warn);
        }
    } else {
        let (found, not) = p.rows();
        for (i, (name, how)) in found.iter().take(8).enumerate() {
            line(ui, &format!("found.{i}"), name, how, t.text_2);
        }
        for (i, (name, why)) in not.iter().take(8).enumerate() {
            line(ui, &format!("left.{i}"), name, why, t.warn);
        }
        let more = found.len().saturating_sub(8) + not.len().saturating_sub(8);
        if more > 0 {
            line(ui, "more", &trf("sync.more", &[("n", &more.to_string())]), "", t.text_3);
        }
        if p.serial.is_none() && p.got.is_some() {
            line(ui, "same", tr("sync.in_place").text, "", t.text_3);
        }
    }
    if again {
        p.start(s, ui);
    }
}
