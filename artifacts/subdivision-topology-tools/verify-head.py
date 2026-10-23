#!/usr/bin/env python3
"""Connected eye/lip cage acceptance, using fresh frozen-binary outputs.

Runs explicit reference and actual GPU recipes separately by default. Never
rewrites retained outputs or silently substitutes one executor for another.
Independent topology, signed volume, pre-cleanup symmetry, retained face UV0
and subdivision stencil checks supplement kernel intersection/precision checks.
UV1/color interpolation is covered by the focused model integration tests. The bounded face
rings are authored cage anatomy, not automatic retopology or an analytic head.
"""
import argparse
from collections import Counter, defaultdict
import hashlib
import importlib.util
import json
import math
from pathlib import Path
import sys

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("character_foundation", ROOT / "artifacts/character-foundations/driver.py")
driver = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(driver)
ALL = dict(kind="face_bounds", min=[-3]*3, max=[3]*3, mode="contained")


def op(operation_kind, **parameters):
    return dict(kind=operation_kind, parameters=parameters)


def apply(s, label, operation, selection=None):
    command = (dict(command="operation", operation=operation, output_prefix=label)
               if selection is None else
               dict(command="apply_to_selection", name=selection,
                    operation=operation, output_prefix=label))
    return s.apply(label, [command])


def named(s, name, count, kind="face"):
    result = s.call(dict(command="resolve", name=name))
    assert len(result["references"]) == count, result
    assert all(ref["entity"]["kind"] == kind for ref in result["references"]), result
    return name


def all_faces(s, name, count):
    return s.select(name, ALL, count)


def centroid(mesh, face):
    points = [mesh["vertices"][str(v)] for v in face["vertices"]]
    return [sum(p[k] for p in points)/len(points) for k in range(3)]


def feature(s, name):
    mesh = s.mesh()
    matches = []
    for fid, face in mesh["faces"].items():
        x, y, z = centroid(mesh, face)
        if y > .48 and ((name == "left_eye" and x < -.25 and z > .3)
                        or (name == "right_eye" and x > .25 and z > .3)
                        or (name == "lips" and y > .6 and abs(x) < .1 and z < -.3)):
            matches.append((fid, face))
    assert len(matches) == 1, (name, [(fid, centroid(mesh, face)) for fid, face in matches])
    fid, face = matches[0]
    points = [mesh["vertices"][str(v)] for v in face["vertices"]]
    lo = [min(p[k] for p in points)-1e-6 for k in range(3)]
    hi = [max(p[k] for p in points)+1e-6 for k in range(3)]
    # Immediate semantic query, independently checked before the edit. The
    # current mesh ID is used only to check this response, never as a target.
    s.select(name, dict(kind="face_bounds", min=lo, max=hi, mode="contained"), 1)
    resolved = s.call(dict(command="resolve", name=name))["references"]
    assert str(resolved[0]["entity"]["id"]) == fid
    return name


def closed(mesh, expected_faces, quad_only=True):
    assert len(mesh["faces"]) == expected_faces
    incidence = defaultdict(list)
    adjacency = defaultdict(set)
    used = set()
    volume = 0.
    for fid, face in mesh["faces"].items():
        vertices = face["vertices"]
        assert not face.get("hole_starts")
        assert len(set(vertices)) == len(vertices)
        if quad_only:
            assert len(vertices) == 4
        used.update(vertices)
        for a, b in zip(vertices, vertices[1:]+vertices[:1]):
            incidence[tuple(sorted((a, b)))].append((fid, a, b))
        xyz = [mesh["vertices"][str(v)] for v in vertices]
        indices = [[0,1,3],[1,2,3]] if face.get("quad_diagonal") == "one_three" else [[0,i,i+1] for i in range(1,len(vertices)-1)]
        for a, b, c in indices:
            a, b, c = xyz[a], xyz[b], xyz[c]
            cross = [b[1]*c[2]-b[2]*c[1],b[2]*c[0]-b[0]*c[2],b[0]*c[1]-b[1]*c[0]]
            volume += sum(a[k]*cross[k] for k in range(3))/6
    assert used == {int(v) for v in mesh["vertices"]}
    for owners in incidence.values():
        assert len(owners) == 2 and owners[0][1:] == owners[1][1:][::-1], owners
        a, b = owners[0][0], owners[1][0]
        adjacency[a].add(b)
        adjacency[b].add(a)
    pending = [next(iter(mesh["faces"]))]
    visited = set()
    while pending:
        current = pending.pop()
        if current not in visited:
            visited.add(current)
            pending.extend(adjacency[current])
    assert len(visited) == expected_faces
    assert len(mesh["vertices"])-len(incidence)+expected_faces == 2
    assert len(incidence) == len(mesh["edges"])
    assert volume > 0
    return dict(vertices=len(used), edges=len(incidence), faces=expected_faces,
                components=1, boundary_edges=0, euler_characteristic=2, signed_volume=volume)


