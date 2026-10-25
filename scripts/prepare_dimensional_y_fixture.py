#!/usr/bin/env python3
"""Prepare semantic source regions and physical witnesses from authored Y rings.

The raw source must already be independently authored. This script does not fit
source geometry to a candidate or synthesize a native file. Pass the marked raw
JSON through the separately built validation/native helper before using fixture.
"""
import argparse
import copy
import math
from pathlib import Path

from check import fresh_output, save
from dimensional_junction_oracles import (acceptance_manifest, y_incoming_witnesses,
                                         variant_parameters, frozen_y_target_catalog)
from verify_full_profile_junctions import read


def material_target(material, count):
    return dict(source=dict(kind='query', query=dict(kind='material', material=material)),
                entity_kind='face', min_count=count, max_count=count)


def union_target(targets, count):
    return dict(source=dict(kind='union', targets=targets), entity_kind='face',
                min_count=count, max_count=count)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--raw', required=True, type=Path)
    parser.add_argument('--out', required=True, type=Path)
    parser.add_argument('--variant', choices=('baseline','branch_minus_10_degrees','branch_plus_10_degrees'), default='baseline')
    args = parser.parse_args()
    folder = fresh_output(args.out)
    raw = copy.deepcopy(read(args.raw))
    source, rings, ring_faces = raw['source'], raw['source_rings'], raw['source_ring_faces']
    assert len(raw['params']['incoming']) == 3
    for face in ring_faces[7]:
        source['faces'][str(face)]['material'] = 9
    for layer in (4,5,6):
        for face in ring_faces[layer][:7]:
            source['faces'][str(face)]['material'] = 77
        for face in ring_faces[layer][7:10]:
            source['faces'][str(face)]['material'] = 79
    source['faces'][str(ring_faces[5][5])]['material'] = 78
    source['game_attributes'] = dict(uv1={}, colors={})
    for key,face in source['faces'].items():
        points = [source['vertices'][str(v)] for v in face['vertices']]
        face['corner_uvs'] = [[.5+p[0]/16,.5+p[1]/16] for p in points]
        face['shading'] = 'smooth'
        source['game_attributes']['uv1'][key] = [[.25+p[0]/32,.25+p[1]/32] for p in points]
        source['game_attributes']['colors'][key] = [[.5+p[0]/32,.5+p[1]/32,.5+p[2]/8,1.] for p in points]
    marked_pairs = set()
    for incoming in raw['params']['incoming']:
        start,count = incoming['boundary_start'],incoming['boundary_count']
        row = rings[7][start:start+count]
        marked_pairs.update(tuple(sorted((str(a),str(b)))) for a,b in zip(row,row[1:]))
    row = rings[8]
    marked_pairs.update(tuple(sorted((str(a),str(b)))) for a,b in zip(row,row[1:]+row[:1]))
    marked_edges = []
    for key,edge in source['edges'].items():
        if tuple(sorted(map(str,edge['vertices']))) in marked_pairs:
            edge.update(seam=True, crease=1.)
            marked_edges.append(key)
    assert len(marked_edges) == len(marked_pairs)
    patch = union_target([material_target(77,20), material_target(78,1)],21)
    full = union_target([material_target(3,210),material_target(77,20),material_target(78,1),material_target(79,9)],240)
    fair_patch = union_target([patch,material_target(79,9)],30)
    sections = []
    angles = variant_parameters(args.variant)['branch_angles_degrees']
    for number, (incoming, angle) in enumerate(zip(raw['params']['incoming'],angles)):
        theta = math.radians(angle)
        axis = [-math.sin(theta),math.cos(theta),0.]
        start, count = incoming['boundary_start'], incoming['boundary_count']
        ids = list(map(str,rings[7][start:start+count]))
        points = [source['vertices'][v] for v in ids]
        lateral = [sum(p[k]*axis[k] for k in range(3)) for p in points]
        height = [p[2]-.01*(p[0]*p[0]+.6*p[1]*p[1]) for p in points]
        center = (lateral[0]+lateral[-1])/2
        bands = {name:[] for name in ('left_shoulder','left_wall','floor','right_wall','right_shoulder')}
        for i in range(count-1):
            dx, dz = lateral[i+1]-lateral[i], height[i+1]-height[i]
            side = 'left' if (lateral[i+1]+lateral[i])/2 < center else 'right'
            name = 'floor' if abs(dz)<2e-5 else side+('_wall' if abs(dx)<2e-5 else '_shoulder')
            bands[name].append(i)
        sections.append(dict(name=f'branch_{number}', vertices=ids, cross_section_axis=axis, bands=bands))
    witnesses = y_incoming_witnesses(source,source,sections)
    directions, spacing = [], [[],[]]
    for station in range(1,6):
        points = [source['vertices'][str(rings[layer][station])] for layer in (7,6,5)]
        directions.append([points[1][k]-points[0][k] for k in range(3)])
        for depth in range(2):
            spacing[depth].append(.98*math.dist(points[depth],points[depth+1]))
    row_params = dict(boundary_anchor=source['vertices'][str(rings[7][0])], anchor_tolerance=.001,
        rows=[dict(start_station=1, directions=directions, spacing=spacing, slope_falloff=.5)],
        max_displacement=.5, max_distance=1., max_boundary_angle_radians=1.5, allow_sheet_boundary=False)
    rows = dict(name='blending', action=dict(kind='edit', target=patch,
                operation=dict(kind='boundary_blending_rows', params=row_params)))
    pins = dict(source=dict(kind='output', step='blending', role='vertices.controls'),
                entity_kind='vertex', min_count=10, max_count=10)
    sample = dict(face=material_target(78,1), corner=2, triangle=0, barycentric=[0,0,1])
    face = source['faces'][str(ring_faces[5][5])]
    target = [sum(source['vertices'][str(v)][axis] for v in face['vertices'])/4 for axis in range(3)]
    fair = dict(name='fairing', action=dict(kind='edit', target=fair_patch, operation=dict(
        kind='subdivision_constrained_fair', pins=pins, params=dict(
            constraints=dict(positions=[dict(sample=sample,target=target)], frames=[], views=[],
                max_angle_radians=.2, solver=dict(regularization=.001, iterations=256,
                    tolerance=.001, max_displacement=.2, max_error=.5)),
            bending_weight=10., min_bending_reduction=0.))))
    fixture = dict(source_native='source.native.json', params=raw['params'], target=full,
                   variant=args.variant,
                   frozen_targets='frozen-targets.json',
                   selected_faces=raw['faces'], incoming_sections=sections,
                   finishing_steps=[rows,fair], source_witness_report=witnesses,
                   blending_source_columns=[[str(rings[layer][station]) for layer in (7,6,5)]
                                            for station in range(1,6)],
                   attribute_policy=dict(uv0='affine(.5+x/16,.5+y/16)', uv1='affine(.25+x/32,.25+y/32)',
                       colors='affine(.5+x/32,.5+y/32,.5+z/8,1)', shading='smooth',
                       marked_edges=marked_edges, seam=True, crease=1.,
                       edge_scope='fixed incoming mouths and retained exterior perimeter only'),
                   authored_source='explicit independent raw source rings; semantic materials 3/77/78/79/9')
    save(folder/'marked-source.json',raw)
    save(folder/'fixture.json',fixture)
    save(folder/'acceptance-manifest.json',acceptance_manifest())
    save(folder/'frozen-targets.json',frozen_y_target_catalog())


if __name__ == '__main__':
    main()
