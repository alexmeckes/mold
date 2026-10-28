#!/usr/bin/env python3
"""Frozen woodland constructors, independent geometry checks and matched CPU/Metal recovery."""
import argparse
import copy
import json
import math
import subprocess
import struct
from fractions import Fraction
from pathlib import Path
from check import ROOT,fresh_output,save
from environment_woodland import recipe,poses,ground
from verify_building_shell import geometry_checks as house_checks
from verify_environment_courtyard import run,sha,points
from vegetation_branch_checks import check_branch
from vegetation_leaf_checks import check_leaf,check_frond
from vegetation_root_checks import check_root

FIXTURE=ROOT/'docs/examples/woodland/controls.json'
POSITION=2e-4


def nearest_f32(actual, authored):
    """Prove nearest-even representation using exact distances to neighboring floats.

    The authored f64 target remains unchanged. This is a wire-format identity
    check, separate from geometric tolerances against the original target.
    """
    assert math.isfinite(actual) and math.isfinite(authored)
    bits = struct.unpack('<I', struct.pack('<f', abs(actual)))[0]
    decode = lambda b: struct.unpack('<f', struct.pack('<I', b))[0]
    assert decode(bits) == abs(actual), ('not an f32 value', actual)
    assert math.copysign(1, actual) == math.copysign(1, authored), ('f32 sign', actual, authored)
    target = Fraction(abs(authored))
    error = abs(Fraction(abs(actual)) - target)
    for neighbor in [bits - 1, bits + 1]:
        if 0 <= neighbor < 0x7f800000:
            alternative = abs(Fraction(decode(neighbor)) - target)
            assert error < alternative or error == alternative and bits % 2 == 0, ('not nearest-even f32', actual, authored)


def check_frame(actual, authored):
    for got, target in zip(actual['translation'], authored['translation']):
        nearest_f32(got, target)
        assert abs(got - target) <= POSITION, ('authored translation error', got, target)
    for got_row, target_row in zip(actual['rotation'], authored['rotation']):
        for got, target in zip(got_row, target_row):
            nearest_f32(got, target)
    errors = []
    for frame in [authored, actual]:
        matrix = frame['rotation']
        determinant = sum(matrix[0][i]*(matrix[1][(i+1)%3]*matrix[2][(i+2)%3]-matrix[1][(i+2)%3]*matrix[2][(i+1)%3]) for i in range(3))
        assert determinant >= .99999, ('frame handedness', determinant)
        errors.append(max(abs(sum(matrix[k][a]*matrix[k][b] for k in range(3))-(1 if a==b else 0)) for a in range(3) for b in range(3)))
    assert errors[0] < 1e-12, ('authored nonrigid placement', errors[0])
    # The existing Frame API validates ordinary represented rotations at 1e-5.
    # Exact nearest-even identity above rules out even a single-ULP placement edit.
    assert errors[1] <= 1e-5, ('represented Frame contract', errors[1])
    return errors


def check_placements(spec,resolved):
    expected=spec['checks']['placements'];actual={i['name']:i for i in resolved['instances']}
    assert expected.keys()<=actual.keys()
    worst=0.
    for name,description in expected.items():
        instance=actual[name];assert instance['part']==description['part']
        errors=check_frame(instance['frame'],description['frame'])
        worst=max(worst,errors[1])
        x,y,z=instance['frame']['translation']
        if name.startswith('grass_') or name.startswith('fern_'):assert abs(z-ground(x,y))<POSITION
    # Leaves attach to actual terminal cap centers, not unrelated fixed world points.
    c=spec['controls'];tree=expected['tree']['frame'];branch=resolved['parts']['tree']['mesh']
    branch_world=points(resolved['parts']['tree'],actual['tree']['frame'])
    for arm in [1,2]:
        station=c['branch_network']['arms'][arm]['stations'][-1]
        tip=[tree['translation'][0]+station['center'][0],tree['translation'][1],tree['translation'][2]+station['center'][1]]
        assert any(max(abs(a-b) for a,b in zip(p,tip))<POSITION for p in branch_world.values())
        for j in range(4):
            assert expected[f'leaf_{arm}_{j}']['frame']['translation']==tip
            assert max(abs(a-b) for a,b in zip(actual[f'leaf_{arm}_{j}']['frame']['translation'],tip))<=POSITION
    # Root and trunk caps contact at a common authored plane/collar. They are separate solids.
    flare=c['root_flare'];root=c['branch_network']['arms'][0]['stations'][-1]
    assert root['center']==[flare['origin'][0],flare['origin'][2]+flare['height']]
    assert root['radius']==flare['trunk_radius'] and actual['tree']['frame']==actual['roots']['frame']
    caps=[p for p in branch['vertices'].values() if abs(p[2]-root['center'][1])<POSITION]
    flaremesh=resolved['parts']['roots']['mesh']
    flarecap=[p for p in flaremesh['vertices'].values() if abs(p[2]-root['center'][1])<POSITION]
    assert len(caps)==c['branch_network']['radial_segments']+1
    assert len(flarecap)==flare['radial_segments']+1
    for p in caps:assert min(math.dist(p,q) for q in flarecap)<POSITION,('collar sampling contact',p)
    return dict(instances=len(expected),maximum_frame_orthogonality_error=worst,leaf_tip_attachments=8,
        trunk_root_collar_contact=True,root_connection='separate capped solids; placement does not weld',terrain_contact='center anchors for foliage; root base intentionally embedded .08m')


