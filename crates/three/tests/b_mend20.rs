//! b-mend20: the times of a layer below and of a reference are moved and scaled by their layer offsets (OpenUSD, SdfLayerOffset: a time code t of the layer
//! is offset + scale * t of who takes it), of text and of binary USD; held against `usdcat --flatten` where it is on the Mac.
use pn_three::math::{M34, V};
use pn_three::read::{self, Asset};
use std::path::{Path, PathBuf};

fn places(a: &Asset, t: f64) -> Vec<V> {
    let (places, shown) = (a.places(t), a.shown());
    let mut out = vec![];
    for (i, p) in a.parts.iter().enumerate().filter(|x| shown[x.0]) {
        for b in &p.bodies {
            let s = a.soup(b, i, t, &places, 0.01);
            out.extend(s.tris.iter().flat_map(|t| [t.p0, t.p1, t.p2]).map(|q| places[i].point(q.map(f64::from))))
        }
    }
    let _ = M34::ID;
    out
}
/// Where the square is across: its left edge, at a moment in seconds.
fn left(a: &Asset, t: f64) -> f64 {
    places(a, t).iter().map(|p| p[0]).fold(f64::MAX, f64::min)
}
fn usdcat(args: &[&str]) -> bool {
    let ok = std::process::Command::new("/usr/bin/usdcat").args(args).output().is_ok_and(|o| o.status.success());
    if !ok {
        pn_base::skips::missing("usdcat");
    }
    ok
}
fn temp(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/b20/{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
const PART: &str = "#usda 1.0\n(\n    defaultPrim = \"moving\"\n    startTimeCode = 0\n    endTimeCode = 48\n    timeCodesPerSecond = 24\n)\n\ndef Xform \"moving\"\n{\n    double3 xformOp:translate.timeSamples = {\n        0: (0, 0, 0),\n        48: (100, 0, 0),\n    }\n    uniform token[] xformOpOrder = [\"xformOp:translate\"]\n    def Mesh \"sq\"\n    {\n        int[] faceVertexCounts = [4]\n        int[] faceVertexIndices = [0, 1, 2, 3]\n        point3f[] points = [(-1, -1, 0), (1, -1, 0), (1, 1, 0), (-1, 1, 0)]\n    }\n}\n";

/// A layer below with `offset = 24; scale = 2` and a reference with the same: the square is at 0 until 1 s, half way at 3 s, at 100 from 5 s (the keys at 24 and
/// 120, as `usdcat --flatten` composes them); said in the notes. The same as binary USD.
#[test]
fn times_of_layers_are_moved_by_their_offsets() {
    let d = temp("offsets");
    std::fs::write(d.join("part.usda"), PART).unwrap();
    std::fs::write(d.join("sub.usda"), "#usda 1.0\n(\n    subLayers = [@./part.usda@ (offset = 24; scale = 2)]\n    timeCodesPerSecond = 24\n)\n").unwrap();
    std::fs::write(d.join("ref.usda"), "#usda 1.0\n(\n    timeCodesPerSecond = 24\n)\n\ndef \"r\" (\n    references = @./part.usda@ (offset = 24; scale = 2)\n)\n{\n}\n").unwrap();
    let mut names = vec!["sub.usda", "ref.usda"];
    for (from, to) in [("sub.usda", "sub.usdc"), ("ref.usda", "ref.usdc"), ("sub.usda", "flat-sub.usda"), ("ref.usda", "flat-ref.usda")] {
        let flat = to.starts_with("flat");
        let args: Vec<String> = if flat { vec!["--flatten".into()] } else { vec![] }.into_iter().chain([d.join(from).display().to_string(), "-o".into(), d.join(to).display().to_string()]).collect();
        if usdcat(&args.iter().map(String::as_str).collect::<Vec<_>>()) {
            names.push(to)
        }
    }
    for name in names {
        let a = read::load(&d.join(name)).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        let (l0, l1, l3, l5, l6) = (left(&a, 0.0), left(&a, 1.0), left(&a, 3.0), left(&a, 5.0), left(&a, 6.0));
        let near = |x: f64, y: f64| (x - y).abs() < 1e-3;
        assert!(near(l0, -1.0) && near(l1, -1.0) && near(l3, 49.0) && near(l5, 99.0) && near(l6, 99.0), "{name}: {l0} {l1} {l3} {l5} {l6}; {:?}", a.notes);
        if !name.starts_with("flat") {
            assert!(a.notes.iter().any(|n| n.contains("moved by 24 and scaled by 2")), "{name}: {:?}", a.notes)
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}
