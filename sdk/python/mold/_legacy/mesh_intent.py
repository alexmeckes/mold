"""Fluent, immutable housing intents compiled to ordinary editable native programs."""
from dataclasses import dataclass, replace
import math
import sys
from typing import Optional

from .mesh_program import Parameter, Program, output_target


def _length(name, value):
    if type(value) is int and (abs(value) > sys.float_info.max or int(float(value)) != value):
        raise ValueError(f"{name} must be exactly representable as f64")
    if type(value) not in (int, float) or not math.isfinite(value) or value <= 0:
        raise ValueError(f"{name} must be a positive finite length")
    return Parameter(name, float(value), 0, sys.float_info.max)


def _out(step, role, count=1, kind="face"):
    return output_target(step, role, kind, count=count)


def _target(entity, count, kind, **fields):
    return dict(entity_kind=entity, min_count=count, max_count=count,
                source=dict(kind=kind, **fields))


def _union(*targets):
    if len(targets) == 1:
        return targets[0]
    return _target("face", sum(t["min_count"] for t in targets), "union", targets=targets)


def _transform(program, name, target, count, z, flip=False, x=0, y=0):
    sign = -1 if flip else 1
    program.edit(name, _target("vertex", count, "vertices", target=target),
                 "transform", matrix=[[1, 0, 0], [0, sign, 0], [0, 0, sign]], offset=[x, y, z])


def _station(index, count):
    return (2 * index + 1 - count) / (count - 1) if count > 1 else 0


@dataclass(frozen=True)
class _Grid:
    rows: int
    columns: int
    diameter: Parameter
    margin: Optional[Parameter]
    segments: int

    def locations(self):
        for row in range(self.rows):
            for col in range(self.columns):
                yield (f"hole_{row + 1}_{col + 1}", _station(col, self.columns),
                       _station(row, self.rows))


@dataclass(frozen=True)
class _Top:
    part: "Box"

    def hole_grid(self, *, rows, columns, margin, diameter, segments=12):
        """Through holes with one shared edge-to-center margin and shared diameter."""
        if any(type(n) is not int or n < 1 for n in (rows, columns)) or rows * columns > 8:
            raise ValueError("Use positive integer rows and columns, with at most eight holes")
        if rows == columns == 1:
            raise ValueError("Use centered_hole for one hole without a margin")
        return self._holes(rows, columns, _length("margin", margin), diameter, segments)

    def centered_hole(self, diameter, *, segments=12):
        return self._holes(1, 1, None, diameter, segments)

    def _holes(self, rows, columns, margin, diameter, segments):
        if self.part.grid is not None:
            raise ValueError("One top hole pattern is supported")
        if type(segments) is not int or not 3 <= segments <= 64:
            raise ValueError("Use 3..64 circle segments")
        return replace(self.part, grid=_Grid(rows, columns, _length("diameter", diameter),
                                             margin, segments))


