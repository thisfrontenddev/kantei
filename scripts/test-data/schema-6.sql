-- The database as the build of 28 December 2026 wrote it (`user_version` 6),
-- for the made-up databases of `seeds.ts`. Do not bring it up to date: the
-- app upgrades it when it opens it, so every seed also tests the upgrade.
CREATE TABLE capture_session (
    id             INTEGER PRIMARY KEY,
    started_at_us  INTEGER NOT NULL,
    ended_at_us    INTEGER,
    pcap_path      TEXT    NOT NULL,
    packets        INTEGER NOT NULL DEFAULT 0,
    bytes          INTEGER NOT NULL DEFAULT 0,
    note           TEXT,
    pulls_imported INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX capture_session_started ON capture_session (started_at_us DESC);
CREATE TABLE pull (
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
CREATE TABLE setting (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE board_state (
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
CREATE TABLE fight (
    id            INTEGER PRIMARY KEY,
    started_at_us INTEGER NOT NULL UNIQUE,
    ended_at_us   INTEGER,
    session_id    INTEGER REFERENCES capture_session (id),
    saved_at_us   INTEGER NOT NULL,
    reread_at_us  INTEGER,
    summary       TEXT    NOT NULL,
    entries       TEXT    NOT NULL,
    locked        INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX fight_saved ON fight (saved_at_us);
PRAGMA user_version = 6;
