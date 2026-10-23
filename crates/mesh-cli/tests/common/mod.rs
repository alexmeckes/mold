//! Batch JSONL sessions must drain output while feeding input: discovery replies
//! can fill stdout before a later program request fits in the stdin pipe.
use serde_json::Value;
use std::{
    io::Write,
    process::{Command, Output, Stdio},
};

pub fn run_jsonl(reference: bool, requests: &[Value]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_mesh-cli"));
    command.arg("run");
    if reference {
        command.arg("--reference");
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    std::thread::scope(|scope| {
        let writer = scope.spawn(move || -> std::io::Result<()> {
            for request in requests {
                writeln!(input, "{request}")?;
            }
            // Closing stdin delivers EOF while the parent drains both outputs.
            Ok(())
        });
        let output = child.wait_with_output().unwrap();
        writer
            .join()
            .expect("CLI request writer panicked")
            .unwrap_or_else(|error| {
                panic!(
                    "CLI request writer failed: {error}; status: {}; stderr: {}",
                    output.status,
                    String::from_utf8_lossy(&output.stderr)
                )
            });
        output
    })
}
