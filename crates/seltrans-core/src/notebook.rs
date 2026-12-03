//! Local-first personal learning notebook backed by SQLite under
//! `$XDG_DATA_HOME/seltrans/vocabulary.db` (fallback `~/.local/share/seltrans/vocabulary.db`).
//!
//! Only explicit user save actions create records here. Persistence rows stay
//! internal to `SqliteLearningRepository`; callers work strictly with domain
//! types from `crate::domain`.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};

use crate::classifier::trim_selection_punctuation;
use crate::domain::{
    LearningItemId, LearningItemKind, NotebookFilter, SaveDraft, SaveOutcome, SavedContext,
    SavedLearningItem,
};

const SCHEMA_VERSION: i32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotebookError {
    InvalidItem(String),
    Io(String),
    Database(String),
}

impl fmt::Display for NotebookError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidItem(reason) => write!(f, "invalid learning item: {reason}"),
            Self::Io(reason) => write!(f, "notebook storage I/O error: {reason}"),
            Self::Database(reason) => write!(f, "notebook database error: {reason}"),
        }
    }
}

impl std::error::Error for NotebookError {}

/// Storage boundary for the local personal learning notebook.
pub trait LearningRepository: Send + Sync {
    fn save(&self, draft: &SaveDraft) -> Result<SaveOutcome, NotebookError>;

    /// Removes the matching reading context when `source_text` is provided,
    /// deleting the item itself if no other contexts remain (or when
    /// `source_text` is `None`). Returns `true` if anything was removed.
    fn remove_or_unsave_context(
        &self,
        kind: LearningItemKind,
        canonical: &str,
        source_text: Option<&str>,
    ) -> Result<bool, NotebookError>;

    /// Deletes an entire item and returns its pre-deletion snapshot (including
    /// contexts) so the UI can support instant Undo.
    fn delete_item(&self, id: LearningItemId) -> Result<Option<SavedLearningItem>, NotebookError>;

    /// Re-inserts a previously deleted item and all of its saved contexts.
    fn restore_item(&self, item: &SavedLearningItem) -> Result<SavedLearningItem, NotebookError>;

    fn find_by_key(
        &self,
        kind: LearningItemKind,
        canonical: &str,
    ) -> Result<Option<SavedLearningItem>, NotebookError>;

    fn list(&self, filter: &NotebookFilter) -> Result<Vec<SavedLearningItem>, NotebookError>;

    fn count(&self) -> Result<usize, NotebookError>;
}

/// SQLite-backed local repository. Thread-safe via an internal mutex around
/// the SQLite connection so resident UI calls stay simple and serialized.
pub struct SqliteLearningRepository {
    conn: Mutex<Connection>,
}

impl SqliteLearningRepository {
    pub fn open_default() -> Result<Self, NotebookError> {
        let path = default_database_path()?;
        Self::open_at(&path)
    }

    pub fn open_at(path: &Path) -> Result<Self, NotebookError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                NotebookError::Io(format!("cannot create {}: {error}", parent.display()))
            })?;
        }
        let conn = Connection::open(path).map_err(db_err)?;
        configure_and_migrate(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn lock_conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>, NotebookError> {
        self.conn
            .lock()
            .map_err(|_| NotebookError::Database("database lock poisoned".to_owned()))
    }
}

/// Resolves `$XDG_DATA_HOME/seltrans/vocabulary.db`, falling back to
/// `~/.local/share/seltrans/vocabulary.db`.
pub fn default_database_path() -> Result<PathBuf, NotebookError> {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
    {
        return Ok(xdg.join("seltrans").join("vocabulary.db"));
    }
    if let Some(home) = std::env::var_os("HOME").filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("seltrans")
            .join("vocabulary.db"));
    }
    Err(NotebookError::Io(
        "neither XDG_DATA_HOME nor HOME is set".to_owned(),
    ))
}

