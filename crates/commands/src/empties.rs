//! A list that is given and empty names nothing. It is not everything (`render(op=start, jobs=[])` started every job that waited), nor what is
//! selected: who leaves a list out means what the command says, who gives one means what is in it. `there::admit` refuses an empty one, whoever calls,
//! before the command reads it; so a command that is new has the rule by itself.

/// Lists that are values, where an empty one is a value like another: (tool, operation, list, what it is).
pub const VALUES: &[(&str, &str, &str, &str)] = &[
    ("ui_control", "select", "clips", "selecting nothing empties the selection"),
    ("ui_control", "select", "objects", "selecting nothing empties the selection"),
    ("grade", "set_curve", "points", "a curve without points is the straight one"),
    ("grade", "warp", "points", "a warp without points is none"),
    ("comp", "curve", "points", "a curve without points is the straight one"),
    ("hook", "set", "args", "a script without arguments"),
    ("openfx", "folders", "folders", "no folder of plug-ins but the system's"),
    ("marker", "add", "keywords", "a marker without keywords"),
    ("marker", "set", "keywords", "a marker without keywords"),
    ("title", "add", "runs", "a text without looks of its own"),
    ("title", "set", "runs", "a text without looks of its own"),
    ("review", "set", "shapes", "a comment without drawings"),
    ("timeline", "guides", "guides", "no guides"),
    ("marker", "annotate", "shapes", "nothing is drawn on it"),
    ("replace", "clip", "keep", "nothing of the old clip stays"),
    ("replace", "media", "keep", "nothing of the old clips stays"),
    ("macro", "set", "params", "a macro without parameters"),
    ("assemble", "apply", "swap", "nothing is exchanged in the plan"),
    ("privacy", "apply", "exclude", "nobody is left out"),
    ("privacy", "check", "exclude", "nobody was left visible"),
    ("photo", "tag", "flags", "a photo without flags"),
];
pub(crate) fn means_something(tool: &str, op: &str, list: &str) -> bool {
    VALUES.iter().any(|v| (v.0, v.1, v.2) == (tool, op, list))
}
/// Whether an operation uses an argument (for who goes through all of them).
pub fn takes(tool: &str, op: &str, arg: &str) -> bool {
    crate::uses::takes(tool, op, arg)
}
