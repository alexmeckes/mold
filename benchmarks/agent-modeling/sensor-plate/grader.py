"""Check the physical OBJ in metres. Reuse the first pilot's OBJ/topology reader."""
import argparse
import importlib.util
import json
import sys
from pathlib import Path

import numpy as np

source = Path(__file__).resolve().parents[1] / "enclosure/grader.py"
spec = importlib.util.spec_from_file_location("enclosure_grader", source)
shared = importlib.util.module_from_spec(spec)
spec.loader.exec_module(shared)
Mesh, require = shared.Mesh, shared.require

TOL = 0.200001
OUTLINE = np.array([(-42, -24), (42, -24), (42, 14), (32, 24), (-42, 24)])
CENTRES = [(-28, -12), (-28, 12)]


def corners(loop):
    """Ignore vertices introduced by splitting a straight edge for triangulation."""
    a = loop - np.roll(loop, 1, axis=0)
    b = np.roll(loop, -1, axis=0) - loop
    cross = abs(a[:, 0] * b[:, 1] - a[:, 1] * b[:, 0])
    return loop[cross > 1e-5 * np.linalg.norm(a, axis=1) * np.linalg.norm(b, axis=1)]


def check_polygon(loop, target):
    p = corners(loop)
    require(len(p) == len(target), "wrong number of polygon corners")
    # Compare ordered boundaries up to rotation and reversal.
    error = min(np.max(abs(np.roll(q, i, axis=0) - target))
                for q in (p, p[::-1]) for i in range(len(p)))
    require(error <= TOL, "polygon corners differ")


def check_hole(loop, center):
    p = corners(loop)
    try:
        check_regular_ring(p, center)
    except ValueError as original:
        # Each coordinate in a six-decimal metre OBJ can differ by 0.0005 mm.
        # A rounded split point can therefore fall slightly off its facet.
        # Remove only intermediate points on a forward segment, then rerun
        # the same centre, diameter, facet-count and regularity checks.
        a = p - np.roll(p, 1, axis=0)
        b = np.roll(p, -1, axis=0) - p
        chord = np.linalg.norm(a + b, axis=1)
        offset = abs(a[:, 0]*b[:, 1] - a[:, 1]*b[:, 0])
        split = (np.sum(a*b, axis=1) > 0) & (offset <= 0.0015*chord)
        if not np.any(split):
            raise
        try:
            check_regular_ring(p[~split], center)
        except ValueError:
            raise original


def check_regular_ring(p, center):
    require(len(p) >= 16, "too few circular facets")
    # Regular polygons have their centroid at the circle centre at any rotation.
    c = p.mean(axis=0)
    require(np.all(abs(c - center) <= TOL), "wrong circular hole centre")
    require(np.all(abs(2 * np.linalg.norm(p - c, axis=1) - 6) <= TOL), "wrong diameter")
    angle = 2 * np.pi / len(p)
    expected = 3 * np.c_[np.cos(np.arange(len(p)) * angle), np.sin(np.arange(len(p)) * angle)]
    actual = (p - c)[:, 0] + 1j * (p - c)[:, 1]
    canonical = expected[:, 0] + 1j * expected[:, 1]
    def fit(q):
        rotation = np.angle(np.vdot(q, actual))
        return np.max(abs(actual - q * np.exp(1j * rotation)))
    require(min(fit(canonical), fit(canonical.conj())) <= TOL, "irregular hole facets")


def check(mesh, stage):
    volume = mesh.topology()
    require(len(mesh.f) <= 1200, "triangle budget exceeded")
    lo, hi = mesh.v.min(axis=0), mesh.v.max(axis=0)
    require(np.all(abs(lo - [-42,-24,0]) <= TOL) and
            np.all(abs(hi - [42,24,4]) <= TOL), "wrong bounds")
    require(abs(hi[2] - lo[2] - 4) <= TOL, "wrong thickness")
    cx, half = (4,5) if stage == "initial" else (10,7)
    window = np.array([[cx-9,2-half],[cx+9,2-half],[cx+9,2+half],[cx-9,2+half]])
    for z in (lo[2], hi[2]):
        loops = sorted(mesh.cap_loops(z), key=lambda p: np.prod(np.ptp(p, axis=0)))
        require(len(loops) == 4, "expected two mounting holes and one window")
        for ring, center in zip(sorted(loops[:2], key=lambda p: p[:,1].mean()), CENTRES):
            check_hole(ring, center)
        check_polygon(loops[2], window)
        require(np.all(abs(np.ptp(loops[2], axis=0) - [18,2*half]) <= TOL), "window dimensions")
        check_polygon(loops[3], OUTLINE)
    # Take intersections inside each void and across the surrounding stock.
    for xy in [*CENTRES, (cx,2), (cx+8,2+half-1), (cx-8,2-half+1), (40,21)]:
        require(len(mesh.section([*xy,0])) == 0, f"obstructed opening or chamfer at {xy}")
    for xy in [(-32,12),(-24,-12),(cx,3+half),(cx,1-half),(40,14),(0,-17)]:
        crossings = mesh.section([*xy,0])
        require(len(crossings) == 2 and np.all(abs(crossings - [0,4]) <= TOL),
                f"unexpected solid section at {xy}")
    return {"triangles": len(mesh.f), "volume_mm3": volume, "bounds_mm": [lo.tolist(), hi.tolist()]}


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("obj", type=Path)
    p.add_argument("stage", choices=["initial","revised"])
    a = p.parse_args()
    try:
        report = {"passed": True, **check(Mesh.read(a.obj), a.stage)}
    except (ValueError, OSError, IndexError) as error:
        report = {"passed": False, "error": str(error)}
    print(json.dumps(report))
    sys.exit(int(not report["passed"]))
