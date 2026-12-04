use super::*;
fn anim(layers: &str, more: &str) -> Animation {
    Animation::read(format!(r#"{{"v":"5.7","fr":30,"ip":0,"op":60,"w":200,"h":100,"layers":[{layers}]{more}}}"#).as_bytes()).unwrap()
}
fn shape(items: &str, ks: &str) -> String {
    format!(r#"{{"ty":4,"nm":"S","ind":1,"ip":0,"op":60,"st":0,"ks":{{{ks}}},"shapes":[{items}]}}"#)
}
const RED: &str = r#"{"ty":"fl","nm":"Red","c":{"a":0,"k":[1,0,0,1]},"o":{"a":0,"k":100}}"#;
fn fills(a: &Animation, n: f64) -> Vec<(Vec<Path>, Paint, Mat)> {
    fn go(d: &[Draw], out: &mut Vec<(Vec<Path>, Paint, Mat)>) {
        for x in d {
            match x {
                Draw::Fill { paths, paint, m, .. } => out.push((paths.clone(), paint.clone(), *m)),
                Draw::Group(g) => go(&g.items, out),
                _ => {}
            }
        }
    }
    let mut v = vec![];
    go(&a.frame(n, &Overrides::new()).items, &mut v);
    v
}
fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}
#[test]
fn transforms_go_in_their_order() {
    // anchor, scale, turn (clockwise), place
    let a = anim(
        &shape(&format!(r#"{{"ty":"rc","p":{{"k":[0,0]}},"s":{{"k":[10,10]}},"r":{{"k":0}}}},{RED}"#), r#""a":{"k":[5,0]},"p":{"k":[100,50]},"s":{"k":[200,100]},"r":{"k":90},"o":{"k":100}"#),
        "",
    );
    let (_, _, m) = &fills(&a, 0.0)[0];
    assert!(near(m.at([5.0, 0.0]), [100.0, 50.0]) && near(m.at([10.0, 0.0]), [100.0, 60.0]) && near(m.at([5.0, 5.0]), [95.0, 50.0]), "{m:?}");
    // a child goes with its parent, not its opacity
    let child = r#"{"ty":4,"nm":"C","ind":2,"parent":1,"ip":0,"op":60,"ks":{"p":{"k":[7,0]}},"shapes":[{"ty":"el","p":{"k":[0,0]},"s":{"k":[2,2]}},{"ty":"fl","c":{"k":[0,1,0]},"o":{"k":50}}]}"#;
    let parent = r#"{"ty":3,"nm":"P","ind":1,"ip":0,"op":60,"ks":{"p":{"k":[100,0]},"r":{"k":90},"o":{"k":10}}}"#;
    let a = anim(&format!("{child},{parent}"), "");
    let f = &fills(&a, 0.0)[0];
    assert!(near(f.2.at([0.0, 0.0]), [100.0, 7.0]) && f.1 == Paint::Color([0.0, 1.0, 0.0, 0.5]), "{f:?}");
}
#[test]
fn keyframes_are_eased_held_and_go_along_curves() {
    let key = |k: &str| anim(&shape(&format!(r#"{{"ty":"el","p":{{"k":[0,0]}},"s":{{"k":[2,2]}}}},{RED}"#), k), "");
    let at = |a: &Animation, n: f64| fills(a, n)[0].2.at([0.0, 0.0]);
    let a = key(r#""p":{"a":1,"k":[{"t":0,"s":[0,0],"o":{"x":0,"y":0},"i":{"x":1,"y":1}},{"t":10,"s":[100,50]}]}"#);
    assert!(near(at(&a, 4.0), [40.0, 20.0]) && near(at(&a, 0.0), [0.0, 0.0]) && near(at(&a, 99.0 - 60.0), [100.0, 50.0]));
    // each axis by its own handles; the old form with an end value
    let a = key(r#""p":{"a":1,"k":[{"t":0,"s":[0,0],"e":[100,100],"o":{"x":[0,0.5],"y":[0,0]},"i":{"x":[1,0.5],"y":[1,1]}},{"t":10}]}"#);
    let p = at(&a, 2.0);
    // the curve (0,0) (0.5,0) (0.5,1) (1,1) at 0.2: t = 0.1464466, y = 3t² − 2t³
    let t: f64 = 0.146_446_609_406_726;
    assert!((p[0] - 20.0).abs() < 1e-6 && (p[1] - 100.0 * (3.0 * t * t - 2.0 * t * t * t)).abs() < 2.0, "{p:?}");
    let a = key(r#""p":{"a":1,"k":[{"t":0,"s":[3,4],"h":1},{"t":10,"s":[100,50]}]}"#);
    assert!(near(at(&a, 9.9), [3.0, 4.0]) && near(at(&a, 10.0), [100.0, 50.0]));
    // a move along a curve, by its length: half of a quarter circle is at 45°
    let k = paths::ELLIPSE * 100.0;
    let a = key(&format!(r#""p":{{"a":1,"k":[{{"t":0,"s":[0,0],"to":[{k},0],"ti":[0,-{k}],"o":{{"x":0,"y":0}},"i":{{"x":1,"y":1}}}},{{"t":10,"s":[100,100]}}]}}"#));
    let p = at(&a, 5.0);
    let s = 100.0 * std::f64::consts::FRAC_1_SQRT_2;
    assert!((p[0] - s).abs() < 0.1 && (p[1] - (100.0 - s)).abs() < 0.1, "{p:?}");
    let a = key(r#""p":{"s":true,"x":{"a":0,"k":12},"y":{"a":1,"k":[{"t":0,"s":[0],"o":{"x":[0],"y":[0]},"i":{"x":[1],"y":[1]}},{"t":10,"s":[10]}]}}"#);
    assert!(near(at(&a, 5.0), [12.0, 5.0]));
}
#[test]
fn outlines_are_those_of_the_format() {
    let r = Path::rect([0.0, 0.0], [20.0, 10.0], 0.0);
    assert_eq!(r.nodes.iter().map(|n| n.p).collect::<Vec<_>>(), [[10.0, -5.0], [10.0, 5.0], [-10.0, 5.0], [-10.0, -5.0]]);
    assert_eq!(r.length(), 60.0);
    let e = Path::ellipse([0.0, 0.0], [20.0, 20.0]);
    assert!((e.length() - std::f64::consts::TAU * 10.0).abs() < 0.02 && near(e.nodes[0].p, [0.0, -10.0]) && near(e.nodes[1].p, [10.0, 0.0]));
    let s = Path::star([0.0, 0.0], 5.0, 0.0, 10.0, 0.0, 4.0, 0.0, true);
    assert!(s.nodes.len() == 10 && near(s.nodes[0].p, [0.0, -10.0]) && s.nodes[1].p[0] > 0.0);
    // a quarter of an ellipse from a quarter on; over its beginning it is one line
    let q = e.trimmed(0.25, 0.5);
    assert!(q.len() == 1 && near(q[0].nodes[0].p, [10.0, 0.0]) && near(q[0].nodes[q[0].nodes.len() - 1].p, [0.0, 10.0]) && (q[0].length() * 4.0 - e.length()).abs() < 0.01);
    let o = e.trimmed(0.875, 1.125);
    assert!(o.len() == 1 && (o[0].length() * 4.0 - e.length()).abs() < 0.01, "{o:?}");
    let line = Path { nodes: vec![Node2([0.0, 0.0]).into(), Node2([100.0, 0.0]).into()], closed: false };
    let o = line.trimmed(0.9, 1.1);
    assert!(o.len() == 2 && near(o[0].nodes[1].p, [10.0, 0.0]) && near(o[1].nodes[0].p, [90.0, 0.0]), "{o:?}");
    let c = r.rounded(2.0);
    assert!(c.nodes.len() == 8 && c.length() < r.length());
    assert!(r.puckered(100.0).nodes.iter().all(|n| near(n.p, [0.0, 0.0])));
    assert_eq!(r.reversed().nodes.iter().map(|n| n.p).collect::<Vec<_>>(), [[10.0, -5.0], [-10.0, -5.0], [-10.0, 5.0], [10.0, 5.0]]);
}
struct Node2([f64; 2]);
impl From<Node2> for paths::Node {
    fn from(n: Node2) -> paths::Node {
        paths::Node { p: n.0, ..Default::default() }
    }
}
#[test]
fn styles_are_of_the_shapes_before_them() {
    let el = |x: i32| format!(r#"{{"ty":"el","p":{{"k":[{x},0]}},"s":{{"k":[2,2]}}}}"#);
    let fl = |c: &str, n: &str| format!(r#"{{"ty":"fl","nm":"{n}","c":{{"k":[{c}]}},"o":{{"k":100}}}}"#);
    // the fill in the group is of the first alone; that outside of both; the first in the list lies on top
    let a = anim(&shape(&format!(r#"{{"ty":"gr","nm":"G","it":[{},{},{{"ty":"tr","p":{{"k":[50,0]}},"o":{{"k":100}}}}]}},{},{}"#, el(1), fl("1,0,0", "A"), el(9), fl("0,0,1", "B")), ""), "");
    let f = fills(&a, 0.0);
    assert_eq!(f.iter().map(|x| x.0.len()).collect::<Vec<_>>(), [2, 1]);
    assert!(f[0].1 == Paint::Color([0.0, 0.0, 1.0, 1.0]) && f[1].1 == Paint::Color([1.0, 0.0, 0.0, 1.0]));
    assert!(near(f[0].2.at(f[0].0[0].nodes[0].p), [51.0, -1.0]) && near(f[1].2.at(f[1].0[0].nodes[0].p), [51.0, -1.0]));
    assert_eq!(a.slots().iter().map(|s| (s.id.as_str(), s.value.as_str())).collect::<Vec<_>>(), [("color:S/G/A", "#ff0000"), ("color:S/B", "#0000ff")]);
    let over = [("color:S/B".to_string(), "#0f0".to_string())].into();
    a.check(&over).unwrap();
    let Draw::Fill { paint, .. } = &a.frame(0.0, &over).items[0] else { panic!() };
    assert_eq!(*paint, Paint::Color([0.0, 1.0, 0.0, 1.0]));
    assert!(a.check(&[("color:S/B".to_string(), "greenish".to_string())].into()).unwrap_err().contains("no colour"));
    assert!(a.check(&[("color:nope".to_string(), "#000".to_string())].into()).unwrap_err().contains("it has no"));
    // three times, each 10 further and fainter
    let a = anim(&shape(&format!(r#"{},{},{{"ty":"rp","c":{{"k":3}},"o":{{"k":0}},"tr":{{"p":{{"k":[10,0]}},"so":{{"k":100}},"eo":{{"k":50}}}}}}"#, el(0), fl("1,1,1", "W")), ""), "");
    let f = fills(&a, 0.0);
    let mut x: Vec<f64> = f.iter().map(|f| f.2.at(f.0[0].nodes[0].p)[0]).collect();
    x.sort_by(f64::total_cmp);
    assert_eq!(x, [0.0, 10.0, 20.0]);
}
#[test]
fn gradients_mattes_masks_precomps() {
    let g = r#"{"ty":"rc","p":{"k":[0,0]},"s":{"k":[9,9]},"r":{"k":0}},{"ty":"gf","o":{"k":50},"t":1,"s":{"k":[0,0]},"e":{"k":[10,0]},"g":{"p":2,"k":{"k":[0,1,0,0,1,0,0,1,0,1,0.5,0]}}}"#;
    let a = anim(&shape(g, ""), "");
    let Paint::Gradient { stops, alpha, .. } = &fills(&a, 0.0)[0].1 else { panic!() };
    assert_eq!(*alpha, 0.5);
    assert_eq!(stops.iter().map(|s| (s.at, s.color)).collect::<Vec<_>>(), [(0.0, [1.0, 0.0, 0.0, 1.0]), (0.5, [0.5, 0.0, 0.5, 0.0]), (1.0, [0.0, 0.0, 1.0, 0.0])]);
    // a matte is of the layer above, or of the one that is named; it is not drawn itself
    let s = |ind: i32, more: &str| format!(r##"{{"ty":1,"nm":"L{ind}","ind":{ind},"ip":0,"op":60,"sw":10,"sh":10,"sc":"#102030","ks":{{}}{more}}}"##);
    let a = anim(&format!("{},{},{}", s(1, r#","td":1"#), s(2, r#","tt":2"#), s(3, r#","tt":1,"tp":2"#)), "");
    let f = a.frame(0.0, &Overrides::new());
    let m: Vec<_> = f.items.iter().map(|d| if let Draw::Group(g) = d { g.matte.as_ref().map(|m| (m.0, m.1.len())) } else { None }).collect();
    assert_eq!(m, [Some((MatteMode::Alpha, 1)), Some((MatteMode::AlphaInverted, 1))]);
    // a precomposition in its own time, clipped, later and twice as slow; by a remap
    let inner = shape(&format!(r#"{{"ty":"el","p":{{"k":[0,0]}},"s":{{"k":[2,2]}}}},{RED}"#), r#""p":{"a":1,"k":[{"t":0,"s":[0,0]},{"t":10,"s":[100,0]}]}"#);
    let assets = format!(r#","assets":[{{"id":"c","nm":"In","layers":[{inner}]}}]"#);
    let a = anim(r#"{"ty":0,"refId":"c","ind":1,"ip":0,"op":60,"st":4,"sr":2,"w":50,"h":40,"ks":{}}"#, &assets);
    let f = a.frame(14.0, &Overrides::new());
    let Draw::Group(g) = &f.items[0] else { panic!() };
    assert_eq!(g.clip.as_ref().unwrap().nodes[1].p, [50.0, 40.0]);
    let x = fills(&a, 14.0)[0].2.at([0.0, 0.0])[0];
    assert!((x - 50.0).abs() < 1e-6, "{x}");
    let a = anim(r#"{"ty":0,"refId":"c","ind":1,"ip":0,"op":60,"st":0,"w":50,"h":40,"tm":{"a":0,"k":0.2},"ks":{}}"#, &assets);
    assert!((fills(&a, 50.0)[0].2.at([0.0, 0.0])[0] - 60.0).abs() < 1e-6);
    assert_eq!(a.slots()[0].id, "color:In/S/Red");
}
#[test]
fn layers_are_there_from_to() {
    let s = |ip: i32, op: i32| format!(r##"{{"ty":1,"nm":"L","ip":{ip},"op":{op},"sw":10,"sh":10,"sc":"#102030","ks":{{}}}}"##);
    let a = anim(&s(5, 10), "");
    let n = |t: f64| a.frame(t, &Overrides::new()).items.len();
    assert_eq!([n(4.9), n(5.0), n(9.9), n(10.0)], [0, 1, 1, 0]);
}
#[test]
fn slots_and_texts() {
    let t = r#"{"ty":5,"nm":"Title","ind":1,"ip":0,"op":60,"ks":{},"t":{"d":{"k":[{"t":0,"s":{"s":20,"f":"F","t":"Hello\rworld","j":2,"tr":50,"lh":24,"fc":[1,0.5,0]}},{"t":30,"s":{"s":20,"f":"F","t":"Bye","fc":[0,0,0]}}]},"a":[]}}"#;
    let a = anim(t, r#","fonts":{"list":[{"fName":"F","fFamily":"Helvetica","fStyle":"Bold"}]}"#);
    let of = |n: f64, o: &Overrides| match &a.frame(n, o).items[0] {
        Draw::Text { text, .. } => text.clone(),
        d => panic!("{d:?}"),
    };
    let none = Overrides::new();
    assert_eq!((of(0.0, &none).doc.text.as_str(), of(30.0, &none).doc.text.as_str(), of(0.0, &none).family.as_str()), ("Hello\nworld", "Bye", "Helvetica"));
    let over = [("text:Title".to_string(), "你好".to_string()), ("color:Title".to_string(), "#ff0000".to_string())].into();
    let d = of(0.0, &over);
    assert_eq!((d.doc.text.as_str(), d.doc.fill), ("你好", Some([1.0, 0.0, 0.0, 1.0])));
    // a colour in a slot
    let s = shape(r#"{"ty":"el","p":{"k":[0,0]},"s":{"k":[2,2]}},{"ty":"fl","nm":"F","c":{"a":0,"k":[0,0,0],"sid":"brand"},"o":{"k":100}}"#, "");
    let a = anim(&s, r#","slots":{"brand":{"p":{"a":0,"k":[0,1,1]}}}"#);
    assert_eq!(fills(&a, 0.0)[0].1, Paint::Color([0.0, 1.0, 1.0, 1.0]));
    assert_eq!(a.slots()[0].id, "slot:brand");
    // letters that the file brings along
    let g = r##","chars":[{"ch":"A","size":100,"style":"Bold","fFamily":"Helvetica","w":60,"data":{"shapes":[{"ty":"gr","it":[{"ty":"sh","ks":{"k":{"c":true,"v":[[0,0],[50,0],[25,-70]],"i":[[0,0],[0,0],[0,0]],"o":[[0,0],[0,0],[0,0]]}}}]}]}}]"##;
    let t = t.replace("Hello\\rworld", "AA").replace("\"j\":2", "\"j\":0").replace("\"tr\":50", "\"tr\":0");
    let a = anim(&t, &format!(r#","fonts":{{"list":[{{"fName":"F","fFamily":"Helvetica","fStyle":"Bold"}}]}}{g}"#));
    let f = fills(&a, 0.0);
    assert!(f.len() == 2 && near(f[1].2.at([0.0, 0.0]), [12.0, 0.0]) && near(f[0].2.at([50.0, 0.0]), [10.0, 0.0]), "{f:?}");
}
#[test]
fn files_of_strangers() {
    for (f, says) in [
        ("", "no JSON"),
        ("[]", "no Lottie"),
        ("{}", "has no layers"),
        (r#"{"layers":[]}"#, "has no 'w'"),
        (r#"{"layers":[],"w":1e9,"h":10,"fr":30,"op":10}"#, "its size"),
        (r#"{"layers":[],"w":10,"h":10,"fr":0,"op":10}"#, "frames a second"),
        (r#"{"layers":[],"w":10,"h":10,"fr":30,"op":0}"#, "it lasts"),
        (r#"{"layers":[],"w":10,"h":10,"fr":30,"op":1e8}"#, "it lasts"),
    ] {
        let e = Animation::read(f.as_bytes()).err().unwrap();
        assert!(e.contains(says), "{f}: {e}");
    }
    let deep = r#"{"layers":"#.to_string() + &"[".repeat(5000) + &"]".repeat(5000) + r#","w":10,"h":10,"fr":30,"op":10}"#;
    assert!(Animation::read(deep.as_bytes()).err().unwrap().contains("no JSON"));
    // precompositions that show each other, and each twice as often as the one before
    let a = anim(r#"{"ty":0,"refId":"a","w":10,"h":10,"ip":0,"op":60,"ks":{}}"#, r#","assets":[{"id":"a","layers":[{"ty":0,"refId":"a","w":10,"h":10,"ip":0,"op":60,"ks":{}}]}]"#);
    assert!(a.frame(0.0, &Overrides::new()).cut);
    let two = |n: usize| format!(r#"{{"id":"{n}","layers":[{0},{0}]}}"#, format!(r#"{{"ty":0,"refId":"{}","w":10,"h":10,"ip":0,"op":60,"ks":{{}}}}"#, n + 1));
    let a = anim(r#"{"ty":0,"refId":"0","w":10,"h":10,"ip":0,"op":60,"ks":{}}"#, &format!(r#","assets":[{}]"#, (0..15).map(two).collect::<Vec<_>>().join(",")));
    let t = std::time::Instant::now();
    a.frame(0.0, &Overrides::new());
    assert!(t.elapsed().as_secs_f64() < 5.0);
    // parents in a circle
    let p = |i: i32, q: i32| format!(r##"{{"ty":1,"ind":{i},"parent":{q},"ip":0,"op":60,"sw":1,"sh":1,"sc":"#fff","ks":{{}}}}"##);
    anim(&format!("{},{}", p(1, 2), p(2, 1)), "").frame(0.0, &Overrides::new());
    // repeated for ever
    let el = r#"{"ty":"el","p":{"k":[0,0]},"s":{"k":[2,2]}}"#;
    let rp = r#"{"ty":"rp","c":{"k":1e9},"o":{"k":0},"tr":{"p":{"k":[1,0]}}}"#;
    let a = anim(&shape(&format!("{el},{RED},{rp},{rp},{rp},{rp}"), ""), "");
    let t = std::time::Instant::now();
    let f = a.frame(0.0, &Overrides::new());
    assert!(f.cut && t.elapsed().as_secs_f64() < 10.0, "{:?}", t.elapsed());
    // every byte another one, and every length
    let whole = format!(r#"{{"v":"5.7","fr":30,"ip":0,"op":60,"w":200,"h":100,"layers":[{}]}}"#, shape(&format!("{el},{RED},{{\"ty\":\"tm\",\"s\":{{\"k\":10}},\"e\":{{\"k\":60}},\"o\":{{\"k\":33}}}}"), ""));
    for n in (0..whole.len()).step_by(3) {
        let _ = Animation::read(&whole.as_bytes()[..n]);
        for b in [b'0', b'"', b'}', b'-', b'9'] {
            let mut f = whole.clone().into_bytes();
            f[n] = b;
            if let Ok(a) = Animation::read(&f) {
                a.frame(7.0, &Overrides::new());
            }
        }
    }
    for (f, ok) in [("images/a.png", true), ("../a.png", false), ("/etc/passwd", false), ("a/../../b", false), ("http://x/y.png", false), ("", false), ("a//b", false), ("./a.png", true)] {
        assert_eq!(beside(f).is_some(), ok, "{f}");
    }
}
#[test]
fn what_is_not_drawn_is_said() {
    let a = anim(
        r#"{"ty":4,"nm":"S","ip":0,"op":60,"ks":{"r":{"a":0,"k":3,"x":"var $bm_rt = time;"}},"ef":[{"ty":5}],"shapes":[{"ty":"zz"},{"ty":"mm","mm":3}]},{"ty":6},{"ty":77,"ks":{}}"#,
        "",
    );
    assert_eq!(a.left_out, ["effects", "zig-zag", "outlines that are cut out of each other", "expressions", "sound", "layers of an unknown kind"]);
}
/// What a colour is counted in is a fact of the file: an easing that goes beyond its end stays at the farthest colour, of every part of it.
#[test]
fn colours_that_go_beyond_their_end() {
    let spring = |from: &str, to: &str| {
        let fl = format!(r#"{{"ty":"fl","c":{{"a":1,"k":[{{"t":0,"s":[{from}],"o":{{"x":[0.3],"y":[0]}},"i":{{"x":[0.4],"y":[1.8]}}}},{{"t":30,"s":[{to}]}}]}},"o":{{"k":100}}}}"#);
        let a = anim(&shape(&format!(r#"{{"ty":"el","p":{{"k":[0,0]}},"s":{{"k":[10,10]}}}},{fl}"#), ""), "");
        (0..=40).map(|n| colour(&a, n as f64)).collect::<Vec<_>>()
    };
    let (mut beyond, mut seen) = (0, 0);
    for (from, to, axis, end) in [("0.2,0.2,0.2,1", "1,1,1,1", 0, 1.0), ("0.1,0.1,0.1,1", "0.1,0.1,1,1", 2, 1.0), ("0.5,0.5,0.5,0.2", "0.5,0.5,0.5,1", 3, 1.0), ("51,51,51,1", "255,0,0,1", 0, 1.0), ("0.2,0.2,0.2,51", "0.2,0.2,0.2,255", 3, 1.0), ("0,0,0,1", "1.1,0,0,1", 0, 1.0)] {
        let v = spring(from, to);
        // (it is there before it springs back, and stays there)
        let first = v.iter().position(|c| c[axis] >= end - 1e-9).unwrap_or_else(|| panic!("{from} to {to}: {v:?}"));
        assert!(first < 30, "{from} to {to}");
        for c in &v[first..] {
            assert!((c[axis] - end).abs() < 1e-9, "{from} to {to}: {v:?}");
            beyond += 1
        }
        assert!(v.iter().all(|c| c.iter().all(|x| (0.0..=1.0).contains(x))));
        seen += 1
    }
    assert!(seen == 6 && beyond > 60, "{beyond}");
    // (the choice that a person is offered is the one of the beginning)
    let fl = r#"{"ty":"fl","nm":"F","c":{"a":1,"k":[{"t":0,"s":[0.2,0.4,0.6,1]},{"t":9,"s":[1,1,1,1]}]},"o":{"k":100}}"#;
    assert_eq!(anim(&shape(fl, ""), "").slots()[0].value, "#336699");
}
fn colour(a: &Animation, n: f64) -> [f64; 4] {
    match fills(a, n)[0].1 {
        Paint::Color(c) => c,
        ref p => panic!("{p:?}"),
    }
}
/// Files of 0..255: by their version, and by what they say; the fourth number by itself.
#[test]
fn colours_of_old_files() {
    let of = |v: &str, k: &str| {
        let fl = format!(r#"{{"ty":"fl","c":{{"k":[{k}]}},"o":{{"k":100}}}}"#);
        let l = shape(&format!(r#"{{"ty":"el","p":{{"k":[0,0]}},"s":{{"k":[10,10]}}}},{fl}"#), "");
        let a = Animation::read(format!(r#"{{{v}"fr":30,"ip":0,"op":60,"w":200,"h":100,"layers":[{l}]}}"#).as_bytes()).unwrap();
        colour(&a, 0.0).map(|x| (x * 255.0).round() as i32)
    };
    for (v, k, want) in [
        (r#""v":"4.1.8","#, "255,128,0,255", [255, 128, 0, 255]),
        (r#""v":"4.0","#, "1,2,1,1", [1, 2, 1, 255]),
        (r#""v":"4.1.9","#, "1,0.5,0,1", [255, 128, 0, 255]),
        (r#""v":"4.10.0","#, "1,0.5,0,1", [255, 128, 0, 255]),
        (r#""v":"5.7.0","#, "255,128,0,1", [255, 128, 0, 255]),
        (r#""v":"5.7.0","#, "1,0.5,0,255", [255, 128, 0, 255]),
        (r#""v":"5.7.0","#, "1.2,0.5,-0.3,0.2", [255, 128, 0, 51]),
        (r#""v":"5.7.0","#, "1,0.5,0", [255, 128, 0, 255]),
        ("", "1,0.5,0,1", [255, 128, 0, 255]),
        (r#""v":"new","#, "1,0.5,0,1", [255, 128, 0, 255]),
    ] {
        assert_eq!(of(v, k), want, "{v} {k}");
    }
}

// ------------------------------------------------------------------ stops of gradients (b-mend21)
/// A gradient fill of a rectangle of 200 by 10 along x, its stops as a file has them (`p` colour stops, then opacity stops); `h`: the highlight of a radial one.
fn ramped(stops: &[f64], p: usize, radial: bool, h: f64) -> (Paint, Mat) {
    let g = format!(r#"{{"ty":"rc","p":{{"k":[100,50]}},"s":{{"k":[400,200]}},"r":{{"k":0}}}},{{"ty":"gf","o":{{"k":100}},"t":{},"s":{{"k":[0,5]}},"e":{{"k":[200,5]}},"h":{{"k":{h}}},"a":{{"k":30}},"g":{{"p":{p},"k":{{"k":{stops:?}}}}}}}"#, 1 + radial as u8);
    let f = fills(&anim(&shape(&g, ""), ""), 0.0);
    (f[0].1.clone(), f[0].2)
}
/// Straight colour and alpha of each pixel of the row in the middle.
fn row(p: &Paint, m: &Mat) -> Vec<[f64; 4]> {
    let px = ramp(p, m, [0, 5], [200, 1]).unwrap();
    px.chunks(4).map(|c| { let a = c[3] as f64 / 65535.0; [0, 1, 2].map(|k| if a > 0.0 { c[k] as f64 / 65535.0 / a } else { 0.0 }).into_iter().chain([a]).collect::<Vec<_>>().try_into().unwrap() }).collect()
}
/// SVG 1.1, 13.2.4, of stops in the order of their places: linear between them; of two in one place the latter holds from there on.
fn svg<const N: usize>(l: &[(f64, [f64; N])], t: f64) -> [f64; N] {
    if t < l[0].0 {
        return l[0].1;
    }
    let Some(i) = (0..l.len() - 1).rev().find(|i| l[*i].0 <= t && t < l[i + 1].0) else { return l[l.len() - 1].1 };
    let k = (t - l[i].0) / (l[i + 1].0 - l[i].0);
    std::array::from_fn(|c| l[i].1[c] + (l[i + 1].1[c] - l[i].1[c]) * k)
}
/// Every pixel that is not within a pixel and a half of an edge is what the stops say of its middle (within 1/500); `edges`: places along the line, 0..1.
fn as_svg(name: &str, got: &[[f64; 4]], colors: &[(f64, [f64; 3])], alphas: &[(f64, [f64; 1])], edges: &[f64]) -> Vec<String> {
    let mut bad = vec![];
    for (x, g) in got.iter().enumerate() {
        let m = x as f64 + 0.5;
        if edges.iter().any(|e| (m - e * 200.0).abs() < 1.5) {
            continue;
        }
        let t = m / 200.0;
        let (c, a) = (svg(colors, t), svg(alphas, t)[0]);
        let want = [c[0], c[1], c[2], a];
        // (where nothing is seen there is no colour)
        let from = if a < 0.01 { 3 } else { 0 };
        if (from..4).any(|k| (g[k] - want[k]).abs() > 0.002) {
            bad.push(format!("{name}: x {x}: {g:.3?}, not {want:.3?}"))
        }
    }
    bad
}
/// Opacity stops in one place are an edge of what is seen as colour stops are (SVG 1.1, 13.2.4: the latter one holds at the place); three in one place: the
/// first up to it, the last from it on; an edge of colour and one of opacity in one place, and apart.
#[test]
fn stops_in_one_place_are_an_edge() {
    let cases: [(&str, Vec<(f64, [f64; 3])>, Vec<(f64, [f64; 1])>); 5] = [
        ("seen, then not", vec![(0.0, [1.0, 0.0, 0.0]), (1.0, [0.0, 0.0, 1.0])], vec![(0.0, [1.0]), (0.5, [1.0]), (0.5, [0.0]), (1.0, [0.0])]),
        ("not, then seen", vec![(0.0, [0.9, 0.9, 0.1]), (1.0, [0.1, 0.6, 0.2])], vec![(0.0, [0.0]), (0.3, [0.0]), (0.3, [1.0]), (1.0, [1.0])]),
        ("both in one place", vec![(0.0, [1.0, 1.0, 1.0]), (0.6, [1.0, 1.0, 1.0]), (0.6, [0.0, 0.0, 0.0]), (1.0, [0.0, 0.0, 0.0])], vec![(0.0, [0.2]), (0.6, [0.2]), (0.6, [0.9]), (1.0, [0.9])]),
        ("three of opacity", vec![(0.0, [0.2, 0.4, 0.9]), (1.0, [0.9, 0.4, 0.2])], vec![(0.0, [1.0]), (0.4, [0.5]), (0.4, [0.1]), (0.4, [0.7]), (1.0, [0.0])]),
        ("three of colour, opacity apart", vec![(0.0, [0.0, 0.0, 0.0]), (0.7, [1.0, 0.0, 0.0]), (0.7, [0.0, 1.0, 0.0]), (0.7, [0.0, 0.0, 1.0]), (1.0, [1.0, 1.0, 1.0])], vec![(0.0, [0.3]), (0.25, [0.9]), (0.25, [0.4]), (1.0, [1.0])]),
    ];
    let mut bad = vec![];
    for (name, colors, alphas) in &cases {
        let flat: Vec<f64> = colors.iter().flat_map(|(o, c)| [*o, c[0], c[1], c[2]]).chain(alphas.iter().flat_map(|a| [a.0, a.1[0]])).collect();
        let (p, m) = ramped(&flat, colors.len(), false, 0.0);
        let edges: Vec<f64> = colors.windows(2).map(|w| (w[0].0, w[1].0)).chain(alphas.windows(2).map(|w| (w[0].0, w[1].0))).filter(|w| w.0 == w.1).map(|w| w.0).collect();
        bad.extend(as_svg(name, &row(&p, &m), colors, alphas, &edges));
    }
    assert!(bad.is_empty(), "{} pixels: {:#?}", bad.len(), &bad[..bad.len().min(12)]);
}
/// Stops that a file has out of order are drawn in the order of their places; of those in one place the latter of the file holds from there on.
#[test]
fn stops_out_of_their_order() {
    // as the file has them
    let colors = [(0.8, [0.0, 0.0, 1.0]), (0.1, [1.0, 0.0, 0.0]), (0.55, [0.0, 0.0, 0.0]), (0.5, [0.0, 1.0, 0.0]), (0.55, [1.0, 1.0, 1.0]), (1.0, [1.0, 1.0, 0.0])];
    let alphas = [(0.9, [0.2]), (0.0, [1.0]), (0.4, [0.6]), (0.3, [0.8])];
    let flat: Vec<f64> = colors.iter().flat_map(|(o, c)| [*o, c[0], c[1], c[2]]).chain(alphas.iter().flat_map(|a| [a.0, a.1[0]])).collect();
    let (p, m) = ramped(&flat, colors.len(), false, 0.0);
    let (mut c, mut a) = (colors.to_vec(), alphas.to_vec());
    // (stable)
    c.sort_by(|x, y| x.0.total_cmp(&y.0));
    a.sort_by(|x, y| x.0.total_cmp(&y.0));
    let bad = as_svg("out of order", &row(&p, &m), &c, &a, &[0.55]);
    assert!(bad.is_empty(), "{} pixels: {:#?}", bad.len(), &bad[..bad.len().min(12)]);
}
/// A highlight of 100 (and beyond) puts the focus at 99 of 100 of the radius, as lottie-web draws it; the same backwards: a focus on the circle has no cone.
#[test]
fn a_highlight_of_a_hundred() {
    let stops = [0.0, 1.0, 0.0, 0.0, 0.5, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0];
    let drawn = |h: f64| {
        let (p, m) = ramped(&stops, 3, true, h);
        let Paint::Gradient { from, to, focus, .. } = &p else { panic!("{p:?}") };
        let k = (focus[0] - from[0]).hypot(focus[1] - from[1]) / (to[0] - from[0]).hypot(to[1] - from[1]);
        (k, ramp(&p, &m, [0, 0], [200, 10]).unwrap())
    };
    for (h, near) in [(100.0, 99.0), (150.0, 99.0), (-100.0, -99.0), (-250.0, -99.0)] {
        let ((k, a), (l, b)) = (drawn(h), drawn(near));
        assert!((k - 0.99).abs() < 1e-9 && (l - 0.99).abs() < 1e-9, "{h}: focus at {k} of the radius, not 0.99");
        assert!(a == b, "a highlight of {h} is not drawn as one of {near}");
    }
    // (and a little below it is a little nearer)
    assert!((drawn(98.0).0 - 0.98).abs() < 1e-9);
}
