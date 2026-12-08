//! What is written, by hand (title-font-tools, title-data): the font browser (each family in its own letters, favourites, fonts that may be used), words that no
//! dictionary has, titles from a table. Every one the command that an agent calls.
use crate::objects::*;
use crate::session::Session;
use pn_commands::tools::spelling;
use pn_model::{Clip, ClipKind, schemas};
use pn_render::titles;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::path::PathBuf;

pub const STRINGS: &[Entry] = &[
    ("fonts.title", "Fonts", "字体"),
    ("fonts.find", "Find a font", "查找字体"),
    ("fonts.all", "All", "全部"),
    ("fonts.liked", "Favourites", "收藏"),
    ("fonts.allowed", "Allowed", "许可"),
    ("fonts.cjk", "Chinese", "中文"),
    ("fonts.like", "Favourite", "收藏"),
    ("fonts.allow", "May be used in this project", "本项目可以使用"),
    ("fonts.not_allowed", "Not one of the fonts that may be used in this project", "不在本项目许可的字体中"),
    ("fonts.none", "No such font", "没有这样的字体"),
    ("fonts.no_title", "Choose titles first", "先选择标题"),
    ("spell.title", "Spelling", "拼写"),
    ("spell.none", "Every word is in a dictionary", "所有词都在词典中"),
    ("spell.found", "{n} words that no dictionary has", "词典中没有的词：{n}"),
    ("spell.ignore", "It is right", "视为正确"),
    ("spell.guess", "Replace with", "替换为"),
    ("spell.no_guess", "Nothing similar", "没有相近的词"),
    ("spell.font", "{font}: {why}", "字体 {font}：{why}"),
    ("spell.not_installed", "not installed", "未安装"),
    ("spell.other", "{n} texts have no dictionary on this Mac", "{n} 段文字在本机没有词典"),
    ("data.title", "Titles from table", "由表格生成标题"),
    ("data.rows", "{n} rows", "{n} 行"),
    ("data.look", "Look", "样式"),
    ("data.at", "Begins at", "开始于"),
    ("data.dur", "Length", "时长"),
    ("data.key", "Named by", "以此列为标识"),
    ("data.after", "One after the other", "依次排列"),
    ("data.usual", "5 s each", "各 5 秒"),
    ("data.empty", "The table has no rows", "表格没有行"),
    ("data.number", "Number of the row", "行号"),
    ("data.text", "Text", "文字"),
    ("data.columns", "Columns: {list}", "列：{list}"),
    ("data.make", "Add {n} titles", "添加 {n} 个标题"),
    ("data.made", "{n} titles were added", "已添加 {n} 个标题"),
    ("data.encoding", "Text encoding", "文字编码"),
    ("data.auto", "Automatic", "自动"),
    ("data.auto_is", "Automatic ({what})", "自动（{what}）"),
    ("data.unknown", "The text encoding of this table is not known: choose it", "无法识别此表格的文字编码，请选择"),
    ("data.ask", "Fill titles from “{name}”?", "用“{name}”填充标题吗？"),
    ("data.ask_why", "The project names this table, which does not lie with it and was not chosen on this Mac. Its words come into the project.", "项目指定了这个表格，但它不在项目的文件夹中，也不是在本机选择的。其中的文字会写入项目。"),
    ("data.ask_yes", "Fill titles", "填充标题"),
    ("data.none", "No title here is filled from a table or from clips", "此处没有由表格或片段填充的标题"),
    ("data.no_clips", "Choose clips of footage first", "先选择素材片段"),
    ("data.updated", "{n} titles changed, {same} are as they were", "{n} 个标题已更新，{same} 个不变"),
    ("data.left", "{n} could not be found again: {why}", "{n} 个找不到对应内容：{why}"),
];
#[derive(Default, PartialEq, Copy, Clone)]
enum Which {
    #[default]
    All,
    Liked,
    Allowed,
    Cjk,
}
/// What is open.
#[derive(Default)]
pub struct Writing {
    find: String,
    which: Which,
    /// Read again after each change.
    liked: Option<Vec<String>>,
    /// The answer of a check, and the state of the project it is of.
    found: Option<(u64, Value)>,
    table: Option<Table>,
    open: Option<Ticket<Vec<PathBuf>>>,
    /// The panel that asks where a table lies now, and what it was.
    moved: Option<(Ticket<Vec<PathBuf>>, String)>,
    /// Whether a timeline has titles of a table: looked for once in a state of the project.
    bound: std::cell::Cell<Option<(u64, pn_base::Id, bool)>>,
}
/// Text encodings of a table: what is found, and those that can be said (`title`, `encoding`), by the names that they have everywhere.
const ENCODINGS: [(&str, &str); 10] = [("auto", ""), ("utf8", "UTF-8"), ("utf16le", "UTF-16 LE"), ("utf16be", "UTF-16 BE"), ("gb18030", "GB18030"), ("big5", "Big5"), ("shift_jis", "Shift JIS"), ("euc_jp", "EUC-JP"), ("euc_kr", "EUC-KR"), ("windows1252", "Windows-1252")];
/// The place of one among them; the first where it is none of them.
pub fn encoding_at(id: &str) -> usize {
    ENCODINGS.iter().position(|e| e.0 == id).unwrap_or(0)
}
pub fn encoding_id(at: usize) -> &'static str {
    ENCODINGS[at].0
}
/// They as choices. `auto`: what stands at the first one.
pub fn encodings(auto: &str) -> Vec<Choice<'_>> {
    ENCODINGS.iter().map(|e| Choice::new(e.0, if e.1.is_empty() { auto } else { e.1 })).collect()
}
struct Table {
    path: String,
    /// What was found of its encoding ("Big5, 71 %"), where that is a guess; which one was said; nothing can tell.
    guess: String,
    encoding: usize,
    unknown: bool,
    columns: Vec<String>,
    rows: usize,
    text: String,
    look: usize,
    at: usize,
    dur: usize,
    key: usize,
}
fn fonts_id() -> Id {
    Id::new("writing.fonts")
}
fn spell_id() -> Id {
    Id::new("writing.spelling")
}
fn table_id() -> Id {
    Id::new("writing.table")
}
/// Titles that are meant.
pub fn chosen(s: &Session) -> Vec<pn_base::Id> {
    s.target_clips().into_iter().filter(|c| c.kind == ClipKind::Title).map(|c| c.id).collect()
}
/// Letters of both languages, whichever the window has.
const SAMPLE: &str = "Aa 永字八法 0123";
pub const IDS: [&str; 6] = ["title.fonts", "title.spelling", "title.fromTable", "title.fromClips", "title.dataUpdate", "title.dataRelease"];
pub fn why(s: &Session, id: &str) -> Option<&'static str> {
    let bound = || {
        let Some(q) = s.seq() else { return false };
        let memo = &s.win.writing.bound;
        match memo.get() {
            Some((rev, of, is)) if (rev, of) == (s.f.rev, q.id) => is,
            _ => {
                let is = q.video.iter().flat_map(|t| &t.clips).any(|c| c.data.is_some());
                memo.set(Some((s.f.rev, q.id, is)));
                is
            }
        }
    };
    match id {
        "title.spelling" | "title.fromTable" => s.seq().is_none().then(|| tr("reason.no_timeline").text),
        "title.fonts" => chosen(s).is_empty().then(|| tr("fonts.no_title").text),
        "title.fromClips" => footage(s).is_empty().then(|| tr("data.no_clips").text),
        _ => (!bound()).then(|| tr("data.none").text),
    }
}
fn footage(s: &Session) -> Vec<pn_base::Id> {
    s.target_clips().into_iter().filter(|c| c.kind == ClipKind::Media && s.is_video(c.id)).map(|c| c.id).collect()
}
fn addrs(v: &[pn_base::Id]) -> Vec<String> {
    v.iter().map(|c| format!("clip:{c}")).collect()
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) {
    let name = ui.cmds.label(id).to_string();
    match id {
        "title.fonts" => {
            s.win.writing.liked = None;
            ui.open_popup(fonts_id(), fonts_id())
        }
        "title.spelling" => {
            s.win.writing.found = None;
            ui.open_popup(spell_id(), spell_id())
        }
        "title.fromTable" => {
            let p = OpenPanel::file().types(&["csv", "tsv", "txt"]).title(name);
            s.win.writing.open = Some(ui.plat.open_panel(p))
        }
        "title.fromClips" => {
            let v = footage(s);
            s.run(ui, "title", json!({"op": "from_clips", "clips": addrs(&v), "mapping": {"text": "{clip}"}, "preset": "lower_third", "label": name}));
        }
        "title.dataUpdate" => {
            let v: Vec<pn_base::Id> = s.target_clips().into_iter().filter(|c| c.data.is_some()).map(|c| c.id).collect();
            let mut a = json!({"op": "data_update", "label": name});
            // (those that are chosen, else all of them)
            if !v.is_empty() {
                a["clips"] = json!(addrs(&v))
            }
            update(s, ui, a)
        }
        _ => {
            let v: Vec<pn_base::Id> = s.target_clips().into_iter().filter(|c| c.data.is_some()).map(|c| c.id).collect();
            let mut a = json!({"op": "data_release", "label": name});
            if !v.is_empty() {
                a["clips"] = json!(addrs(&v))
            }
            s.run(ui, "title", a);
        }
    }
}
/// Titles are filled again from what they were filled from. A table that only the film names is asked about first, by its place.
pub fn update(s: &mut Session, ui: &mut Ui, a: Value) {
    let Some(q) = s.seq().cloned() else { return };
    let named: Option<Vec<pn_base::Id>> = a["clips"].as_array().map(|l| l.iter().filter_map(|x| x.as_str()?.strip_prefix("clip:")?.parse().ok()).collect());
    let Some(f) = pn_commands::tools::strange_tables(&s.f.p, &q, named.as_deref()).into_iter().next() else { return fill(s, ui, a) };
    let of = |c: &pn_model::ClipRef| c.data.as_ref().is_some_and(|d| d.path == f) && named.as_ref().is_none_or(|v| v.contains(&c.id));
    let all: Vec<pn_base::Id> = q.video.iter().flat_map(|t| &t.clips).filter(|c| of(c)).map(|c| c.id).collect();
    let (shown, here) = (pn_base::plain::shown(&pn_base::with_tilde(&f)), s.app.here());
    s.win.ask.push_back(crate::win::Ask {
        key: "table",
        secret: String::new(),
        title: trf("data.ask", &[("name", pn_base::file_name(&shown))]),
        body: format!("{}\n{shown}", tr("data.ask_why").text),
        safe: tr("ui.cancel").text.into(),
        proceed: tr("data.ask_yes").text.into(),
        then: Box::new(move |s, ui| {
            if !s.meant(ui, &here) {
                return;
            }
            // (said so, it is chosen on this Mac: the next one, and then all)
            let one = json!({"op": "data_update", "clips": addrs(&all), "path": f, "label": a["label"]});
            if s.run(ui, "title", one).is_some() {
                update(s, ui, a)
            }
        }),
        otherwise: None,
        cancel: None,
    });
    ui.relayout()
}
/// Titles are filled again, and what came of it is said.
fn fill(s: &mut Session, ui: &mut Ui, a: Value) {
    let Some(o) = s.run(ui, "title", a) else { return };
    let n = |k: &str| o.json[k].as_array().map_or(0, Vec::len).to_string();
    let text = trf("data.updated", &[("n", &n("updated")), ("same", &o.json["same"].to_string())]);
    s.say(ui, &text);
    if let Some(l) = o.json["left"].as_array().filter(|l| !l.is_empty()) {
        let w = l[0]["why"].as_str().unwrap_or("");
        let w = crate::said::told(w);
        s.toast(ui, Toast::new(ToastKind::Warn, trf("data.left", &[("n", &l.len().to_string()), ("why", &w)])))
    }
}
/// Asks where a table lies now.
pub fn choose(s: &mut Session, ui: &mut Ui, was: &str) {
    let p = OpenPanel::file().types(&["csv", "tsv", "txt"]).title(pn_base::file_name(was).to_string());
    s.win.writing.moved = Some((ui.plat.open_panel(p), was.into()))
}
/// Once per pass: answers of panels, and what is open.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    if let Some(v) = s.win.writing.open.as_ref().and_then(|t| t.poll()) {
        s.win.writing.open = None;
        if let Some(f) = v.first() {
            load(s, ui, &f.to_string_lossy())
        }
        ui.relayout()
    }
    if let Some((v, was)) = s.win.writing.moved.as_ref().and_then(|(t, was)| Some((t.poll()?, was.clone()))) {
        s.win.writing.moved = None;
        // (all titles of the timeline that it filled)
        let of = |c: &pn_model::ClipRef| c.data.as_ref().is_some_and(|d| d.path == was);
        let all: Vec<pn_base::Id> = s.seq().map_or(vec![], |q| q.video.iter().flat_map(|t| &t.clips).filter(|c| of(c)).map(|c| c.id).collect());
        if let Some(f) = v.first().filter(|_| !all.is_empty()) {
            let label = format!("{} · {}", tr("data.update").text, pn_base::file_name(&was));
            fill(s, ui, json!({"op": "data_update", "clips": addrs(&all), "path": f.to_string_lossy(), "label": label}))
        }
        ui.relayout()
    }
    let full = ui.screen();
    let at = rect(full.cx(), dim::TOP - 8.0, 1.0, 1.0);
    if ui.popup_open(fonts_id()) {
        ui.popup(fonts_id(), &PopupOpts::new(at, 420.0).align(0.5).height((full.h * 0.7).clamp(240.0, 560.0)), |ui| fonts(s, ui));
    }
    if ui.popup_open(spell_id()) {
        ui.popup(spell_id(), &PopupOpts::new(at, 520.0).align(0.5).height((full.h * 0.7).clamp(240.0, 560.0)), |ui| words(s, ui));
    }
    if ui.popup_open(table_id()) {
        ui.popup(table_id(), &PopupOpts::new(at, 440.0).align(0.5), |ui| table(s, ui));
    }
}
/// A table that was chosen: what it has.
pub fn load(s: &mut Session, ui: &mut Ui, path: &str) {
    if let Some(t) = read(s, ui, path, 0) {
        s.win.writing.table = Some(t);
        ui.open_popup(table_id(), table_id())
    }
}
/// What a table has when it is read in an encoding. None: it cannot be read, and why was said.
fn read(s: &mut Session, ui: &mut Ui, path: &str, encoding: usize) -> Option<Table> {
    let o = match s.try_run(ui, "title", json!({"op": "data", "path": path, "encoding": ENCODINGS[encoding].0})) {
        Ok(o) => o,
        // (nothing tells what its letters are: the person can)
        Err(e) if encoding == 0 && format!("{e:#}").contains("unknown text encoding") => {
            return Some(Table { path: path.into(), guess: String::new(), encoding, unknown: true, columns: vec![], rows: 0, text: String::new(), look: 0, at: 0, dur: 0, key: 0 });
        }
        Err(e) => {
            s.refused(ui, "title", Some(tr("data.title").text), &format!("{e:#}"));
            return None;
        }
    };
    let guess = o.json["encoding"].as_str().unwrap_or("").to_string();
    let columns: Vec<String> = o.json["columns"].as_array().into_iter().flatten().filter_map(|c| c.as_str().map(str::to_string)).collect();
    let text = columns.iter().take(2).map(|c| format!("{{{c}}}")).collect::<Vec<_>>().join("\n");
    Some(Table { path: path.into(), guess, encoding, unknown: false, rows: o.json["rows"].as_u64().unwrap_or(0) as usize, columns, text, look: 0, at: 0, dur: 0, key: 0 })
}
fn head(ui: &mut Ui, text: &str) {
    let r = ui.alloc_fill(20.0);
    let c = ui.theme.text_2;
    ui.draw.text_elided(r, text, T11.weight(600), c, Align::Left, Elide::Middle);
}
fn line(ui: &mut Ui, key: &str, text: &str, warn: bool) {
    let r = ui.alloc_fill(18.0);
    let t = ui.theme;
    ui.draw.text_elided(r, text, T11, if warn { t.warn } else { t.text_3 }, Align::Left, Elide::End);
    ui.node(Id::NONE, key, r, Role::Text, text, |_| {});
}