def geometry_checks(spec,resolved):
    house=spec['checks']['house'];house_names={p['name'] for p in house['assembly']['parts']}
    house_only=dict(resolved,parts={k:v for k,v in resolved['parts'].items() if k in house_names},instances=[i for i in resolved['instances'] if i['part'] in house_names])
    house_report=house_checks(house,house_only)
    assert set(resolved['parts'])==house_names|set(spec['checks']['vegetation'])
    reports={}
    for name,entry in spec['checks']['vegetation'].items():
        mesh=resolved['parts'][name]['mesh']
        checker={'branch_network':check_branch,'root_flare':check_root,'leaf_blade':check_leaf,'frond':check_frond}[entry['kind']]
        reports[name]=checker(entry['params'],mesh)
        assert all(f['material']==entry['params']['material'] for f in mesh['faces'].values()),('material',name)
    return dict(house=house_report,vegetation=reports,placement=check_placements(spec,resolved),parts=len(resolved['parts']),instances=len(resolved['instances']))


def check_house_unchanged(before, after, names):
    """Exact content/connectivity comparison under program replacement's ID offset."""
    first = lambda assembly: min(int(v) for p in assembly['parts'].values() for v in p['mesh']['vertices'])
    offset = first(after) - first(before)
    assert offset > 0, 'replacement must allocate fresh IDs'
    def normalized(part, shift):
        part = copy.deepcopy(part)
        mesh = part['mesh']
        mesh.pop('next_id')  # allocator high-water mark includes all other parts
        for kind in ['vertices', 'faces', 'edges']:
            mesh[kind] = {str(int(k)-shift):v for k,v in mesh[kind].items()}
        for item in [*mesh['faces'].values(), *mesh['edges'].values()]:
            item['vertices'] = [v-shift for v in item['vertices']]
        channels = mesh.get('game_attributes', {})
        assert set(channels) <= {'uv1', 'colors'}, 'unexpected house attribute ownership'
        for name, values in channels.items():
            channels[name] = {str(int(k)-shift):v for k,v in values.items()}
        return part
    for name in names:
        assert normalized(before['parts'][name],0)==normalized(after['parts'][name],offset), ('plant edit changed house geometry/connectivity/attributes',name)
    instances = lambda assembly: [i for i in assembly['instances'] if i['part'] in names]
    assert instances(before)==instances(after), 'plant edit changed house placement'
    return dict(parts=len(names),exact_geometry_connectivity_attributes=True,id_offset=offset,allocation_high_water_excluded=True)


def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli');parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    args=parser.parse_args();out=fresh_output(args.out);binary=args.binary.resolve();binary_hash=sha(binary)
    files=subprocess.check_output(['rg','--files','crates','scripts','docs/examples/woodland','docs/examples/building-shell','Cargo.toml','Cargo.lock','rust-toolchain.toml'],cwd=ROOT,text=True).splitlines()
    hashes={f:sha(ROOT/f) for f in files if (ROOT/f).is_file()}
    controls=json.loads(FIXTURE.read_text());specs={k:recipe(c) for k,c in controls.items()}
    save(out/'authored-controls.json',controls)
    for k,s in specs.items():save(out/f'{k}.recipe.json',s)
    save(out/'run-metadata.json',dict(binary_sha256=binary_hash,source_sha256=hashes,mode=args.mode,optimization='paused',position_tolerance=POSITION,frozen_before_first_native_request=True,scope='New plant controls; existing baseline house held fixed in both cases.'))
    results={};meshes={};assemblies={};exports={}
    try:
        for mode in (['reference','gpu'] if args.mode=='both' else [args.mode]):
            results[mode],meshes[mode],assemblies[mode],exports[mode]=run(binary,out/mode,mode=='reference',specs,check_geometry=geometry_checks,
                operations=['branch_network','leaf_blade','frond','root_flare'],request_prefix='woodland',pose_variants=poses)
            names={p['name'] for p in specs['baseline']['checks']['house']['assembly']['parts']}
            results[mode]['house_regeneration']=check_house_unchanged(assemblies[mode]['baseline'],assemblies[mode]['changed'],names)
        paired=len(results)==2
        if paired:
            assert meshes['reference']==meshes['gpu'];assert assemblies['reference']==assemblies['gpu'];assert exports['reference']==exports['gpu']
        assert sha(binary)==binary_hash
        assert {f:sha(ROOT/f) for f in hashes}==hashes,'Source changed during frozen verification'
        save(out/'summary.json',dict(status='passed',executors=results,exact_cpu_gpu_mesh_ids_assembly_glb=paired,house_unchanged=True,binary_sha256=binary_hash))
        mode='gpu' if 'gpu' in results else 'reference'
        links=' '.join(f'<a target="scene" href="{mode}/{case}/{pose}-viewer.html">{case} {pose}</a>' for case in specs for pose in ['closed','vegetation'])
        (out/'viewer.html').write_text('<!doctype html><meta charset="utf-8"><title>Woodland primitives</title><style>body{background:#17222c;color:white;font:14px system-ui}a{color:#bde3ff}iframe{width:100%;height:90vh;border:0}</style>'+links+f'<iframe name="scene" src="{mode}/baseline/closed-viewer.html"></iframe>')
        print(json.dumps(dict(status='passed',out=str(out))),flush=True)
    except BaseException as e:
        save(out/'summary.json',dict(status='failed',error=str(e),completed_executors=results,binary_sha256=binary_hash));raise

if __name__=='__main__':main()
