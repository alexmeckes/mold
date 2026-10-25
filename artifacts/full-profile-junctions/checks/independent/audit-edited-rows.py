"""Resolve frozen authored station/target coordinates independently after ID regeneration."""
import argparse,collections,hashlib,json,math,pathlib,struct
p=argparse.ArgumentParser();p.add_argument('--anchor-native',type=pathlib.Path,required=True);p.add_argument('--mesh',type=pathlib.Path,required=True);p.add_argument('--params-dir',type=pathlib.Path,required=True);p.add_argument('--out',type=pathlib.Path,required=True);a=p.parse_args()
reference=json.loads(a.anchor_native.read_text())['payload']['content'];mesh=json.loads(a.mesh.read_text());by_position=collections.defaultdict(list)
for v,point in mesh['vertices'].items():by_position[tuple(point)].append(v)
edges={tuple(sorted(map(str,e['vertices']))) for e in mesh['edges'].values()};outputs=reference['outputs'];reports=[];all_controls=set();f32=lambda x:struct.unpack('f',struct.pack('f',x))[0]
def unique(point):
 ids=by_position[tuple(point)];assert len(ids)==1,('authored coordinate must resolve uniquely',point,ids);return ids[0]
for index in range(3):
 params=json.loads((a.params_dir/f'row-{index}-params.json').read_text());row=params['rows'][0];boundary=[str(e['id']) for e in outputs[f'profile_row_{index}.vertices.boundary']['entities']];controls=[];spacing_errors=[];direction_errors=[]
 for offset,(direction,spacing) in enumerate(zip(row['directions'],row['spacing'])):
  origin=reference['mesh']['vertices'][boundary[(row['start_station']+offset)%len(boundary)]];magnitude=math.sqrt(sum(x*x for x in direction));unit=[x/magnitude for x in direction];target=[f32(b+spacing*u) for b,u in zip(origin,unit)];b=unique(origin);c=unique(target);assert tuple(sorted([b,c])) in edges;controls.append(c);actual=mesh['vertices'][c];delta=[x-y for x,y in zip(actual,origin)];length=math.sqrt(sum(x*x for x in delta));spacing_errors.append(abs(length-spacing));direction_errors.append(math.sqrt(sum((x/length-u)**2 for x,u in zip(delta,unit))))
 assert len(controls)==15 and len(set(controls))==15;assert all(tuple(sorted(pair)) in edges for pair in zip(controls,controls[1:]));assert not all_controls.intersection(controls);all_controls.update(controls);assert max(spacing_errors)<1e-6 and max(direction_errors)<1e-6
 reports.append({'row':index,'stations':15,'exact_target_positions':True,'unique_semantic_position_matches':True,'control_chain_connected':True,'max_physical_spacing_error':max(spacing_errors),'max_unit_direction_error':max(direction_errors)})
summary={'status':'passed','measurement':'represented cage with count-checked frozen station and authored target position matching; regenerated IDs unused','whole_rows':3,'stations':45,'distinct_controls':len(all_controls),'inputs':{str(path):hashlib.sha256(path.read_bytes()).hexdigest() for path in [a.anchor_native,a.mesh]},'rows':reports};a.out.write_text(json.dumps(summary,indent=2)+'\n');print(json.dumps(summary))
