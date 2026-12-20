"""Small builders for native ordinary construction programs.

For saved files use mesh.describe_edits and mesh.edit_files. For a live
document use doc.set_parameters(...) for controls or
doc.surface().vertices(where={"z": 1}, count=4, remember="rim").shift(z=.2).apply().

This module serializes the kernel's ProgramAction/Scalar/Target vocabulary. It
performs no geometry, invents no IDs and adds no alternate modeling semantics.
"""
from collections.abc import Mapping
from dataclasses import dataclass


@dataclass(frozen=True)
class Parameter:
    name: str
    value: float
    min: float
    max: float

    def ref(self, scale=1, offset=0):
        """An authored affine Scalar reference, evaluated by the native kernel."""
        return ParameterReference(self, scale, offset)


@dataclass(frozen=True)
class ParameterReference:
    parameter: Parameter
    scale: float = 1
    offset: float = 0


def _encode(value, parameters):
    if isinstance(value, Parameter):
        definition = {"value": value.value, "min": value.min, "max": value.max}
        if value.name in parameters and parameters[value.name] != definition:
            raise ValueError("Conflicting declarations for parameter " + value.name)
        parameters[value.name] = definition
        return {"parameter": value.name}
    if isinstance(value, ParameterReference):
        result = _encode(value.parameter, parameters)
        return dict(result, scale=value.scale, offset=value.offset)
    if isinstance(value, Mapping):
        return {key: _encode(item, parameters) for key, item in value.items()}
    if isinstance(value, (tuple, list)):
        return [_encode(item, parameters) for item in value]
    return value


def output_target(step, role, entity_kind, *, count=None, min_count=None, max_count=None):
    """Name an output with explicit cardinality; native evaluation checks its contents."""
    if count is not None:
        if min_count is not None or max_count is not None:
            raise ValueError("Use count or min_count/max_count")
        min_count = max_count = count
    if (type(min_count) is not int or type(max_count) is not int
            or not 1 <= min_count <= max_count <= 100000):
        raise ValueError("Require 1 <= min_count <= max_count <= 100000")
    return {"source": {"kind": "output", "step": step, "role": role},
            "entity_kind": entity_kind, "min_count": min_count, "max_count": max_count}


class Program:
    """Ordered native actions. Discover exact fields through Client/schema first.

    add accepts either a complete action mapping or a native kind and fields.
    Parameter objects anywhere in typed Scalar fields declare named parameters.
    Literal protocol mappings (including nested bodies/resources) pass through.
    """
    def __init__(self, *, parameters=()):
        self.steps = []
        self.parameters = list(parameters)

    def add(self, name, action, **fields):
        if isinstance(action, str):
            action = dict(fields, kind=action)
        elif fields:
            raise ValueError("Fields require an action kind string")
        elif not isinstance(action, Mapping):
            raise TypeError("action must be a native kind string or mapping")
        # Copy and preserve Python Parameter objects until serialization.
        import copy
        self.steps.append({"name": name, "action": copy.deepcopy(action)})
        return self

    def edit(self, name, target, operation, **fields):
        """Add the native edit action; operation is its own typed envelope."""
        if isinstance(operation, str):
            operation = dict(fields, kind=operation)
        elif fields:
            raise ValueError("Fields require an operation kind string")
        return self.add(name, "edit", target=target, operation=operation)

    def body(self, name, program, *, outputs=None):
        """Define an earlier, isolated named operand sharing the outer parameters."""
        if not isinstance(program, Program):
            raise TypeError("body requires an ordinary Program")
        # Copy both the steps and explicit declarations. A raw Scalar mapping
        # may reference a declaration that does not occur as a Parameter object.
        fields = {"steps": program.steps, "outputs": {} if outputs is None else outputs}
        self.add(name, "body", **fields)
        self.parameters.extend(program.parameters)
        return self

    def boolean_body(self, name, mode, body, *, offset=(0, 0, 0),
                     matrix=((1, 0, 0), (0, 1, 0), (0, 0, 1)), material=None):
        """Combine the main solid with a placed copy of an earlier named body."""
        fields = {"mode": mode, "body": body, "matrix": matrix, "offset": offset}
        if material is not None:
            fields["material"] = material
        return self.add(name, "boolean_body", **fields)

    def program(self):
        """Return a fresh JSON-compatible native version-1 definition."""
        parameters = {}
        for parameter in self.parameters:
            if not isinstance(parameter, Parameter):
                raise TypeError("parameters must contain Parameter declarations")
            _encode(parameter, parameters)
        steps = _encode(self.steps, parameters)
        return {"version": 1, "parameters": parameters, "steps": steps}


