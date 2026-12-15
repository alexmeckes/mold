#!/usr/bin/env python3
"""Build and check a small environment through the existing modeling/assembly APIs."""
import argparse
import copy
import hashlib
import html
import json
import math
import re
import struct
from pathlib import Path

from check import Client, ROOT, fresh_output, save
from verify_core_primitive_composition import build
from verify_planar_offset_modeling import audit


def fixture():
    from environment_cottage import recipe as cottage
    from environment_tree import recipe as tree
    from environment_set import recipe as setting
    # Tree/yard recipes construct at the free origin and then stage their parts.
    # The cottage occupies staging slot zero, so construct it last.
    recipes = {name: fn() for name, fn in [('tree', tree), ('setting', setting), ('cottage', cottage)]}
    result = dict(program=dict(version=1, parameters={}, steps=[]),
                  assembly=dict(parts=[], instances=[]), materials={}, checks={}, notes={})
    for name, recipe in recipes.items():
        result['program']['steps'].extend(recipe['steps'])
        for key in ('parts', 'instances'):
            result['assembly'][key].extend(recipe[key])
        assert not result['materials'].keys() & recipe['materials'].keys()
        result['materials'].update(recipe['materials'])
        result['checks'][name] = recipe.get('checks', {})
        result['notes'][name] = recipe['notes']
    for items in (result['program']['steps'], *result['assembly'].values()):
        assert len({item['name'] for item in items}) == len(items)
    return result


def opened(assembly):
    result = copy.deepcopy(assembly)
    door = next(i for i in result['instances'] if i['name'] == 'cottage_door')
    # Rigid 90-degree rotation around the authored left hinge, opening inward.
    door['placement']['frame']['rotation'] = [[0, -1, 0], [1, 0, 0], [0, 0, 1]]
    return result


def rotate(matrix, point):
    return [sum(a*b for a, b in zip(row, point)) for row in matrix]


def placed_snapshot(source, resolved):
    """Expand kernel-derived triangles for display only; never republish this mesh."""
    out = dict(document='environment-assembly', revision=source['revision'], backend=source['backend'],
               positions=[], triangles=[], triangle_faces=[], corner_normals=[], faces=[], edges=[])
    if 'corner_uvs' in source:
        out['corner_uvs'] = []
    if 'viewer' in source:
        out['viewer'] = copy.deepcopy(source['viewer'])
    face_table = {f['id']: f for f in source['faces']}
    for instance in resolved['instances']:
        part = resolved['parts'][instance['part']]
        face_ids = set(part['mesh']['faces'])
        triangle_slots = [i for i, fid in enumerate(source['triangle_faces']) if fid in face_ids]
        slots = sorted({v for i in triangle_slots for v in source['triangles'][i]})
        remap = {v: len(out['positions'])+i for i, v in enumerate(slots)}
        frame = instance['frame']
        for v in slots:
            local = [p-q for p, q in zip(source['positions'][v], part['pivot'])]
            p = rotate(frame['rotation'], local)
            out['positions'].append([a+b for a, b in zip(p, frame['translation'])])
        for i in triangle_slots:
            out['triangles'].append([remap[v] for v in source['triangles'][i]])
            out['triangle_faces'].append(instance['name']+':'+source['triangle_faces'][i])
            if 'corner_uvs' in source:
                out['corner_uvs'].append(copy.deepcopy(source['corner_uvs'][i]))
            out['corner_normals'].append([rotate(frame['rotation'], n) for n in source['corner_normals'][i]])
        out['edges'].extend([[remap[a], remap[b]] for a, b in source['edges'] if a in remap and b in remap])
        out['faces'].extend([dict(face_table[fid], id=instance['name']+':'+fid,
                                  instance=instance['name'], part=instance['part']) for fid in sorted(face_ids)])
    out['edge_count'] = len(out['edges'])
    return out


def write_view(path, snapshot, materials, *, title="Cottage environment · assembled parts"):
    """Write an assembly preview using the viewer's optional display settings.

    Instance-qualified display IDs are labels, never document entity references.
    Keep renderer configuration in the snapshot rather than rewriting JavaScript.
    Material factors use the exporter's linear base-color / metallic / roughness
    semantics. Copy only supplied factors: display-only colors do not establish
    authored physical properties, and a face material index alone supplies none.
    """
    viewer = copy.deepcopy(snapshot.get('viewer', {}))
    properties = viewer.setdefault('material_properties', {})
    colors = viewer.setdefault('materials', {})
    for key, material in materials.items():
        key = str(key)
        properties.setdefault(key, {}).update({
            field: copy.deepcopy(material[field])
            for field in ('base_color', 'metallic', 'roughness') if field in material})
        if 'base_color' in material:
            colors[key] = copy.deepcopy(material['base_color'][:3])
    viewer.update(selection_mode='assembly', wireframe=False)
    snapshot = dict(snapshot, viewer=viewer)
    template = (ROOT/'crates/mesh-cli/assets/viewer.html').read_text()
    template = template.replace('Geometry inspection', html.escape(title))
    template = template.replace('This is an immutable snapshot. Edits run through the headless command interface.',
        'Assembly preview. Parts may deliberately overlap; this is not a mesh union. Edit the saved program and assembly through the headless API.')
    template = template.replace('__MESH_SNAPSHOT__', json.dumps(snapshot).replace('<', '\\u003c'))
    path.write_text(template)


