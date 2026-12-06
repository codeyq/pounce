//! Two things of FBX that were held only by files of others (ufbx's test data, which is not on every Mac), here held by files written in the test:
//! what a curve does before its first key and behind its last, and where the places of a skin lie that no bone holds.
use pn_three::math::{M34, V};
use pn_three::read::{self, Asset};

const HEAD: &str = "; FBX 7.4.0 project file\nFBXHeaderExtension:  {\n\tFBXHeaderVersion: 1003\n\tFBXVersion: 7400\n}\nObjects:  {\n";
const TRIANGLE: &str = "\tGeometry: 1, \"Geometry::\", \"Mesh\" {\n\t\tVertices: *9 {\n\t\t\ta: 0,0,0,1,0,0,0,1,0\n\t\t}\n\t\tPolygonVertexIndex: *3 {\n\t\t\ta: 0,1,-3\n\t\t}\n\t}\n";
const SECOND: i64 = 46_186_158_000;

/// Places of everything that is seen, in the axes of the file (a skin without a place where it was bound is in them already).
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
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-6)
}

/// A part whose x goes from 0 at 1 s to 10 at 2 s, straight, and does before and behind that what `pre` and `post` say (each the body of a
/// Pre-Extrapolation or Post-Extrapolation node; empty: no such node).
fn curve_file(pre: &str, post: &str) -> String {
    let beyond = |name: &str, body: &str| if body.is_empty() { String::new() } else { format!("\t\t{name}:  {{\n{body}\t\t}}\n") };
    format!(
        "{HEAD}{TRIANGLE}\tModel: 2, \"Model::M\", \"Mesh\" {{\n\t\tVersion: 232\n\t}}\n\tAnimationStack: 3, \"AnimStack::Take\", \"\" {{\n\t}}\n\tAnimationLayer: 4, \"AnimLayer::L\", \"\" {{\n\t}}\n\tAnimationCurveNode: 5, \"AnimCurveNode::T\", \"\" {{\n\t\tProperties70:  {{\n\t\t\tP: \"d|X\", \"Number\", \"\", \"A\",0\n\t\t\tP: \"d|Y\", \"Number\", \"\", \"A\",0\n\t\t\tP: \"d|Z\", \"Number\", \"\", \"A\",0\n\t\t}}\n\t}}\n\tAnimationCurve: 6, \"AnimCurve::\", \"\" {{\n\t\tKeyTime: *2 {{\n\t\t\ta: {},{}\n\t\t}}\n\t\tKeyValueFloat: *2 {{\n\t\t\ta: 0,10\n\t\t}}\n\t\tKeyAttrFlags: *1 {{\n\t\t\ta: 4\n\t\t}}\n\t\tKeyAttrDataFloat: *4 {{\n\t\t\ta: 0,0,0,0\n\t\t}}\n\t\tKeyAttrRefCount: *1 {{\n\t\t\ta: 2\n\t\t}}\n{}{}\t}}\n}}\nConnections:  {{\n\tC: \"OO\",1,2\n\tC: \"OO\",2,0\n\tC: \"OO\",4,3\n\tC: \"OO\",5,4\n\tC: \"OP\",5,2, \"Lcl Translation\"\n\tC: \"OP\",6,5, \"d|X\"\n}}\n",
        SECOND,
        SECOND * 2,
        beyond("Pre-Extrapolation", pre),
        beyond("Post-Extrapolation", post)
    )
}
/// Before the first key and behind the last (Autodesk FBX SDK, FbxAnimCurveBase::EExtrapolationType: eConstant, eRepetition, eMirrorRepetition,
/// eKeepSlope, eRelativeRepetition, and the count of repetitions; written as the letters C, R, M, K, A and a number of times, as ufbx reads them, MIT):
/// it stands at the value of the key; it goes on as it came; the curve again; again, the other way round every second time; again, each time from where the
/// one before ended. With a count, so many times, and then it stands where the last one ended. Of a curve from 0 at 1 s to 10 at 2 s, straight.
#[test]
fn what_lies_before_and_behind_the_keys_of_a_curve() {
    let kind = |k: &str| format!("\t\t\tType: \"{k}\"\n");
    let times = |k: &str, n: i32| format!("\t\t\tType: \"{k}\"\n\t\t\tRepetition: {n}\n");
    let cases: Vec<(&str, String, String, Vec<(f64, f64)>)> = vec![
        ("nothing said", String::new(), String::new(), vec![(0.25, 0.0), (2.75, 10.0)]),
        ("constant", kind("C"), kind("C"), vec![(0.25, 0.0), (0.75, 0.0), (2.75, 10.0), (5.0, 10.0)]),
        ("keeps its slope", kind("K"), kind("K"), vec![(0.25, -7.5), (0.75, -2.5), (2.25, 12.5), (3.5, 25.0)]),
        ("again", kind("R"), kind("R"), vec![(0.25, 2.5), (0.75, 7.5), (2.25, 2.5), (3.75, 7.5), (10.5, 5.0)]),
        ("mirrored", kind("M"), kind("M"), vec![(0.25, 7.5), (0.75, 2.5), (2.25, 7.5), (2.75, 2.5), (3.25, 2.5), (3.75, 7.5)]),
        ("again from where it ended", kind("A"), kind("A"), vec![(0.25, -7.5), (0.75, -2.5), (2.25, 12.5), (3.75, 27.5)]),
        ("again twice", String::new(), times("R", 2), vec![(2.25, 2.5), (3.25, 2.5), (3.75, 7.5), (4.5, 10.0), (9.0, 10.0)]),
        ("mirrored once", String::new(), times("M", 1), vec![(2.25, 7.5), (2.75, 2.5), (3.5, 0.0), (9.0, 0.0)]),
        // (the letter as its number, as binary files have it)
        ("again, its letter as a number", "\t\t\tType: 82\n".into(), String::new(), vec![(0.25, 2.5), (0.75, 7.5)]),
    ];
    let mut bad = vec![];
    for (what, pre, post, at) in &cases {
        let a = read::parse(curve_file(pre, post).as_bytes(), "fbx", None).unwrap_or_else(|e| panic!("{what}: {e:#}"));
        let m = a.parts.iter().position(|p| p.name == "M").unwrap();
        // (between the keys as it is)
        for (t, want) in at.iter().chain(&[(1.5, 5.0)]) {
            let x = a.places(*t)[m].col(3)[0];
            if (x - want).abs() > 1e-6 {
                bad.push(format!("{what}: at {t} s x is {x}, not {want}"))
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// A square in a part G/M, M moved and turned and its mesh moved and scaled within it (GeometricTranslation, GeometricScaling), held by a skin whose one
/// bone B holds two of its corners; the other two no bone holds.
fn skin_file() -> String {
    format!(
        "{HEAD}\tGeometry: 1, \"Geometry::\", \"Mesh\" {{\n\t\tVertices: *12 {{\n\t\t\ta: 0,0,0,1,0,0,0,1,0,1,1,0\n\t\t}}\n\t\tPolygonVertexIndex: *6 {{\n\t\t\ta: 0,1,-3,1,3,-3\n\t\t}}\n\t}}\n\tModel: 2, \"Model::G\", \"Null\" {{\n\t\tProperties70:  {{\n\t\t\tP: \"Lcl Translation\", \"Lcl Translation\", \"\", \"A\",0,0,-3\n\t\t\tP: \"Lcl Rotation\", \"Lcl Rotation\", \"\", \"A\",0,30,0\n\t\t}}\n\t}}\n\tModel: 3, \"Model::M\", \"Mesh\" {{\n\t\tProperties70:  {{\n\t\t\tP: \"Lcl Translation\", \"Lcl Translation\", \"\", \"A\",5,0,0\n\t\t\tP: \"Lcl Rotation\", \"Lcl Rotation\", \"\", \"A\",0,0,90\n\t\t\tP: \"GeometricTranslation\", \"Vector3D\", \"Vector\", \"\",0,0,1\n\t\t\tP: \"GeometricScaling\", \"Vector3D\", \"Vector\", \"\",2,2,2\n\t\t}}\n\t}}\n\tModel: 4, \"Model::B\", \"LimbNode\" {{\n\t\tProperties70:  {{\n\t\t\tP: \"Lcl Translation\", \"Lcl Translation\", \"\", \"A\",0,10,0\n\t\t}}\n\t}}\n\tDeformer: 5, \"Deformer::\", \"Skin\" {{\n\t}}\n\tDeformer: 6, \"SubDeformer::\", \"Cluster\" {{\n\t\tIndexes: *2 {{\n\t\t\ta: 0,1\n\t\t}}\n\t\tWeights: *2 {{\n\t\t\ta: 1,1\n\t\t}}\n\t\tTransform: *16 {{\n\t\t\ta: 1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1\n\t\t}}\n\t\tTransformLink: *16 {{\n\t\t\ta: 1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1\n\t\t}}\n\t}}\n}}\nConnections:  {{\n\tC: \"OO\",1,3\n\tC: \"OO\",3,2\n\tC: \"OO\",2,0\n\tC: \"OO\",4,0\n\tC: \"OO\",5,1\n\tC: \"OO\",6,5\n\tC: \"OO\",4,6\n}}\n"
    )
}
/// A place that no bone holds lies where the mesh lies: the transform of its part in the world times the mesh's own (FBX SDK, the sample ViewScene,
/// ComputeLinearDeformation: a place without weight is not deformed, and the mesh is drawn at its node's place in the world times its geometric transform).
/// Those that the bone holds go with it (bound where it and the mesh were at the beginning: both Transform and TransformLink are the identity).
#[test]
fn places_that_no_bone_holds_lie_where_the_mesh_is() {
    let a = read::parse(skin_file().as_bytes(), "fbx", None).unwrap();
    let got = places(&a, 0.0);
    assert_eq!(got.len(), 6, "{got:?}");
    // M in the world: G (moved to z = -3, turned 30 degrees about y), then M (moved to x = 5, turned 90 degrees about z); the mesh moved by z = 1 and twice as
    // large within M
    let (s, c) = 30f64.to_radians().sin_cos();
    let g = |p: V| [c * p[0] + s * p[2], p[1], -s * p[0] + c * p[2] - 3.0];
    let m = |p: V| g([5.0 - p[1], p[0], p[2]]);
    let mesh = |p: V| m([2.0 * p[0], 2.0 * p[1], 2.0 * p[2] + 1.0]);
    let bone = |p: V| [2.0 * p[0], 2.0 * p[1] + 10.0, 2.0 * p[2] + 1.0];
    let mut bad = vec![];
    for (what, p, want) in [
        ("held", [0.0, 0.0, 0.0], bone([0.0, 0.0, 0.0])),
        ("held", [1.0, 0.0, 0.0], bone([1.0, 0.0, 0.0])),
        ("not held", [0.0, 1.0, 0.0], mesh([0.0, 1.0, 0.0])),
        ("not held", [1.0, 1.0, 0.0], mesh([1.0, 1.0, 0.0])),
    ] {
        if !got.iter().any(|q| near(*q, want)) {
            bad.push(format!("{what} {p:?}: not at {want:?}"))
        }
    }
    assert!(bad.is_empty(), "{bad:#?}\nthe places: {got:?}");
}
