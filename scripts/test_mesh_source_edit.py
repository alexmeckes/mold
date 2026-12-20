#!/usr/bin/env python3
"""Focused source-edit SDK checks; uses an existing release CLI, never builds Rust."""
import copy
from contextlib import redirect_stdout, redirect_stderr
import io
import hashlib
import math
import os
from unittest.mock import patch
import json
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
from mold._legacy.mesh_kernel import Client, KernelError
from mold._legacy.mesh_program import Program, output_target
from mold._legacy.mesh_source_edit import ProgramSourceDocument, main, _read, MAX_REQUEST_BYTES
from mold._legacy.mesh_output import save_full_history, verify_reopen
import mesh


def program(width=2):
    return (Program().add('body', 'box', size=[width, 4, 6])
            .edit('finish', output_target('body', 'faces', 'face', count=6),
                  'set_material', material=7))


class NativeTests(unittest.TestCase):
    def setUp(self):
        self.binary = Path(os.environ.get('MESH_CLI', ROOT/'target/release/mesh-cli')).resolve()
        if not self.binary.is_file():
            self.skipTest('existing release CLI required; no Rust build performed')
        self.temp = tempfile.TemporaryDirectory()
        self.directory = Path(self.temp.name)
        self.addCleanup(self.temp.cleanup)

    def source(self, path, width=2):
        with Client(self.binary, reference=True) as client:
            doc = ProgramSourceDocument(client)
            doc.build(program(width))
            doc.save(path)

    def test_native_multi_field_atomic_replacement_and_reopen(self):
        path = self.directory/'source.native.json'
        self.source(path)
        immutable = path.read_bytes()
        original = json.loads(immutable)['payload']['content']
        with Client(self.binary, reference=True) as client:
            doc = ProgramSourceDocument(client)
            doc.load(path)
            before = doc.inspect()
            self.assertEqual(doc.inspect_steps(), [{'name':'body','kind':'box'}, {'name':'finish','kind':'edit'}])
            self.assertEqual(doc.inspect_steps('body')['action']['size'], [2.0, 4.0, 6.0])
            # Native Scalar numbers serialize as f64, so expectations reflect the snapshot.
            definition = before['program']
            size = definition['steps'][0]['action']['size']
            doc.edit_steps([dict(step='body', path=['action','size',0], expected=size[0], value=3.25),
                            dict(step='body', path=['action','size',2], expected=size[2], value=8.0)])
            after = doc.inspect()
            self.assertEqual(after['document_id'], before['document_id'])
            self.assertEqual(after['revision'], before['revision']+1)
            self.assertEqual(after['program']['steps'][1], definition['steps'][1])
            self.assertEqual(after['program']['parameters'], definition['parameters'])
            self.assertEqual(after['selections'].keys(), before['selections'].keys())
            self.assertEqual({k:len(v['entities']) for k,v in after['selections'].items()},
                             {k:len(v['entities']) for k,v in before['selections'].items()})
            self.assertNotEqual(after['selections'], before['selections'])  # Native regeneration renews IDs.
            self.assertEqual(after['mesh']['bounds']['max'], [1.625, 2.0, 4.0])
            self.assertTrue(all(f['material']==7 for f in after['mesh']['face_details']))
            native, obj = self.directory/'edited.json', self.directory/'revised.obj'
            saved = save_full_history(doc, native)
            doc.export_obj(obj)
            self.assertTrue(verify_reopen(client, native, obj, saved=saved)['reproducible_export_bytes'])
            result = json.loads(native.read_text())['payload']['content']
            self.assertEqual(result['program']['base'], original['program']['base'])
        self.assertEqual(path.read_bytes(), immutable)

    def test_mismatches_and_native_geometry_rejection_leave_document_unchanged(self):
        with Client(self.binary, reference=True) as client:
            doc = ProgramSourceDocument(client)
            doc.build(program())
            before = doc.inspect()
            for patches in (
                [dict(step='body',path=['action','size',0],expected=99.0,value=3)],
                [dict(step='body',path=['action','size',0],expected=2.0,value=3),
                 dict(step='body',path=['action','size',2],expected=99.0,value=8)],
                [dict(step='missing',path=['action','size',0],expected=2.0,value=3)],
                [dict(step='body',path=['action','missing'],expected=None,value=3)],
                [dict(step='body',path=['action','size'],expected=[2.0,4.0,6.0],value=[3,4,6]),
                 dict(step='body',path=['action','size',0],expected=2.0,value=3)],
            ):
                with self.subTest(patches=patches), self.assertRaises(ValueError):
                    doc.edit_steps(patches)
                self.assertEqual(doc.inspect(), before)
            with self.assertRaises(KernelError):
                doc.edit_step('body',['action','size',0],expected=2.0,value=-1)
            self.assertEqual(doc.inspect(), before)

    def test_same_revision_source_replacement_is_detected_and_cli_nonclobbers(self):
        a,b = self.directory/'a.json',self.directory/'b.json'
        self.source(a,2)
        self.source(b,5)
        immutable = a.read_bytes()
        with Client(self.binary, reference=True) as client:
            doc=ProgramSourceDocument(client)
            doc.load(a)
            def racing():
                doc.load(b)  # Different document, same revision: revision check alone is insufficient.
                yield dict(step='body',path=['action','size',0],expected=2.0,value=3)
            with self.assertRaisesRegex(RuntimeError,'stale'):
                doc.edit_steps(racing())
            self.assertEqual(doc.inspect()['program']['steps'][0]['action']['size'][0],5.0)
        patch=self.directory/'patch.json'
        patch.write_text(json.dumps([dict(step='body',path=['action','size',0],expected=2.0,value=3.0)]))
        output=self.directory/'existing'
        output.mkdir()
        (output/'revised.obj').write_text('sentinel')
        with redirect_stderr(io.StringIO()):
            self.assertEqual(main(['patch','--binary',str(self.binary),'--reference','--source',str(a),
                                   '--patch',str(patch),'--out',str(output)]),1)
        self.assertEqual((output/'revised.obj').read_text(),'sentinel')
        self.assertFalse((output/'revised-native.mesh.json').exists())
        self.assertEqual(a.read_bytes(),immutable)
        (output/'revised.obj').unlink()
        (output/'unrelated.txt').write_text('keep')
        captured=io.StringIO()
        with redirect_stdout(captured):
            self.assertEqual(main(['patch','--binary',str(self.binary),'--reference','--source',str(a),
                                   '--patch',str(patch),'--out',str(output),'--verify-reopen']),0)
        report=json.loads(captured.getvalue())
        self.assertNotIn('receipt',report)
        self.assertEqual(report['changed_step_count'],1)
        self.assertEqual(report['changed_field_count'],1)
        self.assertEqual(report['history_policy'],'full')
        self.assertIn('document_id',report)
        self.assertIn('revision',report)
        self.assertIn('checkpoint_encoding',report)
        self.assertTrue(report['verification']['reproducible_export_bytes'])
        self.assertTrue(report['verification']['submitted_export_from_second_fresh_process'])
        self.assertEqual(report['verification']['retained_program_sha256'],
                         report['edit_receipt']['after_program_sha256'])
        self.assertEqual((output/'unrelated.txt').read_text(),'keep')
        self.assertEqual(a.read_bytes(),immutable)

    def test_verified_integer_scalar_and_lossy_rejection(self):
        with Client(self.binary, reference=True) as client:
            doc = ProgramSourceDocument(client)
            doc.build(program())
            doc.edit_step('body', ['action','size',0], expected=2.0, value=3, verify=True)
            self.assertEqual(doc.inspect()['program']['steps'][0]['action']['size'][0], 3.0)
            before = doc.inspect()
            with self.assertRaisesRegex(ValueError, 'exactly representable'):
                doc.edit_step('body', ['action','size',0], expected=3.0, value=2**53+1, verify=True)
            self.assertEqual(doc.inspect(), before)
            # A no-op still follows native replacement revision semantics.
            doc.edit_step('body', ['action','size',0], expected=3.0, value=3, verify=True)
            self.assertEqual(doc.last_edit_evidence['output_revision'], before['revision']+1)

    def test_public_patch_source_matches_cli_delivery(self):
        source = self.directory / 'source.json'
        self.source(source)
        immutable = source.read_bytes()
        patches = [dict(step='body', path=['action','size',0], expected=2.0, value=3)]
        checks = {'components': 1, 'volume': {'min': 72, 'max': 72}}
        exports = mesh.simple_prism_checks([(-1.5,-2.0),(1.5,-2.0),(1.5,2.0),(-1.5,2.0)],
                                           6.0, origin=(0,0,-3.0), tolerance=1e-6)
        # The public API accepts objects directly and never writes to stdout.
        captured = io.StringIO()
        with redirect_stdout(captured):
            direct = mesh.patch_source(source, patches, binary=self.binary, out=self.directory/'direct',
                                       reference=True, verify=True, receipt=True,
                                       checks=checks, export_checks=exports)
        self.assertEqual(captured.getvalue(), '')
        paths = []
        for name, value in [('patch', patches), ('checks', checks), ('exports', exports)]:
            path = self.directory / (name + '.json')
            path.write_text(json.dumps(value))
            paths.append(str(path))
        captured = io.StringIO()
        with redirect_stdout(captured):
            self.assertEqual(main(['patch', '--binary', str(self.binary), '--reference', '--source', str(source),
                                   '--patch', paths[0], '--checks', paths[1], '--export-checks', paths[2],
                                   '--out', str(self.directory/'cli'), '--verify-reopen', '--receipt']), 0)
        cli = json.loads(captured.getvalue())
        for key in direct.keys() - {'paths', 'delivery_receipt'}:
            self.assertEqual(direct[key], cli[key], key)
        self.assertEqual(Path(direct['paths']['obj']).read_bytes(), Path(cli['paths']['obj']).read_bytes())
        self.assertEqual(json.loads(Path(direct['paths']['receipt']).read_text()), direct)
        with self.assertRaisesRegex(ValueError, 'Measurement'):
            mesh.patch_source(source, patches, binary=self.binary, out=self.directory/'failed',
                              reference=True, checks={'components': 2})
        self.assertFalse((self.directory/'failed').exists())
        self.assertEqual(source.read_bytes(), immutable)

    def test_cli_verified_effective_noop_counts(self):
        source = self.directory / 'source.json'
        self.source(source)
        patches = self.directory / 'patch.json'
        patches.write_text(json.dumps([dict(step='body', path=['action','size',0], expected=2.0, value=2)]))
        captured = io.StringIO()
        with redirect_stdout(captured):
            self.assertEqual(main(['patch', '--binary', str(self.binary), '--reference', '--source', str(source),
                                   '--patch', str(patches), '--out', str(self.directory / 'noop'), '--verify-reopen']), 0)
        result = json.loads(captured.getvalue())
        self.assertEqual(result['changed_field_count'], 0)
        self.assertEqual(result['changed_step_count'], 0)
        self.assertEqual(result['edit_receipt']['output_revision'], result['edit_receipt']['input_revision']+1)

    def test_receipt_checks_and_publication_rollback(self):
        source = self.directory / 'source.json'
        self.source(source)
        original = source.read_bytes()
        patches = [dict(step='body', path=['action','size',None], expected=2.0, value=3.0, count=1)]
        patchfile = self.directory / 'patch.json'
        patchfile.write_text(json.dumps(patches))
        checks = self.directory / 'checks.json'
        checks.write_text(json.dumps({'components': 1, 'volume': {'min': 72, 'max': 72}}))
        export_checks = self.directory / 'export.json'
        export_checks.write_text(json.dumps({'panels': {'tolerance': 1e-6}}))
        output = self.directory / 'delivery'
        args = ['patch', '--binary', str(self.binary), '--reference', '--source', str(source),
                '--patch', str(patchfile), '--out', str(output), '--receipt', '--verify-reopen',
                '--checks', str(checks), '--export-checks', str(export_checks)]
        captured = io.StringIO()
        with redirect_stdout(captured):
            self.assertEqual(main(args), 0)
        report = json.loads(captured.getvalue())
        self.assertEqual(json.loads((output / 'revised-receipt.json').read_text()), report)
        evidence = report['edit_receipt']
        self.assertEqual(evidence['source_sha256'], hashlib.sha256(original).hexdigest())
        self.assertEqual(evidence['changes'][0]['path'], ['action','size',0])
        self.assertEqual(evidence['output_revision'], evidence['input_revision'] + 1)
        for key in ('native', 'obj'):
            self.assertEqual(report['delivery_receipt']['sha256'][key],
                             hashlib.sha256(Path(report['paths'][key]).read_bytes()).hexdigest())
        self.assertTrue(report['checks']['ok'])
        self.assertTrue(report['export_checks']['panels']['ok'])
        for path in output.iterdir():
            if path.name != 'revised-receipt.json':
                path.unlink()
        # Receipt is linked last, so its collision must roll back both delivery files.
        with redirect_stderr(io.StringIO()):
            self.assertEqual(main(args), 1)
        self.assertEqual([p.name for p in output.iterdir()], ['revised-receipt.json'])
        (output / 'revised-receipt.json').unlink()
        checks.write_text(json.dumps({'components': 2}))
        with redirect_stderr(io.StringIO()):
            self.assertEqual(main(args), 1)
        self.assertEqual(list(output.iterdir()), [])
        checks.write_text(json.dumps({'components': 1}))
        export_checks.write_text(json.dumps({'landmarks': {'points': [[99,99,99]], 'tolerance': 0}}))
        with redirect_stderr(io.StringIO()):
            self.assertEqual(main(args), 1)
        self.assertEqual(list(output.iterdir()), [])
        self.assertEqual(source.read_bytes(), original)

    def test_intended_program_mismatch_prevents_delivery(self):
        source = self.directory / 'source.json'
        self.source(source)
        patchfile = self.directory / 'patch.json'
        patchfile.write_text(json.dumps([dict(step='body', path=['action','size',0], expected=2.0, value=3.0)]))
        original_inspect = Client.inspect
        def corrupt_inspection(doc):
            result = original_inspect(doc)
            result['program']['parameters']['unexpected'] = {'value': 99.0}
            return result
        output = self.directory / 'rejected'
        with patch.object(Client, 'inspect', corrupt_inspection), redirect_stderr(io.StringIO()):
            self.assertEqual(main(['patch', '--binary', str(self.binary), '--reference', '--source', str(source),
                                   '--patch', str(patchfile), '--out', str(output), '--verify-reopen']), 1)
        self.assertFalse(output.exists())

    def test_counted_array_selectors_preserve_native_guards(self):
        with Client(self.binary, reference=True) as client:
            doc = ProgramSourceDocument(client)
            doc.build(program())
            before = doc.inspect()
            inventory = doc.inspect_source()
            self.assertEqual(inventory['revision'], before['revision'])
            self.assertNotIn('mesh', inventory)
            self.assertEqual(inventory['steps'][0], dict(name='body', kind='box'))
            selector = dict(step='body', path=['action','size',None], expected=2.0, value=3.0, count=1)
            for bad in (dict(selector, count=2), dict(selector, count=True),
                        dict(selector, expected=2), dict(selector, path=['action',None])):
                with self.subTest(bad=bad), self.assertRaises(ValueError):
                    doc.edit_steps([bad])
                self.assertEqual(doc.inspect(), before)
            with self.assertRaisesRegex(ValueError, 'overlap'):
                doc.edit_steps([selector, dict(step='body',path=['action','size',0],expected=2.0,value=4.0)])
            self.assertEqual(doc.inspect(), before)
            doc.edit_steps([selector])
            after = doc.inspect()
            self.assertEqual(after['revision'], before['revision']+1)
            self.assertEqual(after['program']['steps'][0]['action']['size'], [3.0,4.0,6.0])
            self.assertEqual(after['program']['steps'][1], before['program']['steps'][1])

    def test_nonprogram_document_is_rejected_without_mutation(self):
        with Client(self.binary,reference=True) as client:
            doc=ProgramSourceDocument(client)
            before=doc.inspect()
            with self.assertRaisesRegex(ValueError,'ordinary'):
                doc.edit_step('body',['action','size',0],expected=2.,value=3.)
            with self.assertRaisesRegex(ValueError,'ordinary'):
                doc.inspect_steps()
            self.assertEqual(doc.inspect(),before)


