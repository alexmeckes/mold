"""Independent bounded policies for orthogonal solids and regular faceted sections."""
from copy import deepcopy
from fractions import Fraction as F
import math

from .mesh_box_check import _expected, _expected_difference, _grid_cage, _scalar
from .mesh_dimension_policy import _policy
from .mesh_panel_check import _frame, MAX_VERTICES, MAX_FACES, MAX_CORNERS


def _tolerance(value):
    if not _scalar(value) or value < 0:
        raise ValueError('tolerance requires a finite nonnegative metre value <= 1e30')


def _cage_budget(vertices, faces):
    if (len(vertices) > MAX_VERTICES or len(faces) > MAX_FACES
            or sum(map(len, faces)) > MAX_CORNERS):
        raise ValueError('independent panel cage exceeds 256 vertices/faces or 1024 corners')


def _signed_volume(vertices, faces):
    # Translate before exact determinants; this remains exact for represented inputs.
    origin = list(map(F, vertices[0]))
    points = [[F(x)-o for x,o in zip(p, origin)] for p in vertices]
    def determinant(a,b,c):
        return sum(a[i]*(b[(i+1)%3]*c[(i+2)%3]-b[(i+2)%3]*c[(i+1)%3])
                   for i in range(3))
    return sum(determinant(points[face[0]], points[face[i]], points[face[i+1]])
               for face in faces for i in range(1,len(face)-1))/6


def box_union_policy(boxes, *, tolerance, volume_tolerance, max_triangles,
                     grid_panels=False, samples=None):
    """Derive boundary-shell topology, exact volume and bounds from authored boxes.

    Coordinates are world metres. Retains the sampled box union export audit;
    grid_panels=True additionally requires exact exposed-grid panel correspondence.
    Nonmanifold edge/vertex contacts reject. Hollow/disconnected unions are allowed.
    """
    _tolerance(tolerance)
    if type(grid_panels) is not bool:
        raise ValueError('grid_panels must be boolean')
    rectangles, counts = _expected(boxes)
    vertices, faces = _grid_cage(rectangles)
    if grid_panels:
        _cage_budget(vertices, faces)
    edges = {tuple(sorted((a,b))) for face in faces
             for a,b in zip(face, face[1:]+face[:1])}
    euler = len(vertices)-len(edges)+len(faces)
    volume = _signed_volume(vertices, faces)
    if volume <= 0:
        raise ValueError('box union must have positive exact material volume')
    result = _policy(vertices, volume, 0, tolerance=tolerance,
                     volume_tolerance=volume_tolerance, max_triangles=max_triangles,
                     samples=samples, components=counts['expected_boundary_shells'],
                     euler_characteristic=euler, export_checks={'box_union': {
                         'boxes': deepcopy(boxes), 'tolerance': tolerance,
                         'grid_panels': grid_panels}})
    return result


def box_difference_policy(boxes, cutters, *, tolerance, volume_tolerance,
                          max_triangles, grid_panels=False, samples=None):
    """Independently derive boundary topology, bounds and exact material volume.

    Authored f64 coordinate intervals define union(boxes)-union(cutters), in
    world metres. Cutter overlap is removed once. Enclosed cavities, tunnels and
    disconnected material are supported; empty/ineffective subtraction and
    nonmanifold boundaries reject. No source mesh or constructor is consulted.
    """
    _tolerance(tolerance)
    if type(grid_panels) is not bool:
        raise ValueError('grid_panels must be boolean')
    rectangles, counts = _expected_difference(boxes, cutters)
    vertices, faces = _grid_cage(rectangles)
    if grid_panels:
        _cage_budget(vertices, faces)
    volume = _signed_volume(vertices, faces)
    if volume <= 0:
        raise ValueError('box difference must have positive exact material volume')
    return _policy(vertices, volume, 0, tolerance=tolerance,
                   volume_tolerance=volume_tolerance, max_triangles=max_triangles,
                   samples=samples, components=counts['expected_boundary_shells'],
                   euler_characteristic=counts['expected_euler_characteristic'],
                   export_checks={'box_difference': {
                       'boxes': deepcopy(boxes), 'cutters': deepcopy(cutters),
                       'tolerance': tolerance, 'grid_panels': grid_panels}})