/// Normalizes a canonical form into a deterministic deduplication key:
/// trims outer whitespace/punctuation, normalizes apostrophes, collapses
/// internal whitespace, and lowercases ASCII.
pub fn normalize_canonical_key(raw: &str) -> String {
    let trimmed = trim_selection_punctuation(raw).replace(['’', '‘'], "'");
    trimmed
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn configure_and_migrate(conn: &Connection) -> Result<(), NotebookError> {
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA journal_mode = WAL;
         PRAGMA busy_timeout = 3000;",
    )
    .map_err(db_err)?;

    let current_version: i32 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(db_err)?;

    if current_version == 0 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS learning_items (
                 id            INTEGER PRIMARY KEY AUTOINCREMENT,
                 kind          TEXT    NOT NULL,
                 canonical     TEXT    NOT NULL,
                 canonical_key TEXT    NOT NULL,
                 surface       TEXT    NOT NULL,
                 ipa           TEXT,
                 meaning       TEXT    NOT NULL,
                 note          TEXT,
                 archived      INTEGER NOT NULL DEFAULT 0,
                 created_at    INTEGER NOT NULL,
                 updated_at    INTEGER NOT NULL,
                 UNIQUE(kind, canonical_key)
             );

             CREATE TABLE IF NOT EXISTS learning_item_contexts (
                 id                 INTEGER PRIMARY KEY AUTOINCREMENT,
                 item_id            INTEGER NOT NULL REFERENCES learning_items(id) ON DELETE CASCADE,
                 surface            TEXT    NOT NULL,
                 contextual_meaning TEXT,
                 source_text        TEXT    NOT NULL,
                 source_translation TEXT,
                 created_at         INTEGER NOT NULL,
                 UNIQUE(item_id, source_text)
             );

             CREATE INDEX IF NOT EXISTS idx_learning_items_updated
                 ON learning_items(archived, updated_at DESC);
             CREATE INDEX IF NOT EXISTS idx_learning_items_kind
                 ON learning_items(archived, kind, updated_at DESC);
             CREATE INDEX IF NOT EXISTS idx_contexts_item
                 ON learning_item_contexts(item_id, created_at DESC);

             PRAGMA user_version = 1;",
        )
        .map_err(db_err)?;
    } else if current_version > SCHEMA_VERSION {
        return Err(NotebookError::Database(format!(
            "unsupported notebook schema version {current_version} (max supported {SCHEMA_VERSION})"
        )));
    }

    Ok(())
}

