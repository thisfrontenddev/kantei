//! SQLite-backed storage.
//!
//! Raw packets live in pcap files (one per capture session) so they stay
//! readable by standard tools. The database indexes those sessions and will
//! hold decoded data (combat events, pulls) as decoders are written.
//!
//! Schema changes are append-only entries in [`MIGRATIONS`]; the database's
//! `user_version` records how many have been applied.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use serde::Serialize;

/// Ordered schema migrations. Never edit an entry that has shipped; add a new one.
const MIGRATIONS: &[&str] = &[
    // 1: capture sessions
    "CREATE TABLE capture_session (
         id            INTEGER PRIMARY KEY,
         started_at_us INTEGER NOT NULL,
         ended_at_us   INTEGER,
         pcap_path     TEXT    NOT NULL,
         packets       INTEGER NOT NULL DEFAULT 0,
         bytes         INTEGER NOT NULL DEFAULT 0,
         note          TEXT
     ) STRICT;
     CREATE INDEX capture_session_started ON capture_session (started_at_us DESC);",
    // 2: pull history kept across captures. `pos` orders one board's history,
    // 0 being the oldest entry known; `items` joins ids with U+001F.
    "CREATE TABLE pull (
         selector   INTEGER NOT NULL,
         pos        INTEGER NOT NULL,
         ticks      INTEGER NOT NULL,
         roll       INTEGER NOT NULL,
         reward     TEXT    NOT NULL,
         items      TEXT    NOT NULL,
         pool       TEXT    NOT NULL,
         banner     TEXT    NOT NULL,
         gap_before INTEGER NOT NULL,
         PRIMARY KEY (selector, pos)
     ) STRICT, WITHOUT ROWID;
     CREATE TABLE pull_sync (
         selector     INTEGER PRIMARY KEY,
         synced_at_us INTEGER,
         total        INTEGER,
         total_at_us  INTEGER
     ) STRICT;
     ALTER TABLE capture_session ADD COLUMN pulls_imported INTEGER NOT NULL DEFAULT 0;",
    // 3: the app's own settings, as text
    "CREATE TABLE setting (
         key   TEXT PRIMARY KEY,
         value TEXT NOT NULL
     ) STRICT, WITHOUT ROWID;",
    // 4: what the server said about each kind of board at the latest login
    // seen. Captures recorded before this existed are read once more for it.
    "CREATE TABLE board_state (
         pool              TEXT PRIMARY KEY,
         board             TEXT    NOT NULL,
         map_id            TEXT    NOT NULL,
         rolls_since_top   INTEGER NOT NULL,
         total_rolls       INTEGER NOT NULL,
         gift_progress     INTEGER NOT NULL,
         total_rolls_again INTEGER NOT NULL,
         flag              INTEGER NOT NULL,
         unknown           INTEGER NOT NULL,
         seen_at_us        INTEGER NOT NULL
     ) STRICT, WITHOUT ROWID;
     UPDATE capture_session SET pulls_imported = 0;",
    // 5: every fight, as JSON written by nte-engine: `entries` is the fight's
    // timeline, `summary` everything else, so a list never reads timelines.
    // `saved_at_us` is when the row was last written.
    "CREATE TABLE fight (
         id            INTEGER PRIMARY KEY,
         started_at_us INTEGER NOT NULL UNIQUE,
         ended_at_us   INTEGER,
         session_id    INTEGER REFERENCES capture_session (id),
         saved_at_us   INTEGER NOT NULL,
         reread_at_us  INTEGER,
         summary       TEXT    NOT NULL,
         entries       TEXT    NOT NULL
     ) STRICT;
     CREATE INDEX fight_saved ON fight (saved_at_us);",
    // 6: a locked fight keeps its video when old videos are cleaned up.
    "ALTER TABLE fight ADD COLUMN locked INTEGER NOT NULL DEFAULT 0;",
];

/// Separates item ids in the `pull.items` column.
const ITEM_SEPARATOR: char = '\u{1f}';

