//! Smart bins that make themselves: per camera, day, colour space, frame rate, keyword, person, what is seen, quality, people, not used, offline.
use super::*;
use std::collections::BTreeMap;

pub(crate) const KINDS: &[&str] = &["camera", "date", "space", "rate", "keyword", "person", "content", "quality", "people", "unused", "offline"];
/// (name, query) per kind, in a fixed order; a kind with one value only sorts nothing.
fn bins(p: &Project, kind: &str, facts: &BTreeMap<Id, Facts>) -> Vec<(String, String)> {
    let quiet = p.quiet_bins();
    let video = || p.media.values().filter(|m| m.info.has_video() && !quiet.contains(&m.bin));
    let count = |f: &dyn Fn(&MediaItem) -> Option<(String, String)>| -> Vec<(String, String)> {
        let mut n: BTreeMap<(String, String), usize> = BTreeMap::new();
        video().filter_map(|m| f(m)).for_each(|k| *n.entry(k).or_default() += 1);
        n.into_keys().collect()
    };
    let quote = pn_engine::query::quoted;
    // of what some have and others have not, one is enough
    let some = |n: BTreeMap<String, usize>, query: &dyn Fn(&str) -> String| -> Vec<(String, String)> {
        let all = p.media.values().filter(|m| !quiet.contains(&m.bin)).count();
        if n.len() == 1 && n.values().all(|x| *x == all) { vec![] } else { n.into_keys().map(|k| (k.clone(), query(&k))).collect() }
    };
    // written in other letters it is the same
    let said = |of: &dyn Fn(&MediaItem) -> Vec<String>| {
        let mut n: BTreeMap<String, usize> = BTreeMap::new();
        for m in p.media.values().filter(|m| !quiet.contains(&m.bin)) {
            let mut own: Vec<String> = of(m).iter().map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect();
            own.sort_by_key(|k| k.to_lowercase());
            own.dedup_by_key(|k| k.to_lowercase());
            for k in own {
                let same = n.keys().find(|x| x.to_lowercase() == k.to_lowercase()).cloned().unwrap_or(k);
                *n.entry(same).or_default() += 1
            }
        }
        n
    };
    let several = |v: Vec<(String, String)>| if v.len() > 1 { v } else { vec![] };
    match kind {
        "camera" => several(count(&|m| Some(m.info.camera()).filter(|c| !c.is_empty()).map(|c| (c.to_string(), format!("kind:video cam:{}", quote(c)))))),
        "date" => several(count(&|m| {
            let d = ["date", "creation_time"].iter().find_map(|k| m.info.meta.get(*k))?;
            let day = d.get(..10).filter(|d| d.len() == 10 && d.as_bytes()[0].is_ascii_digit())?;
            Some((day.to_string(), format!("kind:video date:{day}")))
        })),
        "space" => several(count(&|m| Some(m.color_space()).filter(|s| !s.is_empty()).map(|s| (pn_color::find_space(s).map_or(s.to_string(), |d| d.name.to_string()), format!("kind:video space:{s}"))))),
        "rate" => several(count(&|m| {
            let r = m.info.video.first().filter(|v| v.frames > 1)?.rate;
            let f = (r.fps() * 100.0).round() / 100.0;
            Some((format!("{f} fps"), format!("kind:video fps:{f}")))
        })),
        "keyword" => some(said(&|m| m.keywords.clone()), &|k| format!("key:={}", quote(k))),
        // by the names that their voices have in transcripts, or their faces; "people" says whether anybody is seen
        "person" => some(said(&|m| m.transcripts.iter().flat_map(|t| &t.speakers).map(|s| s.name.clone()).chain(m.info.meta.get("faces.people").into_iter().flat_map(|s| s.split(", ")).map(str::to_string)).filter(|n| !n.is_empty()).collect()), &|k| format!("person:={}", quote(k))),
        "content" => {
            let mut n: BTreeMap<String, usize> = BTreeMap::new();
            for f in facts.values() {
                let mut own: Vec<&str> = f.shots.iter().flat_map(|s| s.labels.iter().filter(|l| l.1 >= 0.35 && !matches!(l.0.as_str(), "outdoor" | "land" | "liquid" | "material")).take(4).map(|l| l.0.as_str())).collect();
                own.sort_unstable();
                own.dedup();
                own.into_iter().for_each(|l| *n.entry(l.replace('_', " ")).or_default() += 1);
            }
            // what nearly everything shows sorts nothing
            let all = facts.len().max(1);
            let mut v: Vec<(String, usize)> = n.into_iter().filter(|x| x.1 >= 2 && x.1 * 10 <= all * 9).collect();
            v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            v.truncate(12);
            v.into_iter().map(|(l, _)| (l.clone(), format!("{}", quote(&format!("shows {l}"))))).collect()
        }
        "quality" => {
            let some = |w: &str| facts.values().any(|f| verdict(f) == w);
            [("Keepers", "good footage"), ("Flawed", "flawed footage"), ("Test charts and documents", "utility footage")].iter().filter(|(_, w)| some(w)).map(|(n, w)| (n.to_string(), format!("\"{w}\""))).collect()
        }
        "people" => {
            let with = facts.values().filter(|f| f.shots.iter().any(|s| s.people > 0)).count();
            if with > 0 && with < facts.len() { vec![("With people".into(), "\"shows people\"".into()), ("Without people".into(), "\"shows nobody\"".into())] } else { vec![] }
        }
        "unused" => vec![("Not used".into(), "kind:video used:0".into())],
        "offline" => if video().any(|m| m.offline) { vec![("Offline".into(), "offline:yes".into())] } else { vec![] },
        _ => vec![],
    }
}
fn verdict(f: &Facts) -> &'static str {
    let n = f.shots.len().max(1);
    if f.shots.iter().filter(|s| s.utility).count() * 2 > n {
        "utility footage"
    } else if f.shots.iter().filter(|s| pn_story::montage::unfit(s, 0.5, false).is_some()).count() * 2 > n {
        "flawed footage"
    } else {
        "good footage"
    }
}
/// What is written with a media item so that the search language finds it.
fn written(f: &Facts) -> Vec<(&'static str, String)> {
    let mut l: Vec<(String, f32)> = vec![];
    for s in &f.shots {
        for (k, c) in &s.labels {
            match l.iter_mut().find(|x| x.0 == *k) {
                Some(x) => x.1 = x.1.max(*c),
                None => l.push((k.clone(), *c)),
            }
        }
    }
    l.retain(|x| x.1 >= 0.35);
    l.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut shows: Vec<String> = l.iter().take(10).map(|x| format!("shows {}", x.0.replace('_', " "))).collect();
    shows.push(if f.shots.iter().any(|s| s.people > 0) { "shows people".into() } else { "shows nobody".into() });
    let keeper = f.shots.iter().map(|s| s.keeper as f64 * s.secs()).sum::<f64>() / f.shots.iter().map(|s| s.secs()).sum::<f64>().max(1e-9);
    vec![("content.labels", shows.join(", ")), ("quality.verdict", verdict(f).into()), ("quality.score", format!("{:.0}", keeper * 100.0))]
}
pub(crate) fn auto(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let kinds = a.strings("kinds");
    for k in &kinds {
        ensure!(KINDS.contains(&k.as_str()), "kinds: there is no '{k}'. Kinds: {}", KINDS.join(", "));
    }
    let on = |k: &&&str| kinds.is_empty() || kinds.iter().any(|x| x == **k);
    let facts: BTreeMap<Id, Facts> = all_footage(&p).into_iter().filter_map(|i| Some((i, known(&p, i)?))).collect();
    let looks = kinds.is_empty() || kinds.iter().any(|k| matches!(k.as_str(), "content" | "quality" | "people"));
    let unseen = all_footage(&p).len() - facts.len();
    let wanted: Vec<(&str, Vec<(String, String)>)> = KINDS.iter().filter(on).map(|k| (*k, bins(&p, k, &facts))).filter(|x| !x.1.is_empty()).collect();
    let (made, info) = app.mutate(a, "Smart bins", |p| {
        if looks {
            for (id, f) in &facts {
                let m = p.media_mut(*id)?;
                for (k, v) in written(f) {
                    m.info.meta.insert(k.into(), v);
                }
            }
        }
        const HOME: &str = "Automatic";
        let home = match p.bins.iter().find(|b| b.name == HOME && b.parent == 0 && b.query.is_empty()) {
            Some(b) => b.id,
            None => {
                let id = p.new_id();
                p.bins.push(Bin { id, name: HOME.into(), ..Default::default() });
                id
            }
        };
        let mut made = vec![];
        for (kind, list) in &wanted {
            let name = format!("{}{}", kind[..1].to_uppercase(), &kind[1..]);
            let folder = match p.bins.iter().find(|b| b.parent == home && b.name == name) {
                Some(b) => b.id,
                None => {
                    let id = p.new_id();
                    p.bins.push(Bin { id, parent: home, name: name.clone(), ..Default::default() });
                    id
                }
            };
            for (n, q) in list {
                // a bin that was renamed by hand is the same bin: its question makes it
                if p.bins.iter().any(|b| b.parent == folder && b.query == *q) {
                    continue;
                }
                let id = p.new_id();
                p.bins.push(Bin { id, parent: folder, name: n.clone(), query: q.clone(), ..Default::default() });
                made.push(json!({"bin": format!("bin:{id}"), "kind": kind, "name": n, "query": q}));
            }
        }
        Ok(made)
    })?;
    let mut o = with(info, json!({"bins": wanted.iter().flat_map(|(k, l)| l.iter().map(move |x| json!({"kind": k, "name": x.0, "query": x.1}))).collect::<Vec<_>>(), "made": made}));
    if looks && unseen > 0 {
        o["note"] = json!(format!("{unseen} media items were not looked at: assemble(op=shots) measures them, then call this again"));
    }
    Ok(o.into())
}
