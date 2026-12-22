"""Edit one literal contribution in a retained separable height drawing."""
from copy import deepcopy
from pathlib import Path
from tempfile import TemporaryDirectory

from .mesh_cage_edit import _f32, _resolve
from .mesh_delivery import _hash
from .mesh_dimension_policy import read_saved_dimension_target, retained_dimension_policy, _resolve_dimensions
from .mesh_export_checks import check_export
from .mesh_kernel import Client
from .mesh_measure import measure
from .mesh_parameter_guard import parameter_value
from .mesh_source_edit import ProgramSourceDocument, _equal, patch_source


def edit_height_knot(source, *, axis, station, expected, value, binary, out=".", reference=False):
    """Guard an original XY station and contribution, then verify the revised native drawing."""
    if axis not in ("x", "y"):
        raise ValueError("Choose x or y for the knot axis")
    station, expected, value = (float(parameter_value(v)) for v in (station, expected, value))
    if expected == value:
        raise ValueError("The requested knot edit must change its value")
    source = Path(source).resolve(strict=True)
    source_hash = _hash(source)
    with Client(binary, reference=reference) as client:
        doc = ProgramSourceDocument(client)
        snapshot = doc.load(source)
        spec = read_saved_dimension_target(client, snapshot)["target"]
        if spec.get("kind") != "separable_height_grid":
            raise ValueError("A saved separable_height_grid drawing is required")
        target, policy = retained_dimension_policy(spec)
        program = snapshot.get("program") or {}
        steps = program.get("steps", [])
        if len(steps) != 1 or steps[0]["action"]["kind"] != "separable_height_grid":
            raise ValueError("A single retained separable height grid step is required")
        step = steps[0]
        params = step["action"]["params"]
        declared = program.get("parameters", {})
        geom = deepcopy(spec)
        fields = {"x", "y", "f", "g", "base", "bottom"}
        _resolve_dimensions(geom, fields, spec.get("dimensions", {}), None)
        for key in fields:
            values = params[key] if isinstance(params[key], list) else [params[key]]
            original = geom[key] if isinstance(geom[key], list) else [geom[key]]
            if not _equal([_resolve(v, declared) for v in values], [float(n) for n in original]):
                raise ValueError("The native grid and saved drawing disagree on " + key)
        indices = [i for i, n in enumerate(geom[axis]) if _equal(float(n), station)]
        if len(indices) != 1:
            raise ValueError("Expected one authored station matching the exact coordinate")
        index = indices[0]
        field = "f" if axis == "x" else "g"
        native = params[field][index]
        for knot in (target[field][index], native):
            if isinstance(knot, dict):
                raise ValueError("Use a named parameter revision for a bound height knot")
            if not _equal(float(parameter_value(knot)), expected):
                raise ValueError("Expected value does not match the original literal contribution")
        # Preserve native addition order on both axes, including f64 cancellation.
        # Every upper vertex on the requested station must move after conversion.
        for other in geom["g" if axis == "x" else "f"]:
            if axis == "x":
                before = (geom["base"] + expected) + other
                after = (geom["base"] + value) + other
            else:
                before = (geom["base"] + other) + expected
                after = (geom["base"] + other) + value
            if _f32(before) == _f32(after):
                raise ValueError("Every upper vertex on the selected station must move in f32")
        measure(client, policy["checks"], snapshot=snapshot, metres_per_model_unit=1.0)
        with TemporaryDirectory(prefix="height-knot-") as scratch:
            obj = Path(scratch)/"original.obj"
            doc.export_obj(obj)
            check_export(obj, policy["export_checks"], mesh=snapshot["mesh"], scale=1.0)
    target[field][index] = value
    return patch_source(source, [dict(step=step["name"], path=["action", "params", field, index],
                                      expected=native, value=value)], binary=binary, out=out,
                        reference=reference, verify=True, receipt=True, dimension_policy=target,
                        expected_source_sha256=source_hash)
