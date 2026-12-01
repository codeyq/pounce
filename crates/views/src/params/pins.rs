//! Pinned parameters (G-51): second controls in the first section of the Inspector, for every target that has them. Kept with the interface,
//! not with the project.
use pn_ui::prelude::Ui;

const KEY: &str = "inspector/pins";

/// (schema, parameter) in the order they were pinned.
pub fn all(ui: &Ui) -> Vec<(String, String)> {
    ui.persist.get(KEY).unwrap_or("").split_whitespace().filter_map(|p| p.split_once('.').map(|(a, b)| (a.to_string(), b.to_string()))).collect()
}
fn store(ui: &mut Ui, v: &[(String, String)]) {
    let s = v.iter().map(|(a, b)| format!("{a}.{b}")).collect::<Vec<_>>().join(" ");
    ui.persist.set(KEY, s);
    ui.relayout();
}
pub fn is_pinned(ui: &Ui, schema: &str, param: &str) -> bool {
    all(ui).iter().any(|p| p.0 == schema && p.1 == param)
}
/// Pin, or take the pin away. True when it is pinned now.
pub fn toggle(ui: &mut Ui, schema: &str, param: &str) -> bool {
    let mut v = all(ui);
    let n = v.len();
    v.retain(|p| p.0 != schema || p.1 != param);
    let on = v.len() == n;
    if on {
        v.push((schema.into(), param.into()));
    }
    store(ui, &v);
    on
}
pub fn clear(ui: &mut Ui) {
    store(ui, &[]);
}
/// Move a pin to another place in the list.
pub fn reorder(ui: &mut Ui, from: usize, to: usize) {
    let mut v = all(ui);
    if from < v.len() {
        let p = v.remove(from);
        let to = to.min(v.len());
        v.insert(to, p);
        store(ui, &v);
    }
}