// ------------------------------------------------------------------ fonts
fn fonts(s: &mut Session, ui: &mut Ui) {
    let t = ui.theme;
    let titles_ = chosen(s);
    head(ui, tr("fonts.title").text);
    SearchField::new(Caption::keyed("find", tr("fonts.find").text)).placeholder(tr("fonts.find").text).fill().show(ui, &mut s.win.writing.find);
    ui.space(6.0);
    let items = [Choice::new("all", tr("fonts.all").text), Choice::new("liked", tr("fonts.liked").text), Choice::new("allowed", tr("fonts.allowed").text), Choice::new("cjk", tr("fonts.cjk").text)];
    let all_of = [Which::All, Which::Liked, Which::Allowed, Which::Cjk];
    let mut i = all_of.iter().position(|w| *w == s.win.writing.which).unwrap_or(0);
    let r = ui.alloc_fill(22.0);
    Segmented::new(Caption::keyed("which", tr("fonts.title").text), &items).at(r).show(ui, &mut i);
    s.win.writing.which = all_of[i];
    ui.space(6.0);
    let liked = s.win.writing.liked.get_or_insert_with(spelling::favourites).clone();
    let rules = s.f.p.writing.clone();
    let families = crate::params::look::families();
    let find = s.win.writing.find.to_lowercase();
    let which = s.win.writing.which;
    let mut list: Vec<&titles::FontFamily> = families
        .iter()
        .filter(|f| find.is_empty() || f.name.to_lowercase().contains(&find) || f.local.to_lowercase().contains(&find))
        .filter(|f| match which {
            Which::All => true,
            Which::Liked => liked.contains(&f.name),
            Which::Allowed => !rules.fonts.is_empty() && rules.allows(&f.name),
            Which::Cjk => f.cjk,
        })
        .collect();
    // those that people like first
    list.sort_by_key(|f| !liked.contains(&f.name));
    if list.is_empty() {
        line(ui, "none", tr(if families.is_empty() { "param.reading_fonts" } else { "fonts.none" }).text, false);
        ui.relayout();
        return;
    }
    // the words of the title in every font
    let words = s.seq().and_then(|q| q.clip(*titles_.first()?).map(|c| c.gen_params.text("text").lines().next().unwrap_or("").trim().chars().take(24).collect::<String>())).filter(|t| !t.is_empty()).unwrap_or_else(|| SAMPLE.into());
    let area = ui.alloc_fill((ui.avail().h - 8.0).max(120.0));
    let now = s.seq().and_then(|q| Some(q.clip(*titles_.first()?)?.gen_params.text("font").to_string())).unwrap_or_default();
    ScrollArea::vertical("list").show(ui, area, |ui| {
        for f in list {
            let mut r = ui.alloc_fill(40.0);
            if !ui.builds(r) {
                continue;
            }
            ui.push_scope(f.name.as_str());
            let full = r;
            let allowed = rules.allows(&f.name);
            let on = liked.contains(&f.name);
            let b = r.cut_r(26.0).mid_strip(dim::CTL_S);
            let mine = rules.fonts.iter().any(|x| x.eq_ignore_ascii_case(&f.name));
            if IconButton::new("check", Caption::keyed("allow", tr("fonts.allow").text)).on(mine).small().at(b).show(ui).clicked {
                let l = format!("{} · {}", tr("fonts.allow").text, f.local);
                s.run(ui, "title", json!({"op": "font_set", "fonts": [f.name], "allowed": !mine, "label": l}));
            }
            let b = r.cut_r(26.0).mid_strip(dim::CTL_S);
            if IconButton::new(if on { "star_filled" } else { "star" }, Caption::keyed("like", tr("fonts.like").text)).on(on).small().at(b).show(ui).clicked {
                let l = format!("{} · {}", tr("fonts.like").text, f.local);
                s.run(ui, "title", json!({"op": "font_set", "fonts": [f.name], "favourite": !on, "label": l}));
                s.win.writing.liked = None
            }
            let id = ui.id_of("row");
            let o = ui.interact(r, id, Sense::CLICK);
            ui.row_fill(r, f.name == now, o.hovered, false);
            let shade = if allowed { t.text_1 } else { t.text_4 };
            let mut inner = r.inset2(6.0, 0.0);
            let top = inner.cut_t(24.0);
            ui.draw.text_elided(top, &words, Font { family: pn_ui::text::Family::Named(crate::params::look::intern(&f.name)), ..Font::ui(16.0, 400) }, shade, Align::Left, Elide::End);
            ui.draw.text_elided(inner, &f.local, T10, t.text_3, Align::Left, Elide::End);
            if !allowed {
                ui.tooltip(&o, &f.local, None, Some(tr("fonts.not_allowed").text))
            }
            ui.node(id, "row", full, Role::Button, &f.local, |_| {});
            let put = json!({"op": "set", "clips": addrs(&titles_), "values": {"font": f.name}, "label": format!("{} · {}", tr("fonts.title").text, f.local)});
            if o.hovered && !titles_.is_empty() && f.name != now {
                s.hover_choice(ui, &f.local, "writing.font", "title", put.clone(), None)
            }
            if o.clicked && !titles_.is_empty() {
                s.run(ui, "title", put);
            }
            ui.pop_scope();
        }
    });
}

