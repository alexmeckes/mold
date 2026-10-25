#!/usr/bin/env python3
"""Joint fitting, locked fairing, curve brushes and rim spacing on a retained head."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import copy
import gzip
import hashlib
import importlib.util
import json
import math
from pathlib import Path
import sys
sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location('form_controls', ROOT/'scripts/verify_subdivision_form_controls.py')
form = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(form)
control, shape, local, surface, head, driver, previous = form.control, form.shape, form.local, form.surface, form.head, form.driver, form.previous
FIXTURE = ROOT/'artifacts/subdivision-form-controls/gpu/after-form-cage.native.json.gz'
OPS = ('subdivision_joint_fit','subdivision_constrained_fair','subdivision_curve_brush','subdivision_contour_spacing')

class Session(control.Session):
    def checkpoint(self, label):
        replay = driver.Session(self.binary,self.out/(label+'-replay'),self.reference)
        try:
            replay.call(dict(command='load',expected_revision=replay.rev,path=str(self.source)))
            if self.commands: replay.apply('constrained-subdivision-'+label,self.commands)
            assert replay.mesh() == self.mesh()
            path=self.out/(label+'.native.json')
            replay.call(dict(command='save',path=str(path)))
            replay.evidence['exact_cage_replay']=True
            return path
        finally: replay.finish()

def apply(s, name, region, params, pins=None, label=None):
    request=dict(kind='inspect_'+name,selection=region,params=params)
    operation=dict(kind=name,params=params)
    if pins: request['pins']=operation['pins']=pins
    before=s.mesh(); revision=s.rev
    report=s.surface(request)['result']['report']
    assert s.rev==revision and s.mesh()==before
    head.apply(s,label or name,operation,region)
    after=s.snapshot(label or name)
    return before,after,report

def view(target,sample,right,up):
    xy=[form.dot(target,right),form.dot(target,up)]
    return dict(view=dict(origin=[0.,0.,0.],right=right,up=up),points=[xy,[xy[0]+.05,xy[1]]],closed=False,
                samples=[dict(sample=sample,at=0.)],max_depth_displacement=.07)

def audit_joint(s,mesh,sample,params,report,source_mesh,initial_frame):
    actual=form.frames(s,mesh,[sample])[0]
    position=math.dist(actual['point'],params['positions'][0]['target'])
    normal=form.angle(actual['normal'],params['frames'][0]['normal'])
    tangent=form.angle(actual['tangent'],params['frames'][0]['tangent'])
    bound=form.f32(params['solver']['max_error'])
    assert position<=bound and normal<=params['max_angle_radians'] and tangent<=params['max_angle_radians']
    assert abs(position-report['position_max_error'])<1e-9
    assert abs(normal-report['normal_max_angle_radians'])<1e-9
    errors=[];depth_errors=[]
    for v,r in zip(params['views'],report['views']):
        q=form.sub(actual['point'],v['view']['origin'])
        error=math.dist([form.dot(q,v['view'][a]) for a in ('right','up')],v['points'][0])
        assert error<=bound and abs(error-r['projected_target_max_error'])<1e-9
        errors.append(error)
        depth=form.cross(v['view']['right'],v['view']['up'])
        moved=[abs(form.dot(form.sub(mesh['vertices'][id],p),depth)) for id,p in source_mesh['vertices'].items()]
        moved.append(abs(form.dot(form.sub(actual['point'],initial_frame['point']),depth)))
        assert max(moved)<=v['max_depth_displacement'] and abs(max(moved)-r['max_depth_displacement'])<1e-9
        depth_errors.append(max(moved))
    target_frame=params['frames'][0]
    old_basis=[initial_frame['tangent'],form.cross(initial_frame['normal'],initial_frame['tangent']),initial_frame['normal']]
    n=form.unit(target_frame['normal']);t=form.unit(target_frame['tangent'])
    new_basis=[t,form.cross(n,t),n]
    corners=[]
    for point in initial_frame['triangle']:
        delta=form.sub(point,initial_frame['point']);coefficients=[form.dot(delta,b) for b in old_basis]
        corners.append([target_frame['center'][k]+sum(w*b[k] for w,b in zip(coefficients,new_basis)) for k in range(3)])
    corner_error=max(math.dist(a,b) for a,b in zip(actual['triangle'],corners))
    assert corner_error<=bound and abs(corner_error-report['corner_target_max_error'])<1e-9
    return dict(position_error=position,normal_error=normal,tangent_error=tangent,view_errors=errors,view_depth_maxima=depth_errors,corner_target_max_error=corner_error)

def joint_and_fair(s):
    source=s.mesh();selected,pins,_=form.cheek_samples(s,source)
    fixed=set(previous.boundary(source,selected))|set(pins)
    free={v for f in selected for v in source['faces'][str(f)]['vertices']}-fixed
    distance=lambda v:min(math.dist(source['vertices'][str(v)],source['vertices'][str(q)]) for q in fixed)
    vertex=max(sorted(free),key=distance)
    owners=[f for f in selected if vertex in source['faces'][str(f)]['vertices']]
    face=max(owners,key=lambda f:sum(distance(v) for v in source['faces'][str(f)]['vertices']))
    sample=dict(face=face,corner=source['faces'][str(face)]['vertices'].index(vertex),triangle=0,barycentric=[1.,0.,0.])
    start=form.frames(s,source,[sample])[0]
    named=control.named_samples(s,'joint_cheek',[sample])[0]
    target=[p+.02*n for p,n in zip(start['point'],start['normal'])]
    desired=form.unit(form.rotate(start['normal'],start['tangent'],.06))
    solver=dict(regularization=.01,iterations=256,tolerance=.0003,max_displacement=.07,max_error=.0015)
    params=dict(positions=[dict(sample=named,target=target)],frames=[dict(sample=named,normal=desired,tangent=start['tangent'],center=target)],
                views=[view(target,named,[1.,0.,0.],[0.,0.,1.]),view(target,named,[0.,1.,0.],[0.,0.,1.])],
                max_angle_radians=.02,solver=solver)
    before,after,report=apply(s,'subdivision_joint_fit','fair_region',params,'fair_landmark')
    evidence=form.invariant_audit(before,after,selected,pins,solver,report['solver'])
    evidence.update(audit_joint(s,after,sample,params,report,before,start),report=report,authored_motion=.02)
    joint_frame=form.frames(s,after,[sample])[0];actual=joint_frame['point']
    assert math.dist(start['point'],actual)>.015
    evidence['sample_motion']=math.dist(start['point'],actual)
    s.evidence['joint_fit']=evidence
    # Preserve these authored targets while reducing finite subdivision bending.
    initial,scale,count=shape.bending(after,selected)
    fair_params=copy.deepcopy(params)
    fair_params['solver']=dict(solver,regularization=.003,max_displacement=.035)
    p=dict(constraints=fair_params,bending_weight=.3,min_bending_reduction=initial*.03)
    before,after,report=apply(s,'subdivision_constrained_fair','fair_region',p,'fair_landmark')
    final=shape.bending(after,selected,scale)[0]
    assert final<=initial*.97
    assert abs(initial-report['initial_bending'])<1e-8 and abs(final-report['bending'])<1e-8
    evidence=form.invariant_audit(before,after,selected,pins,fair_params['solver'],report['fit']['solver'])
    evidence.update(audit_joint(s,after,sample,fair_params,report['fit'],before,joint_frame),report=report,independent_bending_before=initial,
                    independent_bending_after=final,reduction_fraction=1-final/initial,bending_samples=count)
    s.evidence['constrained_fair']=evidence
    bad=copy.deepcopy(p);bad['constraints']['positions'][0]['target'][0]+=1.
    rev=s.rev
    s.apply('infeasible-locked-fair',[dict(command='set_selection',name='must_not_publish',selection=dict(entities=[])),
          dict(command='apply_to_selection',name='fair_region',operation=dict(kind='subdivision_constrained_fair',params=bad))],ok=False)
    assert s.rev==rev and s.mesh()==after
    s.call(dict(command='resolve',name='must_not_publish'),ok=False)
    evidence['atomic_rejection']=True

def brush(s):
    before=s.mesh()
    region='brow_curve_region'
    selected=control.region(s,region,[('right_eye_bands.band',16),('right_eye_socket.sides',16),('right_eye_socket.cap',4)])
    rim=surface.ids(s,'right_eye_bands.vertices.loop_2',8,'vertex')
    top=max(rim,key=lambda v:before['vertices'][str(v)][2])
    a=control.sample_vertex(before,selected,top)
    samples=[a,dict(a,barycentric=[0.,1.,0.]),dict(a,barycentric=[.5,.5,0.])]
    initial=form.frames(s,before,samples)
    named=control.named_samples(s,'brow_brush',samples)
    solver=dict(regularization=.01,iterations=256,tolerance=.0003,max_displacement=.04,max_error=.0015)
    params=dict(curve=[dict(sample=named[0],width=.09,depth=.012,mask=1.),dict(sample=named[1],width=.07,depth=.009,mask=.8)],
                samples=named,mode='inflate',solver=solver)
    before,after,report=apply(s,'subdivision_curve_brush',region,params)
    final=form.frames(s,after,samples)
    chord=form.sub(initial[1]['point'],initial[0]['point']);den=form.dot(chord,chord)
    errors=[]
    for f,a in zip(initial,final):
        t=max(0.,min(1.,form.dot(form.sub(f['point'],initial[0]['point']),chord)/den))
        center=[p+t*d for p,d in zip(initial[0]['point'],chord)]
        width=.09+(.07-.09)*t;depth=.012+(.009-.012)*t;mask=1.+(.8-1.)*t
        weight=max(0.,1.-math.dist(f['point'],center)/width)**2*mask
        target=[p+weight*depth*n for p,n in zip(f['point'],f['normal'])]
        errors.append(math.dist(a['point'],target))
    assert max(errors)<=form.f32(solver['max_error']) and abs(max(errors)-report['authored_target_max_error'])<1e-9
    motion=max(math.dist(a['point'],b['point']) for a,b in zip(initial,final));assert motion>.006
    e=form.invariant_audit(before,after,selected,[],solver,report['solver'])
    e.update(report=report,independent_target_error=max(errors),maximum_sample_motion=motion)
    s.evidence['brow_brush']=e

def spacing(s, lip=False):
    before=s.mesh();prefix='lip_gap' if lip else 'eyelid_gap';region=prefix+'_region'
    parts=[('lip_bands.band',16),('mouth_cavity.sides',16),('mouth_cavity.cap',4)] if lip else [('right_eye_bands.band',16),('right_eye_socket.sides',16),('right_eye_socket.cap',4)]
    selected=control.region(s,region,parts)
    rim=surface.ids(s,'lip_bands.vertices.loop_2' if lip else 'right_eye_bands.vertices.loop_2',8,'vertex')
    center=[sum(before['vertices'][str(v)][k] for v in rim)/len(rim) for k in range(3)]
    upper=sorted([v for v in rim if before['vertices'][str(v)][2]>center[2]],key=lambda v:before['vertices'][str(v)][0])
    lower=sorted([v for v in rim if before['vertices'][str(v)][2]<center[2]],key=lambda v:before['vertices'][str(v)][0])
    # Two nearby positions on each rim's highest/lowest source face form explicit chains.
    hi=max(upper,key=lambda v:before['vertices'][str(v)][2]);lo=min(lower,key=lambda v:before['vertices'][str(v)][2])
    a=control.sample_vertex(before,selected,hi);b=control.sample_vertex(before,selected,lo)
    addresses=[a,b,dict(a,barycentric=[.7,.2,.1]),dict(b,barycentric=[.7,.2,.1])]
    initial=form.frames(s,before,addresses);named=control.named_samples(s,prefix,addresses)
    corners=sorted(rim,key=lambda v:abs(before['vertices'][str(v)][0]-center[0]),reverse=True)[:2]
    local.named(s,prefix+'_pins',corners,'vertex')
    gaps=[math.dist(initial[i]['point'],initial[i+1]['point'])*.9 for i in (0,2)]
    solver=dict(regularization=.005,iterations=256,tolerance=.0003,max_displacement=.025,max_error=.0015)
    params=dict(pairs=[dict(first=named[i],second=named[i+1],gap=g) for i,g in zip((0,2),gaps)],solver=solver)
    before,after,report=apply(s,'subdivision_contour_spacing',region,params,prefix+'_pins',prefix)
    actual=form.frames(s,after,addresses)
    errors=[];miderrors=[];transverse=[]
    for i,g in zip((0,2),gaps):
        p,q=actual[i]['point'],actual[i+1]['point'];delta=form.sub(q,p)
        direction=form.unit(form.sub(initial[i+1]['point'],initial[i]['point']))
        along=form.dot(delta,direction)
        errors.extend([abs(math.dist(p,q)-g),abs(along-g)])
        transverse.append(math.sqrt(sum((d-along*n)**2 for d,n in zip(delta,direction))))
        miderrors.append(math.dist([(x+y)/2 for x,y in zip(p,q)],[(x+y)/2 for x,y in zip(initial[i]['point'],initial[i+1]['point'])]))
    assert max(errors)<=form.f32(solver['max_error'])
    assert abs(max(errors)-report['gap_max_error'])<1e-9 and abs(max(transverse)-report['transverse_max_error'])<1e-9
    assert abs(max(miderrors)-report['midpoint_max_error'])<1e-9
    e=form.invariant_audit(before,after,selected,corners,solver,report['solver'])
    e.update(report=report,authored_gaps=gaps,independent_gap_max_error=max(errors),independent_midpoint_max_error=max(miderrors),pinned_corners=corners)
    s.evidence[prefix]=e

def run(binary,out,reference,source,probe):
    s=Session(binary,out,reference,source)
    try:
        for op in OPS:s.call(dict(command='describe_operation',operation=op))
        before=s.snapshot('before-constrained-cage')
        poles=[surface.ids(s,f'corner_route.vertices.pole_{v}',1,'vertex')[0] for v in (3,5)]
        row=surface.ids(s,'row_profile.vertices.row',6,'vertex');controls=shape.pose_controls(s,before,poles)
        before_path=s.checkpoint('before-constrained-cage') if not probe else None
        joint_and_fair(s);brush(s);spacing(s);spacing(s,lip=True)
        after=s.snapshot('after-constrained-cage')
        if not probe:
            after_path=s.checkpoint('after-constrained-cage')
            selected=surface.ids(s,'fair_region',25);scale=shape.bending(before,selected)[1]
            for stage,path,cage in [('before',before_path,before),('after',after_path,after)]:shape.pose_set(s,path,stage,cage,controls,row,poles,selected,scale)
            s.evidence['native_pose_continuation']='exact cage reload; frozen partial-blink/smile controls before and after'
    finally:s.finish()

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli');p.add_argument('--out',type=Path,required=True);p.add_argument('--mode',choices=('reference','gpu','both'),default='both');p.add_argument('--probe',action='store_true');a=p.parse_args()
    out=a.out.resolve();binary=a.binary.resolve();out.mkdir(parents=True,exist_ok=False)
    source=out/'source.native.json';source.write_bytes(gzip.decompress(FIXTURE.read_bytes()));sha=lambda p:hashlib.sha256(p.read_bytes()).hexdigest();digest=sha(binary)
    modes=('reference','gpu') if a.mode=='both' else (a.mode,)
    with ThreadPoolExecutor(max_workers=len(modes)) as pool:
        for f in [pool.submit(run,binary,out/mode,mode=='reference',source,a.probe) for mode in modes]:f.result()
    comparison={}
    if a.mode=='both':
        for pattern,key in [('*-mesh.json','exact_mesh_pairs'),('*.glb','byte_identical_glb_pairs')]:
            files=list((out/'reference').glob(pattern));assert {x.name for x in files}=={x.name for x in (out/'gpu').glob(pattern)}
            for f in files:assert f.read_bytes()==(out/'gpu'/f.name).read_bytes(),f.name
            comparison[key]=len(files)
    assert sha(binary)==digest
    driver.save(out/'summary.json',dict(status='pass',probe=a.probe,binary_sha256=digest,comparison=comparison,fixture_sha256=sha(FIXTURE),driver_sha256=sha(Path(__file__)),helper_sha256={str(Path(m.__file__).relative_to(ROOT)):sha(Path(m.__file__)) for m in (form,control,shape,shape.detail,local,surface,previous,head,driver)}))
if __name__=='__main__':main()
