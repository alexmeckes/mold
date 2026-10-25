import gzip
import hashlib
import json
from collections import Counter
from pathlib import Path

ROOT = Path.cwd()
RUN = ROOT / 'artifacts/local/full-profile-final-workflow-2'
OUT = Path(__file__).parent

def read(path):
    with (gzip.open(path, 'rt') if path.suffix == '.gz' else path.open()) as stream:
        return json.load(stream)

names = ['cage', 'changed_cage', 'quality_baseline', 'quality_changed',
         'shell_baseline', 'shell_changed', 'smooth_baseline', 'smooth_changed']
report = {'status': 'passed', 'executor': 'root independent file readback', 'pairs': {}}
for name in names:
    paths = [RUN / mode / (name + '.mesh.json') for mode in ('reference', 'gpu')]
    meshes = [read(path) for path in paths]
    assert meshes[0] == meshes[1], (name, 'literal indexed mesh mismatch')
    glbs = [(RUN / mode / (name + '.glb')).read_bytes() for mode in ('reference', 'gpu')]
    assert glbs[0] == glbs[1], (name, 'GLB byte mismatch')
    report['pairs'][name] = {
        'literal_complete_mesh_equal_including_ids_next_id_fields': True,
        'glb_bytes_equal': True,
        'mesh_sha256': [hashlib.sha256(path.read_bytes()).hexdigest() for path in paths],
        'glb_sha256': hashlib.sha256(glbs[0]).hexdigest(),
        'counts': {key: len(meshes[0][key]) for key in ('vertices', 'edges', 'faces')},
    }

report['native_and_poles'] = {}
for mode in ('reference', 'gpu'):
    for label, mesh_name in [('baseline', 'cage'), ('edited', 'changed_cage')]:
        path = RUN / mode / (label + '.native.json')
        native = read(path)
        content = native['payload']['content']
        mesh = read(RUN / mode / (mesh_name + '.mesh.json'))
        assert content['mesh'] == mesh
        assert path.stat().st_size <= 64 * 1024 * 1024
        assert len(set(map(tuple, mesh['vertices'].values()))) == len(mesh['vertices'])
        centers = content['outputs']['full_profile_junction.vertices.junction_center']['entities']
        assert len(centers) == 1 and centers[0]['kind'] == 'vertex'
        center = centers[0]['id']
        degree = sum(center in edge['vertices'] for edge in mesh['edges'].values())
        assert degree == 5
        report['native_and_poles'][mode + '/' + label] = {
            'bytes': path.stat().st_size, 'native_mesh_equals_export': True,
            'unique_vertex_positions': len(mesh['vertices']), 'junction_center_valence': degree,
        }

original = read(ROOT / 'artifacts/surface-topology-transitions/workflow/reference/transitioned/model.mesh.json.gz')
center_position = [-3.47269868850708, 0., .5969103574752808]
centers = [int(key) for key, point in original['vertices'].items() if point == center_position]
assert len(centers) == 1
degree = sum(centers[0] in edge['vertices'] for edge in original['edges'].values())
assert degree == 10
report['original_junction_center_valence'] = degree
(OUT / 'literal-readback.json').write_text(json.dumps(report, indent=2) + '\n')
print('Eight literal complete mesh pairs and GLBs agree; four native cages and center valence checks pass.')
