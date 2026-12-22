"""Compile one caller-authored drawing to editable native geometry and target checks."""
from copy import deepcopy

from .mesh_author import build
from .mesh_boxes import box_solid
from .mesh_dimension_policy import retained_dimension_policy, _dimension_policy_definition
from .mesh_parameter_guard import parameter_value
from .mesh_program import Parameter, Program
from .mesh_sections import parallel_loft, _negative
from .mesh_solid import Plane, Polygon, RegularPolygon, Sketch, SolidProgram


def _drawing_descriptions():
    # Geometry examples are deliberately small literal shapes, ready for draw --spec.
    rectangle = {'min': [0, 0], 'max': [1, 1]}
    square = [[0, 0], [1, 0], [1, 1], [0, 1]]
    return {
        'indexed_cage': (
            'Closed connected authored indexed polygon cage', 'move-indexed-regions',
            'positions: XYZ Scalars; faces: outward local-index polygon loops. '
            'Optional face_groups and vertex_groups map names to local indices. '
            'Require 4..256 vertices/faces and at most 1024 corners; no welding or repair. '
            'Native coordinate_bound, max_rounding_error and material are preserved. '
            'transform-indexed-region applies a 3x4 affine matrix to a counted original region; '
            'bound coordinates retain their parameter identity and slope through local offsets.',
            {'positions': [[0,0,0],[1,0,0],[0,1,0],[0,0,1]],
             'faces': [[0,2,1],[0,1,3],[0,3,2],[1,2,3]]}),
        'box_union': (
            'Union of axis-aligned XYZ boxes', 'edit-box-face',
            'boxes: [{min: [x,y,z], max: [x,y,z]}], strictly increasing bounds. '
            'grid_panels=true checks all exposed grid panels.',
            {'boxes': [{'min': [0, 0, 0], 'max': [1, 1, 1]}], 'grid_panels': True}),
        'box_difference': (
            'Fused axis-aligned boxes with rectangular cuts, pockets or tunnels', 'edit-box-faces',
            'boxes and cutters each contain XYZ {min, max} bounds. The material is '
            'the union of boxes minus the union of cutters. Reuse the same literal or '
            'the same parameter, scale and offset wherever operands share a plane. Bind a cutter extent to '
            'a named dimension for later edits, or select literal planes with edit-box-faces. '
            'grid_panels=true checks all exposed panels.',
            {'boxes': [{'min': [0, 0, 0], 'max': [2, 1, 1]}],
             'cutters': [{'min': [1, 0, 0.5], 'max': [2, 1, 1]}], 'grid_panels': True}),
        'rectangular_sections': (
            'Solid through world-axis rectangular sections', 'edit-section-dimension',
            'axis: X/Y/Z; 2..32 sections: {station, min: [u,v], max: [u,v]}. '
            'Stations strictly increase along the positive world axis. UV is YZ/XZ/XY '
            'for X/Y/Z respectively; straight sides and capped ends.',
            {'axis': 'Z', 'sections': [{'station': 0, **rectangle},
                                     {'station': 1, **rectangle}]}),
        'faceted_sections': (
            'Solid through regular polygon sections', None,
            'sides: polygon vertex count; sections: {station, radius, center?: [u,v]}. '
            'Stations strictly increase along plane normal: xy +Z, xz -Y, yz +X. '
            'plane defaults to xy; rotation_degrees defaults to 0 (first vertex +u).',
            {'sides': 4, 'sections': [{'station': 0, 'radius': 1},
                                    {'station': 1, 'radius': 1}]}),
        'rectangular_profile': (
            'Extruded rectangle with rectangular through-holes', None,
            'outer and each holes entry: {min: [u,v], max: [u,v]}; holes may be []. '
            'axis: X/Y/Z; interval: [low,high] in world-axis coordinates. '
            'UV is the remaining axes in XYZ order, including XZ for Y.',
            {'axis': 'Z', 'outer': rectangle, 'holes': [], 'interval': [0, 1]}),
        'simple_prism': (
            'Extruded simple polygon', 'edit-prism-corner',
            'outline: ordered [u,v] corners; height: positive extrusion depth. '
            'plane defaults to xy; xy/xz/yz normals are +Z/-Y/+X. '
            'origin defaults to world [0,0,0]. Either simple winding is accepted.',
            {'outline': square, 'height': 1}),
        'plane_capped_profile': (
            'XY polygon with holes between tilted planes', 'edit-profile-corner',
            'outer: ordered XY pairs; holes: [{name, points: XY pairs}] (default []). '
            'lower/upper: [intercept,x_slope,y_slope], z=intercept+x_slope*x+y_slope*y. '
            'cap_triangulation: quality_ears_v1 ranks cap triangle shape without moving corners; '
            'omitted or legacy_first_ear preserves the original triangulation policy. '
            'Upper must remain strictly above lower throughout the profile. For one bound '
            'corner use edit-profile-corner --local-offset to preserve its shared control.',
            {'outer': square, 'lower': [0, 0, 0], 'upper': [1, 0, 0]}),
        'separable_height_grid': (
            'Closed XY grid with additive piecewise-linear heights', 'edit-height-knot',
            'x/y: strictly increasing world knots; f/g: matching height contributions. '
            'Top z=(base+f[i])+g[j]; bottom is a constant lower Z plane. '
            'Literal knot edits change a contribution at an exact x or y station.',
            {'x': [0, 1], 'y': [0, 1], 'f': [0, 0], 'g': [0, 0],
             'base': 1, 'bottom': 0}),
    }


