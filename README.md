<p align="center">
  <img src="assets/xspin.png" width="104" alt="vedro build">
</p>
<h1 align="center">vedro build</h1>
<p align="center">Windows · Rust · by xxxspin</p>
<p align="center"><a href="#ru">Русский</a> · <a href="#en">English</a></p>

<a id="ru"></a>

## Русский

**vedro build** собирает проекты Python и Rust в EXE для Windows. Перетащи проект в окно, выбери способ сборки и следи за выводом компилятора в журнале. Интерфейс на русском языке.

### Первая сборка

1. Запусти **vedro build.exe**. Если скачал исходники, сначала выполни [сборку из исходников](#source).
2. Перетащи в окно папку проекта, `Cargo.toml`, файл `.rs` или главный файл `.py`.
3. Выбери **Способ сборки** и нажми **Собрать EXE**.
4. Нажми **Открыть папку**, чтобы увидеть результат. Если сборка завершилась ошибкой, нажми **Копировать**, чтобы сохранить текст журнала в буфере обмена.

Для первой проверки подойдут примеры [Python](demo/hello-python) и [Rust](demo/hello-rust).

### Свои аргументы

Открой **Параметры → Свои аргументы** и вставь флаги для выбранного инструмента без команды запуска и имени исходника. Например, для Nuitka можно ограничить число параллельных задач и указать папку с пробелом в названии.

```text
--jobs=2 --output-dir="my build"
```

Нажми **Сохранить**, затем **Собрать EXE**. Каждый режим хранит свои аргументы до смены проекта или закрытия окна.

> Собирай только проекты, которым доверяешь. В ходе сборки могут запускаться скрипты проекта.

### Python

Для первой проверки большого приложения попробуй **PyInstaller • Папка**. Если нужно передать результат другому человеку, передавай всю папку с EXE и библиотеками, включая `_internal`. После успешной проверки можно выбрать один EXE.

| Режим | Что получится для main.py |
| --- | --- |
| Nuitka • Один EXE | dist\main.exe |
| Nuitka • Папка | dist\main.dist\main.exe и библиотеки |
| Nuitka • Папка, меньше памяти | Та же папка. Флаги --low-memory и --jobs=1 снижают нагрузку при сборке, но она может идти дольше |
| PyInstaller • Папка | dist\pyinstaller-dir\main\main.exe и библиотеки. При повторной сборке новая папка получает номер, чтобы сохранить старые файлы |
| PyInstaller • Один EXE | dist\pyinstaller-exe\main.exe |

Nuitka компилирует код через C, PyInstaller упаковывает скрипт вместе с интерпретатором. В режиме одного EXE при запуске может понадобиться место для распаковки во временной папке.

Можно выбрать главный .py или папку. Поиск идёт в порядке main.py, app.py, `__main__.py`, затем единственный .py в папке. Оба сборщика включают соседнюю папку assets. Для доступа к ней используй Path(__file__).parent / "assets" из pathlib. Для Nuitka плагин Tk включается при упоминании tkinter в главном файле. Для сложных зависимостей и динамических импортов может понадобиться ручная настройка.

Проверено с Python 3.11 x64 и MSVC. Сначала используется .venv проекта, затем .builder-python рядом с vedro build.exe, далее локальные установки Python или python.exe из PATH. Если нужного сборщика нет, программа предложит установить его через pip. Зависимости проекта должны быть в том же окружении.

### Rust

| Что перетащить | Режим | Когда использовать |
| --- | --- | --- |
| Папка с Cargo.toml или сам Cargo.toml | Cargo • Release | Готовая программа, обычно в target\release |
| То же | Cargo • Debug | Быстрая пробная сборка в target\debug |
| То же | Cargo • Компактный EXE | Оптимизация по размеру и удаление символов. Результат в target\xspin-small\release |
| Отдельный .rs или папка с main.rs без Cargo.toml | rustc • С оптимизацией | Файл без внешних зависимостей, результат в dist\release |
| То же | rustc • Отладка | Отладочная информация, результат в dist\debug |

Для rustc используется редакция Rust 2021. Если проект зависит от других пакетов, перетащи папку с Cargo.toml. Установи Rust с Cargo и Visual Studio Build Tools с компонентами C++ и Windows SDK, если их ещё нет.

<a id="source"></a>

### Сборка из исходников

Установи Rust с Cargo, Visual Studio Build Tools с компонентами C++ и Windows SDK. Интерфейс в src\main.rs, распознавание проектов и команды сборки в src\build.rs. Для обновления закрой приложение и запусти rebuild.cmd. Скрипт заменит vedro build.exe в этой папке.

Для проверки запусти cargo test. Полный тест Python требует Nuitka, PyInstaller и MSVC. Команда cargo test python_modes -- --ignored --nocapture собирает и запускает пример с Tkinter и ресурсами в каждом режиме.

### Управление

Перетаскивай окно за верхнюю область рядом с названием. Кнопки справа сворачивают и закрывают приложение. Для выбора папки открывается Проводник Windows.

Tab и Shift+Tab перемещают фокус. Enter и пробел нажимают выбранную кнопку. Стрелки вверх и вниз меняют пункт меню, Enter подтверждает, Esc отменяет. Ctrl+O открывает выбор папки, Ctrl+C копирует журнал. Для прокрутки используй колесо, ползунок или Page Up и Page Down.

---

<a id="en"></a>

## English

**vedro build** is a Windows desktop app for building Python and Rust projects into executables. Drop a project into the window, select a build mode, and follow the compiler output in real time. The interface is in Russian.

### Quick start

1. Run **vedro build.exe**. If you downloaded the source code, follow the [build instructions](#source-en) first.
2. Drop a project folder, `Cargo.toml`, a single `.rs` file, or your Python entry point into the window.
3. Choose a build mode under **Способ сборки** and click **Собрать EXE** (Build EXE).
4. Click **Открыть папку** (Open folder) to locate the output. Use **Копировать** (Copy) to copy the build log.

Try the included [Python](demo/hello-python) or [Rust](demo/hello-rust) example.

| Tool | Input | Build modes |
| --- | --- | --- |
| Nuitka | Python script | Single EXE, standalone folder, low memory folder |
| PyInstaller | Python script | Single EXE or standalone folder |
| Cargo | Rust project with `Cargo.toml` | Release, debug, compact EXE |
| rustc | Single Rust source file | Optimized or debug |

For folder builds, share the entire output folder, including its libraries. Single file Python builds may unpack files to a temporary directory at startup.

### Requirements

- **Python** — Python 3.11 x64 is the tested version. Install project dependencies in the same environment as the build tool. The app checks the project’s `.venv` first, then `.builder-python` beside the executable, then local Python installations and PATH. It asks before installing a missing build tool through pip. Nuitka also needs a compatible C compiler.
- **Rust** — Install Rust with Cargo. For MSVC builds, install Visual Studio Build Tools with C++ support and the Windows SDK. Use Cargo for projects with external crates.

### Custom arguments

Open **Параметры → Свои аргументы** (Settings → Custom arguments). Paste only the flags and their values, leaving out the command and source filename. For example, with Nuitka you can use `--jobs=2 --output-dir="my build"`. Click **Сохранить** (Save). Each mode keeps its arguments until you switch projects or close the app.

> Only build projects you trust. Build scripts can run code on your computer.

<a id="source-en"></a>

### Build from source

Install the Rust and MSVC tools listed above. Run `rebuild.cmd` from the repository root to create `vedro build.exe`, or use Cargo directly.

```powershell
cargo build --release --locked
cargo test --release
```

Cargo writes the executable to `target/release/vedro-build.exe`.

### Credits

Created by **xxxspin**. The interface uses [Onest](assets/OFL.txt) and the system fonts Cascadia Mono or Consolas.
