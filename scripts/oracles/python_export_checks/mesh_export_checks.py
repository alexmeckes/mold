"""Check the staged triangulated OBJ before publishing an ordinary native model."""
from python_export_checks.mesh_measure import _convert
from python_export_checks.mesh_obj_check import check_landmarks


def _native_panels(mesh, scale):
    from python_export_checks.mesh_panel_check import MAX_VERTICES, MAX_FACES, MAX_CORNERS
    if len(mesh["vertex_details"]) > MAX_VERTICES or len(mesh["face_details"]) > MAX_FACES:
        raise ValueError("Native cage exceeds bounded panel check size")
    if sum(len(face["vertices"]) for face in mesh["face_details"]) > MAX_CORNERS:
        raise ValueError("Native cage exceeds bounded panel corner count")
    vertices = []
    indices = {}
    for vertex_id, point in mesh["vertex_details"].items():
        indices[int(vertex_id)] = len(vertices)
        vertices.append([_convert(x, scale) for x in point])

    faces = []
    for face in mesh["face_details"]:
        if face["hole_starts"]:
            raise ValueError("Panel checks support simple face loops; this native face has holes")
        faces.append([indices[v] for v in face["vertices"]])
    return vertices, faces


def _section_verification_checks(specification, target):
    """Add bounded closed-drawing verification without changing the retained policy."""
    if isinstance(target, dict) and target.get("kind") in ("rectangular_sections", "indexed_cage"):
        return dict(specification or {}, self_intersections={})
    return specification


def check_export(path, specification, *, mesh, scale, raise_on_failure=True):
    """Run the requested checks on the actual staged OBJ in metres."""
    if (not isinstance(specification, dict) or not specification
            or specification.keys() - {"landmarks", "panels", "box_union", "box_difference", "extruded_profile", "plane_capped_profile", "material_probes", "self_intersections"}):
        raise ValueError("export_checks accepts landmarks, panels, box_union, box_difference, extruded_profile, plane_capped_profile, material_probes or self_intersections")
    if type(raise_on_failure) is not bool:
        raise ValueError("raise_on_failure must be a bool")
    report = {}
    if "landmarks" in specification:
        options = specification["landmarks"]
        if (not isinstance(options, dict) or not {"points", "tolerance"} <= options.keys()
                or options.keys() - {"points", "tolerance", "cover_all"}):
            raise ValueError("Landmarks require points and tolerance; cover_all is optional")
        report["landmarks"] = check_landmarks(path, **options)
    if "panels" in specification:
        from python_export_checks.mesh_panel_check import check_panels
        options = specification["panels"]
        if not isinstance(options, dict):
            raise ValueError("Panel checks require a specification")
        if options.keys() == {"tolerance"}:
            vertices, faces = _native_panels(mesh, scale)
            source = "native_face_loops"
        elif options.keys() == {"vertices", "faces", "tolerance"}:
            vertices, faces = options["vertices"], options["faces"]
            source = "caller_face_loops"
        else:
            raise ValueError("Panels require tolerance; supply vertices and faces together")
        report["panels"] = check_panels(path, vertices, faces, tolerance=options["tolerance"])
        report["panels"]["source"] = source
    if "box_union" in specification:
        from python_export_checks.mesh_box_check import check_box_union
        options = specification["box_union"]
        if (not isinstance(options, dict) or not {"boxes", "tolerance"} <= options.keys()
                or options.keys() - {"boxes", "tolerance", "grid_panels"}):
            raise ValueError("Box union checks require boxes and tolerance in metres; grid_panels is optional")
        report["box_union"] = check_box_union(path, **options)
    if "box_difference" in specification:
        from python_export_checks.mesh_box_check import check_box_difference
        options = specification["box_difference"]
        if (not isinstance(options, dict) or not {"boxes", "cutters", "tolerance"} <= options.keys()
                or options.keys() - {"boxes", "cutters", "tolerance", "grid_panels"}):
            raise ValueError("Box difference checks require boxes, cutters and tolerance in metres; grid_panels is optional")
        report["box_difference"] = check_box_difference(path, **options)
    if "extruded_profile" in specification:
        from python_export_checks.mesh_profile_check import check_extruded_profile
        options = specification["extruded_profile"]
        required = {"outer", "holes", "axis", "interval", "tolerance"}
        if (not isinstance(options, dict) or not required <= options.keys()
                or options.keys() - required - {"grid_panels"}):
            raise ValueError("Extruded profile requires outer, holes, axis, interval and tolerance")
        report["extruded_profile"] = check_extruded_profile(path, **options)
    if "plane_capped_profile" in specification:
        from python_export_checks.mesh_plane_profile_policy import check_plane_capped_profile
        options = specification["plane_capped_profile"]
        required = {"outer", "holes", "lower", "upper", "tolerance"}
        if (not isinstance(options, dict) or not required <= options.keys()
                or options.keys()-required-{"max_triangles", "coordinate_bound", "max_rounding_error"}):
            raise ValueError("Plane-capped profile requires outer, holes, lower, upper and tolerance")
        report["plane_capped_profile"] = check_plane_capped_profile(path, **options)
    if "material_probes" in specification:
        from python_export_checks.mesh_material_intervals import check_material_intervals, validate_material_probes
        options = specification["material_probes"]
        if type(options) is not dict or options.keys() != {"probes", "tolerance"}:
            raise ValueError("material_probes requires probes and tolerance")
        validate_material_probes(**options, require_expected=True)
        report["material_probes"] = check_material_intervals(path, **options)
    if "self_intersections" in specification:
        from python_export_checks.mesh_triangle_contacts import check_self_intersections
        if type(specification["self_intersections"]) is not dict or specification["self_intersections"]:
            raise ValueError("self_intersections requires an empty object")
        report["self_intersections"] = check_self_intersections(path)
    for name, result in report.items():
        if raise_on_failure and not result["ok"]:
            raise ValueError(f"Export {name} check failed: {result}")
    return report