impl LearningRepository for SqliteLearningRepository {
    fn save(&self, draft: &SaveDraft) -> Result<SaveOutcome, NotebookError> {
        let canonical = draft.canonical.trim();
        let surface = draft.surface.trim();
        let meaning = draft.meaning.trim();
        if canonical.is_empty() {
            return Err(NotebookError::InvalidItem(
                "canonical form must not be empty".to_owned(),
            ));
        }
        if meaning.is_empty() {
            return Err(NotebookError::InvalidItem(
                "meaning must not be empty".to_owned(),
            ));
        }
        let surface = if surface.is_empty() {
            canonical
        } else {
            surface
        };
        let key = normalize_canonical_key(canonical);
        if key.is_empty() {
            return Err(NotebookError::InvalidItem(
                "canonical key is empty after normalization".to_owned(),
            ));
        }

        let ipa = clean_opt(draft.ipa.as_deref());
        let note = clean_opt(draft.note.as_deref());
        let source_text = clean_opt(draft.source_text.as_deref());
        let source_translation = clean_opt(draft.source_translation.as_deref());
        let now = unix_now();

        let mut conn = self.lock_conn()?;
        let tx = conn.transaction().map_err(db_err)?;

        let existing_id: Option<i64> = tx
            .query_row(
                "SELECT id FROM learning_items WHERE kind = ?1 AND canonical_key = ?2",
                params![draft.kind.as_str(), key],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_err)?;

        let outcome = if let Some(item_id) = existing_id {
            // Fill missing metadata without erasing previously captured fields.
            tx.execute(
                "UPDATE learning_items
                    SET archived = 0,
                        ipa = COALESCE(ipa, ?1),
                        note = COALESCE(note, ?2),
                        updated_at = ?3
                  WHERE id = ?4",
                params![ipa, note, now, item_id],
            )
            .map_err(db_err)?;

            let added_context = if let Some(src) = source_text {
                let inserted = tx
                    .execute(
                        "INSERT OR IGNORE INTO learning_item_contexts
                             (item_id, surface, contextual_meaning, source_text, source_translation, created_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![item_id, surface, Some(meaning), src, source_translation, now],
                    )
                    .map_err(db_err)?;
                inserted > 0
            } else {
                false
            };

            let item = load_item_by_id(&tx, item_id)?.ok_or_else(|| {
                NotebookError::Database("saved item disappeared inside transaction".to_owned())
            })?;
            if added_context {
                SaveOutcome::AddedContext(item)
            } else {
                SaveOutcome::AlreadySaved(item)
            }
        } else {
            tx.execute(
                "INSERT INTO learning_items
                     (kind, canonical, canonical_key, surface, ipa, meaning, note, archived, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, ?8)",
                params![
                    draft.kind.as_str(),
                    canonical,
                    key,
                    surface,
                    ipa,
                    meaning,
                    note,
                    now
                ],
            )
            .map_err(db_err)?;
            let item_id = tx.last_insert_rowid();

            if let Some(src) = source_text {
                tx.execute(
                    "INSERT OR IGNORE INTO learning_item_contexts
                         (item_id, surface, contextual_meaning, source_text, source_translation, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![item_id, surface, Some(meaning), src, source_translation, now],
                )
                .map_err(db_err)?;
            }

            let item = load_item_by_id(&tx, item_id)?.ok_or_else(|| {
                NotebookError::Database("newly inserted item could not be loaded".to_owned())
            })?;
            SaveOutcome::Created(item)
        };

        tx.commit().map_err(db_err)?;
        Ok(outcome)
    }

    fn remove_or_unsave_context(
        &self,
        kind: LearningItemKind,
        canonical: &str,
        source_text: Option<&str>,
    ) -> Result<bool, NotebookError> {
        let key = normalize_canonical_key(canonical);
        if key.is_empty() {
            return Ok(false);
        }
        let source_text = clean_opt(source_text);

        let mut conn = self.lock_conn()?;
        let tx = conn.transaction().map_err(db_err)?;

        let Some(item_id) = tx
            .query_row(
                "SELECT id FROM learning_items WHERE kind = ?1 AND canonical_key = ?2",
                params![kind.as_str(), key],
                |row| row.get::<_, i64>(0),
            )
            .optional()
            .map_err(db_err)?
        else {
            return Ok(false);
        };

        let changed = if let Some(src) = source_text {
            let removed_ctx = tx
                .execute(
                    "DELETE FROM learning_item_contexts WHERE item_id = ?1 AND source_text = ?2",
                    params![item_id, src],
                )
                .map_err(db_err)?;
            if removed_ctx == 0 {
                false
            } else {
                let remaining: i64 = tx
                    .query_row(
                        "SELECT COUNT(*) FROM learning_item_contexts WHERE item_id = ?1",
                        params![item_id],
                        |row| row.get(0),
                    )
                    .map_err(db_err)?;
                if remaining == 0 {
                    tx.execute("DELETE FROM learning_items WHERE id = ?1", params![item_id])
                        .map_err(db_err)?;
                }
                true
            }
        } else {
            let deleted = tx
                .execute("DELETE FROM learning_items WHERE id = ?1", params![item_id])
                .map_err(db_err)?;
            deleted > 0
        };

        tx.commit().map_err(db_err)?;
        Ok(changed)
    }

    fn delete_item(&self, id: LearningItemId) -> Result<Option<SavedLearningItem>, NotebookError> {
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction().map_err(db_err)?;
        let snapshot = load_item_by_id(&tx, id.0)?;
        if snapshot.is_some() {
            tx.execute("DELETE FROM learning_items WHERE id = ?1", params![id.0])
                .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)?;
        Ok(snapshot)
    }

    fn restore_item(&self, item: &SavedLearningItem) -> Result<SavedLearningItem, NotebookError> {
        let key = normalize_canonical_key(&item.canonical);
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction().map_err(db_err)?;

        let item_id = if let Some(existing_id) = tx
            .query_row(
                "SELECT id FROM learning_items WHERE kind = ?1 AND canonical_key = ?2",
                params![item.kind.as_str(), key],
                |row| row.get::<_, i64>(0),
            )
            .optional()
            .map_err(db_err)?
        {
            existing_id
        } else {
            tx.execute(
                "INSERT INTO learning_items
                     (kind, canonical, canonical_key, surface, ipa, meaning, note, archived, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, ?9)",
                params![
                    item.kind.as_str(),
                    item.canonical,
                    key,
                    item.surface,
                    item.ipa,
                    item.meaning,
                    item.note,
                    item.created_at,
                    item.updated_at,
                ],
            )
            .map_err(db_err)?;
            tx.last_insert_rowid()
        };

        for ctx in &item.contexts {
            tx.execute(
                "INSERT OR IGNORE INTO learning_item_contexts
                     (item_id, surface, contextual_meaning, source_text, source_translation, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    item_id,
                    ctx.surface,
                    ctx.contextual_meaning,
                    ctx.source_text,
                    ctx.source_translation,
                    ctx.created_at,
                ],
            )
            .map_err(db_err)?;
        }

        let restored = load_item_by_id(&tx, item_id)?.ok_or_else(|| {
            NotebookError::Database("restored item could not be reloaded".to_owned())
        })?;
        tx.commit().map_err(db_err)?;
        Ok(restored)
    }

    fn find_by_key(
        &self,
        kind: LearningItemKind,
        canonical: &str,
    ) -> Result<Option<SavedLearningItem>, NotebookError> {
        let key = normalize_canonical_key(canonical);
        if key.is_empty() {
            return Ok(None);
        }
        let conn = self.lock_conn()?;
        let id: Option<i64> = conn
            .query_row(
                "SELECT id FROM learning_items
                  WHERE archived = 0 AND kind = ?1 AND canonical_key = ?2",
                params![kind.as_str(), key],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_err)?;
        match id {
            Some(id) => load_item_by_id(&conn, id),
            None => Ok(None),
        }
    }

    fn list(&self, filter: &NotebookFilter) -> Result<Vec<SavedLearningItem>, NotebookError> {
        let conn = self.lock_conn()?;
        let kind_str = filter.kind.map(LearningItemKind::as_str);
        let trimmed_query = filter.query.trim().to_owned();

        let mut stmt = conn
            .prepare(
                "SELECT id, kind, canonical, surface, ipa, meaning, note, created_at, updated_at
                   FROM learning_items
                  WHERE archived = 0
                    AND (?1 IS NULL OR kind = ?1)
                  ORDER BY updated_at DESC, id DESC",
            )
            .map_err(db_err)?;

        let mut items: Vec<SavedLearningItem> = stmt
            .query_map(params![kind_str], row_to_item)
            .map_err(db_err)?
            .filter_map(|row| row.ok().flatten())
            .collect();

        if items.is_empty() {
            return Ok(items);
        }

        let mut contexts_by_item = load_all_contexts(&conn)?;
        for item in &mut items {
            if let Some(contexts) = contexts_by_item.remove(&item.id.0) {
                item.contexts = contexts;
            }
        }

        if !trimmed_query.is_empty() {
            let needle = trimmed_query.to_lowercase();
            items.retain(|item| item_matches_query(item, &needle));
        }

        Ok(items)
    }

    fn count(&self) -> Result<usize, NotebookError> {
        let conn = self.lock_conn()?;
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM learning_items WHERE archived = 0",
                [],
                |row| row.get(0),
            )
            .map_err(db_err)?;
        Ok(count.max(0) as usize)
    }
}

fn item_matches_query(item: &SavedLearningItem, needle_lower: &str) -> bool {
    let contains = |text: &str| text.to_lowercase().contains(needle_lower);
    if contains(&item.canonical) || contains(&item.surface) || contains(&item.meaning) {
        return true;
    }
    if item.note.as_deref().is_some_and(contains) {
        return true;
    }
    item.contexts.iter().any(|ctx| {
        contains(&ctx.source_text)
            || ctx.source_translation.as_deref().is_some_and(contains)
            || ctx.contextual_meaning.as_deref().is_some_and(contains)
    })
}

fn load_item_by_id(
    conn: &Connection,
    item_id: i64,
) -> Result<Option<SavedLearningItem>, NotebookError> {
    let item = conn
        .query_row(
            "SELECT id, kind, canonical, surface, ipa, meaning, note, created_at, updated_at
               FROM learning_items
              WHERE id = ?1",
            params![item_id],
            row_to_item,
        )
        .optional()
        .map_err(db_err)?
        .flatten();
    let Some(mut item) = item else {
        return Ok(None);
    };
    item.contexts = load_contexts_for_item(conn, item_id)?;
    Ok(Some(item))
}

fn load_contexts_for_item(
    conn: &Connection,
    item_id: i64,
) -> Result<Vec<SavedContext>, NotebookError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, surface, contextual_meaning, source_text, source_translation, created_at
               FROM learning_item_contexts
              WHERE item_id = ?1
              ORDER BY created_at DESC, id DESC",
        )
        .map_err(db_err)?;
    let contexts = stmt
        .query_map(params![item_id], |row| {
            Ok(SavedContext {
                id: row.get(0)?,
                surface: row.get(1)?,
                contextual_meaning: row.get(2)?,
                source_text: row.get(3)?,
                source_translation: row.get(4)?,
                created_at: row.get(5)?,
            })
        })
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok(contexts)
}

