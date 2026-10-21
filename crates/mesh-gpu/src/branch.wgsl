struct W {d:array<u32>,} struct A {d:array<atomic<u32>>,}
@group(0) @binding(0) var<storage,read> base:W;
@group(0) @binding(1) var<storage,read> cfg:W;
@group(0) @binding(2) var<storage,read_write> data:W;
@group(0) @binding(3) var<storage,read_write> state:A;
@group(0) @binding(4) var<storage,read_write> output:W;
@group(0) @binding(5) var<storage,read_write> scoring:W;
fn st(b:u32,k:u32)->u32{return atomicLoad(&state.d[b*8+k]);}
fn off(b:u32)->u32{return b*cfg.d[5];}
fn slot(b:u32,p:u32)->u32 {if cfg.d[6]!=0u{return p;}for(var s=0u;s<cfg.d[4];s++){if data.d[off(b)+s]==p+1u{return s;}}return 0xffffffffu;}
fn face(b:u32,f:u32,k:u32)->u32{let nf=cfg.d[1];let ps=cfg.d[3];let ns=cfg.d[4];if f>=nf{return data.d[off(b)+ns+ns*ps*9u+(f-nf)*9u+k];}let s=slot(b,f/ps);if s==0xffffffffu{return base.d[cfg.d[0]*3u+f*9u+k];}return data.d[off(b)+ns+s*ps*9u+(f%ps)*9u+k];}
fn ensure(b:u32,f:u32)->u32{let nf=cfg.d[1];let ps=cfg.d[3];let ns=cfg.d[4];if f>=nf{return off(b)+ns+ns*ps*9u+(f-nf)*9u;}let p=f/ps;var s=slot(b,p);if s==0xffffffffu{for(var j=0u;j<ns;j++){if data.d[off(b)+j]==0u{s=j;break;}}if s==0xffffffffu{atomicOr(&state.d[b*8],32u);return 0u;}data.d[off(b)+s]=p+1u;for(var j=0u;j<ps;j++){if p*ps+j<nf {for(var k=0u;k<9u;k++){data.d[off(b)+ns+s*ps*9u+j*9u+k]=base.d[cfg.d[0]*3u+(p*ps+j)*9u+k];}}}}return off(b)+ns+s*ps*9u+(f%ps)*9u;}
fn pos(b:u32,v:u32,k:u32)->f32{if v<cfg.d[0]{return bitcast<f32>(base.d[v*3u+k]);}return bitcast<f32>(data.d[off(b)+cfg.d[4]+cfg.d[4]*cfg.d[3]*9u+72u+(v-cfg.d[0])*3u+k]);}
@compute @workgroup_size(64) fn initialize(@builtin(global_invocation_id) id:vec3<u32>){let b=id.y;let f=id.x;if f==0u {atomicStore(&state.d[b*8+2],cfg.d[1]);atomicStore(&state.d[b*8+3],0xffffffffu);atomicStore(&state.d[b*8+4],0xffffffffu);}if cfg.d[6]!=0u && f<cfg.d[1] {let ps=cfg.d[3];let ns=cfg.d[4];let p=f/ps;if f%ps==0u {data.d[off(b)+p]=p+1u;}let dst=off(b)+ns+p*ps*9u+(f%ps)*9u;for(var k=0u;k<9u;k++){data.d[dst+k]=base.d[cfg.d[0]*3u+f*9u+k];}}}
@compute @workgroup_size(64) fn search(@builtin(global_invocation_id) id:vec3<u32>){let b=id.y;let step=st(b,1u);if st(b,0u)!=0u||step>=cfg.d[8u+b*13u]||id.x>=st(b,2u){return;}let r=9u+b*13u+step*3u;let a=cfg.d[r];let z=cfg.d[r+1u];let t=bitcast<f32>(cfg.d[r+2u]);if a==z||a>=cfg.d[0]+step||z>=cfg.d[0]+step||!(t>0.0&&t<1.0){atomicOr(&state.d[b*8],8u);return;}for(var k=0u;k<3u;k++){let x=face(b,id.x,k);let y=face(b,id.x,(k+1u)%3u);if (x==a&&y==z)||(x==z&&y==a){atomicAdd(&state.d[b*8+5],1u);atomicMin(&state.d[b*8+3],id.x);atomicMax(&state.d[b*8+6],id.x+1u);}}}
@compute @workgroup_size(64) fn build(@builtin(global_invocation_id) id:vec3<u32>){if id.x!=0u{return;}let b=id.y;let step=st(b,1u);if st(b,0u)!=0u||step>=cfg.d[8u+b*13u]{return;}let count=st(b,5u);if count==0u||count>2u{atomicOr(&state.d[b*8],select(4u,2u,count==0u));return;}let r=9u+b*13u+step*3u;let a=cfg.d[r];let z=cfg.d[r+1u];let t=bitcast<f32>(cfg.d[r+2u]);let v=cfg.d[0]+step;for(var k=0u;k<3u;k++){let p=pos(b,a,k)*(1.0-t)+pos(b,z,k)*t;if (bitcast<u32>(p)&0x7f800000u)==0x7f800000u {atomicOr(&state.d[b*8],64u);return;}data.d[off(b)+cfg.d[4]+cfg.d[4]*cfg.d[3]*9u+72u+step*3u+k]=bitcast<u32>(p);}
 let nf=st(b,2u);for(var j=0u;j<count;j++){let f=select(st(b,3u),st(b,6u)-1u,j==1u);var old:array<u32,9>;for(var k=0u;k<9u;k++){old[k]=face(b,f,k);}var corner=0u;for(var k=0u;k<3u;k++){if (old[k]==a&&old[(k+1u)%3u]==z)||(old[k]==z&&old[(k+1u)%3u]==a){corner=k;}}let next=(corner+1u)%3u;let third=(corner+2u)%3u;var start=corner;var end=next;if old[corner]!=a{start=next;end=corner;}var uv:array<u32,2>;for(var k=0u;k<2u;k++){uv[k]=bitcast<u32>(bitcast<f32>(old[3u+start*2u+k])*(1.0-t)+bitcast<f32>(old[3u+end*2u+k])*t);if (uv[k]&0x7f800000u)==0x7f800000u {atomicOr(&state.d[b*8],64u);return;}}record_changed(b,f);let d=ensure(b,f);let e=ensure(b,nf+j);data.d[d]=old[corner];data.d[d+1u]=v;data.d[d+2u]=old[third];data.d[e]=v;data.d[e+1u]=old[next];data.d[e+2u]=old[third];for(var k=0u;k<2u;k++){data.d[d+3u+k]=old[3u+corner*2u+k];data.d[d+5u+k]=uv[k];data.d[d+7u+k]=old[3u+third*2u+k];data.d[e+3u+k]=uv[k];data.d[e+5u+k]=old[3u+next*2u+k];data.d[e+7u+k]=old[3u+third*2u+k];}}
 atomicStore(&state.d[b*8+2],nf+count);
}
@compute @workgroup_size(64) fn advance(@builtin(global_invocation_id) id:vec3<u32>){if id.x!=0u{return;}let b=id.y;if st(b,0u)==0u&&st(b,1u)<cfg.d[8u+b*13u]{atomicAdd(&state.d[b*8+1],1u);}atomicStore(&state.d[b*8+3],0xffffffffu);atomicStore(&state.d[b*8+5],0u);atomicStore(&state.d[b*8+6],0u);}
@compute @workgroup_size(64) fn materialize(@builtin(global_invocation_id) id:vec3<u32>){let b=id.y;let i=id.x;if st(b,0u)!=0u{return;}let vc=cfg.d[0]+4u;let fc=cfg.d[1]+8u;let dst=b*(vc*3u+fc*9u);if i<cfg.d[0]+st(b,1u){for(var k=0u;k<3u;k++){if i<cfg.d[0]{output.d[dst+i*3u+k]=base.d[i*3u+k];}else{output.d[dst+i*3u+k]=data.d[off(b)+cfg.d[4]+cfg.d[4]*cfg.d[3]*9u+72u+(i-cfg.d[0])*3u+k];}}}if i<st(b,2u){for(var k=0u;k<9u;k++){output.d[dst+vc*3u+i*9u+k]=face(b,i,k);}}}
// A single device invocation reduces at most 128 resident candidates. No scores leave the device.
@compute @workgroup_size(1) fn select_winner(){
 let t=8u+cfg.d[2]*13u;
 var winner=0xffffffffu; var best=bitcast<f32>(0x7f800000u);
 for(var b=0u;b<cfg.d[2];b++){
  let steps=st(b,1u);
  if st(b,0u)!=0u || steps==0u {continue;}
  let v=cfg.d[0]+steps-1u;
  let x=pos(b,v,0u)-bitcast<f32>(cfg.d[t]);
  let y=pos(b,v,1u)-bitcast<f32>(cfg.d[t+1u]);
  let z=pos(b,v,2u)-bitcast<f32>(cfg.d[t+2u]);
  let xx=x*x; let yy=y*y; let zz=z*z; let xy=xx+yy; let score=xy+zz;
  if (bitcast<u32>(score)&0x7f800000u)==0x7f800000u {continue;}
  if score<best {winner=b;best=score;}
 }
 output.d[0]=winner;output.d[1]=bitcast<u32>(best);
 if winner!=0xffffffffu {output.d[2]=st(winner,1u);output.d[3]=st(winner,2u);}
}
@compute @workgroup_size(64) fn materialize_winner(@builtin(global_invocation_id) id:vec3<u32>){
 let b=cfg.d[8u+cfg.d[2]*13u+5u];let i=id.x;let vc=cfg.d[0]+4u;
 if i<cfg.d[0]+st(b,1u){for(var k=0u;k<3u;k++){if i<cfg.d[0]{output.d[i*3u+k]=base.d[i*3u+k];}else{output.d[i*3u+k]=data.d[off(b)+cfg.d[4]+cfg.d[4]*cfg.d[3]*9u+72u+(i-cfg.d[0])*3u+k];}}}
 if i<st(b,2u){for(var k=0u;k<9u;k++){output.d[vc*3u+i*9u+k]=face(b,i,k);}}
}

