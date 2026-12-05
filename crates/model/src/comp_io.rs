//! Files out of a composition (comp-io): a saver writes the picture that comes into it, frame by frame (`comp op=write`); it hands it on as it is.
//! A loader of a file is a node of kind `media` (`comp op=add kind=media path=`). As `comp_kinds`: ids, parameters and choices are part of the file format,
//! append only.
use crate::comp_kinds::*;
use crate::params::{ParamDef, ParamSchema};
use crate::schemas::{ch, int, txt};

/// Formats a saver writes, and the endings of their files.
pub const FORMATS: &[(&str, &str)] = &[("exr", "exr"), ("tiff16", "tif"), ("png16", "png"), ("dpx10", "dpx")];
static SAVER_P: [PortDef; 1] = [need("image", "Image", "图像")];
static SAVER: [ParamDef; 4] = [
    txt("path", "File", "文件", "file"),
    ch("format", "Format", "格式", &["exr", "tiff16", "png16", "dpx10"], 0, "file"),
    int("first", "First Frame Number", "起始帧号", 1001., [0., 9_999_999.], "file"),
    txt("space", "Colour Space", "色彩空间", "file"),
];
macro_rules! kinds { ($($id:literal, $en:literal, $zh:literal, $cat:literal, $out:ident, $ports:ident, $defs:ident, $flags:expr;)*) => {
    pub(crate) static KINDS: &[Kind] = &[$({
        static S: ParamSchema = ParamSchema { id: concat!("comp.", $id), en: $en, zh: $zh, category: $cat, defs: &$defs, flags: 0 };
        Kind { id: $id, en: $en, zh: $zh, category: $cat, out: PortType::$out, ports: &$ports, schema: &S, flags: $flags }
    }),*];
} }
kinds! {
    "saver", "Saver", "写出", "file", Image, SAVER_P, SAVER, 0;
}
/// The file of a frame: the place of the number (#, as many as it has digits at least) filled; a path without # gets one before its ending.
pub fn frame_path(pattern: &str, frame: i64) -> String {
    let Some(i) = pattern.find('#') else {
        return match pattern.rfind('.').filter(|i| !pattern[*i..].contains('/')) {
            Some(i) => format!("{}.{frame:04}{}", &pattern[..i], &pattern[i..]),
            None => format!("{pattern}.{frame:04}"),
        };
    };
    let n = pattern[i..].chars().take_while(|c| *c == '#').count();
    format!("{}{frame:0n$}{}", &pattern[..i], &pattern[i + n..])
}
#[cfg(test)]
mod tests {
    #[test]
    fn frames_have_their_numbers() {
        use super::frame_path as f;
        assert_eq!((f("/a/sh_comp.####.exr", 1001), f("/a/x.#.tif", 7), f("/a/x.exr", 12), f("/a/x", 3)), ("/a/sh_comp.1001.exr".into(), "/a/x.7.tif".into(), "/a/x.0012.exr".into(), "/a/x.0003".into()));
        assert_eq!(f("/a.b/x", 5), "/a.b/x.0005");
    }
}
