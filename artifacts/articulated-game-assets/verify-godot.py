#!/usr/bin/env python3
"""Import a generated GLB into an isolated Godot project and compare Rust poses.
No connected editor, existing project, network resource, or global setting is used.
"""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import struct
import re
from urllib.parse import unquote

parser = argparse.ArgumentParser()
parser.add_argument("glb", type=Path)
parser.add_argument("expectations", type=Path)
parser.add_argument("--project", type=Path, required=True)
parser.add_argument("--godot", default="/Applications/Godot.app/Contents/MacOS/Godot")
parser.add_argument("--disable-animation-optimization", action="store_true", help="Disable Godot animation optimizer/compression for joint conformance checks")
args = parser.parse_args()
repo = Path(__file__).resolve().parents[2]
allowed = [(repo / "artifacts" / milestone / "verified").resolve()
           for milestone in ["articulated-game-assets", "curved-hard-surface", "curved-surface-detailing", "shell-finishing", "finished-asset-editing", "openings-fitted-panels", "shaped-openings-panel-seats", "connected-edge-finishing", "rounded-connected-bevels", "integrated-pockets-panels", "feature-finishing", "closed-features"]]
project = args.project.resolve()
if not any(project.is_relative_to(root) and project != root for root in allowed):
    parser.error("--project must be a child of an articulated-game-assets, curved-hard-surface, curved-surface-detailing, shell-finishing, finished-asset-editing, openings-fitted-panels, shaped-openings-panel-seats, connected-edge-finishing, rounded-connected-bevels, integrated-pockets-panels, feature-finishing, or closed-features verified directory")
if project.exists() and (not project.is_dir() or any(project.iterdir())):
    parser.error("Use a fresh empty --project directory; prior import evidence is immutable")
project.mkdir(parents=True, exist_ok=True)
(project / "project.godot").write_text('[application]\nconfig/name="Geometry isolated import verification"\n[rendering]\nrenderer/rendering_method="gl_compatibility"\n')
shutil.copy2(args.glb.resolve(), project / "asset.glb")
shutil.copy2(args.expectations.resolve(), project / "expectations.json")
shutil.copy2(Path(__file__).with_suffix(".gd"), project / "verify.gd")
# Resolve local neighboring image resources only; never fetch network resources.
blob = args.glb.read_bytes()
json_length = struct.unpack_from("<I", blob, 12)[0]
root = json.loads(blob[20:20 + json_length])
for image in root.get("images", []):
    uri = image.get("uri")
    if not uri or uri.startswith("data:"):
        continue
    relative = Path(unquote(uri))
    if ":" in uri or relative.is_absolute() or ".." in relative.parts:
        parser.error(f"Verifier accepts only local image paths beneath the GLB directory: {uri}")
    source = (args.glb.resolve().parent / relative).resolve()
    if not source.is_relative_to(args.glb.resolve().parent):
        parser.error(f"Image escapes GLB directory: {uri}")
    target = project / relative
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(source, target)
def run(label, command):
    result = subprocess.run(command, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    (project / f"{label}.log").write_text(result.stdout)
    print(result.stdout)
    if result.returncode:
        raise SystemExit(result.returncode)

editor = [args.godot, "--headless", "--editor", "--path", str(project), "--import"]
run("import", editor)
# Godot 4.7 ResourceImporterScene::_post_fix_animations reads optimizer settings
# from the AnimationPlayer node, keyed by PATH:AnimationPlayer for our GLB scenes.
# https://github.com/godotengine/godot/blob/4.7/editor/import/3d/resource_importer_scene.cpp
if root.get("animations"):
    policy = {"optimizer/enabled": not args.disable_animation_optimization, "compression/enabled": False,
              "node": "PATH:AnimationPlayer", "animation/fps": 30}
    config = project / "asset.glb.import"
    settings = '_subresources={\n"nodes": {\n"PATH:AnimationPlayer": {\n"optimizer/enabled": ' + ('false' if args.disable_animation_optimization else 'true') + ',\n"compression/enabled": false\n}\n}\n}\n'
    text = config.read_text()
    text, replaced = re.subn(r'_subresources=.*?(?=\ngltf/|\Z)', lambda _: settings, text, count=1, flags=re.S)
    if replaced != 1:
        raise SystemExit("Godot did not generate expected scene import configuration")
    config.write_text(text)
else:
    policy = {"mode": "static", "animation_optimization": "not_applicable"}
expected = json.loads((project / "expectations.json").read_text())
expected["verification_import_policy"] = policy
(project / "expectations.json").write_text(json.dumps(expected, indent=2))
if root.get("animations"):
    run("import-policy", editor)
run("verify", [args.godot, "--headless", "--path", str(project), "--script", "res://verify.gd"])
source_hash = hashlib.sha256(args.glb.read_bytes()).hexdigest()
copy_hash = hashlib.sha256((project / "asset.glb").read_bytes()).hexdigest()
if source_hash != copy_hash:
    raise SystemExit("Canonical source GLB changed during verification")
(project / "source-hash.json").write_text(json.dumps({"canonical": str(args.glb.resolve()), "imported_copy": str(project / "asset.glb"), "sha256": source_hash, "matched": True}, indent=2) + "\n")
print(json.dumps(json.loads((project / "report.json").read_text()), indent=2))
