//! A workflow as data: named, with parameters, steps that are commands, and checks of what came out. Nothing in it is code.
use pn_base::*;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// The format of the file; a newer one is refused.
pub const FORMAT: u32 = 2;
/// The format since which a recipe says contrast and saturation of a node as they are said now (G-52a: 0 = as it is, -100 = none); one of format 1
/// was written for 0.4.x, says the factor that the file keeps, and runs so.
pub const NUMBERS: u32 = 2;
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Text {
    pub en: String,
    pub zh: String,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Text,
    Number,
    Integer,
    Boolean,
    /// media:7
    Media,
    /// Several media.
    MediaList,
    /// Clip ids or selectors.
    Clips,
    Choice,
    /// Anything.
    Data,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Param {
    pub id: String,
    pub kind: Kind,
    pub about: String,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub default: Value,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
}
/// Something that has to be true.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Check {
    pub about: String,
    /// A command that is asked; without one the result of the step (or of `of`) is looked at.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tool: String,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub args: Value,
    /// Step whose result is looked at.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub of: String,
    /// "criteria.0.pass"; "#" = how many.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path: String,
    /// ==, !=, <, <=, >, >=, contains, exists, missing
    pub is: String,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub to: Value,
    /// A check that does not hold is told, and the work goes on.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub soft: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Step {
    pub id: String,
    pub about: String,
    pub tool: String,
    pub args: Value,
    /// Runs only when this is true: "${cover}", "!${cover}".
    #[serde(skip_serializing_if = "String::is_empty")]
    pub when: String,
    /// Runs once for every entry of a list, which is ${item} (its number ${index}).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub each: String,
    /// A good place to look at the work before going on.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub look: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub expect: Vec<Check>,
}
/// What a recipe of an earlier version says of who looked through it. It counts for nothing: what was reviewed is known to the Mac on which it was.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Review {
    pub by: String,
    /// Seconds since 1970.
    pub at: u64,
    pub hash: String,
    pub note: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Recipe {
    pub recipe: u32,
    pub id: String,
    pub version: String,
    pub name: Text,
    pub about: Text,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub author: String,
    pub params: Vec<Param>,
    pub steps: Vec<Step>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<Check>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<Review>,
}
const IS: [&str; 9] = ["==", "!=", "<", "<=", ">", ">=", "contains", "exists", "missing"];

