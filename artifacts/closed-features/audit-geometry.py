#!/usr/bin/env python3
"""Independent boundary-volume, connected topology, feature dimensions and fields.

Algebraic oriented boundary fans integrate volume without the kernel triangulator;
concave outlines and clockwise holes contribute their signed boundary integrals.
Use --output for a fresh alternate report; existing reports are never overwritten.
"""
import argparse
import collections
import hashlib
import json
import math
from pathlib import Path

parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument('directory',type=Path)
parser.add_argument('--output',type=Path)
args=parser.parse_args()
D=args.directory
F=Path(__file__).resolve().parent
output=args.output or D/'independent-geometry.json'
assert not output.exists(),f'Refusing to overwrite retained evidence: {output}'
contract=json.loads((F/'geometry-contract.json').read_text())

def rings(mesh,f):
    starts=[0]+f.get('hole_starts',[])+[len(f['vertices'])]
    return [[mesh['vertices'][str(v)] for v in f['vertices'][lo:hi]] for lo,hi in zip(starts,starts[1:])]

def area(r):
    return sum(a[0]*b[1]-a[1]*b[0] for a,b in zip(r,r[1:]+r[:1]))/2

def volume(mesh):
    total=0.
    for f in mesh['faces'].values():
        for ring in rings(mesh,f):
            a=ring[0]
            for b,c in zip(ring[1:],ring[2:]):
                total+=(a[0]*(b[1]*c[2]-b[2]*c[1])+a[1]*(b[2]*c[0]-b[0]*c[2])+a[2]*(b[0]*c[1]-b[1]*c[0]))/6
    return total

def bounds(points):
    return [[min(p[k] for p in points) for k in range(3)], [max(p[k] for p in points) for k in range(3)]]

def close_bounds(points,lo,hi,label):
    actual=bounds(points)
    assert max(abs(a-b) for row,want in zip(actual,[lo,hi]) for a,b in zip(row,want))<2e-6,(label,actual,[lo,hi])

def topology(mesh):
    incidence=collections.defaultdict(list)
    used=set()
    for ident,f in mesh['faces'].items():
        starts=[0]+f.get('hole_starts',[])+[len(f['vertices'])]
        for lo,hi in zip(starts,starts[1:]):
            ring=f['vertices'][lo:hi]
            assert len(ring)>=3 and len(set(ring))==len(ring)
            for a,b in zip(ring,ring[1:]+ring[:1]):
                assert a!=b
                incidence[tuple(sorted([a,b]))].append((ident,a,b))
                used.update([str(a),str(b)])
    assert used==set(mesh['vertices'])
    adjacency=collections.defaultdict(set)
    for pair,owners in incidence.items():
        assert len(owners)==2 and owners[0][1:]==owners[1][1:][::-1],(pair,owners)
        a,b=owners[0][0],owners[1][0]
        adjacency[a].add(b)
        adjacency[b].add(a)
    assert set(incidence)=={tuple(sorted(e['vertices'])) for e in mesh['edges'].values()}
    seed=next(iter(mesh['faces']))
    found={seed}
    pending=[seed]
    while pending:
        for neighbor in adjacency[pending.pop()]:
            if neighbor not in found:
                found.add(neighbor)
                pending.append(neighbor)
    assert found==set(mesh['faces']),'The wall unit must be one edge-connected solid surface'
    # A polygon with H interior loops contributes 1-H to this cell count.
    chi=len(used)-len(incidence)+sum(1-len(f.get('hole_starts',[])) for f in mesh['faces'].values())
    expected_handles=contract['vent_count']+4
    assert chi==2-2*expected_handles,(chi,expected_handles)
    return dict(edge_count=len(incidence),edge_connected_components=1,oriented_two_face_incidence=True,euler_characteristic=chi,expected_through_handles=expected_handles)

