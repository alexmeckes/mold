"""Named axis-aligned boxes backed by native ordinary local-part assets.

Arithmetic stays in Python/native f64; the kernel retains all geometry guards.
Build in a fresh ordinary Client. No mutation is retried, baked, or history-retired.
Use Client.recover() after a response timeout before continuing.
"""
import copy
import math
import sys
import unicodedata
import uuid

from .mesh_kernel import Client

__all__ = ["Layout", "Expr", "Assembly"]


def _number(value):
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise ValueError("expected a finite number representable as f64")
    try:
        result = float(value)
    except OverflowError:
        raise ValueError("expected a finite number representable as f64") from None
    if not math.isfinite(result) or result != value:
        raise ValueError("expected a finite number representable as f64")
    return result


def _name(value):
    if (not isinstance(value, str) or not 1 <= len(value.encode("utf-8")) <= 128
            or any(unicodedata.category(c) == "Cc" for c in value)):
        raise ValueError("names need 1–128 UTF-8 bytes and no control characters")
    return value


def _expression_range(tree, parameters):
    """Conservative f64 interval under the native retained parameter bounds.

    Each basic arithmetic operator is monotone between endpoint extrema and
    rounds as f64 in both Python and native evaluation. Correlated references
    are deliberately treated independently; this can reject safe expressions.
    """
    kind = tree['kind']
    if kind == 'literal':
        return tree['value'], tree['value']
    if kind == 'reference':
        declaration = parameters[tree['name']]
        return declaration['min'], declaration['max']
    if kind == 'negate':
        lo, hi = _expression_range(tree['value'], parameters)
        return -hi, -lo
    a, b = _expression_range(tree['left'], parameters)
    c, d = _expression_range(tree['right'], parameters)
    if kind == 'add':
        bounds = (a + c, b + d)
    elif kind == 'subtract':
        bounds = (a - d, b - c)
    elif kind == 'multiply':
        values = (a*c, a*d, b*c, b*d)
        bounds = min(values), max(values)
    elif kind == 'divide':
        if c <= 0 <= d:
            raise ValueError('spacing expression denominator range includes zero')
        values = (a/c, a/d, b/c, b/d)
        bounds = min(values), max(values)
    else:
        raise ValueError('unsupported spacing expression')
    if not all(math.isfinite(value) for value in bounds):
        raise ValueError('spacing expression range is not finite over parameter bounds')
    return bounds


class Expr:
    """Immutable layout-owned arithmetic expression; construct via parameter()."""
    __slots__ = ("_owner", "_tree", "_value", "_dependent", "_nodes", "_depth")

    def __init__(self, owner, tree, value, dependent, nodes=1, depth=1):
        if nodes > 4096 or depth > 32:
            raise ValueError("expression exceeds native 4096-node/32-depth bounds")
        object.__setattr__(self, "_nodes", nodes)
        object.__setattr__(self, "_depth", depth)
        object.__setattr__(self, "_owner", owner)
        object.__setattr__(self, "_tree", tree)
        object.__setattr__(self, "_value", _number(value))
        object.__setattr__(self, "_dependent", dependent)

    def __setattr__(self, name, value):
        raise AttributeError("expressions are immutable")

    def _binary(self, other, kind, calculate):
        other = self._owner._expr(other)
        try:
            value = calculate(self._value, other._value)
        except ZeroDivisionError:
            raise ValueError("division by zero") from None
        return Expr(self._owner, {"kind": kind, "left": self._tree, "right": other._tree},
                    value, self._dependent or other._dependent,
                    1 + self._nodes + other._nodes, 1 + max(self._depth, other._depth))

    def __add__(self, other):
        return self._binary(other, "add", lambda a, b: a + b)

    def __sub__(self, other):
        return self._binary(other, "subtract", lambda a, b: a - b)

    def __mul__(self, other):
        return self._binary(other, "multiply", lambda a, b: a * b)

    def __truediv__(self, other):
        return self._binary(other, "divide", lambda a, b: a / b)

    def __radd__(self, other):
        return self._owner._expr(other) + self

    def __rsub__(self, other):
        return self._owner._expr(other) - self

    def __rmul__(self, other):
        return self._owner._expr(other) * self

    def __rtruediv__(self, other):
        return self._owner._expr(other) / self

    def __neg__(self):
        return Expr(self._owner, {"kind": "negate", "value": self._tree},
                    -self._value, self._dependent, self._nodes + 1, self._depth + 1)


