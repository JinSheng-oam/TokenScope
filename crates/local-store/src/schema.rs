//! Schema v1 is append-only at the migration layer. No destructive schema reset.

pub const VERSION: i64 = 14;
pub const MIGRATION_001: &str = r#"
CREATE TABLE schema_migrations (
  version INTEGER PRIMARY KEY,
  applied_at_ms INTEGER NOT NULL
);
CREATE TABLE local_identity (
  singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
  device_id TEXT NOT NULL UNIQUE,
  display_name TEXT NOT NULL,
  time_zone TEXT NOT NULL,
  next_local_seq INTEGER NOT NULL DEFAULT 1 CHECK(next_local_seq > 0)
);
CREATE TABLE source_checkpoints (
  tool_id TEXT NOT NULL,
  source_key TEXT NOT NULL,
  source_fingerprint TEXT NOT NULL,
  read_offset INTEGER NOT NULL DEFAULT 0 CHECK(read_offset >= 0),
  parser_version INTEGER NOT NULL CHECK(parser_version > 0),
  last_scan_ms INTEGER NOT NULL,
  last_complete_scan_ms INTEGER,
  last_status TEXT NOT NULL CHECK(last_status IN ('complete','partial','degraded')),
  PRIMARY KEY(tool_id, source_key)
);
CREATE TABLE usage_records (
  record_id TEXT PRIMARY KEY,
  owner_device_id TEXT NOT NULL,
  tool_id TEXT NOT NULL,
  scope TEXT NOT NULL CHECK(scope IN ('device_local','account_global','unknown')),
  account_id TEXT,
  model_id TEXT,
  project_id TEXT,
  session_id TEXT,
  event_at_ms INTEGER,
  input_uncached_tokens INTEGER NOT NULL DEFAULT 0 CHECK(input_uncached_tokens >= 0),
  cache_read_tokens INTEGER NOT NULL DEFAULT 0 CHECK(cache_read_tokens >= 0),
  cache_write_tokens INTEGER NOT NULL DEFAULT 0 CHECK(cache_write_tokens >= 0),
  output_tokens INTEGER NOT NULL DEFAULT 0 CHECK(output_tokens >= 0),
  unclassified_tokens INTEGER NOT NULL DEFAULT 0 CHECK(unclassified_tokens >= 0),
  reasoning_tokens INTEGER CHECK(reasoning_tokens >= 0 AND reasoning_tokens <= output_tokens),
  estimated_cost_microusd INTEGER CHECK(estimated_cost_microusd >= 0),
  price_version TEXT,
  precision TEXT NOT NULL CHECK(precision IN ('exact','aggregate','estimated','unknown')),
  record_revision INTEGER NOT NULL CHECK(record_revision > 0),
  payload_hash TEXT NOT NULL,
  is_deleted INTEGER NOT NULL DEFAULT 0 CHECK(is_deleted IN (0,1)),
  observed_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);
CREATE INDEX ix_usage_device_time ON usage_records(owner_device_id,event_at_ms);
CREATE INDEX ix_usage_tool_time ON usage_records(tool_id,event_at_ms);
CREATE INDEX ix_usage_account ON usage_records(account_id,scope);
CREATE TABLE record_sources (
  record_id TEXT NOT NULL,
  tool_id TEXT NOT NULL,
  source_key TEXT NOT NULL,
  PRIMARY KEY(record_id,tool_id,source_key),
  FOREIGN KEY (record_id) REFERENCES usage_records(record_id) ON DELETE RESTRICT
);
CREATE INDEX ix_record_sources_source ON record_sources(tool_id,source_key);
CREATE TABLE sync_outbox (
  record_id TEXT PRIMARY KEY,
  record_revision INTEGER NOT NULL CHECK(record_revision > 0),
  enqueued_at_ms INTEGER NOT NULL,
  attempts INTEGER NOT NULL DEFAULT 0 CHECK(attempts >= 0),
  last_error TEXT,
  FOREIGN KEY (record_id) REFERENCES usage_records(record_id) ON DELETE RESTRICT
);
CREATE INDEX ix_outbox_queue ON sync_outbox(enqueued_at_ms, record_id);
CREATE TABLE remote_usage_cache (
  owner_device_id TEXT NOT NULL,
  record_id TEXT NOT NULL,
  record_revision INTEGER NOT NULL CHECK(record_revision > 0),
  payload_json TEXT NOT NULL,
  is_deleted INTEGER NOT NULL CHECK(is_deleted IN (0,1)),
  server_change_seq INTEGER NOT NULL CHECK(server_change_seq >= 0),
  PRIMARY KEY(owner_device_id,record_id)
);
CREATE INDEX ix_remote_owner ON remote_usage_cache(owner_device_id);
CREATE TABLE sync_state (
  singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
  hub_url TEXT,
  last_pull_seq INTEGER NOT NULL DEFAULT 0 CHECK(last_pull_seq >= 0),
  last_push_ms INTEGER,
  last_pull_ms INTEGER,
  last_error TEXT
);
INSERT INTO sync_state(singleton) VALUES (1);
"#;

