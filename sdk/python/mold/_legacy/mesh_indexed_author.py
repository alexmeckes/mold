"""Deliver an editable closed polyhedron from one literal indexed drawing."""
from .mesh_author import build
from .mesh_cage_policy import cage_policy
from .mesh_indexed import indexed_surface
from .mesh_program import Program


def build_indexed_solid(positions, faces, *, binary, tolerance, max_triangles,
                        out=".", reference=False, vertex_groups=None, face_groups=None,
                        coordinate_bound=1e6, max_rounding_error=1e-5, material=0,
                        _construction_certificate=None):
    """Build, verify the native reopen and published OBJ, and write the receipt.

    The supplied metre coordinates and oriented panels specify both the native
    source and the target for an independent export check. Named groups become
    revision-scoped outputs of the 'body' step.
    """
    policy = cage_policy(positions, faces, tolerance=tolerance, max_triangles=max_triangles)
    action = indexed_surface(positions, faces, vertex_groups=vertex_groups, face_groups=face_groups,
                             coordinate_bound=coordinate_bound, max_rounding_error=max_rounding_error,
                             material=material)
    return build(Program().add("body", action), binary=binary, out=out, reference=reference,
                 verify=True, receipt=True, _construction_certificate=_construction_certificate, **policy)
