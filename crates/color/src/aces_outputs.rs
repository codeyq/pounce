//! Outputs of ACES 2.0 by name (cm-aces): a display space, its peak and the gamut that colours stay in. The names are Pounce's own; every other peak and
//! limit is an output too, and has none.

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Output {
    pub id: &'static str,
    pub space: &'static str,
    pub peak: f32,
    /// As `color.gamut_limit`.
    pub limit: &'static str,
}
const fn o(id: &'static str, space: &'static str, peak: f32, limit: &'static str) -> Output {
    Output { id, space, peak, limit }
}
pub const OUTPUTS: &[Output] = &[
    o("rec709", "rec709", 100.0, ""),
    o("rec709-g22", "rec709-g22", 100.0, ""),
    o("srgb", "srgb", 100.0, ""),
    o("display-p3", "display-p3", 100.0, ""),
    o("display-p3-rec709", "display-p3", 100.0, "rec709"),
    o("p3d65-g26", "p3d65-g26", 100.0, ""),
    o("p3d65-g26-rec709", "p3d65-g26", 100.0, "rec709"),
    o("pq-500-p3", "pq", 500.0, "p3"),
    o("pq-1000-p3", "pq", 1000.0, "p3"),
    o("pq-2000-p3", "pq", 2000.0, "p3"),
    o("pq-4000-p3", "pq", 4000.0, "p3"),
    o("pq-500", "pq", 500.0, ""),
    o("pq-1000", "pq", 1000.0, ""),
    o("pq-2000", "pq", 2000.0, ""),
    o("pq-4000", "pq", 4000.0, ""),
    o("hlg-1000-p3", "hlg", 1000.0, "p3"),
    o("hlg-1000", "hlg", 1000.0, ""),
    o("p3d65-pq-500", "p3d65-pq", 500.0, ""),
    o("p3d65-pq-1000", "p3d65-pq", 1000.0, ""),
    o("p3d65-pq-2000", "p3d65-pq", 2000.0, ""),
    o("p3d65-pq-4000", "p3d65-pq", 4000.0, ""),
];
impl Output {
    /// For people: "Rec.2100 PQ · 1000 nits · P3".
    pub fn name(&self) -> String {
        let space = crate::find_space(self.space).map_or(self.space, |s| s.name);
        let limit = match self.limit {
            "p3" => " · P3",
            "rec709" => " · Rec.709",
            _ => "",
        };
        format!("{space} · {:.0} nits{limit}", self.peak)
    }
}
/// The output that a setting is.
pub fn output_of(space: &str, peak: f32, limit: &str) -> Option<&'static Output> {
    let hdr = crate::find_space(space).is_some_and(|s| crate::is_hdr(s.space));
    OUTPUTS.iter().find(|x| x.space == space && x.limit == limit && (!hdr || x.peak == peak))
}
pub fn output(id: &str) -> Option<&'static Output> {
    OUTPUTS.iter().find(|x| x.id == id)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_output_is_one() {
        for x in OUTPUTS {
            assert!(crate::find_space(x.space).is_some_and(|d| d.id == x.space), "{x:?}");
            assert_eq!((output(x.id), output_of(x.space, x.peak, x.limit)), (Some(x), Some(x)));
            let said: f32 = x.id.split('-').find_map(|p| p.parse().ok()).unwrap_or(100.0);
            assert_eq!(said, x.peak, "{x:?}");
        }
        assert_eq!(output("pq-1000-p3").unwrap().name(), "Rec.2100 PQ · 1000 nits · P3");
        assert!(output_of("pq", 777.0, "").is_none() && output("x").is_none());
    }
}
