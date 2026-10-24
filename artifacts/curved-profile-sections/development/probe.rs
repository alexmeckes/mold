#[test]
#[ignore]
fn probe_curved_shell_parameters() {
    let (mut mesh,faces,edges)=fixture();
    for q in mesh.vertices.values_mut() {if q[1]==-1. {q[1]=-0.75;} q[1]+=2.125;}
    for (collar,row,pole) in [0.0625,0.09375,0.125].into_iter().flat_map(|c|[0.25,0.5].into_iter().flat_map(move |r|[0.375,0.5].into_iter().map(move |p|(c,r,p)))) {
        let depth=0.15625; let rows=vec![row]; let slope=0.;
        let mut refined=params(); refined.cap_pole=None;refined.floor_collar=collar;refined.shoulder_collar=0.0625;
        let controls=quad_profile_network::CurvedParams{refined,wall_profile:vec![quad_profile_network::WallKnot{offset:0.03125,depth}],end_blend:quad_profile_network::EndBlend{row_spacing:rows.clone(),tip_slope:slope,body_slope:slope,pole}};
        let recipe=match quad_profile_network::build_curved(&mesh,&faces,&edges,&controls) {Ok(p)=>p,Err(e)=>{eprintln!("wall depth {depth} cage failure: {e:?}");continue;}};
        let out=evaluate_reference(&recipe).unwrap();
        let op=Operation::VariableShell{faces:out.faces.keys().copied().collect(),params:variable_shell::VariableShellParams{thickness:0.0625,placement:variable_shell::ShellPlacement::Centered,weights:vec![]}};
        eprintln!("wall depth {depth} rows {rows:?} collar {collar} pole {pole} slope {slope}: {:?}",plan(&out,&op).map(|_|()));
    }
}
