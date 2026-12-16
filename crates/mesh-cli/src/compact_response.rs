//! Bounded ordinary transaction responses, built without full inspection or ID arrays.
use mesh_document::{CommitReceipt, Content, PreparedTransaction, Selection, guards::GuardReport};
use mesh_model::PolyMesh;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const LIMIT: usize = 64;

fn counts(mesh: &PolyMesh) -> Value {
    json!({"vertices":mesh.vertices.len(),"edges":mesh.edges.len(),"faces":mesh.faces.len()})
}
fn outputs(roles: &BTreeMap<String, Selection>) -> Value {
    let entries: Vec<_> = roles
        .iter()
        .take(LIMIT)
        .map(|(name, selection)| json!({"name":name,"count":selection.entities.len()}))
        .collect();
    json!({"roles":entries,"role_count":roles.len(),"truncated":roles.len()>LIMIT,"detail_limit":LIMIT})
}
fn goals(report: Option<&GuardReport>) -> Value {
    report.map_or(Value::Null, |report| {
        let results: Vec<_> = report.results.iter().take(LIMIT).map(|r| {
            json!({"index":r.index,"passed":r.passed,"message":r.message,
                "measured":r.measured.iter().take(LIMIT).collect::<Vec<_>>(),
                "measurement_count":r.measured.len(),"measurements_truncated":r.measured.len()>LIMIT})
        }).collect();
        json!({"passed":report.passed,"results":results,"result_count":report.results.len(),
            "truncated":report.results.len()>LIMIT,"detail_limit":LIMIT})
    })
}
fn diff_map_keys<K: Ord, V>(before: &BTreeMap<K, V>, after: &BTreeMap<K, V>) -> (usize, usize) {
    let mut b = before.keys().peekable();
    let mut a = after.keys().peekable();
    let mut created = 0usize;
    let mut removed = 0usize;
    while let (Some(&bk), Some(&ak)) = (b.peek(), a.peek()) {
        match bk.cmp(ak) {
            std::cmp::Ordering::Less => {
                removed += 1;
                b.next();
            }
            std::cmp::Ordering::Greater => {
                created += 1;
                a.next();
            }
            std::cmp::Ordering::Equal => {
                b.next();
                a.next();
            }
        }
    }
    removed += b.count();
    created += a.count();
    (created, removed)
}

fn diff_map_entries<K: Ord, V: PartialEq>(
    before: &BTreeMap<K, V>,
    after: &BTreeMap<K, V>,
) -> (usize, usize, usize) {
    let mut b = before.iter().peekable();
    let mut a = after.iter().peekable();
    let mut created = 0usize;
    let mut removed = 0usize;
    let mut modified = 0usize;
    while let (Some(&(bk, bv)), Some(&(ak, av))) = (b.peek(), a.peek()) {
        match bk.cmp(ak) {
            std::cmp::Ordering::Less => {
                removed += 1;
                b.next();
            }
            std::cmp::Ordering::Greater => {
                created += 1;
                a.next();
            }
            std::cmp::Ordering::Equal => {
                if bv != av {
                    modified += 1;
                }
                b.next();
                a.next();
            }
        }
    }
    removed += b.count();
    created += a.count();
    (created, removed, modified)
}

