"""Independent finite geometry witnesses for authored surface-path acceptance."""
import math

from verify_surface_profiles import sample_source_uv, source_samples


def cross2(a, b):
    return a[0]*b[1]-a[1]*b[0]


def station_value(node, section, key):
    value = node.get(key)
    return section[key] if value is None else value


def inspect_quad_mesh(mesh, closed):
    """Oriented manifold incidence and positive volume without asset-size bounds."""
    vertices, edges, faces = (mesh[key] for key in ('vertices','edges','faces'))
    graph = {key:set() for key in vertices}
    incidence, volume = {}, 0.
    assert vertices and edges and faces
    assert all(len(point) == 3 and all(math.isfinite(value) for value in point) for point in vertices.values())
    for face in faces.values():
        ids = list(map(str,face['vertices']))
        assert len(ids) == len(set(ids)) == 4 and not face.get('hole_starts')
        for a,b in zip(ids,ids[1:]+ids[:1]):
            incidence.setdefault(tuple(sorted((a,b))),[]).append((a,b))
            graph[a].add(b)
            graph[b].add(a)
        indices = [(0,1,3),(1,2,3)] if face.get('quad_diagonal') == 'one_three' else [(0,1,2),(0,2,3)]
        for triangle in indices:
            a,b,c = [vertices[ids[i]] for i in triangle]
            u,v = ([point[i]-a[i] for i in range(3)] for point in (b,c))
            normal = [u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]]
            assert math.sqrt(sum(value*value for value in normal)) > 1e-10
            volume += sum(a[i]*normal[i] for i in range(3))/6
    assert len(incidence) == len(edges)
    assert {tuple(sorted(map(str,edge['vertices']))) for edge in edges.values()} == set(incidence)
    assert all(len(uses) in (1,2) for uses in incidence.values())
    assert all(uses[0] == uses[1][::-1] for uses in incidence.values() if len(uses) == 2)
    boundary = [pair for pair,uses in incidence.items() if len(uses) == 1]
    assert (not boundary) == closed
    boundary_degrees = {}
    for pair in boundary:
        for vertex in pair:
            boundary_degrees[vertex] = boundary_degrees.get(vertex,0)+1
    assert all(degree == 2 for degree in boundary_degrees.values())
    seen, pending = set(), [next(iter(vertices))]
    while pending:
        vertex = pending.pop()
        if vertex not in seen:
            seen.add(vertex)
            pending.extend(graph[vertex]-seen)
    assert len(seen) == len(vertices)
    euler = len(vertices)-len(edges)+len(faces)
    assert euler == (2 if closed else 1)
    assert not closed or volume > 0
    return dict(vertices=len(vertices),edges=len(edges),faces=len(faces),components=1,
                boundary_edges=len(boundary),euler=euler,signed_volume=volume if closed else None,
                all_faces_are_quads=True)


def signed_turns(points):
    return [cross2([b[i]-a[i] for i in range(2)], [c[i]-b[i] for i in range(2)])
            for a, b, c in zip(points[-1:]+points[:-1], points, points[1:]+points[:1])]


def fillet_samples(previous, corner, following, radius, segments):
    """Tangent circle construction, independently of the kernel path planner."""
    vectors = [[p[i]-corner[i] for i in range(2)] for p in (previous, following)]
    lengths = [math.hypot(*v) for v in vectors]
    a, b = [[x/length for x in v] for v, length in zip(vectors, lengths)]
    angle = math.acos(max(-1, min(1, sum(x*y for x, y in zip(a, b)))))
    assert 0 < angle < math.pi and radius > 0 and segments >= 2
    tangent = radius/math.tan(angle/2)
    assert tangent < min(lengths)
    bisector = [a[i]+b[i] for i in range(2)]
    scale = radius/math.sin(angle/2)/math.hypot(*bisector)
    center = [corner[i]+scale*bisector[i] for i in range(2)]
    endpoints = [[corner[i]+tangent*v[i] for i in range(2)] for v in (a, b)]
    first, last = [[p[i]-center[i] for i in range(2)] for p in endpoints]
    start = math.atan2(first[1], first[0])
    sweep = math.atan2(cross2(first, last), sum(x*y for x, y in zip(first, last)))
    samples = [[center[0]+radius*math.cos(start+sweep*j/segments),
                center[1]+radius*math.sin(start+sweep*j/segments)] for j in range(segments+1)]
    return dict(center=center, radius=radius, sweep_radians=sweep, samples=samples)


def segment_distance(point, a, b):
    delta = [b[i]-a[i] for i in range(2)]
    denominator = sum(x*x for x in delta)
    t = max(0, min(1, sum((point[i]-a[i])*delta[i] for i in range(2))/denominator))
    return math.hypot(*(point[i]-a[i]-t*delta[i] for i in range(2)))


def authored_off_source_edges(source, points):
    distances = [min(segment_distance(point, *(source['vertices'][str(v)][:2] for v in edge['vertices']))
                     for edge in source['edges'].values()) for point in points]
    assert max(distances) > .1, distances
    return dict(authored_node_distances_to_initial_edges=distances,
                maximum_distance=max(distances), minimum_positive_witness=.1)


def source_sampler(source, bounds):
    triangles, normals = source_samples(source, lambda p: all(bounds[0][i]-1e-6 <= p[i] <= bounds[1][i]+1e-6 for i in range(2)))
    chart = [(ids, points, [p[:2] for p in points]) for ids, points, _ in triangles]
    def lifted(point, depth):
        base, normal = sample_source_uv(chart, normals, point)
        return [base[i]+depth*normal[i] for i in range(3)]
    return lifted


