#!/usr/bin/env python3
"""Independent hillside entrance/cut-fill verification with matched CPU/Metal recovery."""
import argparse
import json
from pathlib import Path
from check import ROOT, fresh_output, save
from environment_access import recipe
from environment_hillside import ground
from verify_environment_courtyard import (
    POSITION_TOLERANCE, VOLUME_TOLERANCE, AREA_COVERAGE_TOLERANCE,
    TerrainOracle, clip, cross, signed_area, plane_height, part_instance, points, upward,
    conforming_approach, outline_checks, run, sha,
)
from verify_planar_offset_modeling import audit

FIXTURE=ROOT/'docs/examples/environment-access/controls.json'
OPERATIONS=('terrain_corridor','terrain_earthwork','retaining_wall','stairs')


def disjoint_surface(triangles):
    """Positive-area overlaps cannot compensate for uncovered target area."""
    triangles=[list(t) for t in triangles]
    oracle=TerrainOracle(triangles)
    indices={id(t):i for i,t in enumerate(triangles)}
    for i,t in enumerate(triangles):
        for other in oracle.candidates(t):
            if indices[id(other)]>=i:continue
            polygon=clip(t,other)
            if len(polygon)>2:
                assert signed_area(polygon)<=1e-12, ('surface overlap',i,indices[id(other)])
    return oracle


def downward(part,frame):
    pp=points(part,frame);result=[]
    for f in part['mesh']['faces'].values():
        q=[pp[str(v)] for v in f['vertices']]
        if signed_area(q)<-1e-10:
            q.reverse();result.extend([[q[0],b,c] for b,c in zip(q[1:-1],q[2:])])
    return result


def paired_thickness(part,frame,thickness):
    columns={}
    for p in points(part,frame).values():columns.setdefault(tuple(p[:2]),[]).append(p[2])
    assert columns and all(len(v)==2 and abs(max(v)-min(v)-thickness)<POSITION_TOLERANCE for v in columns.values()), 'local thickness'
    return len(columns)


def exterior_targets(c,outers):
    """Subtract the authored transition polygons from the original terrain domain."""
    def half(poly,a,b,inside):
        result=[]
        for p,q in zip(poly,poly[1:]+poly[:1]):
            dp,dq=cross(a,b,p),cross(a,b,q)
            ip,iq=(dp>=0,dq>=0) if inside else (dp<=0,dq<=0)
            if ip:result.append(p)
            if ip!=iq:
                f=dp/(dp-dq);result.append([p[k]+f*(q[k]-p[k]) for k in range(2)])
        return result
    targets=[]
    for j in range(16):
        for i in range(16):
            x,y=-10+1.25*i,-10+1.25*j
            a,b,d,e=[x,y],[x+1.25,y],[x,y+1.25],[x+1.25,y+1.25]
            for original in [[a,b,e],[a,e,d]]:
                pieces=[original]
                for loop in outers:
                    next_pieces=[]
                    for poly in pieces:
                        rest=poly
                        for u,v in zip(loop,loop[1:]+loop[:1]):
                            outside=half(rest,u,v,False)
                            if len(outside)>2 and signed_area(outside)>1e-12:next_pieces.append(outside)
                            rest=half(rest,u,v,True)
                            if len(rest)<3:break
                    pieces=next_pieces
                for poly in pieces:
                    for b,d in zip(poly[1:-1],poly[2:]):
                        tri=[poly[0],b,d]
                        if signed_area(tri)>1e-12:targets.append([[x,y,ground(c['terrain'],x,y)] for x,y in tri])
    return targets


def target_overlay(terrain_triangles, expected):
    """Compare all corners of every source/target triangle intersection over the target disk."""
    oracle=disjoint_surface(terrain_triangles);covered=0.;worst=0.;witnesses=0
    for target in expected:
        local=0.
        for t in oracle.candidates(target):
            polygon=clip(t,target)
            area=signed_area(polygon) if len(polygon)>2 else 0
            if area<=1e-12:continue
            local+=area
            for p in polygon:
                worst=max(worst,abs(plane_height(t,p)-plane_height(target,p)));witnesses+=1
        assert abs(local-signed_area(target))<AREA_COVERAGE_TOLERANCE,('target coverage',local,signed_area(target))
        covered+=local
    assert witnesses and worst<POSITION_TOLERANCE,('target height',worst)
    return dict(covered_area=covered,overlay_corner_witnesses=witnesses,max_height_error=worst)


