"""Independent metre-based dimension gates; see dimension-policy.md."""
from copy import deepcopy
from fractions import Fraction as F
import math
import json

from .mesh_measure import _number, _specification
from .mesh_panel_check import simple_prism_checks
from .mesh_profile_check import profile_boxes


def _volume_interval(center, tolerance):
    tolerance = _number(tolerance)
    if tolerance < 0:
        raise ValueError('volume_tolerance must be nonnegative cubic metres')
    low, high = center-F(tolerance), center+F(tolerance)
    # Round toward the interior: no admitted value exceeds the requested error.
    def endpoint(value, up):
        try:
            result = float(value)
        except OverflowError:
            raise ValueError('volume interval exceeds finite f64 range') from None
        if not math.isfinite(result):
            raise ValueError('volume interval exceeds finite f64 range')
        if (F(result) < value if up else F(result) > value):
            result = math.nextafter(result, math.inf if up else -math.inf)
        return result
    lo, hi = endpoint(low, True), endpoint(high, False)
    if not F(lo) <= center <= F(hi):
        raise ValueError('volume_tolerance cannot enclose exact volume with finite f64 endpoints')
    return {'min': lo, 'max': hi}


def _policy(vertices, volume, holes, *, tolerance, volume_tolerance, max_triangles,
            samples, export_checks, components=1, euler_characteristic=None):
    checks = {'components': components, 'boundary_loop_count': 0,
              'euler_characteristic': (2-2*holes if euler_characteristic is None
                                       else euler_characteristic),
              'max_triangles': max_triangles,
              'bounds': {'min': [min(p[a] for p in vertices) for a in range(3)],
                         'max': [max(p[a] for p in vertices) for a in range(3)],
                         'tolerance': tolerance},
              'volume': _volume_interval(volume, volume_tolerance)}
    if samples is not None:
        checks['samples'] = deepcopy(samples)
    _specification(checks)
    return {'checks': checks, 'export_checks': export_checks}


def simple_prism_policy(outline, height, *, plane='xy', origin=(0, 0, 0),
                        tolerance, volume_tolerance, max_triangles, samples=None):
    """Return build/revise/patch_source kwargs from independent metre dimensions.

    Either winding and simple concave outlines are accepted. Positive depth follows
    +Z/-Y/+X in xy/xz/yz. Volume is exact represented outline area times height;
    translations do not change it. All checks supplement exact panel coverage.
    """
    export = simple_prism_checks(outline, height, plane=plane, origin=origin,
                                 tolerance=tolerance)
    loop = [tuple(F(x) for x in p) for p in outline]
    area2 = sum(a[0]*b[1]-a[1]*b[0] for a,b in zip(loop, loop[1:]+loop[:1]))
    return _policy(export['panels']['vertices'], abs(area2)*F(height)/2, 0,
                   tolerance=tolerance, volume_tolerance=volume_tolerance,
                   max_triangles=max_triangles, samples=samples, export_checks=export)


