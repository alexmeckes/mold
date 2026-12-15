"""Run inside factory-startup Blender with script execution disabled."""
import json
from pathlib import Path
import sys

import bpy

source, out = map(Path, sys.argv[sys.argv.index("--") + 1:])
results = {}
for filename in sorted(source.glob("*.blend")):
    try:
        bpy.ops.wm.open_mainfile(filepath=str(filename), load_ui=False, use_scripts=False)
        objects = [obj for obj in bpy.context.scene.objects if obj.type == "MESH"]
        if len(objects) != 1:
            raise ValueError("expected one mesh object")
        obj, = objects
        evaluated = obj.evaluated_get(bpy.context.evaluated_depsgraph_get())
        mesh = evaluated.data
        mesh.calc_loop_triangles()
        results[filename.stem] = dict(
            vertices=[list(evaluated.matrix_world @ v.co) for v in mesh.vertices],
            faces=[list(t.vertices) for t in mesh.loop_triangles],
            identity=[obj.name, obj.data.name],
            connectivity=[list(p.vertices) for p in obj.data.polygons])
    except Exception as exc:
        results[filename.stem] = {"error": str(exc)}
with out.open("x") as stream:
    json.dump(results, stream, allow_nan=False)
