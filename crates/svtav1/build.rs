//! Compiles SVT-AV1 with the compiler of this Mac: what its CMakeLists.txt compiles for ARM, but for SVE and SVE2, which no Apple processor has.
use std::path::{Path, PathBuf};

fn sources(d: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(d).unwrap_or_else(|e| panic!("{}: {e}", d.display())).map(|e| e.unwrap().path()).collect();
    v.retain(|p| p.extension().is_some_and(|e| e == "c" || e == "S"));
    v.sort();
    v
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/shim.c");
    let root = hwcodec_svt_av1_src::source_dir();
    let lib = root.join("Source/Lib");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo says it"));
    // what CMake makes of EbVersion.h.in with EXCLUDE_HASH
    let version = std::fs::read_to_string(lib.join("Codec/EbVersion.h.in")).expect("EbVersion.h.in");
    let version = version.replace("@PACKAGE_VERSION_STRING@", &format!("v{}", hwcodec_svt_av1_src::VERSION));
    std::fs::write(out.join("EbVersion.h"), version).expect("EbVersion.h");
    let build = |name: &str, flag: Option<&str>, files: Vec<PathBuf>| {
        let mut b = cc::Build::new();
        b.files(files).warnings(false).extra_warnings(false).opt_level(3).pic(true).std("gnu99");
        b.include(&out).include(root.join("Source/API"));
        for d in ["Globals", "Codec", "C_DEFAULT", "ASM_NEON", "ASM_ARM_CRC32", "ASM_NEON_DOTPROD", "ASM_NEON_I8MM"] {
            b.include(lib.join(d));
        }
        b.include(root.join("third_party/fastfeat")).include(root.join("third_party/aom/inc")).include(root.join("third_party/aom_dsp/inc")).include(&root);
        for (k, v) in [
            ("ARCH_AARCH64", "1"),
            ("HAVE_NEON", "1"),
            ("HAVE_ARM_CRC32", "1"),
            ("HAVE_NEON_DOTPROD", "1"),
            ("HAVE_NEON_I8MM", "1"),
            ("HAVE_SVE", "0"),
            ("HAVE_SVE2", "0"),
            ("RTC_BUILD", "0"),
            ("EXCLUDE_HASH", "1"),
            ("REPRODUCIBLE_BUILDS", "1"),
            ("CONFIG_LOG_QUIET", "1"),
            ("NDEBUG", "1"),
        ] {
            b.define(k, v);
        }
        b.flag("-fno-lax-vector-conversions").flag("-ffp-contract=off").flag("-fvisibility=hidden").flag("-w");
        if let Some(f) = flag {
            b.flag(f);
        }
        b.compile(name);
    };
    let mut main: Vec<PathBuf> = ["Codec", "Globals", "C_DEFAULT", "ASM_NEON"].iter().flat_map(|d| sources(&lib.join(d))).collect();
    main.extend(sources(&root.join("third_party/fastfeat")));
    build("pn_svt_crc", Some("-march=armv8-a+crc"), sources(&lib.join("ASM_ARM_CRC32")));
    build("pn_svt_dotprod", Some("-march=armv8.2-a+dotprod"), sources(&lib.join("ASM_NEON_DOTPROD")));
    build("pn_svt_i8mm", Some("-march=armv8.2-a+dotprod+i8mm"), sources(&lib.join("ASM_NEON_I8MM")));
    main.push("src/shim.c".into());
    build("pn_svt", None, main);
}
