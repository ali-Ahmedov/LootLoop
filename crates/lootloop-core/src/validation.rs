use crate::error::{CoreError, Result};
use crate::model::{Outcome, Project, QuantityRange, RewardTable, SelectionConfig, VariableValue};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationIssue {
    pub path: String,
    pub message: String,
}

fn issue(issues: &mut Vec<ValidationIssue>, path: impl Into<String>, message: impl Into<String>) {
    issues.push(ValidationIssue {
        path: path.into(),
        message: message.into(),
    });
}

fn non_empty(issues: &mut Vec<ValidationIssue>, path: String, value: &str, what: &str) {
    if value.trim().is_empty() {
        issue(issues, path, format!("{what} must not be empty"));
    }
}

fn check_unique<'a>(
    issues: &mut Vec<ValidationIssue>,
    entries: impl Iterator<Item = (&'a str, String)>,
) {
    let mut seen: HashSet<&str> = HashSet::new();
    for (id, path) in entries {
        if id.trim().is_empty() {
            issue(issues, path, "id must not be empty");
        } else if !seen.insert(id) {
            issue(issues, path, format!("duplicate id: {id}"));
        }
    }
}

pub(crate) fn quantity_range_error(range: &QuantityRange) -> Option<String> {
    if range.min == 0 || range.min > range.max {
        Some(format!(
            "invalid quantity range {}..={}",
            range.min, range.max
        ))
    } else {
        None
    }
}

fn validate_quantity_range(issues: &mut Vec<ValidationIssue>, path: String, range: &QuantityRange) {
    if let Some(message) = quantity_range_error(range) {
        issue(issues, path, message);
    }
}

fn check_positive_total(issues: &mut Vec<ValidationIssue>, base: &str, table: &RewardTable) {
    let total: f64 = table
        .outcomes
        .iter()
        .filter(|o| o.enabled)
        .map(|o| o.weight)
        .sum();
    if !total.is_finite() || total <= 0.0 {
        issue(
            issues,
            format!("{base}.outcomes"),
            "weighted selection requires positive total enabled weight",
        );
    }
}

fn validate_outcome_fields(
    issues: &mut Vec<ValidationIssue>,
    base: String,
    outcome: &Outcome,
    items: &HashSet<&str>,
    independent: bool,
) {
    if !items.contains(outcome.item_id.as_str()) {
        issue(
            issues,
            format!("{base}.item_id"),
            format!("unknown item: {}", outcome.item_id),
        );
    }
    if !outcome.weight.is_finite() || outcome.weight < 0.0 {
        issue(
            issues,
            format!("{base}.weight"),
            format!("invalid weight: {}", outcome.weight),
        );
    }
    match (independent, outcome.probability) {
        (true, None) => issue(
            issues,
            format!("{base}.probability"),
            "missing independent-roll probability",
        ),
        (true, Some(p)) => {
            if !p.is_finite() || !(0.0..=1.0).contains(&p) {
                issue(
                    issues,
                    format!("{base}.probability"),
                    format!("invalid probability: {p}"),
                );
            }
        }
        (false, Some(_)) => issue(
            issues,
            format!("{base}.probability"),
            "probability is forbidden under a weighted mechanic",
        ),
        (false, None) => {}
    }
    validate_quantity_range(issues, format!("{base}.quantity"), &outcome.quantity);
}

fn validate_table(
    issues: &mut Vec<ValidationIssue>,
    base: String,
    table: &RewardTable,
    items: &HashSet<&str>,
) {
    if table.outcomes.is_empty() {
        issue(
            issues,
            format!("{base}.outcomes"),
            "reward table must have at least one outcome",
        );
    }
    check_unique(
        issues,
        table
            .outcomes
            .iter()
            .enumerate()
            .map(|(i, o)| (o.id.as_str(), format!("{base}.outcomes[{i}].id"))),
    );
    let independent = matches!(table.selection, SelectionConfig::IndependentRolls);
    for (i, outcome) in table.outcomes.iter().enumerate() {
        validate_outcome_fields(
            issues,
            format!("{base}.outcomes[{i}]"),
            outcome,
            items,
            independent,
        );
    }
    match &table.selection {
        SelectionConfig::IndependentRolls => {}
        SelectionConfig::WeightedSingle => {
            check_positive_total(issues, &base, table);
        }
        SelectionConfig::MultipleWeighted { draws, replacement } => {
            validate_quantity_range(issues, format!("{base}.selection.draws"), draws);
            check_positive_total(issues, &base, table);
            if !replacement {
                let distinct = table
                    .outcomes
                    .iter()
                    .filter(|o| o.enabled && o.weight > 0.0)
                    .count();
                if draws.max as usize > distinct {
                    issue(
                        issues,
                        format!("{base}.selection.draws.max"),
                        format!(
                            "draws.max {} exceeds distinct selectable outcomes {distinct}",
                            draws.max
                        ),
                    );
                }
            }
        }
    }
}

