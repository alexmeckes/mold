"""Declarative checks of an explicit, unchanged closed-solid OBJ handoff in metres."""
from copy import deepcopy
import stat
import json
from pathlib import Path

from .mesh_delivery import _hash
from .mesh_export_checks import check_export
from .mesh_material_intervals import check_material_intervals_batched
from .mesh_obj_check import check_obj
from .mesh_parameter_guard import parameter_value
from .mesh_triangle_contacts import check_self_intersections


def _basename(value):
    if (type(value) is not str or not value or value in ('.', '..') or
            any(c in value for c in '/\\\r\n\0') or not value.isprintable()):
        raise ValueError('Expected a printable sibling basename')
    return value


def _snapshot(path):
    info = path.lstat()
    if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
        raise ValueError('Expected an unshared regular sibling file: ' + path.name)
    return (info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns,
            info.st_ctime_ns, info.st_mode, info.st_nlink)


def _fingerprint(path):
    before = _snapshot(path)
    digest = _hash(path)
    if _snapshot(path) != before:
        raise ValueError('File changed while hashing: ' + path.name)
    return before, digest


def _json_value(value, depth=0, budget=None):
    if budget is None:
        budget = [0, 0]
    budget[0] += 1
    if budget[0] > 65536:
        raise ValueError('Handoff specification exceeds 65536 JSON nodes')
    if depth > 32:
        raise ValueError('Handoff specification nesting exceeds 32 levels')
    if type(value) is dict:
        for key, item in value.items():
            if type(key) is not str:
                raise ValueError('Handoff specification object keys must be strings')
            budget[1] += len(key)
            if budget[1] > 65536:
                raise ValueError('Handoff specification string budget exceeds 65536 characters')
            _json_value(item, depth + 1, budget)
    elif type(value) is list:
        for item in value:
            _json_value(item, depth + 1, budget)
    elif type(value) is str:
        budget[1] += len(value)
        if budget[1] > 65536:
            raise ValueError('Handoff specification string budget exceeds 65536 characters')
    elif type(value) in (int, float):
        parameter_value(value)
    elif value is not None and type(value) not in (str, bool):
        raise ValueError('Handoff specification must contain only JSON values')


def _specification(specification):
    _json_value(specification)
    if len(json.dumps(specification, allow_nan=False).encode('utf-8')) > 65536:
        raise ValueError('Handoff specification exceeds 64 KiB')
    if (type(specification) is not dict or not {'obj', 'files'} <= specification.keys()
            or specification.keys() - {'obj', 'files', 'expected_topology', 'export_checks', 'material_probes'}):
        raise ValueError('Handoff requires obj and files; optional expected_topology, export_checks, material_probes')
    spec = deepcopy(specification)
    names = spec['files']
    if type(names) is not list or not 1 <= len(names) <= 1024:
        raise ValueError('files requires 1..1024 explicit sibling basenames')
    for name in names + [spec['obj']]:
        if type(name) is not str:
            raise ValueError('File names must be sibling basename strings')
        _basename(name)
    if len(set(names)) != len(names) or spec['obj'] not in names:
        raise ValueError('files must be unique and explicitly include obj')
    if 'expected_topology' in spec and type(spec['expected_topology']) is not dict:
        raise ValueError('expected_topology must be an exact check_obj expectations object')
    if 'export_checks' in spec:
        checks = spec['export_checks']
        allowed = {'landmarks', 'panels', 'box_union', 'box_difference', 'extruded_profile',
                   'plane_capped_profile', 'self_intersections'}
        if type(checks) is not dict or not checks or checks.keys() - allowed:
            raise ValueError('export_checks requires explicit supported export checks; use top-level material_probes')
        if 'panels' in checks and (type(checks['panels']) is not dict or
                checks['panels'].keys() != {'vertices', 'faces', 'tolerance'}):
            raise ValueError('Handoff panels require explicit caller-authored vertices, faces and tolerance')
    if 'material_probes' in spec:
        options = spec['material_probes']
        if type(options) is not dict or options.keys() != {'probes', 'tolerance'}:
            raise ValueError('material_probes requires probes and tolerance')
        probes = options['probes']
        if type(probes) is not dict or not 1 <= len(probes) <= 1024:
            raise ValueError('material_probes requires 1..1024 named probes')
        if any(type(probe) is not dict or 'expected' not in probe for probe in probes.values()):
            raise ValueError('Every material probe requires explicit expected intervals')
    return spec


def _error(error):
    return {'ok': False, 'error_type': type(error).__name__, 'error': str(error)}


def _capture(function, *args, **kwargs):
    try:
        return function(*args, **kwargs)
    except (ValueError, OSError, TypeError, OverflowError) as error:
        return _error(error)


def _exact_positive_volume(path):
    from .mesh_rust_checks import verify
    return verify("positive_volume", path=path)


def check_handoff(directory, specification):
    """Check explicit sibling files with Rust diagnostics, without writing or sealing files.

    The contract is one connected, closed, consistently oriented, positive-volume
    manifold OBJ in metres. Optional expectations come only from the caller.
    Hashes identify supplied sources; they do not establish a native reopen.
    Malformed specifications raise ValueError. Check and file failures return
    ok=False, retaining individual check evidence and errors.
    """
    spec = _specification(specification)
    directory = Path(directory).resolve(strict=True)
    if not directory.is_dir():
        raise ValueError('Expected a handoff directory')
    report = {'ok': False, 'units': 'metres', 'specification': spec,
              'scope': 'supplied OBJ and explicit sibling file identity; no native process reopen',
              'files': {}, 'checks': {}}
    opened = []
    try:
        for name in spec['files']:
            path = directory / name
            snapshot, digest = _fingerprint(path)
            report['files'][name] = {'sha256': digest, 'size': snapshot[2]}
            opened.append((path, snapshot, digest))
    except (ValueError, OSError) as error:
        report['checks']['input_files'] = _error(error)
        return report
    checks = report['checks']
    checks['input_files'] = {'ok': True, 'count': len(opened)}
    obj = directory / spec['obj']
    topology = checks['topology'] = _capture(check_obj, obj, expected=spec.get('expected_topology'))
    orientation = checks['exact_orientation'] = _capture(_exact_positive_volume, obj)
    if 'counts' in topology:
        checks['closed_solid'] = {
            'ok': bool(topology['ok'] and topology['counts']['components'] == 1 and
                       topology['topology']['closed'] and topology['topology']['consistently_oriented'] and
                       orientation['ok']),
            'required': {'components': 1, 'closed': True, 'consistently_oriented': True,
                         'positive_exact_signed_volume': True}}
    else:
        checks['closed_solid'] = {'ok': False, 'error': 'Topology could not be audited'}
    checks['self_intersections'] = _capture(check_self_intersections, obj)
    for name, options in spec.get('export_checks', {}).items():
        checks['export_' + name] = _capture(check_export, obj, {name: options},
                                           mesh=None, scale=1, raise_on_failure=False)
        result = checks['export_' + name]
        if name in result:
            checks['export_' + name] = result[name]
    if 'material_probes' in spec:
        checks['material_probes'] = _capture(check_material_intervals_batched, obj, **spec['material_probes'])
    failures = []
    for path, before, digest in opened:
        try:
            current, after = _fingerprint(path)
            if after != digest or current != before:
                raise ValueError('File changed during handoff checks: ' + path.name)
            report['files'][path.name]['sha256_after'] = after
        except (ValueError, OSError) as error:
            failures.append(dict(file=path.name, **_error(error)))
    checks['input_integrity'] = {'ok': not failures, 'failures': failures}
    report['ok'] = all(result.get('ok') is True for result in checks.values())
    return report