class ProgramDocument:
    """Borrow a Client for ordinary programs; no sidecars or mutation retries.

    build captures the current ordinary mesh as the immutable program base and
    requires no active program. load explicitly replaces the current document.
    Reports, executor choice, timeout recovery and revision guards remain native.
    """
    def __init__(self, client):
        self.client = client

    def build(self, program, *, detail=None):
        definition = program.program() if isinstance(program, Program) else program
        commands = [{"command": "define_program", "program": definition}]
        if detail is None:
            return self.client.apply(commands)
        return self.client.apply(commands, detail=detail)

    def set_parameters(self, **values):
        """Set numeric controls using the original keyword parameter names."""
        return self.set_parameter_values(values)

    def set_parameter_values(self, values, *, detail=None):
        """Set a mapping of numeric controls with optional native response detail.

        Mapping keys remain parameter names, including detail and values.
        Revision guards, receipts and timeout recovery are owned by Client.apply.
        """
        if not isinstance(values, Mapping):
            raise TypeError("values must be a mapping of parameter names to values")
        commands = [{"command": "set_parameters", "values": dict(values)}]
        if detail is None:
            return self.client.apply(commands)
        return self.client.apply(commands, detail=detail)

    def inspect(self):
        return self.client.inspect()

    def surface(self, step="body"):
        """Open one indexed step for count-checked local edits on this revision."""
        from .mesh_surface_edit import SurfaceEdit
        return SurfaceEdit(self.client, step)

    def inspect_path(self, name, *, document_id, revision, distances=(), parameterization=None):
        """Read a guarded published path, optionally in direct clothoid or circular-arc ideal arclength."""
        request = {"command": "inspect_document_path",
                   "expected_document_id": document_id, "expected_revision": revision,
                   "name": name, "distances": list(distances)}
        if parameterization is not None:
            if parameterization not in ("ideal_clothoid_arclength", "ideal_arc_arclength"):
                raise ValueError("parameterization must be 'ideal_clothoid_arclength' or 'ideal_arc_arclength'")
            request["parameterization"] = parameterization
        return self.client.call(request)

    def inspect_program(self, *, document_id, revision, detail=None):
        """List published steps and controls, or request the complete authored program."""
        request = {"command": "inspect_program", "expected_document_id": document_id,
                   "expected_revision": revision}
        return self.client.call(self.client._response_detail(request, detail))

    def save(self, path):
        """Save native editable content and history; parent directory must exist."""
        return self.client.call({"command": "save", "path": str(path)})

    def load(self, path, *, detail=None):
        """Replace the ordinary document with native, revision-guarded recovery.

        Compact detail uses the observed revision, inspecting only when unknown.
        Omitted/full detail preserves the fresh inspection and full response.
        """
        request = self.client._response_detail({"command": "load", "path": str(path)}, detail)
        request["expected_revision"] = (self.client._revision() if detail == "compact"
                                        else self.client.inspect()["revision"])
        return self.client.call(request)

    def export_obj(self, path, metres_per_model_unit=1.0):
        """Export actual kernel triangles with explicit metre coordinates."""
        return self.client.call({"command": "export_obj", "path": str(path),
            "triangulated": True, "units": "metres",
            "metres_per_model_unit": metres_per_model_unit})

    def export_glb(self, path, options=None):
        """Export native triangles; author model coordinates in metres for GLB."""
        request = {"command": "export_glb", "path": str(path)}
        if options is not None:
            request["options"] = options
        return self.client.call(request)
