mod cli;
#[cfg(feature = "gui")]
mod gui;

use clap::Parser;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args = cli::Cli::parse();
    match args.command {
        None | Some(cli::Command::Gui) => run_gui(),
        Some(cmd) => match cli::run(cmd) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        },
    }
}

#[cfg(feature = "gui")]
fn run_gui() -> ExitCode {
    #[cfg(windows)]
    detach_own_console();
    // wgpu picks Vulkan first on Windows. Measured on an affected machine,
    // every Vulkan swapchain resize stalled about 2 s (60 resize steps:
    // 60-120 s), against about 50 ms per step on DX12. Prefer DX12 unless
    // the user chose a backend; iced still falls back to software rendering
    // if no GPU backend works.
    #[cfg(windows)]
    if std::env::var_os("WGPU_BACKEND").is_none() {
        // SAFETY: set before the GUI starts any other thread.
        unsafe { std::env::set_var("WGPU_BACKEND", "dx12") };
    }
    match gui::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(feature = "gui"))]
fn run_gui() -> ExitCode {
    use clap::CommandFactory;
    let _ = cli::Cli::command().print_help();
    ExitCode::SUCCESS
}

/// Rustyard is one console-subsystem binary, so the CLI behaves normally in
/// terminals. When the GUI is started from Explorer, Windows creates a
/// console just for this process; release it so no empty window lingers.
#[cfg(all(windows, feature = "gui"))]
fn detach_own_console() {
    unsafe extern "system" {
        fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
        fn FreeConsole() -> i32;
    }
    let mut pids = [0u32; 2];
    // SAFETY: the buffer is valid for `count` entries; both calls have no other preconditions.
    unsafe {
        if GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32) == 1 {
            FreeConsole();
        }
    }
}
