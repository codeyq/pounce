//! What a camera may have recorded in: the spaces that are offered first where a file does not say it for sure.
use crate::*;

/// Cameras of DJI by a part of their name (letters and digits), and what of DJI's they record in  1.3 and the table of cameras). The first
/// row that fits; the last one is for all the others. (A Pocket 4P says that it is a Pocket 4, and D-Log M is what most cameras of DJI have.)
const DJI: &[(&[&str], &[&str])] = &[
    (&["pocket4", "pp04"], &["dlog-dgamut", "dlog2", "dlogm"]),
    (&["mavicair"], &["dlog-dgamut", "dlogm", "hlg"]),
    (&["mini", "air", "pocket3", "action", "neo", "flip", "avata", "nano", "osmo360", "fc8482"], &["dlogm", "hlg"]),
    (&["inspire", "ronin", "zenmuse"], &["dlog-dgamut", "hlg"]),
    (&[""], &["dlogm", "dlog-dgamut", "hlg"]),
];
/// Names of cameras that stand for their maker.
const MAKERS: &[(&str, &str)] = &[("lumix", "Panasonic"), ("iphone", "Apple"), ("ipad", "Apple"), ("osmo", "DJI"), ("ilce", "Sony"), ("galaxy", "Samsung")];

/// The spaces that a recording of a camera is likely to be in: first what it was taken for (`found`), then the curves of the maker, then what every camera has.
pub fn likely(make: &str, model: &str, found: &str) -> Vec<&'static SpaceDef> {
    let name = format!("{make} {model}").to_lowercase();
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).collect();
    let letters: String = words.concat();
    let maker = |v: &str| !v.is_empty() && (words.contains(&v.to_lowercase().as_str()) || MAKERS.iter().any(|m| m.1 == v && words.iter().any(|w| w.starts_with(m.0))));
    let mut ids: Vec<&str> = vec![];
    if maker("DJI") {
        ids.extend(DJI.iter().find(|r| r.0.iter().any(|n| letters.contains(n))).map_or(&[][..], |r| r.1))
    } else {
        ids.extend(SPACES.iter().filter(|d| d.cat == Category::Camera && maker(d.vendor)).map(|d| d.id));
        ids.push("hlg");
    }
    ids.push("rec709");
    let mut v: Vec<&'static SpaceDef> = vec![];
    for d in input_space(found).into_iter().chain(ids.iter().filter_map(|i| find_space(i))) {
        if v.iter().all(|x| x.id != d.id) {
            v.push(d)
        }
    }
    v
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_a_camera_may_have_recorded_in() {
        let of = |make: &str, model: &str, found: &str| likely(make, model, found).iter().map(|d| d.id).collect::<Vec<_>>();
        let pocket = ["dlog-dgamut", "dlog2", "dlogm", "rec709"];
        for name in ["OsmoPocket4", "Osmo Pocket 4", "DJI OsmoPocket4P", "PP-041", "osmo_pocket_4"] {
            assert_eq!(of("DJI", name, "dlog-dgamut"), pocket, "{name}");
        }
        assert_eq!(of("", "DJI Osmo Pocket 4", "dlog-dgamut"), pocket);
        assert_eq!(of("", "OsmoPocket4", ""), pocket);
        // what it was taken for comes first, and once
        assert_eq!(of("DJI", "OsmoPocket4", "rec709"), ["rec709", "dlog-dgamut", "dlog2", "dlogm"]);
        assert_eq!(of("DJI", "OsmoPocket4", "dlog2"), ["dlog2", "dlog-dgamut", "dlogm", "rec709"]);
        assert_eq!(of("DJI", "OsmoPocket4", "hlg"), ["hlg", "dlog-dgamut", "dlog2", "dlogm", "rec709"]);
        assert_eq!(of("DJI", "Mini 4 Pro", "dlogm"), ["dlogm", "hlg", "rec709"]);
        assert_eq!(of("DJI", "FC8482", "rec709"), ["rec709", "dlogm", "hlg"]);
        assert_eq!(of("DJI", "Mavic Air 2", "rec709"), ["rec709", "dlog-dgamut", "dlogm", "hlg"]);
        assert_eq!(of("DJI", "Something", "rec709"), ["rec709", "dlogm", "dlog-dgamut", "hlg"]);
        assert_eq!(of("NIKON CORPORATION", "NIKON Z f", "rec709"), ["rec709", "nlog", "hlg"]);
        assert_eq!(of("SONY", "ILCE-7RM5", "slog3-sgamut3cine"), ["slog3-sgamut3cine", "slog3-sgamut3", "slog2-sgamut", "hlg", "rec709"]);
        assert_eq!(of("", "iPhone 17 Pro", "applelog"), ["applelog", "applelog2", "hlg", "rec709"]);
        // (a word, not a part of one: an Alfred is no RED; a monitor's "Display P3" of Apple is no camera's)
        assert_eq!(of("Alfred", "Redmond", "rec709"), ["rec709", "hlg"]);
        assert_eq!(of("", "", ""), ["hlg", "rec709"]);
        // a curve without a formula that it was taken for is there too
        assert_eq!(of("vivo", "X300", "vivolog"), ["vivolog", "hlg", "rec709"]);
        // every space is one that can be chosen as an input
        for (m, d) in DJI.iter().flat_map(|r| r.1.iter().map(move |d| (r.0, d))) {
            assert!(input_space(d).is_some(), "{m:?}: {d}");
        }
    }
}
