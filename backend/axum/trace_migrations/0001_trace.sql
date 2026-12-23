-- History of the performance tracing, in a database of its own beside the one of the launcher.
-- Memory in bytes, processor use in hundredths of a percent of the whole machine, times in Unix
-- milliseconds.

-- The settings of the tracing, one JSON document.
CREATE TABLE settings (
    id    INTEGER PRIMARY KEY CHECK (id = 1),
    value TEXT    NOT NULL
) STRICT;

-- One row a minute for 24 hours and one an hour for 30 days, for every unit. The average and the
-- highest reading, so that a peak survives the average.
CREATE TABLE samples (
    unit       TEXT    NOT NULL,
    period     TEXT    NOT NULL CHECK (period IN ('minute', 'hour')),
    at         INTEGER NOT NULL,
    memory     INTEGER NOT NULL,
    memory_max INTEGER NOT NULL,
    cpu        INTEGER NOT NULL,
    cpu_max    INTEGER NOT NULL,
    PRIMARY KEY (unit, period, at)
) STRICT, WITHOUT ROWID;

-- The latest state of every unit, with its highest memory since the tracing started.
CREATE TABLE units (
    unit        TEXT    NOT NULL PRIMARY KEY,
    kind        TEXT    NOT NULL,
    memory      INTEGER NOT NULL,
    cpu         INTEGER NOT NULL,
    capacity    INTEGER,
    peak        INTEGER NOT NULL,
    peak_at     INTEGER NOT NULL,
    started_at  INTEGER,
    restarts    INTEGER NOT NULL DEFAULT 0,
    cpu_time    INTEGER NOT NULL DEFAULT 0,
    oom_kills   INTEGER NOT NULL DEFAULT 0,
    response_ms INTEGER,
    seen_at     INTEGER NOT NULL
) STRICT;

-- The requests the launcher carried to every application, one row a minute.
CREATE TABLE requests (
    app      TEXT    NOT NULL,
    at       INTEGER NOT NULL,
    count    INTEGER NOT NULL,
    slow     INTEGER NOT NULL,
    failed   INTEGER NOT NULL,
    total_ms INTEGER NOT NULL,
    max_ms   INTEGER NOT NULL,
    PRIMARY KEY (app, at)
) STRICT, WITHOUT ROWID;

-- The operations that ended, read from the tasks of the launcher.
CREATE TABLE operations (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    task        TEXT    NOT NULL,
    source      TEXT    NOT NULL,
    name        TEXT    NOT NULL,
    started_at  INTEGER NOT NULL,
    duration_ms INTEGER NOT NULL,
    outcome     TEXT    NOT NULL CHECK (outcome IN ('done', 'failed', 'cancelled'))
) STRICT;

CREATE INDEX operations_by_kind ON operations (source, name, id DESC);

-- What went past a threshold, with the processes that used the most at that moment.
CREATE TABLE alerts (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    at        INTEGER NOT NULL,
    unit      TEXT    NOT NULL,
    kind      TEXT    NOT NULL,
    value     INTEGER NOT NULL,
    normal    INTEGER NOT NULL,
    notified  INTEGER NOT NULL DEFAULT 0 CHECK (notified IN (0, 1)),
    processes TEXT    NOT NULL DEFAULT '[]'
) STRICT;

CREATE INDEX alerts_by_cause ON alerts (unit, kind, at DESC);

-- Where the reading of the tasks of the launcher arrived.
CREATE TABLE cursors (
    name  TEXT    NOT NULL PRIMARY KEY,
    value INTEGER NOT NULL
) STRICT;
