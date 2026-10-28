#!/usr/bin/env python3
"""Frozen connected plants: independent geometry/recovery and matched CPU/Metal."""
import argparse
import json
import subprocess
from pathlib import Path
from check import ROOT,fresh_output,save
from environment_plants import recipe,poses,PLANT_PARTS
from environment_woodland import ground
from verify_building_shell import geometry_checks as house_checks
from verify_environment_courtyard import run,sha,points
from verify_woodland import check_frame,check_house_unchanged
from vegetation_branch_checks import subset_mesh
from vegetation_root_checks import check_root
from plant_branch_checks import check_graph
from plant_leaf_checks import check_shaped_leaf
from plant_rosette_checks import check_rosette
from plant_collar_checks import check_collar

FIXTURE=ROOT/'docs/examples/composable-plants/controls.json'
POSITION=2e-4


def joined_checks(params,mesh):
    lower,upper=params['bridge_bounds']
    # Both cut planes are authored dyadics and remain exact through staging.
    groups={'root':set(),'graph':set(),'bridge':set()}
    for ident,face in mesh['faces'].items():
        zz=[mesh['vertices'][str(v)][2] for v in face['vertices']]
        group='root' if max(zz)<=lower else 'graph' if min(zz)>=upper else 'bridge'
        groups[group].add(ident)
    assert all(groups.values()), 'missing joined plant region'
    graph=check_graph(params['graph'],subset_mesh(mesh,groups['graph']))
    root=check_root(params['flare'],subset_mesh(mesh,groups['root']))
    collar=check_collar(mesh,params['flare']['trunk_radius'],lower,upper)
    assert len(groups['bridge'])==collar['bridge_faces']==16
    assert all(face['material']==params['graph']['material']==params['flare']['material'] for face in mesh['faces'].values())
    return dict(graph=graph,root=root,collar=collar,partition_faces={k:len(v) for k,v in groups.items()})


def placement_checks(spec,resolved):
    authored=spec['checks']['placements'];actual={i['name']:i for i in resolved['instances']}
    assert set(authored)=={i['name'] for i in resolved['instances'] if i['part'] in PLANT_PARTS}
    maximum=0.
    for label,expected in authored.items():
        got=actual[label];assert got['part']==expected['part']
        errors=check_frame(got['frame'],expected['frame']);maximum=max(maximum,errors[1])
        if got['part'] in {'grass','broad_rosette'}:
            x,y,z=got['frame']['translation'];assert abs(z-ground(x,y))<=POSITION
    for label,attachment in spec['checks']['attachments'].items():
        plant=attachment['plant'];node=next(n for n in spec['checks']['joined'][plant]['graph']['nodes'] if n['name']==attachment['terminal'])
        assert node['kind']=='terminal' and node['cap'] and node['position']==attachment['local_anchor']
        parent=authored[plant]['frame'];assert parent['rotation']==[[1,0,0],[0,1,0],[0,0,1]]
        target=[x+y for x,y in zip(node['position'],parent['translation'])]
        assert target==attachment['world_anchor']==authored[label]['frame']['translation']
        # Actual terminal cap center and actual foliage-root center must both be
        # present at the original f64 target, within the unchanged position bound.
        for name in [plant,label]:
            instance=actual[name];world=points(resolved['parts'][instance['part']],instance['frame'])
            assert any(max(abs(x-y) for x,y in zip(p,target))<=POSITION for p in world.values()),('missing actual attachment',name,target)
    return dict(plant_instances=len(authored),attached_foliage=len(spec['checks']['attachments']),maximum_represented_frame_orthogonality_error=maximum,
                foliage_connection='assembly contact; leaves are separate reusable sheets',ground_contact='sampled center anchors; tree and shrub root bases deliberately embedded')


