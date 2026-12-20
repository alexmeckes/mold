"""Independent plane-capped domain integration and exhaustive OBJ boundary audit."""
from copy import deepcopy
from fractions import Fraction as F
import math
import re
import struct

from .mesh_box_check import _scalar
from .mesh_dimension_policy import _policy
from .mesh_measure import _specification
from .mesh_panel_check import _simple, _intersect, _orient, _on, _frame
from .mesh_rust_checks import verify

MAX_XY = 576
MAX_TRIANGLES = 2332


def _edges(loop):
    return zip(loop, loop[1:]+loop[:1])


def _inside(point, loop):
    winding = 0
    for a,b in _edges(loop):
        if _on(a,b,point):
            return False
        orient = _orient(a,b,point)
        winding += int(a[1] <= point[1] < b[1] and orient > 0)
        winding -= int(b[1] <= point[1] < a[1] and orient < 0)
    return winding != 0


def _domain(loops):
    """Exact strict simple loops, positive outer, negative disjoint interior holes."""
    loops = [[tuple(map(F,p)) for p in loop] for loop in loops]
    for i,loop in enumerate(loops):
        if not _simple(loop):
            raise ValueError('profile loops must be simple without repeated or collinear corners')
        area2 = sum(a[0]*b[1]-a[1]*b[0] for a,b in _edges(loop))
        if (area2 <= 0 if i == 0 else area2 >= 0):
            raise ValueError('profile requires CCW outer and CW holes')
        if i and not _inside(loop[0],loops[0]):
            raise ValueError('profile holes must lie strictly inside outer')
        for j,other in enumerate(loops[:i]):
            if any(_intersect(a,b,c,d) for a,b in _edges(loop) for c,d in _edges(other)):
                raise ValueError('profile loops must not cross or touch')
            if j and (_inside(loop[0],other) or _inside(other[0],loop)):
                raise ValueError('profile holes must not nest or overlap')
    return loops


def _prepare(outer, holes, lower, upper, *, tolerance, max_triangles,
             coordinate_bound, max_rounding_error):
    if not _scalar(tolerance) or tolerance < 0:
        raise ValueError('tolerance must be nonnegative finite metres <= 1e30')
    if not _scalar(coordinate_bound) or coordinate_bound <= 0:
        raise ValueError('coordinate_bound must be a positive finite literal <= 1e30')
    if not _scalar(max_rounding_error) or max_rounding_error < 0:
        raise ValueError('max_rounding_error must be a nonnegative finite literal <= 1e30')
    _specification({'max_triangles':max_triangles})
    if not isinstance(holes,(list,tuple)) or len(holes) > 8:
        raise ValueError('profile requires 0 to 8 named holes')
    loops = [outer]
    names = set()
    for hole in holes:
        if (type(hole) is not dict or hole.keys() != {'name','points'}
                or type(hole['name']) is not str
                or not re.fullmatch(r'[A-Za-z][A-Za-z0-9_]{0,47}',hole['name'])
                or hole['name'] in names or hole['name'] == 'outer'):
            raise ValueError('holes require unique ASCII names starting with a letter and points')
        names.add(hole['name'])
        loops.append(hole['points'])
    for loop in loops:
        if (not isinstance(loop,(list,tuple)) or not 3 <= len(loop) <= 64
                or any(not isinstance(p,(list,tuple)) or len(p) != 2
                       or not all(map(_scalar,p)) for p in loop)):
            raise ValueError('profile loops require 3 to 64 finite lossless XY points')
    for plane in (lower,upper):
        if not isinstance(plane,(list,tuple)) or len(plane) != 3 or not all(map(_scalar,plane)):
            raise ValueError('planes require finite [intercept,x_slope,y_slope]')
    exact = _domain(loops)
    xy = [list(p) for loop in loops for p in loop]
    count = len(xy)
    triangles = 4*count+4*len(holes)-4
    if count > MAX_XY or triangles > MAX_TRIANGLES or triangles > max_triangles:
        raise ValueError('profile exceeds vertex or triangle budget')
    def height(plane,p):
        return (float(plane[0])+float(plane[1])*float(p[0]))+float(plane[2])*float(p[1])
    def exact_height(plane,p):
        return F(plane[0])+F(plane[1])*F(p[0])+F(plane[2])*F(p[1])
    vertices = [[a,b,height(plane,(a,b))] for plane in (lower,upper) for a,b in xy]
    if any(not math.isfinite(p[2]) for p in vertices):
        raise ValueError('plane evaluation exceeds finite f64 coordinates')
    if any(vertices[i][2] >= vertices[i+count][2]
           or exact_height(lower,p) >= exact_height(upper,p) for i,p in enumerate(xy)):
        raise ValueError('upper plane must be strictly above lower throughout profile')
    represented = []
    for point in vertices:
        rounded = []
        for value in point:
            try:
                out = struct.unpack('f',struct.pack('f',value))[0]
            except (OverflowError,struct.error):
                raise ValueError('profile exceeds finite f32 precision') from None
            if (not math.isfinite(out) or (out == 0 and value != 0)
                    or abs(value) > coordinate_bound or abs(out) > coordinate_bound
                    or abs(out-value) > max_rounding_error):
                raise ValueError('profile exceeds coordinate_bound or max_rounding_error')
            rounded.append(out)
        represented.append(rounded)
    represented_loops = []
    offset = 0
    for loop in loops:
        represented_loops.append([p[:2] for p in represented[offset:offset+len(loop)]])
        offset += len(loop)
    _domain(represented_loops)
    if len({tuple(p) for p in represented}) != 2*count:
        raise ValueError('profile precision collapses distinct vertices')
    if any(represented[i][2] >= represented[count+i][2] for i in range(count)):
        raise ValueError('represented upper plane must remain above lower')
    # Ensure the target's tolerance supports unique coordinate correspondence
    # before accepting it as a policy; larger tolerances never merge features.
    for point in represented:
        if sum(math.dist(point,target) <= tolerance for target in vertices) != 1:
            raise ValueError('profile tolerance gives missing or ambiguous vertex correspondence')
    indices = []
    offset = 0
    for loop in loops:
        indices.append(list(range(offset,offset+len(loop))))
        offset += len(loop)
    walls = [[a,b,b+count,a+count] for loop in indices for a,b in _edges(loop)]
    for wall in walls:
        _frame([vertices[i] for i in wall],tolerance)
        _frame([represented[i] for i in wall],tolerance)
    return vertices, exact


