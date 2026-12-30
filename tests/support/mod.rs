//! Only integration tests can substitute the exact externally staged executable.
pub const BIN: &str = match option_env!("BDESK_TEST_BIN") {
    Some(path) => {
        assert!(cfg!(feature = "packaged") && path.as_bytes()[0] == b'/');
        path
    }
    None => env!("CARGO_BIN_EXE_bdesk"),
};
