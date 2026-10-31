"""Frozen precise connection fixtures and independent represented-surface oracle."""
import copy
from functools import lru_cache
import gzip
import hashlib
import json
import math
from pathlib import Path
import tarfile

import verify_precise_constructors as original
from check import ROOT
from verify_planar_offset_modeling import audit, compare_points, fields
from verify_precise_feature_stack import canonical_mesh, encoded, float_bits
from verify_precise_solid_detailing import closed_vertex_fans

TOLERANCE = original.TOLERANCE
CHECKPOINT_BUDGET = original.CHECKPOINT_BUDGET
CLIENT_RESPONSE_TIMEOUT = original.CLIENT_RESPONSE_TIMEOUT
ORIGINAL = ROOT/'artifacts/precise-constructors'
CONTROLS_SHA256 = '2c69415ff2e548f54f769cc9122a47e873d26ea362b5d8ff77dc031a7dadd3fe'
ARCHIVE_SHA256 = '9d1149f9f490e89fb7ca6384aea841958f793bb79908571cf35f9e0344a4c5c1'
CASES = ('annular-cap', 'resample-bridge', 'stitch', 'intake')


def frozen_original():
    data=(ORIGINAL/'frozen-controls.json').read_bytes()
    assert hashlib.sha256(data).hexdigest()==CONTROLS_SHA256
    controls=json.loads(data)
    assert controls==dict(sources=original.sources(),baseline=original.parameters(),
        changed=original.parameters(True),interface_gap=original.GAP)
    assert TOLERANCE==2e-6 and CHECKPOINT_BUDGET==64*1024*1024
    return controls


@lru_cache(maxsize=2)
def retained_original(changed=False):
    frozen_original()
    archive=ORIGINAL/'workflow-evidence.tar.gz'
    assert hashlib.sha256(archive.read_bytes()).hexdigest()==ARCHIVE_SHA256
    member='accepted/gpu/intake/'+('changed' if changed else 'baseline')+'/model.precise.json.gz'
    index=json.loads((ORIGINAL/'workflow-evidence-index.json').read_text())
    expected=next(e['sha256'] for e in index['entries'] if e['member']==member)
    with tarfile.open(archive,'r:gz') as stream:
        data=stream.extractfile(member).read()
    assert hashlib.sha256(data).hexdigest()==expected
    content=json.loads(gzip.decompress(data))['payload']['content']
    return dict(mesh=content['mesh'],outputs=content['outputs'])


def target(step,role,kind='face',minimum=1,maximum=None):
    return dict(source=dict(kind='output',step=step,role=role),entity_kind=kind,
                min_count=minimum,max_count=minimum if maximum is None else maximum)


def union(targets,kind,minimum,maximum=None):
    if len(targets)==1:return targets[0]
    return dict(source=dict(kind='union',targets=targets),entity_kind=kind,
                min_count=minimum,max_count=minimum if maximum is None else maximum)


def edges(step,roles,counts):
    targets=[target(step,'edges.'+role,'edge',minimum,maximum)
             for role,(minimum,maximum) in zip(roles,counts)]
    return union(targets,'edge',sum(c[0] for c in counts),sum(c[1] for c in counts))


def connection(name,kind,first,params,second=None):
    operation=dict(operation=kind,params=params)
    if second is not None:operation['second']=second
    return dict(name=name,target=first,operation=operation)


def bridge_params(first,second):
    return dict(first_anchors=first,second_anchors=second,seam_offsets=[0]*len(first),
                material=3,shading='flat')


ANCHORS = dict(collar=[[1.2,0.,-.125],[.75,0.,-.125]],
    elbow_in=[[1.,0.,0.],[.75,0.,0.]],
    elbow_out=[[3.,0.,2.],[3.,0.,2.25]],
    transition_in=[[3.125,0.,2.],[3.125,0.,2.25]])


