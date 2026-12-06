//! Scales that are handed down, or not, in FBX: the InheritType of a Model (0 RrSs, 1 RSrs, 2 Rrs; Maya's joints that compensate the scale of the segment
//! above them are written as Rrs). A file written here, held to the matrices that Autodesk's formulas give, without files of others:
//! - a part in its parent (FBX SDK documentation, "Computing transformation matrix"): T * Roff * Rp * Rpre * R * Rpost⁻¹ * Rp⁻¹ * Soff * Sp * S * Sp⁻¹,
//!   its turns of order XYZ, R = Rz * Ry * Rx (FbxEuler::eOrderXYZ, x first);
//! - a part in the world (FBX SDK reference, FbxTransform::EInheritType, and the SDK's sample Transformations, CalculateGlobalTransform): its place is the whole
//!   transform of its parent applied to its own translation (with pivots and offsets); its turn and scale are, with GR and GS the turn and scale of the parent
//!   in the world, LS the parent's own scale, r and s those of the part:
//!     RrSs (0)  GR * r * GS * s           "scaling of parent is applied in the child world after the local child rotation"
//!     RSrs (1)  GR * GS * r * s           "scaling of parent is applied in the parent world" (matrices as they are multiplied)
//!     Rrs  (2)  GR * r * (GS / LS) * s    "scaling of parent does not affect the scaling of children": the parent's own scale is taken out of its scale in the world
//!   GR and GS are those of a parent whose matrix is a turn times a scale along its axes; below a parent that is sheared (RSrs under a scale that is not the
//!   same along all axes) the formulas of 0 and 2 have no one answer, and this file has no such part.
use pn_three::read::{self, Asset};

