//! The SQLite store: transformation history, concepts, totals, exercises and
//! attempts. Every learning record carries its language (AT-015).

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use eb_domain::{
    Assessment, ConceptStats, Decision, Exercise, FindingCategory, LanguageTag, LanguageTotals,
    Timestamp, TransformOutcome,
};
use rusqlite::{Connection, ErrorCode, OptionalExtension, Row, params};
use serde_json::{Value, json};

use crate::error::StorageError;
use crate::paths::{create_private, ensure_private_dir, make_private};
use crate::profile::{PROFILE_FILE, load_profile};

/// The database file in the data directory.
pub const DB_FILE: &str = "buddy.sqlite3";

/// The schema version this build writes (`PRAGMA user_version`).
pub const SCHEMA_VERSION: u32 = 1;

const SQLITE_HEADER: &[u8; 16] = b"SQLite format 3\0";

/// Everything that may sit next to the database and belongs to us.
const OUR_FILES: [&str; 6] = [
    DB_FILE,
    "buddy.sqlite3-wal",
    "buddy.sqlite3-shm",
    "buddy.sqlite3-journal",
    PROFILE_FILE,
    "profile.json.tmp",
];

const SCHEMA_V1: &str = "
CREATE TABLE transforms (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at INTEGER NOT NULL,
    language_written TEXT,
    target TEXT NOT NULL,
    decision TEXT NOT NULL,
    provider_kind TEXT,
    words INTEGER NOT NULL,
    outcome_json TEXT NOT NULL
);
CREATE INDEX transforms_at ON transforms(at);
CREATE TABLE concepts (
    language TEXT NOT NULL,
    concept TEXT NOT NULL,
    category TEXT NOT NULL,
    count INTEGER NOT NULL,
    first_seen INTEGER NOT NULL,
    last_seen INTEGER NOT NULL,
    box_level INTEGER NOT NULL,
    due_at INTEGER NOT NULL,
    last_original TEXT NOT NULL,
    last_corrected TEXT NOT NULL,
    explanation TEXT NOT NULL,
    PRIMARY KEY (language, concept)
);
CREATE TABLE totals (
    language TEXT PRIMARY KEY,
    json TEXT NOT NULL
);
CREATE TABLE exercises (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    language TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    json TEXT NOT NULL
);
CREATE INDEX exercises_language ON exercises(language);
CREATE TABLE attempts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    exercise_id INTEGER NOT NULL REFERENCES exercises(id) ON DELETE CASCADE,
    at INTEGER NOT NULL,
    answer TEXT,
    assessment_json TEXT NOT NULL
);
CREATE INDEX attempts_exercise ON attempts(exercise_id);
CREATE INDEX attempts_at ON attempts(at);
";

/// The local store. One connection; not shared between threads.
pub struct Store {
    conn: Connection,
    /// The data directory, when opened from one (not in memory).
    dir: Option<PathBuf>,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store").field("dir", &self.dir).finish()
    }
}

