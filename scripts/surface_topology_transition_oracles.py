"""Published-mesh oracles with frozen authored-path quality domains.

No kernel planner or generated entity IDs define geometric success. Targets are
constructed exclusively from the immutable legacy and finished baseline recipes.
"""
from collections import Counter

from authored_path_oracles import source_sampler
from authored_path_finishing_oracles import (independent_polyline_target,
    independent_junction_target, independent_ending_target, incidence, paired_quality)
from verify_authored_surface_paths import quality_regions, resolved_params, source_bounds
from verify_surface_profile_quality import metrics_with_means
from profile_transition_metrics import height_at, triangles


def frozen_targets(legacy_program, finished_program, legacy_cage, source):
    """The original five legacy plus five analytic grids; all exactly 17x17."""
    legacy_triangles = triangles(legacy_cage)
    legacy_target = lambda x,y: height_at(legacy_triangles,x,y)
    targets = [(region,legacy_target) for region in quality_regions(legacy_program)]
    params = resolved_params(finished_program,'border')
    section = params['base']['section']
    lift = source_sampler(source,source_bounds(finished_program,'border'))
    targets += [(dict(name='independent_incoming_profile',x_min=-.5,x_max=.5,
        y_min=-5.5,y_max=-3.5,nx=17,ny=17), independent_polyline_target(lift,
        [0,-4.5],[1,0],section['width'],section['floor_width'],section['depth'],
        section['wall_profile'][0]['offset'],section['wall_profile'][0]['depth'])),
        (dict(name='independent_zero_depth_interior',x_min=-.5,x_max=.5,
        y_min=-1,y_max=1,nx=17,ny=17), lambda x,y:lift([x,y],0)[2]),
        (next(region for region in quality_regions(legacy_program)
              if region['name']=='shared_branch_junction'), independent_junction_target(lift,
        [-3.5,0],params['junction']['radius'],section['width'],section['floor_width'],
        section['depth'],section['wall_profile'][0]['offset'],section['wall_profile'][0]['depth']))]
    endings = resolved_params(finished_program,'cage')
    ending_lift = source_sampler(source,source_bounds(finished_program,'cage'))
    for ending in endings['endings']:
        node = endings['base']['nodes'][ending['node']]
        previous = endings['base']['nodes'][1-ending['node']]
        sign = 1 if previous['position'][0] > node['position'][0] else -1
        pad = ending['tip_width']+endings['base']['section']['shoulder_collar']
        low = node['position'][0]-sign*(ending['length']+.1875)
        high = node['position'][0]+sign*ending['length']*.875
        targets.append((dict(name='independent_'+ending['style']+'_ending',
            x_min=min(low,high),x_max=max(low,high),y_min=node['position'][1]-pad,
            y_max=node['position'][1]+pad,nx=17,ny=17),
            independent_ending_target(ending_lift,endings['base'],ending)))
    assert len(targets)==10 and all(r['nx']==r['ny']==17 for r,_ in targets)
    return targets


def measure_frozen(mesh, targets):
    """Full coverage is mandatory; evaluator raises on missing/layered samples."""
    assert len(targets)==10 and all(region['nx']==region['ny']==17 for region,_ in targets)
    rows = [dict(region=region,metrics=metrics_with_means(mesh,region,target))
            for region,target in targets]
    assert all(row['metrics']['samples']==289 for row in rows)
    return dict(regions=rows,coverage=dict(required=2890,covered=2890,
        removed_samples=0),coordinate_frame='original physical XY; no alignment',
        target_families=['legacy represented cage']*5+['independent authored analytic target']*5)


def pole_distribution(mesh, face_ids):
    """Count true edge valences, distinguish fixed boundary from interior poles."""
    selected = set(map(str,face_ids))
    assert selected and selected <= mesh['faces'].keys()
    local = dict(mesh,faces={key:mesh['faces'][key] for key in selected})
    uses = incidence(local)
    boundary = {v for pair,owners in uses.items() if len(owners)==1 for v in pair}
    vertices = {str(v) for face in local['faces'].values() for v in face['vertices']}
    degrees = Counter(v for edge in mesh['edges'].values() for v in map(str,edge['vertices']))
    interior = vertices-boundary
    histogram = Counter(degrees[v] for v in interior)
    return dict(faces=len(selected),boundary_vertices=len(boundary),interior_vertices=len(interior),
        interior_valence_histogram={str(k):v for k,v in sorted(histogram.items())},
        maximum_interior_valence=max((degrees[v] for v in interior),default=0),
        extraordinary_interior_vertices=sum(degrees[v]!=4 for v in interior))


