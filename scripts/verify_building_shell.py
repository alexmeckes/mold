#!/usr/bin/env python3
"""Independent frozen building-shell checks; explicit reference and actual GPU construction."""
import argparse
import json
import math
import subprocess
from pathlib import Path
from check import ROOT, fresh_output, save
from environment_building_shell import recipe, cutaway
from building_shell_geometry_checks import check_roof_foundation_gables
from verify_environment_courtyard import run, sha, part_instance, points, upward, signed_area
from verify_environment_access import target_overlay, disjoint_surface, paired_thickness, downward
from verify_planar_offset_modeling import audit, loops

FIXTURE=ROOT/'docs/examples/building-shell/controls.json'
POSITION=2e-4
VOLUME=.002
AREA=1e-7


def rectangles_surface(rectangles):
    result=[]
    for x0,x1,y0,y1,z in rectangles:
        a,b,c,d=[x0,y0,z],[x1,y0,z],[x1,y1,z],[x0,y1,z]
        result.extend([[a,b,c],[a,c,d]])
    return result


def stair_rectangles(s):
    # Frozen workflow orientation; oracle works from dimensional spans, not engine topology.
    assert s['turn']=='left_half' and s['direction']==[1,0]
    x,y=s['origin'];w=s['width'];a,b=s['flight_riser_counts'];t=s['tread_depth'];rise=(s['end_elevation']-s['start_elevation'])/(a+b)
    run=s['start_landing']+a*t
    rows=[(x,x+s['start_landing'],y,y+w,s['start_elevation'])]
    rows += [(x+s['start_landing']+i*t,x+s['start_landing']+(i+1)*t,y,y+w,s['start_elevation']+(i+1)*rise) for i in range(a)]
    rows += [(x+run,x+run+w,y,y+2*w,s['start_elevation']+a*rise)]
    rows += [(x+run-(i+1)*t,x+run-i*t,y+w,y+2*w,s['start_elevation']+(a+i+1)*rise) for i in range(b)]
    rows += [(x+run-b*t-s['end_landing'],x+run-b*t,y+w,y+2*w,s['end_elevation'])]
    return rows


def roof_height(c,p):
    o=.375;x,y=p[0]+o,p[1]+o
    d=c['main_depth']+2*o;b=c['wing_width']+2*o
    main=min(y,d-y);wing=min(x,b-x)
    rise=max(main,wing) if x<=b and y<=d else (wing if x<=b else main)
    eave=c['floor_elevation']+c['floor_height']+2.75+.25-c['roof_pitch']*o
    return eave+c['roof_pitch']*rise


def wall_checks(params,part,frame):
    pp=points(part,frame)
    perimeter=sum(math.dist(params['nodes'][a],params['nodes'][b]) for a,b in params['segments'])
    volume=params['thickness']*(perimeter*(params['top_elevation']-params['base_elevation'])-sum(o['width']*o['height'] for o in params['openings']))
    actual=audit(part['mesh'])['signed_volume'];assert abs(actual-volume)<VOLUME,('wall volume',actual,volume)
    probes=[]
    for hole in params['openings']:
        a,b=[params['nodes'][i] for i in params['segments'][hole['segment']]]
        axis=0 if a[0]!=b[0] else 1;normal=1-axis
        center=a[axis]+(b[axis]-a[axis])*hole['position']['value']
        lo,hi=center-hole['width']/2,center+hole['width']/2
        bottom=params['base_elevation']+hole['sill'];top=bottom+hole['height']
        for side in [-1,1]:
            plane=a[normal]+side*params['thickness']/2
            witnesses=0
            for f in part['mesh']['faces'].values():
                q=[pp[str(v)] for v in f['vertices']]
                if all(abs(p[normal]-plane)<POSITION for p in q):
                    # Orthogonal wall panels are rectangles. Any positive overlap seals the opening.
                    overlap=min(max(p[axis] for p in q),hi)-max(min(p[axis] for p in q),lo)
                    vertical=min(max(p[2] for p in q),top)-max(min(p[2] for p in q),bottom)
                    assert overlap<=POSITION or vertical<=POSITION,('sealed opening',hole,side)
                if all(abs(p[axis]-lo)<POSITION or abs(p[axis]-hi)<POSITION for p in q) and min(p[2] for p in q)>=bottom-POSITION and max(p[2] for p in q)<=top+POSITION:
                    witnesses+=1
            assert witnesses,('missing jambs',hole)
        probes.append(dict(segment=hole['segment'],center=center,width=hole['width'],bottom=bottom,top=top,clear_both_skins=True))
    return dict(expected_volume=volume,actual_volume=actual,openings=probes)


