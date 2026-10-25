#!/usr/bin/env python3
"""Attempt the new dimensional operation on exact original full-section targets.

No reorientation, span shortening or target replacement is used to manufacture
feasibility. Ordinary rejection is recorded with exact mesh/revision preservation.
If construction succeeds, the unchanged original joint quality gate is mandatory.
"""
import argparse
import copy
import collections
import gzip
import hashlib
import json
import shutil
from pathlib import Path

from check import Client, ROOT, fresh_output, save
from dimensional_junction_oracles import joint_quality
from full_profile_junction_oracles import (frozen_targets, measure_frozen,
                                         exact_outside_patch, incoming_section_witnesses)
from original_dimensional_junction_selection import full_section_disk
from verify_authored_path_finishing import capabilities
from verify_full_profile_junctions import read, workflow_program
from verify_modeling_composition import load_program
from verify_authored_surface_paths import resolved_params


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--gpu', action='store_true')
    parser.add_argument('--normal-offset', action='store_true', help='Explicit normal-offset inverse chart; implies curved background and geometric normals.')
    parser.add_argument('--curved-background', action='store_true', help='Use exact retained unprofiled reference and nine physical spans; original candidate bounds remain unchanged.')
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    args.curved_background = args.curved_background or args.normal_offset
    folder = fresh_output(args.out)
    binary = folder/'mesh-cli'
    shutil.copy2(args.binary.resolve(),binary)
    client = Client(binary.resolve(), folder, not args.gpu, response_timeout=900, recording_mode="jsonl")
    report = dict(status='unexecuted', scope='exact original-panel full-section new-operation feasibility plus strict unchanged-target quality')
    try:
        report['executor'] = capabilities(client, not args.gpu)
        save(folder/'contract.json', client.call(dict(command='describe_operation', operation='dimensional_profile_junction')))
        upstream = ROOT/'artifacts/surface-topology-transitions/workflow/compact-reference-checkpoint/baseline.native.json.gz'
        report['source_checkpoint_transport_sha256'] = hashlib.sha256(upstream.read_bytes()).hexdigest()
        source_native = folder/'source.native.json'
        with gzip.open(upstream, 'rt') as stream:
            source_native.write_text(stream.read())
        client.call(dict(command='load', path=str(source_native), expected_revision=0))
        def revision():
            return client.call(dict(command='inspect'))['revision']
        client.call(dict(command='apply', request_id='bake-original-source', expected_revision=revision(), commands=[dict(command='bake_program')]))
        original_source = client.call(dict(command='get_mesh'))['mesh']
        source_outputs = read(source_native)['payload']['content']['outputs']
        save(folder/'original-source.mesh.json', original_source)
        complete = workflow_program()
        start = next(i for i,s in enumerate(complete['steps']) if s['name'] == 'junction_fair')
        stop = next(i for i,s in enumerate(complete['steps']) if s['name'] == 'full_profile_junction')
        program = copy.deepcopy(complete)
        program['steps'] = program['steps'][start:stop]
        client.call(dict(command='apply', request_id='original-pinned-fair', expected_revision=revision(),
                         commands=[dict(command='define_program',program=program)]))
        client.call(dict(command='apply', request_id='bake-pinned-fair', expected_revision=revision(),
                         commands=[dict(command='bake_program')]))
        source = client.call(dict(command='get_mesh'))['mesh']
        save(folder/'source.mesh.json', source)
        report['source_mesh_sha256'] = hashlib.sha256((folder/'source.mesh.json').read_bytes()).hexdigest()
        program['steps'] = [copy.deepcopy(complete['steps'][stop])]
        operation = program['steps'][-1]['action']['operation']
        operation['kind'] = 'dimensional_profile_junction'
        params = operation['params']
        params.pop('position_guides', None)
        witnesses = read(ROOT/'docs/examples/full-profile-junction-witnesses.json')['sections']
        selection = full_section_disk(source,source_outputs,witnesses,params['center_anchor'])
        save(folder/'genuine-full-section-selection.json',selection)
        report['genuine_full_section_selection'] = {k:v for k,v in selection.items() if k != 'target'}
        program['steps'][-1]['action']['target'] = selection['target']
        params['boundary_anchor'] = selection['boundary_anchor']
        params['incoming'] = copy.deepcopy(selection['incoming'])
        sections = [dict(witness,vertices=[next(v for v,p in original_source['vertices'].items() if p == point)
                                          for point in witness['positions']]) for witness in witnesses]
        report['pinned_fair_source_incoming'] = incoming_section_witnesses(original_source,source,sections)
        report['pinned_fair_source_exterior'] = exact_outside_patch(original_source,source,selection['selected_faces'])
        authored_program = load_program(ROOT/'artifacts/surface-topology-transitions/workflow/authored-path-finishing.jsonl')
        authored_section = resolved_params(authored_program,'border')['base']['section']
        dimension_witnesses = []
        for incoming, witness in zip(params['incoming'], witnesses):
            points = witness['positions']
            axis, normal = witness['frame']['cross_section_axis'], witness['frame']['depth_axis']
            a,b = witness['width_vertices']
            if args.curved_background:
                assert [a,b] == [2,12], 'curved physical width requires frozen virtual wall corners'
                width = abs(sum((points[b][i]-points[a][i])*axis[i] for i in range(3)))
            else:
                width = abs(sum((points[-1][i]-points[0][i])*axis[i] for i in range(3)))
            floor = points[witness['floor_vertex']]
            depth = -sum((floor[i]-(points[a][i]+points[b][i])/2)*normal[i] for i in range(3))
            legacy_depth = depth
            if args.curved_background:
                assert authored_section['depth'] == .5, 'immutable original authored relief changed'
                assert legacy_depth < 0, 'original source is raised relief'
                depth = -authored_section['depth']
            dimension_witnesses.append(dict(name=witness['name'], legacy_lip_depth=legacy_depth,
                authored_normal_depth=-authored_section['depth'], width_vertices=[a,b],
                legacy_endpoint_width=abs(sum((points[-1][i]-points[0][i])*axis[i] for i in range(3)))))
            incoming.update(width=width, depth=depth, shoulder_radius=min(.125, width/4, abs(depth)), blend_length=.5)
        report['source_dimension_witnesses'] = dimension_witnesses
        report['dimension_authoring_source'] = 'artifacts/surface-topology-transitions/workflow/authored-path-finishing.jsonl:border.base.section.depth'
        report['requested_dimensions'] = [dict(name=witness['name'], width=incoming['width'], depth=incoming['depth'],
            shoulder_radius=incoming['shoulder_radius'], blend_length=incoming['blend_length'],
            width_measurement='frozen virtual sharp wall corners [2,12] projected on frozen transverse axis' if args.curved_background else 'legacy complete mouth endpoint chord projected on frozen transverse axis',
            depth_measurement='immutable authored normal relief -0.5; not lip interpolation or same-XY Z height' if args.curved_background else 'legacy frozen lip midpoint to floor projected on frozen depth axis')
            for incoming,witness in zip(params['incoming'],witnesses)]
        if args.curved_background:
            background_path = ROOT/'artifacts/surface-topology-transitions/workflow/reference/source/model.mesh.json.gz'
            background = read(background_path)
            params['background'] = dict(mesh=background, faces=list(map(int, background['faces'])), max_distance=1.)
            params['background_normal'] = 'area_weighted_geometric'
            if args.normal_offset:
                params['background_mapping'] = 'normal_offset'
            spans = [[0,1],[1,2],[2,4],[4,5],[5,9],[9,10],[10,12],[12,13],[13,14]]
            for incoming in params['incoming']:
                incoming['bands'] = dict(spans=copy.deepcopy(spans))
            report['background_reference'] = dict(
                transport_sha256=hashlib.sha256(background_path.read_bytes()).hexdigest(),
                represented_mesh_sha256=hashlib.sha256(json.dumps(background, sort_keys=True).encode()).hexdigest(),
                faces=len(background['faces']), vertices=len(background['vertices']),
                shading=dict(collections.Counter(face.get('shading', 'legacy-default-flat') for face in background['faces'].values())),
                diagonals=dict(collections.Counter(face.get('quad_diagonal', 'implicit') for face in background['faces'].values())),
                creases=dict(collections.Counter(str(edge.get('crease',0.)) for edge in background['edges'].values())),
                normal_channel=False, background_normal='area_weighted_geometric',
                background_mapping='normal_offset' if args.normal_offset else 'nearest', projection_max_distance=1.,
                semantics='exact retained snapshot and triangulation; no normal/shading rewrite; new reference search bound distinct from unchanged candidate motion/distance guards')
        save(folder/'attempted-program.json', program)
        report['attempted_program_sha256'] = hashlib.sha256((folder/'attempted-program.json').read_bytes()).hexdigest()
        report['mode'] = 'normal-offset-nine-bands' if args.normal_offset else ('curved-background-nine-bands' if args.curved_background else 'legacy-straight-baseline')

        save(folder/'original-incoming-witnesses.json', witnesses)
        retained = ROOT/'artifacts/surface-topology-transitions/workflow'
        report['quality_inputs_sha256'] = {name:hashlib.sha256((retained/name).read_bytes()).hexdigest() for name in (
            'authored-surface-paths.jsonl', 'authored-path-finishing.jsonl',
            'reference/legacy-cage/model.mesh.json.gz', 'reference/source/model.mesh.json.gz',
            'reference/quality_transitioned/model.mesh.json.gz')}
        before = revision()
        try:
            result = client.call(dict(command='apply', request_id='original-dimensional-junction', expected_revision=before,
                                      commands=[dict(command='define_program', program=program)]))
            published = True
        except AssertionError:
            result = client.records[-1]['response']
            if result.get('ok') is not False:
                raise
            published = False
        save(folder/'result.json', result)
        report['construction_response'] = result
        if not published:
            assert revision() == before and client.call(dict(command='get_mesh'))['mesh'] == source
            report.update(status='failed', rejection_atomic=True,
                          quality='unexecuted: no candidate was published; nominal strict joint gates remain unmet')
            raise SystemExit('Original-panel dimensional construction rejected; report.json records atomic failure.')
        client.call(dict(command='apply', request_id='bake-quality', expected_revision=revision(), commands=[dict(command='bake_program')]))
        cage = client.call(dict(command='get_mesh'))['mesh']
        report['candidate_incoming'] = incoming_section_witnesses(original_source,cage,sections)
        report['candidate_exterior'] = exact_outside_patch(original_source,cage,selection['selected_faces'])
        client.call(dict(command='apply', request_id='subdivide-quality', expected_revision=revision(), commands=[dict(command='operation', operation=dict(
            kind='subdivide', parameters=dict(faces=list(map(int,cage['faces'])))))]))
        candidate = client.call(dict(command='get_mesh'))['mesh']
        save(folder/'candidate-quality.mesh.json', candidate)
        retained = ROOT/'artifacts/surface-topology-transitions/workflow'
        targets = frozen_targets(load_program(retained/'authored-surface-paths.jsonl'),
            load_program(retained/'authored-path-finishing.jsonl'),
            read(retained/'reference/legacy-cage/model.mesh.json.gz'),
            read(retained/'reference/source/model.mesh.json.gz'))
        baseline = measure_frozen(read(retained/'reference/quality_transitioned/model.mesh.json.gz'), targets)
        measured = measure_frozen(candidate, targets)
        save(folder/'baseline-quality.json', baseline)
        save(folder/'candidate-quality.json', measured)
        report['quality'] = joint_quality(baseline, measured)
        report['status'] = report['quality']['status']
        if report['status'] != 'passed':
            raise SystemExit('Original-panel strict joint quality gates failed; all deltas retained.')
    finally:
        report['binary_sha256'] = hashlib.sha256(binary.read_bytes()).hexdigest()
        save(folder/'report.json', report)
        client.close()


if __name__ == '__main__':
    main()
