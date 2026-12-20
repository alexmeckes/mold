"""Frozen, count-checked edits to an inspected ordinary indexed_surface step."""
from collections import Counter
from collections.abc import Mapping
from copy import deepcopy
from dataclasses import dataclass
from typing import Optional

from .mesh_cage_edit import _f32, _number, _replacement, _resolve, _select, _validate_selector
from .mesh_indexed import MAX_CORNERS, _groups


class SurfacePlan:
    """Plan changes in original authored coordinates. Native replay checks geometry."""

    def __init__(self, params, parameters):
        self._params = deepcopy(params)
        self._parameters = deepcopy(parameters)
        self._vertices = tuple(tuple(_resolve(value, parameters) for value in point)
                               for point in params['positions'])
        self._bound = _resolve(params['coordinate_bound'], parameters)
        self._tolerance = _resolve(params['max_rounding_error'], parameters)
        self._added = {}
        self._writes = {}
        self._updating = False

    def levels(self, axis, *, limit=32):
        """List exact source coordinates and counts, most frequent first."""
        if type(axis) is not str or axis not in ('x', 'y', 'z'):
            raise ValueError('Choose an x, y or z axis')
        if type(limit) is not int or not 1 <= limit <= 256:
            raise ValueError('limit must be an integer in 1..256')
        component = 'xyz'.index(axis)
        counts = Counter(point[component] for point in self._vertices)
        return dict(distinct=len(counts), truncated=len(counts) > limit,
                    levels=[dict(where={axis: value}, count=n)
                            for value, n in counts.most_common(limit)])

    def summary(self):
        """Original group sizes and current pending changes."""
        return dict(vertex_count=len(self._vertices), face_count=len(self._params['faces']),
                    vertex_groups={k: len(v) for k, v in self._params.get('vertex_groups', {}).items()},
                    face_groups={k: len(v) for k, v in self._params.get('face_groups', {}).items()},
                    added_vertex_groups={k: len(v) for k, v in self._added.items()},
                    changed_coordinate_count=len(self._writes),
                    changed_vertex_count=len({i for i, _ in self._writes}))

    def _indices(self, group, count, where, face_group, between=None):
        groups = {**self._params.get('vertex_groups', {}), **self._added}
        if face_group is not None:
            faces = self._params.get('face_groups', {})
            if type(face_group) is not str or face_group not in faces:
                raise ValueError('Unknown exact named face group: ' + str(face_group))
            corners = {i for f in faces[face_group] for i in self._params['faces'][f]}
            if group is None:
                # Use a temporary group in this selection only.
                group = face_group
                groups[group] = corners
            elif type(group) is str and group in groups:
                groups[group] = corners.intersection(groups[group])
        selector = _validate_selector(count, group, where, between=between)
        return _select(self._vertices, {'vertex_groups': groups}, selector, suggest=True)

    def vertices(self, group=None, *, count, where=None, face_group=None, remember=None, between=None):
        """Freeze the intersection of all filters on original authored coordinates.

        Use where={'z': 1} for equality and between={'x': (lo, hi)} for inclusive
        intervals. Save the optional group only when the edit succeeds.
        """
        indices = self._indices(group, count, where, face_group, between)
        return _Vertices(self, tuple(indices), remember)

    def points(self, group=None, *, count, where=None, face_group=None, between=None):
        """Return original xyz tuples in authored position order."""
        return self.vertices(group, count=count, where=where, face_group=face_group,
                             between=between).points()

    def remember(self, name, *, count, where=None, group=None, face_group=None, between=None):
        """Add a vertex group using the intersection of the supplied filters."""
        if self._updating:
            raise ValueError('Cannot edit the plan inside an update callback')
        indices = self._indices(group, count, where, face_group, between)
        self._validate_group(name, indices)
        self._added[name] = indices
        return self

    def _validate_group(self, name, indices):
        existing = self._params.get('vertex_groups', {})
        if type(name) is not str or name in existing or name in self._added:
            raise ValueError('Require a new vertex group name')
        groups = _groups({**existing, **self._added, name: indices}, len(self._vertices), 'vertex_groups')
        faces = self._params.get('face_groups', {})
        if sum(map(len, groups.values())) + sum(map(len, faces.values())) > MAX_CORNERS:
            raise ValueError('Groups exceed 65536 combined memberships')

    def move(self, group=None, *, count, where=None, face_group=None, to=None, delta=None,
             between=None):
        """Move every selected point on each specified axis."""
        if (to is None) == (delta is None):
            raise ValueError('Choose exactly one of to or delta')
        selection = self.vertices(group, count=count, where=where, face_group=face_group,
                                  between=between)
        return selection._move(to if delta is None else delta, relative=delta is not None)

    def update(self, group=None, *, count, where=None, face_group=None, fn, between=None):
        """Map original xyz tuples to new triples, writing only changed components."""
        return self.vertices(group, count=count, where=where, face_group=face_group,
                             between=between).map(fn)

    def _apply(self, indices, changes, remember):
        if self._updating:
            raise ValueError('Cannot edit the plan inside an update callback')
        if remember is not None:
            self._validate_group(remember, indices)
        pending = {}
        self._updating = True
        try:
            for i in indices:
                point = self._vertices[i]
                for axis, target, delta in changes(point):
                    if (i, axis) in self._writes:
                        raise ValueError('Multiple edits write the same original coordinate')
                    represented = _f32(target)
                    if (abs(target) > self._bound or abs(represented) > self._bound or
                            abs(represented - target) > self._tolerance or
                            (target != 0 and represented == 0)):
                        raise ValueError('Movement exceeds authored precision bounds')
                    pending[i, axis] = _replacement(self._params['positions'][i][axis],
                        self._parameters, point[axis], target, delta=delta)
        finally:
            self._updating = False
        if not pending:
            raise ValueError('Update must change at least one represented coordinate')
        if remember is not None:
            self._added[remember] = list(indices)
        self._writes.update(pending)
        return self

    def result(self):
        """Return independent native params with the pending edits applied."""
        if self._updating:
            raise ValueError('Cannot submit the plan inside an update callback')
        if not self._writes and not self._added:
            raise ValueError('Surface plan has no edits')
        result = deepcopy(self._params)
        if self._added:
            result.setdefault('vertex_groups', {}).update(deepcopy(self._added))
        for (i, axis), value in self._writes.items():
            result['positions'][i][axis] = deepcopy(value)
        return result


