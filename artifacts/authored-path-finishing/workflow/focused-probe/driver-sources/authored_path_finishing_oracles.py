"""Independent geometry/topology witnesses for authored-path finishing.

This module reads published meshes. It does not import the kernel planner, infer
success from role names, align samples, or remove difficult sample points.
"""
import math

from authored_path_oracles import match_positions


def incidence(mesh):
    uses = {}
    for key, face in mesh['faces'].items():
        vertices = list(map(str, face['vertices']))
        for a, b in zip(vertices, vertices[1:]+vertices[:1]):
            uses.setdefault(tuple(sorted((a,b))), []).append((key,a,b))
    return uses


def graph(mesh, edges):
    adjacent = {}
    for key in edges:
        a,b = map(str, mesh['edges'][str(key)]['vertices'])
        adjacent.setdefault(a,set()).add(b)
        adjacent.setdefault(b,set()).add(a)
    return adjacent


def shared_boundary_outlet(mesh, mouth_vertices, mouth_edges):
    """An outlet is an indexed feature at the sheet boundary, never overlay faces.

    Full oriented disk incidence is checked separately. Mouth edges must be
    actual one-sided sheet edges, all selected vertices must join the one outer
    cycle, and no coincident split vertices may imitate a weld.
    """
    uses = incidence(mesh)
    selected = set(map(str, mouth_vertices))
    assert selected and mouth_edges
    boundary = {v for pair, owners in uses.items() if len(owners) == 1 for v in pair}
    assert selected <= boundary, selected-boundary
    checked = set()
    for key in mouth_edges:
        pair = tuple(sorted(map(str, mesh['edges'][str(key)]['vertices'])))
        assert len(uses[pair]) == 1, (pair,uses[pair])
        checked.update(pair)
    assert checked <= selected
    for vertex in selected:
        point = mesh['vertices'][vertex]
        coincident = [key for key,p in mesh['vertices'].items() if math.dist(p,point) < 1e-7]
        assert coincident == [vertex], coincident
        assert sum(vertex in pair for pair,owners in uses.items() if len(owners) == 1) == 2
        assert sum(int(vertex) in face['vertices'] for face in mesh['faces'].values()) >= 1
    return dict(boundary_vertices=len(selected), one_sided_mouth_edges=len(mouth_edges),
                unique_indexed_vertices=True, boundary_degree_two=True,
                explanation='mouth edges belong to the same oriented manifold sheet boundary')


def control_change(before, after):
    """Compare geometry independently of regenerated allocator IDs."""
    old, new = set(map(tuple,before['vertices'].values())), set(map(tuple,after['vertices'].values()))
    assert old != new, 'authored finishing control did not change published geometry'
    return dict(previous_vertices=len(old), changed_vertices=len(new),
                removed_positions=len(old-new), added_positions=len(new-old))


def chart_witnesses(mesh, chart_depth_pairs, lift, tolerance=4e-6):
    """Witness independently authored chart points lifted through source triangles."""
    return match_positions(list(mesh['vertices'].values()), [lift(q,d) for q,d in chart_depth_pairs], tolerance)


def paired_quality(before, after):
    """Preserve every scalar and regression on exactly identical physical regions."""
    assert len(before['regions']) == len(after['regions'])
    result = []
    for original, finished in zip(before['regions'], after['regions']):
        assert original['region'] == finished['region'], 'physical sample domain changed'
        a,b = original['metrics'],finished['metrics']
        assert a.keys() == b.keys() and a['samples'] == b['samples']
        delta = {key:b[key]-a[key] for key in a if key != 'samples'}
        result.append(dict(region=original['region'], before=a, after=b,
                           after_minus_before=delta,
                           increased_metrics=[key for key,value in delta.items() if value > 0]))
    return result


