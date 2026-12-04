//! OpenColorIO of version 2 through the command (cm-ocio): a configuration that OpenColorIO has built in, by its name, and an archive (.ocioz); a view of
//! them renders the project (drawn on the GPU: render b_ocio_v2), nothing says that they are missing, a name that is none is refused with the names that there are.
mod common;
use common::*;
use serde_json::json;
use std::path::Path;

fn stage(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [160, 90]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [160, 90], "video_tracks": 1}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 4}, "mode": "overwrite", "at": "0f", "track": "V1"}));
    k
}
fn told(k: &Kit) -> Vec<String> {
    let v = k.ok("project", json!({"op": "validate"}));
    v["findings"].as_array().unwrap().iter().filter(|f| f["kind"] == "ocio").map(|f| f["message"].as_str().unwrap().to_string()).collect()
}
#[test]
fn built_in_configurations_and_archives_by_the_command() {
    let k = stage("b-ocio-v2");
    // built in: what it holds, and a view of it renders
    let o = k.ok("color_manage", json!({"op": "ocio", "config": "ocio://studio-config-latest", "display": "sRGB - Display", "view": "ACES 2.0 - SDR 100 nits (Rec.709)"}));
    assert!(o["ocio"]["renders"] == true && o["contains"]["version"] == "2.5" && o["contains"]["aces_interchange"] == "ACES2065-1", "{o}");
    let p = k.p();
    assert_eq!((p.color.ocio.as_str(), p.color.drt.as_str(), p.color.output.as_str()), ("ocio://studio-config-latest", "ocio", "srgb"));
    assert_eq!(told(&k), Vec::<String>::new());
    // another one that is built in, by another of OpenColorIO's names (in any case), and a view without a tone curve
    k.ok("color_manage", json!({"op": "ocio", "config": "ocio://CG-Config-v2.2.0_ACES-v1.3_OCIO-v2.4", "display": "sRGB - Display", "view": "Un-tone-mapped"}));
    assert_eq!((k.p().color.ocio_view.as_str(), k.p().color.drt.as_str()), ("Un-tone-mapped", "ocio"));
    assert_eq!(told(&k), Vec::<String>::new());
    // undone, it is the first again
    k.app.engine.doc.undo();
    assert_eq!(k.p().color.ocio, "ocio://studio-config-latest");
    // a name that is none
    let e = k.no("color_manage", json!({"op": "ocio", "config": "ocio://cg-config-v9"}));
    assert!(e.contains("ocio://default") && e.contains("ocio://studio-config-latest"), "{e}");
    assert_eq!(k.p().color.ocio, "ocio://studio-config-latest");
    // an archive: what it holds, and its spaces through the effect
    let z = Path::new(env!("CARGO_MANIFEST_DIR")).join("../color/tests/ocio/v2/context_test1/context_test1_linux.ocioz").canonicalize().unwrap();
    let o = k.ok("color_manage", json!({"op": "ocio", "config": z}));
    assert!(o["contains"]["spaces_in_all"].as_u64() == Some(13) && k.p().color.ocio == z.to_string_lossy(), "{o}");
    assert_eq!(told(&k), Vec::<String>::new());
    // saved and opened, the name is what it was
    let t = serde_json::to_string(&*k.p()).unwrap();
    let q: pn_model::Project = serde_json::from_str(&t).unwrap();
    assert_eq!(q.color.ocio, z.to_string_lossy());
}
