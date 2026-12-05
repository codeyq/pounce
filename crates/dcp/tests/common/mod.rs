//! What the tests of packages share: a scratch folder of their own, pictures of the cinema profiles, sound of six channels, a font, and the
//! validators of others run from outside (each skipped, and said, where it is not set up).
#![allow(dead_code)]
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch")
}
/// A folder of this test alone, empty.
pub fn scratch(name: &str) -> PathBuf {
    let d = root().join("dcp-tests").join(format!("{name}-{}", std::process::id()));
    if d.exists() {
        std::fs::remove_dir_all(&d).unwrap();
    }
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// Removes a folder that `scratch` made.
pub fn clean(d: &Path) {
    // (POUNCE_KEEP: what was made stays to be looked at)
    if std::env::var_os("POUNCE_KEEP").is_none() && d.starts_with(root().join("dcp-tests")) && d.is_dir() {
        let _ = std::fs::remove_dir_all(d);
    }
}
/// Frames of X'Y'Z' of 12 bits, coded with the cinema profile of their size (2K up to 2048 wide): `n` different ones.
pub fn frames(w: u32, h: u32, n: usize) -> Vec<Vec<u8>> {
    let profile = if w > 2048 { pn_j2k::profile::Profile::Cinema4k } else { pn_j2k::profile::Profile::Cinema2k };
    let s = profile.settings(w, h, 24.0, None).unwrap();
    (0..n)
        .map(|k| {
            let plane = |c: usize| -> Vec<i32> {
                (0..(w * h) as usize)
                    .map(|i| {
                        let (x, y) = ((i % w as usize) as i32, (i / w as usize) as i32);
                        ((x * 3 + y * 2 + c as i32 * 500 + k as i32 * 97) % 4096).clamp(0, 4095)
                    })
                    .collect()
            };
            let planes = [plane(0), plane(1), plane(2)];
            let pic = pn_j2k::Picture {
                width: w,
                height: h,
                planes: planes.iter().map(|d| pn_j2k::Plane { data: d, dx: 1, dy: 1, bits: 12, signed: false }).collect(),
            };
            pn_j2k::encode(&pic, &s).unwrap()
        })
        .collect()
}
/// Sound of six channels, 24 bits: channel c of sample i says (c + 1) × 1000 + i mod 997.
pub fn sound(samples: usize, channels: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(samples * channels * 3);
    for i in 0..samples {
        for c in 0..channels {
            let s = ((c as i32 + 1) * 1000 + (i % 997) as i32) * 64;
            v.extend(&s.to_le_bytes()[..3]);
        }
    }
    v
}
/// A font under the SIL Open Font License that macOS has (STIX Two Text): tests only read it.
pub fn font() -> Option<Vec<u8>> {
    std::fs::read("/System/Library/Fonts/Supplemental/STIXTwoText.ttf").ok()
}
fn tool(env: &str, default: &str) -> Option<PathBuf> {
    let p = std::env::var_os(env).map(PathBuf::from).unwrap_or_else(|| root().join(default));
    p.exists().then_some(p)
}
/// libdcp's verifier, as DCP-o-matic 2.18.52's Verifier has it (GPL, run as a program).
pub fn dcpverify() -> Option<PathBuf> {
    tool("POUNCE_DCPVERIFY", "dcp/dl/verifier/DCP-o-matic 2 Verifier.app/Contents/MacOS/dcpomatic2_verify_cli")
}
/// A Python with ClairMeta (BSD); asdcplib's programs (BSD) in `asdcp` for its probes.
pub fn clairmeta() -> Option<(PathBuf, PathBuf)> {
    Some((tool("POUNCE_CLAIRMETA", "dcp/dl/venv/bin/python")?, tool("POUNCE_ASDCP", "dcp/dl/asdcplib-build/src")?))
}
/// The schemas of SMPTE and of Interop that ClairMeta brings (its xsd folder).
pub fn schemas() -> Option<PathBuf> {
    tool("POUNCE_DCP_XSD", "dcp/dl/venv/lib/python3.13/site-packages/clairmeta/xsd")
}
/// Runs a program to its end, at most `secs`; its output, or None when it did not end.
pub fn run(cmd: &mut Command, secs: u64) -> Option<(bool, String)> {
    let out = cmd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().ok()?;
    let id = out.id();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(out.wait_with_output());
    });
    match rx.recv_timeout(std::time::Duration::from_secs(secs)) {
        Ok(Ok(o)) => Some((o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))),
        _ => {
            // (it did not end: it is asked to, the test is red)
            let _ = Command::new("kill").arg("-TERM").arg(id.to_string()).status();
            None
        }
    }
}
/// What libdcp's verifier says of a package: its lines of errors (and of Bv2.1, unless `bv21` is false), its warnings.
pub fn verify(dir: &Path, args: &[&str]) -> Option<(Vec<String>, Vec<String>, String)> {
    let v = dcpverify()?;
    let (_, out) = run(Command::new(v).arg("-q").args(args).arg(dir), 600).expect("the verifier ended");
    let errors =
        out.lines().filter(|l| l.contains("Error:") || l.contains("ERROR") || l.contains("Bv2.1 error")).map(str::to_string).collect();
    let warnings = out.lines().filter(|l| l.contains("Warning:") || l.contains("WARNING")).map(str::to_string).collect();
    Some((errors, warnings, out))
}
/// What ClairMeta says of a package (its check of a DCP, `-ov` a base): whether it passed, and its report.
pub fn clair(dir: &Path, ov: Option<&Path>) -> Option<(bool, String)> {
    let (py, asdcp) = clairmeta()?;
    let path = format!("{}:{}", asdcp.display(), std::env::var("PATH").unwrap_or_default());
    let mut c = Command::new(py);
    c.arg("-I").arg("-m").arg("clairmeta.cli").arg("check").arg(dir).arg("-type").arg("dcp").env("PATH", path).current_dir(root());
    if let Some(o) = ov {
        c.arg("-ov").arg(o);
    }
    run(&mut c, 600)
}
/// xmllint against a schema of `schemas()`.
pub fn schema_valid(doc: &Path, xsd: &str) -> Option<Result<(), String>> {
    let s = schemas()?;
    let (ok, out) = run(
        Command::new("xmllint")
            .arg("--noout")
            .arg("--nonet")
            .arg("--schema")
            .arg(s.join(xsd))
            .arg(doc)
            .env("XML_CATALOG_FILES", s.join("catalog.xml")),
        120,
    )?;
    Some(if ok { Ok(()) } else { Err(out) })
}