def segment_hits(snapshot, start, end, prefix='cottage_'):
    """Independent finite segment/triangle test, for architectural opening probes."""
    sub = lambda a, b: [x-y for x, y in zip(a, b)]
    dot = lambda a, b: sum(x*y for x, y in zip(a, b))
    def cross(a, b):
        return [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]
    direction = sub(end, start)
    hits = set()
    for tri, fid in zip(snapshot['triangles'], snapshot['triangle_faces']):
        if not fid.startswith(prefix):
            continue
        a, b, c = [snapshot['positions'][v] for v in tri]
        e1, e2 = sub(b, a), sub(c, a)
        p = cross(direction, e2)
        det = dot(e1, p)
        if abs(det) < 1e-12:
            continue
        tvec = sub(start, a)
        u = dot(tvec, p)/det
        q = cross(tvec, e1)
        v, t = dot(direction, q)/det, dot(e2, q)/det
        if u >= -1e-9 and v >= -1e-9 and u+v <= 1+1e-9 and 0 <= t <= 1:
            hits.add(fid.split(':')[0])
    return sorted(hits)


def scene_checks(closed, open_view, resolved):
    part_audits = {name: audit(part['mesh']) for name, part in resolved['parts'].items()}
    for name, report in part_audits.items():
        assert report['boundary_edges'] == 0 and report['signed_volume'] > 0, (name, report)
    probes = []
    for x in [-.45, 0, .45]:
        for z in [.55, 1.2, 1.95]:
            a, b = [x, -2.6, z], [x, -1.9, z]
            before, after = segment_hits(closed, a, b), segment_hits(open_view, a, b)
            assert before == ['cottage_door'], (a, before)
            assert not after, (a, after)
            probes.append(dict(start=a, end=b, closed_hits=before, open_hits=after))
    fence_probes = []
    for x in [-.8, 0, .8]:
        for z in [.35, .85]:
            hits = segment_hits(closed, [x, -4.9, z], [x, -4.4, z], 'setting_fence_')
            assert not hits, (x, z, hits)
            fence_probes.append(dict(x=x, z=z, hits=hits))
    # Check tree edge crossings of bounded roof planes. This is a focused
    # placement regression, not a general solid/assembly collision certificate.
    roof_crossings = []
    for triangle, fid in zip(closed['triangles'], closed['triangle_faces']):
        if not fid.startswith('tree_'):
            continue
        points = [closed['positions'][i] for i in triangle]
        for a, b in zip(points, points[1:]+points[:1]):
            for side in [-1, 1]:
                for offset in [-.08*math.sqrt(1.25), 0, .08*math.sqrt(1.25)]:
                    da, db = [p[2]+side*.5*p[0]-4.5-offset for p in (a, b)]
                    if da*db >= 0:
                        continue
                    t = da/(da-db)
                    p = [x+t*(y-x) for x, y in zip(a, b)]
                    if 0 <= side*p[0] <= 3.35 and abs(p[1]) <= 2.625:
                        roof_crossings.append(dict(face=fid, point=p))
    assert not roof_crossings, roof_crossings[:5]
    bounds = [[fn(p[k] for p in closed['positions']) for k in range(3)] for fn in (min, max)]
    assert all(math.isfinite(x) for p in closed['positions'] for x in p)
    return dict(part_audits=part_audits, doorway_probes=probes, fence_probes=fence_probes,
                tree_roof_edge_crossings=roof_crossings, bounds=bounds,
                parts=len(resolved['parts']), instances=len(resolved['instances']),
                rendered_triangles=len(closed['triangles']))


def glb_check(path, assembly):
    data = path.read_bytes()
    magic, version, length = struct.unpack_from('<III', data)
    assert (magic, version, length) == (0x46546c67, 2, len(data))
    size, kind = struct.unpack_from('<II', data, 12)
    assert kind == 0x4e4f534a
    document = json.loads(data[20:20+size])
    assert len(document['meshes']) == len(assembly['parts'])
    names = {node.get('name') for node in document['nodes']}
    assert all(i['name'] in names for i in assembly['instances'])
    assert len({n['mesh'] for n in document['nodes'] if 'mesh' in n}) == len(assembly['parts'])
    return dict(bytes=len(data), meshes=len(document['meshes']), sha256=hashlib.sha256(data).hexdigest())