def match_positions(actual, expected, tolerance=4e-6, exact=False):
    assert actual and expected
    if exact:
        assert len(actual) == len(expected), (len(actual), len(expected))
    remaining, errors = list(actual), []
    for q in expected:
        error, index = min((max(abs(x-y) for x, y in zip(p, q)), i) for i, p in enumerate(remaining))
        errors.append(error)
        if exact:
            remaining.pop(index)
    assert max(errors) <= tolerance, max(errors)
    return dict(witnesses=len(expected), maximum_coordinate_error=max(errors), tolerance=tolerance)


def junction_incidence(mesh, junction, centerline_edges):
    """A single indexed junction must participate in three distinct floor arms."""
    point = mesh['vertices'][junction]
    coincident = [key for key, p in mesh['vertices'].items() if math.dist(point, p) < 1e-7]
    assert coincident == [junction], coincident
    faces = [key for key, face in mesh['faces'].items() if int(junction) in face['vertices']]
    edges = [key for key, edge in mesh['edges'].items() if int(junction) in edge['vertices']]
    assert len(faces) >= 3 and len(edges) >= 3
    for edge in edges:
        pair = set(mesh['edges'][edge]['vertices'])
        assert sum(pair <= set(face['vertices']) for face in mesh['faces'].values()) == 2
    graph = {}
    for key in centerline_edges:
        a, b = map(str, mesh['edges'][key]['vertices'])
        graph.setdefault(a, set()).add(b)
        graph.setdefault(b, set()).add(a)
    assert len(graph[junction]) == 3
    leaves = [key for key, adjacent in graph.items() if len(adjacent) == 1]
    assert len(leaves) == 1 and all(len(adjacent) == (3 if key == junction else 1 if key in leaves else 2)
                                  for key, adjacent in graph.items())
    seen, pending = set(), [junction]
    while pending:
        key = pending.pop()
        if key not in seen:
            seen.add(key)
            pending.extend(graph[key]-seen)
    assert seen == set(graph) and len(centerline_edges)-len(graph)+1 == 1
    rays = []
    for neighbor in graph[junction]:
        delta = [mesh['vertices'][neighbor][i]-point[i] for i in range(2)]
        length = math.hypot(*delta)
        rays.append([value/length for value in delta])
    match_positions(rays, [[-1, 0], [0, -1], [0, 1]], tolerance=.03, exact=True)
    return dict(shared_vertex=junction, coincident_vertex_count=1,
                incident_faces=len(faces), incident_edges=len(edges), all_incident_edges_two_sided=True,
                connected_centerline_cycle_rank=1, centerline_leaves=1, centerline_degree=3,
                projected_arm_directions=rays)


def expanded_graph_witness(mesh, params, selected, edges, lift):
    """Match the full authored graph, including each split longitudinal edge."""
    expected, keys_by_node, connections = {}, {}, set()
    nodes = params['nodes']
    for path in params['paths']:
        sequence, expanded = path['nodes'], []
        for j,index in enumerate(sequence):
            node = nodes[index]
            if index not in keys_by_node:
                points = (fillet_samples(nodes[sequence[j-1]]['position'], node['position'],
                                         nodes[sequence[(j+1)%len(sequence)]]['position'],
                                         node['radius'], params['turn_segments'])['samples']
                          if node['radius'] else [node['position'][:2]])
                keys_by_node[index] = [(index,k) for k in range(len(points))]
                expected.update({(index,k):(point,station_value(node,params['section'],'depth'))
                                 for k,point in enumerate(points)})
            expanded.extend(keys_by_node[index])
        adjacent = zip(expanded, expanded[1:]+expanded[:1]) if path['closed'] else zip(expanded,expanded[1:])
        connections.update(tuple(sorted(pair)) for pair in adjacent)
    remaining, sample_ids = set(selected), {}
    assert len(remaining) == len(expected)
    for key,(point,depth) in expected.items():
        target = lift(point,depth)
        error,found = min((max(abs(a-b) for a,b in zip(target,mesh['vertices'][candidate])),candidate) for candidate in remaining)
        assert error < 4e-6
        sample_ids[key] = found
        remaining.remove(found)
    graph = {}
    for key in edges:
        a,b = map(str,mesh['edges'][key]['vertices'])
        graph.setdefault(a,set()).add(b)
        graph.setdefault(b,set()).add(a)
    assert len(edges) == 2*len(connections) and len(graph) == len(expected)+len(connections)
    assert set(selected) <= set(graph)
    used_mids = set()
    for a,b in connections:
        mids = graph[sample_ids[a]]&graph[sample_ids[b]]
        assert len(mids) == 1
        midpoint, = mids
        assert midpoint not in used_mids and len(graph[midpoint]) == 2
        used_mids.add(midpoint)
        pa,da = expected[a]
        pb,db = expected[b]
        match_positions([mesh['vertices'][midpoint]], [lift([(pa[i]+pb[i])/2 for i in range(2)],(da+db)/2)],exact=True)
    return dict(expanded_stations=len(expected), authored_connections=len(connections),
                split_centerline_edges=len(edges), exact_authored_connectivity=True,
                independently_lifted_midpoints=len(used_mids))
