//! `uaf use-after-free` reads freed memory, `uaf stack-overflow`
//! reads past a stack array, `uaf config` reports whether the
//! `.cargo/config.toml` rustflags were applied, anything else echoes its
//! arguments.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("use-after-free") => {
            let boxed = Box::new(42_u64);
            let ptr: *const u64 = &*boxed;
            drop(boxed);
            println!("{}", unsafe { std::ptr::read_volatile(ptr) });
        }
        Some("stack-overflow") => {
            let array = [1_u8; 4];
            let index = std::hint::black_box(4);
            println!("{}", unsafe { *array.as_ptr().add(index) });
        }
        Some("config") => println!("from_config: {}", uaf::FROM_CONFIG),
        _ => println!("args: {args:?}"),
    }
}

#[test]
fn heap_overflow() {
    let v = vec![1_u8; 3];
    let index = std::hint::black_box(3);
    assert_eq!(unsafe { *v.as_ptr().add(index) }, 0);
}
