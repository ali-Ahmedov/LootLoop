pub mod analysis;
pub mod assertions;
pub mod comparison;
pub mod dice;
pub mod error;
pub mod exact;
pub mod formula;
pub mod mechanic;
pub mod model;
pub mod model_v2;
pub mod ranges;
pub mod rng;
pub mod scenarios;
pub mod scheduler;
pub mod selection;
pub mod simulation;
pub mod sources;

#[cfg(test)]
pub(crate) mod test_support;
pub mod validation;
pub mod variables;

pub use analysis::{
    AssertionOutcome, Comparison, attempts_to_first, bootstrap_ci, check_mean, check_percentile,
    check_statistic, confidence_interval, correlation, distribution_stable, mean as sample_mean,
    mean_is_stable, percentile, stddev, stderr_mean, t_confidence_interval, t_critical, variance,
    wilson_interval,
};
pub use assertions::{
    Assertion, AssertionResult, AssertionStatus, AssertionTarget, TargetKind, evaluate,
};
pub use comparison::{
    AssertionComparison, ComparisonResult, ItemComparison, OutcomeComparison, compare_assertions,
    compare_tables,
};
pub use dice::{
    DiceRoll, DiceSpec, KeepMode, exact_expected_total, exact_success_probability, roll_dice,
};
pub use error::{CoreError, Result};
pub use exact::{
    expected_item_quantity, expected_item_quantity_in_attempts, expected_outcome_quantity,
    expected_outcome_quantity_in_attempts, item_probability, outcome_probability,
    probability_item_in_attempts, probability_outcome_in_attempts,
};
pub use formula::{
    Ast, BinOp, Curve, FormulaError, FormulaResult, Interpolation, Value as FormulaValue,
    collect_variables, eval_formula, parse as parse_formula,
};
pub use mechanic::{Mechanic, MechanicCapabilities, MechanicRegistry};
pub use model_v2::{
    CategoryV2, CurveDef, CurvePoint, EntityDef, EntityInstanceDef, EntityPropertyDef,
    ItemPropertyValue, ItemV2, PresetAssertion, ProfileDef, ProjectV2, SCHEMA_VERSION_V2,
    SubsystemDef, curves_map, entity_runtime, evaluate_item_property,
};
pub use ranges::{
    roll_chance, roll_decimal_range, roll_exponential, roll_integer_range, roll_normal,
    roll_poisson,
};
pub use rng::SeededRng;
pub use scenarios::{
    ActivityStep, InvariantDef, RepeatedRuns, RunResult, ScenarioDef, ScheduledEventDef,
    StopCondition, SweepRow, SweepSpec, TraceEntry, merged_inputs, run_activity_sequence,
    run_repeated, run_repeated_cancellable, run_repeated_cancellable_with_entities,
    run_repeated_with_entities, run_scenario, run_scenario_cancellable,
    run_scenario_cancellable_partial, run_scenario_cancellable_partial_with_entities,
    run_scenario_cancellable_with_entities, run_scenario_with_entities, run_sweep,
    run_sweep_with_entities, validate_effect_targets,
};
pub use scheduler::{ScheduledEvent, Scheduler};
pub use selection::{Grant, RandomSource, attempt, capabilities_for};
pub use simulation::{
    ItemStats, OutcomeStats, SimulationRequest, SimulationResult, simulate, simulate_project,
};
pub use sources::{
    AttemptOutcome, Effect, GrantQuantity, KeepDef, OutcomeDef, SellPrice, SourceDef, SourceKind,
    attempt_source, exact_expected_attempts_chance, exact_expected_roll_value,
    exact_source_success_probability, exact_table_expected_quantity, exact_table_item_probability,
    validate_sources,
};
pub use validation::{ValidationIssue, ensure_valid, validate_project};
pub use variables::StateUpdate;
pub use variables::{
    AggregateOp, AggregateSpec, EntityInstanceValues, EntityPropertyRuntime, EntityRuntime,
    EvalContext, FormulaOrValue, RESERVED_NAMES, SharedEntities, UnitDef, UpdateTrigger, VarKind,
    VarRole, VariableDef, is_valid_identifier, shared_entities,
};