def describe_drawing(kind=None):
    """Return JSON-ready drawing discovery without invoking the geometry engine."""
    descriptions = _drawing_descriptions()
    if kind is None:
        return {'kinds': [{'kind': name, 'shape': shape,
                           'edit_commands': ['edit-dimension', 'edit-dimensions'] + ([edit] if edit else [])
                           + (['edit-box-faces'] if name == 'box_union' else [])
                           + (['transform-indexed-region'] if name == 'indexed_cage' else [])}
                          for name, (shape, edit, _, _) in descriptions.items()],
                'next': 'python3 -m mesh describe-drawing KIND'}
    if type(kind) is not str or kind not in descriptions:
        raise ValueError('unknown drawing kind; choose: ' + ', '.join(descriptions))
    shape, edit, coordinates, geometry_example = descriptions[kind]
    _, geometry, required, optional = _dimension_policy_definition(kind)
    result = {
        'kind': kind, 'shape': shape,
        'required_fields': sorted(required | {'kind'}),
        'optional_fields': sorted(optional | {'dimensions'}),
        'bindable_geometry_fields': sorted(geometry),
        'coordinates': 'Lengths are metres; no unit conversion. ' + coordinates,
        'quality': 'tolerance: surface distance in metres; volume_tolerance: cubic metres; '
                   'max_triangles: delivery triangle budget. Optional material_probes checks occupied intervals on the exported OBJ. Samples and precision guards '
                   'supplement these checks; all native guards remain authoritative. '
                   'Optional self_intersections:{} checks exported triangle contacts. '
                   + ('Verified rectangular-section and indexed-cage receipts include this check automatically; '
                      'the retained drawing and quality policy are unchanged.'
                      if kind in ('rectangular_sections', 'indexed_cage') else
                      'Other drawings opt in explicitly.'),
        'dimensions': 'Optional dimensions maps names to values. Bind geometry with '
                      '{"parameter":"name","scale":1,"offset":0}. Each declared name '
                      'requires an actual geometry binding and explicit min/max bounds. '
                      'For dimensions, save {"drawing": SPEC, "parameter_bounds": '
                      '{"name":{"min":LOW,"max":HIGH}}}; literals need no envelope.',
        'example': {'kind': kind, **geometry_example, 'tolerance': 1e-5,
                    'volume_tolerance': 1e-4, 'max_triangles': 64},
        'edit_path': {'named_dimensions': 'edit-dimension --source SOURCE --name NAME '
                                        '--expect OLD --to NEW --out FRESH_OUT',
                      'dimension_batch': 'edit-dimensions --source SOURCE '
                                         '--change NAME OLD NEW [--change NAME OLD NEW ...] '
                                         '--out FRESH_OUT',
                      'literal_coordinates': (f'{edit}'
                                              + (' or edit-box-faces' if kind == 'box_union' else '')
                                              + (' or transform-indexed-region' if kind == 'indexed_cage' else '')
                                              + f'; run python3 -m mesh {edit} --help '
                                              'for exact guarded selectors' if edit else
                                              'Declare a bound named dimension before building; '
                                              'this kind has no literal-coordinate edit command.')},
        'delivery': 'Save example as drawing.json. In your delivery directory run '
                    'python3 -m mesh draw --spec drawing.json --out . --binary BINARY --reference. '
                    'Use ./mesh-cli in a standalone bundle or the built target/release/mesh-cli '
                    'from the repository. Existing native, OBJ and receipt filenames are protected. '
                    'For a new project directory choose --out artifacts/local/PROJECT. --reference explicitly '
                    'selects CPU execution; omit it for GPU execution. Python: '
                    'compile_drawing(example, parameter_bounds={}) or build_drawing(example, '
                    'parameter_bounds={}, binary=BINARY, out=FRESH_OUT, reference=True).',
        'verification': 'draw and the supported edit commands retain the drawing target, '
                        'reopen native delivery in a fresh process, compare OBJ bytes, check '
                        'the complete revised target and write a receipt. Preserve the original '
                        'source and unchanged quality policies; inspect with python3 -m mesh '
                        'inspect --source SOURCE --dimension-target --binary BINARY --reference.',
    }

    if kind in ('box_union', 'box_difference'):
        result['edit_path']['literal_plane_batch'] = {
            'command': 'edit-box-faces --source SOURCE --changes-file changes.json --out FRESH_OUT',
            'changes': [{'operand': 'cutters' if kind == 'box_difference' else 'boxes',
                         'axis': 'z', 'side': 'min' if kind == 'box_difference' else 'max',
                         'old': 0.5 if kind == 'box_difference' else 1,
                         'value': 0.6 if kind == 'box_difference' else 1.25, 'count': 1}],
            'guards': 'Resolve all exact literal matches against the original drawing; count must match. '
                      'Include all shared plane endpoints. Final plane order, native precision and unchanged '
                      'quality policies must pass before atomic publication.',
        }
    if kind in ('simple_prism', 'plane_capped_profile'):
        result['authoring_helpers'] = {
            'polygon_loop': 'Python: from mesh import polygon_loop; '
                            'polygon_loop((radius_x, radius_y), center=(0, 0), segments=32, '
                            'clockwise=False, rotation_degrees=0) returns unclosed literal XY vertices. '
                            'Use for simple_prism.outline, plane_capped_profile.outer or hole points. '
                            'Radii must be positive; segments must be 3..64. No snapping or rounding.',
        }
    return result


