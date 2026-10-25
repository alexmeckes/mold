"""True full-section disk on the immutable original curved panel.

The three frozen fifteen-vertex mouths are mandatory barriers. Their endpoints
are connected along existing source shoulder topology; no geometry is moved and
no incomplete mouth is relabeled as a section. IDs here are exact-source witness
addresses; emitted program dependencies are count-checked geometric queries.
"""
import heapq
import math

from authored_path_finishing_oracles import incidence
from full_profile_junction_oracles import section_role_coverage


def full_section_disk(source, outputs, witnesses, center_anchor):
    matches = [v for v,p in source['vertices'].items() if math.dist(p,center_anchor) <= 1e-6]
    assert len(matches) == 1, 'source center anchor must resolve uniquely'
    center_id = matches[0]
    sections = []
    barriers = set()
    for witness in witnesses:
        ids = []
        for point in witness['positions']:
            found = [v for v,p in source['vertices'].items() if p == point]
            assert len(found) == 1, 'each original physical mouth coordinate remains exact'
            ids.append(found[0])
        assert len(ids) == 15
        sections.append(ids)
        barriers.update(tuple(sorted((a,b))) for a,b in zip(ids,ids[1:]))
    bands = {name:[str(e['id']) for e in outputs['border.'+name]['entities']
                   if e['kind'] == 'face' and str(e['id']) in source['faces']]
             for name in ('floor','floor_collar','walls','shoulder_collar','shoulder_transition')}
    forbidden = {v for ids in sections for v in ids[1:-1]}
    for name in ('floor','floor_collar','walls'):
        forbidden.update(str(v) for face in bands[name] for v in source['faces'][face]['vertices'])
    # Physical protected central neighborhood keeps connector paths out of the
    # junction floor even where earlier topology edits retired old band roles.
    forbidden.update(v for v,p in source['vertices'].items() if math.dist(p,center_anchor) < 1.)
    forbidden.difference_update(ids[i] for ids in sections for i in (0,-1))
    adjacency = {v:[] for v in source['vertices'] if v not in forbidden}
    for edge in source['edges'].values():
        a,b = map(str,edge['vertices'])
        if a in adjacency and b in adjacency:
            distance = math.dist(source['vertices'][a],source['vertices'][b])
            adjacency[a].append((b,distance))
            adjacency[b].append((a,distance))
    # Physical order around the original junction: left-bottom/lower-outer,
    # lower-inner/upper-inner, upper-outer/left-top. No candidate selects these.
    pairs = [(sections[0][0],sections[2][-1]),(sections[2][0],sections[1][-1]),
             (sections[1][0],sections[0][-1])]
    connectors = []
    for start,end in pairs:
        queue, distance, previous = [(0.,start)], {start:0.}, {}
        while queue:
            current,vertex = heapq.heappop(queue)
            if current != distance[vertex]:
                continue
            if vertex == end:
                break
            for neighbor,cost in adjacency[vertex]:
                proposed = current+cost
                if proposed < distance.get(neighbor,float('inf')):
                    distance[neighbor],previous[neighbor] = proposed,vertex
                    heapq.heappush(queue,(proposed,neighbor))
        assert end in distance, 'source shoulder endpoints cannot connect without crossing physical bands'
        path = [end]
        while path[-1] != start:
            path.append(previous[path[-1]])
        path.reverse()
        connectors.append(dict(vertices=path,physical_length=distance[end]))
        barriers.update(tuple(sorted((a,b))) for a,b in zip(path,path[1:]))
    uses = incidence(source)
    face_adjacency = {face:set() for face in source['faces']}
    for edge,owners in uses.items():
        if edge not in barriers:
            for face,_,_ in owners:
                face_adjacency[face].update(other for other,_,_ in owners if other != face)
    selected, pending = set(), [k for k,f in source['faces'].items() if int(center_id) in f['vertices']]
    while pending:
        face = pending.pop()
        if face not in selected:
            selected.add(face)
            pending.extend(face_adjacency[face]-selected)
    assert 1 <= len(selected) <= 256, ('genuine full-section source exceeds operation face bound',len(selected))
    coverage = section_role_coverage(source,selected,bands)
    local = incidence(dict(source,faces={face:source['faces'][face] for face in selected}))
    next_vertex = {owners[0][1]:owners[0][2] for owners in local.values() if len(owners) == 1}
    boundary = [sections[0][0]]
    assert boundary[0] in next_vertex
    while next_vertex[boundary[-1]] != boundary[0]:
        boundary.append(next_vertex[boundary[-1]])
        assert len(boundary) <= len(next_vertex)
    assert len(boundary) == len(next_vertex)
    incoming = []
    for ids in sections:
        found = []
        for ordered in (ids,list(reversed(ids))):
            if ordered[0] not in boundary:
                continue
            start = boundary.index(ordered[0])
            if [boundary[(start+i)%len(boundary)] for i in range(15)] == ordered:
                found.append(dict(boundary_start=start,boundary_count=15))
        assert len(found) == 1, 'entire physical mouth must be a contiguous boundary span'
        incoming.append(found[0])
    targets = []
    target_hits = []
    union_hits = set()
    for face in sorted(selected,key=int):
        points = [source['vertices'][str(v)] for v in source['faces'][face]['vertices']]
        low,high = ([min(p[i] for p in points) for i in range(3)],
                    [max(p[i] for p in points) for i in range(3)])
        hits = {key for key,f in source['faces'].items() if all(
            all(low[i] <= source['vertices'][str(v)][i] <= high[i] for i in range(3)) for v in f['vertices'])}
        assert hits <= selected, 'source face bounds would select an exterior face'
        union_hits.update(hits)
        targets.append(dict(source=dict(kind='query',query=dict(kind='face_bounds',min=low,max=high,mode='contained')),
                            entity_kind='face',min_count=len(hits),max_count=len(hits)))
        target_hits.append(hits)
    assert union_hits == selected
    # Program set sources allow 2..32 operands per node. Keep every intermediate
    # count checked while grouping the independent source-face queries.
    while len(targets) > 32:
        next_targets,next_hits = [],[]
        for offset in range(0,len(targets),32):
            group = targets[offset:offset+32]
            hits = set().union(*target_hits[offset:offset+32])
            next_targets.append(group[0] if len(group) == 1 else dict(
                source=dict(kind='union',targets=group),entity_kind='face',
                min_count=len(hits),max_count=len(hits)))
            next_hits.append(hits)
        targets,target_hits = next_targets,next_hits
    target = dict(source=dict(kind='union',targets=targets),entity_kind='face',
                  min_count=len(selected),max_count=len(selected))
    return dict(selected_faces=sorted(selected,key=int), boundary_vertices=boundary,
                boundary_anchor=source['vertices'][boundary[0]], incoming=incoming,
                target=target, coverage=coverage, connectors=connectors,
                mouth_boundary_coverage=[15,15,15], protected_center_radius=1.)
