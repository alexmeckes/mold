"""SHA-bound joined intake and frozen precise cutting controls/oracles."""
import copy
from functools import lru_cache
import gzip
import hashlib
import json
import math
import tarfile

from check import ROOT
import precise_connection_intake as joined
import precise_cut_oracle as oracle
from verify_precise_feature_stack import canonical_mesh
from verify_planar_offset_modeling import audit, fields
from verify_precise_solid_detailing import closed_vertex_fans

TOLERANCE = 2e-6
CHECKPOINT_BUDGET = 64*1024*1024
ORIGINAL = ROOT/'artifacts/precise-connections'
CONTROLS_SHA256 = 'd9452a3ccd0da05c2c629b5693e3b5373eb15df021876b6ebaf7be32eafd5425'
ARCHIVE_SHA256 = '6810f567d603c53eff82293b4120b7b48ad242960314a4aa18d24780d42e5188'
DUCT_NAMES = ('collar','elbow','transition_place','refine','inlet_join','outlet_join')
CASES = ('trim','bisect','profile','intake')


def frozen_original():
    data=(ORIGINAL/'frozen-controls.json').read_bytes()
    assert hashlib.sha256(data).hexdigest()==CONTROLS_SHA256
    controls=json.loads(data)
    assert controls['original']==joined.frozen_original()
    for changed,label in ((False,'baseline'),(True,'changed')):
        assert controls['connections']['intake'][label]==joined.features('intake',changed)
    assert TOLERANCE==joined.TOLERANCE==2e-6
    assert CHECKPOINT_BUDGET==joined.CHECKPOINT_BUDGET
    return controls


@lru_cache(maxsize=2)
def retained_original(changed=False):
    frozen_original();path=ORIGINAL/'workflow-evidence.tar.gz'
    assert hashlib.sha256(path.read_bytes()).hexdigest()==ARCHIVE_SHA256
    member='accepted/gpu/intake/'+('changed' if changed else 'baseline')+'/model.precise.json.gz'
    index=json.loads((ORIGINAL/'workflow-evidence-index.json').read_text())
    expected=next(e['sha256'] for e in index['entries'] if e['member']==member)
    with tarfile.open(path,'r:gz') as archive:data=archive.extractfile(member).read()
    assert hashlib.sha256(data).hexdigest()==expected
    return json.loads(gzip.decompress(data))['payload']['content']


def controls(changed=False):
    separation=.25 if changed else .2
    bottom,top=(.85,1.7) if changed else (.8,1.55)
    radius=.4375 if changed else .4
    return dict(trim=dict(plane=dict(origin=[4.75 if changed else 4.55,0.,3.],
        normal=[1.,0.,.25 if changed else .2]),keep='negative',cap=True,material=3),
        bisect=dict(plane=dict(origin=[0.,0.,-.40625 if changed else -.4375],normal=[0.,0.,1.]),
        cap=True,material=3,separation=separation),
        profile=dict(profile=[[-radius,-1.15625,bottom+separation/2],
            [-radius,-1.15625,top+separation/2],[radius,-1.15625,top+separation/2],
            [radius,-1.15625,bottom+separation/2]],direction=[0.,1.,0.],
            depth=.625 if changed else .6,material=3))


def duct_target():
    return joined.union([joined.target(name,'faces',minimum=low,maximum=high)
        for name,low,high in zip(DUCT_NAMES,(48,32,48,48,32,16),(72,32,48,64,48,16))],
        'face',224,280)


def operation(name,kind,target,params):
    return dict(name=name,target=target,operation=dict(operation=kind,params=params))


def features(case,changed=False):
    params=controls(changed)
    if case=='intake':
        return joined.features('intake',changed)+[
            operation('angle_trim','plane_trim',duct_target(),params['trim']),
            operation('collar_split','plane_bisect',joined.target('angle_trim','faces',minimum=1,maximum=2048),params['bisect']),
            operation('inspection','profile_cut',joined.target('collar_split','positive',minimum=1,maximum=2048),params['profile'])]
    source=joined.tube('tube',0.,2.5 if changed else 2.)
    plane=dict(origin=[0.,0.,1.25 if changed else 1.],normal=[.125,0.,1.])
    if case=='trim':kind='plane_trim';p=dict(plane=plane,keep='negative',cap=True,material=3)
    elif case=='bisect':kind='plane_bisect';p=dict(plane=plane,cap=True,material=3,separation=.375 if changed else .25)
    else:
        assert case=='profile';kind='profile_cut'
        p=dict(profile=[[.75,-.125,.4],[.75,-.125,1.4],[1.25,-.125,1.4],[1.25,-.125,.4]],
               direction=[0.,1.,0.],depth=.875 if changed else .75,material=3)
    return [source,operation('cut',kind,joined.target('tube','faces',minimum=24),p)]


