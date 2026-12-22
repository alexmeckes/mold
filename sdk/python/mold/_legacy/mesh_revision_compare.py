"""Read-only comparison of independently reopened ordinary native checkpoints.

This compares retained values, not common ancestry or transaction history. Each
change domain has its own max_changes budget; counts always cover the full diff.
Large values and paths are explicitly omitted with size/hash metadata.
"""
from copy import deepcopy
import hashlib
import json
import math
from pathlib import Path

from .mesh_kernel import Client
from .mesh_program import ProgramDocument
from .mesh_receipt import _file
from .mesh_source_edit import _equal

_MAX_CHANGES = 4096
_MAX_VALUE_BYTES = 4096


def _limit(value):
    if type(value) is not int or not 0 <= value <= _MAX_CHANGES:
        raise ValueError('max_changes must be an integer in 0..4096')


def _validate_json(value):
    # Accept native-sized data, but reject cycles, excessive depth and non-JSON
    # Python objects before recursive traversal or serialization.
    stack = [(value, 0)]
    nodes = 0
    while stack:
        item, depth = stack.pop()
        nodes += 1
        if depth > 128 or nodes > 4_000_000:
            raise ValueError('comparison JSON exceeds depth/node limits')
        if item is None or type(item) in (str, bool, int):
            continue
        if type(item) is float and math.isfinite(item):
            continue
        if type(item) is dict and all(type(key) is str for key in item):
            children = item.values()
        elif type(item) is list:
            children = item
        else:
            raise ValueError('comparison requires finite JSON values with string object keys')
        stack.extend((child, depth + 1) for child in children)


def _encoded(value):
    return json.dumps(value, sort_keys=True, ensure_ascii=True,
                      allow_nan=False, separators=(',', ':')).encode('utf-8')


def _bounded(entry, name, value):
    raw = _encoded(value)
    if len(raw) <= _MAX_VALUE_BYTES:
        entry[name] = deepcopy(value)
    else:
        entry[name + '_omitted'] = True
        entry[name + '_summary'] = {'json_bytes': len(raw),
            'sha256': hashlib.sha256(raw).hexdigest(), 'type': type(value).__name__}


def compare_fields(before, after, *, max_changes=32):
    """Compare exact JSON values with deterministic, bounded leaf-change details.

    Object keys sort lexically and array indices numerically. An added/removed
    container expands to its leaves (an empty container is one leaf); replacing
    unlike types is one change. Missing differs from null, booleans from numbers,
    integers from floats, and positive from negative floating-point zero.

    max_changes limits returned entries, not total_changes. Each path/value whose
    canonical JSON encoding exceeds 4096 bytes is omitted and has explicit
    *_omitted and *_summary metadata. An omitted path cannot be used as an edit
    address; its hash identifies the exact path. Hashes are informational only.
    """
    _limit(max_changes)
    _validate_json(before)
    _validate_json(after)
    changes = []
    total = 0

    def record(path, old_present, old, new_present, new):
        nonlocal total
        total += 1
        if len(changes) >= max_changes:
            return
        entry = {'kind': ('replaced' if old_present and new_present else
                          'removed' if old_present else 'added'),
                 'old_present': old_present, 'new_present': new_present}
        _bounded(entry, 'path', path)
        if old_present:
            _bounded(entry, 'old', old)
        if new_present:
            _bounded(entry, 'new', new)
        changes.append(entry)

    def missing(value, path, added):
        if type(value) is dict and value:
            for key in sorted(value):
                missing(value[key], path + [key], added)
        elif type(value) is list and value:
            for i, child in enumerate(value):
                missing(child, path + [i], added)
        else:
            record(path, not added, value, added, value)

    def walk(old, new, path):
        if type(old) is dict and type(new) is dict:
            for key in sorted(old.keys() | new.keys()):
                if key not in old:
                    missing(new[key], path + [key], True)
                elif key not in new:
                    missing(old[key], path + [key], False)
                else:
                    walk(old[key], new[key], path + [key])
        elif type(old) is list and type(new) is list:
            for i in range(max(len(old), len(new))):
                if i >= len(old):
                    missing(new[i], path + [i], True)
                elif i >= len(new):
                    missing(old[i], path + [i], False)
                else:
                    walk(old[i], new[i], path + [i])
        elif not _equal(old, new):
            record(path, True, old, True, new)

    walk(before, after, [])
    return {'changed': total != 0, 'total_changes': total,
            'returned_changes': len(changes), 'changes': changes,
            'truncated': total > len(changes)}


def _u64(value):
    return type(value) is int and 0 <= value < 2**64


def _identity(snapshot):
    if (type(snapshot) is not dict or type(snapshot.get('document_id')) is not str
            or not snapshot['document_id'] or not _u64(snapshot.get('revision'))):
        raise ValueError('native inspection must supply document identity and u64 revision')
    return snapshot['document_id'], snapshot['revision']