def stairs_checks(c,part,frame):
    s=c['stairs'];pp=points(part,frame);top=upward(part,frame)
    y0=s['origin'][1];width=s['width'];n=s['riser_count']
    rise=(s['end_elevation']-s['start_elevation'])/n
    assert 0<rise<=c['bounds']['max_riser'] and s['tread_depth']>=c['bounds']['min_tread']
    spans=[(y0,y0+s['start_landing'],s['start_elevation'])]
    first=y0+s['start_landing']
    spans.extend((first+i*s['tread_depth'],first+(i+1)*s['tread_depth'],s['start_elevation']+(i+1)*rise) for i in range(n))
    end=first+n*s['tread_depth']
    spans.append((end,end+s['end_landing'],s['end_elevation']))
    expected=[]
    for a,b,z in spans:
        q=[[-width/2,a,z],[width/2,a,z],[width/2,b,z],[-width/2,b,z]]
        expected.extend([[q[0],q[1],q[2]],[q[0],q[2],q[3]]])
    surface=target_overlay(top,expected)
    assert abs(sum(signed_area(t) for t in top)-width*(spans[-1][1]-y0))<AREA_COVERAGE_TOLERANCE
    actual_risers=[]
    for f in part['mesh']['faces'].values():
        q=[pp[str(v)] for v in f['vertices']]
        if max(p[1] for p in q)-min(p[1] for p in q)<POSITION_TOLERANCE and y0+POSITION_TOLERANCE<q[0][1]<spans[-1][1]-POSITION_TOLERANCE:
            actual_risers.append((q[0][1],min(p[2] for p in q),max(p[2] for p in q)))
    expected_risers=[(first+i*s['tread_depth'],s['start_elevation']+i*rise,s['start_elevation']+(i+1)*rise) for i in range(n)]
    assert len(actual_risers)==n,('riser count',actual_risers)
    for actual,expected_riser in zip(sorted(actual_risers),expected_risers):
        assert max(abs(a-b) for a,b in zip(actual,expected_riser))<POSITION_TOLERANCE,('riser dimensions',actual,expected_riser)
    volume=width*sum((b-a)*(z-s['bottom_elevation']) for a,b,z in spans)
    assert abs(audit(part['mesh'])['signed_volume']-volume)<VOLUME_TOLERANCE,('stair volume',volume)
    return dict(surface=surface,riser_count=n,riser_height=rise,tread_depth=s['tread_depth'],
        expected_volume=volume,lower_endpoint=[0,y0,s['start_elevation']],upper_endpoint=[0,spans[-1][1],s['end_elevation']])


