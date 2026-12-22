//! The puzzle arcade pages and their scripts must agree on element ids.

use std::fs;

const GAMES: [&str; 4] = ["game-2048", "game-minesweeper", "game-memory", "game-solitaire"];

fn read(path: &str) -> String {
    let root = env!("CARGO_MANIFEST_DIR");
    fs::read_to_string(format!("{root}/{path}")).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Ids in `$("id")` and `getElementById("id")` calls.
fn ids_used(script: &str) -> Vec<&str> {
    ["$(\"", "getElementById(\""].iter().flat_map(|call| script.split(call).skip(1)).filter_map(|rest| rest.split('"').next()).collect()
}

#[test]
fn game_scripts_find_their_elements() {
    let common = read("static/projects/js/game-common.js");
    for game in GAMES {
        let template = read(&format!("templates/{game}.html"));
        let script = read(&format!("static/projects/js/{game}.js"));
        let used = ids_used(&script);
        assert!(!used.is_empty(), "{game}: no ids found in the script");
        for id in used.into_iter().chain(ids_used(&common)) {
            assert!(template.contains(&format!("id=\"{id}\"")), "{game}: #{id} is missing in the template");
        }
        let shared = template.find("projects/js/game-common.js");
        let own = template.find(&format!("projects/js/{game}.js"));
        assert!(shared.is_some() && shared < own, "{game}: game-common.js must load first");
    }
}
