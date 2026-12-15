"""Build or revise named native assemblies and publish a verified GLB delivery."""
import copy
import json
import math
from pathlib import Path
from fractions import Fraction
import unicodedata

from mesh_delivery import deliver, _hash
from mesh_kernel import Client
from mesh_parameter_guard import check_parameter_expectations
from mesh_layout import Layout, Assembly, _number, _name
from mesh_output import output_stage, publish_pair, program_digest

__all__ = ["build_assembly", "revise_assembly", "repeated_dimensions", "assembly_box_policy"]


def repeated_dimensions(names, *, axis, width, spacing, start=None, end=None,
                        reveals=None, direction=1):
    """Expand independently authored targets into every repeated-piece assertion.

    Names are in spatial order along axis/direction; start/end are bounding
    planes [name, min|max]. Optional reveals is the pair of end gaps.
    Returns the ordinary export_checks distances list; no geometry is sampled
    to derive expected values and no named member is silently omitted.
    """
    if (not isinstance(names, (list, tuple)) or not 1 <= len(names) <= 126):
        raise ValueError('names must contain 1–126 ordered instance names')
    names = [_name(name) for name in names]
    if len(set(names)) != len(names):
        raise ValueError('Repeated dimension names must be distinct')
    if type(axis) is not str or axis not in ('x', 'y', 'z'):
        raise ValueError('Repeated dimension axis must be x, y or z')
    if type(direction) is not int or direction not in (-1, 1):
        raise ValueError('Repeated dimension direction must be +1 or -1')
    width, spacing = _number(width), _number(spacing)
    if width <= 0 or spacing < 0:
        raise ValueError('Width must be positive and spacing nonnegative')
    if (start is None, end is None, reveals is None) not in ((True, True, True), (False, False, False)):
        raise ValueError('Provide start, end and reveals together')
    near, far = ('min', 'max') if direction == 1 else ('max', 'min')
    checks = []

    def add(a, b, target):
        checks.append({'axis': axis, 'from': a, 'to': b, 'metres': direction * target})

    for name in names:
        add([name, near], [name, far], width)
    for a, b in zip(names, names[1:]):
        add([a, far], [b, near], spacing)
    if reveals is not None:
        if not isinstance(reveals, (list, tuple)) or len(reveals) != 2:
            raise ValueError('reveals must contain two nonnegative metre targets')
        reveals = [_number(value) for value in reveals]
        if any(value < 0 for value in reveals):
            raise ValueError('reveals must be nonnegative')
        for endpoint in (start, end):
            if (not isinstance(endpoint, (list, tuple)) or len(endpoint) != 2 or
                    type(endpoint[1]) is not str or endpoint[1] not in ('min', 'max')):
                raise ValueError('Boundary planes require [instance_name, min|max]')
            _name(endpoint[0])
            if endpoint[0] in names:
                raise ValueError('Boundary instances must be independent of repeated members')
        add(list(start), [names[0], near], reveals[0])
        add([names[-1], far], list(end), reveals[1])
    # Reuse the actual delivery schema, including numeric and assertion budgets.
    return _check_spec({'tolerance': 0, 'distances': checks})['distances']


