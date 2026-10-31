#!/usr/bin/env python3
"""Frozen f64 constructor controls and compact bent-intake acceptance.

No engine geometry/planner code is imported by the coordinate/volume oracle.
The intake is a deliberately separated assembly with declared interface gaps.
"""
import argparse
import copy
import gzip
import hashlib
import json
import math
from pathlib import Path
import subprocess
import sys

from check import ROOT, fresh_output, save
from verify_core_primitive_composition import sha256
from verify_planar_offset_modeling import audit, compare_points, fields, signed_area
from verify_precise_feature_stack import (canonical_mesh, encoded, mesh_bits,
    native_snapshot, published_unchanged, request_sequence, without_allocator)
from verify_precise_profile_solids import export_correspondence
from verify_precise_rounded_detailing import CompactClient, source_overlay
from verify_precise_solid_detailing import closed_vertex_fans, output_records, source_hashes, target
from verify_precise_surface_solids import glb_triangles

TOLERANCE = 2e-6
CHECKPOINT_BUDGET = 64 * 1024 * 1024
CLIENT_RESPONSE_TIMEOUT = 600
CASES = ('revolve', 'hollow-sweep', 'matched-loft', 'open-sweep', 'intake')
COLOR = [.25, .5, .75, 1.]
ROTATE = [[0., 0., 1.], [0., 1., 0.], [-1., 0., 0.]]
GAP = .125


