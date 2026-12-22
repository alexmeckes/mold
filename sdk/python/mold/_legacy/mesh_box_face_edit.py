"""Guarded literal face-bound edits in retained rectilinear box drawings."""
from copy import deepcopy
from pathlib import Path
from tempfile import TemporaryDirectory

from .mesh_box_material import _represented_box_material
from .mesh_cage_edit import _f32, _number, _resolve
from .mesh_delivery import _hash
from .mesh_dimension_policy import (read_saved_dimension_target,
                                   retained_dimension_policy, _resolve_dimensions)
from .mesh_drawing import _drawing_program, compile_drawing
from .mesh_export_checks import check_export
from .mesh_kernel import Client
from .mesh_measure import measure
from .mesh_parameter_guard import check_parameter_expectations
from .mesh_plane_profile_edit import _numeric_fields
from .mesh_source_edit import ProgramSourceDocument, _equal, patch_source
from .mesh_indexed import _retained_program

_FACES = ('min-x', 'max-x', 'min-y', 'max-y', 'min-z', 'max-z')


def _guard_plane(boxes, selected, side, axis, expected, value):
    # Both drawings compile over the original full parameter domains. Their
    # strict orders therefore agree throughout those domains if moving this
    # plane crosses no other bound at the current parameter values.
    low, high = sorted((expected, value))
    for index, item in enumerate(boxes):
        for end in ('min', 'max'):
            if (index, end) != (selected, side) and low <= item[end][axis] <= high:
                raise ValueError('The box plane is shared, merges with, or crosses another bound')


def _cycle(face):
    return min(tuple(face[i:]+face[:i]) for i in range(len(face)))


def _native_original(mesh, params, parameters):
    """Require the actual native mesh to have exactly the authored construction."""
    if mesh['game_attributes']:
        raise ValueError('Retained box construction does not support native game attributes')
    positions = [tuple(_f32(_resolve(n, parameters)) for n in p) for p in params['positions']]
    if len(set(positions)) != len(positions):
        raise ValueError('Represented compressed-grid vertices must remain distinct')
    indices = {tuple(n.hex() for n in point): i for i, point in enumerate(positions)}
    actual = mesh['vertex_details']
    if len(actual) != len(positions) or len(mesh['face_details']) != len(params['faces']):
        raise ValueError('Native mesh contains geometry outside the retained box construction')
    mapping, used = {}, set()
    for identifier, point in actual.items():
        coordinate = tuple(_f32(n).hex() for n in point)
        if coordinate not in indices or indices[coordinate] in used:
            raise ValueError('Native vertex positions disagree with the retained box construction')
        mapping[int(identifier)] = indices[coordinate]
        used.add(indices[coordinate])
    faces = []
    for face in mesh['face_details']:
        if face['hole_starts'] or face['material'] != params['material']:
            raise ValueError('Native faces disagree with the retained box construction')
        faces.append(_cycle([mapping[n] for n in face['vertices']]))
    if sorted(faces) != sorted(_cycle(face) for face in params['faces']):
        raise ValueError('Native connectivity disagrees with the retained box construction')


