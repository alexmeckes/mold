"""Read-only byte matching against supplied ordinary delivery receipt evidence."""
import hashlib
import json
import math
import os
from pathlib import Path, PureWindowsPath
import re
import stat

MAX_RECEIPT_BYTES = 32 * 1024 * 1024
MAX_DELIVERY_BYTES = 1024 * 1024 * 1024
MAX_NODES = 1_000_000
_HEX = re.compile(r'[0-9a-f]{64}\Z')
_EXPORTS = {'landmarks', 'panels', 'box_union', 'box_difference', 'extruded_profile', 'plane_capped_profile', 'material_probes', 'self_intersections'}


def _file_identity(value):
    if os.name == 'nt':
        # On Windows (CPython 3.12+), os.lstat() reports CreationTime in
        # st_ctime_ns while os.fstat() reports ChangeTime; st_birthtime_ns
        # matches across both calls.
        return (value.st_dev, value.st_ino, value.st_size, value.st_mtime_ns,
                getattr(value, 'st_birthtime_ns', None))
    return (value.st_dev, value.st_ino, value.st_size, value.st_mtime_ns, value.st_ctime_ns)


def _require(condition, message):
    if not condition:
        raise ValueError('Delivery receipt: ' + message)


def _digest(value):
    return type(value) is str and _HEX.fullmatch(value) is not None


def _pairs(pairs):
    result = {}
    for key, value in pairs:
        _require(key not in result, 'duplicate JSON field')
        result[key] = value
    return result


def _file(directory, name, limit, *, read=False):
    """Open a regular sibling without following links or blocking on special files."""
    return _stream_regular(directory/name, limit, context='Delivery receipt', read=read)


def _stream_regular(path, limit, *, context, read=False, copy_to=None):
    """Hash one bounded regular file, optionally retaining or streaming its bytes."""
    name = path.name

    def check(condition, message):
        if not condition:
            raise ValueError(f'{context}: {message}')

    try:
        original = path.lstat()
        check(stat.S_ISREG(original.st_mode), f'{name} must be a regular file')
        flags = (os.O_RDONLY | getattr(os, 'O_NOFOLLOW', 0)
                 | getattr(os, 'O_NONBLOCK', 0) | getattr(os, 'O_BINARY', 0))
        descriptor = os.open(path, flags)
    except OSError as error:
        raise ValueError(f'{context}: cannot open regular file {name}: {error.strerror}') from None
    before = os.fstat(descriptor)
    if not stat.S_ISREG(before.st_mode) or _file_identity(before) != _file_identity(original):
        os.close(descriptor)
        raise ValueError(f'{context}: {name} changed while opening')
    with os.fdopen(descriptor, 'rb') as stream:
        check(before.st_size <= limit, f'{name} exceeds byte limit')
        digest, chunks, size = hashlib.sha256(), [], 0
        while chunk := stream.read(min(1024*1024, limit+1-size)):
            size += len(chunk)
            check(size <= limit, f'{name} exceeds byte limit')
            digest.update(chunk)
            if read:
                chunks.append(chunk)
            if copy_to is not None:
                copy_to.write(chunk)
        after = os.fstat(stream.fileno())
        check(_file_identity(before) == _file_identity(after)
              and before.st_ctime_ns == after.st_ctime_ns
              and size == before.st_size,
              f'{name} changed while reading')
        try:
            current = path.lstat()
        except OSError as error:
            raise ValueError(f'{context}: {name} changed while reading') from error
        check(stat.S_ISREG(current.st_mode) and _file_identity(current) == _file_identity(after),
              f'{name} changed while reading')
    return digest.hexdigest(), b''.join(chunks) if read else None, _file_identity(after)


