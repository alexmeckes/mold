//! Zero-dependency embedded HTTP/1.1 + Server-Sent Events (SSE) live viewport server.
use crate::Result;
use mesh_model::PolyMesh;
use serde_json::json;
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

const VIEWER_HTML: &str = include_str!("../../assets/viewer.html");
const MESH_DATA_TAG: &str =
    r#"<script type="application/json" id="mesh-data">__MESH_SNAPSHOT__</script>"#;
const MAX_REQUEST_BYTES: usize = 16 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const SSE_KEEPALIVE_INTERVAL: Duration = Duration::from_secs(15);
const ACCEPT_POLL_INTERVAL: Duration = Duration::from_millis(20);

struct LiveState {
    seq: u64,
    revision: u64,
    document_id: String,
    vertices: usize,
    faces: usize,
    snapshot_json: String,
}

pub(crate) struct LiveServer {
    addr: SocketAddr,
    state: Arc<(Mutex<LiveState>, Condvar)>,
    shutdown: Arc<AtomicBool>,
    accept_thread: Option<JoinHandle<()>>,
}

pub(crate) fn empty_snapshot_json(document: &str, revision: u64, backend: &str) -> String {
    let snapshot = json!({
        "document": document,
        "revision": revision.to_string(),
        "backend": backend,
        "positions": [],
        "corner_uvs": [],
        "triangles": [],
        "edges": [],
        "triangle_faces": [],
        "faces": [],
        "edge_count": 0,
        "corner_normals": [],
    });
    serde_json::to_string(&snapshot).unwrap_or_else(|_| "{}".to_owned())
}

pub(crate) fn build_snapshot_json(
    mesh: &PolyMesh,
    document: &str,
    revision: u64,
    backend: &str,
) -> Result<String> {
    if mesh.vertices.is_empty() || mesh.faces.is_empty() {
        return Ok(empty_snapshot_json(document, revision, backend));
    }
    let (tri, normals) = mesh_model::shading::triangulate_with_corner_normals(mesh)?;
    let slots = tri
        .vertex_ids
        .iter()
        .enumerate()
        .map(|(i, &id)| (id, i))
        .collect::<BTreeMap<_, _>>();
    let edges = mesh
        .edges
        .values()
        .map(|edge| edge.vertices.map(|id| slots[&id]))
        .collect::<Vec<_>>();
    let snapshot = json!({
        "document": document,
        "revision": revision.to_string(),
        "backend": backend,
        "positions": tri.mesh.positions,
        "corner_uvs": tri.mesh.corner_uvs,
        "triangles": tri.mesh.triangles,
        "edges": edges,
        "triangle_faces": tri
            .triangle_faces
            .iter()
            .map(|f| f.0.to_string())
            .collect::<Vec<_>>(),
        "faces": mesh
            .faces
            .iter()
            .map(|(id, f)| {
                json!({
                    "id": id.0.to_string(),
                    "vertex_count": f.vertices.len(),
                    "hole_count": f.hole_starts.len(),
                    "material": f.material,
                    "quad_diagonal": f.quad_diagonal,
                    "shading": f.shading,
                })
            })
            .collect::<Vec<_>>(),
        "edge_count": mesh.edges.len(),
        "corner_normals": normals,
    });
    Ok(serde_json::to_string(&snapshot)?)
}

impl LiveServer {
    pub(crate) fn start(port: u16) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        let addr = listener.local_addr()?;
        listener.set_nonblocking(true)?;

        let state = Arc::new((
            Mutex::new(LiveState {
                seq: 0,
                revision: 0,
                document_id: String::new(),
                vertices: 0,
                faces: 0,
                snapshot_json: empty_snapshot_json("", 0, ""),
            }),
            Condvar::new(),
        ));
        let shutdown = Arc::new(AtomicBool::new(false));

        let accept_state = Arc::clone(&state);
        let accept_shutdown = Arc::clone(&shutdown);
        let accept_thread = thread::Builder::new()
            .name("mcp-live-accept".into())
            .spawn(move || accept_loop(listener, accept_state, accept_shutdown))?;

        Ok(Self {
            addr,
            state,
            shutdown,
            accept_thread: Some(accept_thread),
        })
    }

    pub(crate) fn url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.addr.port())
    }

    pub(crate) fn set_initial(
        &self,
        snapshot_json: String,
        document_id: String,
        revision: u64,
        vertices: usize,
        faces: usize,
    ) {
        let (lock, _) = &*self.state;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        guard.document_id = document_id;
        guard.revision = revision;
        guard.vertices = vertices;
        guard.faces = faces;
        guard.snapshot_json = snapshot_json;
    }

    pub(crate) fn publish(
        &self,
        snapshot_json: String,
        document_id: String,
        revision: u64,
        vertices: usize,
        faces: usize,
    ) {
        let (lock, cvar) = &*self.state;
        {
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            guard.seq = guard.seq.wrapping_add(1);
            guard.document_id = document_id;
            guard.revision = revision;
            guard.vertices = vertices;
            guard.faces = faces;
            guard.snapshot_json = snapshot_json;
        }
        cvar.notify_all();
    }
}

impl Drop for LiveServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        let (_lock, cvar) = &*self.state;
        cvar.notify_all();
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
    }
}

