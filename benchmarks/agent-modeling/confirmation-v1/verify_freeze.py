#!/usr/bin/env python3
"""Verify the private confirmation package and retained grader dependencies."""
import hashlib
import json
from pathlib import Path

root=Path(__file__).resolve().parents[3]
manifest=json.loads((Path(__file__).parent/'freeze.json').read_text())
entries=manifest['sha256']
actual=hashlib.sha256(json.dumps(entries,sort_keys=True,separators=(',',':')).encode()).hexdigest()
if actual!=manifest['freeze_hash']: raise SystemExit('manifest aggregate hash mismatch')
for name,expected in entries.items():
    if hashlib.sha256((root/name).read_bytes()).hexdigest()!=expected:
        raise SystemExit('frozen file mismatch: '+name)
print(json.dumps({'passed':True,'freeze_hash':actual,'files':len(entries)}))
