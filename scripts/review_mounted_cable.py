"""Check two reused ferrules snapped to the moving end faces of a hanging cable."""
import math
from pathlib import Path
import tempfile

from review_hanging_cable import BINARY, ROOT, Client, Program, anchors, fixture, INTERVALS, output_target
from review_attribute_quality import digest, write_json
from verify_environment_cottage import write_view
from verify_local_parts import composed_snapshot

IDENTITY = {"translation":[0,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]}


def definition():
    wire = fixture().program()
    sleeve = Program()
    sleeve.add("section", "define_profile", outer={"kind":"circle","center":[0,0],"radius":0.048,"segments":24},
               holes=[{"name":"jacket_bore","shape":{"kind":"circle","center":[0,0],"radius":0.034,"segments":24}}])
    sleeve.add("axis", "define_path", points=[[0,0,-0.027],[0,0,0.055]])
    sleeve.add("ferrule", "sweep_path_resources", path="axis", profile="section", up=[0,1,0], capped=True, material=2)
    parts = [{"name":"harness","program":wire,"sockets":{}},
             {"name":"ferrule","program":sleeve.program(),"sockets":{"seat":IDENTITY}}]
    sockets, instances = [], [{"name":"cable","part":"harness","placement":{"kind":"frame","frame":IDENTITY}}]
    for name, role, x in (("left","start_cap",0),("right","end_cap",2)):
        sockets.append({"part":"harness","name":name,"target":output_target("cable",role,"face",count=1),
                        "sample":[x,0,2],"projection":{"kind":"directional","direction":[0,0,-1]},
                        "max_distance":3,"normal_policy":"logical_face","ambiguity":"canonical",
                        "forward":[0,1,0],"roll":{"kind":"literal","value":0},
                        "normal_offset":{"kind":"literal","value":0},"tolerance":1e-6})
        instances.append({"name":name,"part":"ferrule",
                          "placement":{"kind":"snap","target_instance":"cable","target_socket":name,
                                       "source_socket":"seat"}})
    parameters = {k:v for k,v in wire["parameters"].items() if k!="deficit"}
    bindings = [{"kind":"part_parameter","part":"harness","parameter":k,
                 "value":{"kind":"reference","name":k}} for k in parameters]
    return [{"command":"define_part",**p} for p in parts]+[
        {"command":"set_instances","instances":instances},{"command":"set_surface_sockets","sockets":sockets},
        {"command":"set_parametric","definition":{"parameters":parameters,"derived":{},"bindings":bindings}}]


def inspect(client, u0, *, measure_clearance):
    state = client.call({"command":"asset_inspect"})
    assembly = client.call({"command":"asset_assemble"})["assembly"]
    revision = state["revision"]
    gaps = None
    if measure_clearance:
        clearance = client.call({"command":"asset_inspect_clearance","expected_revision":revision,
                   "params":{"pairs":[{"first":"cable","second":name,"minimum_clearance":0.005}
                                      for name in ("left","right")]}})["report"]
        assert clearance["all_clear"], clearance
        gaps = [p["minimum_surface_distance"] for p in clearance["pairs"]]
        assert all(0.005 < v < 0.011 for v in gaps), gaps
    height = anchors(u0)[0]
    frames = {i["name"]:i["frame"] for i in assembly["instances"]}
    errors = {}
    for x, z, name, sign in ((0,0,"left",-1),(2,height,"right",1)):
        dx = sign*2/INTERVALS
        slope = (math.cosh(u0+x)-math.cosh(u0+x-dx))/dx
        t = math.hypot(1,slope)
        expected = [sign/t,0,sign*slope/t]
        frame = frames[name]
        d = math.dist(frame["translation"], [x,0,z])
        n = math.dist([row[2] for row in frame["rotation"]],expected)
        assert d < 2e-6 and n < 3e-6, (name,d,n,frame)
        errors[name] = {"seat_position_error":d,"seat_normal_error":n}
    return assembly, {"clearance": gaps, "frames": errors,
                      "socket_transforms": {name: frames[name] for name in ("left", "right")}}


def review(reference,folder,out):
    with Client(BINARY,reference=reference) as c:
        backend = c.call({"command":"capabilities"})["backend"]
        c.call({"command":"asset_begin","expected_revision":0})
        c.call({"command":"asset_apply","expected_revision":0,"request_id":"build","commands":definition()})
        _, base = inspect(c,-1,measure_clearance=reference)
        h,l = anchors(-0.5)
        c.call({"command":"asset_apply","expected_revision":1,"request_id":"lift","commands":[
            {"command":"set_asset_parameters","values":{"mount_height":h,"cable_length":l}}]})
        assembly,lifted = inspect(c,-0.5,measure_clearance=reference)
        if not reference:
            parts = {k:c.call({"command":"asset_get_mesh","part":k}) for k in ("harness","ferrule")}
            snapshot = composed_snapshot(parts,assembly,backend,2)
            viewer=out/"mounted-cable.html"
            write_view(viewer,snapshot,{"1":{"base_color":[0.09,0.22,0.30],"roughness":0.5},
                                        "2":{"base_color":[0.62,0.39,0.16],"metallic":0.8,"roughness":0.32}})
            viewer.write_text(viewer.read_text().replace("Cottage environment","Mounted cable harness"))
        native=folder/"harness.native.json"
        c.call({"command":"asset_save","path":str(native)})
        c.call({"command":"asset_load","expected_revision":2,"path":str(native)})
        _, reopened = inspect(c, -0.5, measure_clearance=False)
        assert reopened["socket_transforms"] == lifted["socket_transforms"]
        return {"executor":backend,"level":base,"lifted":lifted,"reopen_matches":True}


def main():
    out=Path(tempfile.mkdtemp(prefix="mounted-game-cable-",dir=ROOT/"artifacts/local"))
    print(out, flush=True)
    with tempfile.TemporaryDirectory(dir=out) as work:
        a,b=(review(ref,Path(work),out) for ref in (True,False))
    assert all(a[k]["socket_transforms"] == b[k]["socket_transforms"] for k in ("level", "lifted"))
    write_json(out/"summary.json", {"driver":"scripts/review_mounted_cable.py","cli_sha256":digest(BINARY),
               "reference":a,"wgpu":b,"matching_socket_frames":True, "clearance_executor":"cpu_diagnostic"})


if __name__ == "__main__":
    main()
