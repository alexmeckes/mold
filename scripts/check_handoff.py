#!/usr/bin/env python3
"""Check an explicit OBJ handoff, retain full evidence, and seal only a passing delivery."""
import argparse
from contextlib import ExitStack
import hashlib
import json
import os
from pathlib import Path
import sys

SDK = Path(__file__).resolve().parents[1] / 'sdk/python'
if SDK.is_dir():
    sys.path.insert(0, str(SDK))
from mold._legacy.mesh_handoff import check_handoff, _specification
from mold._legacy.mesh_measure import read_check_spec
import seal_delivery


def run(directory, spec_name, report_name='handoff-report.json', manifest='SHA256SUMS'):
    directory = Path(directory).resolve(strict=True)
    for name in (spec_name, report_name, manifest):
        seal_delivery.basename(name)
    if len({spec_name, report_name, manifest}) != 3:
        raise ValueError('Specification, report and manifest names must be distinct')
    for name in (report_name, manifest):
        if os.path.lexists(directory / name):
            raise FileExistsError('Output already exists: ' + name)
    with ExitStack() as stack:
        spec_path = directory / spec_name
        spec_fd = seal_delivery.open_regular(stack, spec_path)
        spec_snapshot = seal_delivery.snapshot(seal_delivery.checked(spec_fd, spec_path))
        spec_hash = seal_delivery.digest(spec_fd, spec_path)
        specification = _specification(read_check_spec(spec_path, strict_numbers=True))
        names = list(dict.fromkeys(specification['files'] + [spec_name]))
        if report_name in names or manifest in names:
            raise ValueError('Report and manifest must not name input files')
        # The sealer's exact preflight rejects directories, symlinks and hardlinks
        # before geometry checks. Keep original descriptors for the final guard.
        originals = []
        for name in names:
            path = directory / name
            fd = seal_delivery.open_regular(stack, path)
            originals.append((path, fd, seal_delivery.snapshot(seal_delivery.checked(fd, path)),
                              seal_delivery.digest(fd, path)))
        if (seal_delivery.snapshot(seal_delivery.checked(spec_fd, spec_path)) != spec_snapshot
                or seal_delivery.digest(spec_fd, spec_path) != spec_hash):
            raise ValueError('Specification changed while reading')
        report = check_handoff(directory, specification)
        report['specification_file'] = {'name': spec_name, 'sha256': spec_hash}
        failures = []
        for path, fd, before, digest in originals:
            try:
                if (seal_delivery.snapshot(seal_delivery.checked(fd, path)) != before
                        or seal_delivery.digest(fd, path) != digest):
                    raise ValueError('Input changed during checks: ' + path.name)
                if path.name in report['files'] and report['files'][path.name]['sha256'] != digest:
                    raise ValueError('Input changed before checks: ' + path.name)
            except (OSError, ValueError) as error:
                failures.append({'file': path.name, 'error': str(error)})
        report['checks']['cli_input_integrity'] = {'ok': not failures, 'failures': failures}
        report['ok'] = report['ok'] and not failures
        # Exclusive creation preserves every input and any existing output.
        report_bytes = (json.dumps(report, indent=2, allow_nan=False) + '\n').encode('utf-8')
        expected_hashes = {path.name: digest for path, _, _, digest in originals}
        expected_hashes[report_name] = hashlib.sha256(report_bytes).hexdigest()
        with (directory / report_name).open('xb') as stream:
            stream.write(report_bytes)
        if not report['ok']:
            return {'ok': False, 'report': report_name, 'sealed': False}
        sealed = names + [report_name]
        seal_delivery.seal(directory, sealed, manifest, expected_hashes=expected_hashes)
        seal_delivery.seal(directory, sealed, manifest, verify=True, expected_hashes=expected_hashes)
        return {'ok': True, 'report': report_name, 'sealed': True,
                'manifest': manifest, 'files': sealed}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--directory', required=True)
    parser.add_argument('--spec', required=True, help='Sibling JSON specification basename (at most 64 KiB)')
    parser.add_argument('--report', default='handoff-report.json', help='New report sibling basename')
    parser.add_argument('--manifest', default='SHA256SUMS', help='New seal manifest sibling basename')
    args = parser.parse_args(argv)
    try:
        result = run(args.directory, args.spec, args.report, args.manifest)
    except (OSError, ValueError, RuntimeError, TypeError) as error:
        print(json.dumps({'ok': False, 'error_type': type(error).__name__, 'error': str(error)}), file=sys.stderr)
        return 1
    print(json.dumps(result, allow_nan=False))
    return 0 if result['ok'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
