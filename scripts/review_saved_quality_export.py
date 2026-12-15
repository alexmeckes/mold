"""Verify a retained textured GLB and deliberately corrupted local copies.

Python only orchestrates and constructs negative fixtures. Rust owns all geometry,
quality and image-fidelity decisions. Retained source files are never overwritten.
"""
import argparse
import copy
import json
from pathlib import Path
import struct
import tempfile

from review_attribute_quality import ROOT, digest, write_json, assert_polymesh_f32_exact
from review_quality_lod_export import roundtrip
from mesh import verify_quality_lod_export
from mesh_kernel import Client


def corrupted_copy(original, channel):
    """Mutate only a requested channel; this is negative-fixture construction."""
    size = struct.unpack_from('<I', original, 12)[0]
    document = json.loads(original[20:20 + size])
    binary = bytearray(original[28 + size:])
    if channel == 'texcoord_0':
        index = document['meshes'][0]['primitives'][0]['attributes']['TEXCOORD_0']
        accessor = document['accessors'][index]
        view = document['bufferViews'][accessor['bufferView']]
        binary[view.get('byteOffset', 0) + accessor.get('byteOffset', 0)] ^= 1
    elif channel == 'texture_contents':
        view = document['bufferViews'][document['images'][0]['bufferView']]
        binary[view.get('byteOffset', 0) + 20] ^= 1
    elif channel == 'material_properties':
        document['materials'][0]['pbrMetallicRoughness']['roughnessFactor'] = 0.25
    else:
        raise ValueError(channel)
    text = json.dumps(document, separators=(',', ':')).encode()
    text += b' ' * (-len(text) % 4)
    return (b'glTF' + struct.pack('<II', 2, 28 + len(text) + len(binary))
            + struct.pack('<II', len(text), 0x4E4F534A) + text
            + struct.pack('<II', len(binary), 0x004E4942) + binary)


def review(out, binary, importer):
    retained = ROOT / 'artifacts/embedded-png-export/comparison.json'
    earlier = json.loads(retained.read_text())
    glb = ROOT / earlier['retained_glb']['file']
    source_file = ROOT / 'artifacts/triangle-quality-repair/source.json'
    texture = ROOT / earlier['workflow']['texture_file']
    source = json.loads(source_file.read_text())
    options = earlier['export_request']['options']
    texture_files = {'panel.png': str(texture)}
    initial_hashes = {str(p.relative_to(ROOT)): digest(p) for p in (retained, glb, source_file, texture)}
    assert digest(glb) == earlier['retained_glb']['sha256']
    assert digest(source_file) == earlier['workflow']['source_sha256']
    assert digest(texture) == earlier['workflow']['texture_sha256']
    record = {'executor': 'mesh-cli --reference; cpu-asset-derivation',
              'binary_sha256': digest(binary), 'importer_sha256': digest(importer),
              'retained_inputs_sha256': initial_hashes,
              'visual': 'not reviewed', 'performance': 'not measured'}
    with Client(binary, reference=True, timeout=300) as client:
        client.inspect()
        record['source_roundtrip_exact'] = roundtrip(client, importer, out, 'source', source)
        before = client.inspect()
        history = client.call({'command': 'history'})
        revision = client.revision
        responses = {}
        original = glb.read_bytes()
        paths = {'valid': glb}
        for channel in ('texcoord_0', 'material_properties', 'texture_contents'):
            paths[channel] = out / f'corrupt-{channel}.glb'
            paths[channel].write_bytes(corrupted_copy(original, channel))
        for label, path in paths.items():
            before_hash = digest(path)
            request = {'command': 'verify_quality_lod_export', 'path': str(path),
                       'options': options, 'expected_revision': revision,
                       'texture_files': texture_files}
            write_json(out / f'{label}-request.json', request)
            generic = client.call({'command': 'verify_export', 'request': {
                'checker': 'glb', 'path': str(path), 'options': {}}})
            if generic['report']['ok'] is not True:
                raise RuntimeError(f'{label}: fixture did not pass the generic geometry check')
            response = verify_quality_lod_export(client, str(path), options,
                                                expected_revision=revision, texture_files=texture_files)
            write_json(out / f'{label}-result.json', response)
            if response['verified'] is not (label == 'valid'):
                raise RuntimeError(f'{label}: wrong saved-file verification outcome')
            result = response['result']
            if label == 'valid':
                previous = earlier['export_response_without_pipeline']['result']
                if (result['export_check'] != previous['export_check']
                        or result['export_fidelity'] != previous['export_fidelity']):
                    raise RuntimeError('Saved-file checks differ from prior pre-write checks')
            elif (result['export_fidelity']['mismatches'][label] < 1
                  or 'attribute_fidelity' not in result['export_failures']):
                raise RuntimeError(f'{label}: missing channel-specific rejection')
            if digest(path) != before_hash:
                raise RuntimeError('Read-only verifier changed its input')
            responses[label] = {'response': response, 'generic_geometry_ok': True,
                                'file_sha256': before_hash, 'file_unchanged': True}
        pipeline_path = ROOT / earlier['pipeline_evidence']['file']
        assert digest(pipeline_path) == earlier['pipeline_evidence']['file_sha256']
        expected_pipeline = json.loads(pipeline_path.read_text())['enabled_export']['result']['pipeline']
        for report in responses.values():
            if report['response']['result'].pop('pipeline') != expected_pipeline:
                raise RuntimeError('Derived pipeline changed from retained evidence')
        record['verification_without_pipeline'] = responses
        record['pipeline_evidence'] = copy.deepcopy(earlier['pipeline_evidence'])
        record['pipeline_evidence']['exact_equality_with_all_verifications'] = True
        after = client.inspect()
        if any(before[k] != after[k] for k in ('document_id', 'revision')):
            raise RuntimeError('Verifier changed source identity/revision')
        if client.call({'command': 'history'}) != history:
            raise RuntimeError('Verifier changed history')
        record['source_unchanged_exact'] = assert_polymesh_f32_exact(
            source, client.call({'command': 'get_mesh'})['mesh'])
    if initial_hashes != {str(p.relative_to(ROOT)): digest(p) for p in (retained, glb, source_file, texture)}:
        raise RuntimeError('Retained inputs changed')
    record.update(valid_verified=True, corrupted_files_rejected=3,
                  prewrite_reports_exact=True, retained_inputs_unchanged=True)
    write_json(out / 'summary.json', record)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/mesh-cli')
    parser.add_argument('--importer', type=Path, default=ROOT / 'target/release/examples/attribute_review_import')
    args = parser.parse_args()
    local = ROOT / 'artifacts/local'
    local.mkdir(exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix='saved-glb-fidelity-', dir=local))
    print(out, flush=True)
    review(out, args.binary.resolve(strict=True), args.importer.resolve(strict=True))


if __name__ == '__main__':
    main()
