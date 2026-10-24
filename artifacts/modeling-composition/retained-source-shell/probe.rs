use mesh_model::*;
#[test] fn retained_diagnostic(){
 let source:PolyMesh=serde_json::from_str(include_str!("/Users/alexmeckes/Documents/ChatGPT/geometry/artifacts/local/directional-shell-49c_n_0a/retained-diagnostic.json")).unwrap();
 let before=source.clone();
 let legacy=plan(&source,&Operation::QuadShell{faces:source.faces.keys().copied().collect(),params:mesh_model::quad_shell::QuadShellParams{thickness:0.0625,placement:mesh_model::variable_shell::ShellPlacement::Centered,weights:vec![]}});
 println!("legacy: {:?}",legacy.err());
 let p=plan(&source,&Operation::DirectionalQuadShell{faces:source.faces.keys().copied().collect(),params:mesh_model::directional_quad_shell::DirectionalQuadShellParams{thickness:0.0625,placement:mesh_model::variable_shell::ShellPlacement::Centered,direction:[0.,0.,1.]}}).unwrap();
 let out=evaluate_reference(&p).unwrap();validate(&out).unwrap();assert_eq!(source,before);
 println!("diagnostic {} source faces -> {} shell faces; {} front {} back {} rim",source.faces.len(),out.faces.len(),p.output_roles["front"].len(),p.output_roles["back"].len(),p.output_roles["rim"].len());
}
