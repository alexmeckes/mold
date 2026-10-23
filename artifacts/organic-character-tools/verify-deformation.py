#!/usr/bin/env python3
"""CPU-derived head/shoulder weight, corrective and multires acceptance.
Fresh output required. Imports immutable prior arithmetic oracles and protocol helpers.
"""
import argparse, copy, hashlib, importlib.util, json, math
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
def module(name,path):
    spec=importlib.util.spec_from_file_location(name,path); m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m);return m
driver=module('organic_base',ROOT/'artifacts/character-foundations/driver.py')
skin=module('organic_oracle',ROOT/'artifacts/character-foundations/verify-skin.py')
save=driver.save
def digest(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def main():
    ap=argparse.ArgumentParser(description=__doc__);ap.add_argument('--binary',type=Path,required=True);ap.add_argument('--out',type=Path,required=True);ap.add_argument('--checkpoint',type=Path,required=True);ap.add_argument('--validator',type=Path,required=True);args=ap.parse_args()
    binary,out,checkpoint,validator=(p.resolve() for p in (args.binary,args.out,args.checkpoint,args.validator))
    if out.exists():ap.error('--out must be fresh')
    out.mkdir(parents=True)
    report=dict(status='running',binary_sha256=digest(binary),driver_sha256=digest(Path(__file__)),source_sha256=digest(checkpoint),executor='cpu-derived-character-and-surface',optimization='paused')
    save(out/'report.json',report)
    try:
        s=driver.Session(binary,out/'skin',True)
        try:
            s.call(dict(command='load',expected_revision=0,path=str(checkpoint)))
            cage=s.mesh(); rev=s.rev; history=s.call(dict(command='history'))
            ordered=[cage['vertices'][k] for k in sorted(cage['vertices'],key=int)]
            def call(request,ok=True):
                r=s.call(dict(command='character',expected_revision=s.rev,request=request),ok)
                return r['result'] if ok else r
            bones=[dict(name='torso',parent=None,rest_local=skin.frame()),dict(name='left_shoulder',parent=0,rest_local=skin.frame((-1,0,-1))),dict(name='right_shoulder',parent=0,rest_local=skin.frame((1,0,-1)))]
            definition=call(dict(kind='bind',bones=bones,weights=[[dict(bone=0,weight=1)] for _ in ordered]))['definition']
            seed=min(range(len(ordered)),key=lambda i:math.dist(ordered[i],[-2.6,0,-.95]))
            definition=call(dict(kind='paint_weights',definition=definition,params=dict(seeds=[seed],radius=2.0,bone=1,target_weight=.8,strength=1,locked_bones=[],normalization='normalize_unlocked')))['definition']
            assert abs(next(v['weight'] for v in definition['weights'][seed] if v['bone']==1)-.8)<1e-6
            shoulder=[i for i,p in enumerate(ordered) if p[0]<0 and p[2]<-.1]
            root_weights=[next((v['weight'] for v in w if v['bone']==0),0) for w in definition['weights']]
            definition=call(dict(kind='smooth_weights',definition=definition,params=dict(vertices=shoulder,factor=.2,iterations=2,locked_bones=[0],normalization='normalize_unlocked')))['definition']
            assert root_weights==[next((v['weight'] for v in w if v['bone']==0),0) for w in definition['weights']]
            pairs=[]
            for i,p in enumerate(ordered):
                if p[0]<-1e-5:
                    j=min(range(len(ordered)),key=lambda j:math.dist([-p[0],p[1],p[2]],ordered[j]));assert math.dist([-p[0],p[1],p[2]],ordered[j])<1e-5
                    pairs.append(dict(source=i,target=j))
            definition=call(dict(kind='mirror_weights',definition=definition,params=dict(pairs=pairs,bone_map={'0':0,'1':2,'2':1},locked_bones=[],normalization='normalize_unlocked')))['definition']
            for pair in pairs:
                a={v['bone']:v['weight'] for v in definition['weights'][pair['source']]};b={v['bone']:v['weight'] for v in definition['weights'][pair['target']]}
                assert all(abs(w-b.get({0:0,1:2,2:1}[k],0))<1e-6 for k,w in a.items())
            def pose(angle,morph=0):return dict(local_transforms=[skin.frame(),skin.frame((-1,0,-1),angle),skin.frame((1,0,-1),-angle)],morph_weights={} if not morph else {'shoulder_corrective':morph})
            authored=pose(.12)
            baseline=call(dict(kind='pose',definition=definition,pose=authored))['deformed']; assert baseline['report']['geometry_valid'],baseline['report']
            targets=[]
            for i in shoulder:
                influence=next((v['weight'] for v in definition['weights'][i] if v['bone']==1),0)
                if influence>.05:
                    p=baseline['positions'][i];targets.append(dict(vertex=i,position=[skin.f32(p[0]),skin.f32(p[1]-.025*influence),skin.f32(p[2]+.01*influence)]))
            correction=call(dict(kind='corrective_from_pose',definition=definition,pose=authored,params=dict(name='shoulder_corrective',targets=targets,max_condition_number=10,max_reconstruction_error=2e-6)))['correction']
            save(s.out/'correction.json',correction)
            definition=correction['definition']; assert correction['pose_report']['geometry_valid'],correction['pose_report']
            max_error=0; poses=[]; keys=[]
            for i,(angle,weight) in enumerate([(0,0),(.06,.5),(.12,1)]):
                p=pose(angle,weight); deformed=call(dict(kind='pose',definition=definition,pose=p))['deformed'];assert deformed['report']['geometry_valid'],deformed['report']
                err=skin.error(deformed['positions'],skin.oracle(cage,definition,p)); assert err<3e-6;max_error=max(max_error,err)
                save(s.out/f'pose-{i}.json',deformed);poses.append(deformed);keys.append(dict(time=i,pose=p))
            actual=poses[-1]['positions']; target_error=max(math.dist(actual[t['vertex']],t['position']) for t in targets);assert target_error<=2e-6
            definition=call(dict(kind='set_clips',definition=definition,clips=[dict(name='shoulder_corrective',keys=keys)]))['definition']
            call(dict(kind='save',path=str(s.out/'shoulder.skin.json'),definition=definition))
            assert call(dict(kind='load',path=str(s.out/'shoulder.skin.json')))['definition']==definition
            call(dict(kind='export_glb',path=str(s.out/'shoulder.glb'),definition=definition))
            export=skin.audit_glb(s.out/'shoulder.glb',cage,definition,actual,keys[-1]['pose'])
            issues=skin.validate_glb(s.out/'shoulder.glb',s.out,validator); assert issues['numErrors']==issues['numWarnings']==0
            assert s.mesh()==cage and s.rev==rev and s.call(dict(command='history'))==history
            skin.obj_snapshot(s.out/'posed.obj',poses[-1]);s.evidence.update(source_unchanged=True,locked_weights_exact=True,mirror_pairs=len(pairs),target_count=len(targets),target_error=target_error,corrective_condition_number=correction['max_condition_number'],corrective_reported_error=correction['max_reconstruction_error'],independent_lbs_error=max_error,poses_checked=3,glb=export,validator=issues)
            report['skin']=s.evidence
        finally:s.finish()
        v=driver.Session(binary,out/'pose-viewer',True)
        try:
            v.call(dict(command='import_obj',expected_revision=0,path=str(out/'skin/posed.obj')))
            v.call(dict(command='view',path=str(out/'skin/posed.html')))
        finally:v.finish()
        s=driver.Session(binary,out/'detail',True)
        try:
            s.call(dict(command='load',expected_revision=0,path=str(checkpoint)))
            s.apply('bake-detail-source',[dict(command='bake_program')]); cage=s.mesh()
            def rotate_cage(label):
                current=s.mesh()
                selection=s.select(label+'-vertices',driver.bounds([-1e6]*3,[1e6]*3),len(current['vertices']))
                s.apply(label,[dict(command='apply_to_selection',name='$'+selection,
                    operation=dict(kind='transform',matrix=[[0,-1,0],[1,0,0],[0,0,1]],offset=[0,0,0]),output_prefix=label)])
            h=s.surface(dict(kind='new_multires',levels=1))['result']['hierarchy']
            preview=s.surface(dict(kind='evaluate_multires',hierarchy=h))['result']['evaluation']['mesh']
            # Small surface-normal-ish ridge on the lateral shoulder; explicit level IDs
            # are consumed only with this matching hierarchy and current revision.
            vertex=min(preview['vertices'],key=lambda k:math.dist(preview['vertices'][k],[-2.1,-.4,-1]))
            h=s.surface(dict(kind='set_detail',hierarchy=h,level=1,vertex=int(vertex),displacement=[0,-.012,.006]))['result']['hierarchy']
            before=s.surface(dict(kind='evaluate_multires',hierarchy=h))['result']['evaluation']['mesh'];save(s.out/'before-detail.json',before)
            rotate_cage('rotated')
            moved=s.mesh()
            transported=s.surface(dict(kind='transport_detail',hierarchy=h))['result']['hierarchy']
            after=s.surface(dict(kind='evaluate_multires',hierarchy=transported))['result']['evaluation']['mesh'];save(s.out/'transported-detail.json',after)
            error=max(math.dist([-p[1],p[0],p[2]],after['vertices'][k]) for k,p in before['vertices'].items()); assert error<3e-6,error
            assert s.mesh()==moved and transported['cage']==moved
            s.surface(dict(kind='save_multires',path=str(s.out/'transported.multires.json'),hierarchy=transported))
            assert s.surface(dict(kind='load_multires',path=str(s.out/'transported.multires.json')))['result']['hierarchy']==transported
            # Regenerate cage to obtain fresh topology identity, then explicitly fit
            # selected detailed-source faces. Old detail cannot attach implicitly.
            # Reload the immutable program checkpoint because the first cage was
            # explicitly baked for direct editing; baked programs cannot regenerate.
            s.call(dict(command='load',expected_revision=s.rev,path=str(checkpoint)))
            s.apply('regenerate',[dict(command='set_parameters',values={'nose_strength':.66})])
            s.apply('bake-detail-replacement',[dict(command='bake_program')])
            # Rotate regenerated cage into the same source frame.
            rotate_cage('rotated_new')
            replacement=s.mesh();assert set(replacement['vertices']).isdisjoint(cage['vertices'])
            s.surface(dict(kind='rebuild_multires',hierarchy=transported),ok=False)
            # This whole-bust replacement has one selected hit whose f32 error
            # exceeds its local triangle-relative precision bound. Preserve and
            # verify the rejection instead of relaxing the numerical contract.
            rejected=s.surface(dict(kind='reproject_detail',hierarchy=transported,levels=1,target_level=1,source_faces=list(map(int,after['faces'])),max_distance=.05),ok=False)
            assert rejected['diagnostic']['code']=='unsupported_operation'
            assert 'f32 placement bound' in rejected['diagnostic']['condition']
            save(s.out/'rejected-bust-reprojection.json',rejected)
            s.evidence.update(rigid_transport_error=error,bust_reprojection_rejected=rejected['diagnostic'],source_detail_unchanged=True,replacement_cage_unchanged=s.mesh()==replacement)
            report['detail']=s.evidence
        finally:s.finish()
        # Independent origin-centered surface calibration: the selected detailed
        # layer lies at z=.05 while an unrelated, closer layer lies at z=.01.
        # Replacement cage topology changes from one quad on the selected layer
        # to four quads. Its next refinement supplies 25 analytic fit samples.
        s=driver.Session(binary,out/'reprojection',True)
        try:
            source_text='v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nv -1 -1 .01\nv 1 -1 .01\nv 1 1 .01\nv -1 1 .01\nf 1 2 3 4\nf 5 6 7 8\n'
            (s.out/'source-layers.obj').write_text(source_text)
            s.call(dict(command='import_obj',expected_revision=0,path=str(s.out/'source-layers.obj')))
            hierarchy=s.surface(dict(kind='new_multires',levels=1))['result']['hierarchy']
            base=s.surface(dict(kind='evaluate_multires',hierarchy=hierarchy))['result']['evaluation']['mesh']
            source_vertices=[k for k,p in base['vertices'].items() if abs(p[2])<1e-8]
            # Author one ordinary versioned candidate atomically: individual
            # corner moves through the nearer layer would self-intersect before
            # the complete parallel-layer displacement was present.
            hierarchy['detail']=[dict(level=1,vertex=int(k),displacement=[0,0,.05]) for k in source_vertices]
            detailed=s.surface(dict(kind='evaluate_multires',hierarchy=hierarchy))['result']['evaluation']['mesh']
            selected=[int(k) for k,f in detailed['faces'].items() if all(abs(detailed['vertices'][str(v)][2]-.05)<1e-7 for v in f['vertices'])]
            assert len(selected)==4
            s.surface(dict(kind='save_multires',path=str(s.out/'source.multires.json'),hierarchy=hierarchy))
            # Export only the source level's selected-layer connectivity at z=0
            # as an explicitly different replacement cage, preserving its shape.
            source_vertices=sorted(source_vertices,key=int);indices={k:i+1 for i,k in enumerate(source_vertices)}
            text=''.join('v '+str(base['vertices'][k][0])+' '+str(base['vertices'][k][1])+' 0\n' for k in source_vertices)
            text+=''.join('f '+' '.join(str(indices[str(v)]) for v in detailed['faces'][str(k)]['vertices'])+'\n' for k in selected)
            (s.out/'replacement-cage.obj').write_text(text)
            s.call(dict(command='import_obj',expected_revision=s.rev,path=str(s.out/'replacement-cage.obj')))
            replacement=s.mesh();assert len(replacement['vertices'])==9 and len(replacement['faces'])==4
            repro=s.surface(dict(kind='reproject_detail',hierarchy=hierarchy,levels=1,target_level=1,source_faces=selected,max_distance=.1))['result']['reprojection']
            actual=s.surface(dict(kind='evaluate_multires',hierarchy=repro['hierarchy']))['result']['evaluation']['mesh']
            assert len(actual['vertices'])==25
            assert all(abs(p[2]-.05)<1e-7 for p in actual['vertices'].values())
            assert all(hit['face'] in selected for hit in repro['projection']['samples'])
            assert abs(repro['max_distance']-.05)<1e-7 and abs(repro['rms_distance']-.05)<1e-7
            assert s.mesh()==replacement
            save(s.out/'reprojection.json',repro);save(s.out/'evaluated.json',actual)
            s.evidence.update(source_selected_cage_faces=1,replacement_cage_faces=4,replacement_cage_vertices=9,fitted_samples=25,unselected_closer_layer_z=.01,selected_detailed_layer_z=.05,selected_source_faces=selected,max_distance=repro['max_distance'],rms_distance=repro['rms_distance'],analytic_z_error=max(abs(p[2]-.05) for p in actual['vertices'].values()),replacement_unchanged=True)
            report['reprojection']=s.evidence
        finally:s.finish()
        assert digest(binary)==report['binary_sha256'];assert digest(checkpoint)==report['source_sha256'];report['status']='pass'
    except Exception as error: report.update(status='fail',error=str(error));raise
    finally:save(out/'report.json',report)
if __name__=='__main__':main()
