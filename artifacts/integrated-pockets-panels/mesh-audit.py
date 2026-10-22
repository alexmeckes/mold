"""Canonical topology/channel comparison and oriented boundary checks."""
import json
def canonical_mesh(mesh):
    """Ignore allocator/entity IDs, retaining every represented topology/channel value.

    This fixture has distinct represented positions. Require that property rather
    than collapsing coincident vertices and accidentally hiding a connectivity edit.
    Corner order (including hole starts/names and declared quad diagonals) remains
    exact; face/edge map iteration order and fresh entity IDs are immaterial.
    """
    positions = {key: tuple(value) for key, value in mesh['vertices'].items()}
    assert len(set(positions.values())) == len(positions), 'ambiguous coincident fixture vertices'
    ordered = sorted(positions.values())
    indices = {position: i for i, position in enumerate(ordered)}
    vertices = {key: indices[position] for key, position in positions.items()}
    channels = mesh.get('game_attributes', {})
    assert channels.keys() <= {'uv1', 'colors'}, 'unhandled canonical face channel'
    for values in channels.values():
        assert values.keys() <= mesh['faces'].keys(), 'channel refers to absent face'
    faces = []
    for key, face in mesh['faces'].items():
        value = dict(face)
        value['vertices'] = [vertices[str(v)] for v in face['vertices']]
        value['game_attributes'] = {channel: values[key] for channel, values in channels.items()
            if key in values}
        for values in value['game_attributes'].values():
            assert len(values) == len(face['vertices']), 'invalid per-corner channel length'
        faces.append(value)
    edges = []
    for edge in mesh['edges'].values():
        value = dict(edge)
        value['vertices'] = sorted(vertices[str(v)] for v in edge['vertices'])
        edges.append(value)
    stable = lambda value: json.dumps(value, sort_keys=True, separators=(',', ':'))
    return dict(vertices=ordered, faces=sorted(faces, key=stable), edges=sorted(edges, key=stable),
        channel_presence=sorted(channels),
        extra_fields={key: value for key, value in mesh.items()
            if key not in {'vertices', 'faces', 'edges', 'game_attributes', 'next_id'}})


def closed(mesh):
    edges = {}
    for face in mesh['faces'].values():
        starts = [0]+face.get('hole_starts', [])+[len(face['vertices'])]
        for lo, hi in zip(starts, starts[1:]):
            ring = face['vertices'][lo:hi]
            for x, y in zip(ring, ring[1:]+ring[:1]):
                key = tuple(sorted([x, y]))
                edges.setdefault(key, []).append((x, y))
    assert edges and all(len(v)==2 and v[0]==v[1][::-1] for v in edges.values())


def component_faces(mesh,seed):
    edges={}
    for fid,face in mesh['faces'].items():
        starts=[0]+face.get('hole_starts',[])+[len(face['vertices'])]
        for lo,hi in zip(starts,starts[1:]):
            ring=face['vertices'][lo:hi]
            for a,b in zip(ring,ring[1:]+ring[:1]):edges.setdefault(tuple(sorted([a,b])),[]).append(fid)
    adjacent={fid:set() for fid in mesh['faces']}
    for owners in edges.values():
        for fid in owners:adjacent[fid].update(owners)
    found={seed};pending=[seed]
    while pending:
        for neighbor in adjacent[pending.pop()]:
            if neighbor not in found:found.add(neighbor);pending.append(neighbor)
    return found
