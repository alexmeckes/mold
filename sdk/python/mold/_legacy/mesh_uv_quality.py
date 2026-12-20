"""Thin transport for explicit Rust UV quality policies; see docs/uv-quality.md."""
import copy
from .mesh_quality import _bounded_json, _finite

__all__ = ['assess_uv_quality', 'require_uv_quality']

_FLOAT_LIMITS = {'maximum_anisotropy': 1, 'minimum_texels_per_unit': 0,
                 'maximum_texels_per_unit': 0, 'maximum_density_ratio': 1}
_COUNT_LIMITS = {'maximum_overlap_pairs', 'maximum_degenerate_triangles',
                 'maximum_mirrored_triangles', 'maximum_out_of_tile_charts'}


def _require(condition):
    if not condition:
        raise ValueError('Invalid UV quality request or evidence')


def _u64(value):
    _require(type(value) is int and 0 <= value <= 2**64-1)


def assess_uv_quality(client, selection, options, *, expected_revision, token=None):
    """Return Rust's read-only assessment, including authoritative policy failure.

    No geometry or policy comparisons run in Python. Kernel errors propagate;
    requests are never retried or resubmitted. Inputs and returned evidence are
    bounded JSON snapshots, preserving full Python integer revisions and IDs.
    """
    _u64(expected_revision)
    if token is not None:
        _require(type(token) is str and bool(token))
    _require(type(selection) is str and bool(selection))
    _require(type(options) is dict and not options.keys() -
             {'channel', 'texture_size', 'limits', 'hotspot_limit'})
    _require(type(options.get('channel')) is int and options['channel'] in (0, 1))
    size = options.get('texture_size')
    _require(type(size) is list and len(size) == 2 and
             all(type(v) is int and 1 <= v <= 65536 for v in size))
    limits = options.get('limits')
    _require(type(limits) is dict and bool(limits) and
             not limits.keys() - (_FLOAT_LIMITS.keys() | _COUNT_LIMITS))
    for name, value in limits.items():
        if name in _COUNT_LIMITS:
            _u64(value)
        else:
            _require(_finite(value) and value >= _FLOAT_LIMITS[name])
    hotspot = options.get('hotspot_limit', 16)
    _require(type(hotspot) is int and 0 <= hotspot <= 64)
    resolved = {**options, 'hotspot_limit': hotspot}
    request = _bounded_json({'command': 'assess_uv_quality',
                            'expected_revision': expected_revision,
                            'selection': selection, 'options': resolved})
    if token is not None:
        request['token'] = token
    response = _bounded_json(client.call(copy.deepcopy(request)))
    _require(type(response) is dict and response.get('backend') == 'cpu-uv-quality'
             and type(response.get('document_id')) is str and bool(response['document_id'])
             and response.get('read_only') is True and response.get('document_changed') is False
             and type(response.get('selection')) is str and response['selection'] == selection)
    if token is not None:
        _require(response.get('candidate_scope') == 'prepared' and response.get('token') == token)
    else:
        # Older current-document responses omitted both fields.
        _require(response.get('candidate_scope', 'current_document') == 'current_document'
                 and response.get('token') is None)
    _u64(response.get('revision'))
    _require(response['revision'] == expected_revision)
    report = response.get('report')
    _require(type(report) is dict and type(report.get('passed')) is bool)
    echoed = report.get('options')
    _require(type(echoed) is dict and echoed.get('channel') == resolved['channel']
             and type(echoed.get('channel')) is int
             and echoed.get('texture_size') == resolved['texture_size']
             and type(echoed.get('texture_size')) is list
             and all(type(v) is int for v in echoed['texture_size'])
             and type(echoed.get('hotspot_limit')) is int and echoed['hotspot_limit'] == hotspot
             and type(echoed.get('limits')) is dict)
    # Rust serializes unset Option limits as null; do not invent defaults.
    echo_limits = {k: v for k, v in echoed['limits'].items() if v is not None}
    _require(echo_limits == limits and not echoed['limits'].keys() -
             (_FLOAT_LIMITS.keys() | _COUNT_LIMITS))
    for name, value in echo_limits.items():
        _require(type(value) is not bool and _finite(value))
        if name in _COUNT_LIMITS:
            _u64(value)
    checks = report.get('checks')
    _require(type(checks) is list and bool(checks))
    metrics = set()
    for check in checks:
        _require(type(check) is dict and type(check.get('metric')) is str
                 and bool(check['metric']) and check['metric'] not in metrics
                 and type(check.get('passed')) is bool and _finite(check.get('limit'))
                 and 'actual' in check and (check['actual'] is None or _finite(check['actual'])))
        _require(check['actual'] is not None or check['passed'] is False)
        metrics.add(check['metric'])
    _require(metrics == set(limits))
    for check in checks:
        _require(check['limit'] == limits[check['metric']])
    _require(report['passed'] == all(c['passed'] for c in checks))
    for name in ('triangle_count', 'chart_count', 'overlap_pair_count',
                 'degenerate_triangles', 'mirrored_triangles', 'out_of_tile_charts'):
        _u64(report.get(name))
    for name in ('anisotropy_max', 'density_ratio'):
        _require(name in report and (report[name] is None or _finite(report[name])))
    for name in ('density_min', 'density_max'):
        _require(_finite(report.get(name)))
    _require(type(report.get('witnesses_truncated')) is bool)
    witnesses = report.get('witnesses')
    _require(type(witnesses) is list and len(witnesses) <= hotspot)
    for witness in witnesses:
        _require(type(witness) is dict and type(witness.get('metric')) is str
                 and witness['metric'] in metrics)
        for name in ('face', 'other_face', 'triangle', 'other_triangle'):
            _require(name in witness)
            if witness[name] is not None:
                _u64(witness[name])
                if name in ('triangle', 'other_triangle'):
                    _require(witness[name] <= 2**32-1)
        _require('actual' in witness and
                 (witness['actual'] is None or _finite(witness['actual'])))
    return response


def require_uv_quality(client, selection, options, *, expected_revision, token=None):
    """Return passing evidence or raise ValueError carrying ``assessment``.

    This helper never commits or discards a prepared candidate.
    """
    assessment = assess_uv_quality(client, selection, options,
                                   expected_revision=expected_revision, token=token)
    if not assessment['report']['passed']:
        error = ValueError('UV quality assessment failed')
        error.assessment = assessment
        raise error
    return assessment
