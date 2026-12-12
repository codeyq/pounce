//! Realtime view of schema parameters: values are compiled once per project snapshot, then evaluated per quantum without string
//! lookups. Edits glide (value continuity at the moment of the change, ~12 ms time constant); automation is followed exactly.
use crate::dsp::Q;
use pn_base::Time;
use pn_model::{Around, Keyframe, ParamDef, ParamSchema, ParamSet, eval_around};
use std::sync::Arc;

/// Compiled scalar parameter without smoothing state.
#[derive(Clone, Debug)]
pub struct Keyed {
    v: f32,
    keys: Option<Arc<Vec<Keyframe>>>,
    around: Around,
    min: f32,
    max: f32,
    def: f32,
    discrete: bool,
}
impl PartialEq for Keyed {
    fn eq(&self, o: &Self) -> bool {
        self.v == o.v
            && self.around == o.around
            && (match (&self.keys, &o.keys) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
                _ => false,
            })
    }
}
impl Keyed {
    pub fn new(d: &ParamDef, p: &ParamSet) -> Keyed {
        let mut k = Keyed { v: d.def[0], keys: None, around: Around::STAY, min: d.min, max: d.max, def: d.def[0], discrete: d.ty.discrete() };
        if let Some(x) = p.find(d.id).filter(|_| !p.is_off(d.id)) {
            match &x.keys {
                Some(ks) if !ks.is_empty() => (k.keys, k.around) = (Some(ks.clone()), x.around),
                _ => k.v = k.fix(x.v[0]),
            }
        }
        k
    }
    pub fn constant(v: f32) -> Keyed {
        Keyed { v, keys: None, around: Around::STAY, min: f32::MIN, max: f32::MAX, def: v, discrete: false }
    }
    fn fix(&self, v: f32) -> f32 {
        if v.is_finite() { v.clamp(self.min, self.max) } else { self.def }
    }
    pub fn animated(&self) -> bool {
        self.keys.is_some()
    }
    pub fn at(&self, t: Time) -> f32 {
        match &self.keys {
            None => self.v,
            Some(k) => self.fix(eval_around(k, self.around, t, self.discrete)[0]),
        }
    }
}

