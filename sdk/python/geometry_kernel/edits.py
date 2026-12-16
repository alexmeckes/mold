"""Curated build, revision, source patching, and region editing entry points."""
from mesh_assembly_author import build_assembly, revise_assembly
from mesh_author import build, revise
from mesh_box_face_edit import edit_box_face, edit_box_faces
from mesh_cage_edit import (
    move_indexed_region,
    move_indexed_regions,
    transform_indexed_region,
)
from mesh_dimension_edit import edit_dimension, edit_dimensions
from mesh_edit_files import describe_edits, edit_files
from mesh_edit_info import edit_info
from mesh_plane_profile_edit import edit_profile_corner
from mesh_prism_edit import edit_prism_corner
from mesh_revision_compare import compare_revisions
from mesh_section_edit import edit_section_dimension
from mesh_source_edit import ProgramSourceDocument, patch_source
from mesh_surface_edit import SurfaceEdit, revise_surface

__all__ = [
    "build",
    "revise",
    "build_assembly",
    "revise_assembly",
    "describe_edits",
    "edit_files",
    "edit_info",
    "revise_surface",
    "SurfaceEdit",
    "patch_source",
    "ProgramSourceDocument",
    "edit_dimension",
    "edit_dimensions",
    "edit_box_face",
    "edit_box_faces",
    "edit_section_dimension",
    "edit_prism_corner",
    "edit_profile_corner",
    "move_indexed_region",
    "move_indexed_regions",
    "transform_indexed_region",
    "compare_revisions",
]