// ------------------------------------------------------------------ spelling
fn words(s: &mut Session, ui: &mut Ui) {
    let t = ui.theme;
    head(ui, tr("spell.title").text);
    let now = s.f.rev;
    if s.win.writing.found.as_ref().is_none_or(|f| f.0 != now) {
        let Some(o) = s.run(ui, "qc", json!({"op": "spelling"})) else {
            ui.close_popup(spell_id());
            return;
        };
        s.win.writing.found = Some((now, o.json))
    }
    let Some((_, found)) = s.win.writing.found.clone() else { return };
    let list = found["issues"].as_array().cloned().unwrap_or_default();
    let fonts = found["fonts"].as_array().cloned().unwrap_or_default();
    let said = if list.is_empty() { tr("spell.none").text.to_string() } else { trf("spell.found", &[("n", &list.len().to_string())]) };
    line(ui, "count", &said, false);
    if let Some(n) = found["not_checked"].as_array().map(Vec::len) {
        line(ui, "other", &trf("spell.other", &[("n", &n.to_string())]), false)
    }
    let area = ui.alloc_fill((ui.avail().h - 8.0).max(120.0));
    ScrollArea::vertical("list").show(ui, area, |ui| {
        for (i, f) in fonts.iter().enumerate() {
            let why = tr(if f["why"] == "not installed" { "spell.not_installed" } else { "fonts.not_allowed" }).text;
            line(ui, &format!("font{i}"), &trf("spell.font", &[("font", f["font"].as_str().unwrap_or("")), ("why", why)]), true)
        }
        for (i, x) in list.iter().enumerate() {
            let mut r = ui.alloc_fill(34.0);
            if !ui.builds(r) {
                continue;
            }
            ui.push_scope(("issue", i));
            let word = x["word"].as_str().unwrap_or("").to_string();
            let address = x["address"].as_str().unwrap_or("").to_string();
            let b = r.cut_r(96.0).mid_strip(dim::CTL);
            if Button::new(Caption::keyed("ignore", tr("spell.ignore").text)).at(b).show(ui).clicked {
                let l = format!("{} · {word}", tr("spell.ignore").text);
                s.run(ui, "title", json!({"op": "words", "words": [word], "label": l}));
            }
            r.cut_r(6.0);
            let guesses: Vec<String> = x["guesses"].as_array().into_iter().flatten().filter_map(|g| g.as_str().map(str::to_string)).collect();
            let mut items = vec![Choice::new("", tr("spell.guess").text)];
            items.extend(guesses.iter().map(|g| Choice::new(g, g)));
            let (mut n, mut hover) = (0, None);
            let gr = r.cut_r(150.0).mid_strip(dim::CTL);
            let clip = address.strip_prefix("clip:").and_then(|a| a.split(' ').next()?.parse::<pn_base::Id>().ok());
            let title = clip.and_then(|c| s.seq()?.clip(c).cloned()).filter(|c| c.kind == ClipKind::Title);
            let none = if guesses.is_empty() || title.is_none() { Some(tr("spell.no_guess").text) } else { None };
            let o = Dropdown::new(Caption::keyed("guess", tr("spell.guess").text), &items).unavailable(none).at(gr).show_preview(ui, &mut n, &mut hover);
            if let Some(c) = &title {
                let put = |g: &str| json!({"op": "set", "clips": [format!("clip:{}", c.id)], "text": replaced(c, x, g), "label": format!("{} · {word} → {g}", tr("spell.title").text)});
                if let Some(g) = hover.and_then(|h| h.checked_sub(1)).and_then(|h| guesses.get(h)) {
                    s.hover_choice(ui, g, "writing.spell", "title", put(g), None)
                }
                if o.changed && n > 0 {
                    s.run(ui, "title", put(&guesses[n - 1]));
                }
            }
            r.cut_r(6.0);
            let id = ui.id_of("row");
            let o = ui.interact(r, id, Sense::CLICK);
            ui.row_fill(r, false, o.hovered, false);
            let mut inner = r.inset2(6.0, 2.0);
            let top = inner.cut_t(15.0);
            ui.draw.text_elided(top, &word, T11.weight(600), t.warn, Align::Left, Elide::End);
            ui.draw.text_elided(inner, &x["text"].as_str().unwrap_or("").replace('\n', " "), T10, t.text_3, Align::Left, Elide::End);
            ui.node(id, "row", r, Role::Button, &word, |_| {});
            // where it is
            if o.clicked {
                if let Some(c) = clip.and_then(|c| s.seq()?.clip(c).cloned()) {
                    s.push_back();
                    s.place_playhead(c.start + c.dur / 2, false);
                    s.sel.clear();
                    s.sel.add(Obj::Clip(c.id));
                    s.hold()
                }
            }
            ui.pop_scope();
        }
    });
}
/// The text of a title with another word in the place of one.
fn replaced(c: &Clip, x: &Value, with: &str) -> String {
    let (a, b) = (x["from"].as_u64().unwrap_or(0) as usize, x["to"].as_u64().unwrap_or(0) as usize);
    let t: Vec<char> = c.gen_params.text("text").chars().collect();
    let (a, b) = (a.min(t.len()), b.min(t.len()).max(a.min(t.len())));
    t[..a].iter().collect::<String>() + with + &t[b..].iter().collect::<String>()
}

