"""Standard-library JSONL client for mesh-cli. Mutations are never retried.

For native indexed files see mesh.describe_edits and mesh.edit_files in
edit-files.md. Both handle opening the document and choosing the step.

Python integers retain u64 IDs exactly. GPU execution is the default; reference
execution must be explicitly requested. Use recover() after a timeout to receive
that outstanding response before submitting any other request. The timeout bounds
response waiting; writing a request requires a child that continues reading stdin.
"""
import copy
import json
import os
from pathlib import Path
import queue
import shutil
import subprocess
import tempfile
import threading
import uuid

MAX_REQUEST_BYTES = 1024 * 1024


def _asset_failure_summary(message, detail):
    """Only allowlisted scalar fields enter the bounded single-line summary."""
    def text(value, limit):
        if type(value) is str:
            # Slice before whitespace processing; never traverse a huge payload.
            prefix = " ".join(value[:limit].split())
            return prefix + ("…" if len(value) > limit else "")
        if type(value) is int:
            return str(value) if value.bit_length() <= 128 else "<integer omitted>"
        return None

    base = text(message, 480)
    if base is None:
        base = "kernel request failed"
    summaries = []
    for _ in range(4):
        if not isinstance(detail, dict):
            break
        fields = []
        for key in ("code", "part", "step", "condition"):
            value = text(detail.get(key), 240)
            if value is not None:
                fields.append(f"{key}={value}")
        if fields:
            summaries.append(", ".join(fields))
        detail = detail.get("cause")
        if detail is None:
            break
    further = "further cause detail in response['diagnostic']"
    if detail is not None:
        summaries.append(further)
    rendered = base + (" [" + " -> ".join(summaries) + "]" if summaries else "")
    if len(rendered) > 1536:
        rendered = rendered[:1536 - len(further) - 3] + " … " + further
    return rendered


class KernelError(RuntimeError):
    """Typed failure summary; the untouched response remains authoritative.

    Asset-part wrappers include bounded part/step/cause context on one line;
    operation data and candidate arrays are never included in that summary.
    """
    def __init__(self, response):
        self.response = response
        message = response.get("error", "kernel request failed")
        detail = response.get("diagnostic")
        # Program Display text deliberately names the failed step; the typed
        # JSONL diagnostic carries its underlying geometry/executor rejection.
        # Keep the complete response available, but bound traceback summaries.
        if isinstance(detail, dict) and detail.get("code") == "asset_part_failed":
            message = _asset_failure_summary(message, detail)
        elif isinstance(detail, dict) and detail.get("code") == "program_failed":
            summaries = []
            for _ in range(4):
                if not isinstance(detail, dict):
                    break
                fields = []
                for key in ("code", "step", "condition"):
                    value = detail.get(key)
                    if isinstance(value, (str, int)):
                        value = str(value).replace("\n", " ").replace("\r", " ")
                        fields.append(f"{key}={value[:240]}" + ("…" if len(value) > 240 else ""))
                summaries.append(", ".join(fields))
                detail = detail.get("cause")
                if detail is None:
                    break
            if detail is not None:
                summaries.append("further cause detail in response['diagnostic']")
            message += " [" + " -> ".join(summaries) + "]"
        super().__init__(message)


class RequestTimeout(TimeoutError):
    def __init__(self, request):
        self.request = copy.deepcopy(request)
        super().__init__("Response timed out; call recover() to receive the same pending request. No retry was sent.")


# Only authoritative ordinary envelopes establish the live ordinary identity.
# Asset part reads may contain document_id paired with a different revision.
_ORDINARY_IDENTITY_COMMANDS = frozenset((
    "inspect", "load", "import_obj", "save", "save_compact", "save_current",
    "save_with_dimension_target", "read_dimension_target", "query", "ray_cast",
    "nearest", "intersections", "resolve_target", "inspect_region", "inspect_face", "inspect_section",
    "inspect_program", "inspect_document_path", "inspect_mesh_quality",
    "inspect_attribute_preservation",
))
_REPLACING_COMMANDS = frozenset(("load", "import_obj", "precise_begin", "precise_load", "asset_begin", "asset_load"))


def _identity_revision(value):
    return isinstance(value, int) and not isinstance(value, bool) and 0 <= value <= 2**64-1


