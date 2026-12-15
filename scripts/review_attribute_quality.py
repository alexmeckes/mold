"""Bounded two-asset review of archived meshes, without reduction or timing runs.

Requires a built mesh-cli and attribute_review_import example. Writes only a new
artifacts/local directory. Exact fields, sampled fidelity and visual review remain
three separate outcomes; opening a viewer does not certify visual acceptance.
"""
import argparse
import copy
import hashlib
import json
import math
from pathlib import Path
import subprocess
import struct
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
from mesh import assess_attribute_preservation, require_attribute_preservation, assess_mesh_quality
from mesh_kernel import Client

ASSETS = ('curved_pod', 'hard_surface_housing')
# New explicit review limits, separate from the archived displacement policy.
# These are a bounded review screen, not retroactive acceptance of the archive.
QUALITY_LIMITS = {'minimum_triangle_shape': .2, 'minimum_triangle_angle_degrees': 7,
                  'maximum_triangle_edge_ratio': 8, 'maximum_sampled_distance': .05,
                  'maximum_sampled_normal_deviation_degrees': 45}
QUALITY_OPTIONS = {'max_samples_per_direction': 4096, 'max_triangle_tests': 2000000,
                   'hotspot_limit': 16}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2, allow_nan=False) + '\n')


def polymesh_f32_signature(mesh):
    """Compare represented f32 fields by IEEE bits; all other JSON stays exact.

    Only PolyMesh's declared f32 domains are converted. In particular, entity
    IDs, topology, metadata and any unknown fields never receive float coercion.
    Game Attributes currently contains UV1 and colors only (no skin weights).
    """
    value = copy.deepcopy(mesh)
    counts = {'f32_scalars': 0}

    def scalar(item):
        if type(item) not in (int, float) or not math.isfinite(item):
            raise ValueError('represented f32 field must be a finite number')
        bits = struct.pack('>f', item)
        if not math.isfinite(struct.unpack('>f', bits)[0]):
            raise ValueError('represented f32 field overflow')
        counts['f32_scalars'] += 1
        return ('f32_bits', bits.hex())

    def vector(row, width):
        if type(row) is not list or len(row) != width:
            raise ValueError('invalid represented f32 vector shape')
        return [scalar(item) for item in row]

    def corner_rows(rows, width, corners):
        if type(rows) is not list or len(rows) != corners:
            raise ValueError('invalid represented f32 corner count')
        return [vector(row, width) for row in rows]

    for key in ('vertices', 'faces', 'edges'):
        if type(value.get(key)) is not dict:
            raise ValueError('invalid PolyMesh ID map')
    for key, row in value['vertices'].items():
        value['vertices'][key] = vector(row, 3)
    for face in value['faces'].values():
        if type(face) is not dict or type(face.get('vertices')) is not list:
            raise ValueError('invalid PolyMesh face')
        face['corner_uvs'] = corner_rows(face['corner_uvs'], 2, len(face['vertices']))
    for edge in value['edges'].values():
        if type(edge) is not dict:
            raise ValueError('invalid PolyMesh edge')
        edge['crease'] = scalar(edge['crease'])
    attributes = value.get('game_attributes', {})
    if type(attributes) is not dict or attributes.keys() - {'uv1', 'colors'}:
        raise ValueError('unsupported PolyMesh game attribute schema')
    for channel, width in (('uv1', 2), ('colors', 4)):
        rows_by_face = attributes.get(channel, {})
        if type(rows_by_face) is not dict:
            raise ValueError('invalid PolyMesh attribute map')
        for key, rows in rows_by_face.items():
            if key not in value['faces']:
                raise ValueError('attribute references missing face')
            rows_by_face[key] = corner_rows(rows, width, len(value['faces'][key]['vertices']))
    return value, counts


def assert_polymesh_f32_exact(archived, reopened):
    source, counts = polymesh_f32_signature(archived)
    loaded, loaded_counts = polymesh_f32_signature(reopened)

    def exact(a, b, path=''):
        if type(a) is not type(b):
            raise AssertionError(f'PolyMesh field type changed at {path}')
        if isinstance(a, dict):
            if a.keys() != b.keys():
                raise AssertionError(f'PolyMesh fields changed at {path}')
            for key in a:
                exact(a[key], b[key], f'{path}/{key}')
        elif isinstance(a, (list, tuple)):
            if len(a) != len(b):
                raise AssertionError(f'PolyMesh cardinality changed at {path}')
            for i, (left, right) in enumerate(zip(a, b)):
                exact(left, right, f'{path}/{i}')
        elif a != b:
            raise AssertionError(f'PolyMesh value changed at {path}: {a!r} != {b!r}')

    exact(source, loaded)
    assert counts == loaded_counts
    return {'comparison': 'declared_f32_fields_bit_exact; all_other_fields_type_and_value_exact',
            **counts, 'vertices': len(source['vertices']), 'faces': len(source['faces']),
            'edges': len(source['edges']), 'passed': True}


