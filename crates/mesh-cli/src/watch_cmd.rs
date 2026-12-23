//! `mold watch <ZONE_JSON> --out <OUT.moldpack> [--interval-ms 250] [--notify-port <PORT>] [--once]`
//!
//! Pure-Rust stdlib file watcher & live hot-reload server for declarative `ZoneManifest`s:
//! - Deterministically hashes the zone JSON spec plus any referenced local files.
//! - Debounces edits, recompiles `.moldpack` atomically (`tmp` + `fs::rename`), and writes a
//!   companion `<OUT>.reload.json` manifest (`revision`, `sha256`, `pack_path`, `size_bytes`, `stats`).
//! - Optionally serves a lightweight stdlib TCP/HTTP endpoint on `127.0.0.1:<PORT>` exposing:
//!   - `GET /status` — current reload manifest JSON (`application/json`).
//!   - `GET /events` — Server-Sent Events (`text/event-stream`) or NDJSON (`?format=ndjson`)
//!     reload notifications whenever a new revision publishes.

use crate::Result;
use mesh_world::{ZoneCompileReport, ZoneManifest, compile_zone};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const WATCH_USAGE: &str = "\
usage: mold watch <ZONE_JSON> --out <OUT.moldpack> [--interval-ms 250] [--notify-port <PORT>] [--once]";

const ACCEPT_POLL_INTERVAL: Duration = Duration::from_millis(20);
const SSE_KEEPALIVE_INTERVAL: Duration = Duration::from_secs(15);
const MAX_HTTP_REQUEST_BYTES: usize = 8 * 1024;
const HTTP_READ_TIMEOUT: Duration = Duration::from_secs(5);

/// Configuration for `mold watch`.
#[derive(Clone, Debug)]
pub struct WatchConfig {
    pub spec_path: PathBuf,
    pub out_path: PathBuf,
    pub interval: Duration,
    pub notify_port: Option<u16>,
    pub once: bool,
}

/// Compact compilation statistics embedded inside `<OUT>.reload.json` and `/status`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchCompileStats {
    pub zone_name: String,
    pub pack_flags: u32,
    pub asset_count: usize,
    pub scene_instance_count: usize,
    pub bvh_triangles: usize,
    pub navmesh_polys: usize,
    pub off_mesh_link_count: usize,
    pub compressed_texture_count: usize,
    pub validation_passed: bool,
    pub validation_errors: Vec<String>,
    pub compile_ms: u64,
}

/// Companion `<OUT>.reload.json` manifest written atomically after every successful compile.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReloadManifest {
    pub revision: u64,
    pub sha256: String,
    pub pack_path: String,
    pub reload_manifest_path: String,
    pub size_bytes: usize,
    pub watched_files: Vec<String>,
    pub stats: WatchCompileStats,
}

#[derive(Clone, Debug, Default)]
struct SharedWatchState {
    latest: Option<ReloadManifest>,
    last_error: Option<String>,
}

/// Lightweight stdlib TCP/HTTP notification server for `GET /status` and `GET /events`.
pub struct WatchNotifyServer {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    state: Arc<(Mutex<SharedWatchState>, Condvar)>,
    accept_thread: Option<JoinHandle<()>>,
}

impl WatchNotifyServer {
    /// Bind and start a notification server on `127.0.0.1:<port>` (`0` selects an ephemeral port).
    pub fn start(port: u16) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        let addr = listener.local_addr()?;
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let state = Arc::new((Mutex::new(SharedWatchState::default()), Condvar::new()));

