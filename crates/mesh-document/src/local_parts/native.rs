//! Separate bounded local-parts native format. Embedded ordinary checkpoints keep
//! their original capability contract and content validation.
use super::*;

/// Diagnostic-only wall-clock stages; never changes checkpoint or response data.
/// Set MESH_ASSET_LOAD_TIMING=1 to write timings to stderr.
struct LoadTiming {
    clock: Option<(std::time::Instant, std::time::Instant)>,
}
impl LoadTiming {
    fn new() -> Self {
        Self {
            clock: (std::env::var_os("MESH_ASSET_LOAD_TIMING").as_deref()
                == Some(std::ffi::OsStr::new("1")))
            .then(|| {
                let now = std::time::Instant::now();
                (now, now)
            }),
        }
    }
    fn stage(&mut self, stage: &str) {
        if let Some((_, previous)) = &mut self.clock {
            let now = std::time::Instant::now();
            Self::report(stage, now.duration_since(*previous));
            *previous = now;
        }
    }
    fn report(stage: &str, elapsed: std::time::Duration) {
        use std::io::Write;
        // A closed diagnostic stream must not turn a valid load into a failure.
        let _ = writeln!(
            std::io::stderr().lock(),
            "mesh_asset_load stage={stage} elapsed_ms={:.3}",
            elapsed.as_secs_f64() * 1000.0
        );
    }
}
impl Drop for LoadTiming {
    fn drop(&mut self) {
        if let Some((start, _)) = self.clock {
            Self::report("total", start.elapsed());
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NativePart {
    document: usize,
    sockets: BTreeMap<String, model::Frame>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NativeSnapshot {
    parts: BTreeMap<String, NativePart>,
    instances: Vec<model::Instance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parametric: Option<ParametricDefinition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    patterns: Vec<Pattern>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    authored_instances: Option<Vec<model::Instance>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    surface_sockets: Vec<SurfaceSocket>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<Group>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    group_instances: Vec<GroupInstance>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    group_patterns: Vec<GroupPattern>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NativeRecord {
    recipes: Vec<RetainedRecipe>,
    before: usize,
    after: usize,
    commands: Vec<Command>,
    receipt: Receipt,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    asset_id: String,
    revision: u64,
    required_capabilities: Vec<String>,
    documents: Vec<serde_json::Value>,
    snapshots: Vec<NativeSnapshot>,
    current: usize,
    records: Vec<NativeRecord>,
    history: Vec<usize>,
    cursor: usize,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    format: String,
    schema: u32,
    checksum: String,
    payload: Payload,
}
fn checksum(payload: &Payload) -> Result<String> {
    let value = serde_json::to_value(payload).map_err(DocumentError::Json)?;
    let bytes = serde_json::to_vec(&value).map_err(DocumentError::Json)?;
    let hash = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    Ok(format!("fnv1a64:{hash:016x}"))
}
fn equal(a: &Snapshot, b: &Snapshot) -> Result<bool> {
    if std::ptr::eq(a, b) {
        return Ok(true);
    }
    if a.instances != b.instances
        || a.parts.len() != b.parts.len()
        || a.parametric != b.parametric
        || a.patterns != b.patterns
        || a.authored_instances != b.authored_instances
        || a.surface_sockets != b.surface_sockets
        || a.groups != b.groups
        || a.group_instances != b.group_instances
        || a.group_patterns != b.group_patterns
    {
        return Ok(false);
    }
    for (name, p) in &a.parts {
        let Some(q) = b.parts.get(name) else {
            return Ok(false);
        };
        if p.sockets != q.sockets
            || (!Arc::ptr_eq(&p.document, &q.document)
                && serde_json::to_value(&p.document.state).map_err(DocumentError::Json)?
                    != serde_json::to_value(&q.document.state).map_err(DocumentError::Json)?)
        {
            return Ok(false);
        }
    }
    Ok(true)
}
/// Recovery reuses retained, validated outputs. It checks exact recipe plans
/// rather than re-evaluating GPU arithmetic with a different executor.
struct Replay<'a> {
    backend: &'a str,
    recipes: std::slice::Iter<'a, RetainedRecipe>,
}
impl Executor for Replay<'_> {
    fn backend_name(&self) -> &str {
        // Preserve historical receipt/provenance metadata during verification;
        // recovery runs no construction on the named historical backend.
        self.backend
    }
    fn execute(
        &mut self,
        plan: &mesh_model::OperationPlan,
    ) -> std::result::Result<mesh_model::PolyMesh, String> {
        let recipe = self.recipes.next().ok_or_else(|| {
            "local asset command replay mismatch: missing retained recipe".to_string()
        })?;
        if &recipe.plan != plan {
            return Err("local asset command replay mismatch: retained recipe plan differs".into());
        }
        Ok(recipe.output.clone())
    }
}
impl AssetDocument {
    pub fn to_json(&self) -> Result<String> {
        self.checkpoint_json(false)
    }
    /// Complete history and receipts with compact outer JSON encoding. Embedded
    /// ordinary documents retain their existing validation and encoded-size guard.
    pub fn to_compact_json(&self) -> Result<String> {
        self.checkpoint_json(true)
    }
    fn checkpoint_json(&self, compact: bool) -> Result<String> {
        let mut documents = vec![];
        let mut document_ids = BTreeMap::new();
        let mut snapshots = vec![];
        let mut snapshot_ids = BTreeMap::new();
        let mut add = |snapshot: &Arc<Snapshot>| -> Result<usize> {
            let pointer = Arc::as_ptr(snapshot) as usize;
            if let Some(index) = snapshot_ids.get(&pointer) {
                return Ok(*index);
            }
            let mut parts = BTreeMap::new();
            for (name, p) in &snapshot.parts {
                let pointer = Arc::as_ptr(&p.document) as usize;
                let document = if let Some(index) = document_ids.get(&pointer) {
                    *index
                } else {
                    let index = documents.len();
                    documents.push(embedded_value(scoped(
                        name,
                        p.document.embedded_checkpoint_value(),
                    )?)?);
                    document_ids.insert(pointer, index);
                    index
                };
                parts.insert(
                    name.clone(),
                    NativePart {
                        document,
                        sockets: p.sockets.clone(),
                    },
                );
            }
            let index = snapshots.len();
            snapshots.push(NativeSnapshot {
                parts,
                instances: snapshot.instances.clone(),
                parametric: snapshot.parametric.clone(),
                patterns: snapshot.patterns.clone(),
                authored_instances: snapshot.authored_instances.clone(),
                surface_sockets: snapshot.surface_sockets.clone(),
                groups: snapshot.groups.clone(),
                group_instances: snapshot.group_instances.clone(),
                group_patterns: snapshot.group_patterns.clone(),
            });
            snapshot_ids.insert(pointer, index);
            Ok(index)
        };
        let current = add(&self.current)?;
        let records = self
            .records
            .iter()
            .map(|r| {
                Ok(NativeRecord {
                    recipes: r.recipes.as_ref().clone(),
                    before: add(&r.before)?,
                    after: add(&r.after)?,
                    commands: r.commands.clone(),
                    receipt: r.receipt.clone(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let payload = Payload {
            asset_id: self.id.clone(),
            revision: self.revision,
            required_capabilities: capabilities(
                snapshots.iter().any(|s| s.parametric.is_some())
                    || self
                        .records
                        .iter()
                        .any(|r| r.commands.iter().any(parametric_command)),
                snapshots.iter().any(pattern_snapshot)
                    || self
                        .records
                        .iter()
                        .any(|r| r.commands.iter().any(pattern_command)),
                snapshots.iter().any(|s| curve_patterns(&s.patterns))
                    || self
                        .records
                        .iter()
                        .any(|r| r.commands.iter().any(curve_pattern_command)),
                snapshots.iter().any(surface_snapshot)
                    || self
                        .records
                        .iter()
                        .any(|r| r.commands.iter().any(surface_command)),
                snapshots.iter().any(|s| closed_patterns(&s.patterns))
                    || self
                        .records
                        .iter()
                        .any(|r| r.commands.iter().any(closed_command)),
                snapshots.iter().any(group_snapshot)
                    || self
                        .records
                        .iter()
                        .any(|r| r.commands.iter().any(group_command)),
                logical_snapshot(&self.current)
                    || self.records.iter().any(|record| {
                        logical_snapshot(&record.before)
                            || logical_snapshot(&record.after)
                            || record.commands.iter().any(logical_command)
                    }),
                STATION_INDEX.retained(self),
                SIMPLIFIED_PATH.retained(self),
                CLOTHOID_PATH.retained(self),
                STATION_FRAMES.retained(self),
                analytic_patterns(&self.current.patterns)
                    || self.records.iter().any(|r| {
                        analytic_patterns(&r.before.patterns)
                            || analytic_patterns(&r.after.patterns)
                            || r.commands.iter().any(analytic_pattern_command)
                    }),
                ARC_STATION_FRAMES.retained(self),
                CYCLIC_PROFILE_ROW.retained(self),
                EDGE_PATH_SWEEP.retained(self),
                MIRROR_WELD.retained(self),
                CAP_BOUNDARY_REGION.retained(self),
                STITCH_BOUNDARY_LOOPS.retained(self),
                PLANE_TRIM.retained(self),
                EXTRUDE_SECTION.retained(self),
                SHELL_HOLED_SHEET.retained(self),
                PARTING_CUT.retained(self),
                EXTRUDE_PERFORATED_REGION.retained(self),
                INSET_PERFORATED_SURFACE_REGION.retained(self),
                ATTRIBUTED_BOOLEAN_SOLID.retained(self),
                COPY_FACE_REGION.retained(self),
            ),
            documents,
            snapshots,
            current,
            records,
            history: self.history.clone(),
            cursor: self.cursor,
        };
        let envelope = Envelope {
            format: "mesh_local_parts".into(),
            schema: 1,
            checksum: checksum(&payload)?,
            payload,
        };
        let text = if compact {
            serde_json::to_string(&envelope)
        } else {
            serde_json::to_string_pretty(&envelope)
        }
        .map_err(DocumentError::Json)?;
        if text.len() as u64 > crate::MAX_FILE_BYTES {
            return Err(invalid("local asset checkpoint exceeds 64 MiB bound"));
        }
        Ok(text)
    }
    pub fn from_json(text: &str) -> Result<Self> {
        mesh_model::spatial::with_intersection_audit_reuse(|| Self::decode_native(text))
    }

    fn decode_native(text: &str) -> Result<Self> {
        let mut timing = LoadTiming::new();
        if text.len() as u64 > crate::MAX_FILE_BYTES {
            return Err(invalid("local asset checkpoint exceeds 64 MiB bound"));
        }
        let envelope: Envelope = serde_json::from_str(text).map_err(DocumentError::Json)?;
        timing.stage("parse");
        if envelope.format != "mesh_local_parts"
            || envelope.schema != 1
            || envelope.checksum != checksum(&envelope.payload)?
        {
            return Err(invalid("local asset checkpoint integrity/schema mismatch"));
        }
        timing.stage("checksum_schema");
        let p = envelope.payload;
        name(&p.asset_id)?;
        if p.records.len() > MAX_RECORDS
            || p.history.len() > MAX_HISTORY
            || p.cursor > p.history.len()
            || p.snapshots.len() > 2 * MAX_RECORDS + 1
            || p.documents.len() > 128 * (MAX_RECORDS + 1)
        {
            return Err(invalid("local asset native resource bounds exceeded"));
        }
        timing.stage("capabilities_bounds");
        let documents = p
            .documents
            .into_iter()
            .map(|d| {
                Ok(Arc::new(Document::from_json(
                    &serde_json::to_string(&d).map_err(DocumentError::Json)?,
                )?))
            })
            .collect::<Result<Vec<_>>>()?;
        timing.stage("embedded_documents");
        let required = capabilities(
            p.snapshots.iter().any(|s| s.parametric.is_some())
                || p.records
                    .iter()
                    .any(|r| r.commands.iter().any(parametric_command)),
            p.snapshots.iter().any(pattern_snapshot)
                || p.records
                    .iter()
                    .any(|r| r.commands.iter().any(pattern_command)),
            p.snapshots.iter().any(|s| curve_patterns(&s.patterns))
                || p.records
                    .iter()
                    .any(|r| r.commands.iter().any(curve_pattern_command)),
            p.snapshots.iter().any(surface_snapshot)
                || p.records
                    .iter()
                    .any(|r| r.commands.iter().any(surface_command)),
            p.snapshots.iter().any(|s| closed_patterns(&s.patterns))
                || p.records
                    .iter()
                    .any(|r| r.commands.iter().any(closed_command)),
            p.snapshots.iter().any(group_snapshot)
                || p.records
                    .iter()
                    .any(|r| r.commands.iter().any(group_command)),
            p.snapshots.iter().any(logical_native_snapshot)
                || p.records
                    .iter()
                    .any(|record| record.commands.iter().any(logical_command))
                || LOGICAL_FACE.documents(&documents),
            STATION_INDEX.decoded(&documents, &p.records),
            SIMPLIFIED_PATH.decoded(&documents, &p.records),
            CLOTHOID_PATH.decoded(&documents, &p.records),
            STATION_FRAMES.decoded(&documents, &p.records),
            p.snapshots.iter().any(|s| analytic_patterns(&s.patterns))
                || p.records
                    .iter()
                    .any(|r| r.commands.iter().any(analytic_pattern_command)),
            ARC_STATION_FRAMES.decoded(&documents, &p.records),
            CYCLIC_PROFILE_ROW.decoded(&documents, &p.records),
            EDGE_PATH_SWEEP.decoded(&documents, &p.records),
            MIRROR_WELD.decoded(&documents, &p.records),
            CAP_BOUNDARY_REGION.decoded(&documents, &p.records),
            STITCH_BOUNDARY_LOOPS.decoded(&documents, &p.records),
            PLANE_TRIM.decoded(&documents, &p.records),
            EXTRUDE_SECTION.decoded(&documents, &p.records),
            SHELL_HOLED_SHEET.decoded(&documents, &p.records),
            PARTING_CUT.decoded(&documents, &p.records),
            EXTRUDE_PERFORATED_REGION.decoded(&documents, &p.records),
            INSET_PERFORATED_SURFACE_REGION.decoded(&documents, &p.records),
            ATTRIBUTED_BOOLEAN_SOLID.decoded(&documents, &p.records),
            COPY_FACE_REGION.decoded(&documents, &p.records),
        );
        if p.required_capabilities != required {
            return Err(invalid(format!(
                "local asset requires exact capabilities {required:?} for all retained parametric and pattern state/history; found {:?}",
                p.required_capabilities
            )));
        }
        // Keep only the current snapshot's proof. Every snapshot still follows
        // the complete native validation path, and command replay below stays
        // independent of these freshly derived, unserialized preparations.
        let mut current_preparation = None;
        let snapshots = p
            .snapshots
            .into_iter()
            .enumerate()
            .map(|(index, s)| {
                let parts = s
                    .parts
                    .into_iter()
                    .map(|(name, p)| {
                        let document = documents
                            .get(p.document)
                            .ok_or_else(|| invalid("missing embedded local document"))?
                            .clone();
                        Ok((
                            name,
                            Part {
                                document,
                                sockets: p.sockets,
                            },
                        ))
                    })
                    .collect::<Result<BTreeMap<_, _>>>()?;
                let snapshot = Snapshot {
                    parts,
                    instances: s.instances,
                    parametric: s.parametric,
                    patterns: s.patterns,
                    authored_instances: s.authored_instances,
                    surface_sockets: s.surface_sockets,
                    groups: s.groups,
                    group_instances: s.group_instances,
                    group_patterns: s.group_patterns,
                };
                let mut validated = snapshot.clone();
                surface_attachments::prepare(&mut validated, &[])?;
                surface_attachments::place(&mut validated)?;
                patterns::place(&mut validated)?;
                parametric::place(&mut validated)?;
                patterns::retain_authored(&mut validated);
                if !equal(&snapshot, &validated)? {
                    return Err(invalid(
                        "native asset bindings differ from evaluated parameters",
                    ));
                }
                let (_, preparation) = subassemblies::prepare_hierarchy(&snapshot)?;
                if index == p.current {
                    current_preparation = preparation;
                }
                Ok(Arc::new(snapshot))
            })
            .collect::<Result<Vec<_>>>()?;
        timing.stage("snapshot_validation");
        let current = snapshots
            .get(p.current)
            .ok_or_else(|| invalid("invalid current asset snapshot"))?
            .clone();
        let mut records: Vec<Record> = vec![];
        for record in p.records {
            let before = snapshots
                .get(record.before)
                .ok_or_else(|| invalid("invalid before asset snapshot"))?
                .clone();
            let after = snapshots
                .get(record.after)
                .ok_or_else(|| invalid("invalid after asset snapshot"))?
                .clone();
            let receipt = record.receipt;
            name(&receipt.request_id)?;
            if receipt.asset_id != p.asset_id
                || receipt.replayed
                || receipt.revision == 0
                || receipt.revision > p.revision
                || records
                    .last()
                    .is_some_and(|r| r.receipt.revision >= receipt.revision)
                || records
                    .iter()
                    .any(|r| r.receipt.request_id == receipt.request_id)
            {
                return Err(invalid("invalid local asset receipt ledger"));
            }
            if !before.parts.is_empty()
                || !before.instances.is_empty()
                || before.parametric.is_some()
                || !before.patterns.is_empty()
                || before.authored_instances.is_some()
                || !before.surface_sockets.is_empty()
                || !before.groups.is_empty()
                || !before.group_instances.is_empty()
                || !before.group_patterns.is_empty()
            {
                if !records
                    .iter()
                    .any(|r| Arc::ptr_eq(&r.after, &before) || Arc::ptr_eq(&r.before, &before))
                {
                    return Err(invalid(
                        "asset transition does not originate from retained state",
                    ));
                }
            }
            let mut replay = Replay {
                backend: &receipt.backend,
                recipes: record.recipes.iter(),
            };
            let Executed {
                snapshot: candidate,
                receipts: parts,
                ..
            } = execute(
                &before,
                receipt.revision,
                &record.commands,
                &mut replay,
                Some(&after),
            )?;
            if replay.recipes.next().is_some()
                || !equal(&candidate, &after)?
                || parts != receipt.parts
            {
                return Err(invalid("local asset command replay mismatch"));
            }
            records.push(Record {
                recipes: Arc::new(record.recipes),
                before,
                after,
                commands: record.commands,
                receipt,
            });
        }
        timing.stage("record_replay");
        if let Some(latest) = records.last() {
            if p.history.last().copied() != Some(records.len() - 1)
                || (p.revision == latest.receipt.revision && p.cursor != p.history.len())
            {
                return Err(invalid(
                    "local asset history omits its latest committed branch",
                ));
            }
        }
        for (i, index) in p.history.iter().enumerate() {
            let record = records
                .get(*index)
                .ok_or_else(|| invalid("invalid asset history index"))?;
            if i > 0
                && (p.history[i - 1] >= *index
                    || !equal(&records[p.history[i - 1]].after, &record.before)?)
            {
                return Err(invalid("disconnected local asset history"));
            }
        }
        let expected = if p.cursor > 0 {
            Some(&records[p.history[p.cursor - 1]].after)
        } else {
            p.history.first().map(|i| &records[*i].before)
        };
        if let Some(expected) = expected {
            if !equal(&current, expected)? {
                return Err(invalid("local asset history/current mismatch"));
            }
        } else if !records.is_empty()
            || !current.parts.is_empty()
            || !current.instances.is_empty()
            || current.parametric.is_some()
            || !current.patterns.is_empty()
            || current.authored_instances.is_some()
            || !current.surface_sockets.is_empty()
            || !current.groups.is_empty()
            || !current.group_instances.is_empty()
            || !current.group_patterns.is_empty()
            || p.revision != 0
        {
            return Err(invalid("invalid initial local asset state"));
        }
        timing.stage("ledger_history");
        let hierarchy = OnceLock::new();
        if let Some(preparation) = current_preparation {
            let _ = hierarchy.set(preparation);
        }
        timing.stage("preparation_publication");
        Ok(Self {
            identity: crate::NEXT_DOCUMENT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            id: p.asset_id,
            revision: p.revision,
            current,
            records,
            history: p.history,
            cursor: p.cursor,
            hierarchy,
        })
    }
    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        let text = self.to_json()?;
        write_checkpoint(&text, path.as_ref())
    }
    /// Atomically save the same full-history native envelope without indentation.
    pub fn save_compact(&self, path: impl AsRef<Path>) -> Result<()> {
        let text = self.to_compact_json()?;
        write_checkpoint(&text, path.as_ref())
    }
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        if std::fs::metadata(path.as_ref())
            .map_err(DocumentError::Io)?
            .len()
            > crate::MAX_FILE_BYTES
        {
            return Err(invalid("local asset checkpoint exceeds 64 MiB bound"));
        }
        Self::from_json(&std::fs::read_to_string(path).map_err(DocumentError::Io)?)
    }
}

/// Ordinary pretty JSON has already been size checked. With float_roundtrip,
/// serializing and parsing its Value preserves every finite f64, including -0.0.
/// Retain the old parser's depth rejection (and exact diagnostic) for deep values.
fn embedded_value(value: serde_json::Value) -> crate::Result<serde_json::Value> {
    fn within_parser_depth(value: &serde_json::Value, remaining: usize) -> bool {
        match value {
            serde_json::Value::Array(values) => {
                remaining > 1 && values.iter().all(|v| within_parser_depth(v, remaining - 1))
            }
            serde_json::Value::Object(values) => {
                remaining > 1
                    && values
                        .values()
                        .all(|v| within_parser_depth(v, remaining - 1))
            }
            _ => true,
        }
    }
    if within_parser_depth(&value, 128) {
        Ok(value)
    } else {
        Ok(serde_json::from_str(&serde_json::to_string_pretty(
            &value,
        )?)?)
    }
}

fn write_checkpoint(text: &str, path: &Path) -> Result<()> {
    use std::io::Write;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| invalid("missing local asset checkpoint filename"))?
        .to_string_lossy();
    let temp = parent.join(format!(
        ".{name}.{}.{}.tmp",
        std::process::id(),
        crate::NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&temp, path)?;
        std::fs::File::open(parent)?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temp);
    }
    result.map_err(|e| DocumentError::Io(e).into())
}

fn parametric_command(command: &Command) -> bool {
    matches!(
        command,
        Command::SetParametric { .. } | Command::SetAssetParameters { .. }
    )
}
fn rotation_definition(definition: &ParametricDefinition) -> bool {
    definition
        .bindings
        .iter()
        .any(|b| matches!(b, Binding::InstanceRotation { .. }))
}
fn pattern_command(command: &Command) -> bool {
    matches!(command, Command::SetPatterns { .. })
        || matches!(command,Command::SetParametric {definition} if rotation_definition(definition))
}
fn pattern_snapshot(snapshot: &NativeSnapshot) -> bool {
    !snapshot.patterns.is_empty()
        || snapshot.authored_instances.is_some()
        || snapshot
            .parametric
            .as_ref()
            .is_some_and(rotation_definition)
}
fn capabilities(
    parametric: bool,
    patterns: bool,
    curve: bool,
    surface: bool,
    closed: bool,
    groups: bool,
    logical_face_normals: bool,
    station_index_sweep_uv: bool,
    path_simplification: bool,
    clothoid_paths: bool,
    sweep_station_tangents: bool,
    analytic_clothoid_patterns: bool,
    analytic_arc_station_frames: bool,
    cyclic_profile_row: bool,
    edge_path_sweep: bool,
    mirror_weld: bool,
    cap_boundary_region: bool,
    stitch_boundary_loops: bool,
    plane_trim: bool,
    extrude_section: bool,
    shell_holed_sheet: bool,
    parting_cut: bool,
    extrude_perforated_region: bool,
    inset_perforated_surface_region: bool,
    attributed_boolean_solid: bool,
    copy_face_region: bool,
) -> Vec<String> {
    let mut caps = vec!["local_parts_v1".into()];
    if parametric {
        caps.push("parametric_local_parts_v1".into());
    }
    if patterns {
        caps.push("asset_patterns_v1".into());
    }
    if curve {
        caps.push("curve_asset_patterns_v1".into());
    }
    if surface {
        caps.push("surface_asset_attachments_v1".into());
    }
    if closed {
        caps.push("closed_asset_patterns_v1".into());
    }
    if groups {
        caps.push("asset_subassemblies_v1".into());
    }
    if logical_face_normals {
        caps.push("logical_face_normals_v1".into());
    }
    if station_index_sweep_uv {
        caps.push("station_index_sweep_uv_v1".into());
    }
    if path_simplification {
        caps.push("path_simplification_v1".into());
    }
    if clothoid_paths {
        caps.push("clothoid_paths_v1".into());
    }
    if sweep_station_tangents {
        caps.push("sweep_station_tangents_v1".into());
    }
    if analytic_clothoid_patterns {
        caps.push("analytic_clothoid_asset_patterns_v1".into());
    }
    if analytic_arc_station_frames {
        caps.push("analytic_arc_station_frames_v1".into());
    }
    if cyclic_profile_row {
        caps.push("cyclic_profile_quad_row_v1".into());
    }
    if edge_path_sweep {
        caps.push("edge_path_sweep_v1".into());
    }
    if mirror_weld {
        caps.push("mirror_weld_v1".into());
    }
    if cap_boundary_region {
        caps.push("cap_boundary_region_v1".into());
    }
    if stitch_boundary_loops {
        caps.push("stitch_boundary_loops_v1".into());
    }
    if plane_trim {
        caps.push("plane_trim_v1".into());
    }
    if extrude_section {
        caps.push("extrude_section_v1".into());
    }
    if shell_holed_sheet {
        caps.push("shell_holed_sheet_v1".into());
    }
    if parting_cut {
        caps.push("parting_cut_v1".into());
    }
    if extrude_perforated_region {
        caps.push("extrude_perforated_region_v1".into());
    }
    if inset_perforated_surface_region {
        caps.push("inset_perforated_surface_region_v1".into());
    }
    if attributed_boolean_solid {
        caps.push("attributed_boolean_solid_v1".into());
    }
    if copy_face_region {
        caps.push("copy_face_region_v1".into());
    }
    caps
}

fn curve_patterns(patterns: &[Pattern]) -> bool {
    patterns
        .iter()
        .any(|p| matches!(p.pattern, PatternKind::Path { .. }))
}
fn curve_pattern_command(command: &Command) -> bool {
    matches!(command,Command::SetPatterns{patterns} if curve_patterns(patterns))
}

fn surface_snapshot(s: &NativeSnapshot) -> bool {
    !s.surface_sockets.is_empty()
        || s.patterns
            .iter()
            .any(|p| matches!(p.pattern, PatternKind::Surface { .. }))
}
fn surface_command(c: &Command) -> bool {
    matches!(c, Command::SetSurfaceSockets { .. })
        || matches!(c,Command::SetPatterns{patterns} if patterns.iter().any(|p|matches!(p.pattern,PatternKind::Surface{..})))
}

fn closed_patterns(p: &[Pattern]) -> bool {
    p.iter()
        .any(|p| matches!(p.pattern, PatternKind::ClosedPath { .. }))
}
fn closed_command(c: &Command) -> bool {
    matches!(c,Command::SetPatterns{patterns} if closed_patterns(patterns))
}

fn group_snapshot(s: &NativeSnapshot) -> bool {
    !s.groups.is_empty() || !s.group_instances.is_empty() || !s.group_patterns.is_empty()
}
fn group_command(c: &Command) -> bool {
    matches!(
        c,
        Command::SetGroups { .. }
            | Command::SetGroupInstances { .. }
            | Command::SetGroupPatterns { .. }
    )
}

fn logical_patterns(patterns: &[Pattern]) -> bool {
    patterns.iter().any(|pattern| {
        matches!(
            &pattern.pattern,
            PatternKind::Surface {
                normal_policy: mesh_model::conform::NormalPolicy::LogicalFace,
                ..
            }
        )
    })
}
fn logical_sockets(sockets: &[SurfaceSocket]) -> bool {
    sockets
        .iter()
        .any(|socket| socket.normal_policy == mesh_model::conform::NormalPolicy::LogicalFace)
}
fn logical_native_snapshot(snapshot: &NativeSnapshot) -> bool {
    logical_patterns(&snapshot.patterns) || logical_sockets(&snapshot.surface_sockets)
}
/// Concrete typed adapters only: ordinary native visitors remain authoritative for
/// current content, all history and retained (including abandoned) requests.
struct EmbeddedFeature {
    program: fn(&program::Program) -> bool,
    command: fn(&crate::Command) -> bool,
    document: fn(&Document) -> bool,
}
impl EmbeddedFeature {
    fn snapshot(&self, snapshot: &Snapshot) -> bool {
        snapshot
            .parts
            .values()
            .any(|part| (self.document)(part.document.as_ref()))
    }
    fn command(&self, command: &Command) -> bool {
        match command {
            Command::DefinePart { program, .. } => (self.program)(program),
            Command::EditPart { commands, .. } => commands.iter().any(self.command),
            _ => false,
        }
    }
    fn retained(&self, asset: &AssetDocument) -> bool {
        self.snapshot(&asset.current)
            || asset.records.iter().any(|record| {
                self.snapshot(&record.before)
                    || self.snapshot(&record.after)
                    || record.commands.iter().any(|command| self.command(command))
            })
    }
    fn documents(&self, documents: &[Arc<Document>]) -> bool {
        // Every decoded table entry participates, including unreferenced entries.
        documents
            .iter()
            .any(|document| (self.document)(document.as_ref()))
    }
    fn decoded(&self, documents: &[Arc<Document>], records: &[NativeRecord]) -> bool {
        records
            .iter()
            .any(|record| record.commands.iter().any(|command| self.command(command)))
            || self.documents(documents)
    }
}
const LOGICAL_FACE: EmbeddedFeature = EmbeddedFeature {
    program: crate::native::program_uses_logical_face_normals,
    command: crate::native::command_uses_logical_face_normals,
    document: crate::native::document_uses_logical_face_normals,
};
const STATION_INDEX: EmbeddedFeature = EmbeddedFeature {
    program: crate::native::program_uses_station_index_sweep_uv,
    command: crate::native::command_uses_station_index_sweep_uv,
    document: crate::native::document_uses_station_index_sweep_uv,
};
const SIMPLIFIED_PATH: EmbeddedFeature = EmbeddedFeature {
    program: crate::native::program_uses_path_simplification,
    command: crate::native::command_uses_path_simplification,
    document: crate::native::document_uses_path_simplification,
};
const CLOTHOID_PATH: EmbeddedFeature = EmbeddedFeature {
    program: crate::native::program_uses_clothoid_paths,
    command: crate::native::command_uses_clothoid_paths,
    document: crate::native::document_uses_clothoid_paths,
};
const STATION_FRAMES: EmbeddedFeature = EmbeddedFeature {
    program: crate::native::program_uses_station_tangents,
    command: crate::native::command_uses_station_tangents,
    document: crate::native::document_uses_station_tangents,
};
const ARC_STATION_FRAMES: EmbeddedFeature = EmbeddedFeature {
    program: crate::native::program_uses_arc_station_frames,
    command: crate::native::command_uses_arc_station_frames,
    document: crate::native::document_uses_arc_station_frames,
};
const CYCLIC_PROFILE_ROW: EmbeddedFeature = EmbeddedFeature {
    program: crate::native::program_uses_cyclic_profile_row,
    command: crate::native::command_uses_cyclic_profile_row,
    document: crate::native::document_uses_cyclic_profile_row,
};
const EDGE_PATH_SWEEP: EmbeddedFeature = EmbeddedFeature {
    program: crate::native::program_uses_edge_path_sweep,
    command: crate::native::command_uses_edge_path_sweep,
    document: crate::native::document_uses_edge_path_sweep,
};
const MIRROR_WELD: EmbeddedFeature = EmbeddedFeature {
    program: crate::native::program_uses_mirror_weld,
    command: crate::native::command_uses_mirror_weld,
    document: crate::native::document_uses_mirror_weld,
};
const CAP_BOUNDARY_REGION: EmbeddedFeature = EmbeddedFeature {
    program: crate::native::program_uses_cap_boundary_region,
    command: crate::native::command_uses_cap_boundary_region,
    document: crate::native::document_uses_cap_boundary_region,
};
const STITCH_BOUNDARY_LOOPS: EmbeddedFeature = EmbeddedFeature {
    program: crate::native::program_uses_stitch_boundary_loops,
    command: crate::native::command_uses_stitch_boundary_loops,
    document: crate::native::document_uses_stitch_boundary_loops,
};
const PLANE_TRIM: EmbeddedFeature = EmbeddedFeature {
    program: crate::native::program_uses_plane_trim,
    command: crate::native::command_uses_plane_trim,
    document: crate::native::document_uses_plane_trim,
};
const EXTRUDE_SECTION: EmbeddedFeature = EmbeddedFeature {
    program: crate::native::program_uses_extrude_section,
    command: crate::native::command_uses_extrude_section,
    document: crate::native::document_uses_extrude_section,
};
const SHELL_HOLED_SHEET: EmbeddedFeature = EmbeddedFeature {
    program: crate::native::program_uses_shell_holed_sheet,
    command: crate::native::command_uses_shell_holed_sheet,
    document: crate::native::document_uses_shell_holed_sheet,
};
const PARTING_CUT: EmbeddedFeature = EmbeddedFeature {
    program: crate::native::program_uses_parting_cut,
    command: crate::native::command_uses_parting_cut,
    document: crate::native::document_uses_parting_cut,
};
const EXTRUDE_PERFORATED_REGION: EmbeddedFeature = EmbeddedFeature {
    program: crate::native::program_uses_extrude_perforated_region,
    command: crate::native::command_uses_extrude_perforated_region,
    document: crate::native::document_uses_extrude_perforated_region,
};
const INSET_PERFORATED_SURFACE_REGION: EmbeddedFeature = EmbeddedFeature {
    program: crate::native::program_uses_inset_perforated_surface_region,
    command: crate::native::command_uses_inset_perforated_surface_region,
    document: crate::native::document_uses_inset_perforated_surface_region,
};
const ATTRIBUTED_BOOLEAN_SOLID: EmbeddedFeature = EmbeddedFeature {
    program: crate::native::program_uses_attributed_boolean_solid,
    command: crate::native::command_uses_attributed_boolean_solid,
    document: crate::native::document_uses_attributed_boolean_solid,
};
const COPY_FACE_REGION: EmbeddedFeature = EmbeddedFeature {
    program: crate::native::program_uses_copy_face_region,
    command: crate::native::command_uses_copy_face_region,
    document: crate::native::document_uses_copy_face_region,
};

fn logical_snapshot(snapshot: &Snapshot) -> bool {
    logical_patterns(&snapshot.patterns)
        || logical_sockets(&snapshot.surface_sockets)
        || LOGICAL_FACE.snapshot(snapshot)
}
fn logical_command(command: &Command) -> bool {
    match command {
        Command::SetPatterns { patterns } => logical_patterns(patterns),
        Command::SetSurfaceSockets { sockets } => logical_sockets(sockets),
        _ => LOGICAL_FACE.command(command),
    }
}

fn analytic_patterns(patterns: &[Pattern]) -> bool {
    patterns.iter().any(|p|matches!(&p.pattern,PatternKind::Path {resource,..} if resource.kind==PatternResourceKind::Clothoid))
}
fn analytic_pattern_command(command: &Command) -> bool {
    matches!(command,Command::SetPatterns {patterns} if analytic_patterns(patterns))
}

#[cfg(test)]
mod ledger_kind_tests {
    use super::*;
    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "native-ledger-reference"
        }
        fn execute(
            &mut self,
            plan: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(plan).map_err(|error| error.to_string())
        }
    }
    #[test]
    fn native_ledger_kinds_asset_nested_part_and_abandoned_history_reject_same_marker() {
        use crate::local_parts::Command as AssetCommand;
        use serde_json::json;
        let mut definition: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../docs/examples/cyclic-quad-row/program.json"
        ))
        .unwrap();
        let steps = definition["steps"].take();
        // A body definition is private. Publish a separate ordinary box so the
        // asset part has a surface, leaving the marker only inside the nested body.
        definition["steps"] = json!([
            {"name":"cuff_body","action":{"kind":"body","steps":steps,"outputs":{}}},
            {"name":"mount","action":{"kind":"box","size":[1,1,1]}}
        ]);
        let mut asset = AssetDocument::new().unwrap();
        asset
            .apply(
                0,
                "nested-cuff",
                vec![AssetCommand::DefinePart {
                    name: "cuff".into(),
                    program: serde_json::from_value(definition).unwrap(),
                    sockets: std::collections::BTreeMap::new(),
                }],
                &mut Reference,
            )
            .unwrap();
        for stage in 0..2 {
            if stage == 1 {
                asset.undo(asset.revision()).unwrap();
            }
            let original = asset.to_json().unwrap();
            AssetDocument::from_json(&original).unwrap();
            let mut file: Envelope = serde_json::from_str(&original).unwrap();
            for document in &mut file.payload.documents {
                let mut embedded: crate::FileEnvelope =
                    serde_json::from_value(document.clone()).unwrap();
                let cutoff = embedded
                    .payload
                    .capabilities
                    .iter()
                    .position(|name| name == "quad_support_rows_v1")
                    .unwrap();
                embedded.payload.capabilities.truncate(cutoff);
                embedded.checksum = crate::checksum(&embedded.payload).unwrap();
                *document = serde_json::to_value(embedded).unwrap();
            }
            file.checksum = checksum(&file.payload).unwrap();
            let error = AssetDocument::from_json(&serde_json::to_string(&file).unwrap())
                .err()
                .unwrap()
                .to_string();
            assert!(
                error.contains("quad_support_rows_v1"),
                "stage{stage}: {error}"
            );
        }
    }
}