def _native_revised(original, revised, axis=None, expected=None, value=None, *, planes=None):
    planes = planes if planes is not None else {(axis, _number(expected).hex()): value}
    represented_planes = [{}, {}, {}]
    for (plane_axis, old), new in planes.items():
        represented_planes[plane_axis][_f32(float.fromhex(old)).hex()] = _f32(new)
    if (revised.get('document_id') != original.get('document_id') or
            revised.get('revision') != original.get('revision')+1):
        raise ValueError('Box edit changed guarded native identity or revision')
    before, after = original['mesh'], revised['mesh']
    if before['game_attributes'] or after['game_attributes']:
        raise ValueError('Retained box construction does not support native game attributes')
    for field in ('vertices', 'edges', 'faces', 'triangles', 'components',
                  'boundary_edges', 'boundary_loops', 'euler_characteristic',
                  'game_attributes'):
        if not _equal(before[field], after[field]):
            raise ValueError('Box edit changed native topology or attributes: '+field)
    # replace_program regenerates revision-scoped entity IDs. Establish a full
    # bijection from the exact intended positions instead of retaining old IDs.
    wanted_vertices = {}
    for identifier, point in before['vertex_details'].items():
        wanted = [_f32(n) for n in point]
        for coordinate_axis in range(3):
            wanted[coordinate_axis] = represented_planes[coordinate_axis].get(
                wanted[coordinate_axis].hex(), wanted[coordinate_axis])
        coordinate = tuple(n.hex() for n in wanted)
        if coordinate in wanted_vertices:
            raise ValueError('Box edit merged intended native vertices')
        wanted_vertices[coordinate] = int(identifier)
    vertex_ids = {}
    for identifier, point in after['vertex_details'].items():
        wanted = wanted_vertices.pop(tuple(_f32(n).hex() for n in point), None)
        if wanted is None:
            raise ValueError('Box edit changed an unintended native vertex coordinate')
        vertex_ids[int(identifier)] = wanted
    if wanted_vertices:
        raise ValueError('Box edit removed intended native vertices')

    def edges(mesh, ids):
        result = {}
        for edge in mesh['edge_details'].values():
            endpoints = tuple(sorted(ids[n] for n in edge['vertices']))
            if endpoints in result:
                raise ValueError('Box edit duplicated native edges')
            result[endpoints] = {k: v for k, v in edge.items() if k != 'vertices'}
        return result
    original_ids = {int(identifier): int(identifier) for identifier in before['vertex_details']}
    if not _equal(edges(before, original_ids), edges(after, vertex_ids)):
        raise ValueError('Box edit changed native edge connectivity or attributes')

    original_faces = {_cycle(face['vertices']): face for face in before['face_details']}
    face_ids, mapped_faces = {}, []
    for face in after['face_details']:
        vertices = [vertex_ids[n] for n in face['vertices']]
        matched = original_faces.pop(_cycle(vertices), None)
        if matched is None:
            raise ValueError('Box edit changed native face connectivity')
        face_ids[face['id']] = matched['id']
        mapped_faces.append((matched, face, vertices))
    if original_faces:
        raise ValueError('Box edit removed native faces')
    for matched, face, vertices in mapped_faces:
        actual = {k: v for k, v in face.items() if k != 'normal'}
        actual.update(id=face_ids[face['id']], vertices=vertices,
                      neighbors=sorted(face_ids[n] for n in face['neighbors']))
        wanted = {k: v for k, v in matched.items() if k != 'normal'}
        wanted.update(neighbors=sorted(matched['neighbors']))
        if not _equal(wanted, actual):
            raise ValueError('Box edit changed native face connectivity or attributes')