def geometry_checks(spec,resolved):
    c=spec['controls'];checks=spec['checks'];audits={k:audit(v['mesh']) for k,v in resolved['parts'].items()}
    assert len(audits)==checks['parts']
    assert all(a['components']==1 and a['boundary_edges']==0 and a['euler_characteristic']==2 and a['signed_volume']>0 for a in audits.values())
    terrain_part,terrain_frame=part_instance(resolved,'terrain');triangles=upward(terrain_part,terrain_frame);oracle=TerrainOracle(triangles)
    exterior=[];outer=[c['grade']['transition'],checks['roadbed']['transition'],checks['excavation']['transition']]
    terrain_vertices=points(terrain_part,terrain_frame).values()
    for j in range(17):
        for i in range(17):
            x,y=-10+i*1.25,-10+j*1.25
            if any(min(p[0] for p in loop)<=x<=max(p[0] for p in loop) and min(p[1] for p in loop)<=y<=max(p[1] for p in loop) for loop in outer):continue
            expected=[x,y,c['terrain']['heights'][j*17+i]]
            assert expected in terrain_vertices,('outside changed',expected)
            exterior.append(expected)
    assert exterior
    outside_surface=target_overlay(triangles,exterior_targets(c,outer))
    earthwork={name:target_overlay(triangles,checks[name]['target_triangles']) for name in ['roadbed','excavation']}
    # Global final displacement is a separate workflow bound, not the per-operation proof.
    displacement=max(abs(p[2]-ground(c['terrain'],p[0],p[1])) for t in triangles for p in t)
    assert displacement<=c['bounds']['max_displacement'],('final displacement',displacement)
    path_part,path_frame=part_instance(resolved,'approach');path_top=upward(path_part,path_frame);a=c['approach']
    path_overlay=conforming_approach(path_top,oracle,a['thickness'])
    y0,y1=a['start'][1],a['end'][1];w0,w1=a['widths']
    outline=[[-w0/2,y0],[w0/2,y0],[w1/2,y1],[-w1/2,y1]]
    path_outline=outline_checks(path_top,outline)
    absolute=max(abs(p[2]-(a['start_height']+(p[1]-y0)/(y1-y0)*(a['end_height']-a['start_height']))) for t in path_top for p in t)
    assert absolute<POSITION_TOLERANCE,('absolute route grade',absolute)
    path_columns=paired_thickness(path_part,path_frame,a['thickness'])
    path_volume=(y1-y0)*(w0+w1)/2*a['thickness']
    assert abs(audits['approach']['signed_volume']-path_volume)<VOLUME_TOLERANCE
    stair_part,stair_frame=part_instance(resolved,'stairs');stair=stairs_checks(c,stair_part,stair_frame)
    assert stair['lower_endpoint']==[0,y1,a['end_height']]
    assert stair['upper_endpoint']==[0,-2.25,c['floor_elevation']]
    assert a['widths'][1]==c['stairs']['width']<=1.3
    # Measure both represented seam edges, not only authored endpoint equations.
    path_points=points(path_part,path_frame).values();stair_points=points(stair_part,stair_frame).values()
    for x in [-w1/2,w1/2]:
        expected=[x,y1,a['end_height']]
        for name,vertices in [('approach',path_points),('stairs',stair_points)]:
            assert min(max(abs(u-v) for u,v in zip(p,expected)) for p in vertices)<POSITION_TOLERANCE,(name,'seam',expected)
    foundation_part,foundation_frame=part_instance(resolved,'foundation');foundation_top=upward(foundation_part,foundation_frame)
    foundation_oracle=disjoint_surface(foundation_top)
    assert max(abs(p[2]-c['floor_elevation']) for t in foundation_top for p in t)<POSITION_TOLERANCE
    foundation_bottom=conforming_approach(downward(foundation_part,foundation_frame),oracle,0)
    for x in [-c['stairs']['width']/2,0,c['stairs']['width']/2]:
        assert abs(foundation_oracle.sample(x,-2.25)-c['floor_elevation'])<POSITION_TOLERANCE
    foundation_volume=signed_area(checks['foundation_outline'])*.5
    assert abs(audits['foundation']['signed_volume']-foundation_volume)<VOLUME_TOLERANCE
    foundation_outline=outline_checks(foundation_top,checks['foundation_outline'])
    drain_part,drain_frame=part_instance(resolved,'drain_lining');drain_top=upward(drain_part,drain_frame);ch=c['channel']
    disjoint_surface(drain_top)
    drain_columns=paired_thickness(drain_part,drain_frame,ch['lining_thickness'])
    drain_overlay=conforming_approach(drain_top,oracle,ch['lining_thickness'])
    expected_drain_volume=(ch['y'][-2]-ch['y'][1])*(ch['x'][-1]-ch['x'][0])*ch['lining_thickness']
    assert abs(audits['drain_lining']['signed_volume']-expected_drain_volume)<VOLUME_TOLERANCE
    center_depths=[ground(c['terrain'],7,y)-oracle.sample(7,y) for y in [ch['y'][1],0,ch['y'][-2]]]
    assert min(center_depths)>0,('channel is not excavated',center_depths)
    wall_part,wall_frame=part_instance(resolved,'wall');wp=points(wall_part,wall_frame);bottom=[];top=upward(wall_part,wall_frame)
    for face in wall_part['mesh']['faces'].values():
        q=[wp[str(v)] for v in face['vertices']]
        if signed_area(q)<-1e-10:
            q.reverse()
            bottom.extend([[q[0],b,d] for b,d in zip(q[1:-1],q[2:])])
    wall_bottom=conforming_approach(bottom,oracle,0)
    w=c['wall'];width=w['thickness'];expected_volume=0.;segments=[]
    for i,(start,end) in enumerate(zip(w['path'],w['path'][1:])):
        z=w['top_elevations'][i];x=start[0];a0,b0=start[1],end[1]
        q=[[x-width/2,a0,z],[x+width/2,a0,z],[x+width/2,b0,z],[x-width/2,b0,z]]
        segment=[[q[0],q[1],q[2]],[q[0],q[2],q[3]]];segments+=segment
        # Integrate the original terrain triangle overlay, independently of wall tessellation.
        for target in segment:
            for terrain_triangle in oracle.candidates(target):
                poly=clip(terrain_triangle,target)
                if len(poly)<3:continue
                for b,d in zip(poly[1:-1],poly[2:]):
                    t=[poly[0],b,d];area=signed_area(t)
                    if area>1e-12:expected_volume+=area*sum(z-plane_height(terrain_triangle,p) for p in t)/3
    wall_top=target_overlay(top,segments)
    assert abs(audits['wall']['signed_volume']-expected_volume)<VOLUME_TOLERANCE,('wall volume',audits['wall']['signed_volume'],expected_volume)
    return dict(part_audits=audits,parts=len(audits),instances=len(resolved['instances']),
        fixed_exterior_grid_vertices=len(exterior),exterior_surface=outside_surface,final_max_displacement=displacement,earthworks=earthwork,
        approach=dict(overlay=path_overlay,outline=path_outline,max_absolute_elevation_error=absolute,paired_columns=path_columns,grade=checks['approach_grade'],expected_volume=path_volume),
        stairs=stair,connections=dict(path_to_lower_landing=True,upper_landing_to_foundation_threshold=True,clear_width=c['stairs']['width'],scope='Static surface seam/dimension checks; not navigation, accessibility, or continuous door-swing certification'),
        foundation=dict(expected_volume=foundation_volume,outline=foundation_outline,bottom_overlay=foundation_bottom),
        drainage=dict(overlay=drain_overlay,paired_columns=drain_columns,expected_volume=expected_drain_volume,center_depths_below_original=center_depths),
        wall=dict(bottom_overlay=wall_bottom,top_overlay=wall_top,expected_volume=expected_volume))


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out',type=Path,required=True);parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode',choices=['reference','gpu','both'],default='both');args=parser.parse_args()
    out=fresh_output(args.out);binary=args.binary.resolve();binary_hash=sha(binary)
    paths=sorted(set(ROOT.glob('crates/**/*.rs'))|set(ROOT.glob('crates/**/*.json'))|set(ROOT.glob('crates/**/*.wgsl'))|set(ROOT.glob('crates/**/*.toml'))|set(ROOT.glob('scripts/*.py'))|{FIXTURE,ROOT/'Cargo.lock',ROOT/'Cargo.toml',ROOT/'rust-toolchain.toml',ROOT/'crates/mesh-cli/assets/viewer.html'})
    hashes={str(p.relative_to(ROOT)):sha(p) for p in paths};controls=json.loads(FIXTURE.read_text());specs={k:recipe(v) for k,v in controls.items()}
    save(out/'authored-controls.json',controls)
    for name,spec in specs.items():save(out/f'{name}.recipe.json',spec)
    save(out/'run-metadata.json',dict(binary_sha256=binary_hash,source_sha256=hashes,mode=args.mode,optimization='paused',
        position_tolerance=POSITION_TOLERANCE,volume_tolerance=VOLUME_TOLERANCE,area_coverage_tolerance=AREA_COVERAGE_TOLERANCE,frozen_before_first_native_request=True))
    modes=['reference','gpu'] if args.mode=='both' else [args.mode];results={};meshes={};assemblies={};exports={}
    try:
        for mode in modes:
            results[mode],meshes[mode],assemblies[mode],exports[mode]=run(binary,out/mode,mode=='reference',specs,check_geometry=geometry_checks,operations=OPERATIONS,request_prefix='access')
        if len(modes)==2:
            assert meshes['reference']==meshes['gpu'],'Mesh/IDs differ'
            assert assemblies['reference']==assemblies['gpu'],'Assemblies differ'
            assert exports['reference']==exports['gpu'],'GLB bytes differ'
        assert sha(binary)==binary_hash,'Binary changed during verification'
        assert {str(p.relative_to(ROOT)):sha(p) for p in paths}==hashes,'Source changed during verification'
        save(out/'summary.json',dict(status='passed',executors=results,exact_cpu_gpu_mesh_ids_assembly_glb=len(modes)==2,binary_sha256=binary_hash,source_sha256=hashes,
            scope='Frozen bounded hillside route, cut/fill, excavated channel, stepped retaining wall and stair/landing connection. Separate solids; no navigation, structural or hydraulic guarantee.'))
        mode='gpu' if 'gpu' in modes else 'reference'
        links=''.join(f'<a target="scene" href="{mode}/{case}/{pose}-viewer.html">{case} {pose}</a> ' for case in specs for pose in ['closed','open'])
        (out/'viewer.html').write_text('<!doctype html><meta charset="utf-8"><title>Hillside entrance</title><style>body{background:#17222c;color:white;font:14px system-ui}a{color:#bde3ff}iframe{width:100%;height:90vh;border:0}</style>'+links+f'<iframe name="scene" src="{mode}/baseline/closed-viewer.html"></iframe>')
        print(json.dumps(dict(status='passed',output=str(out))),flush=True)
    except BaseException as error:
        save(out/'summary.json',dict(status='failed',error=str(error),binary_sha256=binary_hash,source_sha256=hashes,completed_executors=results));raise


if __name__=='__main__':main()
