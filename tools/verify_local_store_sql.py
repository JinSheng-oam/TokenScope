#!/usr/bin/env python3
"""External SQLite SQL contract smoke test. Not a replacement for cargo test."""
from pathlib import Path
import re
import sqlite3
import tempfile

ROOT = Path(__file__).resolve().parents[1]
schema_source = (ROOT/'crates/local-store/src/schema.rs').read_text()
source = '\n'.join((ROOT/'crates/local-store/src/repository'/p).read_text(encoding='utf-8') for p in ('records.rs', 'ingest/scans.rs', 'sync.rs'))
def migration(version):
    match = re.search(rf'pub const MIGRATION_{version:03d}: &str = r#"(.*?)"#;', schema_source, flags=re.S)
    assert match, f'Migration {version} source missing'
    return match.group(1)

def rust_strings(text):
    for m in re.finditer(r'"((?:[^"\\]|\\(?:\n|.))*)"', text, flags=re.S):
        v = m.group(1)
        v = re.sub(r'\\\n\s*', '', v)
        yield v

queries = list(rust_strings(source))
def sql(prefix, contains=None):
    matches = [x for x in queries if x.startswith(prefix) and (contains is None or contains in x)]
    assert matches and len(set(matches)) == 1, (prefix, contains, len(matches))
    return matches[0]

def intern(db, val):
    db.execute('INSERT OR IGNORE INTO usage_text_dict(val) VALUES(?)', (val,))
    return db.execute('SELECT id FROM usage_text_dict WHERE val=?', (val,)).fetchone()[0]

with tempfile.TemporaryDirectory(prefix='tokenscope-m03-') as td:
    path = Path(td)/'usage.db'
    db = sqlite3.connect(path)
    db.execute('PRAGMA foreign_keys=ON')
    assert db.execute('PRAGMA foreign_keys').fetchone()[0] == 1
    for version in range(1, 14):
        db.executescript(migration(version))
        db_version = 14 if version == 13 else version
        db.execute('INSERT INTO schema_migrations(version,applied_at_ms) VALUES(?,?)', (db_version, 1234 + db_version))
        db.execute(f'PRAGMA user_version={db_version}')
    assert db.execute('PRAGMA user_version').fetchone()[0] == 14
    db.execute("INSERT INTO local_identity(singleton,device_id,display_name,time_zone) VALUES(1,'dev-test-001','Dev','Asia/Shanghai')")
    owner_id = intern(db, 'dev-test-001')
    model_id = intern(db, 'gpt-6')
    price_id = intern(db, 'v1')
    db.commit()
    ck = sql('INSERT INTO source_checkpoints(')
    put = sql('INSERT INTO usage_records(')
    out = sql('INSERT INTO sync_outbox(record_id,record_revision,enqueued_at_ms) VALUES(')
    load = sql('SELECT u.record_id,d_owner.val,u.tool_id,u.scope,u.account_id,d_model.val,d_project.val,d_session.val,u.event_at_ms,', 'WHERE u.record_id=?1')
    ack = sql('DELETE FROM sync_outbox WHERE')
    def sample(tokens=100, rev=1):
        return ('f'*64,owner_id,'codex','device_local',None,model_id,None,None,1000,
                tokens,0,0,20,0,5,125,price_id,'exact',rev,'a'*64,0,10000,10000)
    db.execute('BEGIN IMMEDIATE')
    db.execute(put,sample())
    db.execute(out,('f'*64,1,10000))
    db.execute(ck,('codex','source1','file:abc',100,1,10,10,'complete'))
    db.commit()
    assert len(db.execute(load,('f'*64,)).fetchone()) == 21
    db.execute('BEGIN IMMEDIATE')
    db.execute(put,sample(30,2))
    db.execute(out,('f'*64,2,10001))
    assert db.execute(ack,('f'*64,1)).rowcount == 0
    db.commit()
    assert db.execute('SELECT input_uncached_tokens,record_revision FROM usage_records').fetchone() == (30,2)
    assert db.execute('SELECT record_revision FROM sync_outbox').fetchone() == (2,)
    # Force an outbox failure: all writes must roll back.
    db.execute("CREATE TRIGGER outbox_fail BEFORE INSERT ON sync_outbox BEGIN SELECT RAISE(ABORT,'injected'); END")
    try:
        with db:
            db.execute(put,('a'*64,)+sample()[1:])
            db.execute(out,('a'*64,1,10002))
            db.execute(ck,('codex','source2','file:2',100,1,12,12,'complete'))
        assert False, 'failure should raise'
    except sqlite3.DatabaseError as e:
        assert 'injected' in str(e)
    assert db.execute("SELECT count(*) FROM usage_records WHERE record_id=?",('a'*64,)).fetchone()[0] == 0
    assert db.execute("SELECT count(*) FROM source_checkpoints WHERE source_key='source2'").fetchone()[0] == 0
    assert db.execute('PRAGMA foreign_key_check').fetchall() == []
    # SQLite's online VACUUM INTO snapshot includes committed WAL state.
    backup = Path(td)/'backup.db'
    db.execute('VACUUM INTO ?', (str(backup),))
    snapshot=sqlite3.connect(backup)
    assert snapshot.execute('SELECT input_uncached_tokens,record_revision FROM usage_records').fetchone() == (30,2)
    assert snapshot.execute('SELECT record_revision FROM sync_outbox').fetchone() == (2,)
    snapshot.close()
    db.close()
    db = sqlite3.connect(path)
    assert db.execute('PRAGMA user_version').fetchone()[0] == 14
    assert db.execute('SELECT record_revision FROM sync_outbox').fetchone() == (2,)
    db.close()
print('PASS: schema, writer SQL, revision replace, CAS ack, rollback, foreign keys, online backup, file reopen')
