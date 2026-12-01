//! Log curves that cameras record and whose maker has published no formula. None is invented for them: they are named, so that whoever asks for one
//! learns why it is missing and what to do, which is the maker's own LUT on the camera's codes. What exists from outside (fits, exports of other
//! programs) is written down in  section 13. Looked up on 2026-11-26.

#[derive(Copy, Clone, Debug)]
pub struct Unpublished {
    pub id: &'static str,
    pub name: &'static str,
    pub vendor: &'static str,
    /// What is known, in one sentence.
    pub why: &'static str,
    /// Other ways to write it, letters and digits only.
    also: &'static [&'static str],
}
const fn u(id: &'static str, name: &'static str, vendor: &'static str, why: &'static str, also: &'static [&'static str]) -> Unpublished {
    Unpublished { id, name, vendor, why, also }
}
pub const UNPUBLISHED: &[Unpublished] = &[
    u("vivolog", "vivo Log", "vivo", "vivo gives neither a formula nor a white paper", &["vivo"]),
    u(
        "zlog2",
        "Z CAM Z-Log2",
        "Z CAM",
        "Z CAM gives LUTs and a plug-in and no formula, what circulates are fits by users",
        &["zlog", "zcamzlog2", "zcamzlog"],
    ),
    u(
        "bmdfilm4",
        "Blackmagic Film Gen 4",
        "Blackmagic",
        "Blackmagic gives the formula of Gen 5 only; Gen 4 is a curve per camera (Broadcast, Pocket 4K, Pocket 6K), known from exports of DaVinci Resolve",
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
        &["bmdfilmgen6", "bmdgen6", "gen6film", "blackmagicgen6", "blackmagicfilmgen6"],
    ),
    u(
        "omlog400",
        "OM System OM-Log400",
        "OM System",
        "OM System gives a LUT behind a licence agreement and no formula",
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
impl Unpublished {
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