def _read(raw):
    def invalid(value):
        raise ValueError('Delivery receipt: nonfinite JSON number')
    try:
        result = json.loads(raw, object_pairs_hook=_pairs, parse_constant=invalid)
    except (RecursionError, UnicodeError, json.JSONDecodeError) as error:
        raise ValueError('Delivery receipt: invalid or excessive JSON nesting') from error
    pending, count = [(result, 0)], 0
    while pending:
        value, depth = pending.pop()
        count += 1
        _require(count <= MAX_NODES and depth <= 64, 'JSON exceeds node/depth limits')
        if type(value) is float:
            _require(math.isfinite(value), 'nonfinite JSON number')
        if type(value) is dict:
            pending.extend((child, depth+1) for child in value.values())
        elif type(value) is list:
            pending.extend((child, depth+1) for child in value)
    _require(type(result) is dict, 'expected an object')
    return result


def _identity(value):
    _require(type(value) is dict and type(value.get('document_id')) is str
             and 1 <= len(value['document_id']) <= 128
             and type(value.get('revision')) is int and 0 <= value['revision'] < 2**64,
             'missing document/revision identity')
    return value['document_id'], value['revision']


def _passed(value, label):
    _require(type(value) is dict and value.get('ok') is True, f'{label} did not record success')
    pending = [value]
    while pending:
        node = pending.pop()
        if type(node) is dict:
            _require('ok' not in node or node['ok'] is True, f'{label} contains failed evidence')
            for key in ('issues', 'expected_mismatches'):
                _require(key not in node or node[key] == [], f'{label} contains issues or mismatches')
            pending.extend(node.values())
        elif type(node) is list:
            pending.extend(node)


