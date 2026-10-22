#!/usr/bin/env python3
"""Losslessly archive this milestone's repeated protocol logs; retain raw copies locally."""
import argparse
import gzip
import hashlib
import json
from pathlib import Path
import shutil

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--directory', type=Path, required=True)
parser.add_argument('--raw-out', type=Path, required=True)
args = parser.parse_args()
manifest = args.directory/'protocol-archives.json'
if manifest.exists():
    raise SystemExit('Archive manifest already exists; refusing overwrite')
paths = sorted(args.directory.glob('*/protocol.json'))
if not paths or any(p.with_suffix('.json.gz').exists() for p in paths):
    raise SystemExit('Expected fresh unarchived protocol logs')
args.raw_out.mkdir(parents=True, exist_ok=False)
entries = []
for path in paths:
    raw = path.read_bytes()
    packed = gzip.compress(raw, mtime=0)
    assert gzip.decompress(packed) == raw
    json.loads(raw)
    target = path.with_suffix('.json.gz')
    with target.open('xb') as out:
        out.write(packed)
    relative = path.relative_to(args.directory)
    backup = args.raw_out/relative
    backup.parent.mkdir(parents=True, exist_ok=True)
    shutil.move(str(path), str(backup))
    entries.append(dict(path=str(relative), archive=str(target.relative_to(args.directory)),
                        raw_bytes=len(raw), gzip_bytes=len(packed),
                        raw_sha256=hashlib.sha256(raw).hexdigest(),
                        gzip_sha256=hashlib.sha256(packed).hexdigest(), exact_roundtrip=True))
manifest.write_text(json.dumps(dict(status='pass', entries=entries), indent=2)+'\n')
print(f'Archived {len(entries)} logs; exact raw copies retained at {args.raw_out}')
