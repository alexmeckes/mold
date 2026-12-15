"""Focused ordinary JSONL/SDK guard check; no broad workspace or timing run."""
import argparse
import copy
import hashlib
import json
from pathlib import Path
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
from mesh import assess_attribute_preservation, require_attribute_preservation
from mesh_kernel import Client, KernelError


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/mesh-cli')
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    out = Path(tempfile.mkdtemp(prefix='attribute-protocol-', dir=ROOT/'artifacts/local'))
    evidence = {'executor': 'explicit-reference; CPU diagnostics', 'checks': [],
                'binary_sha256': hashlib.sha256(binary.read_bytes()).hexdigest()}
    def rejected(client, request, name):
        try:
            client.call(request)
        except KernelError as error:
            evidence['checks'].append({'check': name, 'response': error.response})
        else:
            raise AssertionError(name+' unexpectedly accepted')
    with Client(binary, reference=True) as client:
        discovery = client.call({'command':'describe_command', 'command_name':'inspect_attribute_preservation'})
        assert discovery['execution']['read_only']
        assert 'attribute_preservation_report' in client.call({'command':'schema'})['schemas']
        assert client.call({'command':'capabilities'})['attribute_preservation']['command'] == 'inspect_attribute_preservation'
        client.call({'command':'apply', 'request_id':'box', 'expected_revision':0, 'commands':[
            {'command':'operation','operation':{'kind':'primitive','parameters':{'kind':'box','size':[2,2,2]}}}]})
        source = client.call({'command':'get_mesh'})['mesh']
        history = client.call({'command':'history'})
        for candidate in (None, source):
            checked = require_attribute_preservation(client, source, expected_revision=1, candidate=candidate)
            assert checked['passed']
        rejected(client, {'command':'inspect_attribute_preservation','expected_revision':0,'reference':source}, 'stale revision')
        rejected(client, {'command':'inspect_attribute_preservation','expected_revision':1,'reference':{
            'vertices':{},'edges':{},'faces':{},'next_id':1}}, 'empty reference')
        damaged = copy.deepcopy(source)
        next(iter(damaged['faces'].values()))['material'] = 42
        assert assess_attribute_preservation(client, source, expected_revision=1, candidate=damaged)['status']=='fail'
        face = int(next(iter(source['faces'])))
        original_material = source['faces'][str(face)]['material']
        def prepare(material, request):
            return client.call({'command':'prepare','request_id':request,'expected_revision':1,'commands':[
                {'command':'operation','operation':{'kind':'set_material','parameters':{'faces':[face],'material':material}}}]})
        bad = prepare(42, 'bad-material')
        try:
            require_attribute_preservation(client, source, expected_revision=1, token=bad['token'])
        except ValueError as error:
            assert error.assessment['status']=='fail'
            evidence['rejected_preview'] = error.assessment
        else:
            raise AssertionError('damaged prepared material accepted')
        assert client.call({'command':'get_mesh'})['mesh']==source
        assert client.call({'command':'history'})==history
        client.call({'command':'discard','token':bad['token']})
        rejected(client, {'command':'inspect_attribute_preservation','expected_revision':1,'reference':source,'token':bad['token']}, 'discarded token')
        good = prepare(original_material, 'unchanged-material')
        evidence['accepted_preview'] = require_attribute_preservation(client, source, expected_revision=1, token=good['token'])
        rejected(client, {'command':'inspect_attribute_preservation','expected_revision':1,'reference':source,
                          'candidate':source,'token':good['token']}, 'candidate-token conflict')
        stale = prepare(original_material, 'stale-material')
        client.call({'command':'commit','token':good['token']})
        revision = client.revision
        assert revision == 2 and client.call({'command':'get_mesh'})['mesh']==source
        rejected(client, {'command':'inspect_attribute_preservation','expected_revision':revision,'reference':source,
                          'token':stale['token']}, 'stale prepared base')
        client.call({'command':'discard','token':stale['token']})
        client.call({'command':'precise_begin','expected_revision':revision})
        rejected(client, {'command':'inspect_attribute_preservation','expected_revision':client.revision,
                          'reference':source,'candidate':source}, 'active precise session')
    evidence['passed'] = True
    evidence['discovery_current_provided_prepared_and_read_only_checked'] = True
    (out/'report.json').write_text(json.dumps(evidence,indent=2)+'\n')
    print(out/'report.json')


if __name__ == '__main__':
    main()