// M0-09: activity and quota are observations, NOT usage events.
// Neither table is attached to sync_outbox, preventing accidental upload.
pub const MIGRATION_002: &str = r#"
CREATE TABLE antigravity_activity_sources (
  source_key TEXT PRIMARY KEY,
  known_turns INTEGER NOT NULL CHECK(known_turns >= 0),
  unknown_turns INTEGER NOT NULL CHECK(unknown_turns >= 0),
  observed_at_ms INTEGER NOT NULL
);
CREATE TABLE antigravity_model_activity (
  source_key TEXT NOT NULL,
  model_id TEXT NOT NULL,
  response_count INTEGER NOT NULL CHECK(response_count > 0),
  PRIMARY KEY(source_key, model_id),
  FOREIGN KEY(source_key) REFERENCES antigravity_activity_sources(source_key) ON DELETE CASCADE
);
CREATE INDEX ix_antigravity_model_activity_model ON antigravity_model_activity(model_id);
CREATE TABLE antigravity_quota_snapshots (
  source_id TEXT NOT NULL,
  pool_id TEXT NOT NULL,
  window_id TEXT NOT NULL CHECK(window_id IN ('five_hour','weekly','daily','other')),
  remaining_basis_points INTEGER CHECK(remaining_basis_points BETWEEN 0 AND 10000),
  reset_at_ms INTEGER,
  observed_at_ms INTEGER NOT NULL CHECK(observed_at_ms >= 0),
  received_at_ms INTEGER NOT NULL CHECK(received_at_ms >= 0),
  PRIMARY KEY(source_id,pool_id,window_id)
);
CREATE INDEX ix_antigravity_quota_age ON antigravity_quota_snapshots(observed_at_ms);
"#;

// M1-04: durable retry scheduling and explicit conflict quarantine.
// Deferred and blocked rows remain visible; only due, non-blocked rows are uploaded.
pub const MIGRATION_003: &str = r#"
ALTER TABLE sync_outbox ADD COLUMN next_attempt_at_ms INTEGER NOT NULL DEFAULT 0 CHECK(next_attempt_at_ms >= 0);
ALTER TABLE sync_outbox ADD COLUMN blocked_at_ms INTEGER CHECK(blocked_at_ms IS NULL OR blocked_at_ms >= 0);
CREATE INDEX ix_outbox_due ON sync_outbox(blocked_at_ms,next_attempt_at_ms,enqueued_at_ms,record_id);
ALTER TABLE sync_state ADD COLUMN last_attempt_ms INTEGER;
ALTER TABLE sync_state ADD COLUMN last_success_ms INTEGER;
ALTER TABLE sync_state ADD COLUMN last_status TEXT NOT NULL DEFAULT 'never' CHECK(last_status IN ('never','idle','success','deferred','blocked','auth_required','error'));
"#;

pub const MIGRATION_004: &str = r#"
ALTER TABLE remote_usage_cache ADD COLUMN payload_hash TEXT NOT NULL DEFAULT '';
CREATE INDEX ix_remote_device_seq ON remote_usage_cache(owner_device_id,server_change_seq);
"#;

