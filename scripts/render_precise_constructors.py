#!/usr/bin/env python3
"""Render actual decoded GLB triangles; geometry review only, not material/UV QA."""
import argparse
import hashlib
import json
from pathlib import Path
import numpy as np
from PIL import Image
from verify_precise_surface_solids import glb_triangles


def render(triangles,path,direction,center=None,extent=None):
    data=np.asarray(triangles,dtype=float)
    lower=data.reshape(-1,3).min(axis=0);upper=data.reshape(-1,3).max(axis=0)
    automatic_center=center is None
    center=(lower+upper)/2 if automatic_center else np.asarray(center,dtype=float)
    forward=np.asarray(direction,dtype=float);forward/=np.linalg.norm(forward)
    right=np.cross(np.array([0.,0.,1.]),forward);right/=np.linalg.norm(right)
    up=np.cross(forward,right)
    basis=np.array([right,up,forward]);projected=(data-center)@basis.T
    if automatic_center:
        middle=(projected[:,:,:2].reshape(-1,2).min(axis=0)+projected[:,:,:2].reshape(-1,2).max(axis=0))/2
        projected[:,:,:2]-=middle
        center=center+middle[0]*right+middle[1]*up
    width,height=1200,900
    span=extent or max(np.ptp(projected[:,:,0])*height/width,np.ptp(projected[:,:,1]))*1.12
    scale=height/span
    projected[:,:,:2]*=scale
    projected[:,:,0]+=width/2;projected[:,:,1]=height/2-projected[:,:,1]
    rgb=np.full((height,width,3),245,dtype=np.uint8);depth=np.full((height,width),-np.inf)
    light=np.array([.35,-.4,.85]);light/=np.linalg.norm(light)
    for world,tri in zip(data,projected):
        lo=np.maximum(np.floor(tri[:,:2].min(axis=0)).astype(int),[0,0])
        hi=np.minimum(np.ceil(tri[:,:2].max(axis=0)).astype(int),[width-1,height-1])
        if np.any(lo>hi):continue
        a,b,c=tri
        denominator=(b[1]-c[1])*(a[0]-c[0])+(c[0]-b[0])*(a[1]-c[1])
        if abs(denominator)<1e-12:continue
        yy,xx=np.mgrid[lo[1]:hi[1]+1,lo[0]:hi[0]+1]
        u=((b[1]-c[1])*(xx+.5-c[0])+(c[0]-b[0])*(yy+.5-c[1]))/denominator
        v=((c[1]-a[1])*(xx+.5-c[0])+(a[0]-c[0])*(yy+.5-c[1]))/denominator
        w=1-u-v;z=u*a[2]+v*b[2]+w*c[2]
        region=depth[lo[1]:hi[1]+1,lo[0]:hi[0]+1]
        mask=(u>=0)&(v>=0)&(w>=0)&(z>region)
        normal=np.cross(world[1]-world[0],world[2]-world[0]);normal/=np.linalg.norm(normal)
        intensity=.4+.6*max(0.,np.dot(normal,light))
        color=np.array([103,153,186])*intensity
        rgb[lo[1]:hi[1]+1,lo[0]:hi[0]+1][mask]=color.astype(np.uint8)
        region[mask]=z[mask]
    Image.fromarray(rgb).save(path)
    return dict(path=path.name,direction=direction,center=center.tolist(),vertical_span=span,width=width,height=height)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('glb',type=Path);parser.add_argument('--out',type=Path,required=True)
    args=parser.parse_args();args.out.mkdir(parents=True,exist_ok=False)
    triangles=glb_triangles(args.glb)
    views=[render(triangles,args.out/'intake-front.png',[1.4,-1.8,1.2]),
           render(triangles,args.out/'intake-back.png',[1.4,1.8,1.2]),
           render(triangles,args.out/'collar-close.png',[1.,-1.,.4],[0.,0.,-.3],3.),
           render(triangles,args.out/'transition-close.png',[1.,-1.,.5],[3.7,0.,3.],4.)]
    viewer='''<!doctype html><meta charset="utf-8"><title>Precise intake geometry review</title>
<style>body{margin:0;background:#f5f5f5;font:14px system-ui}p{position:absolute;left:20px;top:6px;pointer-events:none}canvas{width:100vw;height:100vh;display:block}</style>
<p>Actual decoded GLB triangles · drag to orbit · wheel to zoom<br>Geometry review; materials, UVs and browser export fidelity are not evaluated.</p><canvas></canvas>
<script>const triangles=TRIANGLES;const canvas=document.querySelector('canvas'),ctx=canvas.getContext('2d');
let angle=-.9,elevation=.6,zoom=1,drag=false,last;const points=triangles.flat();
const lower=[0,1,2].map(i=>Math.min(...points.map(p=>p[i]))),upper=[0,1,2].map(i=>Math.max(...points.map(p=>p[i])));
const center=lower.map((v,i)=>(v+upper[i])/2),span=Math.max(...lower.map((v,i)=>upper[i]-v));
const dot=(a,b)=>a.reduce((s,v,i)=>s+v*b[i],0),cross=(a,b)=>[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]],sub=(a,b)=>a.map((v,i)=>v-b[i]);
function draw(){canvas.width=innerWidth*devicePixelRatio;canvas.height=innerHeight*devicePixelRatio;ctx.scale(devicePixelRatio,devicePixelRatio);ctx.clearRect(0,0,innerWidth,innerHeight);
const f=[Math.cos(elevation)*Math.cos(angle),Math.cos(elevation)*Math.sin(angle),Math.sin(elevation)],r=[-Math.sin(angle),Math.cos(angle),0],u=cross(f,r);
const projectedPoints=points.map(p=>{const q=sub(p,center);return [dot(q,r),dot(q,u)]}),bounds=[0,1].map(i=>[Math.min(...projectedPoints.map(p=>p[i])),Math.max(...projectedPoints.map(p=>p[i]))]),mid=bounds.map(p=>(p[0]+p[1])/2),scale=.84*Math.min(innerWidth/(bounds[0][1]-bounds[0][0]),innerHeight/(bounds[1][1]-bounds[1][0]))*zoom;
const projected=triangles.map(t=>({t,p:t.map(p=>{const q=sub(p,center);return [innerWidth/2+(dot(q,r)-mid[0])*scale,innerHeight/2-(dot(q,u)-mid[1])*scale,dot(q,f)]})})).sort((a,b)=>a.p.reduce((s,p)=>s+p[2],0)-b.p.reduce((s,p)=>s+p[2],0));
for(const {t,p} of projected){const n=cross(sub(t[1],t[0]),sub(t[2],t[0])),length=Math.sqrt(dot(n,n)),light=.4+.6*Math.max(0,dot(n,[.35,-.4,.85])/length);ctx.fillStyle=`rgb(${103*light},${153*light},${186*light})`;ctx.beginPath();p.forEach((v,i)=>i?ctx.lineTo(v[0],v[1]):ctx.moveTo(v[0],v[1]));ctx.closePath();ctx.fill();}}
canvas.onpointerdown=e=>{drag=true;last=[e.clientX,e.clientY];canvas.setPointerCapture(e.pointerId)};canvas.onpointerup=()=>drag=false;canvas.onpointermove=e=>{if(!drag)return;angle+=(e.clientX-last[0])*.006;elevation=Math.max(-1.4,Math.min(1.4,elevation-(e.clientY-last[1])*.006));last=[e.clientX,e.clientY];draw()};canvas.onwheel=e=>{e.preventDefault();zoom*=Math.exp(-e.deltaY*.001);draw()};onresize=draw;draw();</script>'''
    (args.out/'viewer.html').write_text(viewer.replace('TRIANGLES',json.dumps(triangles,separators=(',',':'))))
    (args.out/'render-report.json').write_text(json.dumps(dict(glb=str(args.glb.resolve()),
        glb_sha256=hashlib.sha256(args.glb.read_bytes()).hexdigest(),
        renderer_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        decoded_triangle_count=len(triangles),views=views,
        scope='actual decoded triangle geometry only; material/UV/browser acceptance unexecuted'),indent=2)+'\n')
    (args.out/'renderer.py').write_bytes(Path(__file__).read_bytes())


if __name__=='__main__':main()
