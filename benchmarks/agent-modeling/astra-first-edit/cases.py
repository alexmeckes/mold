"""Six held-out packs of four unrelated game asset edits each. Model units are metres."""
# Box axis and dimension, prism shoulder X and height, ring index and radius,
# paired grid height. Three numbers are the original and two successive requests.
PACKS = [
    ("Pier", "depth", (.62,.78,.54), (.37,.49,.42), (.18,.25,.16), 1, (.29,.36,.31), (.26,.19,.32)),
    ("Greenhouse", "width", (1.15,1.31,1.23), (.41,.36,.53), (.11,.15,.22), 2, (.34,.29,.41), (.14,.27,.17)),
    ("Gondola", "height", (.41,.56,.38), (.52,.61,.45), (.22,.12,.19), 1, (.39,.28,.24), (.29,.17,.34)),
    ("Foundry", "width", (.97,1.21,.89), (.36,.43,.55), (.15,.18,.21), 2, (.27,.38,.32), (.24,.31,.21)),
    ("Depot", "depth", (.79,.68,.91), (.42,.56,.49), (.25,.16,.31), 2, (.32,.23,.28), (.33,.18,.23)),
    ("Summit", "height", (.37,.29,.48), (.55,.4,.51), (.16,.28,.17), 1, (.26,.31,.37), (.19,.27,.14)),
]


def drawings(group, stage):
    _, dim, value, edge, thickness, ring, radius, peaks = PACKS[group-1]
    dims = dict(width=1.08, depth=.7, height=.33)
    dims[dim] = value[stage]
    x, y = dims["width"]/2, dims["depth"]/2
    rows = [[0,0,0,.21],[.18,-.04,.02,.26],[.51,.05,.02,.33],[.84,.05,-.03,.12]]
    rows[ring][3] = radius[stage]
    h = peaks[stage]
    # The selected two points share Z with other stations on the same row.
    line = [h, h, h, h] if stage == 0 else [peaks[0], h, h, peaks[0]]
    heights = [[.09,peaks[1],.11,.12],line,[.1,.09,peaks[1],.07]]
    return {
        "foot": dict(kind="outline",height=dims["height"],points=[[-x,-y],[x,-y],[x,y],[-x,y]]),
        "bracket": dict(kind="outline",height=thickness[stage],points=[
            [-.47,-.28],[.24,-.28],[edge[stage],-.09],[edge[stage],.13],
            [.22,.29],[-.47,.29],[-.26,.03]]),
        "spire": dict(kind="loft",sides=group+5,rows=rows),
        "tile": dict(kind="terrain",x=[-.6,-.22,.16,.54],y=[-.35,.08,.48],heights=heights)
    }


def requests(group, stage):
    name, dim, value, edge, thickness, ring, radius, peaks = PACKS[group-1]
    old = stage-1
    z,cx,cy,_ = drawings(group,0)["spire"]["rows"][ring]
    axis = {"width":"X","depth":"Y","height":"Z"}[dim]
    return {
        "foot": f"{name} support. Change the full {axis} {dim} from {value[old]} to {value[stage]}. Keep centered in XY and base at Z=0.",
        "bracket": f"Change prism height above Z=0 from {thickness[old]} to {thickness[stage]}. Move the four outer edge vertices at X={edge[old]} to X={edge[stage]}.",
        "spire": f"Resize the {group+5}-sided ring at Z={z} from radius {radius[old]} to {radius[stage]}, preserving center ({cx},{cy}) and angles.",
        "tile": f"Only the two upper terrain vertices at Y=0.08 with X between -0.22 and 0.16 inclusive change from Z={peaks[old]} to {peaks[stage]}. Other stations stay fixed.",
    }


def program(key, d):
    import mesh
    if key == "foot":
        return mesh.editable_box(2*d["points"][1][0],2*d["points"][2][1],d["height"])
    if key == "bracket":
        return mesh.editable_prism(d["points"],d["height"])
    if key == "spire":
        return mesh.editable_loft(d["rows"],sides=d["sides"])
    return mesh.Program().add("body",mesh.height_grid_solid(d["x"],d["y"],d["heights"],
                             bottom=0,diagonal="southwest_northeast"))
