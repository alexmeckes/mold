"""Revision-scoped edits of one named indexed step in an ordinary program."""
from collections.abc import Mapping
from copy import deepcopy
import os
from pathlib import Path
import uuid

from .mesh_native_io import fingerprint, snapshot
from .mesh_edit_info import select_step
from .mesh_kernel import Client, Preview
from .mesh_output import output_stage, program_digest, save_full_history, verify_reopen
from .mesh_parameter_guard import parameter_value
from .mesh_program import ProgramDocument, output_target
from .mesh_surface_plan import SurfacePlan


class SurfaceEdit(SurfacePlan):
    """One frozen selection domain. Submit it once via apply() or prepare()."""

    def __init__(self, client, step="body"):
        self._client = client
        self._generation = None
        source = client._call({"command": "inspect"}, on_send=self._pin)
        self._original = source.get("program")
        name = select_step(self._original, step)
        steps = self._original["steps"]
        self._index = next(i for i, s in enumerate(steps) if s["name"] == name)
        self._identity = {key: source[key] for key in ("document_id", "revision")}
        target = client._call({"command": "read_dimension_target"}, on_send=self._pin)
        if any(target[key] != value for key, value in self._identity.items()):
            raise ValueError("Dimension target belongs to a different document snapshot")
        if target["target"] is not None:
            raise ValueError("Use a dimension-aware edit for a retained dimension target")
        super().__init__(steps[self._index]["action"]["params"], self._original["parameters"])

    @property
    def step(self):
        return self._original["steps"][self._index]["name"]

    def controls(self):
        """Return the live program's named parameter values at the frozen revision."""
        return {name: control["value"] for name, control in self._parameters.items()}

    def target(self, group, *, count):
        """Build the count-checked native vertex target for a remembered group."""
        self._indices(group, count, None, None)
        return output_target(self.step, "vertices.group_" + group, "vertex", count=count)

    def _pin(self):
        # Runs under Client's send lock. A load can replace the document without
        # increasing the revision, even when another thread owns the request.
        if self._generation is not None and self._client._send_generation != self._generation:
            raise RuntimeError("Stale surface edit after an intervening request. Reopen the step.")
        self._generation = self._client._send_generation + 1

    def _submit(self, mode, goals, parameters=None):
        expected = deepcopy(self._original)
        if parameters is None:
            expected["steps"][self._index]["action"]["params"] = self.result()
            command = {"command": "replace_program", "program": expected}
        else:
            if not isinstance(parameters, Mapping) or not parameters:
                raise ValueError("Provide a nonempty mapping of retained parameters")
            values = {}
            for key, number in parameters.items():
                if type(key) is not str or key not in expected["parameters"]:
                    raise ValueError(f"Unknown retained parameter {key!r}")
                values[key] = float(parameter_value(number))
                expected["parameters"][key]["value"] = values[key]
            if program_digest(expected) == program_digest(self._original):
                raise ValueError("No parameter value changed")
            command = {"command": "set_parameters", "values": values}
        commands = [command]
        goals = list(goals)
        if goals:
            commands.append({"command": "check_goals", "goals": goals})

        def consume():
            self._pin()
            self._generation = -1

        result = self._client._call({
            "command": mode, "request_id": str(uuid.uuid4()), "commands": commands,
            "expected_revision": self._identity["revision"], "detail": "compact",
        }, on_send=consume)
        return result, expected

    def prepare(self, *, goals=()):
        """Regenerate privately. Use as a context manager and commit the reviewed token."""
        result, _ = self._submit("prepare", goals)
        return Preview(self._client, result, detail="compact")

    def apply(self, *, goals=()):
        """Regenerate all dependent steps and publish once if the native checks pass."""
        result, _ = self._submit("apply", goals)
        return result


def revise_surface(source, destination, *, binary, edit=None, parameters=None,
                   step="body", reference=False, goals=(), expected_source_sha256=None):
    """Create one independently reopened native revision without replacing a file.

    Supply an edit callback on the frozen surface or a mapping of existing
    program controls. Parameter changes affect every step sharing the control.
    """
    if (edit is None) == (parameters is None) or (edit is not None and not callable(edit)):
        raise ValueError("Choose exactly one edit callback or parameters mapping")
    # A callback may change cwd. Never let that redirect inputs or publication.
    source, destination = Path(source).absolute(), Path(destination).absolute()
    if os.path.lexists(destination):
        raise FileExistsError(destination)
    with Client(binary, reference=reference) as client:
        return _revise_surface(client, source, destination, edit=edit, parameters=parameters,
                               step=step, goals=goals, expected_source_sha256=expected_source_sha256)


def _revise_surface(client, source, destination, *, edit=None, parameters=None, step=None,
                    goals=(), expected_source_sha256=None, expected_identity=None):
    """Reuse only the writer. Every result still reopens in a fresh verifier."""
    doc = ProgramDocument(client)
    with snapshot(source, expected_sha256=expected_source_sha256) as (private, original):
        loaded = doc.load(private, detail="compact")
    if expected_identity is not None and (loaded["document_id"], loaded["revision"]) != expected_identity:
        raise ValueError("Document identity or revision differs from inspection")
    surface = doc.surface(step)
    if edit is not None:
        edit(surface)
    _, expected = surface._submit("apply", goals, parameters)
    identity = surface._identity
    report = dict(document_id=identity["document_id"], input_revision=identity["revision"],
                  output_revision=identity["revision"] + 1, step=surface.step, source_sha256=original[0],
                  before_program_sha256=program_digest(surface._original),
                  after_program_sha256=program_digest(expected))
    if parameters is None:
        report["surface"] = surface.summary()
    else:
        report["parameters"] = {k: expected["parameters"][k]["value"] for k in parameters}
    with output_stage(destination.parent) as (_, stage):
        native, obj = stage / "revision.native.json", stage / "check.obj"
        saved = save_full_history(doc, native)
        if (saved["document_id"] != report["document_id"]
                or saved["revision"] != report["output_revision"]):
            raise ValueError("Expected exactly one revision of the original document")
        doc.export_obj(obj)
        report["verification"] = verify_reopen(
            client, native, obj, saved=saved, expected_program_sha256=report["after_program_sha256"])
        if fingerprint(source) != original:
            raise ValueError("Source changed during revision")
        report["destination"] = str(destination)
        report["native_sha256"] = fingerprint(native)[0]
        os.link(native, destination)
    return report