def independent_polyline_target(source_lift, origin, axis, width, floor, depth, knot_offset, knot_depth):
    """Independently authored straight section in physical XY, with normal lifting.

    Invert chart displacement rather than pretending chart XY equals final XY.
    Used only on straight incoming runs away from junction and ending blends.
    """
    assert math.isclose(math.hypot(*axis),1,abs_tol=1e-12)
    assert 0 < floor < floor+knot_offset < width
    def displacement(q):
        radius = abs((q[0]-origin[0])*(-axis[1])+(q[1]-origin[1])*axis[0])
        knot = floor+knot_offset
        if radius <= floor:
            return depth
        if radius <= knot:
            return depth+(knot_depth-depth)*(radius-floor)/(knot-floor)
        return knot_depth*(width-radius)/(width-knot) if radius < width else 0
    def target(x,y):
        q = [x,y]
        for _ in range(64):
            point = source_lift(q,displacement(q))
            residual = [point[0]-x,point[1]-y]
            if max(map(abs,residual)) < 1e-12:
                break
            q = [q[i]-residual[i] for i in range(2)]
        point = source_lift(q,displacement(q))
        assert max(abs(point[0]-x),abs(point[1]-y)) < 1e-9
        return point[2]
    return target


def ending_chart_witnesses(params, ending):
    """Authored finite style falloff and offset elliptic tip samples.

    Samples are evaluated from input path axes and section dimensions, independently
    of generated vertex ordering or output roles.
    """
    nodes, section = params['nodes'], params['section']
    index = ending['node']
    neighbors = []
    for path in params['paths']:
        for a,b in zip(path['nodes'],path['nodes'][1:]):
            if a == index: neighbors.append(b)
            if b == index: neighbors.append(a)
    assert len(neighbors) == 1
    leaf, previous = nodes[index],nodes[neighbors[0]]
    q = leaf['position'][:2]
    delta = [previous['position'][i]-q[i] for i in range(2)]
    length = math.hypot(*delta)
    inward = [value/length for value in delta]
    across = [-inward[1],inward[0]]
    width = leaf.get('width',section['width'])
    floor = leaf.get('floor_width',section['floor_width'])
    depth = leaf.get('depth',section['depth'])
    tip = ending['tip_width']
    tip_floor = floor*tip/width
    samples = []
    stations = []
    intervals = 4 if ending['style'] == 'rounded' and ending['segments'] == 2 else ending['segments']
    for j in range(intervals+1):
        t = j/intervals
        smooth = t*t*(3-2*t) if ending['style'] == 'rounded' else t
        center = [q[i]+inward[i]*ending['length']*t for i in range(2)]
        baseline_fraction = ending['length']*t/length
        baseline_depth = depth+(previous.get('depth',section['depth'])-depth)*baseline_fraction
        amount = baseline_depth+depth*(ending['depth_fraction']-1)*(1-smooth)
        baseline_width = width+(previous.get('width',section['width'])-width)*baseline_fraction
        baseline_floor = floor+(previous.get('floor_width',section['floor_width'])-floor)*baseline_fraction
        samples.append((center,amount))
        stations.append(dict(fraction=t,chart_position=center,depth=amount,
                             half_width=baseline_width+(tip-width)*(1-smooth),
                             floor_half_width=baseline_floor+(tip_floor-floor)*(1-smooth)))
    semiaxis = ending['length']+tip_floor-tip
    tip_samples = []
    tip_depth = depth*ending['depth_fraction']
    bands = [(tip_floor-section['floor_collar'],tip_depth),(tip_floor,tip_depth),(tip,0),
             (tip+section['shoulder_collar'],0)]
    bands += [(tip_floor+k['offset']/(section['width']-section['floor_width'])*(tip-tip_floor),
               tip_depth*k['depth']/section['depth']) for k in section['wall_profile']]
    for band_width,band_depth in bands:
        band_axis = ending['length']+band_width-tip
        for j in range(2*ending['segments']+1):
            if ending['segments'] == 2:
                axial,latitude = [(0,1),(-math.sqrt(7)/4,.75),(-1,0),(-math.sqrt(7)/4,-.75),(0,-1)][j]
            else:
                angle = math.pi/2+math.pi*j/(2*ending['segments'])
                axial,latitude = math.cos(angle),math.sin(angle)
            point = [q[i]+inward[i]*band_axis*axial+across[i]*band_width*latitude for i in range(2)]
            tip_samples.append((point,band_depth))
    return samples,tip_samples,dict(style=ending['style'],length=ending['length'],
        tip_half_width=tip,tip_floor_half_width=tip_floor,depth_fraction=ending['depth_fraction'],
        stations=stations,tip_floor_longitudinal_semiaxis=semiaxis,
        cap_angular_intervals=2*ending['segments'],
        cap_band_dimensions=[dict(half_width=w,depth=d,longitudinal_semiaxis=ending['length']+w-tip) for w,d in bands])