class Client:
    def __init__(self, binary, reference=False, timeout=60):
        self.timeout = timeout
        self.revision = None
        self._ordinary_identity = None
        self._session_mode = "ordinary"
        self._lock = threading.Lock()
        self._stderr_lock = threading.Lock()
        # Snapshot-based edits pin this under _lock; revisions alone cannot
        # detect a source replacement that happens to reuse the same revision.
        self._send_generation = 0
        self._responses = queue.Queue()
        self._pending = None
        self._closed = False
        self._descriptions = {}
        self._stderr = tempfile.TemporaryFile()
        # Freeze the executable at launch; later cwd changes must not redirect
        # a verified native reopen to another relative path or PATH entry.
        self.binary = str(Path(shutil.which(str(binary)) or binary).resolve())
        self.reference = bool(reference)
        args = [self.binary, "run"]
        if reference:
            args.append("--reference")
        try:
            self._process = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self._stderr)
        except BaseException:
            self._stderr.close()
            raise
        self._reader = threading.Thread(target=self._read_responses, daemon=True)
        self._reader.start()

    def _read_responses(self):
        try:
            for line in self._process.stdout:
                try:
                    response = json.loads(line, parse_constant=lambda value: (_ for _ in ()).throw(ValueError(value)))
                    self._responses.put(response)
                except Exception as error:
                    self._responses.put(error)
        finally:
            self._responses.put(EOFError("mesh-cli closed its response stream"))

    @property
    def pending_request(self):
        return copy.deepcopy(self._pending)

    def stderr_tail(self, limit=8192):
        # The child writes directly to a file, so stderr can never fill a pipe.
        fd = self._stderr.fileno()
        if hasattr(os, "pread"):
            size = os.fstat(fd).st_size
            return os.pread(fd, limit, max(0, size - limit)).decode("utf-8", errors="replace")
        if limit <= 0:
            return ""
        lock = getattr(self, "_stderr_lock", None)
        if lock is None:
            lock = self._stderr_lock = threading.Lock()
        with lock:
            self._stderr.flush()
            size = os.fstat(fd).st_size
            self._stderr.seek(max(0, size - limit))
            try:
                data = self._stderr.read(limit)
            finally:
                self._stderr.seek(0, os.SEEK_END)
        return data.decode("utf-8", errors="replace")

    def _receive(self, timeout):
        try:
            response = self._responses.get(timeout=timeout)
        except queue.Empty:
            raise RequestTimeout(self._pending) from None
        if isinstance(response, BaseException):
            raise response
        request = self._pending
        self._pending = None
        if not isinstance(response, dict) or not isinstance(response.get("ok"), bool):
            raise ValueError("Invalid mesh-cli response envelope")
        result = response.get("result", {}) if response["ok"] else response
        if isinstance(result, dict):
            # A deduplicated receipt can describe an old revision. The current
            # revision belongs to the envelope and takes precedence.
            revision = result.get("current_revision", result.get("revision"))
            if revision is not None:
                self.revision = revision
        command = request.get("command") if isinstance(request, dict) else None
        if response["ok"] and isinstance(command, str):
            if command.startswith("precise_"):
                self._session_mode = "precise"
                self._ordinary_identity = None
            elif command.startswith("asset_"):
                self._session_mode = "asset"
                self._ordinary_identity = None
            elif command in _ORDINARY_IDENTITY_COMMANDS and self._session_mode in (None, "ordinary") and isinstance(result, dict):
                identity, observed = result.get("document_id"), result.get("revision")
                if isinstance(identity, str) and identity and _identity_revision(observed):
                    self._session_mode = "ordinary"
                    self._ordinary_identity = {"document_id": identity, "revision": observed}
        # Retain the observed ID across ordinary mutations, using the current
        # envelope revision rather than an old deduplicated receipt revision.
        if self._session_mode == "ordinary" and self._ordinary_identity is not None and _identity_revision(self.revision):
            self._ordinary_identity["revision"] = self.revision
        if not response["ok"]:
            raise KernelError(response)
        # Focused discovery depends on the active document type. Invalidate only
        # after a successful transition, including a response drained by recover().
        if request is not None and request.get("command") in ("precise_begin", "precise_load", "asset_begin", "asset_load"):
            self._descriptions.clear()
        return response.get("result")

    def call(self, request):
        return self._call(request)

    def _call(self, request, on_send=None):
        payload = json.dumps(request, allow_nan=False, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
        if len(payload) + 1 > MAX_REQUEST_BYTES:
            raise ValueError("request exceeds 1 MiB")
        with self._lock:
            if self._closed:
                raise RuntimeError("Client is closed")
            if self._pending is not None:
                raise RuntimeError("A response is pending; call recover() before another request")
            if on_send is not None:
                on_send()
            self._send_generation += 1
            self._pending = json.loads(payload)
            if isinstance(self._pending, dict) and self._pending.get("command") in _REPLACING_COMMANDS:
                # A replacement can succeed before later response construction
                # fails. Unknown delivery must not retain the old identity.
                self._ordinary_identity = None
                self._session_mode = None
            try:
                self._process.stdin.write(payload + b"\n")
                self._process.stdin.flush()
            except BaseException:
                # Delivery may be partial: preserve the exact request for diagnosis.
                raise
            return self._receive(self.timeout)

    def recover(self, timeout=None):
        """Read the outstanding response; sends no bytes and never retries a mutation."""
        with self._lock:
            if self._pending is None:
                raise RuntimeError("No pending request")
            return self._receive(self.timeout if timeout is None else timeout)

    def inspect(self, *, detail=None):
        """Inspect ordinary state; omitted/full preserves the original full response."""
        return self.call(self._response_detail({"command": "inspect"}, detail))

    @property
    def document_id(self):
        """Observed ordinary identity, or None when unknown/not ordinary/pending."""
        with self._lock:
            if self._pending is not None or self._session_mode != "ordinary" or self._ordinary_identity is None:
                return None
            return self._ordinary_identity["document_id"]

    def identity(self, *, refresh=False):
        """Return detached {document_id, revision}; operation guards stay explicit.

        Reuse authoritative ordinary responses. Unknown/refreshed identity uses
        compact inspect; existing callers acquire no new protocol dependency.
        """
        if not isinstance(refresh, bool):
            raise ValueError("refresh must be a bool")
        with self._lock:
            if self._pending is not None:
                raise RuntimeError("A response is pending; call recover() before reading identity")
            if self._session_mode in ("precise", "asset"):
                raise ValueError("ordinary identity unavailable in an active precise or asset session; use its explicit API")
            if not refresh and self._ordinary_identity is not None:
                return copy.deepcopy(self._ordinary_identity)
        self.inspect(detail="compact")
        with self._lock:
            if self._pending is not None:
                raise RuntimeError("A response is pending; call recover() before reading identity")
            if self._ordinary_identity is None:
                raise ValueError("compact inspect did not supply an ordinary document identity/revision")
            return copy.deepcopy(self._ordinary_identity)

    def save_current(self, path):
        """Save current content with explicit history retirement in the saved copy only."""
        return self.call({"command": "save_current", "path": str(path)})

    def _revision(self):
        if self.revision is None:
            self.inspect()
        if self.revision is None:
            raise ValueError("inspect did not supply a current revision")
        return self.revision

    @staticmethod
    def _response_detail(request, detail):
        if detail is not None:
            if detail not in ("full", "compact"):
                raise ValueError("detail must be 'full' or 'compact'")
            request["detail"] = detail
        return request

    def describe_operation(self, operation, *, detail=None):
        """Discover an operation; compact and full results have separate caches."""
        request = self._response_detail({"command": "describe_operation", "operation": operation}, detail)
        key = (operation, detail or "full")
        if key not in self._descriptions:
            self._descriptions[key] = self.call(request)
        return copy.deepcopy(self._descriptions[key])

    def describe_command(self, command, *, scope=None, detail=None):
        """Discover a JSONL request or a command inside an ordinary or asset transaction."""
        request = {"command": "describe_command", "command_name": command}
        if scope is not None:
            if scope not in ("transaction", "top_level", "asset_transaction"):
                raise ValueError("scope must be 'transaction', 'top_level' or 'asset_transaction'")
            request["scope"] = scope
        return self.call(self._response_detail(request, detail))

    def resolve_target(self, target):
        return self.call({"command": "resolve_target", "expected_revision": self._revision(), "target": target})

    def inspect_face(self, target, *, expected_document_id, expected_revision, token=None, max_corners=256):
        """Read one whole face without publishing; IDs remain scoped to the selected source."""
        request = {"command": "inspect_face", "expected_document_id": expected_document_id,
                   "expected_revision": expected_revision, "target": target, "max_corners": max_corners}
        if token is not None:
            request["token"] = token
        return self.call(request)

    def inspect_section(self, target, plane, *, expected_revision=None, token=None):
        """Read an ordinary cross-section; preserve the active program and any live token."""
        request = {"command": "inspect_section", "target": target, "plane": plane,
                   "expected_revision": self._revision() if expected_revision is None else expected_revision}
        if token is not None:
            request["token"] = token
        return self.call(request)

    def inspect_region(self, target, detail_limit=64):
        return self.call({"command": "inspect_region", "expected_revision": self._revision(), "target": target, "detail_limit": detail_limit})

    def inspect_assembly_clearance(self, assembly, params):
        return self.call({"command": "inspect_assembly_clearance", "assembly": assembly, "params": params})

    def inspect_surface_support(self, target_selection, params):
        return self.call({"command": "inspect_surface_support", "target_selection": target_selection, "params": params})

    def preflight(self, request):
        return self.call({"command": "preflight", "expected_revision": self._revision(), "request": request})

    def _edit(self, command, commands, goals, request_id, detail=None):
        commands = copy.deepcopy(list(commands))
        goals = list(goals)
        if goals:
            commands.append({"command": "check_goals", "goals": copy.deepcopy(goals)})
        return self.call(self._response_detail({"command": command, "expected_revision": self._revision(), "request_id": request_id or str(uuid.uuid4()), "commands": commands}, detail))

    def apply(self, commands, goals=(), request_id=None, *, detail=None):
        """Apply once; compact detail returns the native bounded receipt summary."""
        self._response_detail({}, detail)  # Reject before _revision() can inspect.
        return self._edit("apply", commands, goals, request_id, detail)

    def prepare(self, commands, goals=(), request_id=None, *, detail=None):
        """Prepare an edit; an explicit response detail also defaults its commit."""
        self._response_detail({}, detail)
        return Preview(self, self._edit("prepare", commands, goals, request_id, detail), detail=detail)

    def inspect_preview(self, token, target=None, detail_limit=64):
        request = {"command": "inspect_preview", "token": token, "detail_limit": detail_limit}
        if target is not None:
            request["target"] = target
        return self.call(request)

    def close(self):
        with self._lock:
            if self._closed:
                return
            self._closed = True
            if self._process.stdin:
                try:
                    self._process.stdin.close()
                except (BrokenPipeError, OSError):
                    pass
            try:
                self._process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                self._process.terminate()
                try:
                    self._process.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    self._process.kill()
                    self._process.wait()
            self._reader.join(timeout=2)
            self._process.stdout.close()
            self._stderr.close()

    def __enter__(self):
        from .mesh_rust_checks import _active_client
        if not hasattr(self, "_geometry_tokens"):
            self._geometry_tokens = []
        self._geometry_tokens.append(_active_client.set(self))
        return self

    def __exit__(self, exception_type, exception, traceback):
        from .mesh_rust_checks import _active_client
        if getattr(self, "_geometry_tokens", None):
            _active_client.reset(self._geometry_tokens.pop())
        try:
            self.close()
        except Exception:
            if exception_type is None:
                raise


class Preview:
    """A process-scoped opaque preview. A context discards it unless committed."""
    def __init__(self, client, result, *, detail=None):
        self.detail = detail
        self.client = client
        self.result = result
        self.token = result["token"]
        self._consumed = False

    def _live(self):
        if self._consumed:
            raise RuntimeError("Preview token has already been consumed")

    def inspect(self, target=None, detail_limit=64):
        self._live()
        return self.client.inspect_preview(self.token, target, detail_limit)

    def _consume(self):
        self._live()
        self._consumed = True

    def inspect_face(self, target, *, expected_document_id, max_corners=256):
        """Read one whole face from this live private candidate, including optional finish."""
        self._live()
        return self.client.inspect_face(target, expected_document_id=expected_document_id,
                                        expected_revision=self.result["base_revision"],
                                        token=self.token, max_corners=max_corners)

    def inspect_section(self, target, plane):
        """Read a section of this exact live candidate, without consuming it."""
        self._live()
        return self.client.inspect_section(target, plane,
                                           expected_revision=self.result["base_revision"], token=self.token)

    def commit(self, *, detail=None):
        """Publish once, inheriting prepare detail unless explicitly overridden."""
        self._live()
        # Once sent, timeout leaves consumption uncertain. Recover the response;
        # never submit this token a second time, including after stale rejection.
        return self.client._call(self.client._response_detail({"command": "commit", "token": self.token}, self.detail if detail is None else detail), on_send=self._consume)

    def discard(self):
        self._live()
        return self.client._call({"command": "discard", "token": self.token}, on_send=self._consume)

    def __enter__(self):
        self._live()
        return self

    def __exit__(self, exception_type, exception, traceback):
        if not self._consumed and self.client.pending_request is None:
            try:
                self.discard()
            except Exception:
                if exception_type is None:
                    raise