#[cfg(test)]
mod encoding_tests {
    use super::*;
    #[test]
    fn embedded_value_matches_legacy_float_bytes_and_depth_errors() {
        for bits in [0, 1, 1 << 63, 0x3ff0000000000001, 0x7fefffffffffffff] {
            let value = serde_json::json!({"number": f64::from_bits(bits)});
            let legacy: serde_json::Value =
                serde_json::from_str(&serde_json::to_string_pretty(&value).unwrap()).unwrap();
            let actual = embedded_value(value).unwrap();
            assert_eq!(actual.to_string(), legacy.to_string());
            assert_eq!(actual["number"].as_f64().unwrap().to_bits(), bits);
        }
        for containers in [126, 127, 128, 129] {
            let mut value = serde_json::json!(0);
            for _ in 0..containers {
                value = serde_json::json!([value]);
            }
            let text = serde_json::to_string_pretty(&value).unwrap();
            let legacy = serde_json::from_str::<serde_json::Value>(&text);
            let actual = embedded_value(value);
            match (actual, legacy) {
                (Ok(actual), Ok(legacy)) => assert_eq!(actual, legacy),
                (Err(actual), Err(legacy)) => assert_eq!(actual.to_string(), legacy.to_string()),
                _ => panic!("embedded parser depth behavior changed at {containers}"),
            }
        }
    }

