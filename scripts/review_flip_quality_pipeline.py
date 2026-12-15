"""Compare opt-in flip-first LOD/export on the frozen skewed panel.

Rust owns policy and acceptance. CPU reference only; no performance claims.
Writes a fresh artifacts/local directory and never changes retained evidence.
"""
import argparse
import json
from pathlib import Path
import tempfile

from review_attribute_quality import ROOT, digest, write_json, assert_polymesh_f32_exact
from review_triangle_quality_repair import skewed_panel, POLICY, QUALITY
from review_quality_lod_export import roundtrip
from mesh import derive_quality_lod, export_quality_lod, assess_mesh_quality, assess_attribute_preservation
from mesh_kernel import Client

OPTIONS = {'target_triangles': 2, 'max_error': 0, 'lod': {'method': 'qem'},
           'limits': {**POLICY, 'quality': QUALITY, 'max_evaluations': 128}}


def review(out, binary, importer):
    source = skewed_panel()
    retained_source = ROOT / 'artifacts/triangle-quality-repair/source.json'
    assert_polymesh_f32_exact(json.loads(retained_source.read_text()), source)
    record = {'executor': 'mesh-cli --reference; cpu-asset-derivation; no GPU checks',
              'fixture': 'explicit_skewed_planar_two_triangle_chart',
              'binary_sha256': digest(binary), 'importer_sha256': digest(importer),
              'retained_source_sha256': digest(retained_source),
              'options': OPTIONS, 'triangle_repair': {},
              'quality_scope': 'sampled_not_certified', 'performance': 'not measured'}
    with Client(binary, reference=True, timeout=300) as client:
        client.inspect()
        record['source_roundtrip_exact'] = roundtrip(client, importer, out, 'source', source)
        before = client.inspect()
        revision = client.revision
        results = {}
        for label, options in (('disabled', OPTIONS),
                               ('enabled', {**OPTIONS, 'triangle_repair': {}})):
            write_json(out / f'{label}-request.json', {'command': 'derive_quality_lod',
                       'expected_revision': revision, 'options': options})
            response = derive_quality_lod(client, options, expected_revision=revision)
            write_json(out / f'{label}-result.json', response)
            results[label] = response['result']
        disabled, enabled = results['disabled'], results['enabled']
        if disabled['accepted'] or disabled['status'] != 'repair_failed':
            raise RuntimeError('Disabled pipeline did not fail quality at the frozen triangle floor')
        if not enabled['accepted'] or enabled.get('triangle_repair') is None:
            raise RuntimeError('Enabled pipeline was not accepted with a retained flip report')
        path = out / 'accepted.glb'
        export_options = {'pipeline': {**OPTIONS, 'triangle_repair': {}}, 'export': {}}
        write_json(out / 'export-request.json', {'command': 'export_quality_lod',
                   'expected_revision': revision, 'path': str(path), 'options': export_options})
        exported = export_quality_lod(client, str(path), export_options, expected_revision=revision)
        write_json(out / 'export-result.json', exported)
        if not exported['exported'] or not exported['result']['pipeline']['accepted']:
            raise RuntimeError('Enabled GLB export was not accepted')
        fidelity = exported['result']['export_fidelity']
        if (fidelity['passed'] is not True or fidelity['checked_triangles'] != 2
                or fidelity['checked_corners'] != 6 or fidelity['checked_images'] != 0
                or set(fidelity['mismatches']) != {
                    'position', 'normal', 'tangent', 'tangent_space', 'texcoord_0',
                    'texcoord_1', 'color_0', 'material', 'material_properties',
                    'texture_contents', 'structure'}
                or any(value != 0 for value in fidelity['mismatches'].values())
                or fidelity['witnesses']):
            raise RuntimeError('Owned GLB fidelity gate did not pass every frozen-panel comparison')
        if exported['result']['pipeline'] != enabled:
            raise RuntimeError('Export pipeline differs from the independently inspected derivation')
        check = client.call({'command': 'verify_export',
                             'request': {'checker': 'glb', 'path': str(path), 'options': {}}})
        write_json(out / 'saved-glb-check.json', check)
        if check['report'] != exported['result']['export_check']:
            raise RuntimeError('Independent saved GLB report differs')
        if any(check['report']['counts'][name] != 2
               for name in ('drawn_triangles', 'decoded_triangles')):
            raise RuntimeError('Saved GLB did not contain exactly two drawn and decoded triangles')
        if path.stat().st_size != exported['bytes_written']:
            raise RuntimeError('Saved GLB byte count differs')
        after = client.inspect()
        if any(before[k] != after[k] for k in ('document_id', 'revision')):
            raise RuntimeError('Derivation/export changed source identity or revision')
        record['source_unchanged_exact'] = assert_polymesh_f32_exact(
            source, client.call({'command': 'get_mesh'})['mesh'])
        final = enabled.get('reduction') or enabled['repair']['lod']
        if (final['mesh']['vertices'] != enabled['triangle_repair']['mesh']['vertices']
                or final['mesh']['vertices'] != source['vertices']):
            raise RuntimeError('Pipeline moved the original panel vertices')
        if enabled['triangle_repair']['flips'] != 1 or len(final['mesh']['vertices']) != 4:
            raise RuntimeError('Frozen panel did not retain its four vertices after one flip')
        record['candidate_roundtrip_exact'] = roundtrip(client, importer, out, 'candidate', final['mesh'])
        quality = assess_mesh_quality(client, POLICY, expected_revision=client.revision,
                                      reference=source, options=QUALITY)
        attributes = assess_attribute_preservation(client, source, expected_revision=client.revision)
        write_json(out / 'candidate-quality.json', quality)
        write_json(out / 'candidate-attributes.json', attributes)
        for name, response in (('original_quality', quality), ('protected_attributes', attributes)):
            if response['status'] != 'pass' or enabled[name] != response['inspection']['report']:
                raise RuntimeError(f'Independent original-source {name} inspection differs or fails')
        if quality['inspection']['report']['represented_triangles'] != 2:
            raise RuntimeError('Candidate did not preserve the exact two-triangle target')
        record.update(accepted=True, disabled_status=disabled['status'], enabled_status=enabled['status'],
                      actual_triangles=2, independent_reports_exact=True, saved_export_check_exact=True,
                      export_fidelity=fidelity,
                      glb_sha256=digest(path), bytes_written=path.stat().st_size)
    write_json(out / 'summary.json', record)
    return record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/mesh-cli')
    parser.add_argument('--importer', type=Path, default=ROOT / 'target/release/examples/attribute_review_import')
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
        out = Path(tempfile.mkdtemp(prefix='flip-quality-pipeline-', dir=local))
    print(out, flush=True)
    review(out, binary, importer)


if __name__ == '__main__':
    main()
