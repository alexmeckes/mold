"""Small ordinary-session profile solids over mesh_kernel.Client.

Coordinates use authored model units (use metres when exporting GLB). Geometry,
resource bounds and parameter regeneration are validated by the kernel. No local
geometry approximation, mutation retry, native sidecar or generated IDs are used.
"""
from dataclasses import dataclass
from collections.abc import Mapping
from .mesh_program import Parameter, Program, ProgramDocument


@dataclass(frozen=True)
class Polygon:
    points: object


@dataclass(frozen=True)
class Rectangle:
    size: object
    center: object = (0, 0)


@dataclass(frozen=True)
class Circle:
    radius: object
    center: object = (0, 0)
    segments: int = 32

    def concentric(self, radius, *, segments=None):
        """Reuse both center controls, including any native Scalar references."""
        return Circle(radius, self.center, self.segments if segments is None else segments)


@dataclass(frozen=True)
class Superellipse:
    width: object
    height: object
    exponent: object = 4
    center: object = (0, 0)
    segments: int = 32


@dataclass(frozen=True)
class RoundedRectangle:
    size: object
    radius: object
    center: object = (0, 0)
    segments: int = 4  # intervals per quarter-circle


@dataclass(frozen=True)
class Slot:
    length: object
    width: object
    center: object = (0, 0)
    segments: int = 8  # intervals per semicircle


@dataclass(frozen=True)
class RegularPolygon:
    radius: object
    sides: int = 6
    center: object = (0, 0)
    rotation_degrees: object = 0


def _shape(shape):
    if isinstance(shape, Polygon):
        return {"kind": "polygon", "points": shape.points}
    if isinstance(shape, Rectangle):
        return {"kind": "rectangle", "size": shape.size, "center": shape.center}
    if isinstance(shape, Circle):
        return {"kind": "circle", "radius": shape.radius,
                "center": shape.center, "segments": shape.segments}
    if isinstance(shape, Superellipse):
        return {"kind": "superellipse", "width": shape.width, "height": shape.height,
                "exponent": shape.exponent, "center": shape.center, "segments": shape.segments}
    if isinstance(shape, RoundedRectangle):
        return {"kind": "rounded_rectangle", "size": shape.size, "radius": shape.radius,
                "center": shape.center, "segments": shape.segments}
    if isinstance(shape, Slot):
        return {"kind": "slot", "length": shape.length, "width": shape.width,
                "center": shape.center, "segments": shape.segments}
    if isinstance(shape, RegularPolygon):
        return {"kind": "regular_polygon", "radius": shape.radius, "sides": shape.sides,
                "center": shape.center, "rotation_degrees": shape.rotation_degrees}
    if isinstance(shape, Mapping):
        # Typed protocol shapes remain available without wrapper expansion.
        return dict(shape)
    return {"kind": "polygon", "points": list(shape)}


@dataclass(frozen=True)
class Sketch:
    outer: object
    holes: object = None  # mapping from native hole name to shape

    def program(self, thickness):
        """Return a native editable program, preserving authored scalar values."""
        steps = [
            {"name": "sketch", "action": {"kind": "profile", "outer": _shape(self.outer),
                "holes": [{"name": name, "shape": _shape(shape)}
                          for name, shape in (self.holes or {}).items()]}},
            {"name": "solid", "action": {"kind": "edit", "target": {
                "source": {"kind": "output", "step": "sketch", "role": "faces"},
                "entity_kind": "face", "min_count": 1, "max_count": 1},
                "operation": {"kind": "extrude_profile", "height": thickness}}},
        ]
        program = Program()
        for step in steps:
            program.add(step["name"], step["action"])
        return program.program()


class ProfileDocument(ProgramDocument):
    """Backward-compatible sketch builder over the common native program document."""
    def build(self, sketch, thickness):
        return super().build(sketch.program(thickness))