impl Recipe {
    pub fn parse(text: &str) -> Result<Recipe> {
        let v: Value = serde_json::from_str(text).context("a recipe is a JSON object")?;
        Recipe::from_value(v)
    }
    pub fn from_value(v: Value) -> Result<Recipe> {
        let f = v["recipe"].as_u64().unwrap_or(0);
        ensure!(f >= 1, "this is no recipe: \"recipe\": {FORMAT} (the format) is missing");
        ensure!(f <= FORMAT as u64, "the recipe is written in format {f}; this version of Pounce reads {FORMAT}");
        let r: Recipe = serde_json::from_value(v).context("the recipe cannot be read")?;
        let p = r.problems();
        ensure!(p.is_empty(), "the recipe is not sound: {}", p.join("; "));
        Ok(r)
    }
    /// The text without its review: what a review is about.
    pub fn hash(&self) -> String {
        let r = Recipe { review: None, ..self.clone() };
        // (a mark that no other text can be made to have: what somebody has read is known by it)
        // (the mark began with the format, which was 1, when the first ones were reviewed: what is in it says the format now)
        plain::mark(format!("1{}", serde_json::to_string(&r).unwrap_or_default()).as_bytes())
    }
    /// What is wrong with it, as far as that can be seen without the commands.
    pub fn problems(&self) -> Vec<String> {
        let mut v = vec![];
        let word = |s: &str| !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
        if !word(&self.id) {
            v.push(format!("id '{}': lower-case letters, digits, _ and - only", self.id));
        }
        if self.name.en.is_empty() && self.name.zh.is_empty() {
            v.push("it has no name".into());
        }
        if self.steps.is_empty() {
            v.push("it has no steps".into());
        }
        if self.steps.len() > 100 {
            v.push(format!("{} steps are more than 100", self.steps.len()));
        }
        let mut known: Vec<String> = vec![];
        for p in &self.params {
            if !word(&p.id) || matches!(p.id.as_str(), "item" | "index") {
                v.push(format!("parameter '{}' needs another id", p.id));
            }
            if known.contains(&p.id) {
                v.push(format!("parameter {} is there twice", p.id));
            }
            known.push(p.id.clone());
            if p.kind == Kind::Choice && p.choices.is_empty() {
                v.push(format!("parameter {}: a choice needs choices", p.id));
            }
            if !p.default.is_null() {
                if let Err(e) = p.read(&p.default) {
                    v.push(format!("the default of {}: {e:#}", p.id));
                }
            }
        }
        for (i, s) in self.steps.iter().enumerate() {
            let at = format!("steps[{i}]");
            if !word(&s.id) || known.contains(&s.id) {
                v.push(format!("{at}: id '{}' is missing, not a word, or taken", s.id));
            }
            if s.tool.is_empty() {
                v.push(format!("{at}: tool is missing"));
            }
            if !(s.args.is_object() || s.args.is_null()) {
                v.push(format!("{at}: args must be an object"));
            }
            let mut names = vec![];
            names_in(&s.args, &mut names);
            names_in(&json!([s.when, s.each]), &mut names);
            for n in names {
                let head = n.split('.').next().unwrap_or("").to_string();
                let own = !s.each.is_empty() && matches!(head.as_str(), "item" | "index");
                if !own && !known.contains(&head) {
                    v.push(format!("{at}: ${{{n}}} is neither a parameter nor a step before it"));
                }
            }
            known.push(s.id.clone());
            for c in &s.expect {
                c.problems(&at, &known, &mut v);
            }
        }
        for (i, c) in self.checks.iter().enumerate() {
            c.problems(&format!("checks[{i}]"), &known, &mut v);
        }
        v
    }
    /// Values for a run: what was given, checked, and defaults for the rest.
    pub fn values(&self, given: &Map<String, Value>) -> Result<Map<String, Value>> {
        for k in given.keys() {
            ensure!(self.params.iter().any(|p| p.id == *k), "'{}' has no parameter '{k}'. Parameters: {}", self.id, self.params.iter().map(|p| p.id.as_str()).collect::<Vec<_>>().join(", "));
        }
        let mut out = Map::new();
        for p in &self.params {
            let v = match given.get(&p.id).filter(|v| !v.is_null()) {
                Some(v) => p.read(v)?,
                None => {
                    ensure!(!p.required || !p.default.is_null(), "parameter '{}' is required: {}", p.id, p.about);
                    p.default.clone()
                }
            };
            out.insert(p.id.clone(), v);
        }
        Ok(out)
    }
}
impl Param {
    /// A value as this parameter reads it.
    pub fn read(&self, v: &Value) -> Result<Value> {
        let bad = || anyhow!("parameter '{}' ({}): {v} does not fit; {}", self.id, serde_json::to_value(self.kind).ok().and_then(|k| k.as_str().map(str::to_string)).unwrap_or_default(), self.about);
        let num = |v: &Value| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())).filter(|x| x.is_finite());
        let inside = |x: f64| -> Result<f64> {
            ensure!(self.min.is_none_or(|m| x >= m) && self.max.is_none_or(|m| x <= m), "parameter '{}': {x} is outside {} to {}", self.id, self.min.map_or("-∞".into(), |m| m.to_string()), self.max.map_or("∞".into(), |m| m.to_string()));
            Ok(x)
        };
        Ok(match self.kind {
            Kind::Number => json!(inside(num(v).ok_or_else(bad)?)?),
            Kind::Integer => json!(inside(num(v).filter(|x| x.fract() == 0.0).ok_or_else(bad)?)? as i64),
            Kind::Boolean => match v {
                Value::Bool(_) => v.clone(),
                Value::String(s) if s == "true" || s == "false" => json!(s == "true"),
                _ => return Err(bad()),
            },
            Kind::Text => match v {
                Value::String(_) => v.clone(),
                Value::Number(n) => json!(n.to_string()),
                _ => return Err(bad()),
            },
            Kind::Media => match v {
                Value::Number(n) => json!(format!("media:{n}")),
                Value::String(_) => v.clone(),
                _ => return Err(bad()),
            },
            Kind::MediaList | Kind::Clips => match v {
                Value::Array(_) => v.clone(),
                Value::String(_) | Value::Number(_) => json!([v]),
                _ => return Err(bad()),
            },
            Kind::Choice => {
                let s = v.as_str().ok_or_else(bad)?;
                ensure!(self.choices.iter().any(|c| c == s), "parameter '{}': '{s}' is not one of {}", self.id, self.choices.join(", "));
                v.clone()
            }
            Kind::Data => v.clone(),
        })
    }
}
impl Check {
    fn problems(&self, at: &str, known: &[String], v: &mut Vec<String>) {
        if !IS.contains(&self.is.as_str()) {
            v.push(format!("{at}: is '{}' is none of {}", self.is, IS.join(" ")));
        }
        if !self.of.is_empty() && !known.contains(&self.of) {
            v.push(format!("{at}: there is no step '{}' before it", self.of));
        }
    }
    /// Whether a result holds it, and what was found.
    pub fn holds(&self, v: &Value, to: &Value) -> (bool, Value) {
        let found = walk(v, &self.path);
        let there = !found.is_null();
        let ok = match self.is.as_str() {
            "exists" => there,
            "missing" => !there,
            "contains" => match (&found, to) {
                (Value::Array(a), t) => a.contains(t) || t.as_str().is_some_and(|t| a.iter().any(|x| x.as_str().is_some_and(|x| x.contains(t)))),
                (Value::String(s), Value::String(t)) => s.contains(t.as_str()),
                (Value::Object(o), Value::String(t)) => o.contains_key(t),
                _ => false,
            },
            op => match (found.as_f64(), to.as_f64()) {
                (Some(x), Some(y)) => match op {
                    "==" => (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1.0),
                    "!=" => (x - y).abs() > 1e-9 * x.abs().max(y.abs()).max(1.0),
                    "<" => x < y,
                    "<=" => x <= y,
                    ">" => x > y,
                    _ => x >= y,
                },
                _ => match op {
                    "==" => found == *to,
                    "!=" => found != *to,
                    _ => false,
                },
            },
        };
        (ok, found)
    }
}
/// "a.0.b" into a value; "#" = number of entries; "name=x" the entry of a list whose `name` is x. Null when there is nothing.
pub fn walk(v: &Value, path: &str) -> Value {
    let mut cur = v.clone();
    for k in path.split('.').filter(|k| !k.is_empty()) {
        cur = match (&cur, k) {
            (Value::Array(a), "#") => json!(a.len()),
            (Value::Object(o), "#") => json!(o.len()),
            (Value::Array(a), k) => match (k.parse::<usize>(), k.split_once('=')) {
                (Ok(i), _) => a.get(i).cloned().unwrap_or(Value::Null),
                (_, Some((f, x))) => a.iter().find(|e| e[f].as_str().is_some_and(|s| s == x) || e[f].to_string() == x).cloned().unwrap_or(Value::Null),
                _ => Value::Null,
            },
            (Value::Object(o), k) => o.get(k).cloned().unwrap_or(Value::Null),
            _ => Value::Null,
        };
    }
    cur
}
/// Names of the places in a template.
fn names_in(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => {
            let mut rest = s.as_str();
            while let Some(i) = rest.find("${") {
                rest = &rest[i + 2..];
                let Some(j) = rest.find('}') else { break };
                out.push(rest[..j].trim().to_string());
                rest = &rest[j + 1..];
            }
        }
        Value::Array(a) => a.iter().for_each(|x| names_in(x, out)),
        Value::Object(o) => o.values().for_each(|x| names_in(x, out)),
        _ => {}
    }
}
/// Fills a template: "${x.y}" alone becomes the value itself, inside of a text its words. Members of objects that come out empty are left out.
pub fn fill(v: &Value, env: &Map<String, Value>) -> Result<Value> {
    Ok(match v {
        Value::String(s) if s.contains("${") => {
            let whole = s.strip_prefix("${").and_then(|r| r.strip_suffix('}')).filter(|r| !r.contains("${") && !r.contains('}'));
            if let Some(n) = whole {
                return look_up(n.trim(), env);
            }
            let (mut out, mut rest) = (String::new(), s.as_str());
            while let Some(i) = rest.find("${") {
                out += &rest[..i];
                rest = &rest[i + 2..];
                let j = rest.find('}').with_context(|| format!("'{s}': a }} is missing"))?;
                match look_up(rest[..j].trim(), env)? {
                    Value::String(t) => out += &t,
                    Value::Null => {}
                    x => out += &x.to_string(),
                }
                rest = &rest[j + 1..];
            }
            json!(out + rest)
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| fill(x, env)).filter(|x| !matches!(x, Ok(Value::Null))).collect::<Result<_>>()?),
        Value::Object(o) => {
            let mut m = Map::new();
            for (k, x) in o {
                let y = fill(x, env)?;
                // an optional parameter that was not given
                if y.is_null() && !x.is_null() {
                    continue;
                }
                m.insert(k.clone(), y);
            }
            Value::Object(m)
        }
        x => x.clone(),
    })
}
fn look_up(n: &str, env: &Map<String, Value>) -> Result<Value> {
    let (head, path) = n.split_once('.').unwrap_or((n, ""));
    let v = env.get(head).with_context(|| format!("${{{n}}}: there is no '{head}'"))?;
    Ok(walk(v, path))
}
/// "${x}", "!${x}", "" (always).
pub fn truth(s: &str, env: &Map<String, Value>) -> Result<bool> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(true);
    }
    let (no, s) = s.strip_prefix('!').map_or((false, s), |r| (true, r.trim()));
    let v = fill(&json!(s), env)?;
    let t = match &v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !matches!(s.as_str(), "" | "false" | "0" | "no"),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    };
    Ok(t != no)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn one() -> Value {
        json!({"recipe": 1, "id": "cut_down", "version": "1.0", "name": {"en": "Cut down", "zh": "精简"}, "about": {"en": "x", "zh": "y"},
            "params": [{"id": "media", "kind": "media_list", "about": "Footage.", "required": true}, {"id": "secs", "kind": "number", "about": "Seconds.", "default": 30, "min": 1, "max": 600}, {"id": "look", "kind": "boolean", "about": "Look.", "default": false}],
            "steps": [
                {"id": "make", "about": "a", "tool": "timeline", "args": {"op": "create", "name": "Film of ${secs} s", "rate": "${missing_is_null.x}"}},
                {"id": "put", "about": "b", "tool": "place", "args": {"source": {"media": "${item}"}, "timeline": "${make.timeline}"}, "each": "${media}", "when": "!${look}", "expect": [{"about": "there is a clip", "path": "video.#", "is": ">=", "to": 1}]}
            ],
            "checks": [{"about": "long enough", "tool": "timeline_get", "path": "frames", "is": ">", "to": 0}]})
    }
    fn sound() -> Value {
        let mut v = one();
        v["steps"][0]["args"].as_object_mut().unwrap().remove("rate");
        v
    }
    #[test]
    fn what_is_wrong_is_found_before_it_runs() {
        assert!(Recipe::from_value(sound()).unwrap().problems().is_empty());
        let e = |f: &dyn Fn(&mut Value)| {
            let mut v = sound();
            f(&mut v);
            format!("{:#}", Recipe::from_value(v).unwrap_err())
        };
        assert!(format!("{:#}", Recipe::from_value(one()).unwrap_err()).contains("missing_is_null"));
        assert!(e(&|v| v["recipe"] = json!(9)).contains("format 9"));
        assert!(e(&|v| v["id"] = json!("../x")).contains("id '../x'"));
        assert!(e(&|v| v["params"][1]["default"] = json!(0)).contains("outside 1 to 600"));
        assert!(e(&|v| v["steps"][1]["id"] = json!("make")).contains("taken"));
        assert!(e(&|v| v["steps"][1]["expect"][0]["is"] = json!("~")).contains("none of"));
        assert!(e(&|v| v["steps"][0]["shell"] = json!("rm")).contains("shell"), "unknown members are refused");
        assert!(e(&|v| v["steps"] = json!([])).contains("no steps"));
    }
    #[test]
    fn parameters_are_read_and_templates_filled() {
        let r = Recipe::from_value(sound()).unwrap();
        let m = |v: Value| v.as_object().unwrap().clone();
        assert!(format!("{:#}", r.values(&m(json!({}))).unwrap_err()).contains("'media' is required"));
        assert!(format!("{:#}", r.values(&m(json!({"media": ["media:1"], "x": 1}))).unwrap_err()).contains("no parameter 'x'"));
        assert!(format!("{:#}", r.values(&m(json!({"media": ["media:1"], "secs": 1000}))).unwrap_err()).contains("outside"));
        let mut env = r.values(&m(json!({"media": "media:1", "secs": "45"}))).unwrap();
        assert_eq!(Value::Object(env.clone()), json!({"media": ["media:1"], "secs": 45.0, "look": false}));
        env.insert("make".into(), json!({"timeline": "timeline:4", "list": [{"id": "a", "n": 1}, {"id": "b", "n": 2}]}));
        let f = |v: Value| fill(&v, &env).unwrap();
        assert_eq!(f(json!({"t": "${make.timeline}", "s": "${secs}", "n": "x ${secs} of ${make.timeline}", "gone": "${make.nothing}", "l": ["${media.0}"], "b": "${make.list.id=b.n}"})), json!({"t": "timeline:4", "s": 45.0, "n": "x 45.0 of timeline:4", "l": ["media:1"], "b": 2}));
        assert!(fill(&json!("${nobody}"), &env).is_err());
        assert!(truth("!${look}", &env).unwrap() && !truth("${look}", &env).unwrap() && truth("", &env).unwrap() && truth("${media}", &env).unwrap());
    }
    #[test]
    fn checks_compare() {
        let c = |path: &str, is: &str| Check { path: path.into(), is: is.into(), ..Default::default() };
        let v = json!({"a": [1, 2, 3], "s": "warnings: none", "n": 2.5, "b": true});
        let ok = |path: &str, is: &str, to: Value| c(path, is).holds(&v, &to).0;
        assert!(ok("a.#", "==", json!(3)) && ok("a.1", "<", json!(3)) && ok("n", ">=", json!(2.5)) && ok("b", "==", json!(true)) && ok("s", "contains", json!("none")) && ok("x", "missing", Value::Null) && ok("a", "contains", json!(2)));
        assert!(!ok("x", ">", json!(1)) && !ok("s", "==", json!("x")) && !ok("a.7", "exists", Value::Null));
    }
    #[test]
    fn what_a_recipe_says_of_its_review_is_no_part_of_it() {
        let mut r = Recipe::from_value(sound()).unwrap();
        let h = r.hash();
        r.review = Some(Review { by: "person".into(), hash: h.clone(), ..Default::default() });
        assert_eq!(r.hash(), h);
        let again: Recipe = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert!(again == r && again.hash() == h, "one of an earlier version is read");
        r.steps[0].tool = "project".into();
        assert_ne!(r.hash(), h, "another text");
    }
}
