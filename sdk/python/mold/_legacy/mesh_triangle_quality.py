"""Thin transport for Rust's count-preserving planar triangle quality repair."""
from .mesh_quality import _bounded_json

__all__ = ['repair_triangle_quality']


def repair_triangle_quality(client, options, *, expected_revision):
    """Return Rust's authoritative result without retries or publication.

    ``options`` is the native options dictionary with explicit LodQualityLimits.
    Rust owns geometry, protected attributes, budgets and acceptance.
    """
    if type(expected_revision) is not int or not 0 <= expected_revision <= 2**64 - 1:
        raise ValueError('expected_revision must be a u64 Python integer')
    if type(options) is not dict:
        raise ValueError('options must be a native triangle quality options dictionary')
    request = _bounded_json({'command': 'repair_triangle_quality',
                            'expected_revision': expected_revision, 'options': options})
    response = client.call(request)
    if (type(response) is not dict or response.get('backend') != 'cpu-asset-derivation'
            or type(response.get('revision')) is not int
            or response['revision'] != expected_revision
            or type(response.get('document_id')) is not str or not response['document_id']
            or response.get('read_only') is not True or response.get('published') is not False):
        raise ValueError('Invalid triangle quality repair envelope')
    result = response.get('result')
    if (type(result) is not dict or type(result.get('success')) is not bool
            or type(result.get('changed')) is not bool
            or type(result.get('mesh')) is not dict
            or type(result.get('termination')) is not str or not result['termination']):
        raise ValueError('Invalid triangle quality repair result')
    return response
