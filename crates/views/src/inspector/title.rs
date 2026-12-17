//! Titles and generators: text, presets, look (ED4). The text is one parameter like any other; parts of it that look different are styled in the
//! section of the characters that were selected in the picture.
use super::grid::{Grid, Head, labelled};
use crate::moving::{About, Part};
use crate::objects::*;
use crate::params::Params;
use crate::session::Session;
use crate::viewer::text::Chars;
use pn_base::{Id, Time};
use pn_model::*;
use pn_ui::i18n::{Entry, pick};
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[
    ("title.preset", "Preset", "预设"),
    ("title.choose", "Choose", "选择"),
    ("title.look", "Caption style", "字幕样式"),
    ("title.look_own", "Own", "自定"),
    ("title.look_save", "Save as a look", "存为样式"),
    ("title.look_named", "My look", "我的样式"),
    ("look.plain", "Plain", "朴素"),
    ("look.highlight", "Highlighted words", "逐词高亮"),
    ("look.karaoke", "Karaoke", "卡拉 OK"),
    ("look.field", "Field behind words", "逐词底块"),
    ("look.pop", "Popping words", "逐词弹出"),
    ("look.build", "Word by word", "逐词出现"),
    ("look.boxed", "Boxed", "色块"),
    ("title.chars", "Characters", "文字样式"),
    ("title.chars_all", "Whole text", "全部文字"),
    ("title.chars_hint", "Select characters in the picture to style a part of the text", "在画面中选中文字，可以只改其中一部分"),
    ("title.chars_plain", "Back to the look of the title", "恢复为标题样式"),
    ("title.c_font", "Font", "字体"),
    ("title.c_weight", "Weight", "字重"),
    ("title.c_size", "Size", "大小"),
    ("title.c_color", "Colour", "颜色"),
    ("title.c_stroke", "Stroke Colour", "描边颜色"),
    ("title.c_highlight", "Highlight", "底色"),
    ("title.c_tracking", "Tracking", "字距"),
    ("title.c_baseline", "Baseline", "基线偏移"),
    ("title.c_features", "Font Features", "字体特性"),
    ("title.c_ruby", "Reading", "注音"),
    ("title.c_italic", "Italic", "斜体"),
    ("title.c_underline", "Underline", "下划线"),
    ("title.c_strike", "Strike", "删除线"),
    ("title.c_emphasis", "Emphasis dots", "着重号"),
    ("title.c_combine", "Side by side", "直排内横排"),
    ("title.missing_font", "The font is not installed; the system font stands in", "字体未安装，以系统字体代替"),
    ("title.missing_glyph", "No font has:", "没有字体包含："),
    ("title.fallback", "Another font stands in for:", "由其他字体代替："),
    ("title.outside", "Reaches out of the frame", "超出画面"),
    ("title.beyond", "Does not fit into its text frame", "超出文本框"),
    ("title.flat_only", "Not drawn in 3D:", "三维时不绘制："),
    ("title.roll_speed", "Speed", "滚动速度"),
    ("title.roll_unit", "px/frame", "像素/帧"),
    ("title.roll_seen", "a line is on screen for", "每行停留"),
];

