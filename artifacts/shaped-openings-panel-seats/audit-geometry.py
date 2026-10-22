#!/usr/bin/env python3
"""Independent boundary, volume and assembled-fit checks on both backends."""
import argparse
import json
import math
from pathlib import Path

p = argparse.ArgumentParser()
p.add_argument('directory', type=Path)
a = p.parse_args()
D = a.directory
F = Path(__file__).resolve().parent
C = json.loads((F/'geometry-contract.json').read_text())
P = json.loads((F/'enclosure-program.json').read_text())
rows = []
errors = dict(offset=0., volume=0., height=0.)


def area(ring):
    return sum(x[0]*y[1]-y[0]*x[1] for x,y in zip(ring, ring[1:]+ring[:1]))/2


def cross(a, b):
    return [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]


def volume(mesh):
    total = 0.
    # Signed boundary integrals; inner rings subtract automatically. No engine
    # triangulator, miter helper, or exported triangle buffers are used here.
    for face in mesh['faces'].values():
        starts = [0]+face.get('hole_starts', [])+[len(face['vertices'])]
        for lo, hi in zip(starts, starts[1:]):
            ring = [mesh['vertices'][str(v)] for v in face['vertices'][lo:hi]]
            for i in range(1, len(ring)-1):
                total += sum(x*y for x,y in zip(ring[0], cross(ring[i], ring[i+1])))/6
    return total


def compare_volume(mesh, expected):
    actual = volume(mesh)
    error = abs(actual-expected)
    errors['volume'] = max(errors['volume'], error)
    assert error < 2e-5, (actual, expected, error)
    assert actual > 0
    return actual


def plane_points(mesh, z):
    points = [v for v in mesh['vertices'].values() if abs(v[2]-z)<2e-6]
    errors['height'] = max(errors['height'], max((abs(v[2]-z) for v in points), default=0.))
    return [v[:2] for v in points]


def classify_ring(points, source, distance):
    # Find the unique corner satisfying the two adjacent original edge-line
    # distance equations. This checks the output directly, without constructing
    # a replacement offset polygon.
    ordered = []
    for i, corner in enumerate(source):
        normals = []
        for start, end in [(source[i-1],corner), (corner,source[(i+1)%len(source)])]:
            dx, dy = end[0]-start[0], end[1]-start[1]
            length = math.hypot(dx,dy)
            normals.append((dy/length,-dx/length))
        def error(q):
            return max(abs((q[0]-corner[0])*nx+(q[1]-corner[1])*ny-distance) for nx,ny in normals)
        candidates = sorted((error(q),q) for q in points)
        assert candidates and candidates[0][0] < 2e-6, (i,distance,candidates[:1])
        assert len(candidates)==1 or candidates[1][0] > 2e-6, 'ambiguous corner match'
        errors['offset'] = max(errors['offset'],candidates[0][0])
        ordered.append(candidates[0][1])
    assert len({tuple(q) for q in ordered})==len(source)
    return ordered


