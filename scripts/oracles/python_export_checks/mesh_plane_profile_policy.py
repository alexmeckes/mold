"""Independent plane-capped domain integration and exhaustive OBJ boundary audit."""
from collections import Counter
from copy import deepcopy
from fractions import Fraction as F
import math
import re
import struct

from python_export_checks.mesh_box_check import _scalar
from mesh_dimension_policy import _policy
from python_export_checks.mesh_measure import _specification
from python_export_checks.mesh_obj_check import check_obj, read_obj, ObjCheckError
from python_export_checks.mesh_panel_check import _simple, _intersect, _orient, _on, _frame, _projection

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
    frames = []
    for wall in walls:
        frame = _frame([vertices[i] for i in wall],tolerance)
        _frame([represented[i] for i in wall],tolerance)
        frames.append(frame)
    return vertices, represented, indices, walls, frames, exact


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
    vertices,_,_,_,_,loops = _prepare(outer,holes,lower,upper,tolerance=tolerance,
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


def _coverage(triangles, boundary):
    uses = Counter((a,b) for triangle in triangles for a,b in _edges(list(triangle)))
    boundary = Counter(boundary)
    if any(value != 1 for value in boundary.values()):
        return False
    for a,b in set(uses) | set(boundary):
        if (a,b) in boundary:
            if uses[a,b] != 1 or uses[b,a] != 0:
                return False
        elif (b,a) not in boundary and (uses[a,b] != 1 or uses[b,a] != 1):
            return False
    return True


def check_plane_capped_profile(path, outer, holes, lower, upper, *, tolerance,
                                max_triangles=MAX_TRIANGLES, coordinate_bound=1e6,
                                max_rounding_error=1e-5):
    """Audit actual OBJ cap domains and every wall without target triangulation.

    Target errors raise ValueError; invalid exported geometry returns ok=False.
    No welding, tolerance enlargement, native entity IDs or native triangles enter
    the independent target. Triangle vertex/face ordering may vary freely.
    """
    vertices,_,loops,walls,frames,_ = _prepare(outer,holes,lower,upper,
                           tolerance=tolerance,max_triangles=max_triangles,
                           coordinate_bound=coordinate_bound,max_rounding_error=max_rounding_error)
    count = len(vertices)//2
    def fail(code):
        return {'ok':False,'issues':[code],'tolerance':tolerance}
    try:
        actual,triangles = read_obj(path)
    except ObjCheckError as error:
        return fail(str(error))
    if len(actual) != len(vertices):
        return fail('vertex_count_mismatch')
    expected_triangles = 4*count+4*len(holes)-4
    if len(triangles) != expected_triangles or len(triangles) > max_triangles:
        return fail('triangle_count_or_budget_mismatch')
    mapping = []
    for point in actual:
        if any(abs(v) > coordinate_bound for v in point):
            return fail('represented_coordinate_bound_exceeded')
        # OBJ spelling is governed by the physical export tolerance. The
        # separate f64-to-f32 precision budget was validated on authored data.
        matches = [i for i,target in enumerate(vertices)
                   if math.dist(point,target) <= tolerance]
        if len(matches) != 1:
            return fail('ambiguous_or_missing_vertex_match')
        mapping.append(matches[0])
    if len(set(mapping)) != len(vertices):
        return fail('vertex_correspondence_not_bijective')
    positions = [None]*len(vertices)
    for point,i in zip(actual,mapping):
        positions[i] = point
    if any(positions[i][:2] != positions[i+count][:2]
           or positions[i][2] >= positions[i+count][2] for i in range(count)):
        return fail('invalid_vertical_layer_correspondence')
    # Actual XY domain must remain strict despite the permitted positional error.
    try:
        for shift in (0,count):
            _domain([[positions[i+shift][:2] for i in loop] for loop in loops])
    except ValueError:
        return fail('invalid_represented_domain')
    cap_groups = [[],[]]
    wall_groups = [[] for _ in walls]
    wall_domains = [set(wall) for wall in walls]
    xy = _projection(vertices,2)
    actual_xy = _projection(positions,2)
    for triangle in triangles:
        mapped = tuple(mapping[i] for i in triangle)
        if all(i < count for i in mapped):
            layer,sign = 0,-1
        elif all(i >= count for i in mapped):
            layer,sign = 1,1
        else:
            candidates = [i for i,domain in enumerate(wall_domains) if set(mapped) <= domain]
            if len(candidates) != 1:
                return fail('unassigned_or_ambiguous_wall_triangle')
            wall_groups[candidates[0]].append(mapped)
            continue
        a,b,c = mapped
        if (_orient(xy[a],xy[b],xy[c])*sign <= 0
                or _orient(actual_xy[a],actual_xy[b],actual_xy[c])*sign <= 0):
            return fail('invalid_cap_triangle_orientation')
        cap_groups[layer].append(mapped)
    cap_count = count+2*len(holes)-2
    for layer,triangles_on_cap in enumerate(cap_groups):
        boundary = [(a+layer*count,b+layer*count) for loop in loops for a,b in _edges(loop)]
        if layer == 0:
            boundary = [(b,a) for a,b in boundary]
        if len(triangles_on_cap) != cap_count or not _coverage(triangles_on_cap,boundary):
            return fail('cap_boundary_or_coverage_mismatch')
    for wall,frame,group in zip(walls,frames,wall_groups):
        drop,sign = frame
        try:
            _frame([positions[i] for i in wall],tolerance)
        except ValueError:
            return fail('invalid_represented_wall')
        authored2 = dict(zip(wall, _projection([vertices[i] for i in wall], drop)))
        actual2 = dict(zip(wall, _projection([positions[i] for i in wall], drop)))
        if len(group) != 2 or not _coverage(group,list(_edges(wall))):
            return fail('wall_boundary_or_coverage_mismatch')
        for a,b,c in group:
            if (_orient(authored2[a],authored2[b],authored2[c])*sign <= 0
                    or _orient(actual2[a],actual2[b],actual2[c])*sign <= 0):
                return fail('invalid_wall_triangle_orientation')
    topology = check_obj(path)
    if (not topology['ok'] or not topology['topology']['closed']
            or topology['counts']['components'] != 1
            or topology['topology']['euler_characteristic'] != 2-2*len(holes)
            or topology['signed_volume'] <= 0):
        return fail('closed_oriented_profile_topology_mismatch')
    return {'ok':True,'issues':[],'tolerance':tolerance,
            'counts':{'vertices':len(actual),'triangles':len(triangles),
                      'holes':len(holes),'walls':len(walls)},'obj':topology}
