"""One bounded repair -> guarded LOD review against immutable archived originals.

Requires built mesh-cli and attribute_review_import; writes a fresh local directory.
Each stage has its own cluster/local correspondence domain. Final acceptance is
independently measured against the ORIGINAL source, never the repaired mesh.
"""
import argparse
import hashlib
import json
from pathlib import Path
import tarfile
import tempfile

from review_lod_fidelity import ARCHIVE, DEFAULT_FIDELITY, TARGETS, load_view
from review_attribute_quality import (
    ASSETS, ROOT, QUALITY_LIMITS, QUALITY_OPTIONS, assert_polymesh_f32_exact,
    digest, write_json,
)
from mesh import assess_attribute_preservation, assess_mesh_quality
from mesh_kernel import Client, KernelError

# Retain the previously accepted fidelity recipe in both stages.
FIDELITY = {**DEFAULT_FIDELITY, 'uv_weight': 0.01}


def review_asset(retained, asset, folder, binary, importer, budget):
    folder.mkdir()
    hashes = {}
    for label in ('source', 'policy'):
        member = retained.getmember(f'measured/{asset}/{label}.json')
        if not member.isfile():
            raise ValueError(f'Expected ordinary archived file: {member.name}')
        with retained.extractfile(member) as stream:
            data = stream.read()
        (folder / f'{label}.json').write_bytes(data)
        hashes[member.name] = hashlib.sha256(data).hexdigest()
    source = json.loads((folder / 'source.json').read_text())
    policy = json.loads((folder / 'policy.json').read_text())
    target = TARGETS[asset]
    if policy['targets'][0] != target or policy['quality_options'] != QUALITY_OPTIONS:
        raise ValueError('Frozen target or sampling policy changed')
    limits = {**QUALITY_LIMITS, 'quality': QUALITY_OPTIONS, 'max_evaluations': budget}
    record = {'archive_members_sha256': hashes, 'target_triangles': target,
              'stage_boundary': 'LOD local correspondence and cluster displacement restart at repaired mesh; final acceptance uses original',
              'quality_limits': limits}
    with Client(binary, reference=True, timeout=300) as client:
        client.inspect()
        equality, camera = load_view(client, importer, folder, 'source', source, source)
        record.update(source_roundtrip_exact=equality, camera=camera)
        source_quality = assess_mesh_quality(client, QUALITY_LIMITS, expected_revision=client.revision,
                                             reference=source, options=QUALITY_OPTIONS)
        write_json(folder / 'source-quality.json', source_quality)
        record['source_quality'] = source_quality
        record['source_triangles'] = source_quality['inspection']['report']['represented_triangles']
        revision = client.revision
        request = {'command': 'repair_mesh_quality', 'expected_revision': revision,
                   'options': {'minimum_triangles': target, 'max_error': policy['max_error'],
                               'lod': {**policy['lod_options'], **FIDELITY,
                                       'report_fidelity': True}, 'limits': limits}}
        write_json(folder / 'repair-request.json', request)
        result = client.call(request)
        write_json(folder / 'repair-result.json', result)
        if result['revision'] != revision or result['backend'] != 'cpu-asset-derivation':
            raise RuntimeError('Repair changed revision or executor')
        record['source_after_repair_exact'] = assert_polymesh_f32_exact(
            source, client.call({'command': 'get_mesh'})['mesh'])
        repaired = result['mesh']
        record['repair'] = result['report']
        write_json(folder / 'repaired.json', repaired)
        equality, _ = load_view(client, importer, folder, 'repaired', source, repaired)
        record['repaired_roundtrip_exact'] = equality
        for label in ('repaired',):
            audit = assess_attribute_preservation(client, source, expected_revision=client.revision)
            quality = assess_mesh_quality(client, QUALITY_LIMITS, expected_revision=client.revision,
                                          reference=source, options=QUALITY_OPTIONS)
            write_json(folder / f'{label}-attributes.json', audit)
            write_json(folder / f'{label}-quality.json', quality)
            record[label] = {'protected_attributes': audit['status'], 'original_quality_screen': quality['status']}
        if not result['report']['success']:
            record['lod'] = {'status': 'not_attempted_repair_failed'}
            record['accepted'] = False
            check_frozen_inputs(folder, hashes)
            return record
        revision = client.revision
        request = {'command': 'generate_lods', 'targets': [target],
                   'max_error': policy['max_error'],
                   'options': {**policy['lod_options'], **FIDELITY,
                               'report_fidelity': True, 'quality_limits': limits}}
        write_json(folder / 'lod-request.json', request)
        try:
            result = client.call(request)
        except KernelError as error:
            write_json(folder / 'lod-result.json', error.response)
            record['lod'] = {'status': 'rejected', 'response': error.response}
            record['accepted'] = False
            check_frozen_inputs(folder, hashes)
            return record
        write_json(folder / 'lod-result.json', result)
        if result['backend'] != 'cpu-asset-derivation' or client.inspect()['revision'] != revision:
            raise RuntimeError('LOD changed revision or executor')
        record['repaired_after_lod_exact'] = assert_polymesh_f32_exact(
            repaired, client.call({'command': 'get_mesh'})['mesh'])
        level, = result['lods']
        candidate = level['mesh']
        write_json(folder / 'lod.json', candidate)
        equality, _ = load_view(client, importer, folder, 'lod', source, candidate)
        audit = assess_attribute_preservation(client, source, expected_revision=client.revision)
        quality = assess_mesh_quality(client, QUALITY_LIMITS, expected_revision=client.revision,
                                      reference=source, options=QUALITY_OPTIONS)
        write_json(folder / 'lod-attributes.json', audit)
        write_json(folder / 'lod-quality.json', quality)
        actual = level['actual_triangles']
        if actual != quality['inspection']['report']['represented_triangles']:
            raise RuntimeError('LOD count differs from independent Rust inspection')
        record['lod'] = {'status': 'produced', 'actual_triangles': actual,
                         'target_reached': level['target_reached'], 'termination': level['termination'],
                         'native_roundtrip_exact': equality, 'protected_attributes': audit['status'],
                         'original_quality_screen': quality['status']}
        record['accepted'] = (actual == target and level['target_reached']
                              and audit['status'] == 'pass' and quality['status'] == 'pass')
    check_frozen_inputs(folder, hashes)
    return record


