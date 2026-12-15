"""Twenty independent game mesh drawings. Revisions are curator-only during builds."""
from copy import deepcopy

# Each batch contains a planar silhouette, a faceted loft, a through-bore,
# a height field and a recessed prop. Distances are in metres.
RULES = {
    "outline": "Extrude the listed counterclockwise XY outline from z=0 to height.",
    "loft": "Horizontal regular polygon rings with sides vertices each. A row is [z, center_x, center_y, radius]. Vertex zero is on +X, winding CCW seen from above. Join matching indices with planar panels, close both ends.",
    "sleeve": "Hollow regular polygon sleeve. Rows are [z, outer_radius, inner_radius] at XY origin. Both rings have sides vertices, starting on +X, CCW seen from above. Connect matching indices. Close the annular ends. Leave the central passage open.",
    "terrain": "Rectangular solid from z=0 to a piecewise triangular top. heights rows advance along y, columns along x at the supplied coordinates. Split each top cell along its low-X low-Y to high-X high-Y diagonal. Close the sides and base.",
    "recess": "Rectangular base centered at XY origin, bottom at z=0. Rows are [z, full_width, full_depth, center_x, center_y] in cross-section order from bottom outer edge to outer lip, inner lip and recessed floor. Join matching corners and close bottom and floor."
}

def drawings():
    return [
        ("Courtyard merlon", "outline", dict(height=.18, points=[[-.6,-.3],[.6,-.3],[.6,.35],[.31,.35],[.31,.06],[-.19,.06],[-.19,.35],[-.6,.35]]), ("points",5,0,-.32), ("points",6,0,-.32)),
        ("Crystal beacon", "loft", dict(sides=7, rows=[[0,0,0,.31],[.17,0,0,.4],[.62,.08,-.04,.29],[.94,.11,-.02,.09]]), ("rows",2,1,.16)),
        ("Axle bearing collar", "sleeve", dict(sides=12, rows=[[0,.35,.12],[.08,.35,.12],[.13,.25,.12],[.36,.25,.15]]), ("rows",3,2,.19)),
        ("Stream bank tile", "terrain", dict(x=[0,.3,.8,1.1],y=[0,.4,1],heights=[[.28,.16,.12,.36],[.35,.21,.14,.29],[.31,.19,.15,.38]]), ("heights",1,2,.26)),
        ("Cargo sorting tray", "recess", dict(rows=[[0,1,.7,0,0],[.31,1.12,.82,0,0],[.31,.96,.66,0,0],[.09,.74,.5,.04,0]]), ("rows",3,0,.15)),
        ("Dock cleat foot", "outline", dict(height=.12, points=[[-.65,-.24],[.65,-.24],[.65,.12],[.23,.12],[.15,.33],[-.15,.33],[-.23,.12],[-.65,.12]]), ("points",4,1,.45), ("points",5,1,.45)),
        ("Lantern finial", "loft", dict(sides=8,rows=[[0,0,0,.16],[.2,0,0,.34],[.32,0,0,.34],[.53,0,0,.12],[.66,0,0,.07]]), ("rows",1,3,.42)),
        ("Funnel drain liner", "sleeve", dict(sides=10,rows=[[0,.16,.11],[.32,.16,.11],[.55,.38,.31],[.61,.38,.31]]), ("rows",1,0,.21)),
        ("Sunken pavement", "terrain", dict(x=[-.6,-.25,.23,.7],y=[-.7,-.18,.31,.58],heights=[[.26,.25,.25,.26],[.26,.1,.12,.26],[.26,.16,.09,.26],[.26,.26,.26,.26]]), ("heights",2,1,.07)),
        ("Console screen bezel", "recess", dict(rows=[[0,1.2,.82,0,0],[.19,1.04,.72,0,0],[.19,.84,.48,0,.04],[.13,.78,.42,0,.04]]), ("rows",2,4,-.03),("rows",3,4,-.03)),
        ("Arrow trail marker", "outline", dict(height=.07,points=[[-.5,-.11],[.04,-.11],[.04,-.33],[.58,0],[.04,.33],[.04,.11],[-.5,.11]]), ("points",3,0,.73)),
        ("Basalt spire", "loft", dict(sides=5,rows=[[0,0,0,.43],[.32,-.03,.05,.4],[.69,-.14,.03,.24],[1.1,-.16,.08,.11]]), ("rows",3,0,1.34),("rows",3,2,.18)),
        ("Bell tower vent", "sleeve", dict(sides=8,rows=[[0,.44,.36],[.15,.37,.29],[.61,.24,.18],[.74,.34,.21]]), ("rows",2,1,.3)),
        ("Quarry ramp tile", "terrain", dict(x=[0,.21,.53,1.2],y=[0,.38,.84],heights=[[.12,.23,.42,.54],[.11,.19,.36,.56],[.21,.26,.44,.59]]), ("heights",1,3,.73)),
        ("Inset planter", "recess", dict(rows=[[0,.5,.52,0,0],[.72,.83,.85,0,0],[.72,.67,.69,0,0],[.21,.39,.41,0,0]]), ("rows",3,1,.48),("rows",3,2,.5)),
        ("Gantry knee plate", "outline", dict(height=.1,points=[[0,0],[.93,0],[.93,.16],[.47,.16],[.18,.46],[.18,.73],[0,.73]]), ("points",3,0,.61)),
        ("Leaning bollard", "loft", dict(sides=6,rows=[[0,0,0,.24],[.09,0,0,.24],[.16,0,0,.17],[.83,.12,0,.17],[.89,.12,0,.12]]), ("rows",3,1,.2),("rows",4,1,.2)),
        ("Turbine throat", "sleeve", dict(sides=14,rows=[[0,.42,.33],[.19,.31,.19],[.36,.32,.18],[.54,.38,.27]]), ("rows",1,2,.24),("rows",2,2,.24)),
        ("Dune saddle tile", "terrain", dict(x=[-.7,-.31,.28,.62],y=[-.48,-.1,.24,.51],heights=[[.1,.25,.43,.5],[.13,.26,.36,.42],[.38,.31,.24,.16],[.51,.36,.22,.1]]), ("heights",2,2,.39)),
        ("Machinery drip pan", "recess", dict(rows=[[0,1.1,.61,0,0],[.22,1.22,.74,0,0],[.22,1.08,.6,0,0],[.06,.72,.42,-.11,.04]]), ("rows",3,3,.13)),
    ]


def batch(number, revised=False):
    records = {}
    for index, (name, kind, source, *changes) in enumerate(drawings(), 1):
        if (index - 1) // 5 + 1 != number:
            continue
        values = deepcopy(source)
        if revised:
            for field, row, column, value in changes:
                values[field][row][column] = value
        records[f"p{index:02}"] = dict(name=name, kind=kind, specification=RULES[kind], **values)
    return records
