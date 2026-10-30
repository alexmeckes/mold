#!/usr/bin/env python3
"""Retain compact auditable rounded evidence and decoded-GLB visualizations.

Run from the workspace root only after final verification and checks finish.
This writes a new output directory and never prunes source evidence.
"""
import argparse
import hashlib
import json
import math
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile

ROOT=Path.cwd()
sys.path.insert(0,str(ROOT/'scripts'))
from verify_precise_surface_solids import glb_triangles


def digest(path):
    h=hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda:stream.read(1024*1024),b''):h.update(block)
    return h.hexdigest()


def save(path,value):path.write_text(json.dumps(value,indent=2)+'\n')


def viewer(template,glb_path,destination,label):
    triangles=glb_triangles(glb_path)
    positions=[p for triangle in triangles for p in triangle]
    indices=[[3*i+j for j in range(3)] for i in range(len(triangles))]
    normals=[]
    for a,b,c in triangles:
        u=[y-x for x,y in zip(a,b)];v=[y-x for x,y in zip(a,c)]
        n=[u[1]*v[2]-u[2]*v[1],u[2]*v[0]-u[0]*v[2],u[0]*v[1]-u[1]*v[0]]
        size=math.sqrt(sum(x*x for x in n));assert size>0
        normals.append([[x/size for x in n]]*3)
    data=dict(document='decoded-glb-visualization',revision=1 if label=='baseline' else 2,
        backend='wgpu recipe construction + CPU logical planning/validation · decoded GLB visualization',
        positions=positions,triangles=indices,triangle_faces=list(range(len(triangles))),corner_normals=normals,
        faces=[dict(id=i,vertex_count=3,hole_count=0,material=3,shading='flat') for i in range(len(triangles))],
        edges=[pair for t in indices for pair in [[t[0],t[1]],[t[1],t[2]],[t[2],t[0]]]],edge_count=3*len(triangles))
    source=template.read_text()
    source=re.sub(r'(<script type="application/json" id="mesh-data">).*?(</script>)',
                  lambda m:m.group(1)+json.dumps(data,separators=(',',':'))+m.group(2),source,flags=re.S)
    source=source.replace('Precise enclosure · baseline','Precise rounded enclosure · '+label)
    destination.write_text(source)
    return dict(source_glb_sha256=digest(glb_path),viewer_sha256=digest(destination),
                template_sha256=digest(template),decoded_triangles=len(triangles))


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--workflow',type=Path,required=True)
    p.add_argument('--review-directory',type=Path,help='coordinating-agent reviewed images/provenance directory')
    p.add_argument('--audit-directory',action='append',default=[],help='LABEL=PATH of finished raw evidence')
    p.add_argument('--out',type=Path,required=True)
    args=p.parse_args()
    workflow=args.workflow.resolve();out=args.out.resolve()
    summary=json.loads((workflow/'summary.json').read_text())
    assert summary['status']=='passed' and summary['acceptance_complete']
    assert summary['exact_cpu_gpu_mesh_outputs_source_glb_requests']
    out.mkdir(parents=True,exist_ok=False)
    shutil.copyfile(Path(__file__).resolve(),out/'package_evidence.py')
    save(out/'packaging-invocation.json',dict(invocation=sys.argv,workflow=str(workflow),
         helper_sha256=digest(Path(__file__).resolve()),retained_sources_unchanged=True))
    viewers=out/'viewers';viewers.mkdir()
    template=ROOT/'artifacts/precise-solid-detailing/baseline-viewer.html'
    provenance=dict(scope='software static preview and HTML of independently decoded actual-GPU GLB triangles',
                    static_export_review='pending coordinating-agent review',browser_visual_acceptance='unexecuted',
                    material_uv_acceptance='not evaluated by this illustrative preview',stages={})
    for stage in ('baseline','changed'):
        glb=workflow/'gpu/enclosure'/stage/'detail.glb'
        provenance['stages'][stage]=viewer(template,glb,out/(stage+'-viewer.html'),stage)
        provenance['stages'][stage]['authored_camera_input_sha256']=digest(workflow/'gpu/enclosure'/stage/'authored.json')
    renderer=ROOT/'artifacts/precise-solid-detailing/viewers/render_export_preview.py'
    shutil.copyfile(renderer,viewers/'render_export_preview.py')
    image=viewers/'enclosure-preview.png'
    subprocess.run([sys.executable,str(renderer),'--glb-dir',str(workflow/'gpu/enclosure'),
                    '--out',str(image)],cwd=ROOT,check=True)
    provenance.update(renderer_sha256=digest(renderer),preview_sha256=digest(image),
                      explicit_input_and_fresh_output_args=True,optional_preview_dependencies=['numpy','Pillow'])
    if args.review_directory:
        reviewed=args.review_directory.resolve()
        review=json.loads((reviewed/'rounded-visual-provenance.json').read_text())
        assert review['cleaned_renderer_fresh_rerender_byte_identical']
        assert review['fullview_png_sha256']==digest(image)
        for stage in ('baseline','changed'):
            assert review['source_glb_sha256'][stage]==provenance['stages'][stage]['source_glb_sha256']
            assert review['authored_camera_input_sha256'][stage]==provenance['stages'][stage]['authored_camera_input_sha256']
        assert review['closeup_renderer_sha256']==digest(reviewed/'render_rounded_closeups.py')
        assert review['closeup_png_sha256']==digest(reviewed/'rounded-detail-closeups-final.png')
        shutil.copyfile(reviewed/'render_rounded_closeups.py',viewers/'render_rounded_closeups.py')
        shutil.copyfile(reviewed/'rounded-detail-closeups-final.png',viewers/'rounded-detail-closeups.png')
        shutil.copyfile(reviewed/'rounded-visual-provenance.json',viewers/'review-provenance.json')
        provenance.update(static_export_review=review['static_export_review'],closeup_review=review,
                          fullview_reviewed_image_fresh_rerender_byte_identical=True)
    save(viewers/'provenance.json',provenance)
    for name in ('summary.json','metadata.json'):shutil.copyfile(workflow/name,out/name)
    inputs={'final':workflow}
    for value in args.audit_directory:
        label,path=value.split('=',1)
        assert re.fullmatch('[a-zA-Z0-9_-]+',label) and label not in inputs
        inputs[label]=Path(path).resolve()
    shutil.copyfile(workflow/'source-overlay/manifest.json',out/'source-overlay-manifest.json')
    checks=out/'checks';checks.mkdir()
    if 'checks' in inputs:
        for source in inputs['checks'].iterdir():
            if source.is_file() and source.suffix in ('.json','.log','.txt'):
                shutil.copyfile(source,checks/source.name)
    if 'example' in inputs:
        shutil.copyfile(inputs['example']/'report.json',out/'example-report.json')
    if 'preflight' in inputs:
        attempts=out/'attempts';attempts.mkdir()
        shutil.copyfile(inputs['preflight']/'diagnostic-classification.json',attempts/'reference-preflight.json')
    members={};archive=out/'workflow-evidence.tar.gz'
    with tarfile.open(archive,'w:gz',compresslevel=6) as tar:
        for label,folder in inputs.items():
            assert folder.is_dir()
            for path in sorted(folder.rglob('*')):
                if not path.is_file():continue
                assert not path.is_symlink()
                # Native executable copies are never part of this evidence bundle.
                with path.open('rb') as stream:magic=stream.read(4)
                assert magic not in (b'\x7fELF',b'\xcf\xfa\xed\xfe',b'\xfe\xed\xfa\xcf',b'\xca\xfe\xba\xbe'),path
                name=label+'/'+path.relative_to(folder).as_posix()
                members[name]=dict(sha256=digest(path),bytes=path.stat().st_size)
                tar.add(path,arcname=name,recursive=False)
    # Verify every archived member against original uncompressed bytes before pruning is considered.
    with tarfile.open(archive,'r:gz') as tar:
        actual={}
        for member in tar:
            if not member.isfile() and not member.islnk():continue
            h=hashlib.sha256();size=0
            stream=tar.extractfile(member)
            for block in iter(lambda:stream.read(1024*1024),b''):h.update(block);size+=len(block)
            actual[member.name]=dict(sha256=h.hexdigest(),bytes=size)
    assert actual==members
    save(out/'archive-index.json',dict(archive=archive.name,archive_sha256=digest(archive),archive_bytes=archive.stat().st_size,
         verified_uncompressed_members=True,source_directories={k:str(v) for k,v in inputs.items()},members=members,
         raw_sources_pruned=False,binary_copies_retained=False))
    print(json.dumps(dict(out=str(out),archive_bytes=archive.stat().st_size,members=len(members))))


if __name__=='__main__':main()
