"""Stage ordinary modeling CLI outputs and optionally verify their native reopen."""
from contextlib import contextmanager, ExitStack
import hashlib
import json
import os
from pathlib import Path
import tempfile

from .mesh_delivery import _hash
from .mesh_kernel import Client, KernelError
from .mesh_program import ProgramDocument


@contextmanager
def output_stage(output):
    directory = Path(output).resolve()
    try:
        directory.mkdir()
    except FileExistsError:
        if not directory.is_dir():
            raise
        created = False
    else:
        created = True
    try:
        with tempfile.TemporaryDirectory(dir=directory, prefix=".mesh-") as stage:
            yield directory, Path(stage)
    except BaseException:
        if created:
            try:
                directory.rmdir()
            except OSError:
                pass  # Preserve files placed here by other writers.
        raise


def publish_pair(directory, native, obj, *additional):
    """Publish staged files without replacement, rolling back this attempt on failure.

    Additional files (such as a receipt completion marker) are linked last.
    Readers can observe intermediate paths; this is not a group-atomic snapshot.
    """
    publish_files(directory, (native, obj, *additional))


def publish_files(directory, staged):
    """Link staged files without replacement. Undo our own links on failure."""
    def undo(src, dest):
        try:
            if os.path.samestat(src.stat(), dest.lstat()):
                dest.unlink()
        except FileNotFoundError:
            pass

    with ExitStack() as rollback:
        for src in staged:
            dest = directory / src.name
            os.link(src, dest)
            rollback.callback(undo, src, dest)
        rollback.pop_all()


def _checkpoint_capabilities(client):
    """Ask each live executor for its own backend, adapter and save policy."""
    try:
        return client.call({"command": "capabilities", "detail": "compact"})
    except KernelError as exc:
        # Older CLIs reject detail before dispatch. Fall back only on that
        # specific read-only schema error, never on a save or verification failure.
        diagnostic = exc.response.get("diagnostic")
        if (not isinstance(diagnostic, dict) or diagnostic.get("code") != "invalid_json"
                or not str(diagnostic.get("condition", "")).startswith("unknown field `detail`")):
            raise
        return client.call({"command": "capabilities"})


def save_full_history(document, path, *, dimension_target=None, expected_revision=None):
    """Prefer compact full-history JSON on binaries that advertise it."""
    if dimension_target is not None:
        if expected_revision is None:
            raise ValueError('Saving a dimension target requires the checked revision')
        return document.client.call({'command': 'save_with_dimension_target',
                                     'path': str(path), 'expected_revision': expected_revision,
                                     'target': dimension_target})
    capabilities = _checkpoint_capabilities(document.client)
    contract = capabilities.get("full_history_checkpoint", {})
    if contract.get("compact_command") == "save_compact" and contract.get("history_policy") == "full":
        return document.client.call({"command": "save_compact", "path": str(path)})
    return document.save(path)


def program_digest(program):
    """Hash the entire retained program, preserving integers and signed zero."""
    return hashlib.sha256(json.dumps(program, sort_keys=True, separators=(",", ":"),
                                     allow_nan=False).encode()).hexdigest()


def verify_reopen(client, native, obj, *, saved=None, metres_per_model_unit=1.0,
                  staged_export=False, expected_program_sha256=None,
                  expected_dimension_target=None):
    """Compare document identity, revision, backend and exported OBJ on fresh load.

    The live client must stay idle during verification. Pass the native save
    response when available to avoid requesting the full active mesh again.
    Default verification is read-only. Internal publishers can opt into
    staged_export to replace their private staged OBJ with the second-process
    export, only after every verification has passed.
    """
    identity = saved if saved is not None else client.inspect()
    capabilities = _checkpoint_capabilities(client)
    with Client(client.binary, reference=client.reference, timeout=client.timeout) as other:
        document = ProgramDocument(other)
        loaded = document.load(native)
        actual = _checkpoint_capabilities(other)
        for key in ("backend", "adapter"):
            if actual[key] != capabilities[key]:
                raise ValueError(f"Reopened with a different {key}")
        for key in ("document_id", "revision"):
            if loaded[key] != identity[key]:
                raise ValueError(f"Native reopen changed {key}")
        if expected_program_sha256 is not None:
            if program_digest(loaded.get("program")) != expected_program_sha256:
                raise ValueError("Native reopen changed the retained program")
        target_evidence = None
        if expected_dimension_target is not None:
            from .mesh_dimension_policy import read_saved_dimension_target
            target_evidence = read_saved_dimension_target(other, loaded)
            if program_digest(target_evidence['target']) != program_digest(expected_dimension_target):
                raise ValueError('Native reopen changed the retained dimension target')
        with tempfile.TemporaryDirectory(dir=native.parent) as scratch:
            reproduced = Path(scratch) / "reopened.obj"
            document.export_obj(reproduced, metres_per_model_unit)
            digest = _hash(obj)
            if _hash(reproduced) != digest:
                raise ValueError("Reopened native export differs from the submitted OBJ")
            # A reproducible export might still differ from the source topology. Read
            # the OBJ separately and compare invariants shared by polygons and triangles.
            from .mesh_obj_check import check_obj
            mesh = loaded["mesh"]
            expected = {"counts": {k: mesh[k] for k in ("vertices", "triangles", "components", "boundary_edges")},
                        "topology": {"euler_characteristic": mesh["euler_characteristic"]}}
            expected["counts"]["boundary_loops"] = len(mesh["boundary_loops"])
            topology = check_obj(obj, expected=expected)
            empty = (mesh["vertices"] == mesh["triangles"] == 0
                     and not topology["expected_mismatches"]
                     and [issue["code"] for issue in topology["issues"]] == ["empty_surface"])
            if not topology["ok"] and not empty:
                raise ValueError(f"OBJ topology audit failed: {topology['issues']} {topology['expected_mismatches']}")
            if staged_export:
                os.replace(reproduced, obj)
    result = {"backend": actual["backend"], "adapter": actual["adapter"],
            "document_id": identity["document_id"], "revision": identity["revision"],
            "export_sha256": digest, "submitted_export_from_second_fresh_process": staged_export,
            "retained_program_sha256": expected_program_sha256, "reproducible_export_bytes": True, "obj_topology": topology}
    if target_evidence is not None:
        result['dimension_target'] = target_evidence
    return result
