"""Edit native files by name. Keys omit .native.json or .mesh.json.

    opts = dict(binary="./mesh-cli", reference=True)
    info = mesh.describe_edits("parts", detail="compact", limit=256, **opts)
    for key, part in info.items():
        print(key, part["controls"] or part["levels"])
    mesh.edit_files("parts", "revised", {
        "case": {"width": 2.5},
        "lid": [{"where": {"z": 1}, "count": 4, "remember": "rim", "delta": {"z": .1}}],
    }, expected=info, **opts)

Use full detail for groups and selectors on a parameterized part.
For a live ProgramDocument use doc.set_parameters(width=2.5) or
doc.surface().vertices("rim", count=4).shift(z=.1).apply().
Run python3 -m mesh help-surface or call mesh.help_surface() offline.
"""
from mesh_edit_files import describe_edits, edit_files
from mesh_edit_info import edit_info
from mesh_kernel import Client
from mesh_editable import editable_box, editable_prism, editable_loft
from mesh_surface_cli import help_surface
from mesh_triangle_quality import repair_triangle_quality
from mesh_advice import assess_surfaces, probe_bevel, probe_parameters, explain_failure, review_changes
from mesh_intent import model
from mesh_author import build, revise
from mesh_assembly_author import assembly_box_policy, build_assembly, repeated_dimensions, revise_assembly
from mesh_layout import Layout, Assembly
from mesh_field import surface_program
from mesh_surface_edit import SurfaceEdit, revise_surface
from mesh_outline import mirrored_polygon, polygon_loop
from mesh_source_edit import ProgramSourceDocument, patch_source
from mesh_boxes import box_difference, box_solid
from mesh_cells import cell_solid
from mesh_cage_edit import move_indexed_region, move_indexed_regions, transform_indexed_region
from mesh_dimension_policy import indexed_cage_policy
from mesh_cage_policy import cage_policy
from mesh_relief_policy import separable_height_grid_policy
from mesh_relief_edit import edit_height_knot
from mesh_convex_solid import build_convex_solid
from mesh_grid_solid import height_grid_solid
from mesh_indexed_author import build_indexed_solid
from mesh_material_intervals import check_material_intervals, check_material_intervals_batched
from mesh_handoff import check_handoff
from mesh_quality import assess_mesh_quality
from mesh_uv_quality import assess_uv_quality, require_uv_quality
from mesh_quality_lod import derive_quality_lod, export_quality_lod, verify_quality_lod_export
from mesh_attribute_preservation import assess_attribute_preservation, require_attribute_preservation
from mesh_obj_check import check_landmarks
from mesh_triangle_contacts import check_self_intersections
from mesh_receipt import check_delivery_receipt
from mesh_revision_compare import compare_revisions
from mesh_box_check import check_box_difference, check_box_union
from mesh_glb_check import check_glb
from mesh_panel_check import check_panels, simple_prism_checks
from mesh_dimension_policy import dimension_policy_from_spec, simple_prism_policy, rectangular_profile_policy
from mesh_solid_policy import box_difference_policy, box_union_policy, faceted_sections_policy
from mesh_drawing import compile_drawing, build_drawing, describe_drawing
from mesh_dimension_edit import edit_dimension, edit_dimensions
from mesh_section_edit import edit_section_dimension
from mesh_box_face_edit import edit_box_face, edit_box_faces
from mesh_prism_edit import edit_prism_corner
from mesh_plane_profile_edit import edit_profile_corner
from mesh_plane_profile_policy import plane_capped_profile_policy
from mesh_rectangular_sections_policy import rectangular_sections_policy
from mesh_sections import parallel_loft
from mesh_indexed import indexed_surface, ring_solid
from mesh_program import Parameter, Program, ProgramDocument, output_target
from mesh_solid import (
    Circle, Plane, Polygon, Rectangle, RegularPolygon, RoundedRectangle, Section,
    Sketch, Slot, SolidProgram, Superellipse,
)

__all__ = [
    "Client", "describe_edits", "edit_info", "edit_files",
    "model",
    "editable_box", "editable_prism", "editable_loft", "help_surface", "SurfaceEdit", "revise_surface",
    "assess_surfaces", "probe_bevel", "probe_parameters", "explain_failure", "review_changes",
    "review_preview", "review_views",
    "repair_triangle_quality", "derive_quality_lod", "export_quality_lod", "verify_quality_lod_export", "assess_mesh_quality", "assess_uv_quality", "require_uv_quality", "assess_attribute_preservation", "require_attribute_preservation",
    "check_delivery_receipt", "check_handoff", "check_material_intervals", "check_material_intervals_batched", "check_self_intersections", "compare_revisions",
    "compile_drawing", "build_drawing", "describe_drawing", "edit_box_face", "edit_box_faces", "edit_section_dimension", "edit_prism_corner", "edit_profile_corner",
    "plane_capped_profile_policy", "simple_prism_policy", "rectangular_profile_policy", "dimension_policy_from_spec",
    "box_difference_policy", "box_union_policy", "faceted_sections_policy", "rectangular_sections_policy",
    "build_assembly", "revise_assembly", "repeated_dimensions", "assembly_box_policy", "Layout", "Assembly", "check_glb", "check_box_union",
    "build", "revise", "patch_source", "check_landmarks", "check_panels", "simple_prism_checks", "parallel_loft", "mirrored_polygon", "polygon_loop", "ProgramSourceDocument", "Parameter", "Program", "ProgramDocument", "output_target",
    "Circle", "Plane", "Polygon", "Rectangle", "RegularPolygon", "RoundedRectangle",
    "Section", "Sketch", "Slot", "SolidProgram", "Superellipse", "extrude", "revolve", "loft",
    "box_solid", "box_difference", "check_box_difference", "cell_solid", "indexed_surface", "ring_solid", "surface_program",
    "move_indexed_region", "move_indexed_regions", "transform_indexed_region", "cage_policy", "indexed_cage_policy", "separable_height_grid_policy",
    "height_grid_solid", "build_indexed_solid", "edit_height_knot", "build_convex_solid", "edit_dimension", "edit_dimensions",
]


def __getattr__(name):
    # Keep NumPy and Pillow out of non-rendering modeling sessions.
    if name in ("review_preview", "review_views"):
        import mesh_visual_review
        return getattr(mesh_visual_review, name)
    raise AttributeError(name)


def extrude(outer, height, *, holes=None, plane=Plane(), name="body"):
    """Make an editable program from one outer 2D loop and optional named holes."""
    return (SolidProgram().sketch("section", Sketch(outer, holes))
            .extrude(name, "section", height, plane=plane))


def revolve(section, *, segments=32, angle_degrees=360, name="body"):
    """Revolve ordered (radius, Z) points about world +Z into an editable program."""
    return (SolidProgram().sketch("section", Sketch(section))
            .revolve(name, "section", segments=segments, angle_degrees=angle_degrees))


def loft(sections, *, material=0, name="body"):
    """Loft a sequence of (Sketch, Plane) pairs with corresponding boundary loops."""
    program = SolidProgram()
    placed = []
    for i, (sketch, plane) in enumerate(sections):
        resource = f"section_{i}"
        program.sketch(resource, sketch)
        placed.append(Section(resource, plane))
    return program.loft(name, placed, material=material)


if __name__ == "__main__":
    from mesh_solid_cli import main

    raise SystemExit(main())
