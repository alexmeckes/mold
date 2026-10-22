#!/usr/bin/env python3
"""Check changed Markdown links and recorded shoulder claims, without regeneration.
Run with the same jsonschema-enabled Python used for verify-schema.py.
Every --out must be fresh; existing evidence is never overwritten.
"""
import argparse
import hashlib
import json
import math
from pathlib import Path
import runpy
import struct
import subprocess

FIX = Path(__file__).resolve().parent
ROOT = FIX.parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', required=True, type=Path)
    args = parser.parse_args()
    out = args.out.resolve()
    assert not out.exists(), 'Fresh evidence directory required'
    helper = runpy.run_path(str(FIX / 'verify-schema.py'))
    changed = subprocess.check_output(['git', 'diff', '--name-only', '--', '*.md'], cwd=ROOT, text=True).splitlines()
    untracked = subprocess.check_output(['git', 'ls-files', '--others', '--exclude-standard', '--', '*.md'], cwd=ROOT, text=True).splitlines()
    docs = sorted({ROOT / p for p in changed + untracked if (ROOT / p).is_file()})
    links = helper['doc_links'](docs)
    evidence = []
    sha = lambda p: hashlib.sha256(p.read_bytes()).hexdigest()

    def read(p):
        evidence.append({'path': str(p.relative_to(ROOT)), 'sha256': sha(p)})
        return json.loads(p.read_text())

    verified = FIX / 'verified'
    shoulder = verified / 'shoulder'
    model = read(shoulder / 'report.json')
    assert (model['vertices'], model['faces'], model['assembly_triangles']) == (293, 339, 521)
    assert model['other_mesh_fields_exact'] and all(v == 0 for v in model['maxima'].values())
    mesh = read(shoulder / 'mesh.json')
    assert mesh == read(shoulder / 'reference-mesh.json')
    assert (len(mesh['vertices']), len(mesh['faces'])) == (293, 339)
    assert read(shoulder / 'resized-mesh.json') == read(shoulder / 'resized-reference-mesh.json')
    raw = (shoulder / 'shoulder.glb').read_bytes()
    length = struct.unpack_from('<I', raw, 12)[0]
    gltf = json.loads(raw[20:20 + length])
    triangles = sum(gltf['accessors'][p['indices'] if 'indices' in p else p['attributes']['POSITION']]['count'] // 3 for mesh in gltf['meshes'] for p in mesh['primitives'])
    assert len(gltf['meshes']) == 4 and triangles == 521
    godot = read(verified / 'godot-shoulder-final/report.json')
    assert godot['passed'] and not godot['failures']
    assert (godot['checked_meshes'], godot['checked_triangles']) == (4, 521)
    validation = read(shoulder / 'shoulder.glb.validation.json')['issues']
    assert (validation['numErrors'], validation['numWarnings'], validation['numInfos']) == (0, 0, 22)
    for material in range(6):
        for channel in range(2):
            report = read(shoulder / f'uv-{material}-{channel}.json')
            assert not report['overlaps']
            assert all(t['signed_uv_area'] > 0 and math.isfinite(t['signed_uv_area']) and math.isfinite(t['stretch_max']) for t in report['triangles'])
    density = read(shoulder / 'uv-density-summary.json')
    assert len(density['materials']) == 12
    assert all(abs(x['aggregate_density'] / 128 - 1) < 1e-5 for x in density['materials'])
    attachments = []
    for state, expected in [('default', 4.88028790167799e-8), ('resized', 8.133140847463679e-8)]:
        a = read(shoulder / f'attachment-{state}.json')
        assert a['passed'] and a['max_distance'] == expected and a['max_distance'] < 2e-6
        assert sum(len(c['samples']) for c in a['caps']) == 12
        attachments.append({'state': state, 'samples': 12, 'max_distance': a['max_distance']})
    negative = read(verified / 'attempt-005/attachment-negative-resized.json')
    assert not negative['passed'] and abs(negative['max_distance'] - .011626) < 1e-6
    schema = read(verified / 'schema-attempt-2/report.json')
    assert (schema['schema_count'], schema['operation_contract_count'], schema['game_contract_count'], schema['validated_request_count']) == (18, 50, 36, 78)
    report = {
        'status': 'pass', 'scope': 'Markdown links and recorded evidence claims only; no new geometry execution',
        'driver_sha256': sha(Path(__file__)),
        'documentation_files': [{'path': str(p.relative_to(ROOT)), 'sha256': sha(p)} for p in docs],
        'local_link_count': len(links),
        'claims': {
            'source_vertices': 293, 'source_faces': 339, 'exported_meshes': 4, 'exported_triangles': 521,
            'gpu_reference_recorded_states_exact': True, 'uv_material_channel_audits': 12,
            'aggregate_density_relative_error_below': 1e-5, 'local_uv_density_variation_explicitly_disclosed': True,
            'gltf_errors': 0, 'gltf_warnings': 0, 'gltf_infos': 22,
            'godot_checked_meshes': 4, 'godot_checked_triangles': 521,
            'godot_uv_colors_scope': 'presence, count and finiteness; docs do not claim exact imported values',
            'godot_shading_scope': 'finite unit normals/tangents, orthogonality and handedness',
            'attachments': attachments, 'attachment_scope': '12 represented cap-vertex samples at two widths; no continuous/global certification',
            'negative_attachment_distance': negative['max_distance'], 'schema_counts': [18, 50, 36, 78],
        },
        'reviewed_evidence': evidence, 'actionable_claim_issues': [],
    }
    out.mkdir(parents=True)
    (out / 'report.json').write_text(json.dumps(report, indent=2) + '\n')
    (out / 'local-links.json').write_text(json.dumps(links, indent=2) + '\n')
    print(json.dumps({'status': 'pass', 'markdown_files': len(docs), 'local_links': len(links), 'reviewed_evidence_files': len(evidence), 'report': str(out.relative_to(ROOT) / 'report.json')}, indent=2))


if __name__ == '__main__':
    main()