/// One stored line of pull history, as the game sent it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRow {
    /// The server's timestamp in .NET ticks, kept whole so entries made in
    /// the same instant stay grouped.
    pub ticks: i64,
    pub roll: i32,
    /// Reward id, with `,quantity` when the game sent one.
    pub reward: String,
    pub items: Vec<String>,
    pub pool: String,
    pub banner: String,
    /// Entries may be missing between this one and the one before it.
    pub gap_before: bool,
}

/// The stored history of one kind of board, oldest entry first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullBoard {
    pub selector: u32,
    /// When the newest page was last seen in a capture.
    pub synced_at_us: Option<i64>,
    /// How many pages (five entries each) the game said this history has,
    /// and when it said so. Stored in the `total` columns, named before a
    /// second capture showed the number counts pages.
    pub page_count: Option<u32>,
    pub page_count_at_us: Option<i64>,
    pub rows: Vec<PullRow>,
}

impl PullBoard {
    pub fn empty(selector: u32) -> Self {
        Self {
            selector,
            synced_at_us: None,
            page_count: None,
            page_count_at_us: None,
            rows: Vec::new(),
        }
    }
}

/// The game's own counters for one kind of board, as the server sent them
/// when the game logged in. Field meanings: see `nte_protocol::boards`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardStateRow {
    /// The kind of board, named as in history records.
    pub pool: String,
    /// The board the game files this kind under.
    pub board: String,
    pub map_id: String,
    pub rolls_since_top: u32,
    pub total_rolls: u32,
    pub gift_progress: u32,
    pub total_rolls_again: u32,
    pub flag: u8,
    pub unknown: i32,
    /// When a capture saw it, microseconds since the Unix epoch.
    pub seen_at_us: i64,
}

/// One stored fight, without its timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FightRow {
    pub id: i64,
    pub started_at_us: i64,
    /// The capture it was seen in, when that is known.
    pub session_id: Option<i64>,
    /// When it was last read again from its capture; `None` for a fight as
    /// the live run recorded it.
    pub reread_at_us: Option<i64>,
    pub summary: String,
    /// Its video is kept when old videos are cleaned up.
    pub locked: bool,
}

impl FightRow {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            started_at_us: row.get(1)?,
            session_id: row.get(2)?,
            reread_at_us: row.get(3)?,
            summary: row.get(4)?,
            locked: row.get(5)?,
        })
    }
}

const FIGHT_COLUMNS: &str = "id, started_at_us, session_id, reread_at_us, summary, locked";

/// A fight to store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewFight {
    pub started_at_us: i64,
    pub ended_at_us: Option<i64>,
    pub session_id: Option<i64>,
    pub summary: String,
    pub entries: String,
}

fn read_pull_boards(connection: &Connection) -> Result<Vec<PullBoard>, StoreError> {
    let mut boards: Vec<PullBoard> = Vec::new();
    let mut statement = connection.prepare(
        "SELECT selector, ticks, roll, reward, items, pool, banner, gap_before
         FROM pull ORDER BY selector, pos",
    )?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let selector: u32 = row.get(0)?;
        let items: String = row.get(4)?;
        let pull = PullRow {
            ticks: row.get(1)?,
            roll: row.get(2)?,
            reward: row.get(3)?,
            items: if items.is_empty() {
                Vec::new()
            } else {
                items.split(ITEM_SEPARATOR).map(str::to_owned).collect()
            },
            pool: row.get(5)?,
            banner: row.get(6)?,
            gap_before: row.get(7)?,
        };
        if boards.last().is_none_or(|board| board.selector != selector) {
            boards.push(PullBoard::empty(selector));
        }
        if let Some(board) = boards.last_mut() {
            board.rows.push(pull);
        }
    }

    let mut statement =
        connection.prepare("SELECT selector, synced_at_us, total, total_at_us FROM pull_sync")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let selector: u32 = row.get(0)?;
        let at = match boards.iter().position(|board| board.selector == selector) {
            Some(at) => at,
            None => {
                boards.push(PullBoard::empty(selector));
                boards.len() - 1
            }
        };
        boards[at].synced_at_us = row.get(1)?;
        boards[at].page_count = row.get(2)?;
        boards[at].page_count_at_us = row.get(3)?;
    }
    boards.sort_by_key(|board| board.selector);
    Ok(boards)
}

