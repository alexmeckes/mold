# Kiln, Bevy & WASM Runtime Integration Guide

`mold-runtime` is Mold's lightweight, `#![forbid(unsafe_code)]` runtime crate for loading and
streaming `MOLDPAK1` binary asset packs, running static `TrimeshBvh` physics and `NavMesh`
pathfinding, and evaluating zero-allocation skeletal `CharacterAnimator` rigs.

It depends **only** on `serde`, `thiserror`, and `std` (plus optional `schemars` for authoring
tools)—with zero dependency on `mesh-model`, `num-bigint`, `png`, or `wgpu`. Disabling the
default `fs` feature yields a clean `wasm32-unknown-unknown` build suitable for browsers and
WebGPU engines such as **Kiln**, **Bevy**, or custom **`wgpu`** renderers.

---

## 1. Crate Setup (`Cargo.toml`)

### Native (`std::fs` + `FilePackSource`)

```toml
[dependencies]
mold-runtime = { path = "crates/mold-runtime" } # default features = ["fs"]
```

### Browser / WebAssembly (`wasm32-unknown-unknown`)

Disable the default `fs` feature so no filesystem APIs are pulled in:

```toml
[dependencies]
mold-runtime = { path = "crates/mold-runtime", default-features = false }
```

If you also author or bake assets inside a WASM worker/editor using the high-level `mold` crate,
both `mold-runtime --no-default-features` and `mold` check cleanly for `wasm32-unknown-unknown`:

```bash
cargo check --locked --offline --target wasm32-unknown-unknown -p mold-runtime --no-default-features
cargo check --locked --offline --target wasm32-unknown-unknown -p mesh-model -p mold
```

---

## 2. Implementing `PackSource` for HTTP `Range` Streaming

`MOLDPAK1` indexed archives (`MOLDPAK_FLAG_INDEXED`) store a compact 32-byte header followed by a
byte-offset directory table so clients can inspect the entire world catalog in `< 5%` of total
archive bytes and lazily stream only the meshes, textures, and world physics/nav sections needed
around the camera.

Implement [`PackSource`](../crates/mold-runtime/src/moldpack.rs) for your transport backend:

```rust
use mold_runtime::{PackSource, Result as RuntimeResult};

pub struct HttpRangePackSource {
    url: String,
    total_len: u64,
    bytes_read: u64,
}

impl PackSource for HttpRangePackSource {
    fn total_len(&self) -> u64 {
        self.total_len
    }

    fn read_range(&mut self, offset: u64, len: usize) -> RuntimeResult<Vec<u8>> {
        // Issue HTTP GET with header:
        //   Range: bytes={offset}-{offset + len - 1}
        // On wasm32, prefetch ranges asynchronously into a small page cache or
        // service-worker cache and return the exact requested byte slice here.
        let _ = (&self.url, offset, len);
        todo!("return exact `len` bytes from HTTP Range fetch")
    }

    fn bytes_read(&self) -> Option<u64> {
        Some(self.bytes_read)
    }
}
```

Built-in `PackSource` implementations included out of the box:

- `MemoryPackSource`: wraps an owned `Vec<u8>` (works on native and `wasm32`, tracks `bytes_read()`).
- `FilePackSource` (`feature = "fs"`): uses `std::fs::File` (`Seek` + `read_exact`) to stream
  directly from disk without loading the full `.moldpack` file into RAM.
- `&[u8]`: zero-wrapper in-memory slice reader.

See the runnable standalone example at
[`crates/mold-runtime/examples/kiln_range_streamer.rs`](../crates/mold-runtime/examples/kiln_range_streamer.rs)
for a complete instrumented HTTP `Range` streaming demonstration:

```bash
cargo run --locked --offline -p mold-runtime --example kiln_range_streamer
```

---

## 3. `WorldStreamer` Frustum Culling & Dirty-Tracked GPU Instance Batching

In your Kiln / Bevy / `wgpu` render loop, open a `WorldStreamer` over your `PackSource`, stream
assets by camera radius with hysteresis (`unload_radius >= load_radius`), cull against the camera
frustum, and upload GPU instance buffers **only** when `batch.dirty == true`:

```rust
use mold_runtime::{Frustum, PackSource, WorldStreamer};

pub fn update_world_frame(
    streamer: &mut WorldStreamer,
    camera_pos: [f32; 3],
    view_proj_col_major: [f32; 16],
) -> mold_runtime::Result<()> {
    // 1. Stream nearby assets in and evict distant assets cleanly (per-tile terrain grids
    //    insert/evict incrementally with zero global rebuilds).
    let delta = streamer.update_camera(camera_pos, 45.0, 65.0)?;
    for name in &delta.loaded {
        if let Some(asset) = streamer.loaded_asset(name) {
            // Upload `asset.lods` vertex/index buffers and `asset.textures` PNGs to wgpu.
            let _ = asset;
        }
    }
    for name in &delta.unloaded {
        // Release GPU vertex/texture buffers for `name`.
        let _ = name;
    }

    // 2. Build camera frustum:
    //    - Use `Frustum::from_view_proj_zero_to_one` for wgpu / Metal / DX12 (z in [0, 1]).
    //    - Use `Frustum::from_view_proj` for WebGL / OpenGL (z in [-1, 1]).
    let frustum = Frustum::from_view_proj_zero_to_one(view_proj_col_major);

    // 3. Cull instances and emit dirty-tracked `(asset_name, lod_index)` GPU batches.
    let batches = streamer.build_instance_batches(&frustum, camera_pos);
    for batch in &batches {
        if batch.dirty {
            // Upload `batch.transforms: Vec<[f32; 16]>` to the GPU instance storage buffer.
            let _ = (&batch.asset_name, batch.lod_index, batch.generation);
        }
        // Issue `draw_indexed_instanced` using `batch.transforms.len()`.
    }

    // 4. Zero-allocation terrain ground sampling (< 1 us per query).
    if let Some(sample) = streamer.sample_terrain_ref(camera_pos[0], camera_pos[1]) {
        let _ground_z = sample.height;
        let _ground_normal = sample.normal;
    }

    Ok(())
}
```

