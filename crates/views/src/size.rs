//! Clips that met a frame of another size (`followed` of a command): how many followed, and what could not stay as it was.
use pn_model::Project;
use pn_ui::i18n::{Entry, pick, tr, trf};
use pn_ui::prelude::{Toast, ToastKind};
use serde_json::Value;

pub const STRINGS: &[Entry] = &[
    ("size.followed", "{n} clips follow the new frame size and look the same", "{n} 个片段已随新画幅调整，画面保持不变"),
    ("size.followed_one", "One clip follows the new frame size and looks the same", "1 个片段已随新画幅调整，画面保持不变"),
    ("size.left", "Not the same in the new frame size: {name} ({why})", "新画幅下与原来不同：{name}（{why}）"),
    ("size.left_more", "Not the same in the new frame size: {name} ({why}) and {n} more", "新画幅下与原来不同：{name}（{why}），另有 {n} 个"),
    ("size.out_of_frame", "partly out of the frame", "部分画面超出画幅"),
    ("size.limit", "a value is at its limit", "数值已到极限"),
    ("size.perspective", "turned in space", "有三维旋转"),
    ("size.moving", "moves below its windows or effects", "在窗口或效果区域下移动"),
    ("size.pin", "its corner pin does not fit", "边角定位无法适应"),
    ("size.composition", "its composition stays", "其合成未作调整"),
    ("size.group", "the grade of its group is used elsewhere", "所属调色组还用于别处"),
];
/// What there is to say of the result of a command.
pub fn told(p: &Project, o: &Value) -> Option<Toast> {
    let f = o.get("followed")?;
    let n = f["clips"].as_u64().unwrap_or(0);
    let left = f["left"].as_array().map_or(&[][..], |l| l);
    let followed = (n > 0).then(|| if n == 1 { tr("size.followed_one").text.to_string() } else { trf("size.followed", &[("n", &n.to_string())]) });
    let Some(x) = left.first() else { return Some(Toast::new(ToastKind::Info, followed?)) };
    let id = x["clip"].as_str().and_then(|c| c.strip_prefix("clip:")).and_then(|c| c.parse().ok());
    let name = id.and_then(|id| p.sequences.having_id(id).find_map(|s| s.clip(id))).map_or(String::new(), |c| crate::objects::clip_name(c).to_string());
    let why = STRINGS.iter().find(|e| e.0.strip_prefix("size.") == x["why"][0].as_str()).map_or("", |e| tr(e.0).text);
    let key = if left.len() > 1 { "size.left_more" } else { "size.left" };
    let text = trf(key, &[("name", &name), ("why", why), ("n", &(left.len() - 1).to_string())]);
    Some(Toast::new(ToastKind::Warn, followed.map_or(text.clone(), |f| format!("{f}{}{text}", pick(". ", "。")))))
}
