"""Independent cyclic profile oracle using a rectangular cuff with unequal source edge lengths."""
import argparse
import copy
import json
import math
import sys
import tempfile
from pathlib import Path
sys.path[:0] = [str(Path.cwd()/"sdk/python"),str(Path.cwd()/"scripts")]
from mesh_kernel import Client, KernelError
from mesh_program import ProgramDocument
from review_attribute_quality import assert_polymesh_f32_exact


def fixture():
    program=json.loads(Path("docs/examples/cyclic-quad-row/program.json").read_text())
    surf=program["steps"][0]["action"]["params"]
    edit=program["steps"][1]["action"]
    controls=edit["operation"]["params"]
    query=edit["target"]["source"]["query"]
    for p in [*surf["positions"],query["min"],query["max"],controls["cyclic"]["seam_anchor"],
              controls["cyclic"]["direction_anchor"],*controls["pin_anchors"],
              *(v for rail in controls["rails"] for v in rail.values())]:
        p[0]*=2
    return program


def check_geometry(mesh,source,advance):
    ring=source[8:16]
    lengths=[math.dist(a,b) for a,b in zip(ring,ring[1:]+ring[:1])]
    assert set(lengths)=={1.,2.}
    total=sum(lengths)
    station=[sum(lengths[:i]) for i in range(8)]
    pin=station[7]
    controls=[advance,.1,.08,.04,advance]
    points=list(mesh["vertices"].values())
    assert len(points)==24 and len(mesh["faces"])==16
    errors=[]
    advances=[]
    for i,p in enumerate(ring):
        axis=next(k for k in range(4) if station[i]<(k+1)*total/4)
        u=4*station[i]/total-axis
        profile=(1-u)*controls[axis]+u*controls[axis+1]
        delta=abs(station[i]-pin)
        taper=min(1.,min(delta,total-delta)/2)
        height=profile*taper
        zs=sorted(z for x,y,z in points if [x,y]==p[:2])
        assert len(zs)==3 and zs[0]==-1 and zs[2]==source[16+i][2]
        errors.append(abs(zs[1]-height))
        advances.append(zs[1])
    assert max(errors)<1e-8,errors
    assert advances[0]>0 and advances[7]==0.0
    return {"circumference":total,"max_error":max(errors),"actual_z":advances,"stations":station}


def main(args):
    program=fixture()
    base=program["steps"][0]["action"]["params"]["positions"]
    results={}
    cpu={}
    with tempfile.TemporaryDirectory(dir=args.out.parent) as work:
        for reference in (True,False):
            with Client(args.candidate,reference=reference) as c:
                doc=ProgramDocument(c)
                receipt=doc.build(program)
                backend=receipt["receipt"]["backend"]
                for advance in (.06,.08):
                    if advance==.08:
                        doc.set_parameters(advance=advance)
                    mesh=c.call({"command":"get_mesh"})["mesh"]
                    if reference:
                        cpu[advance]=mesh
                    else:
                        assert_polymesh_f32_exact(cpu[advance],mesh)
                    results[f"{backend}-{advance}"]=check_geometry(mesh,base,advance)
                native=Path(work)/f"{reference}.mesh.json"
                doc.save(native)
                doc.load(native)
                assert_polymesh_f32_exact(mesh,c.call({"command":"get_mesh"})["mesh"])
                before=c.inspect()
                bad=copy.deepcopy(program)
                bad["steps"][1]["action"]["operation"]["params"]["cyclic"]["direction_anchor"]=[0,0,100]
                try:
                    c.apply([{"command":"replace_program","program":bad}])
                except KernelError: pass
                else: raise AssertionError("accepted invalid ordering")
                assert c.inspect()==before
    args.out.write_text(json.dumps(results,indent=2)+"\n")

if __name__=="__main__":
    p=argparse.ArgumentParser()
    for arg in ("candidate","out"):
        p.add_argument("--"+arg,type=Path,required=True)
    main(p.parse_args())