def rectangular_profile_policy(outer, holes, *, axis, interval, tolerance,
                               volume_tolerance, max_triangles, samples=None):
    """Return dimension and exact surface-coverage gates for a rectangular profile.

    Rectangles use {'min': [u,v], 'max': [u,v]} on the remaining XYZ axes in
    increasing order. Interval and all coordinates are metres. Default samples
    are axial misses through safely representable hole interiors; explicit samples
    replace those defaults, including an empty dict to disable them.
    """
    boxes = profile_boxes(outer, holes, axis=axis, interval=interval)
    tolerance = _number(tolerance)
    if tolerance < 0 or tolerance > 1e30:
        raise ValueError('tolerance must be nonnegative and <= 1e30 metres')
    def area(rect):
        return ((F(rect['max'][0])-F(rect['min'][0])) *
                (F(rect['max'][1])-F(rect['min'][1])))
    volume = (area(outer)-sum(map(area, holes))) * (F(interval[1])-F(interval[0]))
    if samples is None:
        samples = {}
        depth = 'XYZ'.index(axis)
        transverse = [a for a in range(3) if a != depth]
        for i, hole in enumerate(holes):
            center = [float((F(hole['min'][a])+F(hole['max'][a]))/2) for a in range(2)]
            # A miss remains unambiguous inside the authored tolerance envelope.
            if all(F(hole['min'][a])+F(tolerance) < F(center[a]) <
                   F(hole['max'][a])-F(tolerance) for a in range(2)):
                point = [0., 0., 0.]
                point[depth] = interval[0]
                for a, value in zip(transverse, center):
                    point[a] = value
                direction = [0., 0., 0.]
                direction[depth] = 1.
                samples[f'hole_{i}_axial_miss'] = {
                    'kind': 'ray', 'origin': point, 'direction': direction, 'hit': False}
    export = {'extruded_profile': {'outer': deepcopy(outer), 'holes': deepcopy(holes),
                                   'axis': axis, 'interval': list(interval),
                                   'tolerance': tolerance}}
    return _policy([b[k] for b in boxes for k in ('min', 'max')], volume, len(holes),
                   tolerance=tolerance, volume_tolerance=volume_tolerance,
                   max_triangles=max_triangles, samples=samples, export_checks=export)


def _resolve_dimensions(arguments, keys, declared, overrides):
    """Resolve caller-owned dimensions only inside geometry, with bounded traversal."""
    if type(declared) is not dict or len(declared) > 128 or any(
            type(name) is not str or not 1 <= len(name) <= 128 for name in declared):
        raise ValueError('dimensions must map up to 128 distinct names to metre values')
    values = {name: _number(value) for name, value in declared.items()}
    if overrides is not None:
        if type(overrides) is not dict or overrides.keys() - values.keys():
            raise ValueError('target values must refer to declared dimensions')
        values.update({name: _number(value) for name, value in overrides.items()})
    used = set()
    remaining = 4096

    def resolve(node, depth):
        nonlocal remaining
        remaining -= 1
        if remaining < 0 or depth > 8:
            raise ValueError('dimension target exceeds traversal limits')
        if isinstance(node, dict):
            if 'parameter' in node:
                name = node['parameter']
                if (node.keys() - {'parameter', 'scale', 'offset'}
                        or type(name) is not str or name not in values):
                    raise ValueError('invalid reference to an independent dimension')
                used.add(name)
                if len(node) == 1:
                    return values[name]
                scale = _number(node.get('scale', 1))
                product = values[name] * scale
                if product == 0 and values[name] != 0 and scale != 0:
                    raise ValueError('dimension multiplication underflows f64')
                return _number(product + _number(node['offset'])) if 'offset' in node else _number(product)
            return {key: resolve(value, depth+1) for key,value in node.items()}
        if isinstance(node, (list, tuple)):
            return [resolve(value, depth+1) for value in node]
        return node

    for key in keys & arguments.keys():
        arguments[key] = resolve(arguments[key], 0)
    if used != values.keys():
        raise ValueError('every declared dimension must appear in the target geometry')


def indexed_cage_policy(positions, faces, *, tolerance, volume_tolerance,
                        max_triangles, face_groups=None, vertex_groups=None,
                        coordinate_bound=1e6, max_rounding_error=1e-5,
                        material=0, samples=None):
    """Independently check every authored panel and exact cage volume."""
    from .mesh_cage_policy import cage_policy
    from .mesh_indexed import indexed_surface
    from .mesh_solid_policy import _signed_volume
    # Validate the same bounded native declaration without evaluating or rewriting it.
    indexed_surface(positions, faces, face_groups=face_groups, vertex_groups=vertex_groups,
                    coordinate_bound=coordinate_bound, max_rounding_error=max_rounding_error,
                    material=material)
    policy = cage_policy(positions, faces, tolerance=tolerance, max_triangles=max_triangles)
    policy['checks']['volume'] = _volume_interval(_signed_volume(positions, faces), volume_tolerance)
    if samples is not None:
        policy['checks']['samples'] = deepcopy(samples)
    _specification(policy['checks'])
    return policy


