#![cfg(windows)]

#[test]
fn exe_asks_windows_not_to_open_a_console_from_explorer() {
    let exe = std::fs::read(env!("CARGO_BIN_EXE_rustyard")).unwrap();
    let wanted = br#"<consoleAllocationPolicy xmlns="http://schemas.microsoft.com/SMI/2024/WindowsSettings">detached</consoleAllocationPolicy>"#;
    assert!(
        exe.windows(wanted.len()).any(|w| w == wanted),
        "rustyard.exe has no detached consoleAllocationPolicy in its manifest"
    );
}
