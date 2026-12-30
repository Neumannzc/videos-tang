-- Format 4 extends the format 2 and 3 catalogs on private copies.

CREATE TABLE IF NOT EXISTS info (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS assets (
 id TEXT PRIMARY KEY, file TEXT NOT NULL, origin TEXT, sha TEXT NOT NULL,
 created INTEGER NOT NULL, trashed INTEGER NOT NULL, data TEXT NOT NULL);
CREATE UNIQUE INDEX IF NOT EXISTS file_idx ON assets(file) WHERE trashed=0;
CREATE UNIQUE INDEX IF NOT EXISTS source_idx ON assets(origin) WHERE trashed=0 AND origin IS NOT NULL;
CREATE INDEX IF NOT EXISTS hash_idx ON assets(sha);
-- Reverse scan also sorts rowid descending for identical creation times.
CREATE INDEX IF NOT EXISTS asset_recent ON assets(created) WHERE trashed=0;
CREATE TABLE IF NOT EXISTS projects (id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE);
CREATE TABLE IF NOT EXISTS uses (project TEXT REFERENCES projects(id) ON DELETE CASCADE,
 asset TEXT REFERENCES assets(id) ON DELETE CASCADE, PRIMARY KEY(project,asset));
CREATE INDEX IF NOT EXISTS catalog_recent ON assets(created);
-- A page cursor must also expire on project membership changes.
CREATE TRIGGER IF NOT EXISTS use_added AFTER INSERT ON uses BEGIN
 INSERT INTO asset_changes(asset) VALUES(NEW.asset); END;
CREATE TRIGGER IF NOT EXISTS use_removed AFTER DELETE ON uses BEGIN
 INSERT INTO asset_changes(asset) VALUES(OLD.asset); END;
CREATE TABLE IF NOT EXISTS jobs (id TEXT PRIMARY KEY, created INTEGER NOT NULL, data TEXT NOT NULL, input TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS insights (asset TEXT PRIMARY KEY REFERENCES assets(id) ON DELETE CASCADE, data TEXT NOT NULL, summary TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS film_catalog (id TEXT PRIMARY KEY, revision INTEGER NOT NULL, history TEXT NOT NULL, archived INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS shot_sets (
 asset TEXT PRIMARY KEY REFERENCES insights(asset) ON DELETE CASCADE, sha TEXT NOT NULL, engine TEXT NOT NULL,
 threshold REAL NOT NULL, vision INTEGER NOT NULL, voice INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS analysis_cache ON shot_sets(sha,engine,threshold);
CREATE TABLE IF NOT EXISTS shots (
 id TEXT PRIMARY KEY, asset TEXT NOT NULL REFERENCES shot_sets(asset) ON DELETE CASCADE,
 t0 INTEGER NOT NULL, t1 INTEGER NOT NULL, hash TEXT NOT NULL, label TEXT NOT NULL, tags TEXT NOT NULL,
 words TEXT NOT NULL, dark INTEGER NOT NULL, blur INTEGER NOT NULL, quality REAL NOT NULL,
 light REAL, sharpness REAL, motion REAL, embedding BLOB,
 CHECK(t0>=0 AND t1>t0), CHECK(embedding IS NULL OR length(embedding)=2048));
CREATE INDEX IF NOT EXISTS shot_source ON shots(asset,t0);
CREATE INDEX IF NOT EXISTS shot_duplicates ON shots(hash);
CREATE INDEX IF NOT EXISTS shot_quality ON shots(quality);
CREATE TRIGGER IF NOT EXISTS invalidate_shots AFTER UPDATE OF data ON insights BEGIN
 DELETE FROM shot_sets WHERE asset=NEW.asset; END;
CREATE TABLE IF NOT EXISTS productions (
 id TEXT PRIMARY KEY, updated INTEGER NOT NULL, session TEXT, state TEXT NOT NULL, summary TEXT NOT NULL, data TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS production_recent ON productions(updated DESC);
CREATE TABLE IF NOT EXISTS production_artifacts (
 id TEXT PRIMARY KEY, production TEXT NOT NULL REFERENCES productions(id) ON DELETE CASCADE,
 kind TEXT NOT NULL, revision INTEGER NOT NULL, data TEXT NOT NULL, ready INTEGER NOT NULL,
 UNIQUE(production,kind,revision));

CREATE TABLE IF NOT EXISTS operations (
 operation TEXT PRIMARY KEY, digest TEXT NOT NULL, created INTEGER NOT NULL,
 reply TEXT, error TEXT);
CREATE TABLE IF NOT EXISTS film_versions (
 film TEXT NOT NULL, revision INTEGER NOT NULL, stamp INTEGER NOT NULL,
 data TEXT NOT NULL, visible INTEGER NOT NULL, PRIMARY KEY (film, revision));
CREATE TABLE IF NOT EXISTS conversations (
 id TEXT PRIMARY KEY, updated INTEGER NOT NULL, title TEXT NOT NULL, data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS native_state (key TEXT PRIMARY KEY, data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS asset_changes (seq INTEGER PRIMARY KEY AUTOINCREMENT, asset TEXT NOT NULL);
CREATE TRIGGER IF NOT EXISTS assets_added AFTER INSERT ON assets BEGIN
 INSERT INTO asset_changes(asset) VALUES(NEW.id); END;
CREATE TRIGGER IF NOT EXISTS assets_changed AFTER UPDATE ON assets BEGIN
 INSERT INTO asset_changes(asset) VALUES(NEW.id); END;
CREATE TRIGGER IF NOT EXISTS assets_removed AFTER DELETE ON assets BEGIN
 INSERT INTO asset_changes(asset) VALUES(OLD.id); END;
CREATE TABLE IF NOT EXISTS cached_steps (fingerprint TEXT PRIMARY KEY, kind TEXT NOT NULL, data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS file_intents (id TEXT PRIMARY KEY, data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS film_pending (id TEXT PRIMARY KEY, revision INTEGER NOT NULL);
PRAGMA user_version=4;
-- Disposable verified video receipts. Only the catalog owner writes these.
CREATE TABLE IF NOT EXISTS final_segments(
 fingerprint TEXT PRIMARY KEY, digest TEXT NOT NULL, touched INTEGER NOT NULL);
-- Derived card metadata for the project picker. Never used to open or publish.
CREATE TABLE IF NOT EXISTS project_cards(
 film TEXT PRIMARY KEY, revision INTEGER NOT NULL, identity TEXT NOT NULL, data TEXT NOT NULL);
