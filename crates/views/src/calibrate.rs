//! Display calibration (hw-probe) in the Inspector of the application: colours in the viewer or on the other display, what a probe says of them typed or read of a file, the LUT, and
//! the report. Everything is `device op=calibrate`. The panel of the printer comes when the person pressed Print, and for nobody else.
use crate::outside::line;
use crate::session::Session;
use pn_base::rect;
use pn_commands::calibration::{self, Now};
use pn_color::calibrate as cal;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const STRINGS: &[Entry] = &[
    ("calib.title", "Display calibration", "显示器校准"),
    ("calib.name", "Name", "名称"),
    ("calib.unnamed", "Display", "显示器"),
    ("calib.where", "Colours on", "色块位置"),
    ("calib.viewer", "Viewer", "查看器"),
    ("calib.feed", "Other display", "其他显示器"),
    ("calib.set", "Colours", "色块数量"),
    ("calib.begin", "Show colours", "显示色块"),
    ("calib.no_feed", "No other display shows the picture: switch it on first", "没有其他显示器在显示画面：请先开启"),
    ("calib.measure", "Measure {n} of {of}: {name}", "测量 {n}/{of}：{name}"),
    ("calib.check", "Check {n} of {of}: {name}", "验证 {n}/{of}：{name}"),
    ("calib.all", "All {of} are read", "{of} 个色块均已读取"),
    ("calib.reading", "Reading", "读数"),
    ("calib.xyz", "X Y Z in cd/m²", "X Y Z，单位 cd/m²"),
    ("calib.three", "Three numbers: X, Y and Z in cd/m²", "三个数值：X、Y、Z（cd/m²）"),
    ("calib.prev", "Previous colour", "上一个色块"),
    ("calib.next", "Next colour", "下一个色块"),
    ("calib.file", "Read file…", "读取文件…"),
    ("calib.files", "Readings of a measuring program", "测量软件的读数"),
    ("calib.colours", "Save colours…", "存储色块…"),
    ("calib.build", "Make LUT", "生成 LUT"),
    ("calib.lack", "White, black and red, green and blue are read first", "请先读取白、黑及红、绿、蓝"),
    ("calib.use_viewer", "Use in the viewer", "用于查看器"),
    ("calib.use_feed", "Use on the other display", "用于其他显示器"),
    ("calib.report", "Save report…", "存储报告…"),
    ("calib.print", "Print report…", "打印报告…"),
    ("calib.person", "the person at this Mac prints, not an agent's gestures: device(op=calibrate, action=report) writes a PDF", "打印由本机用户进行，不由智能体的操作进行：device(op=calibrate, action=report) 可写出 PDF"),
    ("calib.end", "End", "结束"),
    ("calib.before", "Before: ΔE {mean}, most {max}", "校准前：ΔE {mean}，最大 {max}"),
    ("calib.after", "With the LUT: ΔE {mean}, most {max}", "使用 LUT 后：ΔE {mean}，最大 {max}"),
    ("calib.go_on", "Continue {name}", "继续 {name}"),
    ("calib.report_of", "Report of {name}…", "{name} 的报告…"),
];
/// The command that shows the section.
pub const SHOW: &str = "display.calibrate";

