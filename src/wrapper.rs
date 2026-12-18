//! The compiler-wrapper side of `cargo asan`.
//!
//! Cargo runs us as `RUSTC_WRAPPER` (`cargo-asan <rustc> <args>...`) and as
//! `RUSTDOC` (`cargo-asan <args>...`). We add the sanitizer flags to every
//! invocation that compiles for an explicit `--target`, i.e. the crates of
//! the program and std, but not build scripts and proc-macros, which cargo
//! compiles for the host without `--target`. The user's `RUSTFLAGS` and
//! `.cargo/config.toml` rustflags reach the compiler untouched, since cargo
//! still passes them itself.

use std::env;
use std::ffi::OsString;
use std::process::Command;

/// The flags to add, separated by spaces.
pub const FLAGS: &str = "CARGO_ASAN_FLAGS";
/// The real rustdoc, when we are `RUSTDOC`.
pub const RUSTDOC: &str = "CARGO_ASAN_RUSTDOC";
/// The user's own `RUSTC_WRAPPER`, which we run instead of rustc.
pub const INNER_WRAPPER: &str = "CARGO_ASAN_INNER_WRAPPER";

/// If we were started by cargo as a compiler wrapper, return the program to
/// run and its arguments, sanitizer flags included.
///
/// `args` are our arguments without the program name.
pub fn command(args: &[OsString]) -> Option<(OsString, Vec<OsString>)> {
    plan(
        args,
        &env::var(FLAGS).ok()?,
        env::var_os(RUSTDOC),
        env::var_os(INNER_WRAPPER),
    )
}

/// [`command`] with the environment passed in.
fn plan(
    args: &[OsString],
    flags: &str,
    rustdoc: Option<OsString>,
    inner_wrapper: Option<OsString>,
) -> Option<(OsString, Vec<OsString>)> {
    // `cargo asan` run from a test or program of a `cargo asan` session.
    if args.first().is_some_and(|arg| arg == "asan") {
        return None;
    }

    // As RUSTC_WRAPPER the first argument is a program (rustc, or the user's
    // RUSTC_WORKSPACE_WRAPPER); as RUSTDOC cargo always starts with options.
    let is_rustdoc = args
        .first()
        .map_or(true, |arg| arg.to_string_lossy().starts_with('-'));
    let (program, mut rest) = if is_rustdoc {
        (rustdoc?, args.to_vec())
    } else {
        match inner_wrapper {
            Some(wrapper) => (wrapper, args.to_vec()),
            None => (args[0].clone(), args[1..].to_vec()),
        }
    };

    let for_target = rest
        .iter()
        .any(|arg| arg == "--target" || arg.to_string_lossy().starts_with("--target="));
    if for_target {
        for flag in flags.split(' ').filter(|f| !f.is_empty()) {
            if !rest.iter().any(|arg| arg == flag) {
                rest.push(flag.into());
            }
        }
    }
    Some((program, rest))
}

/// Run `program` with `args` in place of this process and return its exit
/// code if that is not possible.
pub fn exec(program: OsString, args: Vec<OsString>) -> i32 {
    let mut command = Command::new(&program);
    command.args(args);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        let error = command.exec();
        eprintln!("cargo-asan: could not run {}: {error}", program.to_string_lossy());
        1
    }
    #[cfg(not(unix))]
    match command.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(error) => {
            eprintln!("cargo-asan: could not run {}: {error}", program.to_string_lossy());
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASAN: &str = "-Zsanitizer=address -Cfoo";

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    fn plan_strs(args: &[&str], inner: Option<&str>) -> Option<(OsString, Vec<OsString>)> {
        plan(&os(args), ASAN, Some("real-rustdoc".into()), inner.map(OsString::from))
    }

    #[test]
    fn target_crates_get_the_flags() {
        let (program, args) = plan_strs(&["/rustc", "--crate-name", "x", "--target", "t"], None).unwrap();
        assert_eq!(program, "/rustc");
        assert_eq!(args, os(&["--crate-name", "x", "--target", "t", "-Zsanitizer=address", "-Cfoo"]));
        let (_, args) = plan_strs(&["/rustc", "--target=t", "-Cfoo"], None).unwrap();
        assert_eq!(args, os(&["--target=t", "-Cfoo", "-Zsanitizer=address"]));
    }

    #[test]
    fn host_crates_and_queries_stay_plain() {
        let (program, args) = plan_strs(&["/rustc", "--crate-name", "build_script_build"], None).unwrap();
        assert_eq!(program, "/rustc");
        assert_eq!(args, os(&["--crate-name", "build_script_build"]));
        assert_eq!(plan_strs(&["/rustc", "-vV"], None).unwrap().1, os(&["-vV"]));
    }

    #[test]
    fn user_wrapper_runs_rustc() {
        let (program, args) = plan_strs(&["/rustc", "--target", "t"], Some("sccache")).unwrap();
        assert_eq!(program, "sccache");
        assert_eq!(args, os(&["/rustc", "--target", "t", "-Zsanitizer=address", "-Cfoo"]));
    }

    #[test]
    fn rustdoc() {
        let (program, args) = plan_strs(&["--crate-name", "x", "--test", "--target", "t"], None).unwrap();
        assert_eq!(program, "real-rustdoc");
        assert_eq!(args, os(&["--crate-name", "x", "--test", "--target", "t", "-Zsanitizer=address", "-Cfoo"]));
    }

    #[test]
    fn nested_cargo_asan_is_not_a_wrapper_call() {
        assert_eq!(plan_strs(&["asan", "build"], None), None);
    }
}
