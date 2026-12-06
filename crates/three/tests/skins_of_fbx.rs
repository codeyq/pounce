//! Skins of FBX whose places are moved by dual quaternions (SkinningType "DualQuaternion"), or by so much of them as each place says ("Blend", BlendWeights):
//! a limb that bends keeps its thickness (L. Kavan and others, Geometric Skinning with Approximate Dual Quaternion Blending, 2008). Held against a file made here,
//! and against what Maya made of the files of ufbx's tests (MIT, target/scratch/j14/ufbx/data; without them that part is skipped).
use pn_three::math::{M34, V, len};
use pn_three::read::{self, Asset};
use std::path::Path;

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
/// A triangle at 1, 2 and (1, 1) from the joint, held half by a bone that stands and half by one turned so many degrees about z.
fn file(kind: &str, blend: &str, turn: f64) -> String {
    file_with(kind, blend, &format!("\t\t\tP: \"Lcl Rotation\", \"Lcl Rotation\", \"\", \"A\",0,0,{turn}\n"))
}
/// The same, the second bone as the lines of its Properties70 say.
fn file_with(kind: &str, blend: &str, b: &str) -> String {
    let cluster = |id: u32| {
        format!(
            "\tDeformer: {id}, \"SubDeformer::\", \"Cluster\" {{\n\t\tIndexes: *3 {{\n\t\t\ta: 0,1,2\n\t\t}}\n\t\tWeights: *3 {{\n\t\t\ta: 0.5,0.5,0.5\n\t\t}}\n\t\tTransform: *16 {{\n\t\t\ta: 1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1\n\t\t}}\n\t\tTransformLink: *16 {{\n\t\t\ta: 1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1\n\t\t}}\n\t}}\n"
        )
    };
    format!(
        "; FBX 7.4.0 project file\nFBXHeaderExtension:  {{\n\tFBXHeaderVersion: 1003\n\tFBXVersion: 7400\n}}\nObjects:  {{\n\tGeometry: 1, \"Geometry::\", \"Mesh\" {{\n\t\tVertices: *9 {{\n\t\t\ta: 1,0,0,2,0,0,1,1,0\n\t\t}}\n\t\tPolygonVertexIndex: *3 {{\n\t\t\ta: 0,1,-3\n\t\t}}\n\t}}\n\tModel: 2, \"Model::M\", \"Mesh\" {{\n\t}}\n\tModel: 3, \"Model::A\", \"LimbNode\" {{\n\t}}\n\tModel: 4, \"Model::B\", \"LimbNode\" {{\n\t\tProperties70:  {{\n{b}\t\t}}\n\t}}\n\tDeformer: 5, \"Deformer::\", \"Skin\" {{\n\t\tSkinningType: \"{kind}\"\n{blend}\t}}\n{}{}}}\nConnections:  {{\n\tC: \"OO\",1,2\n\tC: \"OO\",2,0\n\tC: \"OO\",3,0\n\tC: \"OO\",4,0\n\tC: \"OO\",5,1\n\tC: \"OO\",6,5\n\tC: \"OO\",7,5\n\tC: \"OO\",3,6\n\tC: \"OO\",4,7\n}}\n",
        cluster(6),
        cluster(7)
    )
}
/// Where the three places go: as far from the joint as they were (dual quaternions: turned half as far, the short way), or nearer (matrices: the mean of the two).
#[test]
fn a_skin_of_dual_quaternions_keeps_its_thickness() {
    let about = |p: V, deg: f64| -> V {
        let (s, c) = deg.to_radians().sin_cos();
        [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]]
    };
    let from: [V; 3] = [[1., 0., 0.], [2., 0., 0.], [1., 1., 0.]];
    let mut bad = vec![];
    // (190 degrees are 170 the other way: half of that is -85)
    for (turn, short) in [(90.0, 90.0), (190.0, -170.0)] {
        let dq = |p: V| about(p, short * 0.5);
        let linear = |p: V| -> V { std::array::from_fn(|k| (p[k] + about(p, turn)[k]) * 0.5) };
        for (kind, blend, how) in [
            ("DualQuaternion", "", [1.0; 3]),
            ("Linear", "", [0.0; 3]),
            ("Rigid", "", [0.0; 3]),
            // every place as it says: matrices, dual quaternions, half and half
            ("Blend", "\t\tIndexes: *3 {\n\t\t\ta: 0,1,2\n\t\t}\n\t\tBlendWeights: *3 {\n\t\t\ta: 0,1,0.5\n\t\t}\n", [0.0, 1.0, 0.5]),
        ] {
            let kind = &format!("{kind} turned {turn}");
            let a = read::parse(file(kind.split(' ').next().unwrap(), blend, turn).as_bytes(), "fbx", None)
                .unwrap_or_else(|e| panic!("{kind}: {e:#}"));
            let got = places(&a, 0.0);
            assert_eq!(got.len(), 3, "{kind}");
            for (k, p) in from.iter().enumerate() {
                let (d, l) = (dq(*p), linear(*p));
                let want: V = std::array::from_fn(|i| d[i] * how[k] + l[i] * (1.0 - how[k]));
                let q = got.iter().copied().min_by(|a, b| len(sub(*a, want)).total_cmp(&len(sub(*b, want)))).unwrap();
                if len(sub(q, want)) > 1e-6 {
                    bad.push(format!("{kind}: {p:?} goes to {q:?}, not to {want:?} ({} from the joint, {} before)", len(q), len(*p)))
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Bones that move and scale as well as turn: the second one turns 90 degrees about the axis through (1, 0, 0) along z and moves 2 along it (a screw), and is
/// three times as long along its own x. Dual quaternions take a place held half by each half way along the screw, 45 degrees about the same axis and 1 along it
/// (Kavan and others 2008: the blend of two rigid transforms in equal parts is the screw motion half way between them), after the scale of each bone, blended
/// as numbers, here 2 along x (the same paper, of scale: applied first, blended linearly, then the dual quaternions of what is rigid). Matrices: the mean of
/// the two places.
#[test]
fn a_skin_of_dual_quaternions_moves_and_scales_as_its_bones_do() {
    let b = "\t\t\tP: \"Lcl Translation\", \"Lcl Translation\", \"\", \"A\",1,-1,2\n\t\t\tP: \"Lcl Rotation\", \"Lcl Rotation\", \"\", \"A\",0,0,90\n\t\t\tP: \"Lcl Scaling\", \"Lcl Scaling\", \"\", \"A\",3,1,1\n";
    let about = |p: V, deg: f64| -> V {
        let (s, c) = deg.to_radians().sin_cos();
        [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]]
    };
    let axis: V = [1.0, 0.0, 0.0];
    let dq = |p: V| -> V {
        let q = about(sub([2.0 * p[0], p[1], p[2]], axis), 45.0);
        [q[0] + axis[0], q[1] + axis[1], q[2] + axis[2] + 1.0]
    };
    let bone = |p: V| -> V {
        let q = about([3.0 * p[0], p[1], p[2]], 90.0);
        [q[0] + 1.0, q[1] - 1.0, q[2] + 2.0]
    };
    let linear = |p: V| -> V {
        let q = bone(p);
        std::array::from_fn(|k| (p[k] + q[k]) * 0.5)
    };
    let from: [V; 3] = [[1., 0., 0.], [2., 0., 0.], [1., 1., 0.]];
    let mut bad = vec![];
    for (kind, want) in [("DualQuaternion", &dq as &dyn Fn(V) -> V), ("Linear", &linear)] {
        let a = read::parse(file_with(kind, "", b).as_bytes(), "fbx", None).unwrap_or_else(|e| panic!("{kind}: {e:#}"));
        let got = places(&a, 0.0);
        assert_eq!(got.len(), 3, "{kind}");
        for p in from {
            let w = want(p);
            let q = got.iter().copied().min_by(|a, b| len(sub(*a, w)).total_cmp(&len(sub(*b, w)))).unwrap();
            if len(sub(q, w)) > 1e-6 {
                bad.push(format!("{kind}: {p:?} goes to {q:?}, not to {w:?}"))
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
/// The farthest that a place of one is from the nearest of the other.
fn far(a: &[V], b: &[V]) -> f64 {
    a.iter().map(|p| b.iter().map(|q| len(sub(*p, *q))).fold(f64::MAX, f64::min)).fold(0.0, f64::max)
}
/// What Maya made of its skins of dual quaternions, of both kinds and with scales (as OBJ, the frame in its name; 24 a second), is what is read. The OBJ of
/// synthetic_bind_to_root has no frame in its name: it is of frame 8, where the turn of its joint2 is the one written beside its curve (49.55 degrees).
#[test]
fn skins_of_dual_quaternions_of_others() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/j14/ufbx/data");
    if !dir.is_dir() {
        pn_base::skips::missing("files of target/scratch/j14/ufbx/data");
        return;
    }
    let mut bad = vec![];
    let mut n = 0;
    for (f, o, frame) in [
        ("maya_dual_quaternion_7500_ascii.fbx", "maya_dual_quaternion.obj", 0.0),
        ("maya_dual_quaternion_scale_7500_ascii.fbx", "maya_dual_quaternion_scale.obj", 0.0),
        ("maya_dq_weights_7500_ascii.fbx", "maya_dq_weights_10.obj", 10.0),
        ("maya_dq_weights_7500_binary.fbx", "maya_dq_weights_10.obj", 10.0),
        ("maya_dq_weights_7500_ascii.fbx", "maya_dq_weights_18.obj", 18.0),
        ("maya_dq_weights_7500_binary.fbx", "maya_dq_weights_18.obj", 18.0),
        ("synthetic_bind_to_root_7700_ascii.fbx", "synthetic_bind_to_root.obj", 8.0),
    ] {
        let (Ok(a), Ok(want)) = (read::load(&dir.join(f)), read::load(&dir.join(o))) else {
            bad.push(format!("{f} or {o} is not read"));
            continue;
        };
        let want = places(&want, 0.0);
        let got = places(&a, frame / 24.0);
        let size = want.iter().fold(([f64::MAX; 3], [f64::MIN; 3]), |m, p| {
            (std::array::from_fn(|k| m.0[k].min(p[k])), std::array::from_fn(|k| m.1[k].max(p[k])))
        });
        let size = (0..3).map(|k| size.1[k] - size.0[k]).fold(1e-9, f64::max);
        let e = far(&got, &want).max(far(&want, &got)) / size;
        eprintln!("{f} at frame {frame}: {e:.5} of its size, notes {:?}", a.notes);
        n += 1;
        // as judge14 holds files of others to their OBJ
        if e >= 0.002 {
            bad.push(format!("{f} at frame {frame}: {e:.4} of its size"))
        }
    }
    assert!(bad.is_empty(), "{n} pairs: {bad:#?}");
}
