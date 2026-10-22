#!/usr/bin/env python3
"""Export an inspection view with identical part buffers and separated contacts."""
import argparse
import hashlib
import json
import struct
import subprocess
from pathlib import Path

p = argparse.ArgumentParser()
p.add_argument('directory', type=Path)
a = p.parse_args()
O = a.directory.resolve()
D = Path(__file__).resolve().parent
R = D.parents[1]
assembly = json.loads((D/'assembly.json').read_text())
options = json.loads((D/'export-options.json').read_text())
for instance in assembly['instances']:
    shift = {'cover':.8, 'gasket':.4, 'trim':1.2}.get(instance['name'],
        .8 if instance['name'].startswith('fastener_') else 0.)
    instance['placement']['frame']['translation'][2] += shift
requests = [dict(command='load', path=str(O/'document.json'), expected_revision=0),
    dict(command='export_assembly_glb', path=str(O/'enclosure-exploded.glb'),
         assembly=assembly, options=options)]
result = subprocess.run([str(R/'target/release/mesh-cli'),'run','--reference'],
    input=''.join(json.dumps(q)+'\n' for q in requests), capture_output=True,text=True,check=True)
responses = [json.loads(line) for line in result.stdout.splitlines()]
assert len(responses)==len(requests) and all(r['ok'] for r in responses),responses
(O/'requests-exploded.json').write_text(json.dumps(requests,indent=2)+'\n')
(O/'exploded-assembly.json').write_text(json.dumps(assembly,indent=2)+'\n')


def chunks(path):
    raw = path.read_bytes()
    size = struct.unpack_from('<I',raw,12)[0]
    return json.loads(raw[20:20+size]), raw[28+size:]


base, base_buffer = chunks(O/'enclosure.glb')
exploded, exploded_buffer = chunks(O/'enclosure-exploded.glb')
assert base_buffer==exploded_buffer
assert base['meshes']==exploded['meshes'] and base['materials']==exploded['materials']
(O/'exploded-proof.json').write_text(json.dumps(dict(status='pass',
    part_buffers_identical=True,meshes_and_materials_identical=True,
    buffer_sha256=hashlib.sha256(base_buffer).hexdigest(),
    purpose='Inspection only: explicit instance translation separates cover, gasket, trim and fasteners.'),indent=2)+'\n')
print('Exploded inspection export passed')
