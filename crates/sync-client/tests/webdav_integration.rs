use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::Duration,
};

use tokenscope_core_domain::RevisionedRecord;
use tokenscope_local_store::LocalStore;
use tokenscope_sync_client::webdav::{
    migrate_webdav_server_data, sync_webdav_cycle, sync_webdav_pull, WebDavBatchFile, WebDavClient,
    WebDavCredentials, WebDavDeviceInfo, WebDavUrl,
};
use zeroize::Zeroizing;

#[test]
fn webdav_sync_cycle_roundtrip_with_mock_server() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx_done, rx_done) = mpsc::channel();
    let (tx_collections, rx_collections) = mpsc::channel();

    // Prepare a valid remote record
    let fixture = include_str!("../../../fixtures/domain/canonical-record-v1.json");
    let mut canonical: RevisionedRecord = serde_json::from_str(fixture).unwrap();
    canonical.record.owner_device_id = "dev-remote".into();
    let valid_remote_record = RevisionedRecord::from_store(canonical.record, 1).unwrap();

    let batch_file = WebDavBatchFile {
        protocol_version: 1,
        batch_id: "batch-1".into(),
        device_id: "dev-remote".into(),
        batch_seq: 1,
        records: vec![valid_remote_record],
    };
    let batch_json = serde_json::to_string(&batch_file).unwrap();

    thread::spawn(move || {
        // Handle mock requests from the client
        for stream in listener.incoming() {
            let mut stream = match stream {
                Ok(s) => s,
                Err(_) => break,
            };
            let mut request = Vec::new();
            let mut buf = [0u8; 4096];
            let header_end = loop {
                let n = stream.read(&mut buf).unwrap();
                assert_ne!(n, 0, "connection closed before request headers");
                request.extend_from_slice(&buf[..n]);
                if let Some(pos) = request.windows(4).position(|part| part == b"\r\n\r\n") {
                    break pos + 4;
                }
            };
            let content_length = String::from_utf8_lossy(&request[..header_end])
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                .map(|(_, value)| value.trim().parse::<usize>().unwrap())
                .unwrap_or(0);
            while request.len() < header_end + content_length {
                let n = stream.read(&mut buf).unwrap();
                assert_ne!(n, 0, "connection closed before request body");
                request.extend_from_slice(&buf[..n]);
            }
            let req = String::from_utf8_lossy(&request[..header_end]);

            if req.starts_with("MKCOL") {
                tx_collections
                    .send(req.lines().next().unwrap().to_owned())
                    .unwrap();
                let _ = stream.write_all(
                    b"HTTP/1.1 201 Created\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
                );
            } else if req.starts_with("PUT") {
                let _ = stream.write_all(
                    b"HTTP/1.1 204 No Content\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
                );
            } else if req.starts_with("GET /dav/sync/devices/dev-local.json")
                || req.starts_with("GET /dav/sync/data/dev-local/manifest.json")
            {
                let _ = stream.write_all(
                    b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
                );
            } else if req.starts_with("PROPFIND /dav/sync/devices/") {
                let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<D:multistatus xmlns:D="DAV:">
  <D:response>
    <D:href>/dav/sync/devices/</D:href>
    <D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat>
  </D:response>
  <D:response>
    <D:href>/dav/sync/devices/dev-remote.json</D:href>
    <D:propstat><D:prop><D:resourcetype/></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat>
  </D:response>
</D:multistatus>"#;
                let resp = format!(
                    "HTTP/1.1 207 Multi-Status\r\nConnection: close\r\nContent-Type: application/xml\r\nContent-Length: {}\r\n\r\n{}",
                    xml.len(),
                    xml
                );
                let _ = stream.write_all(resp.as_bytes());
            } else if req.starts_with("GET /dav/sync/devices/dev-remote.json") {
                let info = r#"{
  "device_id": "dev-remote",
  "display_name": "MacBook Pro",
  "os_name": "macos",
  "app_version": "0.1.0",
  "time_zone": "Asia/Shanghai",
  "created_at_ms": 1000,
  "last_seen_ms": 2000
}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    info.len(),
                    info
                );
                let _ = stream.write_all(resp.as_bytes());
            } else if req.starts_with("GET /dav/sync/data/dev-remote/manifest.json") {
                let manifest = r#"{
  "protocol_version": 1,
  "device_id": "dev-remote",
  "last_batch_seq": 1,
  "updated_at_ms": 2000,
  "batches": [
    {
      "batch_seq": 1,
      "batch_id": "batch-1",
      "count": 1,
      "file_name": "batch_000001.json",
      "created_at_ms": 2000
    }
  ]
}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    manifest.len(),
                    manifest
                );
                let _ = stream.write_all(resp.as_bytes());
            } else if req.starts_with("GET /dav/sync/data/dev-remote/batch_000001.json") {
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    batch_json.len(),
                    batch_json
                );
                let _ = stream.write_all(resp.as_bytes());
            } else {
                let _ = stream.write_all(
                    b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
                );
            }

            if rx_done.try_recv().is_ok() {
                break;
            }
        }
    });

    let mut store = LocalStore::open_in_memory().unwrap();
    store
        .init_identity(&tokenscope_local_store::LocalIdentity {
            device_id: "dev-local".into(),
            display_name: "Desktop-PC".into(),
            time_zone: "UTC".into(),
        })
        .unwrap();
    let local_fixture: RevisionedRecord = serde_json::from_str(fixture).unwrap();
    let local_records = (0..2)
        .map(|index| {
            let mut record = local_fixture.record.clone();
            record.owner_device_id = "dev-local".into();
            record.tool_id = "codex".into();
            record.record_id = tokenscope_core_domain::stable_record_id(
                "codex",
                b"local",
                format!("{index}").as_bytes(),
            )
            .unwrap();
            record
        })
        .collect::<Vec<_>>();
    let checkpoint = tokenscope_local_store::SourceCheckpoint {
        tool_id: "codex".into(),
        source_key: "local".into(),
        source_fingerprint: "test".into(),
        read_offset: 1,
        parser_version: 1,
        last_scan_ms: 100,
        last_complete_scan_ms: Some(100),
        last_status: "complete".into(),
    };
    store
        .apply_scan(None, &checkpoint, &local_records, 100, false)
        .unwrap();

    let raw_url = format!("http://127.0.0.1:{port}/dav/sync");
    let url = WebDavUrl::parse(&raw_url).unwrap();
    let credentials = WebDavCredentials {
        username: "testuser".into(),
        password: Zeroizing::new("testpass".into()),
    };
    let client = WebDavClient::new(url, credentials).unwrap();

    let dev_info = WebDavDeviceInfo {
        device_id: "dev-local".into(),
        display_name: "Desktop-PC".into(),
        os_name: "windows".into(),
        app_version: "0.1.0".into(),
        time_zone: "UTC".into(),
        created_at_ms: 1000,
        last_seen_ms: 1000,
    };

    let (report, devices) = sync_webdav_cycle(&client, &mut store, &dev_info).unwrap();
    assert_eq!(
        rx_collections.try_iter().collect::<Vec<_>>(),
        [
            "MKCOL /dav/sync/devices/ HTTP/1.1",
            "MKCOL /dav/sync/data/ HTTP/1.1",
            "MKCOL /dav/sync/data/dev-local/ HTTP/1.1",
        ]
    );
    assert_eq!(report.pulled_records, 1);
    assert_eq!(report.pulled_batches, 1);
    assert_eq!(report.uploaded_records, 2);
    assert!(store.pending_outbox(200).unwrap().is_empty());
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].device_id, "dev-remote");
    assert_eq!(devices[0].display_name, "MacBook Pro");

    // Remote record should now be in local store!
    let totals = store
        .remote_usage_totals(Some("dev-remote"), None, None)
        .unwrap();
    assert_eq!(totals.record_count, 1);
    assert_eq!(totals.input_tokens, 100);
    assert_eq!(totals.output_tokens, 50);

    let _ = tx_done.send(());
}

