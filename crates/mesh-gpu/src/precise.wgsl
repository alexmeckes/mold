// Version 1: persistent f64 anchors remain on the host; the GPU evaluates only
// bounded f32 residual-space recipes. No world coordinate is packed as f32.
struct Words { d: array<u32>, }
@group(0) @binding(0) var<storage, read> recipes: Words;
@group(0) @binding(1) var<storage, read_write> result: Words;
// The pinned wgpu Metal compiler does not expose a no-fast-math option.
// A runtime integer mask makes each f32 rounding result observable as bits,
// preventing reassociation from algebraically erasing TwoSum's roundoff.
// The host owns this word and always uploads zero, preserving every value bit.
fn materialize(value: f32) -> f32 {
    return bitcast<f32>(bitcast<u32>(value) | recipes.d[1u]);
}
@compute @workgroup_size(64)
fn construct_precise_residuals(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= recipes.d[0] { return; }
    let base = 2u + i * 6u;
    for (var axis = 0u; axis < 3u; axis++) {
        let source = bitcast<f32>(recipes.d[base + axis]);
        let offset = bitcast<f32>(recipes.d[base + 3u + axis]);
        // Knuth TwoSum retains the rounding residual of this actual GPU add.
        // Explicit intermediate values match the diagnostic CPU oracle.
        let sum = materialize(source + offset);
        let recovered_offset = materialize(sum - source);
        let recovered_source = materialize(sum - recovered_offset);
        let source_error = materialize(source - recovered_source);
        let offset_error = materialize(offset - recovered_offset);
        let error = materialize(source_error + offset_error);
        result.d[i * 6u + axis] = bitcast<u32>(sum);
        result.d[i * 6u + 3u + axis] = bitcast<u32>(error);
    }
}