def geometry_checks(spec,resolved):
    c=spec['controls'];checks=spec['checks'];audits={name:audit(p['mesh']) for name,p in resolved['parts'].items()}
    assert len(audits)==checks['parts']
    assert all(a['boundary_edges']==0 and a['components']==1 and a['signed_volume']>0 for a in audits.values()),audits
    envelope=check_roof_foundation_gables(spec,resolved)
    walls={name:wall_checks(params,*part_instance(resolved,name)) for name,params in checks['walls'].items()}
    partition=checks['partition'];expected=(sum(math.dist(partition['nodes'][a],partition['nodes'][b]) for a,b in partition['segments'])*.125-.125**2/2)*(partition['top_elevation']-partition['base_elevation'])
    # Three rays: center bar is split at junction; half a thickness-square is shared with stem.
    assert abs(audits['partition']['signed_volume']-expected)<VOLUME,('partition volume',audits['partition'],expected)
    roof,frame=part_instance(resolved,'roof');surface=upward(roof,frame);disjoint_surface(surface)
    l,d,b,h=[c[k]+.75 for k in ('main_length','main_depth','wing_width','wing_length')]
    area=l*d+b*(h-d)
    assert abs(sum(signed_area(t) for t in surface)-area)<AREA
    error=max(abs(p[2]-roof_height(c,p)) for t in surface for p in t);assert error<POSITION,('roof height',error)
    assert abs(audits['roof']['signed_volume']-area*.25)<VOLUME
    thickness=paired_thickness(roof,frame,.25)
    # The reentrant valley must meet the authored expanded notch at the common eave.
    notch=[c['wing_width']+.375,c['main_depth']+.375]
    assert any(math.dist(p[:2],notch)<POSITION and abs(p[2]-roof_height(c,p))<POSITION for t in surface for p in t)
    s=checks['stairs'];stair,frame=part_instance(resolved,'stairs');rows=stair_rectangles(s)
    stair_overlay=target_overlay(upward(stair,frame),rectangles_surface(rows))
    stair_volume=sum((x1-x0)*(y1-y0)*(z-s['bottom_elevation']) for x0,x1,y0,y1,z in rows)
    assert abs(audits['stairs']['signed_volume']-stair_volume)<VOLUME
    assert abs(sum(signed_area(t) for t in upward(stair,frame))-sum((b-a)*(d-c) for a,b,c,d,z in rows))<AREA
    rise=(s['end_elevation']-s['start_elevation'])/sum(s['flight_riser_counts']);assert 0<rise<=.18
    assert s['end_elevation']==checks['second_floor']
    # Floor-hole loops are inspected as loops, never incorrectly fan-triangulated across holes.
    floor,frame=part_instance(resolved,'upper_floor');pp=points(floor,frame);hole_witnesses=0
    for f in floor['mesh']['faces'].values():
        if len(f.get('hole_starts',[])):
            for ring in loops(f)[1:]:
                q=[pp[str(v)] for v in ring]
                assert {tuple(p[:2]) for p in q}=={(1,1),(1,3.5),(5.5,3.5),(5.5,1)}
                hole_witnesses+=1
    assert hole_witnesses==2,('floor aperture',hole_witnesses)
    floor_area=signed_area(checks['outline'])-4.5*2.5
    assert abs(audits['upper_floor']['signed_volume']-floor_area*.25)<VOLUME
    # Actual upper landing reaches the exact floor-hole edge x=1, y in [2.25,3.5].
    stair_points=points(stair,part_instance(resolved,'stairs')[1]).values()
    for expected in [[1,2.25,checks['second_floor']],[1,3.5,checks['second_floor']]]:
        assert any(max(abs(a-b) for a,b in zip(p,expected))<POSITION for p in stair_points)
        assert all(any(max(abs(a-b) for a,b in zip(p,q))<POSITION for p in pp.values()) for q in [[1,1,checks['second_floor']],[1,3.5,checks['second_floor']]])
        assert 1<=expected[1]<=3.5
    foundation,frame=part_instance(resolved,'foundation')
    assert max(abs(p[2]-c['floor_elevation']) for t in upward(foundation,frame) for p in t)<POSITION
    assert max(abs(p[2]-(-.5+.015625*p[0]+.03125*p[1])) for t in downward(foundation,frame) for p in t)<POSITION
    # Frozen terrain samples are affine, so the whole footprint follows this plane.
    return dict(parts=audits,walls=walls,envelope=envelope,roof=dict(projected_area=area,max_height_error=error,thickness_columns=thickness),
        stairs=dict(surface=stair_overlay,riser_height=rise,expected_volume=stair_volume,floor_connection=True),
        floor_hole_loops=hole_witnesses,foundation_contact=True)


