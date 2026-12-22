"""Edit an authored XY corner of a solid between two retained planes."""
from pathlib import Path
from tempfile import TemporaryDirectory

from .mesh_cage_edit import _f32, _replacement, _resolve
from .mesh_delivery import _hash
from .mesh_dimension_policy import read_saved_dimension_target, retained_dimension_policy
from .mesh_drawing import _drawing_program
from .mesh_export_checks import check_export
from .mesh_kernel import Client
from .mesh_measure import measure
from .mesh_parameter_guard import check_parameter_expectations, parameter_value
from .mesh_prism_edit import _pair
from .mesh_source_edit import ProgramSourceDocument, _equal, patch_source


def _numeric_fields(value):
    """Compare SDK numbers with native typed numbers, retaining the sign of zero."""
    if type(value) in (int, float):
        return float(parameter_value(value))
    if isinstance(value, dict):
        return {key: _numeric_fields(child) for key, child in value.items()}
    if isinstance(value, list):
        return [_numeric_fields(child) for child in value]
    return value


def edit_profile_corner(source, *, loop, index, expected, value, binary, out='.',
                        reference=False, local_offset=False):
    """Move one XY corner. Opt in to adjust a bound coordinate's local offset."""
    if type(local_offset) is not bool:
        raise ValueError('local_offset requires a boolean')
    if type(loop) is not str or not loop or type(index) is not int or not 0 <= index < 64:
        raise ValueError('Select outer or an exact hole name and an authored index in 0..63')
    expected, value = _pair(expected), _pair(value)
    source = Path(source).resolve(strict=True)
    source_hash = _hash(source)
    with Client(binary, reference=reference) as client:
        doc = ProgramSourceDocument(client)
        snapshot = doc.load(source)
        target = read_saved_dimension_target(client, snapshot)['target']
        if target.get('kind') != 'plane_capped_profile':
            raise ValueError('A saved plane_capped_profile drawing is required')
        target, policy = retained_dimension_policy(target)
        program = snapshot.get('program') or {}
        steps = program.get('steps', [])
        if len(steps) != 1 or steps[0]['action']['kind'] != 'plane_capped_profile':
            raise ValueError('A single retained plane_capped_profile step is required')
        # Verify the complete source drawing, including affine bindings on other
        # corners and the plane coefficients. Preserve the original native step name.
        parameters = program['parameters']
        check_parameter_expectations(program, target.get('dimensions', {}))
        bounds = {name: {key: parameters[name][key] for key in ('min', 'max')}
                  for name in target.get('dimensions', {})}
        drawn = _drawing_program(target, bounds).program()['steps'][0]['action']
        action = steps[0]['action']
        if not _equal(_numeric_fields(action), _numeric_fields(drawn)):
            raise ValueError('The retained profile or plane bindings disagree with the saved drawing')
        if loop == 'outer':
            path, points = ['outer'], target['outer']
        else:
            holes = target.get('holes', [])
            matches = [i for i, hole in enumerate(holes) if hole['name'] == loop]
            if len(matches) != 1:
                raise ValueError('Unknown or ambiguous hole name')
            hole = matches[0]
            path, points = ['holes', hole, 'points'], holes[hole]['points']
        if index >= len(points):
            raise ValueError('Corner index is outside the selected loop')
        native = action['params']
        for field in path:
            native = native[field]
        corner = native[index]
        if not _equal([_resolve(v, parameters) for v in corner], expected):
            raise ValueError('Expected XY does not match the original corner')
        patches = []
        for axis, (old, new) in enumerate(zip(expected, value)):
            if _equal(old, new):
                continue
            if _f32(old) == _f32(new):
                raise ValueError('Requested corner change vanishes at represented XY precision')
            field_path = ['action', 'params', *path, index, axis]
            original = corner[axis]
            if isinstance(original, dict):
                if not local_offset:
                    raise ValueError('Use a named dimension edit or opt in to a local offset')
                replacement = _replacement(original, parameters, old, new)
                if not _equal(_resolve(replacement, parameters), new):
                    raise ValueError('Local offset cannot represent the requested coordinate exactly')
                # Native typed Scalars have an explicit offset. Preserve any
                # omitted scale in the authored drawing while patching one leaf.
                points[index][axis]['offset'] = replacement['offset']
                field_path.append('offset')
                original, new = original['offset'], replacement['offset']
            else:
                points[index][axis] = new
            patches.append(dict(step=steps[0]['name'], path=field_path,
                                expected=original, value=new))
        if not patches:
            raise ValueError('The corner edit must change a represented coordinate')
        measure(client, policy['checks'], snapshot=snapshot, metres_per_model_unit=1.0)
        with TemporaryDirectory(prefix='profile-corner-') as scratch:
            obj = Path(scratch)/'original.obj'
            doc.export_obj(obj)
            check_export(obj, policy['export_checks'], mesh=snapshot['mesh'], scale=1.0)
    return patch_source(source, patches, binary=binary, reference=reference, out=out,
                        verify=True, receipt=True, dimension_policy=target,
                        expected_source_sha256=source_hash)
