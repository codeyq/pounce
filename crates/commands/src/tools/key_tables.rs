//! Keyframes backwards, and keyframes as a table (comp-curves).
use super::params::{Target, key_time, resolve, split_param, to_read, with_axis, with_sets};
use super::*;

/// `keyframe op=reverse`: what lies between the first and the last of some keyframes, the other way round; every parameter for itself.
pub(super) fn reverse(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let tol = Time(seq.rate.frame_dur().0 / 2);
    let mut by: Vec<(Target, String, Option<(Time, Time)>)> = vec![];
    for (n, e) in a.list("edits").iter().enumerate() {
        let (text, time) = (json!({"type": "string"}), json!({"type": ["string", "number"]}));
        let e = Args::new(crate::check::members(&format!("edits[{n}]"), json!({"target": text, "param": text, "at": time}), e)?)?;
        let (addr, p, _) = split_param(e.str("target").or(a.str("target")).context("edits need a target")?);
        let t = resolve(app, &seq, &addr)?;
        let param = e.str("param").map(str::to_string).or(p).or(a.str("param").map(str::to_string)).context("edits need a param")?;
        let at = key_time(&app.project(), &seq, &t, e.time("at", app, &seq)?).with_context(|| format!("edits[{n}] needs at"))?;
        match by.iter_mut().find(|b| b.0 == t && b.1 == param) {
            Some(b) => b.2 = b.2.map(|(x, y)| (x.min(at), y.max(at))),
            None => by.push((t, param, Some((at, at)))),
        }
    }
    if by.is_empty() {
        let (addr, p, _) = split_param(a.str("target").context("op=reverse needs edits, or target and param")?);
        let param = a.str("param").map(str::to_string).or(p).context("param is required")?;
        by.push((resolve(app, &seq, &addr)?, param, None))
    }
    let (n, info) = app.mutate(a, "Reverse keyframes", |p| {
        let mut n = 0;
        for (t, param, part) in &by {
            let mut known = false;
            with_axis(p, seq.id, t, param, |ps, s| {
                if s.def(param).is_none() {
                    return Ok(());
                }
                known = true;
                let done = ps.change_keys(s, param, |_, l| {
                    let (a, b) = part.map_or((Time(i64::MIN / 2), Time(i64::MAX / 2)), |(a, b)| (a - tol, b + tol));
                    n += l.iter().filter(|k| k.t >= a && k.t <= b).count();
                    Ok(pn_model::params::mirrored(l, a, b))
                })?;
                ensure!(done, "there are no keyframes of {param}");
                Ok(())
            })?;
            ensure!(known, "there is no parameter '{param}' here")
        }
        Ok(n)
    })?;
    Ok(with(info, json!({"keyframes": n})).into())
}
/// `keyframe op=sheet`: a row for every moment that has a keyframe, a column for every animated parameter.
pub(super) fn sheet(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let mut list = a.strings("targets");
    list.extend(a.str("target").map(str::to_string));
    ensure!(!list.is_empty(), "op=sheet needs target, or targets");
    let inside = |k: &str| -> Result<Option<Time>> {
        let t = a.time(k, app, &seq)?;
        if pn_model::actor() == "person" { Ok(t) } else { t.map(|t| crate::there::inside(&seq, t)).transpose() }
    };
    let (from, to) = (inside("from")?, inside("to")?);
    let mut cols: Vec<Value> = vec![];
    // a moment of the timeline -> what each column is there
    let mut rows: std::collections::BTreeMap<Time, Vec<(usize, bool)>> = Default::default();
    type Read = Box<dyn Fn(Time) -> Value>;
    let mut reads: Vec<Read> = vec![];
    for address in &list {
        // a composition is all its nodes
        let mut targets = vec![(address.clone(), resolve(app, &seq, address)?)];
        if let Target::Comp(c) = targets[0].1 {
            targets = p.comp(c).map_or(vec![], |g| g.all_nodes().iter().map(|n| (format!("comp:{c}/{}", n.id), Target::CompNode(c, n.id))).collect())
        }
        for (address, t) in targets {
            // the way between the time of the timeline and that of the keyframes
            let (t0, t1) = (Time::ZERO, Time::SECOND);
            let (k0, k1) = (key_time(&p, &seq, &t, Some(t0)).unwrap_or(t0), key_time(&p, &seq, &t, Some(t1)).unwrap_or(t1));
            let pace = (k1 - k0).secs();
            let back = move |k: Time| if pace.abs() < 1e-9 { t0 } else { t0 + (k - k0).mul_f64(1.0 / pace) };
            let mut q = to_read(&p, seq.id, &t);
            with_sets(&mut q, seq.id, &t, |ps, s| {
                for d in s.defs {
                    let Some(keys) = ps.keys(d.id) else { continue };
                    let col = cols.len();
                    cols.push(json!({"target": address, "param": d.id, "name": d.en, "name_zh": d.zh}));
                    for k in keys.iter() {
                        let at = back(k.t);
                        if from.is_none_or(|f| at >= f) && to.is_none_or(|t| at <= t) {
                            rows.entry(at).or_default().push((col, true))
                        }
                    }
                    let (set, id, comps) = (ps.clone(), d.id, d.ty.comps());
                    reads.push(Box::new(move |t: Time| {
                        let local = k0 + (t - t0).mul_f64(pace);
                        let v = set.value(s, id, local);
                        if comps == 1 { pn_model::params::num(v[0]) } else { json!(v[..comps].iter().map(|x| pn_model::params::num(*x)).collect::<Vec<_>>()) }
                    }))
                }
                Ok(())
            })?;
        }
    }
    let out: Vec<Value> = rows
        .iter()
        .map(|(t, keyed)| {
            let cells: Vec<Value> = reads.iter().enumerate().map(|(i, r)| json!({"v": r(*t), "key": keyed.iter().any(|k| k.0 == i)})).collect();
            json!({"at": time_json(&seq, *t), "cells": cells})
        })
        .collect();
    Ok(json!({"columns": cols, "rows": out}).into())
}
