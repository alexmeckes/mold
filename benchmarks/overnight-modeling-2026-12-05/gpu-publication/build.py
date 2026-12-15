"""Link this isolated fixture controller to exactly the active mesh-cli release artifacts."""
import json,os,subprocess,sys
from pathlib import Path
out=Path(sys.argv[1])
if out.exists(): raise SystemExit('use a fresh binary path')
env=dict(os.environ,CARGO_PROFILE_RELEASE_LTO='off')
r=subprocess.run(['cargo','build','--release','--locked','-p','mesh-cli','--message-format=json'],
                 check=True,stdout=subprocess.PIPE,env=env,text=True)
libs={}
for line in r.stdout.splitlines():
    a=json.loads(line)
    if a.get('reason')=='compiler-artifact':
        name=a['target']['name']
        if name in ('mesh_gpu','mesh_model','serde_json'):
            for f in a['filenames']:
                if f.endswith('.rlib'): libs[name]=f
assert set(libs)=={'mesh_gpu','mesh_model','serde_json'}
cmd=['rustc','--edition','2024','-C','opt-level=3','-L','dependency=target/release/deps']
for n,file in libs.items(): cmd += ['--extern',n+'='+file]
subprocess.run(cmd+[str(Path(__file__).with_name('publish.rs')),'-o',str(out)],check=True)