impl Store {
    /// Opens (creating if needed) `buddy.sqlite3` in `dir`.
    ///
    /// The directory is made 0700 and the file 0600. A file that is not an
    /// SQLite database is reported as [`StorageError::Corrupt`] and never
    /// deleted or overwritten.
    pub fn open(dir: &Path) -> Result<Store, StorageError> {
        ensure_private_dir(dir)?;
        let path = dir.join(DB_FILE);
        check_header(&path)?;
        if path.exists() {
            make_private(&path)?;
            for side in ["buddy.sqlite3-wal", "buddy.sqlite3-shm"] {
                // SQLite removes these when another process closes the last
                // connection, so one may vanish between the check and chmod.
                match make_private(&dir.join(side)) {
                    Err(StorageError::Io(e)) if e.kind() == ErrorKind::NotFound => {}
                    other => other?,
                }
            }
        } else {
            // Create it 0600 ourselves; SQLite gives -wal/-shm the same mode.
            drop(create_private(&path)?);
        }
        let conn = Connection::open(&path).map_err(corrupt_db)?;
        // Several sessions may write at once. 5 s covers a writer delayed by a
        // busy machine (2 s was exceeded under 12 concurrent processes on a
        // managed Mac); the mod's own process timeout is 15 s.
        conn.busy_timeout(Duration::from_millis(5_000))?;
        let mode: String = conn
            .query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))
            .map_err(corrupt_db)?;
        debug_assert_eq!(mode.to_ascii_lowercase(), "wal");
        let store = Store {
            conn,
            dir: Some(dir.to_path_buf()),
        };
        store.configure()?;
        Ok(store)
    }

    /// An in-memory store, for tests and for running with storage disabled.
    pub fn open_in_memory() -> Result<Store, StorageError> {
        let store = Store {
            conn: Connection::open_in_memory()?,
            dir: None,
        };
        store.configure()?;
        Ok(store)
    }

    fn configure(&self) -> Result<(), StorageError> {
        self.conn
            .pragma_update(None, "foreign_keys", "ON")
            .map_err(corrupt_db)?;
        // Deleted and purged rows are overwritten with zeros, not left behind.
        self.conn
            .pragma_update(None, "secure_delete", "ON")
            .map_err(corrupt_db)?;
        self.migrate()
    }

    fn migrate(&self) -> Result<(), StorageError> {
        let version = self.schema_version()?;
        if version > SCHEMA_VERSION {
            return Err(StorageError::NewerSchema {
                found: version,
                supported: SCHEMA_VERSION,
            });
        }
        if version < 1 {
            self.conn
                .execute_batch(&format!(
                    "BEGIN;\n{SCHEMA_V1}\nPRAGMA user_version = 1;\nCOMMIT;"
                ))
                .map_err(corrupt_db)?;
        }
        Ok(())
    }

    /// Runs `f` inside one `BEGIN IMMEDIATE` transaction: committed when `f`
    /// succeeds, rolled back when it fails. IMMEDIATE takes the write lock at
    /// the start, so concurrent writers wait (busy timeout) instead of failing
    /// when a read has to upgrade to a write.
    pub fn in_write_transaction<T, E: From<StorageError>>(
        &self,
        f: impl FnOnce(&Store) -> Result<T, E>,
    ) -> Result<T, E> {
        self.conn
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(StorageError::from)?;
        let result = f(self).and_then(|value| {
            self.conn
                .execute_batch("COMMIT")
                .map_err(StorageError::from)?;
            Ok(value)
        });
        if result.is_err() && !self.conn.is_autocommit() {
            let _ = self.conn.execute_batch("ROLLBACK");
        }
        result
    }

    /// The schema version recorded in the database.
    pub fn schema_version(&self) -> Result<u32, StorageError> {
        let v: i64 = self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .map_err(corrupt_db)?;
        Ok(u32::try_from(v).unwrap_or(u32::MAX))
    }

    /// Stores one transformation and returns its id.
    ///
    /// With `store_text` false (ADR-0002 §3, privacy setting) the original,
    /// submitted and proposed texts, the diff and each finding's original,
    /// corrected and example fragments are removed before anything is
    /// written. Categories, concepts, severities and explanations are kept,
    /// as are the word count and the decision.
    pub fn record_transform(
        &self,
        outcome: &TransformOutcome,
        at: Timestamp,
        store_text: bool,
    ) -> Result<i64, StorageError> {
        let words = count_words(&outcome.original);
        let mut stored = outcome.clone();
        stored.record_id = None;
        if !store_text {
            strip_text(&mut stored);
        }
        let json = serde_json::to_string(&stored)
            .map_err(|e| StorageError::encode("transform outcome", &e))?;
        let provider_kind = stored
            .provider
            .as_ref()
            .and_then(|p| serde_json::to_value(p.kind).ok())
            .and_then(|v| v.as_str().map(str::to_owned));
        self.conn.execute(
            "INSERT INTO transforms
                (at, language_written, target, decision, provider_kind, words, outcome_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                at,
                stored.detection.language.as_ref().map(ToString::to_string),
                stored.target.to_string(),
                decision_kind(&stored.decision),
                provider_kind,
                to_i64(words),
                json,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// The most recent transformation, with `record_id` set.
    pub fn last_transform(&self) -> Result<Option<TransformOutcome>, StorageError> {
        let row: Option<(i64, String)> = self
            .conn
            .query_row(
                "SELECT id, outcome_json FROM transforms ORDER BY id DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        row.map(|(id, json)| {
            let mut outcome: TransformOutcome = serde_json::from_str(&json)
                .map_err(|e| StorageError::corrupt_json("transform record", &e))?;
            outcome.record_id = Some(id);
            Ok(outcome)
        })
        .transpose()
    }

    /// The most recent transformations, newest first, at most `limit`.
    pub fn recent_transforms(&self, limit: usize) -> Result<Vec<TransformOutcome>, StorageError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, outcome_json FROM transforms ORDER BY id DESC LIMIT ?1")?;
        let rows = stmt.query_map([to_i64(limit as u64)], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?;
        rows.map(|row| {
            let (id, json) = row?;
            let mut outcome: TransformOutcome = serde_json::from_str(&json)
                .map_err(|e| StorageError::corrupt_json("transform record", &e))?;
            outcome.record_id = Some(id);
            Ok(outcome)
        })
        .collect()
    }

    /// Inserts or replaces a concept, keyed by (language, concept).
    pub fn upsert_concept(&self, stats: &ConceptStats) -> Result<(), StorageError> {
        self.conn.execute(
            "INSERT INTO concepts (language, concept, category, count, first_seen, last_seen,
                box_level, due_at, last_original, last_corrected, explanation)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT (language, concept) DO UPDATE SET
                category = excluded.category, count = excluded.count,
                first_seen = excluded.first_seen, last_seen = excluded.last_seen,
                box_level = excluded.box_level, due_at = excluded.due_at,
                last_original = excluded.last_original,
                last_corrected = excluded.last_corrected,
                explanation = excluded.explanation",
            params![
                stats.language.to_string(),
                stats.concept,
                stats.category.as_str(),
                stats.count,
                stats.first_seen,
                stats.last_seen,
                stats.box_level,
                stats.due_at,
                stats.last_original,
                stats.last_corrected,
                stats.explanation,
            ],
        )?;
        Ok(())
    }

    /// Every concept of `language`, by concept key.
    pub fn concepts(&self, language: &LanguageTag) -> Result<Vec<ConceptStats>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT language, concept, category, count, first_seen, last_seen, box_level,
                    due_at, last_original, last_corrected, explanation
             FROM concepts WHERE language = ?1 ORDER BY concept",
        )?;
        let rows = stmt.query_map([language.to_string()], raw_concept)?;
        rows.map(|r| r?.decode()).collect()
    }

    /// Languages with learning data: concepts, totals or exercises. Sorted.
    pub fn languages(&self) -> Result<Vec<LanguageTag>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT language FROM concepts UNION SELECT language FROM totals
             UNION SELECT language FROM exercises",
        )?;
        let raw: Vec<String> = stmt
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let mut tags = raw
            .iter()
            .map(|s| parse_tag(s))
            .collect::<Result<Vec<_>, _>>()?;
        tags.sort();
        tags.dedup();
        Ok(tags)
    }

    /// Totals for `language`; empty totals when none are stored.
    pub fn totals(&self, language: &LanguageTag) -> Result<LanguageTotals, StorageError> {
        let json: Option<String> = self
            .conn
            .query_row(
                "SELECT json FROM totals WHERE language = ?1",
                [language.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        match json {
            None => Ok(LanguageTotals::default()),
            Some(j) => serde_json::from_str(&j)
                .map_err(|e| StorageError::corrupt_json(format!("totals for {language}"), &e)),
        }
    }

    pub fn save_totals(
        &self,
        language: &LanguageTag,
        totals: &LanguageTotals,
    ) -> Result<(), StorageError> {
        let json = serde_json::to_string(totals).map_err(|e| StorageError::encode("totals", &e))?;
        self.conn.execute(
            "INSERT INTO totals (language, json) VALUES (?1, ?2)
             ON CONFLICT (language) DO UPDATE SET json = excluded.json",
            params![language.to_string(), json],
        )?;
        Ok(())
    }

    /// Saves an exercise as a new record and returns its id. Any `id` already
    /// on the exercise is ignored.
    pub fn save_exercise(&self, exercise: &Exercise) -> Result<i64, StorageError> {
        let stored = Exercise {
            id: 0,
            ..exercise.clone()
        };
        let json =
            serde_json::to_string(&stored).map_err(|e| StorageError::encode("exercise", &e))?;
        self.conn.execute(
            "INSERT INTO exercises (language, created_at, json) VALUES (?1, ?2, ?3)",
            params![exercise.language.to_string(), exercise.created_at, json],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn exercise(&self, id: i64) -> Result<Option<Exercise>, StorageError> {
        let json: Option<String> = self
            .conn
            .query_row("SELECT json FROM exercises WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?;
        json.map(|j| decode_exercise(id, &j)).transpose()
    }

    /// Records an answer and its assessment; the exercise must exist.
    pub fn save_attempt(
        &self,
        exercise_id: i64,
        answer: Option<&str>,
        assessment: &Assessment,
        at: Timestamp,
    ) -> Result<i64, StorageError> {
        let stored = Assessment {
            exercise_id,
            ..assessment.clone()
        };
        let json =
            serde_json::to_string(&stored).map_err(|e| StorageError::encode("assessment", &e))?;
        self.conn.execute(
            "INSERT INTO attempts (exercise_id, at, answer, assessment_json)
             VALUES (?1, ?2, ?3, ?4)",
            params![exercise_id, at, answer, json],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Every attempt at an exercise of `language`, oldest first.
    pub fn attempts(
        &self,
        language: &LanguageTag,
    ) -> Result<Vec<(Exercise, Assessment)>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT e.id, e.json, a.assessment_json FROM attempts a
             JOIN exercises e ON e.id = a.exercise_id
             WHERE e.language = ?1 ORDER BY a.at, a.id",
        )?;
        let rows = stmt.query_map([language.to_string()], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        rows.map(|r| {
            let (id, ex, assessment) = r?;
            Ok((
                decode_exercise(id, &ex)?,
                decode_assessment(id, &assessment)?,
            ))
        })
        .collect()
    }

    /// Applies retention: deletes transformations and attempts from before
    /// `ts`, then exercises from before `ts` with no attempts left (their
    /// material is the user's own text). Concepts keep their counts, but those
    /// last seen before `ts` lose their example texts. Returns the number of
    /// rows deleted.
    pub fn purge_older_than(&mut self, ts: Timestamp) -> Result<usize, StorageError> {
        // IMMEDIATE takes the write lock up front, so a busy database is waited
        // for (busy_timeout). A deferred transaction that has to upgrade from
        // reading to writing gets SQLITE_BUSY at once under concurrent writers
        // (seen with 12 ebuddy processes on one data directory).
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut deleted = tx.execute("DELETE FROM transforms WHERE at < ?1", [ts])?;
        deleted += tx.execute("DELETE FROM attempts WHERE at < ?1", [ts])?;
        deleted += tx.execute(
            "DELETE FROM exercises WHERE created_at < ?1
               AND NOT EXISTS (SELECT 1 FROM attempts a WHERE a.exercise_id = exercises.id)",
            [ts],
        )?;
        tx.execute(
            "UPDATE concepts SET last_original = '', last_corrected = '' WHERE last_seen < ?1",
            [ts],
        )?;
        tx.commit()?;
        if self.dir.is_some() {
            // Fold the WAL back in so purged pages do not linger in it.
            self.conn
                .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        }
        Ok(deleted)
    }

    /// Everything stored, as JSON, grouped per language:
    ///
    /// ```text
    /// { "schema_version": 1, "profile": Profile | null,
    ///   "languages": { "<tag>": { "totals", "concepts", "exercises": [{ "exercise", "attempts" }],
    ///                             "transforms" } } }
    /// ```
    ///
    /// Transformations are grouped under their writing target.
    pub fn export_all(&self) -> Result<Value, StorageError> {
        let mut languages: BTreeMap<String, LanguageExport> = BTreeMap::new();
        for tag in self.languages()? {
            let lang = tag.to_string();
            let totals = self.totals(&tag)?;
            lang_entry(&mut languages, &lang).insert("totals".into(), to_json(&totals)?);
            let concepts = to_json(&self.concepts(&tag)?)?;
            lang_entry(&mut languages, &lang).insert("concepts".into(), concepts);
        }

        let mut stmt = self
            .conn
            .prepare("SELECT id, language, json FROM exercises ORDER BY id")?;
        let exercises: Vec<(i64, String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        let mut attempts_stmt = self.conn.prepare(
            "SELECT id, at, answer, assessment_json FROM attempts
             WHERE exercise_id = ?1 ORDER BY at, id",
        )?;
        for (id, lang, json) in exercises {
            let exercise = decode_exercise(id, &json)?;
            let attempts = attempts_stmt
                .query_map([id], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, String>(3)?,
                    ))
                })?
                .map(|r| {
                    let (attempt_id, at, answer, assessment) = r?;
                    Ok(json!({
                        "id": attempt_id,
                        "at": at,
                        "answer": answer,
                        "assessment": to_json(&decode_assessment(id, &assessment)?)?,
                    }))
                })
                .collect::<Result<Vec<Value>, StorageError>>()?;
            push(
                lang_entry(&mut languages, &lang),
                "exercises",
                json!({ "exercise": to_json(&exercise)?, "attempts": attempts }),
            );
        }

        let mut stmt = self.conn.prepare(
            "SELECT id, at, language_written, target, decision, provider_kind, words, outcome_json
             FROM transforms ORDER BY id",
        )?;
        let transforms = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, String>(7)?,
            ))
        })?;
        for row in transforms {
            let (id, at, written, target, decision, provider_kind, words, outcome) = row?;
            let outcome: Value = serde_json::from_str(&outcome)
                .map_err(|e| StorageError::corrupt_json("transform record", &e))?;
            push(
                lang_entry(&mut languages, &target),
                "transforms",
                json!({
                    "id": id, "at": at, "language_written": written, "decision": decision,
                    "provider_kind": provider_kind, "words": words, "outcome": outcome,
                }),
            );
        }

        let profile = match &self.dir {
            Some(dir) => to_json(&load_profile(dir)?)?,
            None => Value::Null,
        };
        Ok(json!({
            "schema_version": self.schema_version()?,
            "profile": profile,
            "languages": languages,
        }))
    }

    /// Closes the store and deletes everything of ours in `dir`; see
    /// [`delete_all`].
    pub fn delete_all(self, dir: &Path) -> Result<(), StorageError> {
        self.conn.close().map_err(|(_, e)| StorageError::from(e))?;
        delete_all(dir)
    }
}

