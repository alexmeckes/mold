"""Profile/holes acceptance through GPU-default JSONL. Build CLI before running.
Existing reports are never overwritten; archive a failed attempt explicitly.
"""
import json,math,os,pathlib,subprocess,sys
ROOT=pathlib.Path(__file__).resolve().parents[2];OUT=ROOT/'artifacts/mounting-plate';SEGMENTS=16

def scalar(name,scale=1):return {'parameter':name,'scale':scale}
def source(step,role):return {'kind':'output','step':step,'role':role}
def edit(name,dependency,kind,count,operation):return {'name':name,'action':{'kind':'edit','target':{'source':dependency,'entity_kind':kind,'min_count':count,'max_count':count},'operation':operation}}
def definition():
 holes=[{'name':name,'shape':{'kind':'circle','center':[scalar('pitch_x',x),scalar('pitch_y',y)],'radius':scalar('hole_radius'),'segments':SEGMENTS}}for name,x,y in [('south_west',-.5,-.5),('south_east',.5,-.5),('north_east',.5,.5),('north_west',-.5,.5)]]
 return {'version':1,'parameters':{'width':{'value':8,'min':6,'max':12},'thickness':{'value':1,'min':.4,'max':2},'hole_radius':{'value':.4,'min':.1,'max':2.5},'pitch_x':{'value':4,'min':2,'max':12},'pitch_y':{'value':3,'min':2,'max':10},'bevel':{'value':.1,'min':.05,'max':.2}},'steps':[
 {'name':'sketch','action':{'kind':'profile','outer':{'kind':'rectangle','center':[0,0],'size':[scalar('width'),6]},'holes':holes}},
 edit('solid',source('sketch','faces'),'face',1,{'kind':'extrude_profile','height':scalar('thickness')}),
 edit('edge_finish',source('solid','edges.bottom_outer'),'edge',4,{'kind':'bevel_edges','width':scalar('bevel')}),
 edit('top_finish',source('solid','top'),'face',1,{'kind':'set_material','material':2}),
 edit('hole_finish',source('solid','hole_walls'),'face',4*SEGMENTS,{'kind':'set_material','material':3}),
 edit('bevel_finish',source('edge_finish','bevel_faces'),'face',4,{'kind':'set_material','material':1})]}
def volume(width,thickness,radius):
 area=SEGMENTS/2*radius*radius*math.sin(2*math.pi/SEGMENTS)
 return (width*6-4*area)*thickness-(.1**2*(width+6)-4*.1**3/3)
