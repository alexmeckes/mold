#!/usr/bin/env python3
"""Fresh-output connected head acceptance using authored facial modeling tools."""
import argparse
import copy
import gzip
import hashlib
import importlib.util
import json
import math
from pathlib import Path
import struct
import sys
import zlib

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("surface_acceptance", ROOT / "artifacts/anatomy-modeling-tools/verify-surface.py")
surface = importlib.util.module_from_spec(spec)
spec.loader.exec_module(surface)
Session, save, output_ids = surface.Session, surface.save, surface.output_ids


def render_glb(path, output, camera):
    """Offline CPU raster proof of the exported GLB's actual triangle streams."""
    data=path.read_bytes()
    size=struct.unpack_from("<I",data,12)[0]
    gltf=json.loads(data[20:20+size])
    binary=data[28+size:]
    def accessor(index):
        a=gltf["accessors"][index];view=gltf["bufferViews"][a["bufferView"]]
        n={"SCALAR":1,"VEC2":2,"VEC3":3,"VEC4":4}[a["type"]]
        kind={5126:"f",5125:"I",5123:"H",5121:"B"}[a["componentType"]]
        width=struct.calcsize("<"+kind*n)
        start=view.get("byteOffset",0)+a.get("byteOffset",0)
        return [struct.unpack_from("<"+kind*n,binary,start+i*view.get("byteStride",width)) for i in range(a["count"])]
    width,height=640,720
    rgb=bytearray([24,28,36]*(width*height));depth=[math.inf]*(width*height)
    forward=surface.unit([-x for x in camera])
    right=surface.unit(surface.cross(forward,[0,0,1]));up=surface.cross(right,forward)
    light=surface.unit([-2,-5,6])
    scale=185
    for primitive in gltf["meshes"][0]["primitives"]:
        pos=accessor(primitive["attributes"]["POSITION"])
        colors=accessor(primitive["attributes"]["COLOR_0"])
        indices=[i[0] for i in accessor(primitive["indices"])] if "indices" in primitive else list(range(len(pos)))
        for j in range(0,len(indices),3):
            ids=indices[j:j+3];points=[pos[i] for i in ids]
            n=surface.cross(surface.sub(points[1],points[0]),surface.sub(points[2],points[0]))
            if surface.dot(n,camera)<=0:continue
            n=surface.unit(n)
            shade=.5+.5*max(0,surface.dot(n,light))
            rgba=[sum(colors[i][k] for i in ids)/3 for k in range(3)]
            color=[max(0,min(255,round(255*(c*shade)**(1/2.2)))) for c in rgba]
            p=[[width*.5+scale*surface.dot(q,right),height*.5-scale*surface.dot(q,up),surface.dot(q,forward)] for q in points]
            area=(p[1][0]-p[0][0])*(p[2][1]-p[0][1])-(p[1][1]-p[0][1])*(p[2][0]-p[0][0])
            if abs(area)<1e-12:continue
            for y in range(max(0,math.floor(min(q[1] for q in p))),min(height,math.ceil(max(q[1] for q in p)))):
                for x in range(max(0,math.floor(min(q[0] for q in p))),min(width,math.ceil(max(q[0] for q in p)))):
                    w=barycentric([x+.5,y+.5],p)
                    if min(w)<-1e-9:continue
                    z=sum(w[k]*p[k][2] for k in range(3));i=y*width+x
                    if z<depth[i]:depth[i]=z;rgb[3*i:3*i+3]=bytes(color)
    def chunk(kind,value):return struct.pack(">I",len(value))+kind+value+struct.pack(">I",zlib.crc32(kind+value)&0xffffffff)
    scan=b"".join(b"\0"+rgb[y*width*3:(y+1)*width*3] for y in range(height))
    output.write_bytes(b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">IIBBBBB",width,height,8,2,0,0,0))+chunk(b"IDAT",zlib.compress(scan))+chunk(b"IEND",b""))


