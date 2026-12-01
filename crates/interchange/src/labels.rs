//! Label colors ↔ the color vocabularies of other formats. Every pair is one row, so each direction is the inverse of the other where a format
//! has a name of its own for the color; other names map to the nearest label.
use pn_model::LabelColor::{self, *};

struct Row {
    label: LabelColor,
    id: &'static str,
    rgb: [u8; 3],
    /// Label name in Premiere (`label2` of xmeml); sixteen against sixteen, matched by hue.
    premiere: &'static str,
    /// Nearest OTIO marker color.
    otio: &'static str,
    /// Nearest Resolve marker color.
    resolve: &'static str,
}
const fn row(label: LabelColor, id: &'static str, rgb: u32, premiere: &'static str, otio: &'static str, resolve: &'static str) -> Row {
    Row { label, id, rgb: [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8], premiere, otio, resolve }
}
const ROWS: [Row; 16] = [
    row(Orange, "orange", 0xEB883B, "Mango", "ORANGE", "Red"),
    row(Apricot, "apricot", 0xECB073, "Rose", "ORANGE", "Sand"),
    row(Yellow, "yellow", 0xEBD14D, "Yellow", "YELLOW", "Yellow"),
    row(Lime, "lime", 0xB5DC5D, "Caribbean", "YELLOW", "Lemon"),
    row(Olive, "olive", 0x888C40, "Forest", "GREEN", "Mint"),
    row(Green, "green", 0x53AF65, "Green", "GREEN", "Green"),
    row(Teal, "teal", 0x42B2AE, "Teal", "CYAN", "Cyan"),
    row(Navy, "navy", 0x466FBD, "Cerulean", "BLUE", "Sky"),
    row(Blue, "blue", 0x50A2E3, "Blue", "BLUE", "Blue"),
    row(Purple, "purple", 0x8E5EC7, "Purple", "PURPLE", "Purple"),
    row(Violet, "violet", 0xAC9EEB, "Violet", "PURPLE", "Lavender"),
    row(Pink, "pink", 0xEF93BC, "Magenta", "PINK", "Pink"),
    row(Tan, "tan", 0xB19367, "Tan", "ORANGE", "Cream"),
    row(Beige, "beige", 0xDDD0B0, "Lavender", "WHITE", "Rose"),
    row(Brown, "brown", 0xAB7145, "Brown", "RED", "Cocoa"),
    row(Chocolate, "chocolate", 0x886154, "Iris", "BLACK", "Fuchsia"),
];
fn find(l: LabelColor) -> Option<&'static Row> {
    ROWS.iter().find(|r| r.label == l)
}

pub(crate) fn id(l: LabelColor) -> &'static str {
    find(l).map_or("none", |r| r.id)
}
pub(crate) fn rgb(l: LabelColor) -> Option<[u8; 3]> {
    find(l).map(|r| r.rgb)
}
pub(crate) fn premiere(l: LabelColor) -> Option<&'static str> {
    find(l).map(|r| r.premiere)
}
pub(crate) fn otio(l: LabelColor) -> Option<&'static str> {
    find(l).map(|r| r.otio)
}
pub(crate) fn resolve(l: LabelColor) -> Option<&'static str> {
    find(l).map(|r| r.resolve)
}
/// Any known color name: our ids first, then the names of other applications; "" and "none" are no color.
pub(crate) fn from_name(name: &str) -> Option<LabelColor> {
    let n = name.trim().to_ascii_lowercase();
    if n.is_empty() || n == "none" {
        return Some(None);
    }
    let by = |f: fn(&Row) -> &'static str| ROWS.iter().find(|r| f(r).eq_ignore_ascii_case(&n)).map(|r| r.label);
    let other = match n.as_str() {
        "red" | "maroon" => Some(Orange),
        "cyan" | "aqua" | "turquoise" => Some(Teal),
        "magenta" | "fuchsia" => Some(Pink),
        "white" => Some(Beige),
        "black" | "grey" | "gray" => Some(Chocolate),
        "gold" => Some(Apricot),
        _ => Option::None,
    };
    by(|r| r.id).or_else(|| by(|r| r.resolve)).or_else(|| by(|r| r.premiere)).or(other)
}
pub(crate) fn from_premiere(name: &str) -> Option<LabelColor> {
    ROWS.iter().find(|r| r.premiere.eq_ignore_ascii_case(name.trim())).map(|r| r.label).or_else(|| from_name(name))
}
pub(crate) fn from_resolve(name: &str) -> Option<LabelColor> {
    ROWS.iter().find(|r| r.resolve.eq_ignore_ascii_case(name.trim())).map(|r| r.label).or_else(|| from_name(name))
}
/// OTIO names are coarser than labels: the label of the same name.
pub(crate) fn from_otio(name: &str) -> Option<LabelColor> {
    from_name(name)
}
pub(crate) fn nearest(rgb: [u8; 3]) -> LabelColor {
    let dist = |r: &Row| r.rgb.iter().zip(rgb).map(|(a, b)| (*a as i32 - b as i32).pow(2)).sum::<i32>();
    ROWS.iter().min_by_key(|r| dist(r)).map_or(None, |r| r.label)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inverses() {
        for r in &ROWS {
            assert_eq!(from_name(r.id), Some(r.label));
            assert_eq!(from_premiere(r.premiere), Some(r.label));
            assert_eq!(from_resolve(r.resolve), Some(r.label));
            assert_eq!(nearest(r.rgb), r.label);
            assert_eq!(serde_json::to_value(r.label).unwrap(), r.id);
        }
        assert_eq!(from_otio("RED"), Some(Orange));
        assert_eq!((from_name(""), from_name("nonsense")), (Some(None), Option::None));
        assert_eq!(id(None), "none");
    }
}
