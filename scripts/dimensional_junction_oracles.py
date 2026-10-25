"""Independent dimensional junction fixtures and joint finite-quality gates.

Only authored constants define this fixture and its variants. No candidate mesh,
generated IDs, fitted coordinates or kernel planner enters target construction.
"""
import copy
import math

from surface_topology_transition_oracles import compare_frozen


def directional_shell_witness(source, shell, thickness=.0625):
    """Complete represented paired-offset multiset, independent of shell IDs."""
    import struct
    from authored_path_finishing_oracles import incidence
    f32 = lambda value: struct.unpack('f', struct.pack('f', value))[0]
    expected = sorted((p[0], p[1], f32(p[2]+sign*thickness/2))
                      for p in source['vertices'].values() for sign in (-1,1))
    assert sorted(map(tuple, shell['vertices'].values())) == expected
    boundary = sum(len(owners) == 1 for owners in incidence(source).values())
    assert len(shell['faces']) == 2*len(source['faces'])+boundary
    assert all(len(owners) == 2 for owners in incidence(shell).values())
    return dict(paired_vertices=len(source['vertices']), boundary_walls=boundary,
                thickness=thickness, direction=[0,0,1],
                complete_represented_offset_multiset_equal=True,
                exact_transverse_positions=True,
                semantics='paired directional separation, not local normal thickness')


def normal_shell_witness(source, shell, thickness=.0625):
    """Complete centered area-normal offset positions, independent of shell IDs."""
    import struct
    from authored_path_finishing_oracles import incidence
    f32 = lambda value: struct.unpack('f',struct.pack('f',value))[0]
    normals = {vertex:[0.,0.,0.] for vertex in source['vertices']}
    for face_id in sorted(source['faces'],key=int):
        face = source['faces'][face_id]
        ids = list(map(str,face['vertices']))
        splits = [(0,1,3),(1,2,3)] if face.get('quad_diagonal') == 'one_three' else [(0,1,2),(0,2,3)]
        for triangle in splits:
            a,b,c = [source['vertices'][ids[i]] for i in triangle]
            u,v = ([point[k]-a[k] for k in range(3)] for point in (b,c))
            normal = [u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]]
            for i in triangle:
                for k in range(3):
                    normals[ids[i]][k] += normal[k]
    expected = []
    witnesses = []
    for vertex,point in source['vertices'].items():
        normal = normals[vertex]
        length = math.sqrt(sum(x*x for x in normal))
        assert length > 0
        normal = [x/length for x in normal]
        pair = [[f32(point[k]+sign*normal[k]*thickness/2) for k in range(3)] for sign in (-1,1)]
        expected.extend(map(tuple,pair))
        witnesses.append(dict(source_vertex=vertex,area_normal=normal,
                              represented_pair=pair,represented_separation=math.dist(*pair)))
    assert sorted(map(tuple,shell['vertices'].values())) == sorted(expected)
    boundary = sum(len(owners) == 1 for owners in incidence(source).values())
    assert len(shell['faces']) == 2*len(source['faces'])+boundary
    assert all(len(owners) == 2 for owners in incidence(shell).values())
    fields = shell_skin_fields(source,shell,witnesses) if 'game_attributes' in source else None
    return dict(paired_vertices=len(source['vertices']), boundary_walls=boundary,
                thickness=thickness, placement='centered',
                complete_represented_offset_multiset_equal=True,
                maximum_separation_rounding_error=max(abs(w['represented_separation']-thickness) for w in witnesses),
                source_normal_witnesses=witnesses,
                exact_skin_fields=fields,
                semantics='Euclidean paired separation along normalized incident-triangle area sum; not constant incident-plane offset')