    #[test]
    fn asset_embedded_checkpoint_matches_legacy_bytes_and_scoped_validation() {
        let mut asset = AssetDocument::new().unwrap();
        let mut document = Document::new(mesh_model::PolyMesh::default()).unwrap();
        document.state.dimension_target = Some(crate::DimensionTarget {
            revision: 0,
            target: serde_json::json!({
                "kind": "simple_prism",
                "numbers": [-0.0, f64::from_bits(1), f64::MAX, u64::MAX],
                "escaped": "é\n\t\"\\"
            })
            .as_object()
            .unwrap()
            .clone(),
        });
        let legacy_document: serde_json::Value =
            serde_json::from_str(&document.to_json().unwrap()).unwrap();
        Arc::make_mut(&mut asset.current).parts.insert(
            "part".into(),
            Part {
                document: Arc::new(document),
                sockets: BTreeMap::new(),
            },
        );
        for compact in [false, true] {
            let actual = asset.checkpoint_json(compact).unwrap();
            let mut legacy: Envelope = serde_json::from_str(&actual).unwrap();
            legacy.payload.documents = vec![legacy_document.clone()];
            legacy.checksum = checksum(&legacy.payload).unwrap();
            let expected = if compact {
                serde_json::to_string(&legacy).unwrap()
            } else {
                serde_json::to_string_pretty(&legacy).unwrap()
            };
            assert_eq!(actual, expected);
        }
        let part = Arc::make_mut(&mut asset.current)
            .parts
            .get_mut("part")
            .unwrap();
        Arc::get_mut(&mut part.document).unwrap().state.next_id = 0;
        for result in [asset.to_json(), asset.to_compact_json()] {
            assert!(matches!(result, Err(AssetError::Part { part, .. }) if part == "part"));
        }
    }

