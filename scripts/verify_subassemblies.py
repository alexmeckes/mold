#!/usr/bin/env python3
"""One frozen CPU-reference wall with three reusable nested oval hatches."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import struct
import traceback

from check import Client, ROOT, save
from verify_closed_asset_patterns import loop_oracle, station_oracle, seal_oracle, plate_oracle
from verify_surface_asset_attachments import box_corners, error
from verify_local_parts import composed_snapshot, instance_points, match_points, bounds
from verify_planar_offset_modeling import audit
from verify_environment_cottage import write_view
from verify_precise_surface_solids import glb_triangles

FIXTURE = ROOT/'docs/examples/subassemblies/wall.json'
IDENTITY = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]


def frame(translation=(0., 0., 0.), angle=0.):
    c, s = math.cos(angle), math.sin(angle)
    return dict(translation=list(translation), rotation=[[c, -s, 0.], [s, c, 0.], [0., 0., 1.]])


def compose(a, b):
    r = [[sum(a['rotation'][i][k]*b['rotation'][k][j] for k in range(3)) for j in range(3)] for i in range(3)]
    return dict(rotation=r, translation=point(a, b['translation']))


def point(f, p):
    return [f['translation'][i]+sum(f['rotation'][i][j]*p[j] for j in range(3)) for i in range(3)]


def frame_error(a, b):
    return max(error(a['translation'], b['translation']), *(error(x, y) for x, y in zip(a['rotation'], b['rotation'])))


def path_key(path):
    return json.dumps(path, sort_keys=True, separators=(',', ':'))


def root_label(segment):
    if segment['kind'] == 'named':
        assert segment['name'] in ('service', 'wall')
        return segment['name']
    assert segment['pattern'] == 'row' and segment['index'] in ([0], [1])
    return 'row'+str(segment['index'][0])


def observed_definition(value):
    return {k: value[k] for k in ('groups', 'group_instances', 'group_patterns')}


def observations(value):
    """Only outer asset revision changes during the recovery cycle."""
    return {k: v for k, v in value.items() if k != 'revision'}


def oracle(expected):
    loop = loop_oracle(expected['width'], expected['height'])
    stations = station_oracle(loop, expected['clip_count'], expected['offset'])
    seal, seal_volume = seal_oracle(loop)
    plate, plate_volume = plate_oracle(expected['width'], expected['height'])
    points = dict(seal=seal, plate=plate, clip=box_corners([.10,.12,.10],[0,0,.14]), wall=box_corners([12,3.2,.12],[0,0,.04]))
    volumes = dict(seal=seal_volume, plate=plate_volume, clip=.0012, wall=12*3.2*.12)
    roots = {'row0': frame([-4,0,0]), 'row1': frame(), 'service': frame(expected['service_translation'], expected['service_angle'])}
    return loop, stations, points, volumes, roots


def geometry(parts, report, expected, spec):
    output = report['resolved']; assembled = output['assembly']
    loop, stations, wanted_points, volumes, roots = oracle(expected)
    count = expected['clip_count']; tolerance = spec['position_tolerance']
    assert len(assembled['instances']) == 1+3*(count+2)
    assert len(output['nodes']) == 7+3*(count+2)
    assert len(assembled['parts']) == 4
    source_errors = {}; volume_errors = {}
    for name, data in parts.items():
        assert report['part_sources'][name] == {'document_id':data['document_id'], 'revision':data['part_revision']}
        source_errors[name] = match_points(list(data['mesh']['vertices'].values()), wanted_points[name])
        assert source_errors[name] < tolerance
        checked = audit(data['mesh'])
        assert checked['components'] == 1 and checked['boundary_edges'] == 0
        assert checked['euler_characteristic'] == (0 if name == 'seal' else 2)
        volume_errors[name] = abs(checked['signed_volume']-volumes[name])
        assert volume_errors[name] < spec['volume_tolerance']
    snap = composed_snapshot(parts, assembled, 'explicit-reference', report['revision'])
    flat = {i['name']:i for i in assembled['instances']}
    paths = {}; corner_errors = {}; frame_errors = {}; expected_all = []
    seen = set(); group_roots = {}; selected = {}
    for index, node in enumerate(output['nodes']):
        key = path_key(node['path']); assert key not in paths; paths[key] = node
        root = root_label(node['path'][0])
        if node['instance'] is None:
            assert node['source']['kind'] == 'group'
            if len(node['path']) == 1:
                assert node['source']['name'] == 'module'; group_roots[root] = node
                assert frame_error(node['world_frame'], roots[root]) < spec['station_tolerance']
                assert frame_error(node['sockets']['mount'], frame()) < spec['station_tolerance']
            else:
                assert node['source']['name'] == 'hatch' and len(node['path']) == 2
                assert frame_error(node['local_frame'], frame([0,0,.28])) < spec['station_tolerance']
            continue
        instance = flat[node['instance']]; part = instance['part']
        if root == 'wall':
            assert len(node['path']) == 1 and part == 'wall'
            wanted = frame(); semantic = ('wall', 'wall', 0)
        else:
            assert len(node['path']) == 3
            last = node['path'][-1]
            if part == 'clip':
                assert last['kind'] == 'pattern_member' and last['pattern'] == 'clips'
                i = last['index'][0]; assert 0 <= i < count
                station = stations[i]
                local = dict(translation=station['position'], rotation=station['rotation'])
                wanted = compose(roots[root], local); semantic = (root, 'clip', i)
            else:
                assert part in ('seal','plate') and last == {'kind':'named','name':part}
                wanted = roots[root]; semantic = (root, part, 0)
        assert semantic not in seen; seen.add(semantic); selected[semantic] = node['instance']
        frame_errors[key] = max(frame_error(node['world_frame'], wanted), frame_error(instance['frame'], wanted))
        assert frame_errors[key] < tolerance
        predicted = [point(wanted, p) for p in wanted_points[part]]
        corner_errors[key] = match_points(instance_points(snap, node['instance']), predicted)
        assert corner_errors[key] < tolerance
        expected_all.extend(predicted)
        assert node['parent'] is None or node['parent'] < index
    assert len(seen) == len(flat) and set(group_roots) == set(roots)
    bound_error = max(error(a,b) for a,b in zip(bounds(snap['positions']),bounds(expected_all)))
    assert bound_error < tolerance
    return dict(source_errors=source_errors, volume_errors=volume_errors, frame_errors=frame_errors,
                world_corner_errors=corner_errors, bounds_error=bound_error, leaf_count=len(flat),
                hierarchy_nodes=len(output['nodes']), source_meshes=4, clip_copies=3*count), snap, selected


def exported(path, report, parts, spec):
    raw = path.read_bytes(); size = struct.unpack_from('<I',raw,12)[0]; doc = json.loads(raw[20:20+size])
    nodes = doc['nodes']; expected = report['resolved']['nodes']
    exported = {path_key(n['extras']['geometryPath']): (i,n) for i,n in enumerate(nodes) if 'geometryPath' in n.get('extras',{})}
    assert len(exported) == len(expected) and len(doc['meshes']) == 4
    parts_by_mesh = {i:m['name'] for i,m in enumerate(doc['meshes'])}
    source_errors = {}
    for mesh in doc['meshes']:
        positions = set()
        for primitive in mesh['primitives']:
            accessor = doc['accessors'][primitive['attributes']['POSITION']]
            assert accessor['componentType'] == 5126 and accessor['type'] == 'VEC3'
            view = doc['bufferViews'][accessor['bufferView']]
            offset = 28+size+view.get('byteOffset',0)+accessor.get('byteOffset',0)
            positions.update(struct.unpack_from('<fff',raw,offset+i*view.get('byteStride',12)) for i in range(accessor['count']))
        source_errors[mesh['name']] = match_points(list(positions),list(parts[mesh['name']]['mesh']['vertices'].values()))
        assert source_errors[mesh['name']] < spec['position_tolerance']
    mesh_users = {name:[] for name in parts}
    for node in expected:
        i, actual = exported[path_key(node['path'])]
        assert actual['extras']['geometrySource'] == node['source']
        matrix=actual['matrix']; decoded=dict(translation=matrix[12:15],rotation=[[matrix[j*4+k] for j in range(3)] for k in range(3)])
        assert frame_error(decoded,node['local_frame']) < spec['station_tolerance']
        parent = 0 if node['parent'] is None else exported[path_key(expected[node['parent']]['path'])][0]
        assert i in nodes[parent]['children']
        if node['instance'] is not None:
            name=actual['extras']['geometryPart']; assert parts_by_mesh[actual['mesh']] == name
            mesh_users[name].append(actual['mesh'])
        for name, socket in node['sockets'].items():
            candidates=[nodes[c] for c in actual.get('children',[]) if nodes[c].get('extras',{}).get('geometrySocket') and nodes[c]['name']==name]
            assert len(candidates)==1
            m=candidates[0]['matrix']; decoded=dict(translation=m[12:15],rotation=[[m[j*4+k] for j in range(3)] for k in range(3)])
            assert frame_error(decoded,socket) < spec['station_tolerance']
    assert all(len(set(users)) == 1 for users in mesh_users.values())
    # Independent complete serialized hierarchy evaluation; compare bounds with the
    # assembly frames already checked against authored cubic/box arithmetic.
    triangles=glb_triangles(path)
    snapshot=composed_snapshot(parts,report['resolved']['assembly'],'explicit-reference',report['revision'])
    delta=max(error(a,b) for a,b in zip(bounds([p for t in triangles for p in t]),bounds(snapshot['positions'])))
    assert delta < spec['position_tolerance']
    return dict(meshes=4, instance_counts={name:len(users) for name,users in mesh_users.items()},
                hierarchy_paths=len(exported), source_position_errors=source_errors, world_bounds_error=delta, decoded_triangles=len(triangles))


def run(binary, output):
    spec=json.loads(FIXTURE.read_text())
    result=dict(status='running',optimization='paused',checks={},binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                fixture_sha256=hashlib.sha256(FIXTURE.read_bytes()).hexdigest(),driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                gates={k:spec[k] for k in ('position_tolerance','station_tolerance','volume_tolerance')})
    save(output/'frozen-fixture.json',spec);save(output/'report.json',result)
    c=Client(binary,output,True,recording_mode='jsonl',response_timeout=180)
    try:
        caps=c.call({'command':'capabilities'});assert caps['backend']=='explicit-reference'
        result['backend']=dict(name=caps['backend'],adapter=caps.get('adapter'))
        for command in ('asset_apply','asset_preview','asset_inspect_subassemblies','asset_assemble','asset_export_glb'):
            assert c.call(dict(command='describe_command',command_name=command))['request_schema']
        c.call(dict(command='asset_begin',expected_revision=0))
        def inspect():return c.call(dict(command='asset_inspect'))
        def report():
            revision=inspect()['revision'];r=c.call(dict(command='asset_inspect_subassemblies',expected_revision=revision))
            assert r['revision']==revision and r['entity_scope']=='published_asset' and r['coordinate_space']=='asset'
            assert r['dependency_graph'];return r
        def meshes():
            data={}
            for name in ('wall','plate','seal','clip'):
                value=c.call(dict(command='asset_get_mesh',part=name));del value['revision'];data[name]=value
            return data
        def apply(request_id,commands):return c.call(dict(command='asset_apply',expected_revision=inspect()['revision'],request_id=request_id,commands=commands))
        def record(label,parts,r):
            checks,snapshot,names=geometry(parts,r,spec['expected'][label],spec)
            result['checks'][label+'_geometry']=checks
            save(output/f'{label}.hierarchy.json',r);save(output/f'{label}.parts.json',parts);save(output/f'{label}.snapshot.json',snapshot)
            write_view(output/f'{label}.html',snapshot,spec['materials'])
            p=output/f'{label}.html';p.write_text(p.read_text().replace('Cottage environment','Three reusable hatch modules'))
            c.call(dict(command='asset_export_glb',path=str(output/f'{label}.glb'),options=dict(materials=spec['materials'])))
            result['checks'][label+'_glb']=exported(output/f'{label}.glb',r,parts,spec)
            count=spec['expected'][label]['clip_count']
            pairs=[dict(first=names[('row0','clip',count-1)],second=names[('row0','clip',0)],minimum_clearance=.45),
                   dict(first=names[('wall','wall',0)],second=names[('service','plate',0)],minimum_clearance=.15)]
            value=c.call(dict(command='asset_inspect_clearance',expected_revision=r['revision'],params=dict(pairs=pairs)))
            assert value['report']['all_clear'];expected_gap=.18+(0. if label=='baseline' else .12)
            assert abs(value['report']['pairs'][1]['minimum_surface_distance']-expected_gap)<spec['position_tolerance']
            result['checks'][label+'_selected_clearance']=value
        commands=[dict(command='define_part',**part) for part in spec['parts']]+[
            dict(command='set_instances',instances=spec['instances']),dict(command='set_patterns',patterns=spec['patterns']),
            dict(command='set_parametric',definition=spec['parametric']),dict(command='set_groups',groups=spec['groups']),
            dict(command='set_group_instances',instances=spec['group_instances']),dict(command='set_group_patterns',patterns=spec['group_patterns'])]
        apply('three-hatches',commands)
        baseline=report();original=meshes();before=inspect();record('baseline',original,baseline)
        c.call(dict(command='asset_save',path=str(output/'baseline.native.json')))
        edits=[dict(command='set_asset_parameters',values=spec['edited_parameters']),dict(command='set_group_instances',instances=spec['edited_group_instances'])]
        preview=c.call(dict(command='asset_preview',expected_revision=before['revision'],commands=edits))
        assert preview['valid'],preview
        candidate=preview['changes']['subassemblies'];assert candidate['entity_scope']=='unpublished_asset_candidate'
        assert candidate['coordinate_space']=='asset' and candidate['revision']==before['revision']+1
        assert len(candidate['resolved']['assembly']['instances'])==43
        changes=preview['changes']
        assert len(changes['added_paths'])==12 and changes['removed_paths']==[]
        added={(root_label(p[0]),p[-1]['index'][0]) for p in changes['added_paths'] if p[-1]['kind']=='pattern_member' and p[-1]['pattern']=='clips'}
        assert added=={(root,i) for root in ('row0','row1','service') for i in range(8,12)}
        assert len(changes['moved_paths'])==26
        for name in ('clip','wall'):assert candidate['part_sources'][name]==baseline['part_sources'][name]
        for name in ('plate','seal'):
            assert candidate['part_sources'][name]['document_id']==baseline['part_sources'][name]['document_id']
            assert candidate['part_sources'][name]['revision']>baseline['part_sources'][name]['revision']
        assert sorted(preview['changes']['affected_parts'])==['plate','seal']
        assert report()==baseline and inspect()==before and meshes()==original
        result['checks']['private_preview']=preview
        apply('resize-and-move-service',edits)
        updated=report();changed=meshes();record('edited',changed,updated)
        for name in ('clip','wall'):assert changed[name]==original[name]
        for name in ('plate','seal'):
            assert changed[name]['document_id']==original[name]['document_id']
            assert changed[name]['part_revision']>original[name]['part_revision']
            assert changed[name]['mesh']!=original[name]['mesh']
        roots=lambda r:{path_key(n['path']):n['world_frame'] for n in r['resolved']['nodes'] if n['parent'] is None and n['instance'] is None}
        a,b=roots(baseline),roots(updated);assert len(a)==3 and sum(a[k]!=b[k] for k in a)==1
        assert candidate['resolved']==updated['resolved']
        result['checks']['shared_resize_and_one_independent_group_move']=True
        result['checks']['clip_and_wall_sources_exact']=True
        c.call(dict(command='asset_undo',expected_revision=inspect()['revision']))
        assert observations(report())==observations(baseline) and meshes()==original
        c.call(dict(command='asset_redo',expected_revision=inspect()['revision']))
        assert observations(report())==observations(updated) and meshes()==changed
        result['checks']['one_undo_redo_exact']=True
        c.call(dict(command='asset_load',expected_revision=inspect()['revision'],path=str(output/'baseline.native.json')))
        assert observations(report())==observations(baseline) and meshes()==original
        apply('reopened-same-edit',edits)
        assert observations(report())==observations(updated) and meshes()==changed
        result['checks']['one_reopen_same_edit_exact']=True
        result['limitations']=['CPU reference construction/diagnostics only; no GPU/performance verification.','Separate faceted plate/seal and box clip proxies on unperforated wall; intentional positive stand-off, no finished-fit or weld claim.','Two selected static clearance pairs per state, not all-pairs or motion certification.','Export validated as serialized f64 hierarchy and shared f32 mesh buffers; engine-specific GPU transform arithmetic untested.']
        result['status']='pass'
    except Exception as exception:
        result.update(status='fail',error=str(exception),exception_type=type(exception).__name__,traceback=traceback.format_exc());raise
    finally:
        result['commands']=len(c.records);result['binary_unchanged']=hashlib.sha256(binary.read_bytes()).hexdigest()==result['binary_sha256']
        try:c.close()
        finally:save(output/'report.json',result)
    return result


def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli');args=parser.parse_args()
    output=args.out.resolve();assert output.is_relative_to((ROOT/'artifacts/local').resolve())
    assert args.binary.is_file();output.mkdir(parents=True,exist_ok=False)
    report=run(args.binary.resolve(),output);print(json.dumps(dict(status=report['status'],commands=report['commands'],output=str(output))))


if __name__=='__main__':main()