def intake_features(changed=False):
    frozen_original()
    source=original.features('intake',changed)
    opening=union([target('collar','surfaces.edge_2',minimum=16,maximum=24),
        target('elbow','start_cap',minimum=16),target('elbow','end_cap',minimum=16),
        target('transition','start_cap',minimum=16)],'face',64,72)
    new=[connection('ports','open_boundary',opening,{}),
        connection('refine','resample_boundary',edges('ports',['boundary_2','boundary_3'],[(8,8)]*2),
            dict(anchors=ANCHORS['elbow_in'],count=24 if changed else 16)),
        connection('inlet_join','bridge_loops',edges('ports',['boundary_0','boundary_1'],[(16,24)]*2),
            bridge_params(ANCHORS['collar'],ANCHORS['elbow_in']),
            edges('refine',['loop_0','loop_1'],[(16,24)]*2)),
        connection('outlet_join','bridge_loops',edges('ports',['boundary_4','boundary_5'],[(8,8)]*2),
            bridge_params(ANCHORS['elbow_out'],ANCHORS['transition_in']),
            edges('ports',['boundary_6','boundary_7'],[(8,8)]*2))]
    # Supports retain their exact original definitions, after joining the duct.
    return copy.deepcopy(source[:4]+new+source[4:])


def square_profile(holes=True):
    outer=[[0.,0.],[2.,0.],[2.,2.],[0.,2.]]
    inner=[[.5,.5],[.5,1.5],[1.5,1.5],[1.5,.5]]
    return dict(outer=outer,holes=[dict(name='bore',points=inner)] if holes else [],
                **original.attributes(outer+(inner if holes else [])))


def tube(name,z0,z1,holes=True,capped=True):
    return dict(name=name,operation=dict(operation='profile_sweep',source=square_profile(holes),
        params=dict(path=[[0.,0.,z0],[0.,0.,z1]],up=[0.,1.,0.],cap_ends=capped)))


def features(case,changed=False):
    if case=='intake':return intake_features(changed)
    cap_params=lambda anchors:dict(anchors=anchors,material=3,shading='flat')
    if case=='annular-cap':
        return [tube('tube',0.,2.5 if changed else 2.),
            connection('port','open_boundary',target('tube','start_cap',minimum=8),{}),
            connection('cap','cap_boundary',edges('port',['boundary_0','boundary_1'],[(4,4)]*2),
                cap_params([[0.,0.,0.],[.5,.5,0.]]))]
    if case=='resample-bridge':
        n=12 if changed else 8
        return [tube('lower',0.,1.),tube('upper',1.25,2.25),
            connection('ports','open_boundary',union([target('lower','end_cap',minimum=8),
                target('upper','start_cap',minimum=8)],'face',16),{}),
            connection('refine','resample_boundary',edges('ports',['boundary_'+str(i) for i in range(4)],[(4,4)]*4),
                dict(anchors=[[0.,0.,1.],[.5,.5,1.],[0.,0.,1.25],[.5,.5,1.25]],count=n)),
            connection('join','bridge_loops',edges('refine',['loop_0','loop_1'],[(8,12)]*2),
                bridge_params([[0.,0.,1.],[.5,.5,1.]],[[0.,0.,1.25],[.5,.5,1.25]]),
                edges('refine',['loop_2','loop_3'],[(8,12)]*2))]
    assert case=='stitch'
    return [tube('lower',0.,1.03125 if changed else 1.,False,False),tube('upper',1.125,2.125,False,False),
        connection('seam','stitch_loops',target('lower','edges.end','edge',4),
            dict(first_anchors=[[0.,0.,1.03125 if changed else 1.]],second_anchors=[[0.,0.,1.125]],seam_offsets=[0],
                 placement='midpoint',max_displacement=.125),
            target('upper','edges.start','edge',4)),
        connection('lower_cap','cap_boundary',target('lower','edges.start','edge',4),cap_params([[0.,0.,0.]])),
        connection('upper_cap','cap_boundary',target('upper','edges.end','edge',4),cap_params([[0.,0.,2.125]]))]