        let stop_bg = Arc::clone(&stop);
        let state_bg = Arc::clone(&state);
        let accept_thread = thread::Builder::new()
            .name("mold-watch-http".into())
            .spawn(move || {
                while !stop_bg.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((stream, _peer)) => {
                            let stop_conn = Arc::clone(&stop_bg);
                            let state_conn = Arc::clone(&state_bg);
                            let _ = thread::Builder::new().name("mold-watch-conn".into()).spawn(
                                move || {
                                    let _ = handle_http_connection(stream, state_conn, stop_conn);
                                },
                            );
                        }
                        Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(ACCEPT_POLL_INTERVAL);
                        }
                        Err(_) => {
                            if stop_bg.load(Ordering::Acquire) {
                                break;
                            }
                            thread::sleep(ACCEPT_POLL_INTERVAL);
                        }
                    }
                }
            })?;

        Ok(Self {
            addr,
            stop,
            state,
            accept_thread: Some(accept_thread),
        })
    }

    /// Actual bound local socket address (`127.0.0.1:<port>`).
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Publish a freshly compiled reload manifest and wake all subscribed `/events` clients.
    pub fn publish(&self, manifest: ReloadManifest) {
        let (lock, cvar) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            guard.latest = Some(manifest);
            guard.last_error = None;
            cvar.notify_all();
        }
    }

    /// Record a non-fatal compile error while retaining the last valid reload manifest.
    pub fn record_error(&self, message: String) {
        let (lock, cvar) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            guard.last_error = Some(message);
            cvar.notify_all();
        }
    }

    /// Stop the accept loop and wake all waiting `/events` streams.
    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Release);
        let (_, cvar) = &*self.state;
        cvar.notify_all();
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for WatchNotifyServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Companion reload manifest path derived from the `.moldpack` output path.
pub fn reload_manifest_path(out_path: &Path) -> PathBuf {
    let mut os = out_path.as_os_str().to_os_string();
    os.push(".reload.json");
    PathBuf::from(os)
}

/// Pure-Rust `#![forbid(unsafe_code)]` FIPS 180-4 SHA-256 lowercase hex digest.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in padded.as_chunks::<64>().0 {
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write as _;
        let _ = write!(out, "{word:08x}");
    }
    out
}

/// Discover the spec file plus any existing referenced local files named inside JSON fields.
pub fn collect_watched_paths(spec_path: &Path) -> BTreeSet<PathBuf> {
    let mut paths = BTreeSet::new();
    paths.insert(spec_path.to_path_buf());
    let base_dir = spec_path.parent().unwrap_or_else(|| Path::new("."));
    if let Ok(raw) = std::fs::read_to_string(spec_path)
        && let Ok(val) = serde_json::from_str::<Value>(&raw)
    {
        scan_referenced_paths(&val, base_dir, &mut paths);
    }
    paths
}