def retain_outside(before, after, retired):
    for fid, face in before["faces"].items():
        if fid not in retired:
            assert after["faces"][fid] == face
    for vid, position in before["vertices"].items():
        assert after["vertices"][vid] == position
    for eid, edge in before["edges"].items():
        if eid in after["edges"]:
            assert after["edges"][eid] == edge


def mixed_repair(s):
    before = s.mesh()
    eye_name = feature(s, "left_eye")
    eye = s.call(dict(command="resolve", name=eye_name))["references"][0]["entity"]["id"]
    eye_face = before["faces"][str(eye)]
    # Select the adjacent central upper-front quad from current geometry.
    neighbors = [(fid, face) for fid, face in before["faces"].items()
                 if fid != str(eye) and len(set(face["vertices"]) & set(eye_face["vertices"])) == 2
                 and centroid(before, face)[1] > .5 and abs(centroid(before, face)[0]) < .1]
    assert len(neighbors) == 1
    other_id, other = neighbors[0]
    # The generated numeric IDs are immediately named and count checked. They
    # are not persisted construction dependencies and are never guessed.
    s.apply("repair_disk", [dict(command="set_selection", name="repair_disk",
             selection=dict(entities=[dict(kind="face", id=int(fid)) for fid in (str(eye),other_id)]))])
    named(s,"repair_disk",2)
    apply(s,"cut_eye",dict(kind="triangulate_faces"),eye_name)
    mixed = s.mesh()
    closed(mixed,55,quad_only=False)
    counts = Counter(len(face["vertices"]) for face in mixed["faces"].values())
    assert counts == {4:53,3:2}
    # Read the triangulation's named outputs at this revision, then add the
    # untouched neighboring face to one explicit count-checked selection.
    triangle_refs=s.call(dict(command="resolve",name="cut_eye.triangles"))["references"]
    assert len(triangle_refs)==2
    s.apply("mixed_disk",[dict(command="set_selection",name="repair_disk",selection=dict(entities=[ref["entity"] for ref in triangle_refs]+[dict(kind="face",id=int(other_id))]))])
    named(s,"repair_disk",3)
    selected = {str(r["entity"]["id"]) for r in s.call(dict(command="resolve",name="repair_disk"))["references"]}
    next_vertex = {}
    incidence = defaultdict(list)
    for fid in selected:
        vertices = mixed["faces"][fid]["vertices"]
        for a,b in zip(vertices,vertices[1:]+vertices[:1]):
            incidence[tuple(sorted((a,b)))].append((a,b))
    for owners in incidence.values():
        if len(owners)==1:
            a,b=owners[0]
            next_vertex[a]=b
    anchor = eye_face["vertices"][0]
    boundary = [anchor]
    while next_vertex[boundary[-1]] != anchor:
        boundary.append(next_vertex[boundary[-1]])
    assert len(boundary)==6
    indices = {v:i for i,v in enumerate(boundary)}
    quads = [[indices[v] for v in face["vertices"]] for face in (eye_face,other)]
    params = dict(boundary_anchor=mixed["vertices"][str(anchor)],anchor_tolerance=1e-5,
                  interior_points=[],topology=dict(kind="authored",quads=quads),max_distance=.001,reference=None)
    apply(s,"repaired",dict(kind="quad_patch_replace",params=params),"repair_disk")
    result = s.snapshot("mixed-patch-repaired")
    closed(result,54)
    retain_outside(mixed,result,selected)
    s.evidence["mixed_patch_repair"] = dict(source_histogram=dict(counts),boundary_vertices=6,output_quads=2,max_distance=.001)