/// Deletes the database (with its WAL, shared-memory and journal files) and
/// the profile from `dir`, then the directory itself if nothing else is left
/// in it. Any open [`Store`] on `dir` must be closed first; prefer
/// [`Store::delete_all`]. Files that are not ours are never touched.
pub fn delete_all(dir: &Path) -> Result<(), StorageError> {
    let leftovers = leftover_profile_temps(dir)?;
    for path in OUR_FILES.iter().map(|name| dir.join(name)).chain(leftovers) {
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    match fs::remove_dir(dir) {
        Ok(()) => Ok(()),
        // Not empty (someone else's files) or already gone: fine either way.
        Err(_) if !dir.exists() || fs::read_dir(dir)?.next().is_some() => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Temporary profile files a process left behind when it died mid-write
/// (`profile.json.<pid>.<n>.tmp`, see `paths::write_private_atomic`).
fn leftover_profile_temps(dir: &Path) -> Result<Vec<std::path::PathBuf>, StorageError> {
    let prefix = format!("{PROFILE_FILE}.");
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.into()),
    };
    let mut found = vec![];
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(&prefix) && name.ends_with(crate::paths::TMP_SUFFIX) {
            found.push(entry.path());
        }
    }
    Ok(found)
}

type LanguageExport = serde_json::Map<String, Value>;

