#!/usr/bin/env python3
"""Bounded CPU-reference building-module trial; never builds the engine."""
import argparse
import hashlib
import json
import re
from pathlib import Path

from check import Client, ROOT, save
from verify_core_primitive_composition import build
from verify_planar_offset_modeling import audit
from verify_environment_cottage import segment_hits, placed_snapshot, write_view


def target(step, role='faces', count=1):
    return dict(source=dict(kind='output', step=step, role=role), entity_kind='face', min_count=count, max_count=count)


def recipe():
    height = dict(parameter='wall_height')
    steps = [dict(name='wall_outline', action=dict(kind='profile', outer=dict(kind='polygon', points=[
        [-2.5, 0], [-1.7, 0], [-1.7, 2.1], [-.7, 2.1], [-.7, 0], [2.5, 0], [2.5, height], [-2.5, height]]),
        holes=[dict(name='window', shape=dict(kind='polygon', points=[[.6, 1], [.6, 2.1], [1.8, 2.1], [1.8, 1]]))])),
        dict(name='wall_solid', action=dict(kind='edit', target=target('wall_outline'), operation=dict(kind='extrude_profile', height=.24))),
        dict(name='wall_upright', action=dict(kind='edit', target=dict(source=dict(kind='face_vertices', query=dict(kind='material', material=0)), entity_kind='vertex', min_count=24, max_count=24),
            operation=dict(kind='transform', matrix=[[1,0,0],[0,0,-1],[0,1,0]], offset=[0,0,0])))]

    assembly=dict(parts=[dict(name='wall',selection='wall_part.faces',pivot=[0,0,0],sockets={})],instances=[dict(name='wall',part='wall',placement=dict(kind='frame',frame=dict(translation=[0,0,0],rotation=[[1,0,0],[0,1,0],[0,0,1]])))])
    def retain(name,material,count):
        steps.append(dict(name=name,action=dict(kind='edit',target=dict(source=dict(kind='query',query=dict(kind='material',material=material)),entity_kind='face',min_count=count,max_count=count),operation=dict(kind='game',edit=dict(kind='set_colors',rgba=[1,1,1,1])))))
    retain('wall_part',0,14)
    def box(name, size, origin, material):
        pivot=[16*len(assembly['parts']),0,0]
        steps.append(dict(name=name, action=dict(kind='game_surface', surface=dict(kind='segmented_box', size=size, divisions=[1,1,1]), origin=[origin[0]+pivot[0],*origin[1:]], material=material)))
        assembly['parts'].append(dict(name=name,selection=('door_part' if name=='door_leaf' else name)+'.faces',pivot=pivot,sockets={}))
        assembly['instances'].append(dict(name=name,part=name,placement=dict(kind='frame',frame=dict(translation=[0,0,0],rotation=[[1,0,0],[0,1,0],[0,0,1]]))))

    box('door_leaf', [.9,.1,2], [-1.2,-.13,1.05], 1)
    steps.append(dict(name='door_panel_border', action=dict(kind='edit', target=dict(source=dict(kind='query', query=dict(kind='face_bounds', min=[14.34,-.181,.04], max=[15.26,-.179,2.06], mode='contained')), entity_kind='face', min_count=1,max_count=1),operation=dict(kind='inset',distance=.1))))
    steps.append(dict(name='door_panel_recess', action=dict(kind='edit', target=target('door_panel_border','cap'), operation=dict(kind='extrude', offset=[0,.025,0]))))
    retain('door_part',1,14)
    for name,x in [('door_left_jamb',-1.75),('door_right_jamb',-.65)]:
        box(name,[.1,.1,2.16],[x,-.27,1.08],2)
    box('door_header',[1.2,.1,.12],[-1.2,-.27,2.16],2)
    box('door_handle',[.055,.10,.12],[-.87,-.225,1.02],3)
    for name,x in [('window_left_jamb',.56),('window_right_jamb',1.84),('window_mullion',1.2)]:
        box(name,[.08,.1,1.1],[x,-.27,1.55],2)
    for name,z in [('window_top',2.14),('window_bottom',.96)]:
        box(name,[1.36,.1,.08],[1.2,-.27,z],2)
    box('window_sill',[1.48,.42,.1],[1.2,-.25,.9],4)
    box('cornice',[5.12,.36,.12],[0,-.12,dict(parameter='wall_height',offset=-.06)],4)
    return dict(version=1, parameters=dict(wall_height=dict(value=3,min=2.8,max=3.6)),steps=steps),assembly