class Layout:
    """Collect distinct named boxes, then publish them in one asset transaction."""
    def __init__(self):
        self._parameters = {}
        self._boxes = {}
        self._bounds = {}

    def _expr(self, value):
        if isinstance(value, Expr):
            if value._owner is not self:
                raise ValueError("expression belongs to a different Layout")
            return value
        value = _number(value)
        return Expr(self, {"kind": "literal", "value": value}, value, False)

    def parameter(self, name, value, *, min, max):
        """Declare one bounded shared control; duplicate names reject."""
        name = _name(name)
        value, lower, upper = map(_number, (value, min, max))
        if name in self._parameters:
            raise ValueError("duplicate parameter: " + name)
        if not lower <= value <= upper:
            raise ValueError("parameter requires min <= value <= max")
        if len(self._parameters) >= 128:
            raise ValueError("at most 128 parameters")
        self._parameters[name] = {"value": value, "min": lower, "max": upper}
        return Expr(self, {"kind": "reference", "name": name}, value, True)

    def split_span(self, lo, hi, count, *, gap=0, margin=0):
        """Return equal, parameter-bound intervals with retained end margins and gaps.

        Coordinates and clearances use model units. Pass the returned endpoints
        to box() so resizing the span updates each box through native bindings.
        """
        if type(count) is not int or not 1 <= count <= 126:
            raise ValueError("span count must be an integer from 1 to 126")
        numeric_gap = not isinstance(gap, Expr)
        gap, margin = self._expr(gap), self._expr(margin)
        for label, expression in (('gap', gap), ('margin', margin)):
            lower, _ = _expression_range(expression._tree, self._parameters)
            if lower < 0:
                raise ValueError(label + ' must be provably nonnegative over retained parameter bounds')
        left, right = self._expr(lo) + margin, self._expr(hi) - margin
        # Preserve the legacy literal product and expression resource footprint.
        total_gap = (count - 1) * gap._value if numeric_gap else (count - 1) * gap
        width = (right - left - total_gap) / count
        if width._value <= 0:
            raise ValueError("span must have positive width after margins and gaps")
        result = []
        for i in range(count):
            start = left if i == 0 else left + i * (width + gap)
            end = right if i == count - 1 else start + width
            result.append((start, end))
        return result

    def centered_span(self, lo, hi, width):
        """Return an interval centered between two authored planes."""
        lo, hi, width = map(self._expr, (lo, hi, width))
        if lo._value >= hi._value or width._value <= 0:
            raise ValueError("centered span requires ordered planes and positive width")
        middle = (lo + hi) / 2
        return middle - width / 2, middle + width / 2

    def flush_box(self, name, *, against, face, size, gap=0):
        """Attach a centered box outside an existing box's signed axis face."""
        if face not in ("+x", "-x", "+y", "-y", "+z", "-z"):
            raise ValueError("face must be +x, -x, +y, -y, +z or -z")
        if against not in self._bounds:
            raise ValueError("unknown reference box")
        size = tuple(map(self._expr, size))
        if len(size) != 3 or any(v._value <= 0 for v in size):
            raise ValueError("size must contain three positive dimensions")
        gap = self._expr(gap)
        if _expression_range(gap._tree, self._parameters)[0] < 0:
            raise ValueError("gap must stay nonnegative over the parameter bounds")
        lo, hi = self._bounds[against]
        axis = "xyz".index(face[1])
        bounds = []
        for i, width in enumerate(size):
            if i != axis:
                bounds.append(self.centered_span(lo[i], hi[i], width))
            elif face[0] == "+":
                start = hi[i] + gap
                bounds.append((start, start + width))
            else:
                end = lo[i] - gap
                bounds.append((end - width, end))
        lower, upper = zip(*bounds)
        return self.box(name, lo=lower, hi=upper)

    def box(self, name, *, lo, hi):
        """Add a separate local source and instance with authored endpoint bounds."""
        name = _name(name)
        if name in self._boxes:
            raise ValueError("duplicate box: " + name)
        # One set_instances and (possibly) one set_parametric share the 128-command batch.
        if len(self._boxes) >= 126:
            raise ValueError("at most 126 boxes per atomic build")
        lo, hi = tuple(lo), tuple(hi)
        if len(lo) != 3 or len(hi) != 3:
            raise ValueError("lo and hi must have three components")
        lo, hi = tuple(map(self._expr, lo)), tuple(map(self._expr, hi))
        size = tuple(b - a for a, b in zip(lo, hi))
        if any(v._value <= 0 for v in size):
            raise ValueError("each hi component must exceed lo")
        center = tuple((a + b) / 2 for a, b in zip(lo, hi))
        self._boxes[name] = (size, center)
        self._bounds[name] = (lo, hi)
        return self

    def build(self, client: Client, *, translation_tolerance=None, request_id=None):
        """Enter asset mode and atomically define boxes in a fresh ordinary session.

        A failed geometry batch leaves the asset empty at revision zero. A timeout
        may have committed: recover and inspect, never blindly repeat build().
        Parametric centers require an explicit f64-to-f32 translation tolerance.
        """
        if not self._boxes:
            raise ValueError("layout requires at least one box")
        if translation_tolerance is not None:
            translation_tolerance = _number(translation_tolerance)
            if translation_tolerance < 0:
                raise ValueError("translation_tolerance must be nonnegative")
        commands, instances, bindings = [], [], []
        expression_nodes = 0
        for name, (size, center) in self._boxes.items():
            parameters, scalars = {}, []
            for axis, value in enumerate(size):
                if value._dependent:
                    key = "size_" + str(axis)
                    parameters[key] = {"value": value._value, "min": 0.0, "max": sys.float_info.max}
                    scalars.append({"parameter": key})
                    expression_nodes += value._nodes
                    bindings.append({"kind": "part_parameter", "part": name,
                                     "parameter": key, "value": value._tree})
                else:
                    scalars.append(value._value)
            commands.append({"command": "define_part", "name": name, "program": {
                "version": 1, "parameters": parameters, "steps": [
                    {"name": "box", "action": {"kind": "box", "size": scalars}}]}})
            instances.append({"name": name, "part": name, "placement": {"kind": "frame", "frame": {
                "translation": [v._value for v in center],
                "rotation": [[1, 0, 0], [0, 1, 0], [0, 0, 1]]}}})
            if any(v._dependent for v in center) or translation_tolerance is not None:
                if translation_tolerance is None:
                    raise ValueError("parametric placement requires translation_tolerance")
                expression_nodes += sum(v._nodes for v in center)
                bindings.append({"kind": "instance_translation", "instance": name,
                                 "value": [v._tree for v in center], "tolerance": translation_tolerance})
        if expression_nodes > 4096:
            raise ValueError("bindings exceed native 4096 expression-node bound")
        commands.append({"command": "set_instances", "instances": instances})
        if self._parameters or bindings:
            commands.append({"command": "set_parametric", "definition": {
                "parameters": copy.deepcopy(self._parameters), "derived": {}, "bindings": bindings}})
        # Reject malformed request IDs before entering asset mode.
        request_id = _name(request_id) if request_id is not None else str(uuid.uuid4())
        revision = client.inspect()["revision"]
        result = client.call({"command": "asset_begin", "expected_revision": revision})
        client.call({"command": "asset_apply", "expected_revision": result["revision"],
                     "request_id": request_id, "commands": commands})
        return Assembly(client)


