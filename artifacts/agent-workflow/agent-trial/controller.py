"""Exploratory single Sol6.1 agent trial; not blinded and not a benchmark.
The agent previously implemented part of the target engine. No engine/example source
was read during this trial. Inputs came from public docs and CLI discovery.
Run: PYTHONPATH=sdk/python python3 artifacts/local/agent-exploratory-trial-1/controller.py
Feed one public CLI JSON request per stdin line, then {"trial_control":"quit"}.
"""
import json
from pathlib import Path
from mesh_kernel import Client, KernelError

ROOT=Path(__file__).resolve().parent
transcript=ROOT/'transcript.jsonl'
count=0
class RecordedClient(Client):
    def call(self, request):
        global count
        count+=1
        if count>40:
            raise RuntimeError('trial request budget exceeded')
        try:
            result=super().call(request)
            response={'ok':True,'result':result}
        except KernelError as error:
            response=error.response
        with transcript.open('a') as stream:
            stream.write(json.dumps({'call':count,'request':request,'response':response},allow_nan=False)+'\n')
        print(json.dumps({'call':count,'response':response},allow_nan=False),flush=True)
        return response

with RecordedClient('target/release/mesh-cli') as client:
    while True:
        try:
            request=json.loads(input())
        except EOFError:
            break
        if request.get('trial_control')=='quit':
            break
        response=client.call(request)
        if request.get('command')=='mesh' and response.get('ok'):
            (ROOT/'final-mesh.json').write_text(json.dumps(response,indent=2)+'\n')
(ROOT/'request-count.json').write_text(json.dumps({'actual_cli_calls':count})+'\n')
