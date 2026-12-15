"""Single-call count-preserving repair of an explicitly authored skewed panel.

Requires built mesh-cli and attribute_review_import. CPU reference evidence only;
no performance or visual acceptance claims. Writes a fresh artifacts/local folder.
"""
import argparse
from pathlib import Path
import subprocess
import tempfile

from review_attribute_quality import ROOT, digest, write_json, assert_polymesh_f32_exact
from mesh import repair_triangle_quality, assess_mesh_quality, assess_attribute_preservation
from mesh_kernel import Client

# Authored before running: these limits are never adjusted from observed results.
POLICY = {'minimum_triangle_shape': .3, 'minimum_triangle_angle_degrees': 10,
          'maximum_triangle_edge_ratio': 4, 'maximum_sampled_distance': 1e-6,
          'maximum_sampled_normal_deviation_degrees': 0}
QUALITY = {'max_samples_per_direction': 256, 'max_triangle_tests': 2000000,
           'hotspot_limit': 16}
OPTIONS = {'limits': {**POLICY, 'quality': QUALITY, 'max_evaluations': 128},
           'max_flips': 32, 'max_attempts': 256}


def skewed_panel():
    """Frozen integer identities and exactly represented coordinates; +Z owners."""
    vertices = {'1': [-2, 0, 0], '2': [2, 0, 0], '3': [0, .25, 0], '4': [0, -1, 0]}
    owners = {'5': [1, 2, 3], '6': [2, 1, 4]}
    faces = {key: {'vertices': ids, 'corner_uvs': [vertices[str(i)][:2] for i in ids],
                   'material': 0} for key, ids in owners.items()}
    pairs = ([1, 2], [2, 3], [1, 3], [1, 4], [2, 4])
    edges = {str(i): {'vertices': pair, 'seam': False, 'crease': 0}
             for i, pair in enumerate(pairs, 7)}
    attributes = {'uv1': {key: [[vertices[str(i)][0] / 4 + .5,
                               vertices[str(i)][1] / 2 + .5] for i in ids]
                          for key, ids in owners.items()},
                  'colors': {key: [[.25, .5, .75, 1] for _ in ids]
                             for key, ids in owners.items()}}
    return {'vertices': vertices, 'faces': faces, 'edges': edges,
            'game_attributes': attributes, 'next_id': 12}


def intake(client, importer, out, label, mesh):
    path, checkpoint = out / f'{label}.json', out / f'{label}.mesh.json'
    write_json(path, mesh)
    subprocess.run([str(importer), str(path), str(checkpoint)], check=True)
    client.call({'command': 'load', 'expected_revision': client.revision,
                 'path': str(checkpoint)})
    loaded = client.call({'command': 'get_mesh'})['mesh']
    write_json(out / f'{label}-readback.json', loaded)
    return loaded, assert_polymesh_f32_exact(mesh, loaded)


def review(out, binary, importer):
    source = skewed_panel()
    record = {'fixture': 'explicit_skewed_planar_two_triangle_chart',
              'executor': 'mesh-cli --reference; cpu-asset-derivation; no GPU checks',
              'binary_sha256': digest(binary), 'importer_sha256': digest(importer),
              'requested_options': OPTIONS,
              'reference_scope': 'sampled_not_certified; exact planar proof and zero-deviation native rotation guard'}
    with Client(binary, reference=True, timeout=300) as client:
        client.inspect()
        source, record['source_roundtrip_exact'] = intake(client, importer, out, 'source', source)
        record['source_sha256'] = digest(out / 'source.json')
        identity = client.inspect()
        initial = assess_mesh_quality(client, POLICY, expected_revision=client.revision,
                                      reference=source, options=QUALITY)
        write_json(out / 'source-quality.json', initial)
        revision = client.revision
        write_json(out / 'repair-request.json', {'command': 'repair_triangle_quality',
                   'expected_revision': revision, 'options': OPTIONS})
        response = repair_triangle_quality(client, OPTIONS, expected_revision=revision)
        write_json(out / 'repair-result.json', response)
        after = client.inspect()
        if any(after[k] != identity[k] for k in ('revision', 'document_id')):
            raise RuntimeError('Repair changed source identity or revision')
        record['source_after_repair_exact'] = assert_polymesh_f32_exact(
            source, client.call({'command': 'get_mesh'})['mesh'])
        result = response['result']
        if result['attempts'] != result['flips'] + sum(result['rejections'].values()):
            raise RuntimeError('Repair attempt accounting differs from outcomes')
        candidate, record['candidate_roundtrip_exact'] = intake(
            client, importer, out, 'candidate', result['mesh'])
        if source['vertices'] != candidate['vertices']:
            raise RuntimeError('Repair changed frozen vertex identities or positions')
        if len(source['faces']) != len(candidate['faces']) or any(
                len(face['vertices']) != 3 for face in candidate['faces'].values()):
            raise RuntimeError('Repair changed triangle owners/count')
        quality = assess_mesh_quality(client, POLICY, expected_revision=client.revision,
                                      reference=source, options=QUALITY)
        attributes = assess_attribute_preservation(client, source, expected_revision=client.revision)
        write_json(out / 'candidate-quality.json', quality)
        write_json(out / 'candidate-attributes.json', attributes)
        comparisons = {'initial_quality': initial['inspection']['report'],
                       'final_quality': quality['inspection']['report'],
                       'protected_attributes': attributes['inspection']['report']}
        for name, report in comparisons.items():
            if result[name] != report:
                raise RuntimeError(f'{name} differs from independent Rust inspection')
        counts = [initial['inspection']['report']['represented_triangles'],
                  quality['inspection']['report']['represented_triangles']]
        if counts != [2, 2]:
            raise RuntimeError('Independent represented triangle counts changed')
        record.update(success=result['success'], changed=result['changed'],
                      initial_status=initial['status'], final_status=quality['status'],
                      protected_attributes_status=attributes['status'],
                      vertices_exact=True, triangle_counts=counts, reports_exact=True,
                      flips=result['flips'], attempts=result['attempts'],
                      quality_evaluations=result['quality_evaluations'],
                      termination=result['termination'], rejections=result['rejections'])
        record['accepted'] = (result['success'] and result['changed']
                              and initial['status'] == 'fail' and quality['status'] == 'pass'
                              and attributes['status'] == 'pass')
    if digest(out / 'source.json') != record['source_sha256']:
        raise RuntimeError('Authored source changed')
    write_json(out / 'summary.json', record)
    return record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/mesh-cli')
    parser.add_argument('--importer', type=Path,
                        default=ROOT / 'target/release/examples/attribute_review_import')
    parser.add_argument('--out', type=Path)
    args = parser.parse_args()
    binary, importer = args.binary.resolve(strict=True), args.importer.resolve(strict=True)
    local = ROOT / 'artifacts/local'
    local.mkdir(exist_ok=True)
    if args.out:
        out = args.out.resolve()
        if not out.is_relative_to(local.resolve()):
            parser.error('--out must be a fresh directory under artifacts/local')
        out.mkdir(parents=True, exist_ok=False)
    else:
        out = Path(tempfile.mkdtemp(prefix='triangle-quality-repair-', dir=local))
    print(out, flush=True)
    record = review(out, binary, importer)
    if not record['accepted']:
        raise SystemExit('Triangle repair review did not meet the frozen policy; see summary.json')


if __name__ == '__main__':
    main()