// ------------------------------------------------------------------ titles from a table
fn table(s: &mut Session, ui: &mut Ui) {
    let Some(mut x) = s.win.writing.table.take() else {
        ui.close_popup(table_id());
        return;
    };
    head(ui, tr("data.title").text);
    let n = x.rows.to_string();
    line(ui, "rows", &format!("{} · {}", pn_base::file_name(&x.path), trf("data.rows", &[("n", &n)])), false);
    if x.unknown {
        line(ui, "unknown", tr("data.unknown").text, true)
    } else {
        line(ui, "columns", &trf("data.columns", &[("list", &x.columns.join(", "))]), false)
    }
    ui.space(4.0);
    let looks: Vec<Choice> = schemas::TITLE_PRESETS.iter().map(|p| Choice::new(p.id, pn_ui::i18n::pick(p.en, p.zh))).collect();
    let pick = |ui: &mut Ui, key: &'static str, label: &str, first: &str, at: &mut usize, columns: &[String]| {
        let r = ui.alloc_fill(dim::ROW);
        let v = crate::inspector::grid::labelled(ui, r, label);
        let mut items = vec![Choice::new("\u{0}", first)];
        items.extend(columns.iter().map(|c| Choice::new(c, c)));
        Dropdown::new(Caption::keyed(key, label), &items).at(v.mid_strip(dim::CTL)).show(ui, at);
    };
    let args = |x: &Table, look: usize| {
        let mut m = json!({"text": x.text});
        for (k, i) in [("at", x.at), ("dur", x.dur)] {
            if i > 0 {
                m[k] = json!(x.columns[i - 1])
            }
        }
        let mut a = json!({"op": "from_csv", "path": x.path, "mapping": m, "preset": schemas::TITLE_PRESETS[look].id, "label": tr("data.title").text});
        if x.key > 0 {
            a["key"] = json!(x.columns[x.key - 1])
        }
        if x.encoding > 0 {
            a["encoding"] = json!(ENCODINGS[x.encoding].0)
        }
        a
    };
    // the first of them as it would be, at the playhead
    let first = |x: &Table, look: usize| {
        let mut a = args(x, look);
        a["rows"] = json!([1]);
        if let Some(m) = a["mapping"].as_object_mut() {
            m.remove("at");
        }
        a
    };
    // what its letters are: found, or said where that is wrong
    {
        let r = ui.alloc_fill(dim::ROW);
        let v = crate::inspector::grid::labelled(ui, r, tr("data.encoding").text);
        let auto = if x.encoding == 0 && !x.guess.is_empty() { trf("data.auto_is", &[("what", &x.guess)]) } else { tr("data.auto").text.to_string() };
        let items = encodings(&auto);
        let (mut i, mut hover) = (x.encoding, None);
        let o = Dropdown::new(Caption::keyed("encoding", tr("data.encoding").text), &items).at(v.mid_strip(dim::CTL)).show_preview(ui, &mut i, &mut hover);
        // (columns that are called otherwise in another one are not those of the text)
        if let Some(h) = hover.filter(|h| *h != x.encoding && x.rows > 0 && x.columns.iter().all(|c| c.is_ascii())) {
            let mut a = first(&x, x.look);
            a["encoding"] = json!(ENCODINGS[h].0);
            s.hover_choice(ui, ENCODINGS[h].1, "writing.encoding", "title", a, Some(crate::moving::About::Made))
        }
        if o.changed && i != x.encoding
            && let Some(t) = read(s, ui, &x.path.clone(), i)
        {
            // (what was chosen stays where it names the same columns)
            x = if t.columns == x.columns { Table { guess: t.guess, encoding: i, unknown: t.unknown, rows: t.rows, ..x } } else { Table { look: x.look, ..t } };
            ui.relayout()
        }
    }
    let n = x.rows.to_string();
    let r = ui.alloc_fill(dim::ROW);
    let v = crate::inspector::grid::labelled(ui, r, tr("data.look").text);
    let mut hover = None;
    let o = Dropdown::new(Caption::keyed("look", tr("data.look").text), &looks).at(v.mid_strip(dim::CTL)).show_preview(ui, &mut x.look, &mut hover);
    let _ = o;
    if let Some(h) = hover.filter(|_| x.rows > 0) {
        s.hover_choice(ui, looks[h].text, "writing.table", "title", first(&x, h), Some(crate::moving::About::Made))
    }
    let r = ui.alloc_fill(16.0);
    let c = ui.theme.text_3;
    ui.draw.text_elided(r, tr("data.text").text, T11, c, Align::Left, Elide::End);
    TextField::new(Caption::keyed("text", tr("data.text").text)).multiline(2.0, 5.0).fill().show(ui, &mut x.text);
    ui.space(4.0);
    let columns = x.columns.clone();
    pick(ui, "at", tr("data.at").text, tr("data.after").text, &mut x.at, &columns);
    pick(ui, "dur", tr("data.dur").text, tr("data.usual").text, &mut x.dur, &columns);
    pick(ui, "key", tr("data.key").text, tr("data.number").text, &mut x.key, &columns);
    ui.space(6.0);
    let r = ui.alloc_fill(26.0);
    let none = (x.rows == 0).then(|| tr("data.empty").text);
    if Button::new(Caption::keyed("make", &trf("data.make", &[("n", &n)]))).primary().unavailable(none).at(r.right_strip(180.0)).show(ui).clicked {
        let look = x.look;
        if let Some(o) = s.run(ui, "title", args(&x, look)) {
            let text = trf("data.made", &[("n", &o.json["count"].to_string())]);
            s.say(ui, &text);
            ui.close_popup(table_id());
            return;
        }
    }
    s.win.writing.table = Some(x)
}
