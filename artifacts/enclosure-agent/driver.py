"""Acceptance exercise through the actual GPU-default JSONL CLI; no mesh API imports."""
import collections,json,pathlib,subprocess,sys
ROOT=pathlib.Path(__file__).resolve().parents[2]
OUT=ROOT/'artifacts/enclosure-agent'
commands=(OUT/'commands.jsonl').open('w');responses=(OUT/'responses.jsonl').open('w');stderr=(OUT/'stderr.log').open('w')
process=subprocess.Popen([str(ROOT/'target/debug/mesh-cli'),'run'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=stderr,text=True,bufsize=1)
revision=0;request_count=0;intentional_rejections=0;unexpected_failures=[];steps=[];evidence={}
def send(request,intentional=False):
 global revision,request_count,intentional_rejections
 request_count+=1;commands.write(json.dumps(request,separators=(',',':'))+'\n');commands.flush()
 process.stdin.write(json.dumps(request)+'\n');process.stdin.flush();line=process.stdout.readline()
 if not line:raise RuntimeError('CLI exited: '+(OUT/'stderr.log').read_text())
 responses.write(line);responses.flush();response=json.loads(line)
 if not response['ok']:
  if intentional:intentional_rejections+=1;return response
  unexpected_failures.append({'request':request,'response':response});raise RuntimeError(response)
 if intentional:raise RuntimeError('intentionally invalid operation unexpectedly succeeded')
 result=response['result'];revision=result.get('current_revision',result.get('revision',revision));return result
counter=0
def apply(label,cmds,intentional=False):
 global counter
 counter+=1
 return send({'command':'apply','request_id':f'enclosure-{counter}-{label}','expected_revision':revision,'commands':cmds},intentional)
def op(kind,parameters,prefix=None):
 c={'command':'operation','operation':{'kind':kind,'parameters':parameters}}
 if prefix is not None:c['output_prefix']=prefix
 return c
def named(name,kind,parameters,prefix=None):
 c={'command':'apply_to_selection','name':name,'operation':{'kind':kind,**parameters}}
 if prefix is not None:c['output_prefix']=prefix
 return c
try:
 capabilities=send({'command':'capabilities'});evidence['backend']=capabilities['backend'];assert capabilities['backend']!='explicit-reference';steps.append('actual_gpu_backend')
 apply('box',[op('primitive',{'kind':'box','size':[4,3,2]})]);steps.append('box_4x3x2')
 apply('select-top',[{'command':'select_query','name':'top','query':{'kind':'normal','direction':[0,0,1],'min_dot':0.999}}]);resolved=send({'command':'resolve','name':'top'});assert len(resolved['references'])==1;steps.append('select_top_query')
 apply('inset',[named('$top','inset',{'distance':0.25},'opening')]);steps.append('inset_opening_025')
 before=send({'command':'inspect'});before_revision=revision
 rejected=apply('overdeep',[named('$opening.cap','extrude',{'offset':[0,0,-3]},'rejected')],True)
 after=send({'command':'inspect'});assert revision==before_revision and after==before
 evidence['intentional_rejection']=rejected;assert rejected['diagnostic']['code']=='geometric_intersection',rejected
 steps.append('overdeep_extrusion_structurally_rejected_atomically')
 apply('cavity',[named('$opening.cap','extrude',{'offset':[0,0,-1.25]},'cavity')]);floor_refs=send({'command':'resolve','name':'cavity.cap'})['references'];assert len(floor_refs)==1;floor_id=floor_refs[0]['entity']['id'];steps.append('recover_cavity_floor_minus025')
 inspected=send({'command':'inspect'});mesh=inspected['mesh'];vertices={int(k):v for k,v in mesh['vertex_details'].items()};edges={int(k):v for k,v in mesh['edge_details'].items()};valence=collections.Counter(v for edge in edges.values()for v in edge['vertices'])
 choices=[edge_id for edge_id,edge in edges.items()if all(abs(vertices[v][2]+1)<1e-6 and valence[v]==3 for v in edge['vertices'])];assert choices,'no inspected outer bottom valence-three edge';edge_id=min(choices);evidence['selected_bottom_edge']={'id':edge_id,'vertices':edges[edge_id]['vertices'],'positions':[vertices[v]for v in edges[edge_id]['vertices']]}
 apply('select-bottom-edge',[{'command':'set_selection','name':'bottom_edge','selection':{'entities':[{'kind':'edge','id':edge_id}]}}]);apply('bevel',[named('$bottom_edge','bevel',{'width':0.1},'bottom_bevel')]);steps.append('outer_bottom_edge_bevel_01')
 apply('materials',[named('$cavity.cap','set_material',{'material':2}),named('$bottom_bevel.bevel_faces','set_material',{'material':1})]);steps.append('floor_material2_bevel_material1')
 inspected=send({'command':'inspect'});final_mesh=inspected['mesh'];edge_positions=evidence['selected_bottom_edge']['positions'];edge_length=sum((a-b)**2 for a,b in zip(*edge_positions))**0.5;expected_volume=24-3.5*2.5*1.25-0.5*0.1**2*edge_length;assert abs(final_mesh['signed_volume']-expected_volume)<1e-5;assert final_mesh['boundary_edges']==0 and final_mesh['components']==1 and final_mesh['euler_characteristic']==2;evidence['geometry']={'expected_volume':expected_volume,'signed_volume':final_mesh['signed_volume'],'vertices':final_mesh['vertices'],'edges':final_mesh['edges'],'faces':final_mesh['faces'],'triangles':final_mesh['triangles'],'closed':True};face_material={f['id']:f['material']for f in inspected['mesh']['face_details']};assert face_material[floor_id]==2
 bevel_refs=send({'command':'resolve','name':'bottom_bevel.bevel_faces'})['references'];assert bevel_refs and all(face_material[r['entity']['id']]==1 for r in bevel_refs)
 ray=send({'command':'ray_cast','origin':[0,0,3],'direction':[0,0,-1]})['hit'];nearest=send({'command':'nearest','point':[0,0,0]})['hit'];assert ray['face']==floor_id and nearest['face']==floor_id;assert abs(ray['point'][2]+0.25)<1e-6 and abs(nearest['point'][2]+0.25)<1e-6;evidence['ray']=ray;evidence['nearest']=nearest;steps.append('ray_and_nearest_verify_floor')
 intersections=send({'command':'intersections'});assert not intersections['intersections'];steps.append('global_intersections_empty')
 history=send({'command':'history'});checkpoint=OUT/'document.json';send({'command':'save','path':str(checkpoint)});send({'command':'load','path':str(checkpoint),'expected_revision':revision});assert send({'command':'inspect'})==inspected;assert send({'command':'history'})==history;steps.append('native_save_reopen_preserves_content_history')
 send({'command':'export_obj','path':str(OUT/'document.obj')});send({'command':'view','path':str(OUT/'document.html')});steps.append('obj_and_viewer_exports')
except Exception as error:
 if not unexpected_failures:unexpected_failures.append({'driver_error':str(error)})
finally:
 process.stdin.close();process.wait(timeout=30);commands.close();responses.close();stderr.close()
 report={'ok':not unexpected_failures,'execution':'actual GPU-default mesh-cli JSONL, no direct mesh APIs','requests':request_count,'intentional_rejections':intentional_rejections,'unexpected_failures':unexpected_failures,'completed_step_count':len(steps),'completed_steps':steps,'final_revision':revision,'evidence':evidence,'scope':'acceptance exercise only; no statistical performance or timing claim'}
 report['prior_attempts']=[]
 for prior in sorted(OUT.glob('attempt-*/report.json')):
  previous=json.loads(prior.read_text());report['prior_attempts'].append({'path':prior.parent.name,'requests':previous['requests'],'intentional_rejections':previous['intentional_rejections'],'unexpected_failures':previous['unexpected_failures'],'note':'Retained initial controller diagnostic-code mismatch.' if prior.parent.name=='attempt-1' else 'Successful earlier build; repeated after validation/error-contract review fixes.'})
 report['all_attempts_request_count']=request_count+sum(p['requests'] for p in report['prior_attempts']);report['all_attempts_intentional_rejections']=intentional_rejections+sum(p['intentional_rejections'] for p in report['prior_attempts'])
 (OUT/'report.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
 if unexpected_failures:sys.exit(1)