#[derive(Clone)]
enum Asked {
    Colours(String),
    Report(String),
}
#[derive(Default)]
struct State {
    name: String,
    feed: bool,
    set: usize,
    /// What is typed.
    text: String,
    wrong: bool,
    open: Option<Ticket<Vec<PathBuf>>>,
    save: Option<(Ticket<Option<PathBuf>>, Asked)>,
    /// What is ready for the printer.
    done: Arc<Mutex<Option<PathBuf>>>,
    hears: bool,
    /// Those that are kept, as they were a second ago at most.
    kept: Option<(std::time::Instant, Vec<calibration::Kept>)>,
}
fn id() -> Id {
    Id::new("calib")
}
/// `display.calibrate`: the section is there, open.
pub fn show(s: &mut Session, ui: &mut Ui) {
    ui.persist.set_bool("section/app/calibrate", true);
    crate::bars::show_setting(s, ui, "calibrate")
}
/// Esc while a colour is in the viewer: it ends. False: there is none.
pub fn escape(s: &mut Session, ui: &mut Ui) -> bool {
    let on = s.app.calibration.shown("viewer").is_some();
    if on {
        call(s, ui, json!({"action": "stop"}));
    }
    on
}
fn call(s: &mut Session, ui: &mut Ui, mut a: Value) -> bool {
    a["op"] = json!("calibrate");
    let ok = s.run(ui, "device", a).is_some();
    ui.relayout();
    ok
}
fn zh() -> bool {
    pn_ui::i18n::pick("en", "zh") == "zh"
}
/// A name that no calibration has.
fn free(base: &str, kept: &[calibration::Kept]) -> String {
    let base: String = base.replace(['/', '\\', ':'], "-").trim().trim_start_matches(['.', '~']).chars().take(50).collect();
    let base = if base.is_empty() { tr("calib.unnamed").text.to_string() } else { base };
    (1..).map(|n| if n == 1 { base.clone() } else { format!("{base} {n}") }).find(|n| !kept.iter().any(|k| k.name == *n)).unwrap_or(base)
}
fn rows(ui: &mut Ui, what: &str) -> pn_base::Rect {
    let t = ui.theme;
    let r = ui.alloc_fill(28.0);
    ui.draw.text_elided(rect(r.x + 10.0, r.y, 92.0, r.h), what, T11, t.text_2, Align::Left, Elide::End);
    rect(r.x + 106.0, r.y + 3.0, (r.w - 116.0).max(60.0), 22.0)
}
pub fn section(ui: &mut Ui, s: &mut Session) {
    let mut st = std::mem::take(ui.state::<State>(id()));
    if !std::mem::replace(&mut st.hears, true) {
        let w = ui.waker();
        s.app.calibration.listen(move || w.wake())
    }
    answers(ui, s, &mut st);
    if Section::new(tr("calib.title")).addr("app/calibrate").persist("app/calibrate").closed(true).show(ui).open {
        ui.scope("calibrate", |ui| match s.app.calibration.now() {
            Some(n) => going(ui, s, &mut st, &n),
            None => idle(ui, s, &mut st),
        });
        ui.space(6.0)
    }
    *ui.state::<State>(id()) = st
}
fn idle(ui: &mut Ui, s: &mut Session, st: &mut State) {
    let at = rows(ui, tr("calib.where").text);
    let mut i = st.feed as usize;
    Segmented::new(crate::desk::cap("calib.where"), &[Choice::new("viewer", tr("calib.viewer").text), Choice::new("feed", tr("calib.feed").text)]).at(at).show(ui, &mut i);
    st.feed = i == 1;
    let at = rows(ui, tr("calib.set").text);
    let names: Vec<String> = cal::SETS.iter().map(|s| cal::patches(s).len().to_string()).collect();
    let all: Vec<Choice> = cal::SETS.iter().zip(&names).map(|(id, n)| Choice::new(id, n)).collect();
    Segmented::new(crate::desk::cap("calib.set"), &all).at(at).show(ui, &mut st.set);
    let shown: Vec<_> = crate::displays::others(s).into_iter().filter(|d| crate::displays::feed_on(ui, d)).collect();
    let on = if st.feed { shown.first().map(|d| d.name.clone()) } else { crate::displays::home(s).map(|d| d.name.clone()) }.unwrap_or_default();
    if st.kept.as_ref().is_none_or(|k| k.0.elapsed().as_secs_f32() > 1.0) {
        st.kept = Some((std::time::Instant::now(), calibration::all()))
    }
    let kept = st.kept.as_ref().map(|k| k.1.clone()).unwrap_or_default();
    let usual = free(&on, &kept);
    let at = rows(ui, tr("calib.name").text);
    TextField::new(Caption::keyed("name", tr("calib.name").text)).placeholder(&usual).at(at).show(ui, &mut st.name);
    let why = if !s.open { Some(tr("view.no_project").text) } else if st.feed && shown.is_empty() { Some(tr("calib.no_feed").text) } else { None };
    ui.row(28.0, |ui| {
        ui.space(10.0);
        if Button::new(tr("calib.begin")).unavailable(why).show(ui).clicked {
            let name = if st.name.trim().is_empty() { usual.clone() } else { st.name.trim().to_string() };
            if call(s, ui, json!({"action": "start", "name": name, "set": cal::SETS[st.set.min(2)], "surface": if st.feed { "feed" } else { "viewer" }})) {
                (st.text, st.name, st.kept) = Default::default()
            }
        }
    });
    for k in kept {
        ui.scope(k.name.as_str(), |ui| {
            let said = [k.before().map(|b| figures("calib.before", &b)), k.after().map(|b| figures("calib.after", &b))].into_iter().flatten().collect::<Vec<_>>().join(" · ");
            line(ui, "kept", &if said.is_empty() { k.name.clone() } else { format!("{} · {said}", k.name) }, ui.theme.text_2);
            ui.row(26.0, |ui| {
                ui.space(10.0);
                if Button::new(Caption::keyed("goOn", &trf("calib.go_on", &[("name", &k.name)]))).ghost().unavailable(why).show(ui).clicked {
                    call(s, ui, json!({"action": "start", "name": k.name, "surface": if st.feed { "feed" } else { "viewer" }}));
                }
                if k.before().is_some() && Button::new(Caption::keyed("reportOf", &trf("calib.report_of", &[("name", &k.name)]))).ghost().show(ui).clicked {
                    save(ui, st, &k.name)
                }
            })
        });
    }
}
fn figures(key: &'static str, s: &cal::Summary) -> String {
    trf(key, &[("mean", &num!("{:.2}", s.mean)), ("max", &num!("{:.2}", s.max))])
}
fn going(ui: &mut Ui, s: &mut Session, st: &mut State, n: &Now) {
    let t = ui.theme;
    let all = &n.patches;
    let left = n.left();
    let of = all.len().to_string();
    let what = all.get(n.at).map_or(String::new(), |p| if zh() { pn_commands::tools::calibrate::zh_name(&p.name) } else { p.name.clone() });
    line(ui, "name", &n.kept.name, t.text_1);
    let said = if left == 0 { trf("calib.all", &[("of", &of)]) } else { trf(if n.check { "calib.check" } else { "calib.measure" }, &[("n", &(n.at + 1).to_string()), ("of", &of), ("name", &what)]) };
    line(ui, "now", &said, t.text_2);
    let at = rows(ui, tr("calib.reading").text);
    let mut sent = false;
    let wrong = st.wrong.then(|| tr("calib.three").text);
    // (Return reads it, and the field stays for the next one)
    let f = TextField::new(Caption::keyed("reading", tr("calib.reading").text)).placeholder(tr("calib.xyz").text).invalid(wrong).sends(&mut sent).at(at).show(ui, &mut st.text);
    st.wrong &= !f.changed;
    if sent && !st.text.trim().is_empty() {
        match numbers(&st.text) {
            Some(l) => if call(s, ui, json!({"action": "read", "xyz": l})) { st.text.clear() },
            None => st.wrong = true,
        }
    }
    ui.row(28.0, |ui| {
        ui.space(10.0);
        for (key, d) in [("calib.prev", -1i64), ("calib.next", 1)] {
            if Button::new(tr(key)).ghost().show(ui).clicked {
                let k = all.len().max(1) as i64;
                call(s, ui, json!({"action": "show", "patch": (n.at as i64 + d).rem_euclid(k) + 1}));
            }
        }
    });
    ui.row(28.0, |ui| {
        ui.space(10.0);
        if Button::new(tr("calib.file")).show(ui).clicked {
            let p = OpenPanel::file().types(&["csv", "tsv", "txt", "ti3", "cgats", "cgt"]).title(tr("calib.files").text);
            st.open = Some(ui.plat.open_panel(p));
            ui.repaint_after(0.1)
        }
        if Button::new(tr("calib.colours")).ghost().show(ui).clicked {
            let name = format!("{} {}", n.kept.name, tr("calib.set").text);
            let t = ui.plat.save_panel(SavePanel { title: tr("calib.colours").text.trim_end_matches('…').into(), name, ..Default::default() });
            st.save = Some((t, Asked::Colours(n.kept.name.clone())));
            ui.repaint_after(0.1)
        }
    });
    let lack = !cal::lacks(&n.kept.readings).is_empty();
    ui.row(28.0, |ui| {
        ui.space(10.0);
        let b = Button::new(tr("calib.build"));
        let b = if !n.check && left == 0 { b.primary() } else { b };
        if b.unavailable(lack.then(|| tr("calib.lack").text)).show(ui).clicked {
            call(s, ui, json!({"action": "build"}));
        }
    });
    for x in [n.kept.before().map(|b| ("calib.before", b)), n.kept.after().map(|b| ("calib.after", b))].into_iter().flatten() {
        line(ui, x.0, &figures(x.0, &x.1), if x.0 == "calib.after" && x.1.max <= 1.0 { t.ok } else { t.text_2 })
    }
    if n.check {
        ui.row(28.0, |ui| {
            ui.space(10.0);
            for (key, surface) in [("calib.use_viewer", "viewer"), ("calib.use_feed", "feed")] {
                if Button::new(tr(key)).show(ui).clicked {
                    call(s, ui, json!({"action": "use", "surface": surface}));
                }
            }
        });
    }
    let none = n.kept.before().is_none().then(|| tr("calib.lack").text);
    ui.row(28.0, |ui| {
        ui.space(10.0);
        if Button::new(tr("calib.report")).ghost().unavailable(none).show(ui).clicked {
            save(ui, st, &n.kept.name)
        }
        if Button::new(tr("calib.print")).ghost().unavailable(none).show(ui).clicked {
            if s.driven {
                return ui.held_back(tr("calib.person").text);
            }
            let dir = pn_commands::files::passing();
            if let Err(e) = std::fs::create_dir_all(&dir) {
                return s.toast(ui, Toast::new(ToastKind::Error, e.to_string()));
            }
            let to = dir.join("calibration.pdf");
            write(ui, s, &n.kept.name, &to, Some(st.done.clone()))
        }
    });
    ui.row(28.0, |ui| {
        ui.space(10.0);
        if Button::new(tr("calib.end")).show(ui).clicked {
            st.kept = None;
            call(s, ui, json!({"action": "stop"}));
        }
    });
}
/// X, Y and Z as they are typed: between them spaces, commas or semicolons.
fn numbers(t: &str) -> Option<[f64; 3]> {
    let at = |seps: &[char]| t.split(|c: char| c.is_whitespace() || seps.contains(&c)).filter(|x| !x.is_empty()).map(|x| x.replace(',', ".").parse::<f64>().ok()).collect::<Option<Vec<f64>>>();
    // (a comma inside of a number is a point where spaces or semicolons part them)
    [at(&[';']), at(&[';', ','])].into_iter().flatten().find_map(|v| <[f64; 3]>::try_from(v).ok())
}
fn save(ui: &mut Ui, st: &mut State, name: &str) {
    let t = ui.plat.save_panel(SavePanel { title: tr("calib.report").text.trim_end_matches('…').into(), name: format!("{name}.pdf"), extensions: vec!["pdf".into(), "html".into(), "csv".into()], ..Default::default() });
    st.save = Some((t, Asked::Report(name.into())));
    ui.repaint_after(0.1)
}
/// The report is written; `then`: it goes to the printer.
fn write(ui: &mut Ui, s: &mut Session, name: &str, to: &Path, then: Option<Arc<Mutex<Option<PathBuf>>>>) {
    if call(s, ui, json!({"action": "report", "name": name, "path": to, "language": if zh() { "zh" } else { "en" }, "overwrite": true})) {
        match then {
            Some(d) => if let Ok(mut d) = d.lock() { *d = Some(to.into()) },
            None => s.toast(ui, Toast::new(ToastKind::Ok, pn_base::file_name(&to.to_string_lossy()))),
        }
    }
}
fn answers(ui: &mut Ui, s: &mut Session, st: &mut State) {
    if let Some(t) = st.open.take() {
        match t.poll() {
            Some(v) => if let Some(f) = v.into_iter().next() {
                call(s, ui, json!({"action": "read", "readings": f}));
            },
            None => {
                st.open = Some(t);
                ui.repaint_after(0.1)
            }
        }
    }
    if let Some((t, a)) = st.save.take() {
        match t.poll() {
            Some(None) => {}
            Some(Some(f)) => match a {
                Asked::Report(n) => write(ui, s, &n, &f, None),
                // (as many pictures as there are colours: behind)
                Asked::Colours(n) => {
                    let (app, here) = (s.app.clone(), s.app.here());
                    let x = json!({"op": "calibrate", "action": "patches", "name": n, "folder": f, "overwrite": true});
                    s.tasks.spawn_told(tr("calib.colours").text.trim_end_matches('…'), "export", ui.waker(), move |_| {
                        let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
                        app.for_project(&here, || app.call(&c, "device", x)).map(drop)
                    });
                }
            },
            None => {
                st.save = Some((t, a));
                ui.repaint_after(0.1)
            }
        }
    }
    let ready = st.done.lock().ok().and_then(|mut d| d.take());
    if let Some(p) = ready {
        ui.plat.print(&p)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_as_they_are_typed() {
        for t in ["95.1 100 108.8", "95.1, 100, 108.8", "95,1 100 108,8", "95,1; 100; 108,8", " 95.1\t100\t108.8 "] {
            assert_eq!(numbers(t), Some([95.1, 100.0, 108.8]), "{t}");
        }
        for t in ["", "95.1", "95.1 100", "a b c", "1 2 3 4"] {
            assert_eq!(numbers(t), None, "{t}");
        }
    }
}
