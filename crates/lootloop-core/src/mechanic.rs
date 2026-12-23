use crate::{CoreError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MechanicCapabilities {
    pub exact_probability: bool,
    pub expected_quantity: bool,
}

pub trait Mechanic {
    fn id(&self) -> &str;
    fn capabilities(&self) -> MechanicCapabilities;
}

#[derive(Default)]
pub struct MechanicRegistry {
    mechanics: Vec<Box<dyn Mechanic>>,
}

impl MechanicRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, mechanic: Box<dyn Mechanic>) -> Result<()> {
        let id = mechanic.id().to_owned();
        if self.mechanics.iter().any(|m| m.id() == id) {
            return Err(CoreError::Validation(format!(
                "duplicate mechanic id: {id}"
            )));
        }
        self.mechanics.push(mechanic);
        Ok(())
    }

    pub fn find(&self, id: &str) -> Result<&dyn Mechanic> {
        self.mechanics
            .iter()
            .map(|m| m.as_ref() as &dyn Mechanic)
            .find(|m| m.id() == id)
            .ok_or_else(|| CoreError::Unsupported(format!("unsupported mechanic: {id}")))
    }

    pub fn ids(&self) -> Vec<&str> {
        self.mechanics.iter().map(|m| m.id()).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.mechanics.is_empty()
    }

    pub fn len(&self) -> usize {
        self.mechanics.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed;

    impl Mechanic for Fixed {
        fn id(&self) -> &str {
            "fixed-test"
        }

        fn capabilities(&self) -> MechanicCapabilities {
            MechanicCapabilities {
                exact_probability: true,
                expected_quantity: false,
            }
        }
    }

    #[test]
    fn find_returns_registered_mechanic() {
        let mut registry = MechanicRegistry::new();
        registry.register(Box::new(Fixed)).unwrap();
        let found = registry.find("fixed-test").unwrap();
        assert!(found.capabilities().exact_probability);
        assert!(!found.capabilities().expected_quantity);
        assert_eq!(registry.ids(), vec!["fixed-test"]);
    }

    #[test]
    fn find_unknown_is_unsupported() {
        let registry = MechanicRegistry::new();
        match registry.find("nope") {
            Err(CoreError::Unsupported(message)) => {
                assert_eq!(message, "unsupported mechanic: nope");
            }
            Ok(_) => panic!("expected unsupported mechanic error"),
            Err(_) => panic!("expected unsupported mechanic error variant"),
        }
    }

    #[test]
    fn duplicate_registration_is_validation_error() {
        let mut registry = MechanicRegistry::new();
        registry.register(Box::new(Fixed)).unwrap();
        let err = registry.register(Box::new(Fixed)).unwrap_err();
        assert_eq!(
            err,
            CoreError::Validation("duplicate mechanic id: fixed-test".to_string())
        );
        assert_eq!(registry.len(), 1);
    }
}
