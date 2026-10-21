"""GPU-default JSONL acceptance of persistent parameterized construction programs.
Run only after `cargo build -p mesh-cli`; all selections come from semantic dependencies.
"""
import json,pathlib,subprocess,sys
ROOT=pathlib.Path(__file__).resolve().parents[2];OUT=ROOT/'artifacts/program-revision'
def scalar(name,scale=1):return {'parameter':name,'scale':scale}
def output(step,role):return {'kind':'output','step':step,'role':role}
def edit(name,source,kind,count,operation):return {'name':name,'action':{'kind':'edit','target':{'source':source,'entity_kind':kind,'min_count':count,'max_count':count},'operation':operation}}
def enclosure():return {'version':1,'parameters':{'width':{'value':4,'min':3,'max':6},'wall':{'value':.25,'min':.1,'max':3.5},'depth':{'value':1.25,'min':.2,'max':1.7},'bevel':{'value':.1,'min':.05,'max':.2}},'steps':[
 {'name':'body','action':{'kind':'box','size':[scalar('width'),3,2]}},
 edit('opening',{'kind':'query','query':{'kind':'normal','direction':[0,0,1],'min_dot':.999}},'face',1,{'kind':'inset','distance':scalar('wall')}),
 edit('cavity',output('opening','cap'),'face',1,{'kind':'extrude','offset':[0,0,scalar('depth',-1)]}),
 edit('bottom_ring',{'kind':'face_edges','query':{'kind':'normal','direction':[0,0,-1],'min_dot':.999}},'edge',4,{'kind':'bevel_edges','width':scalar('bevel')}),
 edit('floor_material',output('cavity','cap'),'face',1,{'kind':'set_material','material':2}),
 edit('bevel_material',output('bottom_ring','bevel_faces'),'face',4,{'kind':'set_material','material':1})]}
