//! Audio Units a timeline uses: whether they are here and work. An effect that cannot run is never left out in silence.
use pn_audio::au;
use pn_model::*;
use std::collections::BTreeSet;

/// Effects of plug-ins that would be heard in a timeline and the ones inside it.
pub fn used(p: &Project, s: &Sequence) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut todo = vec![s.id];
    let add = |l: &[Effect], out: &mut BTreeSet<String>| out.extend(l.iter().filter(|e| e.enabled && e.kind.starts_with(plugins::AU)).map(|e| e.kind.clone()));
    let mut one = |s: &Sequence, todo: &mut Vec<pn_base::Id>| {
        add(&s.master_fx, &mut out);
        s.buses.iter().for_each(|b| add(&b.afx, &mut out));
        for t in &s.audio {
            add(&t.afx, &mut out);
            for c in t.clips.iter().filter(|c| c.enabled) {
                add(&c.afx, &mut out);
                if c.is_nested() {
                    todo.push(c.sequence);
                }
            }
        }
    };
    one(s, &mut todo);
    while let Some(id) = todo.pop() {
        if seen.insert(id)
            && let Some(q) = p.seq(id).filter(|q| q.id != s.id)
        {
            one(q, &mut todo);
        }
    }
    out
}
/// Plug-ins of a timeline that cannot run here, and why. Looks at new ones (opens them in the helper).
pub fn missing(p: &Project, s: &Sequence) -> Vec<(String, String)> {
    used(p, s)
        .into_iter()
        .filter_map(|k| match au::probe(&k, false) {
            Ok(x) if x.problem.is_empty() => None,
            Ok(x) => Some((k, format!("{}: {}", x.component.name, x.problem))),
            Err(e) => {
                let name = au::known(&k).map_or_else(|| k.clone(), |x| format!("{} ({})", x.component.name, x.component.maker));
                Some((k, format!("{name}: {e:#}")))
            }
        })
        .collect()
}
/// One line for all of them.
pub fn words(l: &[(String, String)]) -> String {
    format!("{} that this timeline uses cannot run: {}. Install, replace or disable {}", if l.len() == 1 { "a plug-in" } else { "plug-ins" }, l.iter().map(|x| x.1.as_str()).collect::<Vec<_>>().join("; "), if l.len() == 1 { "it" } else { "them" })
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    #[test]
    fn plug_ins_everywhere_are_found_and_the_missing_ones_named() {
        let fx = |id, k: &str| Effect::new(id, k);
        let mut p = Project::default();
        let inner = Sequence { id: 7, audio: vec![Arc::new(Track { id: 8, kind: TrackKind::Audio, afx: vec![fx(1, "au:aufx:inner:none"), fx(2, "eq")], ..Default::default() })], ..Default::default() };
        p.add_sequence(inner);
        let mut off = fx(3, "au:aufx:off_:none");
        off.enabled = false;
        let c = Clip { id: 20, kind: ClipKind::Compound, sequence: 7, dur: pn_base::Time::SECOND, afx: vec![fx(4, "au:aufx:clip:none"), off], ..Default::default() };
        let s = Sequence {
            id: 9,
            audio: vec![Arc::new(Track { id: 10, kind: TrackKind::Audio, clips: vec![Arc::new(c)], ..Default::default() })],
            buses: vec![Arc::new(Bus { id: 11, afx: vec![fx(5, "au:aufx:bus_:none")], ..Default::default() })],
            master_fx: vec![fx(6, "au:aufx:mast:none")],
            ..Default::default()
        };
        p.add_sequence(s);
        let s = p.seq(9).unwrap().clone();
        assert_eq!(used(&p, &s).into_iter().collect::<Vec<_>>(), ["au:aufx:bus_:none", "au:aufx:clip:none", "au:aufx:inner:none", "au:aufx:mast:none"]);
        let m = missing(&p, &s);
        assert!(m.len() == 4 && m[0].1.contains("not installed"), "{m:?}");
        assert!(words(&m).contains("plug-ins that this timeline uses cannot run"));
        assert!(missing(&p, &Sequence::default()).is_empty());
    }
}