def fixed_view(path, source):
    """Append a review adapter; leave the existing renderer byte-for-byte intact.

    The renderer normalizes each snapshot to its own bounds. Transform the fixed
    SOURCE world-space camera into that coordinate system, disabling auto-fit.
    """
    points = list(source['vertices'].values())
    lo = [min(p[k] for p in points) for k in range(3)]
    hi = [max(p[k] for p in points) for k in range(3)]
    preset = {'world_center': [(a+b)/2 for a, b in zip(lo, hi)],
              'world_distance': math.dist(lo, hi) * .5 * 3.4,
              'yaw': -.9, 'pitch': .55, 'vertical_fov_degrees': 45,
              'lighting': 'unchanged viewer camera-relative studio',
              'material': 'unchanged viewer clay / authored normals / UV0 checker'}
    adapter = r'''
<script>
// Review adapter only: shared source camera in each renderer's normalized frame.
window.attributeReviewPreset = PRESET;
window.setAttributeReviewMode = function(mode) {
    if (!['clay','normals','uv'].includes(mode)) throw Error('Invalid review mode');
    const p = window.attributeReviewPreset;
    center = p.world_center.map((v,k) => (v-origin[k])/worldRadius);
    distance = p.world_distance/worldRadius;
    yaw = p.yaw; pitch = p.pitch; fitted = false; selected = null;
    document.getElementById('wire').checked = false;
    const control = document.getElementById('surface-mode');
    control.value = mode; control.dispatchEvent(new Event('change'));
    window.attributeReviewState = {mode, preset:p, normalizedCenter:center.slice(),
        normalizedDistance:distance, worldOrigin:origin.slice(), worldRadius};
};
window.setAttributeReviewMode('clay');
</script>
'''.replace('PRESET', json.dumps(preset))
    path.write_text(path.read_text() + adapter)
    return preset


