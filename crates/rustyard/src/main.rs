mod cli;
#[cfg(feature = "gui")]
mod gui;
mod mcp;
#[cfg(feature = "gui")]
mod renderer;

use clap::Parser;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args = cli::Cli::parse();
    match args.command {
        None | Some(cli::Command::Gui) => run_gui(),
        Some(cmd) => {
            stop_quietly_when_output_closes();
            match cli::run(cmd) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

/// `rustyard list | head -1`: the reader leaves before everything is
/// printed. `println!` panics then; end like other command-line tools do.
fn stop_quietly_when_output_closes() {
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let closed = info
            .payload()
            .downcast_ref::<String>()
            .is_some_and(|m| m.starts_with("failed printing to stdout"));
        if closed {
            std::process::exit(0);
        }
        report(info);
    }));
}

#[cfg(feature = "gui")]
fn run_gui() -> ExitCode {
    #[cfg(windows)]
    {
        detach_own_console();
        report_in_a_box_on_panic();
    }
    // wgpu picks Vulkan first on Windows. Measured on an affected machine,
    // every Vulkan swapchain resize stalled about 2 s (60 resize steps:
    // 60-120 s), against about 50 ms per step on DX12. Prefer DX12 unless
    // the user chose a backend; iced still falls back to software rendering
    // if no GPU backend works. Only DX12 is built in on Windows (see
    // Cargo.toml), so another choice here means software rendering.
    #[cfg(windows)]
    {
        let data = rustyard_core::paths::Paths::detect()
            .map(|p| p.data)
            .unwrap_or_else(|_| std::env::temp_dir().join("rustyard"));
        let user_chose = ["WGPU_BACKEND", "ICED_BACKEND"]
            .iter()
            .any(|v| std::env::var_os(v).is_some());
        match renderer::install(data, user_chose) {
            renderer::Choice::User => {}
            // SAFETY: set before the GUI starts any other thread.
            renderer::Choice::Dx12 => unsafe { std::env::set_var("WGPU_BACKEND", "dx12") },
            renderer::Choice::Software { last_start_died } => {
                // SAFETY: as above.
                unsafe { std::env::set_var("ICED_BACKEND", "tiny-skia") };
                if last_start_died {
                    renderer::log(
                        "the last start on DX12 ended before its first frame (a driver crash, or Rustyard was closed); using the software renderer until an update",
                    );
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    extend_launchd_path();
    match gui::run() {
        Ok(()) => {
            renderer::confirm_started();
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            #[cfg(windows)]
            {
                renderer::log(&format!("could not open the window: {e}"));
                if renderer::retry_in_software(&e, !has_console()) {
                    return ExitCode::SUCCESS;
                }
                if !has_console() {
                    show_error(&with_details(format!("Rustyard could not open its window.\n\n{e}")));
                }
            }
            ExitCode::FAILURE
        }
    }
}

/// An app opened from Finder or the Dock gets launchd's PATH
/// (`/usr/bin:/bin:/usr/sbin:/sbin`), so Homebrew, Cargo and Rustyard's own
/// bin directory would look missing. Append the usual user directories that
/// exist and are not already listed; a terminal's PATH keeps its order.
#[cfg(all(target_os = "macos", feature = "gui"))]
fn extend_launchd_path() {
    let current = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<std::path::PathBuf> = std::env::split_paths(&current).collect();
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let mut extra: Vec<std::path::PathBuf> = Vec::new();
    if let Some(home) = &home {
        extra.push(home.join(".local/bin"));
        extra.push(home.join(".cargo/bin"));
    }
    for d in [
        "/opt/homebrew/bin",
        "/opt/homebrew/sbin",
        "/usr/local/bin",
        "/usr/local/sbin",
    ] {
        extra.push(d.into());
    }
    let before = dirs.len();
    for d in extra {
        if d.is_dir() && !dirs.contains(&d) {
            dirs.push(d);
        }
    }
    if dirs.len() == before {
        return;
    }
    if let Ok(path) = std::env::join_paths(dirs) {
        // SAFETY: set before the GUI starts any other thread.
        unsafe { std::env::set_var("PATH", path) };
    }
}

#[cfg(not(feature = "gui"))]
fn run_gui() -> ExitCode {
    use clap::CommandFactory;
    let _ = cli::Cli::command().print_help();
    ExitCode::SUCCESS
}

/// Rustyard is one console-subsystem binary, so the CLI behaves normally in
/// terminals. From Windows 11 24H2 the manifest's `consoleAllocationPolicy`
/// stops Explorer from giving it a console at all. Older Windows still
/// creates one just for this process; release it so no empty window lingers.
#[cfg(all(windows, feature = "gui"))]
fn detach_own_console() {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Console::{
        FreeConsole, GetConsoleProcessList, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
    };
    let mut pids = [0u32; 2];
    // SAFETY: the calls have no preconditions.
    unsafe {
        if GetConsoleProcessList(&mut pids) == 1 {
            let _ = FreeConsole();
            // The standard handles still name the closed console. Left like
            // that, starting a setup program, a package manager or Rustyard
            // itself fails with "The request is not supported".
            for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
                let _ = SetStdHandle(which, HANDLE(std::ptr::null_mut()));
            }
        }
    }
}

#[cfg(all(windows, feature = "gui"))]
fn has_console() -> bool {
    unsafe extern "system" {
        fn GetConsoleWindow() -> *mut std::ffi::c_void;
    }
    // SAFETY: no preconditions.
    !unsafe { GetConsoleWindow() }.is_null()
}

/// Without a console, a panic message goes nowhere and the window just
/// vanishes. Release builds abort on panic, so say why before that, or,
/// while DX12 is starting, start again with software rendering.
#[cfg(all(windows, feature = "gui"))]
fn report_in_a_box_on_panic() {
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        report(info);
        let panic = info.to_string();
        renderer::log(&format!("panic: {panic}"));
        if renderer::retry_in_software(&panic, !has_console()) {
            return;
        }
        if !has_console() {
            show_error(&with_details(format!("Rustyard stopped unexpectedly.\n\n{panic}")));
        }
    }));
}

#[cfg(all(windows, feature = "gui"))]
fn with_details(message: String) -> String {
    match renderer::log_file() {
        Some(log) => format!("{message}\n\nDetails: {}", log.display()),
        None => message,
    }
}

#[cfg(all(windows, feature = "gui"))]
fn show_error(message: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(owner: *mut std::ffi::c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, caption) = (wide(message), wide("Rustyard"));
    const MB_ICONERROR: u32 = 0x10;
    // SAFETY: both strings are NUL-terminated and outlive the call.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), MB_ICONERROR) };
}
