CREATE TABLE requests (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  key TEXT NOT NULL UNIQUE,            -- registry::normalize(name)
  status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'approved', 'rejected')),
  building INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE votes (
  request_id INTEGER NOT NULL REFERENCES requests(id),
  device TEXT NOT NULL,                -- keyed hash, different for each request
  PRIMARY KEY (request_id, device)
) WITHOUT ROWID;

CREATE TABLE network_use (
  day TEXT NOT NULL,
  network TEXT NOT NULL,               -- keyed hash, different for each day
  request_id INTEGER NOT NULL,         -- 0 counts new requests
  tries INTEGER NOT NULL,
  PRIMARY KEY (day, network, request_id)
) WITHOUT ROWID;

CREATE TABLE misses (
  day TEXT NOT NULL,
  term TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('none', 'weak')),
  n INTEGER NOT NULL,
  PRIMARY KEY (day, term, kind)
) WITHOUT ROWID;

-- How many rows of misses each day has, so the daily cap reads one row
-- instead of counting them.
CREATE TABLE miss_days (
  day TEXT PRIMARY KEY,
  terms INTEGER NOT NULL
) WITHOUT ROWID;
