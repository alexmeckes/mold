"""Independent GLB geometry grader. Coordinates: metres, glTF Y-up.

Only active-scene drawn mesh node instances count as addressable pieces. Names,
extras, native reports, unreferenced meshes and accessor min/max are not evidence.
Native editability and fresh-process reopening require separate process evidence.
"""
import argparse
import json
from pathlib import Path
import struct
import sys

import numpy as np

TOL = 0.00200001
EPS = 1e-6  # Numerical plane/weld tolerance, separate from dimensional acceptance.


def require(ok, message):
    if not ok:
        raise ValueError(message)


def targets(stage):
    half = 0.8 if stage == "initial" else 1.0
    boxes = [([-3,-.1,0],[-half,.1,2.2]),
             ([half,-.1,0],[3,.1,2.2]), ([-3,-.1,2.2],[3,.1,3])]
    width = (3-half-.2)/3
    for start in (-3, half):
        for i in range(3):
            x = start+.05+i*(width+.05)
            boxes.append(([x,-.14,.1],[x+width,-.1,2.1]))
    return np.asarray(boxes, dtype=float)


class GLB:
    def __init__(self, path):
        raw = Path(path).read_bytes()
        require(len(raw) >= 20, "truncated GLB")
        magic, version, length = struct.unpack_from("<4sII", raw)
        require(magic == b"glTF" and version == 2 and length == len(raw), "invalid GLB header")
        chunks, offset = [], 12
        while offset < length:
            require(offset+8 <= length, "truncated chunk header")
            size, kind = struct.unpack_from("<II", raw, offset)
            offset += 8
            require(size % 4 == 0 and offset+size <= length, "invalid chunk size")
            chunks.append((kind,raw[offset:offset+size]))
            offset += size
        require(chunks and chunks[0][0] == 0x4e4f534a, "missing GLB JSON")
        self.doc = json.loads(chunks[0][1])
        bins = [data for kind,data in chunks[1:] if kind == 0x004e4942]
        require(len(bins) == 1, "expected one embedded BIN chunk")
        self.data = bins[0]
        buffers = self.doc.get("buffers", [])
        require(len(buffers) == 1 and "uri" not in buffers[0], "GLB must embed its buffer")
        require(buffers[0]["byteLength"] <= len(self.data), "truncated buffer")
        require(all("uri" not in im for im in self.doc.get("images", [])), "external image URI")
        require(not self.doc.get("animations"), "animated geometry is outside the static brief")
        require(not self.doc.get("extensionsRequired"), "required extensions unsupported by grader")

    def accessor(self, index):
        a = self.doc["accessors"][index]
        require("sparse" not in a and "bufferView" in a, "sparse or absent accessor storage")
        require(not a.get("normalized", False), "normalized geometry accessor")
        types = {5120:"i1",5121:"u1",5122:"<i2",5123:"<u2",5125:"<u4",5126:"<f4"}
        widths = {"SCALAR":1,"VEC2":2,"VEC3":3,"VEC4":4}
        dt, width = np.dtype(types[a["componentType"]]), widths[a["type"]]
        view = self.doc["bufferViews"][a["bufferView"]]
        require(view.get("buffer", 0) == 0, "nonembedded buffer")
        begin = view.get("byteOffset", 0)
        offset = a.get("byteOffset", 0)
        stride = view.get("byteStride", dt.itemsize*width)
        count = a["count"]
        require(count > 0 and stride >= dt.itemsize*width, "invalid accessor stride/count")
        end = offset+(count-1)*stride+dt.itemsize*width
        require(end <= view["byteLength"] and begin+end <= len(self.data), "accessor exceeds buffer view")
        return np.ndarray((count,width), dtype=dt, buffer=self.data,
                          offset=begin+offset, strides=(stride,dt.itemsize)).copy()

    @staticmethod
    def matrix(node):
        if "matrix" in node:
            require(not any(k in node for k in ("translation","rotation","scale")), "matrix mixed with TRS")
            m = np.asarray(node["matrix"],float).reshape((4,4),order="F")
        else:
            x,y,z,w = node.get("rotation", [0,0,0,1])
            require(abs(x*x+y*y+z*z+w*w-1) < 1e-5, "invalid quaternion")
            r = np.array([[1-2*(y*y+z*z),2*(x*y-z*w),2*(x*z+y*w)],
                          [2*(x*y+z*w),1-2*(x*x+z*z),2*(y*z-x*w)],
                          [2*(x*z-y*w),2*(y*z+x*w),1-2*(x*x+y*y)]])
            m = np.eye(4)
            m[:3,:3] = r @ np.diag(node.get("scale", [1,1,1]))
            m[:3,3] = node.get("translation", [0,0,0])
        require(np.isfinite(m).all() and np.allclose(m[3],[0,0,0,1]), "invalid affine transform")
        require(abs(np.linalg.det(m[:3,:3])) > 1e-15, "singular transform")
        return m

    def pieces(self):
        doc = self.doc
        require(doc.get("scenes"), "no drawable scene")
        nodes, seen, pieces = doc.get("nodes",[]), set(), []
        def visit(index, parent):
            require(index not in seen, "cycle or repeated scene node")
            seen.add(index)
            node = nodes[index]
            require("skin" not in node and not node.get("weights"), "deformed node")
            require("EXT_mesh_gpu_instancing" not in node.get("extensions",{}), "instanced extension unsupported")
            world = parent @ self.matrix(node)
            if "mesh" in node:
                vertices, faces = [], []
                for prim in doc["meshes"][node["mesh"]]["primitives"]:
                    require(not prim.get("targets"), "morph targets unsupported")
                    require(prim.get("mode",4) == 4, "only TRIANGLES primitives supported")
                    positions = self.accessor(prim["attributes"]["POSITION"])
                    require(positions.shape[1] == 3 and np.isfinite(positions).all(), "invalid positions")
                    ids = (self.accessor(prim["indices"]).reshape(-1) if "indices" in prim
                           else np.arange(len(positions)))
                    require(np.issubdtype(ids.dtype,np.integer) and len(ids)%3 == 0 and len(ids)>0,
                            "invalid triangle indices")
                    require(ids.min() >= 0 and ids.max() < len(positions), "index out of range")
                    used, remapped = np.unique(ids, return_inverse=True)
                    positions = positions[used]
                    transformed = positions @ world[:3,:3].T + world[:3,3]
                    # glTF (X,Y,Z) -> authored wall (X,-Z,Y), a proper rotation.
                    vertices.extend(transformed[:,[0,2,1]] * [1,-1,1])
                    f = remapped.reshape((-1,3)).astype(np.int64)
                    # glTF reverses the front-face convention for mirrored transforms.
                    if np.linalg.det(world[:3,:3]) < 0:
                        f = f[:,[0,2,1]]
                    faces.extend(f + len(vertices)-len(positions))
                pieces.append((index,np.asarray(vertices),np.asarray(faces)))
            for child in node.get("children",[]):
                visit(child,world)
        for root in doc["scenes"][doc.get("scene",0)].get("nodes",[]):
            visit(root,np.eye(4))
        return pieces


