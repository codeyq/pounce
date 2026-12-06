//! What a material of glTF says of its pictures, read from a file that is whole (judge14's `what_is_not_used_is_said` passes for glTF because its file is
//! refused: its buffer is shorter than its views): the second set of texture places, edges of their own across and down, transmission that a file requires;
//! and the scale and place of a picture of OBJ.
use pn_three::read::{self, COLOR};

fn b64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3)
        .map(|c| {
            let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            (0..4).map(|k| if k > c.len() { '=' } else { T[(v >> (18 - 6 * k) & 63) as usize] as char }).collect::<String>()
        })
        .collect()
}
/// A triangle three times, with three materials: one whose picture lies by TEXCOORD_1 and is clamped across and repeated down, one mirrored down, one that
/// lets light through (KHR_materials_transmission, which the file requires).
fn gltf() -> String {
    let mut b: Vec<u8> = vec![];
    for x in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.25, 0.5, 0.75, 0.5, 0.5, 0.25] {
        b.extend(x.to_le_bytes())
    }
    let prim = |m: usize| format!(r#"{{"attributes":{{"POSITION":0,"TEXCOORD_0":1,"TEXCOORD_1":2}},"material":{m}}}"#);
    format!(
        r#"{{"asset":{{"version":"2.0"}},"extensionsUsed":["KHR_materials_transmission"],"extensionsRequired":["KHR_materials_transmission"],
"buffers":[{{"byteLength":{},"uri":"data:application/octet-stream;base64,{}"}}],
"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":36}},{{"buffer":0,"byteOffset":36,"byteLength":24}},{{"buffer":0,"byteOffset":60,"byteLength":24}}],
"accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}},{{"bufferView":1,"componentType":5126,"count":3,"type":"VEC2"}},{{"bufferView":2,"componentType":5126,"count":3,"type":"VEC2"}}],
"images":[{{"uri":"data:image/png;base64,iVBORw0KGgo="}}],
"samplers":[{{"wrapS":33071,"wrapT":10497}},{{"wrapS":10497,"wrapT":33648}}],
"textures":[{{"source":0,"sampler":0}},{{"source":0,"sampler":1}}],
"materials":[{{"name":"second","pbrMetallicRoughness":{{"baseColorTexture":{{"index":0,"texCoord":1}}}}}},{{"name":"mirrored","pbrMetallicRoughness":{{"baseColorTexture":{{"index":1}}}}}},{{"name":"glass","extensions":{{"KHR_materials_transmission":{{"transmissionFactor":1}}}}}}],
"meshes":[{{"primitives":[{},{},{}]}}],"nodes":[{{"mesh":0}}],"scenes":[{{"nodes":[0]}}],"scene":0}}"#,
        b.len(),
        b64(&b),
        prim(0),
        prim(1),
        prim(2)
    )
}
/// glTF 2.0 (its properties as the specification lists them): `texCoord` of a textureInfo names the set of places the picture lies by (TEXCOORD_n);
/// `wrapS` and `wrapT` of a sampler are its edges across and down, 33071 CLAMP_TO_EDGE, 33648 MIRRORED_REPEAT, 10497 REPEAT; `extensionsRequired` names what
/// is needed to load the file as it is meant, so one that is not drawn is said.
#[test]
fn what_a_material_of_gltf_says_of_its_pictures() {
    let a = read::parse(gltf().as_bytes(), "gltf", None).unwrap_or_else(|e| panic!("the file is read: {e:#}"));
    let tex = |name: &str| {
        a.surfaces.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("no material {name}")).pictures[COLOR]
            .clone()
            .unwrap_or_else(|| panic!("no picture of {name}"))
    };
    let (second, mirrored) = (tex("second"), tex("mirrored"));
    assert!(second.second && !mirrored.second, "which set: {second:?} {mirrored:?}");
    assert_eq!(second.wrap, [2, 0], "clamped across, repeated down");
    assert_eq!(mirrored.wrap, [0, 1], "repeated across, mirrored down");
    // the places of the second set are those of TEXCOORD_1, of each corner
    let g = &a.meshes[0];
    let mut uv2: Vec<[f32; 2]> = g.corners.iter().map(|c| c.uv2).collect();
    uv2.sort_by(|p, q| p.partial_cmp(q).unwrap());
    uv2.dedup();
    assert_eq!(uv2, vec![[0.25, 0.5], [0.5, 0.25], [0.75, 0.5]], "{:?}", g.corners);
    assert!(a.notes.iter().any(|n| n.contains("transmission")), "{:?}", a.notes);
}
/// A picture of OBJ moved and scaled within its places (`map_Kd -s 4 4 1 -o 0.5 0 0`): the picture's places are those of the file times 4, moved by 0.5 across.
#[test]
fn scale_and_place_of_a_picture_of_obj() {
    let dir = std::env::temp_dir().join(format!("tex-obj-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.png"), b"x").unwrap();
    std::fs::write(dir.join("a.mtl"), "newmtl a\nKd 1 1 1\nmap_Kd -s 4 4 1 -o 0.5 0 0 a.png\n").unwrap();
    std::fs::write(dir.join("a.obj"), "mtllib a.mtl\nusemtl a\nv 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\nf 1/1 2/2 3/3\n")
        .unwrap();
    let a = read::load(&dir.join("a.obj")).unwrap();
    for f in ["a.obj", "a.mtl", "a.png"] {
        std::fs::remove_file(dir.join(f)).unwrap();
    }
    std::fs::remove_dir(&dir).unwrap();
    let t = a.surfaces.iter().find_map(|s| s.pictures[COLOR].clone()).expect("a picture");
    assert!(t.map[0] == [4.0, 0.0, 0.5] && t.map[1][1] == 4.0, "{:?}", t.map);
}
