use serde_json::Value;
use std::{
    io::{BufRead, BufReader},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::Sender,
    thread,
};

#[derive(Clone, Debug)]
pub enum Project {
    Rust(PathBuf),
    Single(PathBuf),
    Python(PathBuf),
}
impl Project {
    pub fn detect(path: &Path) -> Result<Self, String> {
        if path.is_file()
            && path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("rs"))
        {
            return Ok(Self::Single(path.into()));
        }
        if path.is_file()
            && path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("py"))
        {
            return Ok(Self::Python(path.into()));
        }
        if path.ends_with("Cargo.toml") && path.is_file() {
            return Ok(Self::Rust(path.parent().unwrap().into()));
        }
        if path.join("Cargo.toml").is_file() {
            return Ok(Self::Rust(path.into()));
        }
        for name in ["main.py", "app.py", "__main__.py"] {
            let file = path.join(name);
            if file.is_file() {
                return Ok(Self::Python(file));
            }
        }
        let mut files = std::fs::read_dir(path)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("py")));
        if let Some(file) = files.next() {
            if files.next().is_none() {
                return Ok(Self::Python(file));
            }
            return Err("Несколько файлов Python. Перетащи главный .py в окно.".into());
        }
        if path.join("main.rs").is_file() {
            return Ok(Self::Single(path.join("main.rs")));
        }
        Err("Перетащи Cargo.toml, файл .rs, .py или папку проекта.".into())
    }
    pub fn path(&self) -> &Path {
        match self {
            Self::Single(p) | Self::Rust(p) | Self::Python(p) => p,
        }
    }
    pub fn label(&self) -> &str {
        match self {
            Self::Rust(_) => "Rust",
            Self::Single(_) => "Rust • файл",
            Self::Python(_) => "Python",
        }
    }
    pub fn options(&self) -> &'static [&'static str] {
        match self {
            Self::Python(_) => &["Скрыть консоль EXE", "Исключить папку assets"],
            Self::Rust(_) => &[
                "Без доступа к сети (offline)",
                "Зафиксировать Cargo.lock",
                "Один поток сборки",
            ],
            Self::Single(_) => &["Убрать символы отладки", "Проверять переполнение"],
        }
    }
    pub fn modes(&self) -> &'static [Mode] {
        use Mode::*;
        match self {
            Self::Rust(_) => &[Release, Debug, Small],
            Self::Single(_) => &[Rustc, RustcDebug],
            Self::Python(_) => &[Nuitka, NuitkaDir, LowMemory, PyDir, PyFile],
        }
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Release,
    Debug,
    Small,
    Rustc,
    RustcDebug,
    Nuitka,
    NuitkaDir,
    LowMemory,
    PyDir,
    PyFile,
}
impl Mode {
    pub fn title(self) -> &'static str {
        use Mode::*;
        match self {
            Release => "Cargo  •  Release",
            Debug => "Cargo  •  Debug",
            Small => "Cargo  •  Компактный EXE",
            Rustc => "rustc  •  С оптимизацией",
            RustcDebug => "rustc  •  Отладка",
            Nuitka => "Nuitka  •  Один EXE",
            NuitkaDir => "Nuitka  •  Папка",
            LowMemory => "Nuitka  •  Папка, меньше памяти",
            PyDir => "PyInstaller  •  Папка",
            PyFile => "PyInstaller  •  Один EXE",
        }
    }
    pub fn module(self) -> &'static str {
        if matches!(self, Self::PyDir | Self::PyFile) {
            "PyInstaller"
        } else {
            "nuitka"
        }
    }
    pub fn packages(self) -> &'static [&'static str] {
        if self.module() == "PyInstaller" {
            &["pyinstaller"]
        } else {
            &["nuitka", "ordered-set", "zstandard"]
        }
    }
}
pub enum Event {
    Line(String),
    Done(Result<PathBuf, String>),
}
pub fn python(dir: &Path) -> PathBuf {
    let venv = dir.join(".venv/Scripts/python.exe");
    if venv.is_file() {
        return venv;
    }
    #[cfg(test)]
    if let Ok(root) = std::env::current_dir() {
        let local = root.join(".builder-python/Scripts/python.exe");
        if local.is_file() {
            return local;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let local = exe
            .parent()
            .unwrap()
            .join(".builder-python/Scripts/python.exe");
        if local.is_file() {
            return local;
        }
    }
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default());
    for ver in ["311", "312", "313", "314"] {
        for sub in [
            format!("Python/pythoncore-3.{}-64/python.exe", &ver[1..]),
            format!("Programs/Python/Python{ver}/python.exe"),
        ] {
            let p = local.join(sub);
            if p.is_file() {
                return p;
            }
        }
    }
    "python.exe".into()
}
fn run(mut cmd: Command, tx: &Sender<Event>, cargo: bool) -> Result<Vec<PathBuf>, String> {
    let log = |line: String| {
        let _ = tx.send(Event::Line(line));
    };
    log(format!("> {:?}", cmd));
    let mut child = cmd
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            format!(
                "Не удалось запустить {:?}. Проверь установку. {e}",
                cmd.get_program()
            )
        })?;
    let err = child.stderr.take().unwrap();
    let err_tx = tx.clone();
    let reader = thread::spawn(move || {
        for line in BufReader::new(err).split(b'\n').map_while(Result::ok) {
            let _ = err_tx.send(Event::Line(String::from_utf8_lossy(&line).into_owned()));
        }
    });
    let mut out = Vec::new();
    for bytes in BufReader::new(child.stdout.take().unwrap())
        .split(b'\n')
        .map_while(Result::ok)
    {
        if cargo && let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
            if let Some(s) = v["message"]["rendered"].as_str() {
                log(s.into())
            }
            if v["reason"] == "compiler-artifact"
                && v["target"]["kind"][0] == "bin"
                && let Some(s) = v["executable"].as_str()
            {
                out.push(s.into())
            }
        } else {
            log(String::from_utf8_lossy(&bytes).into_owned())
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let _ = reader.join();
    if !status.success() {
        return Err(format!("Ошибка сборки ({status}). Проверь журнал выше."));
    }
    Ok(out)
}
pub fn arguments(raw: &str) -> Result<Vec<String>, String> {
    use windows_sys::Win32::{Foundation::LocalFree, UI::Shell::CommandLineToArgvW};
    let text = raw.trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    if !text.starts_with('-') {
        return Err("Вставь только параметры, начиная с дефиса.".into());
    }
    let mut quoted = false;
    let mut slashes = 0;
    for ch in text.chars() {
        if ch == '"' && slashes % 2 == 0 {
            quoted = !quoted;
        }
        slashes = if ch == '\\' { slashes + 1 } else { 0 };
    }
    if quoted {
        return Err("Закрой двойные кавычки.".into());
    }
    let cmd = super::wide(&format!("builder {text}"));
    unsafe {
        let mut count = 0;
        let argv = CommandLineToArgvW(cmd.as_ptr(), &mut count);
        if argv.is_null() {
            return Err("Ошибка разбора параметров.".into());
        }
        let mut args = Vec::new();
        for i in 1..count {
            let ptr = *argv.add(i as usize);
            let mut n = 0;
            while *ptr.add(n) != 0 {
                n += 1;
            }
            args.push(String::from_utf16_lossy(std::slice::from_raw_parts(ptr, n)));
        }
        LocalFree(argv.cast());
        Ok(args)
    }
}
fn value<'a>(args: &'a [String], key: &str) -> Option<&'a str> {
    args.iter().enumerate().rev().find_map(|(i, a)| {
        if a == key {
            args.get(i + 1).map(String::as_str)
        } else {
            a.strip_prefix(key)?.strip_prefix('=')
        }
    })
}
pub fn build(
    project: Project,
    mode: Mode,
    tx: &Sender<Event>,
    install: bool,
    options: [bool; 3],
    raw: &str,
) -> Result<PathBuf, String> {
    let args = arguments(raw)?;
    if !project.modes().contains(&mode) {
        return Err("Режим не подходит для проекта".into());
    }
    let _ = tx.send(Event::Line(mode.title().into()));
    let exe = match project {
        Project::Single(file) => {
            let dir = file.parent().unwrap();
            let out = dir.join(if mode == Mode::Rustc {
                "dist/release"
            } else {
                "dist/debug"
            });
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            let exe = out.join(file.file_name().unwrap()).with_extension("exe");
            let mut c = Command::new("rustc.exe");
            c.args(&args);
            if options[0] {
                c.arg("-Cstrip=symbols");
            }
            if options[1] {
                c.arg("-Coverflow-checks=yes");
            }
            c.current_dir(dir)
                .args([
                    "--edition=2021",
                    "--crate-name",
                    "xspin_app",
                    if mode == Mode::Rustc { "-O" } else { "-g" },
                ])
                .arg(&file)
                .arg("-o")
                .arg(&exe);
            run(c, tx, false)?;
            exe
        }
        Project::Rust(dir) => {
            let mut c = Command::new("cargo.exe");
            c.current_dir(dir)
                .args(["build", "--message-format=json-render-diagnostics"]);
            if options[0] {
                c.arg("--offline");
            }
            if options[1] {
                c.arg("--locked");
            }
            if options[2] {
                c.arg("--jobs=1");
            }
            if mode != Mode::Debug {
                c.arg("--release");
            }
            if mode == Mode::Small {
                c.env("CARGO_PROFILE_RELEASE_OPT_LEVEL", "z")
                    .env("CARGO_PROFILE_RELEASE_STRIP", "symbols")
                    .arg("--target-dir")
                    .arg("target/xspin-small");
            }
            c.args(&args);
            let mut files = run(c, tx, true)?;
            for f in &files {
                let _ = tx.send(Event::Line(format!("EXE  {}", f.display())));
            }
            files
                .pop()
                .ok_or("Cargo не создал EXE. Проверь, есть ли исполняемый проект (src/main.rs).")?
        }
        Project::Python(file) => {
            let dir = file.parent().unwrap();
            let py = python(dir);
            if install {
                let mut pip = Command::new(&py);
                pip.args(["-I", "-m", "pip", "install"])
                    .args(mode.packages());
                run(pip, tx, false)?;
            }
            let mut c = Command::new(py);
            c.current_dir(dir)
                .env("PYTHONIOENCODING", "utf-8")
                .args(["-P", "-m", mode.module()]);
            let stem = file.file_stem().unwrap();
            let name = file.with_extension("exe").file_name().unwrap().to_owned();
            let dist = dir.join("dist");
            let assets = !options[1] && dir.join("assets").is_dir();
            if options[0] {
                c.arg(if mode.module() == "PyInstaller" {
                    "--noconsole"
                } else {
                    "--windows-console-mode=disable"
                });
            }
            let result = if mode.module() == "PyInstaller" {
                let folder = mode == Mode::PyDir;
                let custom = value(&args, "--name").or_else(|| value(&args, "-n"));
                let stem = custom.map(std::ffi::OsStr::new).unwrap_or(stem);
                let name = custom
                    .map(|s| std::ffi::OsString::from(format!("{s}.exe")))
                    .unwrap_or(name);
                let work = dist.join("pyinstaller-work");
                let mut out = dist.join(if folder {
                    "pyinstaller-dir"
                } else {
                    "pyinstaller-exe"
                });
                if let Some(dest) = value(&args, "--distpath") {
                    out = dir.join(dest);
                }
                // PyInstaller replaces the entire application folder on rebuild.
                // Keep existing output intact, even if it contains user files.
                if folder {
                    let mut n = 1;
                    while out.join(stem).exists() {
                        if value(&args, "--distpath").is_some() {
                            return Err("Выбери пустую папку для --distpath.".into());
                        }
                        n += 1;
                        out = dist.join(format!("pyinstaller-dir-{n}"));
                    }
                }
                std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
                c.arg(if folder { "--onedir" } else { "--onefile" })
                    .arg("--distpath")
                    .arg(&out)
                    .arg("--workpath")
                    .arg(&work)
                    .arg("--specpath")
                    .arg(&work);
                if assets {
                    c.arg("--add-data")
                        .arg(format!("{};assets", dir.join("assets").display()));
                }
                if folder {
                    out.join(stem).join(name)
                } else {
                    out.join(name)
                }
            } else {
                let single = mode == Mode::Nuitka || args.iter().any(|a| a == "--onefile");
                if !args
                    .iter()
                    .any(|a| a == "--onefile" || (!single && a == "--standalone"))
                {
                    c.arg(if single { "--onefile" } else { "--standalone" });
                }
                let dist = if let Some(path) = value(&args, "--output-dir") {
                    dir.join(path)
                } else {
                    c.arg("--output-dir=dist");
                    dist
                };
                let name = if let Some(filename) = value(&args, "--output-filename") {
                    let mut path = PathBuf::from(filename);
                    if path.extension().is_none() {
                        path.set_extension("exe");
                    }
                    path
                } else {
                    PathBuf::from(name)
                };
                if mode == Mode::LowMemory {
                    c.arg("--low-memory");
                    if value(&args, "--jobs").is_none() {
                        c.arg("--jobs=1");
                    }
                }
                if std::fs::read_to_string(&file).is_ok_and(|source| source.contains("tkinter")) {
                    c.arg("--enable-plugin=tk-inter");
                }
                if assets {
                    c.arg("--include-data-dir=assets=assets");
                }
                if single {
                    dist.join(name)
                } else {
                    dist.join(file.with_extension("dist").file_name().unwrap())
                        .join(name)
                }
            };
            c.args(&args).arg(&file);
            run(c, tx, false)?;
            if matches!(mode, Mode::PyDir | Mode::NuitkaDir | Mode::LowMemory) {
                let _ = tx.send(Event::Line(
                    "Для переноса скопируй всю папку с EXE и библиотеками.".into(),
                ));
            }
            result
        }
    };
    if exe.is_file() {
        Ok(exe)
    } else {
        Err(format!("Не найден файл {}", exe.display()))
    }
}
#[test]
fn rust_demo() {
    let (tx, _rx) = std::sync::mpsc::channel();
    let project =
        Project::detect(&std::env::current_dir().unwrap().join("demo/hello-rust")).unwrap();
    assert!(
        build(project, Mode::Release, &tx, false, [false; 3], "")
            .unwrap()
            .ends_with("hello-builder.exe")
    );
}
#[test]
fn detect_python() {
    assert!(matches!(
        Project::detect(Path::new("demo/hello-python")),
        Ok(Project::Python(_))
    ));
    assert!(Project::detect(Path::new("demo")).is_err());
}