fn write_pull_board(connection: &Connection, board: &PullBoard) -> Result<(), StoreError> {
    connection.execute(
        "DELETE FROM pull WHERE selector = ?1",
        params![board.selector],
    )?;
    let mut insert = connection.prepare(
        "INSERT INTO pull (selector, pos, ticks, roll, reward, items, pool, banner, gap_before)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )?;
    let separator = ITEM_SEPARATOR.to_string();
    for (pos, row) in board.rows.iter().enumerate() {
        insert.execute(params![
            board.selector,
            pos as i64,
            row.ticks,
            row.roll,
            row.reward,
            row.items.join(&separator),
            row.pool,
            row.banner,
            row.gap_before,
        ])?;
    }
    connection.execute(
        "INSERT INTO pull_sync (selector, synced_at_us, total, total_at_us)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (selector) DO UPDATE SET synced_at_us = excluded.synced_at_us,
             total = excluded.total, total_at_us = excluded.total_at_us",
        params![
            board.selector,
            board.synced_at_us,
            board.page_count,
            board.page_count_at_us
        ],
    )?;
    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("the database is damaged: {0}")]
    Damaged(String),
    #[error("database schema version {found} is newer than this build supports ({supported})")]
    SchemaTooNew { found: i64, supported: i64 },
}

/// One recorded capture. Timestamps are microseconds since the Unix epoch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRow {
    pub id: i64,
    pub started_at_us: i64,
    /// `None` while the capture runs, or if the app exited without stopping it.
    pub ended_at_us: Option<i64>,
    pub pcap_path: String,
    pub packets: i64,
    pub bytes: i64,
    pub note: Option<String>,
}

impl SessionRow {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            started_at_us: row.get(1)?,
            ended_at_us: row.get(2)?,
            pcap_path: row.get(3)?,
            packets: row.get(4)?,
            bytes: row.get(5)?,
            note: row.get(6)?,
        })
    }
}

const SESSION_COLUMNS: &str = "id, started_at_us, ended_at_us, pcap_path, packets, bytes, note";

pub struct Store {
    connection: Mutex<Connection>,
}

