"""Held-out drawings for the three-arm surface editing comparison."""
from copy import deepcopy
from pathlib import Path
import runpy

RULES = runpy.run_path(str(Path(__file__).resolve().parents[1]/"astra-20/briefs.py"))["RULES"]


def drawings():
    return [
        ("Bridge expansion key", "outline", dict(height=.14, points=[[-.68,-.14],[-.27,-.14],[-.27,-.32],[.27,-.32],[.27,-.14],[.68,-.14],[.68,.14],[.27,.14],[.27,.32],[-.27,.32],[-.27,.14],[-.68,.14]]), ("points",8,1,.46), ("points",9,1,.46)),
        ("Observatory dome", "loft", dict(sides=10, rows=[[0,0,0,.48],[.15,0,0,.48],[.39,0,0,.39],[.57,0,0,.2],[.62,0,0,.08]]), ("rows",2,3,.45)),
        ("Kiln chimney", "sleeve", dict(sides=9,rows=[[0,.32,.19],[.11,.31,.19],[.63,.18,.12],[.77,.23,.15]]), ("rows",2,0,.5)),
        ("Flooded crossing", "terrain", dict(x=[0,.38,.67,1.16],y=[0,.4,.9],heights=[[.32,.13,.15,.3],[.24,.1,.08,.19],[.28,.14,.12,.32]]), ("heights",1,1,.23)),
        ("Workbench basin", "recess", dict(rows=[[0,1.14,.66,0,0],[.45,1.14,.66,0,0],[.45,.96,.54,0,0],[.12,.7,.38,0,.02]]), ("rows",3,3,-.09)),
        ("Sawtooth battlement", "outline", dict(height=.21,points=[[-.63,-.31],[.63,-.31],[.63,.3],[.42,.3],[.22,.02],[.02,.3],[-.17,.3],[-.37,.02],[-.53,.3],[-.63,.3]]), ("points",4,1,-.09)),
        ("Glowstone obelisk", "loft", dict(sides=6,rows=[[0,0,0,.28],[.26,-.05,.02,.32],[.99,-.16,.04,.18],[1.26,-.18,.05,.035]]), ("rows",3,1,-.29), ("rows",3,0,1.39)),
        ("Atrium fountain rim", "sleeve", dict(sides=16, rows=[[0,.62,.41],[.12,.58,.39],[.32,.66,.52],[.39,.68,.53]]), ("rows",3,2,.46)),
        ("Landslide shelf", "terrain", dict(x=[-.8,-.35,.19,.55],y=[-.6,-.18,.26,.72],heights=[[.61,.5,.36,.14],[.58,.51,.31,.11],[.42,.26,.2,.09],[.32,.18,.14,.1]]), ("heights",1,2,.45), ("heights",2,2,.37)),
        ("Freight lift well", "recess", dict(rows=[[0,.98,.94,0,0],[.26,1.14,1.06,0,0],[.26,.86,.88,0,0],[.06,.78,.73,0,0]]), ("rows",3,0,.14)),
        ("Canal lock tooth", "outline", dict(height=.26,points=[[-.54,-.36],[.2,-.36],[.52,-.11],[.52,.11],[.2,.36],[-.54,.36],[-.29,0]]), ("points",2,0,.69),("points",3,0,.69)),
        ("Market awning cap", "loft", dict(sides=8, rows=[[0,0,0,.27],[.12,0,0,.54],[.32,.02,-.02,.38],[.58,.06,-.05,.085]]), ("rows",1,0,.19)),
        ("Mill hub", "sleeve", dict(sides=12,rows=[[0,.24,.1],[.12,.39,.13],[.23,.39,.13],[.35,.24,.1]]), ("rows",1,1,.46),("rows",2,1,.46)),
        ("Footpath switchback", "terrain", dict(x=[0,.29,.61,1.05],y=[0,.24,.72,1],heights=[[.21,.22,.35,.47],[.22,.24,.28,.45],[.13,.26,.29,.32],[.08,.18,.3,.37]]), ("heights",2,0,.19)),
        ("Map table frame", "recess", dict(rows=[[0,1.16,.84,0,0],[.16,1.29,.93,0,0],[.16,.93,.63,-.06,0],[.1,.86,.58,-.06,0]]), ("rows",2,3,.08), ("rows",3,3,.08)),
        ("Pier anchor shoe", "outline", dict(height=.17,points=[[-.41,-.43],[.41,-.43],[.41,-.12],[.2,-.12],[.2,.19],[.31,.43],[-.31,.43],[-.2,.19],[-.2,-.12],[-.41,-.12]]), ("points",3,0,.29),("points",4,0,.29)),
        ("Sculpted garden urn", "loft", dict(sides=9,rows=[[0,0,0,.21],[.16,0,0,.13],[.48,.03,0,.36],[.67,.05,0,.24],[.83,.05,0,.31]]), ("rows",3,2,.065),("rows",4,2,.065)),
        ("Acoustic horn liner", "sleeve", dict(sides=11,rows=[[0,.15,.09],[.21,.17,.1],[.4,.25,.19],[.56,.44,.38]]), ("rows",2,2,.16)),
        ("Snow ridge corner", "terrain", dict(x=[-.6,-.23,.11,.61],y=[-.4,.05,.57],heights=[[.54,.36,.16,.11],[.42,.51,.38,.24],[.32,.41,.58,.48]]), ("heights",1,1,.66)),
        ("Cooling pool", "recess", dict(rows=[[0,.85,.6,0,0],[.62,1.25,1.04,0,0],[.62,1.07,.86,0,0],[.15,.65,.42,0,0]]), ("rows",3,1,.76),("rows",3,2,.54)),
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
        records[f"q{index:02}"] = dict(name=name, kind=kind, specification=RULES[kind], **values)
    return records