def shell_skin_fields(source, shell, normal_witnesses):
    """Match both normal-offset skins by physical correspondence, audit all fields."""
    origins = {tuple(point):(w['source_vertex'],side) for w in normal_witnesses
               for side,point in enumerate(w['represented_pair'])}
    assert len(origins) == 2*len(source['vertices']), 'offset vertex correspondence is not unique'
    face_lookup = {frozenset(map(str,face['vertices'])):(key,face) for key,face in source['faces'].items()}
    skin_faces = 0
    for key,face in shell['faces'].items():
        mapping = [origins[tuple(shell['vertices'][str(v)])] for v in face['vertices']]
        if len({side for _,side in mapping}) != 1:
            continue
        source_key, original = face_lookup[frozenset(vertex for vertex,_ in mapping)]
        order = list(map(str,original['vertices']))
        indices = [order.index(vertex) for vertex,_ in mapping]
        assert face['material'] == original['material'] and face.get('shading','flat') == original.get('shading','flat')
        assert face['corner_uvs'] == [original['corner_uvs'][i] for i in indices]
        for channel in ('uv1','colors'):
            assert shell['game_attributes'][channel][key] == [source['game_attributes'][channel][source_key][i] for i in indices]
        skin_faces += 1
    assert skin_faces == 2*len(source['faces'])
    edge_lookup = {frozenset(map(str,edge['vertices'])):edge for edge in source['edges'].values()}
    skin_edges = 0
    for edge in shell['edges'].values():
        mapping = [origins[tuple(shell['vertices'][str(v)])] for v in edge['vertices']]
        if mapping[0][1] != mapping[1][1]:
            continue
        original = edge_lookup[frozenset(vertex for vertex,_ in mapping)]
        assert edge['seam'] == original['seam'] and edge['crease'] == original['crease']
        skin_edges += 1
    assert skin_edges == 2*len(source['edges'])
    return dict(exact_skin_faces=skin_faces,exact_skin_edges=skin_edges,
                uv0=True,uv1=True,rgba=True,material=True,shading=True,seams=True,creases=True)


def y_incoming_witnesses(source, candidate, sections, curvature=.01):
    """Truthful floor/wall/upper-shoulder witnesses without invented collars.

    sections contain source vertex IDs, authored cross_section_axis, and edge
    indices partitioned into left_shoulder,left_wall,floor,right_wall,right_shoulder.
    Source quadratic background is removed only for physical section measurements;
    exact-position and edge-field checks always use actual represented geometry.
    """
    required = {'left_shoulder','left_wall','floor','right_wall','right_shoulder'}
    assert len(sections) == 3
    edge_map = lambda mesh:{tuple(sorted(map(str,edge['vertices']))):edge for edge in mesh['edges'].values()}
    before_edges, after_edges = edge_map(source), edge_map(candidate)
    report = []
    used = set()
    for section in sections:
        ids = list(map(str, section['vertices']))
        assert len(ids) >= 7 and len(set(ids)) == len(ids) and not used.intersection(ids)
        used.update(ids)
        bands = section['bands']
        assert set(bands) == required and all(bands.values())
        assert sorted(i for indices in bands.values() for i in indices) == list(range(len(ids)-1))
        points = [source['vertices'][v] for v in ids]
        assert all(candidate['vertices'][v] == point for v, point in zip(ids, points))
        for a,b in zip(ids,ids[1:]):
            key = tuple(sorted((a,b)))
            assert key in before_edges and after_edges.get(key) == before_edges[key]
        axis = section['cross_section_axis']
        assert abs(sum(x*x for x in axis)-1) < 1e-6 and abs(axis[2]) < 1e-6
        lateral = [sum(p[k]*axis[k] for k in range(3)) for p in points]
        height = [p[2]-curvature*(p[0]*p[0]+.6*p[1]*p[1]) for p in points]
        tolerance = 2e-5
        assert all(b >= a-tolerance for a,b in zip(lateral,lateral[1:])), 'incoming must have monotonic physical samples'
        for name, indices in bands.items():
            for i in indices:
                dx, dz = lateral[i+1]-lateral[i], height[i+1]-height[i]
                if name == 'floor':
                    assert abs(dz) <= tolerance and dx > tolerance
                elif name.endswith('wall'):
                    assert abs(dx) <= tolerance and abs(dz) > tolerance
                else:
                    assert dx > tolerance and abs(dz) > tolerance
        report.append(dict(name=section['name'], samples=len(ids),
            projected_full_width=lateral[-1]-lateral[0],
            floor_depth=(height[0]+height[-1])/2-min(height),
            band_edges={name:len(indices) for name,indices in bands.items()},
            exact_positions_and_edge_fields=True,
            physical_bands='floor, two walls and two upper shoulders; no separate collars'))
    return report


