//! Explicit derived character state. These requests never mutate the document cage.
use crate::Result;
use mesh_model::{PolyMesh, VertexId, character_skin as skin, character_topology as topology};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{io::Read, path::PathBuf};

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum CharacterRequest {
    Bind {
        bones: Vec<skin::Bone>,
        weights: Vec<Vec<skin::Influence>>,
    },
    Rebind {
        definition: Box<skin::Definition>,
    },
    Validate {
        definition: Box<skin::Definition>,
    },
    EditWeights {
        definition: Box<skin::Definition>,
        edits: Vec<skin::WeightEdit>,
    },
    SetMorph {
        definition: Box<skin::Definition>,
        target: skin::MorphTarget,
    },
    SetClips {
        definition: Box<skin::Definition>,
        clips: Vec<skin::Clip>,
    },
    Pose {
        definition: Box<skin::Definition>,
        pose: skin::Pose,
    },
    SampleClip {
        definition: Box<skin::Definition>,
        name: String,
        time: f32,
    },
    TransferWeights {
        source: Box<PolyMesh>,
        source_revision: u64,
        definition: Box<skin::Definition>,
        max_distance: f64,
    },
    ExportGlb {
        path: PathBuf,
        definition: Box<skin::Definition>,
        #[serde(default)]
        options: mesh_model::game::export::Options,
    },
    Save {
        path: PathBuf,
        definition: Box<skin::Definition>,
    },
    Load {
        path: PathBuf,
    },
}

