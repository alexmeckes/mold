"""Standard-library JSONL client for mesh-cli. Mutations are never retried.

Python integers retain u64 IDs exactly. GPU execution is the default; reference
execution must be explicitly requested. Use recover() after a timeout to receive
that outstanding response before submitting any other request. The timeout bounds
response waiting; writing a request requires a child that continues reading stdin.
"""
import copy
import json
import os
import queue
import subprocess
import tempfile
import threading
import uuid

MAX_REQUEST_BYTES = 1024 * 1024


class KernelError(RuntimeError):
    def __init__(self, response):
        self.response = response
        super().__init__(response.get("error", "kernel request failed"))


class RequestTimeout(TimeoutError):
    def __init__(self, request):
        self.request = copy.deepcopy(request)
        super().__init__("Response timed out; call recover() to receive the same pending request. No retry was sent.")


class Client:
    def __init__(self, binary, reference=False, timeout=60):
        self.timeout = timeout
        self.revision = None
        self._lock = threading.Lock()
        self._responses = queue.Queue()
        self._pending = None
        self._closed = False
        self._descriptions = {}
        self._stderr = tempfile.TemporaryFile()
        args = [str(binary), "run"]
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
        size = os.fstat(self._stderr.fileno()).st_size
        return os.pread(self._stderr.fileno(), limit, max(0, size - limit)).decode("utf-8", errors="replace")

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
        if not response["ok"]:
            raise KernelError(response)
        # Focused discovery depends on the active document type. Invalidate only
        # after a successful transition, including a response drained by recover().
        if request is not None and request.get("command") in ("precise_begin", "precise_load"):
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
            self._pending = json.loads(payload)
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

    def inspect(self):
        return self.call({"command": "inspect"})

    def save_current(self, path):
        """Save current content with explicit history retirement in the saved copy only."""
        return self.call({"command": "save_current", "path": str(path)})

    def _revision(self):
        if self.revision is None:
            self.inspect()
        if self.revision is None:
            raise ValueError("inspect did not supply a current revision")
        return self.revision

    def describe_operation(self, operation):
        if operation not in self._descriptions:
            self._descriptions[operation] = self.call({"command": "describe_operation", "operation": operation})
        return copy.deepcopy(self._descriptions[operation])

    def describe_command(self, command):
        return self.call({"command": "describe_command", "command_name": command})

    def resolve_target(self, target):
        return self.call({"command": "resolve_target", "expected_revision": self._revision(), "target": target})

    def inspect_region(self, target, detail_limit=64):
        return self.call({"command": "inspect_region", "expected_revision": self._revision(), "target": target, "detail_limit": detail_limit})

    def inspect_assembly_clearance(self, assembly, params):
        return self.call({"command": "inspect_assembly_clearance", "assembly": assembly, "params": params})

    def inspect_surface_support(self, target_selection, params):
        return self.call({"command": "inspect_surface_support", "target_selection": target_selection, "params": params})

    def preflight(self, request):
        return self.call({"command": "preflight", "expected_revision": self._revision(), "request": request})

    def _edit(self, command, commands, goals, request_id):
        commands = copy.deepcopy(list(commands))
        goals = list(goals)
        if goals:
            commands.append({"command": "check_goals", "goals": copy.deepcopy(goals)})
        return self.call({"command": command, "expected_revision": self._revision(), "request_id": request_id or str(uuid.uuid4()), "commands": commands})

    def apply(self, commands, goals=(), request_id=None):
        return self._edit("apply", commands, goals, request_id)

    def prepare(self, commands, goals=(), request_id=None):
        return Preview(self, self._edit("prepare", commands, goals, request_id))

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
        return self

    def __exit__(self, exception_type, exception, traceback):
        try:
            self.close()
        except Exception:
            if exception_type is None:
                raise


class Preview:
    """A process-scoped opaque preview. A context discards it unless committed."""
    def __init__(self, client, result):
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

    def commit(self):
        self._live()
        # Once sent, timeout leaves consumption uncertain. Recover the response;
        # never submit this token a second time, including after stale rejection.
        return self.client._call({"command": "commit", "token": self.token}, on_send=self._consume)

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