def commands(case,changed=False,define=False):
    if define:action=dict(action='define',features=features(case,changed))
    elif case=='intake':
        edits=original.commands('intake',changed)[0]['action']['edits']
        edits+= [dict(action='edit_resample_boundary',name='refine',params=dict(
            anchors=ANCHORS['elbow_in'],count=24 if changed else 16))]
        action=dict(action='edit_batch',edits=edits)
    elif case=='annular-cap':action=dict(action='edit_profile_sweep',name='tube',params=features(case,changed)[0]['operation']['params'])
    elif case=='resample-bridge':action=dict(action='edit_resample_boundary',name='refine',params=features(case,changed)[3]['operation']['params'])
    else:action=dict(action='edit_batch',edits=[
        dict(action='edit_profile_sweep',name='lower',params=features(case,changed)[0]['operation']['params']),
        dict(action='edit_stitch_loops',name='seam',params=features(case,changed)[2]['operation']['params'])])
    return [dict(command='precise_feature_stack',action=action)]


def subdivide(ring,count):
    assert count%len(ring)==0
    factor=count//len(ring)
    return [[a[k]+(b[k]-a[k])*(j/factor) for k in range(len(a))]
            for a,b in zip(ring,ring[1:]+ring[:1]) for j in range(factor)]


def connectors(changed=False):
    n=24 if changed else 16
    collar=[[[r*math.cos(i*2*math.pi/n),r*math.sin(i*2*math.pi/n),-.125]
             for i in range(n)] for r in (1.2,.75)]
    inlet=[[[x,y,0.] for x,y in subdivide(original.circle(r),n)] for r in (1.,.75)]
    end=original.sweep_rows(original.sources()['elbow'],original.parameters(changed)['elbow']['path'])[-1]
    placed=[original.transform(p) for p in original.profile_rows(original.sources()['transition']['sections'],
        original.parameters(changed)['transition']['heights'])[0]]
    # Standard oriented strip rows: outer CCW and inner CW, matching declared
    # physical ZeroTwo diagonals after the model's second-loop reversal.
    return dict(inlet=[collar[0]+collar[1][::-1],inlet[0]+inlet[1][::-1]],outlet=[end,placed])


