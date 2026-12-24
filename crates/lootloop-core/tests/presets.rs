use lootloop_core::model::Project;
use lootloop_core::{SimulationRequest, ensure_valid, outcome_probability, simulate_project};
use std::path::Path;

#[test]
fn bundled_presets_are_valid_and_simulatable() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../public/presets");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("presets directory readable")
        .filter_map(|entry| entry.ok())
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
        let first = &table.outcomes[0];
        let probability = outcome_probability(table, &first.id).unwrap();
        assert!(
            (0.0..=1.0).contains(&probability),
            "{} first-outcome probability {probability}",
            path.display()
        );
    }
}
