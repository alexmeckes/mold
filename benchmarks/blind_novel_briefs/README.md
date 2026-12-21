# Blind Novel-Brief Agent Benchmark Harness (`Mold` vs. `Blender`)

This directory provides a **fair, reproducible, zero-dependency** blind evaluation harness aligned with `CONSTITUTION.md` Article IV (*Evidence Over Claims*).

Unlike throughput benchmarks (`scripts/agent_modeling_benchmark.py`) or single-call preset demos, every brief in `briefs.json` specifies novel, dimensioned multi-feature geometry that **neither Mold nor Blender can complete with a single bespoke preset call**, and every submitted `.glb` is graded by an independent binary glTF 2.0 validator (`grade_glb.py`).

---

## Briefs (`briefs.json`)

| ID | Category | Key Independent Acceptance Gates |
| --- | --- | --- |
| `b01_stepped_mounting_flange` | CAD mechanical | Exact `0.24 × 0.06 × 0.24 m` stepped flange, watertight manifold, finite unit normals, clean UV0 |
| `b02_curved_cable_bracket` | CAD Boolean | `0.18 × 0.10 × 0.14 m` concave saddle bracket, watertight manifold, clean UV0 |
| `b03_dungeon_archway_module` | Environment / VHACD | `3.0 × 3.2 × 0.8 m` archway, **unobstructed navigable doorway SAT clearance check**, UV0 + UV1 (`<= 2%` overlap), 3+ embedded PBR textures |
| `b04_articulated_lantern_prop` | Hard-surface assembly | `0.24 × 0.42 × 0.24 m`, `>= 3` mesh nodes, watertight parts, `KHR_materials_emissive_strength > 1.0` |
| `b05_sculpted_relic_totem` | Organic high→low bake | `0.50 × 1.40 × 0.50 m`, `<= 8,000` tris, clean UV0 (`<= 2%` overlap), 4 embedded PBR maps (albedo/MR/normal/AO) |
| `b06_biped_automaton_rig` | Rigged character | `>= 12` joints, `>= 2` animation clips, normalized weights, **zero cross-limb weight bleed across `X=0`** |

---

## Fair Blind Trial Protocol

To produce publishable head-to-head evidence under `CONSTITUTION.md` Art. IV:

1. **Pin both environments & the LLM model:** Record exact `mold --version` / git SHA, exact `blender --version`, exact model ID & reasoning budget, and host hardware.
2. **Isolate both arms (strict blinding):**
   - Launch fresh, separate agent sessions for **Arm A (Mold MCP/CLI)** and **Arm B (headless Blender Python)** in disjoint scratch directories.
   - Give both agents the **verbatim `prompt` string** from `briefs.json` and the exact glTF 2.0 coordinate convention (`Y-up`, meters).
   - Withhold `grade_glb.py` source and grading feedback until both submissions are sealed and hashed (`sha256sum`).
3. **Measure all five dimensions honestly (never cherry-pick one):**
   - **Independent Pass Rate:** `passed` / `6` from `grade_glb.py`.
   - **End-to-End Agent Authoring Time (s):** Wall-clock from prompt delivery to sealed `.glb` submission (including retries and visual inspection).
   - **Cold & Warm Script Execution Latency (ms):** Re-running each arm's final authoring script standalone.
   - **Script Brevity (LOC):** Non-empty, non-comment lines in the final reproducible script.
   - **Honest Friction Log:** Every rejection, schema ambiguity, missing capability, or workaround observed in either arm.
4. **Commit reproducible evidence before citing results:** Any headline claim citing this suite must retain the exact scripts, SHA-256 hashes, and raw `grade_glb.py` JSON scorecards.

---

## Usage & Self-Test

Grade any submitted `.glb`:

```sh
python3 benchmarks/blind_novel_briefs/grade_glb.py \
  --brief b03_dungeon_archway_module \
  --glb artifacts/local/archway.glb \
  --out artifacts/local/archway_scorecard.json
```

Run the independent grader self-tests (zero external packages required):

```sh
python3 -m unittest benchmarks/blind_novel_briefs/test_grade_glb.py
```
