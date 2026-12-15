"""Serialize the same indexed positions and face loops into editable Blender meshes."""
import json
from pathlib import Path
import sys

import bpy

root = Path(sys.argv[sys.argv.index("--")+1])
for filename, data in json.loads((root/"positions.json").read_text()).items():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    mesh = bpy.data.meshes.new(Path(filename).stem)
    mesh.from_pydata(data["points"], [], data["faces"])
    mesh.update()
    obj = bpy.data.objects.new(mesh.name, mesh)
    bpy.context.collection.objects.link(obj)
    for name, indices in data["groups"].items():
        obj.vertex_groups.new(name=name).add(indices, 1.0, 'REPLACE')
    bpy.ops.wm.save_as_mainfile(filepath=str(root/filename))