def _axes(values):
    if (not isinstance(values, Mapping) or not values or
            any(type(k) is not str or k not in ('x', 'y', 'z') for k in values)):
        raise ValueError('Movement requires one or more x/y/z values')
    return {'xyz'.index(k): _number(v) for k, v in values.items()}


@dataclass(frozen=True)
class _Vertices:
    _plan: SurfacePlan
    _indices: tuple
    _remember: Optional[str]

    def points(self):
        """Return original xyz tuples in authored position order."""
        return tuple(self._plan._vertices[i] for i in self._indices)

    def set(self, **axes):
        """Set absolute coordinates, e.g. set(z=2)."""
        return self._move(axes, relative=False)

    def shift(self, **axes):
        """Add offsets to the original coordinates, e.g. shift(x=.25, y=-1)."""
        return self._move(axes, relative=True)

    def _move(self, values, *, relative):
        axes = _axes(values)

        def changes(point):
            for axis, value in axes.items():
                if relative:
                    yield axis, _number(point[axis] + value), value
                else:
                    yield axis, value, None

        return self._plan._apply(self._indices, changes, self._remember)

    def scale(self, *, origin=(0, 0, 0), **axes):
        """Scale named axes about an xyz origin, leaving fixed coordinates alone."""
        factors = _axes(axes)
        if type(origin) not in (tuple, list) or len(origin) != 3:
            raise ValueError('origin must be an xyz triple')
        center = tuple(_number(v) for v in origin)

        def scaled(point):
            result = list(point)
            for axis, factor in factors.items():
                if factor != 1:
                    result[axis] = center[axis] + (point[axis] - center[axis]) * factor
            return result

        return self.map(scaled)

    def map(self, fn):
        """Map each original xyz tuple to a new triple, skipping unchanged components."""
        if not callable(fn):
            raise ValueError('fn must be callable')

        def changes(point):
            result = fn(point)
            if type(result) not in (tuple, list) or len(result) != 3:
                raise ValueError('fn must return an xyz triple')
            for axis, value in enumerate(result):
                target = _number(value)
                if target != point[axis]:
                    yield axis, target, None

        return self._plan._apply(self._indices, changes, self._remember)