for backend in ['gpu', 'reference']:
    for variant in ['default', 'resized']:
        resolved = json.loads((D/f'assembly-{backend}-{variant}.json').read_text())
        meshes = {name: part['mesh'] for name,part in resolved['parts'].items()}
        values = {name: spec['value'] for name,spec in P['parameters'].items()}
        if variant == 'resized':
            values.update(C['changed_parameters'])
        outline = [[x*values['panel_scale'],y*values['panel_scale']] for x,y in C['outline']]
        gap = values['gap']
        recess, base, cover_t = C['recess_depth'], C['seat_thickness'], C['cover_thickness']
        gasket_t = C['gasket_thickness']
        seat, cover, gasket, trim = [meshes[name+'_mesh'] for name in ['seat','cover','gasket','trim']]
        # Parts are resolved relative to their local pivots, which remove the
        # deliberate authoring offsets; these are their actual assembled shapes.
        outer = classify_ring(plane_points(seat,0),outline,C['wall_width'])
        cavity = classify_ring(plane_points(seat,0),outline,0)
        inner = classify_ring(plane_points(seat,-recess),outline,-C['lip_width'])
        bottom = plane_points(seat,-recess-base)
        classify_ring(bottom,outline,C['wall_width'])
        classify_ring(bottom,outline,-C['lip_width'])
        assert len(plane_points(seat,0))==2*len(outline)
        assert len(plane_points(seat,-recess))==2*len(outline)
        assert len(bottom)==2*len(outline)
        near, far = -recess+gasket_t, -recess+gasket_t+cover_t
        cover_ring = classify_ring(plane_points(cover,near),outline,-gap)
        classify_ring(plane_points(cover,far),outline,-gap)
        assert len(cover['vertices'])==2*len(outline)
        gasket_outer = classify_ring(plane_points(gasket,-recess),outline,-gap)
        gasket_inner = classify_ring(plane_points(gasket,-recess),outline,-gap-C['gasket_width'])
        classify_ring(plane_points(gasket,near),outline,-gap)
        classify_ring(plane_points(gasket,near),outline,-gap-C['gasket_width'])
        assert len(gasket['vertices'])==4*len(outline)
        vols = dict(seat=compare_volume(seat,(area(outer)-area(cavity))*recess+(area(outer)-area(inner))*base),
                    cover=compare_volume(cover,area(cover_ring)*cover_t),
                    gasket=compare_volume(gasket,(area(gasket_outer)-area(gasket_inner))*gasket_t))
        assert gap+C['gasket_width'] < C['lip_width']
        assert far<=0, 'cover protrudes beyond seat top'
        # Independent authoring offsets must be removed exactly by assembly.
        frames = {instance['name']:instance['frame'] for instance in resolved['instances']}
        assert frames['seat']==frames['cover']==frames['gasket']
        assert abs(frames['seat']['translation'][2]-values['depth'])<2e-6
        # Both boundaries of the separate concave trim profile must offset in
        # material-expansion direction, and extrusion must preserve them.
        trim_outer = classify_ring(plane_points(trim,0),outline,values['trim_offset'])
        hole = [[-.875,-.625],[-.875,.625],[.875,.625],[.875,-.625]]
        trim_hole = classify_ring(plane_points(trim,0),hole,values['trim_offset'])
        classify_ring(plane_points(trim,.03125),outline,values['trim_offset'])
        classify_ring(plane_points(trim,.03125),hole,values['trim_offset'])
        vols['trim'] = compare_volume(trim,(area(trim_outer)+area(trim_hole))*.03125)
        # Recover the original vent outlines from the unchanged bottom cap.
        # For each profile band, integrate the measured polygon-area change
        # analytically (Simpson is exact for this quadratic area polynomial).
        housing = meshes['housing_mesh']
        bottom_face = next(f for f in housing['faces'].values()
            if len(f.get('hole_names', []))==4 and
            all(abs(housing['vertices'][str(v)][2])<2e-6 for v in f['vertices']))
        starts = [0]+bottom_face['hole_starts']+[len(bottom_face['vertices'])]
        loops = [[housing['vertices'][str(v)][:2] for v in bottom_face['vertices'][lo:hi]]
                 for lo,hi in zip(starts,starts[1:])]
        original_area = abs(area(loops[0]))-sum(abs(area(loop)) for loop in loops[1:])
        holes = dict(zip(bottom_face['hole_names'],loops[1:]))
        seat_frame = frames['seat']
        cavity_world = [[seat_frame['translation'][k]+
            sum(seat_frame['rotation'][k][j]*v[j] for j in range(3))
            for k in range(3)] for v in [point+[0] for point in cavity]]
        access = holes['access']
        assert len(access)==len(cavity_world)
        matched = set()
        for point in cavity_world:
            distances = [math.dist(point[:2], q) for q in access]
            index = min(range(len(access)), key=lambda i: distances[i])
            assert distances[index]<2e-6 and index not in matched
            matched.add(index)
            errors['offset'] = max(errors['offset'],distances[index])
        width, depth = values['rim_width'], values['depth']
        removed = 0.
        rim_points = {v for f in housing['faces'].values() if f['material']==1 for v in f['vertices']}
        for index, y in enumerate([-.9,0,.9]):
            source = holes['vent_'+str(index)]
            if area(source)<0:
                source = list(reversed(source))
            points = [housing['vertices'][str(v)] for v in rim_points
                      if abs(housing['vertices'][str(v)][1]-y)<.4]
            bands = []
            for step in range(4):
                angle = step*math.pi/6
                z = depth-width*(1-math.cos(angle))
                offset = width*(1-math.sin(angle))
                ring_points = [point[:2] for point in points if abs(point[2]-z)<2e-6]
                assert len(ring_points)==len(source), (index,step,len(ring_points))
                ring = classify_ring(ring_points,source,offset)
                bands.append((z,ring))
            for (za,ra),(zb,rb) in zip(bands,bands[1:]):
                middle = [[(x+y)/2 for x,y in zip(pa,pb)] for pa,pb in zip(ra,rb)]
                removed += (za-zb)*(area(ra)+4*area(middle)+area(rb)-6*area(source))/6
        vols['housing'] = compare_volume(housing,original_area*depth-removed)
        rows.append(dict(backend=backend,variant=variant,gap=gap,support_margin=C['lip_width']-gap-C['gasket_width'],
            cover_bottom=near,cover_top=far,gasket_bottom=-recess,gasket_top=near,volumes=vols,
            rim_removed_volume=removed,profile_rings_checked=12))

report = dict(status='pass',variants=rows,max_errors=errors,
    scope='Actual represented boundary-line offsets, oriented volumes, and matching planar support heights; intentional assembly contact allowed. No general motion or solid-membership guarantee.')
(D/'independent-geometry-audit.json').write_text(json.dumps(report,indent=2)+'\n')
print(json.dumps(report,indent=2))
