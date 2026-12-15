"""Export the frozen quality panel with an explicitly supplied embedded PNG.

Rust owns PNG validation, geometry checks, fidelity and publication. This driver
retains reports in a fresh local directory; it makes no visual/performance claim.
"""
import argparse
import json
from pathlib import Path
import tempfile

from review_attribute_quality import ROOT, digest, write_json, assert_polymesh_f32_exact
from review_flip_quality_pipeline import OPTIONS
from review_triangle_quality_repair import skewed_panel, POLICY, QUALITY
from review_quality_lod_export import roundtrip
from mesh import export_quality_lod, assess_mesh_quality, assess_attribute_preservation
from mesh_kernel import Client


def review(out, binary, importer):
    source = skewed_panel()
    retained_source = ROOT / 'artifacts/triangle-quality-repair/source.json'
    texture = ROOT / 'artifacts/modular-game-assets/verified/panel.png'
    assert_polymesh_f32_exact(json.loads(retained_source.read_text()), source)
    options = {'pipeline': {**OPTIONS, 'triangle_repair': {}}, 'export': {
        'materials': {'0': {'base_color': [1, 1, 1, 1], 'metallic': 0.25,
                            'roughness': 0.5, 'double_sided': True,
                            'base_color_texture': {'uri': 'panel.png', 'tex_coord': 0}}}}}
    texture_files = {'panel.png': str(texture)}
    path = out / 'textured-panel.glb'
    record = {'executor': 'mesh-cli --reference; cpu-asset-derivation',
              'binary_sha256': digest(binary), 'importer_sha256': digest(importer),
              'source_sha256': digest(retained_source), 'texture_file': str(texture.relative_to(ROOT)),
              'texture_sha256': digest(texture), 'texture_bytes': texture.stat().st_size,
              'performance': 'not measured', 'visual': 'not reviewed'}
    with Client(binary, reference=True, timeout=300) as client:
        client.inspect()
        record['source_roundtrip_exact'] = roundtrip(client, importer, out, 'source', source)
        before = client.inspect()
        revision = client.revision
        plain_path = out / 'untextured-panel.glb'
        plain = export_quality_lod(client, str(plain_path),
                                   {'pipeline': options['pipeline'], 'export': {}},
                                   expected_revision=revision)
        write_json(out / 'untextured-export-result.json', plain)
        if (not plain['exported'] or plain_path.read_bytes()
                != (ROOT / 'artifacts/flip-quality-pipeline/accepted.glb').read_bytes()):
            raise RuntimeError('Default export changed the previously accepted GLB bytes')
        record['untextured_glb_byte_identical'] = True
        request = {'command': 'export_quality_lod', 'path': str(path),
                   'expected_revision': revision, 'options': options, 'texture_files': texture_files}
        write_json(out / 'export-request.json', request)
        response = export_quality_lod(client, str(path), options,
                                      expected_revision=revision, texture_files=texture_files)
        write_json(out / 'export-result.json', response)
        fidelity = response['result']['export_fidelity']
        if (not response['exported'] or fidelity['passed'] is not True
                or fidelity['checked_images'] != 1 or fidelity['checked_triangles'] != 2
                or fidelity['checked_corners'] != 6 or fidelity['witnesses']
                or any(fidelity['mismatches'].values())):
            raise RuntimeError('Textured panel export did not pass every fidelity check')
        check = client.call({'command': 'verify_export', 'request': {
            'checker': 'glb', 'path': str(path), 'options': {}}})
        write_json(out / 'saved-glb-check.json', check)
        if check['report'] != response['result']['export_check']:
            raise RuntimeError('Saved GLB report differs from the publication check')
        after = client.inspect()
        if any(before[k] != after[k] for k in ('document_id', 'revision')):
            raise RuntimeError('Export changed source identity or revision')
        record['source_unchanged_exact'] = assert_polymesh_f32_exact(
            source, client.call({'command': 'get_mesh'})['mesh'])
        pipeline = response['result']['pipeline']
        retained = json.loads((ROOT / 'artifacts/flip-quality-pipeline/comparison.json').read_text())
        if pipeline != retained['enabled_export']['result']['pipeline']:
            raise RuntimeError('Texturing changed the frozen geometry pipeline result')
        candidate = pipeline['reduction']['mesh']
        record['candidate_roundtrip_exact'] = roundtrip(client, importer, out, 'candidate', candidate)
        quality = assess_mesh_quality(client, POLICY, expected_revision=client.revision,
                                      reference=source, options=QUALITY)
        attributes = assess_attribute_preservation(client, source, expected_revision=client.revision)
        for name, report, key in [('candidate-quality', quality, 'original_quality'),
                                  ('candidate-attributes', attributes, 'protected_attributes')]:
            write_json(out / f'{name}.json', report)
            if report['status'] != 'pass' or report['inspection']['report'] != pipeline[key]:
                raise RuntimeError(f'Independent {name} report differs or fails')
        record.update(exported=True, geometry_pipeline_unchanged=True,
                      independent_reports_exact=True, saved_glb_check_exact=True,
                      export_fidelity=fidelity, glb_sha256=digest(path),
                      bytes_written=path.stat().st_size)
    write_json(out / 'summary.json', record)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/mesh-cli')
    parser.add_argument('--importer', type=Path, default=ROOT / 'target/release/examples/attribute_review_import')
    args = parser.parse_args()
    local = ROOT / 'artifacts/local'
    local.mkdir(exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix='textured-quality-export-', dir=local))
    print(out, flush=True)
    review(out, args.binary.resolve(strict=True), args.importer.resolve(strict=True))


if __name__ == '__main__':
    main()