def source_obj(path):
    """A closed oval cage, with one explicit six-edge temple opening."""
    xs = [-1., -1., 1., 1.]
    zs = [-1.5, -1.15, -.25, -.05, .2, 1.05, 1.5]
    widths = [.42, .75, 1.06, 1.1, 1.11, .94, .45]
    inset = [.3, .72, .72, .1, .1, .1, .1]
    vertices, faces = [], []
    def index(x, z, back=False):
        return (len(xs)*len(zs) if back else 0) + z*len(xs)+x
    for back in [False, True]:
        for j, z in enumerate(zs):
            for i, x in enumerate(xs):
                height = z
                # Convex curved boundary samples make the explicit three-cell
                # temple layout meaningful even with unequal opposite counts.
                if i == 2 and j == 5: height -= .07
                if i == 2 and j == 6: height += .07
                x = [-1., -inset[j], inset[j], 1.][i]
                vertices.append([x*widths[j], .65 if back else -.8, height])
    gap = []
    for back in [False, True]:
        for j in range(len(zs)-1):
            for i in range(len(xs)-1):
                q = [index(i,j,back),index(i+1,j,back),index(i+1,j+1,back),index(i,j+1,back)]
                if not back and j == 5 and i in [1,2]:
                    continue
                faces.append(list(reversed(q)) if back else q)
    gap = [index(1,5),index(2,5),index(3,5),index(3,6),index(2,6),index(1,6)]
    perimeter = [index(i,0) for i in range(len(xs)-1)]
    perimeter += [index(len(xs)-1,j) for j in range(len(zs)-1)]
    perimeter += [index(i,len(zs)-1) for i in range(len(xs)-1,0,-1)]
    perimeter += [index(0,j) for j in range(len(zs)-1,0,-1)]
    mid = []
    for i in perimeter:
        p = vertices[i]
        mid.append(len(vertices))
        vertices.append([p[0]*1.06, -.05, p[2]*1.06])
    n = len(xs)*len(zs)
    for j,a in enumerate(perimeter):
        k=(j+1)%len(perimeter)
        b=perimeter[k]
        # Oppose the front perimeter, then match the back perimeter.
        faces += [[b,a,mid[j],mid[k]], [mid[k],mid[j],a+n,b+n]]
    rows=["# Authored connected oval cage; generated local facial edits follow."]
    rows += ["v "+" ".join(map(str,p)) for p in vertices]
    rows += ["f "+" ".join(str(i+1) for i in q) for q in faces]
    path.write_text("\n".join(rows)+"\n")
    return [vertices[i] for i in gap]


def front_faces(mesh):
    return [int(f) for f,q in mesh["faces"].items() if all(abs(mesh["vertices"][str(v)][1]+.8)<1e-6 for v in q["vertices"])]


def barycentric(p, triangle):
    a,b,c = triangle
    det=(b[1]-c[1])*(a[0]-c[0])+(c[0]-b[0])*(a[1]-c[1])
    u=((b[1]-c[1])*(p[0]-c[0])+(c[0]-b[0])*(p[1]-c[1]))/det
    v=((c[1]-a[1])*(p[0]-c[0])+(a[0]-c[0])*(p[1]-c[1]))/det
    return [u,v,1-u-v]


def route(mesh, faces, a, b):
    pieces=[]
    for f in faces:
        q=mesh["faces"][str(f)]["vertices"]
        assert len(q)==3
        tri=[[mesh["vertices"][str(v)][k] for k in [0,2]] for v in q]
        aa,bb=barycentric(a,tri),barycentric(b,tri)
        lo,hi=0.,1.
        for x,y in zip(aa,bb):
            d=y-x
            if abs(d)<1e-14:
                if x < -1e-10: hi=-1
            elif d>0: lo=max(lo,-x/d)
            else: hi=min(hi,-x/d)
        if hi-lo>1e-9: pieces.append((lo,hi,f,aa,bb))
    pieces.sort()
    assert pieces and abs(pieces[0][0])<1e-7 and abs(pieces[-1][1]-1)<1e-7,(a,b,pieces)
    for left,right in zip(pieces,pieces[1:]): assert abs(left[1]-right[0])<1e-7
    return dict(route=[p[2] for p in pieces],start=pieces[0][3],end=pieces[-1][4])


def closed_manifold(mesh):
    incidence={}
    adjacency={int(v):set() for v in mesh["vertices"]}
    for f in mesh["faces"].values():
        q=f["vertices"]
        for a,b in zip(q,q[1:]+q[:1]):
            incidence.setdefault(tuple(sorted([a,b])),[]).append((a,b))
            adjacency[a].add(b);adjacency[b].add(a)
    assert all(len(v)==2 and v[0]==tuple(reversed(v[1])) for v in incidence.values())
    visited=set();queue=[next(iter(adjacency))]
    while queue:
        v=queue.pop()
        if v not in visited: visited.add(v);queue.extend(adjacency[v]-visited)
    assert len(visited)==len(adjacency)
    assert len(mesh["vertices"])-len(mesh["edges"])+len(mesh["faces"])==2
    return dict(connected=True,closed=True,euler=2,vertices=len(mesh["vertices"]),edges=len(mesh["edges"]),faces=len(mesh["faces"]))


