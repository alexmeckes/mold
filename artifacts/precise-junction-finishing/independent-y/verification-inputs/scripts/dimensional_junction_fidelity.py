"""Independent frozen Y fidelity acceptance, separate from the frozen target catalog.

Thresholds express authored relief and angular tolerances, never candidate deltas.
Adopted before completion candidates or shape tuning; original-panel gates are separate.
"""
import math

from dimensional_junction_oracles import oblique_y_regions, variant_parameters


def y_fidelity(measurement):
    variant = measurement['variant']
    expected = oblique_y_regions(variant)
    depth = variant_parameters(variant)['depth']
    limits = dict(height_error_rms=.05*depth, height_error_max=.15*depth,
                  normal_error_rms_degrees=5., normal_error_max_degrees=15.)
    failures, rows = [], []
    regions = measurement.get('regions', [])
    if measurement.get('coverage') != dict(required=1156, covered=1156, removed_samples=0):
        failures.append('complete physical coverage required')
    if [row.get('region') for row in regions] != expected:
        failures.append('all four unchanged physical domains required in declared order')
    for row in regions:
        metrics = row.get('metrics', {})
        name = row.get('region', {}).get('name')
        checks = {}
        if metrics.get('samples') != 289:
            failures.append(f'{name}: 289 height samples required')
        for metric, limit in limits.items():
            value = metrics.get(metric)
            passed = not isinstance(value, bool) and isinstance(value, (float, int)) and math.isfinite(value) and 0 <= value <= limit
            checks[metric] = dict(value=value, limit=limit, passed=passed)
            if not passed:
                failures.append(f'{name}: {metric}')
        rows.append(dict(domain=name, checks=checks))
    return dict(status='passed' if not failures else 'failed',
                policy='independent-y-fidelity-v1', variant=variant,
                limits=limits, domains=rows, failures=failures,
                rationale='height RMS <=5% and maximum <=15% of authored relief; normal RMS <=5 degrees and maximum <=15 degrees per domain')