def commands(case,changed=False,define=False):
    if define:action=dict(action='define',features=features(case,changed))
    else:
        edits=copy.deepcopy(joined.commands('intake',changed)[0]['action']['edits']) if case=='intake' else [
            dict(action='edit_profile_sweep',name='tube',params=features(case,changed)[0]['operation']['params'])]
        for feature in features(case,changed):
            op=feature['operation']
            if op['operation'] in ('plane_trim','plane_bisect','profile_cut'):
                edits.append(dict(action='edit_'+op['operation'],name=feature['name'],params=op['params']))
        action=dict(action='edit_batch',edits=edits)
    return [dict(command='precise_feature_stack',action=action)]


def source(case,changed=False):
    if case=='intake':
        content=retained_original(changed);owners=joined.members(content['outputs'],*[n+'.faces' for n in DUCT_NAMES])
        return list(joined.face_triangles(content['mesh'],owners))
    # Source-independent analytic square tube. Its physical triangle diagonal is
    # fixed here solely for barycentric field checks after obtaining a live source.
    outer=[[0.,0.],[2.,0.],[2.,2.],[0.,2.]]
    inner=[[.5,.5],[.5,1.5],[1.5,1.5],[1.5,.5]]
    height=2.5 if changed else 2.
    result=[]
    for ring in (outer,inner):
        for a,b in zip(ring,ring[1:]+ring[:1]):
            q=[[a[0],a[1],0.],[b[0],b[1],0.],[b[0],b[1],height],[a[0],a[1],height]]
            result.extend(dict(points=list(t)) for t in oracle.fan(q))
        for z,sign in ((0.,-1),(height,1)):
            row=[[x,y,z] for x,y in ring]
            if sign<0:row.reverse()
            result.extend(dict(points=list(t)) for t in oracle.fan(row))
    return result


def expected(case,changed=False):
    triangles=[r['points'] for r in source(case,changed)]
    original_volume=oracle.volume(triangles)
    if case=='intake':trim=controls(changed)['trim'];split=controls(changed)['bisect'];profile=controls(changed)['profile']
    else:
        kind=features(case,changed)[-1]['operation'];p=kind['params']
        trim=p if case=='trim' else None;split=p if case=='bisect' else None;profile=p if case=='profile' else None
    trim_volume=original_volume
    if trim:
        triangles=oracle.clipped_chain(triangles,trim['plane']);trim_volume=oracle.volume(triangles)
    negative_volume=None;positive_volume=trim_volume
    if split:
        negative_volume=oracle.volume(oracle.clipped_chain(triangles,split['plane']))
        triangles=oracle.clipped_chain(triangles,split['plane'],True)
        positive_volume=oracle.volume(triangles)
        shift=oracle.mul(oracle.unit(split['plane']['normal']),split['separation']/2)
        triangles=[[oracle.add(p,shift) for p in tri] for tri in triangles]
    removed_volume=0.
    if profile:
        planes=oracle.prism_planes(profile['profile'],profile['direction'],profile['depth'])
        removed_volume=oracle.volume(oracle.convex_intersection(triangles,planes))
        assert removed_volume>0,(case,changed,removed_volume)
    return dict(original_volume=original_volume,trimmed_volume=trim_volume,
        negative_volume=negative_volume,positive_volume_before_profile=positive_volume,
        removed_profile_volume=removed_volume,final_duct_volume=trim_volume-removed_volume)


