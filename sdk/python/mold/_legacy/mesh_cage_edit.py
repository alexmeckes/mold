"""Frozen, count-checked region edits in ordinary native indexed cages."""
from collections import Counter
from collections.abc import Mapping
from copy import deepcopy
from pathlib import Path
import struct
import tempfile

from .mesh_cage_policy import cage_policy
from .mesh_delivery import _hash
from .mesh_dimension_policy import read_saved_dimension_target
from .mesh_export_checks import check_export, _section_verification_checks
from .mesh_kernel import Client
from .mesh_measure import measure
from .mesh_parameter_guard import parameter_value
from .mesh_source_edit import ProgramSourceDocument, patch_source


def _number(value):
    if type(value) not in (int, float):
        raise ValueError('Coordinates require finite literal f64 numbers')
    return float(parameter_value(value))


def _resolve(value, parameters):
    if type(value) is dict:
        if (not value.keys() <= {'parameter', 'scale', 'offset'}
                or value.get('parameter') not in parameters):
            raise ValueError('Unsupported native Scalar reference')
        return _number(_number(parameters[value['parameter']]['value']) *
                       _number(value.get('scale', 1.0)) + _number(value.get('offset', 0.0)))
    return _number(value)


def _f32(value):
    try:
        return struct.unpack('f', struct.pack('f', value))[0]
    except (OverflowError, struct.error):
        raise ValueError('Movement is outside represented f32 coordinates') from None


def _replacement(value, parameters, current, target, *, delta=None):
    if current == target or _f32(current) == _f32(target):
        raise ValueError('Every selected movement must change its represented coordinate')
    if type(value) is dict:
        # Keep the parameter identity and slope, including shared controls. Only
        # this coordinate's local offset is editable; never revise the parameter.
        result = deepcopy(value)
        offset = _number(value.get('offset', 0.0))
        base = _number(parameters[value['parameter']]['value']) * _number(value.get('scale', 1.0))
        candidates = ([offset + delta] if delta is not None else [])
        candidates.extend((offset + (target - current), target - base))
        for candidate in candidates:
            result['offset'] = candidate
            try:
                if _resolve(result, parameters) == target:
                    return result
            except ValueError:
                pass
        raise ValueError('Movement cannot be represented by the local affine offset exactly')
    return target


def _validate_move(move):
    if type(move) is not dict or not {'count', 'axis'} <= move.keys() or not move.keys() <= {
            'count', 'axis', 'group', 'where', 'delta', 'to'}:
        raise ValueError('Each move requires count, axis and only region movement fields')
    count, axis = move['count'], move['axis']
    group, where = move.get('group'), move.get('where')
    delta, to = move.get('delta'), move.get('to')
    selector = _validate_selector(count, group, where)
    if type(axis) is not str or axis not in ('x', 'y', 'z'):
        raise ValueError('axis must be x, y or z')
    if (delta is None) == (to is None):
        raise ValueError('Choose exactly one of delta or to')
    movement = _number(delta if delta is not None else to)
    if delta is not None and movement == 0:
        raise ValueError('delta must be nonzero')
    where = selector['where']
    return dict(count=count, axis=axis, group=group, where=where,
                movement=movement, is_delta=delta is not None)


def _validate_selector(count, group, where, *, between=None):
    if type(count) is not int or not 1 <= count <= 16384:
        raise ValueError('count must be an integer in 1..16384')
    if group is not None and (type(group) is not str or not group):
        raise ValueError('group must be an exact named vertex group')
    if where is not None:
        if (not isinstance(where, Mapping) or not where or
                any(type(key) is not str or key not in ('x', 'y', 'z') for key in where)):
            raise ValueError('where requires one or more x/y/z literal matches')
        where = {key: _number(value) for key, value in where.items()}
    selector = dict(count=count, group=group, where=where)
    if between is not None:
        if not isinstance(between, Mapping) or not between:
            raise ValueError('between requires one or more x/y/z intervals')
        intervals = {}
        for axis, pair in between.items():
            if (type(axis) is not str or axis not in ('x', 'y', 'z') or
                    type(pair) not in (list, tuple) or len(pair) != 2):
                raise ValueError('between requires x/y/z pairs of (lower, upper)')
            try:
                lower, upper = map(_number, pair)
            except ValueError as error:
                raise ValueError(f'Invalid bounds for between.{axis}. {error}') from error
            if lower > upper:
                raise ValueError(f'between.{axis} requires lower <= upper')
            intervals[axis] = (lower, upper)
        selector['between'] = intervals
    elif group is None and where is None:
        raise ValueError('Select by group or where. Surface plans also accept face_group and between.')
    return selector


def _refinements(vertices, selected):
    choices = []
    for component, axis in enumerate('xyz'):
        counts = Counter(vertices[i][component] for i in selected)
        if len(counts) > 1:
            sample = dict(counts.most_common(3))
            more = ' ...' if len(counts) > len(sample) else ''
            choices.append(f'{axis} {sample}{more}')
    if not choices:
        return ''
    return '. Refine where within these matches (value: count): ' + ', '.join(choices)


