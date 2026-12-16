//! The rules of a smart bin (the Inspector of a bin): the parts of its question as rows and groups. Every change asks anew, one step each; the question
//! itself can be typed below.
use super::grid::{Grid, Head, labelled};
use crate::session::Session;
use pn_base::Id;
use pn_engine::query::{FIELDS, Group, Part, Query, Rule};
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("rules.title", "Rules", "规则"),
    ("rules.match", "Shows what fits", "显示符合以下条件的素材"),
    ("rules.all", "All", "全部"),
    ("rules.any", "Any", "任一"),
    ("rules.field", "What", "字段"),
    ("rules.how", "How", "比较方式"),
    ("rules.value", "Value", "值"),
    ("rules.not", "Not", "不"),
    ("rules.add", "Add rule", "添加规则"),
    ("rules.group", "Add group", "添加条件组"),
    ("rules.remove", "Remove", "移除"),
    ("rules.text", "Question", "查询文字"),
    ("rules.op.has", "contains", "包含"),
    ("rules.op.is", "is", "等于"),
    ("rules.op.less", "below", "小于"),
    ("rules.op.atmost", "at most", "至多"),
    ("rules.op.more", "above", "大于"),
    ("rules.op.atleast", "at least", "至少"),
    ("rules.yes", "Yes", "是"),
    ("rules.no", "No", "否"),
    ("rules.kind.video", "Video", "视频"),
    ("rules.kind.audio", "Sound", "声音"),
    ("rules.kind.still", "Still", "静帧"),
    ("rules.s.speech", "Speech", "人声"),
    ("rules.s.music", "Music", "音乐"),
    ("rules.s.crowd", "Crowd", "人群"),
    ("rules.s.effects", "Effects", "音效"),
    ("rules.s.silence", "Silence", "静音"),
    ("rules.s.yes", "Listened to", "已分析"),
    ("rules.s.no", "Not listened to", "未分析"),
    ("rules.f", "Anything", "任意文字"),
    ("rules.f.name", "Name", "名称"),
    ("rules.f.cam", "Camera", "相机"),
    ("rules.f.space", "Colour space", "色彩空间"),
    ("rules.f.codec", "Codec", "编码"),
    ("rules.f.fps", "Frame rate", "帧率"),
    ("rules.f.res", "Resolution", "分辨率"),
    ("rules.f.iso", "ISO", "ISO"),
    ("rules.f.lens", "Lens", "镜头"),
    ("rules.f.label", "Label colour", "标签颜色"),
    ("rules.f.flag", "Flag", "旗标"),
    ("rules.f.rating", "Rating", "评级"),
    ("rules.f.used", "Times used", "使用次数"),
    ("rules.f.kind", "Type", "类型"),
    ("rules.f.dur", "Length in seconds", "时长（秒）"),
    ("rules.f.date", "Date", "日期"),
    ("rules.f.reel", "Reel", "卷号"),
    ("rules.f.note", "Note", "备注"),
    ("rules.f.key", "Keyword", "关键词"),
    ("rules.f.bin", "Bin", "素材箱"),
    ("rules.f.offline", "Offline", "离线"),
    ("rules.f.proxy", "Has a proxy", "有代理"),
    ("rules.f.log", "Is log", "为 Log"),
    ("rules.f.sure", "Colour certainty", "色彩可信度"),
    ("rules.f.good", "Good take", "好条"),
    ("rules.f.sub", "Is a subclip", "为子片段"),
    ("rules.f.scene", "Scene", "场"),
    ("rules.f.shot", "Shot", "镜"),
    ("rules.f.take", "Take", "条"),
    ("rules.f.field", "Own field", "自定义字段"),
    ("rules.f.meta", "Metadata", "元数据"),
    ("rules.f.person", "Person", "人物"),
    ("rules.f.seen", "Seen in its pictures", "画面内容"),
    ("rules.f.sound", "What is heard", "声音内容"),
    ("rules.f.edited", "Edited photo", "已调整的照片"),
    ("rules.f.group", "Photos in its group", "同一分组的照片数"),
    ("rules.f.album", "Album", "相册"),
    ("rules.f.place", "Where it was taken", "拍摄地点"),
];
/// What the fields of `FIELDS` are called here, the one for any text first.
const NAMES: [&str; 38] = [
    "rules.f",
    "rules.f.name",
    "rules.f.cam",
    "rules.f.space",
    "rules.f.codec",
    "rules.f.fps",
    "rules.f.res",
    "rules.f.iso",
    "rules.f.lens",
    "rules.f.label",
    "rules.f.flag",
    "rules.f.rating",
    "rules.f.used",
    "rules.f.kind",
    "rules.f.dur",
    "rules.f.date",
    "rules.f.reel",
    "rules.f.note",
    "rules.f.key",
    "rules.f.bin",
    "rules.f.offline",
    "rules.f.proxy",
    "rules.f.log",
    "rules.f.sure",
    "rules.f.good",
    "rules.f.sub",
    "rules.f.scene",
    "rules.f.shot",
    "rules.f.take",
    "rules.f.field",
    "rules.f.meta",
    "rules.f.person",
    "rules.f.seen",
    "rules.f.sound",
    "rules.f.edited",
    "rules.f.group",
    "rules.f.album",
    "rules.f.place",
];
/// Fields whose value is one number.
const NUMBERS: [&str; 7] = ["fps", "iso", "rating", "used", "dur", "sure", "group"];
/// What a rule of this field begins with.
fn first(field: &str) -> (&'static str, &'static str) {
    match field {
        "rating" => (">=", "3"),
        "used" => ("", "0"),
        "kind" => ("", "video"),
        "offline" | "proxy" | "log" | "good" | "sub" | "edited" => ("", "yes"),
        "group" => (">=", "2"),
        "date" => (">=", ""),
        _ => ("", ""),
    }
}
/// Ways to compare it, and what they are called.
fn ops(field: &str) -> &'static [(&'static str, &'static str)] {
    match field {
        "fps" | "iso" | "rating" | "group" | "used" | "dur" | "sure" | "date" | "res" | "scene" | "shot" | "take" => &[("", "rules.op.is"), (">=", "rules.op.atleast"), (">", "rules.op.more"), ("<=", "rules.op.atmost"), ("<", "rules.op.less")],
        "name" | "cam" | "bin" | "key" | "note" | "reel" | "lens" | "person" | "album" | "space" | "codec" => &[("", "rules.op.has"), ("=", "rules.op.is")],
        _ => &[("", "rules.op.is")],
    }
}
/// Values that are chosen, not typed.
fn values(field: &str) -> Vec<(String, String)> {
    let of = |v: &[(&str, &'static str)]| v.iter().map(|(k, t)| (k.to_string(), tr(t).text.to_string())).collect();
    match field {
        "kind" => of(&[("video", "rules.kind.video"), ("audio", "rules.kind.audio"), ("still", "rules.kind.still")]),
        "offline" | "proxy" | "log" | "good" | "sub" | "edited" => of(&[("yes", "rules.yes"), ("no", "rules.no")]),
        "label" | "flag" => LABELS.iter().map(|l| (l.id.to_string(), pick(l.en, l.zh).to_string())).collect(),
        "sound" => of(&[("speech", "rules.s.speech"), ("music", "rules.s.music"), ("crowd", "rules.s.crowd"), ("effects", "rules.s.effects"), ("silence", "rules.s.silence"), ("yes", "rules.s.yes"), ("no", "rules.s.no")]),
        _ => vec![],
    }
}
/// Which part of the question: the places from the outermost group in.
type Path = Vec<usize>;
enum Change {
    Any(Path, bool),
    Not(Path, bool),
    Field(Path, usize),
    Op(Path, &'static str),
    Value(Path, String),
    Remove(Path),
    Rule(Path),
    Group(Path),
}
fn group<'a>(g: &'a mut Group, path: &[usize]) -> Option<&'a mut Group> {
    path.iter().try_fold(g, |g, i| match g.of.get_mut(*i) {
        Some(Part::Group(x)) => Some(x),
        _ => None,
    })
}
fn part<'a>(g: &'a mut Group, path: &[usize]) -> Option<&'a mut Part> {
    let (last, up) = path.split_last()?;
    group(g, up)?.of.get_mut(*last)
}
/// The question after a change.
fn changed(mut g: Group, c: Change) -> Option<Group> {
    let rule = || Part::Rule(Rule { not: false, field: "key", op: "", value: String::new() });
    match c {
        Change::Any(p, any) => group(&mut g, &p)?.any = any,
        Change::Not(p, not) => match part(&mut g, &p)? {
            Part::Rule(r) => r.not = not,
            Part::Group(x) => x.not = not,
        },
        Change::Field(p, i) => {
            if let Part::Rule(r) = part(&mut g, &p)? {
                let f = if i == 0 { "" } else { FIELDS[i - 1].0 };
                let (op, value) = first(f);
                (r.field, r.op) = (f, op);
                // what was typed stays where it can be meant
                if !value.is_empty() || !values(f).is_empty() && !values(f).iter().any(|v| v.0 == r.value) {
                    r.value = if value.is_empty() { values(f).first().map_or(String::new(), |v| v.0.clone()) } else { value.into() }
                }
            }
        }
        Change::Op(p, op) => {
            if let Part::Rule(r) = part(&mut g, &p)? {
                r.op = op
            }
        }
        Change::Value(p, v) => {
            if let Part::Rule(r) = part(&mut g, &p)? {
                r.value = v
            }
        }
        Change::Remove(p) => {
            let (last, up) = p.split_last()?;
            let g = group(&mut g, up)?;
            if *last < g.of.len() {
                g.of.remove(*last);
            }
        }
        Change::Rule(p) => group(&mut g, &p)?.of.push(rule()),
        Change::Group(p) => {
            let of = group(&mut g, &p)?;
            let any = !of.any;
            of.of.push(Part::Group(Group { not: false, any, of: vec![rule(), rule()] }))
        }
    }
    Some(g)
}
pub fn rules(g: &mut Grid, ui: &mut Ui, s: &mut Session, bin: Id, query: &str) {
    let title = tr("rules.title").text;
    if !g.plain(title) {
        return;
    }
    g.shown += 1;
    let h = Head { title, icon: "smart_bin", ..Head::new("bin/rules") };
    if !g.head(ui, &h, false).open {
        return;
    }
    // what has no value yet is a row of its own while it is written
    let asked = Group::parse(query);
    let mut change = None;
    ui.push_scope("rules");
    level(ui, &asked, &mut vec![], 0, &mut change);
    let r = ui.alloc_fill(28.0);
    let r = labelled(ui, r, tr("rules.text").text);
    let text = typed(ui, "text", tr("rules.text").text, r.mid_strip(22.0), query);
    ui.pop_scope();
    let to = match change.and_then(|c| changed(asked, c)) {
        Some(x) => Some(x.written()),
        None => text,
    };
    if let Some(q) = to.filter(|q| q != query) {
        // a bin whose last rule goes stays a smart bin: it asks for nothing in particular
        let q = if Query::parse(&q).is_empty() && q.trim().is_empty() { "name:\"\"".to_string() } else { q };
        let name = s.f.p.bins.iter().find(|b| b.id == bin).map_or(String::new(), |b| b.name.clone());
        s.run(ui, "media_set", json!({"op": "bin_set", "bin": format!("bin:{bin}"), "query": q, "label": format!("{title} · {name}")}));
    }
}
/// A text of the question, as it is while it is typed. Some: it is kept, and another one than it was.
pub(crate) fn typed(ui: &mut Ui, key: &'static str, label: &str, r: pn_base::Rect, was: &str) -> Option<String> {
    #[derive(Default)]
    struct Draft(Option<String>);
    let id = ui.id_of(key);
    let kept = ui.remove_state::<Draft>(id).and_then(|d| d.0).filter(|_| ui.is_editing(id));
    let mut v = kept.unwrap_or_else(|| was.to_string());
    let o = TextField::new(Caption::keyed(key, label)).at(r).held().show(ui, &mut v);
    if o.ended && !o.cancelled && v != was {
        return Some(v);
    }
    if ui.is_editing(id) {
        ui.state::<Draft>(id).0 = Some(v)
    }
    None
}
/// Further right the deeper it lies, as far as its values have room.
fn within(r: pn_base::Rect, depth: u32) -> pn_base::Rect {
    let x = depth.min(6) as f32 * 12.0;
    pn_base::rect(r.x + x, r.y, r.w - x, r.h)
}
fn level(ui: &mut Ui, g: &Group, path: &mut Path, depth: u32, out: &mut Option<Change>) {
    let t = ui.theme;
    let indent = |r: pn_base::Rect| within(r, depth);
    let key = format!("g{}", path.iter().map(|i| i.to_string()).collect::<Vec<_>>().join("-"));
    ui.push_scope(key.as_str());
    let r = ui.alloc_fill(28.0).inset2(dim::PAD, 3.0);
    let mut r = indent(r);
    if depth > 0 {
        if IconButton::new("close", tr("rules.remove")).small().at(r.cut_r(20.0)).show(ui).clicked {
            *out = Some(Change::Remove(path.clone()));
        }
        let mut not = g.not;
        if Button::new(tr("rules.not")).ghost().on(not).at(r.cut_r(36.0)).show(ui).clicked {
            not = !not;
            *out = Some(Change::Not(path.clone(), not));
        }
    }
    let items = [Choice::new("all", tr("rules.all").text), Choice::new("any", tr("rules.any").text)];
    let mut any = g.any as usize;
    if Segmented::new(Caption::keyed("match", tr("rules.match").text), &items).at(r.cut_l(120.0)).show(ui, &mut any).changed {
        *out = Some(Change::Any(path.clone(), any == 1));
    }
    if depth == 0 {
        r.cut_l(8.0);
        ui.draw.text_elided(r, tr("rules.match").text, T11, t.text_3, Align::Left, Elide::End);
    }
    for (i, p) in g.of.iter().enumerate() {
        path.push(i);
        match p {
            Part::Group(x) => level(ui, x, path, depth + 1, out),
            Part::Rule(x) => rule(ui, x, path, depth, out),
        }
        path.pop();
    }
    let r = ui.alloc_fill(28.0).inset2(dim::PAD, 3.0);
    let mut r = indent(r);
    let w = |ui: &mut Ui, key: &'static str| (ui.draw.text.width(tr(key).text, T11.weight(500)).ceil() + 20.0).min(120.0);
    let (a, b) = (w(ui, "rules.add"), w(ui, "rules.group"));
    if Button::new(tr("rules.add")).at(r.cut_l(a)).show(ui).clicked {
        *out = Some(Change::Rule(path.clone()));
    }
    r.cut_l(8.0);
    if depth < 3 && Button::new(tr("rules.group")).at(r.cut_l(b)).show(ui).clicked {
        *out = Some(Change::Group(path.clone()));
    }
    ui.pop_scope();
}
fn rule(ui: &mut Ui, x: &Rule, path: &Path, depth: u32, out: &mut Option<Change>) {
    let key = format!("r{}", path.iter().map(|i| i.to_string()).collect::<Vec<_>>().join("-"));
    ui.push_scope(key.as_str());
    let r = ui.alloc_fill(28.0).inset2(dim::PAD, 3.0);
    let mut r = within(r, depth);
    if IconButton::new("close", tr("rules.remove")).small().at(r.cut_r(20.0)).show(ui).clicked {
        *out = Some(Change::Remove(path.clone()));
    }
    if Button::new(tr("rules.not")).ghost().on(x.not).at(r.cut_r(36.0)).show(ui).clicked {
        *out = Some(Change::Not(path.clone(), !x.not));
    }
    r.cut_r(4.0);
    let names: Vec<Choice> = NAMES.iter().map(|k| Choice::new(k.strip_prefix("rules.f.").unwrap_or("any"), tr(k).text)).collect();
    let mut f = FIELDS.iter().position(|f| f.0 == x.field).map_or(0, |i| i + 1);
    if Dropdown::new(Caption::keyed("field", tr("rules.field").text), &names).searchable().at(r.cut_l((r.w * 0.36).round())).show(ui, &mut f).changed {
        *out = Some(Change::Field(path.clone(), f));
    }
    r.cut_l(4.0);
    let how = ops(x.field);
    if how.len() > 1 {
        let items: Vec<Choice> = how.iter().map(|o| Choice::new(o.1, tr(o.1).text)).collect();
        let mut i = how.iter().position(|o| o.0 == x.op).unwrap_or(0);
        if Dropdown::new(Caption::keyed("how", tr("rules.how").text), &items).at(r.cut_l((r.w * 0.45).round())).show(ui, &mut i).changed {
            *out = Some(Change::Op(path.clone(), how[i].0));
        }
        r.cut_l(4.0);
    }
    let set = values(x.field);
    if set.is_empty() {
        if let Some(v) = typed(ui, "value", tr("rules.value").text, r, &x.value) {
            // (a rule that compares numbers takes what every number takes: 1600/2)
            let v = match pn_ui::core::value::parse_number(&v, x.value.parse().unwrap_or(0.0), "").filter(|_| NUMBERS.contains(&x.field)) {
                Some(n) => format!("{n}"),
                None => v,
            };
            *out = Some(Change::Value(path.clone(), v));
        }
    } else {
        let items: Vec<Choice> = set.iter().map(|(k, t)| Choice::new(k, t)).collect();
        let mut i = set.iter().position(|v| v.0 == x.value).unwrap_or(0);
        if Dropdown::new(Caption::keyed("value", tr("rules.value").text), &items).at(r).show(ui, &mut i).changed {
            *out = Some(Change::Value(path.clone(), set[i].0.clone()));
        }
    }
    ui.pop_scope();
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Every field of the search language has its row, its name, and values that the language knows.
    #[test]
    fn every_field_has_its_name() {
        crate::strings::register();
        assert_eq!(NAMES.len(), FIELDS.len() + 1);
        for (f, n) in FIELDS.iter().zip(&NAMES[1..]) {
            assert_eq!(format!("rules.f.{}", f.0), **n);
            assert!(tr(n).text != *n, "{n} has no words");
            for (v, _) in values(f.0) {
                let q = format!("{}:{v}", f.0);
                assert!(Query::parse(&q).unknown().is_empty() && Query::parse(&q).unfinished().is_empty(), "{q}");
            }
        }
    }
    /// What the rows do to the question.
    #[test]
    fn changes_of_a_question() {
        let go = |q: &str, c: Change| changed(Group::parse(q), c).map(|g| g.written());
        let q = "cam:zf (key:a | rating:>=3)";
        for (c, want) in [
            (Change::Any(vec![], true), "cam:zf | key:a | rating:>=3"),
            (Change::Any(vec![1], false), "cam:zf key:a rating:>=3"),
            (Change::Not(vec![0], true), "-cam:zf (key:a | rating:>=3)"),
            (Change::Not(vec![1], true), "cam:zf -(key:a | rating:>=3)"),
            (Change::Value(vec![1, 0], "two words".into()), "cam:zf (key:\"two words\" | rating:>=3)"),
            (Change::Op(vec![1, 1], "<"), "cam:zf (key:a | rating:<3)"),
            (Change::Remove(vec![1, 0]), "cam:zf rating:>=3"),
            (Change::Remove(vec![1]), "cam:zf"),
            (Change::Rule(vec![1]), "cam:zf (key:a | rating:>=3 | key:\"\")"),
            (Change::Group(vec![]), "cam:zf (key:a | rating:>=3) (key:\"\" | key:\"\")"),
            (Change::Field(vec![0], FIELDS.iter().position(|f| f.0 == "kind").unwrap() + 1), "kind:video (key:a | rating:>=3)"),
            (Change::Field(vec![0], 0), "zf (key:a | rating:>=3)"),
        ] {
            let got = go(q, c).unwrap();
            // a question means the same however its groups are written
            assert_eq!(Query::parse(&got), Query::parse(want), "{got} / {want}");
        }
        assert!(go(q, Change::Not(vec![7], true)).is_none());
    }
}
