"""Review Rust's accepted GLB export workflow against frozen archived sources.

CPU reference only; no timing or performance claims. Writes fresh local evidence.
Python imports each source once and compares an independent Rust saved-file report.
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
from mesh import export_quality_lod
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
        path = folder / 'accepted.glb'
        export_options = {'pipeline': options, 'export': {}}
        write_json(folder / 'export-request.json', {'command': 'export_quality_lod',
                   'expected_revision': revision, 'path': str(path), 'options': export_options})
        response = export_quality_lod(client, str(path), export_options, expected_revision=revision)
        write_json(folder / 'export-result.json', response)
        after = client.inspect()
        if (before['revision'] != after['revision'] or response['document_id'] != before['document_id']
                or after['document_id'] != before['document_id']):
            raise RuntimeError('Export changed source revision or identity')
        record['source_after_export_exact'] = assert_polymesh_f32_exact(
            source, client.call({'command': 'get_mesh'})['mesh'])
        result = response['result']
        pipeline = result['pipeline']
        record.update(accepted=pipeline['accepted'], status=pipeline['status'],
                      ready=result['ready'], exported=response['exported'],
                      target_reached=pipeline['target_reached'])
        quality = pipeline.get('original_quality')
        record['actual_triangles'] = quality['represented_triangles'] if quality else None
        record['exact_target'] = record['actual_triangles'] == target
        if response['exported']:
            check = client.call({'command': 'verify_export',
                                 'request': {'checker': 'glb', 'path': str(path), 'options': {}}})
            write_json(folder / 'saved-glb-check.json', check)
            if check['report'] != result['export_check']:
                raise RuntimeError('Saved GLB check differs from returned Rust export check')
            if path.stat().st_size != response['bytes_written']:
                raise RuntimeError('Saved GLB length differs from returned byte count')
            record.update(glb_sha256=digest(path), bytes_written=path.stat().st_size,
                          saved_export_check_exact=True)
        elif path.exists():
            raise RuntimeError('Rejected export wrote a file')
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
        out = Path(tempfile.mkdtemp(prefix='quality-lod-export-', dir=local))
    print(out, flush=True)
    summary = {'archive': str(ARCHIVE.relative_to(ROOT)), 'archive_sha256': digest(ARCHIVE),
               'binary_sha256': digest(binary), 'importer_sha256': digest(importer),
               'executor': 'mesh-cli --reference; cpu-asset-derivation; no GPU checks',
               'performance': 'not measured; no performance claims', 'assets': {}}
    with tarfile.open(ARCHIVE) as retained:
        for asset in (args.asset,) if args.asset else ASSETS:
            print(f'{asset}: single Rust accepted GLB export', flush=True)
            summary['assets'][asset] = review_asset(retained, asset, out / asset,
                                                    binary, importer, args.max_evaluations)
            write_json(out / 'summary.json', summary)
    summary['accepted'] = all(record['accepted'] and record['exported'] and record['exact_target']
                              for record in summary['assets'].values())
    write_json(out / 'summary.json', summary)


if __name__ == '__main__':
    main()
