"""Aligned CPU raster review of ordinary mesh-cli view and view_preview snapshots."""
import hashlib
import json
from pathlib import Path

_VIEWS = {"three-quarter": (4, -6, 4), "front": (0, -1, 0),
          "right": (1, 0, 0), "top": (0, 0, 1)}
_PALETTE = ((.55, .70, .72), (.71, .74, .79), (.79, .57, .35), (.58, .71, .49))
_INK, _PAPER = (24, 39, 56), (242, 245, 247)
_ADDED, _REMOVED = (2, 151, 132), (226, 84, 50)


def _output(out, limit, size):
    # Keep the rest of the SDK importable with the standard library alone.
    global np, Image, ImageDraw
    try:
        import numpy as np
        from PIL import Image, ImageDraw
    except ImportError as error:
        raise ImportError("visual review requires numpy and Pillow") from error
    if type(size) is not int or not 160 <= size <= 768:
        raise ValueError("size must be an integer in 160..768")
    if type(limit) not in (int, float) or not 0 <= limit <= 1:
        raise ValueError("max_silhouette_change must be a fraction in [0, 1]")
    directory = Path(out).absolute()
    directory.mkdir(parents=True, exist_ok=False)
    return directory


def review_preview(client, preview, out, *, max_silhouette_change, size=320, materials=None):
    """Capture a prepared ordinary edit alongside its base. Leaves the token live."""
    if preview.client is not client:
        raise ValueError("preview belongs to another client")
    preview._live()
    directory = _output(out, max_silhouette_change, size)
    before, after = directory / "before.html", directory / "after.html"
    options = {} if materials is None else {"materials": materials}
    client.call(dict(command="view", path=str(before), **options))
    client.call(dict(command="view_preview", token=preview.token, path=str(after), **options))
    pair = [_snapshot(before), _snapshot(after)]
    a, b = (item["source"] for item in pair)
    if a["document"] != b["document"] or a["revision"] != b["revision"] or (
            str(preview.result["base_revision"]) != a["revision"]):
        raise ValueError("viewer snapshots do not match the preview base")
    return _review(pair, directory, max_silhouette_change, size)


def review_views(before_html, after_html, out, *, max_silhouette_change, size=320):
    """Compare existing ordinary viewer files in their original world frame."""
    directory = _output(out, max_silhouette_change, size)
    return _review([_snapshot(before_html), _snapshot(after_html)],
                   directory, max_silhouette_change, size)


def _indices(rows, width, count):
    a = np.asarray(rows)
    if (a.ndim != 2 or a.shape[1] != width or not len(a) or a.dtype.kind not in "iu"
            or a.min() < 0 or a.max() >= count):
        raise ValueError("invalid viewer indices")
    return a


def _appearance(material, properties):
    p = properties.get(str(material), {})
    if "base_color" in p:
        color = p["base_color"][:3]
    else:
        color = [((v + .055) / 1.055)**2.4 for v in _PALETTE[material % len(_PALETTE)]]
    return [*color, p.get("metallic", 0.), p.get("roughness", .8)]


