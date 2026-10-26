#!/usr/bin/env python3
"""Frozen independent drafted, stepped and hollow profile construction oracle."""
import argparse
import copy
import json
import math
from pathlib import Path

from check import Client, ROOT, fresh_output, save
from verify_core_primitive_composition import build, sha256
from verify_connected_bevels import canonical_mesh
from verify_planar_offset_modeling import audit, compare_points, fields, loops, signed_area

FIXTURES = ROOT / 'docs/examples/profile-solid-construction'
TOLERANCE = 2e-6
STATIONS = [(0., 0.), (3., .375), (3., .625), (3.5, .625)]


def rings(offset, height):
    """Explicit intersections of axis-aligned source supporting lines."""
    d = offset
    outer = [(-d,-d),(12+d,-d),(12+d,8+d),(8+d,8+d),(8+d,10+d),(-d,10+d)]
    slot = [(3+d,3+d),(3+d,5-d),(6-d,5-d),(6-d,3+d)]
    return [[x,y,height] for x,y in outer], [[x,y,height] for x,y in slot]


def section_area(offset):
    return 106 + 54 * offset


def integral(stations, low=0.):
    """Analytic integral of affine section area; zero-height ledges add no volume."""
    volume = 0.
    for (z0,d0),(z1,d1) in zip(stations,stations[1:]):
        if z1 <= low or z0 == z1:
            continue
        start = max(z0,low)
        ds = d0+(d1-d0)*(start-z0)/(z1-z0)
        volume += (z1-start)*(section_area(ds)+section_area(d1))/2
    return volume


def expected_points(kind, wall=.5, stations=None):
    stations = stations or ([(0.,0.),(3.,.375)] if kind=='draft' else STATIONS)
    points = [p for z,d in stations for ring in rings(d,z) for p in ring]
    if kind in ('hollow','hollow-controls'):
        floor = .5
        first = next((a,b) for a,b in zip(stations,stations[1:]) if a[0] <= floor < b[0])
        (z0,d0),(z1,d1) = first
        at_floor = d0+(d1-d0)*(floor-z0)/(z1-z0)
        cavity = [(floor,at_floor-wall)]+[(z,d-wall) for z,d in stations if z>floor]
        points += [p for z,d in cavity for ring in rings(d,z) for p in ring]
    return points


def gate(mesh, kind, wall=.5, stations=None, collect_quality=False):
    stations = stations or ([(0.,0.),(3.,.375)] if kind=='draft' else STATIONS)
    report = audit(mesh)
    # A closed edge incidence count alone permits pinched vertex fans.
    links = {v:{} for v in mesh['vertices']}
    for face in mesh['faces'].values():
        for ring in loops(face):
            ids = [str(v) for v in ring]
            for i,v in enumerate(ids):
                a,b = ids[i-1],ids[(i+1)%len(ids)]
                links[v].setdefault(a,[]).append(b)
                links[v].setdefault(b,[]).append(a)
    for v,link in links.items():
        assert link and all(len(neighbors)==2 for neighbors in link.values()),v
        seen=set(); todo=[next(iter(link))]
        while todo:
            key=todo.pop()
            if key not in seen:
                seen.add(key); todo.extend(set(link[key])-seen)
        assert seen==set(link),(v,'disconnected vertex fan')
    assert report['components']==1 and report['boundary_edges']==0,report
    assert report['euler_characteristic']==0,report
    volume = integral(stations)
    if kind in ('hollow','hollow-controls'):
        volume -= integral([(z,d-wall) for z,d in stations],.5)
    report['expected_signed_volume']=volume
    report['absolute_volume_error']=abs(report['signed_volume']-volume)
    report['volume_gate_passed']=report['absolute_volume_error']<TOLERANCE
    expected=expected_points(kind,wall,stations)
    remaining=list(mesh['vertices'].values())
    assert len(remaining)==len(expected),(len(remaining),len(expected))
    worst=0.
    for point in expected:
        error,index=min((max(abs(a-b) for a,b in zip(point,q)),i) for i,q in enumerate(remaining))
        worst=max(worst,error); remaining.pop(index)
    report['maximum_position_error']=worst
    report['position_gate_passed']=worst<=TOLERANCE
    report['quality_passed']=report['volume_gate_passed'] and report['position_gate_passed']
    if not collect_quality:
        assert report['quality_passed'],report
    fields(mesh)
    for key,face in mesh['faces'].items():
        for chart in (face['corner_uvs'],mesh['game_attributes']['uv1'][key]):
            starts=[0]+face.get('hole_starts',[])+[len(chart)]
            area=sum(signed_area(chart[a:b]) for a,b in zip(starts,starts[1:]))
            assert abs(area)>1e-12,(key,'degenerate UV chart')
    return report


