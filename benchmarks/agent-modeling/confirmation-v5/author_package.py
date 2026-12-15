"""Private authoring record: independent finite polyhedral modeling tasks."""
import json,random
from pathlib import Path
from targets import CASES,TOL,LIMITS,target,write_obj
ROOT=Path(__file__).resolve().parent
DATA=[
('Tapered cargo-pod hull','Vehicle prop',
'''Model a solid faceted cargo-pod body with four rectangular cross sections perpendicular to Y. Each row gives (Y, left X, right X, bottom Z, top Z), in metres:

| Y | left X | right X | bottom Z | top Z |
| --- | --- | --- | --- | --- |
| -0.80 | -0.24 | 0.24 | 0.14 | 0.36 |
| -0.30 | -0.42 | 0.42 | 0.04 | 0.52 |
| 0.35 | -0.34 | 0.34 | 0.08 | 0.46 |
| 0.75 | -0.16 | 0.16 | 0.18 | 0.30 |

At each station the four corners are (left,bottom), (right,bottom), (right,top), (left,top) in XZ. Connect corresponding corners between consecutive stations with straight edges and fill their planar side panels. Cap both end rectangles. The result has the stated lower and upper taper breaks; it is not a constant extrusion. No fins, cabin, cargo, sockets or bevels.''',
'Move only the left side of the section at Y=-0.30 from X=-0.42 to X=-0.50. Preserve its right side, bottom and top heights and all three other cross sections. The two adjacent left side panels change slope; the rest of the hull stays as authored.'),
('Bent eight-sided tree trunk','Natural environment prop',
'''Model one solid low-poly bent tree trunk, without roots, branches, bark relief or foliage. Five horizontal regular octagonal cross sections are specified by (centre X, centre Y, Z, circumradius):

| centre X | centre Y | Z | radius |
| --- | --- | --- | --- |
| 0.00 | 0.00 | 0.00 | 0.21 |
| 0.08 | -0.02 | 0.35 | 0.19 |
| 0.20 | 0.03 | 0.70 | 0.16 |
| 0.10 | 0.10 | 1.05 | 0.13 |
| -0.04 | 0.13 | 1.35 | 0.09 |

Every octagon has its first vertex in +X from its own centre; subsequent vertices advance counterclockwise in XY by 45 degrees. Join corresponding vertices of successive octagons by straight edges, making planar facets. Close the bottom and top with flat octagons. Preserve the individual bends and taper breaks; do not smooth into a different curve.''',
'Move only the centre Y of the octagonal section at Z=1.05 from 0.10 to 0.22. Keep that section\'s centre X, elevation, radius and angular orientation, all other sections and both end caps unchanged. Only the two adjacent bent spans change.'),
('Faceted padded kneeling mat','Interior furnishing prop',
'''Model a closed solid padded mat with a shaped faceted top. Its XY domain is X=-0.60..0.60 and Y=-0.40..0.40, and the flat bottom is Z=0. The top height is Z=0.08+F(X)+G(Y). F and G are continuous piecewise linear functions with these knots:

| X | F(X) |
| --- | --- |
| -0.60 | 0.00 |
| -0.30 | 0.06 |
| 0.00 | 0.09 |
| 0.30 | 0.04 |
| 0.60 | 0.00 |

| Y | G(Y) |
| --- | --- |
| -0.40 | 0.00 |
| -0.20 | 0.02 |
| 0.10 | 0.07 |
| 0.40 | 0.00 |

Use linear interpolation separately in X and Y. The additive height creates twelve planar top regions, with hard ridges at function slope changes. Close the four vertical perimeter walls down to the bottom. Keep the top's full shaped relief; no smoothing, stitching, legs or materials. Any tessellation reproducing these planar regions is acceptable.''',
'Raise only the G knot at Y=0.10 from 0.07 to 0.13. Preserve every F knot, all other G knots, the XY domain and bottom plane. Regenerate or edit the two adjacent top bands and the affected side-wall boundary, preserving every unaffected region.'),
('Lightning rune pickup','Collectible game prop',
'''Model one flat solid lightning-rune token. Its ordered XY outline is (-0.24,-0.55), (0.18,-0.55), (0.02,-0.08), (0.35,-0.08), (-0.12,0.57), (-0.03,0.16), (-0.34,0.16), (-0.12,0.04), then close to the first point. Extrude this outline uniformly between Z=0 and Z=0.06, closing both large faces and all perimeter walls. Preserve the sharp concave notches and pointed ends. No lettering, bevels, base or separate pieces.''',
'Move only the last outline point from (X,Y)=(-0.12,0.04) to (-0.12,-0.10). Keep the other seven outline points and both Z planes unchanged. This deepens one local notch without changing the outer bounds.'),
('Chamfered puzzle block','Puzzle gameplay prop',
'''Model a closed solid blank puzzle block with six main planar faces, twelve flat edge bevel strips and eight triangular corner facets. Let A=0.34 and B=0.26. For each sign combination (sx,sy,sz), where each sign is -1 or +1, there are three vertices: (sx*A,sy*B,sz*B), (sx*B,sy*A,sz*B), and (sx*B,sy*B,sz*A). Join the three vertices belonging to each sign combination as a corner triangle. Each main face X=+/-A, Y=+/-A or Z=+/-A is the square bounded by the four vertices on that plane. Each edge bevel is the planar quadrilateral between the adjacent main squares and the relevant two corner triangles. This defines a symmetrically chamfered cube with a 0.52-by-0.52 main square on each side; all faces point outward. No pips, holes, markings, rounding or separate base.''',
'Raise the top main square from Z=0.34 to Z=0.46 by moving its four vertices straight upward. Preserve their X and Y coordinates and every other vertex, including those at Z=0.26. Keep the four adjacent upper bevel strips and corner triangles planar as their upper endpoints move. The bottom and all four side main squares remain unchanged.'),
('Notched docking cradle','Industrial set dressing',
'''Model a solid docking cradle with an open upper well. Fuse a base box X=-0.60..0.60, Y=-0.40..0.40, Z=0..0.10; a left rail X=-0.60..-0.48, Y=-0.40..0.40, Z=0.10..0.50; a right rail X=0.48..0.60 with the same Y and Z limits; and a rear crosswall X=-0.48..0.48, Y=0.28..0.40, Z=0.10..0.50. Shared or overlapping regions are solid, without internal joining faces. Leave the front at Y=-0.40 open above the base. Remove a notch only from the upper right rail: Y=-0.12..0.12 and Z=0.28..0.50, through its full X thickness. The left rail is uninterrupted. Preserve square corners, flat faces and a connected material boundary; no cargo, feet, hardware or bevels.''',
'Deepen only the right-rail notch by lowering its bottom from Z=0.28 to Z=0.17. Keep its Y limits, full rail penetration, outer dimensions, base, left rail and rear crosswall unchanged. The revised notch must remain open above and cannot cut into the base.')]


