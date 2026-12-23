//! Hands over to the server program `app` in the same folder, with the same arguments.
//!
//! The `laravel` command (`laravel migrate`, `laravel route:list`) builds the project and starts the one program that
//! belongs to the root `Cargo.toml`. The server is in the package `actaz-server`, so that `cargo test` does not build
//! it. This program is small and links nothing of the application.

use std::io;
use std::os::unix::process::CommandExt;
use std::process::Command;

fn main() -> io::Result<()> {
    let server = std::env::current_exe()?.with_file_name("app");
    // Replaces this process, so signals and the exit code are those of the server. It returns only an error.
    let error = Command::new(&server).args(std::env::args_os().skip(1)).exec();
    Err(io::Error::new(
        error.kind(),
        format!("could not start {}: {error}", server.display()),
    ))
}