type V = [f64; 3];
type M3 = [[f64; 3]; 3];
/// A turn and scale, and a place: x' = m x + t.
#[derive(Copy, Clone, Debug)]
struct Aff {
    m: M3,
    t: V,
}
fn mm(a: &M3, b: &M3) -> M3 {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}
fn mv(a: &M3, v: V) -> V {
    std::array::from_fn(|i| (0..3).map(|k| a[i][k] * v[k]).sum())
}
fn diag(s: V) -> M3 {
    std::array::from_fn(|i| std::array::from_fn(|j| if i == j { s[i] } else { 0.0 }))
}
const ID: M3 = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
impl Aff {
    fn of(m: M3) -> Aff {
        Aff { m, t: [0.0; 3] }
    }
    fn moved(t: V) -> Aff {
        Aff { m: ID, t }
    }
    fn then(&self, o: &Aff) -> Aff {
        let p = mv(&self.m, o.t);
        Aff { m: mm(&self.m, &o.m), t: std::array::from_fn(|i| self.t[i] + p[i]) }
    }
    fn point(&self, v: V) -> V {
        let p = mv(&self.m, v);
        std::array::from_fn(|i| p[i] + self.t[i])
    }
}
/// R = Rz * Ry * Rx, degrees.
fn turn(deg: V) -> M3 {
    let [x, y, z] = deg.map(f64::to_radians);
    let rx = [[1.0, 0.0, 0.0], [0.0, x.cos(), -x.sin()], [0.0, x.sin(), x.cos()]];
    let ry = [[y.cos(), 0.0, y.sin()], [0.0, 1.0, 0.0], [-y.sin(), 0.0, y.cos()]];
    let rz = [[z.cos(), -z.sin(), 0.0], [z.sin(), z.cos(), 0.0], [0.0, 0.0, 1.0]];
    mm(&rz, &mm(&ry, &rx))
}
struct Node {
    name: &'static str,
    parent: Option<usize>,
    inherit: u8,
    at: V,
    turn: V,
    scale: V,
    rotation_pivot: V,
    scaling_pivot: V,
}
fn node(name: &'static str, parent: Option<usize>, inherit: u8, at: V, turn: V, scale: V) -> Node {
    Node { name, parent, inherit, at, turn, scale, rotation_pivot: [0.0; 3], scaling_pivot: [0.0; 3] }
}
/// A parent scaled 2 (going to 4 in a second) by 1 by 0.5 and turned, children of each kind, their children of each kind where the formulas have one answer,
/// and one below those.
fn nodes() -> Vec<Node> {
    vec![
        node("P", None, 1, [1.0, 2.0, 3.0], [10.0, 20.0, 30.0], [2.0, 1.0, 0.5]),
        node("A", Some(0), 0, [1.0, -1.0, 2.0], [30.0, 0.0, 45.0], [1.0, 3.0, 1.0]),
        node("B", Some(0), 1, [0.5, 1.0, 0.0], [0.0, 40.0, 0.0], [1.0, 1.0, 2.0]),
        Node { rotation_pivot: [0.0, 1.0, 0.0], ..node("C", Some(0), 2, [2.0, 0.0, 1.0], [15.0, -25.0, 60.0], [0.5, 2.0, 1.0]) },
        node("AA", Some(1), 2, [0.0, 1.0, 0.0], [0.0, 0.0, -30.0], [2.0, 1.0, 1.0]),
        Node { scaling_pivot: [0.5, 0.0, 0.0], ..node("AB", Some(1), 0, [1.0, 0.0, 0.0], [20.0, 10.0, 0.0], [1.0, 1.0, 3.0]) },
        node("AC", Some(1), 1, [0.0, 0.0, 1.0], [0.0, 30.0, 0.0], [1.0, 2.0, 1.0]),
        node("CA", Some(3), 0, [1.0, 1.0, 1.0], [45.0, 0.0, 0.0], [1.0, 1.0, 2.0]),
        node("CB", Some(3), 2, [-1.0, 0.0, 0.0], [0.0, 0.0, 90.0], [3.0, 1.0, 1.0]),
        node("BA", Some(2), 1, [0.0, 2.0, 0.0], [5.0, 5.0, 5.0], [1.0, 0.5, 1.0]),
        node("AAA", Some(4), 2, [1.0, 0.0, 0.0], [0.0, 15.0, 0.0], [1.0, 1.0, 1.0]),
    ]
}
/// The scale of P along x at a moment: 2 at 0, 4 at 1 s, straight between.
fn px(t: f64) -> f64 {
    2.0 + 2.0 * t.clamp(0.0, 1.0)
}
const SECOND: i64 = 46_186_158_000;
fn file(nodes: &[Node]) -> String {
    let v = |v: V| format!("{},{},{}", v[0], v[1], v[2]);
    let mut models = String::new();
    let mut links = String::new();
    for (i, n) in nodes.iter().enumerate() {
        let id = 10 + i;
        models += &format!(
            "\tModel: {id}, \"Model::{}\", \"Null\" {{\n\t\tVersion: 232\n\t\tProperties70:  {{\n\t\t\tP: \"InheritType\", \"enum\", \"\", \"\",{}\n\t\t\tP: \"Lcl Translation\", \"Lcl Translation\", \"\", \"A\",{}\n\t\t\tP: \"Lcl Rotation\", \"Lcl Rotation\", \"\", \"A\",{}\n\t\t\tP: \"Lcl Scaling\", \"Lcl Scaling\", \"\", \"A\",{}\n\t\t\tP: \"RotationPivot\", \"Vector3D\", \"Vector\", \"\",{}\n\t\t\tP: \"ScalingPivot\", \"Vector3D\", \"Vector\", \"\",{}\n\t\t}}\n\t}}\n",
            n.name,
            n.inherit,
            v(n.at),
            v(n.turn),
            v(n.scale),
            v(n.rotation_pivot),
            v(n.scaling_pivot)
        );
        links += &format!("\tC: \"OO\",{id},{}\n", n.parent.map_or(0, |p| 10 + p));
    }
    // a triangle on P (a file of nothing that can be seen is refused); P's scale along x from 2 to 4 in a second
    format!(
        "; FBX 7.4.0 project file\nFBXHeaderExtension:  {{\n\tFBXHeaderVersion: 1003\n\tFBXVersion: 7400\n}}\nObjects:  {{\n\tGeometry: 9, \"Geometry::\", \"Mesh\" {{\n\t\tVertices: *9 {{\n\t\t\ta: 0,0,0,1,0,0,0,1,0\n\t\t}}\n\t\tPolygonVertexIndex: *3 {{\n\t\t\ta: 0,1,-3\n\t\t}}\n\t}}\n{models}\tAnimationStack: 100, \"AnimStack::Take\", \"\" {{\n\t}}\n\tAnimationLayer: 101, \"AnimLayer::L\", \"\" {{\n\t}}\n\tAnimationCurveNode: 102, \"AnimCurveNode::S\", \"\" {{\n\t\tProperties70:  {{\n\t\t\tP: \"d|X\", \"Number\", \"\", \"A\",2\n\t\t\tP: \"d|Y\", \"Number\", \"\", \"A\",1\n\t\t\tP: \"d|Z\", \"Number\", \"\", \"A\",0.5\n\t\t}}\n\t}}\n\tAnimationCurve: 103, \"AnimCurve::\", \"\" {{\n\t\tKeyTime: *2 {{\n\t\t\ta: 0,{SECOND}\n\t\t}}\n\t\tKeyValueFloat: *2 {{\n\t\t\ta: 2,4\n\t\t}}\n\t\tKeyAttrFlags: *1 {{\n\t\t\ta: 4\n\t\t}}\n\t\tKeyAttrDataFloat: *4 {{\n\t\t\ta: 0,0,0,0\n\t\t}}\n\t\tKeyAttrRefCount: *1 {{\n\t\t\ta: 2\n\t\t}}\n\t}}\n}}\nConnections:  {{\n\tC: \"OO\",9,10\n{links}\tC: \"OO\",101,100\n\tC: \"OO\",102,101\n\tC: \"OP\",102,10, \"Lcl Scaling\"\n\tC: \"OP\",103,102, \"d|X\"\n}}\n"
    )
}
/// Where a part is in the world, and its turn and scale there (None: sheared), and its own scale.
#[derive(Copy, Clone, Debug)]
struct World {
    x: Aff,
    turn: M3,
    scale: Option<V>,
    own: V,
}
/// The world of every part by the formulas above, as if every part were of the kind `how` gives it; None where one of 0 or 2 lies below a sheared parent.
fn worlds(nodes: &[Node], t: f64, how: &dyn Fn(usize) -> u8) -> Option<Vec<World>> {
    let mut out: Vec<World> = vec![];
    for (i, n) in nodes.iter().enumerate() {
        let s = if i == 0 { [px(t), n.scale[1], n.scale[2]] } else { n.scale };
        let r = turn(n.turn);
        let (rp, sp) = (n.rotation_pivot, n.scaling_pivot);
        let neg = |v: V| v.map(|x| -x);
        // T * Rp * R * Rp⁻¹ * Sp * S * Sp⁻¹ (no offsets, no turns before or after)
        let local =
            [Aff::moved(n.at), Aff::moved(rp), Aff::of(r), Aff::moved(neg(rp)), Aff::moved(sp), Aff::of(diag(s)), Aff::moved(neg(sp))]
                .iter()
                .fold(Aff::of(ID), |m, s| m.then(s));
        let w = match n.parent {
            None => World { x: local, turn: r, scale: Some(s), own: s },
            Some(p) => {
                let up = out[p];
                let place = up.x.point(local.t);
                let (m, turn, scale) = match how(i) {
                    0 => {
                        let gs = up.scale?;
                        let g: V = std::array::from_fn(|k| gs[k] * s[k]);
                        let turn = mm(&up.turn, &r);
                        (mm(&turn, &diag(g)), turn, Some(g))
                    }
                    2 => {
                        let gs = up.scale?;
                        let g: V = std::array::from_fn(|k| gs[k] / up.own[k] * s[k]);
                        let turn = mm(&up.turn, &r);
                        (mm(&turn, &diag(g)), turn, Some(g))
                    }
                    _ => {
                        let m = mm(&up.x.m, &mm(&r, &diag(s)));
                        // (a turn times a scale along its axes again where the parent's scale is the same along all of them)
                        let same = up.scale.filter(|g| (g[0] - g[1]).abs() < 1e-12 && (g[1] - g[2]).abs() < 1e-12);
                        (m, mm(&up.turn, &r), same.map(|g| std::array::from_fn(|k| g[k] * s[k])))
                    }
                };
                World { x: Aff { m, t: place }, turn, scale, own: s }
            }
        };
        out.push(w)
    }
    Some(out)
}
fn apart(a: &Aff, b: &Aff) -> f64 {
    let mut d = 0.0f64;
    for i in 0..3 {
        d = d.max((a.t[i] - b.t[i]).abs());
        for j in 0..3 {
            d = d.max((a.m[i][j] - b.m[i][j]).abs())
        }
    }
    d
}
fn read_of(a: &Asset, t: f64, name: &str) -> Aff {
    let i = a.parts.iter().position(|p| p.name == name).unwrap_or_else(|| panic!("no part {name}"));
    let m = a.places(t)[i];
    Aff { m: std::array::from_fn(|r| std::array::from_fn(|c| m.0[r][c])), t: m.col(3) }
}
/// Every part where the formula of its InheritType puts it, at three moments of its parent's scale.
#[test]
fn scales_are_handed_down_as_inherit_type_says() {
    let n = nodes();
    let a = read::parse(file(&n).as_bytes(), "fbx", None).unwrap();
    assert!(a.notes.is_empty(), "{:?}", a.notes);
    let mut bad = vec![];
    for t in [0.0, 0.5, 1.0] {
        let want = worlds(&n, t, &|i| n[i].inherit).expect("every part has one answer");
        for (i, w) in want.iter().enumerate() {
            let got = read_of(&a, t, n[i].name);
            let d = apart(&got, &w.x);
            if d > 1e-9 {
                bad.push(format!("{} (InheritType {}) at {t} s: {d:.4} apart\n got  {got:?}\n want {:?}", n[i].name, n[i].inherit, w.x))
            }
        }
    }
    assert!(bad.is_empty(), "{} of {}:\n{}", bad.len(), n.len() * 3, bad.join("\n"));
}
/// The file holds what it is meant to: every part below P is far from where either of the other two kinds would put it (where that kind has an answer
/// there), so a reader that took one kind for another is seen.
#[test]
fn the_three_kinds_are_apart_in_this_file() {
    let n = nodes();
    for t in [0.0, 1.0] {
        let own = worlds(&n, t, &|i| n[i].inherit).expect("every part has one answer");
        for (i, node) in n.iter().enumerate().skip(1) {
            for other in [0u8, 1, 2].into_iter().filter(|k| *k != node.inherit) {
                // (where the other kind has no one answer, it is not a kind that a reader could take for this one here)
                let Some(w) = worlds(&n, t, &|j| if j == i { other } else { n[j].inherit }) else { continue };
                let d = apart(&w[i].x, &own[i].x);
                assert!(d > 0.05, "{} as {other} at {t} s: only {d} apart", node.name);
            }
        }
    }
}
