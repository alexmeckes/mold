#!/usr/bin/env python3
"""Run fixture-native BMesh operators in a private background Blender process."""
import json
from pathlib import Path
import sys
import traceback

import bmesh
import bpy
from mathutils import Vector


def save(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n")


def mesh_record(bm, layers):
    bm.verts.index_update()
    bm.faces.index_update()
    return dict(
        vertices=[list(v.co) for v in bm.verts],
        edges=[dict(vertices=[v.index for v in e.verts], seam=e.seam,
                    crease=e[layers['crease']]) for e in bm.edges],
        faces=[dict(vertices=[v.index for v in f.verts],
                    uv0=[list(loop[layers['uv0']].uv) for loop in f.loops],
                    uv1=[list(loop[layers['uv1']].uv) for loop in f.loops],
                    colors=[list(loop[layers['color']]) for loop in f.loops],
                    material=f.material_index, smooth=f.smooth)
               for f in bm.faces],
        triangles=[[loop.vert.index for loop in triangle]
                   for triangle in bm.calc_loop_triangles()],
    )


def run(fixture, fields):
    bm = bmesh.new()
    try:
        verts = [bm.verts.new(point) for point in fixture['points']]
        layers = dict(uv0=bm.loops.layers.uv.new('UVMap'),
                      uv1=bm.loops.layers.uv.new('UV1'),
                      color=bm.loops.layers.float_color.new('Color'),
                      crease=bm.edges.layers.float.new('crease_edge'))
        faces = []
        for index, indices in enumerate(fixture['faces']):
            face = bm.faces.new([verts[i] for i in indices])
            face.material_index = fields['material']
            face.smooth = fields['smooth']
            for corner, loop in enumerate(face.loops):
                point = fixture['points'][indices[corner]]
                uv = fixture.get('uv0', [])[index][corner] if 'uv0' in fixture else point[:2]
                loop[layers['uv0']].uv = uv
                loop[layers['uv1']].uv = point[:2]
                loop[layers['color']] = fields['color']
            faces.append(face)
        # Reproduce the kernel setup's explicit chart discontinuity seams.
        for edge in bm.edges:
            charts = []
            for loop in edge.link_loops:
                chart = {}
                for corner in [loop, loop.link_loop_next]:
                    chart[corner.vert] = (tuple(corner[layers['uv0']].uv), tuple(corner[layers['uv1']].uv))
                charts.append(chart)
            edge.seam = len(charts) == 2 and charts[0] != charts[1]
        bm.normal_update()
        source = mesh_record(bm, layers)
        operation = fixture['operation']
        kind = operation['kind']
        if kind == 'subdivide_faces':
            bmesh.ops.subdivide_edges(bm, edges=list(bm.edges),
                                      cuts=operation['segments'] - 1,
                                      smooth=0., use_grid_fill=True)
        elif kind == 'inset_faces_individual':
            bmesh.ops.inset_individual(bm, faces=faces, thickness=operation['distance'],
                                      depth=0., use_even_offset=True,
                                      use_relative_offset=False, use_interpolate=True)
        elif kind == 'extrude_faces_individual':
            result = bmesh.ops.extrude_discrete_faces(bm, faces=faces,
                                                     use_normal_flip=False,
                                                     use_select_history=False)
            for cap in result['faces']:
                normal = cap.normal.copy()
                center = cap.calc_center_median()
                for vertex in cap.verts:
                    vertex.co = center + (vertex.co-center)*operation['scale'] + normal*operation['distance']
        elif kind == 'dissolve_vertices':
            bmesh.ops.dissolve_verts(bm, verts=[verts[i] for i in operation['vertex_indices']],
                                    use_face_split=False, use_boundary_tear=False)
        elif kind == 'dissolve_edges_region':
            edges = [bm.edges.get((verts[a], verts[b])) for a, b in operation['edge_indices']]
            assert all(edge is not None for edge in edges)
            bmesh.ops.dissolve_edges(bm, edges=edges, use_verts=False, use_face_split=False)
        elif kind == 'dissolve_faces':
            bmesh.ops.dissolve_faces(bm, faces=faces, use_verts=False)
        elif kind == 'knife_path':
            assert operation['points'] == [[0, 1, 0], [4, 1, 0]], 'bounded straight baseline only'
            bmesh.ops.bisect_plane(bm, geom=list(bm.verts)+list(bm.edges)+list(bm.faces),
                                   dist=1e-7, plane_co=Vector((0., 1., 0.)),
                                   plane_no=Vector((0., 1., 0.)),
                                   use_snap_center=False, clear_inner=False, clear_outer=False)
        else:
            raise AssertionError(kind)
        bm.normal_update()
        return dict(status='pass', source=source, result=mesh_record(bm, layers),
                    baseline=fixture['baseline'])
    finally:
        bm.free()


def main():
    args = sys.argv[sys.argv.index('--')+1:]
    fixture_path, output_path = map(Path, args)
    assert not output_path.exists(), output_path
    payload = json.loads(fixture_path.read_text())
    report = dict(status='running', blender=dict(version=bpy.app.version_string,
                  build_hash=bpy.app.build_hash.decode(), background=bpy.app.background), fixtures={})
    save(output_path, report)
    try:
        assert bpy.app.background, 'Worker requires private background execution'
        for fixture in payload['fixtures']:
            report['fixtures'][fixture['name']] = run(fixture, payload['fields'])
            save(output_path, report)
        report['status'] = 'pass'
    except Exception as error:
        report.update(status='fail', error=str(error), traceback=traceback.format_exc())
        raise
    finally:
        save(output_path, report)


if __name__ == '__main__':
    main()
