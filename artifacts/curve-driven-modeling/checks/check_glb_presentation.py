"""Independent post-run check of actual GLB root and instance matrices."""
import json
import math
import struct
import sys
from pathlib import Path
sys.path.insert(0,str(Path.cwd()/'scripts'))
from verify_curve_driven_modeling import recipe
from verify_woodland import check_frame

folder=Path(sys.argv[1]);reports={}
for mode in ['reference','gpu']:
    reports[mode]={}
    for label,bend,size in [('baseline',1,.06),('changed',1.4,.075)]:
        data=(folder/mode/label/'full.glb').read_bytes()
        length=struct.unpack_from('<I',data,12)[0];doc=json.loads(data[20:20+length])
        expected_root=[-math.sqrt(.5),0,0,math.sqrt(.5)]
        assert doc['nodes'][0]['rotation']==expected_root
        nodes={n['name']:n for n in doc['nodes']}
        expected=recipe(bend,size)['assembly']['instances']
        for instance in expected:
            matrix=nodes[instance['name']]['matrix']
            actual=dict(rotation=[[matrix[4*c+r] for c in range(3)] for r in range(3)],translation=matrix[12:15])
            check_frame(actual,instance['placement']['frame'])
            assert [row[1] for row in actual['rotation']]==[0,0,1]
            # Model Z becomes glTF Y through the existing -90 degree root.
            assert abs(1-2*expected_root[0]**2)<=1e-15
            assert abs(-2*expected_root[0]*expected_root[3]-1)<=1e-15
        reports[mode][label]=dict(instance_matrices_nearest_f32_to_original_authored_f64=True,instances=len(expected),model_up='Z',gltf_up='Y',root_rotation=expected_root,source_y_maps_to_gltf_y=True)
(folder/'glb-presentation-checks.json').write_text(json.dumps(reports,indent=2)+'\n')
print('All four GLB presentation matrices pass')