fn scan_referenced_paths(val: &Value, base_dir: &Path, out: &mut BTreeSet<PathBuf>) {
    match val {
        Value::Object(map) => {
            for (k, v) in map {
                let key_low = k.to_ascii_lowercase();
                if let Value::String(s) = v
                    && (key_low.ends_with("_path")
                        || key_low.ends_with("_file")
                        || matches!(
                            key_low.as_str(),
                            "path" | "file" | "source" | "manifest" | "texture" | "checkpoint"
                        ))
                {
                    let candidate = Path::new(s);
                    let resolved = if candidate.is_absolute() {
                        candidate.to_path_buf()
                    } else {
                        base_dir.join(candidate)
                    };
                    if resolved.is_file() {
                        out.insert(resolved);
                    }
                } else {
                    scan_referenced_paths(v, base_dir, out);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                scan_referenced_paths(item, base_dir, out);
            }
        }
        _ => {}
    }
}

/// Compute a deterministic SHA-256 fingerprint covering the spec file and all referenced files.
pub fn compute_watch_fingerprint(spec_path: &Path) -> io::Result<(String, Vec<PathBuf>)> {
    let watched = collect_watched_paths(spec_path);
    let mut buf = Vec::new();
    let mut list = Vec::with_capacity(watched.len());
    for p in watched {
        let bytes = std::fs::read(&p)?;
        let digest = sha256_hex(&bytes);
        buf.extend_from_slice(p.to_string_lossy().as_bytes());
        buf.push(0);
        buf.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        buf.extend_from_slice(digest.as_bytes());
        buf.push(b'\n');
        list.push(p);
    }
    Ok((sha256_hex(&buf), list))
}

/// Atomically write `bytes` to `target` via a sibling temporary file + `fs::rename`.
pub fn atomic_write(target: &Path, bytes: &[u8], tag: u64) -> io::Result<()> {
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let pid = std::process::id();
    let mut tmp_os = target.as_os_str().to_os_string();
    tmp_os.push(format!(".tmp.{pid}.{tag}"));
    let tmp_path = PathBuf::from(tmp_os);
    {
        let mut f = std::fs::File::create(&tmp_path)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp_path, target)?;
    Ok(())
}

fn stats_from_report(report: &ZoneCompileReport, compile_ms: u64) -> WatchCompileStats {
    WatchCompileStats {
        zone_name: report.zone_name.clone(),
        pack_flags: report.pack_flags,
        asset_count: report.asset_count,
        scene_instance_count: report.scene_instance_count,
        bvh_triangles: report.bvh_triangles,
        navmesh_polys: report.navmesh_polys,
        off_mesh_link_count: report.off_mesh_link_count,
        compressed_texture_count: report.compressed_texture_count,
        validation_passed: report.validation.passed,
        validation_errors: report.validation.errors.clone(),
        compile_ms,
    }
}

/// Compile `spec_path` into `out_path` atomically and write `<out_path>.reload.json`.
pub fn compile_once_atomic(
    spec_path: &Path,
    out_path: &Path,
    revision: u64,
    watched_files: &[PathBuf],
) -> Result<ReloadManifest> {
    let t0 = Instant::now();
    let raw = std::fs::read_to_string(spec_path)?;
    let manifest: ZoneManifest = serde_json::from_str(&raw)?;
    let compiled = compile_zone(&manifest)?;
    let compile_ms = t0.elapsed().as_millis() as u64;

    atomic_write(out_path, &compiled.pack_bytes, revision)?;
    let sha256 = sha256_hex(&compiled.pack_bytes);
    let reload_path = reload_manifest_path(out_path);
    let reload = ReloadManifest {
        revision,
        sha256,
        pack_path: out_path.to_string_lossy().into_owned(),
        reload_manifest_path: reload_path.to_string_lossy().into_owned(),
        size_bytes: compiled.pack_bytes.len(),
        watched_files: watched_files
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
        stats: stats_from_report(&compiled.report, compile_ms),
    };
    let reload_json = serde_json::to_vec_pretty(&reload)?;
    atomic_write(&reload_path, &reload_json, revision)?;
    Ok(reload)
}

/// Stateful poll-and-rebuild watcher suitable for both CLI execution and deterministic tests.
pub struct ZoneWatcher {
    config: WatchConfig,
    revision: u64,
    last_fingerprint: Option<String>,
    pending_fingerprint: Option<String>,
    server: Option<WatchNotifyServer>,
}

impl ZoneWatcher {
    /// Construct a new watcher (binding the optional HTTP notify server if `notify_port` is set).
    pub fn new(config: WatchConfig) -> Result<Self> {
        let server = match config.notify_port {
            Some(port) => Some(WatchNotifyServer::start(port)?),
            None => None,
        };
        Ok(Self {
            config,
            revision: 0,
            last_fingerprint: None,
            pending_fingerprint: None,
            server,
        })
    }

    /// Bound HTTP notification address, when `--notify-port` was configured.
    pub fn notify_addr(&self) -> Option<SocketAddr> {
        self.server.as_ref().map(WatchNotifyServer::addr)
    }

    /// Current published revision count (`0` before the initial compile).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Perform the initial compile, publish to `/status` & `/events`, and record the baseline fingerprint.
    pub fn compile_initial(&mut self) -> Result<ReloadManifest> {
        let (fp, watched) = compute_watch_fingerprint(&self.config.spec_path)?;
        let next_rev = self.revision + 1;
        let reload = compile_once_atomic(
            &self.config.spec_path,
            &self.config.out_path,
            next_rev,
            &watched,
        )?;
        self.revision = next_rev;
        self.last_fingerprint = Some(fp);
        self.pending_fingerprint = None;
        if let Some(ref srv) = self.server {
            srv.publish(reload.clone());
        }
        Ok(reload)
    }

    /// Poll watched files once with single-tick debounce.
    ///
    /// Returns `Ok(Some(manifest))` when a debounced change successfully rebuilt a new revision,
    /// `Ok(None)` when unchanged or still settling, or `Err(msg)` when a rebuild failed (preserving
    /// the prior `.moldpack` and recording `last_error` in `/status`).
    pub fn poll_once(&mut self) -> std::result::Result<Option<ReloadManifest>, String> {
        let (fp, watched) = match compute_watch_fingerprint(&self.config.spec_path) {
            Ok(v) => v,
            Err(err) => {
                let msg = format!("watch read error: {err}");
                if let Some(ref srv) = self.server {
                    srv.record_error(msg.clone());
                }
                return Err(msg);
            }
        };

        if self.last_fingerprint.as_deref() == Some(fp.as_str()) {
            self.pending_fingerprint = None;
            return Ok(None);
        }

        // One-tick debounce: require two consecutive identical hashes before recompiling.
        if self.pending_fingerprint.as_deref() != Some(fp.as_str()) {
            self.pending_fingerprint = Some(fp);
            return Ok(None);
        }

        let next_rev = self.revision + 1;
        match compile_once_atomic(
            &self.config.spec_path,
            &self.config.out_path,
            next_rev,
            &watched,
        ) {
            Ok(reload) => {
                self.revision = next_rev;
                self.last_fingerprint = Some(fp);
                self.pending_fingerprint = None;
                if let Some(ref srv) = self.server {
                    srv.publish(reload.clone());
                }
                Ok(Some(reload))
            }
            Err(err) => {
                // Record fingerprint so we don't spin-compile the same broken file every tick.
                self.last_fingerprint = Some(fp);
                self.pending_fingerprint = None;
                let msg = err.to_string();
                if let Some(ref srv) = self.server {
                    srv.record_error(msg.clone());
                }
                Err(msg)
            }
        }
    }

    /// Run the watch loop until `stop` becomes `true` (or indefinitely if `stop` is never set).
    pub fn run_until(&mut self, stop: &AtomicBool) -> Result<()> {
        let initial = self.compile_initial()?;
        println!(
            "{}",
            serde_json::to_string(&json!({
                "ok": true,
                "event": "reload",
                "notify_url": self.notify_addr().map(|a| format!("http://{a}")),
                "manifest": initial,
            }))?
        );
        if self.config.once {
            return Ok(());
        }
        while !stop.load(Ordering::Acquire) {
            thread::sleep(self.config.interval);
            if stop.load(Ordering::Acquire) {
                break;
            }
            match self.poll_once() {
                Ok(Some(manifest)) => {
                    println!(
                        "{}",
                        serde_json::to_string(&json!({
                            "ok": true,
                            "event": "reload",
                            "manifest": manifest,
                        }))?
                    );
                }
                Ok(None) => {}
                Err(error) => {
                    eprintln!(
                        "{}",
                        serde_json::to_string(&json!({
                            "ok": false,
                            "event": "compile_error",
                            "error": error,
                        }))?
                    );
                }
            }
        }
        Ok(())
    }
}

fn handle_http_connection(
    mut stream: TcpStream,
    state: Arc<(Mutex<SharedWatchState>, Condvar)>,
    stop: Arc<AtomicBool>,
) -> io::Result<()> {
    // On macOS/BSD, accepted streams inherit non-blocking mode from the listener.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(HTTP_READ_TIMEOUT))?;
    stream.set_write_timeout(Some(HTTP_READ_TIMEOUT))?;

    let mut buf = [0u8; MAX_HTTP_REQUEST_BYTES];
    let mut total = 0usize;
    loop {
        match stream.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => {
                total += n;
                if buf[..total].windows(4).any(|w| w == b"\r\n\r\n")
                    || total >= MAX_HTTP_REQUEST_BYTES
                {
                    break;
                }
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
            Err(err) => return Err(err),
        }
    }
    if total == 0 {
        return Ok(());
    }
    let req_str = String::from_utf8_lossy(&buf[..total]);
    let first_line = req_str.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    if method != "GET" {
        return write_json_response(
            &mut stream,
            "405 Method Not Allowed",
            &json!({"ok": false, "error": "only GET is supported"}),
        );
    }

    match path {
        "/status" => {
            let (lock, _) = &*state;
            let snapshot = lock.lock().map(|g| g.clone()).unwrap_or_default();
            let body = json!({
                "ok": snapshot.last_error.is_none(),
                "status": if snapshot.last_error.is_some() { "error" } else if snapshot.latest.is_some() { "ready" } else { "starting" },
                "last_error": snapshot.last_error,
                "manifest": snapshot.latest,
            });
            write_json_response(&mut stream, "200 OK", &body)
        }
        "/events" => {
            let ndjson = query.split('&').any(|kv| kv == "format=ndjson")
                || req_str
                    .lines()
                    .any(|l| l.to_ascii_lowercase().contains("application/x-ndjson"));
            serve_events_stream(&mut stream, state, stop, ndjson)
        }
        _ => write_json_response(
            &mut stream,
            "404 Not Found",
            &json!({"ok": false, "error": format!("unknown endpoint: {path}")}),
        ),
    }
}

fn write_json_response(stream: &mut TcpStream, status: &str, body: &Value) -> io::Result<()> {
    let payload = serde_json::to_vec(body).unwrap_or_else(|_| b"{}".to_vec());
    let header = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Connection: close\r\n\r\n",
        payload.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(&payload)?;
    stream.flush()
}

fn serve_events_stream(
    stream: &mut TcpStream,
    state: Arc<(Mutex<SharedWatchState>, Condvar)>,
    stop: Arc<AtomicBool>,
    ndjson: bool,
) -> io::Result<()> {
    let content_type = if ndjson {
        "application/x-ndjson"
    } else {
        "text/event-stream"
    };
    let header = format!(
        "HTTP/1.1 200 OK\r\n\
         Content-Type: {content_type}\r\n\
         Cache-Control: no-cache\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Connection: keep-alive\r\n\r\n"
    );
    stream.write_all(header.as_bytes())?;
    stream.flush()?;

    let mut sent_revision = 0u64;
    let (lock, cvar) = &*state;
    loop {
        if stop.load(Ordering::Acquire) {
            break;
        }
        let next_manifest = {
            let guard = match lock.lock() {
                Ok(g) => g,
                Err(_) => break,
            };
            if let Some(ref m) = guard.latest
                && m.revision > sent_revision
            {
                Some(m.clone())
            } else {
                let (guard_after, _) = match cvar.wait_timeout(guard, SSE_KEEPALIVE_INTERVAL) {
                    Ok(v) => v,
                    Err(_) => break,
                };
                if stop.load(Ordering::Acquire) {
                    break;
                }
                guard_after
                    .latest
                    .as_ref()
                    .filter(|m| m.revision > sent_revision)
                    .cloned()
            }
        };

        if let Some(manifest) = next_manifest {
            sent_revision = manifest.revision;
            let payload = serde_json::to_string(&manifest).unwrap_or_else(|_| "{}".into());
            if ndjson {
                stream.write_all(payload.as_bytes())?;
                stream.write_all(b"\n")?;
            } else {
                write!(
                    stream,
                    "id: {}\nevent: reload\ndata: {}\n\n",
                    manifest.revision, payload
                )?;
            }
            stream.flush()?;
        } else if !ndjson {
            stream.write_all(b": keepalive\n\n")?;
            stream.flush()?;
        }
    }
    Ok(())
}

/// Parse CLI arguments and run `mold watch`.
pub fn run_cli<I: Iterator<Item = String>>(mut args: I) -> Result<()> {
    let mut spec_path: Option<PathBuf> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut interval_ms: u64 = 250;
    let mut notify_port: Option<u16> = None;
    let mut once = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                println!("{WATCH_USAGE}");
                return Ok(());
            }
            "--out" if out_path.is_none() => {
                out_path = Some(PathBuf::from(args.next().ok_or(WATCH_USAGE)?));
            }
            "--interval-ms" => {
                let raw = args.next().ok_or(WATCH_USAGE)?;
                let ms = raw.parse::<u64>().map_err(|_| WATCH_USAGE)?;
                interval_ms = ms.max(10);
            }
            "--notify-port" if notify_port.is_none() => {
                let raw = args.next().ok_or(WATCH_USAGE)?;
                notify_port = Some(raw.parse::<u16>().map_err(|_| WATCH_USAGE)?);
            }
            "--once" if !once => {
                once = true;
            }
            other if !other.starts_with('-') && spec_path.is_none() => {
                spec_path = Some(PathBuf::from(other));
            }
            _ => return Err(WATCH_USAGE.into()),
        }
    }

    let config = WatchConfig {
        spec_path: spec_path.ok_or(WATCH_USAGE)?,
        out_path: out_path.ok_or(WATCH_USAGE)?,
        interval: Duration::from_millis(interval_ms),
        notify_port,
        once,
    };

    let mut watcher = ZoneWatcher::new(config)?;
    let stop = AtomicBool::new(false);
    watcher.run_until(&stop)
}
