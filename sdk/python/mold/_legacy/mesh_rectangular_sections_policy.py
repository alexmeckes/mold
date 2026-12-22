"""Independent continuous-volume and exhaustive-panel gates for rectangle stations."""
from fractions import Fraction as F
import math
import struct

from .mesh_box_check import _scalar
from .mesh_dimension_policy import _policy
from .mesh_solid_policy import _signed_volume


def rectangular_sections_policy(sections, *, axis, tolerance, volume_tolerance,
                                max_triangles, samples=None, coordinate_bound=1e6,
                                max_rounding_error=1e-5):
    """Check a closed solid interpolating world-axis rectangular section rows.

    Rows are {station, min: [u,v], max: [u,v]}, with increasing signed stations
    along the positive world axis. UV are the remaining axes in XYZ order (Y
    uses XZ). Bounds interpolate linearly between authored rows, without holes.
    Exact rational integration of the product of interpolated width and height
    supplies the volume target independently of cage triangulation. Full oriented
    caps and side panels require exhaustive export coverage with either diagonal.

    Authored coordinates remain f64; ordinary f32 conversion must meet the caller's
    coordinate and rounding bounds without collapse. Both authored and converted
    cages must fit the unchanged analytic volume interval. OBJ verification uses
    the authored cage and the caller's metre tolerance, without target rounding.
    """
    for name, value, positive in (('tolerance', tolerance, False),
                                  ('coordinate_bound', coordinate_bound, True),
                                  ('max_rounding_error', max_rounding_error, False)):
        if not _scalar(value) or (value <= 0 if positive else value < 0):
            raise ValueError(f'{name} requires a finite {"positive" if positive else "nonnegative"} literal <= 1e30')
    if type(axis) is not str or axis not in ('X', 'Y', 'Z'):
        raise ValueError('axis must be X, Y or Z')
    if not isinstance(sections, (list, tuple)) or not 2 <= len(sections) <= 32:
        raise ValueError('sections requires 2 to 32 authored stations')
    depth = 'XYZ'.index(axis)
    transverse = [i for i in range(3) if i != depth]
    vertices = []
    previous = None
    dimensions = []
    for section in sections:
        if type(section) is not dict or section.keys() != {'station', 'min', 'max'}:
            raise ValueError('sections require exactly station, min and max')
        station, low, high = section['station'], section['min'], section['max']
        if not _scalar(station) or (previous is not None and station <= previous):
            raise ValueError('stations must be finite and strictly increase')
        if (any(not isinstance(p, (list, tuple)) or len(p) != 2
                or not all(map(_scalar, p)) for p in (low, high))
                or any(a >= b for a, b in zip(low, high))):
            raise ValueError('each section requires finite min < max UV pairs')
        previous = station
        dimensions.append((F(station), F(high[0])-F(low[0]), F(high[1])-F(low[1])))
        # Increasing UV winding has a +axis normal except for the XZ/Y frame.
        corners = [(low[0], low[1]), (high[0], low[1]),
                   (high[0], high[1]), (low[0], high[1])]
        if axis == 'Y':
            corners.reverse()
        for u, v in corners:
            point = [0, 0, 0]
            point[depth] = station
            point[transverse[0]], point[transverse[1]] = u, v
            vertices.append(point)
    represented = []
    for point in vertices:
        converted = []
        for value in point:
            try:
                rounded = struct.unpack('f', struct.pack('f', value))[0]
            except (OverflowError, struct.error):
                raise ValueError('coordinate exceeds finite f32 precision') from None
            if (not math.isfinite(rounded) or (rounded == 0 and value != 0)
                    or abs(value) > coordinate_bound or abs(rounded) > coordinate_bound
                    or abs(rounded-value) > max_rounding_error):
                raise ValueError('coordinate exceeds coordinate_bound or max_rounding_error')
            converted.append(rounded)
        represented.append(converted)
    if len({tuple(p) for p in represented}) != len(vertices):
        raise ValueError('ordinary conversion collapses distinct section vertices')
    if any(represented[i][depth] >= represented[i+4][depth]
           for i in range(0, len(vertices)-4, 4)):
        raise ValueError('ordinary conversion collapses increasing section stations')
    last = len(vertices)-4
    faces = [list(reversed(range(4))), list(range(last, last+4))]
    for start in range(0, last, 4):
        for i in range(4):
            a, b = start+i, start+(i+1) % 4
            faces.append([a, b, b+4, a+4])
    from .mesh_cage_policy import cage_policy
    cage = cage_policy(vertices, faces, tolerance=tolerance, max_triangles=max_triangles)
    cage_policy(represented, faces, tolerance=tolerance, max_triangles=max_triangles)
    volume = sum((b-a)*(2*w*h+w*k+v*h+2*v*k)/6
                 for (a,w,h), (b,v,k) in zip(dimensions, dimensions[1:]))
    result = _policy(vertices, volume, 0, tolerance=tolerance,
                     volume_tolerance=volume_tolerance, max_triangles=max_triangles,
                     samples=samples, export_checks=cage['export_checks'])
    interval = result['checks']['volume']
    # Even a loose cubic-metre tolerance must still require positive signed volume.
    interval['min'] = max(interval['min'], math.nextafter(0.0, math.inf))
    # At either precision each side joins two parallel, axis-aligned edges.
    # Both diagonals therefore enclose exactly the same rational volume.
    for points in (vertices, represented):
        enclosed = _signed_volume(points, faces)
        if not F(interval['min']) <= enclosed <= F(interval['max']):
            raise ValueError('volume_tolerance cannot enclose represented section volume')
    return result
