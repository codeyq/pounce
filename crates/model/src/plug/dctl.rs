//! DCTL files, the colour transforms of DaVinci Resolve, as plug-ins: what they say is written anew in the part of Metal that kernels are (`kernel`), so that they
//! are read, typed and bounded as every kernel is, and the controls that they define become parameters. The lines stay where they were: what is wrong is told at
//! the line of the file. What has no place here (a LUT of the file, structures, macros with arguments, transitions) is said.
use serde_json::{Value, json};

/// Intrinsics of DCTL and what they are in kernels.
const SAME: [(&str, &str); 41] = [
    ("_powf", "pow"), ("_logf", "log"), ("_log2f", "log2"), ("_log10f", "log10"), ("_expf", "exp"), ("_exp2f", "exp2"), ("_sqrtf", "sqrt"), ("_rsqrtf", "rsqrt"),
    ("_fabs", "fabs"), ("_fabsf", "fabs"), ("_fminf", "fmin"), ("_fmaxf", "fmax"), ("_clampf", "clamp"), ("_saturatef", "saturate"), ("_saturate", "saturate"),
    ("_mix", "mix"), ("_floorf", "floor"), ("_floor", "floor"), ("_ceilf", "ceil"), ("_ceil", "ceil"), ("_round", "round"), ("_roundf", "round"), ("_truncf", "trunc"),
    ("_sinf", "sin"), ("_cosf", "cos"), ("_tanf", "tan"), ("_asinf", "asin"), ("_acosf", "acos"), ("_atanf", "atan"), ("_atan2f", "atan2"), ("_sinhf", "sinh"),
    ("_coshf", "cosh"), ("_tanhf", "tanh"), ("_fmod", "fmod"), ("_fmodf", "fmod"), ("_sign", "sign"), ("_fmaf", "fma"), ("_step", "step"), ("_smoothstep", "smoothstep"),
    ("_abs", "abs"), ("_fract", "fract"),
];
/// Those that kernels have not, written of what they have.
const OWN: [(&str, &str, &str); 5] = [
    ("_hypotf", "dctl_hypot", "float dctl_hypot(float a, float b) { return sqrt(a * a + b * b); }"),
    ("_exp10f", "dctl_exp10", "float dctl_exp10(float x) { return exp2(x * 3.3219280948873622f); }"),
    ("_cbrtf", "dctl_cbrt", "float dctl_cbrt(float x) { return sign(x) * pow(fabs(x), 1.0f / 3.0f); }"),
    ("_copysignf", "dctl_copysign", "float dctl_copysign(float a, float b) { return b < 0.0f ? -fabs(a) : fabs(a); }"),
    ("_fdimf", "dctl_fdim", "float dctl_fdim(float a, float b) { return fmax(a - b, 0.0f); }"),
];
fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}
/// `from` where it stands as a word of its own.
fn swap(text: &str, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(from) {
        let before = rest[..i].chars().next_back().is_some_and(word);
        let after = rest[i + from.len()..].chars().next().is_some_and(word);
        out.push_str(&rest[..i]);
        out.push_str(if before || after { from } else { to });
        rest = &rest[i + from.len()..];
    }
    out.push_str(rest);
    out
}
/// The arguments of a call, split at the commas of its own level; `{…}` holds together.
fn arguments(s: &str) -> Vec<String> {
    let (mut v, mut deep, mut cur, mut quoted) = (vec![], 0, String::new(), false);
    for c in s.chars() {
        match c {
            '"' => quoted = !quoted,
            '(' | '{' if !quoted => deep += 1,
            ')' | '}' if !quoted => deep -= 1,
            ',' if deep == 0 && !quoted => {
                v.push(cur.trim().to_string());
                cur.clear();
                continue;
            }
            _ => {}
        }
        cur.push(c)
    }
    if !cur.trim().is_empty() {
        v.push(cur.trim().to_string())
    }
    v
}
fn number(s: &str) -> Option<f64> {
    s.trim().trim_end_matches(['f', 'F']).parse().ok()
}
fn unquote(s: &str) -> String {
    s.trim().trim_matches('"').to_string()
}
/// A control of the file: its name, its type as a kernel has it, and the parameter.
struct Control {
    name: String,
    ty: &'static str,
    param: Value,
    /// Names of choices, which the code uses as numbers.
    choices: Vec<String>,
}
fn control(args: &[String], at: usize) -> Result<Control, String> {
    let bad = |what: &str| format!("line {at}: DEFINE_UI_PARAMS: {what}");
    if args.len() < 4 {
        return Err(bad("it says a name, a label, a kind and a default value"));
    }
    let (name, label, kind) = (args[0].clone(), unquote(&args[1]), args[2].as_str());
    if name.is_empty() || !name.chars().all(word) || name.starts_with(|c: char| c.is_ascii_digit()) {
        return Err(bad(&format!("'{name}' is no name")));
    }
    let named = json!({"en": label, "zh": label});
    let n = |i: usize| args.get(i).and_then(|s| number(s)).ok_or_else(|| bad(&format!("{kind}: number {} is missing", i + 1)));
    Ok(match kind {
        "DCTLUI_SLIDER_FLOAT" | "DCTLUI_VALUE_BOX" => {
            let d = n(3)?;
            let (lo, hi) = if kind == "DCTLUI_SLIDER_FLOAT" { (n(4)?, n(5)?) } else { (d.min(0.0) - 1000.0, d.max(0.0) + 1000.0) };
            Control { name: name.clone(), ty: "float", param: json!({"id": name, "name": named, "type": "float", "default": d, "min": lo.min(d), "max": hi.max(d)}), choices: vec![] }
        }
        "DCTLUI_SLIDER_INT" => {
            let (d, lo, hi) = (n(3)?, n(4)?, n(5)?);
            Control { name: name.clone(), ty: "int", param: json!({"id": name, "name": named, "type": "int", "default": d as i64, "min": lo.min(d) as i64, "max": hi.max(d) as i64}), choices: vec![] }
        }
        "DCTLUI_CHECK_BOX" => Control { name: name.clone(), ty: "bool", param: json!({"id": name, "name": named, "type": "bool", "default": n(3)? != 0.0}), choices: vec![] },
        "DCTLUI_COMBO_BOX" => {
            let list = |i: usize| args.get(i).map(|s| arguments(s.trim().trim_start_matches('{').trim_end_matches('}'))).unwrap_or_default();
            let (names, labels) = (list(4), list(5));
            if names.is_empty() || names.len() != labels.len() || names.iter().any(|x| !x.chars().all(word)) {
                return Err(bad("a combo box names its choices and their labels: {A, B}, {\"a\", \"b\"}"));
            }
            let d = args[3].trim();
            let first = names.iter().position(|x| x == d).or_else(|| number(d).map(|v| v as usize)).unwrap_or(0);
            let choices: Vec<Value> = names.iter().zip(&labels).map(|(n, l)| json!({"id": n.to_lowercase(), "name": {"en": unquote(l), "zh": unquote(l)}})).collect();
            Control { name: name.clone(), ty: "int", param: json!({"id": name, "name": named, "type": "choice", "default": names.get(first).unwrap_or(&names[0]).to_lowercase(), "choices": choices}), choices: names }
        }
        k => return Err(bad(&format!("{k} has no place here: sliders, value boxes, check boxes and combo boxes do"))),
    })
}
/// `(float)x` is `float(x)`.
fn casts(line: &str) -> String {
    let mut s = line.to_string();
    for t in ["float", "int", "uint", "bool"] {
        let from = format!("({t})");
        while let Some(i) = s.find(&from) {
            let rest = s[i + from.len()..].trim_start().to_string();
            let head = &s[..i];
            if rest.starts_with('(') {
                s = format!("{head}{t}{rest}");
            } else {
                let n = rest.find(|c: char| !(word(c) || c == '.')).unwrap_or(rest.len());
                s = format!("{head}{t}({}){}", &rest[..n], &rest[n..]);
            }
        }
    }
    s
}
/// The file as a plug-in of one file: the description in its first comment, its lines where they were, and the pass that calls `transform`.
pub fn to_metal(name: &str, text: &str) -> Result<String, Vec<String>> {
    let stem = name.trim_end_matches(".dctl").trim_end_matches(".DCTL");
    let mut wrong = vec![];
    let mut controls: Vec<Control> = vec![];
    let mut macros: Vec<(String, String)> = vec![];
    let mut lines: Vec<String> = vec![];
    let mut texture = false;
    // what is written for some devices: this one is Metal
    let mut known: Vec<String> = vec!["DEVICE_IS_METAL".into()];
    // of each #if around: whether its lines count, and whether one of its branches did
    let mut ifs: Vec<(bool, bool)> = vec![];
    let counts = |ifs: &[(bool, bool)]| ifs.iter().all(|x| x.0);
    for (i, line) in text.lines().enumerate() {
        let at = i + 1;
        let t = line.trim();
        if let Some(d) = t.strip_prefix('#') {
            let d = d.trim();
            let kw = d.split_whitespace().next().unwrap_or("");
            let rest = d[kw.len()..].trim();
            let truth = |c: &str, known: &[String]| -> Option<bool> {
                let c = c.trim();
                if let Some(n) = c.strip_prefix('!') {
                    return Some(!(known.iter().any(|k| k == n.trim().trim_start_matches("defined").trim().trim_matches(['(', ')']).trim())));
                }
                if let Some(n) = c.strip_prefix("defined") {
                    return Some(known.iter().any(|k| k == n.trim().trim_matches(['(', ')']).trim()));
                }
                c.parse::<i64>().ok().map(|v| v != 0)
            };
            match kw {
                "ifdef" | "ifndef" | "if" | "elif" | "else" | "endif" => {
                    let c = match kw {
                        "ifdef" => Some(known.iter().any(|k| k == rest)),
                        "ifndef" => Some(!known.iter().any(|k| k == rest)),
                        "if" | "elif" => truth(rest, &known),
                        _ => Some(true),
                    };
                    match (kw, c) {
                        (_, None) => wrong.push(format!("line {at}: #{kw} {rest}: only defined(…), !defined(…) and numbers are known here")),
                        ("ifdef" | "ifndef" | "if", Some(c)) => ifs.push((c, c)),
                        ("elif" | "else", Some(c)) => match ifs.last_mut() {
                            Some(x) => (x.0, x.1) = (!x.1 && c, x.1 || c),
                            None => wrong.push(format!("line {at}: #{kw} without #if")),
                        },
                        _ => {
                            if ifs.pop().is_none() {
                                wrong.push(format!("line {at}: #endif without #if"))
                            }
                        }
                    }
                    lines.push(String::new());
                    continue;
                }
                _ => {}
            }
            if !counts(&ifs) {
                lines.push(String::new());
                continue;
            }
            if let Some(m) = d.strip_prefix("define") {
                let m = m.trim();
                let n = m.find(|c: char| !word(c)).unwrap_or(m.len());
                if m[n..].starts_with('(') {
                    wrong.push(format!("line {at}: a macro with arguments has no place here; write it as a function"));
                } else if n > 0 {
                    known.push(m[..n].to_string());
                    macros.push((m[..n].to_string(), m[n..].trim().to_string()))
                }
            } else if !d.starts_with("pragma") && !d.is_empty() {
                wrong.push(format!("line {at}: #{} has no place here", d.split_whitespace().next().unwrap_or("")));
            }
            lines.push(String::new());
            continue;
        }
        if !counts(&ifs) {
            lines.push(String::new());
            continue;
        }
        if let Some(r) = t.strip_prefix("DEFINE_UI_PARAMS") {
            match control(&arguments(r.trim().trim_start_matches('(').trim_end_matches(';').trim_end().trim_end_matches(')')), at) {
                Ok(c) => controls.push(c),
                Err(e) => wrong.push(e),
            }
            lines.push(String::new());
            continue;
        }
        for k in ["DEFINE_LUT", "APPLY_LUT", "typedef", "struct", "__TRANSITION__", "transition("] {
            if t.contains(k) {
                wrong.push(format!("line {at}: {} has no place here", k.trim_end_matches('(')))
            }
        }
        texture |= t.contains("__TEXTURE__");
        lines.push(line.to_string())
    }
    if !ifs.is_empty() {
        wrong.push("an #if is not ended with #endif".into())
    }
    let mut code = lines.join("\n");
    // macros without arguments, one in another a few times at most
    for _ in 0..8 {
        let before = code.clone();
        for (n, v) in &macros {
            code = swap(&code, n, v)
        }
        if code == before {
            break;
        }
    }
    for (a, b) in [("__DEVICE__", ""), ("__CONSTANTREF__", "constant"), ("__CONSTANT__", "constant"), ("__TEXTURE__", "Picture"), ("make_float2", "float2"), ("make_float3", "float3"), ("make_float4", "float4"), ("make_int2", "int2"), ("make_int3", "int3")] {
        code = swap(&code, a, b)
    }
    for (a, b) in SAME {
        code = swap(&code, a, b)
    }
    let mut own = vec![];
    for (a, b, f) in OWN {
        if code.contains(a) {
            code = swap(&code, a, b);
            own.push(f)
        }
    }
    code = code.lines().map(casts).collect::<Vec<_>>().join("\n");
    // the function that the file is for, and what the pass gives it
    // (the function itself, not another one whose name begins so)
    let head = code.match_indices("float3 transform").map(|x| x.0).find(|i| code[i + "float3 transform".len()..].trim_start().starts_with('('));
    let Some(head) = head else {
        wrong.push("there is no function float3 transform(int p_Width, int p_Height, int p_X, int p_Y, float p_R, float p_G, float p_B)".into());
        return Err(wrong);
    };
    let open = code[head..].find('(').map(|i| head + i);
    let close = open.and_then(|o| code[o..].find(')').map(|i| o + i));
    let (Some(open), Some(close)) = (open, close) else {
        wrong.push("transform: its arguments are not closed".into());
        return Err(wrong);
    };
    let given = arguments(&code[open + 1..close]);
    let pictures: Vec<String> = given.iter().filter(|a| a.starts_with("Picture")).map(|a| a.trim_start_matches("Picture").trim().to_string()).collect();
    if given.len() != 7 || texture && pictures.len() != 3 {
        wrong.push(format!("transform: it takes 7 arguments, the size, the place and the three colours of a pixel (or its three pictures); this one takes {}", given.len()));
    }
    if !wrong.is_empty() {
        return Err(wrong);
    }
    // the controls come last; what a combo box chooses is a number
    let extra: String = controls.iter().map(|c| format!(", {} {}", c.ty, c.name)).collect();
    code = format!("{}dctl_transform({}{extra}{}", &code[..head + "float3 ".len()], &code[open + 1..close], &code[close..]);
    if texture {
        // a reading of one colour of one place
        for (k, p) in pictures.iter().enumerate() {
            code = code.replace(&format!("_tex2D({p},"), &format!("dctl_read{k}({p},"));
        }
    }
    // what is fixed comes first, on the first line: functions are known from where they stand on
    let mut first = String::new();
    for c in &controls {
        for (k, n) in c.choices.iter().enumerate() {
            first += &format!("constant int {n} = {k}; ")
        }
    }
    for f in &own {
        first += f;
        first.push(' ')
    }
    if texture {
        for (k, c) in ["r", "g", "b"].iter().enumerate() {
            first += &format!("float dctl_read{k}(Picture t, int x, int y) {{ return straight(t.read(int2(x, y))).{c}; }} ");
        }
    }
    let pass: String = controls.iter().map(|c| format!(", p.{}", c.name)).collect();
    let colours = if texture { "source, source, source" } else { "c.r, c.g, c.b" };
    let tail = format!(
        "\nfloat4 shade(Pixel at, constant Params &p, Picture source) {{\n    const float4 c = straight(source.read(int2(at.position)));\n    const float3 o = dctl_transform(int(at.size.x), int(at.size.y), int(at.position.x), int(at.position.y), {colours}{pass});\n    return premultiplied(float4(o, c.a));\n}}\n"
    );
    let id: String = stem.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let id = id.trim_matches('-');
    let about = json!({
        "pounce_plugin": super::FORMAT, "id": format!("dctl.{}", if id.is_empty() { "untitled" } else { id }), "version": "1.0.0", "kind": "effect",
        "name": {"en": stem, "zh": stem}, "category": "color", "light": "scene", "params": controls.iter().map(|c| c.param.clone()).collect::<Vec<_>>(),
    });
    // (the description and what is fixed share the first line: every other line stays where it was)
    let mut out = format!("/* {about} */ {first}");
    out += &code;
    out += &tail;
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::plug::Package;
    const LIFT: &str = r#"// A test of the kind that people share
#define GAIN 2.0f
DEFINE_UI_PARAMS(lift, Lift, DCTLUI_SLIDER_FLOAT, 0.1, -1.0, 1.0, 0.001)
DEFINE_UI_PARAMS(mode, Mode, DCTLUI_COMBO_BOX, 1, { DARK, LIGHT }, { "Dark", "Light" })
DEFINE_UI_PARAMS(on, On, DCTLUI_CHECK_BOX, 1)

__CONSTANT__ float HALF = 0.5f;

__DEVICE__ float curve(float x) {
    return _powf(_fmaxf(x, 0.0f), 1.0f / GAIN);
}

__DEVICE__ float3 transform(int p_Width, int p_Height, int p_X, int p_Y, float p_R, float p_G, float p_B)
{
    float r = curve(p_R) + lift;
    float g = mode == LIGHT ? p_G * HALF : (float)p_X / (float)p_Width;
    float b = on ? _hypotf(p_B, 0.0f) : _clampf(p_B, 0.0f, 1.0f);
    return make_float3(r, g, b);
}
"#;
    #[test]
    fn a_dctl_is_a_plug_in() {
        let m = to_metal("Lift.dctl", LIFT).unwrap();
        // the lines stay where they were
        let at = |t: &str, s: &str| t.lines().position(|l| l.contains(s));
        assert_eq!(at(&m, "return pow(fmax(x, 0.0f), 1.0f / 2.0f);"), at(LIFT, "return _powf(_fmaxf(x, 0.0f), 1.0f / GAIN);"), "{m}");
        assert!(m.contains("float3 dctl_transform(int p_Width, int p_Height, int p_X, int p_Y, float p_R, float p_G, float p_B, float lift, int mode, bool on)"), "{m}");
        assert!(m.contains("float(p_X) / float(p_Width)") && m.contains("constant int LIGHT = 1;"), "{m}");
        let p = Package::parse_dctl("Lift.dctl", LIFT).unwrap_or_else(|e| panic!("{e:?}\n{m}"));
        let f = &p.manifest;
        assert_eq!((f.id.as_str(), f.params.len()), ("dctl.lift", 3));
    }
    #[test]
    fn a_function_whose_name_begins_as_transform_is_another_one() {
        let t = "__DEVICE__ float3 transformColor(float3 c) { return c * 2.0f; }\n__DEVICE__ float3 transform (int a, int b, int c, int d, float r, float g, float bb) { return transformColor(make_float3(r, g, bb)); }\n";
        let m = to_metal("T.dctl", t).unwrap();
        assert!(m.contains("float3 transformColor(float3 c)") && m.contains("float3 dctl_transform(int a"), "{m}");
        assert!(Package::parse_dctl("T.dctl", t).is_ok());
    }
    #[test]
    fn what_is_for_metal_counts() {
        let t = "#ifdef DEVICE_IS_CUDA\nthis is not read\n#else\n#define K 2.0f\n#endif\n#if 0\nnor this\n#endif\n__DEVICE__ float3 transform(int a, int b, int c, int d, float r, float g, float bb) { return make_float3(r * K, g, bb); }\n";
        let m = to_metal("K.dctl", t).unwrap();
        assert!(m.contains("r * 2.0f") && !m.contains("not read") && !m.contains("nor this"), "{m}");
        assert!(Package::parse_dctl("K.dctl", t).is_ok());
        assert!(to_metal("K.dctl", "#if FOO > 1\n#endif\n").unwrap_err().join(";").contains("line 1"));
        assert!(to_metal("K.dctl", "#ifdef X\n").unwrap_err().join(";").contains("not ended"));
    }
    #[test]
    fn what_has_no_place_is_said_at_its_line() {
        let bad = |t: &str| Package::parse_dctl("X.dctl", t).err().map(|v| v.join("; ")).unwrap_or_default();
        assert!(bad("#include \"other.h\"\n__DEVICE__ float3 transform(int a, int b, int c, int d, float r, float g, float bb) { return make_float3(r, g, bb); }").contains("line 1: #include"));
        assert!(bad("DEFINE_LUT(L, x.cube)\n").contains("DEFINE_LUT"));
        assert!(bad("__DEVICE__ float3 other(float r) { return make_float3(r); }").contains("no function float3 transform"));
        assert!(bad("\n#define SQ(x) ((x) * (x))\n").contains("line 2: a macro with arguments"));
        // what the kernel does not allow is told by the line of the file
        let e = bad("__DEVICE__ float3 transform(int a, int b, int c, int d, float r, float g, float bb)\n{\n    float3 v = make_float3(r, g, bb);\n    while (true) { }\n    return v;\n}\n");
        assert!(e.contains("X.dctl") && e.contains('4'), "{e}");
    }
}