def _snapshot(path):
    with Path(path).open("rb") as stream:
        data = stream.read((64 << 20) + 1)
    if len(data) > 64 << 20:
        raise ValueError("viewer exceeds 64 MiB")
    _, marker, rest = data.partition(b'<script type="application/json" id="mesh-data">')
    payload, end, _ = rest.partition(b"</script>")
    if not marker or not end:
        raise ValueError("expected a mesh-cli viewer snapshot")
    # Only the data block is read. Never evaluate scripts or fetch referenced assets.
    s = json.loads(payload)
    xyz = np.asarray(s["positions"], dtype=float)
    if xyz.ndim != 2 or xyz.shape[1] != 3 or not np.isfinite(xyz).all():
        raise ValueError("invalid viewer positions")
    tri = _indices(s["triangles"], 3, len(xyz))
    if len(tri) > 100_000:
        raise ValueError("viewer exceeds 100000 triangles")
    edges = _indices(s["edges"], 2, len(xyz))
    normals = s["corner_normals"]
    if isinstance(normals, dict):
        values = np.asarray(normals["values"], dtype=float)
        normals = values[_indices(normals["indices"], 3, len(values))]
    normals = np.asarray(normals, dtype=float)
    if normals.shape != (len(tri), 3, 3) or not np.isfinite(normals).all():
        raise ValueError("invalid viewer normals")
    props = s.get("viewer", {}).get("material_properties", {})
    faces = {face["id"]: _appearance(face["material"], props) for face in s["faces"]}
    factors = np.asarray([faces[key] for key in s["triangle_faces"]], dtype=float)
    if factors.shape != (len(tri), 5) or not ((factors >= 0) & (factors <= 1)).all():
        raise ValueError("invalid viewer material factors")
    source = {key: s[key] for key in ("document", "revision", "backend")}
    source.update(sha256=hashlib.sha256(data).hexdigest(), triangles=len(tri),
                  logical_edges=len(edges), textures_omitted=any(
                      "base_color_texture" in p for p in props.values()))
    face_slots = {key: slot for slot, key in enumerate(faces)}
    return dict(source=source, xyz=xyz, tri=tri, normals=normals, factors=factors,
                face_slots=np.array([face_slots[key] for key in s["triangle_faces"]]),
                edges={tuple(sorted(edge)) for edge in edges})


def _unit(v):
    return v / np.maximum(np.linalg.norm(v, axis=-1, keepdims=True), 1e-20)


def _project(pair, direction, size):
    eye = _unit(np.array(direction, float))
    up = [0, 1, 0] if eye[2] == 1 else [0, 0, 1]
    right = _unit(np.cross(up, eye))
    basis = np.array([right, np.cross(eye, right), eye])
    points = [np.einsum("ij,kj->ik", m["xyz"], basis) for m in pair]
    low = np.minimum(*(p.min(axis=0) for p in points))
    high = np.maximum(*(p.max(axis=0) for p in points))
    center = (low + high) / 2
    span = float(max((high - low)[:2]) * 1.12)
    if not np.isfinite(span) or span <= 0:
        raise ValueError("invalid camera span")
    for p in points:
        p -= center
        p[:, :2] *= np.array([size, -size]) / span
        p[:, :2] += size / 2
    return points, basis, dict(direction=list(direction), center=(np.einsum("i,ij->j", center, basis)).tolist(),
                               span=span)


def _render(mesh, projected, basis, size):
    # Orthographic pixel-center z buffer. Logical edges alone receive ink,
    # including authored seams but excluding tessellation diagonals.
    depth = np.full((size, size), -np.inf)
    owner = np.zeros((size, size), int)
    normal = np.zeros((size, size, 3))
    wire = np.zeros((size, size), bool)
    for index, ids in enumerate(mesh["tri"]):
        abc = projected[ids]
        a, b, c = abc
        det = (b[1]-c[1])*(a[0]-c[0]) + (c[0]-b[0])*(a[1]-c[1])
        if abs(det) < 1e-12:
            continue
        x0, y0 = np.floor(abc[:, :2].min(axis=0)).astype(int)
        x1, y1 = np.ceil(abc[:, :2].max(axis=0)).astype(int)
        y, x = np.ogrid[y0:y1, x0:x1]
        x, y = x + .5 - c[0], y + .5 - c[1]
        u = ((b[1]-c[1])*x + (c[0]-b[0])*y) / det
        v = ((c[1]-a[1])*x + (a[0]-c[0])*y) / det
        w = 1 - u - v
        z = u*a[2] + v*b[2] + w*c[2]
        region = np.s_[y0:y1, x0:x1]
        visible = (u >= -1e-10) & (v >= -1e-10) & (w >= -1e-10) & (z > depth[region])
        if not visible.any():
            continue
        depth[region][visible] = z[visible]
        owner[region][visible] = index
        weights = np.column_stack((u[visible], v[visible], w[visible]))
        normal[region][visible] = np.einsum("ij,jk->ik", weights, mesh["normals"][index])
        line = np.zeros(len(weights), bool)
        for k in range(3):
            if tuple(sorted((ids[k-2], ids[k-1]))) in mesh["edges"]:
                length = np.linalg.norm(abc[k-2, :2] - abc[k-1, :2])
                line |= weights[:, k] * abs(det) <= length
        wire[region][visible] = line

    mask = np.isfinite(depth)
    n = _unit(np.einsum("ij,kj->ik", normal[mask], basis))
    light = _unit(np.array([-.45, .65, .7]))
    diffuse = .28 + .72 * np.maximum(0, np.einsum("ij,j->i", n, light))[:, None]
    half = np.clip(np.einsum("ij,j->i", n, _unit(light + [0, 0, 1])), 0, 1)[:, None]
    factors = mesh["factors"][owner[mask]]
    base, metal, rough = factors[:, :3], factors[:, 3:4], factors[:, 4:]
    spec = half ** (4 + 128 * (1 - rough)**2)
    rgb = base * diffuse * (1 - .4*metal) + spec * (.09 + .7*metal*base) * (1 - .7*rough)
    material = np.full((size, size, 3), _PAPER, np.uint8)
    topology = material.copy()
    material[mask] = np.rint(np.clip(rgb, 0, 1)**(1/2.2) * 255)
    topology[mask] = np.array([118, 157, 182]) * (.65 + .55*diffuse)
    # A short triangle may end before the first sample next to its edge.
    # Fill gaps between different visible logical faces, never within a face.
    labels = mesh["face_slots"][owner]
    for axis in (0, 1):
        neighbor = np.roll(labels, 1, axis=axis)
        wire |= mask & np.roll(mask, 1, axis=axis) & (labels != neighbor)
    topology[wire] = _INK
    return mask, Image.fromarray(material), Image.fromarray(topology)