def review_index(out):
    sections = []
    for asset in ASSETS:
        sections.append(f'''<section><h2>{asset}</h2><div class="pair">
        <article><h3>Source</h3><iframe title="{asset} source" src="{asset}/source.html"></iframe></article>
        <article><h3>Reduced candidate (recorded 75% target)</h3><iframe title="{asset} candidate" src="{asset}/candidate.html"></iframe></article>
        </div></section>''')
    page = '''<!doctype html><html lang="en"><meta charset="utf-8"><title>Bounded attribute and visual review</title>
<style>body{font:14px system-ui;background:#14181e;color:#dce2e8;margin:20px}button{padding:10px;margin-right:8px}.pair{display:grid;grid-template-columns:1fr 1fr;gap:12px}iframe{width:100%;height:650px;border:1px solid #465566}h3{font-size:14px}a{color:#b6d8ff}</style>
<h1>Two-asset quality review</h1><p>Exact protected fields, sampled shape/fidelity and visual appearance are independent outcomes.
Visual review starts pending. UV checker displays UV0; audit covers authored UV1 and colors too.
Fixed source camera, same viewport dimensions, unchanged studio lighting; topology overlay off.</p>
<p><a href="summary.json">Complete machine summary</a> · <a href="visual-review.json">Independent visual review record</a></p>
<nav><button data-mode="clay">Clay</button><button data-mode="normals">Normals</button><button data-mode="uv">UV checker</button></nav>
SECTIONS<script>
window.reviewMode = 'clay';
window.setReviewMode = mode => { window.reviewMode=mode; for(const f of document.querySelectorAll('iframe')) f.contentWindow.setAttributeReviewMode(mode); };
for(const b of document.querySelectorAll('[data-mode]')) b.onclick=()=>window.setReviewMode(b.dataset.mode);
for(const f of document.querySelectorAll('iframe')) f.onload=()=>f.contentWindow.setAttributeReviewMode(window.reviewMode);
</script></html>'''.replace('SECTIONS', '\n'.join(sections))
    (out / 'index.html').write_text(page)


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
            parser.error('--out must be a new directory under artifacts/local')
        out.mkdir(parents=True, exist_ok=False)
    else:
        out = Path(tempfile.mkdtemp(prefix='attribute-quality-', dir=local))
    print(out, flush=True)
    archive = ROOT / 'benchmarks/mesh-deep-lod-assets-2026-10-31-evidence.tar.gz'
    summary = {'scope': 'two archived source/reduced pairs; no reducer or speed benchmark',
               'executor': 'mesh-cli --reference; cpu_diagnostic read-only audits',
               'archive': str(archive.relative_to(ROOT)), 'archive_sha256': digest(archive),
               'binary_sha256': digest(binary), 'importer_sha256': digest(importer),
               'review_limits': QUALITY_LIMITS, 'review_limit_origin': 'new explicitly declared bounded screen; not original archived acceptance limits',
               'assets': {}, 'visual_review': 'pending', 'gpu_checks': 'not run'}
    with tarfile.open(archive) as retained:
        for asset in ASSETS:
            folder = out / asset
            folder.mkdir()
            members = {}
            for label, member in [('source', 'source.json'), ('archived-lod', 'lod-75.json'),
                                  ('archived-quality', 'lod-75-quality.json'), ('archived-policy', 'policy.json')]:
                name = f'measured/{asset}/{member}'
                data = retained.extractfile(name).read()
                (folder / f'{label}.json').write_bytes(data)
                members[name] = hashlib.sha256(data).hexdigest()
            source = json.loads((folder / 'source.json').read_text())
            # Retained LOD files are result envelopes; only their typed `mesh`
            # field is a PolyMesh. Keep the complete original envelope too.
            candidate = json.loads((folder / 'archived-lod.json').read_text())['mesh']
            write_json(folder / 'candidate.json', candidate)
            hashes_before = {name: digest(folder / f'{name}.json') for name in ('source', 'candidate')}
            record = {'archive_members_sha256': members}
            for label in ('source', 'candidate'):
                subprocess.run([str(importer), str(folder/f'{label}.json'), str(folder/f'{label}.mesh.json')], check=True)
                with Client(binary, reference=True) as client:
                    client.inspect()
                    client.call({'command': 'load', 'expected_revision': client.revision,
                                 'path': str(folder/f'{label}.mesh.json')})
                    revision = client.revision
                    loaded = client.call({'command': 'get_mesh'})['mesh']
                    archived = source if label == 'source' else candidate
                    write_json(folder/f'{label}-reopened.json', loaded)
                    # Native responses may spell f32 JSON decimals as exact f64
                    # expansions. Compare only declared f32 fields by their bits.
                    equality = assert_polymesh_f32_exact(archived, loaded)
                    equality['input_json_sha256'] = hashes_before[label]
                    record.setdefault('native_roundtrip_exact', {})[label] = equality
                    client.call({'command': 'view', 'path': str(folder/f'{label}.html')})
                    preset = fixed_view(folder/f'{label}.html', source)
                    if label == 'candidate':
                        audit = assess_attribute_preservation(client, source, expected_revision=revision)
                        write_json(folder/'attribute-assessment.json', audit)
                        require_attribute_preservation(client, source, expected_revision=revision)
                        quality = assess_mesh_quality(client, QUALITY_LIMITS, expected_revision=revision,
                                                      reference=source, options=QUALITY_OPTIONS)
                        write_json(folder/'quality-assessment.json', quality)
                        record.update(exact_protected_audit=audit['status'], sampled_quality=quality['status'],
                                      represented_triangles=quality['inspection']['report']['represented_triangles'])
                        # Deliberately change a protected seam vertex's UV0, while
                        # leaving represented geometry and all original inputs intact.
                        damaged = copy.deepcopy(source)
                        seam = next(e for e in damaged['edges'].values() if e['seam'])
                        vertex = seam['vertices'][0]
                        face = next(f for f in damaged['faces'].values() if vertex in f['vertices'])
                        corner = face['vertices'].index(vertex)
                        before = face['corner_uvs'][corner][0]
                        face['corner_uvs'][corner][0] += .125
                        write_json(folder/'intentional-uv-damage.json', damaged)
                        damage = assess_attribute_preservation(client, source, expected_revision=revision, candidate=damaged)
                        write_json(folder/'intentional-damage-assessment.json', damage)
                        try:
                            require_attribute_preservation(client, source, expected_revision=revision, candidate=damaged)
                        except ValueError as error:
                            if not hasattr(error, 'assessment') or error.assessment['status'] != 'fail':
                                raise
                            record['intentional_damage_guard'] = 'rejected_valid_uv_edit'
                            record['intentional_damage'] = {'vertex': vertex, 'uv0_component_before': before,
                                'uv0_component_after': face['corner_uvs'][corner][0]}
                        else:
                            raise AssertionError('intentional protected UV damage was accepted')
                        assert client.revision == revision
            record['camera'] = preset
            record['inputs_unchanged'] = all(digest(folder/f'{n}.json') == h for n,h in hashes_before.items())
            assert record['inputs_unchanged']
            summary['assets'][asset] = record
    write_json(out/'summary.json', summary)
    write_json(out/'visual-review.json', {'status': 'pending', 'scope': 'Independent browser observation; never inferred from numeric guards',
        'assets': {asset: {mode: {'status': 'pending', 'observations': ''} for mode in ('clay','normals','uv')} for asset in ASSETS}})
    review_index(out)
    print(json.dumps(summary, indent=2))


if __name__ == '__main__':
    main()
