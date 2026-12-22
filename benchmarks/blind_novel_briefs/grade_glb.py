#!/usr/bin/env python3
"""Zero-dependency pure-Python binary glTF 2.0 (.glb) independent benchmark grader.

Parses raw GLB binary headers/chunks, decodes POSITION, NORMAL, TEXCOORD_0, TEXCOORD_1,
JOINTS_0, WEIGHTS_0, INDICES, and inverseBindMatrices directly from the BIN chunk,
evaluates node hierarchy transforms, and checks geometry, topology, UV bounds/overlap,
doorway clearance corridors, PBR textures/extensions, and skinning/cross-limb bleed.
"""
from __future__ import annotations

import argparse
from collections import defaultdict
import json
import math
from pathlib import Path
import struct
import sys
from typing import Any

GLB_MAGIC = b"glTF"
CHUNK_JSON = 0x4E4F534A
CHUNK_BIN = 0x004E4942

PNG_MAGIC = b"\x89PNG\r\n\x1a\n"
JPEG_MAGIC = b"\xff\xd8\xff"
KTX2_MAGIC = b"\xabKTX 20\xbb\r\n\x1a\n"

COMPONENT_FORMATS: dict[int, tuple[str, int, float]] = {
    5120: ("b", 1, 127.0),
    5121: ("B", 1, 255.0),
    5122: ("h", 2, 32767.0),
    5123: ("H", 2, 65535.0),
    5125: ("I", 4, 4294967295.0),
    5126: ("f", 4, 1.0),
}

TYPE_COUNTS: dict[str, int] = {
    "SCALAR": 1,
    "VEC2": 2,
    "VEC3": 3,
    "VEC4": 4,
    "MAT2": 4,
    "MAT3": 9,
    "MAT4": 16,
}


class GlbParseError(ValueError):
    """Raised when a binary .glb violates the glTF 2.0 container contract."""


def parse_glb(raw: bytes) -> tuple[dict[str, Any], bytes]:
    """Validate and split a raw GLB byte buffer into `(gltf_json, bin_chunk)`."""
    if len(raw) < 20:
        raise GlbParseError(f"GLB too small ({len(raw)} bytes < 20)")
    magic, version, total_len = struct.unpack_from("<4sII", raw, 0)
    if magic != GLB_MAGIC:
        raise GlbParseError(f"invalid GLB magic {magic!r}, expected {GLB_MAGIC!r}")
    if version != 2:
        raise GlbParseError(f"unsupported glTF version {version}, expected 2")
    if total_len != len(raw):
        raise GlbParseError(f"GLB header length {total_len} != actual file size {len(raw)}")
    if total_len % 4 != 0:
        raise GlbParseError(f"GLB total length {total_len} is not 4-byte aligned")

    offset = 12
    json_doc: dict[str, Any] | None = None
    bin_chunk = b""
    chunk_index = 0
    while offset < len(raw):
        if offset + 8 > len(raw):
            raise GlbParseError(f"truncated chunk header at byte {offset}")
        chunk_len, chunk_type = struct.unpack_from("<II", raw, offset)
        offset += 8
        if chunk_len % 4 != 0:
            raise GlbParseError(f"chunk {chunk_index} length {chunk_len} not 4-byte aligned")
        if offset + chunk_len > len(raw):
            raise GlbParseError(
                f"chunk {chunk_index} overruns file ({offset + chunk_len} > {len(raw)})"
            )
        payload = raw[offset : offset + chunk_len]
        offset += chunk_len
        if chunk_index == 0:
            if chunk_type != CHUNK_JSON:
                raise GlbParseError(f"first chunk must be JSON (0x4E4F534A), got {chunk_type:#x}")
            try:
                json_doc = json.loads(payload.decode("utf-8"))
            except Exception as exc:
                raise GlbParseError(f"invalid JSON chunk: {exc}") from exc
            if not isinstance(json_doc, dict):
                raise GlbParseError("glTF JSON root must be an object")
        elif chunk_type == CHUNK_BIN and not bin_chunk:
            bin_chunk = payload
        chunk_index += 1

    if json_doc is None:
        raise GlbParseError("missing JSON chunk")
    return json_doc, bin_chunk


