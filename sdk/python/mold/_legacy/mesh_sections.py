"""Parallel sketch sections compiled to the existing native loft resources."""
from itertools import islice

from .mesh_indexed import _scalar

from .mesh_program import Parameter, ParameterReference
from .mesh_solid import Plane, Section, Sketch, SolidProgram

__all__ = ["parallel_loft"]


def _negative(value):
    # Native Scalars are affine, not arbitrary expressions. Preserve authored
    # references rather than evaluating them or adding independent parameters.
    if isinstance(value, Parameter):
        return value.ref(scale=-1)
    if isinstance(value, ParameterReference):
        return value.parameter.ref(scale=-value.scale, offset=-value.offset)
    return -value


def _coordinate(value):
    _scalar(value)
    if not isinstance(value, (int, float, Parameter, ParameterReference)):
        raise ValueError("Use Parameter objects for declared section coordinates")


def parallel_loft(sections, *, plane="xy", origin=(0, 0), material=0, name="body"):
    """Loft ``(station, shape_or_Sketch)`` pairs on parallel cardinal planes.

    Stations are absolute signed distances from the world origin along the
    plane normal: XY +Z, XZ -Y, YZ +X. ``origin=(u, v)`` is the shared in-plane
    origin, so both coordinates and stations may be native Parameter Scalars.
    Profile centers provide per-section in-plane displacement. Supply Sketch
    objects for corresponding ordered named holes. Native loft validation and
    semantic output names are unchanged; see sections.md.
    """
    frames = {"xy": Plane.xy, "xz": Plane.xz, "yz": Plane.yz}
    if plane not in frames:
        raise ValueError("plane must be 'xy', 'xz' or 'yz'")
    origin = tuple(islice(iter(origin), 3))
    if len(origin) != 2:
        raise ValueError("origin requires two in-plane Scalar coordinates (u, v)")
    u, v = origin
    for value in origin:
        _coordinate(value)
    sections = list(islice(iter(sections), 33))
    if not 2 <= len(sections) <= 32:
        raise ValueError("parallel_loft requires 2..32 sections")
    placement = {"xy": lambda station: (u, v, station),
                 "xz": lambda station: (u, _negative(station), v),
                 "yz": lambda station: (station, u, v)}[plane]
    program = SolidProgram()
    placed = []
    for i, section in enumerate(sections):
        pair = tuple(islice(iter(section), 3))
        if len(pair) != 2:
            raise ValueError("Each section requires (station, shape_or_Sketch)")
        station, shape = pair
        _coordinate(station)
        position = placement(station)
        resource = f"section_{i}"
        program.sketch(resource, shape if isinstance(shape, Sketch) else Sketch(shape))
        placed.append(Section(resource, frames[plane](position)))
    return program.loft(name, placed, material=material)
