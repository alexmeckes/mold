@group(0) @binding(0) var<storage, read> data: array<u32>;
@group(0) @binding(1) var<storage, read> queries: array<u32>;
@group(0) @binding(2) var<storage, read_write> results: array<u32>;
fn emit(i:u32,a:u32,b:u32) { results[2u*i]=min(a,b); results[2u*i+1u]=max(a,b); }
@compute @workgroup_size(64)
fn indexed(@builtin(global_invocation_id) id:vec3<u32>) {
 let i=id.x; if i>=arrayLength(&queries) { return; }
 let h=data[data[0]+queries[i]];
 let twin=data[data[2]+h];
 var b=0xffffffffu;
 if twin!=0xffffffffu { b=data[data[1]+twin]; }
 emit(i,data[data[1]+h],b);
}
@compute @workgroup_size(64)
fn patched(@builtin(global_invocation_id) id:vec3<u32>) {
 let i=id.x; if i>=arrayLength(&queries) { return; }
 let r=data[0]+queries[i]*5u;
 let base=data[r]; let a=data[r+1u]; let b=data[r+2u];
 var gb=0xffffffffu; if b!=0xffffffffu { gb=data[base+b]; }
 emit(i,data[base+a],gb);
}
