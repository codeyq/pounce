//! Marks that an edit goes between, and what a person is asked when four of them do not agree (a choice beside the pointer, no dialog: G-58).
use crate::session::Session;
use pn_base::*;
use pn_model::Sequence;
use pn_model::edit::DISAGREE;
use pn_ui::i18n::Entry;
use pn_ui::prelude::{Ui, tr, trf};
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[
    ("four.title", "Four points: the source has {a} frames, the range {b}", "四点不一致：源 {a} 帧，范围 {b} 帧"),
    ("four.fit", "Fit to fill · {n} %", "适配填充 · {n} %"),
    ("four.source_out", "Ignore the source out point", "忽略源出点"),
    ("four.source_in", "Ignore the source in point", "忽略源入点"),
    ("four.range_out", "Ignore the timeline out point", "忽略时间线出点"),
    ("four.range_in", "Ignore the timeline in point", "忽略时间线入点"),
];
/// What can be chosen: the argument of `place`, and its words.
pub const CHOICES: [(&str, &str); 5] = [
    ("fit", "four.fit"),
    ("ignore_source_out", "four.source_out"),
    ("ignore_source_in", "four.source_in"),
    ("ignore_range_out", "four.range_out"),
    ("ignore_range_in", "four.range_in"),
];
/// The marks of a timeline as `place` takes them; None: it has none.
pub fn range(q: &Sequence) -> Option<Value> {
    let t = |t: Time| json!(format!("{}f", q.rate.to_frame_round(t)));
    let mut o = serde_json::Map::new();
    for (k, v) in [("in", q.mark_in), ("out", q.mark_out), ("sound_in", q.sound_in), ("sound_out", q.sound_out)] {
        if let Some(v) = v {
            o.insert(k.into(), t(v));
        }
    }
    (!o.is_empty()).then_some(Value::Object(o))
}
/// The lengths of source and range when four points do not agree. Nothing is changed.
pub fn disagree(s: &Session, args: &Value) -> Option<(i64, i64)> {
    if args["range"].is_null() || !args["four_point"].is_null() {
        return None;
    }
    let mut a = args.clone();
    a["dry_run"] = json!(true);
    let e = s.app.call(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, "place", a).err()?;
    let e = format!("{e:#}");
    let rest = e.split_once(DISAGREE)?.1;
    let n: Vec<i64> = rest.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect();
    Some((*n.first()?, *n.get(1)?))
}
/// Asks when four points do not agree: true = the choice comes later.
pub fn asks(s: &Session, ui: &mut Ui, cmd: &str, args: &Value) -> bool {
    let Some((source, range)) = disagree(s, args) else { return false };
    super::object::four(ui, cmd, args.clone(), source, range);
    true
}
/// The words of a choice.
pub fn words(k: &str, source: i64, range: i64) -> String {
    let key = CHOICES.iter().find(|c| c.0 == k).map_or("four.fit", |c| c.1);
    match k {
        "fit" => trf(key, &[("n", &format!("{:.0}", source as f64 / range.max(1) as f64 * 100.0))]),
        _ => tr(key).text.to_string(),
    }
}
