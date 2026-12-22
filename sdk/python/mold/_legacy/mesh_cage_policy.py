"""Bounded independent closed-cage policies; see cage-policy.md.

Checks topology and individual polygons, not global inter-face intersections.
Native construction/publication must still perform its own geometry validation.
"""
from collections import Counter, defaultdict

from .mesh_box_check import _scalar
from .mesh_measure import _specification
from .mesh_panel_check import (MAX_VERTICES, MAX_FACES, MAX_CORNERS, MAX_TRIANGLES,
                              _frame)
from .mesh_solid_policy import _signed_volume


def _connected(nodes, adjacency):
    pending = [next(iter(nodes))]
    seen = set(pending)
    while pending:
        for neighbor in adjacency[pending.pop()]:
            if neighbor not in seen:
                seen.add(neighbor)
                pending.append(neighbor)
    return seen == nodes


def cage_policy(vertices, faces, *, tolerance, max_triangles):
    """Return independent ``checks`` and ``export_checks`` for build/edit kwargs.

    Author metre XYZs and zero-based polygon loops, without welding, repair or
    coordinate rounding. Require one closed connected oriented manifold cage,
    simple planar polygons within explicit tolerance and positive signed volume.
    Neither this helper nor the independent export audit tests global surface
    intersections. Native validation remains required; positive volume alone
    does not certify an embedded solid or prescribe a volume error interval.
    """
    if not _scalar(tolerance) or tolerance < 0:
        raise ValueError('tolerance must be finite, nonnegative and <= 1e30 metres')
    _specification({'max_triangles': max_triangles})
    if not isinstance(vertices, (list, tuple)) or not 4 <= len(vertices) <= MAX_VERTICES:
        raise ValueError('require 4 to 256 cage vertices')
    for point in vertices:
        if (not isinstance(point, (list, tuple)) or len(point) != 3
                or not all(map(_scalar, point))):
            raise ValueError('require finite lossless XYZ coordinates with abs <= 1e30')
    if not isinstance(faces, (list, tuple)) or not 4 <= len(faces) <= MAX_FACES:
        raise ValueError('require 4 to 256 cage faces')
    if (any(not isinstance(face, (list, tuple)) or not 3 <= len(face) <= 64
            for face in faces) or sum(map(len, faces)) > MAX_CORNERS):
        raise ValueError('require 3 to 64 corners per face and <= 1024 total')
    for face in faces:
        if (any(type(i) is not int or not 0 <= i < len(vertices) for i in face)
                or len(set(face)) != len(face)):
            raise ValueError('face indices must be distinct, in-range integers')
    if {i for face in faces for i in face} != set(range(len(vertices))):
        raise ValueError('cage contains unused vertices')
    # Copy only after bounded shape/type validation. The policy is independent
    # from future mutation of caller-owned lists and preserves authored numbers.
    vertices = [list(point) for point in vertices]
    faces = [list(face) for face in faces]
    if len({tuple(point) for point in vertices}) != len(vertices):
        raise ValueError('distinct cage vertices have identical represented coordinates')
    triangles = sum(len(face)-2 for face in faces)
    if triangles > MAX_TRIANGLES or triangles > max_triangles:
        raise ValueError('cage triangulation exceeds max_triangles or panel audit budget')
    for face in faces:
        _frame([vertices[i] for i in face], tolerance)

    edges = defaultdict(list)
    links = defaultdict(Counter)
    for face_index, face in enumerate(faces):
        for i, vertex in enumerate(face):
            following = face[(i+1) % len(face)]
            edges[tuple(sorted((vertex, following)))].append((vertex, following, face_index))
            previous = face[i-1]
            links[vertex][tuple(sorted((previous, following)))] += 1
    adjacency = defaultdict(set)
    for uses in edges.values():
        if len(uses) != 2 or uses[0][:2] != uses[1][1::-1]:
            raise ValueError('cage requires two oppositely oriented faces per edge')
        a, b = uses[0][2], uses[1][2]
        adjacency[a].add(b)
        adjacency[b].add(a)
    if not _connected(set(range(len(faces))), adjacency):
        raise ValueError('cage must have one edge-connected shell')
    for link in links.values():
        neighbors = defaultdict(set)
        if any(count != 1 for count in link.values()):
            raise ValueError('cage vertex link must be one simple cycle')
        for a, b in link:
            neighbors[a].add(b)
            neighbors[b].add(a)
        if (any(len(ring) != 2 for ring in neighbors.values())
                or not _connected(set(neighbors), neighbors)):
            raise ValueError('cage vertex link must be one simple cycle')
    if _signed_volume(vertices, faces) <= 0:
        raise ValueError('cage must have positive exact signed volume')

    checks = {'components': 1, 'boundary_loop_count': 0,
              'euler_characteristic': len(vertices)-len(edges)+len(faces),
              'max_triangles': max_triangles, 'volume': {'outward': True},
              'bounds': {'min': [min(p[a] for p in vertices) for a in range(3)],
                         'max': [max(p[a] for p in vertices) for a in range(3)],
                         'tolerance': tolerance}}
    _specification(checks)
    return {'checks': checks, 'export_checks': {'panels': {
        'vertices': vertices, 'faces': faces, 'tolerance': tolerance}}}