def read_accessor(doc: dict[str, Any], bin_chunk: bytes, acc_idx: int) -> list[Any]:
    """Decode an accessor's elements directly from the GLB BIN chunk."""
    accessors = doc.get("accessors") or []
    if not (0 <= acc_idx < len(accessors)):
        raise GlbParseError(f"accessor index {acc_idx} out of range")
    acc = accessors[acc_idx]
    comp_type = int(acc["componentType"])
    acc_type = str(acc["type"])
    count = int(acc["count"])
    normalized = bool(acc.get("normalized", False))

    if comp_type not in COMPONENT_FORMATS:
        raise GlbParseError(f"unsupported componentType {comp_type}")
    if acc_type not in TYPE_COUNTS:
        raise GlbParseError(f"unsupported accessor type {acc_type}")

    fmt_char, comp_size, norm_div = COMPONENT_FORMATS[comp_type]
    num_comps = TYPE_COUNTS[acc_type]
    elem_size = comp_size * num_comps

    bv_idx = acc.get("bufferView")
    if bv_idx is None:
        # glTF 2.0 allows zero-initialized accessors without a bufferView.
        zero = 0.0 if (comp_type == 5126 or normalized) else 0
        return [zero if num_comps == 1 else tuple([zero] * num_comps) for _ in range(count)]

    buffer_views = doc.get("bufferViews") or []
    if not (0 <= bv_idx < len(buffer_views)):
        raise GlbParseError(f"bufferView index {bv_idx} out of range")
    bv = buffer_views[bv_idx]
    base_offset = int(bv.get("byteOffset", 0)) + int(acc.get("byteOffset", 0))
    bv_len = int(bv["byteLength"])
    stride = int(bv.get("byteStride", elem_size))
    if stride < elem_size:
        raise GlbParseError(f"bufferView stride {stride} < element size {elem_size}")
    if count > 0:
        end_byte = base_offset + (count - 1) * stride + elem_size
        bv_end = int(bv.get("byteOffset", 0)) + bv_len
        if end_byte > len(bin_chunk) or end_byte > bv_end:
            raise GlbParseError(
                f"accessor {acc_idx} reads past bufferView/BIN ({end_byte} > {min(len(bin_chunk), bv_end)})"
            )

    unpack_fmt = f"<{num_comps}{fmt_char}"
    out: list[Any] = []
    for i in range(count):
        vals = struct.unpack_from(unpack_fmt, bin_chunk, base_offset + i * stride)
        if normalized and comp_type != 5126:
            vals = tuple(max(-1.0, float(v) / norm_div) for v in vals)
        if num_comps == 1:
            out.append(vals[0])
        else:
            out.append(vals)
    return out


# ---------------------------------------------------------------------------
# 4x4 Column-Major Matrix Helpers (glTF 2.0 Node Hierarchy)
# ---------------------------------------------------------------------------


def mat4_identity() -> tuple[float, ...]:
    return (
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    )


def mat4_mul(a: tuple[float, ...], b: tuple[float, ...]) -> tuple[float, ...]:
    out = [0.0] * 16
    for col in range(4):
        for row in range(4):
            out[col * 4 + row] = (
                a[0 * 4 + row] * b[col * 4 + 0]
                + a[1 * 4 + row] * b[col * 4 + 1]
                + a[2 * 4 + row] * b[col * 4 + 2]
                + a[3 * 4 + row] * b[col * 4 + 3]
            )
    return tuple(out)


def node_local_matrix(node: dict[str, Any]) -> tuple[float, ...]:
    if "matrix" in node:
        m = node["matrix"]
        if len(m) == 16:
            return tuple(float(v) for v in m)
    tx, ty, tz = [float(v) for v in node.get("translation", [0.0, 0.0, 0.0])]
    qx, qy, qz, qw = [float(v) for v in node.get("rotation", [0.0, 0.0, 0.0, 1.0])]
    sx, sy, sz = [float(v) for v in node.get("scale", [1.0, 1.0, 1.0])]
    xx, yy, zz = qx * qx, qy * qy, qz * qz
    xy, xz, yz = qx * qy, qx * qz, qy * qz
    wx, wy, wz = qw * qx, qw * qy, qw * qz
    return (
        (1.0 - 2.0 * (yy + zz)) * sx, (2.0 * (xy + wz)) * sx, (2.0 * (xz - wy)) * sx, 0.0,
        (2.0 * (xy - wz)) * sy, (1.0 - 2.0 * (xx + zz)) * sy, (2.0 * (yz + wx)) * sy, 0.0,
        (2.0 * (xz + wy)) * sz, (2.0 * (yz - wx)) * sz, (1.0 - 2.0 * (xx + yy)) * sz, 0.0,
        tx, ty, tz, 1.0,
    )


def compute_node_world_matrices(doc: dict[str, Any]) -> list[tuple[float, ...]]:
    nodes = doc.get("nodes") or []
    n = len(nodes)
    parents: list[int | None] = [None] * n
    for idx, node in enumerate(nodes):
        for child in node.get("children") or []:
            if 0 <= child < n:
                parents[child] = idx
    world: list[tuple[float, ...] | None] = [None] * n

    def resolve(i: int, depth: int = 0) -> tuple[float, ...]:
        if world[i] is not None:
            return world[i]  # type: ignore[return-value]
        if depth > n + 2:
            raise GlbParseError("cycle detected in glTF node hierarchy")
        local = node_local_matrix(nodes[i])
        p = parents[i]
        m = local if p is None else mat4_mul(resolve(p, depth + 1), local)
        world[i] = m
        return m

    for i in range(n):
        resolve(i)
    return [m if m is not None else mat4_identity() for m in world]


def transform_point(m: tuple[float, ...], p: tuple[float, float, float]) -> tuple[float, float, float]:
    x, y, z = p
    return (
        m[0] * x + m[4] * y + m[8] * z + m[12],
        m[1] * x + m[5] * y + m[9] * z + m[13],
        m[2] * x + m[6] * y + m[10] * z + m[14],
    )


def transform_normal(m: tuple[float, ...], n: tuple[float, float, float]) -> tuple[float, float, float]:
    x, y, z = n
    nx = m[0] * x + m[4] * y + m[8] * z
    ny = m[1] * x + m[5] * y + m[9] * z
    nz = m[2] * x + m[6] * y + m[10] * z
    return (nx, ny, nz)


