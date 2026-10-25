"""Independent full-section junction acceptance on frozen physical domains.

Reuse the unchanged ten-domain evaluator; no selected output or candidate geometry
may define quality targets or remove samples.
"""
from surface_topology_transition_oracles import (frozen_targets, measure_frozen,
    compare_frozen, exact_retained_fields, measured_boundary_angles)
from authored_path_finishing_oracles import incidence


def exact_outside_patch(before, after, removed_faces):
    """Every unselected indexed face and its geometry/fields remains exact."""
    removed = set(map(str, removed_faces))
    assert removed and removed <= before['faces'].keys()
    retained = set(before['faces']) - removed
    assert retained, 'junction replacement must retain exterior witnesses'
    report = exact_retained_fields(before, after, retained)
    report['selected_source_faces'] = len(removed)
    return report


def section_role_coverage(source, patch_faces, section_roles):
    """Require actual floor, walls and both collars in the selected replacement."""
    patch = set(map(str, patch_faces))
    required = ('floor', 'floor_collar', 'walls', 'shoulder_collar', 'shoulder_transition')
    counts = {role:len(patch & set(map(str,section_roles[role]))) for role in required}
    assert all(counts.values()), ('replacement does not span the full profile',counts)
    uses = incidence(dict(source,faces={key:source['faces'][key] for key in patch}))
    vertices = {v for face in patch for v in map(str,source['faces'][face]['vertices'])}
    assert all(len(owners) in (1,2) for owners in uses.values()), 'nonmanifold patch edge'
    adjacency={key:set() for key in patch}
    for owners in uses.values():
        for key,_,_ in owners:
            adjacency[key].update(other for other,_,_ in owners if other!=key)
    seen=set();pending=[next(iter(patch))]
    while pending:
        key=pending.pop()
        if key not in seen:seen.add(key);pending.extend(adjacency[key]-seen)
    assert seen==patch, 'disconnected profile patch'
    assert len(vertices)-len(uses)+len(patch)==1, 'selected profile must be a disk'
    boundary = [edge for edge,owners in uses.items() if len(owners)==1]
    neighbors={}
    for a,b in boundary:neighbors.setdefault(a,set()).add(b);neighbors.setdefault(b,set()).add(a)
    assert neighbors and all(len(v)==2 for v in neighbors.values()), 'boundary is not a cycle'
    reached=set();pending=[next(iter(neighbors))]
    while pending:
        key=pending.pop()
        if key not in reached:reached.add(key);pending.extend(neighbors[key]-reached)
    assert reached==set(neighbors), 'multiple boundary cycles'
    return dict(source_faces=len(patch),boundary_edges=len(boundary),section_faces=counts)


def junction_improvement(before, after):
    """Report every frozen-domain delta and require a measurable junction win.

    Both represented-target and independent analytic junction normal RMS must
    improve by at least the predeclared one percent; an unrelated interior improvement cannot pass.
    """
    comparisons = compare_frozen(before,after)
    # The analytic evaluator intentionally reuses the original junction domain name.
    junctions = [(a,b) for a,b in zip(before['regions'],after['regions'])
                 if a['region']['name']=='shared_branch_junction']
    assert len(junctions)==2, 'both original junction targets must remain present'
    improvements=[]
    for a,b in junctions:
        old=a['metrics']['normal_error_rms_degrees']
        new=b['metrics']['normal_error_rms_degrees']
        delta=old-new
        assert old>0 and delta>=old*.01, ('no measurable junction improvement',old,new)
        improvements.append(dict(before=old,after=new,reduction_degrees=delta,reduction_percent=100*delta/old))
    return dict(status='passed',junction_normal_rms=improvements,
                all_domain_comparisons=comparisons)


def incoming_section_witnesses(source, candidate, sections):
    """Audit three authored ordered full-band edge chains, without inferred roles."""
    assert len(sections)==3 and len({s['name'] for s in sections})==3
    chain_sets=[set(map(str,s['vertices'])) for s in sections]
    assert all(not a & b for i,a in enumerate(chain_sets) for b in chain_sets[i+1:]), 'incoming sections must be distinct and disjoint'
    source_edges={tuple(sorted(map(str,e['vertices']))):e for e in source['edges'].values()}
    candidate_edges={tuple(sorted(map(str,e['vertices']))):e for e in candidate['edges'].values()}
    required={'floor','floor_collar','walls','shoulder_collar','shoulder_transition'}
    reports=[]
    for section in sections:
        ids=list(map(str,section['vertices']))
        assert len(ids)>=6 and len(ids)==len(set(ids)), 'section must be an open simple chain'
        bands=section['bands']
        assert set(bands)==required and all(bands.values()), 'section omits a physical band'
        indices=[i for group in bands.values() for i in group]
        assert sorted(indices)==list(range(len(ids)-1)), 'bands must partition every section edge'
        points=[source['vertices'][v] for v in ids]
        for v,point in zip(ids,points):
            assert candidate['vertices'][v]==point, 'incoming section position changed'
        for a,b in zip(ids,ids[1:]):
            pair=tuple(sorted((a,b)))
            assert pair in source_edges and candidate_edges.get(pair)==source_edges[pair], 'incoming section edge changed'
        import math
        length=sum(math.dist(a,b) for a,b in zip(points,points[1:]))
        frame=section.get('frame')
        projected={}
        if frame:
            axis=frame['cross_section_axis'];normal=frame['depth_axis']
            assert abs(sum(v*v for v in axis)-1)<1e-6 and abs(sum(v*v for v in normal)-1)<1e-6
            assert abs(sum(a*b for a,b in zip(axis,normal)))<1e-3
            a,b=section['width_vertices'];floor=section['floor_vertex']
            base=[(points[a][i]+points[b][i])/2 for i in range(3)]
            projected=dict(full_profile_width=sum((points[-1][i]-points[0][i])*axis[i] for i in range(3)),
                wall_to_wall_width=sum((points[b][i]-points[a][i])*axis[i] for i in range(3)),
                floor_depth=sum((points[floor][i]-base[i])*normal[i] for i in range(3)),
                frame='frozen source cross-section and depth axes',cross_section_axis=axis,depth_axis=normal)
        reports.append(dict(name=section['name'],positions=points,ordered_edges=len(ids)-1,
            band_edges={k:len(v) for k,v in bands.items()},
            band_physical_lengths={k:sum(math.dist(points[i],points[i+1]) for i in indices) for k,indices in bands.items()},
            physical_chain_length=length,
            axis_extents=[max(p[k] for p in points)-min(p[k] for p in points) for k in range(3)],
            projected_dimensions=projected,exact_positions_and_edge_fields=True))
    return reports


def final_surface_lock(mesh, target, tolerance):
    """Final explicit physical XY correspondence after source face retirement."""
    from profile_transition_metrics import height_at, triangles
    height=height_at(triangles(mesh),target[0],target[1])
    error=abs(height-target[2])
    assert error<=tolerance, ('final represented physical lock exceeded',error,tolerance)
    return dict(target=target,final_point=[target[0],target[1],height],error=error,tolerance=tolerance,
        correspondence='frozen physical XY point on complete finite subdivision represented triangles',
        source_face_retired=True,analytic_limit_surface=False)