// Nine tail words: count and <=8 distinct changed base face IDs. Every build
// records here, including DenseCopy (where ensure() does not need to copy).
fn changed_offset(b:u32)->u32{return off(b)+cfg.d[5]-9u;}
fn record_changed(b:u32,f:u32){
 if f>=cfg.d[1]{return;}
 let o=changed_offset(b);let count=data.d[o];
 for(var j=0u;j<count;j++){if data.d[o+1u+j]==f{return;}}
 if count>=8u{atomicOr(&state.d[b*8u],128u);return;}
 data.d[o+1u+count]=f;data.d[o]=count+1u;
}
fn current_edge(b:u32,f:u32,a:u32,z:u32)->bool{
 for(var k=0u;k<3u;k++){
  let x=face(b,f,k);let y=face(b,f,(k+1u)%3u);
  if (x==a&&y==z)||(x==z&&y==a){return true;}
 }
 return false;
}
// One invocation/branch: binary-search immutable original incidence, then
// inspect only its <=2 faces, <=8 changed base faces and <=8 appended faces.
@compute @workgroup_size(1) fn search_indexed(@builtin(global_invocation_id) id:vec3<u32>){
 let b=id.y;let step=st(b,1u);
 if st(b,0u)!=0u||step>=cfg.d[8u+b*13u]{return;}
 let r=9u+b*13u+step*3u;let a=cfg.d[r];let z=cfg.d[r+1u];let t=bitcast<f32>(cfg.d[r+2u]);
 if a==z||a>=cfg.d[0]+step||z>=cfg.d[0]+step||!(t>0.0&&t<1.0){atomicOr(&state.d[b*8u],8u);return;}
 let ka=min(a,z);let kb=max(a,z);let start=cfg.d[0]*3u+cfg.d[1]*9u;
 var lo=0u;var hi=cfg.d[7];
 loop{if lo>=hi{break;}let mid=lo+(hi-lo)/2u;let o=start+mid*4u;
  if base.d[o]<ka||(base.d[o]==ka&&base.d[o+1u]<kb){lo=mid+1u;}else{hi=mid;}
 }
 var candidates:array<u32,18>;var count=0u;
 if lo<cfg.d[7]{let o=start+lo*4u;if base.d[o]==ka&&base.d[o+1u]==kb{
  candidates[count]=base.d[o+2u];count++;
  if base.d[o+3u]!=0xffffffffu{candidates[count]=base.d[o+3u];count++;}
 }}
 let changed=changed_offset(b);
 for(var j=0u;j<data.d[changed];j++){candidates[count]=data.d[changed+1u+j];count++;}
 for(var f=cfg.d[1];f<st(b,2u);f++){candidates[count]=f;count++;}
 for(var j=0u;j<count;j++){
  let f=candidates[j];var duplicate=false;
  for(var k=0u;k<j;k++){if candidates[k]==f{duplicate=true;break;}}
  if !duplicate&&current_edge(b,f,a,z){
   atomicAdd(&state.d[b*8u+5u],1u);atomicMin(&state.d[b*8u+3u],f);atomicMax(&state.d[b*8u+6u],f+1u);
  }
 }
}

