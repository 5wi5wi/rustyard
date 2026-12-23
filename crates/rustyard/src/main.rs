mod cli;
#[cfg(feature = "gui")]
mod gui;
mod mcp;
#[cfg(feature = "gui")]
mod renderer;

use clap::Parser;
use std::process::ExitCode;

fn main() -> ExitCode {
    #[cfg(windows)]
    if let Some(code) = run_as_setup() {
        return code;
    }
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

// EXTERNAL: `println!` panics with "failed printing to stdout" when the reader has gone, as in `rustyard list | head -1`.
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
    // EXTERNAL: With some Windows drivers every Vulkan swapchain resize stalls for about 2 s, against 50 ms on DX12.
    #[cfg(windows)]
    {
        let data = rustyard_core::paths::Paths::detect()
            .map(|p| p.data)
            .unwrap_or_else(|_| std::env::temp_dir().join("rustyard"));
        let user_chose = renderer::user_chose(|v| std::env::var_os(v).is_some());
        match renderer::install(data, user_chose) {
            renderer::Choice::User => {}
            // SAFETY: set before the GUI starts any other thread.
            renderer::Choice::Dx12 => unsafe { std::env::set_var("WGPU_BACKEND", "dx12") },
            renderer::Choice::Software { last_start_died } => {
                // SAFETY: set before the GUI starts any other thread.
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

// EXTERNAL: macOS starts an app opened from Finder or the Dock with launchd's PATH, `/usr/bin:/bin:/usr/sbin:/sbin`.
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

// EXTERNAL: Windows before 11 24H2 ignores the manifest's `consoleAllocationPolicy`, so Explorer
// gives the program a console of its own.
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
            // EXTERNAL: Windows leaves the standard handles on the closed console, and starting a
            // program with them fails with "The request is not supported".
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
    const MB_ICONERROR: u32 = 0x10;
    message_box(message, MB_ICONERROR);
}

#[cfg(all(windows, feature = "gui"))]
fn ask(question: &str) -> bool {
    const MB_OKCANCEL: u32 = 0x1;
    const MB_ICONQUESTION: u32 = 0x20;
    const IDOK: i32 = 1;
    message_box(question, MB_OKCANCEL | MB_ICONQUESTION) == IDOK
}

#[cfg(all(windows, feature = "gui"))]
fn message_box(message: &str, kind: u32) -> i32 {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(owner: *mut std::ffi::c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, caption) = (wide(message), wide("Rustyard"));
    // SAFETY: both strings are NUL-terminated and outlive the call.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), kind) }
}

#[cfg(windows)]
fn run_as_setup() -> Option<ExitCode> {
    let exe = std::env::current_exe().ok()?;
    if !rustyard_core::self_install::is_setup_program(&exe) {
        return None;
    }
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let silent = match args.as_slice() {
        [] => false,
        [a] if a == "--silent" => true,
        _ => return None,
    };
    #[cfg(feature = "gui")]
    if !silent {
        return Some(setup_in_window());
    }
    #[cfg(not(feature = "gui"))]
    let _ = silent;
    Some(setup_silent())
}

#[cfg(windows)]
fn setup_silent() -> ExitCode {
    match rustyard_core::paths::Paths::detect().and_then(|p| cli::install_self(&p)) {
        Ok(done) => {
            for s in done.steps {
                println!("{s}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(all(windows, feature = "gui"))]
fn setup_in_window() -> ExitCode {
    use gui::setup::{self, Answer, State};
    detach_own_console();
    let paths = rustyard_core::paths::Paths::detect()
        .ok()
        .filter(|_| !screen_reader_runs());
    let own_backend = paths.is_some() && !renderer::user_chose(|v| std::env::var_os(v).is_some());
    if own_backend {
        // SAFETY: set before the setup starts any other thread.
        unsafe { std::env::set_var("ICED_BACKEND", "tiny-skia") };
    }
    let answer = std::sync::Arc::new(Answer::default());
    let (report, shared) = (std::panic::take_hook(), answer.clone());
    // EXTERNAL: iced panics when it cannot create a window or draw in it.
    std::panic::set_hook(Box::new(move |info| {
        report(info);
        let code = after_setup_broke(&shared, own_backend, &info.to_string());
        std::process::exit(code.into());
    }));
    let Some(paths) = paths else {
        answer.hand_to_dialogs();
        return setup_with_dialogs(&answer, own_backend).into();
    };
    let broke = match setup::run(paths, answer.clone(), own_backend) {
        Ok(()) if answer.get() != State::Unanswered => return answer.get().exit_code().into(),
        Ok(()) => "The setup window closed by itself.".to_string(),
        Err(e) => e,
    };
    after_setup_broke(&answer, own_backend, &broke).into()
}

#[cfg(all(windows, feature = "gui"))]
fn after_setup_broke(answer: &std::sync::Arc<gui::setup::Answer>, own_backend: bool, error: &str) -> u8 {
    use gui::setup::Next;
    loop {
        match answer.next() {
            Next::Ask if answer.hand_to_dialogs() => {
                // EXTERNAL: Rust ends the process at once when a thread that is panicking panics again.
                let answer = answer.clone();
                return std::thread::spawn(move || setup_with_dialogs(&answer, own_backend))
                    .join()
                    .unwrap_or(1);
            }
            Next::Ask => {}
            Next::Wait => std::thread::sleep(std::time::Duration::from_millis(50)),
            Next::Tell => {
                show_error(&answer.what_went_wrong(error));
                break;
            }
            Next::End => break,
        }
    }
    answer.get().exit_code()
}

// EXTERNAL: Screen readers can read a native dialog, but nothing in a window iced draws.
#[cfg(all(windows, feature = "gui"))]
fn screen_reader_runs() -> bool {
    screen_reader_flag() || narrator_in(&running_programs())
}

// EXTERNAL: Windows tells whether an accessibility program runs by the program name it is registered with:
// https://learn.microsoft.com/windows/win32/winauto/ease-of-access---assistive-technology-registration
#[cfg(all(windows, feature = "gui"))]
fn narrator_in(programs: &[String]) -> bool {
    programs.iter().any(|name| name.eq_ignore_ascii_case("Narrator.exe"))
}

// EXTERNAL: Windows does not tell an ordinary user whose the other running programs are.
#[cfg(all(windows, feature = "gui"))]
fn running_programs() -> Vec<String> {
    use std::ffi::c_void;
    const TH32CS_SNAPPROCESS: u32 = 0x2;
    const INVALID_HANDLE_VALUE: *mut c_void = -1isize as *mut c_void;
    // EXTERNAL: The layout of Windows' `PROCESSENTRY32W`.
    #[repr(C)]
    struct Entry {
        size: u32,
        _usage: u32,
        _pid: u32,
        _heap: usize,
        _module: u32,
        _threads: u32,
        _parent: u32,
        _priority: i32,
        _flags: u32,
        file: [u16; 260],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> *mut c_void;
        fn Process32FirstW(snapshot: *mut c_void, entry: *mut Entry) -> i32;
        fn Process32NextW(snapshot: *mut c_void, entry: *mut Entry) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    let mut programs = Vec::new();
    // SAFETY: the snapshot is open until it is closed here. `Entry` is only
    // numbers, so it may be zeroed, and it says its size.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return programs;
        }
        let mut entry: Entry = std::mem::zeroed();
        entry.size = size_of::<Entry>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry);
        while more != 0 {
            let name = entry.file.split(|c| *c == 0).next().unwrap_or_default();
            programs.push(String::from_utf16_lossy(name));
            more = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    programs
}

// EXTERNAL: Narrator does not set this flag, as other screen readers do:
// https://learn.microsoft.com/windows/win32/winauto/screen-reader-parameter
#[cfg(all(windows, feature = "gui"))]
fn screen_reader_flag() -> bool {
    const SPI_GETSCREENREADER: u32 = 0x46;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, out: *mut std::ffi::c_void, flags: u32) -> i32;
    }
    let mut on = 0i32;
    // SAFETY: this action writes one BOOL, which `on` is.
    unsafe { SystemParametersInfoW(SPI_GETSCREENREADER, 0, (&raw mut on).cast(), 0) != 0 && on != 0 }
}

#[cfg(all(windows, feature = "gui"))]
fn setup_with_dialogs(answer: &gui::setup::Answer, own_backend: bool) -> u8 {
    use gui::setup::{State, open_command};
    let failed = |e: &dyn std::fmt::Display| {
        show_error(&format!("Rustyard could not be installed.\n\n{e}"));
        State::Failed.exit_code()
    };
    let paths = match rustyard_core::paths::Paths::detect() {
        Ok(p) => p,
        Err(e) => return failed(&e),
    };
    let question = format!(
        "Install Rustyard for your user? It goes in {}, the Start menu and Settings > Apps. No administrator rights needed.",
        paths.own_home.display()
    );
    if !ask(&question) {
        answer.cancel();
        return answer.get().exit_code();
    }
    if !answer.begin(State::InDialogs) {
        return answer.get().exit_code();
    }
    let done = match answer.install(|| cli::install_self(&paths).map_err(|e| e.to_string())) {
        Ok(done) => done,
        Err(e) => return failed(&e),
    };
    if let Err(e) = open_command(&done.exe, own_backend).spawn() {
        show_error(&format!(
            "Rustyard is installed, but could not be opened. Open it from the Start menu.\n\n{e}"
        ));
    }
    answer.get().exit_code()
}

#[cfg(all(test, windows, feature = "gui"))]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    #[test]
    fn a_running_narrator_is_a_screen_reader() {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let dir = std::env::temp_dir().join(format!("rustyard-narrator-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("Narrator.exe");
        let system = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        std::fs::copy(system.join("cmd.exe"), &exe).unwrap();
        let before = screen_reader_runs();
        let mut narrator = Command::new(&exe)
            .args(["/d", "/q", "/k"])
            .current_dir(&system)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        let during = screen_reader_runs();
        let ended_early = narrator.try_wait().unwrap();
        let _ = narrator.kill();
        narrator.wait().unwrap();
        drop(narrator);
        // EXTERNAL: Windows lists an ended program until every handle to it closes, also one a virus scanner holds.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut after = screen_reader_runs();
        while after != before && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
            after = screen_reader_runs();
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(ended_early, None, "the stand-in must run while it is looked for");
        assert!(during, "Narrator runs, so the plain dialogs must ask");
        assert_eq!(after, before, "Narrator is gone, so the window may open again");
    }

    #[test]
    fn only_narrator_counts_as_narrator() {
        let runs = |name: &str| narrator_in(&["explorer.exe".into(), name.into()]);
        assert!(runs("Narrator.exe"));
        assert!(runs("narrator.EXE"), "file names ignore case");
        for name in ["NarratorQuickStart.exe", "MyNarrator.exe", "Narrator", "Magnify.exe"] {
            assert!(!runs(name), "{name}");
        }
        assert!(!narrator_in(&[]));
    }
}
