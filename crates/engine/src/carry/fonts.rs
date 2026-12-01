//! Fonts a project names, and whether this Mac has them.
use pn_base::Id;
use pn_model::*;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Font {
    pub name: String,
    pub weights: Vec<u16>,
    /// Titles and captions that use it.
    pub clips: usize,
    pub installed: bool,
}
/// What characters of their own look name, as parameters of a title.
fn run(r: &TextRun) -> ParamSet {
    let mut s = ParamSet::default();
    s.set_text("font", &r.font);
    if let Some(w) = r.weight {
        let _ = s.set(schemas::title(), "weight", [w; 4], None);
    }
    s
}
/// Every font that titles and caption tracks name; the default one ("") is always there.
pub fn named(p: &Project) -> Vec<Font> {
    let mut m: BTreeMap<String, (Vec<u16>, usize)> = BTreeMap::new();
    let mut add = |s: &ParamSet, n: usize| {
        let f = s.text("font");
        if !f.is_empty() {
            let w = s.value(schemas::title(), "weight", pn_base::Time::ZERO)[0] as u16;
            let e = m.entry(f.to_string()).or_default();
            if !e.0.contains(&w) {
                e.0.push(w);
            }
            e.1 += n;
        }
    };
    for s in p.sequences.values() {
        for t in s.tracks() {
            add(&t.style, t.clips.len());
            for c in t.clips.iter().filter(|c| c.kind == ClipKind::Title) {
                add(&c.gen_params, 1);
                c.runs.iter().for_each(|r| add(&run(r), 1));
            }
        }
    }
    for n in p.comps.values().flat_map(|g| g.all_nodes()).filter(|n| n.kind == "text") {
        add(&n.params, 1);
        n.runs.iter().for_each(|r| add(&run(r), 1));
    }
    let known = pn_render::titles::fonts();
    let has = |n: &str| {
        let n = n.to_lowercase();
        known.iter().any(|f| f.name.to_lowercase() == n || f.local.to_lowercase() == n || f.faces.iter().any(|x| x.name.to_lowercase() == n))
    };
    m.into_iter()
        .map(|(name, (mut weights, clips))| {
            weights.sort_unstable();
            Font { installed: has(&name), name, weights, clips }
        })
        .collect()
}
/// Titles that name a font, for replacing it.
pub fn users(p: &Project, font: &str) -> Vec<Id> {
    let hit = |s: &ParamSet| s.text("font").eq_ignore_ascii_case(font);
    p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| t.clips.iter()).filter(|c| c.kind == ClipKind::Title && hit(&c.gen_params)).map(|c| c.id).collect()
}
