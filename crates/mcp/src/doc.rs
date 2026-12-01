//! Markdown reference of a registry.

use crate::registry::Registry;
use serde_json::Value;

/// Everything registered, sorted, as the source of docs/MCP.md.
pub fn registry_doc(r: &Registry) -> String {
    let (tools, resources, templates, prompts) = (r.all_tools(), r.all_resources(), r.all_templates(), r.all_prompts());
    let counts =
        [("Tools", tools.len()), ("resources", resources.len()), ("resource templates", templates.len()), ("prompts", prompts.len())];
    let mut o =
        format!("# MCP reference\n\n{}. Generated from the registry; do not edit.\n", counts.map(|(k, n)| format!("{k}: {n}")).join(", "));
    if !tools.is_empty() {
        o += "\n## Tools\n\n| Tool | Title | Effect |\n|---|---|---|\n";
        for t in &tools {
            o += &format!("| [`{0}`](#{0}) | {1} | {2} |\n", t.name, cell(&t.title), effect(t).join(", "));
        }
    }
    for t in &tools {
        o += &format!("\n### {}\n\n", t.name);
        if !t.title.is_empty() {
            o += &format!("**{}.** ", t.title.trim_end_matches('.'));
        }
        o += &format!("{}\n\n*{}*\n", t.description.trim(), effect(t).join(", "));
        if !t.aliases.is_empty() {
            o += &format!("\nFormer names: {}.\n", t.aliases.iter().map(|a| format!("`{a}`")).collect::<Vec<_>>().join(", "));
        }
        if let Some(d) = t.timeout_hint {
            o += &format!("\nUsually answers within {} s.\n", d.as_secs_f32());
        }
        o += &table("Argument", &t.input);
        if let Some(s) = &t.output {
            o += &table("Result", s);
        }
    }
    if !resources.is_empty() || !templates.is_empty() {
        o += "\n## Resources\n\n| URI | Type | Description |\n|---|---|---|\n";
        for (uri, mime, title, d) in resources
            .iter()
            .map(|r| (&r.uri, &r.mime, &r.title, &r.description))
            .chain(templates.iter().map(|t| (&t.uri, &t.mime, &t.title, &t.description)))
        {
            o += &format!(
                "| `{uri}` | {mime} | {} |\n",
                cell(&[title.as_str(), d].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(": "))
            );
        }
    }
    if !prompts.is_empty() {
        o += "\n## Prompts\n";
    }
    for p in &prompts {
        o += &format!("\n### {}\n\n{}\n", p.name, p.description.trim());
        if !p.args.is_empty() {
            o += "\n| Argument | Required | Description |\n|---|---|---|\n";
            for a in &p.args {
                o += &format!("| `{}` | {} | {} |\n", a.name, if a.required { "yes" } else { "no" }, cell(&a.description));
            }
        }
    }
    o
}
fn effect(t: &crate::Tool) -> Vec<&'static str> {
    let flags = [
        (t.read_only, "read-only"),
        (!t.read_only && !t.destructive, "edit"),
        (t.destructive, "destructive"),
        (t.idempotent && !t.read_only, "idempotent"),
        (t.long_running, "long-running job"),
        (t.open_world, "reaches beyond the project"),
    ];
    flags.iter().filter(|f| f.0).map(|f| f.1).collect()
}
fn cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}
fn table(what: &str, schema: &Value) -> String {
    let mut rows = vec![];
    collect(schema, "", &mut rows);
    if rows.is_empty() {
        return if what == "Argument" { "\nNo arguments.\n".into() } else { String::new() };
    }
    format!("\n| {what} | Type | Default | Description |\n|---|---|---|---|\n{}", rows.concat())
}
fn collect(schema: &Value, prefix: &str, rows: &mut Vec<String>) {
    let required: Vec<&str> = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    for (k, p) in schema["properties"].as_object().into_iter().flatten() {
        let name = format!("{prefix}{k}");
        let default = match p.get("default") {
            Some(d) => format!("`{d}`"),
            None if required.contains(&k.as_str()) => "required".into(),
            None => String::new(),
        };
        rows.push(format!("| `{name}` | {} | {default} | {} |\n", cell(&kind(p)), cell(p["description"].as_str().unwrap_or(""))));
        collect(p, &format!("{name}."), rows);
        collect(&p["items"], &format!("{name}[]."), rows);
    }
}
fn kind(p: &Value) -> String {
    if let Some(e) = p["enum"].as_array() {
        return e.iter().map(|v| format!("`{}`", v.as_str().unwrap_or(""))).collect::<Vec<_>>().join(", ");
    }
    let t = p["type"].as_str().unwrap_or("any");
    let range = match (p["minimum"].as_f64(), p["maximum"].as_f64()) {
        (Some(a), Some(b)) => format!(" {a} to {b}"),
        (Some(a), None) => format!(" ≥ {a}"),
        (None, Some(b)) => format!(" ≤ {b}"),
        _ => String::new(),
    };
    if t == "array" { format!("list of {}", kind(&p["items"])) } else { format!("{t}{range}") }
}

#[cfg(test)]
mod tests {
    use crate::{Prompt, Registry, Resource, Template, Tool, s};
    #[test]
    fn renders() {
        let r = Registry::new();
        r.tool(
            Tool::new("clip_trim", "Trim | a clip.")
                .title("Trim clip")
                .alias("trim")
                .input(
                    s::obj()
                        .must("clip", s::id("Clip id"))
                        .prop("edge", s::choice("Edge", &["in", "out"]).default("in"))
                        .prop("crop", s::obj().prop("left", s::num("Left").range(0, 1)).desc("Crop")),
                )
                .output(s::obj().must("n", s::int("Frames"))),
        );
        r.tool(Tool::new("zoom", "Zoom.").read_only());
        r.resource(Resource::new("pounce://project", "project", "application/json").describe("The project")).template(Template::new(
            "pounce://x/{id}",
            "x",
            "text/plain",
        ));
        r.prompt(Prompt::new("rough_cut", "Assemble").arg("seconds", "Length", true));
        let d = r.doc();
        for want in [
            "Tools: 2, resources: 1, resource templates: 1, prompts: 1.",
            "| [`clip_trim`](#clip_trim) | Trim clip | edit |",
            "Former names: `trim`.",
            "| `clip` | string | required | Clip id |",
            "| `edge` | `in`, `out` | `\"in\"` | Edge |",
            "| `crop.left` | number 0 to 1 |  | Left |",
            "| Result | Type |",
            "No arguments.",
            "| `pounce://x/{id}` | text/plain |",
            "| `seconds` | yes | Length |",
        ] {
            assert!(d.contains(want), "{want}\n{d}");
        }
    }
}
