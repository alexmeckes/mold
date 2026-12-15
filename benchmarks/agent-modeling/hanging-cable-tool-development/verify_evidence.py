"""Validate every retained byte and repeat source-independent geometry/export checks.

No installed tool, executable archive member, or original scratch directory required.
Native reopen audits are retained separately; this repeats normalized-geometry checks.
"""
import hashlib,json,sys,tarfile,tempfile
from pathlib import Path
HERE=Path(__file__).resolve().parent
manifest=json.loads((HERE/'evidence-manifest.json').read_text())
with tempfile.TemporaryDirectory(prefix='hanging-cable-evidence-') as temp:
 root=Path(temp)
 with tarfile.open(HERE/'evidence.tar.gz','r:gz') as tar:
  assert set(tar.getnames())==set(manifest)
  for member in tar.getmembers():
   assert member.isfile() and not Path(member.name).is_absolute() and '..' not in Path(member.name).parts
   data=tar.extractfile(member).read();assert len(data)==manifest[member.name]['bytes'];assert hashlib.sha256(data).hexdigest()==manifest[member.name]['sha256']
   path=root/member.name;path.parent.mkdir(parents=True,exist_ok=True);path.write_bytes(data)
 sys.path[:0]=[str(root/'harness/public/common'),str(root/'private')]
 from properties import measure
 from shape import grade_properties
 from mesh_io import attach_obj_triangles
 from crosscheck import check
 results={}
 for tool in ['rust','blender']:
  for stage in ['initial','revision']:
   folder=root/'private/snapshots'/tool/stage
   mesh=json.loads((folder/'result.mesh.json').read_text());spec=json.loads((folder/'spec.json').read_text())
   geometry=grade_properties(measure(mesh,spec['start'],spec['end'],spec['radius']),spec)
   obj=check(mesh,attach_obj_triangles(mesh,folder/'result.obj'))
   results[tool+'/'+stage]={'geometry_passed':geometry['passed'],'obj_crosscheck':obj,'profile_bound':geometry['conservative_profile_distance_bound']}
   assert geometry['passed'] and obj['passed']
 print(json.dumps({'all_archived_hashes_valid':True,'stages':results},indent=2))
