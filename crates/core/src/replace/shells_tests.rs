use super::*;

fn shells(tag: &str, shell: &str) -> Shells {
    Shells {
        home: crate::archive::tests::temp_dir(tag),
        shell: shell.into(),
        zdotdir: None,
        config: None,
        macos: false,
    }
}

fn put(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

fn files(s: &Shells) -> Vec<PathBuf> {
    s.profiles().into_iter().map(|p| p.file).collect()
}

fn replace(s: &Shells, on: bool) {
    let paths = Paths::under(s.home.join("data"));
    let program = if cfg!(windows) { r"C:\apps\eza.exe" } else { "/apps/eza" };
    let ls = Takeover {
        command: "ls".into(),
        mode: Mode::Redirect,
        program: program.into(),
    };
    let names = if on { vec![ls] } else { Vec::new() };
    write(&paths, &names, &s.profiles()).unwrap();
}

fn lines(file: &Path) -> usize {
    fs::read_to_string(file).map_or(0, |t| t.matches(MARKER).count())
}

#[test]
fn zsh_gets_the_line_where_zdotdir_points() {
    let mut s = shells("shells-zdotdir", "/bin/zsh");
    let dir = s.home.join("dots");
    s.zdotdir = Some(dir.clone());
    replace(&s, true);
    assert_eq!(lines(&dir.join(".zshrc")), 1);
    assert!(!s.home.join(".zshrc").exists());
    replace(&s, false);
    assert!(!dir.join(".zshrc").exists());
    fs::remove_dir_all(&s.home).ok();
}

#[test]
fn a_line_in_the_usual_zshrc_is_removed_on_undo() {
    let mut s = shells("shells-zdotdir-old", "/bin/zsh");
    let usual = s.home.join(".zshrc");
    put(&usual, "mine\n");
    replace(&s, true);
    assert_eq!(lines(&usual), 1);
    let read = s.home.join("dots").join(".zshrc");
    s.zdotdir = Some(s.home.join("dots"));
    replace(&s, true);
    assert_eq!((lines(&read), lines(&usual)), (1, 1));
    replace(&s, false);
    assert_eq!(fs::read_to_string(&usual).unwrap(), "mine\n");
    assert!(!read.exists());
    fs::remove_dir_all(&s.home).ok();
}

#[test]
fn a_zshrc_that_runs_one_with_the_line_gets_no_second() {
    let mut s = shells("shells-zdotdir-runs", "/bin/zsh");
    let usual = s.home.join(".zshrc");
    replace(&s, true);
    let read = s.home.join("dots").join(".zshrc");
    put(&read, "[ -f ~/.zshrc ] && source \"$HOME/.zshrc\"\n");
    s.zdotdir = Some(s.home.join("dots"));
    replace(&s, true);
    assert_eq!((lines(&read), lines(&usual)), (0, 1));
    fs::remove_dir_all(&s.home).ok();
}

#[test]
fn the_same_folder_given_by_variable_is_one_profile() {
    let mut s = shells("shells-same", "/bin/zsh");
    s.zdotdir = Some(s.home.clone());
    s.config = Some(s.home.join(".config"));
    put(&s.home.join(".config/fish/config.fish"), "");
    replace(&s, true);
    let fish = s.home.join(".config").join("fish").join("config.fish");
    assert_eq!(files(&s), [s.home.join(".zshrc"), fish]);
    fs::remove_dir_all(&s.home).ok();
}

#[test]
fn fish_gets_the_line_in_its_config_folder() {
    let mut s = shells("shells-fish", "/usr/bin/fish");
    let usual = s.home.join(".config").join("fish").join("config.fish");
    put(&usual, "mine\n");
    replace(&s, true);
    s.config = Some(s.home.join("xdg"));
    let read = s.home.join("xdg").join("fish").join("config.fish");
    replace(&s, true);
    assert_eq!(lines(&read), 1);
    replace(&s, false);
    assert!(!read.exists());
    assert_eq!(fs::read_to_string(&usual).unwrap(), "mine\n");
    fs::remove_dir_all(&s.home).ok();
}

#[test]
fn bash_on_macos_gets_the_line_in_the_login_file_it_reads() {
    for (there, read) in [
        (&[".profile"][..], ".profile"),
        (&[".bash_login", ".profile"], ".bash_login"),
        (&[".bash_profile", ".profile"], ".bash_profile"),
        (&[], ".bash_profile"),
    ] {
        let mut s = shells("shells-login", "/bin/bash");
        s.macos = true;
        for f in there {
            put(&s.home.join(f), "mine\n");
        }
        replace(&s, true);
        for f in [".bash_profile", ".bash_login", ".profile"] {
            assert_eq!(lines(&s.home.join(f)), usize::from(f == read), "{there:?}: {f}");
        }
        assert_eq!(s.home.join(".bash_profile").exists(), read == ".bash_profile");
        replace(&s, false);
        for f in there {
            assert_eq!(fs::read_to_string(s.home.join(f)).unwrap(), "mine\n");
        }
        assert_eq!(files(&s).len(), 2);
        fs::remove_dir_all(&s.home).ok();
    }
}

#[test]
fn a_login_file_that_runs_bashrc_gets_no_second_line() {
    let mut s = shells("shells-login-runs", "/bin/bash");
    s.macos = true;
    let login = s.home.join(".profile");
    put(&login, "if [ -r ~/.bashrc ]; then . ~/.bashrc; fi\n");
    replace(&s, true);
    assert_eq!((lines(&login), lines(&s.home.join(".bashrc"))), (0, 1));
    put(&login, "# . ~/.bashrc\n");
    replace(&s, true);
    assert_eq!(lines(&login), 1);
    fs::remove_dir_all(&s.home).ok();
}

#[test]
fn a_line_stays_undoable_after_another_login_file_takes_over() {
    let mut s = shells("shells-login-moved", "/bin/bash");
    s.macos = true;
    let old = s.home.join(".profile");
    put(&old, "mine\n");
    replace(&s, true);
    put(&s.home.join(".bash_profile"), ". ~/.bashrc\n");
    replace(&s, false);
    assert_eq!(fs::read_to_string(&old).unwrap(), "mine\n");
    fs::remove_dir_all(&s.home).ok();
}

#[test]
fn bash_on_linux_only_uses_bashrc() {
    let s = shells("shells-linux", "/bin/bash");
    put(&s.home.join(".profile"), "mine\n");
    assert_eq!(files(&s), [s.home.join(".bashrc")]);
    fs::remove_dir_all(&s.home).ok();
}
