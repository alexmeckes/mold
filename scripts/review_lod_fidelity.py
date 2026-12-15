"""Compare opt-in LOD recipes with legacy reduction on two frozen assets.

Requires a built release mesh-cli and attribute_review_import. Uses the CPU
reference session and writes a fresh artifacts/local directory.
"""
import argparse
import hashlib
import json
import math
from pathlib import Path
import subprocess
import tarfile
import tempfile

from review_attribute_quality import (
    ASSETS, ROOT, QUALITY_LIMITS, assert_polymesh_f32_exact, digest,
    fixed_view, write_json,
)
from mesh import assess_attribute_preservation, assess_mesh_quality
from mesh_kernel import Client, KernelError

TARGETS = dict(zip(ASSETS, (180, 324)))
DEFAULT_FIDELITY = {'normal_weight': 1.0, 'uv_weight': 1.0,
                    'max_normal_deviation_degrees': 45.0, 'max_uv_stretch': 2.0}
ARCHIVE = ROOT / 'benchmarks/mesh-deep-lod-assets-2026-10-31-evidence.tar.gz'


def review_index(out, assets):
    sections = []
    for asset, record in assets.items():
        panels = []
        labels = [('source', 'Source')] + [(label, label.replace('_', ' ').title())
                  for label in ('legacy', 'fidelity', 'surface_guard') if label in record]
        for label, title in labels:
            if label != 'source' and record[label].get('request_status') == 'rejected':
                panels.append(f'<article><h3>{title} · rejected</h3>'
                              f'<a href="{asset}/{label}-result.json">Exact rejection response</a></article>')
                continue
            count = record['source_triangles'] if label == 'source' else record[label]['actual_triangles']
            panels.append(f'<article><h3>{title} · {count} triangles</h3>'
                          f'<iframe title="{asset} {label}" src="{asset}/{label}.html"></iframe></article>')
        sections.append(f'<section><h2>{asset} · target {record["target_triangles"]}</h2>'
                        f'<div class="panels">{"".join(panels)}</div></section>')
    page = '''<!doctype html><html lang="en"><meta charset="utf-8"><title>LOD fidelity review</title>
<style>body{font:14px system-ui;background:#14181e;color:#dce2e8;margin:20px}
button{padding:10px;margin-right:8px}.panels{display:grid;grid-template-columns:repeat(auto-fit,minmax(300px,1fr));gap:12px}
iframe{width:100%;height:620px;border:1px solid #465566}h3{font-size:14px}a{color:#b6d8ff}</style>
<h1>LOD fidelity review</h1>
<p>Same source camera, lighting and viewport for all meshes. The checker shows UV0.
Geometry, protected attributes, sampled fidelity and visual observations are recorded separately.</p>
<p><a href="summary.json">Machine summary</a> · <a href="visual-review.json">Visual review record</a></p>
<nav><button data-mode="clay">Clay</button><button data-mode="normals">Normals</button><button data-mode="uv">UV checker</button></nav>
SECTIONS<script>
window.reviewMode = 'clay';
window.setReviewMode = mode => {
    window.reviewMode = mode;
    for (const f of document.querySelectorAll('iframe')) f.contentWindow.setAttributeReviewMode?.(mode);
};
for (const b of document.querySelectorAll('[data-mode]')) b.onclick = () => window.setReviewMode(b.dataset.mode);
for (const f of document.querySelectorAll('iframe')) f.onload = () => f.contentWindow.setAttributeReviewMode(window.reviewMode);
</script></html>'''.replace('SECTIONS', '\n'.join(sections))
    (out / 'index.html').write_text(page)


def load_view(client, importer, folder, label, source, mesh):
    path = folder / f'{label}.json'
    checkpoint = folder / f'{label}.mesh.json'
    view = folder / f'{label}.html'
    subprocess.run([importer, path, checkpoint], check=True)
    client.call({'command': 'load', 'expected_revision': client.revision, 'path': str(checkpoint)})
    reopened = client.call({'command': 'get_mesh'})['mesh']
    equality = assert_polymesh_f32_exact(mesh, reopened)
    client.call({'command': 'view', 'path': str(view)})
    return equality, fixed_view(view, source)


