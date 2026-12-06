//! Loudspeakers and layouts that have fixed IDs: ITU-R BS.2094-1.
use std::fmt;

/// A loudspeaker of the common definitions, by its number there: AC_000100xx.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Speaker(u8);

/// ITU-R BS.2094-1 4.1.1, Table 1, in its order from AC_00010001 on: speakerLabel (those of ITU-R BS.2051-3 Table 1), azimuth, elevation. The edges of the
/// screen stand at 25 degrees, as the table says for a screen of unknown size.
const SPEAKERS: [(&str, f64, f64); 40] = [
    ("M+030", 30.0, 0.0),
    ("M-030", -30.0, 0.0),
    ("M+000", 0.0, 0.0),
    ("LFE", 0.0, -30.0),
    ("M+110", 110.0, 0.0),
    ("M-110", -110.0, 0.0),
    ("M+022", 22.5, 0.0),
    ("M-022", -22.5, 0.0),
    ("M+180", 180.0, 0.0),
    ("M+090", 90.0, 0.0),
    ("M-090", -90.0, 0.0),
    ("T+000", 0.0, 90.0),
    ("U+030", 30.0, 30.0),
    ("U+000", 0.0, 30.0),
    ("U-030", -30.0, 30.0),
    ("U+110", 110.0, 30.0),
    ("U+180", 180.0, 30.0),
    ("U-110", -110.0, 30.0),
    ("U+090", 90.0, 30.0),
    ("U-090", -90.0, 30.0),
    ("B+000", 0.0, -30.0),
    ("B+045", 45.0, -30.0),
    ("B-045", -45.0, -30.0),
    ("M+060", 60.0, 0.0),
    ("M-060", -60.0, 0.0),
    ("M+135_Diff", 135.0, 0.0),
    ("M-135_Diff", -135.0, 0.0),
    ("M+135", 135.0, 0.0),
    ("M-135", -135.0, 0.0),
    ("U+135", 135.0, 30.0),
    ("U-135", -135.0, 30.0),
    ("LFE1", 45.0, -30.0),
    ("LFE2", -45.0, -30.0),
    ("U+045", 45.0, 30.0),
    ("U-045", -45.0, 30.0),
    ("M+SC", 25.0, 0.0),
    ("M-SC", -25.0, 0.0),
    ("M+045", 45.0, 0.0),
    ("M-045", -45.0, 0.0),
    ("UH+180", 180.0, 45.0),
];
/// ITU-R BS.2094-1 4.1.3, Table 2: AP_000100xx, a name, and the channels AC_000100xx in the order of the table. The name is the one of ITU-R BS.2051-3 (upper +
/// middle + lower loudspeakers) where that has the layout, else the usual one.
const LAYOUTS: [(u8, &str, &[u8]); 22] = [
    (0x01, "0+1+0", &[0x03]),
    (0x02, "0+2+0", &[0x01, 0x02]),
    (0x0a, "3.0", &[0x01, 0x02, 0x03]),
    (0x0b, "4.0", &[0x01, 0x02, 0x03, 0x09]),
    (0x0c, "5.0", &[0x01, 0x02, 0x03, 0x05, 0x06]),
    (0x03, "0+5+0", &[0x01, 0x02, 0x03, 0x04, 0x05, 0x06]),
    (0x0d, "6.1", &[0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x09]),
    (0x0e, "7.1 front", &[0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x26, 0x27]),
    (0x0f, "0+7+0", &[0x01, 0x02, 0x03, 0x04, 0x0a, 0x0b, 0x1c, 0x1d]),
    (0x04, "2+5+0", &[0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x0d, 0x0f]),
    (0x12, "5.1 screen", &[0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x24, 0x25]),
    (0x13, "5.1.2", &[0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x13, 0x14]),
    (0x14, "5.1.2 screen", &[0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x13, 0x14, 0x24, 0x25]),
    (0x16, "7.1.2", &[0x01, 0x02, 0x03, 0x04, 0x0a, 0x0b, 0x1c, 0x1d, 0x13, 0x14]),
    (0x05, "4+5+0", &[0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x0d, 0x0f, 0x10, 0x12]),
    (0x06, "4+5+1", &[0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x0d, 0x0f, 0x10, 0x12, 0x15]),
    (0x07, "3+7+0", &[0x03, 0x01, 0x02, 0x22, 0x23, 0x0a, 0x0b, 0x1c, 0x1d, 0x28, 0x20, 0x21]),
    (0x15, "5.1.4 screen", &[0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x0d, 0x0f, 0x10, 0x12, 0x24, 0x25]),
    (0x17, "4+7+0", &[0x01, 0x02, 0x03, 0x04, 0x0a, 0x0b, 0x1c, 0x1d, 0x22, 0x23, 0x1e, 0x1f]),
    (0x08, "4+9+0", &[0x01, 0x02, 0x03, 0x04, 0x0a, 0x0b, 0x1c, 0x1d, 0x22, 0x23, 0x1e, 0x1f, 0x24, 0x25]),
    (
        0x09,
        "9+10+3",
        &[
            0x18, 0x19, 0x03, 0x20, 0x1c, 0x1d, 0x01, 0x02, 0x09, 0x21, 0x0a, 0x0b, 0x22, 0x23, 0x0e, 0x0c, 0x1e, 0x1f, 0x13, 0x14, 0x11,
            0x15, 0x16, 0x17,
        ],
    ),
    (0x11, "9+9+0", &[0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x0a, 0x0b, 0x1a, 0x1b, 0x0d, 0x0f, 0x0e, 0x10, 0x12, 0x13, 0x14, 0x1e, 0x1f]),
];
/// Where loudspeakers stand when a room is a cube: ITU-R BS.2127-1 11.2, Table 12 (the largest of the layouts: X to the right, Y to the front, Z up).
const ROOM: [(&str, [f64; 3]); 22] = [
    ("M+060", [-1.0, 0.414214, 0.0]),
    ("M-060", [1.0, 0.414214, 0.0]),
    ("M+000", [0.0, 1.0, 0.0]),
    ("M+135", [-1.0, -1.0, 0.0]),
    ("M-135", [1.0, -1.0, 0.0]),
    ("M+030", [-1.0, 1.0, 0.0]),
    ("M-030", [1.0, 1.0, 0.0]),
    ("M+180", [0.0, -1.0, 0.0]),
    ("M+090", [-1.0, 0.0, 0.0]),
    ("M-090", [1.0, 0.0, 0.0]),
    ("U+045", [-1.0, 1.0, 1.0]),
    ("U-045", [1.0, 1.0, 1.0]),
    ("U+000", [0.0, 1.0, 1.0]),
    ("T+000", [0.0, 0.0, 1.0]),
    ("U+135", [-1.0, -1.0, 1.0]),
    ("U-135", [1.0, -1.0, 1.0]),
    ("U+090", [-1.0, 0.0, 1.0]),
    ("U-090", [1.0, 0.0, 1.0]),
    ("U+180", [0.0, -1.0, 1.0]),
    ("B+000", [0.0, 1.0, -1.0]),
    ("B+045", [-1.0, 1.0, -1.0]),
    ("B-045", [1.0, 1.0, -1.0]),
];
/// The same loudspeakers by the channel labels of ITU-R BS.2051-3, Tables 3 to 12, as beds of other makers name them. Labels that stand for two places there
/// (Ltf, Rtf) are not here: their position decides. Behind them the pair that ITU-R BS.2094-1 calls TopSideLeft and TopSideRight, and the names that ITU-R
/// BS.2127-1 8.2 takes for the two channels of low frequencies.
const CHANNELS: [(&str, &str); 23] = [
    ("L", "M+030"),
    ("R", "M-030"),
    ("C", "M+000"),
    ("Ls", "M+110"),
    ("Rs", "M-110"),
    ("Lss", "M+090"),
    ("Rss", "M-090"),
    ("Lrs", "M+135"),
    ("Rrs", "M-135"),
    ("Ltr", "U+110"),
    ("Rtr", "U-110"),
    ("Ltb", "U+135"),
    ("Rtb", "U-135"),
    ("Lsc", "M+SC"),
    ("Rsc", "M-SC"),
    ("LH", "U+045"),
    ("RH", "U-045"),
    ("CH", "UH+180"),
    ("Cbf", "B+000"),
    ("Lts", "U+090"),
    ("Rts", "U-090"),
    ("LFEL", "LFE1"),
    ("LFER", "LFE2"),
];
impl Speaker {
    /// Of AC_000100xx.
    pub(crate) fn of_id(n: u32) -> Option<Speaker> {
        (1..=SPEAKERS.len() as u32).contains(&n).then_some(Speaker(n as u8))
    }
    pub(crate) fn id(self) -> u8 {
        self.0
    }
    fn row(self) -> (&'static str, f64, f64) {
        SPEAKERS[self.0 as usize - 1]
    }
    pub fn all() -> impl Iterator<Item = Speaker> {
        (1..=SPEAKERS.len() as u8).map(Speaker)
    }
    /// "M+030", "U-110", "LFE"; `None` where there is no such loudspeaker.
    pub fn named(label: &str) -> Option<Speaker> {
        Speaker::all().find(|s| s.label() == label)
    }
    pub fn label(self) -> &'static str {
        self.row().0
    }
    /// Azimuth (positive to the left) and elevation in degrees, as they are nominal.
    pub fn place(self) -> (f64, f64) {
        (self.row().1, self.row().2)
    }
    /// It has the low frequencies alone.
    pub fn lfe(self) -> bool {
        self.label().starts_with("LFE")
    }
    /// Of a speakerLabel as files have it: with the prefix of the recommendation, with fewer digits (ITU-R BS.2076-2 5.4.3.1.1 has "M-30"), by the label of the
    /// channel, and with "RC_" before it where the bed is laid out in a room.
    pub(crate) fn read(label: &str) -> Option<Speaker> {
        let l = label.rsplit(':').next()?.trim();
        let l = l.strip_prefix("RC_").unwrap_or(l);
        let full = match l.find(['+', '-']).map(|i| l.split_at(i + 1)) {
            Some((head, n)) if (1..3).contains(&n.len()) && n.bytes().all(|c| c.is_ascii_digit()) => format!("{head}{n:0>3}"),
            _ => l.to_string(),
        };
        Speaker::named(&full).or_else(|| Speaker::named(CHANNELS.iter().find(|c| c.0 == l)?.1))
    }
    /// The nearest by its direction.
    pub(crate) fn near(azimuth: f64, elevation: f64) -> Speaker {
        let v = |a: f64, e: f64| crate::place::direction(a, e);
        let at = v(azimuth, elevation);
        let off = |s: &Speaker| -> f64 { v(s.place().0, s.place().1).iter().zip(at).map(|(a, b)| (a - b) * (a - b)).sum() };
        Speaker::all().filter(|s| !s.lfe()).min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(Speaker(3))
    }
    /// The nearest in a room that is a cube.
    pub(crate) fn in_room(at: [f64; 3]) -> Speaker {
        let off = |p: &[f64; 3]| -> f64 { p.iter().zip(at).map(|(a, b)| (a - b) * (a - b)).sum() };
        let near = ROOM.iter().min_by(|a, b| off(&a.1).total_cmp(&off(&b.1)));
        near.and_then(|r| Speaker::named(r.0)).unwrap_or(Speaker(3))
    }
    /// The loudspeakers of a layout ("0+5+0", "4+7+0") in their order.
    pub fn layout(name: &str) -> Option<Vec<Speaker>> {
        LAYOUTS.iter().find(|l| l.1 == name).map(|l| l.2.iter().map(|c| Speaker(*c)).collect())
    }
}
impl fmt::Debug for Speaker {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.label())
    }
}
/// The name and the channels of AP_000100xx.
pub(crate) fn pack(n: u32) -> Option<(&'static str, &'static [u8])> {
    LAYOUTS.iter().find(|l| l.0 as u32 == n).map(|l| (l.1, l.2))
}
/// The pack that has exactly these loudspeakers, in whatever order.
pub(crate) fn pack_of(speakers: &[Speaker]) -> Option<u8> {
    let same = |l: &[u8]| l.len() == speakers.len() && l.iter().all(|c| speakers.contains(&Speaker(*c)));
    LAYOUTS.iter().find(|l| same(l.2)).map(|l| l.0)
}