fn load_all_contexts(conn: &Connection) -> Result<HashMap<i64, Vec<SavedContext>>, NotebookError> {
    let mut stmt = conn
        .prepare(
            "SELECT item_id, id, surface, contextual_meaning, source_text, source_translation, created_at
               FROM learning_item_contexts
              ORDER BY created_at DESC, id DESC",
        )
        .map_err(db_err)?;
    let mut map: HashMap<i64, Vec<SavedContext>> = HashMap::new();
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                SavedContext {
                    id: row.get(1)?,
                    surface: row.get(2)?,
                    contextual_meaning: row.get(3)?,
                    source_text: row.get(4)?,
                    source_translation: row.get(5)?,
                    created_at: row.get(6)?,
                },
            ))
        })
        .map_err(db_err)?;
    for row in rows {
        let (item_id, ctx) = row.map_err(db_err)?;
        map.entry(item_id).or_default().push(ctx);
    }
    Ok(map)
}

fn row_to_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<SavedLearningItem>> {
    let kind_raw: String = row.get(1)?;
    let Some(kind) = LearningItemKind::parse(&kind_raw) else {
        return Ok(None);
    };
    Ok(Some(SavedLearningItem {
        id: LearningItemId(row.get(0)?),
        kind,
        canonical: row.get(2)?,
        surface: row.get(3)?,
        ipa: row.get(4)?,
        meaning: row.get(5)?,
        note: row.get(6)?,
        contexts: Vec::new(),
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    }))
}