// Codex plan quota is a local observation, never usage or sync data.
pub const MIGRATION_005: &str = r#"
CREATE TABLE codex_quota_snapshots (
  source_id TEXT NOT NULL,
  pool_id TEXT NOT NULL,
  window_duration_minutes INTEGER NOT NULL CHECK(window_duration_minutes > 0),
  remaining_basis_points INTEGER CHECK(remaining_basis_points BETWEEN 0 AND 10000),
  reset_at_ms INTEGER CHECK(reset_at_ms IS NULL OR reset_at_ms >= 0),
  observed_at_ms INTEGER NOT NULL CHECK(observed_at_ms >= 0),
  received_at_ms INTEGER NOT NULL CHECK(received_at_ms >= 0),
  PRIMARY KEY(source_id,pool_id,window_duration_minutes)
);
CREATE INDEX ix_codex_quota_age ON codex_quota_snapshots(observed_at_ms);
"#;

// Display-only session labels. They never enter usage records, the outbox or
// Hub sync payloads; deleting them only affects how the desktop lists sessions.
pub const MIGRATION_006: &str = r#"
CREATE TABLE session_names (
  session_id TEXT PRIMARY KEY,
  tool_id TEXT NOT NULL,
  name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 200),
  updated_at_ms INTEGER NOT NULL CHECK(updated_at_ms >= 0)
);
"#;

// M0-13: persisted local session exclusions and safe missing-source detection.
// Suppressions prevent manual deletions from being re-imported. Missing-source
// candidates require repeated complete inventories before usage is tombstoned.
pub const MIGRATION_007: &str = r#"
CREATE TABLE session_suppressions (
  tool_id TEXT NOT NULL,
  session_id TEXT NOT NULL CHECK(length(session_id) BETWEEN 1 AND 1024),
  deleted_at_ms INTEGER NOT NULL CHECK(deleted_at_ms >= 0),
  PRIMARY KEY(tool_id,session_id)
);
CREATE TABLE missing_source_candidates (
  tool_id TEXT NOT NULL,
  source_key TEXT NOT NULL CHECK(length(source_key) BETWEEN 1 AND 1024),
  first_missing_at_ms INTEGER NOT NULL CHECK(first_missing_at_ms >= 0),
  last_missing_at_ms INTEGER NOT NULL CHECK(last_missing_at_ms >= first_missing_at_ms),
  scan_count INTEGER NOT NULL CHECK(scan_count > 0),
  tombstoned_at_ms INTEGER CHECK(tombstoned_at_ms IS NULL OR tombstoned_at_ms >= first_missing_at_ms),
  PRIMARY KEY(tool_id,source_key)
);
CREATE TABLE empty_source_candidates (
  tool_id TEXT NOT NULL,
  source_key TEXT NOT NULL CHECK(length(source_key) BETWEEN 1 AND 1024),
  first_empty_at_ms INTEGER NOT NULL CHECK(first_empty_at_ms >= 0),
  last_empty_at_ms INTEGER NOT NULL CHECK(last_empty_at_ms >= first_empty_at_ms),
  scan_count INTEGER NOT NULL CHECK(scan_count > 0),
  PRIMARY KEY(tool_id,source_key)
);
"#;

pub const MIGRATION_008: &str = r#"
CREATE TABLE webdav_sync_cursors (
  remote_device_id TEXT PRIMARY KEY,
  last_batch_seq INTEGER NOT NULL DEFAULT 0 CHECK(last_batch_seq >= 0),
  updated_at_ms INTEGER NOT NULL CHECK(updated_at_ms >= 0)
);
"#;

// Revisions separate usage/labels from volatile health/quota observations.
// No usage rows are rewritten by this migration.
pub const MIGRATION_009: &str = r#"
CREATE TABLE dashboard_revisions (
 singleton INTEGER PRIMARY KEY CHECK(singleton=1),
 full_revision INTEGER NOT NULL DEFAULT 0,
 observation_revision INTEGER NOT NULL DEFAULT 0
);
INSERT INTO dashboard_revisions(singleton) VALUES(1);
CREATE INDEX ix_remote_event ON remote_usage_cache(json_extract(payload_json,'$.event_at_ms'))
 WHERE is_deleted=0 AND json_extract(payload_json,'$.scope')='device_local';
