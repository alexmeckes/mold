"""Render anonymous columns of submitted OBJ triangles with a common camera."""
import argparse
import sys
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / 'scripts'))
from render_precise_constructors import render


def triangles(path):
    vertices, faces = [], []
    for line in path.read_text().splitlines():
        fields = line.partition('#')[0].split()
        if fields[:1] == ['v']:
            vertices.append([float(v) for v in fields[1:4]])
        if fields[:1] == ['f']:
            if len(fields) != 4:
                raise ValueError('Expected triangulated OBJ')
            ids = [int(v.split('/')[0]) for v in fields[1:]]
            faces.append([vertices[i-1 if i > 0 else i] for i in ids])
    return np.array(faces)


def paired(left, right, output):
    sheet = Image.new('RGB', (1000, 792), 'white')
    labels = ImageDraw.Draw(sheet)
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        for column, source in enumerate([left, right]):
            labels.text((column * 500 + 16, 10), f'Submission {chr(65 + column)}', fill='black')
            for row, part in enumerate(['body', 'lid']):
                y = 34 + row * 379
                labels.text((column * 500 + 16, y), part.capitalize(), fill='black')
                obj = source / (part + '.obj')
                if not obj.exists():
                    labels.text((column * 500 + 16, y+50), 'No submitted geometry', fill='black')
                    continue
                tile = Path(tmp) / 'tile.png'
                render(triangles(obj), tile, [.48,-.72,.95], [0,0,.015 if row == 0 else .031], .114)
                with Image.open(tile) as img:
                    sheet.paste(img.resize((480,360), Image.Resampling.LANCZOS), (column*500+10,y+16))
    sheet.save(output)


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    for name in ['left','right','out']:
        p.add_argument('--'+name, type=Path, required=True)
    args = p.parse_args()
    paired(args.left, args.right, args.out)