def clearance_audit(changed=False):
    records=source('intake',changed);p=controls(changed);points=[v for r in records for v in r['points']]
    planes=[p['trim']['plane'],p['bisect']['plane']]
    shift=[0.,0.,p['bisect']['separation']/2]
    shifted=[oracle.add(v,shift) for v in points]
    profile_planes=oracle.prism_planes(p['profile']['profile'],p['profile']['direction'],p['profile']['depth'])
    distances=[min(abs(oracle.distance(v,plane)) for v in points) for plane in planes]
    distances += [min(abs(oracle.distance(v,plane)) for v in shifted) for plane in profile_planes]
    assert min(distances)>1e-7,distances
    # Prove the cutter intersects multiple original elbow facets, rather than a
    # synthetic replacement patch or a single convenient flattened face.
    content=retained_original(changed);elbow=joined.members(content['outputs'],'elbow.faces','refine.faces')
    hit=set()
    for record in records:
        if record['owner'] not in elbow:continue
        polygon=[oracle.add(v,shift) for v in record['points']]
        for plane in profile_planes:polygon=oracle.clip_polygon(polygon,plane)
        if sum(oracle.area(t) for t in oracle.fan(polygon))>1e-10:hit.add(record['owner'])
    assert len(hit)>1,hit
    return dict(minimum_original_vertex_plane_distance=min(distances),
        original_source_faces_intersected_by_profile=sorted(hit),source_faces_intersected=len(hit),
        expected=expected('intake',changed))


def shifted(points,shift):return [oracle.add(p,shift) for p in points]


def field_coverage(mesh,outputs,changed=False):
    """Cover independently clipped original facets after the declared rigid split."""
    params=controls(changed);plane=params['bisect']['plane']
    half=params['bisect']['separation']/2;planes=oracle.prism_planes(**{
        k:params['profile'][k] for k in ('profile','direction','depth')})
    expected=[]
    for parent in source('intake',changed):
        trimmed=oracle.clip_polygon(parent['points'],params['trim']['plane'])
        for positive in (False,True):
            shift=[0.,0.,half if positive else -half]
            polygon=oracle.clip_polygon(trimmed,plane,positive)
            polygon=shifted(polygon,shift)
            fragments=oracle.difference_fragments(polygon,planes) if positive else [polygon]
            area=sum(oracle.area(t) for fragment in fragments for t in oracle.fan(fragment))
            if area>1e-12:expected.append(dict(parent=parent,shift=shift,area=area,covered=0.))
    duct=joined.members(outputs,'collar_split.negative','inspection.faces')
    groups=final_cap_groups(mesh,outputs,changed)
    new=joined.members(outputs,'inspection.walls')|{r['owner'] for group in groups.values() for r in group}
    worst_field=0.;worst_residual=0.;count=0
    for child in joined.face_triangles(mesh,duct-new):
        matches=[]
        for item in expected:
            parent=item['parent'];points=shifted(child['points'],oracle.mul(item['shift'],-1))
            weights=[joined.barycentric(p,parent['points']) for p in points]
            if all(w is not None for w in weights):matches.append((item,weights))
        assert len(matches)==1,('final source child is not on one frozen represented source triangle',child,len(matches))
        item,weights=matches[0];parent=item['parent'];item['covered']+=oracle.area(child['points']);count+=1
        unshifted=shifted(child['points'],oracle.mul(item['shift'],-1))
        assert all(oracle.distance(p,params['trim']['plane'])<TOLERANCE for p in unshifted)
        if item['shift'][2]>0:
            inside=child['points']
            for cutter in planes:inside=oracle.clip_polygon(inside,cutter)
            assert sum(oracle.area(t) for t in oracle.fan(inside))<TOLERANCE,'source facet remains inside inspection cutter'
        assert parent['material']==child['material'] and parent['shading']==child['shading']
        assert set(parent['channels'])==set(child['channels'])
        old_normal=oracle.cross(oracle.sub(parent['points'][1],parent['points'][0]),oracle.sub(parent['points'][2],parent['points'][0]))
        new_normal=oracle.cross(oracle.sub(child['points'][1],child['points'][0]),oracle.sub(child['points'][2],child['points'][0]))
        assert oracle.dot(old_normal,new_normal)>0,'retained source winding changed'
        for name in ['uv0']+list(parent['channels']):
            incoming=parent['uv0'] if name=='uv0' else parent['channels'][name]
            actual=child['uv0'] if name=='uv0' else child['channels'][name]
            for coefficients,value in zip(weights,actual):
                target=[sum(w*p[k] for w,p in zip(coefficients,incoming)) for k in range(len(value))]
                error=max(abs(a-b) for a,b in zip(target,value));worst_field=max(worst_field,error)
                assert error<TOLERANCE,('frozen source field changed',name,error)
        normal=oracle.unit(old_normal)
        worst_residual=max(worst_residual,max(abs(oracle.dot(oracle.sub(p,oracle.add(parent['points'][0],item['shift'])),normal)) for p in child['points']))
    worst_area=max(abs(item['covered']-item['area']) for item in expected)
    assert worst_area<TOLERANCE,('retained source facet coverage changed',worst_area)
    assert worst_residual<TOLERANCE
    return dict(frozen_parent_domains=len(expected),surviving_source_triangles=count,
        maximum_area_error=worst_area,maximum_corner_field_error=worst_field,
        maximum_surface_residual=worst_residual,source_coordinates_compared_after_declared_bisect_translation=True)