# ---------------------------------------------------------------------------
# Exact Geometry Helpers: 2D UV Triangle Overlap & 3D Triangle-AABB SAT
# ---------------------------------------------------------------------------


def _orient2d(ax: float, ay: float, bx: float, by: float, cx: float, cy: float) -> float:
    return (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)


def _point_in_tri_strict(px: float, py: float, tri: tuple[tuple[float, float], ...], eps: float = 1e-6) -> bool:
    (ax, ay), (bx, by), (cx, cy) = tri
    d1 = _orient2d(ax, ay, bx, by, px, py)
    d2 = _orient2d(bx, by, cx, cy, px, py)
    d3 = _orient2d(cx, cy, ax, ay, px, py)
    return (d1 > eps and d2 > eps and d3 > eps) or (d1 < -eps and d2 < -eps and d3 < -eps)


def _segments_strictly_cross(
    a: tuple[float, float],
    b: tuple[float, float],
    c: tuple[float, float],
    d: tuple[float, float],
    eps: float = 1e-6,
) -> bool:
    o1 = _orient2d(a[0], a[1], b[0], b[1], c[0], c[1])
    o2 = _orient2d(a[0], a[1], b[0], b[1], d[0], d[1])
    o3 = _orient2d(c[0], c[1], d[0], d[1], a[0], a[1])
    o4 = _orient2d(c[0], c[1], d[0], d[1], b[0], b[1])
    return ((o1 > eps and o2 < -eps) or (o1 < -eps and o2 > eps)) and (
        (o3 > eps and o4 < -eps) or (o3 < -eps and o4 > eps)
    )


def _uv_triangles_overlap(
    t1: tuple[tuple[float, float], ...],
    t2: tuple[tuple[float, float], ...],
) -> bool:
    # Fast AABB reject
    minx1 = min(p[0] for p in t1)
    maxx1 = max(p[0] for p in t1)
    miny1 = min(p[1] for p in t1)
    maxy1 = max(p[1] for p in t1)
    minx2 = min(p[0] for p in t2)
    maxx2 = max(p[0] for p in t2)
    miny2 = min(p[1] for p in t2)
    maxy2 = max(p[1] for p in t2)
    if maxx1 <= minx2 + 1e-6 or maxx2 <= minx1 + 1e-6 or maxy1 <= miny2 + 1e-6 or maxy2 <= miny1 + 1e-6:
        return False

    # Centroid or vertex strictly inside other triangle
    c1 = ((t1[0][0] + t1[1][0] + t1[2][0]) / 3.0, (t1[0][1] + t1[1][1] + t1[2][1]) / 3.0)
    c2 = ((t2[0][0] + t2[1][0] + t2[2][0]) / 3.0, (t2[0][1] + t2[1][1] + t2[2][1]) / 3.0)
    if _point_in_tri_strict(c1[0], c1[1], t2) or _point_in_tri_strict(c2[0], c2[1], t1):
        return True
    for p in t1:
        if _point_in_tri_strict(p[0], p[1], t2):
            return True
    for p in t2:
        if _point_in_tri_strict(p[0], p[1], t1):
            return True
    for i in range(3):
        a1, b1 = t1[i], t1[(i + 1) % 3]
        for j in range(3):
            a2, b2 = t2[j], t2[(j + 1) % 3]
            if _segments_strictly_cross(a1, b1, a2, b2):
                return True
    return False


def compute_uv_overlap_ratio(uv_tris: list[tuple[tuple[float, float], ...]]) -> float:
    """Spatial-hashed 2D UV overlap ratio (fraction of non-degenerate UV triangles overlapping another)."""
    if len(uv_tris) < 2:
        return 0.0
    grid_n = 32
    cells: dict[tuple[int, int], list[int]] = defaultdict(list)
    valid_indices: list[int] = []
    for idx, tri in enumerate(uv_tris):
        area = abs(_orient2d(tri[0][0], tri[0][1], tri[1][0], tri[1][1], tri[2][0], tri[2][1])) * 0.5
        if area < 1e-10:
            continue
        valid_indices.append(idx)
        x0 = max(0, min(grid_n - 1, int(math.floor(min(p[0] for p in tri) * grid_n))))
        x1 = max(0, min(grid_n - 1, int(math.floor(max(p[0] for p in tri) * grid_n))))
        y0 = max(0, min(grid_n - 1, int(math.floor(min(p[1] for p in tri) * grid_n))))
        y1 = max(0, min(grid_n - 1, int(math.floor(max(p[1] for p in tri) * grid_n))))
        for gx in range(x0, x1 + 1):
            for gy in range(y0, y1 + 1):
                cells[(gx, gy)].append(idx)

    if not valid_indices:
        return 0.0
    overlapping: set[int] = set()
    checked: set[tuple[int, int]] = set()
    for bucket in cells.values():
        if len(bucket) < 2:
            continue
        for i in range(len(bucket)):
            a = bucket[i]
            for j in range(i + 1, len(bucket)):
                b = bucket[j]
                pair = (a, b) if a < b else (b, a)
                if pair in checked:
                    continue
                checked.add(pair)
                if _uv_triangles_overlap(uv_tris[a], uv_tris[b]):
                    overlapping.add(a)
                    overlapping.add(b)
    return len(overlapping) / len(valid_indices)