def check_frozen_inputs(folder, hashes):
    for member, expected in hashes.items():
        if digest(folder / Path(member).name) != expected:
            raise RuntimeError(f'Frozen input changed: {member}')


def review_index(out, assets):
    sections = []
    for asset, record in assets.items():
        panels = []
        for label in ('source', 'repaired', 'lod'):
            view = out / asset / f'{label}.html'
            if view.exists():
                panels.append(f'<article><h3>{label.title()}</h3>'
                              f'<iframe title="{asset} {label}" src="{asset}/{label}.html"></iframe></article>')
        sections.append(f'<section><h2>{asset}</h2><div class="panels">{"".join(panels)}</div></section>')
    page = """<!doctype html><html lang="en"><meta charset="utf-8"><title>Quality repair review</title>
<style>body{font:14px system-ui;background:#14181e;color:#dce2e8;margin:20px}
.panels{display:grid;grid-template-columns:repeat(auto-fit,minmax(300px,1fr));gap:12px}
iframe{width:100%;height:620px;border:1px solid #465566}a{color:#b6d8ff}</style>
<h1>Quality repair review</h1><p>Same original-source camera for all stages.
Final numerical acceptance compares against the original. Visual review remains pending.</p>
<p><a href="summary.json">Machine summary</a></p>
<nav><button data-mode="clay">Clay</button><button data-mode="normals">Normals</button><button data-mode="uv">UV checker</button></nav>
SECTIONS<script>
window.reviewMode = 'clay';
window.setReviewMode = mode => {
 window.reviewMode = mode;
 for (const f of document.querySelectorAll('iframe')) f.contentWindow.setAttributeReviewMode?.(mode);
};
for (const b of document.querySelectorAll('[data-mode]')) b.onclick = () => window.setReviewMode(b.dataset.mode);
for (const f of document.querySelectorAll('iframe')) f.onload = () => f.contentWindow.setAttributeReviewMode(window.reviewMode);
</script></html>""".replace('SECTIONS', '\n'.join(sections))
    (out / 'index.html').write_text(page)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/mesh-cli')
    parser.add_argument('--importer', type=Path, default=ROOT / 'target/release/examples/attribute_review_import')
    parser.add_argument('--out', type=Path)
    parser.add_argument('--asset', choices=ASSETS)
    parser.add_argument('--max-evaluations', type=int, default=128)
    args = parser.parse_args()
    if not 1 <= args.max_evaluations <= 4096:
        parser.error('--max-evaluations must be 1..4096')
    binary, importer = args.binary.resolve(strict=True), args.importer.resolve(strict=True)
    local = ROOT / 'artifacts/local'
    local.mkdir(exist_ok=True)
    if args.out:
        out = args.out.resolve()
        if not out.is_relative_to(local.resolve()):
            parser.error('--out must be a fresh directory under artifacts/local')
        out.mkdir(parents=True, exist_ok=False)
    else:
        out = Path(tempfile.mkdtemp(prefix='quality-repair-', dir=local))
    print(out, flush=True)
    summary = {'archive': str(ARCHIVE.relative_to(ROOT)), 'archive_sha256': digest(ARCHIVE),
               'binary_sha256': digest(binary), 'importer_sha256': digest(importer),
               'executor': 'mesh-cli --reference; cpu-asset-derivation; no GPU checks',
               'fidelity_options': FIDELITY, 'visual_review': 'pending', 'assets': {}}
    with tarfile.open(ARCHIVE) as retained:
        for asset in (args.asset,) if args.asset else ASSETS:
            print(f'{asset}: repair then guarded LOD', flush=True)
            summary['assets'][asset] = review_asset(retained, asset, out / asset, binary, importer,
                                                    args.max_evaluations)
            write_json(out / 'summary.json', summary)
            review_index(out, summary['assets'])
    summary['accepted'] = all(record['accepted'] for record in summary['assets'].values())
    write_json(out / 'summary.json', summary)


if __name__ == '__main__':
    main()