CREATE TRIGGER dashboard_usage_records_insert AFTER INSERT ON usage_records
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_usage_records_update AFTER UPDATE ON usage_records WHEN OLD.payload_hash IS NOT NEW.payload_hash OR OLD.is_deleted IS NOT NEW.is_deleted
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_usage_records_delete AFTER DELETE ON usage_records
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_remote_usage_cache_insert AFTER INSERT ON remote_usage_cache
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_remote_usage_cache_update AFTER UPDATE ON remote_usage_cache WHEN OLD.payload_hash IS NOT NEW.payload_hash OR OLD.record_revision IS NOT NEW.record_revision
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_remote_usage_cache_delete AFTER DELETE ON remote_usage_cache
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_session_names_insert AFTER INSERT ON session_names
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_session_names_update AFTER UPDATE ON session_names WHEN OLD.name IS NOT NEW.name OR OLD.tool_id IS NOT NEW.tool_id
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_session_names_delete AFTER DELETE ON session_names
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_record_sources_insert AFTER INSERT ON record_sources
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_record_sources_update AFTER UPDATE ON record_sources
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_record_sources_delete AFTER DELETE ON record_sources
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_local_identity_insert AFTER INSERT ON local_identity
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_local_identity_update AFTER UPDATE ON local_identity WHEN OLD.display_name IS NOT NEW.display_name OR OLD.time_zone IS NOT NEW.time_zone
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_local_identity_delete AFTER DELETE ON local_identity
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_antigravity_activity_sources_insert AFTER INSERT ON antigravity_activity_sources
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_antigravity_activity_sources_update AFTER UPDATE ON antigravity_activity_sources WHEN OLD.known_turns IS NOT NEW.known_turns OR OLD.unknown_turns IS NOT NEW.unknown_turns
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_antigravity_activity_sources_delete AFTER DELETE ON antigravity_activity_sources
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_antigravity_model_activity_insert AFTER INSERT ON antigravity_model_activity
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_antigravity_model_activity_update AFTER UPDATE ON antigravity_model_activity WHEN OLD.response_count IS NOT NEW.response_count
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_antigravity_model_activity_delete AFTER DELETE ON antigravity_model_activity
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_source_checkpoints_insert AFTER INSERT ON source_checkpoints
 BEGIN UPDATE dashboard_revisions SET observation_revision=observation_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_source_checkpoints_update AFTER UPDATE ON source_checkpoints
 BEGIN UPDATE dashboard_revisions SET observation_revision=observation_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_source_checkpoints_delete AFTER DELETE ON source_checkpoints
 BEGIN UPDATE dashboard_revisions SET observation_revision=observation_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_codex_quota_snapshots_insert AFTER INSERT ON codex_quota_snapshots
 BEGIN UPDATE dashboard_revisions SET observation_revision=observation_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_codex_quota_snapshots_update AFTER UPDATE ON codex_quota_snapshots
 BEGIN UPDATE dashboard_revisions SET observation_revision=observation_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_codex_quota_snapshots_delete AFTER DELETE ON codex_quota_snapshots
 BEGIN UPDATE dashboard_revisions SET observation_revision=observation_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_antigravity_quota_snapshots_insert AFTER INSERT ON antigravity_quota_snapshots
 BEGIN UPDATE dashboard_revisions SET observation_revision=observation_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_antigravity_quota_snapshots_update AFTER UPDATE ON antigravity_quota_snapshots
 BEGIN UPDATE dashboard_revisions SET observation_revision=observation_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_antigravity_quota_snapshots_delete AFTER DELETE ON antigravity_quota_snapshots
 BEGIN UPDATE dashboard_revisions SET observation_revision=observation_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_sync_state_insert AFTER INSERT ON sync_state
 BEGIN UPDATE dashboard_revisions SET observation_revision=observation_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_sync_state_update AFTER UPDATE ON sync_state
 BEGIN UPDATE dashboard_revisions SET observation_revision=observation_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_sync_state_delete AFTER DELETE ON sync_state
 BEGIN UPDATE dashboard_revisions SET observation_revision=observation_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_sync_outbox_insert AFTER INSERT ON sync_outbox
 BEGIN UPDATE dashboard_revisions SET observation_revision=observation_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_sync_outbox_update AFTER UPDATE ON sync_outbox
 BEGIN UPDATE dashboard_revisions SET observation_revision=observation_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_sync_outbox_delete AFTER DELETE ON sync_outbox
 BEGIN UPDATE dashboard_revisions SET observation_revision=observation_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_webdav_sync_cursors_insert AFTER INSERT ON webdav_sync_cursors
 BEGIN UPDATE dashboard_revisions SET observation_revision=observation_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_webdav_sync_cursors_update AFTER UPDATE ON webdav_sync_cursors
 BEGIN UPDATE dashboard_revisions SET observation_revision=observation_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_webdav_sync_cursors_delete AFTER DELETE ON webdav_sync_cursors
 BEGIN UPDATE dashboard_revisions SET observation_revision=observation_revision+1 WHERE singleton=1; END;
