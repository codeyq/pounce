//! comp-usd, "MaterialX": networks of nodes that compute (multiply, mix, ramps, colours, channels, where a picture lies) are what they say: a value where it is the same
//! everywhere, else a picture that is made of it, asked here at places of the surface. (What each node computes: `read::net`.)
use pn_three::read::{self, Asset, Source, Surface, Tex, net::Net};
use std::path::PathBuf;

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-mtlx-nets-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// Surfaces of a document of MaterialX, each of its materials bound to a triangle of a USD file.
fn read(name: &str, document: &str, materials: &[&str]) -> Asset {
    let d = temp(name);
    std::fs::write(d.join("m.mtlx"), format!("<?xml version=\"1.0\"?>\n<materialx version=\"1.38\">\n{document}\n</materialx>\n")).unwrap();
    for n in ["a.png", "b.png"] {
        std::fs::write(d.join(n), b"x").unwrap()
    }
    let mut u = "#usda 1.0\n".to_string();
    for m in materials {
        u += &format!("def Mesh \"On{m}\"\n{{\n    point3f[] points = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]\n    int[] faceVertexCounts = [3]\n    int[] faceVertexIndices = [0, 1, 2]\n    rel material:binding = </{m}>\n}}\ndef Material \"{m}\" (references = @m.mtlx@</MaterialX/Materials/{m}>) {{}}\n");
    }
    std::fs::write(d.join("u.usda"), u).unwrap();
    let a = read::load(&d.join("u.usda")).unwrap();
    std::fs::remove_dir_all(&d).unwrap();
    a
}
fn surface<'a>(a: &'a Asset, name: &str) -> &'a Surface {
    a.surfaces.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("no {name}: {:?}", a.surfaces.iter().map(|s| &s.name).collect::<Vec<_>>()))
}
fn net<'a>(a: &'a Asset, s: &'a Surface, slot: usize) -> (&'a Net, &'a Tex) {
    let t = s.pictures[slot].as_ref().unwrap_or_else(|| panic!("{}: no picture {slot}; {:?}", s.name, a.notes));
    match &a.pictures[t.picture] {
        Source::Made(n) => (n, t),
        x => panic!("{}: {x:?}", s.name),
    }
}
/// A material of a surface whose base colour is this node.
fn of(name: &str, nodes: &str, color: &str, more: &str) -> String {
    format!("{nodes}<standard_surface name=\"S_{name}\" type=\"surfaceshader\"><input name=\"base_color\" type=\"color3\" nodename=\"{color}\" />{more}</standard_surface><surfacematerial name=\"{name}\" type=\"material\"><input name=\"surfaceshader\" type=\"surfaceshader\" nodename=\"S_{name}\" /></surfacematerial>\n")
}
#[track_caller]
fn same(a: &[f64], b: &[f64]) {
    assert!(a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6), "{a:?}, not {b:?}")
}
/// The pictures of these tests: what they are at a place is said by where it is.
fn sample(t: &Tex, light: bool, uv: [f64; 2]) -> [f64; 4] {
    [0.1 + 0.8 * uv[0], 0.1 + 0.8 * uv[1], 0.2 + 0.1 * t.picture as f64, if light { 0.5 } else { 0.25 }]
}

