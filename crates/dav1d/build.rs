//! Compiles dav1d with the compiler of this Mac: what its meson.build compiles for ARM. SVE and SVE2, which no Apple processor has, are left out.
use std::path::{Path, PathBuf};

/// What meson finds out of this system (config.h of dav1d 1.5.4).
const CONFIG: &str = "\
#pragma once
#define ARCH_AARCH64 1
#define ARCH_ARM 0
#define ARCH_LOONGARCH 0
#define ARCH_LOONGARCH32 0
#define ARCH_LOONGARCH64 0
#define ARCH_PPC64LE 0
#define ARCH_RISCV 0
#define ARCH_RV32 0
#define ARCH_RV64 0
#define ARCH_X86 0
#define ARCH_X86_32 0
#define ARCH_X86_64 0
#define AS_ARCH_LEVEL armv8.6-a+crc
#define CONFIG_16BPC 1
#define CONFIG_8BPC 1
#define CONFIG_LOG 0
#define ENDIANNESS_BIG 0
#define HAVE_ALIGNED_ALLOC 1
#define HAVE_ASM 1
#define HAVE_AS_ARCHEXT_DOTPROD_DIRECTIVE 1
#define HAVE_AS_ARCHEXT_I8MM_DIRECTIVE 1
#define HAVE_AS_ARCHEXT_SVE2_DIRECTIVE 0
#define HAVE_AS_ARCHEXT_SVE_DIRECTIVE 0
#define HAVE_AS_ARCH_DIRECTIVE 1
#define HAVE_AS_FUNC 0
#define HAVE_C11_GENERIC 1
#define HAVE_CLOCK_GETTIME 1
#define HAVE_DLSYM 1
#define HAVE_DOTPROD 1
#define HAVE_ELF_AUX_INFO 0
#define HAVE_GETAUXVAL 0
#define HAVE_I8MM 1
#define HAVE_IO_H 0
#define HAVE_MEMALIGN 0
#define HAVE_POSIX_MEMALIGN 1
#define HAVE_PTHREAD_GETAFFINITY_NP 0
#define HAVE_PTHREAD_NP_H 0
#define HAVE_PTHREAD_SETAFFINITY_NP 0
#define HAVE_PTHREAD_SETNAME_NP 1
#define HAVE_PTHREAD_SET_NAME_NP 0
#define HAVE_SIGACTION 1
#define HAVE_SVE 0
#define HAVE_SVE2 0
#define HAVE_SYS_TYPES_H 1
#define HAVE_UNISTD_H 1
#define PIC 3
#define PREFIX 1
#define TRIM_DSP_FUNCTIONS 0
";
const PLAIN: &[&str] = &[
    "cdf", "cpu", "ctx", "data", "decode", "dequant_tables", "getbits", "intra_edge", "itx_1d", "lf_mask", "lib", "log", "mem", "msac", "obu", "pal", "picture", "qm", "ref", "refmvs", "scan",
    "tables", "thread_task", "warpmv", "wedge", "arm/cpu",
];
const BY_DEPTH: &[&str] = &[
    "cdef_apply_tmpl", "cdef_tmpl", "fg_apply_tmpl", "filmgrain_tmpl", "ipred_prepare_tmpl", "ipred_tmpl", "itx_tmpl", "lf_apply_tmpl", "loopfilter_tmpl", "looprestoration_tmpl", "lr_apply_tmpl",
    "mc_tmpl", "recon_tmpl",
];
const ASSEMBLER: &[&str] = &[
    "itx", "looprestoration_common", "msac", "refmvs", "cdef", "filmgrain", "ipred", "loopfilter", "looprestoration", "mc", "mc_dotprod", "cdef16", "filmgrain16", "ipred16", "itx16", "loopfilter16",
    "looprestoration16", "mc16",
];
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/shim.c");
    let root = hwcodec_dav1d_src::source_dir();
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo says it"));
    let write = |name: &str, text: &str| std::fs::write(out.join(name), text).unwrap_or_else(|e| panic!("{name}: {e}"));
    write("config.h", CONFIG);
    write("vcs_version.h", &format!("#define DAV1D_VERSION \"{}\"\n", hwcodec_dav1d_src::VERSION));
    let build = |name: &str, depth: Option<&str>, files: Vec<PathBuf>| {
        let mut b = cc::Build::new();
        b.files(files).warnings(false).extra_warnings(false).opt_level(3).pic(true).std("gnu11");
        for d in [&out, &root, &root.join("include"), &root.join("include/dav1d"), &root.join("src")] {
            b.include(d);
        }
        // (compilers before Clang 16 put checks of the stack where the assembler's frames are: meson.build)
        b.flag("-fvisibility=hidden").flag("-fomit-frame-pointer").flag("-ffast-math").flag("-fno-stack-check").flag("-fno-align-functions").flag("-w").define("NDEBUG", None);
        if let Some(d) = depth {
            b.define("BITDEPTH", d);
        }
        b.compile(name);
    };
    let src = root.join("src");
    let c = |dir: &Path, names: &[&str], ext: &str| names.iter().map(|n| dir.join(format!("{n}.{ext}"))).collect::<Vec<_>>();
    let mut plain = c(&src, PLAIN, "c");
    plain.extend(c(&src.join("arm/64"), ASSEMBLER, "S"));
    plain.push("src/shim.c".into());
    build("pn_dav1d_8", Some("8"), c(&src, BY_DEPTH, "c"));
    build("pn_dav1d_16", Some("16"), c(&src, BY_DEPTH, "c"));
    build("pn_dav1d", None, plain);
}
