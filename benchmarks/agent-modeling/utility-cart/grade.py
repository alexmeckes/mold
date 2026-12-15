"""Check the seven closed solids of the service trolley GLB in metre coordinates."""
import argparse
import importlib.util
import json
from pathlib import Path
import numpy as np

shared_path = Path(__file__).resolve().parents[1]/"modular-wall/grade.py"
spec = importlib.util.spec_from_file_location("wall_grade", shared_path)
wall = importlib.util.module_from_spec(spec)
spec.loader.exec_module(wall)


def check(path, stage):
    half, top = (.5,.85) if stage == "initial" else (.62,.97)
    targets = [[[-half,-.30,.12],[half,.30,.16]],
               [[-half,-.30,top-.04],[half,.30,top]],
               [[-half,.27,top],[half,.30,top+.09]]]
    for x in (-half+.05, half-.05):
        for y in (-.25, .25):
            targets.append([[x-.02,y-.02,.16],[x+.02,y+.02,top-.04]])
    pieces = wall.GLB(path).pieces()
    wall.require(len(pieces)==7, "wrong drawn piece count")
    triangles = sum(len(f) for _,_,f in pieces)
    wall.require(triangles <= 250, "over triangle budget")
    for _, vertices, faces in pieces:
        bounds, _ = wall.solid(vertices, faces)
        matches = [i for i,t in enumerate(targets)
                   if np.all(abs(bounds-t)<=wall.TOL) and
                   np.all(abs(np.diff(bounds,axis=0)-np.diff(t,axis=0))<=wall.TOL)]
        wall.require(len(matches)==1, "unexpected bounds or thickness")
        targets.pop(matches[0])
    return {"passed":True,"drawn_pieces":len(pieces),"triangles":triangles}

if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("glb", type=Path)
    p.add_argument("stage", choices=["initial","revised"])
    a = p.parse_args()
    print(json.dumps(check(a.glb, a.stage)))