> **Coordinate convention:** Mold and `MOLDPAK1` store scene geometry and transforms in
> right-handed **Z-up** coordinates. When integrating into a Y-up renderer (e.g., Bevy or glTF
> scenes), apply a single root `Rx(-90°)` rotation (`[-√2/2, 0, 0, √2/2]`) or swizzle at upload.

---

## 4. Runtime Static Physics (`TrimeshBvh`) & Navigation (`NavMesh`)

When a pack is authored with world physics and navigation data
(`MOLDPAK_FLAG_WORLD_PHYSICS_NAV`), `MoldPack::load_world_data_from_source` reads **only** the
32-byte header, trailing 8-byte footer offset, and the `WorldPhysicsNav` section—without fetching
any visual mesh or texture bytes:

```rust
use mold_runtime::{MoldPack, NavPathScratch, PackSource};

pub fn query_world_physics_and_nav<S: PackSource>(source: &mut S) -> mold_runtime::Result<()> {
    let world = MoldPack::load_world_data_from_source(source)?;

    // Static SAH BVH2 raycast, sphere-cast, and capsule-sweep (zero heap allocations).
    if let Some(bvh) = world.trimesh_bvhs.get("zone_0_0") {
        let _ray_hit = bvh.raycast([8.0, 6.0, 10.0], [0.0, 0.0, -1.0], 25.0);
        let _capsule_hit = bvh.sweep_capsule(
            [8.0, 6.0, 3.0],
            [8.0, 6.0, 4.2],
            0.35,
            [0.0, 0.0, -4.0],
        );
    }

    // Reusable zero-allocation A* + Simple Stupid Funnel pathfinder.
    if let Some(navmesh) = world.navmeshes.get("ruin_valley_nav") {
        let mut scratch = NavPathScratch::with_capacity(navmesh.polys.len());
        if let Some(waypoints) = navmesh.find_path_into([1.0, 1.0, 0.0], [18.0, 9.0, 0.0], &mut scratch) {
            for wp in waypoints {
                let _ = wp;
            }
        }
    }

    Ok(())
}
```

For multi-chunk worlds loaded independently, call `stitch_navmesh_chunks(&chunks, border_tol)` to
connect chunk-border `NavPortal`s into a single traversable navigation graph.

---

## 5. Zero-Allocation `CharacterAnimator` Frame Loop

`CharacterAnimator` evaluates clips, crossfades, analytic two-bone IK, spring-bone physics chains,
attachment sockets, and world-space ragdoll capsules directly into pre-allocated slices:

```rust
use mold_runtime::{CharacterAnimator, PackAsset};

pub fn tick_character(
    animator: &mut CharacterAnimator,
    dt_sec: f32,
    left_foot_target: [f32; 3],
) {
    // Advance playback/crossfade clocks and spring-bone Verlet chains.
    animator.tick(dt_sec);

    // Evaluate joint skin matrices, morph weights, sockets, and ragdoll capsules in place.
    animator.evaluate();

    // Optional analytic two-bone IK (e.g., foot planting on `sample_terrain_ref` height).
    let _ = animator.apply_two_bone_ik("leg_l", "shin_l", "foot_l", left_foot_target, [0.0, 1.0, 0.0]);

    // Upload contiguous slices directly to GPU uniform/storage buffers (zero per-frame allocs).
    let _skin_matrices: &[[f32; 16]] = animator.skin_matrices();
    let _morph_weights: &[f32] = animator.morph_weights();
    let _weapon_hand: Option<[f32; 16]> = animator.socket_world_matrix("hand_r_socket");
    let _hitboxes = animator.ragdoll_world_capsules();
}

pub fn create_animator(asset: &PackAsset) -> mold_runtime::Result<CharacterAnimator> {
    let skin = asset
        .skin
        .clone()
        .ok_or_else(|| mold_runtime::RuntimeError::Invalid("asset has no PackSkin".into()))?;
    let mut anim = CharacterAnimator::from_pack_skin(skin)?;
    anim.play_clip("idle", true)?;
    Ok(anim)
}
```

---

## 6. Related Documentation

- [Documentation guide](README.md)
- [Mold Constitution](../CONSTITUTION.md)
- [Architecture](architecture.md)
- [Standalone range-streaming example](../crates/mold-runtime/examples/kiln_range_streamer.rs)
