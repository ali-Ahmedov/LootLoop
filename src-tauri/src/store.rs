use lootloop_core::ensure_valid;
use lootloop_core::model::Project;
use rusqlite::{Connection, params};
use serde::Serialize;
use std::fmt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const SCHEMA_VERSION: i64 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectSummary {
    pub id: String,
    pub name: String,
    pub updated_at: i64,
}

#[derive(Debug)]
pub enum StoreError {
    Db(String),
    Validation(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Db(message) => write!(f, "database error: {message}"),
            StoreError::Validation(message) => write!(f, "validation error: {message}"),
        }
    }
}

impl std::error::Error for StoreError {}

pub type StoreResult<T> = Result<T, StoreError>;

fn db_err(error: rusqlite::Error) -> StoreError {
    StoreError::Db(error.to_string())
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub struct Store {
    connection: Connection,
}

impl Store {
    pub fn open(path: &Path) -> StoreResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| StoreError::Db(format!("cannot create data directory: {e}")))?;
        }
        let connection = Connection::open(path).map_err(db_err)?;
        let store = Self { connection };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&self) -> StoreResult<()> {
        let version: i64 = self
            .connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(db_err)?;
        if version > SCHEMA_VERSION {
            return Err(StoreError::Db(format!(
                "unsupported database schema version: {version}"
            )));
        }
        if version == 0 {
            self.connection
                .execute_batch(
                    "CREATE TABLE IF NOT EXISTS projects (
                        id TEXT PRIMARY KEY,
                        name TEXT NOT NULL,
                        payload TEXT NOT NULL,
                        updated_at INTEGER NOT NULL
                    );",
                )
                .map_err(db_err)?;
            self.connection
                .pragma_update(None, "user_version", SCHEMA_VERSION)
                .map_err(db_err)?;
        }
        Ok(())
    }

    pub fn save(&self, project: &Project) -> StoreResult<()> {
        ensure_valid(project).map_err(|e| StoreError::Validation(e.to_string()))?;
        let payload =
            serde_json::to_string(project).map_err(|e| StoreError::Db(e.to_string()))?;
        self.connection
            .execute(
                "INSERT INTO projects (id, name, payload, updated_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(id) DO UPDATE SET
                    name = excluded.name,
                    payload = excluded.payload,
                    updated_at = excluded.updated_at",
                params![project.id, project.name, payload, now_millis()],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn list(&self) -> StoreResult<Vec<ProjectSummary>> {
        let mut statement = self
            .connection
            .prepare("SELECT id, name, updated_at FROM projects ORDER BY updated_at DESC, id ASC")
            .map_err(db_err)?;
        let rows = statement
            .query_map([], |row| {
                Ok(ProjectSummary {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    updated_at: row.get(2)?,
                })
            })
            .map_err(db_err)?;
        let mut summaries = Vec::new();
        for row in rows {
            summaries.push(row.map_err(db_err)?);
        }
        Ok(summaries)
    }

    pub fn load(&self, id: &str) -> StoreResult<Option<Project>> {
        let payload: Option<String> = self
            .connection
            .query_row("SELECT payload FROM projects WHERE id = ?1", params![id], |row| {
                row.get(0)
            })
            .optional()
            .map_err(db_err)?;
        match payload {
            None => Ok(None),
            Some(text) => serde_json::from_str(&text).map(Some).map_err(|e| {
                StoreError::Db(format!("corrupt stored project {id}: {e}"))
            }),
        }
    }

    pub fn delete(&self, id: &str) -> StoreResult<bool> {
        let changed = self
            .connection
            .execute("DELETE FROM projects WHERE id = ?1", params![id])
            .map_err(db_err)?;
        Ok(changed > 0)
    }
}

trait Optional<T> {
    fn optional(self) -> Result<Option<T>, rusqlite::Error>;
}

impl<T> Optional<T> for Result<T, rusqlite::Error> {
    fn optional(self) -> Result<Option<T>, rusqlite::Error> {
        match self {
            Ok(value) => Ok(Some(value)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lootloop_core::model::{Item, QuantityRange, RewardTable, SelectionConfig};

    fn sample_project() -> Project {
        Project {
            id: "demo".to_string(),
            name: "Demo".to_string(),
            items: vec![Item {
                id: "sword".to_string(),
                name: "Sword".to_string(),
                category_id: None,
            }],
            categories: vec![],
            variables: vec![],
            reward_sources: vec![],
            reward_tables: vec![RewardTable {
                id: "t".to_string(),
                name: "Table".to_string(),
                selection: SelectionConfig::WeightedSingle,
                outcomes: vec![lootloop_core::model::Outcome {
                    id: "o1".to_string(),
                    item_id: "sword".to_string(),
                    weight: 1.0,
                    probability: None,
                    quantity: QuantityRange { min: 1, max: 1 },
                    enabled: true,
                }],
            }],
        }
    }

    fn temp_store(test_name: &str) -> (Store, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "lootloop-store-test-{}-{test_name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("test.db");
        (Store::open(&path).unwrap(), path)
    }

    #[test]
    fn open_creates_schema_version_one() {
        let (store, path) = temp_store("schema");
        let version: i64 = store
            .connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn save_load_list_delete_round_trip() {
        let (store, path) = temp_store("roundtrip");
        let project = sample_project();
        store.save(&project).unwrap();
        assert_eq!(store.load("demo").unwrap(), Some(project));
        let listed = store.list().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "demo");
        assert_eq!(listed[0].name, "Demo");
        assert!(store.delete("demo").unwrap());
        assert_eq!(store.load("demo").unwrap(), None);
        assert!(!store.delete("demo").unwrap());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn save_rejects_invalid_project() {
        let (store, path) = temp_store("invalid");
        let mut project = sample_project();
        project.reward_tables[0].outcomes[0].item_id = "dangling".to_string();
        let err = store.save(&project).unwrap_err();
        assert!(matches!(err, StoreError::Validation(_)));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn corrupt_payload_is_reported() {
        let (store, path) = temp_store("corrupt");
        store.save(&sample_project()).unwrap();
        store
            .connection
            .execute(
                "UPDATE projects SET payload = 'not json' WHERE id = 'demo'",
                [],
            )
            .unwrap();
        let err = store.load("demo").unwrap_err();
        assert!(err.to_string().contains("corrupt stored project demo"));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
