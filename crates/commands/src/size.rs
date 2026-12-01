//! Clips that met a frame of another size (`pn_model::edit::resize`, paste): how many followed, and what could not stay as it was.
use pn_model::edit::{Followed, Left};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn why(l: Left) -> &'static str {
    match l {
        Left::OutOfFrame => "part of the picture is out of the frame now",
        Left::Limit => "a value is at its limit",
        Left::Perspective => "it is turned in space, which looks different in a frame of another shape",
        Left::Moving => "it moves below its windows or the regions of its effects, which fit it at its first key only",
        Left::Pin => "its corner pin cannot be fitted",
        Left::Group => "the grade of its group is used in other timelines and stays",
        Left::Composition => "its composition is drawn for the shape of the old frame and stays",
    }
}
/// `followed: {size, clips, left: [{clip, why}]}` in a result.
pub(crate) fn tell(info: &mut Value, all: &[Followed]) {
    let Some(last) = all.last() else { return };
    let clips: std::collections::BTreeSet<_> = all.iter().flat_map(|f| &f.clips).collect();
    let mut left: BTreeMap<_, Vec<&str>> = BTreeMap::new();
    for (c, l) in all.iter().flat_map(|f| &f.left) {
        let v = left.entry(*c).or_default();
        if !v.contains(&l.id()) {
            v.push(l.id())
        }
    }
    let of = |l: Left| all.iter().flat_map(|f| &f.left).filter(|x| x.1 == l).map(|x| x.0).collect::<std::collections::BTreeSet<_>>();
    for l in [Left::OutOfFrame, Left::Limit, Left::Perspective, Left::Moving, Left::Pin, Left::Group, Left::Composition] {
        let v = of(l);
        if !v.is_empty() {
            let names = v.iter().take(8).map(|c| format!("clip:{c}")).collect::<Vec<_>>().join(", ");
            let more = if v.len() > 8 { format!(" and {} more", v.len() - 8) } else { String::new() };
            crate::warn(info, Some(format!("{names}{more}: {}", why(l))))
        }
    }
    let size = |s: (u32, u32)| format!("{}x{}", s.0, s.1);
    info["followed"] = json!({
        "size": format!("{}→{}", size(all[0].from), size(last.to)),
        "clips": clips.len(),
        "left": left.iter().take(50).map(|(c, w)| json!({"clip": format!("clip:{c}"), "why": w})).collect::<Vec<_>>(),
    });
}