    #[test]
    fn asset_compact_checkpoint_legacy_pretty_bytes_and_checksum_are_identical() {
        let asset = AssetDocument::new().unwrap();
        let pretty = asset.to_json().unwrap();
        let compact = asset.to_compact_json().unwrap();
        let envelope: Envelope = serde_json::from_str(&compact).unwrap();
        // Frozen legacy encoder: typed field order and indentation, not Value key order.
        assert_eq!(pretty, serde_json::to_string_pretty(&envelope).unwrap());
        assert_eq!(compact, serde_json::to_string(&envelope).unwrap());
        assert!(compact.len() < pretty.len());
        assert!(!compact.contains('\n'));
        assert_eq!(
            AssetDocument::from_json(&compact)
                .unwrap()
                .to_json()
                .unwrap(),
            pretty
        );
    }
}

#[cfg(test)]
mod arc_station_native_tests {
    use super::*;

    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "arc-station-native-test-reference"
        }
        fn execute(
            &mut self,
            plan: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(plan).map_err(|error| error.to_string())
        }
    }
    fn definition(enabled: bool) -> program::Program {
        let mut value = serde_json::json!({"version":1,"parameters":{},"steps":[
            {"name":"route","action":{"kind":"define_arc","center":[0,0,0],"normal":[0,0,1],"start_direction":[1,0,0],"radius":2,"sweep_degrees":60,"segments_per_quarter":8}},
            {"name":"section","action":{"kind":"define_profile","outer":{"kind":"rectangle","center":[0,0],"size":[0.2,0.2]},"holes":[]}},
            {"name":"sweep","action":{"kind":"sweep_path_resources","path":"route","profile":"section","up":[0,0,1],"capped":true,"material":0}}
        ]});
        if enabled {
            value["steps"][2]["action"]["station_frames"] = serde_json::json!("analytic_arc");
        }
        serde_json::from_value(value).unwrap()
    }
    fn define(name: &str, enabled: bool) -> Command {
        Command::DefinePart {
            name: name.into(),
            program: definition(enabled),
            sockets: BTreeMap::new(),
        }
    }
    fn check(asset: &AssetDocument, required: bool) {
        let text = asset.to_json().unwrap();
        assert_eq!(
            AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
            text
        );
        let mut envelope: Envelope = serde_json::from_str(&text).unwrap();
        let capability = "analytic_arc_station_frames_v1";
        assert_eq!(
            envelope
                .payload
                .required_capabilities
                .iter()
                .any(|c| c == capability),
            required
        );
        assert_eq!(
            envelope
                .payload
                .required_capabilities
                .iter()
                .any(|c| c == "sweep_station_tangents_v1"),
            required
        );
        if required {
            envelope
                .payload
                .required_capabilities
                .retain(|c| c != capability);
            envelope.checksum = checksum(&envelope.payload).unwrap();
            let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
    }
    #[test]
    fn analytic_arc_station_frames_asset_legacy_defaults_history_and_abandoned_edit() {
        let mut asset = AssetDocument::new().unwrap();
        asset
            .apply(0, "part", vec![define("host", false)], &mut Reference)
            .unwrap();
        check(&asset, false);
        asset
            .apply(
                1,
                "edit",
                vec![Command::EditPart {
                    part: "host".into(),
                    commands: vec![crate::Command::ReplaceProgram {
                        program: definition(true),
                    }],
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        check(&asset, true);
        asset.redo(asset.revision()).unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        asset
            .apply(
                asset.revision(),
                "branch",
                vec![define("other", false)],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
    }
    #[test]
    fn analytic_arc_station_frames_asset_checks_unreferenced_document_entries() {
        let mut donor = AssetDocument::new().unwrap();
        donor
            .apply(0, "part", vec![define("host", true)], &mut Reference)
            .unwrap();
        let donor: Envelope = serde_json::from_str(&donor.to_json().unwrap()).unwrap();
        let mut envelope: Envelope =
            serde_json::from_str(&AssetDocument::new().unwrap().to_json().unwrap()).unwrap();
        envelope.payload.documents = donor.payload.documents;
        envelope.payload.required_capabilities = donor.payload.required_capabilities;
        envelope.checksum = checksum(&envelope.payload).unwrap();
        AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap()).unwrap();
        envelope
            .payload
            .required_capabilities
            .retain(|c| c != "analytic_arc_station_frames_v1");
        envelope.checksum = checksum(&envelope.payload).unwrap();
        let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("analytic_arc_station_frames_v1"), "{error}");
    }
}

#[cfg(test)]
mod cyclic_profile_native_tests {
    use super::*;
    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "cyclic-profile-native-test-reference"
        }
        fn execute(
            &mut self,
            plan: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(plan).map_err(|error| error.to_string())
        }
    }
    fn definition() -> program::Program {
        serde_json::from_str(include_str!(
            "../../../../docs/examples/cyclic-quad-row/program.json"
        ))
        .unwrap()
    }
    fn define() -> Command {
        Command::DefinePart {
            name: "cuff".into(),
            program: definition(),
            sockets: BTreeMap::new(),
        }
    }
    fn check(asset: &AssetDocument, required: bool) {
        let text = asset.to_json().unwrap();
        assert_eq!(
            AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
            text
        );
        let mut envelope: Envelope = serde_json::from_str(&text).unwrap();
        let capability = "cyclic_profile_quad_row_v1";
        assert_eq!(
            envelope
                .payload
                .required_capabilities
                .iter()
                .any(|c| c == capability),
            required
        );
        if required {
            envelope
                .payload
                .required_capabilities
                .retain(|c| c != capability);
            envelope.checksum = checksum(&envelope.payload).unwrap();
            let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
    }
    #[test]
    fn cyclic_profile_quad_row_asset_history_regeneration_and_abandoned_definition() {
        let mut asset = AssetDocument::new().unwrap();
        check(&asset, false);
        assert!(CYCLIC_PROFILE_ROW.command(&define()));
        assert!(CYCLIC_PROFILE_ROW.command(&Command::EditPart {
            part: "cuff".into(),
            commands: vec![crate::Command::ReplaceProgram {
                program: definition()
            }]
        }));
        asset
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        check(&asset, true);
        asset
            .apply(
                1,
                "advance",
                vec![Command::EditPart {
                    part: "cuff".into(),
                    commands: vec![crate::Command::SetParameters {
                        values: BTreeMap::from([("advance".into(), 0.08)]),
                    }],
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        check(&asset, true);
        asset.redo(asset.revision()).unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        asset.undo(asset.revision()).unwrap();
        let program = serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"box","action":{"kind":"box","size":[1,1,1]}}]})).unwrap();
        asset
            .apply(
                asset.revision(),
                "branch",
                vec![Command::DefinePart {
                    name: "other".into(),
                    program,
                    sockets: BTreeMap::new(),
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
    }
    #[test]
    fn cyclic_profile_quad_row_asset_checks_unreferenced_document_entries() {
        let mut donor = AssetDocument::new().unwrap();
        donor
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        let donor: Envelope = serde_json::from_str(&donor.to_json().unwrap()).unwrap();
        let mut envelope: Envelope =
            serde_json::from_str(&AssetDocument::new().unwrap().to_json().unwrap()).unwrap();
        envelope.payload.documents = donor.payload.documents;
        envelope.payload.required_capabilities = donor.payload.required_capabilities;
        envelope.checksum = checksum(&envelope.payload).unwrap();
        AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap()).unwrap();
        envelope
            .payload
            .required_capabilities
            .retain(|c| c != "cyclic_profile_quad_row_v1");
        envelope.checksum = checksum(&envelope.payload).unwrap();
        let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("cyclic_profile_quad_row_v1"), "{error}");
    }
}

