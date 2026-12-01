//! Rich text: characters of a title that look different (`Clip::runs`), by bytes of the text.
use pn_base::hash64;
use pn_model::TextRun;
use pn_model::rich;

/// A look over bytes of the source text. Looks are in order and do not overlap.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub src: [u32; 2],
    pub font: String,
    pub weight: Option<u16>,
    pub italic: Option<bool>,
    pub size: f32,
    pub color: Option<[f32; 4]>,
    pub stroke_color: Option<[f32; 4]>,
    pub highlight: Option<[f32; 4]>,
    pub tracking: Option<f32>,
    pub baseline: f32,
    pub features: String,
    pub underline: bool,
    pub strike: bool,
    pub emphasis: bool,
    pub combine: Option<bool>,
    /// Path of a picture in the place of the characters.
    pub image: String,
}
impl Run {
    /// Has a font, weight or size of its own.
    pub fn shapes(&self) -> bool {
        !self.font.is_empty() || self.weight.is_some() || self.italic.is_some() || self.size != 1.0 || !self.features.is_empty()
    }
}
/// The reading of some bytes of the source text.
#[derive(Clone, Debug, PartialEq)]
pub struct Ruby {
    pub src: [u32; 2],
    pub text: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Runs {
    pub looks: Vec<Run>,
    pub rubies: Vec<Ruby>,
}
impl Runs {
    /// The look of a character by its source byte: index and look.
    pub fn find(&self, src: u32) -> Option<(usize, &Run)> {
        let i = self.looks.partition_point(|r| r.src[1] <= src);
        self.looks.get(i).filter(|r| r.src[0] <= src).map(|r| (i, r))
    }
    /// What the layout depends on.
    pub fn shape_key(&self, mut h: u64) -> u64 {
        for r in &self.looks {
            h = hash64(r.font.as_bytes(), hash64(r.features.as_bytes(), h));
            let opt = |b: Option<bool>| b.map_or(2, |b| b as u32);
            let v = [
                r.src[0],
                r.src[1],
                r.weight.map_or(0, |w| w as u32),
                opt(r.italic),
                r.size.to_bits(),
                r.tracking.map_or(u32::MAX, f32::to_bits),
                r.baseline.to_bits(),
                r.emphasis as u32 + 2 * (r.underline || r.strike || r.highlight.is_some()) as u32,
                opt(r.combine),
            ];
            h = hash64(bytemuck::cast_slice(&v), h);
            if !r.image.is_empty() {
                h = hash64(&super::pictures::stamp(&r.image).to_le_bytes(), h)
            }
        }
        for r in &self.rubies {
            h = hash64(r.text.as_bytes(), hash64(bytemuck::cast_slice(&r.src), h))
        }
        h
    }
    pub fn colored(&self) -> bool {
        self.looks.iter().any(|r| r.color.is_some())
    }
    pub fn strokes_colored(&self) -> bool {
        self.looks.iter().any(|r| r.stroke_color.is_some())
    }
    /// Largest size factor of the characters of a line.
    pub fn line_factor(&self, text: &str, src: [u32; 2]) -> f32 {
        if self.looks.iter().all(|r| r.size == 1.0) || src[0] >= src[1] {
            return 1.0;
        }
        let mut most: f32 = 0.0;
        for (b, c) in text.char_indices() {
            if (b as u32) < src[0] || (b as u32) >= src[1] || c.is_whitespace() {
                continue;
            }
            most = most.max(self.find(b as u32).map_or(1.0, |r| r.1.size))
        }
        if most > 0.0 { most } else { 1.0 }
    }
}
/// Runs of characters as runs of bytes; what is empty or outside of the text is left out, later ones win where they overlap.
pub fn of(text: &str, runs: &[TextRun]) -> Runs {
    if runs.is_empty() {
        return Runs::default();
    }
    let at: Vec<u32> = text.char_indices().map(|c| c.0 as u32).chain([text.len() as u32]).collect();
    let byte = |c: u32| at[(c as usize).min(at.len() - 1)];
    let sound: Vec<TextRun> = runs.iter().filter(|r| r.from < r.to).cloned().collect();
    let mut out = Runs::default();
    for r in rich::normal(&sound, at.len() as u32 - 1) {
        let src = [byte(r.from), byte(r.to)];
        if !r.ruby.is_empty() {
            let text: String = r.ruby.chars().filter(|c| !c.is_control()).take(rich::LONGEST_RUBY).collect();
            out.rubies.push(Ruby { src, text });
            continue;
        }
        out.looks.push(Run {
            src,
            font: r.font,
            weight: r.weight.map(|w| w.clamp(100.0, 900.0) as u16),
            italic: r.italic,
            size: r.size.filter(|s| s.is_finite()).map_or(1.0, |s| s.clamp(0.05, 20.0)),
            color: r.color,
            stroke_color: r.stroke_color,
            highlight: r.highlight,
            tracking: r.tracking.filter(|t| t.is_finite()).map(|t| t.clamp(-500.0, 5000.0)),
            baseline: r.baseline.filter(|t| t.is_finite()).unwrap_or(0.0).clamp(-5.0, 5.0),
            features: r.features,
            underline: r.underline == Some(true),
            strike: r.strike == Some(true),
            emphasis: r.emphasis == Some(true),
            combine: r.combine,
            image: r.image.chars().take(rich::LONGEST_IMAGE).collect(),
        });
    }
    out
}
