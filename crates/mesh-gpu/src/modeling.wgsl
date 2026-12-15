// CPU plans persistent IDs/regions/recipes; GPU constructs positions and rings.
struct Words { d:array<u32>, }
@group(0) @binding(0) var<storage,read> source:Words;
@group(0) @binding(1) var<storage,read> plan:Words;
@group(0) @binding(2) var<storage,read_write> result:Words;
// Match the CPU oracle's individual f32 multiply/add operation boundaries.
// As in precise.wgsl, the runtime integer mask makes rounded value bits
// observable so Metal cannot contract or reassociate these operations.
// The host always uploads zero in this reserved header word.
fn materialize(value:f32)->f32 {
 return bitcast<f32>(bitcast<u32>(value)|plan.d[5u]);
}
fn vertex_index(low:u32,high:u32)->u32 {
 var lo=0u;var hi=plan.d[0];
 loop {if lo>=hi{break;}let mid=lo+(hi-lo)/2u;let p=12u+mid*16u;
  if plan.d[p+1u]<high||(plan.d[p+1u]==high&&plan.d[p]<low){lo=mid+1u;}else{hi=mid;}
 }
 if lo<plan.d[0] {let p=12u+lo*16u;if plan.d[p]==low&&plan.d[p+1u]==high{return lo;}}
 return 0xffffffffu;
}
@compute @workgroup_size(64) fn construct_positions(@builtin(global_invocation_id) id:vec3<u32>){
 let v=id.x;if v>=plan.d[0]{return;}let p=12u+v*16u;var weighted:vec3<f32>=vec3<f32>(0.0);
 let out=v*5u;result.d[out]=plan.d[p];result.d[out+1u]=plan.d[p+1u];
 if plan.d[6u]!=0u {
  for(var k=0u;k<3u;k++){result.d[out+2u+k]=plan.d[p+13u+k];}
  return;
 }
 for(var j=0u;j<plan.d[p+3u];j++){
  let term=plan.d[p+2u]+j*2u;let src=plan.d[term]*5u;let weight=bitcast<f32>(plan.d[term+1u]);
  for(var k=0u;k<3u;k++){let product=materialize(bitcast<f32>(source.d[src+2u+k])*weight);weighted[k]=materialize(weighted[k]+product);}
 }
 for(var row=0u;row<3u;row++){
  let m=p+4u+row*3u;let x=materialize(bitcast<f32>(plan.d[m])*weighted.x);let y=materialize(bitcast<f32>(plan.d[m+1u])*weighted.y);let z=materialize(bitcast<f32>(plan.d[m+2u])*weighted.z);
  let xy=materialize(x+y);let xyz=materialize(xy+z);let position=materialize(xyz+bitcast<f32>(plan.d[p+13u+row]));result.d[out+2u+row]=bitcast<u32>(position);
 }
}
fn source_corner(face:u32,corner:u32)->u32 {return plan.d[11]+(source.d[plan.d[7]+face*5u+3u]+corner)*3u;}
@compute @workgroup_size(64) fn construct_faces(@builtin(global_invocation_id) id:vec3<u32>){
 let f=id.x;if f>=plan.d[1]{return;}let p=plan.d[4]+f*12u;let dst=plan.d[8]+f*5u;
 result.d[dst]=plan.d[p];result.d[dst+1u]=plan.d[p+1u];result.d[dst+2u]=plan.d[p+2u];result.d[dst+3u]=plan.d[p+3u];result.d[dst+4u]=plan.d[p+4u];
 let kind=plan.d[p+5u];let source_face=plan.d[p+6u];
 for(var k=0u;k<plan.d[p+4u];k++){
  let out=plan.d[9]+(plan.d[p+3u]+k)*3u;var vertex=0xffffffffu;var uv:vec2<u32>;
  if kind==2u {
   // Compact side recipe derives four corners from one source edge and two new IDs.
   let n=source.d[plan.d[7]+source_face*5u+4u];let corner=(plan.d[p+7u]+select(0u,1u,k==1u))%n;
   if k<2u {let src=source_corner(source_face,corner);let old=source.d[src];let v=old*5u;vertex=vertex_index(source.d[v],source.d[v+1u]);}
   else if k==2u {vertex=vertex_index(plan.d[p+10u],plan.d[p+11u]);}
   else {vertex=vertex_index(plan.d[p+8u],plan.d[p+9u]);}
   uv=vec2<u32>(bitcast<u32>(select(0.0,1.0,k==1u||k==2u)),bitcast<u32>(select(0.0,1.0,k>=2u)));
  } else if kind==0u {
   let src=source_corner(source_face,k);let old=source.d[src];let v=old*5u;vertex=vertex_index(source.d[v],source.d[v+1u]);uv=vec2<u32>(source.d[src+1u],source.d[src+2u]);
  } else {
   let c=plan.d[p+7u]+k*6u;vertex=vertex_index(plan.d[c+1u],plan.d[c+2u]);
   if plan.d[c]==0u {let src=plan.d[11]+plan.d[c+3u]*3u;uv=vec2<u32>(source.d[src+1u],source.d[src+2u]);}
   else {uv=vec2<u32>(plan.d[c+4u],plan.d[c+5u]);}
  }
  result.d[out]=vertex;result.d[out+1u]=uv.x;result.d[out+2u]=uv.y;
 }
}
