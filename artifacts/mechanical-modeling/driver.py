"""Default-GPU public API acceptance. Pass a fresh output directory; retains failures."""
import json, math, subprocess, sys
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
FIX=Path(__file__).resolve().parent
OUT=Path(sys.argv[1]).resolve()
OUT.mkdir(exist_ok=False)
reports={}
for name in ['enclosure','lid']:
    out=OUT/name;out.mkdir()
    with (out/'commands.jsonl').open('x') as commands, (out/'responses.jsonl').open('x') as responses, (out/'stderr.log').open('x') as stderr:
        p=subprocess.Popen([str(ROOT/'target/release/mesh-cli'),'run'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=stderr,text=True,bufsize=1)
        revision=0
        def send(q,reject=False):
            global revision
            line=json.dumps(q,separators=(',',':'))+'\n';commands.write(line);commands.flush();p.stdin.write(line);p.stdin.flush()
            line=p.stdout.readline();responses.write(line);responses.flush();assert line,'CLI exited'
            r=json.loads(line)
            if reject:assert not r['ok'],r;return r
            assert r['ok'],r
            r=r['result'];revision=r.get('current_revision',r.get('revision',revision));return r
        def apply(id,cmd,reject=False):return send({'command':'apply','request_id':id,'expected_revision':revision,'commands':[cmd]},reject)
        def ray(x,y):return send({'command':'ray_cast','origin':[x,y,10],'direction':[0,0,-1]})['hit']
        def verify(width):
            s=send({'command':'inspect'});m=s['mesh']
            assert (m['components'],m['boundary_edges'],m['euler_characteristic'])==(1,0,2 if name=='enclosure' else -2),m
            r=.25 if name=='enclosure' else .125
            x,y,z=width-2*r,6-2*r,(3 if name=='enclosure' else .5)-2*r
            # Independent volume of a box with two-segment quarter arcs and octant patches.
            rounded=x*y*z+2*r*(x*y+x*z+y*z)+2*math.sqrt(2)*r*r*(x+y+z)+8*r**3*(.25+math.sqrt(2)/12)
            k=2*math.sqrt(2)
            expected=(rounded-(width-1)*5*2.5+2*k*(.25*2.375-.0625*2.125) if name=='enclosure' else rounded+((width-1.25)*4.75-(width-2)*4)*.25-2*k*(.0625*.5+.1875*.125))
            assert abs(m['signed_volume']-expected)<3e-4,(m['signed_volume'],expected)
            assert not send({'command':'intersections'})['intersections']
            assert ray(width/2+1,0) is None
            if name=='enclosure':
                assert abs(ray(0,0)['point'][2]-.5)<1e-5
                for x in [-3,3]:
                    assert abs(ray(x,0)['point'][2]-.75)<1e-5
                    assert abs(ray(x+.375,0)['point'][2]-2.875)<1e-5
                roles=['left_boss.bore.wall','right_boss.boss.wall','cavity.operand.shape.faces','round.fillet_faces','round.corner_faces']
            else:
                assert abs(ray(0,0)['point'][2]-.25)<1e-5
                assert abs(ray(0,2.25)['point'][2]-.5)<1e-5
                for x in [-3,3]:assert ray(x,0) is None
                roles=['left_counterbore.head.wall','right_counterbore.shaft.wall','lip_raise.side_faces','round.fillet_faces','round.corner_faces']
            for role in roles:assert send({'command':'resolve','name':role})['references'],role
            return s
        try:
            caps=send({'command':'capabilities'});assert caps['adapter'] and caps['backend']!='explicit-reference'
            schema=send({'command':'schema'});(out/'schema.json').write_text(json.dumps(schema,indent=2)+'\n')
            program=json.loads((FIX/(name+'-program.json')).read_text())
            apply('define',{'command':'define_program','program':program})
            initial=verify(10)
            apply('resize',{'command':'set_parameters','values':{'width':11}});changed=verify(11)
            error=apply('invalid',{'command':'set_parameters','values':{'bore_radius':.5}},True);assert send({'command':'inspect'})==changed
            send({'command':'undo','expected_revision':revision});assert send({'command':'inspect'})['mesh']==initial['mesh']
            send({'command':'redo','expected_revision':revision});assert send({'command':'inspect'})['mesh']==changed['mesh']
            changed=send({'command':'inspect'});native=str(out/'document.json');send({'command':'save','path':native});send({'command':'load','path':native,'expected_revision':revision});assert send({'command':'inspect'})==changed
            apply('reopen_edit',{'command':'set_parameters','values':{'width':10}});final=verify(10)
            for cmd,ext in [('save','json'),('export_obj','obj'),('view','html')]:send({'command':cmd,'path':str(out/('document.'+ext))})
            reports[name]={'backend':caps['backend'],'adapter':caps['adapter'],'mesh':{k:final['mesh'][k] for k in ['vertices','edges','faces','triangles','components','boundary_edges','euler_characteristic','signed_volume']},'regeneration':True,'atomic_error':error,'native_reopen':True}
            print(name,reports[name]['mesh'],flush=True)
        finally:
            p.stdin.close();p.wait(timeout=60)
            (OUT/'report.json').write_text(json.dumps(reports,indent=2)+'\n')
