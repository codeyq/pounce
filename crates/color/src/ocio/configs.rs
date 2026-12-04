//! The configurations that OpenColorIO 2.5.0 has built in, by their names: `ocio://` and the name (src/OpenColorIO/builtinconfigs of OpenColorIO 2.5.0,
//! BSD-3-Clause, Copyright Contributors to the OpenColorIO Project; the files as they are there, made by OpenColorIO-Config-ACES).
use pn_base::*;

macro_rules! built_in {
    ($($name:literal),*) => { [$(($name, include_str!(concat!("configs/", $name, ".ocio")))),*] };
}
/// Name and text.
pub const ALL: [(&str, &str); 8] = built_in!(
    "cg-config-v1.0.0_aces-v1.3_ocio-v2.1",
    "cg-config-v2.1.0_aces-v1.3_ocio-v2.3",
    "cg-config-v2.2.0_aces-v1.3_ocio-v2.4",
    "cg-config-v4.0.0_aces-v2.0_ocio-v2.5",
    "studio-config-v1.0.0_aces-v1.3_ocio-v2.1",
    "studio-config-v2.1.0_aces-v1.3_ocio-v2.3",
    "studio-config-v2.2.0_aces-v1.3_ocio-v2.4",
    "studio-config-v4.0.0_aces-v2.0_ocio-v2.5"
);
/// Names that stand for one of them (BuiltinConfigRegistry.cpp: DEFAULT_BUILTIN_CONFIG_URI, LATEST_CG_BUILTIN_CONFIG_URI, LATEST_STUDIO_BUILTIN_CONFIG_URI).
pub const ALIASES: [(&str, &str); 3] =
    [("default", "cg-config-v4.0.0_aces-v2.0_ocio-v2.5"), ("cg-config-latest", "cg-config-v4.0.0_aces-v2.0_ocio-v2.5"), ("studio-config-latest", "studio-config-v4.0.0_aces-v2.0_ocio-v2.5")];
pub const SCHEME: &str = "ocio://";
/// The name that `ocio://name` stands for, and its text. Names are compared as OpenColorIO does (any case).
pub fn named(uri: &str) -> Result<(&'static str, &'static str)> {
    let n = uri.strip_prefix(SCHEME).unwrap_or(uri).trim();
    let n = ALIASES.iter().find(|a| a.0.eq_ignore_ascii_case(n)).map_or(n, |a| a.1);
    ALL.iter().find(|c| c.0.eq_ignore_ascii_case(n)).copied().with_context(|| {
        let names: Vec<&str> = ALIASES.iter().map(|a| a.0).chain(ALL.iter().map(|c| c.0)).collect();
        format!("OpenColorIO has no configuration '{uri}' built in; it has ocio://{}", names.join(", ocio://"))
    })
}