"#;

// Public model prices are local reference snapshots. They are not user data and
// never enter usage sync; each usage record keeps the immutable version used.
pub const MIGRATION_010: &str = r#"
CREATE TABLE model_price_catalogs (
  price_version TEXT PRIMARY KEY CHECK(length(price_version) BETWEEN 1 AND 128),
  fetched_at_ms INTEGER NOT NULL CHECK(fetched_at_ms >= 0),
  model_count INTEGER NOT NULL CHECK(model_count > 0)
);
CREATE TABLE model_price_rates (
  price_version TEXT NOT NULL,
  provider_id TEXT NOT NULL CHECK(length(provider_id) BETWEEN 1 AND 128),
  model_id TEXT NOT NULL CHECK(length(model_id) BETWEEN 1 AND 256),
  input_rate_nanos INTEGER CHECK(input_rate_nanos >= 0),
  output_rate_nanos INTEGER CHECK(output_rate_nanos >= 0),
  cache_read_rate_nanos INTEGER CHECK(cache_read_rate_nanos >= 0),
  cache_write_rate_nanos INTEGER CHECK(cache_write_rate_nanos >= 0),
  reasoning_rate_nanos INTEGER CHECK(reasoning_rate_nanos >= 0),
  PRIMARY KEY(price_version,provider_id,model_id),
  FOREIGN KEY(price_version) REFERENCES model_price_catalogs(price_version) ON DELETE RESTRICT
);
CREATE TABLE model_price_state (
  singleton INTEGER PRIMARY KEY CHECK(singleton=1),
  active_version TEXT,
  etag TEXT,
  last_attempt_ms INTEGER CHECK(last_attempt_ms >= 0),
  last_success_ms INTEGER CHECK(last_success_ms >= 0),
  FOREIGN KEY(active_version) REFERENCES model_price_catalogs(price_version) ON DELETE RESTRICT
);
INSERT INTO model_price_state(singleton) VALUES(1);
"#;

pub const MIGRATION_011: &str = r#"
CREATE TABLE antigravity_dated_unmeasured_activity (
  source_key TEXT NOT NULL,
  model_id TEXT NOT NULL,
  event_at_ms INTEGER NOT NULL CHECK(event_at_ms >= 0),
  response_count INTEGER NOT NULL CHECK(response_count > 0),
  PRIMARY KEY(source_key, model_id, event_at_ms),
  FOREIGN KEY(source_key, model_id) REFERENCES antigravity_model_activity(source_key, model_id) ON DELETE CASCADE
);
CREATE INDEX ix_antigravity_dated_unmeasured_time ON antigravity_dated_unmeasured_activity(event_at_ms);
"#;

pub const MIGRATION_012: &str = r#"
CREATE INDEX IF NOT EXISTS ix_usage_device_scope_deleted_time
  ON usage_records(owner_device_id, scope, is_deleted, event_at_ms);