#[cfg(test)]
mod edge_path_sweep_native_tests {
    use super::*;
    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "cyclic-profile-native-test-reference"
        }
        fn execute(
            &mut self,
            plan: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(plan).map_err(|error| error.to_string())
        }
    }
    fn definition() -> program::Program {
        serde_json::from_str(include_str!(
            "../../../../docs/examples/edge-path-sweep/program.json"
        ))
        .unwrap()
    }
    fn define() -> Command {
        Command::DefinePart {
            name: "hatch".into(),
            program: definition(),
            sockets: BTreeMap::new(),
        }
    }
    fn check(asset: &AssetDocument, required: bool) {
        let text = asset.to_json().unwrap();
        assert_eq!(
            AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
            text
        );
        let mut envelope: Envelope = serde_json::from_str(&text).unwrap();
        let capability = "edge_path_sweep_v1";
        assert_eq!(
            envelope
                .payload
                .required_capabilities
                .iter()
                .any(|c| c == capability),
            required
        );
        if required {
            envelope
                .payload
                .required_capabilities
                .retain(|c| c != capability);
            envelope.checksum = checksum(&envelope.payload).unwrap();
            let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
    }
    #[test]
    fn edge_path_sweep_asset_history_regeneration_and_abandoned_definition() {
        let mut asset = AssetDocument::new().unwrap();
        check(&asset, false);
        assert!(EDGE_PATH_SWEEP.command(&define()));
        assert!(EDGE_PATH_SWEEP.command(&Command::EditPart {
            part: "hatch".into(),
            commands: vec![crate::Command::ReplaceProgram {
                program: definition()
            }]
        }));
        asset
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        check(&asset, true);
        asset
            .apply(
                1,
                "advance",
                vec![Command::EditPart {
                    part: "hatch".into(),
                    commands: vec![crate::Command::SetParameters {
                        values: BTreeMap::from([("width".into(), 2.7)]),
                    }],
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        check(&asset, true);
        asset.redo(asset.revision()).unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        asset.undo(asset.revision()).unwrap();
        let program = serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"box","action":{"kind":"box","size":[1,1,1]}}]})).unwrap();
        asset
            .apply(
                asset.revision(),
                "branch",
                vec![Command::DefinePart {
                    name: "other".into(),
                    program,
                    sockets: BTreeMap::new(),
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
    }
    #[test]
    fn edge_path_sweep_asset_checks_unreferenced_document_entries() {
        let mut donor = AssetDocument::new().unwrap();
        donor
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        let donor: Envelope = serde_json::from_str(&donor.to_json().unwrap()).unwrap();
        let mut envelope: Envelope =
            serde_json::from_str(&AssetDocument::new().unwrap().to_json().unwrap()).unwrap();
        envelope.payload.documents = donor.payload.documents;
        envelope.payload.required_capabilities = donor.payload.required_capabilities;
        envelope.checksum = checksum(&envelope.payload).unwrap();
        AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap()).unwrap();
        envelope
            .payload
            .required_capabilities
            .retain(|c| c != "edge_path_sweep_v1");
        envelope.checksum = checksum(&envelope.payload).unwrap();
        let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("edge_path_sweep_v1"), "{error}");
    }
}

#[cfg(test)]
mod mirror_weld_native_tests {
    use super::*;
    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "mirror-weld-native-test-reference"
        }
        fn execute(
            &mut self,
            plan: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(plan).map_err(|error| error.to_string())
        }
    }
    fn definition() -> program::Program {
        serde_json::from_str(include_str!(
            "../../../../docs/examples/mirror-weld/program.json"
        ))
        .unwrap()
    }
    fn define() -> Command {
        Command::DefinePart {
            name: "housing".into(),
            program: definition(),
            sockets: BTreeMap::new(),
        }
    }
    fn check(asset: &AssetDocument, required: bool) {
        let text = asset.to_json().unwrap();
        assert_eq!(
            AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
            text
        );
        let mut envelope: Envelope = serde_json::from_str(&text).unwrap();
        let capability = "mirror_weld_v1";
        assert_eq!(
            envelope
                .payload
                .required_capabilities
                .iter()
                .any(|c| c == capability),
            required
        );
        if required {
            envelope
                .payload
                .required_capabilities
                .retain(|c| c != capability);
            envelope.checksum = checksum(&envelope.payload).unwrap();
            let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
    }
    #[test]
    fn mirror_weld_asset_history_regeneration_and_abandoned_definition() {
        let mut asset = AssetDocument::new().unwrap();
        check(&asset, false);
        assert!(MIRROR_WELD.command(&define()));
        assert!(MIRROR_WELD.command(&Command::EditPart {
            part: "housing".into(),
            commands: vec![crate::Command::ReplaceProgram {
                program: definition()
            }]
        }));
        asset
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        check(&asset, true);
        asset
            .apply(
                1,
                "advance",
                vec![Command::EditPart {
                    part: "housing".into(),
                    commands: vec![crate::Command::SetParameters {
                        values: BTreeMap::from([("reach".into(), 1.25)]),
                    }],
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        check(&asset, true);
        asset.redo(asset.revision()).unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        asset.undo(asset.revision()).unwrap();
        let program = serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"box","action":{"kind":"box","size":[1,1,1]}}]})).unwrap();
        asset
            .apply(
                asset.revision(),
                "branch",
                vec![Command::DefinePart {
                    name: "other".into(),
                    program,
                    sockets: BTreeMap::new(),
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
    }
    #[test]
    fn mirror_weld_asset_checks_unreferenced_document_entries() {
        let mut donor = AssetDocument::new().unwrap();
        donor
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        let donor: Envelope = serde_json::from_str(&donor.to_json().unwrap()).unwrap();
        let mut envelope: Envelope =
            serde_json::from_str(&AssetDocument::new().unwrap().to_json().unwrap()).unwrap();
        envelope.payload.documents = donor.payload.documents;
        envelope.payload.required_capabilities = donor.payload.required_capabilities;
        envelope.checksum = checksum(&envelope.payload).unwrap();
        AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap()).unwrap();
        envelope
            .payload
            .required_capabilities
            .retain(|c| c != "mirror_weld_v1");
        envelope.checksum = checksum(&envelope.payload).unwrap();
        let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("mirror_weld_v1"), "{error}");
    }
}

