"""Closed indexed height grids on explicit, possibly uneven XY stations."""
from .mesh_cells import _interval
from .mesh_indexed import _sequence, indexed_surface
from .mesh_parameter_guard import parameter_value


def _stations(values):
    values = _sequence(values, "stations")
    if not 2 <= len(values) <= 33:
        raise ValueError("Use 2..33 authored stations per axis")
    values = [parameter_value(v) for v in values]
    if any(b <= a for a, b in zip(values, values[1:])):
        raise ValueError("Stations must be strictly increasing")
    return values


def height_grid_solid(x, y, heights, *, bottom, diagonal="planar",
                      coordinate_bound=1e6, max_rounding_error=1e-5, material=0):
    """Return one indexed action with upper/lower grids and vertical outside walls.

    heights[row_y][column_x] stores absolute Z as a literal, Parameter or
    ParameterReference. XY stations and bottom are finite literals. Diagonals
    are planar (quads), southwest_northeast, or southeast_northwest.
    """
    x, y = _stations(x), _stations(y)
    bottom = parameter_value(bottom)
    if diagonal not in ("planar", "southwest_northeast", "southeast_northwest"):
        raise ValueError("Unknown height grid diagonal")
    width, rows = len(x), len(y)
    if len(_sequence(heights, "heights")) != rows:
        raise ValueError("Supply one height row per Y station")
    for row in heights:
        if len(_sequence(row, "height row")) != width:
            raise ValueError("Supply one height per X station in each row")
        if any(_interval(h)[0] <= bottom for h in row):
            raise ValueError("Every upper height must stay above the bottom")
    layer = rows * width
    positions = [(u, v, bottom) for v in y for u in x]
    positions.extend((u, v, heights[j][i]) for j, v in enumerate(y) for i, u in enumerate(x))
    faces = []
    groups = {"bottom": [], "top": [], "walls": []}

    def face(group, loop):
        groups[group].append(len(faces))
        faces.append(loop)

    for j in range(rows - 1):
        for i in range(width - 1):
            a = j * width + i
            b, c, d = a + 1, a + width + 1, a + width
            face("bottom", [a, d, c, b])
            a, b, c, d = (n + layer for n in (a, b, c, d))
            if diagonal == "planar":
                face("top", [a, b, c, d])
            elif diagonal == "southwest_northeast":
                face("top", [a, b, c])
                face("top", [a, c, d])
            else:
                face("top", [a, b, d])
                face("top", [b, c, d])

    # Counterclockwise boundary viewed from +Z, so each outer wall points out.
    border = (list(range(width)) + list(range(2 * width - 1, layer, width))
              + list(range(layer - 2, layer - width - 1, -1))
              + list(range(layer - 2 * width, 0, -width)))
    for a, b in zip(border, border[1:] + border[:1]):
        face("walls", [a, b, b + layer, a + layer])
    return indexed_surface(positions, faces, face_groups=groups,
                           vertex_groups={"bottom": list(range(layer)), "top": list(range(layer, 2 * layer))},
                           coordinate_bound=coordinate_bound, max_rounding_error=max_rounding_error,
                           material=material)