def _volume(loops, lower, upper):
    area = moment_x = moment_y = F(0)
    for loop in loops:
        for a,b in _edges(loop):
            cross = a[0]*b[1]-a[1]*b[0]
            area += cross/2
            moment_x += (a[0]+b[0])*cross/6
            moment_y += (a[1]+b[1])*cross/6
    return sum((F(b)-F(a))*moment for a,b,moment in
               zip(lower,upper,(area,moment_x,moment_y)))


def plane_capped_profile_policy(outer, holes, lower, upper, *, tolerance,
                                volume_tolerance, max_triangles, samples=None,
                                coordinate_bound=1e6, max_rounding_error=1e-5):
    """Return exact continuous-volume and full staged-export checks in metres."""
    vertices,loops = _prepare(outer,holes,lower,upper,tolerance=tolerance,
                                      max_triangles=max_triangles,
                                      coordinate_bound=coordinate_bound,
                                      max_rounding_error=max_rounding_error)
    export = {'plane_capped_profile': dict(outer=deepcopy(outer),holes=deepcopy(holes),
                  lower=list(lower),upper=list(upper),tolerance=tolerance,
                  max_triangles=max_triangles,coordinate_bound=coordinate_bound,
                  max_rounding_error=max_rounding_error)}
    return _policy(vertices,_volume(loops,lower,upper),len(holes),tolerance=tolerance,
                   volume_tolerance=volume_tolerance,max_triangles=max_triangles,
                   samples=samples,export_checks=export)


def check_plane_capped_profile(path, outer, holes, lower, upper, *, tolerance,
                                max_triangles=MAX_TRIANGLES, coordinate_bound=1e6,
                                max_rounding_error=1e-5):
    """Audit actual OBJ cap domains and every wall without target triangulation.

    Target errors raise ValueError; invalid exported geometry returns ok=False.
    No welding, tolerance enlargement, native entity IDs or native triangles enter
    the independent target. Triangle vertex/face ordering may vary freely.
    """
    return verify("plane_capped_profile", path=path, options={
        "outer": outer, "holes": holes, "lower": lower, "upper": upper,
        "tolerance": tolerance, "max_triangles": max_triangles,
        "coordinate_bound": coordinate_bound, "max_rounding_error": max_rounding_error,
    })
