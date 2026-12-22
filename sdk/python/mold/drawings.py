"""Curated drawing compilers and independent dimension policies."""
from mold._legacy.mesh_assembly_author import assembly_box_policy
from mold._legacy.mesh_cage_policy import cage_policy
from mold._legacy.mesh_dimension_policy import (
    dimension_policy_from_spec,
    indexed_cage_policy,
    rectangular_profile_policy,
    simple_prism_policy,
)
from mold._legacy.mesh_drawing import build_drawing, compile_drawing, describe_drawing
from mold._legacy.mesh_plane_profile_policy import plane_capped_profile_policy
from mold._legacy.mesh_rectangular_sections_policy import rectangular_sections_policy
from mold._legacy.mesh_relief_policy import separable_height_grid_policy
from mold._legacy.mesh_solid_policy import (
    box_difference_policy,
    box_union_policy,
    faceted_sections_policy,
)

__all__ = [
    "compile_drawing",
    "build_drawing",
    "describe_drawing",
    "dimension_policy_from_spec",
    "simple_prism_policy",
    "rectangular_profile_policy",
    "box_difference_policy",
    "box_union_policy",
    "faceted_sections_policy",
    "plane_capped_profile_policy",
    "rectangular_sections_policy",
    "cage_policy",
    "indexed_cage_policy",
    "separable_height_grid_policy",
    "assembly_box_policy",
]
