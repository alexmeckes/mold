"""Build and deliver native ordinary programs, or revise their retained parameters."""
import copy
import json
import math
from pathlib import Path

from .mesh_kernel import Client
from .mesh_output import output_stage, publish_pair, save_full_history, verify_reopen, program_digest
from .mesh_delivery import _hash
from .mesh_program import ProgramDocument
from .mesh_parameter_guard import check_parameter_expectations, parameter_value
from .mesh_dimension_policy import recorded_drawing_changes, prepare_dimension_policy
from .mesh_export_checks import _section_verification_checks


def program_summary(client, inspection):
    program = inspection.get("program")
    if not program:
        raise ValueError("Source has no editable ordinary program")
    mesh = inspection["mesh"]
    return {"ok": True, "backend": client.call({"command": "capabilities"})["backend"],
            "document_id": inspection["document_id"], "revision": inspection["revision"],
            "parameters": program["parameters"],
            "mesh_units": {"coordinates": "model_units", "signed_volume": "model_units^3"},
            "mesh": {key: mesh[key] for key in ("bounds", "vertices", "faces", "triangles",
                                                "components", "boundary_edges", "signed_volume", "euler_characteristic")}
                    | {"boundary_loop_count": len(mesh["boundary_loops"])}}


def _publish(doc, directory, names, scale, verify, checks, export_checks, edit_receipt=None, receipt=False,
             dimension_target=None, construction_certificate=None, source_guard=None,
             original_surface=None):
    if isinstance(scale, bool) or not math.isfinite(scale) or scale <= 0:
        raise ValueError("metres_per_model_unit must be finite and positive")
    snapshot = doc.inspect()
    report = program_summary(doc.client, snapshot)
    if construction_certificate is not None:
        report['construction_certificate'] = copy.deepcopy(construction_certificate)
        json.dumps(report['construction_certificate'], allow_nan=False)
    if edit_receipt is not None:
        report["edit_receipt"] = edit_receipt
    if checks is not None:
        from .mesh_measure import measure
        report["checks"] = measure(doc.client, checks, snapshot=snapshot, metres_per_model_unit=scale)
    with output_stage(directory) as (out, stage):
        native, obj = (stage / name for name in names)
        saved = save_full_history(doc, native, dimension_target=dimension_target,
                                  expected_revision=snapshot['revision'])
        report["checkpoint_encoding"] = saved.get("encoding", "pretty_json")
        doc.export_obj(obj, metres_per_model_unit=scale)
        if verify:
            report["verification"] = verify_reopen(doc.client, native, obj, saved=saved,
                                                  metres_per_model_unit=scale, staged_export=True,
                                                  expected_program_sha256=program_digest(snapshot["program"]),
                                                  expected_dimension_target=dimension_target)
        if verify and receipt:
            export_checks = _section_verification_checks(export_checks, dimension_target)
        if export_checks is not None:
            from .mesh_export_checks import check_export
            report["export_checks"] = check_export(obj, export_checks, mesh=snapshot["mesh"], scale=scale)
        report.update(paths={"native": str(out / native.name), "obj": str(out / obj.name)},
                      units="metres", metres_per_model_unit=scale)
        extras = []
        if receipt:
            receipt_path = stage / ("revised-receipt.json" if native.name.startswith("revised-") else "original-receipt.json")
            report["paths"]["receipt"] = str(out / receipt_path.name)
            report["delivery_receipt"] = {
                "schema": "mesh_author_delivery_v1",
                "expected_filenames": {key: Path(value).name for key, value in report["paths"].items()},
                "sha256": {"native": _hash(native), "obj": _hash(obj)},
            }
            receipt_path.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n", encoding="utf-8")
            extras.append(receipt_path)
        json.dumps(report, allow_nan=False)
        if original_surface is not None and _surface_geometry(obj) == original_surface:
            raise ValueError("Dimension edit leaves represented surface geometry unchanged")
        if source_guard is not None and _hash(source_guard[0]) != source_guard[1]:
            raise ValueError("Source changed before publication")
        publish_pair(out, native, obj, *extras)
    return report


def build(program, *, binary, out=".", reference=False, verify=False, checks=None,
          metres_per_model_unit=1.0, export_checks=None, receipt=False,
          dimension_policy=None, target_values=None, _construction_certificate=None):
    """Build and publish native/OBJ, optionally with an original JSON delivery receipt."""
    target, checks, export_checks = prepare_dimension_policy(
        dimension_policy=dimension_policy, target_values=target_values,
        checks=checks, export_checks=export_checks)
    with Client(binary, reference=reference) as client:
        doc = ProgramDocument(client)
        doc.build(program)
        return _publish(doc, out, ("native.mesh.json", "model.obj"),
                        metres_per_model_unit, verify, checks, export_checks, receipt=receipt,
                        dimension_target=target, construction_certificate=_construction_certificate)


