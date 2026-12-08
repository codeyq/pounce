//! b-mend66, comp-usd ("export"): a mesh whose parts have surfaces of their own says that they are all of it (`subsetFamily:materialBind:familyType`), and they are: usdchecker of macOS finds nothing.
use pn_three::read::{self, write};

const SCENE: &str = r#"#usda 1.0
(
    defaultPrim = "W"
    metersPerUnit = 1
    upAxis = "Y"
)
def Xform "W"
{
    def Mesh "Both"
    {
        point3f[] points = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0), (2, 0, 0), (2, 1, 0)]
        int[] faceVertexCounts = [3, 3, 3, 3]
        int[] faceVertexIndices = [0, 1, 2, 0, 2, 3, 1, 4, 5, 1, 5, 2]
        uniform token subdivisionScheme = "none"
        def GeomSubset "Left"
        {
            uniform token elementType = "face"
            uniform token familyName = "materialBind"
            int[] indices = [0, 1]
            rel material:binding = </W/Red>
        }
        def GeomSubset "Right"
        {
            uniform token elementType = "face"
            uniform token familyName = "materialBind"
            int[] indices = [2, 3]
            rel material:binding = </W/Blue>
        }
    }
    def Mesh "One"
    {
        point3f[] points = [(0, 2, 0), (1, 2, 0), (1, 3, 0)]
        int[] faceVertexCounts = [3]
        int[] faceVertexIndices = [0, 1, 2]
        uniform token subdivisionScheme = "none"
        rel material:binding = </W/Blue>
    }
    def Material "Red"
    {
        token outputs:surface.connect = </W/Red/S.outputs:surface>
        def Shader "S"
        {
            uniform token info:id = "UsdPreviewSurface"
            color3f inputs:diffuseColor = (1, 0, 0)
            token outputs:surface
        }
    }
    def Material "Blue"
    {
        token outputs:surface.connect = </W/Blue/S.outputs:surface>
        def Shader "S"
        {
            uniform token info:id = "UsdPreviewSurface"
            color3f inputs:diffuseColor = (0, 0, 1)
            token outputs:surface
        }
    }
}
"#;
const FAMILY: &str = "uniform token subsetFamily:materialBind:familyType = \"partition\"";

/// The colour of every triangle of the part of this name, as it is drawn.
fn colours(a: &read::Asset, name: &str) -> Vec<[i32; 3]> {
    let p = a.parts.iter().find(|p| p.name == name).unwrap_or_else(|| panic!("no part {name}"));
    let b = &p.bodies[0];
    let g = &a.meshes[b.mesh];
    let of = |k: u32| b.mats.get(k as usize).or(b.mats.last()).copied().flatten().map_or([-1; 3], |s| [0, 1, 2].map(|i| (a.surfaces[s].color[i] * 100.0).round() as i32));
    (0..g.corners.len() / 3).map(|i| of(g.mats.get(i).copied().unwrap_or(0))).collect()
}
#[test]
fn parts_with_surfaces_of_their_own_are_all_of_the_mesh() {
    let d = std::env::temp_dir().join(format!("pn-bm66-usd-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("in.usda"), SCENE).unwrap();
    let a = read::load(&d.join("in.usda")).unwrap();
    let (red, blue) = ([100, 0, 0], [0, 0, 100]);
    assert_eq!((colours(&a, "Both"), colours(&a, "One")), (vec![red, red, blue, blue], vec![blue]));
    // (and a mesh that says nothing of its last triangle: it has the first surface, which is that of the mesh itself, and here none)
    let mut short = a.clone();
    let mesh = short.parts.iter().find(|p| p.name == "Both").unwrap().bodies[0].mesh;
    short.meshes[mesh].mats.truncate(3);
    for (n, a) in [a, short].iter().enumerate() {
        let (text, said) = write::scene(a, "x", 24.0, 16.0 / 9.0, None);
        assert!(said.is_empty(), "{said:?}");
        // once: of the mesh that has parts, and not of the one that has none
        assert_eq!((text.matches(FAMILY).count(), text.matches("def GeomSubset").count(), text.matches("familyName = \"materialBind\"").count()), (1, 2 + n, 2 + n), "{text}");
        let mut faces: Vec<usize> = text.lines().filter_map(|l| l.trim().strip_prefix("int[] indices = [")?.strip_suffix(']')).flat_map(|l| l.split(',').map(|x| x.trim().parse().unwrap())).collect();
        faces.sort();
        assert_eq!(faces, [0, 1, 2, 3], "every face is in one part, and in one alone");
        let f = d.join(format!("out{n}.usda"));
        std::fs::write(&f, &text).unwrap();
        let b = read::load(&f).unwrap();
        assert_eq!((colours(&b, "Both"), colours(&b, "One")), (colours(a, "Both"), colours(a, "One")), "{n}");
        match std::process::Command::new("usdchecker").arg(&f).output() {
            Ok(r) => assert!(r.status.success(), "{}{}", String::from_utf8_lossy(&r.stdout), String::from_utf8_lossy(&r.stderr)),
            Err(_) => pn_base::skips::missing("usdchecker of macOS"),
        }
        std::fs::remove_file(&f).unwrap();
    }
    std::fs::remove_file(d.join("in.usda")).unwrap();
    std::fs::remove_dir(&d).unwrap();
}
