#!/usr/bin/env python3
"""Render represented UV face boundaries and diagnostics to a standalone SVG.

Accepts a plain PolyMesh, native document, or get_mesh response as --mesh. An
optional --diagnostics file may contain a plain Report or uv_diagnostics response.
This is an inspection view, not a replacement triangulator or overlap verifier.
Example:
  python3 uv-review.py --mesh helmet.mesh.json --diagnostics helmet.uv.json \
      --channel 0 --output helmet-uv.svg
"""
import argparse
import colorsys
import html
import json
import math
from pathlib import Path


def find_object(value, predicate):
    if isinstance(value, dict):
        if predicate(value):
            return value
        for key in ("mesh", "diagnostics", "result", "payload", "content"):
            if key in value:
                found = find_object(value[key], predicate)
                if found is not None:
                    return found
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mesh", type=Path, required=True)
    parser.add_argument("--diagnostics", type=Path)
    parser.add_argument("--channel", type=int, choices=(0, 1), default=0)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    mesh = find_object(json.loads(args.mesh.read_text()), lambda v: isinstance(v.get("faces"), dict) and isinstance(v.get("vertices"), dict))
    if mesh is None:
        parser.error("mesh JSON does not contain a PolyMesh")
    report = None
    if args.diagnostics:
        report = find_object(json.loads(args.diagnostics.read_text()), lambda v: isinstance(v.get("triangles"), list) and isinstance(v.get("charts"), list) and "texture_size" in v)
        if report is None or report.get("channel") != args.channel:
            parser.error("diagnostics missing or channel differs from --channel")
    face_chart = {}
    face_ratios = {}
    if report:
        for index, chart in enumerate(report["charts"]):
            for face in chart["faces"]:
                face_chart[str(face)] = index
        for triangle in report["triangles"]:
            low, high = triangle.get("stretch_min"), triangle.get("stretch_max")
            if low and high is not None:
                face_ratios.setdefault(str(triangle["face"]), []).append(high / low)
    polygons = []
    for face_id, face in sorted(mesh["faces"].items(), key=lambda item: int(item[0])):
        if report and face_id not in face_chart:
            continue
        uv = face["corner_uvs"] if args.channel == 0 else mesh.get("game_attributes", {}).get("uv1", {}).get(face_id)
        if uv is None:
            parser.error(f"face {face_id} has no requested UV channel")
        if any(not math.isfinite(float(x)) for point in uv for x in point):
            parser.error("nonfinite UV coordinate")
        starts = [0] + face.get("hole_starts", []) + [len(uv)]
        rings = [uv[starts[i]:starts[i + 1]] for i in range(len(starts) - 1)]
        polygons.append((face_id, rings))
    if not polygons:
        parser.error("no selected UV faces to draw")
    points = [point for _, rings in polygons for ring in rings for point in ring]
    lo = [min(0.0, min(p[k] for p in points)) for k in range(2)]
    hi = [max(1.0, max(p[k] for p in points)) for k in range(2)]
    span = max(hi[k] - lo[k] for k in range(2))
    size, top = 600, 110
    svg = ['<svg xmlns="http://www.w3.org/2000/svg" width="1460" height="850" viewBox="0 0 1460 850">', '<rect width="1460" height="850" fill="#101827"/>', '<style>text{font-family:system-ui,sans-serif;fill:#e2e8f0}.small{font-size:13px}.title{font-size:24px;font-weight:650}</style>', f'<text x="36" y="38" class="title">UV{args.channel} authoring review</text>', '<text x="36" y="66" class="small">Represented face boundaries; diagnostics supply chart membership and triangle stretch. No new geometry audit is inferred.</text>']
    titles = ("Chart identities", "Normalized-UV stretch (detail zoom)") if report else ("UV face boundaries (no chart diagnostics)", "Stretch unavailable (no diagnostics)")
    for panel, title in enumerate(titles):
        left = 40 + panel * 710
        plot_lo, plot_hi, plot_span = lo, hi, span
        if panel == 1:
            actual_lo = [min(p[k] for p in points) for k in range(2)]
            actual_hi = [max(p[k] for p in points) for k in range(2)]
            plot_span = max(max(actual_hi[k] - actual_lo[k] for k in range(2)), 1e-12) * 1.08
            plot_lo = [(actual_lo[k] + actual_hi[k] - plot_span) * 0.5 for k in range(2)]
            plot_hi = [p + plot_span for p in plot_lo]
        svg.append(f'<text x="{left}" y="95" font-size="17">{title}</text>')
        def position(point):
            return [left + (point[0] - plot_lo[0]) / plot_span * size, top + size - (point[1] - plot_lo[1]) / plot_span * size]
        svg.append(f'<defs><clipPath id="plot-{panel}"><rect x="{left}" y="{top}" width="{size}" height="{size}"/></clipPath></defs><rect x="{left}" y="{top}" width="{size}" height="{size}" fill="#1e293b" stroke="#475569"/><g clip-path="url(#plot-{panel})">')
        tile = [position([0, 0]), position([1, 1])]
        svg.append(f'<rect x="{tile[0][0]}" y="{tile[1][1]}" width="{size/plot_span}" height="{size/plot_span}" fill="#1e293b" stroke="#94a3b8" stroke-width="2"/>')
        for face_id, rings in polygons:
            chart = face_chart.get(face_id, 0)
            ratio = max(face_ratios.get(face_id, [1.0]))
            hue = (chart * 0.61803398875) % 1.0 if panel == 0 else (1.0 - min(1.0, math.log2(max(1.0, ratio)) / 3.0)) * 0.55
            rgb = colorsys.hsv_to_rgb(hue, 0.65, 0.9)
            color = '#%02x%02x%02x' % tuple(round(v * 255) for v in rgb)
            if report is None or panel == 1 and face_id not in face_ratios:
                color = "#64748b"
            path = " ".join("M " + " L ".join(f"{x:.4f},{y:.4f}" for x, y in map(position, ring)) + " Z" for ring in rings)
            svg.append(f'<path d="{path}" fill="{color}" fill-rule="evenodd" fill-opacity="0.8" stroke="#0b1220" stroke-width="0.65"><title>{html.escape(f"face {face_id}; chart {chart}; worst stretch ratio {ratio:.6g}")}</title></path>')
        svg.append("</g>")
        svg.append(f'<text x="{left}" y="{top+size+28}" class="small">UV extent: [{plot_lo[0]:.4g}, {plot_lo[1]:.4g}] to [{plot_hi[0]:.4g}, {plot_hi[1]:.4g}] · square outline is the unit tile</text>')
    if report:
        ratios = [t["stretch_max"] / t["stretch_min"] for t in report["triangles"] if t.get("stretch_min") and t.get("stretch_max") is not None]
        mean = sum(ratios) / len(ratios) if ratios else 0
        text = f'{len(report["charts"])} charts · {len(report["triangles"])} triangles · {len(report["overlaps"])} reported overlaps · mean stretch ratio {mean:.6g} · density {report["density_min"]:.6g}–{report["density_max"]:.6g} px/unit'
        svg.append(f'<text x="36" y="790" font-size="15">{html.escape(text)}</text>')
    svg.append('<text x="36" y="820" class="small">Hover a face for its ID/chart/stretch. Stretch is a singular-value ratio: 1 is isotropic; hues reach red at ratio 8 or above.</text></svg>')
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text("\n".join(svg))


if __name__ == "__main__":
    main()
