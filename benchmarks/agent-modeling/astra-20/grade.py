"""Independent physical targets and common native-reopen checks for the Astra author trial."""
from pathlib import Path
import json
import sys
import math

import numpy as np
from PIL import Image, ImageDraw

from briefs import batch
ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "benchmarks/agent-modeling/confirmation-v7"))
from targets import Builder, planar_solid
# The existing module has the same filename. Load it by path to avoid a self-import.
from importlib.util import spec_from_file_location, module_from_spec

spec = spec_from_file_location("retained_grade", ROOT / "benchmarks/agent-modeling/confirmation-v7/grade.py")
physical = module_from_spec(spec)
spec.loader.exec_module(physical)


def target(d):
    kind = d["kind"]
    if kind == "outline":
        return physical.Mesh(*planar_solid([d["points"]], 0, d["height"]))
    b = Builder()
    if kind == "terrain":
        def station(i, j, top):
            return (d["x"][i], d["y"][j], d["heights"][j][i] if top else 0)
        w, h = len(d["x"]) - 1, len(d["y"]) - 1
        for i in range(w):
            for j in range(h):
                corners = [(i,j), (i+1,j), (i+1,j+1), (i,j+1)]
                b.polygon([station(*p, True) for p in corners])
                b.polygon([station(*p, False) for p in reversed(corners)])
                for a, c in zip(corners, corners[1:]+corners[:1]):
                    if (a[0] == c[0] and a[0] in (0,w)) or (a[1] == c[1] and a[1] in (0,h)):
                        b.polygon([station(*a,False), station(*c,False), station(*c,True), station(*a,True)])
        return physical.Mesh(*b.result())

    def ring(z, x, y, radius):
        return [(x + radius * math.cos(math.tau*i/d["sides"]),
                 y + radius * math.sin(math.tau*i/d["sides"]), z) for i in range(d["sides"])]

    if kind == "recess":
        rings = [[(x+sx*w/2,y+sy*h/2,z) for sx,sy in [(-1,-1),(1,-1),(1,1),(-1,1)]]
                 for z,w,h,x,y in d["rows"]]
    elif kind == "sleeve":
        rings = [ring(z,0,0,r) for z,r,_ in d["rows"]]
        rings += [ring(z,0,0,r) for z,_,r in reversed(d["rows"])]
        rings.append(rings[0])
    else:
        rings = [ring(*row) for row in d["rows"]]
    for low, high in zip(rings, rings[1:]):
        for i in range(len(low)):
            b.polygon([low[i-1], low[i], high[i], high[i-1]])
    if kind != "sleeve":
        b.polygon(rings[0][::-1])
        b.polygon(rings[-1])
    return physical.Mesh(*b.result())


def silhouette(mesh, bounds, direction):
    axis = np.array(direction, dtype=float)
    axis /= np.linalg.norm(axis)
    right = np.cross(axis, [0,0,1] if direction[2] != 1 else [0,1,0])
    right /= np.linalg.norm(right)
    projection = np.stack((right, np.cross(right, axis)), axis=1)
    lo, hi = bounds
    pixels = (mesh.v - (hi+lo)/2) @ projection * (240 / np.linalg.norm(hi-lo)) + 128
    im = Image.new("1", (256, 256))
    draw = ImageDraw.Draw(im)
    for face in mesh.f:
        draw.polygon([tuple(p) for p in pixels[face]], fill=1)
    return np.asarray(im)


def assess(mesh, ref):
    got = mesh.topology()
    expected = ref.topology()
    if got["triangles"] > 1200:
        raise ValueError("triangle budget")
    extent = (ref.v.min(0), ref.v.max(0))
    errors = [float(physical.distances(physical.surface_samples(a, seed), b).max())
              for a,b,seed in [(mesh,ref,5901),(ref,mesh,3911)]]
    bounds = max(abs(mesh.v.min(0)-extent[0]).max(), abs(mesh.v.max(0)-extent[1]).max())
    ious = {}
    for direction in [(0,-1,0), (1,0,0), (0,0,1), (4,-6,4)]:
        a,b = (silhouette(m, extent, direction) for m in (mesh,ref))
        ious[str(direction)] = float((a & b).sum() / (a | b).sum())
    volume_error = abs(got["volume_m3"] - expected["volume_m3"])
    ok = (got["euler"] == expected["euler"] and max(errors) <= 0.0001
          and bounds <= .0001 and volume_error <= expected["surface_area_m2"]*.0001
          and min(ious.values()) >= .98)
    return dict(passed=bool(ok), topology=got, surface_max_m=errors,
                bounds_error_m=float(bounds), volume_error_m3=volume_error, silhouette_iou=ious)


def controls():
    for group in range(1,5):
        start, end = batch(group), batch(group, True)
        for key in start:
            a,b = target(start[key]), target(end[key])
            for mesh in (a,b):
                assert assess(mesh, mesh)["passed"]
            assert not assess(a, b)["passed"], key
    print("40 positive controls and 20 stale-revision rejections passed")


if __name__ == "__main__":
    controls()