fn clean_opt(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn db_err(error: rusqlite::Error) -> NotebookError {
    NotebookError::Database(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_repo() -> (tempfile::TempDir, SqliteLearningRepository) {
        let dir = tempfile::tempdir().unwrap();
        let repo = SqliteLearningRepository::open_at(&dir.path().join("vocabulary.db")).unwrap();
        (dir, repo)
    }

    fn word_draft(word: &str, meaning: &str, source: Option<&str>) -> SaveDraft {
        SaveDraft {
            kind: LearningItemKind::Word,
            canonical: word.to_owned(),
            surface: word.to_owned(),
            ipa: Some("/əkˈnɑlɪdʒ/".to_owned()),
            meaning: meaning.to_owned(),
            note: Some("技术语境含义".to_owned()),
            source_text: source.map(str::to_owned),
            source_translation: source.map(|_| "处理器响应中断。".to_owned()),
        }
    }

    #[test]
    fn saves_deduplicates_and_retains_multiple_reading_contexts() {
        let (_dir, repo) = temp_repo();

        let first = repo
            .save(&word_draft(
                "acknowledge",
                "响应、确认",
                Some("The processor acknowledges the interrupt."),
            ))
            .unwrap();
        assert!(matches!(first, SaveOutcome::Created(_)));
        assert_eq!(repo.count().unwrap(), 1);

        // Same canonical item and exact same passage -> no duplicate item or context.
        let dup = repo
            .save(&word_draft(
                "Acknowledge",
                "响应、确认",
                Some("The processor acknowledges the interrupt."),
            ))
            .unwrap();
        assert!(matches!(dup, SaveOutcome::AlreadySaved(_)));
        assert_eq!(repo.count().unwrap(), 1);

        // Same canonical item in a second passage -> appends a second context.
        let enriched = repo
            .save(&SaveDraft {
                kind: LearningItemKind::Word,
                canonical: "acknowledge".to_owned(),
                surface: "acknowledged".to_owned(),
                ipa: None,
                meaning: "承认".to_owned(),
                note: None,
                source_text: Some("She acknowledged the mistake.".to_owned()),
                source_translation: Some("她承认了这个错误。".to_owned()),
            })
            .unwrap();
        let SaveOutcome::AddedContext(item) = enriched else {
            panic!("expected AddedContext, got {enriched:?}");
        };
        assert_eq!(repo.count().unwrap(), 1);
        assert_eq!(item.contexts.len(), 2);
        assert_eq!(item.ipa.as_deref(), Some("/əkˈnɑlɪdʒ/"));
    }

    #[test]
    fn unsaving_context_keeps_item_while_other_contexts_exist() {
        let (_dir, repo) = temp_repo();
        repo.save(&word_draft("acknowledge", "响应", Some("Sentence A.")))
            .unwrap();
        repo.save(&word_draft("acknowledge", "承认", Some("Sentence B.")))
            .unwrap();

        assert!(
            repo.remove_or_unsave_context(
                LearningItemKind::Word,
                "acknowledge",
                Some("Sentence A.")
            )
            .unwrap()
        );
        let remaining = repo
            .find_by_key(LearningItemKind::Word, "acknowledge")
            .unwrap()
            .expect("item should survive while Sentence B remains");
        assert_eq!(remaining.contexts.len(), 1);
        assert_eq!(remaining.contexts[0].source_text, "Sentence B.");

        // Removing the last context deletes the item itself.
        assert!(
            repo.remove_or_unsave_context(
                LearningItemKind::Word,
                "acknowledge",
                Some("Sentence B.")
            )
            .unwrap()
        );
        assert_eq!(repo.count().unwrap(), 0);
    }

    #[test]
    fn supports_all_learning_kinds_search_and_undo_restore() {
        let (_dir, repo) = temp_repo();

        repo.save(&word_draft(
            "latency",
            "延迟",
            Some("Warm invocation latency matters."),
        ))
        .unwrap();
        let SaveOutcome::Created(pattern) = repo
            .save(&SaveDraft {
                kind: LearningItemKind::SentencePattern,
                canonical: "not so much A as B".to_owned(),
                surface: "not so much A as B".to_owned(),
                ipa: None,
                meaning: "与其说是 A，不如说是 B".to_owned(),
                note: Some("不能逐字直译的对比句型".to_owned()),
                source_text: Some(
                    "This is not so much a performance problem as a correctness problem."
                        .to_owned(),
                ),
                source_translation: Some("这与其说是性能问题，不如说是正确性问题。".to_owned()),
            })
            .unwrap()
        else {
            panic!("expected Created");
        };

        // Filter by kind.
        let patterns = repo
            .list(&NotebookFilter {
                kind: Some(LearningItemKind::SentencePattern),
                query: String::new(),
            })
            .unwrap();
        assert_eq!(patterns.len(), 1);
        assert_eq!(patterns[0].canonical, "not so much A as B");

        // Search across Chinese meaning and original English source sentence.
        let by_meaning = repo
            .list(&NotebookFilter {
                kind: None,
                query: "与其说是".to_owned(),
            })
            .unwrap();
        assert_eq!(by_meaning.len(), 1);

        let by_source = repo
            .list(&NotebookFilter {
                kind: None,
                query: "invocation".to_owned(),
            })
            .unwrap();
        assert_eq!(by_source.len(), 1);
        assert_eq!(by_source[0].canonical, "latency");

        // Delete & Undo restore round-trip.
        let deleted = repo.delete_item(pattern.id).unwrap().unwrap();
        assert_eq!(repo.count().unwrap(), 1);
        let restored = repo.restore_item(&deleted).unwrap();
        assert_eq!(repo.count().unwrap(), 2);
        assert_eq!(restored.contexts.len(), 1);
        assert_eq!(restored.canonical, "not so much A as B");
    }

    #[test]
    fn normalizes_canonical_keys_consistently() {
        assert_eq!(
            normalize_canonical_key("  “Don’t   give   up!” "),
            "don't give up"
        );
    }
}
