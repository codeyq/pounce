//! Titles that are filled from a table (fault 2 of judge 49a): whose words come into a film is the person's choice, not that of whoever wrote the film.
mod common;
use common::*;
use pn_base::*;
use pn_commands::Ctx;
use serde_json::json;
use std::path::Path;

/// Titles that are filled from a table: without a question from one that lies with the film or was chosen on this Mac, for this film.
#[test]
fn titles_are_filled_from_tables_of_the_film() {
    let _home = Home::new();
    let k = empty("mend67-table");
    let table = k.dir.join("elsewhere/names.csv");
    let inside = k.dir.join("own/Film");
    for d in [table.parent().unwrap(), &inside] {
        std::fs::create_dir_all(d).unwrap()
    }
    std::fs::write(&table, "Name\nAnn\n").unwrap();
    let film = inside.join("Film.pounce");
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "path": film}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]}));
    k.ok("title", json!({"op": "from_csv", "path": table, "mapping": {"text": "{Name}"}, "at": 0, "dur": 2}));
    let words = || k.p().active().unwrap().video.iter().flat_map(|t| &t.clips).find(|c| c.data.is_some()).map(|c| c.gen_params.text("text").to_string()).unwrap();
    std::fs::write(&table, "Name\nBen\n").unwrap();
    k.ok("title", json!({"op": "data_update"}));
    assert_eq!(words(), "Ben", "it was chosen here");
    k.ok("project", json!({"op": "save"}));
    k.ok("project", json!({"op": "close"}));
    // the same film on a Mac where nobody has
    let _other = Home::new();
    k.ok("project", json!({"op": "open", "path": film}));
    std::fs::write(&table, "Name\nCleo\n").unwrap();
    let e = k.no("title", json!({"op": "data_update"}));
    assert!(e.contains("nobody has chosen it on this Mac") && e.contains("names.csv"), "{e}");
    let e = format!("{:#}", k.run_as(&Ctx { actor: "person", ..Ctx::none() }, "title", json!({"op": "data_update"})).unwrap_err());
    assert!(e.contains("nobody has chosen it on this Mac"), "{e}");
    assert_eq!(words(), "Ben");
    // whoever says which it is
    k.ok("title", json!({"op": "data_update", "path": table}));
    assert_eq!(words(), "Cleo");
    std::fs::write(&table, "Name\nDora\n").unwrap();
    k.ok("title", json!({"op": "data_update"}));
    assert_eq!(words(), "Dora");
    // one that lies with the film, and a link there that leads elsewhere
    let own = inside.join("names.csv");
    std::fs::write(&own, "Name\nEve\n").unwrap();
    let _third = Home::new();
    let names = |t: &Path| {
        k.ok("project", json!({"op": "save"}));
        k.ok("project", json!({"op": "close"}));
        let s = std::fs::read_to_string(&film).unwrap();
        std::fs::write(&film, s.replace(&*table.to_string_lossy(), &t.to_string_lossy()).replace(&*own.to_string_lossy(), &t.to_string_lossy())).unwrap();
        k.ok("project", json!({"op": "open", "path": film}))
    };
    names(&own);
    k.ok("title", json!({"op": "data_update"}));
    assert_eq!(words(), "Eve");
    let link = inside.join("link.csv");
    std::os::unix::fs::symlink(&table, &link).unwrap();
    names(&link);
    k.no("title", json!({"op": "data_update"}));
    assert_eq!(words(), "Eve");
}
