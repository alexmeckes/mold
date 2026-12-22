"""Mold — zero-dependency Python SDK and MCP client for the Mold 3D modeling engine."""
from . import checks, drawings, edits, mcp_client, modeling, review, transport
from .checks import (
    assess_attribute_preservation,
    assess_mesh_quality,
    assess_surfaces,
    assess_uv_quality,
    check_delivery_receipt,
    check_glb,
    check_handoff,
    check_material_intervals,
    check_material_intervals_batched,
    check_panels,
    check_self_intersections,
    derive_quality_lod,
    explain_failure,
    export_quality_lod,
    probe_bevel,
    probe_parameters,
    repair_triangle_quality,
    require_attribute_preservation,
    require_uv_quality,
    review_changes,
    verify_quality_lod_export,
)
from .drawings import (
    assembly_box_policy,
    box_difference_policy,
    box_union_policy,
    build_drawing,
    cage_policy,
    compile_drawing,
    describe_drawing,
    dimension_policy_from_spec,
    faceted_sections_policy,
    indexed_cage_policy,
    plane_capped_profile_policy,
    rectangular_profile_policy,
    rectangular_sections_policy,
    separable_height_grid_policy,
    simple_prism_policy,
)
from .edits import (
    ProgramSourceDocument,
    SurfaceEdit,
    build,
    build_assembly,
    compare_revisions,
    describe_edits,
    edit_box_face,
    edit_box_faces,
    edit_dimension,
    edit_dimensions,
    edit_files,
    edit_info,
    edit_prism_corner,
    edit_profile_corner,
    edit_section_dimension,
    move_indexed_region,
    move_indexed_regions,
    patch_source,
    revise,
    revise_assembly,
    revise_surface,
    transform_indexed_region,
)
from .modeling import (
    Assembly,
    Circle,
    Layout,
    Parameter,
    Plane,
    Polygon,
    Program,
    ProgramDocument,
    Rectangle,
    RegularPolygon,
    RoundedRectangle,
    Section,
    Sketch,
    Slot,
    SolidProgram,
    Superellipse,
    box_difference,
    box_solid,
    cell_solid,
    editable_box,
    editable_loft,
    editable_prism,
    extrude,
    indexed_surface,
    loft,
    model,
    output_target,
    revolve,
    ring_solid,
    surface_program,
)
from .transport import (
    Client,
    KernelError,
    MAX_REQUEST_BYTES,
    McpClient,
    McpError,
    Preview,
    RequestTimeout,
    find_binary,
    load_binary,
    mcp_stdio_command,
    open_client,
    save_binary,
)

__version__ = "0.1.0"

_LAZY_REVIEW = ("review_preview", "review_views")

__all__ = [
    "__version__",
    "transport",
    "mcp_client",
    "modeling",
    "edits",
    "checks",
    "drawings",
    "review",
    *transport.__all__,
    *modeling.__all__,
    *edits.__all__,
    *checks.__all__,
    *drawings.__all__,
    *_LAZY_REVIEW,
]


def __getattr__(name):
    if name in _LAZY_REVIEW:
        return getattr(review, name)
    raise AttributeError(f"module {__name__!r} has no attribute {name!r}")


def __dir__():
    return sorted(set(globals()) | set(__all__))
