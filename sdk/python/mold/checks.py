"""Curated Rust-backed quality, handoff, export, and diagnostic checks."""
from mold._legacy.mesh_advice import (
    assess_surfaces,
    explain_failure,
    probe_bevel,
    probe_parameters,
    review_changes,
)
from mold._legacy.mesh_attribute_preservation import (
    assess_attribute_preservation,
    require_attribute_preservation,
)
from mold._legacy.mesh_glb_check import check_glb
from mold._legacy.mesh_handoff import check_handoff
from mold._legacy.mesh_material_intervals import (
    check_material_intervals,
    check_material_intervals_batched,
)
from mold._legacy.mesh_panel_check import check_panels
from mold._legacy.mesh_quality import assess_mesh_quality
from mold._legacy.mesh_quality_lod import (
    derive_quality_lod,
    export_quality_lod,
    verify_quality_lod_export,
)
from mold._legacy.mesh_receipt import check_delivery_receipt
from mold._legacy.mesh_triangle_contacts import check_self_intersections
from mold._legacy.mesh_triangle_quality import repair_triangle_quality
from mold._legacy.mesh_uv_quality import assess_uv_quality, require_uv_quality

__all__ = [
    "assess_mesh_quality",
    "assess_uv_quality",
    "require_uv_quality",
    "assess_attribute_preservation",
    "require_attribute_preservation",
    "derive_quality_lod",
    "export_quality_lod",
    "verify_quality_lod_export",
    "repair_triangle_quality",
    "check_handoff",
    "check_delivery_receipt",
    "check_glb",
    "check_self_intersections",
    "check_material_intervals",
    "check_material_intervals_batched",
    "check_panels",
    "assess_surfaces",
    "probe_bevel",
    "probe_parameters",
    "explain_failure",
    "review_changes",
]
