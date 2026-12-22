"""Literal convex solids, using native hull connectivity and exact authored checks.

The collision helper supplies only polygon indices. Its represented coordinates
never replace the authored binary64 positions in the delivered editable program.
"""
from fractions import Fraction
import struct

from .mesh_indexed import _number, _sequence
from .mesh_indexed_author import build_indexed_solid
from .mesh_kernel import Client


def _bits(point):
    # Identity placement may canonicalize signed zero; numeric zero has one key.
    return tuple(struct.pack('!f', 0.0 if value == 0 else value) for value in point)


def _inputs(points, coordinate_bound, max_rounding_error):
    _sequence(points, 'points')
    if not 4 <= len(points) <= 64:
        raise ValueError('Require 4..64 authored extreme points')
    if not _number(coordinate_bound) or not 0 < coordinate_bound <= 1e6:
        raise ValueError('coordinate_bound must be finite and in (0, 1e6]')
    if not _number(max_rounding_error) or max_rounding_error < 0:
        raise ValueError('max_rounding_error must be finite and nonnegative')
    authored, represented, lookup = [], [], {}
    for point in points:
        _sequence(point, 'point')
        if len(point) != 3 or any(not _number(v) for v in point):
            raise ValueError('Require finite lossless literal binary64 XYZ coordinates')
        if any(abs(v) > coordinate_bound for v in point):
            raise ValueError('Point exceeds coordinate_bound')
        rounded = [struct.unpack('!f', struct.pack('!f', v))[0] for v in point]
        if any((v != 0 and r == 0) or abs(v-r) > max_rounding_error
               for v, r in zip(point, rounded)):
            raise ValueError('f32 conversion loses a nonzero coordinate or exceeds max_rounding_error')
        key = _bits(rounded)
        if key in lookup:
            raise ValueError('Duplicate points or f32 conversion merges authored points')
        lookup[key] = len(authored)
        authored.append(list(point))
        represented.append(rounded)
    return authored, represented, lookup


def _connectivity(mesh, lookup):
    """Map exact native vertex identities to original indices without proximity."""
    vertices, native_faces = mesh['vertices'], mesh['faces']
    if not 4 <= len(vertices) <= 64 or not 4 <= len(native_faces) <= 256:
        raise ValueError('Native hull has invalid bounded topology')
    mapping = {}
    for identity, point in vertices.items():
        if (not isinstance(point, list) or len(point) != 3
                or any(not _number(v) for v in point)):
            raise ValueError('Native hull has invalid coordinates')
        try:
            key = _bits(point)
        except (OverflowError, struct.error):
            raise ValueError('Native hull coordinate is outside f32') from None
        if key not in lookup:
            raise ValueError('Native hull introduced an unauthored coordinate')
        mapping[identity] = lookup[key]
    if len(set(mapping.values())) != len(mapping) or set(mapping.values()) != set(lookup.values()):
        raise ValueError('Every input must be an extreme hull vertex; interior or redundant points reject')
    faces = []
    for face in native_faces.values():
        loop = face['vertices']
        if face.get('hole_starts') or not 3 <= len(loop) <= 64:
            raise ValueError('Native hull requires bounded simple polygons without holes')
        if any(type(v) is not int or str(v) not in mapping for v in loop):
            raise ValueError('Native hull contains an unknown vertex identity')
        faces.append([mapping[str(v)] for v in loop])
    if {i for loop in faces for i in loop} != set(lookup.values()):
        raise ValueError('Native hull omitted an authored point')
    return faces


