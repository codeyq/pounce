//! Cameras as files that other programs read: USD (text) and glTF. Every frame has its own transform, so that what moves by links or by a solve is as it was.
use super::*;

/// A camera at a moment of the file.
#[derive(Copy, Clone, Debug)]
pub struct Shot {
    /// Seconds.
    pub t: f64,
    pub cam: crate::Camera,
}
fn f(v: f64) -> String {
    let s = format!("{v:.9}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() { "0".into() } else { s.into() }
}
/// Where a camera stands in a world with y up, in units of `unit` px.
fn upright(c: &crate::Camera, unit: f64) -> M34 {
    let mut m = Y_UP.mul(&c.place).mul(&Y_UP);
    for r in &mut m.0 {
        r[3] /= unit
    }
    m
}
/// The height of what its picture falls on, mm: that of a Super 35 picture as wide as USD has it, 20.955 mm, by the shape of the frame.
fn film(aspect: f64) -> [f64; 2] {
    [20.955, 20.955 / aspect]
}
pub fn usda(name: &str, shots: &[Shot], rate: f64, aspect: f64, unit: f64) -> String {
    let word: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    let word = if word.is_empty() || word.starts_with(|c: char| c.is_ascii_digit()) { format!("Camera{word}") } else { word };
    let [w, h] = film(aspect);
    let end = shots.last().map_or(0.0, |s| s.t * rate);
    let mut o = format!("#usda 1.0\n(\n    defaultPrim = \"{word}\"\n    endTimeCode = {}\n    framesPerSecond = {}\n    metersPerUnit = 0.01\n    startTimeCode = {}\n    timeCodesPerSecond = {}\n    upAxis = \"Y\"\n)\n\n", f(end), f(rate), f(shots.first().map_or(0.0, |s| s.t * rate)), f(rate));
    o += &format!("def Camera \"{word}\"\n{{\n    float horizontalAperture = {}\n    float verticalAperture = {}\n", f(w), f(h));
    let flat = shots.first().and_then(|s| s.cam.flat);
    o += &format!("    token projection = \"{}\"\n", if flat.is_some() { "orthographic" } else { "perspective" });
    let row = |list: Vec<String>| list.iter().zip(shots).map(|(v, s)| format!("        {}: {v},\n", f(s.t * rate))).collect::<String>();
    let focal = |c: &crate::Camera| h * 0.5 / c.half();
    if let Some(v) = flat {
        // apertures are tenths of a unit
        o = o.replace(&format!("verticalAperture = {}", f(h)), &format!("verticalAperture = {}", f(v / unit * 10.0))).replace(&format!("horizontalAperture = {}", f(w)), &format!("horizontalAperture = {}", f(v / unit * 10.0 * aspect)))
    } else {
        o += &format!("    float focalLength.timeSamples = {{\n{}    }}\n", row(shots.iter().map(|s| f(focal(&s.cam))).collect()))
    }
    if let Some(s) = shots.first() {
        o += &format!("    float horizontalApertureOffset = {}\n    float verticalApertureOffset = {}\n", f(s.cam.shift[0] * h), f(-s.cam.shift[1] * h));
        let far = if s.cam.far < 1e8 { s.cam.far } else { 1e7 };
        o += &format!("    float2 clippingRange = ({}, {})\n", f(s.cam.near / unit), f(far / unit))
    }
    if shots.iter().any(|s| s.cam.lens > 0.0) {
        o += &format!("    float focusDistance.timeSamples = {{\n{}    }}\n", row(shots.iter().map(|s| f(s.cam.focus / unit)).collect()));
        o += &format!("    float fStop.timeSamples = {{\n{}    }}\n", row(shots.iter().map(|s| f(if s.cam.lens > 0.0 { focal(&s.cam) * 0.1 / (s.cam.lens / unit) } else { 0.0 })).collect()))
    }
    let m = |c: &crate::Camera| {
        let m = upright(c, unit).0;
        let col = |j: usize, w: &str| format!("({}, {}, {}, {w})", f(m[0][j]), f(m[1][j]), f(m[2][j]));
        format!("( {}, {}, {}, {} )", col(0, "0"), col(1, "0"), col(2, "0"), col(3, "1"))
    };
    o += &format!("    matrix4d xformOp:transform.timeSamples = {{\n{}    }}\n", row(shots.iter().map(|s| m(&s.cam)).collect()));
    o += "    uniform token[] xformOpOrder = [\"xformOp:transform\"]\n}\n";
    o
}
/// A name of a prim: letters, digits and _, not beginning with a digit, and not one that `taken` has.
fn prim_name(s: &str, taken: &mut Vec<String>) -> String {
    let w: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    let w = if w.is_empty() || w.starts_with(|c: char| c.is_ascii_digit()) { format!("_{w}") } else { w };
    let mut n = w.clone();
    let mut k = 1;
    while taken.contains(&n) {
        k += 1;
        n = format!("{w}_{k}")
    }
    taken.push(n.clone());
    n
}
/// A matrix as USD writes one: rows of a matrix that is applied from the right (columns of ours).
fn matrix(m: &M34) -> String {
    let m = m.0;
    let col = |j: usize, w: &str| format!("({}, {}, {}, {w})", f(m[0][j]), f(m[1][j]), f(m[2][j]));
    format!("( {}, {}, {}, {} )", col(0, "0"), col(1, "0"), col(2, "0"), col(3, "1"))
}
fn tuple(v: &[f64]) -> String {
    format!("({})", v.iter().map(|x| f(*x)).collect::<Vec<_>>().join(", "))
}
fn list<T>(v: &[T], each: impl Fn(&T) -> String) -> String {
    format!("[{}]", v.iter().map(each).collect::<Vec<_>>().join(", "))
}
/// A scene as a USD file (text) of its own: every part as a prim, with its transform (over time, frame by frame, where it moves), meshes with their texture
/// places, normals and materials (UsdPreviewSurface; their pictures where they lie in `dir` or below), places of meshes over time, cameras, lights
/// (UsdLux, as `usd::lamp` reads them) and what is around. `rate`: frames a second of what moves; `aspect`: of the pictures of its cameras.
/// What it cannot say is answered in words.
pub fn scene(a: &Asset, name: &str, rate: f64, aspect: f64, dir: Option<&std::path::Path>) -> (String, Vec<String>) {
    use std::fmt::Write as _;
    let rate = if rate > 0.0 && rate.is_finite() { rate } else { 24.0 };
    let mut said: Vec<String> = vec![];
    let mut say = |s: &str| {
        if !said.iter().any(|x| x == s) {
            said.push(s.into())
        }
    };
    let frames = ((a.length - a.begin).max(0.0) * rate).round().min(200_000.0) as usize;
    let times: Vec<f64> = (0..=frames).map(|i| a.begin + i as f64 / rate).collect();
    let up = if a.turn == Z_UP { "Z" } else { "Y" };
    let mut taken = vec![];
    let top = prim_name(name, &mut taken);
    let mut o = String::new();
    let _ = write!(
        o,
        "#usda 1.0\n(\n    defaultPrim = \"{top}\"\n    endTimeCode = {}\n    framesPerSecond = {}\n    metersPerUnit = {}\n    startTimeCode = 0\n    timeCodesPerSecond = {}\n    upAxis = \"{up}\"\n)\n\ndef Xform \"{top}\"\n{{\n",
        frames,
        f(rate),
        f(if a.metres > 0.0 { a.metres } else { 0.01 }),
        f(rate)
    );
    // materials
    let mut looks = vec![];
    let mut mats: Vec<String> = vec![];
    o += "    def Scope \"Looks\"\n    {\n";
    for (i, s) in a.surfaces.iter().enumerate() {
        let n = prim_name(if s.name.is_empty() { "Material" } else { &s.name }, &mut looks);
        let at = format!("/{top}/Looks/{n}");
        mats.push(at.clone());
        let _ = write!(o, "        def Material \"{n}\"\n        {{\n            token outputs:surface.connect = <{at}/Surface.outputs:surface>\n            def Shader \"Surface\"\n            {{\n                uniform token info:id = \"UsdPreviewSurface\"\n");
        let (color, glow) = if s.unlit {
            say("surfaces that light does not change are written as their glow");
            ([0.0; 3], [s.color[0], s.color[1], s.color[2]])
        } else {
            ([s.color[0], s.color[1], s.color[2]], s.glow)
        };
        let mut inputs = vec![
            format!("color3f inputs:diffuseColor = {}", tuple(&color)),
            format!("color3f inputs:emissiveColor = {}", tuple(&glow)),
            format!("float inputs:metallic = {}", f(s.metal)),
            format!("float inputs:roughness = {}", f(s.rough)),
            format!("float inputs:ior = {}", f(if s.unlit { 1.0 } else { s.ior })),
            format!("float inputs:opacity = {}", f(s.color[3])),
        ];
        if let Some(c) = s.cut.filter(|c| *c > 0.0) {
            inputs.push(format!("float inputs:opacityThreshold = {}", f(c)))
        }
        // pictures that lie in the folder of the file, by their names there
        let mut nodes = String::new();
        for (slot, (input, out)) in [("diffuseColor", "rgb"), ("roughness", "r"), ("metallic", "r"), ("", ""), ("normal", "rgb"), ("emissiveColor", "rgb"), ("opacity", "a")].iter().enumerate() {
            let Some(t) = &s.pictures[slot] else { continue };
            let file = match (a.pictures.get(t.picture), dir) {
                (Some(Source::File(p)), Some(d)) => p.strip_prefix(d).ok().map(|r| r.to_string_lossy().replace('\\', "/")),
                _ => None,
            };
            let Some(file) = file.filter(|_| !input.is_empty()) else {
                say("pictures on surfaces that do not lie in the folder of the file are not written: their surfaces are as their numbers say");
                continue;
            };
            let out = match (t.channel, *out) {
                (1, "r") | (0, "r") => "r",
                (2, _) => "g",
                (3, _) => "b",
                (4, _) => "a",
                (_, o) => o,
            };
            let ty = if out.len() == 1 { "float" } else if *input == "normal" { "normal3f" } else { "color3f" };
            inputs.retain(|x| !x.contains(&format!("inputs:{input} ")));
            // (what it is multiplied with)
            let k = match slot {
                COLOR => [color[0], color[1], color[2], 1.0],
                GLOW => [glow[0], glow[1], glow[2], 1.0],
                ROUGH => [s.rough; 4],
                METAL => [s.metal; 4],
                COVER => [s.color[3]; 4],
                // (normals lie from -1 to 1: UsdPreviewSurface Specification, UsdUVTexture)
                NORMAL => [2.0 * s.normals, 2.0 * s.normals, 2.0, 1.0],
                _ => [1.0; 4],
            };
            let mut scale = if k != [1.0; 4] { format!("                float4 inputs:scale = {}\n", tuple(&k)) } else { String::new() };
            if slot == NORMAL {
                scale += &format!("                float4 inputs:bias = {}\n", tuple(&[-s.normals, -s.normals, -1.0, 0.0]))
            }
            // (colours are codes of sRGB, the others numbers)
            scale += &format!("                token inputs:sourceColorSpace = \"{}\"\n", if matches!(slot, COLOR | GLOW) { "sRGB" } else { "raw" });
            inputs.push(format!("{ty} inputs:{input}.connect = <{at}/Picture{slot}.outputs:{out}>"));
            let wrap = |w: u8| ["repeat", "mirror", "clamp"][w.min(2) as usize];
            let _ = write!(
                nodes,
                "            def Shader \"Picture{slot}\"\n            {{\n                uniform token info:id = \"UsdUVTexture\"\n{scale}                asset inputs:file = @{}@\n                token inputs:wrapS = \"{}\"\n                token inputs:wrapT = \"{}\"\n                float2 inputs:st.connect = <{at}/{}.outputs:result>\n                {} outputs:{out}\n            }}\n",
                file.replace('@', "_"),
                wrap(t.wrap[0]),
                wrap(t.wrap[1]),
                if t.map != [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] { format!("Map{slot}") } else if t.second { "Places2".into() } else { "Places".into() },
                if out.len() == 1 { "float" } else { "float3" }
            );
            if t.map != [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
                // (what `usd` reads of a UsdTransform2d, backwards: a turn and a scale, then a move; v goes up there)
                let m = t.map;
                let (m00, m01, m10, m11) = (m[0][0], -m[0][1], -m[1][0], m[1][1]);
                let (o0, o1) = (m[0][2] - m01, 1.0 - m11 - m[1][2]);
                let (k0, k1) = ((m00 * m00 + m10 * m10).sqrt(), (m01 * m01 + m11 * m11).sqrt());
                let turn = m10.atan2(m00).to_degrees();
                if ((m00 * m01 + m10 * m11) / (k0 * k1).max(1e-12)).abs() > 1e-6 {
                    say("pictures that lie slanted are written as turned and scaled")
                }
                let _ = write!(
                    nodes,
                    "            def Shader \"Map{slot}\"\n            {{\n                uniform token info:id = \"UsdTransform2d\"\n                float2 inputs:in.connect = <{at}/{}.outputs:result>\n                float2 inputs:translation = {}\n                float2 inputs:scale = {}\n                float inputs:rotation = {}\n                float2 outputs:result\n            }}\n",
                    if t.second { "Places2" } else { "Places" },
                    tuple(&[o0, o1]),
                    tuple(&[k0, k1]),
                    f(turn)
                );
            }
        }
        for x in inputs {
            let _ = writeln!(o, "                {x}");
        }
        o += "                token outputs:surface\n            }\n";
        if !nodes.is_empty() {
            o += &nodes;
            o += "            def Shader \"Places\"\n            {\n                uniform token info:id = \"UsdPrimvarReader_float2\"\n                string inputs:varname = \"st\"\n                float2 outputs:result\n            }\n";
            o += "            def Shader \"Places2\"\n            {\n                uniform token info:id = \"UsdPrimvarReader_float2\"\n                string inputs:varname = \"st1\"\n                float2 outputs:result\n            }\n";
        }
        o += "        }\n";
        let _ = i;
    }
    o += "    }\n";
    // parts, each under what it hangs on
    let mut kids: Vec<Vec<usize>> = vec![vec![]; a.parts.len()];
    let mut roots = vec![];
    for (i, p) in a.parts.iter().enumerate() {
        match p.parent.filter(|u| *u < a.parts.len() && *u != i) {
            Some(u) => kids[u].push(i),
            None => roots.push(i),
        }
    }
    let mut names: Vec<Vec<String>> = vec![vec![]; a.parts.len() + 1];
    // (depth first, a stack of what is open; parts that go round are left out)
    let mut seen = vec![false; a.parts.len()];
    let mut todo: Vec<(usize, usize, bool)> = roots.iter().rev().map(|r| (*r, 1, false)).collect();
    while let Some((i, deep, close)) = todo.pop() {
        let pad = "    ".repeat(deep);
        if close {
            let _ = writeln!(o, "{pad}}}");
            continue;
        }
        if seen[i] || deep > DEEPEST {
            continue;
        }
        seen[i] = true;
        let p = &a.parts[i];
        let slot = p.parent.map_or(a.parts.len(), |u| u);
        let n = prim_name(&p.name, &mut names[slot]);
        let one = (p.bodies.len() == 1 && p.camera.is_none() && p.light.is_none()).then(|| &p.bodies[0]);
        let ty = match (&p.camera, &p.light, one.and_then(|b| a.meshes.get(b.mesh))) {
            (Some(_), _, _) => "Camera",
            (_, Some(l), _) => match l.kind {
                LampKind::Sun => "DistantLight",
                LampKind::Around => "DomeLight",
                // (what shines to one side, all of it)
                LampKind::Spot if l.cone >= 179.999 => "DiskLight",
                _ => "SphereLight",
            },
            (_, _, Some(g)) if g.dots => "Points",
            (_, _, Some(_)) => "Mesh",
            _ => "Xform",
        };
        // (what a prim says beyond its type is of schemas that it applies: OpenUSD, UsdShadeMaterialBindingAPI, UsdLuxShapingAPI and UsdLuxShadowAPI)
        let mut apis = vec![];
        match (&p.light, ty) {
            (Some(l), _) => {
                if shaped(l) {
                    apis.push("ShapingAPI")
                }
                if p.reach.as_deref().is_some_and(|r| !r.shadows) {
                    apis.push("ShadowAPI")
                }
            }
            (_, "Mesh") => apis.push(BINDS),
            _ => {}
        }
        opens(&mut o, &pad, ty, &n, &apis);
        let inner = format!("{pad}    ");
        // its transform
        let local = |t: f64| p.steps.iter().fold(M34::ID, |m, s| m.mul(&s.at(t)));
        let moves = p.steps.iter().any(|s| s.moves());
        if moves && times.len() > 1 {
            let _ = writeln!(o, "{inner}matrix4d xformOp:transform.timeSamples = {{");
            for (k, t) in times.iter().enumerate() {
                let _ = writeln!(o, "{inner}    {k}: {},", matrix(&local(*t)));
            }
            let _ = writeln!(o, "{inner}}}");
        } else {
            let _ = writeln!(o, "{inner}matrix4d xformOp:transform = {}", matrix(&local(a.begin)));
        }
        let _ = writeln!(o, "{inner}uniform token[] xformOpOrder = [{}\"xformOp:transform\"]", if p.alone { "\"!resetXformStack!\", " } else { "" });
        if p.hidden {
            let _ = writeln!(o, "{inner}token visibility = \"invisible\"");
        }
        if p.scales.is_some() {
            say("scales that are handed down otherwise than USD does are written as they are multiplied")
        }
        if let Some(c) = &p.camera {
            camera_of(&mut o, &inner, c, &times, aspect)
        }
        if let Some(l) = &p.light {
            lamp_of(&mut o, &inner, l, p.reach.as_deref(), a, dir, &mut say)
        }
        match one {
            Some(b) => body_of(&mut o, &inner, a, b, &mats, &times, &mut say),
            None => {
                let mut own = vec![];
                for b in &p.bodies {
                    let m = prim_name("Mesh", &mut own);
                    let dots = a.meshes.get(b.mesh).is_some_and(|g| g.dots);
                    opens(&mut o, &inner, if dots { "Points" } else { "Mesh" }, &m, if dots { &[] } else { &[BINDS] });
                    body_of(&mut o, &format!("{inner}    "), a, b, &mats, &times, &mut say);
                    let _ = writeln!(o, "{inner}}}");
                }
            }
        }
        todo.push((i, deep, true));
        for k in kids[i].iter().rev() {
            todo.push((*k, deep + 1, false))
        }
    }
    o += "}\n";
    (o, said)
}
fn camera_of(o: &mut String, pad: &str, c: &Lens, times: &[f64], aspect: f64) {
    use std::fmt::Write as _;
    let h = 20.955 / aspect.max(1e-6);
    match c.flat {
        // (apertures are tenths of a unit)
        Some(v) => {
            let _ = write!(o, "{pad}token projection = \"orthographic\"\n{pad}float verticalAperture = {}\n{pad}float horizontalAperture = {}\n", f(v * 10.0), f(v * 10.0 * aspect));
        }
        None => {
            let _ = write!(o, "{pad}token projection = \"perspective\"\n{pad}float verticalAperture = {}\n{pad}float horizontalAperture = {}\n", f(h), f(h * aspect));
        }
    }
    let focal = |fov: f64| h * 0.5 / (fov.clamp(0.1, 175.0).to_radians() * 0.5).tan();
    match &c.fovs {
        Some(_) if times.len() > 1 => {
            let _ = writeln!(o, "{pad}float focalLength.timeSamples = {{");
            for (k, t) in times.iter().enumerate() {
                let _ = writeln!(o, "{pad}    {k}: {},", f(focal(c.fov_at(*t))));
            }
            let _ = writeln!(o, "{pad}}}");
        }
        _ => {
            let _ = writeln!(o, "{pad}float focalLength = {}", f(focal(c.fov)));
        }
    }
    let _ = write!(o, "{pad}float horizontalApertureOffset = {}\n{pad}float verticalApertureOffset = {}\n", f(c.shift[0] * h), f(-c.shift[1] * h));
    if c.focus > 0.0 {
        let _ = writeln!(o, "{pad}float focusDistance = {}", f(c.focus));
    }
    if c.lens > 0.0 {
        let _ = writeln!(o, "{pad}float fStop = {}", f(focal(c.fov) * 0.1 / c.lens));
    }
}
/// What says which surface is on something.
const BINDS: &str = "MaterialBindingAPI";
/// A light that shines into a cone.
fn shaped(l: &Lamp) -> bool {
    l.kind == LampKind::Spot && l.cone < 179.999
}
/// A prim of a type, with the schemas that it applies, up to where what is in it begins.
fn opens(o: &mut String, pad: &str, ty: &str, name: &str, apis: &[&str]) {
    use std::fmt::Write as _;
    let _ = write!(o, "{pad}def {ty} \"{name}\"");
    if !apis.is_empty() {
        let _ = write!(o, " (\n{pad}    prepend apiSchemas = [{}]\n{pad})", apis.iter().map(|a| format!("\"{a}\"")).collect::<Vec<_>>().join(", "));
    }
    let _ = write!(o, "\n{pad}{{\n");
}
fn lamp_of(o: &mut String, pad: &str, l: &Lamp, r: Option<&Reach>, a: &Asset, dir: Option<&std::path::Path>, say: &mut dyn FnMut(&str)) {
    use std::fmt::Write as _;
    let r = r.cloned().unwrap_or_default();
    let top = l.color.iter().fold(0.0f64, |m, v| m.max(*v));
    let color = if top > 0.0 { l.color.map(|v| v / top) } else { [1.0; 3] };
    // what it gives at a unit: of a ball, its radiance times the area of a disc of its radius (`usd::lamp`)
    let k = match l.kind {
        LampKind::Sun => {
            let _ = writeln!(o, "{pad}float inputs:angle = {}\n{pad}bool inputs:normalize = 1", f(l.size));
            top
        }
        LampKind::Around => top,
        _ => {
            let radius = if l.size > 0.0 { l.size * 0.5 } else { 0.5 };
            let _ = writeln!(o, "{pad}float inputs:radius = {}", f(radius));
            if l.size <= 0.0 && !(l.kind == LampKind::Spot && l.cone >= 179.999) {
                let _ = writeln!(o, "{pad}bool treatAsPoint = 1");
            }
            if l.kind == LampKind::Spot && l.cone >= 179.999 && l.soft < 1.0 {
                say("lights that shine to one side fade towards their rim")
            }
            if shaped(l) {
                let _ = writeln!(o, "{pad}float inputs:shaping:cone:angle = {}\n{pad}float inputs:shaping:cone:softness = {}", f(l.cone * 0.5), f(l.soft));
            }
            if r.unit <= 0.0 {
                say("lights that do not fall off fall with the square of the distance in USD: as strong as here at a unit")
            }
            // (as strong as its colour at `unit`: so much more at one)
            top / (std::f64::consts::PI * radius * radius) * if r.unit > 0.0 { r.unit * r.unit } else { 1.0 }
        }
    };
    let _ = writeln!(o, "{pad}color3f inputs:color = {}\n{pad}float inputs:intensity = {}", tuple(&color), f(k));
    if !r.shadows {
        let _ = writeln!(o, "{pad}bool inputs:shadow:enable = 0");
    }
    if r.kelvin > 0.0 {
        let _ = writeln!(o, "{pad}bool inputs:enableColorTemperature = 1\n{pad}float inputs:colorTemperature = {}", f(r.kelvin));
    }
    if let Some(i) = r.picture {
        match (a.pictures.get(i), dir) {
            (Some(Source::File(p)), Some(d)) if p.starts_with(d) => {
                let _ = writeln!(o, "{pad}asset inputs:texture:file = @{}@\n{pad}token inputs:texture:format = \"latlong\"", p.strip_prefix(d).map(|x| x.to_string_lossy().replace('\\', "/")).unwrap_or_default().replace('@', "_"));
            }
            _ => say("pictures of what is around that do not lie in the folder of the file are not written"),
        }
    }
}
fn body_of(o: &mut String, pad: &str, a: &Asset, b: &Body, mats: &[String], times: &[f64], say: &mut dyn FnMut(&str)) {
    use std::fmt::Write as _;
    let Some(g) = a.meshes.get(b.mesh) else { return };
    let point = |p: &[f32; 3]| tuple(&p.map(f64::from));
    if b.skin.is_some() || !b.blends.is_empty() {
        say("bones and shapes are not written: meshes are as they are at rest")
    }
    if g.moved.len() > 1 {
        let _ = writeln!(o, "{pad}point3f[] points.timeSamples = {{");
        // (at the frames, as they are between the samples of the file)
        for (k, t) in times.iter().enumerate() {
            let at: Vec<f64> = g.moved.iter().map(|m| m.0).collect();
            let (i, j, w) = Track::around(&at, *t);
            let (p, q) = (&g.moved[i].1, &g.moved[j].1);
            let v: Vec<[f32; 3]> = if p.len() == q.len() { p.iter().zip(q).map(|(p, q)| std::array::from_fn(|c| p[c] + (q[c] - p[c]) * w as f32)).collect() } else { p.clone() };
            let _ = writeln!(o, "{pad}    {k}: {},", list(&v, point));
        }
        let _ = writeln!(o, "{pad}}}");
    } else {
        let _ = writeln!(o, "{pad}point3f[] points = {}", list(&g.places, point));
    }
    if g.dots {
        let _ = writeln!(o, "{pad}float[] widths = {}", list(&g.widths, |w| f(*w as f64)));
        if !g.colors.is_empty() {
            let _ = writeln!(o, "{pad}color3f[] primvars:displayColor = {} (\n{pad}    interpolation = \"vertex\"\n{pad})", list(&g.colors, |c| tuple(&light_of(*c))));
        }
        return;
    }
    let n = g.corners.len() / 3;
    let _ = writeln!(o, "{pad}int[] faceVertexCounts = {}", list(&vec![3; n], |c| c.to_string()));
    let _ = writeln!(o, "{pad}int[] faceVertexIndices = {}", list(&g.corners[..n * 3], |c| c.place.to_string()));
    let _ = writeln!(o, "{pad}uniform token subdivisionScheme = \"none\"");
    if g.corners.iter().all(|c| c.normal.is_some()) {
        let _ = writeln!(o, "{pad}normal3f[] primvars:normals = {} (\n{pad}    interpolation = \"faceVarying\"\n{pad})", list(&g.corners[..n * 3], |c| point(&c.normal.unwrap_or_default())));
    }
    // (their v goes up)
    let _ = writeln!(o, "{pad}texCoord2f[] primvars:st = {} (\n{pad}    interpolation = \"faceVarying\"\n{pad})", list(&g.corners[..n * 3], |c| tuple(&[c.uv[0] as f64, 1.0 - c.uv[1] as f64])));
    if g.corners.iter().any(|c| c.uv2 != [0.0; 2]) {
        let _ = writeln!(o, "{pad}texCoord2f[] primvars:st1 = {} (\n{pad}    interpolation = \"faceVarying\"\n{pad})", list(&g.corners[..n * 3], |c| tuple(&[c.uv2[0] as f64, 1.0 - c.uv2[1] as f64])));
    }
    // (a face of which nothing is said has the first surface, as it is drawn)
    let of = |i: usize| g.mats.get(i).copied().unwrap_or(0);
    let used: Vec<u32> = {
        let mut u: Vec<u32> = (0..n).map(of).collect();
        u.sort();
        u.dedup();
        u
    };
    let mat = |k: u32| b.mats.get(k as usize).or(b.mats.last()).copied().flatten().and_then(|s| mats.get(s));
    match used.as_slice() {
        [] | [_] => {
            if let Some(m) = used.first().map_or(mat(0), |k| mat(*k)) {
                let _ = writeln!(o, "{pad}rel material:binding = <{m}>");
            }
        }
        _ => {
            // (every face is in one of the parts, and in one alone: OpenUSD, UsdGeomSubset)
            let _ = writeln!(o, "{pad}uniform token subsetFamily:materialBind:familyType = \"partition\"");
            for k in used {
                let faces: Vec<usize> = (0..n).filter(|i| of(*i) == k).collect();
                opens(o, pad, "GeomSubset", &format!("Part{k}"), &[BINDS]);
                let _ = write!(o, "{pad}    uniform token elementType = \"face\"\n{pad}    uniform token familyName = \"materialBind\"\n{pad}    int[] indices = {}\n", list(&faces, |i| i.to_string()));
                if let Some(m) = mat(k) {
                    let _ = writeln!(o, "{pad}    rel material:binding = <{m}>");
                }
                let _ = writeln!(o, "{pad}}}");
            }
        }
    }
}
/// Linear light of the sRGB codes of a corner.
fn light_of(c: u32) -> [f64; 3] {
    let d = |v: u32| {
        let s = (v & 255) as f64 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    [d(c), d(c >> 8), d(c >> 16)]
}
/// A turn as a quaternion x, y, z, w.
pub fn quat(m: &M34) -> [f64; 4] {
    let r = &m.0;
    let t = r[0][0] + r[1][1] + r[2][2];
    let q = if t > 0.0 {
        let s = (t + 1.0).sqrt() * 2.0;
        [(r[2][1] - r[1][2]) / s, (r[0][2] - r[2][0]) / s, (r[1][0] - r[0][1]) / s, 0.25 * s]
    } else if r[0][0] > r[1][1] && r[0][0] > r[2][2] {
        let s = (1.0 + r[0][0] - r[1][1] - r[2][2]).sqrt() * 2.0;
        [0.25 * s, (r[0][1] + r[1][0]) / s, (r[0][2] + r[2][0]) / s, (r[2][1] - r[1][2]) / s]
    } else if r[1][1] > r[2][2] {
        let s = (1.0 + r[1][1] - r[0][0] - r[2][2]).sqrt() * 2.0;
        [(r[0][1] + r[1][0]) / s, 0.25 * s, (r[1][2] + r[2][1]) / s, (r[0][2] - r[2][0]) / s]
    } else {
        let s = (1.0 + r[2][2] - r[0][0] - r[1][1]).sqrt() * 2.0;
        [(r[0][2] + r[2][0]) / s, (r[1][2] + r[2][1]) / s, 0.25 * s, (r[1][0] - r[0][1]) / s]
    };
    let n = q.iter().map(|v| v * v).sum::<f64>().sqrt().max(1e-12);
    q.map(|v| v / n)
}
fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in b.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            s.push(if k > c.len() { '=' } else { T[(v >> (18 - 6 * k) & 63) as usize] as char })
        }
    }
    s
}
/// One file, with its numbers in it. The lens is that of the first moment (glTF has no keys for it).
pub fn gltf(name: &str, shots: &[Shot], aspect: f64, unit: f64) -> Result<String> {
    use serde_json::json;
    let first = shots.first().context("a camera without a moment")?.cam;
    let mut q: Vec<[f64; 4]> = vec![];
    let mut at = vec![];
    for s in shots {
        let m = upright(&s.cam, unit);
        let mut x = quat(&m);
        // the shorter way from the one before
        if q.last().is_some_and(|p| (0..4).map(|i| p[i] * x[i]).sum::<f64>() < 0.0) {
            x = x.map(|v| -v)
        }
        q.push(x);
        at.push(m.col(3))
    }
    let n = shots.len();
    let mut b: Vec<u8> = vec![];
    let put = |b: &mut Vec<u8>, v: &[f64]| v.iter().for_each(|x| b.extend((*x as f32).to_le_bytes()));
    put(&mut b, &shots.iter().map(|s| s.t).collect::<Vec<_>>());
    put(&mut b, at.as_flattened());
    put(&mut b, q.as_flattened());
    let far = if first.far < 1e8 { json!(first.far / unit) } else { json!(null) };
    let mut lens = match first.flat {
        Some(h) => json!({"type": "orthographic", "orthographic": {"xmag": h / unit * 0.5 * aspect, "ymag": h / unit * 0.5, "znear": first.near / unit, "zfar": if first.far < 1e8 { first.far / unit } else { 1e5 }}}),
        None => json!({"type": "perspective", "perspective": {"yfov": first.fov.to_radians(), "aspectRatio": aspect, "znear": first.near / unit}}),
    };
    if first.flat.is_none() && !far.is_null() {
        lens["perspective"]["zfar"] = far
    }
    lens["name"] = json!(name);
    let mut j = json!({
        "asset": {"version": "2.0", "generator": "Pounce"},
        "scene": 0, "scenes": [{"nodes": [0]}],
        "nodes": [{"name": name, "camera": 0, "translation": at[0], "rotation": q[0]}],
        "cameras": [lens],
        "buffers": [{"byteLength": b.len(), "uri": format!("data:application/octet-stream;base64,{}", base64(&b))}],
        "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": n * 4}, {"buffer": 0, "byteOffset": n * 4, "byteLength": n * 12}, {"buffer": 0, "byteOffset": n * 16, "byteLength": n * 16}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": n, "type": "SCALAR", "min": [shots[0].t as f32], "max": [shots[n - 1].t as f32]},
            {"bufferView": 1, "componentType": 5126, "count": n, "type": "VEC3"},
            {"bufferView": 2, "componentType": 5126, "count": n, "type": "VEC4"},
        ],
    });
    if n > 1 {
        j["animations"] = json!([{"samplers": [{"input": 0, "output": 1, "interpolation": "LINEAR"}, {"input": 0, "output": 2, "interpolation": "LINEAR"}], "channels": [{"sampler": 0, "target": {"node": 0, "path": "translation"}}, {"sampler": 1, "target": {"node": 0, "path": "rotation"}}]}])
    }
    Ok(serde_json::to_string_pretty(&j)?)
}