pub fn show(g: &mut Grid, ui: &mut Ui, s: &mut Session, p: &mut Params, objs: &[Obj]) {
    if p.schema().id != "title" {
        // generators: their own parameters, group by group
        for group in p.groups() {
            let key = format!("gen/{group}");
            let name = p.schema();
            // (a group may be called as the section of every generator is: whose it is stands beside it)
            let own = pick(name.en, name.zh);
            let (title, note) = if group.is_empty() { (own, "") } else { ("", own) };
            g.plain_group(ui, s, p, group, Head { title, note, ..Head::new(&key) });
        }
        return;
    }
    let one = match objs {
        [Obj::Clip(i)] => Some(*i),
        _ => None,
    };
    g.group(ui, s, p, "text", Head::new("title/text"), &[], |g, ui, s, _| {
        if let Some(i) = one {
            notices(g, ui, s, i)
        }
        let of = |o: &Obj| if let Obj::Clip(i) = o { s.track_of(*i).filter(|t| t.0.kind == TrackKind::Subtitle).map(|t| (t.0.id, *i)) } else { None };
        let subs: Vec<(Id, Id)> = objs.iter().filter_map(of).collect();
        if !subs.is_empty() && subs.len() == objs.len() {
            let mut tracks: Vec<Id> = subs.iter().map(|x| x.0).collect();
            tracks.dedup();
            looks(g, ui, s, &tracks, subs.iter().map(|x| x.1).collect());
        }
        presets(g, ui, s, objs)
    });
    if let Some(i) = one.filter(|i| s.is_video(*i)) {
        characters(g, ui, s, i);
    }
    groups(g, ui, s, p, one);
}
/// The style of whole subtitle tracks: the sections of a title. New subtitles have it too.
pub fn style(g: &mut Grid, ui: &mut Ui, s: &mut Session, p: &mut Params) {
    g.plain_group(ui, s, p, "text", Head::new("title/text"));
    groups(g, ui, s, p, None);
}
fn groups(g: &mut Grid, ui: &mut Ui, s: &mut Session, p: &mut Params, one: Option<Id>) {
    const GROUPS: [(&str, bool); 18] = [
        ("layout", false),
        ("fill", true),
        ("stroke", true),
        ("shadow", true),
        ("inner", true),
        ("glow", true),
        ("bevel", true),
        ("box", true),
        ("line", true),
        ("animation", true),
        ("hold", true),
        ("letters", true),
        ("path", true),
        ("roll", true),
        ("words", true),
        ("d3", true),
        ("d3_camera", true),
        ("d3_light", true),
    ];
    for (group, closed) in GROUPS {
        let key = format!("title/{group}");
        let h = Head::new(&key);
        let h = if closed { h.closed() } else { h };
        g.group(ui, s, p, group, h, &[], |g, ui, s, _| {
            if group == "roll"
                && let Some(i) = one
            {
                roll(g, ui, s, i)
            }
        });
    }
}
/// What a title is not as it was meant: a font that is missing, letters nobody has, a place outside of the frame (I-5).
fn notices(g: &mut Grid, ui: &mut Ui, s: &Session, clip: Id) {
    let Some(q) = s.seq().cloned() else { return };
    let Some(c) = q.clip(clip).cloned() else { return };
    let b = crate::viewer::controls::measured(&q, &c, c.start + c.dur / 2);
    let mut v: Vec<(&str, bool, String)> = vec![];
    if b.missing_font {
        v.push(("missing_font", true, format!("{}：{}", tr("title.missing_font").text, c.gen_params.text("font"))));
    }
    for f in &b.fallback {
        match &f.font {
            None => v.push(("missing_glyph", true, format!("{} {}", tr("title.missing_glyph").text, f.text))),
            Some(font) => v.push(("fallback", false, format!("{} {} → {font}", tr("title.fallback").text, f.text))),
        }
    }
    let o = b.outer;
    if b.roll.is_none()
        && c.gen_params.i(schemas::title(), schemas::tt::ROLL, Time::ZERO) == 0
        && (o.x < -1.0 || o.y < -1.0 || o.r() > q.width as f32 + 1.0 || o.b() > q.height as f32 + 1.0)
    {
        v.push(("outside", true, tr("title.outside").text.to_string()));
    }
    if b.frame.is_some_and(|f| b.text.w > f.w + 1.0 || b.text.h > f.h + 1.0) {
        v.push(("beyond", true, tr("title.beyond").text.to_string()));
    }
    let of = |id: &str| c.gen_params.float(schemas::title(), id, Time::ZERO);
    if of("d3") > 0.5 {
        // what belongs to flat letters
        let on = [("fill", "fill"), ("stroke_width", "stroke"), ("inner", "inner"), ("glow", "glow"), ("bevel", "bevel"), ("box", "box"), ("line", "line")];
        let set: Vec<&str> = on.iter().filter(|x| of(x.0) > 0.0).map(|x| crate::params::group_name(x.1)).collect();
        if !set.is_empty() {
            v.push(("flat_only", false, format!("{} {}", tr("title.flat_only").text, set.join(pick(", ", "、")))))
        }
    }
    let t = ui.theme;
    for (key, bad, text) in v {
        if !g.plain(&text) {
            continue;
        }
        g.shown += 1;
        let r = ui.alloc_fill(18.0);
        if !ui.builds(r) {
            continue;
        }
        let mut r = r.inset2(10.0, 0.0);
        let ic = r.cut_l(16.0);
        ui.draw.icon(ic, if bad { "warning" } else { "info" }, 12.0, if bad { t.warn } else { t.text_3 });
        ui.draw.text_elided(r, &text, T10, if bad { t.text_1 } else { t.text_2 }, Align::Left, Elide::End);
        let id = ui.make_id(("notice", key));
        let o = ui.interact(r, id, Sense::HOVER);
        ui.tooltip(&o, &text, None, None);
        ui.node(id, ("notice", key), r, Role::Text, &text, |_| {});
    }
}
fn roll(g: &mut Grid, ui: &mut Ui, s: &Session, clip: Id) {
    let Some(q) = s.seq().cloned() else { return };
    let Some(c) = q.clip(clip).cloned() else { return };
    let p = pn_render::titles::params(&q, &c);
    if let Some(r) = pn_render::titles::roll_speed(&p, c.dur, q.rate.frame_dur(), q.width, q.height) {
        let text = num!(
            "{:.1} {} · {} {:.1} s",
            r.pixels_per_frame,
            tr("title.roll_unit").text,
            tr("title.roll_seen").text,
            r.seconds_on_screen
        );
        g.fact(ui, "roll_speed", tr("title.roll_speed").text, &text);
    }
}
/// The look of the characters that are selected in the picture, else of all of them.
fn characters(g: &mut Grid, ui: &mut Ui, s: &mut Session, clip: Id) {
    let Some(c) = s.seq().and_then(|q| q.clip(clip)).cloned() else { return };
    let text = c.gen_params.text("text").to_string();
    let len = text.chars().count() as u32;
    let k = Chars::of(s, clip).unwrap_or(Chars { clip, from: 0, to: len });
    let part: String =
        text.chars().skip(k.from as usize).take((k.to - k.from).min(40) as usize).map(|c| if c == '\n' { ' ' } else { c }).collect();
    let whole = (k.from, k.to) == (0, len);
    let note = if whole { tr("title.chars_all").text.to_string() } else { format!("“{part}”") };
    let h = Head { title: tr("title.chars").text, note: &note, modified: !c.runs.is_empty(), closed: true, ..Head::new("title/chars") };
    // rows are found by their names like those of parameters
    const ROWS: [(&str, &str); 15] = [
        ("color", "title.c_color"),
        ("size", "title.c_size"),
        ("weight", "title.c_weight"),
        ("font", "title.c_font"),
        ("italic", "title.c_italic"),
        ("underline", "title.c_underline"),
        ("strike", "title.c_strike"),
        ("highlight", "title.c_highlight"),
        ("stroke_color", "title.c_stroke"),
        ("emphasis", "title.c_emphasis"),
        ("ruby", "title.c_ruby"),
        ("tracking", "title.c_tracking"),
        ("baseline", "title.c_baseline"),
        ("features", "title.c_features"),
        ("combine", "title.c_combine"),
    ];
    let rows: Vec<(&str, &str)> = ROWS.iter().filter(|r| g.plain(tr(r.1).text)).copied().collect();
    if rows.is_empty() || len == 0 {
        return;
    }
    let o = g.head(ui, &h, false);
    let label = |n: &str| format!("{} · {}", tr("title.chars").text, n);
    let at = json!([k.from, k.to]);
    let args = |values: Value, label: String| json!({"op": "style", "clips": [format!("clip:{clip}")], "chars": at, "values": values, "label": label});
    if o.reset {
        s.run(ui, "title", json!({"op": "style", "clips": [format!("clip:{clip}")], "reset": true, "label": tr("title.chars_plain").text}));
    }
    g.shown += rows.len();
    if !o.open {
        return;
    }
    ui.push_scope("title/chars");
    if whole && c.runs.is_empty() {
        let r = ui.alloc_fill(18.0);
        let t = ui.theme;
        ui.draw.text_elided(r.inset2(10.0, 0.0), tr("title.chars_hint").text, T10, t.text_3, Align::Left, Elide::End);
    }
    // what all of them have in common
    let looks: Vec<TextRun> = (k.from..k.to).take(400).map(|i| TextRun { from: 0, to: 1, ..rich::look_at(&c.runs, i) }).collect();
    let first = looks.first().cloned().unwrap_or_default();
    let sc = schemas::title();
    let lt = c.local_time(s.f.t);
    let base = |id: &str| sc.find(id).map_or([0.0; 4], |i| c.gen_params.get(sc, i, lt));
    let chain = |v: Option<f32>, d: f32| [v.unwrap_or(d), 0.0, 0.0, 0.0];
    let none = [0.0; 4];
    for (id, name) in rows {
        let name = tr(name).text;
        let addr = format!("title:{clip}.chars[{}-{}].{id}", k.from, k.to);
        let same = looks.iter().all(|l| match id {
            "color" => l.color == first.color,
            "size" => l.size == first.size,
            "weight" => l.weight == first.weight,
            "font" => l.font == first.font,
            "italic" => l.italic == first.italic,
            "underline" => l.underline == first.underline,
            "strike" => l.strike == first.strike,
            "highlight" => l.highlight == first.highlight,
            "stroke_color" => l.stroke_color == first.stroke_color,
            "emphasis" => l.emphasis == first.emphasis,
            "ruby" => l.ruby == first.ruby,
            "tracking" => l.tracking == first.tracking,
            "baseline" => l.baseline == first.baseline,
            "features" => l.features == first.features,
            _ => l.combine == first.combine,
        });
        let color = |id, def| ParamDesc { def, plain: true, ..ParamDesc::new(id, name, ParamKind::Color) };
        let number = |id, lo: f32, hi: f32, slo: f32, shi: f32, def: f32, unit, dec| ParamDesc {
            unit,
            decimals: Some(dec),
            smin: slo,
            smax: shi,
            plain: true,
            ..ParamDesc::float(id, name).range(lo, hi).def(def)
        };
        let words = |id| ParamDesc { plain: true, ..ParamDesc::new(id, name, ParamKind::Text) };
        let flag = |id, def: bool| ParamDesc { plain: true, ..ParamDesc::bool(id, name).def(def as u8 as f32) };
        let (d, v, txt): (ParamDesc, [f32; 4], &str) = match id {
            "color" => (color("color", base("color")), first.color.unwrap_or(base("color")), ""),
            "stroke_color" => (color("stroke_color", base("stroke_color")), first.stroke_color.unwrap_or(base("stroke_color")), ""),
            "highlight" => (color("highlight", none), first.highlight.unwrap_or(none), ""),
            "size" => (number("size", 5.0, 2000.0, 25.0, 300.0, 100.0, "%", 0), chain(first.size.map(|s| s * 100.0), 100.0), ""),
            "weight" => {
                (number("weight", 100.0, 900.0, 100.0, 900.0, base("weight")[0], "", 0), chain(first.weight, base("weight")[0]), "")
            }
            "tracking" => (
                number("tracking", -500.0, 5000.0, -50.0, 400.0, base("tracking")[0], "", 0),
                chain(first.tracking, base("tracking")[0]),
                "",
            ),
            "baseline" => (number("baseline", -5.0, 5.0, -1.0, 1.0, 0.0, "em", 2), chain(first.baseline, 0.0), ""),
            "italic" => (flag("italic", base("italic")[0] > 0.5), chain(first.italic.map(|b| b as u8 as f32), base("italic")[0]), ""),
            "underline" => (flag("underline", false), chain(first.underline.map(|b| b as u8 as f32), 0.0), ""),
            "strike" => (flag("strike", false), chain(first.strike.map(|b| b as u8 as f32), 0.0), ""),
            "emphasis" => (flag("emphasis", false), chain(first.emphasis.map(|b| b as u8 as f32), 0.0), ""),
            "combine" => (flag("combine", false), chain(first.combine.map(|b| b as u8 as f32), 0.0), ""),
            "font" => (words("font"), none, first.font.as_str()),
            "features" => (words("features"), none, first.features.as_str()),
            _ => (words("ruby"), none, first.ruby.as_str()),
        };
        let pv =
            ParamVal { v, text: txt, mixed: !same, lo: v[0], hi: v[0], addr: &addr, reason: g.reason.as_deref(), ..Default::default() };
        for a in ui.param_row(&d, &pv) {
            match a {
                ParamAct::Set { v, phase, .. } => {
                    let x = match d.kind {
                        ParamKind::Color => json!([v[0], v[1], v[2], v[3]]),
                        ParamKind::Bool => json!(v[0] > 0.5),
                        _ if id == "size" => json!(v[0] / 100.0),
                        _ => json!(v[0]),
                    };
                    s.set(ui, phase, &label(name), "title", args(json!({id: x}), label(name)));
                }
                ParamAct::Text { s: t, phase } => {
                    let x = if t.trim().is_empty() { Value::Null } else { json!(t) };
                    s.set(ui, phase, &label(name), "title", args(json!({id: x}), label(name)));
                }
                ParamAct::Reset => {
                    s.run(ui, "title", args(json!({id: null}), label(name)));
                }
                _ => {}
            }
        }
    }
    ui.space(6.0);
    ui.pop_scope();
}
/// The subtitle that stands for its track: under the playhead, else the nearest.
pub fn spoken(s: &Session, track: Id) -> Option<Id> {
    let t = s.seq()?.track(track)?;
    let away = |c: &ClipRef| if c.contains(s.f.t) { Time::ZERO } else { (c.start - s.f.t).abs().min((c.end() - s.f.t).abs()) };
    t.clips.iter().min_by_key(|c| away(c)).map(|c| c.id)
}
/// What the list of caption styles calls one of Pounce's own; the name of the list.
pub(crate) fn look_called(look: &str) -> Option<(&'static str, &'static str)> {
    pn_commands::tools::subtitle_looks().any(|k| k == look).then(|| (tr("title.look").text, tr(look_name(look)).text))
}
fn look_name(look: &str) -> &'static str {
    match look {
        "plain" => "look.plain",
        "highlight" => "look.highlight",
        "karaoke" => "look.karaoke",
        "field" => "look.field",
        "pop" => "look.pop",
        "build" => "look.build",
        _ => "look.boxed",
    }
}
/// Looks of subtitle tracks: a look belongs to the whole track. Resting on one shows it on the subtitles that are given (G-81).
pub fn looks(g: &mut Grid, ui: &mut Ui, s: &mut Session, tracks: &[Id], subs: Vec<Id>) {
    let name = tr("title.look");
    if !g.plain(name.text) {
        return;
    }
    g.shown += 1;
    let r = ui.alloc_fill(dim::ROW);
    if !ui.builds(r) {
        return;
    }
    let v = labelled(ui, r, name.text);
    // what Pounce has, and what is one's own (key, name)
    let mine = pn_commands::tools::subtitle_own_looks();
    let mut kinds: Vec<(String, String)> = pn_commands::tools::subtitle_looks().map(|k| (k.to_string(), tr(look_name(k)).text.to_string())).collect();
    kinds.extend(mine.iter().cloned());
    // the look of a track is found out again when the project, or the library, has changed
    let key = (s.f.rev, tracks.to_vec(), mine);
    let memo = ui.state::<Option<((u64, Vec<Id>, Vec<(String, String)>), Vec<Option<String>>)>>(pn_ui::prelude::Id::new("title.look"));
    if memo.as_ref().is_none_or(|m| m.0 != key) {
        let of = |i: &Id| {
            let t = s.seq().and_then(|q| q.track(*i))?;
            pn_commands::tools::subtitle_look_of(&t.style).map(String::from).or_else(|| pn_commands::tools::subtitle_own_look_of(&t.style))
        };
        *memo = Some((key, tracks.iter().map(of).collect()));
    }
    let now = memo.as_ref().map(|m| m.1.clone()).unwrap_or_default();
    let cur = now.first().cloned().flatten().filter(|_| now.windows(2).all(|w| w[0] == w[1]));
    let own = cur.is_none() && now.iter().all(Option::is_none);
    let mut items: Vec<Choice> = kinds.iter().map(|k| Choice::new(&k.0, &k.1)).collect();
    if own {
        items.insert(0, Choice::new("own", tr("title.look_own").text));
    }
    let first = own as usize;
    let mut i = cur.as_ref().and_then(|c| kinds.iter().position(|k| k.0 == *c)).unwrap_or(0);
    let mut hover = None;
    let mixed = cur.is_none() && !own;
    // (an action is no choice of the list)
    let mut v = v;
    let save = if let [t] = tracks { Some((*t, v.cut_r(26.0))) } else { None };
    let o = Dropdown::new(Caption::keyed("look", name.text), &items).mixed(mixed).at(v.mid_strip(dim::CTL)).show_preview(ui, &mut i, &mut hover);
    if let Some((t, b)) = save {
        if IconButton::new("plus", Caption::keyed("look_save", tr("title.look_save").text)).small().at(b.mid_strip(dim::CTL)).show(ui).clicked {
            crate::verbs::media::library(s, ui, json!({"op": "save", "from": format!("track:{t}"), "name": tr("title.look_named").text}));
        }
    }
    let label = |n: usize| format!("{} · {}", name.text, items[n].text);
    let args = |n: usize, label: Option<String>| -> Option<(&'static str, Value)> {
        let look = &kinds.get(n.checked_sub(first)?)?.0;
        let one = |t: &Id| json!({"op": "style", "track": format!("track:{t}"), "preset": look});
        let (tool, mut a) = match tracks {
            [t] => ("subtitle", one(t)),
            v => ("batch", json!({"ops": v.iter().map(|t| json!({"tool": "subtitle", "args": one(t)})).collect::<Vec<_>>()})),
        };
        if let Some(l) = label {
            a["label"] = json!(l);
        }
        Some((tool, a))
    };
    if let Some((n, (tool, a))) = hover.and_then(|n| Some((n, args(n, None)?))) {
        s.hover_choice(ui, &label(n), "title.look", tool, a, Some(About::Titles(subs, Part::All)));
    }
    if o.changed {
        if let Some((tool, a)) = args(i, Some(label(i))) {
            s.run(ui, tool, a);
        }
    }
}
/// Looks for the whole title; resting on one shows it (G-81). The words stay.
fn presets(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    let name = tr("title.preset");
    if !g.plain(name.text) {
        return;
    }
    g.shown += 1;
    let r = ui.alloc_fill(dim::ROW);
    if !ui.builds(r) {
        return;
    }
    let v = labelled(ui, r, name.text);
    let mut items = vec![Choice::new("none", tr("title.choose").text)];
    items.extend(schemas::TITLE_PRESETS.iter().map(|x| Choice::new(x.id, pick(x.en, x.zh))));
    let (mut i, mut hover) = (0usize, None);
    let o = Dropdown::new(Caption::keyed("preset", name.text), &items).at(v.mid_strip(dim::CTL)).show_preview(ui, &mut i, &mut hover);
    let clips: Vec<String> = objs.iter().map(|o| s.addr(o)).collect();
    let args = |n: usize| -> Option<(String, Value)> {
        let x = schemas::TITLE_PRESETS.get(n.checked_sub(1)?)?;
        Some((pick(x.en, x.zh).to_string(), json!({"op": "set", "clips": clips, "preset": x.id})))
    };
    if let Some((n, a)) = hover.and_then(args) {
        let ids = objs.iter().filter_map(|o| if let Obj::Clip(i) = o { Some(*i) } else { None }).collect();
        s.hover_choice(ui, &format!("{} · {n}", name.text), "title.preset", "title", a, Some(About::Titles(ids, Part::All)));
    }
    if o.changed {
        if let Some((n, mut a)) = args(i) {
            a["label"] = json!(format!("{} · {n}", name.text));
            s.run(ui, "title", a);
        }
    }
}