OUT.mkdir(parents=True,exist_ok=True)
if (OUT/'report.json').exists():raise SystemExit('Existing report preserved; archive previous attempt before running again.')
CLI=pathlib.Path(os.environ.get('MESH_CLI',str(ROOT/'target/release/mesh-cli')))
commands=(OUT/'commands.jsonl').open('w');responses=(OUT/'responses.jsonl').open('w');stderr=(OUT/'stderr.log').open('w');process=subprocess.Popen([str(CLI),'run'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=stderr,text=True,bufsize=1)
revision=0;requests=0;rejections=0;unexpected=[];steps=[];evidence={};serial=0

def send(request,reject=False):
 global revision,requests,rejections
 requests+=1;commands.write(json.dumps(request,separators=(',',':'))+'\n');commands.flush();process.stdin.write(json.dumps(request)+'\n');process.stdin.flush();line=process.stdout.readline()
 if not line:raise RuntimeError('CLI exited: '+(OUT/'stderr.log').read_text())
 responses.write(line);responses.flush();response=json.loads(line)
 if not response['ok']:
  if reject:rejections+=1;return response
  unexpected.append({'request':request,'response':response});raise RuntimeError(response)
 if reject:raise RuntimeError('invalid hole arrangement unexpectedly accepted')
 result=response['result'];revision=result.get('current_revision',result.get('revision',revision));return result

def apply(label,command,reject=False):
 global serial
 serial+=1;return send({'command':'apply','request_id':f'plate-{serial}-{label}','expected_revision':revision,'commands':[command]},reject)
def check(label,width,thickness,radius,pitch_x,pitch_y):
 state=send({'command':'inspect'});m=state['mesh'];expected=volume(width,thickness,radius)
 assert m['boundary_edges']==0 and m['components']==1 and m['euler_characteristic']==-6,m
 assert abs(m['signed_volume']-expected)<2e-4,(m['signed_volume'],expected)
 assert abs(m['bounds']['max'][0]-width/2)<1e-5 and abs(m['bounds']['min'][0]+width/2)<1e-5
 assert abs(m['bounds']['min'][2])<1e-5 and abs(m['bounds']['max'][2]-thickness)<1e-5
 caps=[f for f in m['face_details']if len(f['hole_starts'])==4];assert len(caps)==2 and all(set(f['hole_names'])=={'south_west','south_east','north_east','north_west'}for f in caps)
 materials=[f['material']for f in m['face_details']];assert materials.count(2)==1 and materials.count(3)==4*SEGMENTS and materials.count(1)==4
 rays=[]
 for x in [-pitch_x/2,pitch_x/2]:
  for y in [-pitch_y/2,pitch_y/2]:
   r=send({'command':'ray_cast','origin':[x,y,thickness+1],'direction':[0,0,-1]});assert r['hit']is None,('filled hole',x,y,r);rays.append({'origin':[x,y,thickness+1],'hit':None})
 center=send({'command':'ray_cast','origin':[0,0,thickness+1],'direction':[0,0,-1]})['hit'];assert abs(center['point'][2]-thickness)<1e-5
 near=send({'command':'nearest','point':[pitch_x/2,pitch_y/2,thickness/2]})['hit'];expected_distance=radius*math.cos(math.pi/SEGMENTS);assert abs(near['distance']-expected_distance)<2e-5,(near,expected_distance)
 hole_material={f['id']:f['material']for f in m['face_details']};assert hole_material[near['face']]==3
 ref=send({'command':'resolve','name':'solid.top'})['references'];assert len(ref)==1
 evidence[label]={'parameters':{'width':width,'height':6,'thickness':thickness,'hole_radius':radius,'pitch_x':pitch_x,'pitch_y':pitch_y,'bevel':.1,'circle_segments':SEGMENTS},'analytic_volume':expected,'observed_volume':m['signed_volume'],'absolute_volume_error':abs(m['signed_volume']-expected),'bounds':m['bounds'],'topology':{k:m[k]for k in ['vertices','edges','faces','triangles','boundary_edges','components','euler_characteristic']},'material_face_counts':{str(k):materials.count(k)for k in sorted(set(materials))},'through_hole_rays':rays,'plate_center_hit':center,'nearest_hole_wall':near,'expected_wall_distance':expected_distance,'top_reference':ref[0]};steps.append(label);return state,ref[0]
def uv_signature(state):
 m=state['mesh'];vertices=m['vertex_details']
 return {json.dumps([f['material'],vertices[str(v)],uv],separators=(',',':'))for f in m['face_details']for v,uv in zip(f['vertices'],f['corner_uvs'])}
try:
 caps=send({'command':'capabilities'});assert caps['backend']!='explicit-reference';evidence['backend']=caps['backend'];steps.append('actual_gpu_backend')
 program=definition();(OUT/'plate-program.json').write_text(json.dumps(program,indent=2)+'\n');apply('define',{'command':'define_program','program':program});_,old=check('initial_four_hole_plate',8,1,.4,4,3)
 apply('resize',{'command':'set_parameters','values':{'width':9,'thickness':1.2,'hole_radius':.5,'pitch_x':4.5,'pitch_y':3.5}});before,new=check('resized_profile_regenerated',9,1.2,.5,4.5,3.5);assert old['entity']['id']!=new['entity']['id'];evidence['stale_reference_rejection']=send({'command':'check_ref','reference':old},True);steps.append('stale_generated_reference_rejected')
 bad=apply('overlapping-holes',{'command':'set_parameters','values':{'hole_radius':1.1,'pitch_y':2}},True);assert bad['diagnostic']['code']=='program_failed' and bad['diagnostic']['step']=='sketch';assert send({'command':'inspect'})==before;evidence['overlap_rejection']=bad;steps.append('overlapping_holes_rejected_atomically')
 apply('recover-radius',{'command':'set_parameters','values':{'hole_radius':.45}});before,_=check('recovered_hole_radius',9,1.2,.45,4.5,3.5)
 bad=apply('outside-holes',{'command':'set_parameters','values':{'pitch_x':12}},True);assert bad['diagnostic']['code']=='program_failed' and bad['diagnostic']['step']=='sketch';assert send({'command':'inspect'})==before;evidence['outside_rejection']=bad;steps.append('outside_holes_rejected_atomically')
 apply('recover-pitch',{'command':'set_parameters','values':{'pitch_x':4.25}});check('recovered_hole_pitch',9,1.2,.45,4.25,3.5)
 saved=send({'command':'inspect'});history=send({'command':'history'});send({'command':'save','path':str(OUT/'document.json')});send({'command':'load','path':str(OUT/'document.json'),'expected_revision':revision});assert send({'command':'history'})==history and send({'command':'inspect'})==saved;steps.append('native_profile_program_reopened')
 apply('after-reopen-thickness',{'command':'set_parameters','values':{'thickness':1.1}});native,_=check('edit_after_reopen',9,1.1,.45,4.25,3.5);assert not send({'command':'intersections'})['intersections'];steps.append('global_intersections_empty')
 send({'command':'save','path':str(OUT/'document.json')});send({'command':'export_obj','path':str(OUT/'document.obj')});send({'command':'view','path':str(OUT/'document.html')});steps.append('native_obj_viewer_exports')
 evidence['native_program_document']={'document_id':native['document_id'],'revision':native['revision']}
 imported=send({'command':'import_obj','path':str(OUT/'document.obj'),'expected_revision':revision});roundtrip=send({'command':'inspect'});m=roundtrip['mesh'];assert m['boundary_edges']==0 and m['euler_characteristic']==-6 and m['components']==1;assert abs(m['signed_volume']-volume(9,1.1,.45))<2e-4;assert all(not f['hole_starts']for f in m['face_details']);assert uv_signature(native)==uv_signature(roundtrip)
 for x in [-4.25/2,4.25/2]:
  for y in [-3.5/2,3.5/2]:assert send({'command':'ray_cast','origin':[x,y,2.1],'direction':[0,0,-1]})['hit']is None
 evidence['obj_roundtrip']={'topology':{k:m[k]for k in ['vertices','edges','faces','triangles','boundary_edges','components','euler_characteristic']},'signed_volume':m['signed_volume'],'material_uv_position_signature_preserved':True,'through_hole_rays_miss':True,'holed_caps_tessellated':True};send({'command':'save','path':str(OUT/'obj-reimport.json')});steps.append('obj_roundtrip_preserves_holes_material_uvs')
except Exception as error:
 if not unexpected:unexpected.append({'driver_error':str(error)})
finally:
 process.stdin.close();process.wait(timeout=60);commands.close();responses.close();stderr.close();report={'ok':not unexpected,'execution':'GPU-default JSONL CLI only; no direct mesh APIs','binary':str(CLI),'requests':requests,'intentional_rejections':rejections,'unexpected_failures':unexpected,'completed_step_count':len(steps),'completed_steps':steps,'final_revision':revision,'circle_approximation':'regular polygon, 16 segments per hole, analytic volume uses polygon area rather than pi*r^2','evidence':evidence,'scope':'functional acceptance; no performance claim'};(OUT/'report.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
 if unexpected:sys.exit(1)