#[cfg(test)]
mod cap_boundary_region_native_tests {
    use super::*;
    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "cap-boundary-region-native-test-reference"
        }
        fn execute(
            &mut self,
            plan: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(plan).map_err(|error| error.to_string())
        }
    }
    fn definition() -> program::Program {
        serde_json::from_str(include_str!(
            "../../../../docs/examples/cap-boundary-region/program.json"
        ))
        .unwrap()
    }
    fn define() -> Command {
        Command::DefinePart {
            name: "housing".into(),
            program: definition(),
            sockets: BTreeMap::new(),
        }
    }
    fn check(asset: &AssetDocument, required: bool) {
        let text = asset.to_json().unwrap();
        assert_eq!(
            AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
            text
        );
        let mut envelope: Envelope = serde_json::from_str(&text).unwrap();
        let capability = "cap_boundary_region_v1";
        assert_eq!(
            envelope
                .payload
                .required_capabilities
                .iter()
                .any(|c| c == capability),
            required
        );
        if required {
            envelope
                .payload
                .required_capabilities
                .retain(|c| c != capability);
            envelope.checksum = checksum(&envelope.payload).unwrap();
            let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
    }
    #[test]
    fn cap_boundary_region_asset_history_regeneration_and_abandoned_definition() {
        let mut asset = AssetDocument::new().unwrap();
        check(&asset, false);
        assert!(CAP_BOUNDARY_REGION.command(&define()));
        assert!(CAP_BOUNDARY_REGION.command(&Command::EditPart {
            part: "housing".into(),
            commands: vec![crate::Command::ReplaceProgram {
                program: definition()
            }]
        }));
        asset
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        check(&asset, true);
        asset
            .apply(
                1,
                "advance",
                vec![Command::EditPart {
                    part: "housing".into(),
                    commands: vec![crate::Command::SetParameters {
                        values: BTreeMap::from([("height".into(), 1.25)]),
                    }],
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        check(&asset, true);
        asset.redo(asset.revision()).unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        asset.undo(asset.revision()).unwrap();
        let program = serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"box","action":{"kind":"box","size":[1,1,1]}}]})).unwrap();
        asset
            .apply(
                asset.revision(),
                "branch",
                vec![Command::DefinePart {
                    name: "other".into(),
                    program,
                    sockets: BTreeMap::new(),
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
    }
    #[test]
    fn cap_boundary_region_asset_checks_unreferenced_document_entries() {
        let mut donor = AssetDocument::new().unwrap();
        donor
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        let donor: Envelope = serde_json::from_str(&donor.to_json().unwrap()).unwrap();
        let mut envelope: Envelope =
            serde_json::from_str(&AssetDocument::new().unwrap().to_json().unwrap()).unwrap();
        envelope.payload.documents = donor.payload.documents;
        envelope.payload.required_capabilities = donor.payload.required_capabilities;
        envelope.checksum = checksum(&envelope.payload).unwrap();
        AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap()).unwrap();
        envelope
            .payload
            .required_capabilities
            .retain(|c| c != "cap_boundary_region_v1");
        envelope.checksum = checksum(&envelope.payload).unwrap();
        let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("cap_boundary_region_v1"), "{error}");
    }
}

#[cfg(test)]
mod stitch_boundary_loops_native_tests {
    use super::*;
    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "stitch-boundary-loops-native-test-reference"
        }
        fn execute(
            &mut self,
            plan: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(plan).map_err(|error| error.to_string())
        }
    }
    fn definition() -> program::Program {
        serde_json::from_str(include_str!(
            "../../../../docs/examples/stitch-boundary-loops/program.json"
        ))
        .unwrap()
    }
    fn define() -> Command {
        Command::DefinePart {
            name: "housing".into(),
            program: definition(),
            sockets: BTreeMap::new(),
        }
    }
    fn check(asset: &AssetDocument, required: bool) {
        let text = asset.to_json().unwrap();
        assert_eq!(
            AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
            text
        );
        let mut envelope: Envelope = serde_json::from_str(&text).unwrap();
        let capability = "stitch_boundary_loops_v1";
        assert_eq!(
            envelope
                .payload
                .required_capabilities
                .iter()
                .any(|c| c == capability),
            required
        );
        if required {
            envelope
                .payload
                .required_capabilities
                .retain(|c| c != capability);
            envelope.checksum = checksum(&envelope.payload).unwrap();
            let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
    }
    #[test]
    fn stitch_boundary_loops_asset_history_regeneration_and_abandoned_definition() {
        let mut asset = AssetDocument::new().unwrap();
        check(&asset, false);
        assert!(STITCH_BOUNDARY_LOOPS.command(&define()));
        assert!(STITCH_BOUNDARY_LOOPS.command(&Command::EditPart {
            part: "housing".into(),
            commands: vec![crate::Command::ReplaceProgram {
                program: definition()
            }]
        }));
        asset
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        check(&asset, true);
        asset
            .apply(
                1,
                "advance",
                vec![Command::EditPart {
                    part: "housing".into(),
                    commands: vec![crate::Command::SetParameters {
                        values: BTreeMap::from([("collar_length".into(), 0.03125)]),
                    }],
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        check(&asset, true);
        asset.redo(asset.revision()).unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        asset.undo(asset.revision()).unwrap();
        let program = serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"box","action":{"kind":"box","size":[1,1,1]}}]})).unwrap();
        asset
            .apply(
                asset.revision(),
                "branch",
                vec![Command::DefinePart {
                    name: "other".into(),
                    program,
                    sockets: BTreeMap::new(),
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
    }
    #[test]
    fn stitch_boundary_loops_asset_checks_unreferenced_document_entries() {
        let mut donor = AssetDocument::new().unwrap();
        donor
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        let donor: Envelope = serde_json::from_str(&donor.to_json().unwrap()).unwrap();
        let mut envelope: Envelope =
            serde_json::from_str(&AssetDocument::new().unwrap().to_json().unwrap()).unwrap();
        envelope.payload.documents = donor.payload.documents;
        envelope.payload.required_capabilities = donor.payload.required_capabilities;
        envelope.checksum = checksum(&envelope.payload).unwrap();
        AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap()).unwrap();
        envelope
            .payload
            .required_capabilities
            .retain(|c| c != "stitch_boundary_loops_v1");
        envelope.checksum = checksum(&envelope.payload).unwrap();
        let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("stitch_boundary_loops_v1"), "{error}");
    }
}

#[cfg(test)]
mod plane_trim_native_tests {
    use super::*;
    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "plane-trim-native-test-reference"
        }
        fn execute(
            &mut self,
            plan: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(plan).map_err(|error| error.to_string())
        }
    }
    fn definition() -> program::Program {
        serde_json::from_str(include_str!(
            "../../../../docs/examples/plane-trim/program.json"
        ))
        .unwrap()
    }
    fn define() -> Command {
        Command::DefinePart {
            name: "housing".into(),
            program: definition(),
            sockets: BTreeMap::new(),
        }
    }
    fn check(asset: &AssetDocument, required: bool) {
        let text = asset.to_json().unwrap();
        assert_eq!(
            AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
            text
        );
        let mut envelope: Envelope = serde_json::from_str(&text).unwrap();
        let capability = "plane_trim_v1";
        assert_eq!(
            envelope
                .payload
                .required_capabilities
                .iter()
                .any(|c| c == capability),
            required
        );
        if required {
            envelope
                .payload
                .required_capabilities
                .retain(|c| c != capability);
            envelope.checksum = checksum(&envelope.payload).unwrap();
            let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
    }
    #[test]
    fn plane_trim_asset_history_regeneration_and_abandoned_definition() {
        let mut asset = AssetDocument::new().unwrap();
        check(&asset, false);
        assert!(PLANE_TRIM.command(&define()));
        assert!(PLANE_TRIM.command(&Command::EditPart {
            part: "housing".into(),
            commands: vec![crate::Command::ReplaceProgram {
                program: definition()
            }]
        }));
        asset
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        check(&asset, true);
        asset
            .apply(
                1,
                "advance",
                vec![Command::EditPart {
                    part: "housing".into(),
                    commands: vec![crate::Command::SetParameters {
                        values: BTreeMap::from([("plane_height".into(), 1.25)]),
                    }],
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        check(&asset, true);
        asset.redo(asset.revision()).unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        asset.undo(asset.revision()).unwrap();
        let program = serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"box","action":{"kind":"box","size":[1,1,1]}}]})).unwrap();
        asset
            .apply(
                asset.revision(),
                "branch",
                vec![Command::DefinePart {
                    name: "other".into(),
                    program,
                    sockets: BTreeMap::new(),
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
    }
    #[test]
    fn plane_trim_asset_checks_unreferenced_document_entries() {
        let mut donor = AssetDocument::new().unwrap();
        donor
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        let donor: Envelope = serde_json::from_str(&donor.to_json().unwrap()).unwrap();
        let mut envelope: Envelope =
            serde_json::from_str(&AssetDocument::new().unwrap().to_json().unwrap()).unwrap();
        envelope.payload.documents = donor.payload.documents;
        envelope.payload.required_capabilities = donor.payload.required_capabilities;
        envelope.checksum = checksum(&envelope.payload).unwrap();
        AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap()).unwrap();
        envelope
            .payload
            .required_capabilities
            .retain(|c| c != "plane_trim_v1");
        envelope.checksum = checksum(&envelope.payload).unwrap();
        let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("plane_trim_v1"), "{error}");
    }
}

