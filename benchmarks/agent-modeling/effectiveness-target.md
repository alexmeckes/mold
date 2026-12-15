# Agent effectiveness target

For this project, a meaningful advantage means at least 25% lower median paired
end-to-end agent time (build plus a withheld native revision) against headless
Blender Python, with equal or better autonomous acceptance. Time both stages,
including discovery, scripting, export and self-checks. Exclude waiting between
stages and external grading. Preserve timeouts and failures (charge the stage
cap). Use the same model, reasoning, quality checks, available generic docs,
machine and budgets. Custom reusable public interfaces are allowed; prohibit
asset-specific recipes, grader access and cross-agent communication.

Use the modular wall as a development comparison. Freeze a candidate interface
before a confirmation batch. Require six independently specified held-out briefs
spanning at least three game-modeling families, both tools meeting the quality
gate on every pair, and a kernel win on all six (one-sided paired sign test,
p=1/64 against equiprobable wins). Also require the 25% median threshold.
This measures the sampled workflows with this model. Fix the brief list, limits
and grading contracts before starting confirmation. Keep confirmations separate
from development runs; retain failed batches and disclose repeated looks before
making a statistical claim. No timing inference from deterministic CLI replays.