def _select(vertices, params, selector, *, suggest=False):
    group, where = selector['group'], selector['where']
    members = None
    if group is not None:
        groups = params.get('vertex_groups', {})
        if group not in groups:
            raise ValueError('Unknown exact named vertex group: ' + group)
        members = set(groups[group])
    bounds = [('xyz'.index(key), value, value) for key, value in (where or {}).items()]
    bounds.extend(('xyz'.index(key), lo, hi)
                  for key, (lo, hi) in selector.get('between', {}).items())
    selected = [index for index, point in enumerate(vertices)
                if (members is None or index in members) and
                all(lo <= point[axis] <= hi for axis, lo, hi in bounds)]
    if len(selected) != selector['count']:
        message = f"Selector count mismatch: expected {selector['count']}, found {len(selected)}"
        if suggest and len(selected) > selector['count']:
            message += _refinements(vertices, selected)
        raise ValueError(message)
    return selected


def transform_indexed_region(source, *, step, count, matrix, tolerance, binary, out='.',
                             reference=False, group=None, where=None, require_convex=False):
    """Apply an affine 3x4 matrix to one frozen original authored f64 domain.

    Each destination row evaluates ((a*x + b*y) + c*z) + d in that order,
    without fused arithmetic, using all three original coordinates. Rows must be
    lists or tuples of four finite lossless f64 literals. Unchanged components
    retain their Scalar exactly; changed components retain parameter identity and
    slope by changing only an exactly representable local offset. Every changed
    authored component must also change in f32, and some component must change.
    Full original and target geometry policies independently guard publication.
    """
    selector = _validate_selector(count, group, where)
    if (type(matrix) not in (list, tuple) or len(matrix) != 3 or
            any(type(row) not in (list, tuple) or len(row) != 4 for row in matrix)):
        raise ValueError('matrix requires exactly three rows of four literal f64 numbers')
    selector['matrix'] = [[_number(value) for value in row] for row in matrix]
    return _move_indexed_regions(source, step=step, moves=None, transform=selector,
        tolerance=tolerance, binary=binary, out=out, reference=reference,
        require_convex=require_convex)


def move_indexed_region(source, *, step, count, axis, tolerance, binary, out='.',
                        reference=False, group=None, where=None, delta=None, to=None,
                        require_convex=False):
    """Move one frozen original cage domain, preserving native Scalar bindings.

    Select by an exact named vertex group and/or exact authored f64 coordinates.
    Coordinate equality is numeric: positive and negative zero match each other.
    All selected coordinates must meaningfully move. The original full cage and
    the expected revised full cage independently check the exported geometry.
    require_convex=True additionally certifies exact maximal supporting facets on
    both original/target authored f64 and represented f32 cages before editing.
    """
    return _move_indexed_regions(source, step=step, moves=[dict(
        count=count, axis=axis, group=group, where=where, delta=delta, to=to)],
        tolerance=tolerance, binary=binary, out=out, reference=reference,
        require_convex=require_convex, legacy=True)


def move_indexed_regions(source, *, step, moves, tolerance, binary, out='.',
                         reference=False, require_convex=False):
    """Atomically move 1..64 frozen original cage regions.

    Each move has the same selectors and movement fields as move_indexed_region.
    Regions may overlap on different axes; duplicate coordinate writes reject.
    """
    return _move_indexed_regions(source, step=step, moves=moves, tolerance=tolerance,
        binary=binary, out=out, reference=reference, require_convex=require_convex)