def faceted_sections_policy(sections, *, sides, tolerance, volume_tolerance,
                            max_triangles, plane='xy', rotation_degrees=0,
                            samples=None):
    """Independently author capped regular-ring sections with oriented side quads.

    Each section is {station, radius, center?: [u,v]}. Stations increase along
    +Z/-Y/+X in xy/xz/yz. All lengths are metres; rotation is shared in degrees.
    Rings use explicit Python f64 trig/multiply/add arithmetic, never live geometry.
    """
    _tolerance(tolerance)
    if type(sides) is not int or not 3 <= sides <= 64:
        raise ValueError('sides must be an integer from 3 to 64')
    if type(plane) is not str or plane not in ('xy','xz','yz'):
        raise ValueError('plane must be xy, xz or yz')
    if not _scalar(rotation_degrees) or abs(rotation_degrees) > 3600:
        raise ValueError('rotation_degrees must be finite with magnitude <= 3600')
    if not isinstance(sections,(list,tuple)) or not 2 <= len(sections) <= 32:
        raise ValueError('sections requires 2 to 32 authored stations')
    if len(sections)*sides > MAX_VERTICES:
        raise ValueError('sections exceed 256 ring vertices')
    vertices = []
    previous = None
    for section in sections:
        if (type(section) is not dict or not {'station','radius'} <= section.keys()
                or section.keys()-{'station','radius','center'}):
            raise ValueError('sections require station, radius and optional center')
        station, radius = section['station'], section['radius']
        center = section.get('center', (0,0))
        if (not _scalar(station) or not _scalar(radius) or radius <= 0
                or (previous is not None and station <= previous)):
            raise ValueError('stations must increase and radii must be positive finite metres')
        if (not isinstance(center,(list,tuple)) or len(center) != 2
                or not all(map(_scalar,center))):
            raise ValueError('center requires two finite metre coordinates')
        previous = station
        for i in range(sides):
            angle = math.radians(rotation_degrees + 360.0*i/sides)
            u, v = center[0]+radius*math.cos(angle), center[1]+radius*math.sin(angle)
            position = {'xy': (u,v,station), 'xz': (u,-station,v),
                        'yz': (station,u,v)}[plane]
            if not all(map(_scalar,position)):
                raise ValueError('placed ring coordinates exceed finite coordinate bounds')
            vertices.append(position)
    for row in range(len(sections)):
        _frame(vertices[row*sides:(row+1)*sides], tolerance)
    last = (len(sections)-1)*sides
    faces = [list(reversed(range(sides))), list(range(last,last+sides))]
    for row in range(len(sections)-1):
        start = row*sides
        for i in range(sides):
            a,b = start+i, start+(i+1)%sides
            faces.append([a,b,b+sides,a+sides])
    _cage_budget(vertices, faces)
    for face in faces:
        _frame([vertices[i] for i in face], tolerance)
    # Coordinate collapse across distinct rings/corners cannot be tolerated away.
    if len(set(vertices)) != len(vertices):
        raise ValueError('represented section coordinates collapse distinct cage vertices')
    volume = _signed_volume(vertices, faces)
    if volume <= 0:
        raise ValueError('faceted cage must have positive exact signed volume')
    result = _policy(vertices, volume, 0, tolerance=tolerance,
                     volume_tolerance=volume_tolerance, max_triangles=max_triangles,
                     samples=samples, export_checks={'panels': {
                         'vertices': vertices, 'faces': faces, 'tolerance': tolerance}})
    # Represented homothetic quads may be microscopically warped by f64 placement.
    # Both diagonals pass panel coverage. Enclose every combination's exact volume
    # without increasing the caller's error envelope around the fan target.
    lower = upper = volume
    for face in faces[2:]:
        a,b,c,d = face
        alternate = _signed_volume(vertices, [[a,b,d],[b,c,d]])
        standard = _signed_volume(vertices, [face])
        difference = alternate-standard
        lower += min(F(0), difference)
        upper += max(F(0), difference)
    interval = result['checks']['volume']
    if F(interval['min']) > lower or F(interval['max']) < upper:
        raise ValueError('volume_tolerance cannot enclose both represented quad diagonals')
    return result
