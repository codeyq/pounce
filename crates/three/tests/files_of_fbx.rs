//! FBX files as others write them: lists whose numbers begin on the line after their colon (text), and binary files whose numbers have their bytes the other way
//! round (the byte after the 0x1a of the head is 1, as ufbx reads them, MIT; its test files maya_cube_big_endian_*). Both are read as the usual kind is.
use pn_three::math::{M34, V};
use pn_three::read::{self, Asset};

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
const WANT: [V; 3] = [[5.0, 6.0, 7.0], [6.0, 6.0, 7.0], [5.0, 7.0, 7.0]];

/// A triangle whose places begin on the line after `a:`, with a comment between, and a part moved to (5, 6, 7).
#[test]
fn lists_that_begin_on_the_next_line() {
    let t = "; FBX 7.7.0 project file\nFBXHeaderExtension:  {\n\tFBXVersion: 7700\n}\nObjects:  {\n\tGeometry: 1, \"Geometry::\", \"Mesh\" {\n\t\tVertices: *9 {\n\t\t\ta:\n\t\t\t; the places\n\t\t\t0,0,0,\n\t\t\t1,0,0,\n\t\t\t0,1,0\n\t\t}\n\t\tPolygonVertexIndex: *3 {\n\t\t\ta: \n\t\t\t0,1,-3\n\t\t}\n\t}\n\tModel: 2, \"Model::M\", \"Mesh\" {\n\t\tProperties70:  {\n\t\t\tP: \"Lcl Translation\", \"Lcl Translation\", \"\", \"A\",5,6,7\n\t\t}\n\t}\n}\nConnections:  {\n\tC: \"OO\",1,2\n\tC: \"OO\",2,0\n}\n";
    let a = read::parse(t.as_bytes(), "fbx", None).unwrap_or_else(|e| panic!("{e:#}"));
    assert_eq!(places(&a, 0.0), WANT.to_vec());
}
/// A turn before the part's own one (PreRotation, a quarter about z) and its order (ZYX) count where the space of turns is switched on (RotationActive), and
/// not where it is off or is there for the limits of turns alone (RotationSpaceForLimitOnly; Autodesk's FbxNode, as ufbx's casegen_rotation_space has it).
#[test]
fn spaces_of_turns_for_their_limits_alone() {
    let file = |active: u8, limits: u8| {
        format!(
            "; FBX 7.5.0 project file\nObjects:  {{\n\tGeometry: 1, \"Geometry::\", \"Mesh\" {{\n\t\tVertices: *9 {{\n\t\t\ta: 1,0,0,0,1,0,0,0,1\n\t\t}}\n\t\tPolygonVertexIndex: *3 {{\n\t\t\ta: 0,1,-3\n\t\t}}\n\t}}\n\tModel: 2, \"Model::M\", \"Mesh\" {{\n\t\tProperties70:  {{\n\t\t\tP: \"RotationActive\", \"bool\", \"\", \"\",{active}\n\t\t\tP: \"RotationSpaceForLimitOnly\", \"bool\", \"\", \"\",{limits}\n\t\t\tP: \"PreRotation\", \"Vector3D\", \"Vector\", \"\",0,0,90\n\t\t\tP: \"RotationOrder\", \"enum\", \"\", \"\",5\n\t\t\tP: \"Lcl Rotation\", \"Lcl Rotation\", \"\", \"A\",90,90,0\n\t\t}}\n\t}}\n}}\nConnections:  {{\n\tC: \"OO\",1,2\n\tC: \"OO\",2,0\n}}\n"
        )
    };
    let turn = |d: V, order: [usize; 3]| -> M34 {
        order.iter().fold(M34::ID, |m, k| {
            let r = d[*k].to_radians();
            [M34::about_x, M34::about_y, M34::about_z][*k](r).mul(&m)
        })
    };
    // on: the quarter before, then z, y, x; off: x, y, z alone
    let on = turn([0.0, 0.0, 90.0], [0, 1, 2]).mul(&turn([90.0, 90.0, 0.0], [2, 1, 0]));
    let off = turn([90.0, 90.0, 0.0], [0, 1, 2]);
    for (active, limits, m) in [(1, 0, on), (0, 0, off), (1, 1, off)] {
        let a = read::parse(file(active, limits).as_bytes(), "fbx", None).unwrap_or_else(|e| panic!("{e:#}"));
        let got = places(&a, 0.0);
        let want: Vec<V> = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].iter().map(|p| m.point(*p)).collect();
        assert!(
            got.iter().zip(&want).all(|(g, w)| (0..3).all(|k| (g[k] - w[k]).abs() < 1e-9)),
            "active {active}, for limits {limits}: {got:?} for {want:?}"
        )
    }
}
/// A value of a binary record.
enum P {
    I(i32),
    L(i64),
    D(f64),
    S(&'static str),
    Ds(Vec<f64>),
    Is(Vec<i32>),
}
struct R(&'static str, Vec<P>, Vec<R>);
/// Records as a binary file of version 7.4 writes them (Blender Foundation, FBX binary file format specification, 2013), in either order of bytes.
fn binary(top: &[R], big: bool) -> Vec<u8> {
    fn put(o: &mut Vec<u8>, le: &[u8], big: bool) {
        if big { o.extend(le.iter().rev()) } else { o.extend(le) }
    }
    fn rec(o: &mut Vec<u8>, r: &R, big: bool) {
        let start = o.len();
        o.extend([0u8; 12]);
        o.push(r.0.len() as u8);
        o.extend(r.0.as_bytes());
        let from = o.len();
        for p in &r.1 {
            match p {
                P::I(v) => {
                    o.push(b'I');
                    put(o, &v.to_le_bytes(), big)
                }
                P::L(v) => {
                    o.push(b'L');
                    put(o, &v.to_le_bytes(), big)
                }
                P::D(v) => {
                    o.push(b'D');
                    put(o, &v.to_le_bytes(), big)
                }
                P::S(s) => {
                    o.push(b'S');
                    put(o, &(s.len() as u32).to_le_bytes(), big);
                    o.extend(s.as_bytes())
                }
                P::Ds(v) => {
                    o.push(b'd');
                    for n in [v.len() as u32, 0, v.len() as u32 * 8] {
                        put(o, &n.to_le_bytes(), big)
                    }
                    v.iter().for_each(|x| put(o, &x.to_le_bytes(), big))
                }
                P::Is(v) => {
                    o.push(b'i');
                    for n in [v.len() as u32, 0, v.len() as u32 * 4] {
                        put(o, &n.to_le_bytes(), big)
                    }
                    v.iter().for_each(|x| put(o, &x.to_le_bytes(), big))
                }
            }
        }
        let props = (o.len() - from) as u32;
        for k in &r.2 {
            rec(o, k, big)
        }
        if !r.2.is_empty() {
            o.extend([0u8; 13])
        }
        let end = o.len() as u32;
        let mut head = vec![];
        for n in [end, r.1.len() as u32, props] {
            put(&mut head, &n.to_le_bytes(), big)
        }
        o[start..start + 12].copy_from_slice(&head)
    }
    let mut o = b"Kaydara FBX Binary  \0\x1a".to_vec();
    o.push(big as u8);
    put(&mut o, &7400u32.to_le_bytes(), big);
    for r in top {
        rec(&mut o, r, big)
    }
    o.extend([0u8; 13]);
    o
}
/// The same records in both orders of bytes are the same triangle, at (5, 6, 7).
#[test]
fn binary_files_of_both_orders_of_bytes() {
    let file = || {
        vec![
            R("FBXHeaderExtension", vec![], vec![R("FBXVersion", vec![P::I(7400)], vec![])]),
            R(
                "Objects",
                vec![],
                vec![
                    R(
                        "Geometry",
                        vec![P::L(1 << 40), P::S("\0\x01Geometry"), P::S("Mesh")],
                        vec![
                            R("Vertices", vec![P::Ds(vec![0., 0., 0., 1., 0., 0., 0., 1., 0.])], vec![]),
                            R("PolygonVertexIndex", vec![P::Is(vec![0, 1, -3])], vec![]),
                        ],
                    ),
                    R(
                        "Model",
                        vec![P::L(2 << 40), P::S("M\0\x01Model"), P::S("Mesh")],
                        vec![R(
                            "Properties70",
                            vec![],
                            vec![R(
                                "P",
                                vec![
                                    P::S("Lcl Translation"),
                                    P::S("Lcl Translation"),
                                    P::S(""),
                                    P::S("A"),
                                    P::D(5.0),
                                    P::D(6.0),
                                    P::D(7.0),
                                ],
                                vec![],
                            )],
                        )],
                    ),
                ],
            ),
            R(
                "Connections",
                vec![],
                vec![
                    R("C", vec![P::S("OO"), P::L(1 << 40), P::L(2 << 40)], vec![]),
                    R("C", vec![P::S("OO"), P::L(2 << 40), P::L(0)], vec![]),
                ],
            ),
        ]
    };
    for big in [false, true] {
        let a = read::parse(&binary(&file(), big), "fbx", None).unwrap_or_else(|e| panic!("big {big}: {e:#}"));
        assert_eq!(places(&a, 0.0), WANT.to_vec(), "big {big}")
    }
}
