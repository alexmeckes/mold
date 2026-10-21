"""Recorded revolve acceptance via the release GPU-default JSONL CLI only.
Run after production freeze and `cargo build --release -p mesh-cli`.
Existing reports refuse overwrite; archive any failed attempt with its complete logs.
"""
import json,math,pathlib,subprocess,sys
ROOT=pathlib.Path(__file__).resolve().parents[2];OUT=ROOT/'artifacts/flanged-bushing';N=16

def analytic(d,angle):
 q=d['flange_radius']**2*d['flange_height']+d['body_radius']**2*(d['height']-d['flange_height'])-d['bore']**2*d['height']
 return N/2*math.sin(math.radians(angle)/N)*q

def uv_signature(state):
 mesh=state['mesh'];vertices=mesh['vertex_details']
 return {json.dumps([f['material'],vertices[str(v)],uv],separators=(',',':'))for f in mesh['face_details']for v,uv in zip(f['vertices'],f['corner_uvs'])}
OUT.mkdir(parents=True,exist_ok=True)
if (OUT/'report.json').exists():raise SystemExit('Existing acceptance report retained. Archive the previous attempt before rerunning.')
program=json.loads((OUT/'bushing-program.json').read_text());commands=(OUT/'commands.jsonl').open('w');responses=(OUT/'responses.jsonl').open('w');stderr=(OUT/'stderr.log').open('w')
process=subprocess.Popen([str(ROOT/'target/release/mesh-cli'),'run'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=stderr,text=True,bufsize=1)
revision=0;requests=0;rejections=0;unexpected=[];steps=[];evidence={};serial=0

def send(request,reject=False):
 global revision,requests,rejections
 requests+=1;commands.write(json.dumps(request,separators=(',',':'))+'\n');commands.flush();process.stdin.write(json.dumps(request)+'\n');process.stdin.flush();line=process.stdout.readline()
 if not line:raise RuntimeError('CLI exited: '+(OUT/'stderr.log').read_text())
 responses.write(line);responses.flush();response=json.loads(line)
 if not response['ok']:
  if reject:rejections+=1;return response
  unexpected.append({'request':request,'response':response});raise RuntimeError(response)
 if reject:raise RuntimeError('intentionally invalid request unexpectedly succeeded')
 result=response['result'];revision=result.get('current_revision',result.get('revision',revision));return result

def apply(name,command,reject=False):
 global serial
 serial+=1;return send({'command':'apply','request_id':f'bushing-{serial}-{name}','expected_revision':revision,'commands':[command]},reject)

def verify(label,d,angle,require_roles=True):
 state=send({'command':'inspect'});mesh=state['mesh'];expected=analytic(d,angle);full=angle==360
 assert mesh['boundary_edges']==0 and mesh['components']==1 and mesh['euler_characteristic']==(0 if full else 2),mesh
 assert abs(mesh['signed_volume']-expected)<2e-4,(mesh['signed_volume'],expected)
 assert abs(mesh['bounds']['min'][1])<1e-5 and abs(mesh['bounds']['max'][1]-d['height'])<1e-5
 assert abs(mesh['bounds']['max'][0]-d['flange_radius'])<1e-5
 if full:assert abs(mesh['bounds']['min'][2]+d['flange_radius'])<1e-5 and abs(mesh['bounds']['max'][2]-d['flange_radius'])<1e-5
 else:assert mesh['bounds']['max'][2]<1e-5 and abs(mesh['bounds']['min'][2]+d['flange_radius'])<1e-5
 materials={f['id']:f['material']for f in mesh['face_details']};counts={str(m):list(materials.values()).count(m)for m in sorted(set(materials.values()))}
 assert all(counts.get(str(m))==N for m in [1,2,3])
 bore_ray=send({'command':'ray_cast','origin':[0,d['height']+1,0],'direction':[0,-1,0]});assert bore_ray['hit']is None
 theta=math.radians(angle)/N/2;middle=d['flange_height']+(d['height']-d['flange_height'])/2
 body_query=[(d['body_radius']+.05)*math.cos(theta),middle,-(d['body_radius']+.05)*math.sin(theta)]
 body_hit=send({'command':'nearest','point':body_query})['hit'];assert materials[body_hit['face']]==2
 bore_hit=send({'command':'nearest','point':[0,middle,0]})['hit'];assert materials[bore_hit['face']]==3
 apothem=d['bore']*math.cos(math.radians(angle)/N/2);assert abs(bore_hit['distance']-apothem)<2e-5
 seams=[int(k)for k,e in mesh['edge_details'].items()if e['seam']]
 if full:
  flags={}
  for f in mesh['face_details']:
   for vertex,uv in zip(f['vertices'],f['corner_uvs']):flags.setdefault(vertex,set()).add(uv[0])
  assert len(seams)>=6 and any(0 in values and 1 in values for values in flags.values())
 elif require_roles:
  for role in ['turn.start_cap','turn.end_cap']:assert len(send({'command':'resolve','name':role})['references'])==1
 evidence[label]={'dimensions':d.copy(),'angle_degrees':angle,'angular_intervals':N,'analytic_volume':expected,'observed_volume':mesh['signed_volume'],'volume_error':abs(mesh['signed_volume']-expected),'bounds':mesh['bounds'],'topology':{k:mesh[k]for k in ['vertices','edges','faces','triangles','boundary_edges','components','euler_characteristic']},'material_face_counts':counts,'through_bore_ray':bore_ray,'body_wall_nearest':body_hit,'bore_wall_nearest':bore_hit,'expected_bore_apothem':apothem,'seam_edge_count':len(seams)}
 steps.append(label);return state
try:
 caps=send({'command':'capabilities'});assert caps['backend']!='explicit-reference' and caps.get('adapter');evidence['backend']=caps['backend'];evidence['adapter']=caps['adapter'];steps.append('actual_gpu_release_backend')
 d={'bore':.5,'flange_radius':2,'body_radius':1.25,'flange_height':.4,'height':2}
 apply('define',{'command':'define_program','program':program});verify('full_turn_bushing',d,360);old=send({'command':'resolve','name':'turn.surfaces.edge_3'})['references'][0]
 updates={'flange_radius':2.2,'body_radius':1.4,'height':2.4,'bore':.6};apply('resize',{'command':'set_parameters','values':updates});d.update(updates);before=verify('dimension_regeneration',d,360)
 evidence['stale_reference_rejection']=send({'command':'check_ref','reference':old},True);steps.append('stale_generated_reference_rejected')
 bad=apply('cross-axis',{'command':'set_parameters','values':{'bore':-.1}},True);assert bad['diagnostic']['code']=='program_failed' and bad['diagnostic']['step']=='turn';assert send({'command':'inspect'})==before;evidence['axis_crossing_rejection']=bad;steps.append('axis_crossing_rejected_atomically')
 apply('recover',{'command':'set_parameters','values':{'bore':.55}});d['bore']=.55;verify('positive_radius_recovery',d,360)
 history=send({'command':'history'});saved=send({'command':'inspect'});send({'command':'save','path':str(OUT/'document.json')});send({'command':'load','path':str(OUT/'document.json'),'expected_revision':revision});assert send({'command':'inspect'})==saved and send({'command':'history'})==history;steps.append('native_program_reopened')
 apply('after-reopen',{'command':'set_parameters','values':{'body_radius':1.45}});d['body_radius']=1.45;native=verify('edit_after_reopen',d,360);assert not send({'command':'intersections'})['intersections'];send({'command':'save','path':str(OUT/'document.json')});send({'command':'export_obj','path':str(OUT/'document.obj')});send({'command':'view','path':str(OUT/'document.html')});steps.append('full_turn_exports')
 send({'command':'import_obj','path':str(OUT/'document.obj'),'expected_revision':revision});imported=verify('obj_roundtrip_full_turn',d,360,False);assert uv_signature(imported)==uv_signature(native);evidence['obj_uv_material_position_signature_preserved']=True;send({'command':'save','path':str(OUT/'obj-reimport.json')})
 send({'command':'load','path':str(OUT/'document.json'),'expected_revision':revision});apply('partial',{'command':'set_parameters','values':{'angle':180}});verify('capped_partial_180',d,180);assert not send({'command':'intersections'})['intersections'];send({'command':'save','path':str(OUT/'partial.json')});send({'command':'export_obj','path':str(OUT/'partial.obj')});send({'command':'view','path':str(OUT/'partial.html')});steps.append('partial_exports')
except Exception as error:
 if not unexpected:unexpected.append({'driver_error':str(error)})
finally:
 process.stdin.close();process.wait(timeout=60);commands.close();responses.close();stderr.close();report={'ok':not unexpected,'execution':'release GPU-default JSONL CLI only; no direct mesh APIs','requests':requests,'intentional_rejections':rejections,'unexpected_failures':unexpected,'completed_step_count':len(steps),'completed_steps':steps,'final_revision':revision,'polygonal_approximation':'16 angular intervals; partial180 with16 intervals is not half of full360 with16 intervals','evidence':evidence,'scope':'functional acceptance only; no timing or performance claim'};(OUT/'report.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
 if unexpected:sys.exit(1)
