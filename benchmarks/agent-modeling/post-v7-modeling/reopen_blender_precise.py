"""Supervisor-only native re-export without OBJ's six-decimal quantization.

Usage: blender -b native.blend --python-exit-code 1 -P THIS_FILE -- reopened.obj
Exports evaluated mesh occurrences in the current view layer (including instances
whose geometry is shown), using Blender's loop triangulation. Coordinates are
world XYZ, Z-up, in metres using scene.unit_settings.scale_length. No axis
conversion, welding, normal repair, source edits, or native save is performed.
"""
import math
from fractions import Fraction
from pathlib import Path
import sys

import bpy


def determinant_sign(matrix):
    """Exact sign of the stored affine linear transform, including mirrors."""
    a, b, c = [[Fraction(v) for v in row[:3]] for row in matrix[:3]]
    determinant = (a[0] * (b[1] * c[2] - b[2] * c[1])
                   - a[1] * (b[0] * c[2] - b[2] * c[0])
                   + a[2] * (b[0] * c[1] - b[1] * c[0]))
    if determinant == 0:
        raise ValueError('singular mesh occurrence transform')
    return 1 if determinant > 0 else -1


def export(path):
    path = Path(path).resolve()
    if path.suffix.lower() != '.obj':
        raise ValueError('output must be a new .obj file')
    if path == Path(bpy.data.filepath).resolve():
        raise ValueError('output must not replace the native artifact')
    scale = float(bpy.context.scene.unit_settings.scale_length)
    if not math.isfinite(scale) or scale <= 0:
        raise ValueError('scene unit scale must be finite and positive')
    depsgraph = bpy.context.evaluated_depsgraph_get()
    vertices = triangles = occurrences = 0
    # Exclusive creation preserves existing evidence; partial output is removed
    # on failure. The native file is never opened for writing.
    with path.open('x', encoding='ascii', newline='\n') as output:
        try:
            output.write('# evaluated native mesh; world XYZ; Z-up; units metres\n')
            output.write(f'# metres_per_blender_unit {scale:.17g}\n')
            for occurrence in depsgraph.object_instances:
                obj = occurrence.object
                if obj.type != 'MESH' or not occurrence.show_self:
                    continue
                matrix = tuple(tuple(float(v) for v in row)
                               for row in occurrence.matrix_world)
                if (any(not math.isfinite(v) for row in matrix for v in row)
                        or matrix[3] != (0., 0., 0., 1.)):
                    raise ValueError('mesh occurrence requires a finite affine matrix')
                mirrored = determinant_sign(matrix) < 0
                mesh = obj.to_mesh(preserve_all_data_layers=False, depsgraph=depsgraph)
                if mesh is None:
                    raise ValueError('evaluated mesh conversion returned no mesh')
                try:
                    mesh.calc_loop_triangles()
                    # Avoid mathutils' f32 matrix-vector multiplication: promote
                    # stored components to Python f64 before applying transforms.
                    for vertex in mesh.vertices:
                        local = tuple(float(v) for v in vertex.co)
                        world = [math.fsum([row[3]] + [row[k] * local[k]
                                                      for k in range(3)]) * scale
                                 for row in matrix[:3]]
                        if any(not math.isfinite(v) for v in world):
                            raise ValueError('nonfinite evaluated world coordinate')
                        output.write('v ' + ' '.join(format(v, '.17g') for v in world) + '\n')
                    for triangle in mesh.loop_triangles:
                        a, b, c = (vertices + int(i) + 1 for i in triangle.vertices)
                        if mirrored:
                            b, c = c, b
                        output.write(f'f {a} {b} {c}\n')
                    vertices += len(mesh.vertices)
                    triangles += len(mesh.loop_triangles)
                    occurrences += 1
                finally:
                    obj.to_mesh_clear()
            if triangles == 0:
                raise ValueError('native scene contains no evaluated mesh triangles')
        except BaseException:
            output.close()
            path.unlink()
            raise
    print(f'Precise native OBJ: {occurrences} occurrences, {vertices} vertices, '
          f'{triangles} triangles; {path}')


if __name__ == '__main__':
    args = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else []
    if len(args) != 1:
        raise SystemExit('expected -- NEW_OUTPUT.obj')
    export(args[0])
