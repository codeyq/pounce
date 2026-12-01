//! Own properties of compositions and their nodes as parameters.
use super::*;
use pn_model::schemas::{ch, f, on, txt};

const LIGHT: &[&str] = &["auto", "scene", "display"];
const U: [f32; 2] = [0., 1.];
static COMP: [ParamDef; 2] = [txt("name", "Name", "名称", "general"), ch("light", "Light", "光线", LIGHT, 0, "general")];
static NODE: [ParamDef; 4] = [
    txt("label", "Label", "标签", "general"),
    on("enabled", "Enabled", "启用", true, "general"),
    txt("lut", "LUT", "LUT", "general"),
    f("lut_mix", "LUT mix", "LUT 混合", 1., U, U, "", "general"),
];
pub(super) fn comp() -> &'static ParamSchema {
    static S: ParamSchema = ParamSchema { id: "composition", en: "Composition", zh: "合成", category: "comp", defs: &COMP, flags: 0 };
    &S
}
pub(super) fn node() -> &'static ParamSchema {
    static S: ParamSchema = ParamSchema { id: "comp_node", en: "Node", zh: "节点", category: "comp", defs: &NODE, flags: 0 };
    &S
}
pub(super) fn get(p: &Project, comp: Id, node: Option<Id>, id: &str) -> Option<Value> {
    let c = p.comp(comp)?;
    let Some(n) = node else {
        return Some(match id {
            "name" => json!(c.name),
            "light" => serde_json::to_value(c.light).unwrap_or_default(),
            _ => return None,
        });
    };
    let n = c.find(n)?;
    Some(match id {
        "label" => json!(n.label),
        "enabled" => json!(n.enabled),
        "lut" => json!(n.lut),
        "lut_mix" => pn_model::params::num(n.lut_mix),
        _ => return None,
    })
}
pub(super) fn set(p: &mut Project, comp: Id, node: Option<Id>, id: &str, v: &Value) -> Result<()> {
    let args = match node {
        Some(n) => json!({"node": n.to_string(), "values": {id: v}}),
        None => json!({"values": {id: v}}),
    };
    super::comp::set(p, comp, &Args::new(args)?)
}