@dataclass(frozen=True)
class Box:
    width: Parameter
    depth: Parameter
    height: Parameter
    thickness: Optional[Parameter] = None
    radius: Optional[Parameter] = None
    corner_segments: int = 4
    grid: Optional[_Grid] = None

    def shell(self, thickness):
        """Equal side and roof thickness, open underneath."""
        return replace(self, thickness=_length("thickness", thickness))

    def fillet_vertical(self, radius, *, segments=4):
        """Sample one common radius on all four upright corners."""
        if type(segments) is not int or not 1 <= segments <= 15:
            raise ValueError("Use 1..15 segments per corner")
        return replace(self, radius=_length("radius", radius), corner_segments=segments)

    @property
    def top(self):
        return _Top(self)

    @property
    def _corners(self):
        return 4 * (1 + self.corner_segments) if self.radius else 4

    @property
    def targets(self):
        """Fresh, count-checked semantic targets suitable for Client and Preview."""
        n = self._corners
        result = {"outer_walls": _out("body", "outer_walls", n)}
        if self.thickness:
            result.update(top=_out("body", "bottom"), underside=_out("body", "floor"),
                          rim=_out("body", "rim"), inner_walls=_out("body", "inner_walls", n))
        else:
            result.update(top=_out("body", "top"), underside=_out("body", "bottom"))
        if self.grid:
            result.update(top=_out("roof", "cap"), underside=_out("underside", "cap"))
            for name, _, _ in self.grid.locations():
                result[name] = _out("plate", "hole_walls." + name, self.grid.segments)
        return result

    def target(self, name):
        return self.targets[name]

    def _ports(self, p, rectangle, span):
        # The stock only provides native cylindrical wall strips. Place their
        # axes at the edge stations first so margin stays independently editable.
        g = self.grid
        holes = []
        for name, x, y in g.locations():
            if self.thickness:
                y = -y
            center = [self.width.ref(scale=x / 2), self.depth.ref(scale=y / 2)]
            holes.append(dict(name=name, shape=dict(kind="circle", center=center,
                              radius=g.diameter.ref(scale=.5), segments=g.segments)))
        stock = dict(rectangle, size=[self.width.ref(scale=2), self.depth.ref(scale=2)])
        p.add("stock", "profile", outer=stock, holes=holes)
        p.edit("plate", _out("stock", "faces"), "extrude_profile", height=span)
        p.edit("isolate", _union(_out("plate", "outer_walls", 4), _out("plate", "top"),
                                  _out("plate", "bottom")), "delete_faces")
        if g.margin:
            for name, x, y in g.locations():
                if x or y:
                    _transform(p, name, self.target(name), 2 * g.segments, 0,
                               x=g.margin.ref(scale=-x),
                               y=g.margin.ref(scale=y if self.thickness else -y))
        # Move [0, span] to [-2*span, -span] while constructing the outer
        # profile at zero. Doubling and halving the represented span are exact.
        ports = _out("plate", "hole_walls", g.rows * g.columns * g.segments)
        _transform(p, "park", ports, 2 * ports["min_count"], span.ref(scale=-2))
        return ports

    def _cap(self, p, top):
        n = self._corners
        if self.thickness:
            walls = _out("body", "outer_walls" if top else "inner_walls", n)
            boundary = _target("edge", 2 * n, "boundary_edges", target=walls)
            rim = _target("edge", 2 * n, "edges", target=_out("body", "rim"))
            outer = _target("edge", n, "difference", target=boundary, exclude=rim)
        else:
            outer = _out("body", "edges.top_outer" if top else "edges.bottom_outer", n, "edge")
        # The first cap is at Z=0. The other cap uses the remaining open
        # edges on each port, excluding those just joined to the first cap.
        g = self.grid
        s = g.segments
        holes = []
        for name, x, y in g.locations():
            loops = _target("edge", 2 * s, "boundary_edges", target=self.target(name))
            if top == bool(self.thickness):
                # Bind each off-center bore to its authored half-planes. Even
                # separated ports must reject if a resize swaps their order.
                signs = (x, -y if self.thickness else y)
                limit = sys.float_info.max
                region = _target("edge", s, "query", query=dict(
                    kind="edge_bounds", mode="contained",
                    min=[0 if v > 0 else -limit for v in signs] + [0],
                    max=[0 if v < 0 else limit for v in signs] + [0]))
                region["max_count"] = n + s * g.rows * g.columns
                target = _target("edge", s, "intersection", targets=[loops, region])
            else:
                first = "roof" if self.thickness else "underside"
                used = _out(first, "edges.holes." + name, s, "edge")
                target = _target("edge", s, "difference", target=loops, exclude=used)
            holes.append(dict(name=name, target=target))
        p.edit("roof" if top else "underside", outer, "cap_boundary_region",
               holes=holes, params=dict(material=0))

    def program(self):
        """Return a new sidecar-free native program definition."""
        p = Program()
        rectangle = dict(kind="rectangle", center=[0, 0], size=[self.width, self.depth])
        span = self.thickness or self.height
        if self.grid:
            ports = self._ports(p, rectangle, span)
        outline = rectangle
        if self.radius:
            outline = dict(rectangle, kind="rounded_rectangle", radius=self.radius,
                           segments=self.corner_segments)
        p.add("outline", "append_profile" if self.grid else "profile", outer=outline, holes=[])
        source = _out("outline", "faces")
        n = self._corners
        if self.thickness:
            p.edit("body", source, "hollow_extrude", height=self.height, wall=span, floor=span)
        else:
            p.edit("body", source, "extrude_profile", height=self.height)
        if self.grid:
            other = "floor" if self.thickness else "top"
            p.edit("open", _union(_out("body", "bottom"), _out("body", other)), "delete_faces")
            _transform(p, "restore", ports, 2 * ports["min_count"], span.ref(scale=2))
            self._cap(p, bool(self.thickness))
            self._cap(p, not self.thickness)
        if self.thickness:
            # Rotate the completed cup about X, placing the mouth flush at Z=0.
            faces = _out("body", "faces", 2 * n + (1 if self.grid else 3))
            vertices = 4 * n
            if self.grid:
                faces = _union(faces, ports, self.target("top"), self.target("underside"))
                vertices += 2 * ports["min_count"]
            _transform(p, "upright", faces, vertices, self.height, flip=True)
        return p.program()

    def _goals(self):
        # Combinatorial expectations only. The kernel measures the candidate.
        n = self._corners
        holes = self.grid.rows * self.grid.columns * self.grid.segments if self.grid else 0
        sides = (2 * n if self.thickness else n) + holes
        return [dict(kind="topology", vertices=2 * sides, edges=3 * sides,
                     faces=sides + (3 if self.thickness else 2),
                     components=1, closed_components=1)]

    def _commands(self, changes):
        if not changes:
            return [dict(command="define_program", program=self.program())]
        values = {name: _length(name, value).value for name, value in changes.items()}
        return [dict(command="set_parameters", values=values)]

    def apply(self, client):
        return client.apply(self._commands({}), goals=self._goals())

    def prepare(self, client, **changes):
        """Prepare initial construction, or an edit when changes are supplied."""
        return client.prepare(self._commands(changes), goals=self._goals())

    def validate(self, client, **changes):
        """Evaluate a private candidate with native topology goals, then discard."""
        with self.prepare(client, **changes) as preview:
            return preview.inspect()

    def edit(self, client, **changes):
        if not changes:
            raise ValueError("Supply at least one parameter change")
        return client.apply(self._commands(changes), goals=self._goals())


class _Model:
    @staticmethod
    def box(width, depth, height):
        return Box(_length("width", width), _length("depth", depth), _length("height", height))


model = _Model()
