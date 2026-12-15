"""Measure an editable hatch bead against the represented boundary of its source face."""
import argparse
import copy
import json
import math
from pathlib import Path
import sys
import tempfile

root=Path.cwd()
sys.path[:0]=[str(root/"sdk/python"),str(root/"scripts")]
from mesh_kernel import Client, KernelError
from mesh_program import ProgramDocument
from review_attribute_quality import assert_polymesh_f32_exact


def unit(x,y):
    length=math.hypot(x,y)
    return x/length,y/length


def measure(client,width,radius):
    mesh=client.call({"command":"get_mesh"})["mesh"]
    doc=client.inspect()
    points=mesh["vertices"]
    def ids(name):
        return [str(e["id"]) for e in doc["outputs"][name]["entities"]]
    plate,=ids("hatch.faces")
    boundary=[points[str(v)] for v in mesh["faces"][plate]["vertices"]]
    assert len(boundary)==32 and len(points)==32*9
    boundary.sort(key=lambda p: math.atan2(p[1]/.8,p[0]/(width/2)) % (2*math.pi))
    perimeter_error=ring_error=radius_error=0.
    clearance=math.inf
    for i,p in enumerate(boundary):
        a=2*math.pi*i/32
        perimeter_error=max(perimeter_error,math.dist(p,(width/2*math.cos(a),.8*math.sin(a),0.)))
        prev=boundary[(i-1)%32]
        nxt=boundary[(i+1)%32]
        ax,ay=unit(p[0]-prev[0],p[1]-prev[1])
        bx,by=unit(nxt[0]-p[0],nxt[1]-p[1])
        tx,ty=unit(ax+bx,ay+by)
        center=(p[0],p[1],.08)
        actual=[points[v] for v in ids(f"bead.vertices.ring_{i}")]
        assert len(actual)==8
        for j in range(8):
            angle=math.tau*j/8
            lateral=radius*math.cos(angle)
            target=(p[0]-ty*lateral,p[1]+tx*lateral,.08+radius*math.sin(angle))
            nearest=min(range(len(actual)),key=lambda k:math.dist(actual[k],target))
            found=actual.pop(nearest)
            ring_error=max(ring_error,math.dist(found,target))
            radius_error=max(radius_error,abs(math.dist(found,center)-radius))
            clearance=min(clearance,found[2])
    assert perimeter_error<2e-7 and ring_error<3e-7 and radius_error<2e-7,(perimeter_error,ring_error,radius_error)
    assert abs(clearance-(.08-radius))<1e-7 and clearance>0.
    walls=ids("bead.outer_walls")
    assert len(walls)==512 and len(set(walls))==512
    assert doc["mesh"]["components"]==2 and doc["mesh"]["boundary_edges"]==32
    assert len(ids("bead.edges.guide"))==32
    for i in range(32):
        assert len(ids(f"bead.interval_{i}"))==16
    return mesh,dict(width=width,radius=radius,minimum_clearance=clearance,source_vertices=32,
                     bead_vertices=256,wall_faces=len(walls),max_boundary_error=perimeter_error,
                     max_ring_vertex_error=ring_error,max_radius_error=radius_error)


def run(args):
    program=json.loads(args.program.read_text())
    results={}
    reference_meshes={}
    with tempfile.TemporaryDirectory(dir=args.out.parent) as work:
        for reference in (True,False):
            with Client(args.candidate,reference=reference) as c:
                doc=ProgramDocument(c)
                receipt=doc.build(program)
                backend=receipt["receipt"]["backend"]
                for i,(width,radius) in enumerate(((2.4,.04),(2.7,.04),(2.7,.05))):
                    if i:
                        doc.set_parameter_values({"width":width,"bead_radius":radius})
                    mesh,row=measure(c,width,radius)
                    if reference:
                        reference_meshes[i]=mesh
                    else:
                        assert_polymesh_f32_exact(reference_meshes[i],mesh)
                    results[f"{backend}/{i}"]=row
                file=Path(work)/f"{reference}.json"
                doc.save(file)
                doc.load(file)
                assert_polymesh_f32_exact(mesh,c.call({"command":"get_mesh"})["mesh"])
                before=c.inspect()
                bad=copy.deepcopy(program)
                order=bad["steps"][-1]["action"]["operation"]["params"]["ordering"]
                order["next"]=order["seam"]
                try: c.apply([{"command":"replace_program","program":bad}])
                except KernelError: pass
                else: raise AssertionError("accepted seam as its own traversal neighbor")
                assert before==c.inspect()
                with Client(args.baseline,reference=True) as old:
                    try: ProgramDocument(old).load(file)
                    except KernelError as error: results[f"{backend}/old_reader"]=str(error)
                    else: raise AssertionError("legacy reader accepted edge guide sweep")
    args.out.write_text(json.dumps(results,indent=2)+'\n')


if __name__=="__main__":
    p=argparse.ArgumentParser()
    for name in ("candidate","baseline","program","out"):
        p.add_argument("--"+name,type=Path,required=True)
    run(p.parse_args())