def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli');parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    args=parser.parse_args();out=fresh_output(args.out);binary=args.binary.resolve();binary_hash=sha(binary)
    files=subprocess.check_output(['rg','--files','crates','scripts','docs/examples/building-shell','Cargo.toml','Cargo.lock','rust-toolchain.toml'],cwd=ROOT,text=True).splitlines()
    hashes={f:sha(ROOT/f) for f in files if (ROOT/f).is_file()}
    specs={name:recipe(c) for name,c in json.loads(FIXTURE.read_text()).items()}
    save(out/'authored-controls.json',json.loads(FIXTURE.read_text()))
    for name,spec in specs.items():save(out/f'{name}.recipe.json',spec)
    save(out/'run-metadata.json',dict(binary_sha256=binary_hash,source_sha256=hashes,mode=args.mode,optimization='paused',position_tolerance=POSITION,volume_tolerance=VOLUME,area_tolerance=AREA,frozen_before_first_native_request=True))
    results={};meshes={};assemblies={};exports={}
    try:
        for mode in (['reference','gpu'] if args.mode=='both' else [args.mode]):
            results[mode],meshes[mode],assemblies[mode],exports[mode]=run(binary,out/mode,mode=='reference',specs,check_geometry=geometry_checks,
                operations=['wall_path','building_roof','stair_flights'],request_prefix='building-shell',pose_variants=cutaway)
        paired=len(results)==2
        if paired:
            assert meshes['reference']==meshes['gpu'];assert assemblies['reference']==assemblies['gpu'];assert exports['reference']==exports['gpu']
        assert sha(binary)==binary_hash
        assert {f:sha(ROOT/f) for f in hashes}==hashes,'Source changed during frozen verification'
        save(out/'summary.json',dict(status='passed',executors=results,exact_cpu_gpu_mesh_ids_assembly_glb=paired,binary_sha256=binary_hash))
        mode='gpu' if 'gpu' in results else 'reference'
        links=' '.join(f'<a target="scene" href="{mode}/{case}/{pose}-viewer.html">{case} {pose}</a>' for case in specs for pose in ['closed','cutaway'])
        (out/'viewer.html').write_text('<!doctype html><meta charset="utf-8"><title>Building shell</title><style>body{background:#17222c;color:white;font:14px system-ui}a{color:#bde3ff}iframe{width:100%;height:90vh;border:0}</style>'+links+f'<iframe name="scene" src="{mode}/baseline/closed-viewer.html"></iframe>')
        print(json.dumps(dict(status='passed',out=str(out))),flush=True)
    except BaseException as e:
        save(out/'summary.json',dict(status='failed',error=str(e),completed_executors=results,binary_sha256=binary_hash));raise

if __name__=='__main__':main()