def blending_row_targets(source_columns, directions, spacing, slope_falloff):
    """Independent physical targets from authored source witness columns.

    Each column lists its boundary point followed by original depth positions.
    This deliberately requires explicit source witnesses instead of discovering
    a convenient chain from the candidate's generated IDs.
    """
    assert 1 <= len(spacing) <= 8 and 0 <= slope_falloff <= 1
    assert 2 <= len(directions) <= 32 and len(source_columns) == len(directions)
    assert all(len(level) == len(directions) for level in spacing)
    assert all(len(column) == len(spacing)+1 for column in source_columns)
    def unit(vector):
        length = math.sqrt(sum(x*x for x in vector))
        assert math.isfinite(length) and length > 0
        return [x/length for x in vector]
    authored = [unit(vector) for vector in directions]
    previous = [list(column[0]) for column in source_columns]
    result = []
    for depth, distances in enumerate(spacing):
        level = []
        for i, distance in enumerate(distances):
            assert math.isfinite(distance) and 0 < distance <= 1e6
            column = source_columns[i]
            continuation = unit([column[depth+1][k]-column[depth][k] for k in range(3)])
            weight = slope_falloff**depth
            direction = unit([weight*authored[i][k]+(1-weight)*continuation[k] for k in range(3)])
            level.append([previous[i][k]+distance*direction[k] for k in range(3)])
        result.append(level)
        previous = level
    return result


def acceptance_manifest():
    """Predeclared physical variants; do not reduce these to representational noise."""
    return dict(version=1, fixture='oblique_y_armor_channel',
        baseline=dict(branch_angles_degrees=[-95., 25., 145.],
                      incoming_vertex_counts=[7, 9, 11], length=5., width=1.6,
                      depth=.35, shoulder_radius=.25, blend_length=2.,
                      source_curvature=.01, incoming_mouth_width=2.,
                      incoming_mouth_depth=.45, incoming_mouth_shoulder_radius=.2),
        variants=[dict(name='baseline', parameter=None, factor=1.),
                  dict(name='width_minus_10_percent', parameter='width', factor=.9),
                  dict(name='width_plus_10_percent', parameter='width', factor=1.1),
                  dict(name='depth_minus_10_percent', parameter='depth', factor=.9),
                  dict(name='depth_plus_10_percent', parameter='depth', factor=1.1),
                  dict(name='radius_minus_10_percent', parameter='shoulder_radius', factor=.9),
                  dict(name='radius_plus_10_percent', parameter='shoulder_radius', factor=1.1),
                  dict(name='blend_minus_10_percent', parameter='blend_length', factor=.9),
                  dict(name='blend_plus_10_percent', parameter='blend_length', factor=1.1),
                  dict(name='branch_minus_10_degrees', parameter='branch_angle', delta=-10.),
                  dict(name='branch_plus_10_degrees', parameter='branch_angle', delta=10.)],
        gates=dict(junction_normal_rms_reduction_fraction=.01,
                   junction_variation_rms_max_ratio=1.,
                   junction_variation_max_max_ratio=1.,
                   junction_height_rms_max_ratio=1., junction_height_max_max_ratio=1.),
        same_panel=dict(required_samples=2890, domains=10, nx=17, ny=17,
                        targets='unchanged original legacy and analytic targets'),
        target_definition='curved sheet minus independent compact cubic channel union')


def variant_parameters(name, manifest=None):
    manifest = acceptance_manifest() if manifest is None else manifest
    variant = next(v for v in manifest['variants'] if v['name'] == name)
    params = copy.deepcopy(manifest['baseline'])
    key = variant['parameter']
    if key == 'branch_angle':
        params['branch_angles_degrees'][1] += variant['delta']
    elif key:
        params[key] *= variant['factor']
    return params


def oblique_y_target(params):
    """Authored compact capsule union over a quadratic armor sheet.

    Width is full channel width. The outer shoulder has cubic easing over
    shoulder_radius; blend_length eases each arm from center into its incoming
    depth. This is an independent height target, not the operation's guide rule.
    """
    assert 0 < params['shoulder_radius'] < params['width']/2
    assert 0 < params['blend_length'] < params['length']
    assert params['depth'] > 0 and len(params['branch_angles_degrees']) == 3
    axes = [(math.cos(math.radians(a)), math.sin(math.radians(a)))
            for a in params['branch_angles_degrees']]
    def ease(t):
        t = max(0., min(1., t))
        return t*t*(3-2*t)
    def target(x, y):
        remaining = 1.
        for ax, ay in axes:
            along = max(0., min(params['length'], x*ax+y*ay))
            distance = math.hypot(x-along*ax, y-along*ay)
            shoulder = ease((params['width']/2-distance)/params['shoulder_radius'])
            # The shared center gets half relief per arm; full incoming depth
            # is reached at the separately authored blend length.
            relief = shoulder*(.5+.5*ease(along/params['blend_length']))
            remaining *= 1-relief
        sheet = params['source_curvature']*(x*x+.6*y*y)
        return sheet-params['depth']*(1-remaining)
    return target