def topology(mesh,components,euler):
    surface=joined.selected_mesh(mesh,set(mesh['faces']))
    result=audit(surface)
    result['unused_retained_vertices']=len(mesh['vertices'])-len(surface['vertices'])
    assert result['components']==components and result['boundary_edges']==0,result
    assert result['euler_characteristic']==euler,result
    closed_vertex_fans(surface)
    return result


def check_volume(mesh,target):
    measured=audit(mesh)['signed_volume'];error=abs(measured-target)
    assert error<TOLERANCE,(measured,target,error)
    return dict(signed_volume=measured,expected_signed_volume=target,absolute_volume_error=error)


def geometry_gate(mesh,outputs,case,changed=False):
    spec=expected(case,changed);fields(mesh)
    if case=='intake':
        negative=joined.selected_mesh(mesh,joined.members(outputs,'collar_split.negative'))
        positive=joined.selected_mesh(mesh,joined.members(outputs,'inspection.faces'))
        report=dict(assembly=topology(mesh,4,-2),collar=topology(negative,1,0),
            main_duct=topology(positive,1,-2),independent_expectations=spec,
            source_fields=field_coverage(mesh,outputs,changed),
            cutting_boundaries=planar_boundaries_gate(mesh,outputs,changed),
            authored_edge_attributes=intake_edge_attributes(mesh,outputs,changed))
        report['collar'].update(check_volume(negative,spec['negative_volume']))
        report['main_duct'].update(check_volume(positive,spec['positive_volume_before_profile']-spec['removed_profile_volume']))
        content=retained_original(changed);report['supports']={}
        for name in ('rail_shell','mounting'):
            before=joined.selected_mesh(content['mesh'],joined.members(content['outputs'],name+'.faces'))
            after=joined.selected_mesh(mesh,joined.members(outputs,name+'.faces'))
            assert canonical_mesh(before)==canonical_mesh(after),(name,'untouched support changed')
            report['supports'][name]=dict(canonical_geometry_fields_identical=True)
        half=controls(changed)['bisect']['separation']/2;z=controls(changed)['bisect']['plane']['origin'][2]
        assert max(p[2] for p in negative['vertices'].values())<=z-half+TOLERANCE
        assert min(p[2] for p in positive['vertices'].values())>=z+half-TOLERANCE
        report['positive_separation']=dict(expected=2*half,
            measured=min(p[2] for p in positive['vertices'].values())-max(p[2] for p in negative['vertices'].values()))
        report['clearance_audit']=clearance_audit(changed)
        return report
    components=2 if case=='bisect' else 1;euler=-2 if case=='profile' else 0
    report=dict(assembly=topology(mesh,components,euler),independent_expectations=spec)
    report['assembly'].update(check_volume(mesh,spec['final_duct_volume']))
    if case=='bisect':
        for side in ('negative','positive'):
            part=joined.selected_mesh(mesh,joined.members(outputs,'cut.'+side))
            report[side]=topology(part,1,0)
            report[side].update(check_volume(part,spec['negative_volume'] if side=='negative' else spec['positive_volume_before_profile']))
    return report


def signed_planar_area(triangles,plane):
    normal=oracle.unit(plane['normal']);value=0.
    for triangle in triangles:
        if all(abs(oracle.distance(p,plane))<1e-9 for p in triangle):
            a,b,c=triangle
            value+=oracle.dot(oracle.cross(oracle.sub(b,a),oracle.sub(c,a)),normal)/2
    return value


