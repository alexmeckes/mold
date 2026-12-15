"""Dimensions in metres. Each column after the name is one successive state."""

PACKS = [
    ("Harbor", (1.2, 1.44, .98), (.38, .52, .47), (.19, .26, .14), 7, (.33, .41, .37), (.21, .28, .15)),
    ("Orchard", (.84, .96, 1.11), (.25, .18, .31), (.23, .14, .29), 8, (.28, .23, .36), (.16, .24, .35)),
    ("Market", (1.06, .88, 1.22), (.32, .48, .41), (.13, .22, .18), 9, (.31, .4, .26), (.23, .13, .32)),
    ("Quarry", (1.4, 1.24, 1.55), (.45, .29, .36), (.27, .2, .32), 10, (.36, .29, .43), (.18, .36, .29)),
]


def drawings(group, stage):
    name, widths, tips, heights, sides, radii, ridge = PACKS[group-1]
    half = widths[stage] / 2
    k = tips[stage]
    return {
        "plinth": dict(kind="outline", height=.34, points=[[-half,-.3],[half,-.3],[half,.3],[-half,.3]]),
        "fin": dict(kind="outline", height=heights[stage], points=[
            [-.4,-.21],[.17,-.21],[k,0],[.17,.21],[-.4,.21],[-.28,0]]),
        "beacon": dict(kind="loft", sides=sides, rows=[
            [0,0,0,.24],[.23,0,0,.19],[.57,.06,-.03,radii[stage]],[.82,.06,-.03,.11]]),
        "bank": dict(kind="terrain", x=[0,.25,.75,1], y=[0,.5,1],
                     heights=[[.09,ridge[1],.1,.12],[.08,ridge[stage],ridge[stage],.07],
                              [.12,.11,ridge[1],.09]]),
    }


def requests(group, stage):
    name, widths, tips, heights, sides, radii, ridge = PACKS[group-1]
    a = stage-1
    return {
        "plinth": f"{name} plinth. Change full X width from {widths[a]} to {widths[stage]}, keep centered at x=0.",
        "fin": f"Change prism height from {heights[a]} to {heights[stage]} above z=0. Also move the two tip vertices at x={tips[a]}, y=0 to x={tips[stage]}.",
        "beacon": f"Set the {sides}-vertex ring at z=0.57 to radius {radii[stage]} from {radii[a]}, same center (0.06,-0.03), angles unchanged. Ring index 2 counting from 0.",
        "bank": f"Set the two terrain peaks at y=0.5 and x in [0.25, 0.75] from z={ridge[a]} to z={ridge[stage]}. Leave all other heights untouched.",
    }


def program(key, d):
    import mesh
    if key == "plinth":
        return mesh.editable_box(2*d["points"][1][0], .6, d["height"])
    if key == "fin":
        return mesh.editable_prism(d["points"], d["height"])
    if key == "beacon":
        return mesh.editable_loft(d["rows"], sides=d["sides"])
    action = mesh.height_grid_solid(d["x"], d["y"], d["heights"], bottom=0,
                                    diagonal="southwest_northeast")
    return mesh.Program().add("body", action)
