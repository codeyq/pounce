//! Commands whose results come from trained networks, and what of a clip they make: noted with the clip (`pn_model::by_ai`), whoever calls them.
use crate::*;

/// Tool, operation, an argument that has to have a value (none: ""), who does it, what of the clips it makes.
pub const NETWORKS: [(&str, &str, &str, &str, &str); 13] = [
    ("subtitle", "from_speech", "", "macOS (speech recognition)", "text"),
    ("subtitle", "translate", "provider=apple", "macOS (translation)", "text"),
    ("audio_process", "separate", "", "macOS (sound isolation)", "sound"),
    ("media_analyze", "reframe", "", "macOS (Vision)", "picture"),
    ("stabilize", "reframe", "", "macOS (Vision)", "picture"),
    ("mask", "object", "", "macOS (Vision)", "effects"),
    ("privacy", "apply", "", "macOS (Vision)", "effects"),
    ("assemble", "shots", "", "Pounce (automatic cut)", "cut"),
    ("assemble", "music", "", "Pounce (automatic cut)", "cut"),
    ("assemble", "montage", "", "Pounce (automatic cut)", "cut"),
    ("assemble", "rough_cut", "", "Pounce (automatic cut)", "cut"),
    ("assemble", "highlights", "", "Pounce (automatic cut)", "cut"),
    ("assemble", "apply", "", "Pounce (automatic cut)", "cut"),
];
pub(crate) fn of(tool: &str, a: &Args) -> Option<(&'static str, &'static str)> {
    let has = |w: &str| w.split_once('=').is_none_or(|(k, v)| a.str(k) == Some(v));
    NETWORKS.iter().find(|n| n.0 == tool && n.1 == a.op() && has(n.2)).map(|n| (n.3, n.4))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_of_them_are_there() {
        for (tool, op, _, _, what) in NETWORKS {
            let t = find(tool).unwrap_or_else(|| panic!("no tool {tool}"));
            assert!(t.ops.contains(&op) && pn_model::by_ai::KINDS.contains(&what), "{tool} {op}");
        }
    }
}
