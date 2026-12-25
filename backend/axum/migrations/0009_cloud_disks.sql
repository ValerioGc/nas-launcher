-- Cloud disks connected to the NAS. `folder` is the identifier of the folder the NAS created on the
-- account, the only one it works in. The credentials are never here, see `services::cloud::vault`.
CREATE TABLE cloud_disks (
    id           TEXT    PRIMARY KEY CHECK (id GLOB 'c-*' AND length(id) = 14),
    name         TEXT    NOT NULL UNIQUE CHECK (length(name) BETWEEN 1 AND 40),
    provider     TEXT    NOT NULL CHECK (provider IN ('google-drive')),
    folder       TEXT    NOT NULL,
    upload_limit INTEGER CHECK (upload_limit > 0),
    created_at   INTEGER NOT NULL
) STRICT;
