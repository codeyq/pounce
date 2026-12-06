//! What a clip is for: its role. One that has none has that of its track, which is read from the name of the track (`mixing::role`); a title is one of
//! the titles. By its role a clip has a colour, is found, heard and seen alone, and written to a stem.
use crate::model::*;
use pn_base::*;
use std::sync::Arc;

pub struct Role {
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    pub color: LabelColor,
}
pub const BUILT_IN: [Role; 6] = [
    Role { id: "dialogue", en: "Dialogue", zh: "对白", color: LabelColor::Blue },
    Role { id: "music", en: "Music", zh: "音乐", color: LabelColor::Green },
    Role { id: "sfx", en: "Effects", zh: "音效", color: LabelColor::Orange },
    Role { id: "ambience", en: "Ambience", zh: "环境声", color: LabelColor::Teal },
    Role { id: "broll", en: "B-roll", zh: "B 卷", color: LabelColor::Purple },
    Role { id: "titles", en: "Titles", zh: "标题", color: LabelColor::Pink },
];
pub fn built_in(id: &str) -> Option<&'static Role> {
    BUILT_IN.iter().find(|r| r.id == id)
}
/// How a role is written: one of those that are there by any of its names, else a name of one's own. "" and none: the clip has none of its own.
pub fn parse(text: &str) -> Result<String> {
    let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let low = t.to_lowercase();
    if t.is_empty() || ["none", "无"].contains(&low.as_str()) {
        return Ok(String::new());
    }
    let of = |r: &&Role| low == r.id || low == r.en.to_lowercase() || low == r.zh || low.replace(['-', ' '], "") == r.en.to_lowercase().replace('-', "");
    if let Some(r) = BUILT_IN.iter().find(of) {
        return Ok(r.id.into());
    }
    ensure!(t.chars().count() <= 40, "the name of a role has at most 40 characters");
    ensure!(!t.contains([',', ';', ':', '"', '/']), "the name of a role has no comma, colon, semicolon, quote or slash");
    Ok(match low.as_str() {
        "effects" | "fx" | "sound effects" => "sfx".into(),
        "title" => "titles".into(),
        _ => t,
    })
}
/// What a text says of the roles of a timeline: each of them has a clip there.
pub fn there(s: &Sequence, text: &str) -> Result<Vec<String>> {
    let (list, have) = (parse_list(text)?, used(s));
    for r in list.iter().filter(|r| *r != OTHER) {
        ensure!(have.iter().any(|x| same(&x.0, r)), "none of the clips of '{}' has the role '{r}'; there are {}", s.name, if have.is_empty() { "none".into() } else { have.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(", ") });
    }
    Ok(list)
}
/// Several of them, between commas; a name is one whatever its capitals.
pub fn parse_list(text: &str) -> Result<Vec<String>> {
    let mut out: Vec<String> = vec![];
    for t in text.split([',', '，']).map(str::trim).filter(|t| !t.is_empty()) {
        let r = parse(t)?;
        ensure!(!r.is_empty(), "'{t}' is no role");
        if !out.iter().any(|x| same(x, &r)) {
            out.push(r)
        }
    }
    Ok(out)
}
pub fn same(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}
/// The role that a clip has, its own or that of where it lies; "" = none.
pub fn of<'a>(t: &'a Track, c: &'a Clip) -> &'a str {
    if !c.role.is_empty() {
        return &c.role;
    }
    match t.kind {
        TrackKind::Audio => crate::mixing::role(&t.name).unwrap_or(""),
        _ if c.kind == ClipKind::Title => "titles",
        _ => "",
    }
}
/// The roles that clips of a timeline have, the known ones first, with how many clips.
pub fn used(s: &Sequence) -> Vec<(String, usize)> {
    used_on(s.tracks().map(|t| &**t))
}
pub fn used_on<'a>(tracks: impl Iterator<Item = &'a Track>) -> Vec<(String, usize)> {
    let mut v: Vec<(String, usize)> = vec![];
    for t in tracks {
        for c in &t.clips {
            let r = of(t, c);
            if r.is_empty() {
                continue;
            }
            match v.iter_mut().find(|x| same(&x.0, r)) {
                Some(x) => x.1 += 1,
                None => v.push((r.to_string(), 1)),
            }
        }
    }
    v.sort_by_key(|x| (BUILT_IN.iter().position(|r| r.id == x.0).unwrap_or(BUILT_IN.len()), x.0.to_lowercase()));
    v
}
/// The colour of a role; of one's own one that its name decides.
pub fn color(role: &str) -> LabelColor {
    const OWN: [LabelColor; 6] = [LabelColor::Yellow, LabelColor::Lime, LabelColor::Violet, LabelColor::Navy, LabelColor::Tan, LabelColor::Olive];
    match built_in(role) {
        Some(r) => r.color,
        None if role.is_empty() => LabelColor::None,
        None => OWN[(hash64(role.to_lowercase().as_bytes(), 0) % OWN.len() as u64) as usize],
    }
}
/// What has no role.
pub const OTHER: &str = "other";
/// The timeline with clips of these roles alone: the others are there and neither seen nor heard (what ducks under them still does: a track whose clips
/// have several roles is heard by a copy of it).
pub fn only(p: &Project, s: &Sequence, roles: &[String]) -> Sequence {
    let mut p = Project { next_id: p.next_id.max(s.id) + 1, ..Default::default() };
    let meant = |t: &Track, c: &Clip| roles.iter().any(|r| match of(t, c) { "" => r == OTHER, x => same(r, x) });
    let mut out = s.clone();
    let shut = |t: &mut Track, keep: &dyn Fn(&Clip) -> bool| t.clips.iter_mut().filter(|c| c.enabled && !keep(c)).for_each(|c| Arc::make_mut(c).enabled = false);
    for t in out.video.iter_mut().chain(&mut out.subs) {
        let on = (**t).clone();
        if t.clips.iter().any(|c| c.enabled && !meant(&on, c)) {
            shut(Arc::make_mut(t), &|c| meant(&on, c))
        }
    }
    // sounds: what is listened to goes on (`duck`), so the others are soloed away and not silenced
    let heard = |t: &Track| !t.muted && (!s.audio.iter().any(|x| x.solo) || t.solo);
    let listened = |id: Id| {
        let hears = |p: &crate::ParamSet| crate::duck::LISTENS.iter().any(|(k, _)| crate::duck::named(p, k) == Some(id));
        s.audio.iter().any(|t| hears(&t.audio) || crate::duck::fx_hears(&t.afx, id)) || s.buses.iter().any(|b| hears(&b.audio) || crate::duck::fx_hears(&b.afx, id)) || hears(&s.master)
    };
    let mut audio = vec![];
    for t in &s.audio {
        let (some, all) = (t.clips.iter().any(|c| meant(t, c)), t.clips.iter().all(|c| meant(t, c)));
        let mut n = (**t).clone();
        if all || !listened(t.id) || !heard(t) {
            if !all {
                shut(&mut n, &|c| meant(t, c))
            }
            n.solo = heard(t) && some;
            n.muted = t.muted;
            audio.push(Arc::new(n));
            continue;
        }
        // it is listened to as it is, and a copy of it is heard
        n.solo = false;
        audio.push(Arc::new(n));
        if some {
            let mut n = Track { id: p.new_id(), solo: true, ..(**t).clone() };
            shut(&mut n, &|c| meant(t, c));
            n.feed.sends.iter_mut().for_each(|x| x.id = p.new_id());
            audio.push(Arc::new(n));
        }
    }
    // (none of them is heard: nothing is)
    if !audio.iter().any(|t| t.solo) {
        audio.iter_mut().for_each(|t| Arc::make_mut(t).muted = true)
    }
    out.audio = audio;
    out
}
