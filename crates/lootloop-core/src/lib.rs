pub mod error;
pub mod mechanic;
pub mod model;
pub mod rng;
pub mod selection;

#[cfg(test)]
pub(crate) mod test_support;
pub mod validation;

pub use error::{CoreError, Result};
pub use mechanic::{Mechanic, MechanicCapabilities, MechanicRegistry};
pub use rng::SeededRng;
pub use selection::{Grant, RandomSource, attempt, capabilities_for};
pub use validation::{ValidationIssue, ensure_valid, validate_project};