pub fn validate_project(project: &Project) -> Vec<ValidationIssue> {
    let mut issues = Vec::new();
    non_empty(&mut issues, "id".to_string(), &project.id, "project id");
    non_empty(
        &mut issues,
        "name".to_string(),
        &project.name,
        "project name",
    );

    check_unique(
        &mut issues,
        project
            .items
            .iter()
            .enumerate()
            .map(|(i, x)| (x.id.as_str(), format!("items[{i}].id"))),
    );
    check_unique(
        &mut issues,
        project
            .categories
            .iter()
            .enumerate()
            .map(|(i, x)| (x.id.as_str(), format!("categories[{i}].id"))),
    );
    check_unique(
        &mut issues,
        project
            .variables
            .iter()
            .enumerate()
            .map(|(i, x)| (x.id.as_str(), format!("variables[{i}].id"))),
    );
    check_unique(
        &mut issues,
        project
            .reward_sources
            .iter()
            .enumerate()
            .map(|(i, x)| (x.id.as_str(), format!("reward_sources[{i}].id"))),
    );
    check_unique(
        &mut issues,
        project
            .reward_tables
            .iter()
            .enumerate()
            .map(|(i, x)| (x.id.as_str(), format!("reward_tables[{i}].id"))),
    );

    let category_ids: HashSet<&str> = project.categories.iter().map(|c| c.id.as_str()).collect();
    let item_ids: HashSet<&str> = project.items.iter().map(|i| i.id.as_str()).collect();
    let table_ids: HashSet<&str> = project
        .reward_tables
        .iter()
        .map(|t| t.id.as_str())
        .collect();

    for (i, item) in project.items.iter().enumerate() {
        non_empty(
            &mut issues,
            format!("items[{i}].name"),
            &item.name,
            "item name",
        );
        if let Some(category_id) = &item.category_id
            && !category_ids.contains(category_id.as_str())
        {
            issue(
                &mut issues,
                format!("items[{i}].category_id"),
                format!("unknown category: {category_id}"),
            );
        }
    }
    for (i, category) in project.categories.iter().enumerate() {
        non_empty(
            &mut issues,
            format!("categories[{i}].name"),
            &category.name,
            "category name",
        );
    }
    for (i, variable) in project.variables.iter().enumerate() {
        non_empty(
            &mut issues,
            format!("variables[{i}].name"),
            &variable.name,
            "variable name",
        );
        if let VariableValue::Numeric(value) = variable.value
            && !value.is_finite()
        {
            issue(
                &mut issues,
                format!("variables[{i}].value"),
                "numeric variable must be finite",
            );
        }
    }
    for (i, source) in project.reward_sources.iter().enumerate() {
        non_empty(
            &mut issues,
            format!("reward_sources[{i}].name"),
            &source.name,
            "reward source name",
        );
        if !table_ids.contains(source.table_id.as_str()) {
            issue(
                &mut issues,
                format!("reward_sources[{i}].table_id"),
                format!("unknown reward table: {}", source.table_id),
            );
        }
    }
    for (i, table) in project.reward_tables.iter().enumerate() {
        non_empty(
            &mut issues,
            format!("reward_tables[{i}].name"),
            &table.name,
            "reward table name",
        );
        validate_table(&mut issues, format!("reward_tables[{i}]"), table, &item_ids);
    }
    issues
}

