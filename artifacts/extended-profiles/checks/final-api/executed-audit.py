from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
import sys,json,hashlib
sys.path.insert(0,str(Path.cwd()/'scripts'))
from check import Client,save,fresh_output
from verify_modeling_composition import load_program
binary=Path(sys.argv[1]).resolve();previous=Path(sys.argv[2]).resolve();out=fresh_output(Path(sys.argv[3]))
program_path=Path('docs/examples/extended-profiles.jsonl').resolve();program=load_program(program_path)
inputs=[binary,program_path,Path(__file__).resolve(),previous/'executed-driver.py',previous/'program.jsonl']
hashes={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in inputs}
def run(mode):
    folder=out/mode;folder.mkdir();client=Client(binary,folder,mode=='reference',response_timeout=600)
    try:
        caps=client.call(dict(command='capabilities'));assert (caps['backend']=='explicit-reference')==(mode=='reference')
        if mode=='gpu':assert caps['adapter']
        operation=client.call(dict(command='describe_operation',operation='quad_profile_network_extended'))
        contract=operation['contract']
        for key in ['vertex_roles','edge_roles']:
            assert 'mouths' in contract[key] and 'support_N' in contract[key]
        client.call(dict(command='apply',request_id='final-api-build',expected_revision=0,commands=[dict(command='define_program',program=program)]))
        mesh=client.call(dict(command='get_mesh'))['mesh'];save(folder/'mesh.json',mesh)
        assert mesh==json.loads((previous/mode/'smooth/mesh.json').read_text())
        client.call(dict(command='export_glb',path=str(folder/'model.glb')))
        assert (folder/'model.glb').read_bytes()==(previous/mode/'smooth/model.glb').read_bytes()
        if mode=='gpu':
            intersections=client.call(dict(command='intersections'));assert intersections['intersections']==[]
            save(folder/'intersections.json',intersections)
        return dict(backend=caps['backend'],adapter=caps['adapter'],exact_full_example_mesh_and_glb_match=True,discovery_mouth_and_support_roles=True,intersection_query='CPU spatial query on actual GPU mesh: zero intersections' if mode=='gpu' else None)
    finally:client.close()
with ThreadPoolExecutor(max_workers=2) as pool:
    jobs={mode:pool.submit(run,mode) for mode in ['reference','gpu']}
    reports={mode:job.result() for mode,job in jobs.items()}
assert hashes=={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in inputs}
save(out/'summary.json',dict(status='passed',input_sha256=hashes,reports=reports))
print(json.dumps({'status':'passed','output':str(out)}))