def _select_changes(target, changes, *, legacy=None):
    """Select every target from the unmodified literal drawing domain."""
    if legacy is not None:
        box, face, expected, value = legacy
        side, label = face.split('-')
        axis = 'xyz'.index(label)
        if box >= len(target['boxes']):
            raise ValueError('Box index is outside the saved drawing')
        literal = target['boxes'][box][side][axis]
        if isinstance(literal, dict):
            raise ValueError('Use a named dimension edit for a bound box coordinate')
        if not _equal(_number(literal), _number(expected)):
            raise ValueError('Expected value does not match the original literal box bound')
        return [('boxes', box, side, axis, _number(value))], {(axis, _number(expected).hex()): _number(value)}
    if type(changes) is not list or not changes:
        raise ValueError('changes must be a nonempty list of literal face selectors')
    maximum = 6 * sum(len(target.get(operand, ())) for operand in ('boxes', 'cutters'))
    if len(changes) > maximum:
        raise ValueError('Too many selectors for the authored box bounds')
    selected, occupied, planes = [], set(), {}
    for change in changes:
        if type(change) is not dict or set(change) != {'operand', 'axis', 'side', 'old', 'value', 'count'}:
            raise ValueError('Each change requires operand, axis, side, old, value and count')
        operand, label, side = change['operand'], change['axis'], change['side']
        if (operand not in ('boxes', 'cutters') or operand not in target or
                label not in ('x', 'y', 'z') or side not in ('min', 'max')):
            raise ValueError('Select boxes or cutters, axis x/y/z and side min/max')
        if type(change['count']) is not int or change['count'] <= 0:
            raise ValueError('Selector count must be a positive integer')
        old, value = _number(change['old']), _number(change['value'])
        if old == value or _f32(old) == _f32(value):
            raise ValueError('The box face edit must change a represented coordinate')
        axis = 'xyz'.index(label)
        matches = [i for i, item in enumerate(target[operand])
                   if not isinstance(item[side][axis], dict) and
                   _equal(_number(item[side][axis]), old)]
        if len(matches) != change['count']:
            raise ValueError('Literal face selector count does not match the original drawing')
        plane = (axis, old.hex())
        if plane in planes and planes[plane] != value:
            raise ValueError('Conflicting edits to one coordinate plane')
        planes[plane] = value
        for index in matches:
            key = (operand, index, side, axis)
            if key in occupied:
                raise ValueError('Overlapping literal face selectors are ambiguous')
            occupied.add(key)
            selected.append((*key, value))
    return selected, planes


def _guard_planes(resolved, geometry, selected, planes):
    moved = {(operand, index, side, axis) for operand, index, side, axis, _ in selected}
    for axis in range(3):
        original_to_revised = {}
        for operand in geometry:
            for index, item in enumerate(resolved[operand]):
                for side in ('min', 'max'):
                    old = item[side][axis]
                    new = planes.get((axis, _number(old).hex()), old) if (operand, index, side, axis) in moved else old
                    key = _number(old).hex()
                    if key in original_to_revised and not _equal(original_to_revised[key], new):
                        raise ValueError('The box plane is shared, merges with, or crosses another bound')
                    original_to_revised[key] = new
        ordered = sorted(original_to_revised, key=float.fromhex)
        revised = [original_to_revised[old] for old in ordered]
        if any(_f32(a) >= _f32(b) for a, b in zip(revised, revised[1:])):
            raise ValueError('The box plane is shared, merges with, or crosses another bound')


def edit_box_face(source, *, box, face, expected, value, binary, out='.', reference=False):
    """Edit one authored box bound; shared coordinate planes remain guarded."""
    if type(box) is not int or box < 0 or type(face) is not str or face not in _FACES:
        raise ValueError('Select a zero-based authored box and min-x/max-x/min-y/max-y/min-z/max-z')
    expected, value = _number(expected), _number(value)
    if expected == value or _f32(expected) == _f32(value):
        raise ValueError('The box face edit must change a represented coordinate')
    return _edit_box_faces(source, [], binary=binary, out=out, reference=reference,
                          _legacy=(box, face, expected, value))


def edit_box_faces(source, changes, *, binary, out='.', reference=False):
    """Atomically edit count-checked literal box/cutter bounds from one frozen source.

    Each selector contains operand, axis, side, old, value and count. All bounds
    on a shared plane must move together. Distinct planes retain strict order;
    native topology, attributes, parameter domains and quality policies persist.
    """
    return _edit_box_faces(source, changes, binary=binary, out=out, reference=reference)


