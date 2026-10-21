fn main() {
    let output =
        std::process::Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .arg("-vV")
            .output()
            .expect("query build rustc");
    let version = String::from_utf8(output.stdout).expect("rustc version UTF8");
    println!(
        "cargo:rustc-env=MESH_BUILD_RUSTC={}",
        version.replace('\n', "; ")
    );
    println!(
        "cargo:rustc-env=MESH_BUILD_PROFILE={}",
        std::env::var("PROFILE").unwrap()
    );
}