FAKE='''#!/usr/bin/env python3
import json,sys
program={'version':1,'parameters':{},'steps':[{'name':'body','action':{'kind':'box','size':[2.0,4.0,6.0],'marker':18446744073709551615,'signed':-0.0}}]}
for line in sys.stdin:
 r=json.loads(line)
 result={'revision':9007199254740993,'program':program}
 if r['command']=='apply':result={'request':r,'current_revision':9007199254740994}
 print(json.dumps({'ok':True,'result':result}),flush=True)
'''


class TransportTests(unittest.TestCase):
    def test_nested_selectors_keep_literal_and_parameter_domains_separate(self):
        with tempfile.TemporaryDirectory() as temp:
            binary = Path(temp)/'kernel'
            source = FAKE.replace("'marker':18446744073709551615", "'positions':[[0.45,0.0],[-0.45,0.0],[{'parameter':'width','scale':0.45},0.0],[{'parameter':'width','scale':-0.45},0.0]],'marker':18446744073709551615")
            binary.write_text(source)
            binary.chmod(0o755)
            with Client(binary) as client:
                doc = ProgramSourceDocument(client)
                patches = [dict(step='body',path=['action','positions',None,0],expected=0.45,value=0.55,count=1),
                           dict(step='body',path=['action','positions',None,0,'scale'],expected=0.45,value=0.55,count=1)]
                result = doc.edit_steps(patches)
                positions = result['request']['commands'][0]['program']['steps'][0]['action']['positions']
                self.assertEqual(positions, [[0.55,0.0],[-0.45,0.0],[{'parameter':'width','scale':0.55},0.0],[{'parameter':'width','scale':-0.45},0.0]])
                for bad in (dict(patches[0],count=2), dict(patches[0],expected=45),
                            dict(patches[0],path=['action',None,'positions',None,0])):
                    with self.assertRaises(ValueError):
                        doc.edit_steps([bad])

    def test_lossless_numbers_and_strict_guard_types(self):
        with tempfile.TemporaryDirectory() as temp:
            binary=Path(temp)/'kernel'
            binary.write_text(FAKE)
            binary.chmod(0o755)
            with Client(binary) as client:
                doc=ProgramSourceDocument(client)
                with self.assertRaises(ValueError):
                    doc.edit_step('body',['action','marker'],expected=float(2**64-1),value=1)
                result=doc.edit_step('body',['action','marker'],expected=2**64-1,value=2**64-2)
                request=result['request']
                self.assertEqual(request['expected_revision'],9007199254740993)
                self.assertEqual(request['commands'][0]['program']['steps'][0]['action']['marker'],2**64-2)
                with self.assertRaises(ValueError):
                    doc.edit_step('body',['action','signed'],expected=0.0,value=1.0)
                signed=doc.edit_step('body',['action','signed'],expected=-0.0,value=0.0)
                self.assertEqual(math.copysign(1,signed['request']['commands'][0]['program']['steps'][0]['action']['signed']),1)
                ordinary=dict(step='body',path=['action','size',0],expected=2.0,value=3.0)
                with self.assertRaisesRegex(ValueError,'128'):
                    doc.edit_steps([ordinary]*129)
                with self.assertRaisesRegex(ValueError,'32'):
                    doc.edit_step('body',['action']+['nested']*32,expected=2.,value=3.)
                with self.assertRaisesRegex(ValueError,'1 MiB'):
                    doc.edit_step('body',['action','size',0],expected=2.,value='x'*MAX_REQUEST_BYTES)
                deep=0
                for _ in range(1000):
                    deep=[deep]
                with self.assertRaisesRegex(ValueError,'depth'):
                    doc.edit_step('body',['action','size',0],expected=2.,value=deep)
                for value in (float('nan'),float('inf'),{1:'bad'}):
                    with self.assertRaises(ValueError):
                        doc.edit_step('body',['action','size',0],expected=2.0,value=value)
                with self.assertRaises(ValueError):
                    doc.edit_step('body',['action','size',0],expected=2,value=3)