CREATE INDEX IF NOT EXISTS ix_usage_device_scope_deleted_session
  ON usage_records(owner_device_id, scope, is_deleted, session_id, tool_id, model_id, event_at_ms);
"#;

// Schema v14: shrink storage without losing data or invariants.
// - Drop redundant prefix indexes (`ix_remote_owner`, `ix_usage_device_time`)
//   and make `ix_usage_account` partial (`WHERE account_id IS NOT NULL`).
// - Dictionary-encode repeated long text columns on `usage_records` while
//   keeping `record_id`, `tool_id`, `scope`, `account_id`, `precision`, and
//   `payload_hash` as TEXT so all domain CHECK constraints stay intact.
// - Normalize `record_sources` with `source_keys` + `WITHOUT ROWID`.
pub const MIGRATION_013: &str = r#"
DROP INDEX IF EXISTS ix_remote_owner;
DROP INDEX IF EXISTS ix_usage_device_time;
DROP INDEX IF EXISTS ix_usage_account;

CREATE TABLE usage_text_dict (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  val TEXT NOT NULL UNIQUE
);

INSERT OR IGNORE INTO usage_text_dict(val)
  SELECT DISTINCT owner_device_id FROM usage_records;
INSERT OR IGNORE INTO usage_text_dict(val)
  SELECT DISTINCT model_id FROM usage_records WHERE model_id IS NOT NULL;
INSERT OR IGNORE INTO usage_text_dict(val)
  SELECT DISTINCT project_id FROM usage_records WHERE project_id IS NOT NULL;
INSERT OR IGNORE INTO usage_text_dict(val)
  SELECT DISTINCT session_id FROM usage_records WHERE session_id IS NOT NULL;
INSERT OR IGNORE INTO usage_text_dict(val)
  SELECT DISTINCT price_version FROM usage_records WHERE price_version IS NOT NULL;

CREATE TABLE usage_records_new (
  record_id TEXT PRIMARY KEY,
  owner_dict_id INTEGER NOT NULL,
  tool_id TEXT NOT NULL,
  scope TEXT NOT NULL CHECK(scope IN ('device_local','account_global','unknown')),
  account_id TEXT,
  model_dict_id INTEGER,
  project_dict_id INTEGER,
  session_dict_id INTEGER,
  event_at_ms INTEGER,
  input_uncached_tokens INTEGER NOT NULL DEFAULT 0 CHECK(input_uncached_tokens >= 0),
  cache_read_tokens INTEGER NOT NULL DEFAULT 0 CHECK(cache_read_tokens >= 0),
  cache_write_tokens INTEGER NOT NULL DEFAULT 0 CHECK(cache_write_tokens >= 0),
  output_tokens INTEGER NOT NULL DEFAULT 0 CHECK(output_tokens >= 0),
  unclassified_tokens INTEGER NOT NULL DEFAULT 0 CHECK(unclassified_tokens >= 0),
  reasoning_tokens INTEGER CHECK(reasoning_tokens >= 0 AND reasoning_tokens <= output_tokens),
  estimated_cost_microusd INTEGER CHECK(estimated_cost_microusd >= 0),
  price_version_dict_id INTEGER,
  precision TEXT NOT NULL CHECK(precision IN ('exact','aggregate','estimated','unknown')),
  record_revision INTEGER NOT NULL CHECK(record_revision > 0),
  payload_hash TEXT NOT NULL,
  is_deleted INTEGER NOT NULL DEFAULT 0 CHECK(is_deleted IN (0,1)),
  observed_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  FOREIGN KEY (owner_dict_id) REFERENCES usage_text_dict(id) ON DELETE RESTRICT,
  FOREIGN KEY (model_dict_id) REFERENCES usage_text_dict(id) ON DELETE RESTRICT,
  FOREIGN KEY (project_dict_id) REFERENCES usage_text_dict(id) ON DELETE RESTRICT,
  FOREIGN KEY (session_dict_id) REFERENCES usage_text_dict(id) ON DELETE RESTRICT,
  FOREIGN KEY (price_version_dict_id) REFERENCES usage_text_dict(id) ON DELETE RESTRICT
);

