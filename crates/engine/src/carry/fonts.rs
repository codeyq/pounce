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
    // whatever draws letters in a composition: titles, outlines of letters
    let graph = |g: &Comp, add: &mut dyn FnMut(&ParamSet)| {
        for n in g.all_nodes() {
            add(&n.params);
            n.runs.iter().for_each(|r| add(&run(r)))
        }
    };
    p.comps.values().for_each(|g| graph(&drawn(g, None), &mut |s| add(s, 1)));
    // and as those who use it have it
    for (g, set) in p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).flat_map(|c| given(c)).filter_map(|x| Some((p.comp(x.0)?, x.1))) {
        if g.published.iter().any(|x| set.find(&x.id).is_some()) {
            let mut own = std::collections::BTreeSet::new();
            graph(&drawn(g, None), &mut |s| _ = own.insert(s.text("font").to_string()));
            graph(&drawn(g, Some(set)), &mut |s| if !own.contains(s.text("font")) { add(s, 1) })
        }
    }
    // (and wherever else the film has one, as `needs::installed`: no place can be forgotten)
    fn besides(v: &serde_json::Value, out: &mut BTreeMap<String, usize>) {
        use serde_json::Value::*;
        match v {
            Object(o) => o.iter().for_each(|(k, v)| match v {
                String(s) if k == "font" && !s.is_empty() => *out.entry(s.clone()).or_default() += 1,
                v => besides(v, out),
            }),
            Array(a) => a.iter().for_each(|v| besides(v, out)),
            _ => {}
        }
    }
    let mut more = BTreeMap::new();
    if let Ok(v) = serde_json::to_value(Project { snapshots: vec![], ui: serde_json::Value::Null, ..p.clone() }) {
        besides(&v, &mut more)
    }
    for (name, n) in more {
        m.entry(name).or_insert_with(|| (vec![], n));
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
/// A composition as it is drawn for who has given what it publishes these values; and so the groups in it.
pub(crate) fn drawn(g: &Comp, values: Option<&ParamSet>) -> Comp {
    let mut g = values.and_then(|v| g.with_published(v)).unwrap_or_else(|| g.clone());
    for n in &mut g.nodes {
        if let Some(i) = n.inner.take() {
            n.inner = Some(std::sync::Arc::new(drawn(&i, Some(&n.params))))
        }
    }
    g
}
/// Compositions that a clip shows itself, each with the values that it gives what they publish.
pub(crate) fn given(c: &Clip) -> Vec<(Id, &ParamSet)> {
    let own = [(c.comp, &c.gen_params)].into_iter();
    own.chain(c.fx.iter().map(|f| (f.comp, &f.params))).chain(c.head.iter().chain(&c.tail).map(|t| (t.comp, &t.params))).filter(|x| x.0 != 0).collect()
}
/// Titles that name a font, for replacing it.
pub fn users(p: &Project, font: &str) -> Vec<Id> {
    let hit = |s: &ParamSet| s.text("font").eq_ignore_ascii_case(font);
    p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| t.clips.iter()).filter(|c| c.kind == ClipKind::Title && hit(&c.gen_params)).map(|c| c.id).collect()
}