def independent_junction_target(source_lift, junction, radius, width, floor, depth, knot_offset, knot_depth):
    """Local constant-section T with analytically authored quarter-circle blends.

    The two concave sectors have equal chart radius at every section contour.
    Solve the circle equation for its contour half width, then evaluate the
    authored transverse profile and invert source-normal displacement. This target
    is independent of the generated cage, rows, triangulation and subdivision.
    """
    assert radius > 0 and 0 < floor < floor+knot_offset < width
    def amount(q):
        x,y = junction[0]-q[0],abs(q[1]-junction[1])
        if x <= 0:
            h = -x
        elif abs(x-y) >= radius:
            h = min(x,y)
        else:
            h = (x+y+math.sqrt(2*radius*radius-(x-y)**2))/2-radius
        knot = floor+knot_offset
        if h <= floor:
            return depth
        if h <= knot:
            return depth+(knot_depth-depth)*(h-floor)/(knot-floor)
        return knot_depth*(width-h)/(width-knot) if h < width else 0
    def target(x,y):
        q = [x,y]
        for _ in range(64):
            p = source_lift(q,amount(q))
            residual = [p[0]-x,p[1]-y]
            if max(map(abs,residual)) < 1e-12:
                break
            q = [q[i]-residual[i] for i in range(2)]
        p = source_lift(q,amount(q))
        assert max(abs(p[0]-x),abs(p[1]-y)) < 1e-9
        return p[2]
    return target


def glb_matches_mesh(data,mesh):
    """Decode exported local-space triangle positions against represented mesh.

    GLB duplicates corners for shading seams; compare oriented triangle multisets
    after the mesh's declared diagonal and f32 wire values, not vertex counts.
    The export node's coordinate-system rotation does not change buffer positions.
    """
    import collections
    import json
    import struct
    from profile_transition_metrics import triangles
    magic,version,length = struct.unpack_from('<4sII',data)
    assert magic == b'glTF' and version == 2 and length == len(data)
    json_length,json_kind = struct.unpack_from('<II',data,12)
    assert json_kind == 0x4e4f534a
    document = json.loads(data[20:20+json_length])
    offset = 20+json_length
    bin_length,bin_kind = struct.unpack_from('<II',data,offset)
    assert bin_kind == 0x004e4942
    binary = data[offset+8:offset+8+bin_length]
    def accessor(index):
        entry = document['accessors'][index]
        view = document['bufferViews'][entry['bufferView']]
        assert view.get('buffer',0) == 0 and 'sparse' not in entry
        code,size = {5126:('f',4),5125:('I',4),5123:('H',2),5121:('B',1)}[entry['componentType']]
        width = {'SCALAR':1,'VEC3':3}[entry['type']]
        stride = view.get('byteStride',size*width)
        begin = view.get('byteOffset',0)+entry.get('byteOffset',0)
        return [struct.unpack_from('<'+code*width,binary,begin+i*stride) for i in range(entry['count'])]
    actual = []
    positions = []
    primitives = [primitive for exported in document['meshes'] for primitive in exported['primitives']]
    for primitive in primitives:
        assert primitive.get('mode',4) == 4
        points = accessor(primitive['attributes']['POSITION'])
        positions.extend(points)
        indices = [value[0] for value in accessor(primitive['indices'])] if 'indices' in primitive else list(range(len(points)))
        assert len(indices)%3 == 0
        actual += [tuple(points[index] for index in indices[j:j+3]) for j in range(0,len(indices),3)]
    def canonical(triangle):
        return min(triangle,triangle[1:]+triangle[:1],triangle[2:]+triangle[:2])
    expected = [tuple(struct.unpack('<3f',struct.pack('<3f',*point)) for point in triangle) for triangle in triangles(mesh)]
    assert collections.Counter(map(canonical,actual)) == collections.Counter(map(canonical,expected)), 'GLB triangles differ from the mesh saved beside it'
    assert set(positions) == {struct.unpack('<3f',struct.pack('<3f',*point)) for point in mesh['vertices'].values()}
    return dict(primitives=len(primitives),triangles=len(actual),position_records=len(positions),
                unique_positions=len(set(positions)),complete_oriented_triangle_positions_match=True)