def compile_drawing(spec, *, parameter_bounds=None):
    """Return an editable native Program; bounds map each dimension to {min,max}.

    Drawing lengths are metres. Target compilation validates the drawing schema;
    construction below independently maps supported bindings to native Scalars.
    Native guards remain authoritative over the entire declared parameter domain.
    """
    drawing, _ = retained_dimension_policy(spec)
    if parameter_bounds is None:
        parameter_bounds = {}
    return _drawing_program(drawing, parameter_bounds)


def _drawing_program(drawing, parameter_bounds):
    """Compile geometry from a drawing already checked by retained_dimension_policy."""
    dimensions = drawing.get('dimensions', {})
    if type(parameter_bounds) is not dict or parameter_bounds.keys() != dimensions.keys():
        raise ValueError('parameter_bounds must supply exactly every declared dimension name')
    parameters = {}
    for name, value in dimensions.items():
        bounds = parameter_bounds[name]
        if type(bounds) is not dict or bounds.keys() != {'min','max'}:
            raise ValueError('each parameter bound requires exactly min and max')
        low, high = parameter_value(bounds['min']), parameter_value(bounds['max'])
        if not low <= value <= high:
            raise ValueError('parameter bounds must contain the original drawing value')
        parameters[name] = Parameter(name, value, low, high)

    used = set()
    def scalar(value):
        if type(value) is dict:
            if not {'parameter'} <= value.keys() or value.keys()-{'parameter','scale','offset'}:
                raise ValueError('drawing Scalar requires parameter and optional scale/offset')
            name = value['parameter']
            if name not in parameters:
                raise ValueError('unknown drawing dimension')
            used.add(name)
            # Always retain the authored affine expression, including identity refs.
            return parameters[name].ref(scale=value.get('scale',1), offset=value.get('offset',0))
        parameter_value(value)
        return value

    def vector(values):
        return [scalar(value) for value in values]

    def rectangle(rect):
        lo,hi = vector(rect['min']), vector(rect['max'])
        return Polygon([lo,[hi[0],lo[1]],hi,[lo[0],hi[1]]])

    kind = drawing['kind']
    if kind == 'indexed_cage':
        from .mesh_indexed import indexed_surface
        program = Program().add('body', indexed_surface(
            [vector(point) for point in drawing['positions']], drawing['faces'],
            face_groups=drawing.get('face_groups'), vertex_groups=drawing.get('vertex_groups'),
            coordinate_bound=drawing.get('coordinate_bound', 1e6),
            max_rounding_error=drawing.get('max_rounding_error', 1e-5),
            material=drawing.get('material', 0)))
    elif kind == 'simple_prism':
        plane = getattr(Plane, drawing.get('plane','xy'))(vector(drawing.get('origin',[0,0,0])))
        program = (SolidProgram().sketch('section', Sketch(Polygon([vector(p) for p in drawing['outline']])))
                   .extrude('body','section', scalar(drawing['height']),plane=plane))
    elif kind in ('box_union', 'box_difference'):
        def bound_boxes(items):
            return [{side: vector(box[side]) for side in ('min', 'max')} for box in items]
        stock = bound_boxes(drawing['boxes'])
        if kind == 'box_union':
            program = box_solid(stock)
        else:
            from .mesh_boxes import box_difference
            program = box_difference(stock, bound_boxes(drawing['cutters']))
    elif kind == 'plane_capped_profile':
        params = {
            'outer': [vector(point) for point in drawing['outer']],
            'holes': [{'name': hole['name'], 'points': [vector(point) for point in hole['points']]}
                      for hole in drawing.get('holes', [])],
            'lower': vector(drawing['lower']), 'upper': vector(drawing['upper']),
            'coordinate_bound': drawing.get('coordinate_bound', 1e6),
            'max_rounding_error': drawing.get('max_rounding_error', 1e-5),
            'material': 0,
        }
        if drawing.get('cap_triangulation', 'legacy_first_ear') != 'legacy_first_ear':
            params['cap_triangulation'] = drawing['cap_triangulation']
        program = Program().add('body', kind, params=params)
    elif kind == 'separable_height_grid':
        params = {key: vector(drawing[key]) for key in ('x', 'y', 'f', 'g')}
        params.update({key: scalar(drawing[key]) for key in ('base', 'bottom')})
        params.update(coordinate_bound=drawing.get('coordinate_bound', 1e6),
                      max_rounding_error=drawing.get('max_rounding_error', 1e-5),
                      material=0)
        program = Program().add('body', 'separable_height_grid', params=params)
    elif kind == 'faceted_sections':
        sections = []
        for section in drawing['sections']:
            sections.append((scalar(section['station']), RegularPolygon(
                scalar(section['radius']), sides=drawing['sides'],
                center=vector(section.get('center',[0,0])),
                rotation_degrees=drawing.get('rotation_degrees',0))))
        program = parallel_loft(sections, plane=drawing.get('plane','xy'))
    elif kind == 'rectangular_sections':
        axis = drawing['axis']
        sections = [(scalar(section['station']), rectangle(section))
                    for section in drawing['sections']]
        # XZ's normal is -Y. Reverse the complete station/profile pairs so
        # correspondence and outward caps follow that normal, while the input
        # drawing remains ordered along world +Y. Negation stays native affine.
        if axis == 'Y':
            sections = [(_negative(station), profile)
                        for station, profile in reversed(sections)]
        program = parallel_loft(sections, plane={'X':'yz','Y':'xz','Z':'xy'}[axis])
    elif kind == 'rectangular_profile':
        profile = Sketch(rectangle(drawing['outer']), {
            f'hole_{i}': rectangle(hole) for i,hole in enumerate(drawing['holes'])})
        lo,hi = vector(drawing['interval'])
        axis = drawing['axis']
        plane = {'X':'yz','Y':'xz','Z':'xy'}[axis]
        stations = [_negative(hi),_negative(lo)] if axis == 'Y' else [lo,hi]
        program = parallel_loft([(station,profile) for station in stations],plane=plane)
    else:
        raise ValueError('unsupported drawing kind')
    if used != parameters.keys():
        raise ValueError('every drawing dimension must have an actual native Scalar binding')
    if isinstance(program, dict):
        program = Program().add('body', program)
    # Force serialization now so the review object contains valid declarations.
    program.program()
    return program


def build_drawing(spec, *, parameter_bounds=None, binary, out='.', reference=False,
                  verify=True, receipt=True):
    """Compile and deliver one drawing with separately implemented target checks."""
    program = compile_drawing(spec, parameter_bounds=parameter_bounds)
    return build(program, binary=binary, out=out, reference=reference, verify=verify,
                 receipt=receipt, dimension_policy=deepcopy(spec))