def check_delivery_receipt(receipt):
    """Match exact native/OBJ sibling bytes to a supplied verified delivery record.

    No engine, geometry audit, native reopen, repair or writes occur. Success means
    the current siblings match hashes in an internally consistent supplied record;
    receipts are unsigned and this cannot authenticate a modified receipt. Recorded
    historical directory paths are never opened. Missing, unsupported or malformed
    records raise ValueError; valid records with changed bytes return ok=False.
    """
    path = Path(receipt).absolute()
    _require(path.name in ('original-receipt.json', 'revised-receipt.json'),
             'expected original-receipt.json or revised-receipt.json')
    directory = path.parent
    receipt_hash, raw, receipt_identity = _file(directory, path.name, MAX_RECEIPT_BYTES, read=True)
    report = _read(raw)
    delivery = report.get('delivery_receipt')
    _require(type(delivery) is dict and delivery.get('schema') in (
        'mesh_author_delivery_v1', 'mesh_source_edit_delivery_v1'), 'unsupported receipt schema')
    source_edit = delivery['schema'] == 'mesh_source_edit_delivery_v1'
    revised = path.name == 'revised-receipt.json'
    _require(not source_edit or revised, 'source edit requires revised receipt')
    names = {'native': 'revised-native.mesh.json' if revised else 'native.mesh.json',
             'obj': 'revised.obj' if revised else 'model.obj', 'receipt': path.name}
    _require(delivery.get('expected_filenames') == names, 'unexpected sibling filenames')
    paths = report.get('paths')
    _require(type(paths) is dict and paths.keys() == names.keys(), 'invalid recorded paths')
    for key, name in names.items():
        value = paths[key]
        _require(type(value) is str and len(value) <= 4096 and '\x00' not in value
                 and (PureWindowsPath(value).name if '\\' in value else Path(value).name) == name, 'recorded path does not match sibling filename')
    hashes = delivery.get('sha256')
    _require(type(hashes) is dict and hashes.keys() == {'native', 'obj'}
             and all(map(_digest, hashes.values())), 'invalid native/OBJ SHA-256 values')
    identity = _identity(report)
    _require((source_edit and 'ok' not in report) or report.get('ok') is True,
             'report did not record success')
    verification = report.get('verification')
    _require(type(verification) is dict and _identity(verification) == identity,
             'reopen document/revision mismatch')
    _require(verification.get('reproducible_export_bytes') is True
             and verification.get('submitted_export_from_second_fresh_process') is True,
             'missing successful fresh-process native reopen evidence')
    _require(verification.get('export_sha256') == hashes['obj'], 'reopen export hash mismatch')
    _require(_digest(verification.get('retained_program_sha256')), 'missing retained program hash')
    topology = verification.get('obj_topology')
    _passed(topology, 'reopen OBJ topology')
    counts, properties = topology.get('counts'), topology.get('topology')
    _require(type(counts) is dict and type(properties) is dict, 'missing OBJ topology counts')
    for key in ('vertices', 'triangles', 'components', 'boundary_edges', 'boundary_loops'):
        _require(type(counts.get(key)) is int and counts[key] >= 0, 'invalid OBJ topology counts')
    _require(type(properties.get('euler_characteristic')) is int, 'missing OBJ Euler characteristic')
    for key in ('edge_manifold', 'vertex_manifold', 'consistently_oriented', 'closed'):
        _require(type(properties.get(key)) is bool, 'invalid OBJ topology flags')
    _require(all(properties[key] for key in ('edge_manifold', 'vertex_manifold',
                                            'consistently_oriented')), 'failed OBJ topology flags')
    def consistent(measurements):
        for key, target in (('vertices', 'vertices'), ('triangles', 'triangles'),
                            ('components', 'components'), ('boundary_edges', 'boundary_edges'),
                            ('boundary_loop_count', 'boundary_loops')):
            if key in measurements:
                _require(type(measurements[key]) is int and measurements[key] == counts[target],
                         'recorded topology counts disagree')
        if 'euler_characteristic' in measurements:
            _require(measurements['euler_characteristic'] == properties['euler_characteristic'],
                     'recorded Euler characteristic disagrees')
    if not source_edit:
        _require(type(report.get('mesh')) is dict, 'missing author mesh summary')
        consistent(report['mesh'])
    checks = report.get('checks')
    if checks is not None:
        _passed(checks, 'native checks')
        _require(_identity(checks) == identity, 'native checks document/revision mismatch')
        _require(type(checks.get('measurements')) is dict, 'missing native measurements')
        consistent(checks['measurements'])
        _require(type(checks['measurements'].get('samples')) is dict, 'invalid native sample evidence')
    exports = report.get('export_checks', {})
    _require(type(exports) is dict and not exports.keys()-_EXPORTS, 'unsupported export checks')
    for name, evidence in exports.items():
        _passed(evidence, 'export '+name)
        if name == 'self_intersections':
            _require(evidence.get('scope') == 'exported_obj_triangles'
                     and type(evidence.get('triangle_count')) is int
                     and evidence['triangle_count'] == counts['triangles']
                     and type(evidence.get('tested_pairs')) is int
                     and 0 <= evidence['tested_pairs'] <= counts['triangles']*(counts['triangles']-1)//2
                     and type(evidence.get('issue_count')) is int
                     and evidence['issue_count'] == 0 and evidence.get('issues') == [],
                     'invalid exported triangle intersection evidence')
    locality = None
    edit = report.get('edit_receipt')
    _require(not source_edit or edit is not None, 'missing source edit evidence')
    if edit is not None:
        _require(revised and type(edit) is dict and edit.get('document_id') == identity[0]
                 and edit.get('output_revision') == identity[1]
                 and type(edit.get('input_revision')) is int
                 and 0 <= edit['input_revision'] < identity[1], 'invalid recorded edit identity')
        _require(edit.get('unchanged_retained_program_fields') is True
                 and edit.get('program_digest_scope') == 'inspected_program_definition'
                 and _digest(edit.get('source_sha256'))
                 and _digest(edit.get('before_program_sha256'))
                 and edit.get('after_program_sha256') == verification['retained_program_sha256'],
                 'inconsistent recorded edit evidence')
        locality = {key: edit[key] for key in ('input_revision', 'output_revision',
            'source_sha256', 'unchanged_retained_program_fields', 'program_digest_scope')}
        for key in ('changed_step_count', 'changed_field_count', 'selected_vertex_count',
                    'changed_coordinate_count', 'unchanged_coordinate_count', 'total_coordinate_count'):
            if key in report:
                _require(type(report[key]) is int and report[key] >= 0, 'invalid locality counts')
                locality[key] = report[key]
        if 'drawing_changes' in edit:
            from .mesh_output import program_digest
            drawing = edit['drawing_changes']
            current = verification.get('dimension_target')
            _require(type(drawing) is dict and type(current) is dict
                     and current.get('target_revision') == identity[1]
                     and type(current.get('target')) is dict
                     and _digest(drawing.get('before_sha256'))
                     and drawing.get('after_sha256') == program_digest(current['target']),
                     'inconsistent drawing change evidence')
            entries, count = drawing.get('changes'), drawing.get('total_changes')
            _require(type(count) is int and count >= 0 and type(entries) is list
                     and len(entries) == min(count, 8)
                     and type(drawing.get('returned_changes')) is int
                     and drawing['returned_changes'] == len(entries)
                     and drawing.get('changed') is (count > 0)
                     and drawing.get('truncated') is (count > len(entries)),
                     'invalid recorded drawing change count')
            locality['drawing_changes'] = drawing
        if type(edit.get('parameters')) is dict:
            parameters = edit['parameters']
            locality['parameter_change_count'] = (parameters.get('count') if
                parameters.get('encoding') == 'sha256_of_canonical_changes' else len(parameters))
    files = {key: _file(directory, names[key], MAX_DELIVERY_BYTES)
             for key in ('native', 'obj')}
    actual = {key: value[0] for key, value in files.items()}
    # Re-read the receipt last to reject concurrent replacement during hashing.
    _require(_file(directory, path.name, MAX_RECEIPT_BYTES)[0] == receipt_hash,
             'receipt changed while checking siblings')
    for name, expected in [(names[key], value[2]) for key, value in files.items()] + [(path.name, receipt_identity)]:
        final = (directory/name).lstat()
        _require(stat.S_ISREG(final.st_mode) and _file_identity(final) == expected,
                 'delivery changed while checking siblings')
    matches = {key: actual[key] == hashes[key] for key in actual}
    native_summary = None
    if checks is not None:
        measured = checks['measurements']
        native_summary = {key: measured[key] for key in ('components', 'euler_characteristic',
            'triangles', 'boundary_edges', 'boundary_loop_count', 'signed_volume_m3', 'bounds_m') if key in measured}
        native_summary['sample_count'] = len(measured.get('samples', {}))
    return {'ok': all(matches.values()), 'scope': 'digest_match_against_supplied_record',
            'receipt_authenticated': False, 'engine_calls': 0,
            'receipt_sha256': receipt_hash, 'schema': delivery['schema'],
            'document_id': identity[0], 'revision': identity[1],
            'paths': {key: str(path.parent/name) for key, name in names.items()},
            'sha256': {'recorded': hashes, 'actual': actual}, 'matches': matches,
            'issues': [key+'_sha256_mismatch' for key in matches if not matches[key]],
            'recorded_reopen': {'fresh_process': True, 'reproducible_export_bytes': True,
                'export_sha256': verification['export_sha256'], 'executed_now': False,
                'backend': verification.get('backend'), 'adapter': verification.get('adapter')},
            'recorded_checks': {'native': native_summary,
                'exports': [{ 'name': name, **{key: evidence[key] for key in
                    ('source', 'policy', 'tolerance', 'scope', 'limitations',
                     'triangle_count', 'tested_pairs', 'issue_count') if key in evidence}}
                    for name, evidence in exports.items()]},
            'recorded_topology': {'counts': {key: counts[key] for key in
                ('vertices', 'triangles', 'components', 'boundary_edges', 'boundary_loops')},
                **properties, 'self_intersections': topology.get('self_intersections')},
            'recorded_edit_locality': locality}