def oblique_y_regions(variant='baseline'):
    params = variant_parameters(variant)
    regions = [dict(name='independent_y_junction', x_min=-.75, x_max=.75,
                    y_min=-.75, y_max=.75, nx=17, ny=17)]
    for i, angle in enumerate(params['branch_angles_degrees']):
        theta = math.radians(angle)
        x, y = 3*math.cos(theta), 3*math.sin(theta)
        regions.append(dict(name=f'independent_y_incoming_{i}', x_min=x-.5,
                            x_max=x+.5, y_min=y-.5, y_max=y+.5, nx=17, ny=17))
    return regions


def frozen_y_target_catalog():
    """Freeze every physical coordinate/height for all eleven authored variants."""
    rows = []
    for variant in acceptance_manifest()['variants']:
        name = variant['name']
        params = variant_parameters(name)
        target = oblique_y_target(params)
        regions = []
        for region in oblique_y_regions(name):
            points = []
            for j in range(region['ny']):
                y = region['y_min']+j*(region['y_max']-region['y_min'])/(region['ny']-1)
                for i in range(region['nx']):
                    x = region['x_min']+i*(region['x_max']-region['x_min'])/(region['nx']-1)
                    points.append([x,y,target(x,y)])
            regions.append(dict(region=region, points=points))
        rows.append(dict(variant=name, authored_parameters=params, regions=regions))
    return dict(version=1, variants=rows, target_definition=acceptance_manifest()['target_definition'])


def measure_oblique_y(mesh, variant='baseline'):
    """Four predeclared physical grids; no fitted alignment or dropped samples.

    Independent Y coverage is additional to, and cannot replace, the original
    panel's ten grids. Incoming windows follow authored branch parameters before
    construction, never measured candidate axes.
    """
    from verify_surface_profile_quality import metrics_with_means
    params = variant_parameters(variant)
    target = oblique_y_target(params)
    regions = oblique_y_regions(variant)
    return dict(variant=variant, authored_parameters=params,
                target_definition=acceptance_manifest()['target_definition'],
                regions=[dict(region=r, metrics=metrics_with_means(mesh, r, target))
                         for r in regions],
                coverage=dict(required=1156, covered=1156, removed_samples=0),
                coordinate_frame='authored physical XY; no candidate alignment',
                target_families=['independent authored Y target']*4)


def joint_quality(before, after, gates=None):
    """Keep every metric and regression, and return failed gates without hiding it."""
    gates = acceptance_manifest()['gates'] if gates is None else gates
    comparisons = compare_frozen(before, after)
    failures = []
    junctions = []
    for row in comparisons:
        if row['region']['name'] != 'shared_branch_junction':
            continue
        a, b = row['before'], row['after']
        checks = {'normal_error_rms_degrees':
                  1-gates['junction_normal_rms_reduction_fraction'],
                  'finite_normal_variation_rms_radians_per_unit':
                  gates['junction_variation_rms_max_ratio'],
                  'finite_normal_variation_max_radians_per_unit':
                  gates['junction_variation_max_max_ratio'],
                  'height_error_rms': gates['junction_height_rms_max_ratio'],
                  'height_error_max': gates['junction_height_max_max_ratio']}
        for metric, ratio in checks.items():
            old, new = a[metric], b[metric]
            assert math.isfinite(old) and math.isfinite(new) and old >= 0 and new >= 0
            if new > old*ratio or (metric == 'normal_error_rms_degrees' and old == 0):
                failures.append(dict(target_index=len(junctions), metric=metric,
                                     before=old, after=new, maximum=old*ratio))
        junctions.append(row)
    assert len(junctions) == 2, 'both unchanged original junction targets are required'
    assert before['coverage'] == dict(required=2890, covered=2890, removed_samples=0)
    assert len(comparisons) == 10
    assert all(r['region']['nx'] == r['region']['ny'] == 17 and
               r['after']['samples'] == 289 for r in comparisons)
    return dict(status='failed' if failures else 'passed', gates=gates,
                failed_gates=failures, all_domain_comparisons=comparisons)