def review_asset(retained, asset, folder, binary, importer, fidelity,
                 guard_surface=False, guard_only=False, max_evaluations=128):
    folder.mkdir()
    member_hashes = {}
    for label, name in (('source', 'source.json'), ('policy', 'policy.json')):
        member = retained.getmember(f'measured/{asset}/{name}')
        if not member.isfile():
            raise ValueError(f'Expected an ordinary archived file: {member.name}')
        with retained.extractfile(member) as archived:
            data = archived.read()
        (folder / f'{label}.json').write_bytes(data)
        member_hashes[member.name] = hashlib.sha256(data).hexdigest()
    source = json.loads((folder / 'source.json').read_text())
    policy = json.loads((folder / 'policy.json').read_text())
    target = TARGETS[asset]
    if policy['targets'][0] != target:
        raise ValueError(f'Archived target changed for {asset}')
    assessment_options = {'quality': policy['quality_options'], **{
        key: QUALITY_LIMITS[key] for key in ('maximum_sampled_distance',
                                             'maximum_sampled_normal_deviation_degrees')}}
    record = {'archive_members_sha256': member_hashes, 'target_triangles': target,
              'assessment_options': assessment_options,
              'source_triangles': sum(len(face['vertices']) - 2 for face in source['faces'].values())}
    candidates = {}
    with Client(binary, reference=True, timeout=300) as client:
        client.inspect()
        equality, camera = load_view(client, importer, folder, 'source', source, source)
        record.update(source_roundtrip_exact=equality, camera=camera)
        if guard_surface:
            source_quality = assess_mesh_quality(
                client, QUALITY_LIMITS, expected_revision=client.revision,
                reference=source, options=policy['quality_options'])
            write_json(folder / 'source-quality-screen.json', source_quality)
            record['source_quality_screen'] = source_quality['status']
        revision = client.revision
        policies = [] if guard_only else [('legacy', {}), ('fidelity', fidelity)]
        if guard_surface:
            policies.append(('surface_guard', {**fidelity, 'quality_limits': {
                **QUALITY_LIMITS, 'quality': policy['quality_options'],
                'max_evaluations': max_evaluations}}))
        for label, override in policies:
            print(f'{asset}: deriving {label} at {target} triangles', flush=True)
            request = {'command': 'generate_lods', 'targets': [target],
                       'max_error': policy['max_error'],
                       'options': {**policy['lod_options'], 'report_fidelity': True, **override},
                       'assessment': assessment_options}
            write_json(folder / f'{label}-request.json', request)
            try:
                result = client.call(request)
            except KernelError as error:
                if label != 'surface_guard':
                    raise
                write_json(folder / f'{label}-result.json', error.response)
                record[label] = {'request_status': 'rejected', 'response': error.response,
                                 'method_options': request['options'],
                                 'target_reached': False, 'exact_target_reached': False,
                                 'actual_triangles': None, 'quality_screen': 'not_produced'}
                continue
            write_json(folder / f'{label}-result.json', result)
            if result['revision'] != revision or result['backend'] != 'cpu-asset-derivation':
                raise RuntimeError('Unexpected LOD revision or executor')
            level, = result['lods']
            assessment, = result['assessments']
            mesh = level['mesh']
            candidates[label] = mesh
            write_json(folder / f'{label}.json', mesh)
            record['source_triangles'] = result['feasibility']['source_triangles']
            record[label] = {key: assessment[key] for key in (
                'actual_triangles', 'target_reached', 'geometry_valid', 'sampled_quality',
                'distance_status', 'normal_deviation_status')}
            record[label]['request_status'] = 'produced'
            record[label]['max_cluster_error'] = level['max_cluster_error']
            record[label]['termination'] = level['termination']
            record[label]['fidelity'] = level['fidelity']
            record[label]['method_options'] = request['options']
            record[label]['diagnostics'] = level['diagnostics']
            record[label]['candidate_attempts'] = level['candidate_attempts']
            record[label]['collapsed_edges'] = level['collapsed_edges']
            if 'quality_guard' in level:
                record[label]['quality_guard'] = level['quality_guard']
            reference = assessment['quality']['reference']
            for field in ('maximum_sampled_distance', 'maximum_sampled_normal_deviation_degrees'):
                record[label][field] = reference[field]
        record['source_after_reduction_exact'] = assert_polymesh_f32_exact(
            source, client.call({'command': 'get_mesh'})['mesh'])
        for label, mesh in candidates.items():
            equality, _ = load_view(client, importer, folder, label, source, mesh)
            audit = assess_attribute_preservation(client, source, expected_revision=client.revision)
            write_json(folder / f'{label}-attributes.json', audit)
            quality = assess_mesh_quality(client, QUALITY_LIMITS, expected_revision=client.revision,
                                          reference=source, options=policy['quality_options'])
            write_json(folder / f'{label}-quality-screen.json', quality)
            record[label].update(native_roundtrip_exact=equality, exact_protected_audit=audit['status'],
                                 quality_screen=quality['status'],
                                 exact_target_reached=(record[label]['target_reached']
                                                       and record[label]['actual_triangles'] == target))
    record['exact_count_comparison'] = all(
        record[label]['target_reached'] and record[label]['actual_triangles'] == target
        for label, _ in policies)
    for member, expected_hash in member_hashes.items():
        if digest(folder / Path(member).name) != expected_hash:
            raise RuntimeError(f'Archived input changed during review: {member}')
    return record