def cavity(mesh, parent, params, cap):
    points=[mesh["vertices"][str(v)] for v in parent["vertices"]]
    f=params["rings"][-1]["fraction"]
    expected_offset=params["rings"][-1]["normal_offset"]
    depths=[]
    for vertex,(u,v) in zip(cap,[(f,f),(1-f,f),(1-f,1-f),(f,1-f)]):
        weights=[(1-u)*(1-v),u*(1-v),u*v,(1-u)*v]
        surface=[sum(weights[i]*points[i][k] for i in range(4)) for k in range(3)]
        du=[(1-v)*(points[1][k]-points[0][k])+v*(points[2][k]-points[3][k]) for k in range(3)]
        dv=[(1-u)*(points[3][k]-points[0][k])+u*(points[2][k]-points[1][k]) for k in range(3)]
        normal=[du[1]*dv[2]-du[2]*dv[1],du[2]*dv[0]-du[0]*dv[2],du[0]*dv[1]-du[1]*dv[0]]
        length=math.sqrt(sum(value*value for value in normal))
        actual=mesh["vertices"][str(vertex)]
        signed=sum((actual[k]-surface[k])*normal[k]/length for k in range(3))
        assert abs(signed-expected_offset)<3e-7
        assert signed<-.09
        depths.append(signed)
    return depths


def catmull_clark_retained_error(before, after):
    """Independent ordinary smooth stencil for a complete closed component."""
    assert all(edge["crease"]==0 for edge in before["edges"].values())
    neighbors=defaultdict(set)
    incident=defaultdict(list)
    for face in before["faces"].values():
        vertices=face["vertices"]
        center=[sum(before["vertices"][str(v)][k] for v in vertices)/len(vertices) for k in range(3)]
        for i,v in enumerate(vertices):
            incident[v].append(center)
            neighbors[v].update((vertices[i-1],vertices[(i+1)%len(vertices)]))
    error=0.
    for vid,point in before["vertices"].items():
        v=int(vid)
        adjacent=neighbors[v]
        n=len(adjacent)
        assert n>=3 and len(incident[v])==n
        face_average=[sum(center[k] for center in incident[v])/n for k in range(3)]
        edge_average=[sum((point[k]+before["vertices"][str(other)][k])/2 for other in adjacent)/n for k in range(3)]
        expected=[(face_average[k]+2*edge_average[k]+(n-3)*point[k])/n for k in range(3)]
        actual=after["vertices"][vid]
        error=max(error,max(abs(a-b) for a,b in zip(expected,actual)))
    assert error<=2e-6,error
    return error


def smooth_levels(s, face_count, prefix):
    snapshots={}
    for level in (1,2):
        target=all_faces(s,prefix+"_subdivide_target",face_count)
        before=s.mesh()
        apply(s,f"{prefix}_smooth_{level}",dict(kind="subdivide"),target)
        after=s.snapshot(f"{prefix}-smooth-level-{level}")
        face_count*=4
        s.evidence[f"{prefix}_smooth_level_{level}"]=closed(after,face_count)
        assert all(face["shading"]=="smooth" for face in after["faces"].values())
        s.evidence[f"{prefix}_smooth_level_{level}"]["maximum_retained_vertex_stencil_error"]=catmull_clark_retained_error(before,after)
        assert all(edge["crease"]==0 for edge in after["edges"].values())
        displacement=max(math.dist(position,after["vertices"][vid]) for vid,position in before["vertices"].items())
        assert displacement>1e-4
        s.evidence[f"{prefix}_smooth_level_{level}"]["maximum_retained_vertex_displacement"]=displacement
        snapshots[f"level{level}"]=after
        s.export(f"{prefix}-smooth-level-{level}")
    return snapshots


