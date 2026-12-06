//! What a job of another Mac reads (b-mend55, judge 43a's fault 7).
use super::*;

/// What a configuration of colour names in a folder of its search path, and the picture that a file of things in space is drawn with in a folder below
/// it, are read for a job (and so cloned for it, watched, and held to one name). Nothing outside of the configuration's folder is named.
#[test]
fn what_a_configuration_or_a_model_names_below_it_is_read_for_a_job() {
    let d = std::env::temp_dir().join(format!("pounce-b55-beneath-{}", std::process::id()));
    let (cfg, model) = (d.join("foot/cfg"), d.join("foot/model"));
    std::fs::create_dir_all(cfg.join("luts")).unwrap();
    std::fs::create_dir_all(model.join("tex")).unwrap();
    std::fs::write(cfg.join("luts/grade.cube"), "LUT_1D_SIZE 2\n0 0 0\n0.25 0.25 0.25\n").unwrap();
    std::fs::write(d.join("outside.cube"), "LUT_1D_SIZE 2\n0 0 0\n1 1 1\n").unwrap();
    let config = "ocio_profile_version: 2\nsearch_path: luts\nroles: {default: a, scene_linear: a, aces_interchange: a}\ndisplays:\n  sRGB:\n    - !<View> {name: Plain, colorspace: a}\nlooks:\n  - !<Look> {name: Dim, process_space: a, transform: !<FileTransform> {src: grade.cube}}\n  - !<Look> {name: Far, process_space: a, transform: !<FileTransform> {src: ../../outside.cube}}\ncolorspaces:\n  - !<ColorSpace> {name: a}\n";
    std::fs::write(cfg.join("config.ocio"), config).unwrap();
    // a triangle whose material lies beside it and whose picture lies below it
    std::fs::write(model.join("tex/wood.png"), b"not drawn here").unwrap();
    std::fs::write(model.join("wood.mtl"), "newmtl wood\nmap_Kd tex/wood.png\n").unwrap();
    std::fs::write(model.join("thing.obj"), "mtllib wood.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nusemtl wood\nf 1 2 3\n").unwrap();
    let real = |p: PathBuf| std::fs::canonicalize(p).unwrap().to_string_lossy().into_owned();
    let want = (vec![real(cfg.join("luts/grade.cube"))], real(model.join("tex/wood.png")));
    let of_config = beneath(places::Place::Config, &cfg.join("config.ocio").to_string_lossy());
    let thing = model.join("thing.obj");
    let of_model = beneath(places::Place::Model, &thing.to_string_lossy());
    let why = pn_render::three::assets::load(&thing).err().map(|e| format!("{e:#}"));
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!(of_config, want.0, "the LUT of the search path, and nothing outside of the configuration's folder");
    assert!(of_model.contains(&want.1), "the picture below the model: {of_model:?} ({why:?})");
}
