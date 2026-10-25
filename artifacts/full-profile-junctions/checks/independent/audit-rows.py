"""Independently audit all authored boundary-to-row station vectors on a published cage."""
import argparse,hashlib,json,math,pathlib
p=argparse.ArgumentParser();p.add_argument('--native',type=pathlib.Path,required=True);p.add_argument('--mesh',type=pathlib.Path,required=True);p.add_argument('--params-dir',type=pathlib.Path,required=True);p.add_argument('--out',type=pathlib.Path,required=True);a=p.parse_args()
native=json.loads(a.native.read_text());content=native['payload']['content'];mesh=json.loads(a.mesh.read_text());assert content['mesh']==mesh,'native content and published cage differ'
outputs=content['outputs'];reports=[];all_controls=set()
def ids(name):
 es=outputs[name]['entities'];assert all(e['kind']=='vertex' for e in es);return [str(e['id']) for e in es]
for index in range(3):
 params=json.loads((a.params_dir/f'row-{index}-params.json').read_text());prefix=f'profile_row_{index}';boundary=ids(prefix+'.vertices.boundary');controls=ids(prefix+'.vertices.row_0');sorted_controls=ids(prefix+'.vertices.controls');assert len(controls)==15 and set(controls)==set(sorted_controls);assert not all_controls.intersection(controls);all_controls.update(controls)
 row=params['rows'][0];assert len(row['directions'])==len(row['spacing'])==len(controls)
 spacing_errors=[];direction_errors=[];target_errors=[]
 for offset,control in enumerate(controls):
  origin=mesh['vertices'][boundary[(row['start_station']+offset)%len(boundary)]];position=mesh['vertices'][control];delta=[v-u for u,v in zip(origin,position)];length=math.sqrt(sum(x*x for x in delta));direction=row['directions'][offset];magnitude=math.sqrt(sum(x*x for x in direction));unit=[v/magnitude for v in direction]
  spacing_errors.append(abs(length-row['spacing'][offset]));direction_errors.append(math.sqrt(sum((d/length-u)**2 for d,u in zip(delta,unit))));target_errors.append(math.dist(position,[b+row['spacing'][offset]*u for b,u in zip(origin,unit)]))
 assert max(spacing_errors)<1e-6 and max(direction_errors)<1e-6 and max(target_errors)<1e-6,(index,spacing_errors,direction_errors,target_errors)
 reports.append({'row':index,'stations':15,'boundary_vertices':len(boundary),'max_physical_spacing_error':max(spacing_errors),'max_unit_direction_error':max(direction_errors),'max_authored_target_error':max(target_errors),'controls_distinct':True})
summary={'status':'passed','measurement':'represented cage positions, independent f64 vector audit','native_revision':native['payload']['revision'],'whole_rows':3,'stations':45,'distinct_controls':len(all_controls),'inputs':{str(path):hashlib.sha256(path.read_bytes()).hexdigest() for path in [a.native,a.mesh]},'rows':reports}
a.out.write_text(json.dumps(summary,indent=2)+'\n');print(json.dumps(summary))