pub(crate) fn change(before: &Content, after: &Content) -> Value {
    let (v_created, v_removed, moved) =
        diff_map_entries(&before.mesh.vertices, &after.mesh.vertices);
    let (e_created, e_removed) = diff_map_keys(&before.mesh.edges, &after.mesh.edges);
    let (f_created, f_removed) = diff_map_keys(&before.mesh.faces, &after.mesh.faces);
    let created = v_created + e_created + f_created;
    let removed = v_removed + e_removed + f_removed;
    let (o_created, o_removed, o_modified) = diff_map_entries(&before.outputs, &after.outputs);
    let changed_roles = o_created + o_removed + o_modified;
    json!({"before_counts":counts(&before.mesh),"candidate_counts":counts(&after.mesh),
        "created_count":created,"removed_count":removed,"moved_count":moved,"changed_output_role_count":changed_roles})
}
pub(crate) fn prepare(token: &str, before: &Content, p: &PreparedTransaction) -> Value {
    json!({"detail":"compact","token":token,"base_revision":p.base_revision(),"replayed":p.replayed(),
        "outputs":outputs(&p.preview().outputs),"preview":counts(&p.preview().mesh),
        "provenance_count":p.provenance().len(),"goals":goals(p.goals()),"difference":change(before,p.preview())})
}
pub(crate) fn commit(receipt: &CommitReceipt, current_revision: u64, difference: Value) -> Value {
    json!({"detail":"compact","difference":difference,"receipt":{"request_id":receipt.request_id,"revision":receipt.revision,
        "backend":receipt.backend,"replayed":receipt.replayed,"outputs":outputs(&receipt.outputs),
        "provenance_count":receipt.provenance.len(),"goals":goals(receipt.goals.as_ref())},"current_revision":current_revision})
}

/// Load has already completed native validation. Report only stored lengths and
/// bounded editable controls; never triangulate or serialize the program steps.
pub(crate) fn load(document: &mesh_document::Document) -> Value {
    status(document)
}

/// Read stored ordinary status without triangulation or serializing action payloads.
pub(crate) fn status(document: &mesh_document::Document) -> Value {
    let content = document.content();
    let program = content.program.as_ref().map(|state| {
        let definition = &state.definition;
        json!({"version":definition.version,"parameters":definition.parameters,
            "step_count":definition.steps.len()})
    });
    json!({"detail":"compact","document_id":document.id(),"revision":document.revision(),
        "can_undo":document.can_undo(),"can_redo":document.can_redo(),
        "history_base_revision":document.history_base_revision(),
        "retired_request_count":document.retired_request_count(),
        "mesh":counts(document.mesh()),"program":program,
        "selection_count":content.selections.len(),"output_role_count":content.outputs.len(),
        "component_count":content.components.len()})
}

#[derive(serde::Serialize, schemars::JsonSchema)]
pub(crate) struct ProgramStepSummary<'a> {
    name: &'a str,
    resource_kind: Option<mesh_document::program_resources::ResourceKind>,
}
#[derive(serde::Serialize, schemars::JsonSchema)]
pub(crate) struct ProgramSummary<'a> {
    version: u32,
    parameters: &'a BTreeMap<String, mesh_document::program::Parameter>,
    step_count: usize,
    steps: Vec<ProgramStepSummary<'a>>,
}
#[derive(serde::Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub(crate) enum ProgramPayload<'a> {
    Compact(ProgramSummary<'a>),
    Full(&'a mesh_document::program::Program),
}
#[derive(serde::Serialize, schemars::JsonSchema)]
pub(crate) struct ProgramInspection<'a> {
    document_id: &'a str,
    revision: u64,
    detail: crate::protocol::ResponseDetail,
    program: Option<ProgramPayload<'a>>,
}

pub(crate) fn inspect_program<'a>(
    document: &'a mesh_document::Document,
    expected_document_id: &str,
    expected_revision: u64,
    detail: crate::protocol::ResponseDetail,
) -> crate::Result<ProgramInspection<'a>> {
    let program = document.inspect_program(expected_document_id, expected_revision)?;
    let program = program.map(|definition| match detail {
        crate::protocol::ResponseDetail::Full => ProgramPayload::Full(definition),
        crate::protocol::ResponseDetail::Compact => ProgramPayload::Compact(ProgramSummary {
            version: definition.version,
            parameters: &definition.parameters,
            step_count: definition.steps.len(),
            steps: definition
                .steps
                .iter()
                .map(|step| ProgramStepSummary {
                    name: &step.name,
                    resource_kind: mesh_document::program_resources::resource_kind(&step.action),
                })
                .collect(),
        }),
    });
    Ok(ProgramInspection {
        document_id: document.id(),
        revision: document.revision(),
        detail,
        program,
    })
}
