#!/usr/bin/env python3
"""Guarded extrusion using the client; requires a fresh output path."""
import argparse
import json
from pathlib import Path
from mesh_kernel import Client


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--gpu', action='store_true')
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    top = dict(source=dict(kind='query', query=dict(kind='normal', direction=[0, 0, 1], min_dot=.999)),
               entity_kind='face', min_count=1, max_count=1)
    pins = dict(source=dict(kind='query', query=dict(kind='vertex_bounds', min=[-1, -1, -1], max=[1, 1, -1])),
                entity_kind='vertex', min_count=4, max_count=4)
    cap = dict(source=dict(kind='output', step='raised', role='cap'), entity_kind='face', min_count=1, max_count=1)
    operation = dict(kind='extrude', offset=[0, 0, .25])
    with Client(args.binary.resolve(), reference=not args.gpu) as client:
        backend = client.call(dict(command='capabilities'))
        client.apply([dict(command='operation', operation=dict(kind='primitive', parameters=dict(kind='box', size=[2, 2, 2])), output_prefix='body')])
        target = client.resolve_target(top)
        preflight = client.preflight(dict(kind='target', target=top, operation=operation))
        assert preflight['report']['status'] == 'ready'
        goals = [dict(kind='pinned_vertices', target=pins, max_displacement=0),
                 dict(kind='topology', vertices=12, edges=20, faces=10, components=1, closed_components=1)]
        with client.prepare([dict(command='apply_to_target', target=top, operation=operation, output_prefix='raised')], goals=goals) as preview:
            difference = preview.inspect()
            assert difference['goals']['passed']
            client.call(dict(command='view_preview', token=preview.token, path=str(out/'candidate.html'),
                             overlays=[dict(label='Fixed base vertices', target=pins, role='pins'),
                                       dict(label='Extruded cap', target=cap, role='target')]))
            receipt = preview.commit()
        final = client.inspect()
        client.call(dict(command='save', path=str(out/'document.native.json')))
        client.call(dict(command='export_glb', path=str(out/'extruded.glb')))
        (out/'summary.json').write_text(json.dumps(dict(status='pass', backend=backend['backend'], adapter=backend['adapter'],
            target=target, preflight=preflight, difference=difference, receipt=receipt, final=final), indent=2)+'\n')


if __name__ == '__main__':
    main()
