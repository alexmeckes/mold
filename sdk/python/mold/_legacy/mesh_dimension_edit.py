"""Guarded named edits to an ordinary drawing and its independent saved target."""
from pathlib import Path
from tempfile import TemporaryDirectory

from .mesh_author import revise, _surface_geometry
from .mesh_box_material import _require_box_material_change
from .mesh_delivery import _hash
from .mesh_dimension_policy import read_saved_dimension_target, retained_dimension_policy
from .mesh_export_checks import check_export, _section_verification_checks
from .mesh_kernel import Client
from .mesh_measure import measure
from .mesh_parameter_guard import parameter_value, check_parameter_expectations
from .mesh_program import ProgramDocument
from .mesh_source_edit import _equal


def edit_dimension(source, *, name, expected, value, binary, reference=False, out='.'):
    """Audit the complete original drawing, then revise one guarded named value.

    Independent target and native parameter must both retain the exact old value,
    including signed zero. Existing native bounds and unchanged quality policies
    govern the edit. Delivery uses ordinary revise's full-history verification.
    """
    return edit_dimensions(source, changes=[(name, expected, value)], binary=binary,
                           reference=reference, out=out)


def edit_dimensions(source, *, changes, binary, reference=False, out='.'):
    """Apply (name, expected, new) triples together after auditing the original drawing."""
    if not isinstance(changes, (list, tuple)) or not 1 <= len(changes) <= 64:
        raise ValueError('Supply 1 to 64 named drawing changes')
    original_values, new_values = {}, {}
    for change in changes:
        if not isinstance(change, (list, tuple)) or len(change) != 3:
            raise ValueError('Each change requires a name, expected value and new value')
        name, expected, value = change
        if type(name) is not str or not 1 <= len(name) <= 128:
            raise ValueError('Dimension name must contain 1 to 128 characters')
        if name in original_values:
            raise ValueError('Duplicate dimension name: ' + name)
        expected, value = parameter_value(expected), parameter_value(value)
        if _equal(float(expected), float(value)):
            raise ValueError('Dimension edit must change its original value')
        original_values[name] = expected
        new_values[name] = value
    source = Path(source).resolve(strict=True)
    source_hash = _hash(source)
    with Client(binary, reference=reference) as client:
        document = ProgramDocument(client)
        original = document.load(source)
        target = read_saved_dimension_target(client, original)['target']
        target, policy = retained_dimension_policy(target)
        dimensions = target.get('dimensions', {})
        for name, expected in original_values.items():
            if name not in dimensions:
                raise ValueError('Unknown saved drawing dimension: ' + name)
            if not _equal(float(parameter_value(dimensions[name])), float(expected)):
                raise ValueError('Saved drawing dimension does not match expected value: ' + name)
        check_parameter_expectations(original.get('program'), original_values)
        if target.get('kind') == 'indexed_cage':
            from .mesh_drawing import _drawing_program
            from .mesh_indexed import _retained_program
            program = original.get('program') or {}
            declared = program.get('parameters', {})
            bounds = {name: {key: parameter[key] for key in ('min', 'max')}
                      for name, parameter in declared.items()}
            drawn = _drawing_program(target, bounds).program()
            if not _equal(_retained_program(program), _retained_program(drawn)):
                raise ValueError('Complete indexed source disagrees with the saved drawing')
        box_drawing = target.get('kind') in ('box_union', 'box_difference')
        if box_drawing:
            # Every control used by the represented comparison must describe
            # the actual native source, including unchanged internal operands.
            check_parameter_expectations(original.get('program'), dimensions)
        measure(client, policy['checks'], snapshot=original, metres_per_model_unit=1.0)
        with TemporaryDirectory(prefix='dimension-original-') as scratch:
            obj = Path(scratch)/'original.obj'
            document.export_obj(obj)
            export_checks = _section_verification_checks(policy['export_checks'], target)
            check_export(obj, export_checks, mesh=original['mesh'], scale=1.0)
            surface = _surface_geometry(obj)
        if box_drawing:
            _require_box_material_change(target, new_values)
        if _hash(source) != source_hash:
            raise ValueError('Source changed during original drawing audit')
    return revise(source, new_values, expected_parameters=original_values,
                  binary=binary, reference=reference, out=out, verify=True, receipt=True,
                  use_saved_target=True, target_values=new_values,
                  expected_source_sha256=source_hash, _original_surface=surface)
