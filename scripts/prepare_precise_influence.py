#!/usr/bin/env python3
"""Frozen worst witnesses are influence diagnostics, never fitting controls."""
import argparse
from pathlib import Path
from check import ROOT, fresh_output, save
from verify_full_profile_junctions import read
from diagnose_precise_y_finishing import validate_child_connectivity
from prepare_precise_reconstruction import resolved_operation


def barycentric_xy(tri, x, y):
    a,b,c = tri
    det = (b[1]-c[1])*(a[0]-c[0])+(c[0]-b[0])*(a[1]-c[1])
    if abs(det) < 1e-30: return None
    u = ((b[1]-c[1])*(x-c[0])+(c[0]-b[0])*(y-c[1]))/det
    v = ((c[1]-a[1])*(x-c[0])+(a[0]-c[0])*(y-c[1]))/det
    w = 1.-u-v
    if min(u,v,w) < 0. or max(u,v,w) > 1.: return None
    # Kernel Sample barycentrics are explicitly f32. Their represented XY can
    # differ slightly from the exact frozen witness; retain its original f64
    # target unchanged. This diagnostic never replaces exact gate evaluation.
    # Invalid near-boundary hits are rejected, never silently clamped.
    import struct
    return [struct.unpack('<f',struct.pack('<f',t))[0] for t in (u,v,w)]


def frozen_witnesses(fixture):
    base = ROOT/'artifacts/precise-junction-finishing'
    if fixture == 'y':
        d = read(base/'independent-y/diagnostic-verified/diagnosis.json')
        for region in d['domains']:
            for name, point in [('worst_height',region['worst_height'])] + [
                (f'worst_normal_corner_{i}',p) for i,p in enumerate(region['worst_normal']['stencil'])]:
                yield region['domain']+':'+name,[point['x'],point['y'],point['target_height']]
    else:
        d = read(base/'original/localization/cc1.json.gz')
        for index,region in enumerate(d['regions']):
            point = region['worst_height_samples'][0]
            yield f"{index}:{region['region']['name']}:worst_height",[*point['point'][:2],point['target_height']]


def prepare(source, cc1, operation, fixture):
    parents = validate_child_connectivity(source, cc1)
    result = []
    for label, target in frozen_witnesses(fixture):
        hits=[]
        for child, q in cc1['faces'].items():
            ps=[cc1['vertices'][str(v)] for v in q['vertices']]
            assert q['quad_diagonal'] == 'zero_two'
            for triangle,indices in enumerate(((0,1,2),(0,2,3))):
                bary = barycentric_xy([ps[i] for i in indices],*target[:2])
                if bary is not None:
                    parent = parents[child]
                    hits.append(dict(sample=dict(face=int(parent['source_face']),corner=parent['source_corner'],triangle=triangle,barycentric=bary),target=target))
        assert hits, ('uncovered frozen witness',label)
        # Duplicate edge hits remain covered; one deterministic representation is
        # sufficient for support inspection, not a replacement coverage evaluator.
        result.append(dict(label=label,position=hits[0],coincident_hits=len(hits)))
    authored=operation['params']['constraints']['positions']
    return dict(domain_faces=operation['faces'],pins=operation['pins'],
                authored_sample_batches=[authored[i:i+256] for i in range(0,len(authored),256)],
                frozen_witnesses=result, frozen_witness_samples=[r['position'] for r in result],
                scope='read-only influence only; nonzero free weight does not establish solve feasibility; frozen target coordinates retained f64; sample XY may differ through contract-required f32 barycentrics; exact gate evaluator unchanged')


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--config',type=Path,required=True);p.add_argument('--cc1',type=Path,required=True)
    p.add_argument('--fixture',choices=['y','original'],required=True);p.add_argument('--out',type=Path,required=True)
    a=p.parse_args();assert a.out.resolve().is_relative_to((ROOT/'artifacts/local').resolve())
    out=fresh_output(a.out);config=read(a.config)
    save(out/'influence-inputs.json',prepare(read(config['source_path']),read(a.cc1),resolved_operation(config['operation']),a.fixture))

if __name__=='__main__':main()