/// The same everywhere: numbers, through several nodes and graphs, of colour, roughness, metal, glow and coverage.
#[test]
fn what_is_the_same_everywhere_is_a_value() {
    let doc = of(
        "Warm",
        r#"<constant name="red" type="color3"><input name="value" type="color3" value="0.8, 0.2, 0.1" /></constant>
        <constant name="blue" type="color3"><input name="value" type="color3" value="0.1, 0.2, 0.8" /></constant>
        <mix name="both" type="color3"><input name="fg" type="color3" nodename="red" /><input name="bg" type="color3" nodename="blue" /><input name="mix" type="float" value="0.25" /></mix>
        <multiply name="dim" type="color3"><input name="in1" type="color3" nodename="both" /><input name="in2" type="float" value="0.5" /></multiply>
        <remap name="rough" type="float"><input name="in" type="float" value="0.5" /><input name="outlow" type="float" value="0.2" /><input name="outhigh" type="float" value="0.6" /></remap>
        <separate3 name="sep" type="multioutput"><input name="in" type="color3" nodename="red" /></separate3>
        <ifgreater name="metal" type="float"><input name="value1" type="float" nodename="sep" output="outr" /><input name="value2" type="float" value="0.5" /><input name="in1" type="float" value="0.75" /></ifgreater>
        <swizzle name="back" type="color3"><input name="in" type="color3" nodename="red" /><input name="channels" type="string" value="bgr" /></swizzle>"#,
        "dim",
        r#"<input name="specular_roughness" type="float" nodename="rough" /><input name="metalness" type="float" nodename="metal" /><input name="emission" type="float" value="2" /><input name="emission_color" type="color3" nodename="back" />"#,
    );
    let a = read("values", &doc, &["Warm"]);
    let s = surface(&a, "Warm");
    same(&s.color[..3], &[0.5 * (0.25 * 0.8 + 0.75 * 0.1), 0.5 * 0.2, 0.5 * (0.25 * 0.1 + 0.75 * 0.8)]);
    same(&[s.rough, s.metal], &[0.4, 0.75]);
    same(&s.glow, &[0.2, 0.4, 1.6]);
    assert!(s.pictures.iter().all(Option::is_none) && a.notes.is_empty(), "{:?} {:?}", s.pictures, a.notes);
}
/// A picture that is computed with: a picture of it, which lies where the one that it is made of does.
#[test]
fn what_is_made_of_a_picture_is_a_picture() {
    let image = r#"<tiledimage name="wood" type="color3"><input name="file" type="filename" value="a.png" /><input name="uvtiling" type="vector2" value="3, 2" /><input name="uvoffset" type="vector2" value="0.25, 0.5" /></tiledimage>"#;
    let doc = of(
        "Wood",
        &format!(
            r#"{image}<multiply name="dark" type="color3"><input name="in1" type="color3" nodename="wood" /><input name="in2" type="color3" value="0.5, 0.25, 1" /></multiply>
            <extract name="one" type="float"><input name="in" type="color3" nodename="wood" /><input name="index" type="integer" value="1" /></extract>
            <invert name="less" type="float"><input name="in" type="float" nodename="one" /></invert>"#
        ),
        "dark",
        r#"<input name="specular_roughness" type="float" nodename="less" />"#,
    );
    let a = read("pictures", &doc, &["Wood"]);
    let s = surface(&a, "Wood");
    // the colours are those of the picture (as light), by the numbers
    let (n, t) = net(&a, s, read::COLOR);
    same(&s.color[..3], &[1.0; 3]);
    let c = n.at([0.5, 0.25], &sample);
    let p = sample(&Tex::of(0), true, [0.5, 0.25]);
    same(&c.list(), &[p[0] * 0.5, p[1] * 0.25, p[2]]);
    // it lies as the picture: three across and two up, moved (u' = 3 u - 0.25, v' = 2 v - 0.5 of v upwards)
    let (u, v) = (0.4, 0.7);
    let down = [t.map[0][0] * u + t.map[0][1] * (1.0 - v) + t.map[0][2], t.map[1][0] * u + t.map[1][1] * (1.0 - v) + t.map[1][2]];
    same(&[down[0], 1.0 - down[1]], &[3.0 * u - 0.25, 2.0 * v - 0.5]);
    n.pictures(&mut |t, light| assert!(t.map == [[1., 0., 0.], [0., 1., 0.]] && light, "{t:?}"));
    // roughness: one less the green of it
    let (n, t) = net(&a, s, read::ROUGH);
    assert_eq!(t.channel, 1);
    same(&n.at([0.5, 0.25], &sample).list(), &[1.0 - p[1]]);
    same(&[s.rough], &[1.0]);
    assert!(a.notes.is_empty(), "{:?}", a.notes);
}
/// Ramps, and what is mixed by one: by where on the surface it is; ramps go on at their edges.
#[test]
fn ramps_are_where_they_are() {
    let doc = of("Ramp", r#"<ramplr name="r" type="color3"><input name="valuel" type="color3" value="1, 0, 0" /><input name="valuer" type="color3" value="0, 0, 1" /></ramplr>"#, "r", "")
        + &of(
            "Mixed",
            r#"<image name="a" type="color3"><input name="file" type="filename" value="a.png" /></image><image name="b" type="color3"><input name="file" type="filename" value="b.png" /></image>
            <ramptb name="up" type="float"><input name="valuet" type="float" value="1" /><input name="valueb" type="float" value="0" /></ramptb>
            <mix name="m" type="color3"><input name="fg" type="color3" nodename="a" /><input name="bg" type="color3" nodename="b" /><input name="mix" type="float" nodename="up" /></mix>"#,
            "m",
            "",
        );
    let a = read("ramps", &doc, &["Ramp", "Mixed"]);
    let (n, t) = net(&a, surface(&a, "Ramp"), read::COLOR);
    assert_eq!(t.wrap, [2, 2], "a ramp goes on at its edges");
    same(&n.at([0.25, 0.9], &sample).list(), &[0.75, 0.0, 0.25]);
    let (n, t) = net(&a, surface(&a, "Mixed"), read::COLOR);
    assert_eq!(t.wrap, [0, 0], "pictures come again");
    let mut files = vec![];
    n.pictures(&mut |t, _| files.push(t.picture));
    let (p, q) = (sample(&Tex::of(files[0]), true, [0.5, 0.2]), sample(&Tex::of(files[1]), true, [0.5, 0.2]));
    assert!(files.len() == 2 && files[0] != files[1], "{files:?}");
    same(&n.at([0.5, 0.2], &sample).list(), &(0..3).map(|k| p[k] * 0.2 + q[k] * 0.8).collect::<Vec<_>>());
}
/// Where a picture is read: moved, turned and scaled by nodes.
#[test]
fn a_picture_lies_where_nodes_say() {
    let image = |x: &str| format!(r#"<image name="i" type="color3"><input name="file" type="filename" value="a.png" /><input name="texcoord" type="vector2" nodename="{x}" /></image>"#);
    let place = r#"<texcoord name="st" type="vector2" /><place2d name="p" type="vector2"><input name="texcoord" type="vector2" nodename="st" /><input name="pivot" type="vector2" value="0.5, 0.5" /><input name="scale" type="vector2" value="2, 4" /><input name="rotate" type="float" value="90" /><input name="offset" type="vector2" value="0.1, 0.2" /></place2d>"#;
    let bent = r#"<texcoord name="st" type="vector2" /><multiply name="p" type="vector2"><input name="in1" type="vector2" nodename="st" /><input name="in2" type="vector2" nodename="st" /></multiply>"#;
    let a = read("place", &of("Placed", &(place.to_string() + &image("p")), "i", ""), &["Placed"]);
    let t = surface(&a, "Placed").pictures[read::COLOR].clone().unwrap();
    for (u, v) in [(0.2, 0.3), (0.9, 0.1), (0.0, 1.0)] {
        let down = [t.map[0][0] * u + t.map[0][1] * (1.0 - v) + t.map[0][2], t.map[1][0] * u + t.map[1][1] * (1.0 - v) + t.map[1][2]];
        let (x, y) = ((u - 0.5) / 2.0, (v - 0.5) / 4.0);
        same(&[down[0], 1.0 - down[1]], &[-y + 0.5 - 0.1, x + 0.5 - 0.2])
    }
    let a = read("bent", &of("Bent", &(bent.to_string() + &image("p")), "i", ""), &["Bent"]);
    assert!(a.notes.iter().any(|n| n.contains("no move, turn or scale")), "{:?}", a.notes);
}
/// Networks that go round, that are very deep or that double with every node: read in a moment, and said.
#[test]
fn networks_that_mean_no_good_end() {
    let round = r#"<add name="x" type="color3"><input name="in1" type="color3" nodename="y" /></add><add name="y" type="color3"><input name="in1" type="color3" nodename="x" /></add>"#;
    let mut twice = r#"<constant name="n0" type="color3"><input name="value" type="color3" value="1, 1, 1" /></constant>"#.to_string();
    for i in 1..40 {
        twice += &format!(r#"<add name="n{i}" type="color3"><input name="in1" type="color3" nodename="n{0}" /><input name="in2" type="color3" nodename="n{0}" /></add>"#, i - 1)
    }
    let mut deep = r#"<constant name="n0" type="color3"><input name="value" type="color3" value="1, 1, 1" /></constant>"#.to_string();
    for i in 1..1000 {
        deep += &format!(r#"<multiply name="n{i}" type="color3"><input name="in1" type="color3" nodename="n{}" /></multiply>"#, i - 1)
    }
    for (name, nodes, last) in [("Round", round.to_string(), "x".to_string()), ("Twice", twice, "n39".into()), ("Deep", deep, "n999".into())] {
        let t = std::time::Instant::now();
        let a = read(name, &of(name, &nodes, &last, ""), &[name]);
        assert!(t.elapsed().as_secs() < 5, "{name}: {:?}", t.elapsed());
        assert!(a.notes.iter().any(|n| n.contains("not drawn")), "{name}: {:?}", a.notes);
        same(&surface(&a, name).color[..3], &[0.8; 3]);
    }
}
