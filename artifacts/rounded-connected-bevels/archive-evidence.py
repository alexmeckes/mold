#!/usr/bin/env python3
"""Losslessly archive large JSON evidence, preserving every local original.

Run once after verification. The manifest records raw and compressed hashes;
gzip -dk PATH.json.gz restores a missing original without overwriting one.
"""
import argparse
import gzip
import hashlib
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent


def digest(data):
    return hashlib.sha256(data).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--minimum-mib', type=int, default=8)
    args = parser.parse_args()
    manifest = HERE/'verified/archive-manifest.json'
    ignore = HERE/'.gitignore'
    if manifest.exists() or ignore.exists():
        raise SystemExit('Archive packaging already exists; do not overwrite evidence')
    files = []
    for path in sorted((HERE/'verified').rglob('*.json')):
        if path.stat().st_size < args.minimum_mib*1024*1024:
            continue
        raw = path.read_bytes()
        packed = gzip.compress(raw, compresslevel=9, mtime=0)
        assert gzip.decompress(packed) == raw
        archive = path.with_suffix('.json.gz')
        with archive.open('xb') as output:
            output.write(packed)
        files.append(dict(raw=str(path.relative_to(HERE)),
            archive=str(archive.relative_to(HERE)), bytes=len(raw),
            archived_bytes=len(packed), sha256=digest(raw),
            archive_sha256=digest(packed)))
    with manifest.open('x') as output:
        json.dump(dict(status='pass', lossless_roundtrip=True, files=files), output, indent=2)
        output.write('\n')
    # Exact file entries only: original evidence remains locally available, and
    # every excluded byte is retained in its verified, versioned gzip archive.
    with ignore.open('x') as output:
        output.write('# Raw originals retained locally; lossless archives and hashes are versioned.\n')
        output.writelines('/'+entry['raw']+'\n' for entry in files)
    print(json.dumps(dict(files=len(files), raw_bytes=sum(f['bytes'] for f in files),
        archived_bytes=sum(f['archived_bytes'] for f in files))))


if __name__ == '__main__':
    main()
