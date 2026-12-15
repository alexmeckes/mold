"""Latch keeper physical triangle and aperture checks, in mm after metre import."""
from pathlib import Path
import argparse
import json
import importlib.util
import numpy as np

p = Path(__file__).resolve().parents[1]/"sensor-plate/grader.py"
s = importlib.util.spec_from_file_location("plate_grade",p)
plate = importlib.util.module_from_spec(s)
s.loader.exec_module(plate)

def check(obj, stage):
    mesh = plate.Mesh.read(obj)
    volume = mesh.topology()
    plate.require(len(mesh.f)<=650,"triangle budget")
    lo,hi = mesh.v.min(axis=0),mesh.v.max(axis=0)
    height,width = (5,11) if stage=="initial" else (6.5,15)
    plate.require(np.all(abs(lo-[-30,-12,0])<=plate.TOL) and
                  np.all(abs(hi-[30,12,height])<=plate.TOL) and
                  abs(hi[2]-lo[2]-height)<=plate.TOL,"incorrect size")
    window=np.array([[7-width/2,-7],[7+width/2,-7],[7+width/2,7],[7-width/2,7]])
    for z in (lo[2],hi[2]):
        loops=sorted(mesh.cap_loops(z),key=lambda q:np.prod(np.ptp(q,axis=0)))
        plate.require(len(loops)==4,"cap openings")
        for cy,q in zip((-6,6),sorted(loops[:2],key=lambda q:q[:,1].mean())):
            plate.check_hole(q,[-19,cy])
        plate.check_polygon(loops[2],window)
        plate.require(np.all(abs(np.ptp(loops[2],axis=0)-[width,14])<=plate.TOL),"window size")
        plate.check_polygon(loops[3],np.array([[-30,-12],[19,-12],[30,-5],[30,6],[21,12],[-30,12]]))
    for xy in [(-19,-6),(-19,6),(7,0),(29,-10)]:
        plate.require(len(mesh.section([*xy,0]))==0,"plugged aperture or bevel")
    for xy in [(-19,0),(-12,5),(7,10),(25,0)]:
        hits=mesh.section([*xy,0])
        plate.require(len(hits)==2 and np.all(abs(hits-[0,height])<=plate.TOL),"missing stock")
    return {"passed":True,"triangles":len(mesh.f),"volume_mm3":volume}

if __name__=="__main__":
    a=argparse.ArgumentParser(description=__doc__)
    a.add_argument("obj",type=Path);a.add_argument("stage",choices=("initial","revised"))
    args=a.parse_args();print(json.dumps(check(args.obj,args.stage)))