def planar_boundaries_gate(mesh,outputs,changed=False):
    params=controls(changed);half=params['bisect']['separation']/2
    records=source('intake',changed);triangles=[r['points'] for r in records]
    report={}
    for name,plane in (('angle_trim',params['trim']['plane']),('collar_split',params['bisect']['plane'])):
        loops=oracle.section_loops(oracle.section_segments(triangles,plane))
        expected_area=abs(oracle.section_area(loops,plane['normal']))
        assert len(loops)==2,(name,'hollow section lost')
        groups=final_cap_groups(mesh,outputs,changed)
        group_names=['trim'] if name=='angle_trim' else ['negative','positive']
        actual=[r['points'] for group_name in group_names for r in groups[group_name]]
        if name=='angle_trim':
            shifted_plane=dict(origin=oracle.add(plane['origin'],[0.,0.,half]),normal=plane['normal'])
            measured=signed_planar_area(actual,shifted_plane)
            assert abs(measured-expected_area)<TOLERANCE,(name,measured,expected_area)
            assert all(abs(oracle.distance(p,shifted_plane))<TOLERANCE for tri in actual for p in tri)
            report[name]=dict(expected_material_area=expected_area,cap_area=measured,holes=1)
        else:
            values={}
            for positive in (False,True):
                shifted_plane=dict(origin=oracle.add(plane['origin'],[0.,0.,half if positive else -half]),normal=plane['normal'])
                measured=signed_planar_area(actual,shifted_plane)*(-1 if positive else 1)
                assert abs(measured-expected_area)<TOLERANCE,(name,positive,measured,expected_area)
                values['positive' if positive else 'negative']=measured
            assert all(min(abs(oracle.distance(p,dict(origin=oracle.add(plane['origin'],[0.,0.,s*half]),normal=plane['normal']))) for s in (-1,1))<TOLERANCE for tri in actual for p in tri)
            report[name]=dict(expected_material_area_per_side=expected_area,cap_areas=values,holes_per_side=1)
    trimmed=oracle.clipped_chain(triangles,params['trim']['plane'])
    main=oracle.clipped_chain(trimmed,params['bisect']['plane'],True)
    main=[shifted(t,[0.,0.,half]) for t in main]
    planes=oracle.prism_planes(**{k:params['profile'][k] for k in ('profile','direction','depth')})
    intersection=oracle.convex_intersection(main,planes)
    walls=[r['points'] for r in joined.face_triangles(mesh,joined.members(outputs,'inspection.walls'))]
    values=[]
    for plane in planes:
        expected_area=signed_planar_area(intersection,plane)
        actual_area=-signed_planar_area(walls,plane)
        assert abs(expected_area-actual_area)<TOLERANCE,('profile wall plane area',expected_area,actual_area,plane)
        values.append(dict(expected_area=expected_area,actual_area=actual_area))
    assert all(any(all(abs(oracle.distance(p,plane))<TOLERANCE for p in tri) for plane in planes) for tri in walls)
    assert all(oracle.distance(p,plane)<TOLERANCE for tri in walls for p in tri for plane in planes)
    report['inspection']=dict(wall_planes=values,wall_triangles=len(walls),all_vertices_on_bounded_prism=True)
    return report


def final_cap_groups(mesh,outputs,changed=False):
    """Earlier named roles prune retired faces; classify final descendants spatially."""
    params=controls(changed);half=params['bisect']['separation']/2
    planes=dict(trim=dict(origin=oracle.add(params['trim']['plane']['origin'],[0.,0.,half]),
        normal=params['trim']['plane']['normal']),
        positive=dict(origin=oracle.add(params['bisect']['plane']['origin'],[0.,0.,half]),normal=[0.,0.,1.]),
        negative=dict(origin=oracle.add(params['bisect']['plane']['origin'],[0.,0.,-half]),normal=[0.,0.,1.]))
    result={name:[] for name in planes}
    duct=joined.members(outputs,'collar_split.negative','inspection.faces')
    for record in joined.face_triangles(mesh,duct):
        for name,plane in planes.items():
            if all(abs(oracle.distance(p,plane))<1e-9 for p in record['points']):result[name].append(record)
    assert all(result.values()),'a final cut material cap vanished'
    for record in [r for group in result.values() for r in group]:
        assert record['material']==3 and record['shading']=='flat'
        assert record['uv0']==record['channels'].get('uv1')
        assert all(-TOLERANCE<=value<=1.+TOLERANCE for p in record['uv0'] for value in p)
    return result


