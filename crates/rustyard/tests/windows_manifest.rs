#![cfg(windows)]

fn exe_holds(wanted: &str) -> bool {
    let exe = std::fs::read(env!("CARGO_BIN_EXE_rustyard")).unwrap();
    exe.windows(wanted.len()).any(|w| w == wanted.as_bytes())
}

#[test]
fn exe_asks_windows_not_to_open_a_console_from_explorer() {
    assert!(
        exe_holds(
            r#"<consoleAllocationPolicy xmlns="http://schemas.microsoft.com/SMI/2024/WindowsSettings">detached</consoleAllocationPolicy>"#
        ),
        "rustyard.exe has no detached consoleAllocationPolicy in its manifest"
    );
}

#[test]
fn exe_tells_windows_it_draws_sharp_at_every_screen_scale() {
    assert!(
        exe_holds(
            r#"<dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>"#
        ),
        "rustyard.exe has no PerMonitorV2 dpiAwareness in its manifest"
    );
}

#[test]
fn exe_asks_for_the_modern_windows_controls() {
    assert!(
        exe_holds(
            r#"<assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>"#
        ),
        "rustyard.exe does not depend on Common Controls 6 in its manifest"
    );
}