class Assembly:
    """Small handle for an active native asset; Client remains caller-owned."""
    def __init__(self, client: Client):
        self.client = client

    @classmethod
    def open(cls, client: Client, path):
        """Load a native asset into a fresh ordinary session, retaining history."""
        revision = client.inspect(detail="compact")["revision"]
        client.call({"command": "asset_load", "expected_revision": revision,
                     "path": str(path), "detail": "compact"})
        return cls(client)

    def inspect(self, *, detail=None):
        """Read the active asset; omitted detail retains the full inspection."""
        return self.client.call(Client._response_detail({"command": "asset_inspect"}, detail))

    def inspect_part_program(self, part, *, expected_asset_id, expected_revision, detail=None):
        """Read the actual published ordinary part program at explicit asset guards."""
        request = {"command": "asset_inspect_part_program", "part": _name(part),
                   "expected_asset_id": expected_asset_id, "expected_revision": expected_revision}
        return self.client.call(Client._response_detail(request, detail))

    def inspect_part_path(self, part, name, *, expected_asset_id, expected_revision,
                          distances=None, parameterization=None):
        """Sample published part-local f64 source coordinates, without placement transforms."""
        request = {"command": "asset_inspect_part_path", "part": _name(part), "name": _name(name),
                   "expected_asset_id": expected_asset_id, "expected_revision": expected_revision}
        if distances is not None:
            request["distances"] = [_number(value) for value in distances]
        if parameterization is not None:
            request["parameterization"] = parameterization
        return self.client.call(request)

    def set_part_parameters(self, part, values, *, expected_revision, request_id=None):
        """Edit original part controls once; shared asset controls use set_parameters."""
        part = _name(part)
        values = {_name(k): _number(v) for k, v in values.items()}
        if not values:
            raise ValueError("provide at least one parameter")
        request_id = _name(request_id) if request_id is not None else str(uuid.uuid4())
        return self.client.call({"command": "asset_apply", "expected_revision": expected_revision,
                                 "request_id": request_id, "commands": [
                                     {"command": "edit_part", "part": part, "commands": [
                                         {"command": "set_parameters", "values": values}]}]})

    def set_parameters(self, values, *, request_id=None):
        """Update shared controls atomically; failed candidates leave history intact."""
        values = {_name(k): _number(v) for k, v in values.items()}
        if not values:
            raise ValueError("provide at least one parameter")
        request_id = _name(request_id) if request_id is not None else str(uuid.uuid4())
        revision = self.client.revision
        if revision is None:
            revision = self.inspect()["revision"]
        return self.client.call({"command": "asset_apply", "expected_revision": revision,
                                 "request_id": request_id, "commands": [
                                     {"command": "set_asset_parameters", "values": values}]})

    def save(self, path):
        """Save native definitions, history, and request ledger."""
        return self.client.call({"command": "asset_save", "path": str(path)})

    def save_compact(self, path):
        """Save the same full-history native asset without JSON indentation."""
        return self.client.call({"command": "asset_save_compact", "path": str(path)})

    def export_glb(self, path, *, options=None):
        return self.client.call({"command": "asset_export_glb", "path": str(path),
                                 "options": {} if options is None else copy.deepcopy(options)})