def _read(path, binary, reference):
    with Client(binary, reference=reference) as client:
        snapshot = ProgramDocument(client).load(path)
        identity = _identity(snapshot)
        program = snapshot.get('program')
        if (type(program) is not dict or type(program.get('parameters')) is not dict
                or type(program.get('steps')) is not list
                or type(program.get('version')) is not int):
            raise ValueError('An active ordinary native construction program is required')
        target = client.call({'command': 'read_dimension_target'})
        if _identity(target) != identity or not {'target', 'target_revision'} <= target.keys():
            raise ValueError('dimension target does not match the loaded snapshot')
        stamp = target['target_revision']
        if target['target'] is None:
            if stamp is not None:
                raise ValueError('missing dimension target must have a null revision stamp')
        elif (type(target['target']) is not dict or not _u64(stamp)
              or stamp > snapshot['revision']):
            raise ValueError('dimension target has an invalid revision stamp or payload')
        capabilities = client.call({'command': 'capabilities'})
        if type(capabilities) is not dict or type(capabilities.get('backend')) is not str:
            raise ValueError('executor discovery must supply the actual backend')
        if type(snapshot.get('mesh')) is not dict:
            raise ValueError('native inspection must supply ordinary mesh diagnostics')
        _validate_json(program)
        _validate_json(target['target'])
        _validate_json(snapshot['mesh'])
        return snapshot, target, capabilities['backend']


def _stamp(target, revision):
    return {'target_revision': target['target_revision'],
            'present': target['target'] is not None,
            'current': target['target'] is not None and target['target_revision'] == revision}


def _physical(mesh):
    keys = ('vertices', 'edges', 'faces', 'triangles', 'boundary_edges', 'components',
            'euler_characteristic', 'bounds', 'surface_area', 'signed_volume')
    if not set(keys) <= mesh.keys() or type(mesh.get('boundary_loops')) is not list:
        raise ValueError('native inspection omitted physical mesh summary fields')
    result = {key: deepcopy(mesh[key]) for key in keys}
    result['boundary_loop_count'] = len(mesh['boundary_loops'])
    return result


def compare_revisions(before, after, *, binary, reference=False, max_changes=32):
    """Independently load two checkpoints and compare retained ordinary state.

    Requires the same document identity and a strictly later after revision.
    Both files are hashed before either load and after both independent clients
    close. Stale optional targets remain inspectable and are explicitly stamped.
    Program-base equality and shared history are not established by this API.
    """
    _limit(max_changes)
    if type(reference) is not bool:
        raise ValueError('reference must be a boolean')
    paths = [Path(before).resolve(strict=True), Path(after).resolve(strict=True)]
    # Match the native loader's 64 MiB cap, checking regular files without
    # blocking on special files and retaining filesystem identity across loads.
    files = [_file(path.parent, path.name, 64 * 1024 * 1024) for path in paths]
    hashes = [item[0] for item in files]
    states = [_read(path, binary, reference) for path in paths]
    if [_file(path.parent, path.name, 64 * 1024 * 1024) for path in paths] != files:
        raise ValueError('checkpoint changed during revision comparison')
    old, new = [state[0] for state in states]
    if old['document_id'] != new['document_id']:
        raise ValueError('revision comparison requires the same document identity')
    if new['revision'] <= old['revision']:
        raise ValueError('after must have a strictly later revision')
    sources = []
    for path, digest, (snapshot, target, executor) in zip(paths, hashes, states):
        sources.append({'path': str(path), 'sha256': digest,
            'document_id': snapshot['document_id'], 'revision': snapshot['revision'],
            'executor': executor, 'dimension_target_stamp': _stamp(target, snapshot['revision'])})
    targets = compare_fields(states[0][1]['target'], states[1][1]['target'], max_changes=max_changes)
    targets.update(before_stamp=sources[0]['dimension_target_stamp'],
                   after_stamp=sources[1]['dimension_target_stamp'])
    summary_old, summary_new = _physical(old['mesh']), _physical(new['mesh'])
    mesh = compare_fields(summary_old, summary_new, max_changes=max_changes)
    mesh.update(native_inspection_changed=not _equal(old['mesh'], new['mesh']),
                before=summary_old, after=summary_new,
                comparison_scope='physical summary; native_inspection_changed compares complete native inspect mesh',
                physical_summary_changed=not _equal(summary_old, summary_new))
    limitation = 'Native inspection does not expose the retained program base; base equality is not compared.'
    return {'ok': True, 'schema_version': 1, 'before': sources[0], 'after': sources[1],
            'max_changes': max_changes, 'change_budget': 'per_domain',
            'program': compare_fields(old['program'], new['program'], max_changes=max_changes),
            'dimension_target': targets, 'mesh': mesh,
            'program_base': {'compared': False, 'limitation': limitation},
            'limitations': [limitation,
                'Matching document identity and increasing revisions do not prove common history or a parent-child edit.',
                'Selection, output, component, history and receipt metadata are outside these change domains.',
                'Physical diagnostics describe represented ordinary geometry in model units; they are not drawing or export quality acceptance.']}
