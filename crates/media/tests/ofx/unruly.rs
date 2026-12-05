//! The bundles of unruly.c, built with clang into target/scratch/ofx-unruly.
use std::path::{Path, PathBuf};

/// The bundle with these arguments of the compiler (`-DJUDGE25_ONLY=7`, `-DJUDGE25_NEW`), built once per version of its source.
#[allow(dead_code)]
pub fn bundle(more: &[&str]) -> PathBuf {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../media/tests/ofx");
    let code = std::fs::read(src.join("unruly.c")).unwrap();
    let head = std::fs::read(src.join("ofx_min.h")).unwrap();
    let h = code.iter().chain(&head).copied().chain(more.join(" ").bytes()).fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/ofx-unruly");
    // (tests are threads of one process: one of them builds it, the others find it)
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = root.join(format!("{h:016x}"));
    let b = dir.join("Unruly.ofx.bundle");
    if pn_media::ofx::host::binary(&b).is_file() {
        return b;
    }
    let tmp = root.join(format!("{h:016x}.{}", std::process::id()));
    let bin = pn_media::ofx::host::binary(&tmp.join("Unruly.ofx.bundle"));
    std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
    let o = std::process::Command::new("clang").args(["-bundle", "-O1", "-w", "-o"]).arg(&bin).args(more).arg(src.join("unruly.c")).output().expect("clang");
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    if std::fs::rename(&tmp, &dir).is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    b
}