def checks(mesh, snapshot, height):
    wall_ids={fid for fid,f in mesh['faces'].items() if f['material']==0}
    wall=dict(mesh, faces={k:v for k,v in mesh['faces'].items() if k in wall_ids})
    vids={str(v) for f in wall['faces'].values() for v in f['vertices']}
    wall['vertices']={k:v for k,v in mesh['vertices'].items() if k in vids}
    wall['edges']={k:v for k,v in mesh['edges'].items() if all(str(x) in vids for x in v['vertices'])}
    report=audit(wall)
    assert report['boundary_edges']==0 and report['components']==1
    expected_volume=(5*height-1*2.1-1.2*1.1)*.24
    assert abs(report['signed_volume']-expected_volume)<1e-5
    bounds=[[min(p[i] for p in wall['vertices'].values()) for i in range(3)], [max(p[i] for p in wall['vertices'].values()) for i in range(3)]]
    assert max(abs(a-b) for p,q in zip(bounds,[[-2.5,-.24,0],[2.5,0,height]]) for a,b in zip(p,q))<1e-5
    snapshot=dict(snapshot,triangle_faces=['wall:'+fid if fid in wall_ids else 'detail:'+fid for fid in snapshot['triangle_faces']])
    probes=[]
    for x,z,expected in [(-1.2,1,False),(1.0,1.5,False),(1.4,1.5,False),(0,1,True),(-2,1,True),(1.2,2.5,True)]:
        hits=segment_hits(snapshot,[x,-.5,z],[x,.1,z],prefix='wall:')
        assert bool(hits)==expected,(x,z,hits)
        probes.append(dict(x=x,z=z,wall_hit=bool(hits)))
    door=[p for fid,f in mesh['faces'].items() if f['material']==1 for v in f['vertices'] for p in [mesh['vertices'][str(v)]]]
    assert any(abs(p[1]-(-.155))<1e-5 for p in door), 'recess depth'
    return dict(wall=report,wall_bounds=bounds,expected_wall_volume=expected_volume,wall_opening_probes=probes,door_recess_depth=.025)


def main():
    parser=argparse.ArgumentParser();parser.add_argument('--out',required=True);args=parser.parse_args()
    out=Path(args.out).resolve();out.mkdir(exist_ok=False);binary=ROOT/'target/release/mesh-cli'
    brief=dict(units='metres',axes='Z up; front -Y',wall=[5,.24,3],door_opening=[1,2.1],window_opening=[1.2,1.1],editable=dict(wall_height=[3,3.3]),position_tolerance=1e-5,
        required_details=['recessed door panel','door handle and jambs','window frame and mullion','projecting sill','cornice'],policy='Separate detail solids with intentional trim overlaps; no fused structural certification.')
    save(out/'brief.json',brief);program,assembly=recipe();save(out/'program.json',program);save(out/'assembly.json',assembly)
    report=dict(status='running',executor='explicit-reference',binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),optimization='paused',brief=brief,rejections=[],checks={})
    client=Client(binary,out,True,recording_mode='jsonl')
    try:
        caps=client.call(dict(command='capabilities'));assert caps['backend']=='explicit-reference'
        for op in ['append_profile','extrude_profile','transform','inset','extrude','game_surface']:
            try:client.call(dict(command='describe_operation',operation=op))
            except AssertionError:
                response=client.records[-1]['response'];report['rejections'].append(dict(category='discovery',response=response))
        client.call(dict(command='schema'))
        for command in ['export_glb','view','load']:client.call(dict(command='describe_command',command_name=command))
        client.call(build(program,'build',0))
        for label,h in [('baseline',3),('taller',3.3)]:
            if label=='taller':client.call(dict(command='apply',request_id='height-edit',expected_revision=1,commands=[dict(command='set_parameters',values=dict(wall_height=h))]))
            mesh=client.call(dict(command='get_mesh'))['mesh'];save(out/(label+'.mesh.json'),mesh)
            client.call(dict(command='view',path=str(out/(label+'.html'))))
            snapshot=json.loads(re.search(r'id="mesh-data">(.*?)</script>',(out/(label+'.html')).read_text(),re.S).group(1))
            report['checks'][label]=checks(mesh,snapshot,h)
            materials={str(i):dict(base_color=color,metallic=0,roughness=.8,double_sided=False) for i,color in enumerate([[.68,.64,.52,1],[.20,.31,.27,1],[.30,.16,.08,1],[.65,.52,.20,1],[.53,.55,.51,1]])}
            resolved=client.call(dict(command='assemble',assembly=assembly))['assembly']
            write_view(out/(label+'-assembled.html'),placed_snapshot(snapshot,resolved),materials)
            client.call(dict(command='export_assembly_glb',assembly=assembly,path=str(out/(label+'.glb')),options=dict(materials=materials)))
            client.call(dict(command='save',path=str(out/(label+'.native.json'))))
        taller=mesh
        client.call(dict(command='load',expected_revision=2,path=str(out/'baseline.native.json')))
        client.call(dict(command='apply',request_id='reopened-height-edit',expected_revision=1,commands=[dict(command='set_parameters',values=dict(wall_height=3.3))]))
        assert client.call(dict(command='get_mesh'))['mesh']==taller
        report['checks']['native_reopen_then_same_parameter_edit_exact']=True
        report['status']='pass'
    except Exception as error:
        report['status']='blocked';report['error']=str(error)
        if client.records and client.records[-1]['response'].get('ok') is False:
            report['rejections'].append(dict(category='modeling_or_transport',response=client.records[-1]['response']))
        raise
    finally:
        report['command_sequence']=[dict(command=r['request']['command'],request_id=r['request'].get('request_id'),ok=r['response'].get('ok')) for r in client.records]
        report['limitations']=['CPU reference only; GPU not run','Separate solids and intentional trim overlaps; no union or all-parts clearance certificate','No glass pane; window is an aperture','Native reopen checked once; no exhaustive history matrix']
        save(out/'report.json',report);client.close()
    print(json.dumps(dict(output=str(out),status=report['status'])))


if __name__=='__main__':main()