def deform_jaw_cheeks(s):
    before=s.mesh()
    ids=sorted(map(int,before["vertices"]))
    # Keep the fine eye/lip rings and skull/back exact. These are explicitly
    # pinned controls; a nonempty coarse region is left free for the solve.
    fine=set()
    for feature_name in ("left_eye","right_eye","lips"):
        for loop in (1,3):
            refs=s.call(dict(command="resolve",name=feature_name+f"_rings.vertices.loop_{loop}"))["references"]
            fine.update(r["entity"]["id"] for r in refs)
        if feature_name!="left_eye":
            refs=s.call(dict(command="resolve",name=feature_name+"_rings.vertices.loop_2"))["references"]
            fine.update(r["entity"]["id"] for r in refs)
    pins=[v for v in ids if v in fine or before["vertices"][str(v)][1]<-.05 or before["vertices"][str(v)][2]>.65]
    jaw=[v for v in ids if v not in pins and before["vertices"][str(v)][2]<-.9]
    left=[v for v in ids if v not in pins+jaw and before["vertices"][str(v)][0]<-.55 and -.5<before["vertices"][str(v)][2]<.3]
    right=[v for v in ids if v not in pins+jaw and before["vertices"][str(v)][0]>.55 and -.5<before["vertices"][str(v)][2]<.3]
    free=[v for v in ids if v not in pins+jaw+left+right]
    assert len(pins)>=3 and jaw and left and right and len(free)>=4,(len(pins),jaw,left,right,free)
    groups=[("deform_head",ids),("skull_and_features",pins),("jaw",jaw),("left_cheek",left),("right_cheek",right)]
    s.apply("deform_controls",[dict(command="set_selection",name=name,selection=dict(entities=[dict(kind="vertex",id=v) for v in group])) for name,group in groups])
    for name,group in groups:
        named(s,name,len(group),"vertex")
    handles=[dict(selection=name,center=[0,0,0],matrix=driver.IDENTITY,offset=offset) for name,offset in [("jaw",[0,.008,-.006]),("left_cheek",[-.004,.003,0]),("right_cheek",[.004,.003,0])]]
    params=dict(iterations=256,tolerance=.0001,volume_tolerance=.000001,components=["deform_head"])
    inspection=s.surface(dict(kind="inspect_volume_arap",selection="deform_head",pins="skull_and_features",handles=handles,params=params))
    assert s.mesh()==before
    report=inspection["result"]["report"]
    assert report["arap"]["converged"]
    apply(s,"jaw_cheek_deform",dict(kind="volume_arap",pins="skull_and_features",handles=handles,params=params),"deform_head")
    after=s.snapshot("jaw-cheek-deformed")
    old=closed(before,86)
    new=closed(after,86)
    assert abs(new["signed_volume"]-old["signed_volume"])/old["signed_volume"]<=1e-6
    assert before["faces"]==after["faces"] and before["edges"]==after["edges"]
    for v in pins:
        assert before["vertices"][str(v)]==after["vertices"][str(v)]
    for handle,group in zip(handles,[jaw,left,right]):
        for v in group:
            expected=[a+b for a,b in zip(before["vertices"][str(v)],handle["offset"])]
            assert math.dist(expected,after["vertices"][str(v)])<2e-7
    s.evidence["jaw_cheek_deformation"]=dict(pins=len(pins),jaw=len(jaw),left_cheek=len(left),right_cheek=len(right),free=len(free),volume_before=old["signed_volume"],volume_after=new["signed_volume"],report=report)
    s.export("jaw-cheek-deformed")
    return after


