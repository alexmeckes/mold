"""Review Rust's single-call repair/LOD pipeline against frozen archived sources.

CPU reference only; no timing or performance claims. Writes fresh local evidence.
Python orchestrates native roundtrips and compares independent Rust reports.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tarfile
import tempfile

from review_quality_repair import FIDELITY, check_frozen_inputs
from review_lod_fidelity import ARCHIVE, TARGETS
from review_attribute_quality import (
    ASSETS, ROOT, QUALITY_LIMITS, QUALITY_OPTIONS, assert_polymesh_f32_exact,
    digest, write_json,
)
from mesh import derive_quality_lod, assess_mesh_quality, assess_attribute_preservation
from mesh_kernel import Client


def roundtrip(client, importer, folder, label, mesh):
    path, checkpoint = folder / f'{label}.json', folder / f'{label}.mesh.json'
    if not path.exists():
        write_json(path, mesh)
    subprocess.run([importer, path, checkpoint], check=True)
    client.call({'command': 'load', 'expected_revision': client.revision, 'path': str(checkpoint)})
    return assert_polymesh_f32_exact(mesh, client.call({'command': 'get_mesh'})['mesh'])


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
    options = {'target_triangles': target, 'max_error': policy['max_error'],
               'lod': {**policy['lod_options'], **FIDELITY, 'report_fidelity': True},
               'limits': {**QUALITY_LIMITS, 'quality': QUALITY_OPTIONS, 'max_evaluations': budget}}
    record = {'archive_members_sha256': hashes, 'target_triangles': target,
              'options': options, 'comparison_domain': 'immutable original archived source'}
    with Client(binary, reference=True, timeout=300) as client:
        client.inspect()
        record['source_roundtrip_exact'] = roundtrip(client, importer, folder, 'source', source)
        before = client.inspect()
        revision = client.revision
        write_json(folder / 'pipeline-request.json', {'command': 'derive_quality_lod',
                   'expected_revision': revision, 'options': options})
        response = derive_quality_lod(client, options, expected_revision=revision)
        write_json(folder / 'pipeline-result.json', response)
        after = client.inspect()
        if (before['revision'] != after['revision'] or response['document_id'] != before['document_id']
                or after['document_id'] != before['document_id']):
            raise RuntimeError('Pipeline changed source revision or identity')
        record['source_after_pipeline_exact'] = assert_polymesh_f32_exact(
            source, client.call({'command': 'get_mesh'})['mesh'])
        result = response['result']
        record.update(accepted=result['accepted'], status=result['status'])
        final = result.get('reduction') or result['repair']['lod']
        record['candidate_roundtrip_exact'] = roundtrip(client, importer, folder, 'candidate', final['mesh'])
        quality = assess_mesh_quality(client, QUALITY_LIMITS, expected_revision=client.revision,
                                      reference=source, options=QUALITY_OPTIONS)
        attributes = assess_attribute_preservation(client, source, expected_revision=client.revision)
        write_json(folder / 'candidate-quality.json', quality)
        write_json(folder / 'candidate-attributes.json', attributes)
        for name, report in (('original_quality', quality['inspection']['report']),
                             ('protected_attributes', attributes['inspection']['report'])):
            returned = result.get(name)
            if returned is not None and returned != report:
                raise RuntimeError(f'Pipeline {name} differs from independent Rust inspection')
            record[name + '_report_exact'] = returned == report if returned is not None else None
        record['independent_quality_status'] = quality['status']
        record['independent_protected_attributes_status'] = attributes['status']
        record['actual_triangles'] = quality['inspection']['report']['represented_triangles']
    check_frozen_inputs(folder, hashes)
    return record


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
        out = Path(tempfile.mkdtemp(prefix='quality-lod-pipeline-', dir=local))
    print(out, flush=True)
    summary = {'archive': str(ARCHIVE.relative_to(ROOT)), 'archive_sha256': digest(ARCHIVE),
               'binary_sha256': digest(binary), 'importer_sha256': digest(importer),
               'executor': 'mesh-cli --reference; cpu-asset-derivation; no GPU checks',
               'performance': 'not measured; no performance claims', 'assets': {}}
    with tarfile.open(ARCHIVE) as retained:
        for asset in (args.asset,) if args.asset else ASSETS:
            print(f'{asset}: single Rust quality LOD pipeline', flush=True)
            summary['assets'][asset] = review_asset(retained, asset, out / asset,
                                                    binary, importer, args.max_evaluations)
            write_json(out / 'summary.json', summary)
    summary['accepted'] = all(record['accepted'] for record in summary['assets'].values())
    write_json(out / 'summary.json', summary)


if __name__ == '__main__':
    main()