def assembly_box_policy(fixed_bounds, *, rows, tolerance, max_triangles, distances=()):
    """Author complete box targets from fixed design planes and repeated rows.

    A row has names, axis, start/end planes, reveals, gap and transverse
    {other_axis: [min, max]} coordinates; optional direction is +1 or -1.
    Targets come only from supplied design values, never live geometry.
    """
    if not isinstance(fixed_bounds, dict) or not 1 <= len(fixed_bounds) <= 256:
        raise ValueError('fixed_bounds must contain 1–256 named boxes')
    tolerance = _number(tolerance)
    if tolerance < 0:
        raise ValueError('tolerance must be nonnegative')
    if not isinstance(fixed_bounds, dict) or not 1 <= len(fixed_bounds) <= 256:
        raise ValueError('fixed_bounds must contain 1 to 256 named boxes')
    if not isinstance(rows, (list, tuple)) or len(rows) > 126:
        raise ValueError('rows must be a list of at most 126 rows')
    if not isinstance(distances, (list, tuple)) or len(distances) > 256:
        raise ValueError('distances must contain at most 256 assertions')
    policy = _check_spec(dict(bounds=fixed_bounds, tolerance=tolerance,
                              max_triangles=max_triangles, closed_outward=True,
                              distances=list(distances)))
    bounds = policy['bounds']
    fixed = set(bounds)
    for name, box in bounds.items():
        _name(name)
        if any(a >= b for a, b in zip(box['min'], box['max'])):
            raise ValueError('Fixed box bounds must be strictly increasing')
    for row in rows:
        required = {'names', 'axis', 'start', 'end', 'reveals', 'gap', 'transverse'}
        if not isinstance(row, dict) or not required <= row.keys() or row.keys() - required - {'direction'}:
            raise ValueError('Row requires names/axis/start/end/reveals/gap/transverse and optional direction')
        axis = row['axis']
        if type(axis) is not str or axis not in ('x', 'y', 'z'):
            raise ValueError('Row axis must be x, y or z')
        direction = row.get('direction', 1)
        # Validate membership, direction, endpoints and targets before arithmetic.
        repeated_dimensions(row['names'], axis=axis, width=1, spacing=row['gap'],
                            start=row['start'], end=row['end'], reveals=row['reveals'], direction=direction)
        names = row['names']
        if set(names) & set(bounds):
            raise ValueError('Row members collide with fixed or previous member names')
        transverse = row['transverse']
        others = [a for a in ('x', 'y', 'z') if a != axis]
        if not isinstance(transverse, dict) or set(transverse) != set(others):
            raise ValueError('transverse must name exactly the two other axes')
        transverse = copy.deepcopy(transverse)
        for other, pair in transverse.items():
            if not isinstance(pair, (list, tuple)) or len(pair) != 2:
                raise ValueError('Transverse bounds require [min, max]')
            pair = [_number(v) for v in pair]
            if pair[0] >= pair[1]:
                raise ValueError('Transverse bounds must be strictly increasing')
            transverse[other] = pair
        index = ('x', 'y', 'z').index(axis)
        def plane(endpoint):
            if endpoint[0] not in fixed:
                raise ValueError('Row boundaries must name fixed design boxes')
            return Fraction(bounds[endpoint[0]][endpoint[1]][index])
        start, end = plane(row['start']), plane(row['end'])
        gap = Fraction(_number(row['gap']))
        reveals = [Fraction(_number(v)) for v in row['reveals']]
        width = ((end-start)*direction - sum(reveals) - (len(names)-1)*gap) / len(names)
        if width <= 0:
            raise ValueError('Row has no positive member width')
        try:
            width_target = _number(float(width))
            for i, name in enumerate(names):
                a = start + direction*(reveals[0] + i*(width+gap))
                b = a + direction*width
                lo, hi = sorted((_number(float(a)), _number(float(b))))
                if lo >= hi:
                    raise ValueError('Row width collapses at represented f64 coordinates')
                box = {'min': [0.0]*3, 'max': [0.0]*3}
                box['min'][index], box['max'][index] = lo, hi
                for other, pair in transverse.items():
                    j = ('x', 'y', 'z').index(other)
                    box['min'][j], box['max'][j] = pair
                bounds[name] = box
        except OverflowError:
            raise ValueError('Row arithmetic exceeds finite f64 coordinates') from None
        generated = repeated_dimensions(names, axis=axis, width=width_target,
                                         spacing=row['gap'], start=row['start'], end=row['end'],
                                         reveals=row['reveals'], direction=direction)
        # Exact rational comparisons audit representability without widening the
        # user's tolerance or hiding a positive gap/reveal rounded down to zero.
        for item in generated:
            def coordinate(endpoint):
                return Fraction(bounds[endpoint[0]][endpoint[1]][index])
            actual = coordinate(item['to']) - coordinate(item['from'])
            target = Fraction(item['metres'])
            if (actual*direction < 0 or (target and actual*direction == 0) or
                    abs(actual-target) > Fraction(tolerance)):
                raise ValueError('Row increments collapse or exceed the specified tolerance')
        policy['distances'].extend(generated)
        if len(bounds) > 256 or len(policy['distances']) > 256:
            raise ValueError('Assembly box policy exceeds 256 boxes or distance assertions')
    if len(bounds) > 256:
        raise ValueError('Assembly box policy exceeds 256 boxes')
    return _check_spec(policy)


