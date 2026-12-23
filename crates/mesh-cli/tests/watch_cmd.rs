#![forbid(unsafe_code)]

use mesh_cli::watch_cmd::{
    ReloadManifest, WatchConfig, ZoneWatcher, reload_manifest_path, sha256_hex,
};
use mesh_world::ZoneManifest;
use mold_runtime::MoldPack;
use serde_json::Value;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "mold-watch-test-{label}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn http_get(addr: SocketAddr, path: &str) -> (String, String) {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    stream.flush().unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let (headers, body) = response.split_once("\r\n\r\n").unwrap_or((&response, ""));
    (headers.to_string(), body.to_string())
}

#[test]
fn sha256_matches_nist_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn watch_initial_compile_edit_rebuild_and_http_status_and_events() {
    let dir = temp_dir("e2e");
    let spec_path = dir.join("zone.json");
    let out_path = dir.join("zone.moldpack");
    let reload_path = reload_manifest_path(&out_path);

    let mut manifest = ZoneManifest::ribstone_reach_sample();
    manifest.compress_textures_ktx2 = false;
    manifest.terrain.texture_resolution = 16;
    manifest.modular_kit.texture_resolution = 16;
    manifest.terrain.subdivisions_x = 12;
    manifest.terrain.subdivisions_y = 12;
    std::fs::write(&spec_path, serde_json::to_string_pretty(&manifest).unwrap()).unwrap();

    let mut watcher = ZoneWatcher::new(WatchConfig {
        spec_path: spec_path.clone(),
        out_path: out_path.clone(),
        interval: Duration::from_millis(25),
        notify_port: Some(0),
        once: false,
    })
    .unwrap();
    let addr = watcher.notify_addr().expect("notify server should bind");

    // 1. Initial compile produces valid MOLDPAK1 + .reload.json (revision 1) + HTTP /status.
    let rev1 = watcher.compile_initial().unwrap();
    assert_eq!(rev1.revision, 1);
    assert!(out_path.is_file());
    assert!(reload_path.is_file());
    let pack_bytes_1 = std::fs::read(&out_path).unwrap();
    assert_eq!(rev1.size_bytes, pack_bytes_1.len());
    assert_eq!(rev1.sha256, sha256_hex(&pack_bytes_1));
    let pack1 = MoldPack::from_bytes(&pack_bytes_1).unwrap();
    assert!(!pack1.assets.is_empty());

    let reload_disk_1: ReloadManifest =
        serde_json::from_slice(&std::fs::read(&reload_path).unwrap()).unwrap();
    assert_eq!(reload_disk_1, rev1);

    let (hdrs1, body1) = http_get(addr, "/status");
    assert!(hdrs1.starts_with("HTTP/1.1 200 OK"), "{hdrs1}");
    let status1: Value = serde_json::from_str(&body1).unwrap();
    assert_eq!(status1["ok"], true);
    assert_eq!(status1["status"], "ready");
    assert_eq!(status1["manifest"]["revision"], 1);
    assert_eq!(status1["manifest"]["sha256"], rev1.sha256);

    // Subscribe to /events (SSE) on a background reader to confirm revision 1 + revision 2 delivery.
    let mut sse_stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).unwrap();
    sse_stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    write!(
        sse_stream,
        "GET /events HTTP/1.1\r\nHost: 127.0.0.1\r\nAccept: text/event-stream\r\n\r\n"
    )
    .unwrap();
    sse_stream.flush().unwrap();

    // Unchanged poll should be a no-op.
    assert_eq!(watcher.poll_once().unwrap(), None);

    // 2. Edit the zone manifest (distinct terrain seed + name) and verify debounced atomic rebuild.
    manifest.name = "ribstone_reach_v2".into();
    manifest.terrain.noise_seed = 777;
    std::fs::write(&spec_path, serde_json::to_string_pretty(&manifest).unwrap()).unwrap();

    // First poll detects change and debounces; second poll confirms stability and compiles rev 2.
    assert_eq!(watcher.poll_once().unwrap(), None);
    let rev2 = watcher
        .poll_once()
        .unwrap()
        .expect("debounced edit should trigger rebuild");
    assert_eq!(rev2.revision, 2);
    assert_eq!(rev2.stats.zone_name, "ribstone_reach_v2");
    assert_ne!(rev2.sha256, rev1.sha256);

    let pack_bytes_2 = std::fs::read(&out_path).unwrap();
    assert_eq!(rev2.sha256, sha256_hex(&pack_bytes_2));
    assert_eq!(rev2.size_bytes, pack_bytes_2.len());
    let _pack2 = MoldPack::from_bytes(&pack_bytes_2).unwrap();

    let reload_disk_2: ReloadManifest =
        serde_json::from_slice(&std::fs::read(&reload_path).unwrap()).unwrap();
    assert_eq!(reload_disk_2.revision, 2);
    assert_eq!(reload_disk_2.sha256, rev2.sha256);

    // Verify HTTP /status now reflects revision 2.
    let (hdrs2, body2) = http_get(addr, "/status");
    assert!(hdrs2.starts_with("HTTP/1.1 200 OK"), "{hdrs2}");
    let status2: Value = serde_json::from_str(&body2).unwrap();
    assert_eq!(status2["ok"], true);
    assert_eq!(status2["manifest"]["revision"], 2);
    assert_eq!(status2["manifest"]["sha256"], rev2.sha256);

    // Read SSE stream chunks until we observe `id: 2` (or timeout).
    let mut sse_buf = String::new();
    let mut tmp = [0u8; 4096];
    for _ in 0..8 {
        match sse_stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                sse_buf.push_str(&String::from_utf8_lossy(&tmp[..n]));
                if sse_buf.contains("id: 2\nevent: reload\n") {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    assert!(
        sse_buf.contains("event: reload"),
        "expected SSE reload event, got: {sse_buf}"
    );
    assert!(
        sse_buf.contains("id: 2\nevent: reload\n"),
        "expected SSE revision 2 event, got: {sse_buf}"
    );

    // 3. Corrupt edit fails gracefully without clobbering the last valid .moldpack.
    std::fs::write(&spec_path, "{ not valid json").unwrap();
    assert_eq!(watcher.poll_once().unwrap(), None);
    let err = watcher.poll_once().unwrap_err();
    assert!(!err.is_empty());
    assert_eq!(std::fs::read(&out_path).unwrap(), pack_bytes_2);
    let (_hdrs3, body3) = http_get(addr, "/status");
    let status3: Value = serde_json::from_str(&body3).unwrap();
    assert_eq!(status3["ok"], false);
    assert_eq!(status3["status"], "error");
    assert_eq!(status3["manifest"]["revision"], 2);

    drop(sse_stream);
    drop(watcher);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn watch_cli_once_exits_after_single_atomic_compile() {
    let dir = temp_dir("once");
    let spec_path = dir.join("zone.json");
    let out_path = dir.join("zone.moldpack");
    let mut manifest = ZoneManifest::ribstone_reach_sample();
    manifest.compress_textures_ktx2 = false;
    manifest.terrain.texture_resolution = 16;
    manifest.modular_kit.texture_resolution = 16;
    manifest.terrain.subdivisions_x = 10;
    manifest.terrain.subdivisions_y = 10;
    std::fs::write(&spec_path, serde_json::to_string_pretty(&manifest).unwrap()).unwrap();

    mesh_cli::watch_cmd::run_cli(
        [
            spec_path.to_string_lossy().into_owned(),
            "--out".into(),
            out_path.to_string_lossy().into_owned(),
            "--interval-ms".into(),
            "25".into(),
            "--once".into(),
        ]
        .into_iter(),
    )
    .unwrap();

    assert!(out_path.is_file());
    assert!(reload_manifest_path(&out_path).is_file());
    let _ = std::fs::remove_dir_all(&dir);
}