#[cfg(test)]
mod extrude_section_native_tests {
    use super::*;
    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "extrude-section-native-test-reference"
        }
        fn execute(
            &mut self,
            plan: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(plan).map_err(|error| error.to_string())
        }
    }
    fn definition() -> program::Program {
        serde_json::from_str(include_str!(
            "../../../../docs/examples/extrude-section/program.json"
        ))
        .unwrap()
    }
    fn define() -> Command {
        Command::DefinePart {
            name: "housing".into(),
            program: definition(),
            sockets: BTreeMap::new(),
        }
    }
    fn check(asset: &AssetDocument, required: bool) {
        let text = asset.to_json().unwrap();
        assert_eq!(
            AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
            text
        );
        let mut envelope: Envelope = serde_json::from_str(&text).unwrap();
        let capability = "extrude_section_v1";
        assert_eq!(
            envelope
                .payload
                .required_capabilities
                .iter()
                .any(|c| c == capability),
            required
        );
        if required {
            envelope
                .payload
                .required_capabilities
                .retain(|c| c != capability);
            envelope.checksum = checksum(&envelope.payload).unwrap();
            let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
    }
    #[test]
    fn extrude_section_asset_history_regeneration_and_abandoned_definition() {
        let mut asset = AssetDocument::new().unwrap();
        check(&asset, false);
        assert!(EXTRUDE_SECTION.command(&define()));
        assert!(EXTRUDE_SECTION.command(&Command::EditPart {
            part: "housing".into(),
            commands: vec![crate::Command::ReplaceProgram {
                program: definition()
            }]
        }));
        asset
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        check(&asset, true);
        asset
            .apply(
                1,
                "advance",
                vec![Command::EditPart {
                    part: "housing".into(),
                    commands: vec![crate::Command::SetParameters {
                        values: BTreeMap::from([("plane_height".into(), 1.5)]),
                    }],
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        check(&asset, true);
        asset.redo(asset.revision()).unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        asset.undo(asset.revision()).unwrap();
        let program = serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"box","action":{"kind":"box","size":[1,1,1]}}]})).unwrap();
        asset
            .apply(
                asset.revision(),
                "branch",
                vec![Command::DefinePart {
                    name: "other".into(),
                    program,
                    sockets: BTreeMap::new(),
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
    }
    #[test]
    fn extrude_section_asset_checks_unreferenced_document_entries() {
        let mut donor = AssetDocument::new().unwrap();
        donor
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        let donor: Envelope = serde_json::from_str(&donor.to_json().unwrap()).unwrap();
        let mut envelope: Envelope =
            serde_json::from_str(&AssetDocument::new().unwrap().to_json().unwrap()).unwrap();
        envelope.payload.documents = donor.payload.documents;
        envelope.payload.required_capabilities = donor.payload.required_capabilities;
        envelope.checksum = checksum(&envelope.payload).unwrap();
        AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap()).unwrap();
        envelope
            .payload
            .required_capabilities
            .retain(|c| c != "extrude_section_v1");
        envelope.checksum = checksum(&envelope.payload).unwrap();
        let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("extrude_section_v1"), "{error}");
    }
}

#[cfg(test)]
mod shell_holed_sheet_native_tests {
    use super::*;
    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "shell-holed-sheet-native-test-reference"
        }
        fn execute(
            &mut self,
            plan: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(plan).map_err(|error| error.to_string())
        }
    }
    fn definition() -> program::Program {
        serde_json::from_str(include_str!(
            "../../../../docs/examples/shell-holed-sheet/program.json"
        ))
        .unwrap()
    }
    fn define() -> Command {
        Command::DefinePart {
            name: "housing".into(),
            program: definition(),
            sockets: BTreeMap::new(),
        }
    }
    fn check(asset: &AssetDocument, required: bool) {
        let text = asset.to_json().unwrap();
        assert_eq!(
            AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
            text
        );
        let mut envelope: Envelope = serde_json::from_str(&text).unwrap();
        let capability = "shell_holed_sheet_v1";
        assert_eq!(
            envelope
                .payload
                .required_capabilities
                .iter()
                .any(|c| c == capability),
            required
        );
        if required {
            envelope
                .payload
                .required_capabilities
                .retain(|c| c != capability);
            envelope.checksum = checksum(&envelope.payload).unwrap();
            let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
    }
    #[test]
    fn shell_holed_sheet_asset_history_regeneration_and_abandoned_definition() {
        let mut asset = AssetDocument::new().unwrap();
        check(&asset, false);
        assert!(SHELL_HOLED_SHEET.command(&define()));
        assert!(SHELL_HOLED_SHEET.command(&Command::EditPart {
            part: "housing".into(),
            commands: vec![crate::Command::ReplaceProgram {
                program: definition()
            }]
        }));
        asset
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        check(&asset, true);
        asset
            .apply(
                1,
                "advance",
                vec![Command::EditPart {
                    part: "housing".into(),
                    commands: vec![crate::Command::SetParameters {
                        values: BTreeMap::from([("thickness".into(), 0.375)]),
                    }],
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        check(&asset, true);
        asset.redo(asset.revision()).unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        asset.undo(asset.revision()).unwrap();
        let program = serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"box","action":{"kind":"box","size":[1,1,1]}}]})).unwrap();
        asset
            .apply(
                asset.revision(),
                "branch",
                vec![Command::DefinePart {
                    name: "other".into(),
                    program,
                    sockets: BTreeMap::new(),
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
    }
    #[test]
    fn shell_holed_sheet_asset_checks_unreferenced_document_entries() {
        let mut donor = AssetDocument::new().unwrap();
        donor
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        let donor: Envelope = serde_json::from_str(&donor.to_json().unwrap()).unwrap();
        let mut envelope: Envelope =
            serde_json::from_str(&AssetDocument::new().unwrap().to_json().unwrap()).unwrap();
        envelope.payload.documents = donor.payload.documents;
        envelope.payload.required_capabilities = donor.payload.required_capabilities;
        envelope.checksum = checksum(&envelope.payload).unwrap();
        AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap()).unwrap();
        envelope
            .payload
            .required_capabilities
            .retain(|c| c != "shell_holed_sheet_v1");
        envelope.checksum = checksum(&envelope.payload).unwrap();
        let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("shell_holed_sheet_v1"), "{error}");
    }
}

#[cfg(test)]
mod parting_cut_native_tests {
    use super::*;
    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "parting-cut-native-test-reference"
        }
        fn execute(
            &mut self,
            plan: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(plan).map_err(|error| error.to_string())
        }
    }
    fn definition() -> program::Program {
        serde_json::from_str(include_str!(
            "../../../../docs/examples/parting-cut/program.json"
        ))
        .unwrap()
    }
    fn define() -> Command {
        Command::DefinePart {
            name: "housing".into(),
            program: definition(),
            sockets: BTreeMap::new(),
        }
    }
    fn check(asset: &AssetDocument, required: bool) {
        let text = asset.to_json().unwrap();
        assert_eq!(
            AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
            text
        );
        let mut envelope: Envelope = serde_json::from_str(&text).unwrap();
        let capability = "parting_cut_v1";
        assert_eq!(
            envelope
                .payload
                .required_capabilities
                .iter()
                .any(|c| c == capability),
            required
        );
        if required {
            envelope
                .payload
                .required_capabilities
                .retain(|c| c != capability);
            envelope.checksum = checksum(&envelope.payload).unwrap();
            let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
    }
    #[test]
    fn parting_cut_asset_history_regeneration_and_abandoned_definition() {
        let mut asset = AssetDocument::new().unwrap();
        check(&asset, false);
        assert!(PARTING_CUT.command(&define()));
        assert!(PARTING_CUT.command(&Command::EditPart {
            part: "housing".into(),
            commands: vec![crate::Command::ReplaceProgram {
                program: definition()
            }]
        }));
        asset
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        check(&asset, true);
        asset
            .apply(
                1,
                "advance",
                vec![Command::EditPart {
                    part: "housing".into(),
                    commands: vec![crate::Command::SetParameters {
                        values: BTreeMap::from([("center".into(), 1.25)]),
                    }],
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        check(&asset, true);
        asset.redo(asset.revision()).unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        asset.undo(asset.revision()).unwrap();
        let program = serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"box","action":{"kind":"box","size":[1,1,1]}}]})).unwrap();
        asset
            .apply(
                asset.revision(),
                "branch",
                vec![Command::DefinePart {
                    name: "other".into(),
                    program,
                    sockets: BTreeMap::new(),
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
    }
    #[test]
    fn parting_cut_asset_checks_unreferenced_document_entries() {
        let mut donor = AssetDocument::new().unwrap();
        donor
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        let donor: Envelope = serde_json::from_str(&donor.to_json().unwrap()).unwrap();
        let mut envelope: Envelope =
            serde_json::from_str(&AssetDocument::new().unwrap().to_json().unwrap()).unwrap();
        envelope.payload.documents = donor.payload.documents;
        envelope.payload.required_capabilities = donor.payload.required_capabilities;
        envelope.checksum = checksum(&envelope.payload).unwrap();
        AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap()).unwrap();
        envelope
            .payload
            .required_capabilities
            .retain(|c| c != "parting_cut_v1");
        envelope.checksum = checksum(&envelope.payload).unwrap();
        let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("parting_cut_v1"), "{error}");
    }
}

#[cfg(test)]
mod extrude_perforated_region_native_tests {
    use super::*;
    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "extrude-perforated-region-native-test-reference"
        }
        fn execute(
            &mut self,
            plan: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(plan).map_err(|error| error.to_string())
        }
    }
    fn definition() -> program::Program {
        serde_json::from_str(include_str!(
            "../../../../docs/examples/extrude-perforated-region/program.json"
        ))
        .unwrap()
    }
    fn define() -> Command {
        Command::DefinePart {
            name: "housing".into(),
            program: definition(),
            sockets: BTreeMap::new(),
        }
    }
    fn check(asset: &AssetDocument, required: bool) {
        let text = asset.to_json().unwrap();
        assert_eq!(
            AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
            text
        );
        let mut envelope: Envelope = serde_json::from_str(&text).unwrap();
        let capability = "extrude_perforated_region_v1";
        assert_eq!(
            envelope
                .payload
                .required_capabilities
                .iter()
                .any(|c| c == capability),
            required
        );
        if required {
            envelope
                .payload
                .required_capabilities
                .retain(|c| c != capability);
            envelope.checksum = checksum(&envelope.payload).unwrap();
            let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
    }
    #[test]
    fn extrude_perforated_region_asset_history_regeneration_and_abandoned_definition() {
        let mut asset = AssetDocument::new().unwrap();
        check(&asset, false);
        assert!(EXTRUDE_PERFORATED_REGION.command(&define()));
        assert!(EXTRUDE_PERFORATED_REGION.command(&Command::EditPart {
            part: "housing".into(),
            commands: vec![crate::Command::ReplaceProgram {
                program: definition()
            }]
        }));
        asset
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        check(&asset, true);
        asset
            .apply(
                1,
                "advance",
                vec![Command::EditPart {
                    part: "housing".into(),
                    commands: vec![crate::Command::SetParameters {
                        values: BTreeMap::from([("lift".into(), 0.75)]),
                    }],
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        check(&asset, true);
        asset.redo(asset.revision()).unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        asset.undo(asset.revision()).unwrap();
        let program = serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"box","action":{"kind":"box","size":[1,1,1]}}]})).unwrap();
        asset
            .apply(
                asset.revision(),
                "branch",
                vec![Command::DefinePart {
                    name: "other".into(),
                    program,
                    sockets: BTreeMap::new(),
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
    }
    #[test]
    fn extrude_perforated_region_asset_checks_unreferenced_document_entries() {
        let mut donor = AssetDocument::new().unwrap();
        donor
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        let donor: Envelope = serde_json::from_str(&donor.to_json().unwrap()).unwrap();
        let mut envelope: Envelope =
            serde_json::from_str(&AssetDocument::new().unwrap().to_json().unwrap()).unwrap();
        envelope.payload.documents = donor.payload.documents;
        envelope.payload.required_capabilities = donor.payload.required_capabilities;
        envelope.checksum = checksum(&envelope.payload).unwrap();
        AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap()).unwrap();
        envelope
            .payload
            .required_capabilities
            .retain(|c| c != "extrude_perforated_region_v1");
        envelope.checksum = checksum(&envelope.payload).unwrap();
        let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("extrude_perforated_region_v1"), "{error}");
    }
}

