//! Parsing of the few options `cargo asan` understands itself.
//!
//! Everything from the first argument that is not one of ours onwards is
//! passed to cargo untouched, so `cargo asan` never has to know cargo's own
//! flags.

use std::ffi::OsString;

/// The help text printed for `cargo asan --help`.
pub const HELP: &str = "\
Run any cargo command with AddressSanitizer enabled

Usage: cargo asan [OPTIONS] [+TOOLCHAIN] <CARGO-COMMAND> [ARGS]...

Examples:
  cargo asan run --release -- --some-arg
  cargo asan test -p my-crate my_test -- --nocapture
  cargo asan +nightly-2026-11-19 build --example foo
  cargo asan nextest run

Options (must come before the cargo command):
  +TOOLCHAIN      Use this rustup toolchain (must be a nightly)
      --dry-run   Print the environment and command instead of running it
      --completions bash
                  Print the shell completion script; install it with
                  echo 'eval \"$(cargo asan --completions bash)\"' >> ~/.bashrc
  -h, --help      Print this help
  -V, --version   Print version

Everything else is forwarded to cargo unchanged. `--` ends the options of
cargo asan explicitly, e.g. `cargo asan -- --list`.

What it does:
  - selects a nightly toolchain (the current one if it is nightly, otherwise
    $CARGO_ASAN_TOOLCHAIN or `nightly`)
  - adds -Zsanitizer=address to rustc and rustdoc through a compiler wrapper;
    your RUSTFLAGS, .cargo/config.toml rustflags and rustc-wrapper still apply
  - builds for the host triple explicitly, so build scripts and proc-macros
    stay uninstrumented
  - puts the artifacts in <target-dir>/asan/, apart from normal builds

std is not rebuilt with ASan, so accesses inside non-generic std code are not
checked. Add -Zbuild-std to the cargo command to instrument it as well (needs
the rust-src component).

ASAN_OPTIONS and friends are passed to the program as usual.
";

/// What the user asked for.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// Print the help text.
    Help,
    /// Print the version.
    Version,
    /// Print the bash completion script.
    Completions,
    /// Run cargo with the given options.
    Run(Options),
}

/// The options of a cargo run under ASan.
#[derive(Debug, PartialEq, Eq)]
pub struct Options {
    /// The rustup toolchain given as `+toolchain`, if any.
    pub toolchain: Option<String>,
    /// Only print what would be run.
    pub dry_run: bool,
    /// The arguments forwarded to cargo verbatim.
    pub cargo_args: Vec<OsString>,
}

/// Parse the arguments following `cargo asan`.
///
/// # Errors
/// Returns a message if an option of ours is malformed.
pub fn parse<I: IntoIterator<Item = OsString>>(args: I) -> Result<Action, String> {
    let mut args = args.into_iter().peekable();
    let mut options = Options {
        toolchain: None,
        dry_run: false,
        cargo_args: Vec::new(),
    };

    while let Some(arg) = args.peek() {
        let Some(arg) = arg.to_str() else { break };
        match arg {
            "-h" | "--help" => return Ok(Action::Help),
            "-V" | "--version" => return Ok(Action::Version),
            "--dry-run" => options.dry_run = true,
            "--completions" => {
                args.next();
                return match args.next().as_ref().and_then(|s| s.to_str()) {
                    Some("bash") => Ok(Action::Completions),
                    Some(shell) => Err(format!("no completions for `{shell}`; only bash is supported")),
                    None => Err("`--completions` needs a shell, e.g. `--completions bash`".into()),
                };
            }
            "--" => {
                args.next();
                break;
            }
            _ => match arg.strip_prefix('+') {
                Some("") => return Err("`+` must be followed by a toolchain name".into()),
                Some(toolchain) => options.toolchain = Some(toolchain.to_owned()),
                None => break,
            },
        }
        args.next();
    }

    options.cargo_args = args.collect();
    if options.cargo_args.is_empty() {
        return Ok(Action::Help);
    }
    Ok(Action::Run(options))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(args: &[&str]) -> Result<Action, String> {
        parse(args.iter().map(OsString::from))
    }

    fn run(args: &[&str]) -> Options {
        match parse_strs(args) {
            Ok(Action::Run(options)) => options,
            other => panic!("expected Run, got {other:?}"),
        }
    }

    #[test]
    fn forwards_everything_after_the_command() {
        let options = run(&["test", "--release", "--", "--help", "+x", "--dry-run"]);
        assert_eq!(
            options.cargo_args,
            ["test", "--release", "--", "--help", "+x", "--dry-run"]
        );
        assert!(!options.dry_run);
        assert_eq!(options.toolchain, None);
    }

    #[test]
    fn own_options_before_the_command() {
        let options = run(&["+nightly-2026-01-01", "--dry-run", "run", "-q"]);
        assert!(options.dry_run);
        assert_eq!(options.toolchain.as_deref(), Some("nightly-2026-01-01"));
        assert_eq!(options.cargo_args, ["run", "-q"]);
    }

    #[test]
    fn cargo_global_flags_are_forwarded() {
        assert_eq!(run(&["-q", "build"]).cargo_args, ["-q", "build"]);
        assert_eq!(run(&["--", "--help"]).cargo_args, ["--help"]);
    }

    #[test]
    fn help_and_version() {
        assert_eq!(parse_strs(&[]), Ok(Action::Help));
        assert_eq!(parse_strs(&["--help"]), Ok(Action::Help));
        assert_eq!(parse_strs(&["--dry-run"]), Ok(Action::Help));
        assert_eq!(parse_strs(&["-V"]), Ok(Action::Version));
        assert!(parse_strs(&["+", "run"]).is_err());
        assert_eq!(parse_strs(&["--completions", "bash"]), Ok(Action::Completions));
        assert!(parse_strs(&["--completions", "zsh"]).is_err());
        assert!(parse_strs(&["--completions"]).is_err());
    }
}
