//! The test bridge (D82): Datardo built with the Cargo feature `test-bridge` and started with `--test-bridge` runs
//! the real core with no window, behind an HTTP server on `127.0.0.1` that carries the messages of Tauri's bridge and
//! serves the page Vite built. Playwright opens that page in its WebKit or its Chromium and drives it as a user would
//! (`test/ui`); what the window and the system around it would do goes to [`shell::TestShell`], which the test reads
//! and sets through `/test/…`. The installers never have it: `tauri build` builds without the feature.
//!
//! The variables a test gives: `DATARDO_DATA`, the data folder, as for the application; `DATARDO_TEST_WINDOW`, the
//! folder of the page (`out/window` of the working folder by default); `DATARDO_TEST_KEYCHAIN`, the 64 hexadecimal
//! digits of the key a keychain would hold, without which no keychain encrypts and the secrets stay in memory (D26).
//! `DATARDO_TEST=1`, `DATARDO_TEST_UPDATE_ADDRESS` and `DATARDO_TEST_UPDATE_DELAY_MS` are read by the core as by the
//! application (`check_update.rs`).

pub mod features;
pub mod http;
pub mod shell;

use crate::core::{Events, platform};
use crate::data_folder::DataFolderLock;
use crate::features::AppFeatures;
use crate::real_core::{CoreOptions, RealCore};
use crate::shell::Shell;
use datardo_features::settings::read::setting;
use datardo_features::settings::types::SettingValue;
use datardo_runner::ports::StateHolder;
use datardo_shared::state::app::{Runtime, RuntimePart};
use datardo_shared::state::window::{WindowChange, WindowEvent};
use datardo_shared::state::{AppEvent, AppState};
use datardo_storage::electron::ElectronScheme;
use datardo_storage::keychain::KeychainCipher;
use shell::TestShell;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use tokio::net::TcpListener;
use zeroize::Zeroizing;

/// The argument that starts the test bridge.
pub const ARGUMENT: &str = "--test-bridge";

/// What the test bridge prints on its output once it listens, before the port.
pub const LISTENING: &str = "DATARDO_TEST_BRIDGE";

/// The cipher of the secret storage: the key the test gives as the keychain's, or no keychain.
fn cipher() -> KeychainCipher {
    let given = std::env::var("DATARDO_TEST_KEYCHAIN").unwrap_or_default();
    let digits = given.as_bytes();
    if digits.len() != 64 {
        return KeychainCipher::unavailable();
    }
    let mut key = Zeroizing::new([0_u8; 32]);
    for (index, byte) in key.iter_mut().enumerate() {
        let pair = digits.get(index * 2..index * 2 + 2).and_then(|pair| std::str::from_utf8(pair).ok());
        match pair.and_then(|pair| u8::from_str_radix(pair, 16).ok()) {
            Some(value) => *byte = value,
            None => return KeychainCipher::unavailable(),
        }
    }
    KeychainCipher::with_key(key)
}

/// What runs Datardo, as About names it: Tauri's version, and the test bridge in place of the system's web view.
fn runtime() -> Runtime {
    Runtime {
        shell: RuntimePart { name: "Tauri".to_owned(), version: tauri::VERSION.to_owned() },
        web_view: RuntimePart { name: "the test bridge".to_owned(), version: String::new() },
    }
}

/// The zoom and the theme the settings choose, given to the shell as the application gives them to its window; the
/// state says the theme is dark unless the settings choose the light one.
fn follow_the_look(state: &AppState, shell: &TestShell, core: &RealCore) {
    let zoom = match setting(&state.settings, "datardo.window.zoom") {
        Ok(SettingValue::Number(zoom)) => zoom / 100.0,
        _ => 1.0,
    };
    let theme = match setting(&state.settings, "datardo.window.theme") {
        Ok(SettingValue::Text(choice)) => choice,
        _ => "system".to_owned(),
    };
    shell.set_look(zoom, &theme);
    let dark = theme != "light";
    if state.window.dark != dark {
        let change = WindowChange { dark: Some(dark), ..WindowChange::default() };
        core.services().state.dispatch(AppEvent::Window(WindowEvent::Changed { window: change }));
    }
}

