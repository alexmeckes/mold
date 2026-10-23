# Anatomy modeling evidence

See [verification notes](verification.md) for results and bounded claims.

These drivers exercise authored surface paths, curve brushes, ARAP handles and
quad junction patches. Optimization is paused. Run from the workspace root with
a current release `mesh-cli`; each output directory must be new. Use disposable
paths under `artifacts/local/` for reruns.

```sh
CARGO_PROFILE_RELEASE_LTO=off cargo build --locked --release -p mesh-cli
python3 artifacts/anatomy-modeling-tools/verify-hand.py --out artifacts/local/anatomy-hand
python3 artifacts/anatomy-modeling-tools/verify-glove.py --out artifacts/local/anatomy-glove
python3 artifacts/anatomy-modeling-tools/verify-surface.py --out artifacts/local/anatomy-surface --glove-reference artifacts/local/anatomy-glove/reference/glove.native.json --glove-gpu artifacts/local/anatomy-glove/gpu/glove.native.json
```

The surface continuation needs the native paths emitted by the glove driver;
inspect its report before constructing that command. `--reference-only` is a
CPU preflight and does not establish GPU execution. Default acceptance requires
an actual GPU adapter. Reports name executors and record binary/input hashes.

The hand is a connected, deliberately coarse five-digit cage, with exact palm
pins and hard tip handles. The glove is an open fingerless back sheet authored
against the rest hand, with cuff and thumb coverage. It is not a closed garment,
collision-fitted clothing or finished character art. Pole layouts and surface
corridors remain explicit inputs. Cut seams are actual topology, not textures.

Native checkpoints retain full attributes and editing state; GLB exports retain
render attributes. OBJ previews are explicitly geometry/UV0 derivatives where
UV1 and colors cannot be represented. Historical evidence is never overwritten.

See [implementation scope](../../docs/anatomy-modeling-plan.md),
[API guide](../../docs/character-api.md) and
[verification conventions](../../CONTRIBUTING.md).
