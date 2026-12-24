use lootloop_core::model::Project;
use lootloop_core::{
    SimulationRequest, ensure_valid, expected_outcome_quantity, outcome_probability,
    simulate_project,
};
use std::path::Path;

fn expected_literals(file_name: &str) -> (&'static str, f64, f64) {
    match file_name {
        "classic-boss-weighted.json" => ("sword-drop", 0.01, 0.01),
        "independent-farming.json" => ("herb-drop", 0.8, 1.6),
        "chest-multiple-replacement.json" => ("gold-drop", 0.976, 20.0),
        "arena-no-replacement.json" => ("medal-drop", 11.0 / 36.0, 11.0 / 36.0),
        other => panic!("unexpected preset file: {other}"),
    }
}

#[test]
fn bundled_presets_are_valid_and_simulatable() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../public/presets");
    let entries: Vec<_> = std::fs::read_dir(&dir)
        .expect("presets directory readable")
        .collect::<Result<Vec<_>, _>>()
        .expect("readable directory entries");
    let mut files: Vec<_> = entries
        .into_iter()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    assert!(
        files.len() >= 4,
        "expected at least 4 presets, got {}",
        files.len()
    );

    for path in files {
        let file_name = path.file_name().unwrap().to_string_lossy().into_owned();
        let (outcome_id, expected_probability, expected_quantity) = expected_literals(&file_name);
        let text = std::fs::read_to_string(&path).unwrap();
        let envelope: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(envelope["schema_version"], 1, "{}", path.display());
        let project: Project = serde_json::from_value(envelope["project"].clone()).unwrap();
        ensure_valid(&project).unwrap();
        let source = &project.reward_sources[0];
        let result = simulate_project(
            &project,
            &source.id,
            &SimulationRequest {
                seed: 7,
                iterations: 200,
            },
        )
        .unwrap();
        assert_eq!(result.iterations, 200);
        assert_eq!(result.seed, 7);
        let table = project
            .reward_tables
            .iter()
            .find(|t| t.id == source.table_id)
            .unwrap();
        let probability = outcome_probability(table, outcome_id).unwrap();
        let quantity = expected_outcome_quantity(table, outcome_id).unwrap();
        assert!(
            (probability - expected_probability).abs() < 1e-12,
            "{} probability: expected {expected_probability}, got {probability}",
            path.display()
        );
        assert!(
            (quantity - expected_quantity).abs() < 1e-12,
            "{} expected quantity: expected {expected_quantity}, got {quantity}",
            path.display()
        );
    }
}
