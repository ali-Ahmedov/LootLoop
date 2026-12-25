use std::path::PathBuf;
use std::process::{Command, Output};

fn monster_json(level: u32) -> String {
    format!(
        r##"{{
  "schema_version": 2,
  "project": {{
    "id": "fresh-monster",
    "name": "Fresh Agent Monster",
    "items": [
      {{ "id": "fang", "name": "Fang", "properties": {{ "value": {{ "literal": 15 }} }} }}
    ],
    "categories": [],
    "variables": [
      {{ "id": "level", "name": "Level", "role": "input", "kind": "number", "default": {level} }},
      {{ "id": "hp", "name": "HP", "role": "state", "kind": "number", "default": 30 }}
    ],
    "curves": [],
    "sources": [
      {{
        "id": "attack",
        "name": "Attack",
        "kind": "dice",
        "count": 1,
        "sides": 20,
        "modifier": "level",
        "target": 12,
        "outcomes": [
          {{
            "id": "hit",
            "enabled": true,
            "condition": "success",
            "effects": [
              {{ "type": "subtract", "variable": "hp", "value": "roll_value" }},
              {{ "type": "grant_item", "item": "fang", "quantity": 1 }}
            ]
          }}
        ]
      }}
    ],
    "profiles": [
      {{ "id": "novice", "name": "Novice", "inputs": {{ "level": {level} }} }}
    ],
    "scenarios": [
      {{
        "id": "fight",
        "name": "Fight",
        "source_id": "attack",
        "profile_id": "novice",
        "attempts": 20,
        "track_variable": "hp",
        "stop_conditions": []
      }}
    ]
  }}
}}"##
    )
}

fn run_cli(args: &[&str]) -> (i32, String, String) {
    let output: Output = Command::new(env!("CARGO_BIN_EXE_lootloop-cli"))
        .args(args)
        .output()
        .expect("failed to run lootloop-cli");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

#[test]
fn fresh_agent_walkthrough_validate_exact_run_assert_sweep_compare() {
    let dir: PathBuf = std::env::temp_dir().join("lootloop-cli-e2e-walkthrough");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path_a = dir.join("monster2.json");
    let path_b = dir.join("monster5.json");
    std::fs::write(&path_a, monster_json(2)).unwrap();
    std::fs::write(&path_b, monster_json(5)).unwrap();
    let a = path_a.to_str().unwrap();
    let b = path_b.to_str().unwrap();

    let (code, out, err) = run_cli(&["validate", a]);
    assert_eq!(code, 0, "validate stderr: {err}");
    assert!(out.contains("fresh-monster"), "validate stdout: {out}");

    let (code, out, err) = run_cli(&["exact", a]);
    assert_eq!(code, 0, "exact stderr: {err}");
    assert!(out.contains("0.55"), "exact stdout: {out}");

    let (code, out, err) = run_cli(&["run", a, "--seed", "3"]);
    assert_eq!(code, 0, "run stderr: {err}");
    assert!(out.contains("\"attempts_done\":20"), "run stdout: {out}");
    assert!(out.contains("\"fang\":12"), "run grants stdout: {out}");

    let (code, out, err) = run_cli(&[
        "assert",
        a,
        "--stat",
        "mean",
        "--op",
        "at-most",
        "--expected",
        "30",
        "--seed",
        "3",
    ]);
    assert_eq!(code, 0, "assert stderr: {err}");
    assert!(out.contains("\"passed\":true"), "assert stdout: {out}");

    let (code, _out, _err) = run_cli(&[
        "assert",
        a,
        "--stat",
        "mean",
        "--op",
        "at-least",
        "--expected",
        "100000",
        "--seed",
        "3",
    ]);
    assert_eq!(code, 7, "failed assertion must exit 7");

    let (code, out, err) = run_cli(&[
        "sweep", a, "--var", "level", "--values", "1,5", "--seed", "3",
    ]);
    assert_eq!(code, 0, "sweep stderr: {err}");
    assert!(out.contains("\"rows\""), "sweep stdout: {out}");

    let (code, out, err) = run_cli(&["compare", a, b, "--seed", "3"]);
    assert_eq!(code, 0, "compare stderr: {err}");
    assert!(out.contains("\"delta\""), "compare stdout: {out}");

    let _ = std::fs::remove_dir_all(&dir);
}
