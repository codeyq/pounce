//! Checked kernels, written for the compiler of Metal. Nothing of the text of a plug-in is in it: names are numbers, numbers are written anew, and whatever
//! could go wrong at run time (an index, a division of whole numbers, a float that is no int) goes through what the renderer has for it (fx/plug.metal).
use super::kernel::*;
use std::fmt::Write;

impl Program {
    /// Everything that the functions are, and one kernel for each entry (`pk_0`, `pk_1`, ...).
    pub fn msl(&self, entries: &[usize]) -> String {
        let mut s = String::new();
        for (k, c) in self.constants.iter().enumerate() {
            let one = |v: &[f64]| {
                let l: Vec<String> = v.iter().map(|v| literal(*v, c.ty.scalar().unwrap_or(Float))).collect();
                if l.len() == 1 { l[0].clone() } else { format!("{}({})", c.ty, l.join(", ")) }
            };
            let n = c.ty.n().max(1);
            _ = match c.array {
                None => writeln!(s, "constant {} k{k} = {};", c.ty, one(&c.values)),
                Some(len) => writeln!(s, "constant {} k{k}[{len}] = {{{}}};", c.ty, c.values.chunks(n).map(one).collect::<Vec<_>>().join(", ")),
            };
        }
        for (k, f) in self.functions.iter().enumerate() {
            let mut args = vec!["thread const PX& w".to_string()];
            for (j, v) in f.locals[..f.args].iter().enumerate() {
                match v.ty {
                    Ty::Picture => args.push(format!("texture2d<float> v{j}")),
                    Ty::Pixel | Ty::Params => {}
                    t if v.by_ref => args.push(format!("thread {t}& v{j}")),
                    t => args.push(format!("{t} v{j}")),
                }
            }
            _ = writeln!(s, "inline {} f{k}({}) {{", f.ret, args.join(", "));
            self.write(f, &f.body, 1, &mut s);
            s.push_str("}\n");
        }
        for (i, k) in entries.iter().enumerate() {
            let f = &self.functions[*k];
            let n = f.locals[..f.args].iter().filter(|v| v.ty == Ty::Picture).count();
            let t: String = (0..n).map(|j| format!("texture2d<float> t{j} [[texture({})]], ", 4 + j)).collect();
            let a: String = (0..n).map(|j| format!(", t{j}")).collect();
            _ = writeln!(
                s,
                "kernel void pk_{i}(texture2d<float, access::write> o [[texture(0)]], {t}constant float4* u [[buffer(0)]], constant EncU& e [[buffer(1)]], uint2 at [[thread_position_in_grid]]) {{\n    uint2 g = at + uint2(0u, uint(u[1].w));\n    PX w = pk_begin(u, &e, g);\n    o.write(pk_end(f{k}(w{a})), g);\n}}"
            );
        }
        s
    }
    fn write(&self, f: &Function, body: &[S], deep: usize, s: &mut String) {
        let pad = "    ".repeat(deep.min(20));
        for x in body {
            match x {
                S::Let(k, v) => {
                    let t = f.locals[*k].ty;
                    let v = v.as_ref().map_or_else(|| zero(t), |v| self.text(f, v));
                    _ = writeln!(s, "{pad}{t} v{k} = {v};")
                }
                S::Array(k, l) => {
                    let v = &f.locals[*k];
                    let l: Vec<String> = l.iter().map(|x| self.text(f, x)).collect();
                    _ = writeln!(s, "{pad}{} v{k}[{}] = {{{}}};", v.ty, v.array.unwrap_or(1), l.join(", "))
                }
                S::Set(p, v) => {
                    let mut to = format!("v{}", p.var);
                    for x in &p.path {
                        match x {
                            Step::Index(i, n) => _ = write!(to, "[pk_at({}, {n})]", self.text(f, i)),
                            Step::Swizzle(k) => _ = write!(to, ".{}", parts(k)),
                        }
                    }
                    _ = writeln!(s, "{pad}{to} = {};", self.text(f, v))
                }
                S::If(c, a, b) => {
                    _ = writeln!(s, "{pad}if ({}) {{", self.text(f, c));
                    self.write(f, a, deep + 1, s);
                    if !b.is_empty() {
                        _ = writeln!(s, "{pad}}} else {{");
                        self.write(f, b, deep + 1, s);
                    }
                    _ = writeln!(s, "{pad}}}")
                }
                S::For { var, from, cmp, to, step, steps, body } => {
                    let c = sign(*cmp);
                    // (the second count is what ends it whatever its end may be)
                    _ = writeln!(s, "{pad}for (int v{var} = {}, n{var} = 0; n{var} < {steps} && v{var} {c} {}; v{var} += {step}, n{var}++) {{", self.text(f, from), self.text(f, to));
                    self.write(f, body, deep + 1, s);
                    _ = writeln!(s, "{pad}}}")
                }
                S::Break => _ = writeln!(s, "{pad}break;"),
                S::Continue => _ = writeln!(s, "{pad}continue;"),
                S::Return(None) => _ = writeln!(s, "{pad}return;"),
                S::Return(Some(v)) => _ = writeln!(s, "{pad}return {};", self.text(f, v)),
                S::Do(v) => _ = writeln!(s, "{pad}{};", self.text(f, v)),
                S::Block(v) => {
                    _ = writeln!(s, "{pad}{{");
                    self.write(f, v, deep + 1, s);
                    _ = writeln!(s, "{pad}}}")
                }
            }
        }
    }
    fn text(&self, f: &Function, x: &Ex) -> String {
        let t = |x: &Ex| self.text(f, x);
        let all = |v: &[Ex]| v.iter().map(t).collect::<Vec<_>>().join(", ");
        match &x.e {
            E::F(v) => literal(*v, Float),
            E::I(v) => literal(*v as f64, x.ty.scalar().unwrap_or(Int)),
            E::B(b) => b.to_string(),
            E::Local(k) => format!("v{k}"),
            E::Const(k) => format!("k{k}"),
            E::Param(k) => {
                let of = format!("w.p[{k}]");
                match self.fields[*k].ty {
                    Ty::S(Bool) => format!("({of}.x > 0.5f)"),
                    Ty::S(Int) => format!("pk_int({of}.x)"),
                    Ty::S(_) => format!("{of}.x"),
                    Ty::V(_, n) => format!("{of}.{}", &"xyzw"[..n as usize]),
                    _ => of,
                }
            }
            E::Pixel(k) => PIXEL[*k].2.into(),
            E::Element { of, konst, index, len } => format!("{}{of}[pk_at({}, {len})]", if *konst { 'k' } else { 'v' }, t(index)),
            E::Neg(a) if x.ty.scalar() == Some(Int) => format!("pk_neg({})", t(a)),
            E::Neg(a) => format!("(-{})", t(a)),
            E::Not(a) => format!("(!{})", t(a)),
            E::Inv(a) => format!("(~{})", t(a)),
            E::Bin(op, a, b) => {
                let whole = matches!(a.ty.scalar(), Some(Int | Uint));
                let safe = match op {
                    Op::Add => "pk_add",
                    Op::Sub => "pk_sub",
                    Op::Mul => "pk_mul",
                    Op::Div => "pk_div",
                    Op::Mod => "pk_mod",
                    Op::Shl => "pk_shl",
                    Op::Shr => "pk_shr",
                    _ => "",
                };
                if whole && !safe.is_empty() {
                    return format!("{safe}({}, {})", t(a), t(b));
                }
                if joins(*op, x.ty, a) {
                    // (one bracket around all that is joined to the left)
                    let (mut parts, mut y) = (vec![], x);
                    while let E::Bin(o, a, b) = &y.e {
                        parts.push((*o, t(b)));
                        let on = joins(*o, y.ty, a);
                        y = a;
                        if !on {
                            break;
                        }
                    }
                    let mut s = format!("({}", t(y));
                    for (o, b) in parts.into_iter().rev() {
                        _ = write!(s, " {} {b}", sign(o))
                    }
                    return s + ")";
                }
                format!("({} {} {})", t(a), sign(*op), t(b))
            }
            E::Cond(c, a, b) => format!("({} ? {} : {})", t(c), t(a), t(b)),
            E::Conv(a) => {
                let v = t(a);
                match (a.ty, x.ty) {
                    (Ty::S(_), Ty::V(..)) => format!("{}({v})", x.ty),
                    (from, to) => match (from.scalar(), to.scalar()) {
                        (Some(Float), Some(Int)) => format!("pk_int({v})"),
                        (Some(Float), Some(Uint)) => format!("pk_uint({v})"),
                        (Some(_), Some(Bool)) => format!("({v} != {})", zero(from)),
                        _ => format!("{to}({v})"),
                    },
                }
            }
            E::Make(v) => format!("{}({})", x.ty, all(v)),
            E::Fun(k, v) => {
                let Fun(name, _, _, _, inner) = &FUNS[*k];
                let name = if inner.is_empty() { name } else { inner };
                // what is of Pounce knows the light that the pictures are in
                let own = matches!(FUNS[*k].2, Form::Exact(..)) && !matches!(*name, "cross" | "pk_int");
                let v = all(v);
                match (own, v.is_empty()) {
                    (false, _) => format!("{name}({v})"),
                    (true, true) => format!("{name}(w)"),
                    (true, false) => format!("{name}(w, {v})"),
                }
            }
            E::Select(a, b, c) => format!("select({}, {}, {})", t(a), t(b), t(c)),
            E::Transpose(a) => format!("transpose({})", t(a)),
            E::Determinant(a) => format!("determinant({})", t(a)),
            E::Call(k, v) => {
                let mut l = vec!["w".to_string()];
                for a in v {
                    match a {
                        Arg::Value(x) => l.push(t(x)),
                        Arg::Var(k) => l.push(format!("v{k}")),
                        Arg::Known => {}
                    }
                }
                format!("f{k}({})", l.join(", "))
            }
            E::Read(r, k, v) => match r {
                Read::Width => format!("int(v{k}.get_width())"),
                Read::Height => format!("int(v{k}.get_height())"),
                _ => {
                    let name = ["pk_sample", "pk_zero", "pk_repeat", "pk_mirror", "pk_read"][*r as usize];
                    format!("{name}(v{k}, {})", all(v))
                }
            },
            E::Swizzle(a, k) => format!("{}.{}", t(a), parts(k)),
            E::At(a, i) => {
                let n = match a.ty {
                    Ty::M(c, _) => c as usize,
                    t => t.n(),
                };
                format!("{}[pk_at({}, {n})]", t(a), t(i))
            }
        }
    }
}
fn parts(k: &[u8]) -> String {
    k.iter().map(|i| ["x", "y", "z", "w"][*i as usize & 3]).collect()
}
fn sign(o: Op) -> &'static str {
    ["+", "-", "*", "/", "%", "<", "<=", ">", ">=", "==", "!=", "&&", "||", "&", "|", "^", "<<", ">>"][o as usize]
}
fn zero(t: Ty) -> String {
    match t.scalar() {
        Some(Float) => format!("{t}(0.0f)"),
        Some(Bool) => format!("{t}(false)"),
        Some(Uint) => format!("{t}(0u)"),
        _ => format!("{t}(0)"),
    }
}
fn literal(v: f64, s: Scalar) -> String {
    match s {
        Bool => (v != 0.0).to_string(),
        Int => {
            let v = v.clamp(-2147483647.0, 2147483647.0) as i64;
            if v < 0 { format!("({v})") } else { v.to_string() }
        }
        Uint => format!("{}u", v.clamp(0.0, 4294967295.0) as u64),
        Float => {
            let f = v as f32;
            let f = if f.is_finite() { f } else { 0.0 };
            let t = format!("{f:?}");
            let t = if t.contains(['.', 'e']) { t } else { format!("{t}.0") };
            if f.is_sign_negative() { format!("({t}f)") } else { format!("{t}f") }
        }
    }
}
