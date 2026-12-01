//! Schema builder: `s::obj().prop("clip", s::id("Clip id like c12")).req(&["clip"])`.
//! It can only express what draft-07, 2020-12 and every known client accept (mcp-spec.md 6.4): no `$ref`, combinators, type arrays, tuples or empty schemas.

use serde_json::{Map, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct S(Map<String, Value>);

fn typed(t: &str, desc: &str) -> S {
    let s = S(Map::new()).set("type", t);
    if desc.is_empty() { s } else { s.set("description", desc) }
}
/// An object without properties. Closed: unknown arguments are reported to the model, with the nearest valid name.
pub fn obj() -> S {
    typed("object", "").set("properties", Map::new()).set("additionalProperties", false)
}
pub fn string(desc: &str) -> S {
    typed("string", desc)
}
/// A short identifier. Integers are accepted and converted.
pub fn id(desc: &str) -> S {
    string(desc).min_len(1).max_len(128)
}
pub fn int(desc: &str) -> S {
    typed("integer", desc)
}
pub fn num(desc: &str) -> S {
    typed("number", desc)
}
pub fn boolean(desc: &str) -> S {
    typed("boolean", desc)
}
/// One of a fixed set of strings. Upper/lower case and `-`/`_`/space differences are forgiven.
pub fn choice(desc: &str, values: &[&str]) -> S {
    string(desc).set("enum", values.to_vec())
}
/// Array of `item`s. A single item in place of the array is accepted.
pub fn list(desc: &str, item: S) -> S {
    typed("array", desc).set("items", item)
}

impl S {
    fn set(mut self, k: &str, v: impl Into<Value>) -> S {
        self.0.insert(k.into(), v.into());
        self
    }
    /// Optional property.
    pub fn prop(mut self, name: &str, schema: S) -> S {
        if let Some(Value::Object(p)) = self.0.get_mut("properties") {
            p.insert(name.into(), schema.into());
        }
        self
    }
    /// Marks properties as required.
    pub fn req(mut self, names: &[&str]) -> S {
        if let Value::Array(r) = self.0.entry("required").or_insert_with(|| Value::Array(vec![])) {
            r.extend(names.iter().map(|n| Value::from(*n)));
        }
        self
    }
    /// Required property.
    pub fn must(self, name: &str, schema: S) -> S {
        self.prop(name, schema).req(&[name])
    }
    /// Accept unknown properties.
    pub fn open(mut self) -> S {
        self.0.shift_remove("additionalProperties");
        self
    }
    pub fn desc(self, text: &str) -> S {
        self.set("description", text)
    }
    pub fn title(self, text: &str) -> S {
        self.set("title", text)
    }
    /// Filled in by the server when the argument is absent.
    pub fn default(self, v: impl Into<Value>) -> S {
        self.set("default", v)
    }
    pub fn min(self, v: impl Into<Value>) -> S {
        self.set("minimum", v)
    }
    pub fn max(self, v: impl Into<Value>) -> S {
        self.set("maximum", v)
    }
    pub fn range(self, lo: impl Into<Value>, hi: impl Into<Value>) -> S {
        self.min(lo).max(hi)
    }
    pub fn min_len(self, n: u64) -> S {
        self.set("minLength", n)
    }
    pub fn max_len(self, n: u64) -> S {
        self.set("maxLength", n)
    }
    /// Regular expression subset: literals, `.`, classes, `\d \w \s`, groups, `|`, `* + ? {m,n}`, `^ $`. State the rule in the description too.
    pub fn pattern(self, re: &str) -> S {
        self.set("pattern", re)
    }
    pub fn min_items(self, n: u64) -> S {
        self.set("minItems", n)
    }
    pub fn max_items(self, n: u64) -> S {
        self.set("maxItems", n)
    }
}
impl From<S> for Value {
    /// Keys come out in one fixed order, so equal schemas have equal bytes.
    fn from(mut s: S) -> Value {
        const ORDER: [&str; 15] = [
            "type",
            "title",
            "description",
            "enum",
            "properties",
            "required",
            "additionalProperties",
            "items",
            "minItems",
            "maxItems",
            "minimum",
            "maximum",
            "minLength",
            "maxLength",
            "pattern",
        ];
        let mut out: Map<String, Value> = ORDER.iter().filter_map(|k| s.0.shift_remove_entry(*k)).collect();
        out.extend(s.0);
        Value::Object(out)
    }
}
