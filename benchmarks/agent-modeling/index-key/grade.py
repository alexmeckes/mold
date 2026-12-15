"""Check a triangulated, metre-coordinate index key independently of the engine."""
import argparse
import importlib.util
import json
from pathlib import Path

import numpy as np

source = Path(__file__).resolve().parents[1] / "sensor-plate/grader.py"
spec = importlib.util.spec_from_file_location("plate_grader", source)
plate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(plate)

OUTER = [(-24,-10),(17,-10),(25,-2),(25,8),(21,12),(-24,12)]
TRI = [(-16,-5),(-6,-5),(-11,5)]
HEX = [(5,0),(8,-5),(14,-5),(17,0),(14,5),(8,5)]


def check(obj, thickness=6):
    mesh = plate.Mesh.read(obj)
    volume = mesh.topology()
    plate.require(len(mesh.f) <= 500, "triangle cap exceeded")
    lo, hi = mesh.v.min(axis=0), mesh.v.max(axis=0)
    plate.require(np.all(abs(lo - [-24,-10,0]) <= plate.TOL) and
                  np.all(abs(hi - [25,12,thickness]) <= plate.TOL), "incorrect bounds")
    plate.require(abs(hi[2]-lo[2]-thickness) <= plate.TOL, "incorrect thickness")
    for z in (lo[2], hi[2]):
        loops = sorted(mesh.cap_loops(z), key=lambda p: np.prod(np.ptp(p,axis=0)))
        plate.require(len(loops) == 3, "wrong cap loop count")
        for loop, polygon in zip(loops, (TRI,HEX,OUTER)):
            plate.check_polygon(loop, np.asarray(polygon))
    for xy in [(-11,0),(-14,-4),(11,0),(14,3),(23,-9)]:
        plate.require(len(mesh.section([*xy,0])) == 0, "opening or outer bevel obstructed")
    for xy in [(-20,4),(0,0),(20,4),(7,8)]:
        hits = mesh.section([*xy,0])
        plate.require(len(hits)==2 and np.all(abs(hits-[0,thickness])<=plate.TOL),
                      "missing stock")
    return {"triangles":len(mesh.f),"volume_mm3":volume}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("obj", type=Path)
    parser.add_argument("--thickness", type=float, default=6)
    args = parser.parse_args()
    print(json.dumps(check(args.obj,args.thickness)))