#[test]
fn rust_modes() {
    let root = std::env::current_dir().unwrap().join("demo/hello-rust");
    for path in [root.clone(), root.join("src/main.rs")] {
        let p = Project::detect(&path).unwrap();
        let (tx, _rx) = std::sync::mpsc::channel();
        for mode in p.modes() {
            let exe = build(p.clone(), *mode, &tx, false, [false; 3], "").unwrap();
            assert!(Command::new(exe).output().unwrap().status.success());
        }
    }
}

#[test]
#[ignore = "Requires Nuitka, PyInstaller and MSVC"]
fn python_modes() {
    let dir = std::env::current_dir().unwrap().join("target/python modes");
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(dir.join("assets/test.txt"), "OK").unwrap();
    std::fs::write(dir.join("main.py"),"from pathlib import Path\nimport tkinter as tk\nr=tk.Tk()\nr.withdraw()\nprint((Path(__file__).parent / 'assets/test.txt').read_text())\nr.destroy()").unwrap();
    let p = Project::detect(&dir).unwrap();
    for mode in [
        Mode::PyDir,
        Mode::PyFile,
        Mode::LowMemory,
        Mode::NuitkaDir,
        Mode::Nuitka,
    ] {
        let (tx, rx) = std::sync::mpsc::channel();
        let result = build(p.clone(), mode, &tx, false, [false; 3], "");
        if result.is_err() {
            for event in rx.try_iter() {
                if let Event::Line(s) = event {
                    eprintln!("{s}")
                }
            }
        }
        let output = Command::new(result.unwrap()).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "OK");
        println!("{mode:?} OK");
    }
}

#[test]
fn quoted_flags() {
    let args = arguments(r#"--jobs=2 --data="my folder\file" --data=second"#).unwrap();
    assert_eq!(
        args,
        ["--jobs=2", r"--data=my folder\file", "--data=second"]
    );
    assert!(arguments("--data=\"abc").is_err());
}