def program_for(fixture,kind):
    program=copy.deepcopy(fixture['program'])
    operation=program['steps'][-1]['action']['operation']
    if kind=='draft':
        program['parameters']={'height':dict(value=3.,min=3.,max=4.),'draft':dict(value=.375,min=.25,max=.375)}
        operation.update(kind='profile_extrude_draft',params=dict(height=dict(parameter='height'),top_offset=dict(parameter='draft')))
    elif kind=='stepped':
        program['parameters']={'height':dict(value=3.5,min=3.5,max=4.)}
        operation.update(kind='profile_extrude_stepped',params=dict(stations=[dict(height=z,offset=d) for z,d in STATIONS]))
        operation['params']['stations'][-1]['height']=dict(parameter='height')
    return program


def recovery(client,folder,fixture,baseline,kind):
    path=folder/'editable.native.json'
    client.call(dict(command='save',path=str(path)))
    values={'hollow':dict(wall=.625),'draft':dict(height=4.,draft=.25),'stepped':dict(height=4.),'hollow-controls':dict(wall=.625,topheight=4.,draft=.25)}[kind]
    stations={'hollow':STATIONS,'draft':[(0.,0.),(4.,.25)],'stepped':STATIONS[:-1]+[(4.,.625)],'hollow-controls':[(0.,0.),(3.,.25),(3.,.625),(4.,.625)]}[kind]
    change=dict(command='apply',request_id='regenerate',expected_revision=1,commands=[dict(command='set_parameters',values=values)])
    preview=client.call(dict(change,command='prepare'))
    assert client.call(dict(command='get_mesh'))['mesh']==baseline
    client.call(dict(command='discard',token=preview['token']))
    client.call(change)
    changed=client.call(dict(command='get_mesh'))['mesh']
    report=gate(changed,kind,.625 if kind in ('hollow','hollow-controls') else .5,stations,collect_quality=True)
    assert client.call(change)['receipt']['replayed']
    bad={next(iter(values)):-999.}
    rejected=client.call(dict(command='apply',request_id='bad',expected_revision=2,commands=[dict(command='set_parameters',values=bad)]),ok=False)
    assert rejected['revision']==2 and client.call(dict(command='get_mesh'))['mesh']==changed
    client.call(dict(command='undo',expected_revision=2))
    assert client.call(dict(command='get_mesh'))['mesh']==baseline
    client.call(dict(command='redo',expected_revision=3))
    assert client.call(dict(command='get_mesh'))['mesh']==changed
    client.call(dict(command='load',expected_revision=4,path=str(path)))
    client.call(change)
    assert canonical_mesh(client.call(dict(command='get_mesh'))['mesh'])==canonical_mesh(changed)
    save(folder/'regenerated.mesh.json',changed)
    return changed,dict(preview_discard=True,replay=True,invalid_parameter_atomic=True,undo_redo=True,native_continuation=True,regenerated=report)