#[cfg(test)]
mod inset_perforated_surface_region_native_tests {
    use super::*;
    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "inset-perforated-surface-region-native-test-reference"
        }
        fn execute(
            &mut self,
            plan: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(plan).map_err(|error| error.to_string())
        }
    }
    fn definition() -> program::Program {
        serde_json::from_str(include_str!(
            "../../../../docs/examples/inset-perforated-surface-region/program.json"
        ))
        .unwrap()
    }
    fn define() -> Command {
        Command::DefinePart {
            name: "housing".into(),
            program: definition(),
            sockets: BTreeMap::new(),
        }
    }
    fn check(asset: &AssetDocument, required: bool) {
        let text = asset.to_json().unwrap();
        assert_eq!(
            AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
            text
        );
        let mut envelope: Envelope = serde_json::from_str(&text).unwrap();
        let capability = "inset_perforated_surface_region_v1";
        assert_eq!(
            envelope
                .payload
                .required_capabilities
                .iter()
                .any(|c| c == capability),
            required
        );
        if required {
            assert!(
                !envelope
                    .payload
                    .required_capabilities
                    .iter()
                    .any(|c| c == "extrude_perforated_region_v1")
            );
            envelope
                .payload
                .required_capabilities
                .retain(|c| c != capability);
            envelope.checksum = checksum(&envelope.payload).unwrap();
            let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
    }
    #[test]
    fn inset_perforated_surface_region_asset_history_regeneration_and_abandoned_definition() {
        let mut asset = AssetDocument::new().unwrap();
        check(&asset, false);
        assert!(INSET_PERFORATED_SURFACE_REGION.command(&define()));
        assert!(INSET_PERFORATED_SURFACE_REGION.command(&Command::EditPart {
            part: "housing".into(),
            commands: vec![crate::Command::ReplaceProgram {
                program: definition()
            }]
        }));
        asset
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        check(&asset, true);
        asset
            .apply(
                1,
                "advance",
                vec![Command::EditPart {
                    part: "housing".into(),
                    commands: vec![crate::Command::SetParameters {
                        values: BTreeMap::from([("width".into(), 0.125)]),
                    }],
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        check(&asset, true);
        asset.redo(asset.revision()).unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        asset.undo(asset.revision()).unwrap();
        let program = serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"box","action":{"kind":"box","size":[1,1,1]}}]})).unwrap();
        asset
            .apply(
                asset.revision(),
                "branch",
                vec![Command::DefinePart {
                    name: "other".into(),
                    program,
                    sockets: BTreeMap::new(),
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
    }
    #[test]
    fn inset_perforated_surface_region_asset_checks_unreferenced_document_entries() {
        let mut donor = AssetDocument::new().unwrap();
        donor
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        let donor: Envelope = serde_json::from_str(&donor.to_json().unwrap()).unwrap();
        let mut envelope: Envelope =
            serde_json::from_str(&AssetDocument::new().unwrap().to_json().unwrap()).unwrap();
        envelope.payload.documents = donor.payload.documents;
        envelope.payload.required_capabilities = donor.payload.required_capabilities;
        envelope.checksum = checksum(&envelope.payload).unwrap();
        AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap()).unwrap();
        envelope
            .payload
            .required_capabilities
            .retain(|c| c != "inset_perforated_surface_region_v1");
        envelope.checksum = checksum(&envelope.payload).unwrap();
        let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
            .err()
            .unwrap()
            .to_string();
        assert!(
            error.contains("inset_perforated_surface_region_v1"),
            "{error}"
        );
    }
}

#[cfg(test)]
mod attributed_boolean_solid_native_tests {
    use super::*;
    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "attributed-boolean-solid-native-test-reference"
        }
        fn execute(
            &mut self,
            plan: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(plan).map_err(|error| error.to_string())
        }
    }
    fn definition() -> program::Program {
        serde_json::from_str(include_str!(
            "../../../../docs/examples/attributed-boolean-solid/program.json"
        ))
        .unwrap()
    }
    fn define() -> Command {
        Command::DefinePart {
            name: "housing".into(),
            program: definition(),
            sockets: BTreeMap::new(),
        }
    }
    fn check(asset: &AssetDocument, required: bool) {
        let text = asset.to_json().unwrap();
        assert_eq!(
            AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
            text
        );
        let mut envelope: Envelope = serde_json::from_str(&text).unwrap();
        let capability = "attributed_boolean_solid_v1";
        assert_eq!(
            envelope
                .payload
                .required_capabilities
                .iter()
                .any(|c| c == capability),
            required
        );
        if required {
            assert!(
                !envelope
                    .payload
                    .required_capabilities
                    .iter()
                    .any(|c| c == "inset_perforated_surface_region_v1")
            );
            envelope
                .payload
                .required_capabilities
                .retain(|c| c != capability);
            envelope.checksum = checksum(&envelope.payload).unwrap();
            let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
    }
    #[test]
    fn attributed_boolean_solid_asset_history_regeneration_and_abandoned_definition() {
        let mut asset = AssetDocument::new().unwrap();
        check(&asset, false);
        assert!(ATTRIBUTED_BOOLEAN_SOLID.command(&define()));
        assert!(ATTRIBUTED_BOOLEAN_SOLID.command(&Command::EditPart {
            part: "housing".into(),
            commands: vec![crate::Command::ReplaceProgram {
                program: definition()
            }]
        }));
        asset
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        check(&asset, true);
        asset
            .apply(
                1,
                "advance",
                vec![Command::EditPart {
                    part: "housing".into(),
                    commands: vec![crate::Command::SetParameters {
                        values: BTreeMap::from([("tool_x".into(), 1.)]),
                    }],
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        check(&asset, true);
        asset.redo(asset.revision()).unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        asset.undo(asset.revision()).unwrap();
        let program = serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"box","action":{"kind":"box","size":[1,1,1]}}]})).unwrap();
        asset
            .apply(
                asset.revision(),
                "branch",
                vec![Command::DefinePart {
                    name: "other".into(),
                    program,
                    sockets: BTreeMap::new(),
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
    }
    #[test]
    fn attributed_boolean_solid_asset_checks_unreferenced_document_entries() {
        let mut donor = AssetDocument::new().unwrap();
        donor
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        let donor: Envelope = serde_json::from_str(&donor.to_json().unwrap()).unwrap();
        let mut envelope: Envelope =
            serde_json::from_str(&AssetDocument::new().unwrap().to_json().unwrap()).unwrap();
        envelope.payload.documents = donor.payload.documents;
        envelope.payload.required_capabilities = donor.payload.required_capabilities;
        envelope.checksum = checksum(&envelope.payload).unwrap();
        AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap()).unwrap();
        envelope
            .payload
            .required_capabilities
            .retain(|c| c != "attributed_boolean_solid_v1");
        envelope.checksum = checksum(&envelope.payload).unwrap();
        let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("attributed_boolean_solid_v1"), "{error}");
    }
}

#[cfg(test)]
mod copy_face_region_native_tests {
    use super::*;
    struct Reference;
    impl Executor for Reference {
        fn backend_name(&self) -> &str {
            "copy-face-region-native-test-reference"
        }
        fn execute(
            &mut self,
            plan: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(plan).map_err(|error| error.to_string())
        }
    }
    fn definition() -> program::Program {
        serde_json::from_str(include_str!(
            "../../../../docs/examples/copy-face-region/program.json"
        ))
        .unwrap()
    }
    fn define() -> Command {
        Command::DefinePart {
            name: "housing".into(),
            program: definition(),
            sockets: BTreeMap::new(),
        }
    }
    fn check(asset: &AssetDocument, required: bool) {
        let text = asset.to_json().unwrap();
        assert_eq!(
            AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
            text
        );
        let mut envelope: Envelope = serde_json::from_str(&text).unwrap();
        let capability = "copy_face_region_v1";
        assert_eq!(
            envelope
                .payload
                .required_capabilities
                .iter()
                .any(|c| c == capability),
            required
        );
        if required {
            assert!(
                !envelope
                    .payload
                    .required_capabilities
                    .iter()
                    .any(|c| c == "attributed_boolean_solid_v1")
            );
            envelope
                .payload
                .required_capabilities
                .retain(|c| c != capability);
            envelope.checksum = checksum(&envelope.payload).unwrap();
            let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(capability), "{error}");
        }
    }
    #[test]
    fn copy_face_region_asset_history_regeneration_and_abandoned_definition() {
        let mut asset = AssetDocument::new().unwrap();
        check(&asset, false);
        assert!(COPY_FACE_REGION.command(&define()));
        assert!(COPY_FACE_REGION.command(&Command::EditPart {
            part: "housing".into(),
            commands: vec![crate::Command::ReplaceProgram {
                program: definition()
            }]
        }));
        asset
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        check(&asset, true);
        asset
            .apply(
                1,
                "advance",
                vec![Command::EditPart {
                    part: "housing".into(),
                    commands: vec![crate::Command::SetParameters {
                        values: BTreeMap::from([("lift".into(), 0.75)]),
                    }],
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        check(&asset, true);
        asset.redo(asset.revision()).unwrap();
        check(&asset, true);
        asset.undo(asset.revision()).unwrap();
        asset.undo(asset.revision()).unwrap();
        let program = serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[{"name":"box","action":{"kind":"box","size":[1,1,1]}}]})).unwrap();
        asset
            .apply(
                asset.revision(),
                "branch",
                vec![Command::DefinePart {
                    name: "other".into(),
                    program,
                    sockets: BTreeMap::new(),
                }],
                &mut Reference,
            )
            .unwrap();
        check(&asset, true);
    }
    #[test]
    fn copy_face_region_asset_checks_unreferenced_document_entries() {
        let mut donor = AssetDocument::new().unwrap();
        donor
            .apply(0, "part", vec![define()], &mut Reference)
            .unwrap();
        let donor: Envelope = serde_json::from_str(&donor.to_json().unwrap()).unwrap();
        let mut envelope: Envelope =
            serde_json::from_str(&AssetDocument::new().unwrap().to_json().unwrap()).unwrap();
        envelope.payload.documents = donor.payload.documents;
        envelope.payload.required_capabilities = donor.payload.required_capabilities;
        envelope.checksum = checksum(&envelope.payload).unwrap();
        AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap()).unwrap();
        envelope
            .payload
            .required_capabilities
            .retain(|c| c != "copy_face_region_v1");
        envelope.checksum = checksum(&envelope.payload).unwrap();
        let error = AssetDocument::from_json(&serde_json::to_string(&envelope).unwrap())
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("copy_face_region_v1"), "{error}");
    }
}
