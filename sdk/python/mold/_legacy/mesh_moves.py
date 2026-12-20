"""Validate ordered edits for one frozen indexed surface."""
from copy import deepcopy

from .mesh_cage_edit import _validate_selector
from .mesh_parameter_guard import parameter_value


def _operation(item, index):
    label = f"edits[{index}]"
    if not isinstance(item, dict):
        raise ValueError(f"{label} requires an object")
    options = item.copy()
    op = options.pop("op", "move" if "to" in item or "delta" in item else None)
    allowed = {"group", "face_group", "where", "between", "count"}
    if op == "remember":
        allowed.add("name")
        if "name" not in options:
            raise ValueError(f"{label} requires name")
    elif op == "move":
        allowed.update(("to", "delta", "remember"))
        if ("to" in options) == ("delta" in options):
            raise ValueError(f"{label} requires exactly one of to or delta")
    else:
        raise ValueError(f"{label} requires op remember or move")
    if options.keys() - allowed:
        raise ValueError(f"{label} unknown fields {sorted(options.keys() - allowed)}")
    for key in options.keys() & {"name", "group", "face_group", "remember"}:
        if not isinstance(options[key], str) or not options[key].strip():
            raise ValueError(f"{label}.{key} requires a nonempty string")
    for key in options.keys() & {"where", "between", "to", "delta"}:
        axes = options[key]
        if not isinstance(axes, dict) or not axes or axes.keys() - {"x", "y", "z"}:
            raise ValueError(f"{label}.{key} requires an x/y/z object")
        if key in ("to", "delta"):
            for axis, value in axes.items():
                try:
                    parameter_value(value)
                except ValueError as error:
                    raise ValueError(f"{label}.{key}.{axis} {error}") from error
    try:
        _validate_selector(options.get("count"), options.get("group", options.get("face_group")),
                           options.get("where"), between=options.get("between"))
    except ValueError as error:
        raise ValueError(f"{label} {error}") from error
    return op, deepcopy(options)


def _apply_operation(surface, op, options):
    if op == "remember":
        surface.remember(**options)
    elif "remember" in options:
        filters = {k: v for k, v in options.items() if k not in ("to", "delta")}
        vertices = surface.vertices(**filters)
        if "to" in options:
            vertices.set(**options["to"])
        else:
            vertices.shift(**options["delta"])
    else:
        surface.move(**options)


def compile_moves(items):
    """Validate and freeze 1–64 edits, returning a callback for one surface plan."""
    if not isinstance(items, list) or not 1 <= len(items) <= 64:
        raise ValueError("Expected a JSON array of 1–64 edits")
    operations = [_operation(item, index) for index, item in enumerate(items)]

    def apply(surface):
        for index, (op, options) in enumerate(operations):
            try:
                _apply_operation(surface, op, options)
            except ValueError as error:
                raise ValueError(f"edits[{index}] {error}") from error

    return apply