def run(binary, output, reference):
    s = driver.Session(binary,output,reference)
    try:
        for operation in ("quad_patch_replace","quad_inset_band","quad_strip_remove","subdivide"):
            s.call(dict(command="describe_operation",operation=operation))
        apply(s,"box",op("primitive",kind="box",size=[2.,2.,2.]))
        all_faces(s,"cube",6)
        apply(s,"grid",dict(kind="subdivide_faces",segments=3),"cube")
        all_faces(s,"grid_faces",54)
        apply(s,"diagonals",dict(kind="set_quad_diagonal",diagonal="zero_two"),"grid_faces")
        s.select("all_vertices",dict(kind="vertex_bounds",min=[-2]*3,max=[2]*3),56)
        apply(s,"rounded_head",dict(kind="spherize",center=[0,0,0],radii=[1.,.85,1.3],strength=1.),"all_vertices")
        all_faces(s,"smooth_faces",54)
        apply(s,"shading",dict(kind="set_face_shading",shading="smooth"),"smooth_faces")
        base = s.snapshot("rounded-head")
        closed(base,54)
        assert all(edge["crease"]==0 for edge in base["edges"].values())
        mixed_repair(s)
        for index,name in enumerate(("left_eye","right_eye","lips")):
            target=feature(s,name)
            before=s.mesh()
            selected={str(r["entity"]["id"]) for r in s.call(dict(command="resolve",name=target))["references"]}
            params=dict(rings=[dict(fraction=.08,normal_offset=.01),dict(fraction=.18,normal_offset=-.04),dict(fraction=.28,normal_offset=-.10)])
            apply(s,name+"_rings",dict(kind="quad_inset_band",params=params),target)
            after=s.snapshot(name+"-rings")
            closed(after,54+12*(index+1))
            retain_outside(before,after,selected)
            cap_ref=s.call(dict(command="resolve",name=name+"_rings.cap"))["references"]
            assert len(cap_ref)==1
            cap=after["faces"][str(cap_ref[0]["entity"]["id"])]["vertices"]
            source_face=before["faces"][next(iter(selected))]
            s.evidence[name+"_signed_cavity_depths"]=cavity(after,source_face,params,cap)
            named(s,name+"_rings.cap",1)
            named(s,name+"_rings.band",12)
            named(s,name+"_rings.edges.loop_2",4,"edge")
            if index==0:
                s.export("eye-first-cage")
                s.evidence["eye_first"] = closed(after,66)
                smooth_levels(s,66,"eye-first")
                s.call(dict(command="load",expected_revision=s.rev,path=str(output/"eye-first-cage.native.json")))
                assert s.mesh()==after
        s.export("eye-lip-cage")
        s.evidence["eyes_lips_closed_cage"] = closed(s.mesh(),90)
        s.evidence["eyes_lips_symmetry_before_one_sided_cleanup"]=driver.verify_symmetry(s.mesh())
        named(s,"left_eye_rings.edges.loop_2",4,"edge")
        before=s.mesh()
        # The middle eye support row is deliberately nonplanar. A kernel-certified
        # exact PL correspondence bound gates its actual replacement.
        apply(s,"removed_support",dict(kind="quad_strip_remove",params=dict(max_surface_error=.08)),"left_eye_rings.edges.loop_2")
        cage=s.snapshot("cleaned-head-cage")
        s.evidence["curved_strip_removal"] = closed(cage,86)
        assert len(cage["vertices"])==len(before["vertices"])-4
        s.export("cleaned-head-cage")
        s.call(dict(command="load",expected_revision=s.rev,path=str(output/"cleaned-head-cage.native.json")))
        assert s.mesh()==cage
        s.evidence["native_reload_exact"]=True
        deformed=deform_jaw_cheeks(s)
        snapshots={"cage":cage,"deformed":deformed}
        snapshots.update(smooth_levels(s,86,"head"))
        return snapshots
    finally:
        s.finish()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary",type=Path,default=ROOT/"target/release/mesh-cli")
    parser.add_argument("--out",type=Path,required=True)
    parser.add_argument("--mode",choices=("both","reference","gpu"),default="both")
    args=parser.parse_args()
    output=args.out.resolve()
    output.mkdir(parents=True,exist_ok=False)
    binary=args.binary.resolve()
    binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest()
    results={}
    for mode in (("reference","gpu") if args.mode=="both" else (args.mode,)):
        results[mode]=run(binary,output/mode,mode=="reference")
    comparison=None
    if args.mode=="both":
        assert results["reference"]==results["gpu"],"actual GPU meshes differ from explicit reference"
        reference_meshes={path.name:path for path in (output/"reference").glob("*-mesh.json")}
        gpu_meshes={path.name:path for path in (output/"gpu").glob("*-mesh.json")}
        assert reference_meshes.keys()==gpu_meshes.keys(),"snapshot sets differ"
        for name,path in reference_meshes.items():
            assert json.loads(path.read_text())==json.loads(gpu_meshes[name].read_text()),name
        reference_glbs={path.name:path for path in (output/"reference").glob("*.glb")}
        gpu_glbs={path.name:path for path in (output/"gpu").glob("*.glb")}
        assert reference_glbs.keys()==gpu_glbs.keys(),"GLB sets differ"
        for name,path in reference_glbs.items():
            assert path.read_bytes()==gpu_glbs[name].read_bytes(),name
        comparison=dict(meshes="exact_mesh_equality",mesh_count=len(reference_meshes),glbs="exact_byte_equality",glb_count=len(reference_glbs))
    assert hashlib.sha256(binary.read_bytes()).hexdigest()==binary_sha256,"binary changed during acceptance"
    helpers=[Path(driver.__file__),ROOT/"scripts/check.py"]
    summary=dict(status="pass",command=[sys.executable,*sys.argv],
                 driver_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                 helper_sha256={str(path.relative_to(ROOT)):hashlib.sha256(path.read_bytes()).hexdigest() for path in helpers},
                 binary=str(binary),binary_sha256=binary_sha256,binary_unchanged=True,
                 mode=args.mode,comparison=comparison,checks={mode:json.loads((output/mode/"evidence.json").read_text()) for mode in results})
    driver.save(output/"summary.json",summary)
    print(json.dumps(dict(summary=str(output/"summary.json"),binary_sha256=summary["binary_sha256"],mode=args.mode,comparison=comparison,backends={mode:entry["backend"] for mode,entry in summary["checks"].items()}),indent=2))


if __name__=="__main__":
    main()