def add(a,b): return [x+y for x,y in zip(a,b)]
def sub(a,b): return [x-y for x,y in zip(a,b)]
def mul(a,s): return [x*s for x in a]
def dot(a,b): return sum(x*y for x,y in zip(a,b))
def cross(a,b): return [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
def unit(a): return mul(a,1/math.sqrt(dot(a,a)))
def transform(p,matrix=ROTATE,offset=(3.125,0.,13.)):
    return [dot(row,p)+d for row,d in zip(matrix,offset)]


def attributes(points):
    return dict(material=3,shading='flat',colors=[COLOR[:] for _ in points],uv1=True)


def circle(radius):
    return [[radius*math.cos(i*math.pi/4),radius*math.sin(i*math.pi/4)] for i in range(8)]


def section(outer,inner):
    return dict(outer=outer,holes=[dict(name='bore',points=list(reversed(inner)))],
                **attributes(outer+inner))


def rectangle(x,y):
    # Four flats and four physical chamfers, retaining eight true corners.
    return [[x,.75*y],[.75*x,y],[-.75*x,y],[-x,.75*y],
            [-x,-.75*y],[-.75*x,-y],[.75*x,-y],[x,-.75*y]]


def sources():
    collar=[[.75,-.75],[1.2,-.75],[1.2,-.125],[.75,-.125]]
    rail=[[-.5,.4],[-.5,0.],[.5,0.],[.5,.4]]
    sections=[section(circle(1.),circle(.75)),
              section(circle(1.125),circle(.875)),
              section(rectangle(1.5,1.),rectangle(1.25,.75))]
    # Constructors validate each append before dependent placement. Author the
    # transition at a separated staging position, then move its whole component.
    for sec in sections:
        for loop in [sec['outer']]+[h['points'] for h in sec['holes']]:
            for point in loop:point[0]+=10.
    plate_outer=[[2.,-2.5],[4.,-2.5],[4.,-1.5],[2.,-1.5]]
    holes=[dict(name='mount_'+str(i),points=[[x-.125,-2.125],[x-.125,-1.875],
             [x+.125,-1.875],[x+.125,-2.125]]) for i,x in enumerate((2.5,3.5))]
    return dict(collar=dict(points=collar,**attributes(collar)),
        elbow=section(circle(1.),circle(.75)),transition=dict(sections=sections),
        rail=dict(points=rail,**attributes(rail)),
        mounting=dict(outer=plate_outer,holes=holes,**attributes(plate_outer+[p for h in holes for p in h['points']])) )


def parameters(changed=False):
    return dict(collar=dict(angle_degrees=360.,segments=24 if changed else 16),
        elbow=dict(path=([[0.,0.,0.],[0.,0.,2.25],[1.25,0.,3.],[3.,0.,3.]] if changed else [[0.,0.,0.],[0.,0.,2.],[1.,0.,3.],[3.,0.,3.]]),up=[0.,1.,0.],cap_ends=True),
        transition=dict(heights=[0.,1.25 if changed else 1.,2.5 if changed else 2.],cap_ends=True),
        rail=dict(path=[[0.,3.,0.],[0.,3.,2.5 if changed else 2.]],up=[0.,1.,0.]),
        mounting=dict(kind='draft',height=.625 if changed else .5,top_offset=0.),
        rail_shell=dict(thickness=.125 if changed else .1,placement='centered'))


def features(case,changed=False):
    s,p=sources(),parameters(changed)
    def constructor(name,kind):
        return dict(name=name,operation=dict(operation=kind,source=s[name],params=p[name]))
    selected={'revolve':['collar'],'hollow-sweep':['elbow'],'matched-loft':['transition'],
              'open-sweep':['rail'],'intake':['collar','elbow','transition','rail','mounting']}[case]
    kinds=dict(collar='revolve',elbow='profile_sweep',transition='loft',rail='open_sweep')
    result=[]
    for name in selected:
        if name=='mounting':
            result.append(dict(name=name,operation=dict(operation='profile_solid',profile=s[name],params=p[name])))
        else: result.append(constructor(name,kinds[name]))
        if name=='transition' and case=='intake':
            result.append(dict(name='transition_place',target=target(name,'faces',64),
                operation=dict(operation='place',params=dict(matrix=ROTATE,offset=[3.125,0.,13.]))))
        if name=='rail' and case=='intake':
            result.append(dict(name='rail_shell',target=target(name,'faces',3),operation=dict(operation='quad_shell',**p['rail_shell'])))
    return result


def commands(case,changed=False,define=False):
    fs=features(case,changed)
    if define: action=dict(action='define',features=fs)
    else:
        edits=[]
        for f in fs:
            kind=f['operation']['operation']
            if kind=='place': continue
            if kind=='quad_shell': edits.append(dict(action='edit_shell',name=f['name'],thickness=f['operation']['thickness']))
            else: edits.append(dict(action='edit_'+kind,name=f['name'],params=f['operation']['params']))
        action=dict(action='edit_batch',edits=edits)
    return [dict(command='precise_feature_stack',action=action)]


def profile_rows(source,heights):
    return [[[x,y,h] for ring in [s['outer']]+[hole['points'] for hole in s['holes']] for x,y in ring]
            for s,h in zip(source,heights)]


def sweep_rows(source,path):
    """Independent planar XZ bend oracle; authored up is exactly world Y.

    This intentionally does not implement the engine's general transported frame.
    All frozen path tangents stay in the XZ plane, so projected up stays constant.
    """
    chords=[unit(sub(b,a)) for a,b in zip(path,path[1:])]
    tangents=[chords[0]]+[unit(add(a,b)) for a,b in zip(chords,chords[1:])]+[chords[-1]]
    loops=[source['outer']]+[h['points'] for h in source['holes']] if 'outer' in source else [source['points']]
    return [[add(o,add(mul(cross([0.,1.,0.],t),x),[0.,y,0.])) for loop in loops for x,y in loop]
            for o,t in zip(path,tangents)]


def flux_triangle(a,b,c): return dot(a,cross(b,c))/6


def row_volume(rows,sizes,capped=True):
    """Divergence integral over independently authored corresponding ring strips.

    Outer loops are CCW, holes CW. Cap fans may have signed holes; their integral
    does not depend on the engine's ear-clipping or cap diagonal choices.
    """
    value=0.;start=0
    for size in sizes:
        for lower,upper in zip(rows,rows[1:]):
            for i in range(size):
                a,b=lower[start+i],lower[start+(i+1)%size]
                c,d=upper[start+(i+1)%size],upper[start+i]
                value+=flux_triangle(a,b,c)+flux_triangle(a,c,d)
        if capped:
            for row,sign in ((rows[0],-1),(rows[-1],1)):
                ring=row[start:start+size]
                value+=sign*sum(flux_triangle(ring[0],b,c) for b,c in zip(ring[1:-1],ring[2:]))
        start+=size
    return value


def loft_volume(sections,heights):
    """Exact Simpson integral of quadratic corresponding-section polygon area."""
    def area(s): return signed_area(s['outer'])+sum(signed_area(h['points']) for h in s['holes'])
    result=0.
    for a,b,z0,z1 in zip(sections,sections[1:],heights,heights[1:]):
        midpoint=copy.deepcopy(a)
        midpoint['outer']=[[(x+y)/2 for x,y in zip(p,q)] for p,q in zip(a['outer'],b['outer'])]
        for h,ha,hb in zip(midpoint['holes'],a['holes'],b['holes']):
            h['points']=[[(x+y)/2 for x,y in zip(p,q)] for p,q in zip(ha['points'],hb['points'])]
        result+=(z1-z0)*(area(a)+4*area(midpoint)+area(b))/6
    return result


def rail_shell_oracle(rows,thickness):
    size=len(rows[0])
    # Shell uses represented triangle incidence (one diagonal endpoint sees both).
    sums=[[0.,0.,0.] for _ in range(2*size)]
    points=rows[0]+rows[1]
    for i in range(size-1):
        quad=[i,i+1,size+i+1,size+i]
        for tri in ((quad[0],quad[1],quad[2]),(quad[0],quad[2],quad[3])):
            n=cross(sub(points[tri[1]],points[tri[0]]),sub(points[tri[2]],points[tri[0]]))
            for j in tri:sums[j]=add(sums[j],n)
    normals=list(map(unit,sums))
    front=[add(q,mul(n,thickness/2)) for q,n in zip(points,normals)]
    back=[add(q,mul(n,-thickness/2)) for q,n in zip(points,normals)]
    triangles=[]
    for i in range(size-1):
        a,b,c,d=i,i+1,size+i+1,size+i
        for tri in ((a,b,c),(a,c,d)):
            triangles.extend(([front[j] for j in tri],[back[j] for j in tri[::-1]]))
    boundary=[(i,i+1) for i in range(size-1)]+[(size+i+1,size+i) for i in range(size-1)]+[(size,0),(size-1,2*size-1)]
    # Preserve the physical source diagonal on both skins and the documented
    # wall split; cyclic reindexing a quad must not silently swap its diagonal.
    for a,b in boundary:
        triangles.extend(([front[b],front[a],back[a]],[front[b],back[a],back[b]]))
    volume=sum(flux_triangle(*tri) for tri in triangles)
    return front+back,volume


def expected(case,changed=False):
    s,p=sources(),parameters(changed);parts={}
    n=p['collar']['segments'];profile=s['collar']['points']
    points=[[r*math.cos(i*2*math.pi/n),r*math.sin(i*2*math.pi/n),z] for i in range(n) for r,z in profile]
    volume=n*math.sin(2*math.pi/n)/6*sum((z1-z0)*(r0*r0+r0*r1+r1*r1) for (r0,z0),(r1,z1) in zip(profile,profile[1:]+profile[:1]))
    parts['collar']=(points,volume,0)
    rows=sweep_rows(s['elbow'],p['elbow']['path'])
    parts['elbow']=([q for row in rows for q in row],row_volume(rows,[8,8]),0)
    rows=profile_rows(s['transition']['sections'],p['transition']['heights'])
    parts['transition']=([q for row in rows for q in row],row_volume(rows,[8,8]),0)
    rail=sweep_rows(s['rail'],p['rail']['path'])
    parts['rail']=([q for row in rail for q in row],None,1)
    if case=='intake':
        points,volume,_=parts['transition'];parts['transition']=([transform(q) for q in points],volume,0)
        points,volume=rail_shell_oracle(rail,p['rail_shell']['thickness']);parts['rail']=(points,volume,2)
        rows=profile_rows([s['mounting']]*2,[0.,p['mounting']['height']])
        volume=loft_volume([s['mounting']]*2,[0.,p['mounting']['height']])
        parts['mounting']=([q for row in rows for q in row],volume,-2)
    names={'revolve':['collar'],'hollow-sweep':['elbow'],'matched-loft':['transition'],'open-sweep':['rail'],'intake':list(parts)}[case]
    return {name:parts[name] for name in names}


def geometry_gate(mesh,case,changed=False,export=False):
    parts=expected(case,changed);report=audit(mesh)
    assert report['components']==len(parts),report
    assert report['boundary_loops']==(1 if case=='open-sweep' else 0),report
    assert report['euler_characteristic']==sum(e for _,_,e in parts.values()),report
    if case!='open-sweep':closed_vertex_fans(mesh)
    points=[p for ps,_,_ in parts.values() for p in ps]
    report['maximum_position_error']=compare_points(mesh,points,TOLERANCE)
    report['bounds']=[[min(p[i] for p in mesh['vertices'].values()),max(p[i] for p in mesh['vertices'].values())] for i in range(3)]
    if case!='open-sweep':
        volume=sum(v for _,v,_ in parts.values());error=abs(report['signed_volume']-volume)
        if not export:assert error<TOLERANCE,(report,volume,error)
        report.update(expected_signed_volume=volume,absolute_volume_error=error,volume_gate_passed=error<TOLERANCE)
    if case in ('matched-loft','intake'):
        sections=sources()['transition']['sections'];heights=parameters(changed)['transition']['heights']
        smooth=loft_volume(sections,heights);represented=expected('matched-loft',changed)['transition'][1]
        report.update(smooth_loft_volume_diagnostic=smooth,represented_minus_smooth_loft_volume=represented-smooth)
    if not export:fields(mesh)
    return report


def continuity_gate(changed=False):
    """Authored interface matching at separate parts, with fixed physical gaps."""
    s,p=sources(),parameters(changed);end=sweep_rows(s['elbow'],p['elbow']['path'])[-1]
    start=[transform(q) for q in profile_rows(s['transition']['sections'],p['transition']['heights'])[0]]
    assert len(end)==len(start)
    # The loft uses exactly the sweep's outer and hole coordinates, translated.
    assert max(abs((b-a)-(GAP if i==0 else 0.)) for arow,brow in zip(end,start) for i,(a,b) in enumerate(zip(arow,brow)))<1e-14
    return dict(joined=False,components=5,interface_gap=GAP,elbow_transition_matched_rings=True,
                collar_elbow_bore_radius=.75,collar_elbow_axial_gap=GAP,
                note='collar, elbow, transition, rail shell and mounting plate remain separate components')


def final_outputs(case):
    return {'revolve':{'collar':'collar'},'hollow-sweep':{'elbow':'elbow'},
        'matched-loft':{'transition':'transition'},'open-sweep':{'rail':'rail'},
        'intake':{'collar':'collar','elbow':'elbow','transition':'transition_place',
                  'rail':'rail_shell','mounting':'mounting'}}[case]


def named_geometry_gate(mesh,outputs,case,changed=False):
    """Check each final component independently; volume errors cannot cancel."""
    reports={}
    for part,output in final_outputs(case).items():
        selected=outputs[output+'.faces']['entities']
        assert all(e['kind']=='face' for e in selected)
        faces={str(e['id']):mesh['faces'][str(e['id'])] for e in selected}
        vertices={str(v) for f in faces.values() for v in f['vertices']}
        pairs={tuple(sorted((str(a),str(b)))) for f in faces.values()
               for a,b in zip(f['vertices'],f['vertices'][1:]+f['vertices'][:1])}
        component=dict(vertices={v:mesh['vertices'][v] for v in vertices},faces=faces,
            edges={k:e for k,e in mesh['edges'].items() if tuple(sorted(str(v) for v in e['vertices'])) in pairs},
            game_attributes={name:{k:values[k] for k in faces} for name,values in mesh['game_attributes'].items()})
        report=audit(component);points,volume,euler=expected(case,changed)[part]
        assert report['components']==1 and report['euler_characteristic']==euler,(part,report)
        assert report['boundary_loops']==(1 if volume is None else 0),(part,report)
        report['maximum_position_error']=compare_points(component,points,TOLERANCE)
        if volume is not None:
            closed_vertex_fans(component)
            error=abs(report['signed_volume']-volume)
            assert error<TOLERANCE,(part,report,volume,error)
            report.update(expected_signed_volume=volume,absolute_volume_error=error,volume_gate_passed=True)
        fields(component);reports[part]=report
    return reports


def role_gate(mesh,outputs):
    coverage=set()
    for selection in outputs.values():
        entries=[(e['kind'],str(e['id'])) for e in selection['entities']]
        assert len(entries)==len(set(entries))
        for kind,key in entries:
            assert key in mesh[dict(vertex='vertices',edge='edges',face='faces')[kind]]
            if kind=='face':coverage.add(key)
    assert coverage==set(mesh['faces'])
    return output_records(mesh,outputs)


def rejected_actions(case):
    fs=features(case,True);result=[]
    for f in fs:
        name,op=f['name'],f['operation'];kind=op['operation']
        if kind not in ('revolve','profile_sweep','loft','open_sweep'):continue
        params=copy.deepcopy(op['params'])
        if kind=='revolve':params['segments']=2
        elif kind=='loft':params['heights'][1]=params['heights'][0]
        else:params['path'][1]=params['path'][0][:]
        result.append((name,dict(action='edit_'+kind,name=name,params=params)))
    if len(result)>1:
        valid=commands(case,False)[0]['action']['edits'][0]
        invalid=next(action for name,action in result if name!=valid['name'])
        result.append(('coupled-batch',dict(action='edit_batch',edits=[valid,invalid])))
    return result


def snapshot(client,folder=None):
    """Read-only published content; deliberately excludes native history/ledger."""
    current=client.call(dict(command='precise_get_mesh'))
    inspection=client.call(dict(command='precise_inspect'))
    revision=current['revision']
    assert inspection['revision']==revision
    features=client.call(dict(command='precise_inspect_features',expected_revision=revision))
    assert features['revision']==revision and not features['published']
    return dict(revision=revision,mesh=mesh_bits(current['mesh']),inspection=inspection,
                features=features['report'])


def content_unchanged(before,after):
    """Compare published mesh, controls, outputs, selections and revision exactly."""
    assert encoded(before)==encoded(after),'published content changed'


def native_check_snapshot(client,folder):
    path=folder/'native-check.precise.json'
    state=native_snapshot(client,path);path.unlink()
    return state


def export_gate(client,folder,revision,mesh,outputs,case,changed):
    path=folder/'model.glb'
    # Use one final output per component; overlapping constructor/place roles are
    # intentionally collapsed by the target union and cardinality checked.
    names=list(final_outputs(case).values())
    targets=[target(name,'faces',len(outputs[name+'.faces']['entities'])) for name in names]
    export_target=(targets[0] if len(targets)==1 else dict(source=dict(kind='union',targets=targets),
        entity_kind='face',min_count=len(mesh['faces']),max_count=len(mesh['faces'])))
    client.call(dict(command='precise_export_glb',expected_revision=revision,path=str(path),
        target=export_target,
        placement=[0.,0.,0.],max_world_error=TOLERANCE))
    triangles=glb_triangles(path);report=export_correspondence(triangles,mesh)
    vertices={};faces={};pairs=set()
    for i,tri in enumerate(triangles):
        ids=[]
        for q in tri:
            matches=[k for k,p in mesh['vertices'].items() if max(abs(a-b) for a,b in zip(p,q))<=TOLERANCE]
            assert len(matches)==1
            k=matches[0];vertices[k]=q;ids.append(k)
        faces[str(i)]=dict(vertices=ids,corner_uvs=[[0,0],[1,0],[0,1]])
        pairs.update(tuple(sorted(edge)) for edge in zip(ids,ids[1:]+ids[:1]))
    decoded=dict(vertices=vertices,faces=faces,edges={str(i):dict(vertices=list(pair)) for i,pair in enumerate(sorted(pairs))})
    report.update(geometry_gate(decoded,case,changed,export=True))
    report['export_volume_is_diagnostic']=True
    return report,sha256(path)


def run_case(binary,folder,reference,case):
    folder.mkdir();client=CompactClient(binary,folder,reference,response_timeout=CLIENT_RESPONSE_TIMEOUT)
    report=dict(status='running',stages={});paired={};states={};roles={};source=None;failure=None
    try:
        caps=client.call(dict(command='capabilities'));backend=caps['backend']
        assert (backend=='explicit-reference')==reference
        if not reference:assert caps['adapter']
        report.update(backend=backend,adapter=caps['adapter'])
        client.call(dict(command='precise_begin',expected_revision=0))
        for op in ('precise_revolve','precise_profile_sweep','precise_loft','precise_open_sweep'):
            discovery=client.call(dict(command='describe_operation',operation=op))
            save(folder/(op+'.discovery.json'),discovery)
        if case!='intake':
            feature=features(case)[0];operation=feature['operation']
            before=snapshot(client,folder)
            direct=client.call(dict(command='precise_prepare',request_id='direct-preview',expected_revision=0,
                commands=[dict(command='precise_'+operation['operation'],source=operation['source'],
                               params=operation['params'],output_prefix='direct')]))
            geometry_gate(direct['preview']['mesh'],case)
            client.call(dict(command='precise_discard',token=direct['token']))
            content_unchanged(before,snapshot(client,folder))
        for label,changed,rev in (('baseline',False,1),('changed',True,2),('returned',False,5)):
            stage=folder/label;stage.mkdir()
            request=dict(command='precise_apply',request_id=label,expected_revision=rev-1,
                         commands=commands(case,changed,define=label=='baseline'))
            before=snapshot(client,folder)
            preview=client.call(dict(request,command='precise_prepare'))
            geometry_gate(preview['preview']['mesh'],case,changed)
            named_geometry_gate(preview['preview']['mesh'],preview['preview']['outputs'],case,changed)
            content_unchanged(before,snapshot(client,folder))
            if label=='changed':receipt=client.call(dict(command='precise_commit',token=preview['token']))
            else:
                client.call(dict(command='precise_discard',token=preview['token']))
                client.call(dict(command='precise_commit',token=preview['token']),ok=False)
                content_unchanged(before,snapshot(client,folder));receipt=client.call(request)
            assert receipt['current_revision']==rev
            assert [p['program_step'] for p in receipt['receipt']['provenance']]==['$base']+[f['name'] for f in features(case,changed)]
            assert all(p['backend']==backend for p in receipt['receipt']['provenance'])
            before=snapshot(client,folder);assert client.call(request)['receipt']['replayed']
            content_unchanged(before,snapshot(client,folder))
            path=stage/'model.precise.json';state=native_snapshot(client,path)
            assert path.stat().st_size<=CHECKPOINT_BUDGET
            assert 'precise_constructors_v1' in state['required_capabilities']
            stack=state['content']['feature_stack'];assert stack['features']==features(case,changed)
            if source is None:source=stack['source']
            assert stack['source']==source
            mesh=client.call(dict(command='precise_get_mesh'))['mesh'];assert mesh_bits(mesh)==mesh_bits(state['content']['mesh'])
            inspection=client.call(dict(command='precise_inspect_features',expected_revision=rev))
            assert inspection['executor']=='cpu_inspection' and not inspection['published']
            assert inspection['report']['features']==features(case,changed)
            roles[label]=role_gate(mesh,state['content']['outputs'])
            export,glb_hash=export_gate(client,stage,rev,mesh,state['content']['outputs'],case,changed)
            report['stages'][label]=dict(geometry=geometry_gate(mesh,case,changed),
                parts=named_geometry_gate(mesh,state['content']['outputs'],case,changed),
                export=export,checkpoint_bytes=path.stat().st_size)
            if case=='intake':report['stages'][label]['assembly']=continuity_gate(changed)
            states[label]=state;paired[label]=dict(mesh=mesh_bits(mesh),outputs=roles[label],glb_sha256=glb_hash)
            if label=='changed':
                before=snapshot(client,folder);report['rejections']=[]
                for name,action in rejected_actions(case):
                    for mode in ('precise_apply','precise_prepare'):
                        native_before=(native_check_snapshot(client,folder)
                            if name=='coupled-batch' and mode=='precise_apply' else None)
                        rejected=client.call(dict(command=mode,request_id=name+mode,expected_revision=rev,
                            commands=[dict(command='precise_feature_stack',action=action)]),ok=False)
                        diagnostic=rejected['diagnostic']
                        while diagnostic.get('cause'):diagnostic=diagnostic['cause']
                        assert diagnostic['code'] in ('invalid_geometry','unsupported_operation'),rejected
                        report['rejections'].append(dict(name=name,mode=mode,diagnostic=diagnostic))
                        content_unchanged(before,snapshot(client,folder))
                        if native_before is not None:
                            published_unchanged(native_before,native_check_snapshot(client,folder))
                            report['full_native_atomic_batch']=dict(name=name,mode=mode,
                                scope='retained history, request ledger and published content; allocator may reserve IDs')
                client.call(dict(command='precise_load',expected_revision=rev,path=str(path)))
                assert encoded(state)==encoded(native_check_snapshot(client,folder))
                client.call(dict(command='precise_undo',expected_revision=2))
                assert without_allocator(mesh_bits(client.call(dict(command='precise_get_mesh'))['mesh']))==without_allocator(mesh_bits(states['baseline']['content']['mesh']))
                client.call(dict(command='precise_redo',expected_revision=3))
                assert without_allocator(mesh_bits(client.call(dict(command='precise_get_mesh'))['mesh']))==without_allocator(mesh_bits(mesh))
            if label in ('baseline','returned'):
                client.call(dict(command='precise_load',expected_revision=rev,path=str(path)))
                reopened=folder/'reopened.precise.json';native_snapshot(client,reopened)
                assert reopened.read_bytes()==path.read_bytes();reopened.unlink()
            with path.open('rb') as original,path.with_suffix('.json.gz').open('wb') as sink:
                with gzip.GzipFile(filename='',mode='wb',fileobj=sink,mtime=0) as compressed:
                    compressed.write(original.read())
            path.unlink()
        assert canonical_mesh(states['baseline']['content']['mesh'])==canonical_mesh(states['returned']['content']['mesh'])
        assert roles['baseline']==roles['returned']
        paired.update(source=source,requests=request_sequence(client.records,folder))
        report.update(status='passed',private_prepare_discard=True,prepare_commit=True,replay=True,
            atomic_rejections=True,native_reopen=True,undo_redo=True,baseline_return_exact=True,
            immediate_unchanged_scope='read-only mesh, revision, outputs, selections, feature controls/source summary and undo/redo availability; excludes native history/ledger',
            full_native_scope=dict(states='baseline/changed/returned save/load/reopen',immutable_source_compared=True,
                coupled_invalid_batch_history_ledger_compared=case=='intake'))
        if case=='intake':report['assembly']=continuity_gate(True)
        return report,paired
    except BaseException as error:
        failure=error
        report.update(status='failed',error=str(error) or type(error).__name__);raise
    finally:
        try:
            try:client.close()
            except BaseException as error:
                if failure is None:raise
                report['shutdown_error']=str(error) or type(error).__name__
        finally:save(folder/'report.json',report)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--mode',choices=('reference','gpu','both'),default='both')
    parser.add_argument('--case',choices=CASES,action='append',dest='cases')
    args=parser.parse_args();out=fresh_output(args.out);binary=args.binary.resolve()
    binary_hash=sha256(binary);sources_hash=source_hashes();source_overlay(out,sources_hash)
    controls=dict(sources=sources(),baseline=parameters(),changed=parameters(True),interface_gap=GAP)
    save(out/'frozen-controls.json',controls)
    save(out/'metadata.json',dict(binary_sha256=binary_hash,source_sha256=sources_hash,
        controls_sha256=hashlib.sha256(encoded(controls).encode()).hexdigest(),invocation=sys.argv,
        optimization='paused',position_and_volume_tolerance=TOLERANCE,checkpoint_budget=CHECKPOINT_BUDGET,
        client_response_timeout_seconds=CLIENT_RESPONSE_TIMEOUT,
        retained_checkpoint_encoding='gzip; decode to a fresh path before precise_load',binary_copy_retained=False))
    reports={};paired={};errors={}
    for mode in (('reference','gpu') if args.mode=='both' else (args.mode,)):
        reports[mode]={};paired[mode]={};(out/mode).mkdir()
        try:
            for case in args.cases or CASES:
                reports[mode][case],paired[mode][case]=run_case(binary,out/mode/case,mode=='reference',case)
                print(mode+' '+case+': passed',flush=True)
        except BaseException as error:errors[mode]=str(error) or type(error).__name__
    try:
        assert not errors,errors
        if args.mode=='both':assert paired['reference']==paired['gpu'],'CPU/actual-GPU exact mismatch'
        assert sha256(binary)==binary_hash,'executable changed during workflow'
        assert source_hashes()==sources_hash,'sources changed during workflow'
        save(out/'summary.json',dict(status='passed',acceptance_complete=True,exact_cpu_gpu=args.mode=='both',reports=reports))
    except BaseException as error:
        save(out/'summary.json',dict(status='failed',acceptance_complete=False,error=str(error),mode_errors=errors,completed=reports));raise


if __name__=='__main__':main()