def _surface_geometry(obj):
    """Represented triangle positions, independent of IDs and export ordering."""
    from .mesh_obj_check import read_obj
    points, triangles = read_obj(obj)
    return tuple(sorted(tuple(sorted(tuple(points[i]) for i in triangle))
                        for triangle in triangles))


def revise(source, values, *, binary, out=".", reference=False, verify=False, checks=None,
           metres_per_model_unit=1.0, export_checks=None, receipt=False, expected_parameters=None,
           dimension_policy=None, use_saved_target=False, target_values=None,
           expected_source_sha256=None, _original_surface=None):
    """Edit retained parameters, optionally guarding loaded original values before mutation.

    expected_parameters can include unchanged controls. Comparisons retain signed
    zero and do not use tolerances. Guards apply independently of verify.
    expected_source_sha256 binds an earlier source audit through publication.
    """
    with Client(binary, reference=reference) as client:
        doc = ProgramDocument(client)
        source_path = Path(source).resolve(strict=True)
        source_hash = _hash(source_path)
        if expected_source_sha256 is not None and source_hash != expected_source_sha256:
            raise ValueError("Source changed since the original drawing audit")
        before = doc.load(source_path)
        if _hash(source_path) != source_hash:
            raise ValueError("Source changed while loading")
        target, checks, export_checks = prepare_dimension_policy(
            client, before, dimension_policy=dimension_policy, use_saved_target=use_saved_target,
            target_values=target_values, checks=checks, export_checks=export_checks)
        drawing_changes = None
        if target is not None and receipt and verify:
            drawing_changes = recorded_drawing_changes(client, before, target)
        expected_values = check_parameter_expectations(before.get("program"), expected_parameters)
        values = dict(values)
        for value in values.values():
            parameter_value(value)
        if not verify:
            doc.set_parameters(**values)
            return _publish(doc, out, ("revised-native.mesh.json", "revised.obj"),
                            metres_per_model_unit, verify, checks, export_checks, receipt=receipt,
                            dimension_target=target, source_guard=(source_path, source_hash),
                            original_surface=_original_surface)
        if _hash(source_path) != source_hash:
            raise ValueError("Source changed while loading")
        original = before.get("program")
        if not original:
            raise ValueError("Source has no editable ordinary program")
        # Snapshot authored JSON; never coerce IDs, coordinates or Scalar fields.
        expected = copy.deepcopy(original)
        changes = {}
        for name, value in values.items():
            if name not in original["parameters"]:
                raise ValueError("Unknown retained parameter: " + name)
            changes[name] = {"before": original["parameters"][name]["value"], "after": value}
        doc.set_parameters(**values)
        after = doc.inspect()
        for name, change in changes.items():
            actual = after["program"]["parameters"][name]["value"]
            requested = change["after"]
            if (actual != requested or (actual == 0 and
                    math.copysign(1, actual) != math.copysign(1, requested))):
                raise ValueError("Native edit did not retain requested value: " + name)
            change["after"] = actual
            expected["parameters"][name]["value"] = actual
        if program_digest(expected) != program_digest(after["program"]):
            raise ValueError("Native edit changed other retained program fields")
        if after["document_id"] != before["document_id"] or _hash(source_path) != source_hash:
            raise ValueError("Native edit changed source identity or source file")
        parameter_receipt = changes
        if len(json.dumps(changes, allow_nan=False).encode()) > 65536:
            parameter_receipt = {"encoding": "sha256_of_canonical_changes",
                                 "count": len(changes), "sha256": program_digest(changes)}
        edit_evidence = {"source_sha256": source_hash, "document_id": before["document_id"],
                   "input_revision": before["revision"], "output_revision": after["revision"],
                   "parameters": parameter_receipt, "unchanged_retained_program_fields": True,
                   "program_digest_scope": "inspected_program_definition",
                   "before_program_sha256": program_digest(original),
                   "after_program_sha256": program_digest(after["program"])}
        if drawing_changes is not None:
            edit_evidence["drawing_changes"] = drawing_changes
        if expected_values is not None:
            edit_evidence["expected_parameters"] = expected_values
        return _publish(doc, out, ("revised-native.mesh.json", "revised.obj"),
                        metres_per_model_unit, verify, checks, export_checks, edit_receipt=edit_evidence, receipt=receipt,
                        dimension_target=target, source_guard=(source_path, source_hash),
                        original_surface=_original_surface)