def _review(pair, out, limit, size):
    gap = 6
    sheet = Image.new("RGB", (5*(size+gap)+gap, 4*(size+28)+46), _INK)
    draw = ImageDraw.Draw(sheet)
    headers = ("Before / material", "After / material", "Before / topology",
               "After / topology", "Silhouette change")
    for i, label in enumerate(headers):
        draw.text((gap + i*(size+gap), 10), label, fill="white")
    views = {}
    for row, (name, direction) in enumerate(_VIEWS.items()):
        points, basis, camera = _project(pair, direction, size)
        results = [_render(m, p, basis, size) for m, p in zip(pair, points)]
        a, b = (r[0] for r in results)
        added, removed = int((b & ~a).sum()), int((a & ~b).sum())
        union = int((a | b).sum())
        if not a.any() or not b.any():
            raise ValueError(f"{name} has an empty silhouette; cannot assess this pair")
        change = (added + removed) / union
        views[name] = dict(camera=camera, added_pixels=added, removed_pixels=removed,
                           union_pixels=union, change=change, accepted=change <= limit)
        delta = np.full((size, size, 3), _PAPER, np.uint8)
        delta[a & b], delta[b & ~a], delta[a & ~b] = _INK, _ADDED, _REMOVED
        y = 34 + row*(size+28)
        for col, (side, (mask, material, topology)) in enumerate(zip(("before", "after"), results)):
            for i, (mode, image) in enumerate((("material", material), ("topology", topology),
                                                ("silhouette", Image.fromarray(mask)))):
                image.save(out / f"{name}-{side}-{mode}.png")
                if i < 2:
                    sheet.paste(image, (gap + (2*i+col)*(size+gap), y))
        image = Image.fromarray(delta)
        image.save(out / f"{name}-change.png")
        sheet.paste(image, (gap+4*(size+gap), y))
        draw.text((gap, y+size+5), name.upper(), fill="white")
        draw.text((gap+4*(size+gap), y+size+5),
                  f"{change:.3%}   {'PASS' if change <= limit else 'EXCEEDS LIMIT'}", fill="white")
        draw.text((gap+2*(size+gap), y+size+5), f"+{added} px added", fill="#50d5be")
        draw.text((gap+3*(size+gap), y+size+5), f"-{removed} px removed", fill="#ff916d")
    sheet.save(out / "review.png")
    worst = max(v["change"] for v in views.values())
    report = dict(before=pair[0]["source"], after=pair[1]["source"], size=size,
                  views=views, max_silhouette_change=limit, worst_silhouette_change=worst,
                  silhouette_accepted=worst <= limit, sheet="review.png")
    (out / "report.json").write_text(json.dumps(report, allow_nan=False, indent=2) + "\n")
    return report
