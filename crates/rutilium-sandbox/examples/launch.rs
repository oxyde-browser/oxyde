//! Temporary experiment: starts a program in the sandbox, prints its exit code.
#![allow(missing_docs, clippy::print_stdout)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let exe = std::path::Path::new(&args[0]);
    let rest: Vec<&str> = args[1..].iter().map(String::as_str).collect();
    for policy in [
        rutilium_sandbox::Policy::Locked,
        rutilium_sandbox::Policy::Networked,
    ] {
        match rutilium_sandbox::spawn(exe, &rest, policy) {
            Err(e) => println!("  {policy:?} spawn error {e}"),
            Ok(mut s) => {
                drop(s.stdin);
                let mut out = String::new();
                let _ = std::io::Read::read_to_string(&mut s.stdout, &mut out);
                s.process.wait();
                println!(
                    "  {policy:?} exit {:08x?} out {} bytes",
                    s.process.exit_code(),
                    out.len()
                );
            }
        }
    }
}
