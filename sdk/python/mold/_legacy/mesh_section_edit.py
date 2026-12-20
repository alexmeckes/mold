"""Guarded literal rectangular-section edits on retained native drawings."""
from copy import deepcopy
from pathlib import Path
from tempfile import TemporaryDirectory

from .mesh_cage_edit import _f32
from .mesh_delivery import _hash
from .mesh_dimension_policy import read_saved_dimension_target, retained_dimension_policy, _resolve_dimensions
from .mesh_drawing import _drawing_program
from .mesh_export_checks import check_export, _section_verification_checks
from .mesh_kernel import Client
from .mesh_measure import measure
from .mesh_parameter_guard import check_parameter_expectations, parameter_value
from .mesh_plane_profile_edit import _numeric_fields
from .mesh_source_edit import ProgramSourceDocument, _equal, patch_source

_FIELDS = ('station', 'min-u', 'min-v', 'max-u', 'max-v')


def edit_section_dimension(source, *, station, field, expected, value, binary,
                           out='.', reference=False):
    """Change one literal at an exact world station; retain all other source fields.

    Bound coordinates require edit_dimension. Both original and revised complete
    drawings pass their independent policies and native source guards. Saved Y
    sections use reversed native profile order, with unchanged world coordinates.
    """
    if field not in _FIELDS:
        raise ValueError('Choose station, min-u, min-v, max-u or max-v')
    station, expected, value = (float(parameter_value(n)) for n in (station, expected, value))
    if _equal(expected, value) or _f32(expected) == _f32(value):
        raise ValueError('The section edit must change a represented coordinate')
    source = Path(source).resolve(strict=True)
    source_hash = _hash(source)
    with Client(binary, reference=reference) as client:
        document = ProgramSourceDocument(client)
        snapshot = document.load(source)
        target = read_saved_dimension_target(client, snapshot)['target']
        if target.get('kind') != 'rectangular_sections':
            raise ValueError('A saved rectangular_sections drawing is required')
        target, policy = retained_dimension_policy(target)
        program = snapshot.get('program') or {}
        declared = program.get('parameters', {})
        dimensions = target.get('dimensions', {})
        check_parameter_expectations(program, dimensions)
        if declared.keys() != dimensions.keys():
            raise ValueError('The native parameters disagree with the saved drawing')
        bounds = {name: {key: declared[name][key] for key in ('min', 'max')}
                  for name in dimensions}
        drawn = _drawing_program(target, bounds).program()
        if not _equal(_numeric_fields(program), _numeric_fields(drawn)):
            raise ValueError('The complete native section bindings disagree with the saved drawing')
        resolved = deepcopy(target)
        _resolve_dimensions(resolved, {'sections'}, dimensions, None)
        matches = [i for i, row in enumerate(resolved['sections'])
                   if _equal(float(row['station']), station)]
        if len(matches) != 1:
            raise ValueError('Expected one authored section matching the exact world station')
        index = matches[0]
        row = target['sections'][index]
        key, coordinate = (field, None) if field == 'station' else (field[:3], 'uv'.index(field[-1]))
        old = row[key] if coordinate is None else row[key][coordinate]
        if isinstance(old, dict):
            raise ValueError('Use a named dimension edit for a bound section coordinate')
        if not _equal(float(parameter_value(old)), expected):
            raise ValueError('Expected value does not match the original literal section coordinate')
        count = len(target['sections'])
        native_index = count-1-index if target['axis'] == 'Y' else index
        if coordinate is None:
            step = program['steps'][-1]
            path = ['action', 'sections', native_index, 'origin', 'XYZ'.index(target['axis'])]
            row[key] = value
            paths = [path]
        else:
            step = program['steps'][native_index]
            corners = {('min',0):(0,3), ('min',1):(0,1),
                       ('max',0):(1,2), ('max',1):(2,3)}[(key,coordinate)]
            paths = [['action','outer','points',corner,coordinate] for corner in corners]
            row[key][coordinate] = value
        # Validate the revised target before publication or output creation.
        retained_dimension_policy(target)
        patches = []
        for path in paths:
            native = step
            for part in path:
                native = native[part]
            if isinstance(native, dict) or not _equal(float(parameter_value(native)), expected):
                raise ValueError('The native literal section coordinate disagrees with the drawing')
            patches.append(dict(step=step['name'], path=path, expected=native, value=value))
        measure(client, policy['checks'], snapshot=snapshot, metres_per_model_unit=1.0)
        with TemporaryDirectory(prefix='section-original-') as scratch:
            obj = Path(scratch)/'original.obj'
            document.export_obj(obj)
            check_export(obj, _section_verification_checks(policy['export_checks'], target),
                         mesh=snapshot['mesh'], scale=1.0)
        if _hash(source) != source_hash:
            raise ValueError('Source changed during original section audit')
    return patch_source(source, patches, binary=binary, out=out, reference=reference,
                        verify=True, receipt=True, dimension_policy=target,
                        expected_source_sha256=source_hash)
