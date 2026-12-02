//! aud-groups-vca in the mixer: fader groups in fader groups. What is heard is worked out beside it, from the states alone.
mod common;
use common::*;
use pn_model::*;
use pn_base::*;
use std::sync::Arc;

struct Dice(u64);
impl Dice {
    fn roll(&mut self, k: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % k
    }
    fn db(&mut self) -> f64 {
        (self.roll(360) as f64 - 300.0) / 10.0
    }
}
/// The composite gain of every strip is the sum of the decibels of its fader and of every group above it, and mute and solo of every group count for all below
/// it: a hundred states by chance.
#[test]
fn the_gain_is_the_sum_of_the_decibels() {
    let n = 4800;
    let mut dice = Dice(5);
    let (mut nested, mut silent, mut sounding) = (0, 0, 0);
    for round in 0..100 {
        const T: usize = 4;
        let mut r = Rig::new(T);
        let src: Vec<Vec<f32>> = (0..T).map(|t| stereo_noise(900 + t as u64, 0.1, n)).collect();
        for (t, x) in src.iter().enumerate() {
            let m = r.media(2, x.clone());
            r.clip(t, m, 0.0, n as f64 / SR as f64, 0.0);
        }
        // groups: each lies in an earlier one or in none
        let g = 1 + dice.roll(6);
        let ids: Vec<Id> = (0..g).map(|_| r.p.new_id()).collect();
        let (mut gain, mut muted, mut solo, mut deep) = (vec![], vec![], vec![], vec![]);
        for k in 0..g {
            let parent = (k > 0 && dice.roll(3) > 0).then(|| dice.roll(k));
            let (db, m, o) = (dice.db(), dice.roll(10) == 0, dice.roll(12) == 0);
            let mut v = Vca { id: ids[k], vca: parent.map_or(0, |p| ids[p]), muted: m, solo: o, ..Default::default() };
            v.params.set_f(schemas::vca(), "volume", db as f32).unwrap();
            r.seq_mut().vcas.push(v);
            gain.push(db + parent.map_or(0.0, |p: usize| gain[p]));
            muted.push(m || parent.is_some_and(|p| muted[p]));
            solo.push(o || parent.is_some_and(|p| solo[p]));
            deep.push(1 + parent.map_or(0, |p| deep[p]));
        }
        // (a list of groups in any order is the same tree)
        if dice.roll(2) == 0 {
            r.seq_mut().vcas.reverse();
        }
        // the last track goes through a bus
        let bid = r.p.new_id();
        let mut under = || (dice.roll(4) > 0).then(|| dice.roll(g));
        let at: Vec<Option<usize>> = (0..=T).map(|_| under()).collect();
        let db: Vec<f64> = (0..=T).map(|_| dice.db()).collect();
        let own_m: Vec<bool> = (0..=T).map(|_| dice.roll(9) == 0).collect();
        let own_s: Vec<bool> = (0..=T).map(|_| dice.roll(9) == 0).collect();
        for t in 0..T {
            let x = r.track_mut(t);
            (x.muted, x.solo, x.feed.vca) = (own_m[t], own_s[t], at[t].map_or(0, |k| ids[k]));
            r.strip(t, &[("volume", db[t] as f32)]);
        }
        let mut b = Bus { id: bid, muted: own_m[T], solo: own_s[T], feed: Feed { vca: at[T].map_or(0, |k| ids[k]), ..Default::default() }, ..Default::default() };
        b.audio.set_f(schemas::track_audio(), "volume", db[T] as f32).unwrap();
        r.seq_mut().buses.push(Arc::new(b));
        r.track_mut(T - 1).feed.out = bid;
        // what should be heard
        let is_muted = |k: usize| own_m[k] || at[k].is_some_and(|g| muted[g]);
        let is_solo = |k: usize| own_s[k] || at[k].is_some_and(|g| solo[g]);
        let total = |k: usize| db[k] + at[k].map_or(0.0, |g| gain[g]);
        let any = (0..=T).any(is_solo);
        let mut want = vec![0.0f64; 2 * n];
        for (t, x) in src.iter().enumerate() {
            let way: Vec<usize> = if t == T - 1 { vec![t, T] } else { vec![t] };
            nested += way.iter().filter(|k| at[**k].is_some_and(|g| deep[g] > 1)).count();
            let open = !way.iter().any(|k| is_muted(*k)) && (!any || way.iter().any(|k| is_solo(*k)));
            if !open {
                silent += 1;
                continue;
            }
            sounding += 1;
            let a = 10f64.powf(way.iter().map(|k| total(*k)).sum::<f64>() / 20.0);
            want.iter_mut().zip(x).for_each(|(w, x)| *w += a * *x as f64);
        }
        let is = r.render(0, n);
        // 0.01 dB of every strip, and silence where there is silence
        let top = want.iter().fold(0.0f64, |m, x| m.max(x.abs()));
        let miss = is.iter().zip(&want).map(|(a, b)| (*a as f64 - b).abs()).fold(0.0, f64::max);
        assert!(miss <= 2e-5 * top.max(1e-3), "round {round}: apart by {miss:e} of {top:e}");
    }
    assert!(nested > 100 && silent > 60 && sounding > 60, "{nested} {silent} {sounding}");
}
/// The sum at every moment, when several groups above one another are automated.
#[test]
fn automated_groups_add_up_at_every_moment() {
    let mut r = Rig::new(1);
    let n = SR as usize * 4;
    let m = r.media(1, vec![0.25; n]);
    r.clip(0, m, 0.0, 4.0, 0.0);
    let ids: Vec<Id> = (0..3).map(|_| r.p.new_id()).collect();
    let ramps: [&[(f64, f32)]; 3] = [&[(0.5, 0.0), (3.5, -24.0)], &[(0.0, -12.0), (2.0, 6.0), (4.0, -3.0)], &[(1.0, 3.0), (1.5, -9.0)]];
    for k in 0..3 {
        let mut v = Vca { id: ids[k], vca: if k + 1 < 3 { ids[k + 1] } else { 0 }, ..Default::default() };
        v.params.set_keys(schemas::vca(), "volume", ramps[k].iter().map(|(t, x)| Keyframe::new(Time::from_secs(*t), *x)).collect()).unwrap();
        r.seq_mut().vcas.push(v);
    }
    r.track_mut(0).feed.vca = ids[0];
    r.strip(0, &[("volume", -5.0)]);
    let y = r.render(0, n);
    let of = |k: &[(f64, f32)], t: f64| -> f64 {
        let i = k.partition_point(|x| x.0 <= t);
        match (i, k.get(i)) {
            (0, _) => k[0].1 as f64,
            (_, None) => k[k.len() - 1].1 as f64,
            (_, Some(b)) => k[i - 1].1 as f64 + (b.1 - k[i - 1].1) as f64 * (t - k[i - 1].0) / (b.0 - k[i - 1].0),
        }
    };
    let at = |t: f64| -> f64 { -5.0 + ramps.iter().map(|k| of(k, t)).sum::<f64>() };
    let mut worst = 0.0f64;
    for i in (480..n - 480).step_by(97) {
        let t = i as f64 / SR as f64;
        worst = worst.max((db(y[2 * i] as f64 / 0.25) - at(t)).abs());
    }
    assert!(worst < 0.05, "{worst} dB");
}