#[derive(Clone)]
struct Slot {
    k: Keyed,
    /// Frequencies and Q glide logarithmically.
    log: bool,
    /// Remaining offset of an edit glide, in the glide domain.
    off: f32,
    cur: f32,
}
impl Slot {
    fn to(&self, v: f32) -> f32 {
        if self.log { v.max(1e-6).ln() } else { v }
    }
    fn from(&self, v: f32) -> f32 {
        if self.log { v.exp() } else { v }
    }
    fn eval(&mut self, t: Time) {
        let v = self.k.at(t);
        self.cur = if self.off == 0.0 { v } else { self.k.fix(self.from(self.to(v) + self.off)) };
    }
    /// Glide offsets below this are inaudible for any parameter range in use.
    fn eps(&self) -> f32 {
        if self.log { 1e-4 } else { (self.k.max - self.k.min).abs().clamp(1e-3, 100.0) * 1e-5 }
    }
}
/// All parameters of one schema instance.
#[derive(Clone)]
pub struct LiveSet {
    schema: &'static ParamSchema,
    slots: Vec<Slot>,
    /// Indices that are animated or still gliding.
    moving: Vec<u16>,
    decay: f32,
}
impl LiveSet {
    pub fn new(schema: &'static ParamSchema, p: &ParamSet, rate: f64) -> LiveSet {
        let slots: Vec<Slot> = schema
            .defs
            .iter()
            .map(|d| {
                let k = Keyed::new(d, p);
                let log = !k.discrete
                    && d.min > 0.0
                    && (d.unit == "Hz" || d.unit == "ms" || d.unit == "s" || d.id.ends_with("_q") || d.id == "q");
                let cur = k.at(Time::ZERO);
                Slot { k, log, off: 0.0, cur }
            })
            .collect();
        let mut l = LiveSet { schema, moving: Vec::with_capacity(slots.len()), slots, decay: (-(Q as f64) / (0.012 * rate)).exp() as f32 };
        l.scan();
        l
    }
    pub fn schema(&self) -> &'static ParamSchema {
        self.schema
    }
    fn scan(&mut self) {
        self.moving.clear();
        for (i, s) in self.slots.iter().enumerate() {
            if s.k.animated() || s.off != 0.0 {
                self.moving.push(i as u16);
            }
        }
    }
    /// Adopts edited values. Continuous parameters glide from what was audible at `now`.
    pub fn set(&mut self, p: &ParamSet, now: Time) {
        for (s, d) in self.slots.iter_mut().zip(self.schema.defs) {
            let k = Keyed::new(d, p);
            if k == s.k {
                continue;
            }
            let old = s.cur;
            s.k = k;
            s.off = 0.0;
            if !s.k.discrete {
                let off = s.to(old) - s.to(s.k.at(now));
                if off.abs() > s.eps() {
                    s.off = off;
                }
            }
            s.eval(now);
        }
        self.scan();
    }
    /// Jumps to the values at `t`, dropping glides (seek).
    pub fn reset(&mut self, t: Time) {
        for s in &mut self.slots {
            s.off = 0.0;
            s.eval(t);
        }
        self.scan();
    }
    /// Advances to the values at `t` (one quantum further). True when anything may have changed.
    pub fn tick(&mut self, t: Time) -> bool {
        if self.moving.is_empty() {
            return false;
        }
        let (slots, decay) = (&mut self.slots, self.decay);
        self.moving.retain(|i| {
            let s = &mut slots[*i as usize];
            if s.off != 0.0 {
                s.off *= decay;
                if s.off.abs() <= s.eps() {
                    s.off = 0.0;
                }
            }
            s.eval(t);
            s.off != 0.0 || s.k.animated()
        });
        true
    }
    pub fn moving(&self) -> bool {
        !self.moving.is_empty()
    }
    /// A value that whoever owns the set gives at once (an effect made of others that steers one of them as it goes).
    pub fn put(&mut self, i: usize, v: f32) {
        let s = &mut self.slots[i];
        (s.off, s.cur) = (0.0, v)
    }
    #[inline]
    pub fn f(&self, i: usize) -> f32 {
        self.slots[i].cur
    }
    #[inline]
    pub fn on(&self, i: usize) -> bool {
        self.slots[i].cur > 0.5
    }
    #[inline]
    pub fn i(&self, i: usize) -> i32 {
        self.slots[i].cur.round() as i32
    }
    pub fn index(&self, id: &str) -> Option<usize> {
        self.schema.find(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_model::{Interp, schemas};
    /// What repeats outside of its keyframes is heard there as well, and a change of it alone is a change.
    #[test]
    fn repeats_are_followed() {
        let s = schemas::track_audio();
        let mut p = ParamSet::default();
        p.set_keys(s, "volume", vec![Keyframe::new(Time::ZERO, -20.0), Keyframe::new(Time::SECOND, 0.0)]).unwrap();
        let stay = Keyed::new(&s.defs[schemas::ta::VOLUME], &p);
        p.set_around(s, "volume", Around { before: pn_model::Again::Stay, after: pn_model::Again::PingPong }).unwrap();
        let k = Keyed::new(&s.defs[schemas::ta::VOLUME], &p);
        let at = |t: f64| k.at(Time::from_secs(t));
        assert!(k != stay && (at(1.25) + 5.0).abs() < 1e-4 && (at(2.25) + 15.0).abs() < 1e-4 && stay.at(Time::SECOND * 2) == 0.0);
        let mut l = LiveSet::new(s, &p, 48000.0);
        l.reset(Time::from_secs(1.25));
        assert!((l.f(schemas::ta::VOLUME) + 5.0).abs() < 1e-4);
    }
    #[test]
    fn glides_on_edit_and_follows_automation() {
        let s = schemas::track_audio();
        let mut p = ParamSet::default();
        let mut l = LiveSet::new(s, &p, 48000.0);
        assert_eq!(l.f(schemas::ta::VOLUME), 0.0);
        assert!(!l.moving());
        p.set_f(s, "volume", -12.0).unwrap();
        l.set(&p, Time::ZERO);
        assert!(l.f(schemas::ta::VOLUME).abs() < 1e-3, "value is continuous at the edit");
        let (mut prev, mut n) = (0.0f32, 0);
        while l.tick(Time::ZERO) {
            let v = l.f(schemas::ta::VOLUME);
            assert!(v <= prev && prev - v < 1.6, "{prev} -> {v}");
            prev = v;
            n += 1;
            assert!(n < 300);
        }
        assert_eq!(l.f(schemas::ta::VOLUME), -12.0);
        p.set_keys(
            s,
            "volume",
            vec![
                Keyframe::new(Time::ZERO, -20.0),
                Keyframe::new(Time::SECOND, 0.0),
                Keyframe::new(Time::SECOND * 2, -6.0).with(Interp::Hold),
            ],
        )
        .unwrap();
        let mut l = LiveSet::new(s, &p, 48000.0);
        l.reset(Time(Time::SECOND.0 / 2));
        assert!((l.f(schemas::ta::VOLUME) + 10.0).abs() < 1e-4);
        l.tick(Time::SECOND * 2);
        assert_eq!(l.f(schemas::ta::VOLUME), -6.0);
        // discrete params switch at once
        let mut q = ParamSet::default();
        q.set_f(s, "eq_on", 1.0).unwrap();
        let mut l = LiveSet::new(s, &ParamSet::default(), 48000.0);
        l.set(&q, Time::ZERO);
        assert!(l.on(schemas::ta::EQ_ON) && !l.moving());
    }
}
