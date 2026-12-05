//! The example plug-ins of the OpenFX association, built here with clang into target/scratch/ofx-association. Their sources are the unchanged files of OFX_Release_1.5.1
//! (https://github.com/AcademySoftwareFoundation/openfx, BSD-3-Clause) in openfx-1.5.1.tar.xz: the headers, the support library, and all examples but those that
//! need further libraries.
use std::path::{Path, PathBuf};
use std::process::Command;

const EXAMPLES: [&str; 10] = ["Basic", "ChoiceParams", "Custom", "DepthConverter", "Invert", "OpenGL", "Overlay", "Rectangle", "DrawSuite", "Test"];
/// Those that are written with the support library.
const SUPPORT: [&str; 10] = ["Basic", "ChoiceParams", "Field", "Generator", "GPUGain", "Invert", "MultiBundle", "Retimer", "Tester", "Transition"];

fn run(c: &mut Command) {
    let o = c.output().unwrap_or_else(|e| panic!("{c:?}: {e}"));
    assert!(o.status.success(), "{c:?}\n{}", String::from_utf8_lossy(&o.stderr));
}
fn sources(d: &Path) -> Vec<PathBuf> {
    let is = |p: &PathBuf| p.extension().is_some_and(|e| e == "cpp" || e == "mm") && !p.ends_with("OpenCLKernel.cpp");
    let mut v: Vec<PathBuf> = std::fs::read_dir(d).unwrap_or_else(|e| panic!("{}: {e}", d.display())).flatten().map(|e| e.path()).filter(is).collect();
    v.sort();
    v
}
/// The folder with the bundles, built once per version of the archive.
pub fn bundles() -> PathBuf {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../media/tests/ofx/openfx-1.5.1.tar.xz");
    let h = std::fs::read(&from).unwrap().iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/ofx-association");
    let done = root.join(format!("{h:016x}"));
    if done.is_dir() {
        return done.join("bundles");
    }
    let tmp = root.join(format!("{h:016x}.{}", std::process::id()));
    let (src, out) = (tmp.join("src"), tmp.join("o"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&out).unwrap();
    run(Command::new("/usr/bin/tar").arg("-xJf").arg(&from).arg("-C").arg(&src));
    let clang = || {
        let mut c = Command::new("clang++");
        c.args(["-O1", "-w", "-std=c++17", "-DGL_SILENCE_DEPRECATION", "-fvisibility=hidden"]);
        for i in ["include", "Support/include", "Support/Plugins/include", "Examples/include"] {
            c.arg("-I").arg(src.join(i));
        }
        c
    };
    let mut library = vec![];
    for f in sources(&src.join("Support/Library")) {
        let o = out.join(f.file_stem().unwrap()).with_extension("o");
        run(clang().arg("-c").arg(&f).arg("-o").arg(&o));
        library.push(o)
    }
    let all = EXAMPLES.iter().map(|n| (n.to_string(), format!("Examples/{n}"), false)).chain(SUPPORT.iter().map(|n| (format!("Support{n}"), format!("Support/Plugins/{n}"), true)));
    for (name, dir, support) in all {
        let at = tmp.join(format!("bundles/{name}.ofx.bundle/Contents/MacOS"));
        std::fs::create_dir_all(&at).unwrap();
        let mut c = clang();
        c.arg("-bundle").arg("-o").arg(at.join(format!("{name}.ofx"))).args(sources(&src.join(dir))).args(library.iter().filter(|_| support));
        run(c.args(["-framework", "Foundation", "-framework", "Metal", "-framework", "QuartzCore", "-framework", "OpenGL"]));
    }
    // (another test program may have been quicker)
    if std::fs::rename(&tmp, &done).is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    done.join("bundles")
}
