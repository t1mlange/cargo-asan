//! A doctest with a heap overflow, to check that doctests are instrumented.
//!
//! ```
//! let v = vec![1_u8; 3];
//! let index = std::hint::black_box(3);
//! assert_eq!(unsafe { *v.as_ptr().add(index) }, 0);
//! ```

/// Whether `.cargo/config.toml` rustflags reached the compiler.
pub const FROM_CONFIG: bool = cfg!(from_config);