def _tri_intersects_aabb(
    v0: tuple[float, float, float],
    v1: tuple[float, float, float],
    v2: tuple[float, float, float],
    bmin: tuple[float, float, float],
    bmax: tuple[float, float, float],
) -> bool:
    """Exact 13-axis Separating Axis Theorem (SAT) triangle-AABB overlap test."""
    cx = 0.5 * (bmin[0] + bmax[0])
    cy = 0.5 * (bmin[1] + bmax[1])
    cz = 0.5 * (bmin[2] + bmax[2])
    hx = 0.5 * (bmax[0] - bmin[0])
    hy = 0.5 * (bmax[1] - bmin[1])
    hz = 0.5 * (bmax[2] - bmin[2])

    p0 = (v0[0] - cx, v0[1] - cy, v0[2] - cz)
    p1 = (v1[0] - cx, v1[1] - cy, v1[2] - cz)
    p2 = (v2[0] - cx, v2[1] - cy, v2[2] - cz)

    # 3 AABB face normals
    for axis, h in ((0, hx), (1, hy), (2, hz)):
        lo = min(p0[axis], p1[axis], p2[axis])
        hi = max(p0[axis], p1[axis], p2[axis])
        if lo > h or hi < -h:
            return False

    e0 = (p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2])
    e1 = (p2[0] - p1[0], p2[1] - p1[1], p2[2] - p1[2])
    e2 = (p0[0] - p2[0], p0[1] - p2[1], p0[2] - p2[2])

    # Triangle normal axis
    nx = e0[1] * e1[2] - e0[2] * e1[1]
    ny = e0[2] * e1[0] - e0[0] * e1[2]
    nz = e0[0] * e1[1] - e0[1] * e1[0]
    r_box = hx * abs(nx) + hy * abs(ny) + hz * abs(nz)
    d = nx * p0[0] + ny * p0[1] + nz * p0[2]
    if abs(d) > r_box:
        return False

    # 9 cross-product axes
    for e in (e0, e1, e2):
        for axis in ((1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0)):
            ax = e[1] * axis[2] - e[2] * axis[1]
            ay = e[2] * axis[0] - e[0] * axis[2]
            az = e[0] * axis[1] - e[1] * axis[0]
            if abs(ax) + abs(ay) + abs(az) < 1e-12:
                continue
            q0 = ax * p0[0] + ay * p0[1] + az * p0[2]
            q1 = ax * p1[0] + ay * p1[1] + az * p1[2]
            q2 = ax * p2[0] + ay * p2[1] + az * p2[2]
            r = hx * abs(ax) + hy * abs(ay) + hz * abs(az)
            if min(q0, q1, q2) > r or max(q0, q1, q2) < -r:
                return False
    return True


# ---------------------------------------------------------------------------
# Main Grading Pipeline
# ---------------------------------------------------------------------------


def _bone_side(name: str) -> str | None:
    low = name.lower()
    if (
        low.endswith("_l")
        or low.endswith(".l")
        or low.endswith("-l")
        or "left" in low
        or "_l_" in low
    ):
        return "L"
    if (
        low.endswith("_r")
        or low.endswith(".r")
        or low.endswith("-r")
        or "right" in low
        or "_r_" in low
    ):
        return "R"
    return None


