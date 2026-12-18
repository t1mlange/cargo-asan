//! `cargo asan`: run any cargo command with AddressSanitizer enabled.
//!
//! The sanitizer flags are added by this same binary acting as cargo's
//! `RUSTC_WRAPPER` and `RUSTDOC` (see [`wrapper`]), so the user's command
//! line, `RUSTFLAGS` and `.cargo/config.toml` all reach cargo unchanged, and
//! every subcommand (including third-party ones like `cargo nextest`) works.

#![forbid(unsafe_code)]

mod cargo;
mod cli;
mod toolchain;
mod wrapper;

use std::env;
use std::ffi::OsString;
use std::process::{self, Command, ExitStatus};

use cli::{Action, Options};
use toolchain::Toolchain;

/// The flag enabling the sanitizer.
const SANITIZER: &str = "-Zsanitizer=address";
/// `-Zsanitizer` is a target modifier, and rustc refuses to link crates built
/// with it against the prebuilt std. Without effect when the user rebuilds
/// std with `-Zbuild-std`.
const ALLOW_MISMATCH: &str = "-Cunsafe-allow-abi-mismatch=sanitizer";

fn main() {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    if let Some((program, args)) = wrapper::command(&args) {
        process::exit(wrapper::exec(program, args));
    }

    let mut args = args.into_iter().peekable();
    // As a cargo subcommand we are run as `cargo-asan asan ...`.
    if args.peek().is_some_and(|arg| arg == "asan") {
        args.next();
    }

    let code = match cli::parse(args) {
        Ok(Action::Help) => {
            print!("{}", cli::HELP);
            0
        }
        Ok(Action::Completions) => {
            print!("{}", include_str!("completion.bash"));
            0
        }
        Ok(Action::Version) => {
            println!("cargo-asan {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Ok(Action::Run(options)) => match run(options) {
            Ok(code) => code,
            Err(message) => {
                eprintln!("{}: {message}", style::error());
                1
            }
        },
        Err(message) => {
            eprintln!("{}: {message}\n\nRun `cargo asan --help` for usage.", style::error());
            1
        }
    };
    process::exit(code);
}

/// Run cargo under ASan and return the exit code to report.
fn run(options: Options) -> Result<i32, String> {
    let toolchain = toolchain::resolve(options.toolchain)?;
    let env = environment(&toolchain, &options.cargo_args)?;
    let mut command = Command::new(&toolchain.cargo);
    command.args(&options.cargo_args).envs(env.iter().map(|(k, v)| (k, v)));

    if options.dry_run {
        print_command(&toolchain.cargo, &options.cargo_args, &env);
        return Ok(0);
    }

    let status = command
        .status()
        .map_err(|e| format!("could not run {}: {e}", toolchain.cargo.to_string_lossy()))?;
    Ok(exit_code(status))
}

/// The environment variables to set for cargo.
fn environment(
    toolchain: &Toolchain,
    cargo_args: &[OsString],
) -> Result<Vec<(&'static str, OsString)>, String> {
    let this = env::current_exe().map_err(|e| format!("cannot locate cargo-asan itself: {e}"))?;
    let flags = format!("{SANITIZER} {ALLOW_MISMATCH}");
    let rustdoc = env::var_os("RUSTDOC").unwrap_or_else(|| {
        toolchain
            .sysroot
            .join("bin")
            .join(format!("rustdoc{}", env::consts::EXE_SUFFIX))
            .into_os_string()
    });

    let mut vars = vec![
        (wrapper::FLAGS, flags.into()),
        (wrapper::RUSTDOC, rustdoc),
        ("RUSTC_WRAPPER", this.clone().into_os_string()),
        ("RUSTDOC", this.into_os_string()),
    ];
    // Keep the user's wrapper (e.g. sccache) by running it from ours. An
    // empty RUSTC_WRAPPER disables the configured one, as in cargo.
    let user_wrapper = match env::var_os("RUSTC_WRAPPER") {
        Some(wrapper) => Some(wrapper).filter(|w| !w.is_empty()),
        None => cargo::config_rustc_wrapper(toolchain),
    };
    if let Some(user_wrapper) = user_wrapper {
        vars.push((wrapper::INNER_WRAPPER, user_wrapper));
    }
    // An explicit target is what tells the wrapper which crates to
    // instrument: cargo passes `--target` to rustc for the program's crates
    // but not for build scripts and proc-macros. `--target` on the command
    // line still overrides this.
    if env::var_os("CARGO_BUILD_TARGET").is_none() {
        vars.push(("CARGO_BUILD_TARGET", toolchain.host.clone().into()));
    }
    // Cargo does not see the flags our wrapper adds, so keep ASan artifacts
    // apart from normal ones, or each could be mistaken for the other.
    if let Some(dir) = cargo::target_dir(toolchain, cargo_args) {
        vars.push(("CARGO_TARGET_DIR", dir.join("asan").into_os_string()));
    }
    if let Some(name) = &toolchain.rustup_toolchain {
        vars.push(("RUSTUP_TOOLCHAIN", name.into()));
    }
    Ok(vars)
}

/// Print the command as a shell line for `--dry-run`.
fn print_command(cargo: &OsString, args: &[OsString], env: &[(&str, OsString)]) {
    let quote = |s: &str| {
        let plain = !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_=+./:,@%".contains(c));
        if plain {
            s.to_owned()
        } else if s.chars().all(|c| !c.is_control() && c != '\'') {
            format!("'{s}'")
        } else {
            let escaped: String = s.chars().flat_map(char::escape_default).collect();
            format!("$'{escaped}'")
        }
    };
    let mut line = String::from("env");
    for (key, value) in env {
        line += &format!(" {key}={}", quote(&value.to_string_lossy()));
    }
    line += &format!(" {}", quote(&cargo.to_string_lossy()));
    for arg in args {
        line += &format!(" {}", quote(&arg.to_string_lossy()));
    }
    println!("{line}");
}

/// The exit code to report for cargo's exit status, using the shell's
/// `128 + signal` convention when cargo was killed by a signal.
fn exit_code(status: ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt as _;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    status.code().unwrap_or(1)
}

/// Cargo-like coloured message prefixes.
mod style {
    use std::io::IsTerminal as _;

    /// Wrap `label` in bold `color` if stderr is a terminal and `NO_COLOR`
    /// is unset.
    fn paint(label: &str, color: u8) -> String {
        if std::io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none() {
            format!("\x1b[1;{color}m{label}\x1b[0m")
        } else {
            label.to_owned()
        }
    }

    /// The `error` prefix.
    pub fn error() -> String {
        paint("error", 31)
    }

    /// The `note` prefix.
    pub fn note() -> String {
        paint("note", 36)
    }
}
