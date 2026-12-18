//! Finding a nightly toolchain and the facts about it we need.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The toolchain cargo is run with.
#[derive(Debug)]
pub struct Toolchain {
    /// The cargo binary to run.
    pub cargo: OsString,
    /// The rustup toolchain to force via `RUSTUP_TOOLCHAIN`, if we switched.
    pub rustup_toolchain: Option<String>,
    /// The host target triple, e.g. `x86_64-unknown-linux-gnu`.
    pub host: String,
    /// The toolchain's sysroot.
    pub sysroot: PathBuf,
}

/// A rustc together with the toolchain override needed to reach it.
struct Rustc {
    /// The program to run.
    program: OsString,
    /// `RUSTUP_TOOLCHAIN` to set when running it.
    rustup_toolchain: Option<String>,
}

impl Rustc {
    /// Run this rustc with `args` and return its stdout.
    fn query(&self, args: &[&str]) -> Result<String, String> {
        let mut command = Command::new(&self.program);
        command.args(args);
        if let Some(toolchain) = &self.rustup_toolchain {
            command.env("RUSTUP_TOOLCHAIN", toolchain);
        }
        let shown = || {
            let mut shown = Path::new(&self.program).display().to_string();
            if let Some(toolchain) = &self.rustup_toolchain {
                shown = format!("{shown} (toolchain `{toolchain}`)");
            }
            shown
        };
        let output = command
            .output()
            .map_err(|e| format!("could not run {}: {e}", shown()))?;
        if !output.status.success() {
            return Err(format!(
                "{} {} failed:\n{}",
                shown(),
                args.join(" "),
                String::from_utf8_lossy(&output.stderr).trim_end()
            ));
        }
        String::from_utf8(output.stdout).map_err(|_| format!("{} printed non-UTF-8", shown()))
    }

    /// The `rustc -vV` output.
    fn version(&self) -> Result<VersionInfo, String> {
        let text = self.query(&["-vV"])?;
        let field = |name: &str| {
            text.lines()
                .find_map(|line| line.strip_prefix(name)?.strip_prefix(": "))
                .map(str::to_owned)
        };
        Ok(VersionInfo {
            host: field("host").ok_or("`rustc -vV` did not report a host")?,
            release: field("release").unwrap_or_default(),
        })
    }
}

/// The interesting parts of `rustc -vV`.
struct VersionInfo {
    /// The host triple.
    host: String,
    /// The release, e.g. `1.90.0-nightly`.
    release: String,
}

impl VersionInfo {
    /// Whether this compiler accepts `-Z` flags.
    fn allows_unstable(&self) -> bool {
        self.release.contains("nightly")
            || self.release.contains("-dev")
            || env::var_os("RUSTC_BOOTSTRAP").is_some_and(|v| v == "1")
    }
}

/// Pick the toolchain: the one given with `+toolchain`, else the current one
/// if it is a nightly, else `$CARGO_ASAN_TOOLCHAIN` or `nightly` via rustup.
///
/// # Errors
/// Returns a user-facing message if no usable nightly toolchain is found.
pub fn resolve(explicit: Option<String>) -> Result<Toolchain, String> {
    let switch_to = |toolchain: String| {
        (
            OsString::from("cargo"),
            Rustc {
                program: "rustc".into(),
                rustup_toolchain: Some(toolchain),
            },
        )
    };

    let (cargo, rustc, version) = if let Some(toolchain) = explicit {
        let (cargo, rustc) = switch_to(toolchain);
        let version = rustc.version()?;
        (cargo, rustc, version)
    } else {
        let (cargo, rustc) = current();
        let version = rustc.version()?;
        if version.allows_unstable() {
            (cargo, rustc, version)
        } else {
            let toolchain = env::var("CARGO_ASAN_TOOLCHAIN").unwrap_or_else(|_| "nightly".into());
            eprintln!(
                "{}: `{}` is not a nightly toolchain, using `{toolchain}` \
                 (set CARGO_ASAN_TOOLCHAIN or pass +TOOLCHAIN to choose another)",
                crate::style::note(),
                version.release
            );
            let (cargo, rustc) = switch_to(toolchain.clone());
            let version = rustc.version().map_err(|e| {
                format!("{e}\n\nInstall it with: rustup toolchain install {toolchain}")
            })?;
            (cargo, rustc, version)
        }
    };

    if !version.allows_unstable() {
        return Err(format!(
            "AddressSanitizer needs a nightly toolchain, but rustc is `{}`",
            version.release
        ));
    }

    let sysroot = PathBuf::from(rustc.query(&["--print", "sysroot"])?.trim_end());
    Ok(Toolchain {
        cargo,
        rustup_toolchain: rustc.rustup_toolchain,
        host: version.host,
        sysroot,
    })
}

/// The cargo and rustc of the toolchain `cargo asan` was started from.
fn current() -> (OsString, Rustc) {
    // As a cargo subcommand, $CARGO is the toolchain's real cargo binary and
    // its rustc sits next to it. $RUSTC wins, as it does for cargo itself.
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let program = env::var_os("RUSTC").unwrap_or_else(|| {
        let sibling = Path::new(&cargo).with_file_name(format!("rustc{}", env::consts::EXE_SUFFIX));
        if sibling.is_file() {
            sibling.into()
        } else {
            "rustc".into()
        }
    });
    (
        cargo,
        Rustc {
            program,
            rustup_toolchain: None,
        },
    )
}
