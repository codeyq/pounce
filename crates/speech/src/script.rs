//! A recogniser that has read the answers: for tests and demonstrations.
use crate::Language;
use crate::recognise::{Access, Ctl, Heard, Recogniser, Request, State};
use pn_base::*;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

pub struct Script {
    state: State,
    said: BTreeMap<String, Vec<Heard>>,
    asked: Mutex<Vec<(f64, f64)>>,
    /// What is wrong with the file it was read from.
    broken: Option<String>,
}
impl Script {
    pub fn new(language: &str, said: Vec<Heard>) -> Script {
        let mut s = Script { state: State::Ready, said: BTreeMap::new(), asked: Mutex::default(), broken: None };
        s.add(language, said);
        s
    }
    /// As a recogniser that cannot listen.
    pub fn with_state(mut self, s: State) -> Script {
        self.state = s;
        self
    }
    pub fn add(&mut self, language: &str, said: Vec<Heard>) {
        self.said.insert(language.into(), said);
    }
    /// `{"en": [[start, end, "word", confidence], …], "state": "ready"}`.
    pub fn read(path: &Path) -> Script {
        let parse = || -> Result<Script> {
            let v: serde_json::Value = serde_json::from_slice(&pn_base::bounded::read(path, pn_base::bounded::DOCUMENT).with_context(|| path.display().to_string())?)?;
            let mut s = Script::new("", vec![]);
            s.said.clear();
            for (k, v) in v.as_object().context("an object of languages")? {
                if k == "state" {
                    s.state = serde_json::from_value(v.clone())?;
                    continue;
                }
                let list: Vec<(f64, f64, String, f32)> = serde_json::from_value(v.clone()).with_context(|| format!("words of '{k}'"))?;
                let l = Language::find(k).with_context(|| format!("language '{k}'"))?;
                s.add(&l.id, list.into_iter().map(|(start, end, text, confidence)| Heard { start, end, text, confidence }).collect())
            }
            Ok(s)
        };
        parse().unwrap_or_else(|e| Script { broken: Some(format!("{}: {e:#}", path.display())), ..Script::new("", vec![]) })
    }
    /// Seconds of every stretch that it was asked about.
    pub fn asked(&self) -> Vec<(f64, f64)> {
        self.asked.lock().map(|a| a.clone()).unwrap_or_default()
    }
}
impl Recogniser for Script {
    fn name(&self) -> String {
        let all: Vec<u8> = self.said.iter().flat_map(|(k, v)| format!("{k}{v:?}").into_bytes()).collect();
        format!("script-{:016x}", hash64(&all, 1))
    }
    fn state(&self, l: &Language) -> State {
        match self.state {
            State::Ready if self.broken.is_some() => State::Unavailable,
            State::Ready if !self.said.contains_key(&l.id) => State::NotInstalled,
            s => s,
        }
    }
    fn languages(&self) -> Vec<Language> {
        self.said.keys().filter_map(|k| Language::find(k)).collect()
    }
    fn recognise(&self, r: &Request, ctl: &Ctl) -> Result<Vec<Heard>> {
        ctl.check()?;
        if let Some(b) = &self.broken {
            bail!("{b}")
        }
        let (a, b) = (r.start, r.start + r.samples.len() as f64 / r.rate as f64);
        if let Ok(mut v) = self.asked.lock() {
            v.push((a, b))
        }
        let inside = |h: &&Heard| (a..b).contains(&((h.start + h.end) / 2.0));
        Ok(self.said.get(&r.language.id).into_iter().flatten().filter(inside).cloned().collect())
    }
    fn access(&self) -> Access {
        match self.state {
            State::NotAsked => Access::NotAsked,
            State::Refused => Access::Refused,
            State::Restricted => Access::Restricted,
            _ => Access::Allowed,
        }
    }
}
/// Something like a voice at the given times: harmonics of 140 Hz with formants and syllables, over a little noise.
pub fn voice(seconds: f64, said: &[(f64, f64)], rate: u32) -> Vec<f32> {
    let mut rng = pn_audio::dsp::math::Rng(7);
    (0..(seconds * rate as f64) as usize)
        .map(|i| {
            let t = i as f64 / rate as f64;
            let noise = rng.bipolar() as f64 * 0.0004;
            let Some((a, b)) = said.iter().find(|s| t >= s.0 && t < s.1) else { return noise as f32 };
            let edge = ((t - a) / 0.015).min((b - t) / 0.015).clamp(0.0, 1.0);
            let f0 = 140.0 + 12.0 * (t * 3.1).sin();
            let v: f64 = (1..24)
                .map(|k| {
                    let f = f0 * k as f64;
                    let shape: f64 = [(600.0, 130.0), (1250.0, 160.0), (2500.0, 220.0)]
                        .iter()
                        .map(|(c, w): &(f64, f64)| (-((f - c) / w).powi(2)).exp())
                        .sum();
                    (shape + 0.05) / (1.0 + 0.1 * k as f64) * (std::f64::consts::TAU * f * t).sin()
                })
                .sum();
            (v * 0.12 * edge * (0.65 + 0.35 * (t * 4.5 * std::f64::consts::TAU).sin()) + noise) as f32
        })
        .collect()
}
