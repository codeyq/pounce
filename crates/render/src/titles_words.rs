//! Captions whose words light up while they are said (`word_anim`). What each letter does follows from the words and their times alone, so any
//! frame can be drawn by itself.
use super::layout::TextLayout;
use super::{Placed, Style};
use crate::*;
use pn_model::CaptionWord;
use pn_model::transcript::{caption_spans, caption_word_at};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The word that is said has another colour.
    Highlight,
    /// Colour runs through the text as it is said.
    Karaoke,
    /// A field behind the word.
    Field,
    /// The word is larger and has another colour.
    Pop,
    /// Words appear when they are said.
    Build,
}
impl Mode {
    pub fn from_index(i: i32) -> Option<Mode> {
        [Mode::Highlight, Mode::Karaoke, Mode::Field, Mode::Pop, Mode::Build].get(usize::try_from(i - 1).ok()?).copied()
    }
}
/// Lit between two words that follow each other closely.
const BRIDGE: Time = Time(FLICKS * 3 / 10);
/// Seconds in which a word grows or appears.
const RISE: f32 = 0.09;
const GROWTH: f32 = 0.1;

/// The word that is lit at a local time.
pub fn lit(words: &[CaptionWord], t: Time) -> Option<usize> {
    let (i, said) = caption_word_at(words, t)?;
    let bridged = || words.get(i + 1).is_some_and(|n| n.t - (words[i].t + words[i].dur) <= BRIDGE);
    (said || bridged()).then_some(i)
}
/// What a letter does.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Look {
    pub alpha: f32,
    pub scale: f32,
    /// How much of it is lit: 0, 1, or with `edge` up to a place.
    pub lit: f32,
    pub edge: Option<f32>,
    /// Middle of its word in the layout.
    pub pivot: f32,
}
pub(super) struct Words {
    pub mode: Mode,
    pub color: [f32; 4],
    /// Word of each character of the layout (punctuation: of the word in front of it), and whether it is a letter of it.
    owner: Vec<u32>,
    inside: Vec<bool>,
    /// Places of words: word, line, left, right.
    place: Vec<(u32, u32, f32, f32)>,
    /// Words that have begun, and how long the last of them has been going on.
    begun: u32,
    since: f32,
    /// 0..1 through the last one.
    through: f32,
    lit: Option<u32>,
}
fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}
impl Words {
    pub fn new(st: &Style, lay: &TextLayout, words: &[CaptionWord], t: Time) -> Option<Words> {
        let mode = st.word_anim?;
        if words.is_empty() {
            return None;
        }
        let spans = caption_spans(&st.spec.text, words);
        // punctuation goes with the word in front of it
        let owner: Vec<u32> =
            lay.chars.iter().map(|c| spans.partition_point(|s| s.start <= c.src[0] as usize).saturating_sub(1) as u32).collect();
        let inside: Vec<bool> = lay.chars.iter().zip(&owner).map(|(c, w)| spans[*w as usize].contains(&(c.src[0] as usize))).collect();
        let mut place: Vec<(u32, u32, f32, f32)> = vec![];
        for ((c, w), _) in lay.chars.iter().zip(&owner).zip(&inside).filter(|x| *x.1) {
            match place.iter_mut().rev().find(|p| p.0 == *w && p.1 == c.line) {
                Some(p) => (p.2, p.3) = (p.2.min(c.x0), p.3.max(c.x1)),
                None => place.push((*w, c.line, c.x0, c.x1)),
            }
        }
        let begun = words.partition_point(|w| w.t <= t);
        let (since, through) = begun.checked_sub(1).map_or((0.0, 0.0), |i| {
            let w = &words[i];
            let d = (t - w.t).secs() as f32;
            (d, (d / (w.dur.secs() as f32).max(1e-3)).clamp(0.0, 1.0))
        });
        Some(Words {
            mode,
            color: st.word_color,
            owner,
            inside,
            place,
            begun: begun as u32,
            since,
            through,
            lit: lit(words, t).map(|i| i as u32),
        })
    }
    /// Identifies what is shown, for modes that stand still while a word lasts.
    pub fn still(&self) -> Option<u64> {
        matches!(self.mode, Mode::Highlight | Mode::Field)
            .then(|| hash64(bytemuck::cast_slice(&self.color), self.mode as u64 + 1 + 8 * self.lit.map_or(0, |i| i as u64 + 1)))
    }
    fn at(&self, word: u32, line: u32) -> Option<(f32, f32)> {
        self.place.iter().find(|p| p.0 == word && p.1 == line).map(|p| (p.2, p.3))
    }
    pub fn look(&self, ch: usize, line: u32, rtl: bool) -> Look {
        let w = self.owner.get(ch).copied().unwrap_or(0);
        let (x0, x1) = self.at(w, line).unwrap_or((0.0, 0.0));
        let mut l = Look { alpha: 1.0, scale: 1.0, lit: 0.0, edge: None, pivot: (x0 + x1) * 0.5 };
        let now = self.begun.checked_sub(1);
        let inside = self.inside.get(ch) == Some(&true);
        match self.mode {
            Mode::Highlight => l.lit = (inside && self.lit == Some(w)) as u32 as f32,
            Mode::Field => {}
            Mode::Karaoke => match now {
                Some(n) if w < n || w == n && self.through >= 1.0 => l.lit = 1.0,
                Some(n) if w == n && inside => {
                    l.lit = 1.0;
                    l.edge = Some(if rtl { lerp(x1, x0, self.through) } else { lerp(x0, x1, self.through) })
                }
                _ => {}
            },
            Mode::Pop if !inside => {}
            Mode::Pop => {
                l.lit = (self.lit == Some(w)) as u32 as f32;
                let grown = match now {
                    Some(n) if w == n && self.lit == Some(w) => smooth(self.since / RISE),
                    // the one before it goes back
                    Some(n) if w + 1 == n => 1.0 - smooth(self.since / RISE),
                    _ => 0.0,
                };
                l.scale = 1.0 + GROWTH * grown
            }
            Mode::Build => {
                l.alpha = match now {
                    Some(n) if w < n => 1.0,
                    Some(n) if w == n => smooth(self.since / RISE),
                    _ => 0.0,
                }
            }
        }
        l
    }
    /// The field behind the word, in frame pixels with its radius.
    pub fn field(&self, lay: &TextLayout, pl: &Placed) -> Option<([f32; 4], f32)> {
        let w = self.lit.filter(|_| self.mode == Mode::Field)?;
        let p = self.place.iter().find(|p| p.0 == w)?;
        let ln = &lay.lines[p.1 as usize];
        let em = ln.size * pl.kk;
        let pad = 0.2 * em;
        let mid = pl.middle(lay, ln);
        let (a, b) = (pl.along(lay, p.2) - pad, pl.along(lay, p.3) + pad);
        Some((if lay.vertical { [mid - 0.66 * em, a, mid + 0.66 * em, b] } else { [a, mid - 0.66 * em, b, mid + 0.66 * em] }, 0.18 * em))
    }
}
