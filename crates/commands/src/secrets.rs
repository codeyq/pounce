//! What is the person's alone and goes through a call: the code of a locked project, a password, the code that a device shows when it is paired.
//! An argument that carries one has the mark of a secret in its tool's schema (`tools::secret`, JSON Schema's `writeOnly`), and whatever keeps
//! what was called (the recording of a macro, the audit and what is made of it: recipes, the log of calls) keeps it masked (`masked`): no secret is
//! written down, read back by an agent, or run again. The history, the journal and the logs of this Mac keep no argument of a call at all.
use crate::*;

/// What stands in the place of a secret.
pub const MASK: &str = "…";
/// The names of the arguments of `tool` that carry a secret (read once of every schema).
pub fn of(tool: &str) -> &'static [String] {
    static ALL: std::sync::OnceLock<std::collections::HashMap<String, Vec<String>>> = std::sync::OnceLock::new();
    let all = ALL.get_or_init(|| {
        let marked = |t: &ToolDef| t.input_schema()["properties"].as_object().into_iter().flatten().filter(|(_, p)| p["writeOnly"] == true).map(|(k, _)| k.clone()).collect::<Vec<_>>();
        tools::all().iter().map(|t| (t.name.to_string(), marked(t))).filter(|x| !x.1.is_empty()).collect()
    });
    all.get(tool).map_or(&[], Vec::as_slice)
}
/// The arguments (or the answer) of a call of `tool`, with every secret masked: those that its schema marks, and those of the calls that it holds
/// (`batch` ops, `command_run`, steps of a macro or a recipe).
pub fn masked(tool: &str, v: &Value) -> Value {
    let mut v = v.clone();
    mask(tool, &mut v, 0);
    v
}
fn mask(tool: &str, v: &mut Value, deep: u32) {
    let Some(o) = v.as_object_mut() else { return };
    for k in of(tool) {
        if let Some(x) = o.get_mut(k).filter(|x| !x.is_null()) {
            *x = json!(MASK)
        }
    }
    if deep > 8 {
        return;
    }
    // calls inside of it: {tool, args} of a batch, a macro or a recipe; the id and args of a command
    let inner = |x: &mut Value, deep| {
        let t = x["tool"].as_str().or(x["id"].as_str()).unwrap_or("").to_string();
        if let Some(a) = x.get_mut("args") {
            mask(&t, a, deep + 1)
        }
    };
    if tool == "command_run" {
        inner(v, deep)
    }
    for k in ["ops", "steps", "calls"] {
        for x in v.get_mut(k).and_then(Value::as_array_mut).into_iter().flatten() {
            inner(x, deep)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Names that say a secret: an argument of such a name carries the mark (and the code of a pairing, whose name says nothing). One that is added
    /// without it fails here.
    const SAY: [&str; 9] = ["password", "passphrase", "recovery", "secret", "token", "pin", "api_key", "private_key", "passcode"];
    #[test]
    fn every_secret_argument_has_the_mark_and_is_masked() {
        let mut marked = vec![];
        for t in tools::all() {
            let s = t.input_schema();
            for (k, p) in s["properties"].as_object().into_iter().flatten() {
                let says = SAY.contains(&k.as_str()) || (t.name, k.as_str()) == ("remote", "code");
                assert!(!says || p["writeOnly"] == true, "{} {k}: an argument that carries a secret has the mark (tools::secret)", t.name);
                if p["writeOnly"] == true {
                    marked.push(format!("{} {k}", t.name));
                    let a = json!({"op": "x", k.as_str(): "SECRET-1"});
                    assert!(!masked(t.name, &a).to_string().contains("SECRET-1"), "{} {k}", t.name);
                    let b = json!({"ops": [{"tool": t.name, "args": a}]});
                    assert!(!masked("batch", &b).to_string().contains("SECRET-1"), "{} {k} in a batch", t.name);
                    let c = json!({"id": t.name, "args": a});
                    assert!(!masked("command_run", &c).to_string().contains("SECRET-1"), "{} {k} in command_run", t.name);
                }
            }
        }
        for want in ["project recovery", "review password", "fx password", "remote code"] {
            assert!(marked.iter().any(|m| m == want), "{want} is not marked: {marked:?}");
        }
    }
}