def run(binary, output, reference, spec):
    output.mkdir()
    client = Client(binary, output, reference, response_timeout=180, recording_mode='jsonl')
    try:
        caps = client.call(dict(command='capabilities'))
        assert (caps['backend'] == 'explicit-reference') == reference
        if not reference:
            assert caps['adapter']
        client.call(dict(command='schema'))
        request = build(spec['program'])
        client.call(request)
        assert client.call(request)['receipt']['replayed']
        mesh = client.call(dict(command='get_mesh'))['mesh']
        save(output/'source.mesh.json', mesh)
        inspection = client.call(dict(command='inspect'))
        client.call(dict(command='save', path=str(output/'editable.native.json')))
        client.call(dict(command='view', path=str(output/'source-viewer.html')))
        html = (output/'source-viewer.html').read_text()
        source = json.loads(re.search(r'id="mesh-data">(.*?)</script>', html, re.S).group(1))
        views, resolved = {}, {}
        exports = {}
        for label, assembly in [('closed', spec['assembly']), ('open', opened(spec['assembly']))]:
            resolved[label] = client.call(dict(command='assemble', assembly=assembly))['assembly']
            save(output/f'{label}.assembly.json', assembly)
            client.call(dict(command='export_assembly_glb', assembly=assembly,
                             options=dict(materials=spec['materials']), path=str(output/f'{label}.glb')))
            exports[label] = glb_check(output/f'{label}.glb', assembly)
            views[label] = placed_snapshot(source, resolved[label])
            write_view(output/f'{label}-viewer.html', views[label], spec['materials'])
        checks = scene_checks(views['closed'], views['open'], resolved['closed'])
        # Placement/export are read-only; native reopening preserves editable source geometry.
        assert client.call(dict(command='get_mesh'))['mesh'] == mesh
        assert client.call(dict(command='inspect'))['revision'] == inspection['revision']
        client.call(dict(command='load', expected_revision=1, path=str(output/'editable.native.json')))
        assert client.call(dict(command='get_mesh'))['mesh'] == mesh
        reopened = client.call(dict(command='assemble', assembly=spec['assembly']))['assembly']
        assert reopened == resolved['closed']
        report = dict(backend=caps['backend'], adapter=caps.get('adapter'), checks=checks, exports=exports,
                      request_replay=True, native_reopen=True, assembly_read_only=True)
        save(output/'report.json', report)
        return report, mesh, resolved
    finally:
        client.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', required=True, type=Path)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode', choices=['reference', 'gpu', 'both'], default='both')
    parser.add_argument('--recipe', type=Path, help='Replay a saved recipe.json instead of generating the default scene')
    args = parser.parse_args()
    output = fresh_output(args.out)
    spec = json.loads(args.recipe.read_text()) if args.recipe else fixture()
    save(output/'recipe.json', spec)
    results, meshes, assemblies = {}, {}, {}
    for label in (['reference', 'gpu'] if args.mode == 'both' else [args.mode]):
        results[label], meshes[label], assemblies[label] = run(args.binary, output/label, label == 'reference', spec)
    equality = None
    if args.mode == 'both':
        assert meshes['reference'] == meshes['gpu']
        assert assemblies['reference'] == assemblies['gpu']
        for state in ('closed', 'open'):
            assert (output/'reference'/f'{state}.glb').read_bytes() == (output/'gpu'/f'{state}.glb').read_bytes()
        equality = dict(source_mesh=True, resolved_assemblies=True, closed_and_open_glb_bytes=True)
    summary = dict(status='passed', binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
                   executors=results, exact_cpu_gpu_agreement=equality,
                   limitations=['Stylized assembly, not a Boolean union or procedural tree generator.',
                                'Two static door placements; no exported animation, wind or physics.',
                                'No inter-instance collision/overlap validation; intentional overlaps retained.',
                                'Optimization paused; no performance claim.'])
    save(output/'summary.json', summary)
    label = 'gpu' if 'gpu' in results else 'reference'
    (output/'viewer.html').write_text('''<!doctype html><html><meta charset="utf-8"><title>Cottage environment</title>
<style>body{margin:0;background:#10171e;color:#dbe7ee;font:14px system-ui}nav{height:48px;display:flex;align-items:center;gap:16px;padding:0 20px}button,a{color:#dbe7ee;background:#233641;border:1px solid #405663;padding:6px 12px;border-radius:5px;cursor:pointer}iframe{width:100%;height:calc(100vh - 48px);border:0}</style>
<nav><strong>Cottage environment</strong><button onclick="document.getElementById('scene').src='__EXECUTOR__/closed-viewer.html'">Close door</button><button onclick="document.getElementById('scene').src='__EXECUTOR__/open-viewer.html'">Open door</button><a href="__EXECUTOR__/closed.glb">Download GLB</a><span>Drag to orbit · wheel to zoom</span></nav>
<iframe id="scene" title="Assembled environment" src="__EXECUTOR__/closed-viewer.html"></iframe></html>'''.replace('__EXECUTOR__', label))
    print(json.dumps(dict(status='passed', output=str(output), exact_cpu_gpu_agreement=equality)))


if __name__ == '__main__':
    main()
