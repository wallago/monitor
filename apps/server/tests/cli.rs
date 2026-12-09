//! Runs the built binary the way a user would.

use std::process::{Command, Output};

/// The crate's binary, built by `cargo test`.
const BIN: &str = env!("CARGO_BIN_EXE_server");

/// What `--version` prints first.
const VERSION: &str = concat!(env!("CARGO_PKG_NAME"), " ", env!("CARGO_PKG_VERSION"));

/// Runs the crate's binary with `args` and returns what it printed.
fn run(args: &[&str]) -> std::io::Result<Output> {
    Command::new(BIN).args(args).output()
}

#[test]
fn version_names_the_binary() -> std::io::Result<()> {
    let out = run(&["--version"])?;
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.starts_with(VERSION), "{stdout}");
    Ok(())
}

#[test]
fn help_lists_the_flags() -> std::io::Result<()> {
    let out = run(&["--help"])?;
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    for flag in ["--config", "--verbose", "--version"] {
        assert!(stdout.contains(flag), "{flag} missing from:\n{stdout}");
    }
    Ok(())
}

#[test]
fn bad_config_path_exits_with_error() -> std::io::Result<()> {
    let out = run(&["--config", "/nonexistent/config.toml"])?;
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("/nonexistent/config.toml"), "{stderr}");
    Ok(())
}

#[test]
fn unbindable_address_exits_with_error() -> std::io::Result<()> {
    // An empty host, as a config that sets only the port used to bind: the
    // process must fail, so systemd sees it and restarts.
    let config = std::env::temp_dir().join(format!("monitor-bind-{}.toml", std::process::id()));
    std::fs::write(&config, "[server]\naddress = \"\"\nport = 5506\n")?;
    let out = run(&["--config", &config.to_string_lossy()]);
    std::fs::remove_file(&config)?;
    let out = out?;
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("Can't listen on `:5506`"), "{stderr}");
    Ok(())
}