class InputTests(unittest.TestCase):
    def test_cli_delegates_public_workflow(self):
        self.assertIn('patch_source', mesh.__all__)
        with tempfile.TemporaryDirectory() as temp:
            paths = [Path(temp)/name for name in ('patch.json', 'checks.json', 'export.json')]
            values = [[], {'components': 1}, {'panels': {'tolerance': 1e-6}}]
            for path, value in zip(paths, values):
                path.write_text(json.dumps(value))
            result = {'paths': {'native': 'delivery/native'}, 'changed_field_count': 0}
            captured = io.StringIO()
            with patch('mold._legacy.mesh_source_edit.patch_source', return_value=result) as workflow, redirect_stdout(captured):
                self.assertEqual(main(['patch', '--source', 'source.json', '--patch', str(paths[0]),
                                       '--checks', str(paths[1]), '--export-checks', str(paths[2]),
                                       '--out', 'delivery', '--reference', '--verify-reopen', '--receipt']), 0)
            workflow.assert_called_once_with(Path('source.json'), [], binary=Path('target/release/mesh-cli'),
                                             out=Path('delivery'), reference=True, verify=True, receipt=True,
                                             checks=values[1], export_checks=values[2])
            self.assertEqual(captured.getvalue(), json.dumps(result) + '\n')
            with patch('mold._legacy.mesh_source_edit.patch_source', side_effect=ValueError('guard mismatch')), redirect_stderr(io.StringIO()) as error:
                self.assertEqual(main(['patch', '--source', 'source.json', '--patch', str(paths[0])]), 1)
            self.assertEqual(json.loads(error.getvalue()),
                             {'ok': False, 'error_type': 'ValueError', 'error': 'guard mismatch'})

    def test_bounded_file_and_stdin_and_hostile_nesting(self):
        with tempfile.TemporaryDirectory() as temp:
            path=Path(temp)/'patch.json'
            path.write_bytes(b' '*MAX_REQUEST_BYTES)
            with self.assertRaisesRegex(ValueError,'1 MiB'):
                _read(path)
            path.write_text('['*1000+'0'+']'*1000)
            with self.assertRaisesRegex(ValueError,'depth'):
                _read(path)
            for literal in ('1e-9999', '-1e-9999'):
                path.write_text('[{"expected":' + literal + '}]')
                with self.assertRaisesRegex(ValueError, 'underflows'):
                    _read(path)
            path.write_text('[-0.0,0e-9999]')
            self.assertEqual(math.copysign(1, _read(path)[0]), -1)
            path.write_text('{"key":1,"key":2}')
            with self.assertRaisesRegex(ValueError,'Duplicate'):
                _read(path)
            text=json.dumps({'note':'['*1000+'"\\x'})
            path.write_text(text)
            self.assertEqual(_read(path),json.loads(text))
            with patch('sys.stdin',io.StringIO(' '*MAX_REQUEST_BYTES)):
                with self.assertRaisesRegex(ValueError,'1 MiB'):
                    _read('-')
            with patch('sys.stdin',io.StringIO('['*1000+'0'+']'*1000)):
                with self.assertRaisesRegex(ValueError,'depth'):
                    _read('-')


if __name__=='__main__':
    unittest.main()