def grade_glb_bytes(raw: bytes, brief: dict[str, Any]) -> dict[str, Any]:
    """Grade raw GLB bytes against a single brief dictionary from `briefs.json`."""
    brief_id = str(brief.get("id", "unknown"))
    constraints = brief.get("constraints") or {}
    failures: list[str] = []
    checks: dict[str, bool] = {}

    try:
        doc, bin_chunk = parse_glb(raw)
        checks["glb_container_valid"] = True
    except GlbParseError as exc:
        return {
            "brief_id": brief_id,
            "passed": False,
            "checks": {"glb_container_valid": False},
            "failures": [f"glb_container_valid: {exc}"],
            "metrics": {"file_bytes": len(raw)},
        }

    try:
        world_mats = compute_node_world_matrices(doc)
    except GlbParseError as exc:
        failures.append(f"node_hierarchy: {exc}")
        world_mats = []

    nodes = doc.get("nodes") or []
    meshes = doc.get("meshes") or []
    materials = doc.get("materials") or []
    images = doc.get("images") or []
    skins = doc.get("skins") or []
    animations = doc.get("animations") or []
    extensions_used = set(doc.get("extensionsUsed") or [])

    # Collect mesh node instances (or direct meshes if no nodes reference them)
    mesh_instances: list[tuple[int, tuple[float, ...], int | None]] = []
    for n_idx, node in enumerate(nodes):
        if "mesh" in node:
            m_idx = int(node["mesh"])
            s_idx = int(node["skin"]) if "skin" in node else None
            mat = world_mats[n_idx] if n_idx < len(world_mats) else mat4_identity()
            mesh_instances.append((m_idx, mat, s_idx))
    if not mesh_instances and meshes:
        for m_idx in range(len(meshes)):
            mesh_instances.append((m_idx, mat4_identity(), None))

    total_triangles = 0
    total_vertices = 0
    nan_positions = 0
    nan_normals = 0
    non_unit_normals = 0
    missing_normals = 0
    missing_uv0 = 0
    missing_uv1 = 0
    uv0_out_of_tile = 0
    uv1_out_of_tile = 0
    degenerate_tris = 0
    boundary_edges = 0
    non_manifold_edges = 0
    bmin = [math.inf, math.inf, math.inf]
    bmax = [-math.inf, -math.inf, -math.inf]
    world_tris: list[tuple[tuple[float, float, float], tuple[float, float, float], tuple[float, float, float]]] = []
    uv0_groups: list[list[tuple[tuple[float, float], ...]]] = []
    uv1_groups: list[list[tuple[tuple[float, float], ...]]] = []

    # Skinning telemetry
    unnormalized_weights = 0
    bad_joint_indices = 0
    cross_limb_bleed_verts = 0
    max_observed_bleed = 0.0
    skinned_prim_count = 0

    for m_idx, world_m, skin_idx in mesh_instances:
        if not (0 <= m_idx < len(meshes)):
            failures.append(f"node references invalid mesh index {m_idx}")
            continue
        mesh_obj = meshes[m_idx]
        # Quantized edge incidence per mesh instance so seams between UV splits weld cleanly
        edge_counts: dict[tuple[tuple[int, int, int], tuple[int, int, int]], int] = defaultdict(int)
        mesh_uv0_tris: list[tuple[tuple[float, float], ...]] = []
        mesh_uv1_tris: list[tuple[tuple[float, float], ...]] = []

        for prim in mesh_obj.get("primitives") or []:
            mode = int(prim.get("mode", 4))
            if mode != 4:
                failures.append(f"unsupported primitive mode {mode} (only TRIANGLES=4 supported)")
                continue
            attrs = prim.get("attributes") or {}
            if "POSITION" not in attrs:
                failures.append(f"mesh {m_idx} primitive missing POSITION")
                continue

            positions = read_accessor(doc, bin_chunk, int(attrs["POSITION"]))
            total_vertices += len(positions)
            w_pos: list[tuple[float, float, float]] = []
            for p in positions:
                if not all(math.isfinite(float(c)) for c in p):
                    nan_positions += 1
                    w_pos.append((0.0, 0.0, 0.0))
                    continue
                wp = transform_point(world_m, (float(p[0]), float(p[1]), float(p[2])))
                w_pos.append(wp)
                for a in range(3):
                    bmin[a] = min(bmin[a], wp[a])
                    bmax[a] = max(bmax[a], wp[a])

            if "NORMAL" in attrs:
                normals = read_accessor(doc, bin_chunk, int(attrs["NORMAL"]))
                for n in normals:
                    if not all(math.isfinite(float(c)) for c in n):
                        nan_normals += 1
                        continue
                    # Check raw normal length before non-uniform scale distortion
                    nlen = math.sqrt(float(n[0]) ** 2 + float(n[1]) ** 2 + float(n[2]) ** 2)
                    if abs(nlen - 1.0) > 0.05:
                        non_unit_normals += 1
            else:
                missing_normals += 1

            uv0_data = None
            if "TEXCOORD_0" in attrs:
                uv0_data = read_accessor(doc, bin_chunk, int(attrs["TEXCOORD_0"]))
                for uv in uv0_data:
                    u, v = float(uv[0]), float(uv[1])
                    if not (math.isfinite(u) and math.isfinite(v)) or u < -0.01 or u > 1.01 or v < -0.01 or v > 1.01:
                        uv0_out_of_tile += 1
            else:
                missing_uv0 += 1

            uv1_data = None
            if "TEXCOORD_1" in attrs:
                uv1_data = read_accessor(doc, bin_chunk, int(attrs["TEXCOORD_1"]))
                for uv in uv1_data:
                    u, v = float(uv[0]), float(uv[1])
                    if not (math.isfinite(u) and math.isfinite(v)) or u < -0.01 or u > 1.01 or v < -0.01 or v > 1.01:
                        uv1_out_of_tile += 1
            else:
                missing_uv1 += 1

            if "indices" in prim:
                indices = [int(i) for i in read_accessor(doc, bin_chunk, int(prim["indices"]))]
            else:
                indices = list(range(len(positions)))

            if len(indices) % 3 != 0:
                failures.append(f"mesh {m_idx} index count {len(indices)} not divisible by 3")
                continue

            for t in range(0, len(indices), 3):
                i0, i1, i2 = indices[t], indices[t + 1], indices[t + 2]
                if max(i0, i1, i2) >= len(w_pos) or min(i0, i1, i2) < 0:
                    failures.append(f"mesh {m_idx} index out of bounds")
                    break
                total_triangles += 1
                p0, p1, p2 = w_pos[i0], w_pos[i1], w_pos[i2]
                world_tris.append((p0, p1, p2))

                # Degenerate triangle area check
                e1 = (p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2])
                e2 = (p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2])
                cx = e1[1] * e2[2] - e1[2] * e2[1]
                cy = e1[2] * e2[0] - e1[0] * e2[2]
                cz = e1[0] * e2[1] - e1[1] * e2[0]
                if math.sqrt(cx * cx + cy * cy + cz * cz) < 1e-12:
                    degenerate_tris += 1

                q0 = (round(p0[0] * 10000), round(p0[1] * 10000), round(p0[2] * 10000))
                q1 = (round(p1[0] * 10000), round(p1[1] * 10000), round(p1[2] * 10000))
                q2 = (round(p2[0] * 10000), round(p2[1] * 10000), round(p2[2] * 10000))
                # Skip triangles whose quantized vertices collapse onto a line/point so
                # sub-0.1 mm micro-slivers on manifold Boolean seams don't double-count an edge.
                if q0 != q1 and q1 != q2 and q2 != q0:
                    for a, b in ((q0, q1), (q1, q2), (q2, q0)):
                        key = (a, b) if a < b else (b, a)
                        edge_counts[key] += 1

                if uv0_data is not None:
                    mesh_uv0_tris.append((
                        (float(uv0_data[i0][0]), float(uv0_data[i0][1])),
                        (float(uv0_data[i1][0]), float(uv0_data[i1][1])),
                        (float(uv0_data[i2][0]), float(uv0_data[i2][1])),
                    ))
                if uv1_data is not None:
                    mesh_uv1_tris.append((
                        (float(uv1_data[i0][0]), float(uv1_data[i0][1])),
                        (float(uv1_data[i1][0]), float(uv1_data[i1][1])),
                        (float(uv1_data[i2][0]), float(uv1_data[i2][1])),
                    ))

            # Skinning validation on primitive
            if "JOINTS_0" in attrs and "WEIGHTS_0" in attrs:
                skinned_prim_count += 1
                joints_data = read_accessor(doc, bin_chunk, int(attrs["JOINTS_0"]))
                weights_data = read_accessor(doc, bin_chunk, int(attrs["WEIGHTS_0"]))
                skin_obj = skins[skin_idx] if (skin_idx is not None and 0 <= skin_idx < len(skins)) else (skins[0] if skins else None)
                joint_list = (skin_obj.get("joints") or []) if isinstance(skin_obj, dict) else []
                joint_count = len(joint_list)

                # Determine left/right bone side + X sign convention from joint rest positions
                joint_sides: list[str | None] = []
                l_x_sum = 0.0
                l_x_cnt = 0
                r_x_sum = 0.0
                r_x_cnt = 0
                for j_node_idx in joint_list:
                    j_name = str(nodes[j_node_idx].get("name", "")) if 0 <= j_node_idx < len(nodes) else ""
                    side = _bone_side(j_name)
                    joint_sides.append(side)
                    if 0 <= j_node_idx < len(world_mats):
                        jx = world_mats[j_node_idx][12]
                        if side == "L":
                            l_x_sum += jx
                            l_x_cnt += 1
                        elif side == "R":
                            r_x_sum += jx
                            r_x_cnt += 1
                # Positive-X side is "L" unless bones place L on negative-X
                pos_x_side = "L" if (l_x_cnt == 0 or r_x_cnt == 0 or (l_x_sum / l_x_cnt) >= (r_x_sum / r_x_cnt)) else "R"
                neg_x_side = "R" if pos_x_side == "L" else "L"
                x_thr = float(constraints.get("cross_limb_x_threshold", 0.05))
                max_bleed = float(constraints.get("max_cross_limb_weight", 0.05))

                for v_idx, (j4, w4) in enumerate(zip(joints_data, weights_data)):
                    w_vals = [float(w) for w in w4]
                    if not all(math.isfinite(w) and w >= -1e-5 for w in w_vals):
                        unnormalized_weights += 1
                        continue
                    w_sum = sum(w_vals)
                    if abs(w_sum - 1.0) > 1e-2:
                        unnormalized_weights += 1
                    for j_val, w_val in zip(j4, w_vals):
                        ji = int(j_val)
                        if w_val > 1e-5 and (ji < 0 or ji >= joint_count):
                            bad_joint_indices += 1

                    if constraints.get("check_zero_cross_limb_bleed") and v_idx < len(w_pos):
                        vx = w_pos[v_idx][0]
                        if abs(vx) > x_thr:
                            expected_side = pos_x_side if vx > 0.0 else neg_x_side
                            opp_side = "R" if expected_side == "L" else "L"
                            opp_weight = 0.0
                            for j_val, w_val in zip(j4, w_vals):
                                ji = int(j_val)
                                if 0 <= ji < len(joint_sides) and joint_sides[ji] == opp_side:
                                    opp_weight += w_val
                            max_observed_bleed = max(max_observed_bleed, opp_weight)
                            if opp_weight > max_bleed:
                                cross_limb_bleed_verts += 1

        for cnt in edge_counts.values():
            if cnt == 1:
                boundary_edges += 1
            elif cnt > 2:
                non_manifold_edges += 1
        if mesh_uv0_tris:
            uv0_groups.append(mesh_uv0_tris)
        if mesh_uv1_tris:
            uv1_groups.append(mesh_uv1_tris)

    # Bounding box & extents
    if total_vertices > 0 and all(math.isfinite(v) for v in bmin + bmax):
        extents = [bmax[i] - bmin[i] for i in range(3)]
    else:
        extents = [0.0, 0.0, 0.0]

    # Embedded image format checks
    valid_images = 0
    buffer_views = doc.get("bufferViews") or []
    for img in images:
        bv_idx = img.get("bufferView")
        if bv_idx is not None and 0 <= int(bv_idx) < len(buffer_views):
            bv = buffer_views[int(bv_idx)]
            off = int(bv.get("byteOffset", 0))
            length = int(bv["byteLength"])
            chunk = bin_chunk[off : off + length]
            if chunk.startswith((PNG_MAGIC, JPEG_MAGIC, KTX2_MAGIC)):
                valid_images += 1
        elif isinstance(img.get("uri"), str) and img["uri"].startswith("data:image/"):
            valid_images += 1

    # Material texture slots & emissive strength checks
    present_tex_slots: set[str] = set()
    max_emissive_strength = 0.0
    for mat in materials:
        pbr = mat.get("pbrMetallicRoughness") or {}
        if "baseColorTexture" in pbr:
            present_tex_slots.add("baseColorTexture")
        if "metallicRoughnessTexture" in pbr:
            present_tex_slots.add("metallicRoughnessTexture")
        if "normalTexture" in mat:
            present_tex_slots.add("normalTexture")
        if "occlusionTexture" in mat:
            present_tex_slots.add("occlusionTexture")
        if "emissiveTexture" in mat:
            present_tex_slots.add("emissiveTexture")
        ext_es = (mat.get("extensions") or {}).get("KHR_materials_emissive_strength")
        if isinstance(ext_es, dict):
            max_emissive_strength = max(max_emissive_strength, float(ext_es.get("emissiveStrength", 1.0)))

    # Validate inverseBindMatrices in skins
    invalid_ibm = 0
    for skin in skins:
        if "inverseBindMatrices" in skin:
            ibms = read_accessor(doc, bin_chunk, int(skin["inverseBindMatrices"]))
            if len(ibms) != len(skin.get("joints") or []):
                invalid_ibm += 1
            for mat16 in ibms:
                if not all(math.isfinite(float(v)) for v in mat16):
                    invalid_ibm += 1

    # Evaluate constraints
    def record(name: str, ok: bool, detail: str) -> None:
        checks[name] = ok
        if not ok:
            failures.append(f"{name}: {detail}")

    record("finite_positions", nan_positions == 0 and total_vertices > 0, f"nan_positions={nan_positions}, verts={total_vertices}")

    min_tris = int(constraints.get("min_triangles", 1))
    max_tris = int(constraints.get("max_triangles", 10_000_000))
    record("triangle_budget", min_tris <= total_triangles <= max_tris, f"triangles={total_triangles} not in [{min_tris}, {max_tris}]")

    if "expected_extents" in constraints:
        exp = [float(v) for v in constraints["expected_extents"]]
        tol = float(constraints.get("extent_tolerance", 0.05))
        diffs = [abs(extents[i] - exp[i]) for i in range(3)]
        record(
            "bounding_extents",
            max(diffs) <= tol,
            f"extents={[round(v, 4) for v in extents]} vs expected={exp} (tol={tol})",
        )

    if "min_mesh_nodes" in constraints:
        min_nodes = int(constraints["min_mesh_nodes"])
        record("min_mesh_nodes", len(mesh_instances) >= min_nodes, f"mesh_nodes={len(mesh_instances)} < {min_nodes}")

    if constraints.get("require_watertight"):
        record(
            "watertight_manifold",
            boundary_edges == 0 and non_manifold_edges == 0 and total_triangles > 0,
            f"boundary_edges={boundary_edges}, non_manifold_edges={non_manifold_edges}",
        )

    if constraints.get("require_normals"):
        record(
            "valid_normals",
            missing_normals == 0 and nan_normals == 0 and non_unit_normals == 0,
            f"missing={missing_normals}, nan={nan_normals}, non_unit={non_unit_normals}",
        )

    uv0_overlap = max((compute_uv_overlap_ratio(g) for g in uv0_groups), default=0.0)
    if constraints.get("require_uv0"):
        in_tile_ok = (uv0_out_of_tile == 0) if constraints.get("uv_in_tile") else True
        max_ov = float(constraints.get("max_uv_overlap_ratio", 1.0))
        record(
            "valid_uv0",
            missing_uv0 == 0 and in_tile_ok and uv0_overlap <= max_ov,
            f"missing={missing_uv0}, out_of_tile={uv0_out_of_tile}, overlap_ratio={uv0_overlap:.4f} (max={max_ov})",
        )

    uv1_overlap = max((compute_uv_overlap_ratio(g) for g in uv1_groups), default=0.0)
    if constraints.get("require_uv1"):
        in_tile_ok = (uv1_out_of_tile == 0) if constraints.get("uv_in_tile") else True
        max_ov = float(constraints.get("max_uv_overlap_ratio", 1.0))
        record(
            "valid_uv1",
            missing_uv1 == 0 and in_tile_ok and uv1_overlap <= max_ov,
            f"missing={missing_uv1}, out_of_tile={uv1_out_of_tile}, overlap_ratio={uv1_overlap:.4f} (max={max_ov})",
        )

    if "min_images" in constraints:
        req_imgs = int(constraints["min_images"])
        record("embedded_images", valid_images >= req_imgs, f"valid_images={valid_images} < {req_imgs}")

    for slot in constraints.get("required_material_textures") or []:
        record(f"material_texture_{slot}", slot in present_tex_slots, f"missing texture slot '{slot}'")

    for ext in constraints.get("required_extensions") or []:
        record(f"extension_{ext}", ext in extensions_used, f"missing glTF extension '{ext}'")

    if constraints.get("require_emissive_strength_gt_one"):
        record(
            "emissive_strength_gt_one",
            max_emissive_strength > 1.0,
            f"max_emissive_strength={max_emissive_strength} <= 1.0",
        )

    # Doorway / clearance corridor checks
    for corr in constraints.get("clearance_corridors") or []:
        cname = str(corr.get("name", "corridor"))
        cmin = tuple(float(v) for v in corr["min"])
        cmax = tuple(float(v) for v in corr["max"])
        blocking = 0
        for p0, p1, p2 in world_tris:
            if _tri_intersects_aabb(p0, p1, p2, cmin, cmax):
                blocking += 1
        frame_ok = True
        if corr.get("require_surrounding_frame"):
            # Require geometry extending beyond left (-X), right (+X), and top (+Y) of corridor
            frame_ok = bmin[0] < cmin[0] - 0.1 and bmax[0] > cmax[0] + 0.1 and bmax[1] > cmax[1] + 0.1
        record(
            f"clearance_{cname}",
            blocking == 0 and frame_ok,
            f"blocking_tris={blocking}, surrounding_frame_ok={frame_ok}",
        )

    # Skinning & animation checks
    if constraints.get("require_skin"):
        min_joints = int(constraints.get("min_joints", 1))
        max_joints = max((len(s.get("joints") or []) for s in skins), default=0)
        record(
            "valid_skin",
            len(skins) >= 1 and skinned_prim_count >= 1 and max_joints >= min_joints and invalid_ibm == 0 and bad_joint_indices == 0,
            f"skins={len(skins)}, skinned_prims={skinned_prim_count}, joints={max_joints} (min={min_joints}), bad_ibm={invalid_ibm}, bad_joints={bad_joint_indices}",
        )
    if constraints.get("require_normalized_weights"):
        record("normalized_skin_weights", unnormalized_weights == 0, f"unnormalized_vertices={unnormalized_weights}")
    if "min_animations" in constraints:
        min_anims = int(constraints["min_animations"])
        valid_anims = sum(1 for a in animations if (a.get("channels") and a.get("samplers")))
        record("animation_clips", valid_anims >= min_anims, f"valid_animations={valid_anims} < {min_anims}")
    if constraints.get("check_zero_cross_limb_bleed"):
        record(
            "zero_cross_limb_bleed",
            cross_limb_bleed_verts == 0,
            f"bleed_vertices={cross_limb_bleed_verts}, max_opp_weight={max_observed_bleed:.4f}",
        )

    return {
        "brief_id": brief_id,
        "passed": len(failures) == 0,
        "checks": checks,
        "failures": failures,
        "metrics": {
            "file_bytes": len(raw),
            "mesh_nodes": len(mesh_instances),
            "vertices": total_vertices,
            "triangles": total_triangles,
            "degenerate_triangles": degenerate_tris,
            "boundary_edges": boundary_edges,
            "non_manifold_edges": non_manifold_edges,
            "bounds_min": [round(v, 5) for v in bmin] if total_vertices > 0 else None,
            "bounds_max": [round(v, 5) for v in bmax] if total_vertices > 0 else None,
            "extents": [round(v, 5) for v in extents],
            "uv0_overlap_ratio": round(uv0_overlap, 5),
            "uv1_overlap_ratio": round(uv1_overlap, 5),
            "valid_embedded_images": valid_images,
            "skins": len(skins),
            "animations": len(animations),
            "max_cross_limb_weight": round(max_observed_bleed, 5),
        },
    }