def color(session, faces, rgba):
    if faces:
        session.operation(dict(kind="game",parameters=dict(kind="edit",faces=faces,edit=dict(kind="set_colors",rgba=rgba))),"color")


def make_band(s,name,box,width):
    mesh=s.mesh()
    x0,z0,x1,z1=box
    candidates=[]
    for f in front_faces(mesh):
        q=mesh["faces"][str(f)]
        ps=[mesh["vertices"][str(v)] for v in q["vertices"]]
        if max(p[0] for p in ps)>=x0-width-.08 and min(p[0] for p in ps)<=x1+width+.08 and max(p[2] for p in ps)>=z0-width-.08 and min(p[2] for p in ps)<=z1+width+.08:
            candidates.append(f)
    assert 1<=len(candidates)<=64,(name,len(candidates))
    points=[[x0,z0],[x1,z0],[x1,z1],[x0,z1]]
    spans=[route(mesh,candidates,a,b) for a,b in zip(points,points[1:]+points[:1])]
    curve=dict(spans=spans,closed=True,mark_seam=True)
    op=dict(kind="surface_offset_band",faces=candidates,params=dict(curve=curve,distances=[-width,width],miter_limit=4,mark_seam=True))
    before=copy.deepcopy(mesh)
    s.operation(op,name,replay=True)
    after=s.mesh()
    for v,p in before["vertices"].items(): assert after["vertices"][v]==p
    for loop,expected in [(0,[x0-width,z0-width,x1+width,z1+width]),(1,[x0+width,z0+width,x1-width,z1-width])]:
        ids=output_ids(s,f"{name}.edges.loop_{loop}")
        ps=[after["vertices"][str(v)] for e in ids for v in after["edges"][str(e)]["vertices"]]
        actual=[min(p[0] for p in ps),min(p[2] for p in ps),max(p[0] for p in ps),max(p[2] for p in ps)]
        assert max(abs(a-b) for a,b in zip(actual,expected))<3e-6,(name,actual,expected)
    color(s,output_ids(s,f"{name}.band"),[.45,.22,.15,1] if "eye" in name else [.55,.12,.14,1])
    # Only faces strictly inside the inner loop become the recessed cap.
    mesh=s.mesh()
    interior=[]
    for f in front_faces(mesh):
        ps=[mesh["vertices"][str(v)] for v in mesh["faces"][str(f)]["vertices"]]
        eps=2e-6
        if all(x0+width-eps<=p[0]<=x1-width+eps and z0+width-eps<=p[2]<=z1-width+eps for p in ps):
            interior.append(f)
    assert interior,(name,"empty interior")
    assert set(interior).isdisjoint(output_ids(s,f"{name}.band")),"cavity cap must not recess the retained band"
    depth=.24 if "eye" in name else .42
    s.operation(dict(kind="extrude_region",faces=interior,distance=-depth,attribute_policy="generated_charts"),name+"_recess")
    caps=output_ids(s,name+"_recess.cap")
    color(s,caps,[.08,.1,.12,1] if "eye" in name else [.12,.025,.035,1])
    return dict(source_triangles=len(candidates),physical_half_width=width,loop_bounds_independently_checked=True,depth=depth,cap_faces=len(caps))


