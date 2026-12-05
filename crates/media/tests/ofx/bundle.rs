//! The bundle of the plug-ins of the tests (plugins.m), built with clang into target/scratch/ofx-tests, once per version of its source.
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The bundle of the test plug-ins, built once per version of its source.
#[allow(dead_code)]
pub fn bundle() -> PathBuf {
    static B: OnceLock<PathBuf> = OnceLock::new();
    B.get_or_init(|| {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../media/tests/ofx");
        let code = std::fs::read(src.join("plugins.m")).unwrap();
        let head = std::fs::read(src.join("ofx_min.h")).unwrap();
        let h = code.iter().chain(&head).fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3));
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/ofx-tests");
        let dir = root.join(format!("{h:016x}"));
        let b = dir.join("PounceTests.ofx.bundle");
        if pn_media::ofx::host::binary(&b).is_file() {
            return b;
        }
        let tmp = root.join(format!("{h:016x}.{}", std::process::id()));
        let bin = pn_media::ofx::host::binary(&tmp.join("PounceTests.ofx.bundle"));
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        let o = std::process::Command::new("clang")
            .args(["-fobjc-arc", "-bundle", "-O1", "-Wall", "-framework", "Foundation", "-framework", "Metal", "-o"])
            .arg(&bin)
            .arg(src.join("plugins.m"))
            .output()
            .expect("clang");
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        // (another test process may have been quicker)
        if std::fs::rename(&tmp, &dir).is_err() {
            let _ = std::fs::remove_dir_all(&tmp);
        }
        b
    })
    .clone()
}
