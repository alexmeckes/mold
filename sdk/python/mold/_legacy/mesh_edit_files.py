"""Inspect a set of native indexed parts and publish verified revisions by file key."""
from collections.abc import Mapping
from pathlib import Path
import os

from .mesh_dimension_policy import read_saved_dimension_target
from .mesh_edit_info import edit_info
from .mesh_kernel import Client, KernelError
from .mesh_moves import compile_moves
from .mesh_native_io import fingerprint, snapshot
from .mesh_output import output_stage, publish_files
from .mesh_program import ProgramDocument
from .mesh_surface_edit import _revise_surface

_SUFFIXES = (".native.json", ".mesh.json")
_MAX_FILES = 64


def _sources(source, keys=None):
    path = Path(source).absolute()
    if not path.exists():
        raise FileNotFoundError(path)
    directory = path.is_dir()
    inputs = {}
    for item in (path.iterdir() if directory else (path,)):
        suffix = next((s for s in _SUFFIXES if item.name.endswith(s)), None)
        if directory and suffix is None:
            continue
        key = item.name[:-len(suffix)] if suffix else item.stem
        if keys is not None and key not in keys:
            continue
        if not item.is_file():
            raise ValueError(f"Expected a native file at {item}")
        if not key or key in inputs:
            raise ValueError(f"Expected distinct nonempty native file keys, got {key!r}")
        inputs[key] = item
        if len(inputs) > _MAX_FILES:
            raise ValueError(f"Select at most {_MAX_FILES} native files at once")
    if not inputs and keys is None:
        raise ValueError(f"No *.native.json or *.mesh.json files in {path}")
    return dict(sorted(inputs.items()))


def describe_edits(source, *, binary, reference=False, step=None, limit=8, detail="full"):
    """Read controls, bindings, groups, exact levels and source guards by file key.

    A single file may have any name. Directory scans are nonrecursive. Pass
    this result to edit_files as expected= to pin the files you inspected.
    Use detail="compact" for a controls map with values and affected coordinates.
    """
    inputs = _sources(source)
    entries = {}
    with Client(binary, reference=reference) as client:
        doc = ProgramDocument(client)
        for key, path in inputs.items():
            try:
                with snapshot(path) as (private, original):
                    state = doc.load(private)
                    info = edit_info(state, step=step, limit=limit, detail=detail)
                    target = read_saved_dimension_target(client, state, require_current=False)
            except (ValueError, KernelError) as exc:
                raise ValueError(f"{path.name}: {exc}") from exc
            if target["target"] is not None:
                info["requires_dimension_edit"] = True
            entries[key] = dict(file=path.name, source_sha256=original[0], **info)
    return entries


def _change(spec):
    if callable(spec):
        return dict(edit=spec)
    if isinstance(spec, list):
        return dict(edit=compile_moves(spec))
    if isinstance(spec, Mapping) and spec:
        return dict(parameters=dict(spec))
    raise ValueError("Use a nonempty mapping of control values, a list of moves or a callback")


def edit_files(source, destination, changes, *, binary, reference=False, step=None, expected=None):
    """Edit selected native files and keep their names. No existing files are overwritten.

    Each key maps to parameter values, a list of vertex moves, or a planning
    callback. Every part must pass independent native reopen before publication.
    """
    if not isinstance(changes, Mapping) or not 1 <= len(changes) <= _MAX_FILES:
        raise ValueError(f"Provide a mapping of 1..{_MAX_FILES} file keys to edits")
    inputs = _sources(source, changes)
    if expected is not None and not isinstance(expected, Mapping):
        raise ValueError("expected must be the result of describe_edits")
    output = Path(destination).resolve()
    plans = {}
    originals = {}
    for key, spec in changes.items():
        if not isinstance(key, str) or key not in inputs:
            raise ValueError(f"Unknown file key {key!r}. Get keys with describe_edits or edit-info.")
        path = inputs[key]
        if os.path.lexists(output / path.name):
            raise FileExistsError(output / path.name)
        originals[key] = fingerprint(path)
        digest = originals[key][0]
        selected = step
        identity = None
        if expected is not None:
            entry = expected.get(key)
            if (not isinstance(entry, Mapping) or entry.get("file") != path.name
                    or entry.get("source_sha256") != digest or not entry.get("step")
                    or type(entry.get("revision")) is not int or not entry.get("document_id")
                    or (step is not None and step != entry["step"])):
                raise ValueError(f"{key}: source or step differs from inspection")
            selected = entry["step"]
            identity = entry["document_id"], entry["revision"]
        try:
            plans[key] = dict(step=selected, expected_source_sha256=digest,
                              expected_identity=identity, **_change(spec))
        except ValueError as exc:
            raise ValueError(f"{key}: {exc}") from exc

    reports = {}
    with output_stage(output) as (directory, stage):
        with Client(binary, reference=reference) as writer:
            for key, plan in plans.items():
                path = inputs[key]
                try:
                    report = _revise_surface(writer, path, stage / path.name, **plan)
                except (ValueError, KernelError) as exc:
                    raise ValueError(f"{key}: {exc}") from exc
                report["destination"] = str(directory / path.name)
                reports[key] = report
        for key, report in reports.items():
            path = inputs[key]
            if (fingerprint(path) != originals[key]
                    or fingerprint(stage / path.name)[0] != report["native_sha256"]):
                raise ValueError(f"{key}: input or staged output changed before publication")
        publish_files(directory, (stage / inputs[key].name for key in reports))
    return reports
