//! Mends of b-mend17: skeletons, instancers, variants and arcs of USD (held against `usdcat --flatten` where it is on the Mac, and against what can be said in closed form),
//! what lies beyond the keys of FBX curves, what is handed down of scales, shapes that are blended.
use pn_three::math::{M34, V};
use pn_three::read::{self, Asset};
use std::path::{Path, PathBuf};

fn files() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files/m17")
}
/// Places of everything that is seen, in the axes of the file.
fn places(a: &Asset, t: f64) -> Vec<V> {
    let (places, shown) = (a.places(t), a.shown());
    let mut out = vec![];
    for (i, p) in a.parts.iter().enumerate().filter(|x| shown[x.0]) {
        for b in &p.bodies {
            let s = a.soup(b, i, t, &places, 0.01);
            let alone = b.skin.and_then(|k| a.skins.get(k)).is_some_and(|k| k.bind.is_none());
            let m = if alone { M34::ID } else { places[i] };
            out.extend(s.tris.iter().flat_map(|t| [t.p0, t.p1, t.p2]).map(|q| m.point(q.map(f64::from))))
        }
    }
    out
}
fn near(a: V, b: V) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-4)
}
fn has(v: &[V], p: V) -> bool {
    v.iter().any(|q| near(*q, p))
}
/// `usdcat` of the Mac, where it is.
fn usdcat(args: &[&str]) -> bool {
    let ok = std::process::Command::new("/usr/bin/usdcat").args(args).output().is_ok_and(|o| o.status.success());
    if !ok {
        pn_base::skips::missing("usdcat");
    }
    ok
}
fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("m17-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// UsdSkel: a joint that turns takes what it holds along, from its place; a shape is blended as the animation says; the same of binary USD.
#[test]
fn skeletons_move_what_they_hold() {
    let mut all = vec![read::load(&files().join("skel.usda")).unwrap()];
    let d = temp("skel");
    if usdcat(&[files().join("skel.usda").to_str().unwrap(), "-o", d.join("skel.usdc").to_str().unwrap()]) {
        all.push(read::load(&d.join("skel.usdc")).unwrap())
    }
    for a in &all {
        assert!(a.notes.is_empty(), "{:?}", a.notes);
        assert!((a.length - 1.0).abs() < 1e-9, "{}", a.length);
        // at rest: as it lies; the shape not yet
        let v = places(a, 0.0);
        assert!(has(&v, [0.0, 2.0, 0.0]) && has(&v, [0.1, 2.0, 0.0]) && has(&v, [0.0, 0.5, 0.0]), "{v:?}");
        // B has turned by 90 degrees about z, about where it is (0, 1, 0); A stands; the shape is whole
        let v = places(a, 1.0);
        assert!(has(&v, [-1.0, 1.0, 0.0]) && has(&v, [-1.0, 1.1, 0.0]) && has(&v, [0.0, 0.5, 5.0]), "{v:?}");
        // half way, half of the shape
        let v = places(a, 0.5);
        let s = std::f64::consts::FRAC_1_SQRT_2;
        assert!(has(&v, [-s, 1.0 + s, 0.0]) && has(&v, [0.0, 0.5, 2.5]), "{v:?}")
    }
    std::fs::remove_dir_all(&d).unwrap();
}
/// Layers below, references, inherited classes and the variants that are chosen are what OpenUSD composes of them (`usdcat --flatten`).
#[test]
fn what_is_composed_is_what_usd_composes() {
    let ours = read::load(&files().join("top.usda")).unwrap();
    assert!(ours.notes.is_empty(), "{:?}", ours.notes);
    let mut v = places(&ours, 0.0);
    // what each part holds: a box of 0.5 four below, a box of 1 moved by 1, a ball of 0.25 at (5, 3, 0), the ball of the variant that is chosen, twice as large
    let lo = |v: &[V], f: &dyn Fn(&V) -> bool| v.iter().filter(|p| f(p)).fold([f64::MAX; 3], |a, p| std::array::from_fn(|k| a[k].min(p[k])));
    assert!(near(lo(&v, &|p| p[1] < -2.0), [-0.25, -4.25, -0.25]), "{:?}", lo(&v, &|p| p[1] < -2.0));
    assert!(near(lo(&v, &|p| p[0] > 0.4 && p[0] < 2.0 && p[1].abs() <= 0.5 && p[2].abs() <= 0.5), [0.5, -0.5, -0.5]));
    assert!(v.iter().filter(|p| p[0] > 4.0).all(|p| ((p[0] - 5.0).powi(2) + (p[1] - 3.0).powi(2) + p[2] * p[2]).sqrt() < 0.26));
    // (the class says in which order: its scale alone, as usdcat has it too)
    assert!(v.iter().filter(|p| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt() > 1.5).count() > 100);
    let d = temp("flat");
    if usdcat(&["--flatten", files().join("top.usda").to_str().unwrap(), "-o", d.join("flat.usda").to_str().unwrap()]) {
        let key = |p: &V| p.map(|x| (x * 1e4).round() as i64);
        let same = |mut v: Vec<V>, mut w: Vec<V>, what: &str| {
            v.sort_by_key(key);
            w.sort_by_key(key);
            assert_eq!(v.len(), w.len(), "{what}");
            assert!(v.iter().zip(&w).all(|(a, b)| near(*a, *b)), "{what}")
        };
        same(v.clone(), places(&read::load(&d.join("flat.usda")).unwrap(), 0.0), "text");
        // the same layer as binary USD, beside the same files
        for f in ["part.usda", "below.usda"] {
            std::fs::copy(files().join(f), d.join(f)).unwrap();
        }
        assert!(usdcat(&[files().join("top.usda").to_str().unwrap(), "-o", d.join("top.usdc").to_str().unwrap()]));
        let b = read::load(&d.join("top.usdc")).unwrap();
        assert!(b.notes.is_empty(), "{:?}", b.notes);
        same(v, places(&b, 0.0), "binary")
    }
    std::fs::remove_dir_all(&d).unwrap();
}
/// UsdGeomPointInstancer: a copy of its prototype at each point, turned and scaled as it says, those that are hidden not; the prototypes themselves are not seen.
#[test]
fn instancers_copy_their_prototypes() {
    let t = r#"#usda 1.0
def PointInstancer "I"
{
    point3f[] positions = [(10, 0, 0), (20, 0, 0), (30, 0, 0), (40, 0, 0)]
    quath[] orientations = [(1, 0, 0, 0), (0.70710678, 0, 0, 0.70710678), (1, 0, 0, 0), (1, 0, 0, 0)]
    float3[] scales = [(1, 1, 1), (1, 1, 1), (2, 2, 2), (1, 1, 1)]
    int[] protoIndices = [0, 0, 1, 0]
    int64[] invisibleIds = [3]
    rel prototypes = [</I/Protos/P>, </I/Protos/Q>]
    def Xform "Protos"
    {
        def Mesh "P"
        {
            point3f[] points = [(1, 0, 0), (1, 1, 0), (2, 0, 0)]
            int[] faceVertexCounts = [3]
            int[] faceVertexIndices = [0, 1, 2]
        }
        def Xform "Q"
        {
            def Mesh "R"
            {
                point3f[] points = [(0, 0, 1), (0, 1, 1), (1, 0, 1)]
                int[] faceVertexCounts = [3]
                int[] faceVertexIndices = [0, 1, 2]
            }
        }
    }
}
"#;
    let a = read::parse(t.as_bytes(), "usda", None).unwrap();
    let v = places(&a, 0.0);
    assert_eq!(v.len(), 9, "{v:?}");
    assert!(has(&v, [11.0, 0.0, 0.0]) && has(&v, [20.0, 1.0, 0.0]) && has(&v, [19.0, 1.0, 0.0]) && has(&v, [30.0, 0.0, 2.0]) && has(&v, [32.0, 0.0, 2.0]), "{v:?}");
    assert!(!v.iter().any(|p| p[0] > 39.0 || p[0] < 9.0), "{v:?}");
}
/// Shapes that are blended, of FBX files of Maya, 3ds Max and Blender (test data of ufbx, MIT, under target/scratch/j14), are where the OBJ of the same moment has them.
#[test]
fn shapes_of_others_are_blended() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/j14/ufbx/data");
    if !dir.is_dir() {
        pn_base::skips::missing("files of target/scratch/j14");
        return;
    }
    let mut bad = vec![];
    let mut n = 0;
    for (f, o, frame) in [
        ("maya_blend_inbetween_7500_ascii.fbx", "maya_blend_inbetween_1.obj", 1.0),
        ("maya_blend_inbetween_7500_binary.fbx", "maya_blend_inbetween_30.obj", 30.0),
        ("maya_blend_inbetween_7500_ascii.fbx", "maya_blend_inbetween_65.obj", 65.0),
        ("maya_blend_inbetween_7500_ascii.fbx", "maya_blend_inbetween_120.obj", 120.0),
        ("blender_331_static_blend_shape_7400_binary.fbx", "blender_331_static_blend_shape.obj", 0.0),
        ("blender440_shape_weight_anim_7400_binary.fbx", "blender440_shape_weight_anim_15.obj", 15.0),
        ("blender440_shape_weight_anim_7400_binary.fbx", "blender440_shape_weight_anim_25.obj", 25.0),
    ] {
        let (Ok(a), Ok(b)) = (read::load(&dir.join(f)), read::load(&dir.join(o))) else { continue };
        n += 1;
        let (got, want) = (places(&a, frame / 24.0), places(&b, 0.0));
        let worst = got.iter().map(|p| want.iter().map(|q| (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>()).fold(f64::MAX, f64::min).sqrt()).fold(0.0, f64::max);
        if worst > 1e-3 {
            bad.push(format!("{f} at {frame}: {worst}"))
        }
    }
    assert!(n > 4 && bad.is_empty(), "{n}: {bad:?}");
}
