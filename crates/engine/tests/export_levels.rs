//! The levels that a job says are those its picture is written with.
use pn_base::Time;
use pn_engine::export::ExportSettings;
use pn_model::ParamSet;
use pn_render::Levels;
use serde_json::json;

#[test]
fn levels_of_a_job() {
    for (full, excursions, want) in
        [(false, false, Levels::Video), (false, true, Levels::VideoExtended), (true, false, Levels::Full), (true, true, Levels::Full)]
    {
        let mut p = ParamSet::default();
        let s = pn_model::schemas::job();
        p.set_json(s, "full_range", &json!(full), None).unwrap();
        p.set_json(s, "excursions", &json!(excursions), None).unwrap();
        let e = ExportSettings::from_params(&p).unwrap();
        assert_eq!((e.full_range, e.levels()), (full, want));
        // and back
        let back = e.to_params("mov").unwrap();
        assert_eq!(back.value(s, "full_range", Time::ZERO)[0] > 0.5, full);
    }
}