fn lang_entry<'a>(
    languages: &'a mut BTreeMap<String, LanguageExport>,
    lang: &str,
) -> &'a mut LanguageExport {
    languages.entry(lang.to_owned()).or_insert_with(|| {
        let mut m = serde_json::Map::new();
        m.insert("totals".into(), Value::Null);
        for k in ["concepts", "exercises", "transforms"] {
            m.insert(k.into(), Value::Array(vec![]));
        }
        m
    })
}

fn to_json<T: serde::Serialize>(value: &T) -> Result<Value, StorageError> {
    serde_json::to_value(value).map_err(|e| StorageError::encode("export", &e))
}

fn push(map: &mut serde_json::Map<String, Value>, key: &str, value: Value) {
    if let Some(Value::Array(items)) = map.get_mut(key) {
        items.push(value);
    }
}

/// Rejects a non-empty file that does not start with the SQLite header.
fn check_header(path: &Path) -> Result<(), StorageError> {
    let mut file = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let mut header = Vec::with_capacity(16);
    file.by_ref().take(16).read_to_end(&mut header)?;
    if header.is_empty() || header.as_slice() == SQLITE_HEADER {
        Ok(())
    } else {
        Err(not_a_database())
    }
}

fn not_a_database() -> StorageError {
    StorageError::Corrupt {
        what: DB_FILE.to_owned(),
        detail: "the file is not a valid English Buddy database, so its contents cannot be \
                 read or exported. Nothing was changed. Move it aside (for example rename it to \
                 buddy.sqlite3.broken) and a fresh database will be created."
            .to_owned(),
    }
}