fn finite_score(x:f32)->bool{return (bitcast<u32>(x)&0x7f800000u)!=0x7f800000u;}
fn score_tail()->u32{return 8u+cfg.d[2]*13u;}
fn base_centroid(f:u32)->vec3<f32>{
 let o=cfg.d[0]*3u+cfg.d[1]*9u+cfg.d[7]*4u+f*3u;
 return vec3<f32>(bitcast<f32>(base.d[o]),bitcast<f32>(base.d[o+1u]),bitcast<f32>(base.d[o+2u]));
}
fn candidate_centroid(b:u32,f:u32)->vec3<f32>{
 var c:vec3<f32>;
 for(var k=0u;k<3u;k++){
  let a=pos(b,face(b,f,0u),k);let z=pos(b,face(b,f,1u),k);let d=pos(b,face(b,f,2u),k);
  let az=a+z;let azd=az+d;c[k]=azd*(1.0/3.0);
 }
 return c;
}
fn score_target()->vec3<f32>{let t=score_tail();return vec3<f32>(bitcast<f32>(cfg.d[t]),bitcast<f32>(cfg.d[t+1u]),bitcast<f32>(cfg.d[t+2u]));}
fn radial_weight(c:vec3<f32>,center:vec3<f32>)->f32{
 let invalid=bitcast<f32>(0x7fc00000u);
 if !finite_score(c.x)||!finite_score(c.y)||!finite_score(c.z){return invalid;}
 let dx=c.x-center.x;let dy=c.y-center.y;let dz=c.z-center.z;
 let xx=dx*dx;let yy=dy*dy;let zz=dz*dz;let xy=xx+yy;let distance=xy+zz;
 if !finite_score(distance){return invalid;}
 let scaled=bitcast<f32>(cfg.d[score_tail()+4u])*distance;let denominator=1.0+scaled;
 if !finite_score(denominator){return invalid;}
 return 1.0/denominator;
}
@compute @workgroup_size(64) fn prepare_target(@builtin(global_invocation_id) id:vec3<u32>){
 if id.x>=cfg.d[1]{return;}
 scoring.d[id.x]=bitcast<u32>(radial_weight(base_centroid(id.x),score_target()));
}
var<workgroup> score_leaves:array<f32,64>;
// Immutable per-branch metadata is shared by all 64 face lanes. Only integer
// dirty-face lookup and load placement change; the
// centroid, radial field, term arithmetic and reduction tree are identical.
var<workgroup> tile_status:u32;
var<workgroup> tile_steps:u32;
var<workgroup> tile_faces:u32;
var<workgroup> tile_anchor:vec3<f32>;
var<workgroup> tile_dirty_low:u32;
var<workgroup> tile_dirty_high:u32;
@compute @workgroup_size(64) fn score_tiles(@builtin(workgroup_id) group:vec3<u32>,@builtin(local_invocation_index) lane:u32){
 let b=group.y;let f=group.x*64u+lane;var term=0.0;
 if lane==0u{
  tile_status=st(b,0u);tile_steps=st(b,1u);tile_faces=st(b,2u);
  tile_anchor=vec3<f32>(0.0);tile_dirty_low=0u;tile_dirty_high=0u;
  // No appended vertex exists when steps==0; never form nv+steps-1 then.
  if tile_status==0u&&tile_steps>0u{
   let v=cfg.d[0]+tile_steps-1u;
   tile_anchor=vec3<f32>(pos(b,v,0u),pos(b,v,1u),pos(b,v,2u));
   let co=changed_offset(b);
   for(var j=0u;j<data.d[co];j++){
    let changed=data.d[co+1u+j];
    if changed/64u==group.x{
     let bit=changed%64u;
     if bit<32u{tile_dirty_low=tile_dirty_low|(1u<<bit);}
     else{tile_dirty_high=tile_dirty_high|(1u<<(bit-32u));}
    }
   }
  }
 }
 // Uniform across every lane, including failed branches and empty programs.
 workgroupBarrier();
 if tile_status==0u&&tile_steps>0u&&f<tile_faces{
  var dirty=f>=cfg.d[1];
  if lane<32u{dirty=dirty||((tile_dirty_low&(1u<<lane))!=0u);}
  else{dirty=dirty||((tile_dirty_high&(1u<<(lane-32u)))!=0u);}
  var c:vec3<f32>;var target_weight:f32;
  if dirty {c=candidate_centroid(b,f);target_weight=radial_weight(c,score_target());}
  else {c=base_centroid(f);target_weight=bitcast<f32>(scoring.d[f]);}
  let anchor_weight=radial_weight(c,tile_anchor);let residual=anchor_weight-target_weight;term=residual*residual;
  if !finite_score(term){term=bitcast<f32>(0x7f800000u);}
 }
 score_leaves[lane]=term;workgroupBarrier();
 for(var stride=32u;stride>0u;stride=stride/2u){
  if lane<stride{score_leaves[lane]=score_leaves[lane]+score_leaves[lane+stride];}
  workgroupBarrier();
 }
 if lane==0u{let tiles=(cfg.d[1]+8u+63u)/64u;scoring.d[cfg.d[1]+b*tiles+group.x]=bitcast<u32>(score_leaves[0]);}
}
// Tile partials retain CPU's ascending summation order, one branch per workgroup.
@compute @workgroup_size(1) fn reduce_brush(@builtin(workgroup_id) group:vec3<u32>){
 let b=group.y;let tiles=(cfg.d[1]+8u+63u)/64u;var score=bitcast<f32>(0x7f800000u);
 if st(b,0u)==0u&&st(b,1u)>0u&&st(b,2u)>0u{
  var sum=0.0;for(var tile=0u;tile<tiles;tile++){sum=sum+bitcast<f32>(scoring.d[cfg.d[1]+b*tiles+tile]);}
  score=sum/f32(st(b,2u));
 }
 scoring.d[cfg.d[1]+cfg.d[2]*tiles+b]=bitcast<u32>(score);
}
@compute @workgroup_size(1) fn select_brush(){
 let tiles=(cfg.d[1]+8u+63u)/64u;var winner=0xffffffffu;var best=bitcast<f32>(0x7f800000u);
 for(var b=0u;b<cfg.d[2];b++){
  if st(b,0u)!=0u||st(b,1u)==0u||st(b,2u)==0u{continue;}
  let score=bitcast<f32>(scoring.d[cfg.d[1]+cfg.d[2]*tiles+b]);
  if finite_score(score)&&score<best{winner=b;best=score;}
 }
 output.d[0]=winner;output.d[1]=bitcast<u32>(best);
 if winner!=0xffffffffu{output.d[2]=st(winner,1u);output.d[3]=st(winner,2u);}
}