def compare_frozen(before, after):
    assert before['coverage']==after['coverage']
    assert before.get('target_families')==after.get('target_families')
    return paired_quality(before,after)


def exact_retained_fields(before, after, face_ids, preserve_ids=True):
    """Physical profile witnesses retain complete indexed geometry and fields."""
    selected=set(map(str,face_ids))
    assert selected
    vertices=set()
    pairs=set()
    geometry_faces={tuple(tuple(after['vertices'][str(v)]) for v in face['vertices']):(key,face) for key,face in after['faces'].items()}
    geometry_edges={tuple(sorted(tuple(after['vertices'][str(v)]) for v in edge['vertices'])):edge for edge in after['edges'].values()}
    for key in selected:
        face=before['faces'][key]
        if preserve_ids:
            actual_key,actual_face=key,after['faces'][key]
            assert actual_face==face,(key,'physical profile face changed')
        else:
            actual_key,actual_face=geometry_faces[tuple(tuple(before['vertices'][str(v)]) for v in face['vertices'])]
            assert {k:v for k,v in actual_face.items() if k!='vertices'}=={k:v for k,v in face.items() if k!='vertices'}
        ids=list(map(str,face['vertices']))
        vertices.update(ids)
        pairs.update(tuple(sorted((a,b))) for a,b in zip(ids,ids[1:]+ids[:1]))
        for channel in ('uv1','colors'):
            original=before.get('game_attributes',{}).get(channel,{})
            actual=after.get('game_attributes',{}).get(channel,{})
            assert original.get(key)==actual.get(actual_key),(key,channel)
    positions=set(map(tuple,after['vertices'].values()))
    for key in vertices:
        assert (before['vertices'][key]==after['vertices'][key] if preserve_ids else tuple(before['vertices'][key]) in positions),(key,'physical profile vertex changed')
    count=0
    for key,edge in before['edges'].items():
        if tuple(sorted(map(str,edge['vertices']))) in pairs:
            if preserve_ids:assert after['edges'][key]==edge,(key,'physical profile edge field changed')
            else:
                actual=geometry_edges[tuple(sorted(tuple(before['vertices'][str(v)]) for v in edge['vertices']))]
                assert {k:v for k,v in actual.items() if k!='vertices'}=={k:v for k,v in edge.items() if k!='vertices'}
            count+=1
    return dict(exact_faces=len(selected),exact_vertices=len(vertices),exact_edges=count,
        uv0=True,optional_uv1_and_colors=True,material_and_shading=True,same_revision_ids_checked=preserve_ids)