def optional_limit(value):
    return None if value == 'none' else float(value)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/mesh-cli')
    parser.add_argument('--importer', type=Path, default=ROOT / 'target/release/examples/attribute_review_import')
    parser.add_argument('--out', type=Path)
    parser.add_argument('--asset', choices=ASSETS, help='review just one of the two fixtures')
    parser.add_argument('--guard-surface', action='store_true',
                        help='also derive a candidate using the unchanged whole-surface quality screen')
    parser.add_argument('--guard-only', action='store_true',
                        help='derive only the guarded candidate; implies --guard-surface')
    parser.add_argument('--guard-max-evaluations', type=int, default=128,
                        help='whole-surface trial evaluation budget (default 128)')
    for key, value in DEFAULT_FIDELITY.items():
        if key.startswith('max_'):
            parser.add_argument(f'--{key.replace("_", "-")}', type=optional_limit, default=value,
                                help=f'local fidelity limit (default {value:g}, use "none" to omit)')
        else:
            parser.add_argument(f'--{key.replace("_", "-")}', type=float, default=value,
                                help=f'local fidelity weight (default {value:g})')
    args = parser.parse_args()
    if not 1 <= args.guard_max_evaluations <= 4096:
        parser.error('--guard-max-evaluations must be between 1 and 4096')
    args.guard_surface = args.guard_surface or args.guard_only
    fidelity = {key: getattr(args, key) for key in DEFAULT_FIDELITY if getattr(args, key) is not None}
    if any(not math.isfinite(value) for value in fidelity.values()):
        parser.error('fidelity options must be finite')
    binary, importer = args.binary.resolve(strict=True), args.importer.resolve(strict=True)
    local = ROOT / 'artifacts/local'
    local.mkdir(exist_ok=True)
    if args.out:
        out = args.out.resolve()
        if not out.is_relative_to(local.resolve()):
            parser.error('--out must be a new directory under artifacts/local')
        out.mkdir(parents=True, exist_ok=False)
    else:
        out = Path(tempfile.mkdtemp(prefix='lod-fidelity-', dir=local))
    print(out, flush=True)
    summary = {'archive': str(ARCHIVE.relative_to(ROOT)), 'archive_sha256': digest(ARCHIVE),
               'binary_sha256': digest(binary), 'importer_sha256': digest(importer),
               'executor': 'mesh-cli --reference; cpu-asset-derivation; no GPU checks',
               'fidelity_options': fidelity,
               'quality_limits': QUALITY_LIMITS,
               'guard_surface': args.guard_surface, 'guard_only': args.guard_only,
               'guard_max_evaluations': args.guard_max_evaluations if args.guard_surface else None,
               'sampled_limit_origin': 'existing attribute-quality review screen',
               'assets': {}, 'visual_review': 'pending'}
    with tarfile.open(ARCHIVE) as retained:
        for asset in (args.asset,) if args.asset else ASSETS:
            summary['assets'][asset] = review_asset(
                retained, asset, out / asset, binary, importer, fidelity,
                args.guard_surface, args.guard_only, args.guard_max_evaluations)
    candidate_label = 'surface_guard' if args.guard_surface else 'fidelity'
    summary['candidate_label'] = candidate_label
    summary['candidate_quality_screen'] = (
        'pass' if all(asset[candidate_label]['quality_screen'] == 'pass'
                      for asset in summary['assets'].values()) else 'fail')
    write_json(out / 'summary.json', summary)
    write_json(out / 'visual-review.json', {'status': 'pending', 'assets': {
        asset: {mode: {'status': 'pending', 'observations': ''} for mode in ('clay', 'normals', 'uv')}
        for asset in summary['assets']}})
    review_index(out, summary['assets'])


if __name__ == '__main__':
    main()
