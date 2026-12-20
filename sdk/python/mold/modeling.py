"""Curated modeling primitives, programs, sketches, and assembly layouts."""
from mold._legacy.mesh_boxes import box_difference, box_solid
from mold._legacy.mesh_cells import cell_solid
from mold._legacy.mesh_editable import editable_box, editable_loft, editable_prism
from mold._legacy.mesh_field import surface_program
from mold._legacy.mesh_indexed import indexed_surface, ring_solid
from mold._legacy.mesh_intent import model
from mold._legacy.mesh_layout import Assembly, Layout
from mold._legacy.mesh_program import Parameter, Program, ProgramDocument, output_target
from mold._legacy.mesh_solid import (
    Circle,
    Plane,
    Polygon,
    Rectangle,
    RegularPolygon,
    RoundedRectangle,
    Section,
    Sketch,
    Slot,
    SolidProgram,
    Superellipse,
)


def extrude(outer, height, *, holes=None, plane=Plane(), name="body"):
    """Make an editable program from one outer 2D loop and optional named holes."""
    return (
        SolidProgram()
        .sketch("section", Sketch(outer, holes))
        .extrude(name, "section", height, plane=plane)
    )


def revolve(section, *, segments=32, angle_degrees=360, name="body"):
    """Revolve ordered (radius, Z) points about world +Z into an editable program."""
    return (
        SolidProgram()
        .sketch("section", Sketch(section))
        .revolve(name, "section", segments=segments, angle_degrees=angle_degrees)
    )


def loft(sections, *, material=0, name="body"):
    """Loft a sequence of (Sketch, Plane) pairs with corresponding boundary loops."""
    program = SolidProgram()
    placed = []
    for i, (sketch, plane) in enumerate(sections):
        resource = f"section_{i}"
        program.sketch(resource, sketch)
        placed.append(Section(resource, plane))
    return program.loft(name, placed, material=material)


__all__ = [
    "Program",
    "ProgramDocument",
    "SolidProgram",
    "Parameter",
    "output_target",
    "Sketch",
    "Plane",
    "Section",
    "Circle",
    "Rectangle",
    "RoundedRectangle",
    "RegularPolygon",
    "Polygon",
    "Slot",
    "Superellipse",
    "extrude",
    "revolve",
    "loft",
    "editable_box",
    "editable_prism",
    "editable_loft",
    "Layout",
    "Assembly",
    "box_solid",
    "box_difference",
    "cell_solid",
    "indexed_surface",
    "ring_solid",
    "surface_program",
    "model",
]