/// Maps "not a database" and "corrupt" SQLite errors to `Corrupt`.
fn corrupt_db(e: rusqlite::Error) -> StorageError {
    match e.sqlite_error_code() {
        Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt) => not_a_database(),
        _ => e.into(),
    }
}

fn decision_kind(d: &Decision) -> &'static str {
    match d {
        Decision::Rewritten => "rewritten",
        Decision::Unchanged => "unchanged",
        Decision::OriginalKept { .. } => "original_kept",
        Decision::Skipped { .. } => "skipped",
    }
}

/// Removes every fragment of user text from an outcome.
fn strip_text(outcome: &mut TransformOutcome) {
    outcome.original.clear();
    outcome.submit.clear();
    outcome.proposed = None;
    outcome.diff.clear();
    for f in &mut outcome.findings {
        f.original.clear();
        f.corrected.clear();
        f.example = None;
    }
}

/// Rough word count: whitespace-separated tokens, with each character of
/// scripts written without spaces (Japanese, Chinese, Thai) counted as one.
fn count_words(text: &str) -> u64 {
    let unspaced = |c: char| {
        matches!(c,
            '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}'
            | '\u{F900}'..='\u{FAFF}' | '\u{0E00}'..='\u{0E7F}')
    };
    text.split_whitespace()
        .map(|w| {
            let n = w.chars().filter(|c| unspaced(*c)).count() as u64;
            let spaced = w.chars().any(|c| !unspaced(c) && c.is_alphanumeric());
            n + u64::from(spaced)
        })
        .sum()
}