def _dimension_policy_definition(kind):
    """Shared accepted fields and compiler for target validation and discovery."""
    common = {'tolerance', 'volume_tolerance', 'max_triangles'}
    if kind == 'indexed_cage':
        function = indexed_cage_policy
        geometry = {'positions'}
        required = common | geometry | {'faces'}
        optional = {'face_groups', 'vertex_groups', 'coordinate_bound',
                    'max_rounding_error', 'material', 'samples'}
    elif kind == 'simple_prism':
        function = simple_prism_policy
        geometry = {'outline', 'height', 'origin'}
        required = common | {'outline', 'height'}
        optional = {'plane', 'origin', 'samples'}
    elif kind == 'rectangular_profile':
        function = rectangular_profile_policy
        geometry = {'outer', 'holes', 'interval'}
        required = common | {'outer', 'holes', 'axis', 'interval'}
        optional = {'samples'}
    elif kind == 'box_union':
        from .mesh_solid_policy import box_union_policy
        function = box_union_policy
        geometry = {'boxes'}
        required = common | geometry
        optional = {'samples', 'grid_panels'}
    elif kind == 'box_difference':
        from .mesh_solid_policy import box_difference_policy
        function = box_difference_policy
        geometry = {'boxes', 'cutters'}
        required = common | geometry
        optional = {'samples', 'grid_panels'}
    elif kind == 'plane_capped_profile':
        from .mesh_plane_profile_policy import plane_capped_profile_policy
        function = plane_capped_profile_policy
        geometry = {'outer', 'holes', 'lower', 'upper'}
        required = common | {'outer', 'lower', 'upper'}
        optional = {'holes', 'samples', 'coordinate_bound', 'max_rounding_error', 'cap_triangulation'}
    elif kind == 'separable_height_grid':
        from .mesh_relief_policy import separable_height_grid_policy
        function = separable_height_grid_policy
        geometry = {'x', 'y', 'f', 'g', 'base', 'bottom'}
        required = common | geometry
        optional = {'samples', 'coordinate_bound', 'max_rounding_error'}
    elif kind == 'rectangular_sections':
        from .mesh_rectangular_sections_policy import rectangular_sections_policy
        function = rectangular_sections_policy
        geometry = {'sections'}
        required = common | geometry | {'axis'}
        optional = {'samples', 'coordinate_bound', 'max_rounding_error'}
    elif kind == 'faceted_sections':
        from .mesh_solid_policy import faceted_sections_policy
        function = faceted_sections_policy
        geometry = {'sections'}
        required = common | geometry | {'sides'}
        optional = {'plane', 'rotation_degrees', 'samples'}
    else:
        raise ValueError('unknown dimension policy kind')
    return function, geometry, required, optional | {'material_probes', 'self_intersections'}


def dimension_policy_from_spec(spec, *, target_values=None):
    """Compile a target using independent dimensions and optional revised values."""
    if type(spec) is not dict:
        raise ValueError('dimension policy requires an object')
    kind = spec.get('kind')
    function, geometry, required, optional = _dimension_policy_definition(kind)
    arguments = {key: value for key, value in spec.items() if key not in ('kind', 'dimensions')}
    if kind == 'plane_capped_profile':
        arguments.setdefault('holes', [])
    if not required <= arguments.keys() or arguments.keys() - required - optional:
        raise ValueError('dimension policy has unknown or missing fields')
    if kind == 'plane_capped_profile':
        cap_triangulation = arguments.pop('cap_triangulation', 'legacy_first_ear')
        if type(cap_triangulation) is not str or cap_triangulation not in ('legacy_first_ear', 'quality_ears_v1'):
            raise ValueError('cap_triangulation requires legacy_first_ear or quality_ears_v1')
    if 'dimensions' in spec or target_values is not None:
        _resolve_dimensions(arguments, geometry, spec.get('dimensions', {}), target_values)
    contacts = 'self_intersections' in arguments
    if contacts:
        options = arguments.pop('self_intersections')
        if type(options) is not dict or options:
            raise ValueError('self_intersections requires an empty object')
    probes = arguments.pop('material_probes', None)
    if 'material_probes' in spec:
        from .mesh_material_intervals import validate_material_probes
        if type(probes) is not dict or probes.keys() != {'probes', 'tolerance'}:
            raise ValueError('material_probes requires probes and tolerance')
        validate_material_probes(**probes, require_expected=True)
    policy = function(**arguments)
    if 'material_probes' in spec:
        policy['export_checks']['material_probes'] = deepcopy(probes)
    if contacts:
        policy['export_checks']['self_intersections'] = {}
    return policy