def expected(case,changed=False):
    if case=='intake':
        parts=original.expected('intake',changed)
        count=24 if changed else 16
        added=[]
        for r in (1.,.75):
            corners=original.circle(r);samples=subdivide(corners,count)
            factor=count//8
            added += [[x,y,0.] for i,(x,y) in enumerate(samples) if i%factor]
        points=[p for ps,_,_ in parts.values() for p in ps]+added
        volumes={name:original.row_volume(rows,[len(rows[0])//2]*2) for name,rows in connectors(changed).items()}
        return dict(points=points,volume=sum(v for _,v,_ in parts.values())+sum(volumes.values()),
            components=3,euler=0,connector_volumes=volumes)
    source=square_profile(case!='stitch')
    loops=[source['outer']]+[h['points'] for h in source['holes']]
    if case=='annular-cap':heights=[0.,2.5 if changed else 2.];count=None
    elif case=='stitch':heights=[0.,1.078125 if changed else 1.0625,2.125];count=None
    else:heights=[0.,1.,1.25,2.25];count=12 if changed else 8
    points=[]
    for z in heights:
        for loop in loops:
            row=subdivide(loop,count) if count and z in (1.,1.25) else loop
            points += [[x,y,z] for x,y in row]
    return dict(points=points,volume=(4. if case=='stitch' else 3.)*heights[-1],components=1,euler=2 if case=='stitch' else 0)


def geometry_gate(mesh,case,changed=False,export=False):
    spec=expected(case,changed);report=audit(mesh)
    assert report['components']==spec['components'] and report['boundary_edges']==0,report
    assert report['euler_characteristic']==spec['euler'],report
    closed_vertex_fans(mesh)
    report['maximum_position_error']=compare_points(mesh,spec['points'],TOLERANCE)
    error=abs(report['signed_volume']-spec['volume'])
    if not export:assert error<TOLERANCE,(report,spec['volume'],error)
    report.update(expected_signed_volume=spec['volume'],absolute_volume_error=error,
        volume_gate_passed=error<TOLERANCE,exported_volume_is_diagnostic=export)
    if not export:
        fields(mesh)
        assert all(f.get('shading','flat')=='flat' for f in mesh['faces'].values())
        assert all(e.get('crease',0)==0 for e in mesh['edges'].values())
    return report


def selected_mesh(mesh,owners):
    owners={str(o) for o in owners}
    faces={k:f for k,f in mesh['faces'].items() if k in owners}
    vertices={str(v) for f in faces.values() for v in f['vertices']}
    pairs={tuple(sorted((str(a),str(b)))) for f in faces.values()
           for a,b in zip(f['vertices'],f['vertices'][1:]+f['vertices'][:1])}
    return dict(vertices={v:mesh['vertices'][v] for v in vertices},faces=faces,
        edges={k:e for k,e in mesh['edges'].items() if tuple(sorted(str(v) for v in e['vertices'])) in pairs},
        game_attributes={name:{k:values[k] for k in owners if k in values}
                         for name,values in mesh.get('game_attributes',{}).items()})


def members(outputs,*names):
    result=set()
    for name in names:
        selection=outputs[name]
        assert all(e['kind']=='face' for e in selection['entities'])
        result.update(str(e['id']) for e in selection['entities'])
    return result


def face_triangles(mesh,owners):
    for owner in owners:
        face=mesh['faces'][str(owner)];ids=face['vertices']
        assert len(ids) in (3,4) and not face.get('hole_starts')
        indices=((0,1,2),) if len(ids)==3 else (((0,1,3),(1,2,3))
            if face.get('quad_diagonal')=='one_three' else ((0,1,2),(0,2,3)))
        for corners in indices:
            yield dict(owner=str(owner),points=[mesh['vertices'][str(ids[i])] for i in corners],
                uv0=[face['corner_uvs'][i] for i in corners],material=face['material'],
                shading=face.get('shading','flat'),channels={name:[values[str(owner)][i] for i in corners]
                    for name,values in mesh.get('game_attributes',{}).items() if str(owner) in values})


def barycentric(point,triangle):
    a,b,c=triangle;u=original.sub(b,a);v=original.sub(c,a);w=original.sub(point,a)
    normal=original.cross(u,v);length=math.sqrt(original.dot(normal,normal))
    assert length>0
    if abs(original.dot(w,normal))/length>TOLERANCE:return None
    uu,vv,uv=original.dot(u,u),original.dot(v,v),original.dot(u,v)
    wu,wv=original.dot(w,u),original.dot(w,v);denominator=uu*vv-uv*uv
    if denominator<=0:return None
    x=(wu*vv-wv*uv)/denominator;y=(wv*uu-wu*uv)/denominator
    weights=[1-x-y,x,y]
    return weights if min(weights)>=-1e-10 else None


def triangle_area(points):
    n=original.cross(original.sub(points[1],points[0]),original.sub(points[2],points[0]))
    return math.sqrt(original.dot(n,n))/2


def surface_coverage(actual,parents,with_mapping=False):
    """Oriented coverage and field interpolation on frozen represented triangles.

    Parent triangles come from the retained original accepted source, not the
    current connection planner. Every positive-area child belongs to one parent.
    A split crossing a warped quad's physical diagonal fails this classification.
    """
    covered=[0.]*len(parents);worst_uv=0.;mapping={}
    for child in actual:
        matches=[]
        for index,parent in enumerate(parents):
            weights=[barycentric(point,parent['points']) for point in child['points']]
            if all(w is not None for w in weights):matches.append((index,parent,weights))
        assert len(matches)==1,('source facet left/overlapped its original triangle',child,len(matches))
        index,parent,weights=matches[0]
        if child['owner'] in mapping:assert mapping[child['owner']]==parent['owner']
        mapping[child['owner']]=parent['owner']
        assert child['material']==parent['material'] and child['shading']==parent['shading']
        assert set(child['channels'])==set(parent['channels'])
        pa,pb,pc=parent['points'];ca,cb,cc=child['points']
        pn=original.cross(original.sub(pb,pa),original.sub(pc,pa))
        cn=original.cross(original.sub(cb,ca),original.sub(cc,ca))
        assert original.dot(pn,cn)>0,'source child winding reversed'
        covered[index]+=triangle_area(child['points'])
        for name in ['uv0']+list(parent['channels']):
            source=parent['uv0'] if name=='uv0' else parent['channels'][name]
            samples=child['uv0'] if name=='uv0' else child['channels'][name]
            for sample,coefficients in zip(samples,weights):
                expected=[sum(w*p[k] for w,p in zip(coefficients,source)) for k in range(len(sample))]
                error=max(abs(a-b) for a,b in zip(sample,expected));worst_uv=max(worst_uv,error)
                assert error<TOLERANCE,('source corner chart/field changed',name,error)
    errors=[abs(area-triangle_area(parent['points'])) for area,parent in zip(covered,parents)]
    assert all(error<TOLERANCE for error in errors),('source triangle coverage changed',max(errors))
    report=dict(parent_triangles=len(parents),child_triangles=len(actual),
                maximum_area_error=max(errors,default=0.),maximum_corner_field_error=worst_uv)
    if with_mapping:report['_source_face_mapping']=mapping
    return report


def intake_preservation_gate(mesh,outputs,changed=False):
    retained=retained_original(changed);before=retained['mesh'];old=retained['outputs']
    old_points={tuple(float_bits(p,64)) for p in before['vertices'].values()}
    actual_points={tuple(float_bits(p,64)) for p in mesh['vertices'].values()}
    assert old_points<=actual_points,'an original source corner moved or disappeared'
    removed=members(old,'collar.surfaces.edge_2','elbow.start_cap','elbow.end_cap','transition.start_cap')
    parents=members(old,'collar.faces','elbow.faces','transition_place.faces')-removed
    source_faces=members(outputs,'collar.faces','elbow.faces','transition_place.faces','refine.faces')
    coverage=surface_coverage(list(face_triangles(mesh,source_faces)),list(face_triangles(before,parents)),True)
    mapping=coverage.pop('_source_face_mapping');incidence={};continuous=0
    for owner in source_faces:
        face=mesh['faces'][owner]
        for a,b in zip(face['vertices'],face['vertices'][1:]+face['vertices'][:1]):
            incidence.setdefault(tuple(sorted((str(a),str(b)))),[]).append(owner)
    for edge in mesh['edges'].values():
        owners=incidence.get(tuple(sorted(str(v) for v in edge['vertices'])),[])
        if len(owners)==2 and mapping[owners[0]]==mapping[owners[1]]:
            assert not edge.get('seam',False) and edge.get('crease',0)==0,'continuous child edge became an attribute seam'
            continuous+=1
    coverage['continuous_child_edges_checked']=continuous
    supports={}
    for name in ('rail_shell','mounting'):
        previous=selected_mesh(before,members(old,name+'.faces'))
        current=selected_mesh(mesh,members(outputs,name+'.faces'))
        assert canonical_mesh(previous)==canonical_mesh(current),(name,'unrelated geometry/fields changed')
        supports[name]=dict(canonical_geometry_and_fields_identical=True)
    return dict(all_original_corner_bits_retained=True,source_surface_coverage=coverage,supports=supports)


def connector_gate(mesh,outputs,changed=False):
    reports={}
    for name,rows in connectors(changed).items():
        feature='inlet_join' if name=='inlet' else 'outlet_join'
        component=selected_mesh(mesh,members(outputs,feature+'.faces'))
        count=len(rows[0])//2
        points=[p for row in rows for p in row]
        report=audit(component)
        assert report['components']==2 and report['boundary_loops']==4,report
        assert report['euler_characteristic']==0 and len(component['faces'])==2*count,report
        report['maximum_position_error']=compare_points(component,points,TOLERANCE)
        # Close just these strips with signed endpoint annuli to get their added
        # material volume. The real source-cap fluxes cancel those closing fans.
        value=report['signed_volume']
        for row,sign in ((rows[0],-1),(rows[-1],1)):
            for ring in (row[:count],row[count:]):
                value+=sign*sum(original.flux_triangle(ring[0],b,c) for b,c in zip(ring[1:-1],ring[2:]))
        expected_volume=original.row_volume(rows,[count,count])
        error=abs(value-expected_volume)
        assert error<TOLERANCE,(name,value,expected_volume,error)
        # Every bridge quad must retain the declared physical diagonal. Position
        # matching alone cannot establish its represented volume on warped strips.
        assert all(f.get('quad_diagonal')=='zero_two' for f in component['faces'].values())
        report.update(expected_connector_volume=expected_volume,closed_connector_volume=value,
                      absolute_volume_error=error,volume_gate_passed=True)
        reports[name]=report
    return reports
