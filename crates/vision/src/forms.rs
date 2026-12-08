//! What the numbers of a package are, for purposes whose networks are not all alike (ai-models): a network that changes the apparent age of a face, a voice
//! that speaks text, a voice that another one is turned into. Pounce has none of these of its own; a person gives them, and the package says how it is laid
//! out. Everything is looked at before it is taken: a form that does not add up is refused, with what is wrong.
use crate::nets::For;
use pn_base::*;
use serde::{Deserialize, Serialize};

/// How the numbers of a package are laid out, where its purpose allows more than one shape. Every number is a half float, little-endian.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Form {
    /// face_age: the side of the square, in pixels, in which a face is given to it, framed as aligned crops of faces are commonly made (FFHQ): eyes level,
    /// `side` / 4 between them, their middles at (3/8, 15/32) and (5/8, 15/32) of the square from its top left; the chin and the forehead are inside.
    #[serde(skip_serializing_if = "is_zero")]
    pub side: u32,
    /// face_age: channels before and after each step of 3 x 3, in its order, every step at the size of the square (beyond its border there is nothing). The first
    /// takes 4 (red, green, blue of the face as a display shows it, from 0 to 1: sRGB, IEC 61966-2-1; and the amount, from -1 younger to 1 older); the last
    /// gives 4 (what is added to red, green and blue as they were given, and one that is not used). Between steps nothing below 0 is kept. Numbers of a step:
    /// [out][in][3][3], then what is added to each channel out.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<[u32; 2]>,
    /// speech, voice: samples a second of what it says, or works on.
    #[serde(skip_serializing_if = "is_zero")]
    pub rate: u32,
    /// speech: the sounds it is made of, each by the letters that it says (small letters), and how many samples each has; the numbers are their samples,
    /// one after the other.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub units: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lengths: Vec<u32>,
    /// voice: bands of the spectrum, from 80 Hz to 8 kHz at even steps of pitch, whose levels it maps: the numbers are a matrix of bands x bands, then
    /// what is added to each band (both in natural logarithms of the energy).
    #[serde(skip_serializing_if = "is_zero")]
    pub bands: u32,
    /// voice: semitones by which the voice goes up (below 0: down).
    #[serde(skip_serializing_if = "is_nothing")]
    pub semitones: f32,
    /// speech, voice: whose voice it is: the name of a real person, or "" when it is nobody's (made, and not recorded of somebody). A package of a voice
    /// has to say it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub person: Option<String>,
    /// speech: the language that it speaks (BCP 47), e.g. "en".
    #[serde(skip_serializing_if = "String::is_empty")]
    pub language: String,
}
fn is_zero(n: &u32) -> bool {
    *n == 0
}
fn is_nothing(n: &f32) -> bool {
    *n == 0.0
}
/// Steps and channels of a network of faces, at most.
pub const MOST_STEPS: usize = 32;
pub const MOST_CHANNELS: u32 = 256;
/// Sides of a face, in pixels.
pub const SIDES: (u32, u32) = (16, 1024);
/// Samples a second.
pub const RATES: (u32, u32) = (8000, 192_000);
/// Bands of a voice.
pub const BANDS: (u32, u32) = (4, 128);
/// Semitones of a voice, either way.
pub const SEMITONES: f32 = 24.0;
impl Form {
    pub fn is_empty(&self) -> bool {
        *self == Form::default()
    }
    /// Bytes of numbers that a package of this form has, or what does not add up.
    pub fn bytes(&self, f: For) -> Result<usize> {
        let in_range = |v: u32, (a, b): (u32, u32)| v >= a && v <= b;
        let voice = || -> Result<()> {
            ensure!(in_range(self.rate, RATES), "form.rate: {} samples a second; a voice works at {} to {}", self.rate, RATES.0, RATES.1);
            ensure!(self.person.is_some(), "the package does not say whose voice it is: form.person names the real person whose voice it is, or is \"\" when it is nobody's");
            ensure!(self.person.as_ref().is_none_or(|p| p.len() <= 200 && !p.chars().any(char::is_control)), "form.person: a name, at most 200 letters");
            Ok(())
        };
        match f {
            For::FaceAge => {
                ensure!(in_range(self.side, SIDES), "form.side: a face of {} pixels; one of {} to {} is taken", self.side, SIDES.0, SIDES.1);
                let s = &self.steps;
                ensure!(!s.is_empty() && s.len() <= MOST_STEPS, "form.steps: {} steps; 1 to {MOST_STEPS} are taken", s.len());
                ensure!(s[0][0] == 4 && s[s.len() - 1][1] == 4, "form.steps: the first step takes 4 channels (red, green, blue, amount) and the last gives 4");
                ensure!(s.iter().flatten().all(|c| *c > 0 && c % 4 == 0 && *c <= MOST_CHANNELS), "form.steps: every number of channels is a multiple of 4, at most {MOST_CHANNELS}");
                ensure!(s.windows(2).all(|w| w[0][1] == w[1][0]), "form.steps: each step takes what the one before it gives");
                Ok(s.iter().map(|[i, o]| (*i as usize * *o as usize * 9 + *o as usize) * 2).sum())
            }
            For::Speech => {
                voice()?;
                ensure!(!self.units.is_empty() && self.units.len() == self.lengths.len(), "form.units and form.lengths: as many sounds as lengths, at least one");
                ensure!(self.units.iter().all(|u| !u.is_empty() && u.chars().count() <= 8 && u.chars().all(|c| !c.is_whitespace() && !c.is_uppercase())), "form.units: each sound is said by 1 to 8 small letters, without spaces");
                let mut seen = std::collections::BTreeSet::new();
                ensure!(self.units.iter().all(|u| seen.insert(u)), "form.units: a sound is there twice");
                ensure!(self.lengths.iter().all(|n| *n > 0 && *n <= self.rate * 4), "form.lengths: a sound has 1 sample to 4 seconds");
                Ok(self.lengths.iter().map(|n| *n as usize * 2).sum())
            }
            For::Voice => {
                voice()?;
                ensure!(in_range(self.bands, BANDS), "form.bands: {}; a voice maps {} to {} bands", self.bands, BANDS.0, BANDS.1);
                ensure!(self.semitones.is_finite() && self.semitones.abs() <= SEMITONES, "form.semitones: {} ; at most {SEMITONES} either way", self.semitones);
                let b = self.bands as usize;
                Ok((b * b + b) * 2)
            }
            For::Style => bail!("a style is a model of Core ML, which has no form"),
            For::FilmNoise | For::Detail => {
                ensure!(self.is_empty(), "a network for {} has no form of its own: all of them are alike", f.id());
                Ok(f.bytes())
            }
        }
    }
}
/// The numbers of a package as floats.
pub fn floats(numbers: &[u8]) -> Vec<f32> {
    numbers.as_chunks::<2>().0.iter().map(|b| half::f16::from_le_bytes(*b).to_f32()).collect()
}
/// The same the other way: what a package holds of these.
pub fn halves(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| half::f16::from_f32(*x).to_le_bytes()).collect()
}
