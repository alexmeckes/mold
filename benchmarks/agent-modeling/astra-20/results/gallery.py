"""Render the two sets of independently reopened revised meshes as paired clay views."""
import argparse
import json
from pathlib import Path
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parents[3] / "sdk/python"))
from briefs import batch
from grade import physical
from mesh_visual_review import _output, _project, _render


def clay(mesh):
    a,b,c = mesh.t.transpose(1,0,2)
    normals = np.cross(b-a, c-a)
    normals /= np.linalg.norm(normals, axis=1)[:,None]
    return {"xyz":mesh.v, "tri":mesh.f, "edges":set(),
            "normals":np.repeat(normals[:,None,:], 3, axis=1),
            "factors":np.tile([.23,.44,.59,.13,.58], (len(mesh.f),1)),
            "face_slots":np.arange(len(mesh.f))}


def render(root, out):
    directory = _output(out, 0, 360)
    width, height = 400, 235
    image = Image.new("RGB", (4*width, 5*height), "#dae1e7")
    draw = ImageDraw.Draw(image)
    try:
        heading = ImageFont.truetype("Arial Bold.ttf", 17)
        label = ImageFont.truetype("Arial.ttf", 14)
    except OSError:
        heading = label = ImageFont.load_default()
    for group in range(1,5):
        folder = root / f"graded-{group}"
        blender = json.loads((folder / "blender-edit/meshes.json").read_text())
        for row,(key,brief) in enumerate(batch(group,True).items()):
            x, y = (group-1)*width, row*height
            draw.rectangle((x+1,y+1,x+width-2,y+height-2),fill="#f2f5f7")
            draw.text((x+14,y+9),brief["name"],fill="#192e44",font=heading)
            b = blender[key]
            pair = [clay(physical.Mesh.read(folder / f"kernel-edit/{key}.obj")),
                    clay(physical.Mesh(b["vertices"], b["faces"]))]
            points,basis,_ = _project(pair,(4,-6,5), 360)
            for j,(mesh,p) in enumerate(zip(pair,points)):
                tile = _render(mesh,p,basis,360)[1].resize((180,180), Image.Resampling.LANCZOS)
                image.paste(tile,(x+10+j*200,y+28))
                draw.text((x+100+j*200,y+218),["Kernel","Blender"][j],font=label,
                          fill="#48647b",anchor="mm")
    image.save(directory / "gallery.png")


if __name__ == "__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("output", type=Path)
    args=parser.parse_args()
    render(args.root, args.output)
