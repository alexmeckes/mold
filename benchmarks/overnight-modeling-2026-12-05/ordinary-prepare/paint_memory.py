"""Process peak memory for a full material edit on the current-format smoothed head."""
import argparse, hashlib, json, re, statistics, sys
from pathlib import Path
from paint_head import HEAD, COUNT, paint

sys.path.insert(0,'benchmarks/overnight-modeling-2026-12-05/native-ledger')
from measure_memory import protocol

def main(args):
    args.out.mkdir(parents=True,exist_ok=False)
    bins=[args.baseline.resolve(),args.candidate.resolve()]
    current=(args.out/'seed.native.json').resolve()
    load=lambda p: dict(command='load',expected_revision=0,path=str(p),detail='compact')
    protocol(bins[0],[load(HEAD.resolve()),dict(command='save_current',path=str(current))])
    payload=json.loads(current.read_bytes())['payload']
    rows=[load(current),dict(command='apply',expected_revision=payload['revision'],request_id='paint',commands=paint(COUNT),detail='compact'),
          dict(command='get_mesh'),dict(command='inspect',detail='compact')]
    samples=[[],[]]; expected=None
    for i in range(args.pairs):
        for side in ([0,1] if i%2==0 else [1,0]):
            out,_,metrics=protocol(bins[side],rows,True)
            got=hashlib.sha256(out).hexdigest()
            if expected is None: expected=got
            assert expected==got
            match=re.search(r'(\d+)\s+maximum resident set size',metrics)
            assert match,metrics
            samples[side].append(int(match.group(1)))
    (args.out/'summary.json').write_text(json.dumps(dict(
        scope='New reference CLI process: current-format load, material edit, complete head mesh and compact inspection.',
        pairs=args.pairs,rss_bytes=samples,median_rss_bytes=list(map(statistics.median,samples)),
        responses_sha256=expected,source_sha256=hashlib.sha256(current.read_bytes()).hexdigest(),
        releases_sha256=[hashlib.sha256(b.read_bytes()).hexdigest() for b in bins]),indent=2)+'\n')

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    for name in ('baseline','candidate','out'):p.add_argument('--'+name,type=Path,required=True)
    p.add_argument('--pairs',type=int,default=5)
    main(p.parse_args())