def _names(native_name, glb_name, evidence_name):
    names = (native_name, glb_name, evidence_name)
    for name in names:
        if (not isinstance(name, str) or name in ("", ".", "..") or
                "/" in name or "\\" in name or
                any(unicodedata.category(c) == "Cc" for c in name)):
            raise ValueError("Output names must be simple nonempty filenames")
    if len(set(names)) != 3:
        raise ValueError("Output filenames must be distinct")
    return names


def _publish(asset, out, names, edit=None, export_checks=None):
    with output_stage(out) as (directory, stage):
        report = deliver(asset.client, stage / 'delivery', kind='asset', staged_export=True)
        outputs = stage / 'outputs'
        outputs.mkdir()
        native, glb, evidence = (outputs / name for name in names)
        Path(report['paths']['native']).rename(native)
        Path(report['paths']['export']).rename(glb)
        report['paths'] = dict(native=str(directory / native.name),
                               export=str(directory / glb.name), evidence=str(directory / evidence.name))
        report['expected_filenames'] = dict(zip(('native', 'export', 'evidence'), names))
        if export_checks is not None:
            report['export_checks'] = _check_export(glb, export_checks, report['measurements'])
        if edit is not None:
            report['edit'] = edit
        evidence.write_text(json.dumps(report, indent=2, allow_nan=False) + '\n', encoding='utf-8')
        publish_pair(directory, native, glb, evidence)
    return report


def _check_spec(spec):
    if spec is None:
        return None
    allowed = {'bounds', 'tolerance', 'closed_outward', 'max_triangles', 'distances'}
    if not isinstance(spec, dict) or not spec or spec.keys() - allowed:
        raise ValueError('export_checks requires bounds/tolerance/closed_outward/max_triangles/distances fields only')
    spec = copy.deepcopy(spec)
    if 'tolerance' in spec:
        tolerance = _number(spec['tolerance'])
        if tolerance < 0:
            raise ValueError('export_checks tolerance must be nonnegative metres')
        spec['tolerance'] = tolerance
    if 'bounds' in spec:
        if 'tolerance' not in spec:
            raise ValueError('Explicit bounds require an explicit tolerance in metres')
        if not isinstance(spec['bounds'], dict) or not spec['bounds']:
            raise ValueError('bounds must map every expected instance name to min/max vectors')
        for name, bounds in spec['bounds'].items():
            if not isinstance(name, str) or not name:
                raise ValueError('bounds require nonempty instance names')
            if not isinstance(bounds, dict) or set(bounds) != {'min', 'max'}:
                raise ValueError('Each instance bounds requires exactly min and max')
            for side in ('min', 'max'):
                vector = bounds[side]
                if not isinstance(vector, (list, tuple)) or len(vector) != 3:
                    raise ValueError('Bounds require three finite coordinates')
                bounds[side] = [_number(value) for value in vector]
            if any(lo > hi for lo, hi in zip(bounds['min'], bounds['max'])):
                raise ValueError('Bounds min must not exceed max')
    if 'distances' in spec:
        if 'tolerance' not in spec:
            raise ValueError('Distances require an explicit tolerance in metres')
        distances = spec['distances']
        if not isinstance(distances, list) or len(distances) > 256:
            raise ValueError('distances must be a list of at most 256 assertions')
        for item in distances:
            if not isinstance(item, dict) or set(item) != {'axis', 'from', 'to', 'metres'}:
                raise ValueError('Each distance requires exactly axis/from/to/metres')
            if type(item['axis']) is not str or item['axis'] not in ('x', 'y', 'z'):
                raise ValueError('Distance axis must be x, y or z')
            for side in ('from', 'to'):
                endpoint = item[side]
                if (not isinstance(endpoint, list) or len(endpoint) != 2 or
                        type(endpoint[0]) is not str or not endpoint[0] or len(endpoint[0]) > 256 or
                        type(endpoint[1]) is not str or endpoint[1] not in ('min', 'max')):
                    raise ValueError('Distance endpoints require [piece_name, min|max]')
            if type(item['metres']) not in (int, float):
                raise ValueError('Distance metres must be a finite f64 number')
            item['metres'] = _number(item['metres'])
    if 'closed_outward' in spec and type(spec['closed_outward']) is not bool:
        raise ValueError('closed_outward must be boolean')
    if 'max_triangles' in spec and (type(spec['max_triangles']) is not int or spec['max_triangles'] < 0):
        raise ValueError('max_triangles must be a nonnegative integer')
    return spec


