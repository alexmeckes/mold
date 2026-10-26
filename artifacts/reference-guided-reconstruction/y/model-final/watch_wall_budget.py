import json,os,signal,subprocess,time
from pathlib import Path
pid=10381
folder=Path('artifacts/local/reconstruction-y-coupled-probe-20261026')
while True:
    try:
        command=subprocess.check_output(['ps','-o','command=','-p',str(pid)],text=True).strip()
        raw=subprocess.check_output(['ps','-o','etime=','-p',str(pid)],text=True).strip()
    except subprocess.CalledProcessError:
        break
    if 'reconstruction-coupled-build-20261026/precise_reconstruction_probe' not in command or 'reconstruction-y-coupled-probe-20261026/config.json' not in command:
        break
    parts=list(map(int,raw.split(':')))
    elapsed=sum(v*60**i for i,v in enumerate(reversed(parts)))
    remaining=1800-elapsed
    if remaining<=0:
        os.kill(pid,signal.SIGTERM)
        (folder/'wall-timeout.json').write_text(json.dumps(dict(status='timed_out',stage='model_probe_without_response',observed_cage_file=(folder/'cage.mesh.json').exists(),observed_cc1_file=(folder/'cc1.mesh.json').exists(),wall_budget_seconds=1800,observed_elapsed_seconds=elapsed,process_id=pid,signal='SIGTERM',candidate_gate='unexecuted',published=False,geometry_conclusion='none; execution window exhausted without a model response',controls_and_bounds_unchanged=True),indent=2)+'\n')
        break
    time.sleep(min(30,remaining))