def _certificate(points, faces, coordinate_kind='authored binary64'):
    """Audit supplied faces; this is not a hull construction algorithm."""
    if not 4 <= len(points) <= 64 or not 4 <= len(faces) <= 256:
        raise ValueError('Convex certificate requires 4..64 vertices and 4..256 faces')
    for face in faces:
        if (not isinstance(face, (list, tuple)) or not 3 <= len(face) <= 64
                or any(type(i) is not int or not 0 <= i < len(points) for i in face)):
            raise ValueError('Convex certificate requires bounded indexed polygons')
    if {i for face in faces for i in face} != set(range(len(points))):
        raise ValueError('Convex certificate requires every authored vertex')
    points = [[Fraction(v) for v in point] for point in points]

    def sub(a, b):
        return [x-y for x, y in zip(a, b)]

    def cross(a, b):
        return [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]

    def dot(a, b):
        return sum(x*y for x, y in zip(a, b))

    for face in faces:
        if len(set(face)) != len(face):
            raise ValueError('Native hull repeats a face corner')
        a, b, c = [points[i] for i in face[:3]]
        normal = cross(sub(b, a), sub(c, a))
        if not any(normal):
            raise ValueError('Authored hull face is degenerate')
        sides = [dot(normal, sub(point, a)) for point in points]
        if any(sides[i] != 0 for i in face):
            raise ValueError('Native facet is not exactly coplanar on ' + coordinate_kind + ' coordinates')
        if any(side > 0 for side in sides) or not any(side < 0 for side in sides):
            raise ValueError('Authored face must be outward supporting and full-dimensional')
        if {i for i, side in enumerate(sides) if side == 0} != set(face):
            raise ValueError('Authored facet has omitted coplanar redundant points')
        for j, i in enumerate(face):
            previous, following = face[j-1], face[(j+1) % len(face)]
            if dot(normal, cross(sub(points[i], points[previous]), sub(points[following], points[i]))) <= 0:
                raise ValueError('Authored facet must have strictly convex oriented corners')


def _certify_pair(authored, represented, faces):
    _certificate(authored, faces)
    _certificate(represented, faces, 'represented binary32')
    return {'schema': 'mesh_convex_facets_v1',
            'predicate': 'exact_rational_orientation',
            'authored_binary64': True, 'represented_binary32': True,
            'outward_supporting': True, 'full_dimensional': True,
            'maximal_planar_facets': True, 'strictly_convex_corners': True,
            'all_inputs_extreme': True,
            'vertices': len(authored), 'faces': len(faces),
            'scope': 'indexed_cage_supporting_planes_not_continuous_surface_distance'}


def convex_cage_certificate(points, faces, *, coordinate_bound=1e6, max_rounding_error=1e-5):
    """Certify maximal convex facets in both authored f64 and represented f32.

    This audits supplied connectivity; it never constructs or repairs a hull.
    Coplanar triangles of a larger planar panel reject in this strict mode.
    Closed-manifold cage policy and native publication validation remain required.
    """
    authored, represented, _ = _inputs(points, coordinate_bound, max_rounding_error)
    return _certify_pair(authored, represented, faces)


def build_convex_solid(points, *, tolerance, max_triangles, binary, out='.',
                       reference=False, coordinate_bound=1e6,
                       max_rounding_error=1e-5, material=0):
    """Deliver a single editable ordinary ``body`` indexed_surface and receipt.

    Require 4..64 distinct finite extreme XYZ points. Native represented-f32 hull
    guards still apply. Exact rational predicates certify the returned polygons
    on the original authored binary64 inputs, with no coplanarity tolerance.
    Interior, redundant, merged, close or ambiguous features reject rather than
    being dropped or flattened. ``tolerance`` is the independent export budget.
    """
    authored, represented, lookup = _inputs(points, coordinate_bound, max_rounding_error)
    if type(material) is not int or not 0 <= material <= 0xffffffff:
        raise ValueError('material must be a u32 integer')
    with Client(binary, reference=reference) as client:
        client.describe_command('build_collision')
        result = client.call({'command': 'build_collision', 'spec': {'parts': [{
            'name': 'body', 'shape': {'kind': 'convex_hull', 'points': represented},
            'frame': {'translation': [0, 0, 0],
                      'rotation': [[1, 0, 0], [0, 1, 0], [0, 0, 1]]}}]}})
    faces = _connectivity(result['collision']['parts'][0]['mesh'], lookup)
    certificate = _certify_pair(authored, represented, faces)
    return build_indexed_solid(authored, faces, binary=binary, out=out, reference=reference,
                               tolerance=tolerance, max_triangles=max_triangles,
                               coordinate_bound=coordinate_bound,
                               max_rounding_error=max_rounding_error, material=material,
                               _construction_certificate=certificate)