def run(binary,folder,reference,manifest):
    folder.mkdir()
    fixture=json.loads((FIXTURES/'enclosure.json').read_text())
    meshes,reports,exports={},{},{}
    for kind in ('draft','stepped','hollow','hollow-controls'):
        out=folder/kind;out.mkdir()
        client=Client(binary,out,reference,response_timeout=120)
        try:
            caps=client.call(dict(command='capabilities'))
            assert (caps['backend']=='explicit-reference')==reference
            if not reference:assert caps['adapter']
            for name in ('profile_extrude_draft','profile_extrude_stepped','profile_hollow'):
                discovery=client.call(dict(command='describe_operation',operation=name))
                save(out/(name+'.discovery.json'),discovery)
            active_fixture=json.loads((FIXTURES/'enclosure-controls.json').read_text()) if kind=='hollow-controls' else fixture
            request=build(program_for(active_fixture,kind))
            preview=client.call(dict(request,command='prepare'))
            assert not client.call(dict(command='get_mesh'))['mesh']['faces']
            client.call(dict(command='commit',token=preview['token']))
            assert client.call(request)['receipt']['replayed']
            mesh=client.call(dict(command='get_mesh'))['mesh'];save(out/'mesh.json',mesh)
            reports[kind]=gate(mesh,kind,collect_quality=True);meshes[kind]=mesh
            changed,recovered=recovery(client,out,active_fixture,mesh,kind)
            reports[kind]['recovery']=recovered
            reports[kind]['case_quality_passed']=reports[kind]['quality_passed'] and recovered['regenerated']['quality_passed']
            reports[kind]['status']='passed' if reports[kind]['case_quality_passed'] else 'quality-failed'
            meshes[kind+'-regenerated']=changed
            client.call(dict(command='view',path=str(out/'viewer.html')))
            client.call(dict(command='export_glb',path=str(out/'model.glb')))
            exports[kind]=(out/'model.glb').read_bytes()
        finally:
            client.close()
    accepted=all(report['case_quality_passed'] for report in reports.values())
    return dict(status='passed' if accepted else 'quality-failed',acceptance_complete=accepted,backend=caps['backend'],adapter=caps['adapter'],stages=reports),meshes,exports


def acceptance_complete(reports, baseline=False):
    return bool(reports) and not baseline and all(r.get('acceptance_complete',False) for r in reports.values())


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary',type=Path,default=ROOT/'target/release/mesh-cli')
    parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--mode',choices=['reference','gpu','both'],default='both')
    parser.add_argument('--baseline',action='store_true')
    args=parser.parse_args()
    output=fresh_output(args.out);binary=args.binary.resolve();binary_hash=sha256(binary)
    manifest=json.loads((FIXTURES/'manifest.json').read_text())
    controls_manifest=json.loads((FIXTURES/'controls-manifest.json').read_text())
    frozen_fixtures=dict(manifest['fixtures'],**controls_manifest['fixtures'])
    for name,expected in frozen_fixtures.items():
        assert sha256(FIXTURES/(name+'.json'))==expected['sha256']
    save(output/'frozen-manifest.json',manifest)
    save(output/'frozen-controls-manifest.json',controls_manifest)
    results,reports={},{}
    for mode in (['reference','gpu'] if args.mode=='both' else [args.mode]):
        try:
            reports[mode],meshes,exports=run(binary,output/mode,mode=='reference',manifest)
            results[mode]=(meshes,exports)
        except (AssertionError,RuntimeError,TimeoutError) as error:
            reports[mode]=dict(status='failed',error=str(error))
            save(output/(mode+'-failure.json'),dict(mode=mode,error=str(error)))
        print(mode+': '+reports[mode]['status'],flush=True)
    equality=args.mode=='both' and set(results)=={'reference','gpu'} and results['reference']==results['gpu']
    assert sha256(binary)==binary_hash
    for name,expected in frozen_fixtures.items():
        assert sha256(FIXTURES/(name+'.json'))==expected['sha256']
    accepted=acceptance_complete(reports,args.baseline) and (args.mode!='both' or equality)
    save(output/'summary.json',dict(status='baseline-recorded' if args.baseline else ('passed' if accepted else 'quality-failed'),acceptance_complete=accepted,binary_sha256=binary_hash,driver_sha256=sha256(Path(__file__)),exact_stage_mesh_and_glb_equality=equality,reports=reports))
    if not args.baseline and not accepted:
        raise SystemExit(1)


if __name__=='__main__':main()