def grade_glb_file(glb_path: Path, brief: dict[str, Any]) -> dict[str, Any]:
    return grade_glb_bytes(glb_path.read_bytes(), brief)


def load_brief(briefs_path: Path, brief_id: str) -> dict[str, Any]:
    catalog = json.loads(briefs_path.read_text(encoding="utf-8"))
    for entry in catalog.get("briefs") or []:
        if entry.get("id") == brief_id:
            return entry
    valid = [str(e.get("id")) for e in catalog.get("briefs") or []]
    raise KeyError(f"Unknown brief_id '{brief_id}'. Valid briefs: {', '.join(valid)}")


def main(argv: list[str] | None = None) -> int:
    default_briefs = Path(__file__).resolve().parent / "briefs.json"
    parser = argparse.ArgumentParser(description="Independent binary glTF 2.0 (.glb) benchmark grader.")
    parser.add_argument("--brief", required=True, help="Brief ID from briefs.json (e.g. b01_stepped_mounting_flange)")
    parser.add_argument("--glb", required=True, type=Path, help="Path to submitted .glb file")
    parser.add_argument("--briefs", default=default_briefs, type=Path, help="Path to briefs.json catalog")
    parser.add_argument("--out", type=Path, help="Optional path to write deterministic JSON scorecard")
    args = parser.parse_args(argv)

    brief = load_brief(args.briefs, args.brief)
    report = grade_glb_file(args.glb, brief)
    encoded = json.dumps(report, indent=2, sort_keys=True) + "\n"
    if args.out is not None:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(encoded, encoding="utf-8")
    sys.stdout.write(encoded)
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