pub(crate) fn execute(mesh: &PolyMesh, revision: u64, request: CharacterRequest) -> Result<Value> {
    let result = match request {
        CharacterRequest::Bind { bones, weights } => {
            json!({"definition":skin::bind(mesh, revision, bones, weights)?})
        }
        CharacterRequest::Rebind { definition } => {
            json!({"definition":skin::rebind(mesh, revision, &definition)?})
        }
        CharacterRequest::Validate { definition } => {
            skin::validate(mesh, revision, &definition)?;
            json!({"valid":true})
        }
        CharacterRequest::EditWeights { definition, edits } => {
            json!({"definition":skin::edit_weights(mesh, revision, &definition, &edits)?})
        }
        CharacterRequest::SetMorph { definition, target } => {
            json!({"definition":skin::set_morph(mesh, revision, &definition, target)?})
        }
        CharacterRequest::SetClips {
            mut definition,
            clips,
        } => {
            skin::validate(mesh, revision, &definition)?;
            definition.clips = clips;
            skin::validate(mesh, revision, &definition)?;
            json!({"definition":definition})
        }
        CharacterRequest::Pose { definition, pose } => {
            json!({"deformed":skin::deform(mesh, revision, &definition, &pose)?})
        }
        CharacterRequest::SampleClip {
            definition,
            name,
            time,
        } => json!({"deformed":skin::sample_clip(mesh, revision, &definition, &name, time)?}),
        CharacterRequest::TransferWeights {
            source,
            source_revision,
            definition,
            max_distance,
        } => {
            json!({"definition":skin::transfer_weights(&source, source_revision, &definition, mesh, revision, max_distance)?})
        }
        CharacterRequest::ExportGlb {
            path,
            definition,
            options,
        } => {
            let bytes = skin::glb(mesh, revision, &definition, &options)?;
            std::fs::write(&path, &bytes)?;
            json!({"path":path,"bytes":bytes.len()})
        }
        CharacterRequest::Save { path, definition } => {
            skin::validate(mesh, revision, &definition)?;
            std::fs::write(&path, serde_json::to_vec_pretty(&definition)?)?;
            json!({"path":path})
        }
        CharacterRequest::Load { path } => {
            let definition: skin::Definition = read_bounded(path)?;
            skin::validate(mesh, revision, &definition)?;
            json!({"definition":definition})
        }
    };
    Ok(json!({"revision":revision,"executor":"cpu-derived-character","result":result}))
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum SurfaceRequest {
    SoftSelection {
        selection: String,
        seeds: String,
        radius: f32,
        falloff: mesh_model::character_shape::Falloff,
    },
    SymmetryMapping {
        selection: String,
        plane: mesh_model::character_shape::SymmetryPlane,
        tolerance: f32,
    },
    Subdivision {
        levels: u32,
    },
    NewMultires {
        levels: u32,
    },
    SculptMultires {
        hierarchy: Box<topology::MultiresHierarchy>,
        level: u32,
        vertices: Vec<VertexId>,
        seeds: Vec<VertexId>,
        pins: Vec<VertexId>,
        masks: Vec<mesh_model::character_shape::VertexMaskGroup>,
        params: Box<mesh_model::character_shape::CharacterShapeParams>,
    },
    SetDetail {
        hierarchy: Box<topology::MultiresHierarchy>,
        level: u32,
        vertex: VertexId,
        displacement: [f32; 3],
    },
    EvaluateMultires {
        hierarchy: Box<topology::MultiresHierarchy>,
    },
    RebuildMultires {
        hierarchy: Box<topology::MultiresHierarchy>,
    },
    InspectProjection {
        reference: Box<topology::ReferenceSurface>,
        points: Vec<[f32; 3]>,
    },
    SaveMultires {
        path: PathBuf,
        hierarchy: Box<topology::MultiresHierarchy>,
    },
    LoadMultires {
        path: PathBuf,
    },
}

pub(crate) fn surface(
    document: &mesh_document::Document,
    request: SurfaceRequest,
) -> Result<Value> {
    let mesh = document.mesh();
    let selected = |name: &str| -> Result<Vec<VertexId>> {
        document
            .resolve_selection(name)?
            .into_iter()
            .map(|r| match r.entity {
                mesh_document::EntityRef::Vertex(v) => Ok(v),
                _ => Err("character inspection requires vertex selections".into()),
            })
            .collect()
    };
    let result = match request {
        SurfaceRequest::SoftSelection {
            selection,
            seeds,
            radius,
            falloff,
        } => {
            json!({"weights":mesh_model::character_shape::soft_selection_weights(mesh,&selected(&selection)?,&selected(&seeds)?,radius,falloff)?})
        }
        SurfaceRequest::SymmetryMapping {
            selection,
            plane,
            tolerance,
        } => {
            json!({"pairs":mesh_model::character_shape::symmetry_mapping(mesh,&selected(&selection)?,plane,tolerance)?})
        }
        SurfaceRequest::Subdivision { levels } => {
            json!({"evaluation":topology::evaluate_subdivision(mesh, levels)?})
        }
        SurfaceRequest::NewMultires { levels } => {
            json!({"hierarchy":topology::MultiresHierarchy::new(mesh.clone(), levels)?})
        }
        SurfaceRequest::SculptMultires {
            hierarchy,
            level,
            vertices,
            seeds,
            pins,
            masks,
            params,
        } => {
            current_cage(mesh, &hierarchy)?;
            json!({"hierarchy":hierarchy.sculpt_level(level,&vertices,&seeds,&pins,&masks,&params)?})
        }
        SurfaceRequest::SetDetail {
            mut hierarchy,
            level,
            vertex,
            displacement,
        } => {
            current_cage(mesh, &hierarchy)?;
            hierarchy.set_detail(level, vertex, displacement)?;
            json!({"hierarchy":hierarchy})
        }
        SurfaceRequest::EvaluateMultires { hierarchy } => {
            current_cage(mesh, &hierarchy)?;
            json!({"evaluation":hierarchy.evaluate()?})
        }
        SurfaceRequest::RebuildMultires { hierarchy } => {
            json!({"hierarchy":hierarchy.rebuild(mesh.clone())?})
        }
        SurfaceRequest::InspectProjection { reference, points } => {
            json!({"projection":topology::inspect_retopo_projection(&reference, &points)?})
        }
        SurfaceRequest::SaveMultires { path, hierarchy } => {
            current_cage(mesh, &hierarchy)?;
            hierarchy.evaluate()?;
            std::fs::write(&path, serde_json::to_vec_pretty(&hierarchy)?)?;
            json!({"path":path})
        }
        SurfaceRequest::LoadMultires { path } => {
            let hierarchy: topology::MultiresHierarchy = read_bounded(path)?;
            current_cage(mesh, &hierarchy)?;
            hierarchy.evaluate()?;
            json!({"hierarchy":hierarchy})
        }
    };
    Ok(
        json!({"document_id":document.id(),"revision":document.revision(),"executor":"cpu-derived-surface","result":result}),
    )
}
fn current_cage(mesh: &PolyMesh, hierarchy: &topology::MultiresHierarchy) -> Result<()> {
    if &hierarchy.cage != mesh {
        return Err("multires cage differs from current document; explicitly rebuild after compatible edits".into());
    }
    Ok(())
}
fn read_bounded<T: serde::de::DeserializeOwned>(path: PathBuf) -> Result<T> {
    const MAX_BYTES: u64 = 64 * 1024 * 1024;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("character state exceeds 64 MiB".into());
    }
    Ok(serde_json::from_slice(&bytes)?)
}
