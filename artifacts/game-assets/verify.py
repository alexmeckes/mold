#!/usr/bin/env python3
"""Run the GPU-default kit, persist artifacts, and compare with explicit CPU execution."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[2]
FIXTURES = Path(__file__).resolve().parent
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--out', type=Path, default=FIXTURES / 'verified')
OUT = parser.parse_args().out.resolve()
if OUT.exists() and any(OUT.iterdir()):
    raise SystemExit(f'Refusing to overwrite evidence: {OUT}; use a new --out directory')
OUT.mkdir(parents=True, exist_ok=True)

class Client:
    def __init__(self, reference=False):
        self.process = subprocess.Popen([str(ROOT / 'target/release/mesh-cli'), 'run'] + (['--reference'] if reference else []), stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.revision = 0
        self.records = []
    def call(self, request, success=True):
        self.process.stdin.write(json.dumps(request) + '\n')
        self.process.stdin.flush()
        response = json.loads(self.process.stdout.readline())
        self.records.append({'request': request, 'ok': response['ok']})
        assert response['ok'] == success, response
        if not success:
            return response
        r = response['result']
        self.revision = r.get('current_revision', r.get('revision', self.revision))
        return r
    def apply(self, name, commands, success=True):
        return self.call({'command':'apply','request_id':name,'expected_revision':self.revision,'commands':commands}, success)
    def close(self):
        self.process.stdin.close()
        assert self.process.wait(timeout=30) == 0

def summary(c):
    m = c.call({'command':'inspect'})['mesh']
    return {k:m[k] for k in ['vertices','edges','faces','triangles','components','boundary_edges','signed_volume','bounds']}

def mesh(c):
    return c.call({'command':'get_mesh'})['mesh']

def save(name, value):
    (OUT / name).write_text(json.dumps(value, indent=2) + '\n')

kit = json.loads((FIXTURES / 'kit-program.json').read_text())
gpu, cpu = Client(), Client(True)
capabilities = gpu.call({'command':'capabilities'})
assert 'game' in capabilities['operations']
assert 'stitch_mesh' in capabilities['game_assets']['contracts']
report = {'adapter':capabilities['adapter'], 'backend':capabilities['backend']}
schema = gpu.call({'command':'schema'})
assert 'stitch_mesh' in schema['game_contracts']
# Independent schema checking when the optional validation environment is installed.
import jsonschema
for s in schema['schemas'].values():
    jsonschema.Draft202012Validator.check_schema(s)
jsonschema.validate(kit, schema['schemas']['program'])
for contract in schema['contracts'].values():
    jsonschema.validate(contract['example'], schema['schemas']['operation'])
report['schema_count'] = len(schema['schemas'])
report['operation_examples'] = len(schema['contracts'])
report['game_contracts'] = len(schema['game_contracts'])
for c in [gpu, cpu]:
    c.apply('kit', [{'command':'define_program','program':kit}])
baseline = mesh(gpu)
assert baseline == mesh(cpu)
report['gpu_cpu_identical'] = True
report['kit'] = summary(gpu)
assert report['kit']['components'] == 4
assert report['kit']['boundary_edges'] == 0
assert len(baseline['game_attributes']['colors']) == report['kit']['faces']
assert len(baseline['game_attributes']['uv1']) == report['kit']['faces']
assert gpu.call({'command':'intersections'})['intersections'] == []
# The doorway aperture stays empty; the lintel and ramp have real surfaces.
for origin,direction,hit in [([-4,-2,1],[0,1,0],False),([-4,-2,2.8],[0,1,0],True),([4,0,3],[0,0,-1],True)]:
    r = gpu.call({'command':'ray_cast','origin':origin,'direction':direction})
    assert (r['hit'] is not None) == hit, r
materials = {str(i):{'base_color':color,'metallic':0.15,'roughness':0.65,'double_sided':False} for i,color in enumerate([[0.18,0.42,0.52,1],[0.55,0.65,0.72,1],[0.9,0.42,0.15,1],[0.24,0.48,0.3,1]])}
gpu.call({'command':'export_glb','path':str(OUT / 'kit.glb'),'options':{'materials':materials,'pivot':[0,0,0]}})
gpu.call({'command':'view','path':str(OUT / 'viewer.html')})
gpu.call({'command':'save','path':str(OUT / 'document.json')})
proxies = gpu.call({'command':'collision_proxies','min_thickness':0.1})
assert len(proxies['meshes']) == 4
save('collision-proxies.json',proxies)
report['collision_proxy_count'] = 4
for c in [gpu, cpu]:
    c.apply('height', [{'command':'set_parameters','values':{'wall_height':4}}])
assert mesh(gpu) == mesh(cpu)
report['height_edit'] = summary(gpu)
assert abs(report['height_edit']['signed_volume'] - report['kit']['signed_volume'] - 0.6) < 1e-5
after = mesh(gpu)
gpu.apply('invalid_height',[{'command':'set_parameters','values':{'wall_height':-1}}],False)
assert mesh(gpu) == after
gpu.call({'command':'undo','expected_revision':gpu.revision})
assert mesh(gpu) == baseline
gpu.call({'command':'redo','expected_revision':gpu.revision})
assert mesh(gpu) == after
gpu.call({'command':'load','path':str(OUT / 'document.json'),'expected_revision':gpu.revision})
assert mesh(gpu) == baseline
gpu.apply('continue_after_load',[{'command':'set_parameters','values':{'wall_height':3.5}}])
report['native_reopen_and_continue'] = True
report['atomic_rejection_undo_redo'] = True
save('requests.json',gpu.records)
gpu.close(); cpu.close()

rock = Client()
rock_program = json.loads((FIXTURES / 'rock-program.json').read_text())
jsonschema.validate(rock_program,schema['schemas']['program'])
rock.apply('rock',[{'command':'define_program','program':rock_program}])
rock_before = mesh(rock)
report['rock'] = summary(rock)
lods = rock.call({'command':'generate_lods','targets':[60,40],'max_error':0.5})
assert all(lod['target_reached'] for lod in lods['lods'])
assert mesh(rock) == rock_before
save('rock-lods.json',lods)
report['lods'] = [{k:v for k,v in lod.items() if k != 'mesh'} for lod in lods['lods']]
rock.call({'command':'export_glb','path':str(OUT / 'rock.glb')})
rock.close()
report['fixture_sha256'] = {p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in [FIXTURES/'kit-program.json',FIXTURES/'rock-program.json']}
save('report.json',report)
print(json.dumps(report,indent=2))