def _unique_instances(instances, label):
    result = {}
    for item in instances:
        name = item['name']
        if not isinstance(name, str) or not name or name in result:
            raise ValueError(label + ' has missing or ambiguous drawn instance names')
        result[name] = item
    if not result:
        raise ValueError(label + ' has no drawn instances')
    return result


def _check_export(glb, spec, measurements):
    from python_export_checks.mesh_glb_check import check_glb
    decoded = check_glb(glb)
    if decoded['coordinate_system'] != 'native_z_up_metres' or not decoded['ok']:
        raise ValueError('Decoded GLB failed static triangle audit: ' + str(decoded.get('issues')))
    actual = _unique_instances(decoded['instances'], 'GLB')
    native = _unique_instances(measurements['instances'], 'Native assembly')
    if set(actual) != set(native):
        raise ValueError('GLB instance names differ from retained native assembly')
    expected = spec.get('bounds', {name: item['bounds'] for name, item in native.items()})
    if set(expected) != set(actual):
        raise ValueError('Expected bounds must name exactly every drawn GLB instance')
    errors, pieces = [], {}
    for name, item in actual.items():
        result = {'bounds': item['bounds'], 'counts': item['counts']}
        if 'tolerance' in spec:
            error = max(abs(item['bounds'][side][axis] - expected[name][side][axis])
                        for side in ('min', 'max') for axis in range(3))
            result.update(expected_bounds=expected[name], max_bounds_error_metres=error)
            if error > spec['tolerance']:
                errors.append(name + ': bounds differ beyond explicit tolerance')
        if spec.get('closed_outward'):
            result['closed_outward'] = item['counts']['closed_outward']
            result['signed_volume'] = item['counts']['signed_volume']
            if not item['counts']['closed_outward']:
                errors.append(name + ': GLB is not a closed outward manifold')
        pieces[name] = result
    # Signed axial plane separation: to - from. Negative values are retained;
    # bounding-plane separation does not establish physical collision clearance.
    distances = []
    for index, item in enumerate(spec.get('distances', [])):
        axis = ('x', 'y', 'z').index(item['axis'])
        for endpoint in (item['from'], item['to']):
            if endpoint[0] not in actual:
                raise ValueError(f"Distance assertion {index} names an unknown drawn GLB instance: {endpoint[0]!r}")
        start, end = item['from'], item['to']
        value = actual[end[0]]['bounds'][end[1]][axis] - actual[start[0]]['bounds'][start[1]][axis]
        signed_error = value - item['metres']
        error = abs(signed_error)
        passed = error <= spec['tolerance']
        distances.append({'axis': item['axis'], 'from': start, 'to': end,
                          'expected_metres': item['metres'], 'actual_metres': value,
                          'error_metres': error, 'signed_error_metres': signed_error, 'ok': passed})
        if not passed:
            errors.append(f"distance assertion {index} on {item['axis']}: {start} to {end} "
                          f"measured {value!r} m, expected {item['metres']!r} m "
                          f"within {spec['tolerance']!r} m")
    if 'max_triangles' in spec and decoded['counts']['drawn_triangles'] > spec['max_triangles']:
        errors.append('GLB exceeds max_triangles')
    if errors:
        raise ValueError('Assembly export checks failed: ' + '; '.join(errors))
    return {'ok': True, 'export_sha256': _hash(glb), 'spec_sha256': program_digest(spec),
            'coordinate_system': decoded['coordinate_system'],
            'bounds_reference': 'explicit' if 'bounds' in spec else 'retained_native',
            'policy': spec, 'counts': decoded['counts'], 'instances': pieces, 'distances': distances}


