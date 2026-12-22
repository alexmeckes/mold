"""Guarded corner edits for saved ordinary Polygon prism drawings."""
from copy import deepcopy
import json
from pathlib import Path
import tempfile

from .mesh_delivery import _hash
from .mesh_dimension_policy import read_saved_dimension_target, retained_dimension_policy, _resolve_dimensions
from .mesh_export_checks import check_export
from .mesh_kernel import Client
from .mesh_measure import measure
from .mesh_parameter_guard import parameter_value
from .mesh_solid import Plane, Polygon, Sketch, SolidProgram
from .mesh_source_edit import ProgramSourceDocument, _equal, patch_source


def _number(value):
    if type(value) not in (int, float):
        raise ValueError('Corner coordinates require finite literal numbers')
    return float(parameter_value(value))


def _pair(value):
    if not isinstance(value, (tuple, list)) or len(value) != 2:
        raise ValueError('Corner requires a UV pair')
    return [_number(x) for x in value]


def _resolve(value, parameters):
    if type(value) is dict:
        if 'parameter' in value:
            if value.keys() - {'parameter', 'scale', 'offset'} or value['parameter'] not in parameters:
                raise ValueError('Unsupported native Scalar binding')
            number = parameters[value['parameter']]['value']
            return _number(number * value.get('scale', 1.0) + value.get('offset', 0.0))
        return {key: _resolve(child, parameters) for key, child in value.items()}
    if type(value) is list:
        return [_resolve(child, parameters) for child in value]
    return value


def _compatible(program, target):
    """Recognize only the SDK's four-step, principal-frame Polygon extrusion."""
    steps = program.get('steps', [])
    if len(steps) != 4:
        raise ValueError('A standard four-step Polygon extrusion is required')
    names = [step.get('name') for step in steps]
    if any(type(name) is not str for name in names) or len(set(names)) != 4:
        raise ValueError('Polygon extrusion requires unique named steps')
    section, appended, placed, body = names
    expected = (SolidProgram().sketch(section, Sketch(Polygon(target['outline'])))
                .extrude(body, section, target['height'],
                         plane=getattr(Plane, target.get('plane', 'xy'))(target.get('origin', [0, 0, 0]))))
    expected_steps = expected.program()['steps']
    # Standard helper names are implementation details, not numeric entity IDs.
    remap = {body+'__profile': appended, body+'__plane': placed}
    for step in expected_steps:
        step['name'] = remap.get(step['name'], step['name'])
        action = step['action']
        def rename(node):
            if type(node) is dict:
                for key, child in node.items():
                    if key == 'step' and type(child) is str:
                        node[key] = remap.get(child, child)
                    else:
                        rename(child)
            elif type(node) in (list, tuple):
                for child in node:
                    rename(child)
        rename(action)
    # Serialize tuples in the builder to the native JSON array representation.
    expected_steps = json.loads(json.dumps(expected_steps))
    if _resolve(steps, program.get('parameters', {})) != expected_steps:
        raise ValueError('Native Polygon, frame or height does not match the saved drawing')
    return steps[0]


def edit_prism_corner(source, *, index, expected, value, binary, out='.', reference=False):
    """Edit one literal UV corner and its current independent simple_prism target.

    The original native export must pass its retained independent target first.
    The new delivery includes full history, fresh-process verification and receipt.
    Source and existing output files are never replaced.
    """
    if type(index) is not int or not 0 <= index < 64:
        raise ValueError('Corner index must be an integer in 0..63')
    expected, value = _pair(expected), _pair(value)
    if expected == value:
        raise ValueError('Corner edit must change the original UV pair')
    source = Path(source).resolve(strict=True)
    source_hash = _hash(source)
    with Client(binary, reference=reference) as client:
        document = ProgramSourceDocument(client)
        original = document.load(source)
        target = read_saved_dimension_target(client, original)['target']
        target, policy = retained_dimension_policy(target)
        if target['kind'] != 'simple_prism':
            raise ValueError('A saved simple_prism drawing is required')
        if index >= len(target['outline']):
            raise ValueError('Corner index is outside the saved outline')
        # Guard authored literals before resolving any independent bindings.
        target_point = _pair(target['outline'][index])
        if not _equal(target_point, expected):
            raise ValueError('Original drawing corner does not match expected UV pair')
        resolved = deepcopy(target)
        _resolve_dimensions(resolved, {'outline', 'height', 'origin'}, target.get('dimensions', {}), None)
        step = _compatible(original.get('program', {}), resolved)
        native_point = step['action']['outer']['points'][index]
        if not _equal(_pair(native_point), expected):
            raise ValueError('Original native corner does not match expected UV pair')
        measure(client, policy['checks'], snapshot=original, metres_per_model_unit=1.0)
        with tempfile.TemporaryDirectory(prefix='prism-original-') as scratch:
            obj = Path(scratch) / 'original.obj'
            document.export_obj(obj)
            check_export(obj, policy['export_checks'], mesh=original['mesh'], scale=1.0)
        if _hash(source) != source_hash:
            raise ValueError('Source changed during original drawing audit')
    target['outline'][index] = value
    # Validate the complete revised polygon and unchanged quality policies now.
    retained_dimension_policy(target)
    patches = [dict(step=step['name'], path=['action', 'outer', 'points', index],
                    expected=native_point, value=value)]
    return patch_source(source, patches, binary=binary, out=out, reference=reference,
                        verify=True, receipt=True, dimension_policy=target,
                        expected_source_sha256=source_hash)
