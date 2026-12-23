pub mod error;
pub mod mechanic;
pub mod model;
pub mod selection;

pub use error::{CoreError, Result};
pub use mechanic::{Mechanic, MechanicCapabilities, MechanicRegistry};
pub use selection::{Grant, RandomSource, attempt, capabilities_for};
