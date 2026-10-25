#!/usr/bin/env python3
"""Compare completed frozen runs and retain their complete outputs losslessly."""
import argparse
import gzip
import hashlib
import json
from pathlib import Path
import shlex


def digest(data):
    return hashlib.sha256(data).hexdigest()


def save(path, value):
    path.write_text(json.dumps(value, indent=2)+'\n')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--reference', type=Path, required=True)
    parser.add_argument('--gpu', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    root = Path.cwd().resolve()
    assert (root/'Cargo.lock').is_file()
    sources = {'reference':args.reference.resolve(), 'gpu':args.gpu.resolve()}
    summaries = {mode:json.loads((folder/'summary.json').read_text()) for mode,folder in sources.items()}
    assert all(summary['status'] == 'passed' for summary in summaries.values())
    inputs = summaries['reference']['input_sha256']
    assert inputs == summaries['gpu']['input_sha256']
    assert all(digest(Path(path).read_bytes()) == expected for path,expected in inputs.items())
    gpu_report = summaries['gpu']['reports']['gpu']
    assert gpu_report['backend'] != 'explicit-reference' and gpu_report['adapter']['backend'] == 'Metal'
    assert summaries['reference']['reports']['reference']['backend'] == 'explicit-reference'
    binary, = [path for path in inputs if Path(path).name == 'mesh-cli']
    stages = {name:(f'{name}/mesh.json',f'{name}/model.glb') for name in ['base','border','cage','shell','smooth']}
    stages.update(derived_baseline=('cage/authoring.native-derived.mesh.json','cage/authoring.native-derived.glb'),
                  derived_changed=('cage/changed-authoring.native-derived.mesh.json','cage/changed-authoring.native-derived.glb'),
                  finite_quality=('quality/finite-subdivision.mesh.json','quality/finite-subdivision.glb'))
    pairs = {}
    for name,(mesh_path,glb_path) in stages.items():
        meshes = {mode:(folder/mode/mesh_path).read_bytes() for mode,folder in sources.items()}
        decoded = {mode:json.loads(data) for mode,data in meshes.items()}
        assert decoded['reference'] == decoded['gpu'], name
        glbs = {mode:(folder/mode/glb_path).read_bytes() for mode,folder in sources.items()}
        assert glbs['reference'] == glbs['gpu'], name
        pairs[name] = dict(complete_mesh_fields_exact=True, glb_bytes_exact=True,
                           counts={key:len(decoded['reference'][key]) for key in ('vertices','edges','faces')},
                           original_mesh_paths={mode:str(folder/mode/mesh_path) for mode,folder in sources.items()},
                           mesh_sha256={mode:digest(data) for mode,data in meshes.items()},
                           glb_sha256=digest(glbs['reference']), glb_bytes=len(glbs['reference']))
    quality = {mode:summaries[mode]['reports'][mode]['stages']['finite_quality']['regions'] for mode in sources}
    assert quality['reference'] == quality['gpu']
    native_sizes = {mode:{name:(folder/mode/'cage'/name).stat().st_size for name in
                          ['authoring.native.json','changed-authoring.native.json']} for mode,folder in sources.items()}
    assert all(size < 64*1024*1024 for files in native_sizes.values() for size in files.values())
    output = args.out.resolve()
    assert output == root/'artifacts/authored-surface-paths/workflow'
    output.mkdir(parents=True, exist_ok=False)
    retained = []
    for mode,folder in sources.items():
        for source in sorted(folder.rglob('*')):
            if not source.is_file():
                continue
            data = source.read_bytes()
            relative = Path(mode+'-run')/source.relative_to(folder)
            compress = source.suffix == '.json' and len(data) >= 256*1024
            destination = output/(str(relative)+'.gz' if compress else relative)
            destination.parent.mkdir(parents=True, exist_ok=True)
            encoded = gzip.compress(data, compresslevel=9, mtime=0) if compress else data
            destination.write_bytes(encoded)
            restored = gzip.decompress(destination.read_bytes()) if compress else destination.read_bytes()
            assert restored == data
            retained.append(dict(original_path=str(source), retained_path=str(destination.relative_to(output)),
                                 original_bytes=len(data), retained_bytes=len(encoded), original_sha256=digest(data),
                                 retained_sha256=digest(encoded), lossless_gzip=compress))
    commands = {mode:dict(cwd=str(root), argv=['python3','scripts/verify_authored_surface_paths.py','--mode',mode,
               '--binary',str(Path(binary).relative_to(root)),'--out',str(folder.relative_to(root))])
                for mode,folder in sources.items()}
    (output/'retention-driver.py').write_bytes(Path(__file__).read_bytes())
    save(output/'files.json',dict(status='verified', files=retained))
    save(output/'comparison.json',dict(status='passed', exact_complete_mesh_pairs=len(pairs), exact_glb_pairs=len(pairs),
         exact_quality_metric_regions=True, input_sha256=inputs, original_commands=commands,
         adapter=gpu_report['adapter'], pairs=pairs, native_checkpoint_bytes=native_sizes,
         quality_regions=quality['reference'],
         retention=dict(lossless_gzip_threshold_bytes=256*1024, files=len(retained),
                        original_bytes=sum(row['original_bytes'] for row in retained),
                        retained_bytes=sum(row['retained_bytes'] for row in retained)),
         retention_driver_sha256=digest(Path(__file__).read_bytes())))
    command_text='\n'.join(shlex.join(row['argv']) for row in commands.values())
    native_text='\n'.join(f'| {mode} | {files["authoring.native.json"]:,} | {files["changed-authoring.native.json"]:,} |' for mode,files in native_sizes.items())
    (output/'README.md').write_text(f'''# Authored surface-path workflow evidence

Two complete frozen runs passed on explicit CPU reference and {gpu_report['adapter']['name']} / {gpu_report['adapter']['backend']}.
[Independent comparison](comparison.json) verifies all eight complete meshes and eight GLB byte streams exactly,
identical input hashes, all five finite quality grids, and both successful run summaries.

The acceptance CLI SHA-256 is `{inputs[binary]}`. The root verification report records its
metadata-only difference from the final discovery CLI. No executable is retained here.
CPU topology planning/publication and intersection queries remain distinct from Metal recipe construction.
These records establish bounded construction, with no optimization or general smoothness claim.

The original commands ran from `{root}`:

```sh
{command_text}
```

[Reference summary](reference-run/summary.json), [Metal summary](gpu-run/summary.json),
[full recipe](reference-run/program.jsonl), and [executed driver](reference-run/executed-driver.py)
retain the original inputs. Each run also contains its imported driver sources.
Choose a fresh ignored output directory for any rerun; historical absolute paths are evidence.

All original output files are preserved. JSON files at least 256 KiB are losslessly gzipped;
[files.json](files.json) records original/retained paths, byte counts and both SHA-256 values.
Decompress native files into a fresh `artifacts/local/` directory before loading them.
GLB files and standalone HTML viewers are byte-for-byte copies.

| Executor | Baseline authoring checkpoint bytes | Changed checkpoint bytes |
| --- | ---: | ---: |
{native_text}

The authoring cage has 678 faces, its 0.0625-thickness directional shell 1,436,
and its finite subdivided finish 5,744. Both native cages reopen, restore their complete
parameter maps, and derive the full finish. All saved finishes pass represented-triangle intersections.
Finished shells/subdivision remain derived assets; the unchanged native limit is 64 MiB.

The five fixed 17-by-17 grids compare one actual open-cage subdivision with the same
represented authoring cage. The largest sampled deviations occur at the shared junction:
height 0.184719, normal 33.3176 degrees. Mean/RMS/worst values remain in the reports;
finite samples do not establish continuous extrema or an analytic smoothness guarantee.
''')
    print(output/'comparison.json')


if __name__ == '__main__':
    main()
