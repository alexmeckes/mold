#!/usr/bin/env python3
"""Regenerate all helmet UV inspection views and density summaries."""
import json
import math
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parent
OUT = ROOT / 'verified/helmet'
reviews, densities = [], []
for material in range(5):
    for channel in (0, 1):
        stem = f'uv-{material}-{channel}'
        report = json.loads((OUT / f'{stem}.json').read_text())
        subprocess.run([sys.executable, str(ROOT / 'uv-review.py'),
                        '--mesh', str(OUT / 'mesh.json'),
                        '--diagnostics', str(OUT / f'{stem}.json'),
                        '--channel', str(channel), '--output', str(OUT / f'{stem}.svg')], check=True)
        triangles = report['triangles']
        measured = []
        for chart in range(len(report['charts'])):
            selected = [t for t in triangles if t['chart'] == chart]
            density = math.sqrt(sum(t['signed_uv_area'] for t in selected) * 2048**2 /
                                sum(t['world_area'] for t in selected))
            assert abs(density / 128 - 1) < 1e-5, (material, channel, chart, density)
            measured.append(density)
        assert not report['overlaps']
        shared = dict(material=material, channel=channel, charts=len(report['charts']),
                      overlaps=len(report['overlaps']))
        reviews.append(dict(shared, triangles=len(triangles), artifact=f'{stem}.svg',
                            mean_stretch_ratio=sum(t['stretch_max'] / t['stretch_min'] for t in triangles) / len(triangles)))
        densities.append(dict(shared, chart_density_min=min(measured), chart_density_max=max(measured),
                              triangle_density_min=report['density_min'], triangle_density_max=report['density_max']))
(OUT / 'uv-review-summary.json').write_text(json.dumps(reviews, indent=2) + '\n')
(OUT / 'uv-density-summary.json').write_text(json.dumps(dict(target_pixels_per_unit=128,
    texture_size=[2048, 2048], materials=densities), indent=2) + '\n')
print('Ten UV views and density audits regenerated')