def geometry_checks(spec,resolved):
    house=spec['checks']['house'];names={p['name'] for p in house['assembly']['parts']}
    assert set(resolved['parts'])==names|PLANT_PARTS
    house_only=dict(resolved,parts={k:v for k,v in resolved['parts'].items() if k in names},instances=[i for i in resolved['instances'] if i['part'] in names])
    house_report=house_checks(house,house_only)
    joined={name:joined_checks(params,resolved['parts'][name]['mesh']) for name,params in spec['checks']['joined'].items()}
    leaves={name:check_shaped_leaf(params,resolved['parts'][name]['mesh']) for name,params in spec['checks']['leaves'].items()}
    rosettes={name:check_rosette(params,resolved['parts'][name]['mesh']) for name,params in spec['checks']['rosettes'].items()}
    for group in ['leaves','rosettes']:
        for name,params in spec['checks'][group].items():assert all(f['material']==params['material'] for f in resolved['parts'][name]['mesh']['faces'].values())
    return dict(house=house_report,joined=joined,leaves=leaves,rosettes=rosettes,placement=placement_checks(spec,resolved),parts=len(resolved['parts']),instances=len(resolved['instances']))


def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli');parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    args=parser.parse_args();out=fresh_output(args.out);binary=args.binary.resolve();binary_hash=sha(binary)
    files=subprocess.check_output(['rg','--files','crates','scripts','docs/examples/composable-plants','docs/examples/building-shell','Cargo.toml','Cargo.lock','rust-toolchain.toml'],cwd=ROOT,text=True).splitlines()
    hashes={f:sha(ROOT/f) for f in files if (ROOT/f).is_file()}
    controls=json.loads(FIXTURE.read_text());specs={k:recipe(c) for k,c in controls.items()}
    save(out/'authored-controls.json',controls)
    for k,s in specs.items():save(out/f'{k}.recipe.json',s)
    save(out/'run-metadata.json',dict(binary_sha256=binary_hash,source_sha256=hashes,mode=args.mode,optimization='paused',position_tolerance=POSITION,frozen_before_first_native_request=True,scope='Connected trees/shrubs, shaped foliage and connected tufts; baseline house held fixed.'))
    results={};meshes={};assemblies={};exports={}
    try:
        for mode in (['reference','gpu'] if args.mode=='both' else [args.mode]):
            results[mode],meshes[mode],assemblies[mode],exports[mode]=run(binary,out/mode,mode=='reference',specs,check_geometry=geometry_checks,
                operations=['branch_graph','shaped_leaf','plant_rosette','root_flare','curved_bridge'],request_prefix='composable-plants',pose_variants=poses)
            names={p['name'] for p in specs['baseline']['checks']['house']['assembly']['parts']}
            results[mode]['house_regeneration']=check_house_unchanged(assemblies[mode]['baseline'],assemblies[mode]['changed'],names)
        paired=len(results)==2
        if paired:
            assert meshes['reference']==meshes['gpu'];assert assemblies['reference']==assemblies['gpu'];assert exports['reference']==exports['gpu']
        assert sha(binary)==binary_hash
        assert {f:sha(ROOT/f) for f in hashes}==hashes,'Source changed during frozen verification'
        save(out/'summary.json',dict(status='passed',executors=results,exact_cpu_gpu_mesh_ids_assembly_glb=paired,house_unchanged=True,binary_sha256=binary_hash))
        mode='gpu' if 'gpu' in results else 'reference'
        links=' '.join(f'<a target="scene" href="{mode}/{case}/{pose}-viewer.html">{case} {pose}</a>' for case in specs for pose in ['full','plants'])
        (out/'viewer.html').write_text('<!doctype html><meta charset="utf-8"><title>Composable plants</title><style>body{background:#17222c;color:white;font:14px system-ui}a{color:#bde3ff}iframe{width:100%;height:90vh;border:0}</style>'+links+f'<iframe name="scene" src="{mode}/baseline/full-viewer.html"></iframe>')
        print(json.dumps(dict(status='passed',out=str(out))),flush=True)
    except BaseException as e:
        save(out/'summary.json',dict(status='failed',error=str(e),completed_executors=results,binary_sha256=binary_hash));raise

if __name__=='__main__':main()