INSERT INTO usage_records_new(
  record_id,owner_dict_id,tool_id,scope,account_id,model_dict_id,project_dict_id,session_dict_id,
  event_at_ms,input_uncached_tokens,cache_read_tokens,cache_write_tokens,output_tokens,
  unclassified_tokens,reasoning_tokens,estimated_cost_microusd,price_version_dict_id,precision,
  record_revision,payload_hash,is_deleted,observed_at_ms,updated_at_ms
)
SELECT
  u.record_id,d_owner.id,u.tool_id,u.scope,u.account_id,d_model.id,d_project.id,d_session.id,
  u.event_at_ms,u.input_uncached_tokens,u.cache_read_tokens,u.cache_write_tokens,u.output_tokens,
  u.unclassified_tokens,u.reasoning_tokens,u.estimated_cost_microusd,d_price.id,u.precision,
  u.record_revision,u.payload_hash,u.is_deleted,u.observed_at_ms,u.updated_at_ms
FROM usage_records u
JOIN usage_text_dict d_owner ON d_owner.val = u.owner_device_id
LEFT JOIN usage_text_dict d_model ON d_model.val = u.model_id
LEFT JOIN usage_text_dict d_project ON d_project.val = u.project_id
LEFT JOIN usage_text_dict d_session ON d_session.val = u.session_id
LEFT JOIN usage_text_dict d_price ON d_price.val = u.price_version;

DROP TABLE usage_records;
ALTER TABLE usage_records_new RENAME TO usage_records;

CREATE INDEX ix_usage_tool_time ON usage_records(tool_id,event_at_ms);
CREATE INDEX ix_usage_account ON usage_records(account_id,scope) WHERE account_id IS NOT NULL;
CREATE INDEX ix_usage_device_scope_deleted_time
  ON usage_records(owner_dict_id,scope,is_deleted,event_at_ms);
CREATE INDEX ix_usage_device_scope_deleted_session
  ON usage_records(owner_dict_id,scope,is_deleted,session_dict_id,tool_id,model_dict_id,event_at_ms);

CREATE TRIGGER dashboard_usage_records_insert AFTER INSERT ON usage_records
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_usage_records_update AFTER UPDATE ON usage_records WHEN OLD.payload_hash IS NOT NEW.payload_hash OR OLD.is_deleted IS NOT NEW.is_deleted
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_usage_records_delete AFTER DELETE ON usage_records
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;

CREATE TABLE source_keys (
  source_id INTEGER PRIMARY KEY AUTOINCREMENT,
  tool_id TEXT NOT NULL,
  source_key TEXT NOT NULL,
  UNIQUE(tool_id, source_key)
);

INSERT INTO source_keys(tool_id, source_key)
  SELECT DISTINCT tool_id, source_key FROM record_sources;

CREATE TABLE record_sources_new (
  source_id INTEGER NOT NULL,
  record_id TEXT NOT NULL,
  PRIMARY KEY(source_id, record_id),
  FOREIGN KEY (source_id) REFERENCES source_keys(source_id) ON DELETE RESTRICT,
  FOREIGN KEY (record_id) REFERENCES usage_records(record_id) ON DELETE RESTRICT
) WITHOUT ROWID;

INSERT INTO record_sources_new(source_id, record_id)
SELECT sk.source_id, rs.record_id
FROM record_sources rs
JOIN source_keys sk ON sk.tool_id = rs.tool_id AND sk.source_key = rs.source_key;

DROP TABLE record_sources;
ALTER TABLE record_sources_new RENAME TO record_sources;

CREATE INDEX ix_record_sources_record ON record_sources(record_id);

CREATE TRIGGER dashboard_record_sources_insert AFTER INSERT ON record_sources
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_record_sources_update AFTER UPDATE ON record_sources
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
CREATE TRIGGER dashboard_record_sources_delete AFTER DELETE ON record_sources
 BEGIN UPDATE dashboard_revisions SET full_revision=full_revision+1 WHERE singleton=1; END;
"#;