def _edit_box_faces(source, changes, *, binary, out, reference, _legacy=None):
    source = Path(source).resolve(strict=True)
    source_hash = _hash(source)
    with Client(binary, reference=reference) as client:
        document = ProgramSourceDocument(client)
        original = document.load(source)
        target = read_saved_dimension_target(client, original)['target']
        if target.get('kind') not in ('box_union', 'box_difference'):
            raise ValueError('A saved box_union or box_difference drawing is required')
        if _legacy is not None and target['kind'] != 'box_union':
            raise ValueError('A saved box_union drawing is required')
        target, policy = retained_dimension_policy(target)
        selected, planes = _select_changes(target, changes, legacy=_legacy)
        program = original.get('program') or {}
        parameters = program.get('parameters', {})
        dimensions = target.get('dimensions', {})
        check_parameter_expectations(program, dimensions)
        if parameters.keys() != dimensions.keys():
            raise ValueError('Native parameters disagree with the saved box drawing')
        bounds = {name: {key: parameters[name][key] for key in ('min', 'max')}
                  for name in dimensions}
        compiled = _drawing_program(target, bounds).program()
        if len(program.get('steps', ())) != 1:
            raise ValueError('Expected one retained box union construction')
        step_name = program['steps'][0]['name']
        compiled['steps'][0]['name'] = step_name
        if not _equal(_retained_program(program), _retained_program(compiled)):
            raise ValueError('The complete native construction disagrees with the saved box drawing')
        params = program['steps'][0]['action']['params']
        _native_original(original['mesh'], params, parameters)
        revised_target = deepcopy(target)
        for operand, index, side, axis, value in selected:
            revised_target[operand][index][side][axis] = value
        resolved = deepcopy(target)
        geometry = {'boxes'} | ({'cutters'} if target['kind'] == 'box_difference' else set())
        _resolve_dimensions(resolved, geometry, dimensions, None)
        _guard_planes(resolved, geometry, selected, planes)
        if _represented_box_material(target) == _represented_box_material(revised_target):
            material = 'union' if target['kind'] == 'box_union' else 'difference'
            raise ValueError('The requested bound edit leaves represented '+material+' material unchanged')
        # Recompilation proves strict plane order over all unchanged parameter
        # domains, and retains every native resource/precision bound and group.
        revised_program = compile_drawing(revised_target, parameter_bounds=bounds).program()
        revised_program['steps'][0]['name'] = step_name
        intended = deepcopy(program)
        authored = params['positions']
        intended_positions = deepcopy(authored)
        changed = 0
        for point in intended_positions:
            for axis in range(3):
                original_coordinate = point[axis]
                if not isinstance(original_coordinate, dict):
                    replacement = planes.get((axis, _number(original_coordinate).hex()))
                    if replacement is not None:
                        point[axis] = replacement
                        changed += 1
        intended['steps'][0]['action']['params']['positions'] = intended_positions
        if not changed or not _equal(_retained_program(intended), _retained_program(revised_program)):
            raise ValueError('Box edit must change only intended literal vertex coordinates and retain connectivity')
        patches = [dict(step=program['steps'][0]['name'], path=['action', 'params', 'positions'],
                        expected=authored, value=intended_positions)]
        measure(client, policy['checks'], snapshot=original, metres_per_model_unit=1.0)
        with TemporaryDirectory(prefix='box-face-audit-') as scratch:
            original_obj = Path(scratch)/'original.obj'
            document.export_obj(original_obj)
            check_export(original_obj, policy['export_checks'], mesh=original['mesh'], scale=1.0)
        if _hash(source) != source_hash:
            raise ValueError('Source changed during original box audit')

    def check_revised(before, after):
        if _legacy is not None:
            axis = 'xyz'.index(_legacy[1].split('-')[1])
            _native_revised(before, after, axis, _number(_legacy[2]), _number(_legacy[3]))
        else:
            _native_revised(before, after, planes=planes)
        _native_original(after['mesh'], revised_program['steps'][0]['action']['params'], parameters)

    return patch_source(source, patches, binary=binary, out=out, reference=reference,
                        verify=True, receipt=True, dimension_policy=revised_target,
                        expected_source_sha256=source_hash, _check_revised=check_revised)