def head(binary,directory,reference):
    s=Session(binary,directory,reference)
    try:
        points=source_obj(directory/"head-source.obj")
        s.call("import_obj",expected_revision=0,path=str(directory/"head-source.obj"))
        s.revision=s.call("inspect")["revision"]
        mesh=s.mesh()
        gap_ids=[next(int(v) for v,p in mesh["vertices"].items() if math.dist(p,q)<1e-6) for q in points]
        gap_edges=[int(e) for e,q in mesh["edges"].items() if set(q["vertices"]) in [set([a,b]) for a,b in zip(gap_ids,gap_ids[1:]+gap_ids[:1])]]
        assert len(gap_edges)==6
        center=[sum(p[k] for p in points)/6 for k in range(3)]
        params=dict(boundary_anchor=points[0],anchor_tolerance=.0001,projection_normal=[0,-1,0],interior_points=[center],topology=dict(kind="authored",quads=[[6,0,1,2],[6,2,3,4],[6,4,5,0]]),material=0)
        s.operation(dict(kind="irregular_quad_fill",edges=gap_edges,params=params),"temple",replay=True)
        assert len(output_ids(s,"temple.vertices.poles_3"))==1
        filled=s.mesh()
        for e,q in mesh["edges"].items(): assert filled["edges"][e]==q
        # Attribute all initial faces before cuts, making preservation observable.
        color(s,list(map(int,filled["faces"])),[.67,.43,.28,1])
        s.operation(dict(kind="triangulate_faces",faces=front_faces(s.mesh())),"front_triangles")
        reports={}
        for name,box in [("left_eye",[-.84,.35,-.25,.80]),("right_eye",[.23,.47,.83,.73]),("lips",[-.43,-.86,.43,-.54])]:
            reports[name]=make_band(s,name,box,.08)
        # The central front quad supplies a connected nose with explicit offset.
        mesh=s.mesh()
        nose=[f for f in front_faces(mesh) if -.2<surface.centroid(mesh,f)[0]<.2 and -.04<surface.centroid(mesh,f)[2]<.19]
        assert nose
        s.operation(dict(kind="extrude_region",faces=nose,distance=.24,attribute_policy="generated_charts"),"nose")
        final=s.snapshot("head")
        render_glb(directory/"head.glb",directory/"head-front.png",[0,-7,0])
        render_glb(directory/"head.glb",directory/"head-three-quarter.png",[3,-7,2])
        topology=closed_manifold(final)
        assert len(final["vertices"])<512,topology
        assert len(final["faces"])<4096,topology
        native=directory/"head.native.json"
        s.load(native)
        assert s.mesh()==final
        # A reopened native checkpoint supports a fresh named-output edit.
        caps=output_ids(s,"nose.cap")
        s.operation(dict(kind="set_material",faces=caps,material=2),"native_continuation",replay=True)
        s.snapshot("head-continued")
        return final,dict(source_obj_sha256=hashlib.sha256((directory/"head-source.obj").read_bytes()).hexdigest(),backend=s.caps["backend"],adapter=s.caps.get("adapter"),topology=topology,bands=reports,authored_three_valence_temple=True,boundary_fields_preserved=True,native_roundtrip=True,native_continuation=True,replay=True,coordinates=dict(front="-Y",up="+Z",horizontal="X"))
    finally:s.close()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary",type=Path,required=True)
    parser.add_argument("--out",type=Path,required=True)
    parser.add_argument("--reference-only",action="store_true")
    args=parser.parse_args()
    args.binary=args.binary.resolve();out=args.out.resolve()
    if out.exists():parser.error("--out must be fresh; retained evidence is never overwritten")
    out.mkdir(parents=True)
    digest=hashlib.sha256(args.binary.read_bytes()).hexdigest()
    report=dict(status="running",binary=str(args.binary),sha256=digest,driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),optimization="paused",helper_sha256={str(p.relative_to(ROOT)):hashlib.sha256(p.read_bytes()).hexdigest() for p in [ROOT/"artifacts/anatomy-modeling-tools/verify-surface.py",ROOT/"scripts/check.py"]},checks={})
    try:
        ref,rr=head(args.binary,out/"reference",True)
        report["checks"]["reference"]=rr
        if not args.reference_only:
            gpu,gr=head(args.binary,out/"gpu",False)
            assert gpu==ref
            assert (out/"reference/head.glb").read_bytes()==(out/"gpu/head.glb").read_bytes()
            report["checks"].update(gpu=gr,gpu_reference_mesh_exact=True,gpu_reference_glb_exact=True)
        assert hashlib.sha256(args.binary.read_bytes()).hexdigest()==digest
        for protocol in out.rglob("protocol.json"):
            protocol.with_suffix(".json.gz").write_bytes(gzip.compress(protocol.read_bytes(),mtime=0));protocol.unlink()
        report["status"]="pass"
    except BaseException as error:
        report.update(status="fail",error=str(error));raise
    finally:save(out/"report.json",report)


if __name__=="__main__":main()