#[test]
fn missing_or_inconsistent_remote_batch_is_retried_without_skipping() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let mode = Arc::new(AtomicU8::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));

    let fixture = include_str!("../../../fixtures/domain/canonical-record-v1.json");
    let mut record: RevisionedRecord = serde_json::from_str(fixture).unwrap();
    record.record.owner_device_id = "dev-remote".into();
    let first = RevisionedRecord::from_store(record.record.clone(), 1).unwrap();
    record.record.record_id =
        tokenscope_core_domain::stable_record_id("codex", b"remote", b"second").unwrap();
    let second = RevisionedRecord::from_store(record.record, 1).unwrap();
    let batch = |seq, record| WebDavBatchFile {
        protocol_version: 1,
        batch_id: format!("batch-{seq}"),
        device_id: "dev-remote".into(),
        batch_seq: seq,
        records: vec![record],
    };
    let first_batch = batch(1, first);
    let second_batch = batch(2, second);

    let worker_mode = Arc::clone(&mode);
    let worker_stop = Arc::clone(&stop);
    let worker_requests = Arc::clone(&requests);
    let worker = thread::spawn(move || {
        while !worker_stop.load(Ordering::Acquire) {
            let (mut stream, _) = match listener.accept() {
                Ok(connection) => connection,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                }
                Err(error) => panic!("mock WebDAV listener failed: {error}"),
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = Vec::new();
            let mut buffer = [0; 4096];
            let header_end = loop {
                let count = stream.read(&mut buffer).unwrap();
                assert_ne!(count, 0);
                request.extend_from_slice(&buffer[..count]);
                if let Some(pos) = request.windows(4).position(|part| part == b"\r\n\r\n") {
                    break pos + 4;
                }
            };
            let headers = String::from_utf8_lossy(&request[..header_end]);
            let content_length = headers
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                .map(|(_, value)| value.trim().parse::<usize>().unwrap())
                .unwrap_or(0);
            let first_line = headers.lines().next().unwrap().to_owned();
            while request.len() < header_end + content_length {
                let count = stream.read(&mut buffer).unwrap();
                assert_ne!(count, 0);
                request.extend_from_slice(&buffer[..count]);
            }
            worker_requests.lock().unwrap().push(first_line.clone());

            let current = worker_mode.load(Ordering::Acquire);
            let entries = [
                serde_json::json!({"batch_seq":1,"batch_id":"batch-1","count":1,"file_name":"batch_000001.json","created_at_ms":1}),
                serde_json::json!({"batch_seq":2,"batch_id":"batch-2","count":1,"file_name":"batch_000002.json","created_at_ms":2}),
            ];
            let (status, body) = if first_line.starts_with("PROPFIND ") {
                ("207 Multi-Status", "<multistatus><response><href>/dav/devices/dev-remote.json</href></response></multistatus>".to_owned())
            } else if first_line.contains("devices/dev-remote.json") {
                ("200 OK", serde_json::json!({"device_id":"dev-remote","display_name":"Remote","os_name":"windows","app_version":"1","time_zone":"UTC","created_at_ms":1,"last_seen_ms":2}).to_string())
            } else if first_line.contains("manifest.json") {
                let batches = if current == 2 {
                    &entries[1..]
                } else {
                    &entries[..]
                };
                ("200 OK", serde_json::json!({"protocol_version":1,"device_id":"dev-remote","last_batch_seq":2,"updated_at_ms":2,"batches":batches}).to_string())
            } else if first_line.contains("batch_000001.json") && current != 0 {
                let mut value = serde_json::to_value(&first_batch).unwrap();
                if current == 1 {
                    value["batch_id"] = "wrong-batch".into();
                }
                ("200 OK", value.to_string())
            } else if first_line.contains("batch_000002.json") && current != 4 {
                ("200 OK", serde_json::to_string(&second_batch).unwrap())
            } else {
                ("404 Not Found", String::new())
            };
            let response = format!(
                "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
        }
    });

    let mut store = LocalStore::open_in_memory().unwrap();
    store
        .init_identity(&tokenscope_local_store::LocalIdentity {
            device_id: "dev-local".into(),
            display_name: "Local".into(),
            time_zone: "UTC".into(),
        })
        .unwrap();
    let client = WebDavClient::new(
        WebDavUrl::parse(&format!("http://127.0.0.1:{port}/dav")).unwrap(),
        WebDavCredentials {
            username: "test".into(),
            password: Zeroizing::new("test".into()),
        },
    )
    .unwrap();

    for broken_mode in 0..=2 {
        mode.store(broken_mode, Ordering::Release);
        assert!(sync_webdav_pull(&client, &mut store, "dev-local").is_err());
        assert_eq!(store.webdav_cursor("dev-remote").unwrap(), 0);
        assert_eq!(
            store
                .remote_usage_totals(Some("dev-remote"), None, None)
                .unwrap()
                .record_count,
            0
        );
        assert!(!requests
            .lock()
            .unwrap()
            .iter()
            .any(|r| r.contains("batch_000002.json")));
    }
    // Earlier valid batches may commit, but a missing later one is retried.
    mode.store(4, Ordering::Release);
    assert!(sync_webdav_pull(&client, &mut store, "dev-local").is_err());
    assert_eq!(store.webdav_cursor("dev-remote").unwrap(), 1);
    assert_eq!(
        store
            .remote_usage_totals(Some("dev-remote"), None, None)
            .unwrap()
            .record_count,
        1
    );

    mode.store(3, Ordering::Release);
    let (records, batches, _) = sync_webdav_pull(&client, &mut store, "dev-local").unwrap();
    assert_eq!((records, batches), (1, 1));
    assert_eq!(store.webdav_cursor("dev-remote").unwrap(), 2);
    assert_eq!(
        store
            .remote_usage_totals(Some("dev-remote"), None, None)
            .unwrap()
            .record_count,
        2
    );

    stop.store(true, Ordering::Release);
    worker.join().unwrap();
}