pub fn ensure_valid(project: &Project) -> Result<()> {
    let issues = validate_project(project);
    if issues.is_empty() {
        return Ok(());
    }
    let details = issues
        .iter()
        .map(|i| format!("{}: {}", i.path, i.message))
        .collect::<Vec<_>>()
        .join("; ");
    Err(CoreError::Validation(format!(
        "{} validation issue(s): {details}",
        issues.len()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Category, Item, Outcome, QuantityRange, RewardSource, SelectionConfig, Variable,
        VariableValue,
    };

    fn item(id: &str) -> Item {
        Item {
            id: id.to_string(),
            name: format!("Item {id}"),
            category_id: None,
        }
    }

    fn outcome(id: &str, weight: f64, probability: Option<f64>) -> Outcome {
        Outcome {
            id: id.to_string(),
            item_id: "sword".to_string(),
            weight,
            probability,
            quantity: QuantityRange { min: 1, max: 1 },
            enabled: true,
        }
    }

    fn valid_project() -> Project {
        Project {
            id: "demo".to_string(),
            name: "Demo".to_string(),
            items: vec![item("sword")],
            categories: vec![Category {
                id: "weapons".to_string(),
                name: "Weapons".to_string(),
            }],
            variables: vec![],
            reward_sources: vec![RewardSource {
                id: "boss".to_string(),
                name: "Boss".to_string(),
                table_id: "t".to_string(),
            }],
            reward_tables: vec![RewardTable {
                id: "t".to_string(),
                name: "Table".to_string(),
                selection: SelectionConfig::WeightedSingle,
                outcomes: vec![outcome("o1", 1.0, None)],
            }],
        }
    }

    fn paths(project: &Project) -> Vec<String> {
        validate_project(project)
            .into_iter()
            .map(|i| i.path)
            .collect()
    }

    #[test]
    fn valid_project_has_no_issues() {
        assert!(validate_project(&valid_project()).is_empty());
        assert!(ensure_valid(&valid_project()).is_ok());
    }

    #[test]
    fn duplicate_and_empty_ids_are_reported() {
        let mut p = valid_project();
        p.items.push(item("sword"));
        assert!(paths(&p).contains(&"items[1].id".to_string()));
        p.items[0].id = String::new();
        assert!(paths(&p).contains(&"items[0].id".to_string()));
    }

    #[test]
    fn dangling_references_are_reported() {
        let mut p = valid_project();
        p.items[0].category_id = Some("missing".to_string());
        p.reward_sources[0].table_id = "missing-table".to_string();
        p.reward_tables[0].outcomes[0].item_id = "missing-item".to_string();
        let found = paths(&p);
        assert!(found.contains(&"items[0].category_id".to_string()));
        assert!(found.contains(&"reward_sources[0].table_id".to_string()));
        assert!(found.contains(&"reward_tables[0].outcomes[0].item_id".to_string()));
    }

    #[test]
    fn empty_names_and_nonfinite_variable_are_reported() {
        let mut p = valid_project();
        p.name = " ".to_string();
        p.variables = vec![Variable {
            id: "v".to_string(),
            name: String::new(),
            value: VariableValue::Numeric(f64::NAN),
        }];
        let found = paths(&p);
        assert!(found.contains(&"name".to_string()));
        assert!(found.contains(&"variables[0].name".to_string()));
        assert!(found.contains(&"variables[0].value".to_string()));
    }

    #[test]
    fn probability_rules_follow_mechanic() {
        let mut p = valid_project();
        p.reward_tables[0].outcomes[0].probability = Some(0.5);
        assert!(paths(&p).contains(&"reward_tables[0].outcomes[0].probability".to_string()));

        let mut p = valid_project();
        p.reward_tables[0].selection = SelectionConfig::IndependentRolls;
        assert!(paths(&p).contains(&"reward_tables[0].outcomes[0].probability".to_string()));
        p.reward_tables[0].outcomes[0].probability = Some(1.5);
        assert!(paths(&p).contains(&"reward_tables[0].outcomes[0].probability".to_string()));
    }

    #[test]
    fn empty_table_and_zero_total_weight_are_reported() {
        let mut p = valid_project();
        p.reward_tables[0].outcomes = vec![];
        assert!(paths(&p).contains(&"reward_tables[0].outcomes".to_string()));

        let mut p = valid_project();
        p.reward_tables[0].outcomes[0].weight = 0.0;
        assert!(paths(&p).contains(&"reward_tables[0].outcomes".to_string()));
    }

    #[test]
    fn no_replacement_draws_exceeding_distinct_are_reported() {
        let mut p = valid_project();
        p.reward_tables[0].selection = SelectionConfig::MultipleWeighted {
            draws: QuantityRange { min: 1, max: 3 },
            replacement: false,
        };
        assert!(paths(&p).contains(&"reward_tables[0].selection.draws.max".to_string()));
    }

    #[test]
    fn issue_messages_are_populated_and_serializable() {
        let mut p = valid_project();
        p.reward_tables[0].outcomes[0].item_id = "missing-item".to_string();
        let issues = validate_project(&p);
        let found = issues
            .iter()
            .find(|i| i.path == "reward_tables[0].outcomes[0].item_id")
            .expect("item issue");
        assert!(found.message.contains("unknown item: missing-item"));
        let json = serde_json::to_string(found).unwrap();
        let back: ValidationIssue = serde_json::from_str(&json).unwrap();
        assert_eq!(&back, found);
    }

    #[test]
    fn disabled_outcome_fields_still_validate() {
        let mut p = valid_project();
        p.reward_tables[0].outcomes[0].enabled = false;
        p.reward_tables[0].outcomes[0].probability = Some(0.5);
        p.reward_tables[0].outcomes[0].quantity = QuantityRange { min: 0, max: 0 };
        let found = paths(&p);
        assert!(found.contains(&"reward_tables[0].outcomes[0].probability".to_string()));
        assert!(found.contains(&"reward_tables[0].outcomes[0].quantity".to_string()));
    }

    #[test]
    fn negative_and_nonfinite_weights_are_reported() {
        for weight in [-1.0, f64::NAN, f64::INFINITY] {
            let mut p = valid_project();
            p.reward_tables[0].outcomes[0].weight = weight;
            assert!(paths(&p).contains(&"reward_tables[0].outcomes[0].weight".to_string()));
        }
    }

    #[test]
    fn duplicate_table_ids_and_all_disabled_are_reported() {
        let mut p = valid_project();
        let duplicate = p.reward_tables[0].clone();
        p.reward_tables.push(duplicate);
        assert!(paths(&p).contains(&"reward_tables[1].id".to_string()));

        let mut p = valid_project();
        p.reward_tables[0].outcomes[0].enabled = false;
        assert!(paths(&p).contains(&"reward_tables[0].outcomes".to_string()));
    }

    #[test]
    fn ensure_valid_reports_first_issue_path() {
        let mut p = valid_project();
        p.items[0].category_id = Some("missing".to_string());
        let err = ensure_valid(&p).unwrap_err();
        assert!(matches!(err, CoreError::Validation(ref m) if m.contains("items[0].category_id")));
    }
}
