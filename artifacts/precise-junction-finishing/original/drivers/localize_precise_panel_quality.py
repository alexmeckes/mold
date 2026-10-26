#!/usr/bin/env python3
"""Attribute unchanged physical quality samples/stencils to represented faces.

Diagnostic IDs are revision scoped, never construction targets. Missing or layered
samples raise through the same height oracle used by the acceptance evaluator.
"""
import argparse
import math
from pathlib import Path
from check import ROOT, fresh_output, save
from curved_profile_metrics import normal, angle
from profile_transition_metrics import triangles, height_at, rms
from verify_full_profile_junctions import read
from verify_precise_panel_quality import quality_inputs, target_catalog, digest


def indexed_triangles(mesh):
    return [(key, triangle) for key, face in mesh['faces'].items()
            for triangle in triangles(dict(mesh, faces={key: face}))]


def owners(indexed, x, y):
    """Return all incident represented triangles at this physical coordinate."""
    result = []
    for face, tri in indexed:
        try:
            height_at([tri], x, y)
        except ValueError as error:
            if str(error).startswith('no represented surface'):
                continue
            raise
        result.append(face)
    return sorted(set(result), key=int)


def localize(mesh, region, target, top=12):
    nx, ny = region['nx'], region['ny']
    dx = (region['x_max']-region['x_min'])/(nx-1)
    dy = (region['y_max']-region['y_min'])/(ny-1)
    indexed = [(key, tri) for key, tri in indexed_triangles(mesh)
               if max(p[0] for p in tri) >= region['x_min'] and min(p[0] for p in tri) <= region['x_max']
               and max(p[1] for p in tri) >= region['y_min'] and min(p[1] for p in tri) <= region['y_max']]
    tris = [tri for _, tri in indexed]
    samples = []
    for j in range(ny):
        for i in range(nx):
            x, y = region['x_min']+i*dx, region['y_min']+j*dy
            z, expected = height_at(tris, x, y), target(x, y)
            samples.append(dict(index=[i,j], point=[x,y,z], target_height=expected,
                                signed_error=z-expected, faces=owners(indexed,x,y)))
    def sample(i,j): return samples[j*nx+i]
    normals = [[normal(*(sample(a,b)['point'][2] for a,b in ((i,j),(i+1,j),(i,j+1),(i+1,j+1))),dx,dy)
                for i in range(nx-1)] for j in range(ny-1)]
    variations = []
    for j in range(ny-1):
        for i in range(nx-1):
            for di,dj,distance in ((1,0,dx),(0,1,dy)):
                if i+di >= nx-1 or j+dj >= ny-1: continue
                coords = sorted({(i+a,j+b) for a in (0,1) for b in (0,1)} |
                                {(i+di+a,j+dj+b) for a in (0,1) for b in (0,1)})
                variations.append(dict(cells=[[i,j],[i+di,j+dj]],
                    radians_per_unit=angle(normals[j][i],normals[j+dj][i+di])/distance,
                    physical_samples=[sample(a,b)['point'] for a,b in coords],
                    faces=sorted({f for a,b in coords for f in sample(a,b)['faces']},key=int)))
    return dict(region=region, samples=len(samples), removed_samples=0,
        height_error_max=max(abs(s['signed_error']) for s in samples),
        finite_normal_variation_rms_radians_per_unit=rms([v['radians_per_unit'] for v in variations]),
        finite_normal_variation_max_radians_per_unit=max(v['radians_per_unit'] for v in variations),
        worst_height_samples=sorted(samples,key=lambda s:abs(s['signed_error']),reverse=True)[:top],
        worst_normal_transitions=sorted(variations,key=lambda s:s['radians_per_unit'],reverse=True)[:top])


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--mesh',type=Path,required=True)
    parser.add_argument('--out',type=Path,required=True)
    args=parser.parse_args()
    assert args.out.resolve().is_relative_to((ROOT/'artifacts/local').resolve())
    folder=fresh_output(args.out)
    mesh=read(args.mesh)
    targets,_=quality_inputs()
    report=dict(acceptance_claim=False, mesh_sha256=digest(mesh),
        frozen_quality_targets_sha256=digest(target_catalog(targets)),
        face_ids='revision-scoped diagnostics only',
        regions=[localize(mesh,r,t) for r,t in targets])
    assert sum(r['samples'] for r in report['regions'])==2890
    save(folder/'localization.json',report)

if __name__=='__main__': main()