def independent_ending_target(source_lift, params, ending):
    """Continuous authored section fade and offset half-ellipse cap target.

    Solve the nested ellipse equation for chart half width on the cap, rather
    than reading or fitting generated vertices. This target is evaluated on a
    frozen baseline authoring recipe and fixed physical sampling regions.
    """
    from authored_path_oracles import station_value
    leaf = params['nodes'][ending['node']]
    path, = [p for p in params['paths'] if ending['node'] in p['nodes']]
    sequence = path['nodes']
    index = sequence.index(ending['node'])
    neighbor = params['nodes'][sequence[1] if index == 0 else sequence[-2]]
    origin = leaf['position'][:2]
    vector = [neighbor['position'][i]-origin[i] for i in range(2)]
    run = math.hypot(*vector)
    axis = [v/run for v in vector]
    section = params['section']
    old = [station_value(leaf,section,k) for k in ('width','floor_width','depth')]
    other = [station_value(neighbor,section,k) for k in ('width','floor_width','depth')]
    tip = [ending['tip_width'],old[1]*ending['tip_width']/old[0],old[2]*ending['depth_fraction']]
    assert len(section['wall_profile']) == 1
    knot = section['wall_profile'][0]
    offset_fraction = knot['offset']/(section['width']-section['floor_width'])
    depth_fraction = knot['depth']/section['depth']
    def profile(h,controls):
        width,floor,depth = controls
        middle = floor+offset_fraction*(width-floor)
        middle_depth = depth_fraction*depth
        if h <= floor:
            return depth
        if h <= middle:
            return depth+(middle_depth-depth)*(h-floor)/(middle-floor)
        return middle_depth*(width-h)/(width-middle) if h < width else 0
    def displacement(q):
        relative = [q[i]-origin[i] for i in range(2)]
        along = sum(relative[i]*axis[i] for i in range(2))
        across = abs(relative[0]*axis[1]-relative[1]*axis[0])
        if along >= 0:
            t = min(1,along/ending['length'])
            fade = t*t*(3-2*t) if ending['style'] == 'rounded' else t
            controls = [old[i]+(other[i]-old[i])*along/run+(tip[i]-old[i])*(1-fade) for i in range(3)]
            return profile(across,controls)
        outward = -along
        extension = ending['length']-tip[0]
        def ellipse(width):
            if width == 0:
                return math.inf if across else outward*outward/(extension*extension)
            return outward*outward/(extension+width)**2+across*across/(width*width)
        if ellipse(tip[0]) >= 1:
            return 0
        lower,upper = 0.,tip[0]
        for _ in range(64):
            middle = (lower+upper)/2
            if ellipse(middle) > 1:
                lower = middle
            else:
                upper = middle
        return profile((lower+upper)/2,tip)
    def target(x,y):
        q = [x,y]
        for _ in range(64):
            p = source_lift(q,displacement(q))
            residual = [p[0]-x,p[1]-y]
            if max(map(abs,residual)) < 1e-12:
                break
            q = [q[i]-residual[i] for i in range(2)]
        p = source_lift(q,displacement(q))
        assert max(abs(p[0]-x),abs(p[1]-y)) < 1e-9
        return p[2]
    return target
