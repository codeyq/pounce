//! vr-180: the picture in a headset, by the page that its browser opens (src/xr.js). No headset is here: the script runs in the JavaScript of the system against a stand-in of one
//! (a head that is turned and has stepped ahead, two eyes with lenses of 90 degrees) and of WebGL, which writes down what it is told to draw. What is drawn is compared with where the light
//! of each direction lies in the picture.
use pn_base::sys::js;

const XR: &str = include_str!("../src/xr.js");
/// `navigator`, `document` and the rest of the page as far as the script knows it. `head`: to the right, up (degrees), steps ahead (m).
fn stage(how: &str, head: [f64; 3], headset: bool) -> String {
    let (y, p) = (head[0].to_radians(), head[1].to_radians());
    // the head in the room: first up, then to the right; columns
    let (sy, cy, sp, cp) = (-y.sin(), y.cos(), p.sin(), p.cos());
    let r = [[cy, 0.0, -sy], [sy * sp, cp, cy * sp], [sy * cp, -sp, cy * cp]];
    let eye = [0.0, 0.0, -head[2]];
    // and back: the room as the head sees it
    let t: Vec<f64> = (0..3).map(|i| -(0..3).map(|k| r[i][k] * eye[k]).sum::<f64>()).collect();
    let m = [r[0][0], r[1][0], r[2][0], 0.0, r[0][1], r[1][1], r[2][1], 0.0, r[0][2], r[1][2], r[2][2], 0.0, t[0], t[1], t[2], 1.0];
    format!(
        r#"
const said = [], el = {{}}, seen = {{ pictures: 1, errors: "" }}, how = {how}; let next = null, drawn = 0;
const $ = id => el[id] || (el[id] = {{ id, hidden: true }});
const say = i => "word " + i, draw = () => {{ drawn++; }};
const gl = new Proxy({{}}, {{ get: (_, k) => /^[A-Z0-9_]+$/.test(k) ? k : k.startsWith("get") ? (_p, n) => n : (...a) => {{ said.push([k, ...a]); return k === "makeXRCompatible" ? Promise.resolve() : {{}}; }} }});
const document = {{ createElement: () => ({{ getContext: kind => {{ said.push(["context", kind]); return gl; }} }}) }};
class XRWebGLLayer {{ constructor() {{ this.framebuffer = "of the headset"; }} getViewport(v) {{ return {{ x: v.eye === "left" ? 0 : 1000, y: 0, width: 1000, height: 1100 }}; }} }}
const near = 0.1, far = 100;
// 90 degrees across and up (WebXR, projectionMatrix: columns)
const lens = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, (near + far) / (near - far), -1, 0, 0, 2 * near * far / (near - far), 0];
const pose = {{ views: ["left", "right"].map(eye => ({{ eye, projectionMatrix: lens, transform: {{ inverse: {{ matrix: {m:?} }} }} }})) }};
const session = {{ renderState: {{}}, updateRenderState: async s => {{ session.renderState = s; }}, requestReferenceSpace: async k => k, requestAnimationFrame: f => {{ next = f; }}, end: () => session.onend() }};
const navigator = {{ xr: {{ isSessionSupported: async k => {headset} && k === "immersive-vr", requestSession: async () => session }} }};
const frames = n => {{ for (let i = 0; i < n; i++) next(0, {{ getViewerPose: s => s === "local" ? pose : null }}); }};
{XR}
xr.offer().then(() => {{ if ($("headset").onclick) $("headset").onclick(); }});
"#
    )
}
/// What was drawn: the points (x, y, z, u, v), of each eye the matrix, the part of the picture and the window; how often a picture was given to the headset.
struct Drawn {
    points: Vec<[f64; 5]>,
    eyes: Vec<(Vec<f64>, Vec<f64>, Vec<f64>)>,
    given: usize,
}
fn drawn(how: &str, head: [f64; 3]) -> Drawn {
    let out = js::run(&stage(how, head, true), r#"frames(1); ({ said: said.map(s => s.map(x => x && x.buffer ? Array.from(x) : x)), errors: seen.errors, word: $("headset").textContent, drawn })"#, &mut |_| Ok(String::new())).unwrap();
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!((v["errors"].as_str(), v["word"].as_str(), v["drawn"].as_i64()), (Some(""), Some("word 8"), Some(1)), "{out}");
    let said = v["said"].as_array().unwrap();
    let of = |name: &str| said.iter().filter(|s| s[0] == name).cloned().collect::<Vec<_>>();
    let nums = |v: &serde_json::Value| v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect::<Vec<f64>>();
    let b = of("bufferData");
    let points: Vec<[f64; 5]> = nums(&b[0][2]).chunks(5).map(|c| c.try_into().unwrap()).collect();
    // (every triangle is of points that there are, and all of them are drawn)
    let net = nums(&b[1][2]);
    assert!(net.iter().all(|i| (*i as usize) < points.len()) && net.len() % 3 == 0);
    let d = of("drawElements");
    assert_eq!((d.len(), d[0][2].as_u64()), (2, Some(net.len() as u64)), "{d:?}");
    let eye: Vec<_> = of("uniformMatrix4fv").iter().filter(|m| m[1] == "eye").map(|m| nums(&m[3])).collect();
    let part: Vec<_> = of("uniform4fv").iter().map(|m| nums(&m[2])).collect();
    let window: Vec<_> = of("viewport").iter().map(|m| nums(&serde_json::Value::Array(m.as_array().unwrap()[1..].to_vec()))).collect();
    assert_eq!(of("bindFramebuffer")[0][2], "of the headset");
    Drawn { points, eyes: (0..2).map(|i| (eye[i].clone(), part[i].clone(), window[i].clone())).collect(), given: of("texImage2D").len() }
}
/// Where a point is seen: to the right and up, from -1 to 1 of what the lens shows; None: behind.
fn on_screen(m: &[f64], p: &[f64]) -> Option<[f64; 2]> {
    let v: Vec<f64> = (0..3).map(|i| m[i] * p[0] + m[4 + i] * p[1] + m[8 + i] * p[2] + m[12 + i]).collect();
    (v[2] < -1e-3).then(|| [v[0] / -v[2], v[1] / -v[2]])
}
/// The direction of the room (yaw, pitch) that a head which is turned so sees at a place of the lens.
fn direction(head: [f64; 3], at: [f64; 2]) -> [f64; 2] {
    let (y, p) = (head[0].to_radians(), head[1].to_radians());
    let d = [at[0], at[1], -1.0];
    // up by p, then to the right by y
    let d = [d[0], d[1] * p.cos() - d[2] * p.sin(), d[1] * p.sin() + d[2] * p.cos()];
    let d = [d[0] * y.cos() - d[2] * y.sin(), d[1], d[0] * y.sin() + d[2] * y.cos()];
    let n = d.iter().map(|x| x * x).sum::<f64>().sqrt();
    [d[0].atan2(-d[2]), (d[1] / n).asin()]
}
#[test]
fn every_direction_shows_its_place_of_the_picture() {
    use std::f64::consts::PI;
    for (around, wide) in [("sphere", 2.0 * PI), ("half", PI)] {
        for head in [[0.0, 0.0, 0.0], [35.0, 0.0, 0.0], [-60.0, 20.0, 1.0], [10.0, -50.0, 0.5]] {
            let d = drawn(&format!(r#"{{"around": "{around}", "eyes": "beside", "shape": 2}}"#), head);
            let mut seen = 0;
            for p in &d.points {
                let Some(at) = on_screen(&d.eyes[0].0, p).filter(|a| a[0].abs() < 1.0 && a[1].abs() < 1.0) else { continue };
                let [yaw, pitch] = direction(head, at);
                if pitch.abs() > 1.5 || yaw.abs() > 0.49 * wide {
                    continue;
                }
                // (equirectangular: yaw across, pitch from above)
                let want = [yaw / wide + 0.5, 0.5 - pitch / PI];
                assert!((p[3] - want[0]).abs() < 1e-5 && (p[4] - want[1]).abs() < 1e-5, "{around} {head:?}: {p:?} at {at:?}, not {want:?}");
                seen += 1
            }
            assert!(seen > 300, "{around} {head:?}: {seen}");
        }
        // nothing lies behind one of the half in front
        let d = drawn(&format!(r#"{{"around": "{around}", "eyes": "", "shape": 2}}"#), [180.0, 0.0, 0.0]);
        let behind = d.points.iter().filter(|p| on_screen(&d.eyes[0].0, &p[..]).is_some_and(|a| a[0].abs() < 1.0 && a[1].abs() < 0.8)).count();
        assert_eq!(behind > 0, around == "sphere", "{behind}");
    }
}
#[test]
fn each_eye_sees_its_half_of_the_picture() {
    for (eyes, left, right) in [("", [1.0, 1.0, 0.0, 0.0], [1.0, 1.0, 0.0, 0.0]), ("beside", [0.5, 1.0, 0.0, 0.0], [0.5, 1.0, 0.5, 0.0]), ("above", [1.0, 0.5, 0.0, 0.0], [1.0, 0.5, 0.0, 0.5])] {
        for around in ["sphere", "half", ""] {
            let d = drawn(&format!(r#"{{"around": "{around}", "eyes": "{eyes}", "shape": 1.5}}"#), [0.0; 3]);
            assert_eq!((&d.eyes[0].1[..], &d.eyes[1].1[..]), (&left[..], &right[..]), "{around} {eyes}");
            assert_eq!((&d.eyes[0].2[..], &d.eyes[1].2[..]), (&[0.0, 0.0, 1000.0, 1100.0][..], &[1000.0, 0.0, 1000.0, 1100.0][..]));
        }
    }
}
#[test]
fn a_flat_picture_is_a_screen() {
    let at = |ahead: f64| {
        let d = drawn(r#"{"around": "", "eyes": "", "shape": 2}"#, [0.0, 0.0, ahead]);
        assert_eq!(d.points.len(), 4);
        d.points.iter().map(|p| (on_screen(&d.eyes[0].0, p).unwrap(), [p[3], p[4]])).collect::<Vec<_>>()
    };
    let far = at(0.0);
    // twice as wide as high, the first point above on the left
    assert!((far[0].0[0] + 0.5).abs() < 1e-9 && (far[0].0[1] - 0.25).abs() < 1e-9 && far[0].1 == [0.0, 0.0] && far[3].1 == [1.0, 1.0] && far[3].0 == [0.5, -0.25], "{far:?}");
    // whoever steps up to it sees it larger
    let near = at(1.5);
    assert!((near[3].0[0] - 1.0).abs() < 1e-9, "{near:?}")
}
#[test]
fn pictures_are_given_once_and_only_where_there_is_a_headset() {
    let how = r#"{"around": "sphere", "eyes": "", "shape": 2}"#;
    assert_eq!(drawn(how, [0.0; 3]).given, 1);
    let many = |code: &str, headset: bool| js::run(&stage(how, [0.0; 3], headset), code, &mut |_| Ok(String::new())).unwrap();
    // three frames of the display to one picture, then a new one; and a flat one after it
    let o = many(r#"frames(3); seen.pictures = 2; frames(2); how.around = ""; frames(1); [said.filter(s => s[0] === "texImage2D").length, said.filter(s => s[0] === "drawElements").map(s => s[2])]"#, true);
    let v: serde_json::Value = serde_json::from_str(&o).unwrap();
    assert_eq!((v[0].as_i64(), v[1].as_array().map(Vec::len), &v[1][11]), (Some(2), Some(12), &serde_json::json!(6)), "{o}");
    // before there is a picture: black; a second press ends it
    let o = many(r#"seen.pictures = 0; frames(1); const n = said.filter(s => s[0] === "drawElements").length; xr.enter(); const was = next; next = null; was(0, {}); [n, next === null, said.filter(s => s[0] === "clear").length]"#, true);
    assert_eq!(o, "[0,true,1]");
    let o = many(r#"[$("headset").hidden, said.length]"#, false);
    assert_eq!(o, "[true,0]");
}