def build_assembly(layout, values=None, *, binary, out='.', translation_tolerance,
                   reference=False, native_name='model.mesh', glb_name='model.glb',
                   evidence_name='evidence.json', export_checks=None):
    """Build a Layout in a fresh process; retain controls and publish verified files.

    Explicit translation_tolerance is retained by native placement bindings.
    Optional values are applied in one native parameter batch before delivery.
    """
    names = _names(native_name, glb_name, evidence_name)
    export_checks = _check_spec(export_checks)
    if not isinstance(layout, Layout):
        raise TypeError('layout must be a Layout; use revise_assembly for native sources')
    if translation_tolerance is None:
        raise ValueError('Provide an explicit translation_tolerance')
    with Client(binary, reference=reference) as client:
        asset = layout.build(client, translation_tolerance=translation_tolerance)
        edit = _edit(asset, values) if values else None
        return _publish(asset, out, names, edit, export_checks)


def _edit(asset, values, before=None):
    values = {name: _number(value) for name, value in values.items()}
    if before is None:
        before = asset.inspect()
    asset.set_parameters(values)
    after = asset.inspect()
    expected = copy.deepcopy(before['parametric'])
    changes = {}
    for name in values:
        old = before['parametric']['parameters'][name]['value']
        new = after['parametric']['parameters'][name]['value']
        requested = values[name]
        if new != requested or (new == 0 and math.copysign(1, new) != math.copysign(1, requested)):
            raise ValueError('Native edit did not retain requested value: ' + name)
        expected['parameters'][name]['value'] = requested
        changes[name] = dict(before=old, after=new)
    if program_digest(after['parametric']) != program_digest(expected) or before['asset_id'] != after['asset_id']:
        raise ValueError('Edit changed retained asset controls or identity')
    return dict(asset_id=before['asset_id'], input_revision=before['revision'],
                output_revision=after['revision'], parameters=changes,
                unchanged_retained_bindings_and_parameter_bounds=True)


def revise_assembly(source, values, *, binary, out='.', reference=False,
                    native_name='model.mesh', glb_name='model.glb', evidence_name='evidence.json',
                    export_checks=None, expected_parameters=None):
    """Reopen a native asset and atomically edit its retained shared controls.

    Source bytes are read only. Authored translation tolerances remain unchanged.
    Expected parameter values must match the source before any edit.
    An empty values mapping performs an unchanged verified delivery.
    """
    names = _names(native_name, glb_name, evidence_name)
    export_checks = _check_spec(export_checks)
    source = Path(source).resolve(strict=True)
    original_hash = _hash(source)
    with Client(binary, reference=reference) as client:
        asset = Assembly.open(client, source)
        before = asset.inspect()
        matched = check_parameter_expectations(before.get('parametric') or {'parameters': {}}, expected_parameters)
        edit = _edit(asset, values, before) if values else None
        if _hash(source) != original_hash:
            raise ValueError('Source changed while loading or editing')
        if edit is None:
            edit = dict(asset_id=before['asset_id'], input_revision=before['revision'],
                        output_revision=before['revision'], parameters={})
        if matched is not None:
            edit['expected_parameters'] = matched
        edit['source_sha256'] = original_hash
        return _publish(asset, out, names, edit, export_checks)