def solid(v, f):
    """Prove one connected outward closed rectangular surface, not just its AABB."""
    # Weld duplicate exported face-corner vertices without using authored indices.
    points, inverse = np.unique(np.round(v/EPS).astype(np.int64), axis=0, return_inverse=True)
    f = inverse[f]
    points = points.astype(float)*EPS
    used = np.unique(f)
    require(len(used) == len(points), "unused geometry vertices")
    lo,hi = points.min(axis=0),points.max(axis=0)
    require(np.all(hi-lo > EPS), "zero thickness")
    edges, adjacency = {}, [set() for _ in f]
    for i, tri in enumerate(f):
        require(len(set(tri)) == 3, "degenerate triangle")
        for a,b in zip(tri,np.roll(tri,-1)):
            edges.setdefault(tuple(sorted((int(a),int(b)))),[]).append((i,int(a),int(b)))
    for uses in edges.values():
        require(len(uses) == 2, "surface is not closed two-manifold")
        (i,a,b),(j,c,d) = uses
        require(a == d and b == c, "inconsistent edge winding")
        adjacency[i].add(j)
        adjacency[j].add(i)
    visited, stack = set(), [0]
    while stack:
        i = stack.pop()
        if i not in visited:
            visited.add(i)
            stack.extend(adjacency[i]-visited)
    require(len(visited) == len(f), "node contains disconnected solids")
    caps = np.zeros((3,2))
    counts = np.zeros((3,2),dtype=int)
    for tri in points[f]:
        cross = np.cross(tri[1]-tri[0],tri[2]-tri[0])
        require(np.linalg.norm(cross) > EPS*EPS, "zero-area triangle")
        candidates = [(axis,side) for axis in range(3) for side in range(2)
                      if np.max(abs(tri[:,axis] - (lo if side == 0 else hi)[axis])) <= 2*EPS]
        require(len(candidates) == 1, "surface departs from rectangular box planes")
        axis,side = candidates[0]
        require(cross[axis]*(2*side-1) > 0, "inward-facing surface")
        caps[axis,side] += abs(cross[axis])/2
        counts[axis,side] += 1
    dimensions = hi-lo
    expected_area = np.array([dimensions[1]*dimensions[2],dimensions[0]*dimensions[2],dimensions[0]*dimensions[1]])
    require(np.all(abs(caps-expected_area[:,None]) <= 1e-5*expected_area[:,None]+1e-9),
            "box cap area mismatch")
    for mask in range(8):
        corner = np.array([hi[a] if mask & (1<<a) else lo[a] for a in range(3)])
        require(np.min(np.max(abs(points-corner),axis=1)) <= 2*EPS, "missing box corner")
    return np.array([lo,hi]), counts.tolist()


def check(path, stage):
    pieces = GLB(path).pieces()
    require(len(pieces) == 9, f"expected nine drawn mesh node instances; got {len(pieces)}")
    triangles = sum(len(f) for _,v,f in pieces)
    require(triangles <= 500, "drawn triangle cap exceeded")
    expected = targets(stage)
    unmatched = set(range(9))
    reports = []
    for node,v,f in pieces:
        box, caps = solid(v,f)
        matches = [i for i in unmatched if np.max(abs(box-expected[i])) <= TOL
                   and np.max(abs(np.diff(box,axis=0)-np.diff(expected[i],axis=0))) <= TOL]
        require(len(matches) == 1, f"node {node} has unexpected position or dimensions: {box.tolist()}")
        unmatched.remove(matches[0])
        reports.append({"node":node,"bounds_m":box.tolist(),"triangles":len(f),"cap_triangles":caps})
    return {"passed":True,"stage":stage,"triangles":triangles,"drawn_pieces":len(pieces),"pieces":reports}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("glb",type=Path)
    parser.add_argument("stage",choices=["initial","revised"])
    args = parser.parse_args()
    try:
        report = check(args.glb,args.stage)
    except (ValueError,OSError,IndexError,KeyError,TypeError,struct.error) as error:
        report = {"passed":False,"error":str(error)}
    print(json.dumps(report,sort_keys=True))
    sys.exit(int(not report["passed"]))