def plane():return {'version':1,'parameters':{'span':{'value':3,'min':1,'max':5}},'steps':[{'name':'surface','action':{'kind':'plane','size':[scalar('span'),2]}},edit('coat',output('surface','faces'),'face',1,{'kind':'set_material','material':3})]}
def expected_volume(width,wall,depth):return width*3*2-(width-2*wall)*(3-2*wall)*depth-.1**2*(width+3)+4*.1**3/3
OUT.mkdir(parents=True,exist_ok=True)
if (OUT/'report.json').exists():raise SystemExit('Existing acceptance report retained; archive this directory before another recorded attempt.')
commands=(OUT/'commands.jsonl').open('w');responses=(OUT/'responses.jsonl').open('w');stderr=(OUT/'stderr.log').open('w');process=subprocess.Popen([str(ROOT/'target/debug/mesh-cli'),'run'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=stderr,text=True,bufsize=1)
revision=0;requests=0;intentional_rejections=0;unexpected=[];steps=[];evidence={};serial=0

def send(request,expect_rejection=False):
 global revision,requests,intentional_rejections
 requests+=1;commands.write(json.dumps(request,separators=(',',':'))+'\n');commands.flush();process.stdin.write(json.dumps(request)+'\n');process.stdin.flush();line=process.stdout.readline()
 if not line:raise RuntimeError('CLI unexpectedly exited: '+(OUT/'stderr.log').read_text())
 responses.write(line);responses.flush();r=json.loads(line)
 if not r['ok']:
  if expect_rejection:intentional_rejections+=1;return r
  unexpected.append({'request':request,'response':r});raise RuntimeError(r)
 if expect_rejection:raise RuntimeError('impossible wall accepted')
 result=r['result'];revision=result.get('current_revision',result.get('revision',revision));return result

def apply(name,command,expect_rejection=False):
 global serial
 serial+=1;return send({'command':'apply','request_id':f'program-{serial}-{name}','expected_revision':revision,'commands':[command]},expect_rejection)

def inspect_enclosure(label,width,wall,depth):
 state=send({'command':'inspect'});m=state['mesh'];assert abs(m['bounds']['min'][0]+width/2)<1e-5 and abs(m['bounds']['max'][0]-width/2)<1e-5;assert m['boundary_edges']==0 and m['components']==1
 expected=expected_volume(width,wall,depth);assert abs(m['signed_volume']-expected)<1e-4,(m['signed_volume'],expected)
 floor=send({'command':'resolve','name':'cavity.cap'})['references'];bevel=send({'command':'resolve','name':'bottom_ring.bevel_faces'})['references'];assert len(floor)==1 and len(bevel)==4
 materials={f['id']:f['material']for f in m['face_details']};assert materials[floor[0]['entity']['id']]==2 and all(materials[r['entity']['id']]==1 for r in bevel)
 ray=send({'command':'ray_cast','origin':[0,0,3],'direction':[0,0,-1]})['hit'];nearest=send({'command':'nearest','point':[0,0,0]})['hit'];assert abs(ray['point'][2]-(1-depth))<1e-5 and ray['face']==floor[0]['entity']['id'];assert abs(nearest['point'][2]-(1-depth))<1e-5
 evidence[label]={'parameters':{'width':width,'wall':wall,'depth':depth,'bevel':.1},'analytic_volume':expected,'observed_volume':m['signed_volume'],'bounds':m['bounds'],'vertices':m['vertices'],'edges':m['edges'],'faces':m['faces'],'floor_reference':floor[0],'bevel_face_ids':[r['entity']['id']for r in bevel],'ray':ray,'nearest':nearest}
 steps.append(label);return state,floor[0]
try:
 caps=send({'command':'capabilities'});evidence['backend']=caps['backend'];assert caps['backend']!='explicit-reference';steps.append('actual_gpu_backend')
 definition=enclosure();(OUT/'enclosure-program.json').write_text(json.dumps(definition,indent=2)+'\n');apply('define',{'command':'define_program','program':definition});initial,old_ref=inspect_enclosure('initial_enclosure',4,.25,1.25)
 apply('dimensions',{'command':'set_parameters','values':{'width':5,'depth':1.4,'wall':.35}});updated,new_ref=inspect_enclosure('width_depth_wall_regenerated',5,.35,1.4);assert new_ref['entity']['id']!=old_ref['entity']['id']
 stale=send({'command':'check_ref','reference':old_ref},True);evidence['stale_reference_rejection']=stale;steps.append('old_generated_reference_stale')
 before=send({'command':'inspect'});before_revision=revision;bad=apply('impossible-wall',{'command':'set_parameters','values':{'wall':3}},True);after=send({'command':'inspect'});assert after==before and revision==before_revision;evidence['impossible_wall_rejection']=bad;steps.append('impossible_wall_atomic_rejection')
 apply('recover-wall',{'command':'set_parameters','values':{'wall':.3}});inspect_enclosure('recovered_wall',5,.3,1.4)
 history=send({'command':'history'});send({'command':'save','path':str(OUT/'document.json')});send({'command':'load','path':str(OUT/'document.json'),'expected_revision':revision});assert send({'command':'history'})==history;steps.append('native_program_history_reopened')
 apply('after-load-width',{'command':'set_parameters','values':{'width':4.5}});before,_=inspect_enclosure('edit_after_reopen',4.5,.3,1.4)
 prepared=send({'command':'prepare','request_id':'program-preview-depth','expected_revision':revision,'commands':[{'command':'set_parameters','values':{'depth':1.3}}]});assert send({'command':'inspect'})==before;send({'command':'commit','token':prepared['token']});final,_=inspect_enclosure('preview_committed_regeneration',4.5,.3,1.3)
 assert not send({'command':'intersections'})['intersections'];send({'command':'save','path':str(OUT/'document.json')});send({'command':'export_obj','path':str(OUT/'document.obj')});send({'command':'view','path':str(OUT/'document.html')});steps.append('enclosure_exports')
 apply('replace-plane',{'command':'replace_program','program':plane()});apply('resize-plane',{'command':'set_parameters','values':{'span':4}});plane_state=send({'command':'inspect'});assert plane_state['mesh']['faces']==1 and plane_state['mesh']['face_details'][0]['material']==3 and plane_state['mesh']['bounds']['max'][0]==2;evidence['additional_plane']=plane_state['mesh'];send({'command':'save','path':str(OUT/'plane.json')});send({'command':'export_obj','path':str(OUT/'plane.obj')});send({'command':'view','path':str(OUT/'plane.html')});steps.append('additional_plane_regeneration')
except Exception as error:
 if not unexpected:unexpected.append({'driver_error':str(error)})
finally:
 process.stdin.close();process.wait(timeout=30);commands.close();responses.close();stderr.close();report={'ok':not unexpected,'execution':'actual GPU-default JSONL CLI only; no direct mesh APIs','requests':requests,'intentional_rejections':intentional_rejections,'unexpected_failures':unexpected,'completed_step_count':len(steps),'completed_steps':steps,'final_revision':revision,'evidence':evidence,'scope':'functional acceptance, no performance claim'};prior=[{'path':p.parent.name,**{k:json.loads(p.read_text())[k] for k in ['ok','requests','intentional_rejections','unexpected_failures']}} for p in sorted(OUT.glob('attempt-*/report.json'))];report['prior_attempts']=prior;report['all_attempts_request_count']=requests+sum(p['requests'] for p in prior);report['all_attempts_intentional_rejections']=intentional_rejections+sum(p['intentional_rejections'] for p in prior);(OUT/'report.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
 if unexpected:sys.exit(1)
