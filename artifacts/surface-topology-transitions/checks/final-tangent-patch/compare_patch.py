#!/usr/bin/env python3
"""Compare the composed semantic tangent patch with its independently audited patch.

Read-only inputs. IDs are replaced with exact coordinates; oriented face cycles,
corner channels, physical diagonals and every edge field remain in the comparison.
"""
import argparse,copy,gzip,hashlib,json
from pathlib import Path

def read(path):
    if path.suffix=='.gz':
        with gzip.open(path,'rt') as stream:return json.load(stream)
    return json.loads(path.read_text())
def digest(path):return hashlib.sha256(path.read_bytes()).hexdigest()
def encoded(value):return json.dumps(value,sort_keys=True,separators=(',',':'),allow_nan=False)
def patch(mesh,face_ids):
    face_ids=list(map(str,face_ids));assert len(face_ids)==len(set(face_ids))
    vertices={str(v) for f in face_ids for v in mesh['faces'][f]['vertices']}
    positions={v:tuple(mesh['vertices'][v]) for v in vertices}
    assert len(set(positions.values()))==len(vertices),'coincident patch vertices prevent a lossless coordinate ID map'
    attributes=mesh.get('game_attributes',{})
    assert set(attributes)<= {'uv1','colors'},'unexpected attribute channel must be reviewed explicitly'
    face_records=[];pairs=set()
    for fid in face_ids:
        record=copy.deepcopy(mesh['faces'][fid]);ids=list(map(str,record['vertices']));assert len(ids)==4 and not record.get('hole_starts')
        coordinates=[positions[v] for v in ids]
        start=min(range(4),key=lambda i:coordinates[i:]+coordinates[:i])
        rotate=lambda values:values[start:]+values[:start]
        record['vertices']=rotate(coordinates)
        record['corner_uvs']=rotate(record['corner_uvs'])
        diagonal=record.get('quad_diagonal')
        if diagonal is not None:
            assert diagonal in ('zero_two','one_three')
            if start%2:record['quad_diagonal']='one_three' if diagonal=='zero_two' else 'zero_two'
        record['face_owned_channels']={channel:rotate(values[fid]) for channel,values in attributes.items() if fid in values}
        face_records.append(record)
        for a,b in zip(ids,ids[1:]+ids[:1]):pairs.add(tuple(sorted((a,b))))
    edge_records=[]
    for edge in mesh['edges'].values():
        if tuple(sorted(map(str,edge['vertices']))) not in pairs:continue
        record=copy.deepcopy(edge);record['vertices']=sorted(positions[str(v)] for v in record['vertices']);edge_records.append(record)
    assert len(edge_records)==len(pairs),'missing or duplicate patch edge'
    canonical=dict(vertices=sorted(positions.values()),faces=sorted(face_records,key=encoded),edges=sorted(edge_records,key=encoded))
    return canonical,{position:v for v,position in positions.items()}

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root',type=Path,required=True,help='completed workflow output directory containing summary.json')
    parser.add_argument('--out',type=Path,required=True,help='fresh local review directory')
    parser.add_argument('--standalone',type=Path,default=Path('artifacts/local/surface-topology-tangent-search-7'))
    parser.add_argument('--audit',type=Path,default=Path('artifacts/local/surface-topology-tangent-independent-1/report.json'))
    parser.add_argument('--baseline',type=Path,default=Path('artifacts/authored-path-finishing/workflow/reference/cage/model.mesh.json.gz'))
    parser.add_argument('--baseline-native',type=Path,default=Path('artifacts/authored-path-finishing/workflow/reference/cage/authoring.native.json.gz'))
    args=parser.parse_args();assert not args.out.exists(),'review output must be fresh';args.out.mkdir(parents=True)
    summary_path=args.root/'summary.json';summary=read(summary_path)
    standalone_path=args.standalone/'result.mesh.json';standalone=read(standalone_path);protocol_path=args.standalone/'protocol.json';protocol=read(protocol_path)
    receipt=next(record['response']['result'] for record in protocol if record['request']['command']=='prepare')
    source_ids=[entity['id'] for entity in receipt['outputs']['pole.patch']['entities']]
    expected,standalone_positions=patch(standalone,source_ids);assert len(source_ids)==32
    (args.out/'standalone-patch-canonical.json').write_text(json.dumps(expected,indent=2))
    recipe_path=args.root/'enriched-full-recipe.json';recipe=read(recipe_path)
    parameters=recipe['parameters']
    def scalar(value):
        if isinstance(value,dict) and 'parameter' in value and set(value)<={'parameter','scale','offset'}:
            return parameters[value['parameter']]['value']*value.get('scale',1)+value.get('offset',0)
        if isinstance(value,dict):return {key:scalar(item) for key,item in value.items()}
        if isinstance(value,list):return [scalar(item) for item in value]
        return value
    full_operation=next(step['action']['operation'] for step in recipe['steps'] if step['name']=='junction_shoulder_patch')
    assert full_operation['kind']=='tangent_junction_patch'
    composed_params=scalar(full_operation['params'])
    direct_request=next(record['request'] for record in protocol if record['request']['command']=='prepare')
    direct_params=direct_request['commands'][0]['operation']['parameters']['params']
    for field in ('incoming','blend_extent','max_boundary_angle_radians','allow_sheet_boundary'):
        assert composed_params[field]==direct_params[field],('authored guide recipe changed',field)
    for field in ('boundary_anchor','anchor_tolerance','short_side','pole_cell','iterations','tolerance','max_distance'):
        assert composed_params['base'][field]==direct_params['base'][field],('authored base recipe changed',field)
    # Final fixture trims unused source faces to remain inside the native history
    # budget. Require an exact represented subset, not a changed target surface.
    compact=composed_params['base']['reference'];full=direct_params['base']['reference']
    assert compact['max_distance']==full['max_distance']
    assert set(compact['faces'])<=set(full['faces'])
    for field in ('vertices','edges','faces'):
        assert all(full['mesh'][field].get(key)==value for key,value in compact['mesh'][field].items()),field
    assert set(compact['mesh'].get('game_attributes',{}))<=set(full['mesh'].get('game_attributes',{}))
    for channel,rows in compact['mesh'].get('game_attributes',{}).items():
        assert all(full['mesh']['game_attributes'][channel].get(key)==value for key,value in rows.items()),channel
    assert set(map(str,compact['faces']))==set(compact['mesh']['faces'])
    used={str(v) for f in compact['mesh']['faces'].values() for v in f['vertices']}
    pairs={tuple(sorted(map(str,(a,b)))) for f in compact['mesh']['faces'].values() for a,b in zip(f['vertices'],f['vertices'][1:]+f['vertices'][:1])}
    assert used==set(compact['mesh']['vertices'])
    assert pairs=={tuple(sorted(map(str,e['vertices']))) for e in compact['mesh']['edges'].values()}
    assert compact['mesh']['next_id']==full['mesh']['next_id']
    for channel,rows in full['mesh'].get('game_attributes',{}).items():
        assert compact['mesh'].get('game_attributes',{}).get(channel,{})=={k:v for k,v in rows.items() if k in compact['mesh']['faces']}

    audit=read(args.audit);assert audit['scope']['replacement_faces']==32
    assert audit['inputs'][str(standalone_path)]==digest(standalone_path),'standalone mesh changed after independent guide audit'
    baseline=read(args.baseline);native=read(args.baseline_native)['payload']['content'];old=native['mesh']
    for field in ('vertices','edges','faces','game_attributes'):assert old[field]==baseline[field],('baseline/native disagreement',field)
    bounds_min=(-16,-1,-10);bounds_max=(-3.5,7,10)
    baseline_ids=[]
    for entity in native['outputs']['border.shoulder_transition']['entities']:
        fid=str(entity['id']);points=[baseline['vertices'][str(v)] for v in baseline['faces'][fid]['vertices']]
        if all(all(bounds_min[k]<=p[k]<=bounds_max[k] for k in range(3)) for p in points):baseline_ids.append(fid)
    assert len(baseline_ids)==33
    original_patch,_=patch(baseline,baseline_ids)
    (args.out/'original-source-patch-canonical.json').write_text(json.dumps(original_patch,indent=2))
    guide_source=[]
    for index in range(3):
        gid=str(receipt['outputs'][f'pole.vertices.guide_{index}']['entities'][0]['id']);position=tuple(standalone['vertices'][gid]);assert standalone_positions[position]==gid
        measured=next(g for g in audit['guides']['measurements'] if g['index']==index);assert str(measured['guide_vertex'])==gid
        assert measured['maximum_coordinate_error']<=audit['guides']['coordinate_precision_bound']
        guide_source.append(dict(index=index,standalone_vertex=gid,position=list(position),independent_f64_frame_measurement=measured))
    modes={};inputs={str(path):digest(path) for path in (summary_path,recipe_path,standalone_path,protocol_path,args.audit,args.baseline,args.baseline_native)}
    for mode,report in summary['reports'].items():
        ids=report['transitioned']['semantic_roles']['junction_shoulder_patch.patch'];mesh_path=args.root/mode/'transitioned/model.mesh.json'
        if not mesh_path.exists():mesh_path=mesh_path.with_suffix(mesh_path.suffix+'.gz')
        mesh=read(mesh_path);actual,positions=patch(mesh,ids)
        assert actual==expected,('composed tangent patch differs in exact coordinate topology/fields',mode)
        transferred=[]
        for guide in guide_source:
            position=tuple(guide['position']);assert position in positions
            transferred.append(dict(**guide,composed_vertex=positions[position],exact_coordinate_match=True,exact_oriented_incidence_and_fields_match=True))
        modes[mode]=dict(exact_patch_match=True,faces=len(ids),vertices=len(actual['vertices']),edges=len(actual['edges']),face_corner_fields=True,edge_fields=True,oriented_topology=True,physical_diagonals=True,guide_proof_transferred=transferred)
        inputs[str(mesh_path)]=digest(mesh_path)
        (args.out/f'{mode}-patch-canonical.json').write_text(json.dumps(actual,indent=2))
    output=dict(status='passed',executor='independent read-only Python review; generated IDs ignored through a one-to-one exact-coordinate map',scope='default composed transitioned cage patch only; no transfer claim for edited recipes or derived subdivision cages',authored_guide_recipe_exact=True,reference_is_exact_original_subset=True,original_baseline_source_patch_faces=len(baseline_ids),standalone_patch_sha256=hashlib.sha256(encoded(expected).encode()).hexdigest(),modes=modes,input_sha256=inputs)
    (args.out/'report.json').write_text(json.dumps(output,indent=2));print(args.out/'report.json')
if __name__=='__main__':main()