/// Runs the test bridge on its data folder, held by `held` until it ends.
pub fn run(data_folder: PathBuf, held: DataFolderLock) -> ExitCode {
    let runtime = match tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("datardo: the test bridge cannot start: {error}");
            return ExitCode::FAILURE;
        }
    };
    let code = runtime.block_on(serve(data_folder));
    drop(held);
    runtime.shutdown_timeout(std::time::Duration::from_secs(2));
    code
}

async fn serve(data_folder: PathBuf) -> ExitCode {
    let (events, received) = Events::channel();
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    let shell = Arc::new(TestShell::new(home));
    let version = env!("CARGO_PKG_VERSION").to_owned();
    let program = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("datardo"));
    let testing = std::env::var("DATARDO_TEST").is_ok_and(|value| value == "1");
    let started = RealCore::start_with(
        CoreOptions {
            data_folder: data_folder.clone(),
            version: version.clone(),
            runtime: runtime(),
            shell: Arc::clone(&shell) as Arc<dyn Shell>,
            cipher: Box::new(cipher()),
            // The secrets of the Electron application are read with no keychain: a test never asks the user's.
            electron: Box::new(|| match platform() {
                datardo_shared::feature::Platform::Macos => ElectronScheme::MacOs { password: None },
                datardo_shared::feature::Platform::Windows => ElectronScheme::Windows { key: None },
                datardo_shared::feature::Platform::Linux => ElectronScheme::Linux { password: None },
            }),
            features: Arc::new(AppFeatures),
            playground_program: program,
            events: events.clone(),
            zone: crate::zone::system_zone(),
        },
        |ports| if testing { features::with_test_features(ports) } else { ports },
    );
    let core = match started {
        Ok(core) => core,
        Err(error) => {
            eprintln!("datardo: {error}");
            return ExitCode::FAILURE;
        }
    };
    follow_the_look(&core.services().state.get(), &shell, &core);
    let (looking, looked) = (Arc::clone(&shell), Arc::downgrade(&core));
    core.services().state.listen(Arc::new(move |event, state| {
        if let (AppEvent::Settings(_), Some(core)) = (event, looked.upgrade()) {
            follow_the_look(state, &looking, &core);
        }
    }));
    // A second Datardo on this data folder shows this one's window (`window.single-instance`).
    let woken = Arc::clone(&core);
    if let Err(error) = crate::wake::listen(&data_folder, move || woken.start_soon("window.single-instance", None)) {
        eprintln!("datardo: a second start will not find this one: {error}");
    }
    let listener = match TcpListener::bind(("127.0.0.1", 0)).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("datardo: the test bridge cannot listen: {error}");
            return ExitCode::FAILURE;
        }
    };
    let port = listener.local_addr().map(|address| address.port()).unwrap_or_default();
    let page = std::env::var_os("DATARDO_TEST_WINDOW").map_or_else(|| PathBuf::from("out/window"), PathBuf::from);
    let server = http::Server::new(Arc::clone(&core), Arc::clone(&shell), events, version, page, port);
    tokio::spawn(Arc::clone(&server).forward(received));
    let mut stdout = std::io::stdout();
    let _ = writeln!(stdout, "{LISTENING} {port}");
    let _ = stdout.flush();
    // The window shows once the bridge listens: `window.check-update` by itself, as the application starts it.
    crate::check_update::start_timer(&core);
    // It ends when its input closes: a test that ends without quitting it, or is killed, leaves no core behind.
    let ending = Arc::clone(&shell);
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
        Shell::exit(&*ending);
    });
    let mut exited = shell.exited();
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                if let Ok((stream, _)) = accepted {
                    tokio::spawn(Arc::clone(&server).handle(stream));
                }
            }
            changed = exited.wait_for(|exited| *exited) => {
                let _ = changed;
                break;
            }
        }
    }
    ExitCode::SUCCESS
}
