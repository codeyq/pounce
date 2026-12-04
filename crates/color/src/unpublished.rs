//! Log curves that cameras record and whose maker has published no formula. None is invented for them: they are named, so that whoever asks for one
//! learns why it is missing and what to do, which is the maker's own LUT on the camera's codes. What exists from outside (fits, exports of other
//! programs) is written down in  section 13. Looked up on 2026-11-26.
//!
//! They are read as input spaces (`input_space`): footage can say that it was recorded so, and a person can. Without the maker's LUT something stands in
//! for the curve, which is said wherever it is seen; nothing can be converted into one of them.
use crate::{Category, ColorSpace, Gamut, SpaceDef, Transfer};

#[derive(Copy, Clone, Debug)]
pub struct Unpublished {
    pub id: &'static str,
    pub name: &'static str,
    pub vendor: &'static str,
    /// What is known, in one sentence.
    pub why: &'static str,
    /// What its pictures are shown as where there is no LUT for them: its codes as they are, or the curve of the same maker that is nearest.
    pub shown: SpaceDef,
    /// Other ways to write it, letters and digits only.
    also: &'static [&'static str],
}
const fn u(id: &'static str, name: &'static str, vendor: &'static str, why: &'static str, space: ColorSpace, also: &'static [&'static str]) -> Unpublished {
    Unpublished { id, name, vendor, why, shown: SpaceDef { id, name, space, cat: Category::Camera, vendor }, also }
}
const CODES: ColorSpace = ColorSpace { gamut: Gamut::Rec709, tf: Transfer::Gamma24 };
const GEN5: ColorSpace = ColorSpace { gamut: Gamut::BmdWide5, tf: Transfer::BmdFilm5 };
pub const UNPUBLISHED: &[Unpublished] = &[
    u("vivolog", "vivo Log", "vivo", "vivo gives neither a formula nor a white paper", CODES, &["vivo"]),
    u(
        "zlog2",
        "Z CAM Z-Log2",
        "Z CAM",
        "Z CAM gives LUTs and a plug-in and no formula, what circulates are fits by users",
        CODES,
        &["zlog", "zcamzlog2", "zcamzlog"],
    ),
    u(
        "bmdfilm4",
        "Blackmagic Film Gen 4",
        "Blackmagic",
        "Blackmagic gives the formula of Gen 5 only; Gen 4 is a curve per camera (Broadcast, Pocket 4K, Pocket 6K), known from exports of DaVinci Resolve",
        GEN5,
        &[
            "bmdfilmgen4",
            "gen4film",
            "blackmagicfilmgen4",
            "blackmagicgen4",
            "bmdgen4",
            "pocket4kfilmgen4",
            "pocket6kfilmgen4",
            "broadcastfilmgen4",
            "blackmagicpocket4kfilmgen4",
            "blackmagicpocket6kfilmgen4",
            "blackmagicbroadcastfilmgen4",
            "blackmagicdesignfilmgen4",
        ],
    ),
    u(
        "bmdfilm3",
        "Blackmagic Film Gen 1 to 3",
        "Blackmagic",
        "Blackmagic gives the formula of Gen 5 only; the older ones are a curve per camera (Film, 4K, 4.6K), known from exports of DaVinci Resolve",
        GEN5,
        &[
            "bmdfilmgen1",
            "bmdfilmgen3",
            "bmdfilm1",
            "bmdfilm4k",
            "bmdfilm46k",
            "blackmagicfilmgen1",
            "blackmagicfilmgen3",
            "blackmagic4kfilmgen3",
            "blackmagic46kfilmgen3",
        ],
    ),
    u(
        "bmdfilm6",
        "Blackmagic Gen 6",
        "Blackmagic",
        "Blackmagic names DaVinci Wide Gamut for it and no curve; footage that says DaVinci Intermediate is davinci-intermediate",
        GEN5,
        &["bmdfilmgen6", "bmdgen6", "gen6film", "blackmagicgen6", "blackmagicfilmgen6"],
    ),
    u(
        "omlog400",
        "OM System OM-Log400",
        "OM System",
        "OM System gives a LUT behind a licence agreement and no formula",
        CODES,
        &["omlog", "olympusomlog400"],
    ),
];
fn plain(id: &str) -> String {
    id.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect()
}
pub fn unpublished(id: &str) -> Option<&'static Unpublished> {
    let id = plain(id);
    UNPUBLISHED.iter().find(|x| x.id == id || plain(x.name) == id || x.also.contains(&id.as_str()))
}
/// What a picture may have been recorded in: a space with a formula, or a curve without one by its id (what stands in for it).
pub fn input_space(id: &str) -> Option<&'static SpaceDef> {
    crate::find_space(id).or_else(|| closed(id).map(|u| &u.shown))
}
/// A curve without a formula by its id.
pub fn closed(id: &str) -> Option<&'static Unpublished> {
    let id = id.trim();
    UNPUBLISHED.iter().find(|u| u.id.eq_ignore_ascii_case(id))
}
/// The curve without a formula that a LUT expects, judged from its file name. Every one of them takes the codes of the camera as they are.
pub fn guess_unpublished(name: &str) -> Option<&'static Unpublished> {
    let name = name.to_ascii_lowercase();
    let all: Vec<&str> = name.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let to = all.iter().position(|w| *w == "to").unwrap_or(all.len());
    let w = &all[..to];
    let from = |i: usize| w[i..].concat();
    let begins = |what: &str| (0..w.len()).any(|i| from(i).starts_with(what));
    let of = |id: &str| UNPUBLISHED.iter().find(|u| u.id == id);
    if begins("zlog2") || begins("zlog") && !begins("zlogarithm") {
        return of("zlog2");
    }
    if begins("vivolog") {
        return of("vivolog");
    }
    if begins("omlog400") {
        return of("omlog400");
    }
    let (n, film) = (w.concat(), begins("film") || begins("bmdfilm"));
    if !(n.contains("blackmagic") || n.contains("bmd")) || !(film || n.contains("gen") || all.iter().any(|w| w.len() == 2 && w.starts_with('v'))) {
        return None;
    }
    let digit = |of: &str, after: &str| of.find(after).and_then(|i| of[i + after.len()..].chars().next()).and_then(|c| c.to_digit(10));
    // the generation, as it is said; the numbers of versions of these files are those of the generations
    let v = all.iter().rev().find_map(|w| w.strip_prefix('v')?.parse::<u32>().ok());
    let pocket = n.contains("pocket") && (n.contains("4k") || n.contains("6k")) || n.contains("broadcast");
    let gen_ = digit(&n, "gen").or(v).or(pocket.then_some(4)).or((n.contains("46k") || n.contains("4k")).then_some(3));
    match gen_ {
        Some(1..=3) => of("bmdfilm3"),
        Some(4) => of("bmdfilm4"),
        Some(6) => of("bmdfilm6"),
        _ => None,
    }
}
impl Unpublished {
    /// What is said where its pictures are seen: with the LUT they go through, or without one.
    pub fn told(&self, lut: Option<&str>) -> String {
        match lut {
            Some(l) => format!("{} has no published formula: its code values go as they are through {l}", self.name),
            None if self.shown.space == GEN5 => format!("{} has no published formula, and no LUT of {} for it was found: Gen 5 is shown in its place", self.name, self.vendor),
            None => format!("{} has no published formula, and no LUT of {} for it was found: its code values are shown as they are", self.name, self.vendor),
        }
    }
    /// Why there is no such space, and what to do.
    pub fn say(&self) -> String {
        format!(
            "{} has no published formula ({}), and none is invented. Its pictures go through the maker's LUT, which takes the codes of the camera as they are: \
             color_manage(op=rule_set, match=model:<camera>, mode=lut, lut=<file>, lut_input=native) for a camera, grade(op=pipeline, clips, mode=lut, lut=<file>, lut_input=native) for clips",
            self.name, self.why
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{find_space, guess_input};
    #[test]
    fn a_space_has_a_formula_or_says_that_it_has_none() {
        for u in UNPUBLISHED {
            assert!(find_space(u.id).is_none(), "{} has a formula now: it is no longer unpublished", u.id);
            assert!(unpublished(u.name).is_some() && unpublished(&u.id.to_uppercase()).is_some(), "{}", u.name);
            let t = u.say();
            assert!(t.contains(u.name) && t.contains("no published formula") && t.contains("lut_input=native"), "{t}");
            for a in u.also {
                assert_eq!((plain(a), find_space(a).is_none()), (a.to_string(), true), "{a}");
            }
        }
        for (id, want) in [
            ("vivo Log", Some("vivolog")),
            ("Z-Log2", Some("zlog2")),
            ("Blackmagic Film Gen 4", Some("bmdfilm4")),
            ("Blackmagic Pocket 4K Film Gen 4", Some("bmdfilm4")),
            ("bmdfilm5", None),
            ("slog3", None),
            ("", None),
        ] {
            assert_eq!(unpublished(id).map(|u| u.id), want, "{id}");
        }
    }
    #[test]
    fn an_input_is_a_space_or_stands_in_for_one() {
        for u in UNPUBLISHED {
            let d = input_space(u.id).unwrap();
            assert_eq!((d.id, d.name, d.vendor), (u.id, u.name, u.vendor));
            assert_eq!(crate::space(u.id), d.space);
            assert!(u.told(None).contains("no published formula") && u.told(Some("x.cube")).contains("x.cube"));
        }
        assert_eq!(input_space("S-Log3").unwrap().id, "slog3-sgamut3cine");
        assert!(input_space("vivo Log").is_none() && input_space("").is_none());
    }
    #[test]
    fn luts_say_which_of_them_they_are_for() {
        for (n, want) in [
            ("Vivo Log to Rec709.cube", "vivolog"),
            ("Z-Log2 to Rec709.cube", "zlog2"),
            ("ZCAM_E2_ZLog2_to_REC709.cube", "zlog2"),
            ("BMDFilm Gen4 to Extended Video.cube", "bmdfilm4"),
            ("Blackmagic Gen 4 Film to Video.cube", "bmdfilm4"),
            ("Blackmagic Pocket 4K Film to Extended Video v4.cube", "bmdfilm4"),
            ("Blackmagic Pocket 6K Film to Video v4", "bmdfilm4"),
            ("Blackmagic Broadcast Film to Video v4", "bmdfilm4"),
            ("Blackmagic 4.6K Film to Rec709 v3.cube", "bmdfilm3"),
            ("BMDFilm 4K Gen 3 to Rec709.cube", "bmdfilm3"),
            ("Blackmagic Gen 6 Film to Video", "bmdfilm6"),
            ("OM-Log400_to_BT709.cube", "omlog400"),
            ("Blackmagic Gen 5 Film to Video", ""),
            ("BMDFilm Gen5 to Extended Video.cube", ""),
            ("FromLog400 to 709", ""),
            ("Rec709 to Z-Log2.cube", ""),
            ("Blog Vlog.cube", ""),
            ("S-Log3 to Rec709 v4.cube", ""),
            ("", ""),
        ] {
            assert_eq!(guess_unpublished(n).map_or("", |u| u.id), want, "{n}");
        }
    }
    /// A LUT made for a curve without a formula is fed with the codes of the camera, not with another curve of the same maker.
    #[test]
    fn luts_for_them_take_the_camera_as_it_is() {
        for n in [
            "Vivo Log to Rec709.cube",
            "Z-Log2 to Rec709.cube",
            "BMDFilm Gen4 to Extended Video.cube",
            "Blackmagic Gen 4 Film to Video.cube",
            "Blackmagic Pocket 4K Film Gen 4 to Video v4.cube",
            "BMDFilm 4K Gen 3 to Rec709.cube",
            "BMD Film 4.6K to Rec.709.cube",
            "BMDFilm Gen6 to Video.cube",
            "OM-Log400 to Rec709.cube",
        ] {
            assert_eq!(guess_input(n), None, "{n}");
        }
    }
}