def retained_dimension_policy(spec, *, target_values=None):
    """Validate a bounded JSON descriptor and retain references with revised values."""
    pending = [(spec, 0)]
    nodes = 0
    while pending:
        value, depth = pending.pop()
        nodes += 1
        if nodes > 4096 or depth > 32:
            raise ValueError('dimension target exceeds depth/node limits')
        if value is None or type(value) in (str, bool, int):
            continue
        if type(value) is float and math.isfinite(value):
            continue
        if type(value) is dict and all(type(key) is str for key in value):
            children = value.values()
        elif type(value) is list:
            children = value
        else:
            raise ValueError('dimension target requires finite JSON values')
        if len(children) > 4096:
            raise ValueError('dimension target exceeds node limits')
        pending.extend((child, depth + 1) for child in children)
    if len(json.dumps(spec, ensure_ascii=False, allow_nan=False).encode()) > 65536:
        raise ValueError('dimension target exceeds 64 KiB')
    compiled = dimension_policy_from_spec(spec, target_values=target_values)
    retained = deepcopy(spec)
    if target_values is not None:
        retained.setdefault('dimensions', {}).update(target_values)
    return retained, compiled


def read_saved_dimension_target(client, snapshot, *, require_current=True):
    """Read a native target and guard its identity/revision before any model edit."""
    result = client.call({'command': 'read_dimension_target'})
    if any(result.get(key) != snapshot.get(key) for key in ('document_id', 'revision')):
        raise ValueError('Saved dimension target belongs to a different document snapshot')
    if require_current and (result.get('target') is None or
                            result.get('target_revision') != snapshot['revision']):
        raise ValueError('Saved dimension target is missing or stale for the input revision')
    return result


def recorded_drawing_changes(client, snapshot, revised_target):
    """Compare the current original target to the target verified on revised reopen."""
    from .mesh_revision_compare import compare_fields
    from .mesh_output import program_digest

    original = read_saved_dimension_target(client, snapshot, require_current=False)
    if original['target'] is None or original['target_revision'] != snapshot['revision']:
        return None
    before = original['target']
    return {**compare_fields(before, revised_target, max_changes=8),
            'before_sha256': program_digest(before),
            'after_sha256': program_digest(revised_target)}


def prepare_dimension_policy(client=None, snapshot=None, *, dimension_policy=None,
                             use_saved_target=False, target_values=None,
                             checks=None, export_checks=None):
    """Keep independent target resolution separate from retained model parameters."""
    if type(use_saved_target) is not bool:
        raise ValueError('use_saved_target must be a boolean')
    requested = dimension_policy is not None or use_saved_target
    if requested and (checks is not None or export_checks is not None):
        raise ValueError('dimension_policy/use_saved_target cannot be mixed with raw checks or export_checks')
    if use_saved_target:
        if dimension_policy is not None:
            raise ValueError('Choose dimension_policy or use_saved_target')
        if client is None or snapshot is None:
            raise ValueError('use_saved_target requires a loaded source document')
        dimension_policy = read_saved_dimension_target(client, snapshot)['target']
    if not requested:
        if target_values is not None:
            raise ValueError('target_values requires dimension_policy or use_saved_target')
        return None, checks, export_checks
    retained, compiled = retained_dimension_policy(dimension_policy, target_values=target_values)
    return retained, compiled['checks'], compiled['export_checks']
