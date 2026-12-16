//! Where films come together: what two people have both changed, in the words and the language of the interface. (`pn_model::merge3` says it to agents, in English and with addresses.)
use crate::objects::Obj;
use crate::said::{self, Line};
use pn_base::*;
use pn_model::{Project, Sequence, schemas};
use pn_ui::i18n::{pick, trf};
use serde_json::Value;

const BOTH: &[Line] = &[
    ("was moved to another place meanwhile", "both moved it, to different places", "双方把它移到了不同位置"),
    ("was moved to another track meanwhile", "both moved it, to different tracks", "双方把它移到了不同轨道"),
    ("was deleted meanwhile", "deleted here, changed by the other", "这里已删除，对方做了修改"),
    ("was changed meanwhile, and would have to be deleted", "changed here, deleted by the other", "这里做了修改，对方已删除"),
    ("would lie over clip:{}, which is there now", "both put something in the same place", "双方在同一位置放了内容"),
    ("was cut in two, or made whole again, by one, and the other has changed what it shows", "one cut or joined it, the other trimmed it", "一方切开或接合了它，另一方修剪了它"),
    ("each of the two has put something else in its place", "each put something else in its place", "双方用不同内容替换了它"),
    ("the clips of the storyline were put into another order meanwhile", "both changed the order", "双方都调整了顺序"),
    ("the tracks were put into another order meanwhile", "both changed the order", "双方都调整了顺序"),
    ("was put into another order meanwhile", "both changed the order", "双方都调整了顺序"),
    ("was put on {} at {}, where nothing else lies; the other one made the film {} frames shorter{}", "put behind the end at {1}; the timeline is {2} frames shorter now", "位于末尾之后的 {1}，时间线已缩短 {2} 帧"),
    ("was put on {} at {}, where nothing else lies; the other one made the film {} frames longer{}", "put behind the end at {1}; the timeline is {2} frames longer now", "位于末尾之后的 {1}，时间线已延长 {2} 帧"),
];
/// A value that both have changed: here, before, there.
const VALUE: &str = "is {} now; it was {} and would become {}";
const VALUES: &[Line] = &[("{} s ({} frames)", "{0} s ({1} frames)", "{0} 秒（{1} 帧）")];
/// The first of them.
pub(crate) fn changed(p: &Project, v: &Value) -> String {
    let all = v.as_array().map_or(&[][..], Vec::as_slice);
    let mut l: Vec<String> = all.iter().take(6).map(|c| one(p, c["key"].as_str().unwrap_or(""), c["text"].as_str().unwrap_or(""))).collect();
    if all.len() > l.len() {
        l.push(trf("merge.more", &[("n", &(all.len() - l.len()).to_string())]))
    }
    l.join("\n")
}
fn one(p: &Project, key: &str, text: &str) -> String {
    let (object, field) = key.split_once('.').unwrap_or((key, ""));
    let colon = pick(": ", "：");
    let name = name(p, object).unwrap_or_else(|| object.to_string());
    if let Some(v) = said::take(VALUE, text) {
        let v: Vec<String> = v.into_iter().map(|x| said::find(VALUES, x, str::to_string).unwrap_or_else(|| x.trim_matches('"').to_string())).collect();
        let what = pn_ui::i18n::fill(pick("{0} here, {1} there", "这里 {0}，对方 {1}"), |k| match k { "0" => Some(v[0].as_str()), "1" => Some(v[2].as_str()), _ => None });
        return format!("{name} · {}{colon}{what}", member(field));
    }
    format!("{name}{colon}{}", said::find(BOTH, text, str::to_string).unwrap_or_else(|| text.to_string()))
}
/// What an address names.
fn name(p: &Project, object: &str) -> Option<String> {
    let (kind, id) = object.split_once(':')?;
    let id: Id = id.parse().ok()?;
    let film = |f: &dyn Fn(&Sequence) -> bool| p.sequences.having_id(id).find(|s| f(s)).map(|s| &**s);
    let (o, seq) = match kind {
        "clip" => (Obj::Clip(id), film(&|s| s.clip(id).is_some())),
        "track" => (Obj::Track(id), film(&|s| s.track(id).is_some())),
        "timeline" => (Obj::Timeline(id), None),
        "media" => (Obj::Media(id), None),
        "bin" => (Obj::Bin(id), None),
        _ => return None,
    };
    Some(o.name(p, seq)).filter(|n| !n.is_empty())
}
fn member(field: &str) -> String {
    let last = field.rsplit('.').next().unwrap_or(field);
    if last == "dur" {
        return pick("Duration", "时长").into();
    }
    [schemas::clip_video(), schemas::clip_audio()].into_iter().find_map(|s| s.def(last)).map_or_else(|| last.to_string(), |d| crate::params::param_name(d).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_model::*;
    use pn_ui::i18n::{Lang, set_thread_lang};
    use serde_json::json;
    use std::sync::Arc;
    /// A question of two who changed one film names the clip and what both did, in the language of the interface; lengths have their units; no addresses, no English in a Chinese window.
    #[test]
    fn what_both_changed_is_said_in_words() {
        let mut p = Project::default();
        let c = Clip { id: p.new_id(), name: "海边".into(), dur: Time::SECOND, ..Default::default() };
        let id = c.id;
        let t = Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips: vec![Arc::new(c)], ..Default::default() });
        let s = p.add_sequence(Sequence { name: "EP".into(), video: vec![t], ..Default::default() });
        let rows = json!([
            {"key": format!("clip:{id}.dur"), "text": "is 1.64 s (41 frames) now; it was 2 s (50 frames) and would become 1.84 s (46 frames)"},
            {"key": format!("clip:{id}.start"), "text": "was moved to another place meanwhile"},
            {"key": format!("clip:{id}.video.opacity"), "text": "is 40 now; it was nothing and would become 70"},
            {"key": format!("clip:{id}"), "text": "was changed meanwhile, and would have to be deleted"},
            {"key": format!("clip:{id}.start"), "text": "was put on V3 at 0:00:24.000, where nothing else lies; the other one made the film 9 frames shorter before that place. Whether it goes along or keeps its time cannot be told"},
            {"key": format!("timeline:{s}.order"), "text": "the clips of the storyline were put into another order meanwhile"},
            {"key": format!("clip:{id}.start"), "text": "was moved to another place meanwhile"},
        ]);
        crate::strings::register();
        set_thread_lang(Some(Lang::En));
        let en = changed(&p, &rows);
        set_thread_lang(Some(Lang::Zh));
        let zh = changed(&p, &rows);
        assert_eq!(en.lines().collect::<Vec<_>>(), ["海边 · Duration: 1.64 s (41 frames) here, 1.84 s (46 frames) there", "海边: both moved it, to different places", "海边 · Opacity: 40 here, 70 there", "海边: changed here, deleted by the other", "海边: put behind the end at 0:00:24.000; the timeline is 9 frames shorter now", "EP: both changed the order", "and 1 more"]);
        assert_eq!(zh.lines().collect::<Vec<_>>(), ["海边 · 时长：这里 1.64 秒（41 帧），对方 1.84 秒（46 帧）", "海边：双方把它移到了不同位置", "海边 · 不透明度：这里 40，对方 70", "海边：这里做了修改，对方已删除", "海边：位于末尾之后的 0:00:24.000，时间线已缩短 9 帧", "EP：双方都调整了顺序", "另有 1 项"]);
        set_thread_lang(Some(Lang::En));
        // (what there are no words for is said as it is)
        assert_eq!(changed(&p, &json!([{"key": "project.notes", "text": "something new"}])), "project: something new");
        set_thread_lang(None)
    }
}
