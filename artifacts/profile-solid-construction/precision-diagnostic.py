#!/usr/bin/env python3
"""Read a retained protocol and audit the unchanged combined-control f32 result."""
import gzip
import json
import struct
import sys
from fractions import Fraction as F
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from verify_profile_solid_construction import expected_points
from verify_planar_offset_modeling import loops

path = Path(sys.argv[1])
data = path.read_bytes()
if path.suffix == ".gz":
    data = gzip.decompress(data)
protocol = json.loads(data)
# The first failed attempt stops at the changed mesh before native continuation.
mesh = [e["response"]["result"]["mesh"] for e in protocol
        if e["request"]["command"] == "get_mesh"][-1]
targets = expected_points("hollow-controls", .625,
                          [(0, 0), (3, .25), (3, .625), (4, .625)])
quantized = [tuple(struct.unpack("f", struct.pack("f", c))[0] for c in p)
             for p in targets]
assert sorted(map(tuple, mesh["vertices"].values())) == sorted(quantized)
volume = F(0)
for face in mesh["faces"].values():
    for ring in loops(face):
        points = [[F(c) for c in mesh["vertices"][str(i)]] for i in ring]
        a = points[0]
        for b, c in zip(points[1:-1], points[2:]):
            volume += (a[0] * (b[1]*c[2]-b[2]*c[1]) +
                       a[1] * (b[2]*c[0]-b[0]*c[2]) +
                       a[2] * (b[0]*c[1]-b[1]*c[0])) / 6
error = abs(volume - F(171.6875))
print(json.dumps({
    "fixture": "unchanged enclosure-controls regenerated wall .625 height4 draft.25",
    "every_output_point_equals_nearest_f32_of_independent_f64_target": True,
    "exact_represented_mesh_volume_fraction": str(volume),
    "exact_represented_mesh_volume": float(volume),
    "authored_target_volume": 171.6875,
    "absolute_volume_error": float(error),
    "frozen_volume_tolerance": 2e-6,
    "volume_gate_passed": float(error) < 2e-6,
    "conclusion": "Nearest-f32 construction accounts for the fidelity failure; no changed targets or tolerance."
}, indent=2))