fn accept_loop(
    listener: TcpListener,
    state: Arc<(Mutex<LiveState>, Condvar)>,
    shutdown: Arc<AtomicBool>,
) {
    while !shutdown.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _peer)) => {
                if shutdown.load(Ordering::Acquire) {
                    break;
                }
                let _ = stream.set_nonblocking(false);
                let conn_state = Arc::clone(&state);
                let conn_shutdown = Arc::clone(&shutdown);
                let _ = thread::Builder::new()
                    .name("mcp-live-conn".into())
                    .spawn(move || handle_connection(stream, conn_state, conn_shutdown));
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(ACCEPT_POLL_INTERVAL);
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => {
                if shutdown.load(Ordering::Acquire) {
                    break;
                }
                thread::sleep(ACCEPT_POLL_INTERVAL);
            }
        }
    }
}

fn read_http_request(stream: &mut TcpStream) -> io::Result<Option<String>> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        if buf.len() >= MAX_REQUEST_BYTES {
            break;
        }
        let max_read = (MAX_REQUEST_BYTES - buf.len()).min(chunk.len());
        match stream.read(&mut chunk[..max_read]) {
            Ok(0) => {
                if buf.is_empty() {
                    return Ok(None);
                }
                break;
            }
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.windows(2).any(|w| w == b"\n\n")
                {
                    break;
                }
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

fn render_live_html(snapshot_json: &str) -> String {
    let escaped = snapshot_json.replace('<', "\\u003c");
    let replacement = format!(
        r#"<script>window.__MESH_LIVE_MODE__ = true;</script><script type="application/json" id="mesh-data">{escaped}</script>"#
    );
    VIEWER_HTML.replacen(MESH_DATA_TAG, &replacement, 1)
}

fn format_revision_event(state: &LiveState) -> String {
    let payload = json!({
        "seq": state.seq,
        "revision": state.revision,
        "document_id": state.document_id,
        "vertices": state.vertices,
        "faces": state.faces,
    });
    let data = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_owned());
    format!("event: revision\ndata: {data}\n\n")
}

fn write_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn serve_sse(
    stream: &mut TcpStream,
    state: &Arc<(Mutex<LiveState>, Condvar)>,
    shutdown: &Arc<AtomicBool>,
) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(None);
    let _ = stream.set_write_timeout(Some(REQUEST_TIMEOUT));

    let headers = concat!(
        "HTTP/1.1 200 OK\r\n",
        "Content-Type: text/event-stream\r\n",
        "Cache-Control: no-cache\r\n",
        "Connection: keep-alive\r\n",
        "X-Accel-Buffering: no\r\n",
        "\r\n",
    );

    let (lock, cvar) = &**state;
    let (mut last_seq, initial_event) = {
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        (guard.seq, format_revision_event(&guard))
    };

    if stream.write_all(headers.as_bytes()).is_err()
        || stream.write_all(initial_event.as_bytes()).is_err()
        || stream.flush().is_err()
    {
        return;
    }

    while !shutdown.load(Ordering::Acquire) {
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let (guard, wait_result) = cvar
            .wait_timeout_while(guard, SSE_KEEPALIVE_INTERVAL, |st| {
                st.seq == last_seq && !shutdown.load(Ordering::Acquire)
            })
            .unwrap_or_else(|e| e.into_inner());

        if shutdown.load(Ordering::Acquire) {
            break;
        }

        if guard.seq != last_seq {
            last_seq = guard.seq;
            let event_text = format_revision_event(&guard);
            drop(guard);
            if stream.write_all(event_text.as_bytes()).is_err() || stream.flush().is_err() {
                break;
            }
        } else if wait_result.timed_out() {
            drop(guard);
            if stream.write_all(b": keepalive\n\n").is_err() || stream.flush().is_err() {
                break;
            }
        }
    }
}

fn handle_connection(
    mut stream: TcpStream,
    state: Arc<(Mutex<LiveState>, Condvar)>,
    shutdown: Arc<AtomicBool>,
) {
    let _ = stream.set_read_timeout(Some(REQUEST_TIMEOUT));
    let _ = stream.set_write_timeout(Some(REQUEST_TIMEOUT));

    let request = match read_http_request(&mut stream) {
        Ok(Some(req)) => req,
        _ => return,
    };

    let Some(request_line) = request.lines().next() else {
        return;
    };
    let mut parts = request_line.split_whitespace();
    let Some(method) = parts.next() else {
        let _ = write_http_response(
            &mut stream,
            "400 Bad Request",
            "text/plain; charset=utf-8",
            b"Bad Request",
        );
        return;
    };
    let Some(raw_target) = parts.next() else {
        let _ = write_http_response(
            &mut stream,
            "400 Bad Request",
            "text/plain; charset=utf-8",
            b"Bad Request",
        );
        return;
    };

    if method != "GET" {
        let _ = write_http_response(
            &mut stream,
            "405 Method Not Allowed",
            "text/plain; charset=utf-8",
            b"Method Not Allowed",
        );
        return;
    }

    let path = raw_target.split('?').next().unwrap_or(raw_target);
    match path {
        "/" | "/index.html" => {
            let snapshot_json = {
                let (lock, _) = &*state;
                let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                guard.snapshot_json.clone()
            };
            let html = render_live_html(&snapshot_json);
            let _ = write_http_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                html.as_bytes(),
            );
        }
        "/snapshot.json" => {
            let snapshot_json = {
                let (lock, _) = &*state;
                let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                guard.snapshot_json.clone()
            };
            let _ = write_http_response(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                snapshot_json.as_bytes(),
            );
        }
        "/events" => {
            serve_sse(&mut stream, &state, &shutdown);
        }
        _ => {
            let _ = write_http_response(
                &mut stream,
                "404 Not Found",
                "text/plain; charset=utf-8",
                b"Not Found",
            );
        }
    }
}