def _move_indexed_regions(source, *, step, moves, tolerance, binary, out,
                          reference, require_convex, legacy=False, transform=None):
    if type(require_convex) is not bool:
        raise ValueError('require_convex must be a bool')
    if type(step) is not str or not step:
        raise ValueError('A named indexed_surface step is required')
    tolerance = _number(tolerance)
    if tolerance < 0:
        raise ValueError('tolerance must be nonnegative')
    if transform is None:
        if type(moves) is not list or not 1 <= len(moves) <= 64:
            raise ValueError('moves must be a list of 1..64 region moves')
        moves = [_validate_move(move) for move in moves]
    else:
        moves = [transform]
    source = Path(source).resolve(strict=True)
    source_hash = _hash(source)
    with Client(binary, reference=reference) as client:
        document = ProgramSourceDocument(client)
        original = document.load(source)
        attached = read_saved_dimension_target(client, original, require_current=False)
        retained_target = attached.get('target')
        if retained_target is not None:
            if (retained_target.get('kind') != 'indexed_cage' or
                    attached.get('target_revision') != original['revision']):
                raise ValueError('Attached dimension target requires an explicit target-aware edit')
            from .mesh_dimension_policy import retained_dimension_policy
            from .mesh_drawing import _drawing_program
            from .mesh_indexed import _retained_program
            from .mesh_source_edit import _equal
            retained_target, original_policy = retained_dimension_policy(retained_target)
            if tolerance != retained_target['tolerance']:
                raise ValueError('Indexed drawing edits must preserve the saved tolerance')
            saved_program = original.get('program') or {}
            declared = saved_program.get('parameters', {})
            bounds = {name: {key: value[key] for key in ('min', 'max')}
                      for name, value in declared.items()}
            drawn = _drawing_program(retained_target, bounds).program()
            if not _equal(_retained_program(saved_program), _retained_program(drawn)):
                raise ValueError('Complete indexed source disagrees with the saved drawing')
        program = original.get('program', {})
        steps = program.get('steps', [])
        if (len(steps) != 1 or steps[0].get('name') != step or
                steps[0].get('action', {}).get('kind') != 'indexed_surface'):
            raise ValueError('An ordinary single indexed_surface program step is required')
        params = steps[0]['action']['params']
        parameters = program.get('parameters', {})
        authored = params['positions']
        vertices = [[_resolve(value, parameters) for value in point] for point in authored]
        faces = params['faces']
        convex_certificates = None
        if require_convex:
            from .mesh_convex_solid import convex_cage_certificate
            convex_options = dict(coordinate_bound=_resolve(params['coordinate_bound'], parameters),
                                  max_rounding_error=_resolve(params['max_rounding_error'], parameters))
            convex_certificates = {'original': convex_cage_certificate(vertices, faces, **convex_options)}
        max_triangles = sum(len(face)-2 for face in faces)
        if retained_target is None:
            original_policy = cage_policy(vertices, faces, tolerance=tolerance, max_triangles=max_triangles)
        revised = deepcopy(vertices)
        replacements = deepcopy(authored)
        written = set()
        selected_vertices = set()
        domains = []
        for move in moves:
            group, where = move['group'], move['where']
            selected = _select(vertices, params, move)
            if transform is None:
                axis, count = move['axis'], move['count']
                movement, is_delta = move['movement'], move['is_delta']
                dimension = 'xyz'.index(axis)
                changes = [(index, dimension,
                            _number(vertices[index][dimension] + movement) if is_delta else movement,
                            movement if is_delta else None) for index in selected]
            else:
                changes = []
                for index in selected:
                    x, y, z = vertices[index]
                    for dimension, (a, b, c, d) in enumerate(move['matrix']):
                        target_coordinate = _number(((a*x + b*y) + c*z) + d)
                        if target_coordinate != vertices[index][dimension]:
                            changes.append((index, dimension, target_coordinate, None))
                if not changes:
                    raise ValueError('Transform must change at least one represented coordinate')
            for index, dimension, target_coordinate, delta in changes:
                coordinate = (index, dimension)
                if coordinate in written:
                    raise ValueError('Multiple moves write the same original coordinate')
                written.add(coordinate)
                current = vertices[index][dimension]
                replacements[index][dimension] = _replacement(
                    authored[index][dimension], parameters, current, target_coordinate, delta=delta)
                revised[index][dimension] = target_coordinate
            selected_vertices.update(selected)
            domain = dict(step=step, group=group, where=where,
                          original_local_indices=selected,
                          selection_scope='original_resolved_authored_f64_positions')
            if transform is not None:
                domain.update(count=move['count'], matrix=deepcopy(move['matrix']))
            else:
                domain['axis'] = axis
                if not legacy:
                    domain['count'] = count
                    domain['delta' if is_delta else 'to'] = movement
            domains.append(domain)
        if require_convex:
            convex_certificates['target'] = convex_cage_certificate(revised, faces, **convex_options)
        if retained_target is None:
            policy = cage_policy(revised, faces, tolerance=tolerance, max_triangles=max_triangles)
        else:
            # Preserve every unselected authored field and the full original policy.
            # Bound coordinates keep their parameter and slope through local offsets.
            for index, dimension in written:
                retained_target['positions'][index][dimension] = _replacement(
                    retained_target['positions'][index][dimension], parameters,
                    vertices[index][dimension], revised[index][dimension])
            retained_dimension_policy(retained_target)
            policy = {'dimension_policy': retained_target}
        # The retained program can have an immutable base or later direct edits.
        # Audit the actual original export, not just its authored arrays.
        measure(client, original_policy['checks'], snapshot=original, metres_per_model_unit=1.0)
        with tempfile.TemporaryDirectory(prefix='cage-original-') as scratch:
            obj = Path(scratch) / 'original.obj'
            document.export_obj(obj)
            check_export(obj, _section_verification_checks(original_policy['export_checks'], retained_target),
                         mesh=original['mesh'], scale=1.0)
        if _hash(source) != source_hash:
            raise ValueError('Source changed during original cage audit')
    # One bounded patch guards every authored value and preserves all other
    # retained fields. This also supports domains larger than 128 vertices.
    patches = [dict(step=step, path=['action', 'params', 'positions'],
                    expected=authored, value=replacements)]
    selection = dict(selected_vertex_count=len(selected_vertices))
    if legacy:
        selection['target_domain'] = domains[0]
    else:
        selection.update(target_domains=domains, changed_coordinate_count=len(written),
                         unchanged_coordinate_count=3 * len(vertices) - len(written),
                         total_coordinate_count=3 * len(vertices))
    if convex_certificates is not None:
        selection['convex_certificates'] = convex_certificates
    return patch_source(source, patches, binary=binary, out=out, reference=reference,
                        verify=True, receipt=True, expected_source_sha256=source_hash,
                        _indexed_region_selection=selection, **policy)
