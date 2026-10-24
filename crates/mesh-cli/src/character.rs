//! Explicit derived character state. These requests never mutate the document cage.
use crate::Result;
use mesh_model::{
    FaceId, PolyMesh, VertexId, character_detail as detail, character_skin as skin,
    character_topology as topology, character_weights as weights,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{io::Read, path::PathBuf};

#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum CharacterRequest {
    PaintWeights {
        definition: Box<skin::Definition>,
        params: weights::WeightPaint,
    },
    SmoothWeights {
        definition: Box<skin::Definition>,
        params: weights::WeightSmooth,
    },
    MirrorWeights {
        definition: Box<skin::Definition>,
        params: weights::WeightMirror,
    },
    CorrectiveFromPose {
        definition: Box<skin::Definition>,
        pose: skin::Pose,
        params: weights::CorrectiveRequest,
    },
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
        CharacterRequest::PaintWeights { definition, params } => {
            json!({"definition":weights::paint_weights(mesh,revision,&definition,&params)?})
        }
        CharacterRequest::SmoothWeights { definition, params } => {
            json!({"definition":weights::smooth_weights(mesh,revision,&definition,&params)?})
        }
        CharacterRequest::MirrorWeights { definition, params } => {
            json!({"definition":weights::mirror_weights(mesh,revision,&definition,&params)?})
        }
        CharacterRequest::CorrectiveFromPose {
            definition,
            pose,
            params,
        } => {
            json!({"correction":weights::corrective_from_pose(mesh,revision,&definition,&pose,&params)?})
        }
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
    InspectDensityRemesh {
        selection: String,
        #[serde(default)]
        pins: Option<String>,
        reference: Box<topology::ReferenceSurface>,
        params: mesh_document::program_facial::SelectionDensity,
    },
    InspectVolumeArap {
        selection: String,
        #[serde(default)]
        pins: Option<String>,
        handles: Vec<mesh_document::program_anatomy::SelectionHandle>,
        params: mesh_document::program_facial::SelectionVolume,
    },
    InspectSurfaceTrace {
        selection: String,
        params: mesh_document::program_anatomy::SelectionTrace,
    },
    InspectSubdivisionJointFit {
        selection: String,
        #[serde(default)]
        pins: Option<String>,
        params: Box<mesh_document::program_constrained_form::JointFit<String, f64, f32>>,
    },
    InspectSubdivisionConstrainedFair {
        selection: String,
        #[serde(default)]
        pins: Option<String>,
        params: Box<mesh_document::program_constrained_form::ConstrainedFair<String, f64, f32>>,
    },
    InspectSubdivisionCurveBrush {
        selection: String,
        #[serde(default)]
        pins: Option<String>,
        params: Box<mesh_document::program_constrained_form::CurveBrush<String, f64, f32>>,
    },
    InspectSubdivisionContourSpacing {
        selection: String,
        #[serde(default)]
        pins: Option<String>,
        params: Box<mesh_document::program_constrained_form::ContourSpacing<String, f64, f32>>,
    },
    InspectSubdivisionDirectionalHandles {
        selection: String,
        #[serde(default)]
        pins: Option<String>,
        params: Box<mesh_document::program_form_control::Directional<String, f32>>,
    },
    InspectSubdivisionFrameFit {
        selection: String,
        #[serde(default)]
        pins: Option<String>,
        params: Box<mesh_document::program_form_control::FrameFit<String, f64, f32>>,
    },
    InspectSubdivisionViewContourFit {
        selection: String,
        #[serde(default)]
        pins: Option<String>,
        params: Box<mesh_document::program_form_control::ViewContourFit<String, f64, f32>>,
    },
    SampleSubdivisionFrames {
        samples: Vec<mesh_document::program_surface_control::Sample<String, f32>>,
    },
    SampleSubdivisionSurface {
        samples: Vec<mesh_document::program_surface_control::Sample<String, f32>>,
    },
    InspectSubdivisionSurfaceHandles {
        selection: String,
        #[serde(default)]
        pins: Option<String>,
        params: Box<mesh_document::program_surface_control::Handles<String, f32>>,
    },
    InspectSubdivisionContourFit {
        selection: String,
        #[serde(default)]
        pins: Option<String>,
        params: Box<mesh_document::program_surface_control::Contour<String, f32>>,
    },
    InspectSubdivisionPatchFit {
        selection: String,
        #[serde(default)]
        pins: Option<String>,
        params: Box<mesh_document::program_surface_control::Patch<String, f32>>,
    },
    InspectSubdivisionPatchFair {
        selection: String,
        #[serde(default)]
        pins: Option<String>,
        params: mesh_model::subdivision_patch_fair::Params,
    },
    InspectSubdivisionCreaseFair {
        selection: String,
        #[serde(default)]
        pins: Option<String>,
        params: mesh_model::subdivision_crease_fair::Params,
    },
    InspectArap {
        selection: String,
        #[serde(default)]
        pins: Option<String>,
        handles: Vec<mesh_document::program_anatomy::SelectionHandle>,
        params: mesh_model::arap_deform::Params,
    },
    TransportDetail {
        hierarchy: Box<topology::MultiresHierarchy>,
    },
    ReprojectDetail {
        hierarchy: Box<topology::MultiresHierarchy>,
        levels: u32,
        target_level: u32,
        source_faces: Vec<mesh_model::FaceId>,
        max_distance: f32,
    },
    InspectRemesh {
        selection: String,
        #[serde(default)]
        pins: Option<String>,
        reference: Box<topology::ReferenceSurface>,
        params: mesh_model::character_remesh::RemeshParams,
    },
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
    let selected = |name: &str| selected_vertices(document, name);
    let result = match request {
        SurfaceRequest::InspectDensityRemesh {
            selection,
            pins,
            reference,
            params,
        } => {
            let faces = selected_faces(
                document,
                &selection,
                "density remesh inspection requires face selection",
            )?;
            let pins = pins
                .as_deref()
                .map(selected)
                .transpose()?
                .unwrap_or_default();
            let params = params.resolve_with(|name| {
                selected(name).map_err(|e| mesh_document::DocumentError::Invalid(e.to_string()))
            })?;
            json!({"report":mesh_model::character_remesh::inspect_density_remesh(mesh,&faces,&pins,&reference,&params)?})
        }
        SurfaceRequest::InspectVolumeArap {
            selection,
            pins,
            handles,
            params,
        } => {
            let vertices = selected(&selection)?;
            let pins = pins
                .as_deref()
                .map(selected)
                .transpose()?
                .unwrap_or_default();
            let handles =
                selected_handles(document, handles, "volume ARAP requires 1..256 handles")?;
            let params = params.resolve_with(|name| {
                selected(name).map_err(|e| mesh_document::DocumentError::Invalid(e.to_string()))
            })?;
            json!({"report":mesh_model::arap_deform::inspect_volume_arap(mesh,&vertices,&pins,&handles,&params)?})
        }
        SurfaceRequest::InspectSurfaceTrace { selection, params } => {
            let faces = selected_faces(
                document,
                &selection,
                "surface trace inspection requires faces",
            )?;
            let params = params.resolve_with(|name| {
                let selected = document.resolve_selection(name)?;
                if selected.len() == 1
                    && let mesh_document::EntityRef::Face(face) = selected[0].entity
                {
                    return Ok(face);
                }
                Err(mesh_document::DocumentError::Invalid(
                    "surface corridor entry requires exactly one face".into(),
                ))
            })?;
            json!({"report":mesh_model::surface_trace::inspect(mesh,&faces,&params)?})
        }
        SurfaceRequest::SampleSubdivisionFrames { samples } => {
            if !(1..=256).contains(&samples.len()) {
                return Err("subdivision sample inspection requires 1..256 samples".into());
            }
            let samples = samples
                .iter()
                .map(|sample| {
                    sample.resolve_with(|name| {
                        let selected = document.resolve_selection(name)?;
                        if selected.len() == 1
                            && let mesh_document::EntityRef::Face(face) = selected[0].entity
                        {
                            return Ok(face);
                        }
                        Err(mesh_document::DocumentError::Invalid(
                            "subdivision sample requires exactly one face".into(),
                        ))
                    })
                })
                .collect::<mesh_document::Result<Vec<_>>>()?;
            json!({"frames":mesh_model::subdivision_surface::evaluate_sample_frames(mesh,&samples)?,"subdivision_levels":1})
        }
        SurfaceRequest::SampleSubdivisionSurface { samples } => {
            if !(1..=256).contains(&samples.len()) {
                return Err("subdivision sample inspection requires 1..256 samples".into());
            }
            let samples = samples
                .iter()
                .map(|sample| {
                    sample.resolve_with(|name| {
                        let selected = document.resolve_selection(name)?;
                        if selected.len() == 1
                            && let mesh_document::EntityRef::Face(face) = selected[0].entity
                        {
                            return Ok(face);
                        }
                        Err(mesh_document::DocumentError::Invalid(
                            "subdivision sample requires exactly one face".into(),
                        ))
                    })
                })
                .collect::<mesh_document::Result<Vec<_>>>()?;
            json!({"points":mesh_model::subdivision_surface::evaluate_samples(mesh,&samples)?,"subdivision_levels":1})
        }
        SurfaceRequest::InspectSubdivisionJointFit {
            selection,
            pins,
            params,
        } => {
            let faces = selected_faces(
                document,
                &selection,
                "subdivision inspection requires faces",
            )?;
            let pins = pins
                .as_deref()
                .map(selected)
                .transpose()?
                .unwrap_or_default();
            let operation = params.resolve_operation(document.content(), faces, pins)?;
            let mesh_model::Operation::SubdivisionJointFit {
                faces,
                pins,
                params,
            } = operation
            else {
                unreachable!()
            };
            let (_, report) = mesh_model::subdivision_constraint::build_joint_fit_with_report(
                mesh, &faces, &pins, &params,
            )?;
            json!({"report":report})
        }
        SurfaceRequest::InspectSubdivisionConstrainedFair {
            selection,
            pins,
            params,
        } => {
            let faces = selected_faces(
                document,
                &selection,
                "subdivision inspection requires faces",
            )?;
            let pins = pins
                .as_deref()
                .map(selected)
                .transpose()?
                .unwrap_or_default();
            let operation = params.resolve_operation(document.content(), faces, pins)?;
            let mesh_model::Operation::SubdivisionConstrainedFair {
                faces,
                pins,
                params,
            } = operation
            else {
                unreachable!()
            };
            let (_, report) =
                mesh_model::subdivision_constraint::build_constrained_fair_with_report(
                    mesh, &faces, &pins, &params,
                )?;
            json!({"report":report})
        }
        SurfaceRequest::InspectSubdivisionCurveBrush {
            selection,
            pins,
            params,
        } => {
            let faces = selected_faces(
                document,
                &selection,
                "subdivision inspection requires faces",
            )?;
            let pins = pins
                .as_deref()
                .map(selected)
                .transpose()?
                .unwrap_or_default();
            let operation = params.resolve_operation(document.content(), faces, pins)?;
            let mesh_model::Operation::SubdivisionCurveBrush {
                faces,
                pins,
                params,
            } = operation
            else {
                unreachable!()
            };
            let (_, report) = mesh_model::subdivision_curve_brush::build_with_report(
                mesh, &faces, &pins, &params,
            )?;
            json!({"report":report})
        }
        SurfaceRequest::InspectSubdivisionContourSpacing {
            selection,
            pins,
            params,
        } => {
            let faces = selected_faces(
                document,
                &selection,
                "subdivision inspection requires faces",
            )?;
            let pins = pins
                .as_deref()
                .map(selected)
                .transpose()?
                .unwrap_or_default();
            let operation = params.resolve_operation(document.content(), faces, pins)?;
            let mesh_model::Operation::SubdivisionContourSpacing {
                faces,
                pins,
                params,
            } = operation
            else {
                unreachable!()
            };
            let (_, report) = mesh_model::subdivision_contour_spacing::build_with_report(
                mesh, &faces, &pins, &params,
            )?;
            json!({"report":report})
        }
        SurfaceRequest::InspectSubdivisionDirectionalHandles {
            selection,
            pins,
            params,
        } => {
            let faces = selected_faces(
                document,
                &selection,
                "subdivision inspection requires faces",
            )?;
            let pins = pins
                .as_deref()
                .map(selected)
                .transpose()?
                .unwrap_or_default();
            let operation = params.resolve_operation(document.content(), faces, pins)?;
            let mesh_model::Operation::SubdivisionDirectionalHandles {
                faces,
                pins,
                params,
            } = operation
            else {
                unreachable!()
            };
            let (_, report) = mesh_model::subdivision_directional::build_with_report(
                mesh, &faces, &pins, &params,
            )?;
            json!({"report":report})
        }
        SurfaceRequest::InspectSubdivisionFrameFit {
            selection,
            pins,
            params,
        } => {
            let faces = selected_faces(
                document,
                &selection,
                "subdivision inspection requires faces",
            )?;
            let pins = pins
                .as_deref()
                .map(selected)
                .transpose()?
                .unwrap_or_default();
            let operation = params.resolve_operation(document.content(), faces, pins)?;
            let mesh_model::Operation::SubdivisionFrameFit {
                faces,
                pins,
                params,
            } = operation
            else {
                unreachable!()
            };
            let (_, report) = mesh_model::subdivision_form::build_frame_fit_with_report(
                mesh, &faces, &pins, &params,
            )?;
            json!({"report":report})
        }
        SurfaceRequest::InspectSubdivisionViewContourFit {
            selection,
            pins,
            params,
        } => {
            let faces = selected_faces(
                document,
                &selection,
                "subdivision inspection requires faces",
            )?;
            let pins = pins
                .as_deref()
                .map(selected)
                .transpose()?
                .unwrap_or_default();
            let operation = params.resolve_operation(document.content(), faces, pins)?;
            let mesh_model::Operation::SubdivisionViewContourFit {
                faces,
                pins,
                params,
            } = operation
            else {
                unreachable!()
            };
            let (_, report) = mesh_model::subdivision_form::build_view_contour_fit_with_report(
                mesh, &faces, &pins, &params,
            )?;
            json!({"report":report})
        }
        SurfaceRequest::InspectSubdivisionSurfaceHandles {
            selection,
            pins,
            params,
        } => {
            let faces = selected_faces(
                document,
                &selection,
                "subdivision inspection requires faces",
            )?;
            let pins = pins
                .as_deref()
                .map(selected)
                .transpose()?
                .unwrap_or_default();
            let operation = params.resolve_operation(document.content(), faces, pins)?;
            let mesh_model::Operation::SubdivisionSurfaceHandles {
                faces,
                pins,
                handles,
                params,
            } = operation
            else {
                unreachable!()
            };
            let (_, report) = mesh_model::subdivision_surface::build_handles_with_report(
                mesh, &faces, &pins, &handles, &params,
            )?;
            json!({"report":report})
        }
        SurfaceRequest::InspectSubdivisionContourFit {
            selection,
            pins,
            params,
        } => {
            let faces = selected_faces(
                document,
                &selection,
                "subdivision inspection requires faces",
            )?;
            let pins = pins
                .as_deref()
                .map(selected)
                .transpose()?
                .unwrap_or_default();
            let operation = params.resolve_operation(document.content(), faces, pins)?;
            let mesh_model::Operation::SubdivisionContourFit {
                faces,
                pins,
                params,
            } = operation
            else {
                unreachable!()
            };
            let (_, report) = mesh_model::subdivision_fit::build_contour_with_report(
                mesh, &faces, &pins, &params,
            )?;
            json!({"report":report})
        }
        SurfaceRequest::InspectSubdivisionPatchFit {
            selection,
            pins,
            params,
        } => {
            let faces = selected_faces(
                document,
                &selection,
                "subdivision inspection requires faces",
            )?;
            let pins = pins
                .as_deref()
                .map(selected)
                .transpose()?
                .unwrap_or_default();
            let operation = params.resolve_operation(document.content(), faces, pins)?;
            let mesh_model::Operation::SubdivisionPatchFit {
                faces,
                pins,
                params,
            } = operation
            else {
                unreachable!()
            };
            let (_, report) =
                mesh_model::subdivision_fit::build_patch_with_report(mesh, &faces, &pins, &params)?;
            json!({"report":report})
        }
        SurfaceRequest::InspectSubdivisionPatchFair {
            selection,
            pins,
            params,
        } => {
            let faces = selected_faces(
                document,
                &selection,
                "subdivision fairing requires face selection",
            )?;
            let pins = pins
                .as_deref()
                .map(selected)
                .transpose()?
                .unwrap_or_default();
            let (_, report) = mesh_model::subdivision_patch_fair::build_with_report(
                mesh, &faces, &pins, &params,
            )?;
            json!({"report":report})
        }
        SurfaceRequest::InspectSubdivisionCreaseFair {
            selection,
            pins,
            params,
        } => {
            let faces = selected_faces(
                document,
                &selection,
                "subdivision fairing requires face selection",
            )?;
            let pins = pins
                .as_deref()
                .map(selected)
                .transpose()?
                .unwrap_or_default();
            let (_, report) = mesh_model::subdivision_crease_fair::build_with_report(
                mesh, &faces, &pins, &params,
            )?;
            json!({"report":report})
        }
        SurfaceRequest::InspectArap {
            selection,
            pins,
            handles,
            params,
        } => {
            let vertices = selected(&selection)?;
            let pins = pins
                .as_deref()
                .map(selected)
                .transpose()?
                .unwrap_or_default();
            let handles = selected_handles(document, handles, "ARAP requires 1..256 handles")?;
            let (_, report) = mesh_model::arap_deform::build_with_report(
                mesh, &vertices, &pins, &handles, &params,
            )?;
            json!({"report":report})
        }
        SurfaceRequest::TransportDetail { hierarchy } => {
            json!({"hierarchy":detail::transport_detail(&hierarchy,mesh.clone())?})
        }
        SurfaceRequest::ReprojectDetail {
            hierarchy,
            levels,
            target_level,
            source_faces,
            max_distance,
        } => {
            json!({"reprojection":detail::reproject_detail(&hierarchy,mesh.clone(),levels,target_level,&source_faces,max_distance)?})
        }
        SurfaceRequest::InspectRemesh {
            selection,
            pins,
            reference,
            params,
        } => {
            let faces = selected_faces(
                document,
                &selection,
                "remesh inspection requires face selection",
            )?;
            let pins = pins
                .as_deref()
                .map(selected)
                .transpose()?
                .unwrap_or_default();
            json!({"report":mesh_model::character_remesh::inspect_remesh(mesh,&faces,&pins,&reference,&params)?})
        }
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
// Keep derived inspections on the same revision-scoped selection path. These
// helpers only bind input entities; the model layer audits geometry and topology.
fn selected_vertices(document: &mesh_document::Document, name: &str) -> Result<Vec<VertexId>> {
    document
        .resolve_selection(name)?
        .into_iter()
        .map(|reference| match reference.entity {
            mesh_document::EntityRef::Vertex(vertex) => Ok(vertex),
            _ => Err("character inspection requires vertex selections".into()),
        })
        .collect()
}

fn selected_faces(
    document: &mesh_document::Document,
    name: &str,
    wrong_kind: &str,
) -> Result<Vec<FaceId>> {
    document
        .resolve_selection(name)?
        .into_iter()
        .map(|reference| match reference.entity {
            mesh_document::EntityRef::Face(face) => Ok(face),
            _ => Err(wrong_kind.into()),
        })
        .collect()
}

fn selected_handles(
    document: &mesh_document::Document,
    handles: Vec<mesh_document::program_anatomy::SelectionHandle>,
    invalid_count: &str,
) -> Result<Vec<mesh_model::arap_deform::Handle>> {
    if handles.is_empty() || handles.len() > 256 {
        return Err(invalid_count.into());
    }
    handles
        .into_iter()
        .map(|handle| {
            Ok(mesh_model::arap_deform::Handle {
                vertices: selected_vertices(document, &handle.selection)?,
                center: handle.center,
                matrix: handle.matrix,
                offset: handle.offset,
            })
        })
        .collect()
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
