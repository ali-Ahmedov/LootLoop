pub mod comparison;
pub mod contract;
pub mod error;
pub mod simulation;
pub mod version;

pub use comparison::{
    CompareApiRequest, CompareApiResponse, compare_configurations, evaluate_assertions,
};
pub use contract::{ApiEnvelope, ContractPing};
pub use error::{ApiError, ApiErrorCode};
pub use lootloop_core::{
    Assertion, AssertionComparison, AssertionResult, AssertionTarget, ComparisonResult,
};
pub use simulation::{
    ExactItemSummary, ExactOutcomeSummary, ExactSummary, SimulationApiRequest, SimulationResult,
    exact_summary, project_from_value, run_simulation,
};
pub use version::{
    CURRENT_SCHEMA_VERSION, MAX_SUPPORTED_SCHEMA_VERSION, MIN_SUPPORTED_SCHEMA_VERSION,
};
