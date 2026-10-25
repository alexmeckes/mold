"""Match every source cage vertex to both represented directional-shell offsets."""
import argparse,collections,hashlib,json,math,pathlib,struct
p=argparse.ArgumentParser();p.add_argument('--source',type=pathlib.Path,required=True);p.add_argument('--shell',type=pathlib.Path,required=True);p.add_argument('--thickness',type=float,required=True);p.add_argument('--direction',default='0,0,1');p.add_argument('--out',type=pathlib.Path,required=True);a=p.parse_args()
source=json.loads(a.source.read_text());shell=json.loads(a.shell.read_text());direction=list(map(float,a.direction.split(',')));length=math.sqrt(sum(x*x for x in direction));assert length>0;direction=[x/length for x in direction];assert a.thickness>0
f32=lambda x:struct.unpack('f',struct.pack('f',x))[0]
expected=collections.Counter();max_projection_error=0.;max_transverse_error=0.
for source_point in source['vertices'].values():
 for sign in [-1,1]:
  point=tuple(f32(x+sign*.5*a.thickness*d) for x,d in zip(source_point,direction));expected[point]+=1;delta=[x-y for x,y in zip(point,source_point)];projection=sum(x*d for x,d in zip(delta,direction));max_projection_error=max(max_projection_error,abs(projection-sign*.5*a.thickness));max_transverse_error=max(max_transverse_error,math.sqrt(sum((x-projection*d)**2 for x,d in zip(delta,direction))))
actual=collections.Counter(tuple(point) for point in shell['vertices'].values());assert actual==expected,'shell vertices differ from complete represented centered directional offsets';assert len(shell['vertices'])==2*len(source['vertices'])
summary={'status':'passed','placement':'centered','direction':direction,'thickness':a.thickness,'source_vertices':len(source['vertices']),'shell_vertices':len(shell['vertices']),'exact_represented_vertex_multiset':True,'max_signed_half_thickness_error':max_projection_error,'max_transverse_offset_error':max_transverse_error,'inputs':{str(path):hashlib.sha256(path.read_bytes()).hexdigest() for path in [a.source,a.shell]}}
a.out.write_text(json.dumps(summary,indent=2)+'\n');print(json.dumps(summary))
