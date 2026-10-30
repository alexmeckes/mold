#!/usr/bin/env python3
"""Archive completed rounded milestone check evidence without deleting inputs."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import sys
import tarfile


def sha(path):
    h=hashlib.sha256()
    with path.open('rb') as f:
        for block in iter(lambda:f.read(1024*1024),b''):h.update(block)
    return h.hexdigest()


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--checks',type=Path,required=True)
    p.add_argument('--out',type=Path,required=True)
    a=p.parse_args();source=a.checks.resolve();out=a.out.resolve()
    terminal=json.loads((source/'workspace-tests-complete.json').read_text())
    assert terminal['returncode']==0,'full workspace must finish successfully before check archiving'
    archive=out/'check-evidence.tar.gz';assert not archive.exists()
    members={}
    with tarfile.open(archive,'x:gz',compresslevel=6) as tar:
        for path in sorted(source.rglob('*')):
            if not path.is_file():continue
            assert not path.is_symlink()
            with path.open('rb') as f:magic=f.read(4)
            assert magic not in (b'\x7fELF',b'\xcf\xfa\xed\xfe',b'\xfe\xed\xfa\xcf',b'\xca\xfe\xba\xbe'),path
            name='checks/'+path.relative_to(source).as_posix()
            members[name]=dict(sha256=sha(path),bytes=path.stat().st_size)
            tar.add(path,arcname=name,recursive=False)
    actual={}
    with tarfile.open(archive,'r:gz') as tar:
        for member in tar:
            if not member.isfile() and not member.islnk():continue
            h=hashlib.sha256();size=0;f=tar.extractfile(member)
            for block in iter(lambda:f.read(1024*1024),b''):h.update(block);size+=len(block)
            actual[member.name]=dict(sha256=h.hexdigest(),bytes=size)
    assert actual==members
    for path in source.iterdir():
        if path.is_file() and path.suffix in ('.json','.log','.txt'):
            shutil.copyfile(path,out/'checks'/path.name)
    shutil.copyfile(Path(__file__).resolve(),out/'archive_checks.py')
    result=dict(archive=archive.name,archive_sha256=sha(archive),archive_bytes=archive.stat().st_size,
                source_directory=str(source),members=members,verified_uncompressed_members=True,
                raw_sources_pruned=False,invocation=sys.argv,helper_sha256=sha(Path(__file__).resolve()))
    (out/'check-archive-index.json').write_text(json.dumps(result,indent=2)+'\n')
    print(json.dumps(dict(archive_bytes=result['archive_bytes'],members=len(members),status='verified')))


if __name__=='__main__':main()