def measured_boundary_angles(mesh, patch_faces, maximum, sheet_source=None):
    """Geometric normals of the actual represented triangles owning each seam."""
    import math
    selected=set(map(str,patch_faces))
    uses=incidence(mesh)
    def normal(owner_mesh,face,pair):
        ids=list(map(str,face['vertices']))
        splits=[(0,1,3),(1,2,3)] if face.get('quad_diagonal')=='one_three' else [(0,1,2),(0,2,3)]
        tri=next(t for t in splits if set(pair)<={ids[i] for i in t})
        a,b,c=[owner_mesh['vertices'][ids[i]] for i in tri]
        u,v=([p[k]-a[k] for k in range(3)] for p in (b,c))
        n=[u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]]
        length=math.sqrt(sum(x*x for x in n));assert length>0
        return [x/length for x in n]
    angles=[]
    sheet_count=0
    matched_count=0
    original_uses=incidence(sheet_source) if sheet_source else {}
    for pair,owners in uses.items():
        if sum(key in selected for key,_,_ in owners)!=1:continue
        if len(owners)==2:
            a,b=[normal(mesh,mesh['faces'][key],pair) for key,_,_ in owners]
            matched_count+=1
        else:
            assert sheet_source and len(owners)==1,(pair,'tangent boundary lacks exterior owner')
            original=original_uses[pair]
            assert len(original)==1,'free edge was not an original sheet boundary'
            a=normal(mesh,mesh['faces'][owners[0][0]],pair)
            b=normal(sheet_source,sheet_source['faces'][original[0][0]],pair)
            sheet_count+=1
        cross=[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
        angles.append(math.atan2(math.sqrt(sum(x*x for x in cross)),sum(x*y for x,y in zip(a,b))))
    assert angles and max(angles)<=maximum+1e-7,(max(angles),maximum)
    return dict(boundary_edges=len(angles),matched_boundary_edges=matched_count,
        sheet_boundary_edges=sheet_count,maximum_angle_radians=max(angles),
        mean_angle_radians=sum(angles)/len(angles),authored_bound_radians=maximum,
        geometry='shared seams: actual adjacent triangles; free edges: original source-owner triangle slope; no shading normals')


def shoulder_spacing_witnesses(mesh, roles, params):
    """Independently rebuild physical rail interpolation and nearest-source lift."""
    import math
    import struct
    from authored_path_oracles import match_positions
    from verify_subdivision_surface_control import closest
    generated=set(map(str,roles['shoulder_transition.shoulders']))
    uses=incidence(mesh)
    def ordered(edge_ids,anchor):
        pairs={tuple(sorted(map(str,mesh['edges'][str(key)]['vertices']))) for key in edge_ids}
        nxt={}
        for pair in pairs:
            owners=[entry for entry in uses[pair] if entry[0] not in generated]
            if owners:
                assert len(owners)==1
                _,a,b=owners[0]
            else:
                # Actual sheet perimeter: the virtual exterior traversal is
                # opposite its sole represented generated-face owner.
                assert len(uses[pair])==1
                _,b,a=uses[pair][0]
            nxt[a]=b
        start=min(nxt,key=lambda v:math.dist(mesh['vertices'][v],anchor))
        assert math.dist(mesh['vertices'][start],anchor)<=params['anchor_tolerance']
        row=[start]
        while nxt[row[-1]]!=start:
            row.append(nxt[row[-1]])
            assert len(row)<=len(pairs)
        assert len(row)==len(pairs)
        return row
    a=ordered(roles['shoulder_transition.edges.first'],params['first_anchor'])
    b=ordered(roles['shoulder_transition.edges.second'],params['second_anchor'])
    b=[b[0],*reversed(b[1:])]
    coarse_first=len(a)<=len(b)
    coarse,fine=(a,b) if coarse_first else (b,a)
    starts=set(params['transition_starts']);mapping=[];i=0
    while i<len(coarse):
        if i in starts:mapping.extend([(i,0),(i,.5),(i+1,0),(i+1,.5)]);i+=2
        else:mapping.append((i,0));i+=1
    assert len(mapping)==len(fine)
    reference=params.get('reference')
    ref_tris=triangles(dict(reference['mesh'],faces={str(k):reference['mesh']['faces'][str(k)] for k in reference['faces']})) if reference else []
    f32=lambda x:struct.unpack('f',struct.pack('f',x))[0]
    reports=[]
    for index,t in enumerate(params['spacing']):
        fine_row=len(a)==len(b) or (index>=params['transition_row'] if coarse_first else index<params['transition_row'])
        entries=mapping if fine_row else [(i,0) for i in range(len(coarse))]
        expected=[]
        pole_expected=[]
        for i,u in entries:
            j=mapping.index((i,u));p,q,f=[mesh['vertices'][key] for key in (coarse[i],coarse[(i+1)%len(coarse)],fine[j])]
            effective=t
            bias=params.get('pole_bias')
            fine_pole=(u==0 and i-1 in starts)
            fine_transition_row=(index==params['transition_row'] if coarse_first else index==params['transition_row']-1)
            if bias and fine_pole and fine_row and fine_transition_row:
                neighbor=(params['spacing'][index+1] if index+1<len(params['spacing']) else 1.) if coarse_first else (params['spacing'][index-1] if index else 0.)
                effective=t+bias*(neighbor-t)
            weight=effective if coarse_first else 1-effective
            point=[(p[k]+u*(q[k]-p[k]))*(1-weight)+f[k]*weight for k in range(3)]
            if reference:
                represented=list(map(f32,point));points=[closest(represented,tri) for tri in ref_tris]
                point=min(points,key=lambda q:math.dist(q,represented))
            expected.append(point)
            if u==0 and i-1 in starts:pole_expected.append(point)
        actual=[mesh['vertices'][str(v)] for v in roles[f'shoulder_transition.vertices.row_{index+1}']]
        row_report=dict(row=index+1,spacing=t,points=match_positions(actual,expected,tolerance=4e-6))
        fine_transition=(index==params['transition_row'] if coarse_first else index==params['transition_row']-1)
        coarse_transition=(index==params['transition_row']-1 if coarse_first else index==params['transition_row'])
        if len(a)!=len(b) and (fine_transition or coarse_transition):
            role='shoulder_transition.vertices.poles_3' if fine_transition else 'shoulder_transition.vertices.poles_5'
            row_report['authored_transition_poles']=match_positions([mesh['vertices'][str(v)] for v in roles[role]],pole_expected,tolerance=4e-6)
        reports.append(row_report)
    return dict(rows=reports,physical_correspondence=True,reference_projection=bool(reference))


def combined_source_preservation(source, mesh, finished_program):
    """Both authored source regions cover the entire original panel.

    There are no unselected original faces to retain. Exact original perimeter
    checks still apply; physical profiles have a separate complete field audit.
    """
    from verify_authored_path_finishing import outside_preservation
    report=outside_preservation(source,mesh,finished_program,('border','cage'),
        preserve_ids=True,require_retained=False)
    assert report['exact_outside_faces']==0,'combined fixture must cover every original source face'
    report['fully_covered_source_faces']=len(source['faces'])
    return report


def exact_reference_submesh(source, face_ids):
    """Referentially complete submesh with original IDs, diagonals and fields."""
    import copy
    selected=set(map(str,face_ids))
    assert selected and selected<=source['faces'].keys()
    vertices={str(v) for key in selected for v in source['faces'][key]['vertices']}
    pairs={tuple(sorted(map(str,pair))) for key in selected
        for vs in [source['faces'][key]['vertices']] for pair in zip(vs,vs[1:]+vs[:1])}
    result=copy.deepcopy(source)
    result['faces']={k:v for k,v in result['faces'].items() if k in selected}
    result['vertices']={k:v for k,v in result['vertices'].items() if k in vertices}
    result['edges']={k:v for k,v in result['edges'].items()
        if tuple(sorted(map(str,v['vertices']))) in pairs}
    assert {tuple(sorted(map(str,e['vertices']))) for e in result['edges'].values()}==pairs
    for field,rows in result.get('game_attributes',{}).items():
        assert field in ('colors','uv1'),f'unhandled indexed source field {field}'
        result['game_attributes'][field]={k:v for k,v in rows.items() if k in selected}
    return result


def bounded_source_references(source):
    """Exact original subsets, covering each patch plus its projection reach."""
    lower=[];upper=[];junction=[]
    for key,face in source['faces'].items():
        ps=[source['vertices'][str(v)] for v in face['vertices']]
        if max(p[1] for p in ps)<=8:lower.append(key)
        if min(p[1] for p in ps)>=8:upper.append(key)
        # Tangent patch lies in [-8,-3.5] x [-1,7]. Preserve every original
        # triangle that could be reached within its unchanged .25 distance cap.
        if max(p[0] for p in ps)>=-8.25 and min(p[0] for p in ps)<=-3.25 and max(p[1] for p in ps)>=-1.25 and min(p[1] for p in ps)<=7.25:
            junction.append(key)
    assert len(lower)==256 and len(upper)==128 and set(lower)|set(upper)==source['faces'].keys()
    return {kind:dict(mesh=exact_reference_submesh(source,ids),faces=list(map(int,ids)),max_distance=.25)
        for kind,ids in [('generated_pole_patch',lower),('controlled_shoulder_transition',upper),('tangent_junction_patch',junction)]}
