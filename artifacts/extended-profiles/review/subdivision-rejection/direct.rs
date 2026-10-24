use mesh_model::*;
fn main() {
 let path=std::env::args().nth(1).expect("mesh JSON path");
 let mesh:PolyMesh=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
 let faces=mesh.faces.keys().copied().collect();
 match plan(&mesh,&Operation::Subdivide{faces}) {
  Ok(p)=> {let out=evaluate_reference(&p).unwrap();validate(&out).unwrap();println!("PASS CPU reference: {} source faces -> {} subdivided faces, {} vertices",mesh.faces.len(),out.faces.len(),out.vertices.len());}
  Err(e)=> {eprintln!("REJECT CPU planning: {e}");std::process::exit(2);}
 }
}