reports=[]
for label,width,spacing,reach in [('default',8,.8,.75),('resized',9,.9,.9)]:
    mesh=json.loads((D/('mesh.json' if label=='default' else 'resized-mesh.json')).read_text())
    roles=json.loads((D/f'roles-gpu-{label}.json').read_text())
    def role(n):
        return [(str(r['entity']['id']),mesh['faces'][str(r['entity']['id'])]) for r in roles[n]['references']]
    def sole(n):
        fs=role(n)
        assert len(fs)==1
        return fs[0]
    topo=topology(mesh)
    close_bounds(list(mesh['vertices'].values()),[-width/2-reach,-3,-1.5],[width/2+reach,3,1.5],label+' body')
    groove_area=2*contract['channel_width']*((width-2)+4)
    rib_area=2*contract['rib_width']*sum(contract['rib_size'])
    hole_area=contract['mount_segments']*contract['mount_radius']**2*math.sin(2*math.pi/contract['mount_segments'])/2
    expected=width*6*3-(width-1)*5*2.5-groove_area*.1-5*.22*2.4*.5+rib_area*.15+2*4.4*reach*.25-4*hole_area*.25
    actual=volume(mesh)
    assert abs(actual-expected)<5e-5,(label,actual,expected)
    for name,z,want in [('channel.floor',1.4,groove_area),('reinforcement.cap',.85,rib_area),('left_flange.top',1.5,4.4*reach-2*hole_area),('right_flange.top',1.5,4.4*reach-2*hole_area)]:
        ident,f=sole(name)
        rs=rings(mesh,f)
        assert all(abs(v[2]-z)<2e-6 for r in rs for v in r)
        assert abs(abs(sum(area(r) for r in rs))-want)<1e-5,(label,name)
        assert all(area(rs[0])*area(hole)<0 for hole in rs[1:]),(name,'hole winding')
    for name,z,sx,sy in [('channel.floor',1.4,width-2+.2,4.2),('reinforcement.cap',.85,5.55,3.55)]:
        _,f=sole(name)
        outer,inner=rings(mesh,f)
        close_bounds(outer,[-sx/2,-sy/2,z],[sx/2,sy/2,z],name+' outer')
        w=contract['channel_width'] if name.startswith('channel') else contract['rib_width']
        close_bounds(inner,[-sx/2+w,-sy/2+w,z],[sx/2-w,sy/2-w,z],name+' inner')
    for name,z in [('channel.island',1.5),('reinforcement.island',1.)]:
        _,f=sole(name)
        rs=rings(mesh,f)
        assert len(rs)==1+contract['vent_count']
        ordered=sorted(rs[1:],key=lambda ring:sum(p[0] for p in ring)/len(ring))
        for i,ring in enumerate(ordered):
            x=(i-2)*spacing
            close_bounds(ring,[x-.11,-1.2,z],[x+.11,1.2,z],name+f' vent {i}')
            assert len(ring)==4 and abs(abs(area(ring))-.22*2.4)<2e-6
            assert area(rs[0])*area(ring)<0
    for side,sign in [('left',-1),('right',1)]:
        ident,f=sole(side+'_flange.top')
        rs=rings(mesh,f)
        assert len(rs)==3
        for ring,y in zip(sorted(rs[1:],key=lambda ring:sum(p[1] for p in ring)/len(ring)),[-1.5,1.5]):
            x=sign*(width/2+.375)
            close_bounds(ring,[x-.25,y-.25,1.5],[x+.25,y+.25,1.5],side+' mounting hole')
            assert len(ring)==contract['mount_segments'] and abs(abs(area(ring))-hole_area)<2e-6
        for vid,uv0,uv1 in zip(f['vertices'],f['corner_uvs'],mesh['game_attributes']['uv1'][ident]):
            x,y,_=mesh['vertices'][str(vid)]
            expected_uv=[sign*x-width/2,sign*y+2.2]
            assert max(abs(uv0[k]-expected_uv[k]) for k in range(2))<2e-6
            assert max(abs(uv0[k]-uv1[k]) for k in range(2))<2e-6
    assert set(mesh['game_attributes']['uv1'])==set(mesh['faces'])==set(mesh['game_attributes']['colors'])
    for ident,f in mesh['faces'].items():
        assert len(f['vertices'])==len(f['corner_uvs'])==len(mesh['game_attributes']['uv1'][ident])==len(mesh['game_attributes']['colors'][ident])
        assert f['material']==0
        assert all(math.isfinite(v) for channel in [f['corner_uvs'],mesh['game_attributes']['uv1'][ident],mesh['game_attributes']['colors'][ident]] for corner in channel for v in corner)
        assert all(max(abs(v-want) for v,want in zip(color,[.18,.24,.32,1]))<1e-7 for color in mesh['game_attributes']['colors'][ident]),'Live component finish must reach every generated corner'
    field_error=0.
    for name in ['channel.floor','channel.island']:
        ident,f=sole(name)
        for vid,uv in zip(f['vertices'],mesh['game_attributes']['uv1'][ident]):
            x,y,_=mesh['vertices'][str(vid)]
            expected_uv=[x+.125*y+.375,.125*x+y+.375]
            field_error=max(field_error,*[abs(uv[k]-expected_uv[k]) for k in range(2)])
    assert field_error<1.5e-5,(label,field_error)
    reports.append(dict(variant=label,expected_volume=expected,actual_volume=actual,volume_error=abs(actual-expected),topology=topo,
        closed_loop_areas_heights_and_bounds=True,retained_vent_dimensions_planes_positions_and_winding=True,
        mount_hole_dimensions_areas_and_positions=True,corner_channel_lengths_exact=True,
        live_component_finish_reaches_all_face_corners=True,flange_metric_uv0_uv1_fields=True,max_top_uv1_field_error=field_error))
report=dict(status='pass',driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),independent_oriented_boundary_volume=True,variants=reports)
with output.open('x') as stream:
    stream.write(json.dumps(report,indent=2)+'\n')
print(json.dumps(report,indent=2))
