#!/usr/bin/env python3
"""Run a supplied independently authored Y native fixture through the new API.

Fixture JSON: source_native (relative to fixture), params, target (count-checked
program target), selected_faces (source witnesses), incoming_sections (full band
ordered source witnesses). Optional finishing_steps compose authored row/fairing
program steps. Source variants require separate frozen fixtures.
"""
import argparse
import copy
import gzip
import hashlib
import math
import shutil
from pathlib import Path

from check import Client, ROOT, fresh_output, save
from dimensional_junction_oracles import (acceptance_manifest, measure_oblique_y,
                                         normal_shell_witness, y_incoming_witnesses,
                                         blending_row_targets, frozen_y_target_catalog)
from dimensional_junction_fidelity import y_fidelity
from full_profile_junction_oracles import exact_outside_patch
from verify_authored_path_finishing import capabilities, export_mesh
from authored_path_oracles import inspect_quad_mesh
from verify_connected_bevels import canonical_mesh, refs
from verify_full_profile_junctions import read


def run_backend(binary, folder, reference, fixture, fixture_path, nominal_only=False):
    folder.mkdir()
    client = Client(binary, folder, reference, response_timeout=900, recording_mode="jsonl")
    report = dict(binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),required_stage_failures=[])
    meshes = {}
    def revision():
        return client.call(dict(command='inspect'))['revision']
    def apply(name, commands):
        return client.call(dict(command='apply', request_id=name,
                                expected_revision=revision(), commands=commands))
    def mesh():
        return client.call(dict(command='get_mesh'))['mesh']
    def load(path):
        client.call(dict(command='load', path=str(path), expected_revision=revision()))
    def export(label, closed=False):
        current = mesh()
        meshes[label] = current
        save(folder/(label+'.mesh.json'), current)
        report[label] = inspect_quad_mesh(current,closed)
        for channel,size in (('uv1',2),('colors',4)):
            values = current['game_attributes'][channel]
            assert set(values) == set(current['faces'])
            assert all(len(corners) == 4 and all(len(value) == size and all(math.isfinite(x) for x in value)
                       for value in corners) for corners in values.values())
        assert all(len(face['corner_uvs']) == 4 and all(all(math.isfinite(x) for x in uv)
                   for uv in face['corner_uvs']) for face in current['faces'].values())
        assert client.call(dict(command='intersections'))['intersections'] == []
        report[label]['attributes'] = dict(complete_uv0=True,complete_uv1=True,complete_rgba=True,
                                           semantics='finite complete channels; exact exterior and incoming fields separately audited')
        report[label]['represented_triangle_intersections'] = 0
        export_mesh(client, folder, label, current)
        if label in ('baseline','quality_baseline','smooth_baseline'):
            client.call(dict(command='view',path=str(folder/(label+'-viewer.html'))))
        return current
    try:
        frozen = fixture_path.parent/fixture['frozen_targets']
        assert read(frozen) == frozen_y_target_catalog(), 'independent frozen target coordinates/heights changed'
        report['frozen_targets_sha256'] = hashlib.sha256(frozen.read_bytes()).hexdigest()
        report['executor'] = capabilities(client, reference)
        for operation in ('dimensional_profile_junction', 'boundary_blending_rows'):
            save(folder/(operation+'-contract.json'), client.call(dict(command='describe_operation', operation=operation)))
        source_native = (fixture_path.parent/fixture['source_native']).resolve()
        report['source_native_transport_sha256'] = hashlib.sha256(source_native.read_bytes()).hexdigest()
        if source_native.suffix == '.gz':
            with gzip.open(source_native,'rb') as stream:
                data = stream.read(64*1024*1024+1)
            assert len(data) <= 64*1024*1024, 'decompressed fixture exceeds unchanged native bound'
            source_native = folder/'input-source.native.json'
            source_native.write_bytes(data)
        load(source_native)
        source = mesh()
        save(folder/'source.mesh.json', source)
        if fixture.get('attribute_policy'):
            assert set(source['game_attributes']['uv1']) == set(source['faces'])
            assert set(source['game_attributes']['colors']) == set(source['faces'])
            assert len({tuple(uv) for face in source['faces'].values() for uv in face['corner_uvs']}) > 4
            assert len({tuple(color) for colors in source['game_attributes']['colors'].values() for color in colors}) > 4
            assert all(face.get('shading') == 'smooth' for face in source['faces'].values())
            marked = fixture['attribute_policy']['marked_edges']
            assert marked and all(source['edges'][key]['seam'] and source['edges'][key]['crease'] == 1. for key in marked)
            report['nonvacuous_source_attributes'] = dict(policy=fixture['attribute_policy'],
                uv1_faces=len(source['game_attributes']['uv1']), color_faces=len(source['game_attributes']['colors']),
                marked_retained_edges=len(marked))
        report['source_native_sha256'] = hashlib.sha256(source_native.read_bytes()).hexdigest()
        if client.call(dict(command='inspect')).get('program'):
            apply('bake-source', [dict(command='bake_program')])
        params = copy.deepcopy(fixture['params'])
        parameters = {}
        for dimension in ('width', 'depth', 'shoulder_radius', 'blend_length'):
            # Scalar is not an arithmetic expression. Give every section its
            # own physical scalar and edit them together by the declared factor.
            for i, section in enumerate(params['incoming']):
                name = f'{dimension}_{i}'
                value = section[dimension]
                parameters[name] = dict(value=value, min=.9*value, max=1.1*value)
                section[dimension] = dict(parameter=name)
        program = dict(version=1, parameters=parameters, steps=[dict(name='junction', action=dict(
            kind='edit', target=fixture['target'], operation=dict(kind='dimensional_profile_junction', params=params)))])
        program['steps'].extend(copy.deepcopy(fixture.get('finishing_steps', [])))
        blending = {step['name']:step['action'].get('operation', {})
                    for step in program['steps'] if step['action'].get('operation', {}).get('kind') == 'boundary_blending_rows'}
        fairing = [step['action'].get('operation', {}) for step in program['steps']
                   if step['action'].get('operation', {}).get('kind') == 'subdivision_constrained_fair']
        has_multiple_depths = any(any(len(row['spacing']) >= 2 for row in operation['params']['rows'])
                                 for operation in blending.values())
        has_row_pins = any(op.get('pins', {}).get('source', {}).get('kind') == 'output' and
                           op['pins']['source'].get('step') in blending and
                           op['pins']['source'].get('role') == 'vertices.controls' for op in fairing)
        report['composition_scope'] = dict(two_depth_blending=has_multiple_depths,
                                          constrained_fairing_with_row_pins=has_row_pins)
        report['full_milestone_acceptance'] = False
        report['acceptance_note'] = 'Original-panel strict joint quality gate is separate; construction success alone is not full milestone acceptance.'
        save(folder/'active-program.json', program)
        apply('define-dimensional-program', [dict(command='define_program', program=program)])
        baseline = export('baseline')
        baseline_controls = refs(client, 'junction.vertices.dimension_controls')
        assert baseline_controls
        source_controls = set(baseline_controls).intersection(source['vertices'])
        assert source_controls, 'need retained source controls for independent dimensional correspondence'
        report['outside'] = exact_outside_patch(source, baseline, fixture['selected_faces'])
        report['incoming'] = y_incoming_witnesses(source, baseline, fixture['incoming_sections'])
        natives = {}
        baseline_native = folder/'baseline.native.json'
        client.call(dict(command='save', path=str(baseline_native)))
        assert baseline_native.stat().st_size <= 64*1024*1024
        natives['baseline'] = baseline_native
        # All four controls receive a real ten-percent edit and must affect the
        # complete represented geometry. Each trial starts from baseline native.
        report['dimensional_edits'] = {}
        dimensions = ('width', 'depth', 'shoulder_radius', 'blend_length') if fixture.get('variant', 'baseline') == 'baseline' and not nominal_only else ()
        for dimension in dimensions:
            for factor, suffix in ((.9, 'minus'), (1.1, 'plus')):
                load(baseline_native)
                values = {f'{dimension}_{i}': section[dimension]*factor
                          for i, section in enumerate(fixture['params']['incoming'])}
                label = dimension+'_'+suffix
                request = dict(command='prepare', request_id=label, expected_revision=revision(),
                               commands=[dict(command='set_parameters', values=values)])
                try:
                    prepared = client.call(request)
                except AssertionError:
                    response = client.records[-1]['response']
                    if response.get('ok') is not False:
                        raise
                    assert mesh() == baseline
                    report['dimensional_edits'][label] = dict(status='failed',factor=factor,values=values,response=response)
                    report['required_stage_failures'].append(dict(variant=label,stage='parameter_preview',response=response))
                    continue
                assert mesh() == baseline, 'preview changed published mesh'
                client.call(dict(command='commit', token=prepared['token']))
                replay = client.call(dict(request, command='apply'))
                assert replay['receipt']['replayed']
                candidate = export(label)
                geometry_changed = canonical_mesh(candidate) != canonical_mesh(baseline)
                controls = refs(client, 'junction.vertices.dimension_controls')
                assert len(controls) == len(baseline_controls), 'dimensional output control count changed'
                assert source_controls <= set(controls)
                matches = [dict(source_vertex=v, frozen_source_position=source['vertices'][v],
                                before=baseline['vertices'][v], after=candidate['vertices'][v],
                                displacement=math.dist(baseline['vertices'][v],candidate['vertices'][v]))
                           for v in sorted(source_controls, key=int)]
                matched_motion = max(row['displacement'] for row in matches)
                a, b = baseline['vertices'].values(), candidate['vertices'].values()
                movement = max(max(min(math.dist(p,q) for q in b) for p in a),
                               max(min(math.dist(p,q) for q in a) for p in b))
                meaningful = geometry_changed and matched_motion > .001 and movement > .001
                if not meaningful:
                    report['required_stage_failures'].append(dict(variant=label,stage='geometry_sensitivity',
                        matched_motion=matched_motion,vertex_set_distance=movement,minimum_exclusive=.001))
                report['dimensional_edits'][label] = dict(status='passed' if meaningful else 'failed',factor=factor, values=values,
                    bidirectional_vertex_set_distance=movement,
                    matched_dimension_control_max_displacement=matched_motion,
                    dimension_control_correspondence=matches,
                    outside=exact_outside_patch(source, candidate, fixture['selected_faces']),
                    incoming=y_incoming_witnesses(source, candidate, fixture['incoming_sections']))
                path = folder/(label+'.native.json')
                client.call(dict(command='save', path=str(path)))
                assert path.stat().st_size <= 64*1024*1024
                natives[label] = path
                client.call(dict(command='undo', expected_revision=revision()))
                assert canonical_mesh(mesh()) == canonical_mesh(baseline)
                client.call(dict(command='redo', expected_revision=revision()))
                assert canonical_mesh(mesh()) == canonical_mesh(candidate)
                load(path)
                assert canonical_mesh(mesh()) == canonical_mesh(candidate)
                reopened = client.call(dict(command='inspect'))['program']['parameters']
                assert all(reopened[name]['value'] == value for name,value in values.items())
                private = client.call(dict(command='prepare', request_id='discard-'+label,
                    expected_revision=revision(), commands=[dict(command='set_parameters', values={
                        f'{dimension}_{i}': section[dimension] for i, section in enumerate(fixture['params']['incoming'])})]))
                client.call(dict(command='discard', token=private['token']))
                assert canonical_mesh(mesh()) == canonical_mesh(candidate)
        for label, native in natives.items():
            load(native)
            cage = mesh()
            assert canonical_mesh(cage) == canonical_mesh(meshes[label]), 'native reopen changed cage'
            expected_parameters = {name:value['value'] for name,value in program['parameters'].items()}
            if label != 'baseline':
                expected_parameters.update(report['dimensional_edits'][label]['values'])
            actual_parameters = client.call(dict(command='inspect'))['program']['parameters']
            assert all(actual_parameters[name]['value'] == value for name,value in expected_parameters.items())
            report['native_parameters_'+label] = expected_parameters
            if has_multiple_depths and fixture.get('blending_source_columns'):
                prefix = copy.deepcopy(program)
                prefix['steps'] = prefix['steps'][:1]
                if label != 'baseline':
                    for name,value in report['dimensional_edits'][label]['values'].items():
                        prefix['parameters'][name]['value'] = value
                apply('audit-junction-prefix-'+label, [dict(command='replace_program', program=prefix)])
                before_rows = mesh()
                columns = [[before_rows['vertices'][v] for v in column]
                           for column in fixture['blending_source_columns']]
                row = next(iter(blending.values()))['params']['rows'][0]
                expected = blending_row_targets(columns, row['directions'], row['spacing'], row['slope_falloff'])
                prefix['steps'] = copy.deepcopy(program['steps'][:2])
                apply('audit-before-fair-'+label, [dict(command='replace_program', program=prefix)])
                before_fair = mesh()
                fair_step = next(step for step in program['steps']
                                 if step['action'].get('operation', {}).get('kind') == 'subdivision_constrained_fair')
                fair_op = fair_step['action']['operation']
                audit_params = copy.deepcopy(fair_op['params'])
                sample_target = audit_params['constraints']['positions'][0]['sample']['face']
                apply('select-fair-audit-'+label, [dict(command='bake_program'),
                    dict(command='select_target', name='fair_audit_patch', target=fair_step['action']['target']),
                    dict(command='select_target', name='fair_audit_sample', target=sample_target),
                    dict(command='select_target', name='fair_audit_pins', target=fair_op['pins'])])
                audit_params['constraints']['positions'][0]['sample']['face'] = 'fair_audit_sample'
                audit = client.call(dict(command='character_surface', expected_revision=revision(), request=dict(
                    kind='inspect_subdivision_constrained_fair', selection='fair_audit_patch',
                    pins='fair_audit_pins', params=audit_params)))
                shared_source = set(source['vertices']).intersection(before_fair['vertices'],cage['vertices'])
                moved = [dict(source_vertex=v, before=before_fair['vertices'][v], after=cage['vertices'][v],
                              displacement=math.dist(before_fair['vertices'][v],cage['vertices'][v]))
                         for v in sorted(shared_source,key=int) if before_fair['vertices'][v] != cage['vertices'][v]]
                report['fairing_'+label] = dict(scope='existing finite constrained-fair feasibility; max_error .5 is not an exact position lock',
                    prospective_cpu_derived=audit, changed_source_positions=moved,
                    maximum_cage_displacement=max((r['displacement'] for r in moved),default=0.))
                load(native)
                errors = []
                for depth, points in enumerate(expected):
                    ids = [column[depth+1] for column in fixture['blending_source_columns']]
                    role = refs(client, f'blending.vertices.row_0_depth_{depth}')
                    assert set(role) == set(ids)
                    for vertex,point in zip(ids,points):
                        assert cage['vertices'][vertex] == before_fair['vertices'][vertex], 'fairing moved exact row pin'
                        error = math.dist(cage['vertices'][vertex],point)
                        assert error <= 4e-6, ('independent blending target mismatch or fairing moved pin', label, depth, vertex, error)
                        errors.append(dict(depth=depth, source_vertex=vertex, target=point,
                                           final=cage['vertices'][vertex], error=error))
                report['blending_targets_'+label] = errors
            apply('bake-quality-'+label, [dict(command='bake_program')])
            try:
                apply('subdivide-'+label, [dict(command='operation', operation=dict(kind='subdivide', parameters=dict(faces=list(map(int,cage['faces'])))))])
            except AssertionError:
                response = client.records[-1]['response']
                if response.get('ok') is not False:
                    raise
                assert mesh() == cage
                report['required_stage_failures'].append(dict(variant=label,stage='open_subdivision',response=response))
                quality = None
            else:
                quality = export('quality_'+label)
            variant = fixture.get('variant', 'baseline') if label == 'baseline' else {
                'width_minus':'width_minus_10_percent', 'width_plus':'width_plus_10_percent',
                'depth_minus':'depth_minus_10_percent', 'depth_plus':'depth_plus_10_percent',
                'shoulder_radius_minus':'radius_minus_10_percent', 'shoulder_radius_plus':'radius_plus_10_percent',
                'blend_length_minus':'blend_minus_10_percent', 'blend_length_plus':'blend_plus_10_percent'}[label]
            if quality is not None:
                try:
                    quality_report = measure_oblique_y(quality, variant)
                    quality_report["fidelity"] = y_fidelity(quality_report)
                    if quality_report["fidelity"]["status"] != "passed":
                        report["required_stage_failures"].append(dict(variant=label, stage="independent_y_fidelity", failures=quality_report["fidelity"]["failures"]))
                except (AssertionError,ValueError) as error:
                    quality_report = dict(status='failed',variant=variant,error=str(error),required_samples=1156)
                    report['required_stage_failures'].append(dict(variant=label,stage='physical_quality_sampling',error=str(error)))
                save(folder/('quality_'+label+'.json'),quality_report)
            load(native)
            apply('bake-shell-'+label, [dict(command='bake_program')])
            assert len(cage['faces']) <= 1024
            try:
                apply('shell-'+label, [dict(command='operation', operation=dict(kind='quad_shell', parameters=dict(
                    faces=list(map(int,cage['faces'])), params=dict(thickness=.0625, placement='centered', weights=[]))))])
            except AssertionError:
                response = client.records[-1]['response']
                if response.get('ok') is not False:
                    raise
                assert mesh() == cage
                report['required_stage_failures'].append(dict(variant=label,stage='normal_quad_shell',response=response,
                    shell_subdivision='unexecuted because shell did not publish'))
                continue
            shell = export('shell_'+label, True)
            report['shell_'+label]['independent_thickness'] = normal_shell_witness(cage, shell)
            try:
                apply('shell-subdivide-'+label, [dict(command='operation', operation=dict(kind='subdivide', parameters=dict(faces=list(map(int,shell['faces'])))))])
            except AssertionError:
                response = client.records[-1]['response']
                if response.get('ok') is not False:
                    raise
                assert mesh() == shell
                report['required_stage_failures'].append(dict(variant=label,stage='shell_subdivision',response=response))
                continue
            export('smooth_'+label, True)
        report['native_bytes'] = {name:path.stat().st_size for name,path in natives.items()}
        report['status'] = 'failed' if report['required_stage_failures'] else 'passed'
        return meshes, report
    except Exception as error:
        report.update(status='failed', error=str(error))
        if client.records:
            last = client.records[-1]
            report['failure_response'] = last['response']
            if last['response'].get('ok') is False and last['request'].get('request_id') == 'define-dimensional-program':
                report['rejection_atomic'] = revision() == last['request']['expected_revision'] and mesh() == source
                assert report['rejection_atomic']
        report['required_stage_failures'].append(dict(stage='backend_workflow',error=str(error)))
        return meshes,report
    finally:
        save(folder/'report.json', report)
        client.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--fixture', type=Path, required=True)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--mode', choices=('reference','gpu','both'), default='reference')
    parser.add_argument('--nominal-only', action='store_true', help='Explicit baseline-only diagnostic; does not cover the dimensional variant matrix')
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    folder = fresh_output(args.out)
    binary = folder/'mesh-cli'
    shutil.copy2(args.binary.resolve(),binary)
    binary_sha256 = hashlib.sha256(binary.read_bytes()).hexdigest()
    fixture = read(args.fixture)
    save(folder/'acceptance-manifest.json', acceptance_manifest())
    save(folder/'fixture.json', fixture)
    results = {}
    try:
        for name in (('reference','gpu') if args.mode == 'both' else (args.mode,)):
            results[name] = run_backend(binary.resolve(), folder/name, name == 'reference', fixture, args.fixture.resolve(), args.nominal_only)
    except Exception as error:
        save(folder/'summary.json',dict(status='failed',error=str(error),
            binary_sha256=binary_sha256,
            fixture_sha256=hashlib.sha256(args.fixture.read_bytes()).hexdigest(),
            full_milestone_acceptance=False))
        raise
    parity = dict(compared_labels=[],missing_reference_labels=[],missing_gpu_labels=[],indexed_mesh_mismatches=[],glb_byte_mismatches=[])
    if len(results) == 2:
        a, b = results['reference'][0], results['gpu'][0]
        parity['missing_reference_labels'] = sorted(b.keys()-a.keys())
        parity['missing_gpu_labels'] = sorted(a.keys()-b.keys())
        parity['compared_labels'] = sorted(a.keys()&b.keys())
        for name in parity['compared_labels']:
            if a[name] != b[name]:
                parity['indexed_mesh_mismatches'].append(name)
            reference_glb = folder/'reference'/(name+'.glb')
            gpu_glb = folder/'gpu'/(name+'.glb')
            if not reference_glb.exists() or not gpu_glb.exists() or reference_glb.read_bytes() != gpu_glb.read_bytes():
                parity['glb_byte_mismatches'].append(name)
    parity_failed = any(parity[key] for key in ('missing_reference_labels','missing_gpu_labels','indexed_mesh_mismatches','glb_byte_mismatches'))
    failed = any(result[1]['status'] != 'passed' for result in results.values()) or parity_failed
    save(folder/'summary.json', dict(status='failed' if failed else 'passed',
        binary_sha256=binary_sha256,
        fixture_sha256=hashlib.sha256(args.fixture.read_bytes()).hexdigest(),
        backend_parity=len(results)==2 and bool(parity['compared_labels']) and not parity_failed,
        glb_byte_parity=len(results)==2 and bool(parity['compared_labels']) and not parity_failed,
        backend_comparison=parity,
        full_milestone_acceptance=False,
        scope='independent Y construction and recovery; strict original-panel joint gates remain separately required',
        nominal_only=args.nominal_only,
        required_stage_failures={name:result[1]['required_stage_failures'] for name,result in results.items()},
        executors={name:result[1]['executor'] for name,result in results.items()}))
    if failed:
        raise SystemExit('Required stages failed; all available cages, recovery, quality and backend comparisons were retained.')


if __name__ == '__main__':
    main()
