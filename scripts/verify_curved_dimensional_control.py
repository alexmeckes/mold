#!/usr/bin/env python3
"""Synthetic curved-section API/recovery control; never original-panel fidelity evidence."""
import argparse
import copy
import hashlib
import shutil
from pathlib import Path

from check import Client, ROOT, fresh_output, save
from full_profile_junction_oracles import exact_outside_patch
from authored_path_finishing_oracles import incidence
from verify_authored_path_finishing import capabilities, export_mesh
from verify_full_profile_junctions import read


def run(binary, folder, reference, fixture, native):
    folder.mkdir()
    client = Client(binary, folder, reference, response_timeout=900, recording_mode='jsonl')
    report = dict(status='failed', scope=__doc__)
    def revision(): return client.call(dict(command='inspect'))['revision']
    def mesh(): return client.call(dict(command='get_mesh'))['mesh']
    def apply(name, commands):
        return client.call(dict(command='apply', request_id=name, expected_revision=revision(), commands=commands))
    try:
        report['executor'] = capabilities(client, reference)
        save(folder/'contract.json', client.call(dict(command='describe_operation', operation='dimensional_profile_junction')))
        client.call(dict(command='load', expected_revision=revision(), path=str(native)))
        source = mesh()
        assert source == fixture['source'], 'native source is not the exact exported fixture'
        selected = set(map(str, fixture['faces']))
        materials = sorted({source['faces'][key]['material'] for key in selected})
        targets = []
        for material in materials:
            ids = {key for key, face in source['faces'].items() if face['material'] == material}
            assert ids <= selected, 'material query would select exterior faces'
            targets.append(dict(source=dict(kind='query',query=dict(kind='material',material=material)),entity_kind='face',min_count=len(ids),max_count=len(ids)))
        target = dict(source=dict(kind='union',targets=targets),entity_kind='face',min_count=len(selected),max_count=len(selected))
        operation = dict(kind='dimensional_profile_junction',params=fixture['params'])
        program = dict(version=1,parameters={},steps=[dict(name='junction',action=dict(kind='edit',target=target,operation=operation))])
        commands = [dict(command='define_program',program=program)]
        request = dict(command='prepare',request_id='curved-control',expected_revision=revision(),commands=commands)
        prepared = client.call(request)
        assert mesh() == source, 'private preview published geometry'
        client.call(dict(command='commit',token=prepared['token']))
        replay = client.call(dict(request,command='apply'))
        assert replay['receipt']['replayed']
        result = mesh()
        report['outside'] = exact_outside_patch(source,result,fixture['faces'])
        patch = dict(source,faces={key:source['faces'][key] for key in selected})
        boundary = {v for edge,uses in incidence(patch).items() if len(uses)==1 for v in edge}
        assert all(result['vertices'][v] == source['vertices'][v] for v in boundary)
        report['exact_boundary_vertices'] = len(boundary)
        boundary_pairs = {tuple(sorted(edge)) for edge,uses in incidence(patch).items() if len(uses)==1}
        boundary_edges = [key for key,edge in source['edges'].items() if tuple(sorted(map(str,edge['vertices']))) in boundary_pairs]
        assert all(result['edges'][key] == source['edges'][key] for key in boundary_edges)
        report['exact_boundary_edges'] = len(boundary_edges)
        save(folder/'candidate.mesh.json',result)
        export_mesh(client,folder,'candidate',result)
        saved = folder/'candidate.native.json'
        client.call(dict(command='save',path=str(saved)))
        assert saved.stat().st_size <= 64*1024*1024
        report['native_bytes'] = saved.stat().st_size
        client.call(dict(command='undo',expected_revision=revision()))
        assert mesh() == source
        client.call(dict(command='redo',expected_revision=revision()))
        assert mesh() == result
        client.call(dict(command='load',path=str(saved),expected_revision=revision()))
        assert mesh() == result
        # A fresh restored source lets a failed background query exercise the actual planner.
        client.call(dict(command='load',path=str(native),expected_revision=revision()))
        miss = copy.deepcopy(program)
        background = miss['steps'][0]['action']['operation']['params']['background']
        background['mesh']['vertices'] = {key:[p[0],p[1],p[2]+100.] for key,p in background['mesh']['vertices'].items()}
        before = revision()
        rejected = client.call(dict(command='apply',request_id='projection-miss',expected_revision=before,
            commands=[dict(command='define_program',program=miss)]),ok=False)
        assert revision() == before and mesh() == source
        assert 'projection misses' in str(rejected), 'rejection did not demonstrate a projection miss'
        report['projection_miss'] = dict(atomic=True,response=rejected)
        report['status'] = 'passed'
        return result
    finally:
        save(folder/'report.json',report)
        client.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--fixture',type=Path,required=True)
    parser.add_argument('--native',type=Path,required=True)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--out',type=Path,required=True)
    args = parser.parse_args()
    folder = fresh_output(args.out)
    binary = folder/'mesh-cli'
    shutil.copy2(args.binary.resolve(),binary)
    fixture = read(args.fixture)
    summary = dict(status='failed',scope=__doc__,binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
        fixture_sha256=hashlib.sha256(args.fixture.read_bytes()).hexdigest(),native_sha256=hashlib.sha256(args.native.read_bytes()).hexdigest())
    try:
        reference = run(binary.resolve(),folder/'reference',True,fixture,args.native.resolve())
        metal = run(binary.resolve(),folder/'metal',False,fixture,args.native.resolve())
        summary['complete_indexed_mesh_equal'] = reference == metal
        summary['glb_bytes_equal'] = (folder/'reference/candidate.glb').read_bytes() == (folder/'metal/candidate.glb').read_bytes()
        assert summary['complete_indexed_mesh_equal'] and summary['glb_bytes_equal']
        summary['status'] = 'passed'
    finally:
        save(folder/'summary.json',summary)


if __name__ == '__main__': main()