fn to_i64(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn parse_tag(s: &str) -> Result<LanguageTag, StorageError> {
    LanguageTag::parse(s).map_err(|e| StorageError::Corrupt {
        what: "language column".to_owned(),
        detail: e.to_string(),
    })
}

fn decode_exercise(id: i64, json: &str) -> Result<Exercise, StorageError> {
    let mut exercise: Exercise = serde_json::from_str(json)
        .map_err(|e| StorageError::corrupt_json(format!("exercise {id}"), &e))?;
    exercise.id = id;
    Ok(exercise)
}

fn decode_assessment(exercise_id: i64, json: &str) -> Result<Assessment, StorageError> {
    let mut assessment: Assessment = serde_json::from_str(json).map_err(|e| {
        StorageError::corrupt_json(format!("attempt at exercise {exercise_id}"), &e)
    })?;
    assessment.exercise_id = exercise_id;
    Ok(assessment)
}

/// A concept row before its text columns are decoded.
struct RawConcept {
    language: String,
    concept: String,
    category: String,
    count: u32,
    first_seen: i64,
    last_seen: i64,
    box_level: u8,
    due_at: i64,
    last_original: String,
    last_corrected: String,
    explanation: String,
}

fn raw_concept(r: &Row<'_>) -> rusqlite::Result<RawConcept> {
    Ok(RawConcept {
        language: r.get(0)?,
        concept: r.get(1)?,
        category: r.get(2)?,
        count: r.get(3)?,
        first_seen: r.get(4)?,
        last_seen: r.get(5)?,
        box_level: r.get(6)?,
        due_at: r.get(7)?,
        last_original: r.get(8)?,
        last_corrected: r.get(9)?,
        explanation: r.get(10)?,
    })
}

impl RawConcept {
    fn decode(self) -> Result<ConceptStats, StorageError> {
        let category: FindingCategory = serde_json::from_value(Value::String(self.category))
            .map_err(|e| StorageError::corrupt_json("concept category", &e))?;
        Ok(ConceptStats {
            language: parse_tag(&self.language)?,
            concept: self.concept,
            category,
            count: self.count,
            first_seen: self.first_seen,
            last_seen: self.last_seen,
            box_level: self.box_level,
            due_at: self.due_at,
            last_original: self.last_original,
            last_corrected: self.last_corrected,
            explanation: self.explanation,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eb_domain::{
        Detection, DiffOp, ExerciseKind, Finding, FindingSource, Profile, ProviderInfo,
        ProviderKind, Severity, tag,
    };

    const CANARY: &str = "CANARY7f3a9q";

    fn outcome(text: &str) -> TransformOutcome {
        TransformOutcome {
            decision: Decision::Rewritten,
            original: format!("{text} original words here"),
            submit: format!("{text} submit"),
            proposed: Some(format!("{text} proposed")),
            detection: Detection {
                language: Some(tag("es")),
                confidence: 0.9,
                uncertain: false,
                mixed: false,
                candidates: vec![],
                confirmed_by_model: false,
            },
            target: tag("en-GB"),
            findings: vec![Finding {
                category: FindingCategory::Grammar,
                severity: Severity::Error,
                original: format!("{text} finding original"),
                corrected: format!("{text} finding corrected"),
                explanation: "Use the past tense for finished actions.".into(),
                concept: "past-simple".into(),
                example: Some(format!("{text} example")),
                source: FindingSource::Provider,
            }],
            diff: vec![
                DiffOp::Delete(format!("{text} deleted")),
                DiffOp::Insert(format!("{text} inserted")),
            ],
            provider: Some(ProviderInfo {
                kind: ProviderKind::Mock,
                model: "mock".into(),
                destination: "this device".into(),
                remote: false,
            }),
            record_id: None,
        }
    }

    fn concept(lang: &str, name: &str, last_seen: Timestamp) -> ConceptStats {
        ConceptStats {
            language: tag(lang),
            concept: name.into(),
            category: FindingCategory::Grammar,
            count: 3,
            first_seen: 0,
            last_seen,
            box_level: 2,
            due_at: last_seen + 86_400,
            last_original: format!("{name} wrong"),
            last_corrected: format!("{name} right"),
            explanation: format!("{name} explained"),
        }
    }

    fn exercise(lang: &str, created_at: Timestamp) -> Exercise {
        Exercise {
            id: 0,
            language: tag(lang),
            kind: ExerciseKind::Rewriting,
            instructions: "Rewrite this sentence correctly.".into(),
            material: Some("I have car".into()),
            topic: None,
            targets: vec!["article".into()],
            reference: Some("I have a car".into()),
            created_at,
            generated_by: "local".into(),
        }
    }

    fn assessment(score: u8) -> Assessment {
        Assessment {
            exercise_id: 0,
            score,
            summary: "ok".into(),
            findings: vec![],
            mastered: vec![],
            assessed_at: 0,
        }
    }

    /// Every byte of every database file in `dir`.
    fn raw_bytes(dir: &Path) -> Vec<u8> {
        let mut all = Vec::new();
        for name in OUR_FILES {
            if let Ok(b) = fs::read(dir.join(name)) {
                all.extend(b);
            }
        }
        all
    }

    fn contains(haystack: &[u8], needle: &str) -> bool {
        haystack
            .windows(needle.len())
            .any(|w| w == needle.as_bytes())
    }

    #[cfg(unix)]
    #[test]
    fn files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        // g i v e n
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("data");
        // w h e n
        let store = Store::open(&dir).unwrap();
        store.record_transform(&outcome("x"), 1, true).unwrap();
        // t h e n
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&dir.join(DB_FILE)), 0o600);
        assert_eq!(mode(&dir.join("buddy.sqlite3-wal")), 0o600);
    }

    #[test]
    fn garbage_database_is_reported_and_kept() {
        // g i v e n
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(DB_FILE);
        fs::write(&path, b"this is not a database at all, just some bytes").unwrap();
        // w h e n
        let result = Store::open(dir.path());
        // t h e n
        match result {
            Err(StorageError::Corrupt { what, detail }) => {
                assert_eq!(what, DB_FILE);
                assert!(detail.contains("Move it aside"), "{detail}");
            }
            other => panic!("expected Corrupt, got {other:?}"),
        }
        assert_eq!(
            fs::read(&path).unwrap(),
            b"this is not a database at all, just some bytes"
        );
    }

    #[test]
    fn reopening_keeps_schema_and_data() {
        // g i v e n
        let dir = tempfile::tempdir().unwrap();
        let first = Store::open(dir.path()).unwrap();
        first
            .upsert_concept(&concept("en-GB", "article", 5))
            .unwrap();
        drop(first);
        // w h e n
        let again = Store::open(dir.path()).unwrap();
        let third = Store::open(dir.path()).unwrap();
        // t h e n
        assert_eq!(again.schema_version().unwrap(), SCHEMA_VERSION);
        assert_eq!(third.schema_version().unwrap(), SCHEMA_VERSION);
        assert_eq!(again.concepts(&tag("en-GB")).unwrap().len(), 1);
    }

    #[test]
    fn newer_schema_is_refused() {
        // g i v e n
        let dir = tempfile::tempdir().unwrap();
        drop(Store::open(dir.path()).unwrap());
        let raw = Connection::open(dir.path().join(DB_FILE)).unwrap();
        raw.pragma_update(None, "user_version", 2).unwrap();
        drop(raw);
        // w h e n
        let result = Store::open(dir.path());
        // t h e n
        assert!(
            matches!(
                result,
                Err(StorageError::NewerSchema {
                    found: 2,
                    supported: 1
                })
            ),
            "{result:?}"
        );
    }

    #[test]
    fn transform_round_trip() {
        // g i v e n
        let store = Store::open_in_memory().unwrap();
        let o = outcome("hello");
        // w h e n
        let id = store.record_transform(&o, 10, true).unwrap();
        let last = store.last_transform().unwrap().unwrap();
        // t h e n
        assert_eq!(last.record_id, Some(id));
        assert_eq!(
            TransformOutcome {
                record_id: None,
                ..last
            },
            o
        );
    }

    #[test]
    fn without_store_text_no_text_reaches_the_file() {
        // g i v e n
        let off = tempfile::tempdir().unwrap();
        let on = tempfile::tempdir().unwrap();
        let o = outcome(CANARY);
        // w h e n
        let store = Store::open(off.path()).unwrap();
        store.record_transform(&o, 10, false).unwrap();
        let kept = store.last_transform().unwrap().unwrap();
        drop(store);
        let control = Store::open(on.path()).unwrap();
        control.record_transform(&o, 10, true).unwrap();
        drop(control);
        // t h e n
        assert!(!contains(&raw_bytes(off.path()), CANARY));
        assert!(
            contains(&raw_bytes(on.path()), CANARY),
            "control must see it"
        );
        assert!(kept.original.is_empty() && kept.submit.is_empty());
        assert_eq!(kept.proposed, None);
        assert!(kept.diff.is_empty());
        assert_eq!(kept.findings[0].concept, "past-simple");
        assert_eq!(kept.findings[0].category, FindingCategory::Grammar);
        assert!(!kept.findings[0].explanation.is_empty());
        assert_eq!(kept.findings[0].example, None);
    }

    #[test]
    fn languages_are_isolated() {
        // g i v e n
        let store = Store::open_in_memory().unwrap();
        let en = tag("en-GB");
        let ja = tag("ja-JP");
        let ja_totals = LanguageTotals {
            words: 50,
            prompts: 2,
            errors: vec![(FindingCategory::Grammar, 1)],
            previous: None,
        };
        store
            .upsert_concept(&concept("ja-JP", "particle", 1))
            .unwrap();
        store.save_totals(&ja, &ja_totals).unwrap();
        // w h e n
        let mut en_concept = concept("en-GB", "particle", 2);
        store.upsert_concept(&en_concept).unwrap();
        en_concept.count = 9;
        store.upsert_concept(&en_concept).unwrap();
        store
            .save_totals(
                &en,
                &LanguageTotals {
                    words: 999,
                    ..Default::default()
                },
            )
            .unwrap();
        // t h e n
        assert_eq!(
            store.concepts(&ja).unwrap(),
            [concept("ja-JP", "particle", 1)]
        );
        assert_eq!(store.concepts(&en).unwrap()[0].count, 9);
        assert_eq!(store.totals(&ja).unwrap(), ja_totals);
        assert_eq!(store.totals(&en).unwrap().words, 999);
        assert_eq!(
            store.totals(&tag("fr-FR")).unwrap(),
            LanguageTotals::default()
        );
        assert_eq!(store.languages().unwrap(), [en, ja]);
    }

    #[test]
    fn exercises_and_attempts() {
        // g i v e n
        let store = Store::open_in_memory().unwrap();
        let mut ex = exercise("en-GB", 5);
        ex.id = 77;
        // w h e n
        let id = store.save_exercise(&ex).unwrap();
        store.save_exercise(&exercise("ja-JP", 5)).unwrap();
        let attempt = store
            .save_attempt(id, Some("I have a car"), &assessment(100), 6)
            .unwrap();
        let orphan = store.save_attempt(9_999, None, &assessment(0), 6);
        // t h e n
        assert!(attempt > 0);
        assert!(orphan.is_err(), "foreign keys must be enforced");
        let loaded = store.exercise(id).unwrap().unwrap();
        assert_eq!(loaded.id, id);
        assert_eq!(loaded.reference.as_deref(), Some("I have a car"));
        assert_eq!(store.exercise(12_345).unwrap(), None);
        let en = store.attempts(&tag("en-GB")).unwrap();
        assert_eq!(en.len(), 1);
        assert_eq!(en[0].0.id, id);
        assert_eq!((en[0].1.exercise_id, en[0].1.score), (id, 100));
        assert!(store.attempts(&tag("ja-JP")).unwrap().is_empty());
    }

    #[test]
    fn purge_applies_retention() {
        // g i v e n
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path()).unwrap();
        store.record_transform(&outcome(CANARY), 10, true).unwrap();
        store
            .record_transform(&outcome("recent"), 200, true)
            .unwrap();
        let old_ex = store.save_exercise(&exercise("en-GB", 10)).unwrap();
        let kept_ex = store.save_exercise(&exercise("en-GB", 10)).unwrap();
        store
            .save_attempt(old_ex, Some("old"), &assessment(10), 20)
            .unwrap();
        store
            .save_attempt(kept_ex, Some("new"), &assessment(90), 300)
            .unwrap();
        store.upsert_concept(&concept("en-GB", "old", 10)).unwrap();
        store.upsert_concept(&concept("en-GB", "new", 300)).unwrap();
        // w h e n
        let deleted = store.purge_older_than(100).unwrap();
        // t h e n
        // One transform, one attempt and the exercise left without attempts.
        assert_eq!(deleted, 3);
        let last = store.last_transform().unwrap().unwrap();
        assert!(last.original.starts_with("recent"));
        assert_eq!(store.exercise(old_ex).unwrap(), None);
        assert!(store.exercise(kept_ex).unwrap().is_some());
        let concepts = store.concepts(&tag("en-GB")).unwrap();
        let old = concepts.iter().find(|c| c.concept == "old").unwrap();
        let new = concepts.iter().find(|c| c.concept == "new").unwrap();
        assert_eq!(
            (
                old.count,
                old.last_original.as_str(),
                old.last_corrected.as_str()
            ),
            (3, "", "")
        );
        assert_eq!(new.last_original, "new wrong");
        drop(store);
        assert!(!contains(&raw_bytes(dir.path()), CANARY));
    }

    #[test]
    fn export_then_delete_everything() {
        // g i v e n
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("data");
        crate::profile::save_profile(&dir, &Profile::starter()).unwrap();
        let store = Store::open(&dir).unwrap();
        store.record_transform(&outcome("hello"), 1, true).unwrap();
        store
            .upsert_concept(&concept("ja-JP", "particle", 1))
            .unwrap();
        let ex = store.save_exercise(&exercise("en-GB", 1)).unwrap();
        store
            .save_attempt(ex, Some("I have a car"), &assessment(100), 2)
            .unwrap();
        // w h e n
        let export = store.export_all().unwrap();
        store.delete_all(&dir).unwrap();
        // t h e n
        assert_eq!(export["schema_version"], 1);
        assert!(export["profile"].is_object());
        let en = &export["languages"]["en-GB"];
        assert_eq!(en["transforms"].as_array().unwrap().len(), 1);
        assert_eq!(en["exercises"][0]["attempts"][0]["answer"], "I have a car");
        assert_eq!(
            export["languages"]["ja-JP"]["concepts"][0]["concept"],
            "particle"
        );
        assert!(
            export["languages"]["ja-JP"]["transforms"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(!dir.exists(), "nothing of ours may remain");
    }

    #[test]
    fn a_write_transaction_commits_on_success_and_rolls_back_on_failure() {
        // g i v e n
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        // w h e n
        let kept: Result<i64, StorageError> =
            store.in_write_transaction(|s| s.record_transform(&outcome("kept"), 1, true));
        let dropped: Result<(), StorageError> = store.in_write_transaction(|s| {
            s.record_transform(&outcome("dropped"), 2, true)?;
            Err(StorageError::NoDataDir)
        });
        // t h e n
        assert!(kept.is_ok());
        assert!(dropped.is_err());
        let last = store.last_transform().unwrap().unwrap();
        assert!(
            last.original.starts_with("kept "),
            "the rolled-back record is gone"
        );
        assert!(store.conn.is_autocommit(), "no transaction left open");
    }

    #[test]
    fn delete_all_leaves_other_files_alone() {
        // g i v e n
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("notes.txt"), b"mine").unwrap();
        fs::write(dir.path().join("profile.json.notes"), b"mine too").unwrap();
        crate::profile::save_profile(dir.path(), &Profile::starter()).unwrap();
        // A temporary profile a crashed process left behind.
        fs::write(dir.path().join("profile.json.4242.7.tmp"), b"{").unwrap();
        let store = Store::open(dir.path()).unwrap();
        store.record_transform(&outcome("x"), 1, true).unwrap();
        // w h e n
        store.delete_all(dir.path()).unwrap();
        // t h e n
        let left: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        let mut left = left;
        left.sort();
        assert_eq!(left, ["notes.txt", "profile.json.notes"]);
    }

    #[test]
    fn word_count_is_rough_but_script_aware() {
        // g i v e n
        let texts = ["I have a car.", "  ", "私は学生です", "use `cargo` now"];
        // w h e n
        let counts: Vec<u64> = texts.iter().map(|t| count_words(t)).collect();
        // t h e n
        assert_eq!(counts, [4, 0, 6, 3]);
    }
}
