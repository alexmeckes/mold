import sys
import argparse
import json
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw
sys.path.insert(0,str(Path.cwd()/"scripts"))
from verify_precise_surface_solids import glb_triangles
parser=argparse.ArgumentParser(description="Render decoded enclosure GLBs to a fresh illustrative PNG.")
parser.add_argument("--glb-dir",type=Path,required=True,help="directory containing baseline/detail.glb and changed/detail.glb")
parser.add_argument("--out",type=Path,required=True,help="new PNG path; parent directory must exist")
args=parser.parse_args()
if args.out.exists():parser.error("output already exists; choose a fresh path")
if not args.out.parent.is_dir():parser.error("output parent directory must exist")
root=args.glb_dir
canvas=Image.new("RGB",(1600,1200),(241,244,248))
for column,stage in enumerate(("baseline","changed")):
 triangles=np.array(glb_triangles(root/stage/"detail.glb"),dtype=float)
 authored=json.loads((root/stage/"authored.json").read_text())["details"]
 for row,name in enumerate(("connector","label","boss_a")):
  spec=next(s for s in authored if s["name"]==name)
  u=np.array(spec["u"]);v=np.array(spec["v"]);n=np.cross(u,v)
  center=np.array(spec["origin"])+u*spec["width"]*.5+v*spec["length"]*.5
  if spec["kind"]=="pad":
   center+=n*spec["amount"]*.5;direction=1.4*n+.35*u-.35*v
  else:
   direction=n+.2*v
  scale={"connector":480.,"label":260.,"boss_a":260.}[name]
  direction=direction/np.linalg.norm(direction)
  right=np.cross([0.,0.,1.],direction);right/=np.linalg.norm(right);up=np.cross(direction,right)
  basis=np.stack((right,up,direction),axis=1); projected=(triangles-center)@basis
  projected[:,:,0]=400+projected[:,:,0]*scale;projected[:,:,1]=210-projected[:,:,1]*scale
  z=np.full((400,800),-np.inf);pixels=np.full((400,800,3),[241,244,248],dtype=np.uint8)
  light=direction+np.array([-.2,-.3,.7]);light/=np.linalg.norm(light)
  for world,q in zip(triangles,projected):
   xmin=max(0,int(np.floor(q[:,0].min())));xmax=min(799,int(np.ceil(q[:,0].max())))
   ymin=max(0,int(np.floor(q[:,1].min())));ymax=min(399,int(np.ceil(q[:,1].max())))
   if xmin>xmax or ymin>ymax:continue
   a,b,c=q;den=(b[1]-c[1])*(a[0]-c[0])+(c[0]-b[0])*(a[1]-c[1])
   if abs(den)<1e-12:continue
   xx,yy=np.meshgrid(np.arange(xmin,xmax+1)+.5,np.arange(ymin,ymax+1)+.5)
   u=((b[1]-c[1])*(xx-c[0])+(c[0]-b[0])*(yy-c[1]))/den
   v=((c[1]-a[1])*(xx-c[0])+(a[0]-c[0])*(yy-c[1]))/den;w=1-u-v
   depth=u*a[2]+v*b[2]+w*c[2];window=z[ymin:ymax+1,xmin:xmax+1]
   mask=(u>=0)&(v>=0)&(w>=0)&(depth>window)
   normal=np.cross(world[1]-world[0],world[2]-world[0]);normal/=np.linalg.norm(normal)
   shade=.48+.52*max(0,float(normal@light));color=(np.array([99,158,211])*shade).astype(np.uint8)
   window[mask]=depth[mask];pixels[ymin:ymax+1,xmin:xmax+1][mask]=color
  canvas.paste(Image.fromarray(pixels),(800*column,400*row))
draw=ImageDraw.Draw(canvas)
for y in (0,400,800):draw.rectangle((0,y,1600,y+42),fill=(241,244,248))
draw.rectangle((0,1160,1600,1200),fill=(241,244,248))
for x,title in ((24,"Baseline"),(824,"Changed dimensions and details")):
 for row,label in enumerate(("Capsule connector", "Rounded pocket", "Joined boss - top and base blends")):
  draw.text((x,20+400*row),title+" - "+label,fill=(30,45,65))
draw.text((24,1170),"Software preview of independently decoded GLB triangles; browser interaction not reviewed.",fill=(30,45,65))
with args.out.open("xb") as output:
 canvas.save(output,format="PNG")
