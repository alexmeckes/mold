#!/usr/bin/env python3
"""Real Blender operators for the bounded composition comparison, no kernel math."""
import json
import math
from pathlib import Path
import sys

import bmesh
import bpy
from mathutils import Vector


def record(bm):
    bm.verts.index_update()
    uv = bm.loops.layers.uv.get('UVMap')
    color = bm.loops.layers.float_color.get('Color')
    crease = bm.edges.layers.float.get('crease_edge')
    return dict(vertices=[list(v.co) for v in bm.verts],
                edges=[dict(vertices=[v.index for v in e.verts], seam=e.seam,
                            crease=e[crease] if crease else 0.) for e in bm.edges],
                faces=[dict(vertices=[v.index for v in f.verts],
                            uv0=[list(l[uv].uv) for l in f.loops] if uv else None,
                            uv1=None, colors=[list(l[color]) for l in f.loops] if color else None,
                            material=f.material_index, smooth=f.smooth)
                       for f in bm.faces],
                triangles=[[l.vert.index for l in t] for t in bm.calc_loop_triangles()])


def run(case, out):
    bpy.ops.object.select_all(action='SELECT')
    bpy.ops.object.delete(use_global=False)
    scale, quarter = case['scale'], case['quarter_turn']
    def local(p):
        return [p[1], -p[0], p[2]] if quarter else list(p)
    bm = bmesh.new()
    verts = [bm.verts.new(p) for p in case['points']]
    uv = bm.loops.layers.uv.new('UVMap')
    color = bm.loops.layers.float_color.new('Color')
    for ring in case['faces']:
        f = bm.faces.new([verts[i] for i in ring])
        f.material_index = 0
        for l in f.loops:
            p = local(l.vert.co)
            l[uv].uv = [(p[0] / scale + 1) / 2, (p[1] / scale + 3) / 6]
            l[color] = (0.25, 0.5, 0.75, 1)
    bm.normal_update()
    stages = {}
    def snapshot(name):
        bm.normal_update()
        stages[name] = record(bm)
        (out / (name+'.json')).write_text(json.dumps(stages[name], indent=2)+'\n')
    snapshot('source')
    bmesh.ops.bisect_plane(bm, geom=list(bm.verts)+list(bm.edges)+list(bm.faces),
                          plane_co=case['cut_point'], plane_no=case['cut_normal'],
                          dist=1e-7*scale, clear_inner=False, clear_outer=False)
    snapshot('cut')
    ridge = [e for e in bm.edges if all(abs(local(v.co)[0]) < scale*1e-6 and abs(v.co.z) < scale*1e-6 for v in e.verts)]
    assert len(ridge) == 5, len(ridge)
    bmesh.ops.bevel(bm, geom=ridge, offset=0.125*scale, segments=2, profile=0.5,
                    affect='EDGES', clamp_overlap=False)
    snapshot('bevel_full')
    assert len(bm.faces)==20 and len(bm.verts)==30
    removed = [f for f in bm.faces if any(abs(local(v.co)[1]) > 2*scale+scale*1e-6 for v in f.verts)]
    assert len(removed)==8, len(removed)
    bmesh.ops.delete(bm, geom=removed, context='FACES')
    snapshot('bevel_trim')
    thickness = 0.0625*scale
    direction = Vector((0, 0, 1))
    bmesh.ops.translate(bm, verts=list(bm.verts), vec=-direction*thickness/2)
    result = bmesh.ops.extrude_face_region(bm, geom=list(bm.faces), use_keep_orig=True)
    fresh = [v for v in result['geom'] if isinstance(v, bmesh.types.BMVert)]
    bmesh.ops.translate(bm, verts=fresh, vec=direction*thickness)
    snapshot('shell')
    mesh = bpy.data.meshes.new('composition')
    bm.to_mesh(mesh)
    obj = bpy.data.objects.new('Composition', mesh)
    bpy.context.collection.objects.link(obj)
    bpy.context.view_layer.objects.active = obj
    obj.select_set(True)
    origin = bpy.data.objects.new('Bend origin', None)
    bpy.context.collection.objects.link(origin)
    origin.location = (0, 0, -0.5*scale)
    modifier = obj.modifiers.new('Native bend', 'SIMPLE_DEFORM')
    modifier.deform_method = 'BEND'
    modifier.deform_axis = 'Y'
    modifier.origin = origin
    # Blender's Y bend has opposite curvature sign and normalizes by source Z
    # extent. Set its native angle to the same authored curvature (20deg/2s).
    extent = max(v.co.z for v in bm.verts)-min(v.co.z for v in bm.verts)
    modifier.angle = -math.radians(20)*extent/(2*scale)
    def evaluated(name):
        nonlocal bm
        bpy.context.view_layer.update()
        evaluated = obj.evaluated_get(bpy.context.evaluated_depsgraph_get())
        value = evaluated.to_mesh(preserve_all_data_layers=True, depsgraph=bpy.context.evaluated_depsgraph_get())
        bm.free()
        bm = bmesh.new()
        bm.from_mesh(value)
        snapshot(name)
        evaluated.to_mesh_clear()
    evaluated('bend')
    modifier = obj.modifiers.new('Native Catmull-Clark', 'SUBSURF')
    modifier.subdivision_type = 'CATMULL_CLARK'
    modifier.levels = modifier.render_levels = 1
    # Compare one finite Catmull-Clark pass, not OpenSubdiv limit projection.
    modifier.use_limit_surface = False
    evaluated('subdivision')
    bpy.ops.wm.save_as_mainfile(filepath=str(out/'native.blend'))
    bm.free()
    return dict(version=bpy.app.version_string, stages=list(stages),
                operators=['bmesh.ops.bisect_plane', 'bmesh.ops.bevel',
                           'bmesh.ops.delete (matching endband exclusion)',
                           'bmesh.ops.extrude_face_region(use_keep_orig=True)',
                           'bmesh.ops.translate', 'SimpleDeform BEND Y', 'Subdivision CATMULL_CLARK'],
                semantics='directional extrusion, not Solidify normal-offset equivalence',
                complete_endpoint_snapshot='bevel_full.json includes every native bevel face before optional shared-interior deletion')


def main():
    args=sys.argv[sys.argv.index('--')+1:]
    source,out=Path(args[0]),Path(args[1])
    out.mkdir(parents=True,exist_ok=False)
    summary=run(json.loads(source.read_text()),out)
    (out/'summary.json').write_text(json.dumps(summary,indent=2)+'\n')

if __name__=='__main__':
    main()
