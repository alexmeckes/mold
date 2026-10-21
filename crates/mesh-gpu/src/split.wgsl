// Indexed triangle baseline. Every candidate owns separate output storage.
struct Words { data: array<u32>, }
struct Floats { data: array<f32>, }
struct AtomicWords { data: array<atomic<u32>>, }
@group(0) @binding(0) var<storage, read> positions: Floats;
@group(0) @binding(1) var<storage, read> faces: Words;
@group(0) @binding(2) var<storage, read> uvs: Floats;
// Header = vertex count, face count, request count, reserved; requests = a,b,t_bits,0.
@group(0) @binding(3) var<storage, read> requests: Words;
// Per-face request+1 and oriented edge corner.
@group(0) @binding(4) var<storage, read_write> selections: Words;
@group(0) @binding(5) var<storage, read_write> offsets: Words;
// flags, extra face count, then incidence counts.
@group(0) @binding(6) var<storage, read_write> status: AtomicWords;
@group(0) @binding(7) var<storage, read_write> out_positions: Floats;
@group(0) @binding(8) var<storage, read_write> out_faces: Words;
@group(0) @binding(9) var<storage, read_write> out_uvs: Floats;
@compute @workgroup_size(64)
fn count(@builtin(global_invocation_id) id: vec3<u32>) {
 let f=id.x; if f>=requests.data[1] { return; }
 var selected=0u; var corner=0u;
 for(var r=0u;r<requests.data[2];r++) {
  let a=requests.data[4+r*4]; let b=requests.data[5+r*4];
  for(var k=0u;k<3u;k++) {
   let x=faces.data[f*3+k]; let y=faces.data[f*3+(k+1)%3];
   if (x==a && y==b)||(x==b && y==a) {
    if selected!=0u { atomicOr(&status.data[0],1u); }
    selected=r+1;corner=k;atomicAdd(&status.data[2+r],1u);
   }
  }
 }
 selections.data[f*2]=selected; selections.data[f*2+1]=corner;
}
// Deliberately simple serial prefix scan; parallel scan is a later measured optimization.
@compute @workgroup_size(1)
fn scan() {
 var n=0u;
 for(var f=0u;f<requests.data[1];f++) {
  offsets.data[f]=n;
  if selections.data[f*2]!=0u {n++;}
 }
 for(var r=0u;r<requests.data[2];r++) {
  let c=atomicLoad(&status.data[2+r]);
  if c==0u {atomicOr(&status.data[0],2u);}
  if c>2u {atomicOr(&status.data[0],4u);}
 }
 atomicStore(&status.data[1],n);
}
fn put_face(dest:u32, verts:vec3<u32>, source:u32, corners:vec3<u32>, midpoint:vec2<f32>) {
 for(var k=0u;k<3u;k++) {
  out_faces.data[dest*3+k]=verts[k];
  var uv=midpoint;
  if corners[k]<3u {uv=vec2(uvs.data[source*6+corners[k]*2],uvs.data[source*6+corners[k]*2+1]);}
  out_uvs.data[dest*6+k*2]=uv.x;out_uvs.data[dest*6+k*2+1]=uv.y;
 }
}
@compute @workgroup_size(64)
fn build(@builtin(global_invocation_id) id:vec3<u32>) {
 if atomicLoad(&status.data[0])!=0u {return;}
 let i=id.x;let nv=requests.data[0];let nf=requests.data[1];let nr=requests.data[2];

 if i<nr {
  let a=requests.data[4+i*4];let b=requests.data[5+i*4];let t=bitcast<f32>(requests.data[6+i*4]);
  for(var k=0u;k<3u;k++){out_positions.data[(nv+i)*3+k]=positions.data[a*3+k]*(1.0-t)+positions.data[b*3+k]*t;}
 }
 if i>=nf {return;}
 let s=selections.data[i*2];
 if s==0u {
  return;
 }
 let r=s-1;let k=selections.data[i*2+1];let j=(k+1)%3;let c=(k+2)%3;
 let a=faces.data[i*3+k];let b=faces.data[i*3+j];let v=faces.data[i*3+c];
 let t=bitcast<f32>(requests.data[6+r*4]);
 var start=k;var end=j;if a!=requests.data[4+r*4] {start=j;end=k;}
 let uv=vec2(uvs.data[i*6+start*2],uvs.data[i*6+start*2+1])*(1.0-t)+vec2(uvs.data[i*6+end*2],uvs.data[i*6+end*2+1])*t;
 put_face(i,vec3(a,nv+r,v),i,vec3(k,3u,c),uv);
 put_face(nf+offsets.data[i],vec3(nv+r,b,v),i,vec3(3u,j,c),uv);
}

fn finite(x:f32)->bool { return abs(x)<=3.402823466e38; }
fn position(v:u32)->vec3<f32> {return vec3(out_positions.data[v*3],out_positions.data[v*3+1],out_positions.data[v*3+2]);}
@compute @workgroup_size(64)
fn verify(@builtin(global_invocation_id) id:vec3<u32>) {
 // Build has completed in an earlier dispatch. Reject uncertain numerical cases.
 let i=id.x;
 if i<requests.data[0]+requests.data[2] {
  let p=position(i);if !finite(p.x)||!finite(p.y)||!finite(p.z) {atomicOr(&status.data[0],8u);}
 }
 if i>=requests.data[1]+atomicLoad(&status.data[1]) {return;}
 let a=position(out_faces.data[i*3]);let b=position(out_faces.data[i*3+1]);let c=position(out_faces.data[i*3+2]);
 let u=b-a;let v=c-a;let n=cross(u,v);
 // Conservative f32 filter, including errors in subtraction. Values near
 // collinearity and subnormal magnitudes are unsupported and rejected.
 let au=abs(b)+abs(a);let av=abs(c)+abs(a);
 let bound=0.000003814697265625*(au.yzx*av.zxy+au.zxy*av.yzx)+vec3(1.17549435e-38);
 let certain=(abs(n.x)>bound.x && finite(n.x))||(abs(n.y)>bound.y && finite(n.y))||(abs(n.z)>bound.z && finite(n.z));
 if !certain {atomicOr(&status.data[0],8u);}
 for(var k=0u;k<6u;k++){if !finite(out_uvs.data[i*6+k]){atomicOr(&status.data[0],8u);}}
}
