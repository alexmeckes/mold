"""Named ordinary sketch-to-solid programs; native geometry and persistence only.

Plane coordinates (u, v) map to origin + u*axis_u + v*axis_v. Positive
extrusion follows axis_u cross axis_v. Revolve sketches use (radius, world Z).
See solids.md for bounds, fixed-basis frames and native output roles.
"""
from dataclasses import dataclass
import math

from .mesh_profile import (Circle, Polygon, Rectangle, RegularPolygon,
                          RoundedRectangle, Sketch, Slot, Superellipse, _shape)
from .mesh_program import Parameter, Program, ProgramDocument, output_target

__all__ = ["Circle", "Parameter", "Plane", "Polygon", "Rectangle", "RegularPolygon",
           "RoundedRectangle", "Section", "Sketch", "Slot", "SolidDocument", "SolidProgram", "Superellipse"]


@dataclass(frozen=True)
class Plane:
    """Fixed right-handed orthonormal basis, with a possibly parameterized origin.

    Axes are finite literal numbers; dynamic/skew bases are unsupported here.
    The orthonormal guard is the native loft frame's documented 1e-5 bound.
    Values are neither normalized nor rounded before native serialization.
    """
    origin: object = (0, 0, 0)
    axis_u: object = (1, 0, 0)
    axis_v: object = (0, 1, 0)

    def __post_init__(self):
        axes = (tuple(self.axis_u), tuple(self.axis_v))
        if any(len(axis) != 3 or any(type(x) not in (int, float) or not math.isfinite(x)
                                    for x in axis) for axis in axes):
            raise ValueError("Plane axes require three finite literal numbers; dynamic axes are unsupported")
        u, v = axes
        if (abs(sum(x*x for x in u) - 1) > 1e-5
                or abs(sum(x*x for x in v) - 1) > 1e-5
                or abs(sum(x*y for x, y in zip(u, v))) > 1e-5):
            raise ValueError("Plane axes must be orthonormal within the native frame bound 1e-5")
        object.__setattr__(self, "axis_u", u)
        object.__setattr__(self, "axis_v", v)
        object.__setattr__(self, "origin", tuple(self.origin))
        if len(self.origin) != 3:
            raise ValueError("Plane origin requires three native Scalar values")

    @classmethod
    def xy(cls, origin=(0, 0, 0)):
        """u=+X, v=+Y, positive extrusion=+Z (the default)."""
        return cls(origin)

    @classmethod
    def xz(cls, origin=(0, 0, 0)):
        """u=+X, v=+Z, positive extrusion=-Y."""
        return cls(origin, (1, 0, 0), (0, 0, 1))

    @classmethod
    def yz(cls, origin=(0, 0, 0)):
        """u=+Y, v=+Z, positive extrusion=+X."""
        return cls(origin, (0, 1, 0), (0, 0, 1))

    def _placement(self):
        u, v = self.axis_u, self.axis_v
        w = (u[1]*v[2] - u[2]*v[1], u[2]*v[0] - u[0]*v[2],
             u[0]*v[1] - u[1]*v[0])
        return {"matrix": [[u[i], v[i], w[i]] for i in range(3)], "offset": self.origin}


@dataclass(frozen=True)
class Section:
    """An earlier named sketch at a plane, with native per-loop seam offsets."""
    profile: str
    plane: Plane = Plane()
    seam_offsets: object = ()

    def _native(self):
        return {"profile": self.profile, "origin": self.plane.origin,
                "axis_u": self.plane.axis_u, "axis_v": self.plane.axis_v,
                "seam_offsets": self.seam_offsets}


class SolidProgram(Program):
    """Chain named sketches and native consumers, then build once as a program.

    Consumer helper steps use NAME__profile and NAME__plane; reserve those names.
    Inherited add/edit accept further native actions and count-checked targets.
    """
    def sketch(self, name, sketch):
        """Define a reusable Sketch resource without publishing any mesh faces."""
        if not isinstance(sketch, Sketch):
            raise TypeError("sketch must be a mesh_profile.Sketch")
        return self.add(name, "define_profile", outer=_shape(sketch.outer),
                        holes=[{"name": key, "shape": _shape(shape)}
                               for key, shape in (sketch.holes or {}).items()])

    def _placed_profile(self, name, profile, plane):
        if not isinstance(plane, Plane):
            raise TypeError("plane must be a Plane")
        self.add(name + "__profile", "append_profile_resource", profile=profile)
        faces = output_target(name + "__profile", "faces", "face", count=1)
        vertices = {"source": {"kind": "vertices", "target": faces},
                    "entity_kind": "vertex", "min_count": 3, "max_count": 1024}
        return self.edit(name + "__plane", vertices, "transform", **plane._placement())

    def extrude(self, name, profile, height, *, plane=Plane()):
        """Append and place an earlier sketch; extrude positive world-unit height.

        NAME.bottom is at the plane; NAME.top is height along its actual normal.
        Named hole wall and edge roles remain available from native extrusion.
        """
        self._placed_profile(name, profile, plane)
        return self.edit(name, output_target(name + "__profile", "faces", "face", count=1),
                         "extrude_profile", height=height)

    def revolve(self, name, profile, *, angle_degrees=360, segments=32):
        """Revolve an earlier (radius, Z) sketch about world +Z, starting at +X.

        Positive angles turn +X toward +Y. Bore sections use radial edges, not
        named profile holes; native revolve rejects holed/cross-axis sections.
        """
        self._placed_profile(name, profile, Plane.xz())
        return self.edit(name, output_target(name + "__profile", "faces", "face", count=1),
                         "revolve", axis_origin=(0, 0, 0), axis_direction=(0, 0, 1),
                         angle_degrees=angle_degrees, segments=segments)

    def loft(self, name, sections, *, material=0):
        """Append native matched sections, including matching ordered named holes."""
        return self.add(name, "loft_resources", sections=[s._native() for s in sections],
                        material=material)


# Persistence and edit behavior are exactly the common ordinary program document.
SolidDocument = ProgramDocument