impl Store {
    /// Open (creating if needed) the database at `path` and bring its schema up to date.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let connection = Connection::open(path)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        // The capture tool and the desktop app may write at the same moment.
        connection.busy_timeout(Duration::from_secs(5))?;
        Self::initialise(connection)
    }

    pub fn open_in_memory() -> Result<Self, StoreError> {
        Self::initialise(Connection::open_in_memory()?)
    }

    fn initialise(mut connection: Connection) -> Result<Self, StoreError> {
        connection.pragma_update(None, "foreign_keys", "ON")?;
        migrate(&mut connection)?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        // A poisoned lock only means another thread panicked mid-call; SQLite's
        // own transactions keep the database consistent, so keep going.
        self.connection.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn schema_version(&self) -> Result<i64, StoreError> {
        Ok(self
            .lock()
            .pragma_query_value(None, "user_version", |row| row.get(0))?)
    }

    /// Record the start of a capture and return its id.
    pub fn create_session(&self, started_at_us: i64, pcap_path: &str) -> Result<i64, StoreError> {
        let connection = self.lock();
        connection.execute(
            "INSERT INTO capture_session (started_at_us, pcap_path) VALUES (?1, ?2)",
            params![started_at_us, pcap_path],
        )?;
        Ok(connection.last_insert_rowid())
    }

    /// Record the end of a capture along with its totals.
    pub fn finish_session(
        &self,
        id: i64,
        ended_at_us: i64,
        packets: u64,
        bytes: u64,
    ) -> Result<(), StoreError> {
        self.lock().execute(
            "UPDATE capture_session SET ended_at_us = ?2, packets = ?3, bytes = ?4 WHERE id = ?1",
            params![id, ended_at_us, packets as i64, bytes as i64],
        )?;
        Ok(())
    }

    pub fn session(&self, id: i64) -> Result<Option<SessionRow>, StoreError> {
        Ok(self
            .lock()
            .query_row(
                &format!("SELECT {SESSION_COLUMNS} FROM capture_session WHERE id = ?1"),
                params![id],
                SessionRow::from_row,
            )
            .optional()?)
    }

    /// All sessions, newest first.
    pub fn sessions(&self) -> Result<Vec<SessionRow>, StoreError> {
        let connection = self.lock();
        let mut statement = connection.prepare(&format!(
            "SELECT {SESSION_COLUMNS} FROM capture_session ORDER BY started_at_us DESC, id DESC"
        ))?;
        let rows = statement
            .query_map([], SessionRow::from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Captures stored below `from` are below `to` now. Others keep their path.
    pub fn move_captures(&self, from: &Path, to: &Path) -> Result<(), StoreError> {
        let sessions = self.sessions()?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        for session in sessions {
            if let Ok(rest) = Path::new(&session.pcap_path).strip_prefix(from) {
                transaction.execute(
                    "UPDATE capture_session SET pcap_path = ?2 WHERE id = ?1",
                    params![session.id, to.join(rest).to_string_lossy()],
                )?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// Check the whole database and bring every change into its main file, so
    /// that the file can be renamed once this store is closed.
    pub fn check_and_settle(&self) -> Result<(), StoreError> {
        let connection = self.lock();
        let verdict: String =
            connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
        if verdict != "ok" {
            return Err(StoreError::Damaged(verdict));
        }
        let busy: i64 =
            connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
        if busy != 0 {
            return Err(StoreError::Damaged(
                "another program is using it".to_owned(),
            ));
        }
        Ok(())
    }

    /// The session that was recording at `at_us`, if any.
    pub fn session_at(&self, at_us: i64) -> Result<Option<i64>, StoreError> {
        Ok(self
            .lock()
            .query_row(
                "SELECT id FROM capture_session
                 WHERE started_at_us <= ?1 AND (ended_at_us IS NULL OR ended_at_us >= ?1)
                 ORDER BY started_at_us DESC LIMIT 1",
                params![at_us],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Store a fight. A fight that started at the same microsecond is the
    /// same fight: what is stored stays, and this returns false.
    pub fn add_fight(&self, fight: &NewFight, now_us: i64) -> Result<bool, StoreError> {
        let added = self.lock().execute(
            "INSERT INTO fight (started_at_us, ended_at_us, session_id, saved_at_us, summary, entries)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (started_at_us) DO NOTHING",
            params![
                fight.started_at_us,
                fight.ended_at_us,
                fight.session_id,
                now_us,
                fight.summary,
                fight.entries
            ],
        )?;
        Ok(added > 0)
    }

    /// Put what a new reading of its capture gave in place of a fight's
    /// record.
    pub fn replace_fight(
        &self,
        id: i64,
        session_id: i64,
        summary: &str,
        entries: &str,
        now_us: i64,
    ) -> Result<(), StoreError> {
        self.lock().execute(
            "UPDATE fight SET session_id = ?2, summary = ?3, entries = ?4,
                 saved_at_us = ?5, reread_at_us = ?5 WHERE id = ?1",
            params![id, session_id, summary, entries, now_us],
        )?;
        Ok(())
    }

    /// Lock a fight or unlock it: a locked fight keeps its video. False when
    /// there is no such fight.
    pub fn set_fight_locked(&self, id: i64, locked: bool, now_us: i64) -> Result<bool, StoreError> {
        let changed = self.lock().execute(
            "UPDATE fight SET locked = ?2, saved_at_us = ?3 WHERE id = ?1",
            params![id, locked, now_us],
        )?;
        Ok(changed > 0)
    }

    /// The summaries of the locked fights.
    pub fn locked_fights(&self) -> Result<Vec<String>, StoreError> {
        let connection = self.lock();
        let mut statement = connection.prepare("SELECT summary FROM fight WHERE locked = 1")?;
        let rows = statement
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// The latest `limit` fights, newest first.
    pub fn fights(&self, limit: usize) -> Result<Vec<FightRow>, StoreError> {
        let connection = self.lock();
        let mut statement = connection.prepare(&format!(
            "SELECT {FIGHT_COLUMNS} FROM fight ORDER BY started_at_us DESC LIMIT ?1"
        ))?;
        let rows = statement
            .query_map(
                params![i64::try_from(limit).unwrap_or(i64::MAX)],
                FightRow::from_row,
            )?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// One fight and its timeline.
    pub fn fight(&self, id: i64) -> Result<Option<(FightRow, String)>, StoreError> {
        Ok(self
            .lock()
            .query_row(
                &format!("SELECT {FIGHT_COLUMNS}, entries FROM fight WHERE id = ?1"),
                params![id],
                |row| Ok((FightRow::from_row(row)?, row.get(6)?)),
            )
            .optional()?)
    }

    /// How many fights are stored, and when one was last written. Together
    /// they change whenever the list of fights does.
    pub fn fights_state(&self) -> Result<(i64, i64), StoreError> {
        Ok(self.lock().query_row(
            "SELECT COUNT(*), COALESCE(MAX(saved_at_us), 0) FROM fight",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?)
    }

    /// Sessions whose pull history has not been copied into the `pull` table
    /// yet, oldest first.
    pub fn sessions_awaiting_pull_import(&self) -> Result<Vec<SessionRow>, StoreError> {
        let connection = self.lock();
        let mut statement = connection.prepare(&format!(
            "SELECT {SESSION_COLUMNS} FROM capture_session WHERE pulls_imported = 0
             ORDER BY started_at_us, id"
        ))?;
        let rows = statement
            .query_map([], SessionRow::from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn mark_pulls_imported(&self, session_id: i64) -> Result<(), StoreError> {
        self.lock().execute(
            "UPDATE capture_session SET pulls_imported = 1 WHERE id = ?1",
            params![session_id],
        )?;
        Ok(())
    }

    /// Have every capture read again for pull history. What is stored stays;
    /// reading a capture twice changes nothing it already gave.
    pub fn reset_pull_imports(&self) -> Result<(), StoreError> {
        self.lock()
            .execute("UPDATE capture_session SET pulls_imported = 0", [])?;
        Ok(())
    }

    /// One of the app's own settings, if it was ever set.
    pub fn setting(&self, key: &str) -> Result<Option<String>, StoreError> {
        Ok(self
            .lock()
            .query_row(
                "SELECT value FROM setting WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), StoreError> {
        self.lock().execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Keep the board states given, each unless a later one is already
    /// stored for its kind of board.
    pub fn record_board_states(&self, states: &[BoardStateRow]) -> Result<(), StoreError> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        {
            let mut upsert = transaction.prepare(
                "INSERT INTO board_state (pool, board, map_id, rolls_since_top, total_rolls,
                     gift_progress, total_rolls_again, flag, unknown, seen_at_us)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT (pool) DO UPDATE SET board = excluded.board,
                     map_id = excluded.map_id, rolls_since_top = excluded.rolls_since_top,
                     total_rolls = excluded.total_rolls, gift_progress = excluded.gift_progress,
                     total_rolls_again = excluded.total_rolls_again, flag = excluded.flag,
                     unknown = excluded.unknown, seen_at_us = excluded.seen_at_us
                 WHERE excluded.seen_at_us >= board_state.seen_at_us",
            )?;
            for state in states {
                upsert.execute(params![
                    state.pool,
                    state.board,
                    state.map_id,
                    state.rolls_since_top,
                    state.total_rolls,
                    state.gift_progress,
                    state.total_rolls_again,
                    state.flag,
                    state.unknown,
                    state.seen_at_us,
                ])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// The latest board state seen for each kind of board, by pool name.
    pub fn board_states(&self) -> Result<Vec<BoardStateRow>, StoreError> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT pool, board, map_id, rolls_since_top, total_rolls, gift_progress,
                    total_rolls_again, flag, unknown, seen_at_us
             FROM board_state ORDER BY pool",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(BoardStateRow {
                pool: row.get(0)?,
                board: row.get(1)?,
                map_id: row.get(2)?,
                rolls_since_top: row.get(3)?,
                total_rolls: row.get(4)?,
                gift_progress: row.get(5)?,
                total_rolls_again: row.get(6)?,
                flag: row.get(7)?,
                unknown: row.get(8)?,
                seen_at_us: row.get(9)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Every board's stored pull history.
    pub fn pull_boards(&self) -> Result<Vec<PullBoard>, StoreError> {
        read_pull_boards(&self.lock())
    }

    /// Read the stored pull history, let `update` change it, and write back
    /// the boards it returns, all in one write transaction. Another process
    /// using the same database (the capture tool beside the desktop app)
    /// cannot slip a change in between the read and the write.
    ///
    /// Returns how many boards were written.
    pub fn update_pull_boards<F>(&self, update: F) -> Result<usize, StoreError>
    where
        F: FnOnce(Vec<PullBoard>) -> Vec<PullBoard>,
    {
        let mut connection = self.lock();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = update(read_pull_boards(&transaction)?);
        for board in &changed {
            write_pull_board(&transaction, board)?;
        }
        transaction.commit()?;
        Ok(changed.len())
    }
}

fn migrate(connection: &mut Connection) -> Result<(), StoreError> {
    let supported = MIGRATIONS.len() as i64;
    let found: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if found > supported {
        return Err(StoreError::SchemaTooNew { found, supported });
    }
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(found as usize) {
        let transaction = connection.transaction()?;
        transaction.execute_batch(sql)?;
        transaction.pragma_update(None, "user_version", index as i64 + 1)?;
        transaction.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_lifecycle() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.schema_version().unwrap(), MIGRATIONS.len() as i64);
        assert!(store.sessions().unwrap().is_empty());

        let first = store.create_session(1_000, "a.pcap").unwrap();
        let second = store.create_session(2_000, "b.pcap").unwrap();
        store.finish_session(first, 1_500, 42, 4_200).unwrap();

        let sessions = store.sessions().unwrap();
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[0].id, second, "newest first");
        assert_eq!(sessions[0].ended_at_us, None);

        let finished = store.session(first).unwrap().unwrap();
        assert_eq!(finished.ended_at_us, Some(1_500));
        assert_eq!(finished.packets, 42);
        assert_eq!(finished.bytes, 4_200);
        assert_eq!(finished.pcap_path, "a.pcap");
        assert!(store.session(999).unwrap().is_none());
    }

    #[test]
    fn reopening_keeps_data_and_does_not_rerun_migrations() {
        let dir = std::env::temp_dir().join(format!("nte-store-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("store.sqlite");
        let _ = std::fs::remove_file(&path);

        let id = {
            let store = Store::open(&path).unwrap();
            store.create_session(7, "kept.pcap").unwrap()
        };
        let store = Store::open(&path).unwrap();
        assert_eq!(store.session(id).unwrap().unwrap().pcap_path, "kept.pcap");
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn pull(ticks: i64, reward: &str, items: &[&str]) -> PullRow {
        PullRow {
            ticks,
            roll: 3,
            reward: reward.to_owned(),
            items: items.iter().map(|&item| item.to_owned()).collect(),
            pool: "CardPool_Character".to_owned(),
            banner: "Lottery_Test".to_owned(),
            gap_before: false,
        }
    }

    #[test]
    fn pull_boards_round_trip_and_replace() {
        let store = Store::open_in_memory().unwrap();
        assert!(store.pull_boards().unwrap().is_empty());

        let mut limited = PullBoard {
            synced_at_us: Some(5_000),
            page_count: Some(475),
            page_count_at_us: Some(4_900),
            rows: vec![
                PullRow {
                    gap_before: true,
                    ..pull(10, "fork_a", &[])
                },
                pull(10, "Dice_ticket_01,30", &["Dice_ticket_01", "fork_b"]),
                PullRow {
                    roll: -1,
                    ..pull(20, "1078", &["1078"])
                },
            ],
            ..PullBoard::empty(8)
        };
        let permanent = PullBoard {
            rows: vec![pull(7, "fork_c", &[])],
            ..PullBoard::empty(4)
        };
        // A board can hold a count before any of its pages were seen.
        let counted = PullBoard {
            page_count: Some(533),
            page_count_at_us: Some(9_000),
            ..PullBoard::empty(0)
        };
        let written = store
            .update_pull_boards(|stored| {
                assert!(stored.is_empty());
                vec![limited.clone(), permanent.clone(), counted.clone()]
            })
            .unwrap();
        assert_eq!(written, 3);
        assert_eq!(
            store.pull_boards().unwrap(),
            [counted.clone(), permanent.clone(), limited.clone()]
        );

        // Writing one board back leaves the others alone, and can clear fields.
        limited.rows.truncate(1);
        limited.synced_at_us = None;
        store
            .update_pull_boards(|stored| {
                assert_eq!(stored.len(), 3);
                vec![limited.clone()]
            })
            .unwrap();
        assert_eq!(store.pull_boards().unwrap(), [counted, permanent, limited]);
        assert_eq!(store.update_pull_boards(|_| Vec::new()).unwrap(), 0);
    }

    #[test]
    fn pull_import_flag_follows_sessions() {
        let store = Store::open_in_memory().unwrap();
        let newer = store.create_session(2_000, "b.pcap").unwrap();
        let older = store.create_session(1_000, "a.pcap").unwrap();
        let waiting = |store: &Store| -> Vec<i64> {
            let sessions = store.sessions_awaiting_pull_import().unwrap();
            sessions.iter().map(|session| session.id).collect()
        };
        assert_eq!(waiting(&store), [older, newer], "oldest first");
        store.mark_pulls_imported(older).unwrap();
        assert_eq!(waiting(&store), [newer]);
        store.reset_pull_imports().unwrap();
        assert_eq!(waiting(&store), [older, newer]);
    }

    #[test]
    fn fights_are_stored_once_listed_newest_first_and_replaced() {
        let store = Store::open_in_memory().unwrap();
        let session = store.create_session(50, "a.pcap").unwrap();
        let fight = |started_at_us: i64, summary: &str| NewFight {
            started_at_us,
            ended_at_us: Some(started_at_us + 10),
            session_id: Some(session),
            summary: summary.to_owned(),
            entries: format!("[\"{summary}\"]"),
        };
        assert_eq!(store.fights_state().unwrap(), (0, 0));
        assert!(store.add_fight(&fight(100, "first"), 1_000).unwrap());
        assert!(store.add_fight(&fight(200, "second"), 1_001).unwrap());
        // The same fight again changes nothing.
        assert!(!store.add_fight(&fight(100, "again"), 1_002).unwrap());
        assert_eq!(store.fights_state().unwrap(), (2, 1_001));

        let listed = store.fights(10).unwrap();
        let names: Vec<_> = listed.iter().map(|row| row.summary.as_str()).collect();
        assert_eq!(names, ["second", "first"]);
        assert_eq!(store.fights(1).unwrap().len(), 1);

        let first = listed[1].id;
        store
            .replace_fight(first, session, "better", "[]", 2_000)
            .unwrap();
        let (row, entries) = store.fight(first).unwrap().unwrap();
        assert_eq!((row.summary.as_str(), entries.as_str()), ("better", "[]"));
        assert_eq!((row.started_at_us, row.reread_at_us), (100, Some(2_000)));
        assert_eq!(store.fights_state().unwrap(), (2, 2_000));
        assert!(store.fight(99).unwrap().is_none());

        // A lock is the row's own: it changes the list, and a new reading
        // of the fight keeps it.
        assert!(!row.locked);
        assert!(store.locked_fights().unwrap().is_empty());
        assert!(store.set_fight_locked(first, true, 3_000).unwrap());
        assert!(!store.set_fight_locked(99, true, 3_000).unwrap());
        assert_eq!(store.fights_state().unwrap(), (2, 3_000));
        store
            .replace_fight(first, session, "best", "[]", 4_000)
            .unwrap();
        assert!(store.fight(first).unwrap().unwrap().0.locked);
        assert_eq!(store.locked_fights().unwrap(), ["best"]);
        assert!(store.set_fight_locked(first, false, 5_000).unwrap());
        assert!(store.locked_fights().unwrap().is_empty());
    }

    #[test]
    fn a_moment_belongs_to_the_session_recording_then() {
        let store = Store::open_in_memory().unwrap();
        let first = store.create_session(100, "a.pcap").unwrap();
        store.finish_session(first, 200, 1, 1).unwrap();
        let second = store.create_session(300, "b.pcap").unwrap();
        assert_eq!(store.session_at(99).unwrap(), None);
        assert_eq!(store.session_at(150).unwrap(), Some(first));
        assert_eq!(store.session_at(250).unwrap(), None);
        // Still recording, or never closed.
        assert_eq!(store.session_at(9_999).unwrap(), Some(second));
    }

    #[test]
    fn settings_are_kept_and_replaced() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.setting("auto_capture").unwrap(), None);
        store.set_setting("auto_capture", "1").unwrap();
        store.set_setting("auto_capture", "0").unwrap();
        assert_eq!(store.setting("auto_capture").unwrap().as_deref(), Some("0"));
    }

    #[test]
    fn board_states_keep_the_latest_per_kind() {
        let store = Store::open_in_memory().unwrap();
        assert!(store.board_states().unwrap().is_empty());
        let state = |pool: &str, rolls_since_top: u32, seen_at_us: i64| BoardStateRow {
            pool: pool.to_owned(),
            board: "Lottery_Sample".to_owned(),
            map_id: "38".to_owned(),
            rolls_since_top,
            total_rolls: 3046,
            gift_progress: 6,
            total_rolls_again: 3046,
            flag: 1,
            unknown: -281,
            seen_at_us,
        };
        store
            .record_board_states(&[
                state("CardPool_NewRole", 40, 100),
                state("CardPool_Character", 2, 100),
            ])
            .unwrap();
        // A later login replaces what is stored; an older capture read
        // afterwards does not.
        store
            .record_board_states(&[state("CardPool_Character", 12, 200)])
            .unwrap();
        store
            .record_board_states(&[state("CardPool_Character", 70, 150)])
            .unwrap();
        assert_eq!(
            store.board_states().unwrap(),
            [
                state("CardPool_Character", 12, 200),
                state("CardPool_NewRole", 40, 100)
            ]
        );
    }

    #[test]
    fn a_database_from_before_board_states_reads_its_captures_again() {
        let mut connection = Connection::open_in_memory().unwrap();
        for sql in &MIGRATIONS[..3] {
            connection.execute_batch(sql).unwrap();
        }
        connection.pragma_update(None, "user_version", 3).unwrap();
        connection
            .execute(
                "INSERT INTO capture_session (started_at_us, ended_at_us, pcap_path, pulls_imported)
                 VALUES (1, 2, 'old.pcap', 1)",
                [],
            )
            .unwrap();
        migrate(&mut connection).unwrap();
        let store = Store {
            connection: Mutex::new(connection),
        };
        assert_eq!(store.sessions_awaiting_pull_import().unwrap().len(), 1);
        assert!(store.board_states().unwrap().is_empty());
    }

    #[test]
    fn upgrades_a_version_one_database() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection.execute_batch(MIGRATIONS[0]).unwrap();
        connection.pragma_update(None, "user_version", 1).unwrap();
        connection
            .execute(
                "INSERT INTO capture_session (started_at_us, pcap_path) VALUES (1, 'old.pcap')",
                [],
            )
            .unwrap();
        migrate(&mut connection).unwrap();
        let store = Store {
            connection: Mutex::new(connection),
        };
        assert_eq!(store.schema_version().unwrap(), MIGRATIONS.len() as i64);
        // Sessions recorded before the upgrade still need their pulls imported.
        assert_eq!(store.sessions_awaiting_pull_import().unwrap().len(), 1);
    }

    #[test]
    fn refuses_newer_schema() {
        let connection = Connection::open_in_memory().unwrap();
        connection.pragma_update(None, "user_version", 999).unwrap();
        assert!(matches!(
            Store::initialise(connection),
            Err(StoreError::SchemaTooNew { found: 999, .. })
        ));
    }
}
