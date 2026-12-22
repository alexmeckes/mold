"""Independent continuous-volume and complete-cage gates for separable reliefs."""
from fractions import Fraction as F
import math
import struct

from .mesh_box_check import _scalar
from .mesh_dimension_policy import _policy
from .mesh_panel_check import MAX_VERTICES, MAX_FACES, MAX_CORNERS
from .mesh_solid_policy import _signed_volume


def separable_height_grid_policy(x, y, f, g, base, bottom, *, tolerance,
                                  volume_tolerance, max_triangles, samples=None,
                                  coordinate_bound=1e6, max_rounding_error=1e-5):
    """Check a closed XY relief, h(x,y)=base+f(x)+g(y), against its drawing.

    f and g are piecewise linear on strictly increasing x and y knots. Coordinates
    remain authored f64 values; every upper knot evaluates as (base+f[i])+g[j].
    Volume integrates the continuous authored functions exactly using rational
    arithmetic. Full lower/upper cell quads and perimeter walls enforce exhaustive
    oriented export correspondence without prescribing a triangulation diagonal.
    """
    if not _scalar(tolerance) or tolerance < 0:
        raise ValueError('tolerance must be finite nonnegative metres <= 1e30')
    if not _scalar(coordinate_bound) or coordinate_bound <= 0:
        raise ValueError('coordinate_bound must be a positive finite literal <= 1e30')
    if not _scalar(max_rounding_error) or max_rounding_error < 0:
        raise ValueError('max_rounding_error must be a nonnegative finite literal <= 1e30')
    for name, knots, values in (('x', x, f), ('y', y, g)):
        if not isinstance(knots, (list, tuple)) or not 2 <= len(knots) <= 33:
            raise ValueError(f'{name} requires 2 to 33 knots')
        if (not isinstance(values, (list, tuple)) or len(values) != len(knots)
                or not all(map(_scalar, knots)) or not all(map(_scalar, values))):
            raise ValueError(f'{name} and its heights require matching finite literal arrays')
        if any(a >= b for a, b in zip(knots, knots[1:])):
            raise ValueError(f'{name} knots must strictly increase')
    if not _scalar(base) or not _scalar(bottom):
        raise ValueError('base and bottom must be finite metre coordinates <= 1e30')
    nx, ny = len(x), len(y)
    count = nx*ny
    face_count = 2*(nx-1)*(ny-1)+2*(nx+ny-2)
    if 2*count > MAX_VERTICES or face_count > MAX_FACES or 4*face_count > MAX_CORNERS:
        raise ValueError('relief exceeds independent cage vertex/face/corner budgets')
    vertices = [[a,b,bottom] for b in y for a in x]
    vertices += [[a,b,(float(base)+float(f[i]))+float(g[j])]
                 for j,b in enumerate(y) for i,a in enumerate(x)]
    if any(not math.isfinite(p[2]) or p[2] <= bottom for p in vertices[count:]):
        raise ValueError('every upper knot must remain finite and strictly above bottom')
    # Independently enforce the ordinary coordinate conversion contract on all
    # coordinates, including floor vertices. Never round the target cage itself.
    represented = []
    for p in vertices:
        q = []
        for value in p:
            try:
                rounded = struct.unpack('f', struct.pack('f', value))[0]
            except (OverflowError, struct.error):
                raise ValueError('coordinate exceeds finite f32 precision') from None
            if (not math.isfinite(rounded) or (rounded == 0 and value != 0)
                    or abs(value) > coordinate_bound
                    or abs(rounded) > coordinate_bound
                    or abs(rounded-value) > max_rounding_error):
                raise ValueError('coordinate exceeds coordinate_bound or max_rounding_error')
            q.append(rounded)
        represented.append(q)
    if len({tuple(p) for p in represented}) != len(vertices):
        raise ValueError('ordinary conversion collapses distinct relief vertices')
    faces = []
    for j in range(ny-1):
        for i in range(nx-1):
            a = j*nx+i
            quad = [a,a+1,a+1+nx,a+nx]
            faces.append(list(reversed(quad)))
            faces.append([index+count for index in quad])
    perimeter = (list(range(nx)) + [j*nx+nx-1 for j in range(1,ny)]
                 + [((ny-1)*nx+i) for i in range(nx-2,-1,-1)]
                 + [j*nx for j in range(ny-2,0,-1)])
    for a,b in zip(perimeter, perimeter[1:]+perimeter[:1]):
        faces.append([a,b,b+count,a+count])
    from .mesh_cage_policy import cage_policy
    cage = cage_policy(vertices, faces, tolerance=tolerance, max_triangles=max_triangles)
    # Represented cap/wall planarity and simplicity are also caller bounded.
    cage_policy(represented, faces, tolerance=tolerance, max_triangles=max_triangles)
    width, depth = F(x[-1])-F(x[0]), F(y[-1])-F(y[0])
    def integral(knots, heights):
        return sum((F(b)-F(a))*(F(u)+F(v))/2
                   for a,b,u,v in zip(knots,knots[1:],heights,heights[1:]))
    volume = (F(base)-F(bottom))*width*depth + depth*integral(x,f) + width*integral(y,g)
    if volume <= 0:
        raise ValueError('continuous relief volume must be positive')
    result = _policy(vertices, volume, 0, tolerance=tolerance,
                     volume_tolerance=volume_tolerance, max_triangles=max_triangles,
                     samples=samples, export_checks=cage['export_checks'])
    # f64 sum association can slightly warp even a separable quad. All legal
    # diagonals, for both authored and ordinary represented coordinates, must fit
    # the caller's unchanged continuous-volume envelope.
    interval = result['checks']['volume']
    for points in (vertices, represented):
        lower = upper = _signed_volume(points, faces)
        for face in faces:
            a,b,c,d = face
            delta = (_signed_volume(points, [[a,b,d],[b,c,d]])
                     - _signed_volume(points, [face]))
            lower += min(F(0), delta)
            upper += max(F(0), delta)
        if F(interval['min']) > lower or F(interval['max']) < upper:
            raise ValueError('volume_tolerance cannot enclose represented quad diagonals')
    return result
