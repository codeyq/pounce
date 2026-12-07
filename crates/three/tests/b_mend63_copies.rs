//! b-mend63: copies of a mesh in a file of glTF (EXT_mesh_gpu_instancing), and extensions that are not read are said.
use pn_three::read::{self, Asset};

fn b64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3).map(|c| { let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32; (0..4).map(|k| if k > c.len() { '=' } else { T[(v >> (18 - 6 * k) & 63) as usize] as char }).collect::<String>() }).collect()
}
/// A triangle (accessor 0); of two copies the places (1), turns (2: none, a quarter about z) and sizes (3); one place (4). `rest` is what else the file says.
fn parse(rest: &str) -> pn_base::Result<Asset> {
    let h = std::f32::consts::FRAC_1_SQRT_2;
    let mut b: Vec<u8> = vec![];
    for v in [&[0f32, 0., 0., 1., 0., 0., 0., 1., 0.][..], &[0., 0., 0., 10., 0., 0.], &[0., 0., 0., 1., 0., 0., h, h], &[1., 1., 1., 2., 2., 2.], &[7., 7., 7.]] {
        v.iter().for_each(|x| b.extend(x.to_le_bytes()))
    }
    let j = format!(
        r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":{},"uri":"data:application/octet-stream;base64,{}"}}],
"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":36}},{{"buffer":0,"byteOffset":36,"byteLength":24}},{{"buffer":0,"byteOffset":60,"byteLength":32}},{{"buffer":0,"byteOffset":92,"byteLength":24}},{{"buffer":0,"byteOffset":116,"byteLength":12}}],
"accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}},{{"bufferView":1,"componentType":5126,"count":2,"type":"VEC3"}},{{"bufferView":2,"componentType":5126,"count":2,"type":"VEC4"}},{{"bufferView":3,"componentType":5126,"count":2,"type":"VEC3"}},{{"bufferView":4,"componentType":5126,"count":1,"type":"VEC3"}}],
"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}}}}]}}],"scene":0,{rest}}}"#,
        b.len(),
        b64(&b)
    );
    read::parse(j.as_bytes(), "gltf", None)
}
fn node(attributes: &str) -> String {
    format!(r#""nodes":[{{"mesh":0,"name":"Tree","translation":[0,0,5],"children":[1],"extensions":{{"EXT_mesh_gpu_instancing":{{"attributes":{{{attributes}}}}}}}}},{{"mesh":0,"name":"Child"}}],"scenes":[{{"nodes":[0]}}]"#)
}
/// Where the corner (1, 0, 0) of every triangle that is seen lies, in the order of the parts.
fn corners(a: &Asset) -> Vec<(String, [i32; 3])> {
    let (places, shown) = (a.places(0.0), a.shown());
    let of = |i: usize| {
        let p = places[i];
        let at: [f64; 3] = std::array::from_fn(|k| p.col(0)[k] + p.col(3)[k]);
        at.map(|v| (v * 100.0).round() as i32)
    };
    a.parts.iter().enumerate().filter(|(i, p)| shown[*i] && !p.bodies.is_empty()).map(|(i, p)| (p.name.clone(), of(i))).collect()
}
#[test]
fn every_copy_is_where_it_is_said() {
    let a = parse(&format!(r#""extensionsUsed":["EXT_mesh_gpu_instancing"],"extensionsRequired":["EXT_mesh_gpu_instancing"],{}"#, node(r#""TRANSLATION":1,"ROTATION":2,"SCALE":3"#))).unwrap();
    // in the space of its node, scaled, turned and moved; what hangs on the node is there once, and the mesh itself only as its copies
    let want = [("Child", [100, 0, 500]), ("Tree#0", [100, 0, 500]), ("Tree#1", [1000, 200, 500])];
    assert_eq!(corners(&a), want.map(|(n, p)| (n.to_string(), p)));
    assert!(a.notes.is_empty(), "{:?}", a.notes);
    // places alone, and turns alone
    let a = parse(&node(r#""TRANSLATION":1"#)).unwrap();
    assert_eq!(corners(&a)[1..].iter().map(|c| c.1).collect::<Vec<_>>(), [[100, 0, 500], [1100, 0, 500]]);
    let a = parse(&node(r#""ROTATION":2"#)).unwrap();
    assert_eq!(corners(&a)[1..].iter().map(|c| c.1).collect::<Vec<_>>(), [[100, 0, 500], [0, 100, 500]]);
    // what is no place: the mesh is there as it is
    let a = parse(&node(r#""_ID":4"#)).unwrap();
    assert_eq!(corners(&a).len(), 2);
    let e = parse(&node(r#""TRANSLATION":1,"SCALE":4"#)).unwrap_err();
    assert!(format!("{e:#}").contains("not equally many"), "{e:#}")
}
/// What a file uses and is not read is said; what is read, or says it by itself, is not.
#[test]
fn what_is_not_read_is_said() {
    let a = parse(&format!(r#""extensionsUsed":["MSFT_lod","KHR_lights_punctual","KHR_xmp_json_ld"],{}"#, node(r#""TRANSLATION":1"#))).unwrap();
    assert_eq!(a.notes, ["it uses 'MSFT_lod', which is not read"]);
    let e = parse(&format!(r#""extensionsRequired":["MSFT_lod"],{}"#, node(r#""TRANSLATION":1"#))).unwrap_err();
    assert!(format!("{e:#}").contains("it needs 'MSFT_lod'"), "{e:#}")
}
