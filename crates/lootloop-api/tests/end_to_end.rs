use lootloop_api::{
    Assertion, AssertionTarget, CompareApiRequest, SimulationApiRequest, compare_configurations,
    evaluate_assertions, exact_summary, run_simulation,
};
use lootloop_core::ensure_valid;
use lootloop_core::model::Project;
use std::path::Path;

fn load_preset(name: &str) -> Project {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../public/presets")
        .join(name);
    let text = std::fs::read_to_string(&path).unwrap();
    let envelope: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(envelope["schema_version"], 1);
    serde_json::from_value(envelope["project"].clone()).unwrap()
}

#[test]
fn full_workflow_create_exact_simulate_assert_compare_export_import() {
    let baseline = load_preset("classic-boss-weighted.json");
    ensure_valid(&baseline).unwrap();

    let exact = exact_summary(&baseline, "boss").unwrap();
    let sword = exact
        .data
        .outcomes
        .iter()
        .find(|o| o.outcome_id == "sword-drop")
        .unwrap();
    assert_eq!(sword.probability, Some(0.01));

    let simulation = run_simulation(
        &baseline,
        &SimulationApiRequest {
            source_id: "boss".to_string(),
            seed: 7,
            iterations: 200,
        },
    )
    .unwrap();
    assert_eq!(simulation.data.iterations, 200);
    assert_eq!(simulation.data.seed, 7);

    let assertions = vec![Assertion::ProbabilityRange {
        target: AssertionTarget::outcome("sword-drop"),
        min: 0.005,
        max: 0.02,
    }];
    let evaluated = evaluate_assertions(&baseline, "boss", &assertions).unwrap();
    assert_eq!(
        evaluated.data[0].status,
        lootloop_core::AssertionStatus::Pass
    );

    let mut candidate = baseline.clone();
    candidate.reward_tables[0].outcomes[0].weight = 50.0;
    let compared = compare_configurations(
        &baseline,
        &candidate,
        &CompareApiRequest {
            baseline_source_id: "boss".to_string(),
            candidate_source_id: "boss".to_string(),
            assertions: assertions.clone(),
        },
    )
    .unwrap();
    let sword_delta = compared
        .data
        .comparison
        .outcomes
        .iter()
        .find(|o| o.outcome_id == "sword-drop")
        .unwrap();
    assert!(sword_delta.changed);
    assert!(compared.data.assertions[0].regressed);

    let exported = serde_json::json!({ "schema_version": 1, "project": candidate });
    let reparsed: Project = serde_json::from_value(exported["project"].clone()).unwrap();
    assert_eq!(reparsed, candidate);
    ensure_valid(&reparsed).unwrap();
}

#[test]
fn invalid_workflow_inputs_are_rejected() {
    let mut broken = load_preset("classic-boss-weighted.json");
    broken.reward_tables[0].outcomes[0].item_id = "dangling".to_string();
    let run = run_simulation(
        &broken,
        &SimulationApiRequest {
            source_id: "boss".to_string(),
            seed: 1,
            iterations: 10,
        },
    );
    assert!(matches!(
        run,
        Err(e) if e.code == lootloop_api::ApiErrorCode::Validation
    ));
}