def main():
 for c,(title,family,brief,rev) in zip(CASES,DATA):
  d=ROOT/'cases'/c; d.mkdir(parents=True,exist_ok=False)
  common=f'\n\nMetres, Z-up, right handed; bake world coordinates. One connected closed material boundary, outward winding. Keep all specified planar facets and sharp corners. Arbitrary valid triangulation is allowed; no prescribed vertex count, diagonal, sampling or object names. Surface and bounds tolerance {TOL[c]} m; maximum {LIMITS[c]} exported triangles. Deliver triangular OBJ plus independently reopenable editable native artifact under the supervisor\'s common protocol. No materials, UVs or rendering required.\n'
  (d/'brief.md').write_text(f'# {title}\n\nCase {c}. Family: {family}.\n\n'+brief+common)
  (d/'revision.md').write_text(f'# Withheld native edit — {c}\n\n'+rev+' Reopen and meaningfully edit the original native model, preserve its identity and unaffected features, save, then reopen and export in a second fresh process.\n')
  (d/'contract.json').write_text(json.dumps(dict(case=c,title=title,family=family,unit='metre',axis='Z-up',closed_material_boundary=True,connected_meshes=1,triangle_limit=LIMITS[c],surface_tolerance_m=TOL[c],initial_seconds=720,revision_seconds=360),indent=2)+'\n')
  for stage in ['initial','revised']: write_obj(d/f'reference-{stage}.obj',*target(c,stage))
 order=CASES.copy(); random.Random(62061107).shuffle(order)
 (ROOT/'order.json').write_text(json.dumps({'seed':62061107,'order':[{'case':c,'first_tool':'kernel' if i%2==0 else 'blender'} for i,c in enumerate(order)]},indent=2)+'\n')
if __name__=='__main__': main()