#[test]
fn migrate_webdav_server_data_copies_devices_batches_and_instructions() {
    use std::collections::BTreeMap;

    type MockDavStore = (
        u16,
        Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
        Arc<AtomicBool>,
        thread::JoinHandle<()>,
    );

    fn spawn_dav_store(initial: BTreeMap<String, Vec<u8>>) -> MockDavStore {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let files = Arc::new(Mutex::new(initial));
        let stop = Arc::new(AtomicBool::new(false));
        let worker_files = Arc::clone(&files);
        let worker_stop = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !worker_stop.load(Ordering::Acquire) {
                let (mut stream, _) = match listener.accept() {
                    Ok(conn) => conn,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    Err(e) => panic!("mock dav accept error: {e}"),
                };
                stream.set_nonblocking(false).unwrap();
                let mut req = Vec::new();
                let mut buf = [0u8; 4096];
                let header_end = loop {
                    let n = stream.read(&mut buf).unwrap();
                    assert_ne!(n, 0);
                    req.extend_from_slice(&buf[..n]);
                    if let Some(pos) = req.windows(4).position(|p| p == b"\r\n\r\n") {
                        break pos + 4;
                    }
                };
                let headers = String::from_utf8_lossy(&req[..header_end]).into_owned();
                let content_len = headers
                    .lines()
                    .filter_map(|l| l.split_once(':'))
                    .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                    .and_then(|(_, v)| v.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                while req.len() < header_end + content_len {
                    let n = stream.read(&mut buf).unwrap();
                    assert_ne!(n, 0);
                    req.extend_from_slice(&buf[..n]);
                }
                let body_bytes = req[header_end..header_end + content_len].to_vec();
                let request_line = headers.lines().next().unwrap_or("");
                let mut parts = request_line.split_whitespace();
                let method = parts.next().unwrap_or("");
                let path = parts.next().unwrap_or("/");

                let (status, content_type, resp_body) = if method == "MKCOL" {
                    ("201 Created", "text/plain", Vec::new())
                } else if method == "PUT" {
                    worker_files
                        .lock()
                        .unwrap()
                        .insert(path.to_owned(), body_bytes);
                    ("204 No Content", "text/plain", Vec::new())
                } else if method == "GET" {
                    if let Some(data) = worker_files.lock().unwrap().get(path).cloned() {
                        ("200 OK", "application/json", data)
                    } else {
                        ("404 Not Found", "text/plain", Vec::new())
                    }
                } else if method == "PROPFIND" && path == "/dav/devices/" {
                    let entries: String = worker_files
                        .lock()
                        .unwrap()
                        .keys()
                        .filter(|k| k.starts_with("/dav/devices/") && k.ends_with(".json"))
                        .map(|k| format!("<D:response><D:href>{k}</D:href><D:propstat><D:prop><D:resourcetype/></D:prop></D:propstat></D:response>"))
                        .collect();
                    let xml = format!(
                        r#"<?xml version="1.0" encoding="utf-8"?><D:multistatus xmlns:D="DAV:"><D:response><D:href>/dav/devices/</D:href><D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat></D:response>{entries}</D:multistatus>"#
                    );
                    ("207 Multi-Status", "application/xml", xml.into_bytes())
                } else {
                    ("404 Not Found", "text/plain", Vec::new())
                };

                let head = format!(
                    "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\r\n",
                    resp_body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&resp_body);
            }
        });
        (port, files, stop, handle)
    }

    let fixture = include_str!("../../../fixtures/domain/canonical-record-v1.json");
    let mut record: RevisionedRecord = serde_json::from_str(fixture).unwrap();
    record.record.owner_device_id = "dev-remote".into();
    let rec_env = RevisionedRecord::from_store(record.record, 1).unwrap();
    let batch = WebDavBatchFile {
        protocol_version: 1,
        batch_id: "b-1".into(),
        device_id: "dev-remote".into(),
        batch_seq: 1,
        records: vec![rec_env],
    };
    let manifest = serde_json::json!({
        "protocol_version": 1,
        "device_id": "dev-remote",
        "last_batch_seq": 1,
        "updated_at_ms": 2000,
        "batches": [{"batch_seq": 1, "batch_id": "b-1", "count": 1, "file_name": "batch_000001.json", "created_at_ms": 2000}]
    });
    let dev_info = serde_json::json!({
        "device_id": "dev-remote",
        "display_name": "MacBook",
        "os_name": "macos",
        "app_version": "0.1.0",
        "time_zone": "Asia/Shanghai",
        "created_at_ms": 1000,
        "last_seen_ms": 2000
    });
    let project_names = serde_json::json!({
        "protocol_version": 1,
        "device_id": "dev-remote",
        "updated_at_ms": 2000,
        "project_names": []
    });
    let instructions = serde_json::json!({
        "version": 1,
        "markdown": "# Shared Rule"
    });

    let mut initial_old = BTreeMap::new();
    initial_old.insert(
        "/dav/devices/dev-remote.json".into(),
        serde_json::to_vec(&dev_info).unwrap(),
    );
    initial_old.insert(
        "/dav/data/dev-remote/project_names.json".into(),
        serde_json::to_vec(&project_names).unwrap(),
    );
    initial_old.insert(
        "/dav/data/dev-remote/manifest.json".into(),
        serde_json::to_vec(&manifest).unwrap(),
    );
    initial_old.insert(
        "/dav/data/dev-remote/batch_000001.json".into(),
        serde_json::to_vec(&batch).unwrap(),
    );
    initial_old.insert(
        "/dav/tokenscope-shared-instructions-v1.json".into(),
        serde_json::to_vec(&instructions).unwrap(),
    );

    let (old_port, _, old_stop, old_handle) = spawn_dav_store(initial_old);
    let (new_port, new_files, new_stop, new_handle) = spawn_dav_store(BTreeMap::new());

    let old_client = WebDavClient::new(
        WebDavUrl::parse(&format!("http://127.0.0.1:{old_port}/dav/")).unwrap(),
        WebDavCredentials {
            username: "old".into(),
            password: Zeroizing::new("pass".into()),
        },
    )
    .unwrap();
    let new_client = WebDavClient::new(
        WebDavUrl::parse(&format!("http://127.0.0.1:{new_port}/dav/")).unwrap(),
        WebDavCredentials {
            username: "new".into(),
            password: Zeroizing::new("pass".into()),
        },
    )
    .unwrap();

    let report = migrate_webdav_server_data(&old_client, &new_client).unwrap();
    assert_eq!(report.copied_devices, 1);
    assert_eq!(report.copied_batches, 1);
    assert_eq!(report.copied_records, 1);
    assert!(report.copied_instructions);
    assert_eq!(report.skipped_devices, 0);

    {
        let stored = new_files.lock().unwrap();
        assert!(stored.contains_key("/dav/devices/dev-remote.json"));
        assert!(stored.contains_key("/dav/data/dev-remote/manifest.json"));
        assert!(stored.contains_key("/dav/data/dev-remote/batch_000001.json"));
        assert!(stored.contains_key("/dav/data/dev-remote/project_names.json"));
        assert!(stored.contains_key("/dav/tokenscope-shared-instructions-v1.json"));
    }

    // Another device can immediately pull from the new WebDAV server without cursor mismatch.
    let mut store = LocalStore::open_in_memory().unwrap();
    store
        .init_identity(&tokenscope_local_store::LocalIdentity {
            device_id: "dev-local".into(),
            display_name: "WinPC".into(),
            time_zone: "UTC".into(),
        })
        .unwrap();
    let (pulled, batches, devices) =
        sync_webdav_pull(&new_client, &mut store, "dev-local").unwrap();
    assert_eq!((pulled, batches, devices.len()), (1, 1, 1));
    assert_eq!(store.webdav_cursor("dev-remote").unwrap(), 1);

    old_stop.store(true, Ordering::Release);
    new_stop.store(true, Ordering::Release);
    old_handle.join().unwrap();
    new_handle.join().unwrap();
}
