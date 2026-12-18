# cargo-asan

Run cargo commands with [AddressSanitizer](https://clang.llvm.org/docs/AddressSanitizer.html).
Install with `cargo install --path .` and use with `cargo asan r`.

For better coverage, add `-Zbuild-std`.

For bash completion, add `eval "$(cargo asan --completions bash)"` to your `~/.bashrc`.