def segment_parameter(point,a,b):
    """Strict represented-edge membership, independent of planner ancestry IDs."""
    edge=oracle.sub(b,a);length=oracle.dot(edge,edge)
    assert length>0
    t=oracle.dot(oracle.sub(point,a),edge)/length
    q=oracle.add(a,oracle.mul(edge,t))
    residual=math.sqrt(oracle.dot(oracle.sub(point,q),oracle.sub(point,q)))
    return (t,residual) if -1e-10<=t<=1.+1e-10 and residual<1e-10 else None


def edge_attribute_gate(before,after,shift,cap_faces):
    """Bind authored crease/seam descendants; recognize final cap chart seams."""
    import struct
    source=[]
    for edge in before['edges'].values():
        a,b=[before['vertices'][str(v)] for v in edge['vertices']]
        source.append((a,b,edge))
    owners={}
    for owner,face in after['faces'].items():
        for a,b in zip(face['vertices'],face['vertices'][1:]+face['vertices'][:1]):
            owners.setdefault(tuple(sorted((str(a),str(b)))),[]).append(str(owner))
    matched=new=rims=charts=0;maximum_residual=0.
    for edge in after['edges'].values():
        ids=[str(v) for v in edge['vertices']]
        parents=[]
        for a,b,old in source:
            parameters=[segment_parameter(oracle.sub(after['vertices'][v],shift),a,b) for v in ids]
            if all(p is not None for p in parameters):parents.append((old,parameters))
        assert len(parents)<=1,('ambiguous original edge ancestry',edge,parents)
        adjacent=owners[tuple(sorted(ids))];cap=[owner for owner in adjacent if owner in cap_faces]
        rim=bool(cap) and len(cap)!=len(adjacent)
        charts_at_edge=[]
        for owner in adjacent:
            face=after['faces'][owner]
            charts_at_edge.append(tuple(tuple(face['corner_uvs'][face['vertices'].index(int(v))]) for v in ids))
        chart_break=bool(cap) and len(set(charts_at_edge))>1
        required_seam=rim or chart_break or (bool(cap) and len(adjacent)==1)
        if rim:rims+=1
        if chart_break:charts+=1
        if parents:
            old,parameters=parents[0];matched+=1
            maximum_residual=max(maximum_residual,*(p[1] for p in parameters))
            assert struct.pack('!f',edge.get('crease',0.))==struct.pack('!f',old.get('crease',0.)),'authored edge crease changed'
            assert edge.get('seam',False)==(old.get('seam',False) or required_seam),'authored seam changed outside cap override'
        else:
            new+=1
            assert edge.get('crease',0.)==0.,'new edge has a nonzero crease'
        if required_seam:assert edge.get('seam',False),'cap rim/chart boundary lacks seam'
    assert matched>0,'authored edge descendant check exercised no original edges'
    return dict(authored_descendant_edges=matched,new_edges_with_zero_crease=new,
        cap_rim_edges=rims,cap_chart_discontinuities=charts,
        maximum_authored_edge_residual=maximum_residual)


def intake_edge_attributes(mesh,outputs,changed=False):
    content=retained_original(changed)
    before=joined.selected_mesh(content['mesh'],joined.members(content['outputs'],*[n+'.faces' for n in DUCT_NAMES]))
    groups=final_cap_groups(mesh,outputs,changed)
    caps={r['owner'] for group in groups.values() for r in group}|joined.members(outputs,'inspection.walls')
    half=controls(changed)['bisect']['separation']/2;reports={}
    for name,owner_name,shift in (('negative','collar_split.negative',[0.,0.,-half]),('positive','inspection.faces',[0.,0.,half])):
        actual=joined.selected_mesh(mesh,joined.members(outputs,owner_name))
        reports[name]=edge_attribute_gate(before,actual,shift,caps)
    return reports
