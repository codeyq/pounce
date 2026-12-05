//! The clients in Python and JavaScript: made of the registry, so every command is in them, under its own name (`pounce.timeline.create(name="A")`).
use crate::*;

/// Words of the languages that cannot be names of methods.
const PYTHON: &[&str] = &["and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while", "with", "yield", "None", "True", "False"];
fn table() -> Value {
    json!(tools::all().iter().map(|t| (t.name.to_string(), json!(t.ops))).collect::<serde_json::Map<_, _>>())
}
fn title(t: &ToolDef) -> String {
    t.title.replace(['"', '\\', '\n'], " ")
}
/// Arguments that are words of Python (from, in, as, with) have the same line behind them as operations: every command is called through this.
fn given_py() -> String {
    let props = |t: &ToolDef| t.input_schema()["properties"].as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()).unwrap_or_default();
    let all: std::collections::BTreeSet<String> = tools::all().iter().flat_map(props).collect();
    let odd: serde_json::Map<String, Value> = all.iter().filter(|a| PYTHON.contains(&a.as_str()) && !all.contains(&format!("{a}_"))).map(|a| (format!("{a}_"), json!(a))).collect();
    format!("_WORDS = {}\n\n\ndef _given(args):\n    return {{_WORDS.get(k, k): v for k, v in args.items()}}\n\n\n", Value::Object(odd))
}
const HEAD_PY: &str = r#"class PounceError(Exception):
    """A command was refused; the text says why and what can be done."""


class _Tool:
    def __init__(self, way, name, ops):
        self._way, self._name, self._ops = way, name, ops

    def __call__(self, **args):
        return self._way.call(self._name, _given(args))

    def __repr__(self):
        return "pounce.%s%s" % (self._name, ": " + ", ".join(self._ops) if self._ops else "")


class Pounce:
    """Every command of Pounce. One with operations has a method for each (pounce.timeline.create(name="A")), one without is called itself
    (pounce.param_set(target="clip:12", values={"opacity": 50})). Answers are what the command answers; a refusal is a PounceError."""

    def __init__(self, way):
        self._way = way
"#;
/// The classes: one for each command, one method for each of its operations.
pub fn python_body() -> &'static str {
    static S: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        let mut s = given_py() + HEAD_PY;
        for t in tools::all() {
            s += &format!("        self.{n} = _{n}(way)\n", n = t.name)
        }
        s += "\n    def call(self, tool, **args):\n        \"\"\"A command by its name.\"\"\"\n        return self._way.call(tool, _given(args))\n\n    def close(self):\n        if hasattr(self._way, \"close\"):\n            self._way.close()\n\n    def __enter__(self):\n        return self\n\n    def __exit__(self, *_):\n        self.close()\n\n\n";
        for t in tools::all() {
            let n = t.name;
            let ops = t.ops.iter().map(|o| format!("\"{o}\"")).collect::<Vec<_>>().join(", ");
            s += &format!("class _{n}(_Tool):\n    \"\"\"{}\"\"\"\n\n    def __init__(self, way):\n        super().__init__(way, \"{n}\", [{ops}])\n\n", title(t));
            for o in t.ops {
                // (a word of the language gets a line behind it)
                let m = if PYTHON.contains(o) { format!("{o}_") } else { o.to_string() };
                s += &format!("    def {m}(self, **args):\n        return self._way.call(\"{n}\", dict(_given(args), op=\"{o}\"))\n\n")
            }
        }
        let t = serde_json::to_string(&table()).unwrap_or_default();
        s += &format!("TOOLS = {t}\n");
        s
    })
}
/// What a program outside of Pounce imports.
pub fn python_file(program: &str) -> String {
    let p = json!(program);
    format!(
        "# Pounce {v} for Python 3.8 and later. Made by Pounce (script op=client); every command is here under its own name.\n# with pounce.connect() as p:\n#     print(p.project_get()[\"project\"][\"name\"])\n# A program that uses this is an agent for Pounce: what it may do, and what the person is asked about, is as for every agent.\nPROGRAM = {p}\nVERSION = \"{v}\"\n\n\n{}\n\n{}",
        python_body(),
        include_str!("outside.py"),
        v = env!("CARGO_PKG_VERSION")
    )
}
const HEAD_JS: &str = r#"class PounceError extends Error {}
class Tool {}
class Pounce {
  constructor(way) {
    this.way = way;
    for (const [name, ops] of Object.entries(TOOLS)) {
      const f = (args) => way.call(name, args || {});
      // (a function has a name and a length of its own)
      for (const op of ops) Object.defineProperty(f, op, { value: (args) => way.call(name, Object.assign({}, args, { op })), enumerable: true });
      f.ops = ops;
      this[name] = f;
    }
  }
  call(tool, args) {
    return this.way.call(tool, args || {});
  }
  close() {
    if (this.way.close) this.way.close();
  }
}
"#;
const INSIDE_JS: &str = r#"
var print = (...a) => void __host(JSON.stringify({ print: a.map((x) => (typeof x === "string" ? x : JSON.stringify(x))).join(" ") }));
var console = { log: print, info: print, warn: print, error: print };
var pounce = new Pounce({
  call(tool, args) {
    const r = JSON.parse(__host(JSON.stringify({ call: tool, args })));
    if (r.error !== undefined) throw new PounceError(r.error);
    return r.ok;
  },
});
"#;
pub fn javascript_body() -> &'static str {
    static S: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    S.get_or_init(|| format!("var TOOLS = {};\n{HEAD_JS}{INSIDE_JS}", table()))
}
pub fn javascript_file(program: &str) -> String {
    let p = json!(program);
    format!(
        "// Pounce {v} for Node 18 and later. Made by Pounce (script op=client); every command is here under its own name.\n// const p = await require(\"./pounce.js\").connect(); console.log((await p.project_get()).project.name); p.close();\n// A program that uses this is an agent for Pounce: what it may do, and what the person is asked about, is as for every agent.\nconst PROGRAM = {p};\nconst VERSION = \"{v}\";\nconst TOOLS = {};\n{HEAD_JS}{}",
        table(),
        include_str!("outside.js"),
        v = env!("CARGO_PKG_VERSION")
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    /// The names of commands and operations are names in both languages, and none hides what the clients have of their own.
    #[test]
    fn names_are_names() {
        for t in tools::all() {
            assert!(!["call", "close"].contains(&t.name), "{}", t.name);
            for o in t.ops.iter().chain([&t.name]) {
                assert!(o.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') && !o.starts_with(|c: char| c.is_ascii_digit()), "{o}");
            }
            assert!(!t.ops.contains(&"ops"), "{}", t.name);
        }
    }
}
