"""Read-only discovery for one indexed step of an ordinary program snapshot."""
from collections import Counter, defaultdict

from .mesh_parameter_guard import parameter_value
from .mesh_revision_compare import _identity
from .mesh_surface_plan import SurfacePlan


def select_step(program, step=None):
    """Require a unique top-level indexed_surface, optionally by exact name."""
    if step is not None and (type(step) is not str or not step):
        raise ValueError("Choose an exact indexed_surface step name")
    if not isinstance(program, dict) or not isinstance(program.get("steps"), list):
        raise ValueError("An active ordinary program from a full load or inspect is required")
    steps = program["steps"]
    names = [item["name"] for item in steps if item["action"]["kind"] == "indexed_surface"]
    if step is None:
        if not names:
            raise ValueError("No top-level indexed_surface step in this program")
        if len(names) > 1:
            raise ValueError("Multiple top-level indexed_surface steps, choose a step by name: "
                             + ", ".join(names))
        step = names[0]
    if step not in names or sum(s["name"] == step for s in steps) != 1:
        raise ValueError(f"Expected one top-level indexed_surface step named {step!r}")
    return step


def _bindings(params, points, limit, truncated, *, compact):
    # Preserve first occurrence order so paired coordinates of one authored
    # point or row are shown together even when control names sort differently.
    axes = defaultdict(Counter)
    members = defaultdict(set)
    guards = defaultdict(list)
    for index, position in enumerate(params["positions"]):
        for axis, scalar in zip("xyz", position):
            if isinstance(scalar, dict) and scalar.get("scale", 1) != 0:
                name = scalar["parameter"]
                axes[name][axis] += 1
                members[name].add(index)
    for field in ("coordinate_bound", "max_rounding_error"):
        scalar = params[field]
        if isinstance(scalar, dict) and scalar.get("scale", 1) != 0:
            guards[scalar["parameter"]].append(field)

    names = list(dict.fromkeys([*axes, *guards]))
    if len(names) > limit:
        truncated["step_bindings"] = len(names) - limit
    result = {}
    for name in names[:limit]:
        indices = members[name]
        entry = {}
        if indices:
            entry.update(axes=dict(axes[name]), count=len(indices))
            first = points[min(indices)]
            shared = {axis: first[i] for i, axis in enumerate("xyz")
                      if all(points[j][i] == first[i] for j in indices)}
            if shared:
                entry["at"] = shared
            if not compact:
                overlaps = {group: len(indices.intersection(values))
                            for group, values in params.get("vertex_groups", {}).items()}
                groups = [(group, n) for group, n in overlaps.items() if n]
                if groups:
                    entry["groups"] = dict(groups[:limit])
                elif len(shared) < 2:
                    entry["sample"] = list(first)
                if len(groups) > limit:
                    truncated[f"step_bindings.{name}.groups"] = len(groups) - limit
        if name in guards:
            entry["guards"] = guards[name]
        result[name] = entry
    return result


def _selectors(params, points):
    # Vertex counts for a face group cover its unique corners, even if the
    # same name also exists as a vertex group.
    z = max(point[2] for point in points)
    examples = [dict(where={"z": z}, count=sum(p[2] == z for p in points))]
    if params.get("vertex_groups"):
        name, indices = next(iter(params["vertex_groups"].items()))
        examples.append(dict(group=name, count=len(indices)))
    if params.get("face_groups"):
        name, faces = next(iter(params["face_groups"].items()))
        corners = {i for f in faces for i in params["faces"][f]}
        examples.append(dict(face_group=name, count=len(corners)))
    return examples


def edit_info(snapshot, *, step=None, limit=8, detail="full"):
    """Describe an indexed source before any downstream modeling actions.

    parameters covers the whole program. step_bindings counts nonzero affine
    references by axis, distinct vertices, their shared coordinates (at) and
    vertex group intersections. An ungrouped region with fewer than two
    constant axes includes one sample xyz. Guards are listed separately. levels contains
    [authored coordinate, vertex count] pairs in descending frequency order.
    limit caps bindings, overlaps per binding and levels per axis. truncated
    reports omitted counts. Each selector can be passed to SurfacePlan.points.
    With detail="compact", controls joins each value with the displayed
    binding's count, axes, shared coordinates and guards. Steps without
    displayed vertex bindings also include groups, levels and selectors.
    """
    if detail not in ("full", "compact"):
        raise ValueError("detail must be 'full' or 'compact'")
    if type(limit) is not int or not 1 <= limit <= 256:
        raise ValueError("limit must be an integer in 1..256")
    document_id, revision = _identity(snapshot)
    program = snapshot.get("program")
    step = select_step(program, step)
    params = next(s["action"]["params"] for s in program["steps"] if s["name"] == step)
    controls = program["parameters"]
    surface = SurfacePlan(params, controls)
    points = surface._vertices
    compact = detail == "compact"
    values = {name: parameter_value(control["value"]) for name, control in controls.items()}
    truncated = {}
    bindings = _bindings(params, points, limit, truncated, compact=compact)
    report = dict(document_id=document_id, revision=revision, step=step, truncated=truncated)
    if compact:
        report["controls"] = {name: dict(value=value, **bindings.get(name, {}))
                              for name, value in values.items()}
        # A control's direct effect is enough to choose a dimension. A literal
        # surface needs the selection data below to locate the editable region.
        if any("count" in binding for binding in bindings.values()):
            return report

    summary = surface.summary()
    if not compact:
        coordinates = list(zip(*points))
        bounds = dict(min=list(map(min, coordinates)), max=list(map(max, coordinates)))
        report.update(parameters=values, step_bindings=bindings, bounds=bounds,
                      vertex_count=summary["vertex_count"], face_count=summary["face_count"])
    levels = {}
    for axis in "xyz":
        info = surface.levels(axis, limit=limit)
        levels[axis] = [[item["where"][axis], item["count"]] for item in info["levels"]]
        if info["truncated"]:
            truncated[f"levels.{axis}"] = info["distinct"] - limit
    report.update(vertex_groups=summary["vertex_groups"], face_groups=summary["face_groups"],
                  levels=levels, selectors=_selectors(params, points))
    return report
