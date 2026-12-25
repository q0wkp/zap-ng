// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Runs the test plugin in `tests/fixtures/probe` through the host. The plugin is built for
//! wasm32-wasip2 first; where that target isn't installed the tests say so and pass.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use instant::Instant;
use zap_ng_plugin::{
    ConfigPaths, HostDirs, HostServices, Manifest, Origin, OverMemoryLimit, Plugin, PluginHost,
    Run, RunState, Stopped,
};

/// What counts here as no sign of life, and how long a call that shows none is watched.
const PATIENCE: Duration = Duration::from_millis(300);
const LONG: Duration = Duration::from_millis(1000);
/// A stop takes effect at once: before this, on a machine that is busy too.
const AT_ONCE: Duration = Duration::from_secs(2);

/// Builds the test plugin once and returns its component, or `None` without the target.
#[allow(clippy::disallowed_methods, clippy::disallowed_types)]
fn probe_wasm() -> Option<&'static Path> {
    static WASM: OnceLock<Option<PathBuf>> = OnceLock::new();
    WASM.get_or_init(|| {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/probe");
        let target_dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("probe");
        let output = std::process::Command::new(env!("CARGO"))
            .args([
                "build",
                "--release",
                "--target",
                "wasm32-wasip2",
                "--target-dir",
            ])
            .arg(&target_dir)
            .current_dir(&fixture)
            .env_remove("CARGO_TARGET_DIR")
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .output()
            .expect("cargo should run");
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr.contains("wasm32-wasip2") && stderr.contains("not installed") {
                eprintln!("skipped: the target wasm32-wasip2 is not installed");
                return None;
            }
            panic!("building the test plugin failed:\n{stderr}");
        }
        Some(target_dir.join("wasm32-wasip2/release/probe.wasm"))
    })
    .as_deref()
}

#[derive(Default)]
struct Secrets {
    written: Mutex<Vec<(String, String)>>,
    /// How long the user takes to answer the keychain's question.
    answered_after: Mutex<Duration>,
}

impl HostServices for Secrets {
    fn read_secret(&self, service: &str, key: &str) -> Result<Option<String>, String> {
        let answered_after = *self.answered_after.lock().unwrap();
        std::thread::sleep(answered_after);
        Ok(Some(format!("{service}/{key}")))
    }

    fn write_secret(&self, key: &str, value: &str) -> Result<(), String> {
        self.written
            .lock()
            .unwrap()
            .push((key.to_owned(), value.to_owned()));
        Ok(())
    }

    fn copy_ssh_secret(&self, _: &str, _: &str) -> Result<bool, String> {
        panic!("nothing here copies a secret of an SSH host")
    }

    fn copy_ssh_passphrase(&self, _: &str, _: &str, _: &str) -> Result<bool, String> {
        panic!("nothing here copies a passphrase")
    }

    fn delete_ssh_passphrases(&self, _: &[String]) -> Result<(), String> {
        panic!("nothing here deletes a passphrase")
    }
}

struct Fixture {
    home: tempfile::TempDir,
    host: PluginHost,
    secrets: Arc<Secrets>,
    plugin: Plugin,
}

fn fixture(capabilities: &str) -> Option<Fixture> {
    fixture_with_placed(capabilities, |_| [])
}

/// The fixture with a home directory where what the manifest names is kept elsewhere.
fn fixture_with_placed<const N: usize>(
    capabilities: &str,
    placed: impl FnOnce(&Path) -> [(String, Option<PathBuf>); N],
) -> Option<Fixture> {
    let wasm = probe_wasm()?;
    let home = tempfile::tempdir().unwrap();
    let plugin_dir = home.path().join("plugins/probe");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::copy(wasm, plugin_dir.join("probe.wasm")).unwrap();
    let manifest = Manifest::parse(&format!(
        "id = \"probe\"\nname = \"Probe\"\nversion = \"1\"\napi = \"0.1\"\nwasm = \"probe.wasm\"\n\
         hooks = [\"echo\"]\n{capabilities}"
    ))
    .unwrap();
    let secrets = Arc::new(Secrets::default());
    let placed = placed(home.path());
    let host = PluginHost::new(
        HostDirs {
            home: home.path().to_owned(),
            work: home.path().join("work"),
            placed: placed.into(),
            config_files: ConfigPaths {
                settings: home.path().join("settings.toml"),
                zap_ng: home.path().join("zap-ng.toml"),
                ssh_profiles: home.path().join("ssh-profiles.toml"),
                ssh_manager: home.path().join("manager.toml"),
                imported_settings: home.path().join("old.toml"),
            },
        },
        secrets.clone(),
    )
    .unwrap();
    Some(Fixture {
        home,
        host,
        secrets,
        plugin: Plugin {
            manifest,
            dir: plugin_dir,
            origin: Origin::Bundled,
        },
    })
}

impl Fixture {
    fn call(&self, hook: &str, payload: &str) -> Result<String, String> {
        self.host
            .call(&self.plugin, hook, payload, "limit = 3\n", &Run::default())
            .map_err(|error| format!("{error:#}"))
    }
}

#[test]
fn a_call_gets_the_payload_and_the_plugins_config() {
    let Some(fixture) = fixture("") else { return };
    assert_eq!(fixture.call("echo", "hello").unwrap(), "hello|limit = 3\n");
    let error = fixture.call("nope", "").unwrap_err();
    assert!(
        error.contains("failed on nope: unknown hook nope"),
        "{error}"
    );
}

#[test]
fn a_plugin_reaches_its_working_directory_and_what_it_was_granted() {
    let Some(fixture) =
        fixture("[capabilities]\nread = [\".old\", \".absent\"]\nwrite = [\".new/data\"]\n")
    else {
        return;
    };
    let home = fixture.home.path();
    std::fs::create_dir(home.join(".old")).unwrap();
    std::fs::write(home.join(".old/settings.toml"), "old").unwrap();
    std::fs::write(home.join("private.txt"), "private").unwrap();

    // Its own working directory, kept between calls.
    fixture.call("write", "/work/state=kept").unwrap();
    assert_eq!(fixture.call("read", "/work/state").unwrap(), "kept");
    assert_eq!(
        std::fs::read_to_string(home.join("work/probe/state")).unwrap(),
        "kept"
    );

    // A directory granted for reading: read, but not written.
    assert_eq!(
        fixture.call("read", "/home/.old/settings.toml").unwrap(),
        "old"
    );
    fixture
        .call("write", "/home/.old/settings.toml=changed")
        .unwrap_err();
    assert_eq!(
        std::fs::read_to_string(home.join(".old/settings.toml")).unwrap(),
        "old"
    );

    // A directory granted for writing is created and written.
    fixture.call("write", "/home/.new/data/copied=new").unwrap();
    assert_eq!(
        std::fs::read_to_string(home.join(".new/data/copied")).unwrap(),
        "new"
    );

    // Nothing else of the home directory, nor of the machine, is there.
    fixture.call("read", "/home/private.txt").unwrap_err();
    fixture
        .call("read", "/home/.new/../private.txt")
        .unwrap_err();
    fixture.call("read", "/etc/hostname").unwrap_err();
    fixture.call("write", "/home/escaped=x").unwrap_err();
    assert!(!home.join("escaped").exists());
}

/// Tries every way a plugin has of changing a directory, on one granted for reading and, to see
/// that each way is one, on one granted for writing.
#[test]
fn a_directory_granted_for_reading_cannot_be_changed() {
    let Some(fixture) = fixture("[capabilities]\nread = [\".old\"]\nwrite = [\".new\"]\n") else {
        return;
    };
    let files = [
        "moved.toml",
        "removed.toml",
        "renamed.toml",
        "settings.toml",
    ];
    let epoch = std::time::SystemTime::UNIX_EPOCH;
    for granted in [".old", ".new"] {
        let granted = fixture.home.path().join(granted);
        std::fs::create_dir(&granted).unwrap();
        for file in files {
            std::fs::write(granted.join(file), "old").unwrap();
        }
    }
    fixture.call("write", "/work/mine=mine").unwrap();
    fixture.call("write", "/work/target=target").unwrap();
    let changes = |granted: &str| {
        [
            "write DIR/settings.toml=changed",
            "write DIR/written=new",
            "create DIR/created",
            "truncate DIR/settings.toml",
            "make-dir DIR/made",
            "hard-link DIR/settings.toml=DIR/linked",
            "rename DIR/renamed.toml=DIR/renamed",
            "remove DIR/removed.toml",
            "touch DIR/settings.toml",
            // Out of it into a directory where the plugin could then change the file.
            "hard-link DIR/settings.toml=/work/linked",
            "rename DIR/moved.toml=/work/moved",
            // Into it from such a directory.
            "hard-link /work/mine=DIR/mine",
            "rename /work/mine=DIR/moved",
            "rename /work/target=DIR/settings.toml",
        ]
        .join("\n")
        .replace("DIR", granted)
    };

    assert_eq!(
        fixture.call("each", &changes("/home/.old")).unwrap(),
        "",
        "these changed a directory granted for reading"
    );
    let old = fixture.home.path().join(".old");
    assert_eq!(fixture.call("list", "/home/.old").unwrap(), files.join(" "));
    assert_eq!(fixture.call("list", "/work").unwrap(), "mine target");
    for file in files {
        let file = old.join(file);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "old");
        assert_ne!(std::fs::metadata(&file).unwrap().modified().unwrap(), epoch);
    }

    let all = changes("/home/.new");
    assert_eq!(fixture.call("each", &all).unwrap(), all);
}

/// A symbolic link in a directory the plugin may write leads nowhere outside it, however the
/// link or the path that goes through it is written.
#[test]
fn a_link_does_not_lead_out_of_a_granted_directory() {
    let Some(fixture) = fixture("") else { return };
    let home = fixture.home.path();
    let private = home.join("private");
    let work = home.join("work/probe");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("mine"), "mine").unwrap();
    for directory in [&private, &work.join("inside")] {
        std::fs::create_dir(directory).unwrap();
        std::fs::write(directory.join("key"), "key").unwrap();
        std::fs::write(directory.join("other"), "other").unwrap();
    }
    let absolute = private.to_str().unwrap();
    for (name, target) in [
        ("inner", "inside"),
        ("up", "../../private"),
        ("up-slash", "../../private/"),
        ("up-dot", "../../private/."),
        ("absolute", absolute),
        ("absolute-slash", &format!("{absolute}/")),
        ("twice", "up-slash/"),
        ("file", "../../private/key"),
    ] {
        std::os::unix::fs::symlink(target, work.join(name)).unwrap();
    }
    let through = |path: &str| {
        [
            "list PATH",
            "read PATH/key",
            "write PATH/new=new",
            "make-dir PATH/made",
            "hard-link PATH/key=/work/linked",
            "hard-link /work/mine=PATH/mine",
            "rename /work/mine=PATH/moved",
            "rename PATH/key=/work/moved",
            "remove PATH/other",
        ]
        .join("\n")
        .replace("PATH", path)
    };

    let mut ways_out = vec![
        "read /work/file".to_owned(),
        "write /work/file=changed".to_owned(),
        "truncate /work/file".to_owned(),
    ];
    for link in [
        "up",
        "up-slash",
        "up-dot",
        "absolute",
        "absolute-slash",
        "twice",
    ] {
        for end in ["", "/", "/."] {
            ways_out.push(through(&format!("/work/{link}{end}")));
        }
        // Moves the directory the link leads to, not the link.
        ways_out.push(format!("rename /work/{link}/=/work/moved"));
    }
    assert_eq!(
        fixture.call("each", &ways_out.join("\n")).unwrap(),
        "",
        "these led out of the directory"
    );
    assert_eq!(std::fs::read_dir(&private).unwrap().count(), 2);
    for file in ["key", "other"] {
        assert_eq!(std::fs::read_to_string(private.join(file)).unwrap(), file);
    }

    // The same through a link that stays inside.
    let inside = through("/work/inner");
    assert_eq!(fixture.call("each", &inside).unwrap(), inside);
}

#[test]
#[allow(clippy::disallowed_types)]
fn a_plugin_has_no_network() {
    let Some(fixture) = fixture("") else { return };
    let tcp = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    tcp.set_nonblocking(true).unwrap();
    let udp = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    udp.set_nonblocking(true).unwrap();
    let tcp_address = tcp.local_addr().unwrap().to_string();
    let udp_address = udp.local_addr().unwrap().to_string();

    fixture.call("tcp-connect", &tcp_address).unwrap_err();
    fixture.call("tcp-listen", "127.0.0.1:0").unwrap_err();
    fixture.call("udp-send", &udp_address).unwrap_err();
    fixture.call("resolve", "localhost:80").unwrap_err();

    let waiting = std::io::ErrorKind::WouldBlock;
    assert_eq!(tcp.accept().unwrap_err().kind(), waiting);
    assert_eq!(udp.recv_from(&mut [0; 1]).unwrap_err().kind(), waiting);
}

#[test]
fn a_plugin_sees_nothing_of_the_applications_environment() {
    let Some(mut fixture) = fixture("") else {
        return;
    };
    fixture.plugin.origin = Origin::User;
    assert_eq!(
        fixture.call("environment", "").unwrap(),
        "HOME=/home args=0"
    );
    assert_eq!(fixture.call("stdin", "").unwrap(), "");

    // One that comes with the application also learns the user's name.
    fixture.plugin.origin = Origin::Bundled;
    let user = ["USER", "LOGNAME"]
        .iter()
        .find_map(|name| std::env::var(name).ok());
    let user = user.map_or(String::new(), |user| format!(" USER={user}"));
    assert_eq!(
        fixture.call("environment", "").unwrap(),
        format!("HOME=/home{user} args=0")
    );
}

#[test]
fn a_granted_directory_is_the_one_that_stands_for_it() {
    let Some(fixture) =
        fixture_with_placed("[capabilities]\nwrite = [\".new\", \".other\"]\n", |home| {
            [
                (".new".to_owned(), Some(home.join("elsewhere/new"))),
                (".other".to_owned(), None),
            ]
        })
    else {
        return;
    };
    let home = fixture.home.path();
    fixture.call("write", "/home/.new/copied=new").unwrap();
    assert_eq!(
        std::fs::read_to_string(home.join("elsewhere/new/copied")).unwrap(),
        "new"
    );
    // One this system has no use for is neither offered nor made.
    fixture
        .call("write", "/home/.other/copied=new")
        .unwrap_err();
    assert!(!home.join(".new").exists() && !home.join(".other").exists());
}

/// The application calls plugins from its background executor, whose threads are inside a Tokio
/// runtime; WASI's file system functions must still work there.
#[test]
fn a_call_from_inside_a_tokio_runtime_reaches_the_file_system() {
    let Some(fixture) = fixture("") else { return };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        fixture.call("write", "/work/state=kept").unwrap();
        assert_eq!(fixture.call("read", "/work/state").unwrap(), "kept");
    });
}

#[test]
fn the_keychain_needs_the_capability() {
    let Some(without) = fixture("") else { return };
    let error = without.call("secret", "value").unwrap_err();
    assert!(error.contains("secrets capability"), "{error}");
    assert!(without.secrets.written.lock().unwrap().is_empty());

    let with = fixture("[capabilities]\nsecrets = true\n").unwrap();
    assert_eq!(with.call("secret", "value").unwrap(), "old-service/key");
    assert_eq!(
        *with.secrets.written.lock().unwrap(),
        [("key".to_owned(), "value".to_owned())]
    );
}

#[test]
fn the_configuration_files_are_there_in_the_hooks_that_ask_for_them() {
    let Some(without) = fixture("") else { return };
    let error = without.call("config-file", "text").unwrap_err();
    assert!(
        error.contains("doesn't ask for the configuration files"),
        "{error}"
    );
    assert!(!without.home.path().join("settings.toml").exists());

    let mut with = fixture("").unwrap();
    with.plugin.manifest.capabilities.config_files = vec!["config-file".to_owned()];
    let home = with.home.path();
    std::fs::write(home.join("old.toml"), "old").unwrap();
    assert_eq!(with.call("config-file", "text").unwrap(), "old");
    assert_eq!(
        std::fs::read_to_string(home.join("settings.toml")).unwrap(),
        "text"
    );
    // The file of the other application is only read.
    with.call("config-file", "").unwrap_err();
    assert_eq!(
        std::fs::read_to_string(home.join("old.toml")).unwrap(),
        "old"
    );
}

impl Fixture {
    /// Makes a call on another thread while `watch` looks at it, and returns how it ended.
    fn call_watched(
        &self,
        hook: &str,
        payload: &str,
        watch: impl FnOnce(&Run),
    ) -> anyhow::Result<String> {
        let run = Run::with_patience(PATIENCE);
        std::thread::scope(|scope| {
            let call = scope.spawn(|| self.host.call(&self.plugin, hook, payload, "", &run));
            watch(&run);
            call.join().unwrap()
        })
    }
}

/// Waits until `run` is in `state`.
fn wait_for(run: &Run, state: RunState) {
    let started = Instant::now();
    while run.state() != state {
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "never {state:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A plugin that computes without end, and one that sleeps.
const HANGING: [(&str, &str); 2] = [("spin", ""), ("sleep", "600000")];

#[test]
fn a_plugin_that_hangs_is_stopped_at_once_when_asked() {
    let Some(fixture) = fixture("") else { return };
    for (hook, payload) in HANGING {
        let mut asked = None;
        let error = fixture
            .call_watched(hook, payload, |run| {
                // By itself it is never stopped.
                wait_for(run, RunState::NotResponding);
                std::thread::sleep(LONG);
                assert_eq!(run.state(), RunState::NotResponding);
                run.stop();
                asked = Some(Instant::now());
            })
            .unwrap_err();
        assert!(asked.unwrap().elapsed() < AT_ONCE, "{hook}");
        assert!(error.is::<Stopped>(), "{hook}: {error:#}");
        // The host still works afterwards.
        assert_eq!(fixture.call("echo", "again").unwrap(), "again|limit = 3\n");
    }
}

#[test]
fn a_plugin_goes_back_to_running_at_its_next_sign_of_life() {
    let Some(fixture) = fixture("") else { return };
    fixture
        .call_watched("sleep-log-sleep", "2000", |run| {
            for state in [
                RunState::Running,
                RunState::NotResponding,
                RunState::Running,
                RunState::NotResponding,
                RunState::Ended,
            ] {
                wait_for(run, state);
            }
        })
        .unwrap();
}

#[test]
fn every_call_of_the_host_is_a_sign_of_life() {
    let Some(fixture) = fixture("") else { return };
    // Files are reached through WASI, not through the host's own functions.
    let writes = ["write /work/state=kept", "sleep 200"].join("\n");
    let writes = vec![writes; 5].join("\n");
    fixture
        .call_watched("each", &writes, |run| {
            while run.state() != RunState::Ended {
                assert_eq!(run.state(), RunState::Running);
                std::thread::sleep(Duration::from_millis(5));
            }
        })
        .unwrap();
}

#[test]
fn a_line_in_the_log_is_a_sign_of_life() {
    let Some(fixture) = fixture("") else { return };
    let mut always_running = true;
    // Nothing else of the host is called in between.
    let error = fixture
        .call_watched("spin-log", "", |run| {
            let started = Instant::now();
            while started.elapsed() < LONG {
                always_running &= run.state() == RunState::Running;
                std::thread::sleep(Duration::from_millis(5));
            }
            run.stop();
        })
        .unwrap_err();
    assert!(always_running);
    assert!(error.is::<Stopped>(), "{error:#}");
}

#[test]
fn a_question_of_the_keychain_is_not_held_against_the_plugin() {
    let Some(fixture) = fixture("[capabilities]\nsecrets = true\n") else {
        return;
    };
    *fixture.secrets.answered_after.lock().unwrap() = LONG;
    let answer = fixture.call_watched("secret", "value", |run| {
        while run.state() != RunState::Ended {
            assert_ne!(run.state(), RunState::NotResponding);
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    assert_eq!(answer.unwrap(), "old-service/key");

    // Nor does a stop wait for the answer.
    *fixture.secrets.answered_after.lock().unwrap() = Duration::from_secs(10);
    let mut asked = None;
    let error = fixture
        .call_watched("secret", "value", |run| {
            while fixture.secrets.written.lock().unwrap().len() < 2 {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(PATIENCE);
            run.stop();
            asked = Some(Instant::now());
        })
        .unwrap_err();
    assert!(error.is::<Stopped>(), "{error:#}");
    assert!(asked.unwrap().elapsed() < AT_ONCE);
}

#[test]
fn a_stop_waits_for_what_belongs_together() {
    let mut fixture = match fixture("") {
        Some(fixture) => fixture,
        None => return,
    };
    let work = fixture.home.path().join("work/probe");
    let stop_while_held = |fixture: &Fixture| {
        let _ = std::fs::remove_file(work.join("held"));
        let error = fixture
            .call_watched("hold", "500", |run| {
                while !work.join("held").exists() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                run.stop();
            })
            .unwrap_err();
        assert!(error.is::<Stopped>(), "{error:#}");
    };
    // Only a plugin that is given the configuration files may have a stop wait.
    stop_while_held(&fixture);
    assert!(!work.join("written").exists());
    fixture.plugin.manifest.capabilities.config_files = vec!["hold".to_owned()];
    stop_while_held(&fixture);
    assert!(work.join("written").exists());
}

#[test]
fn a_plugin_over_its_memory_limit_is_stopped_with_that_reason() {
    let Some(fixture) = fixture("") else { return };
    let take = |megabytes: usize, limit: Option<usize>| {
        let run = Run::default();
        run.limit_memory(limit);
        let payload = megabytes.to_string();
        let result = fixture
            .host
            .call(&fixture.plugin, "take-memory", &payload, "", &run);
        (result, run.peak_memory())
    };
    // Without a limit it has what it asks for.
    let (result, peak) = take(200, None);
    assert_eq!(result.unwrap(), "200");
    assert!((200 << 20..300 << 20).contains(&peak), "{peak}");

    // Exactly what it needs is enough, and a byte less is not.
    let (result, same_peak) = take(200, Some(peak));
    assert_eq!(result.unwrap(), "200");
    assert_eq!(same_peak, peak);
    let (result, reached) = take(200, Some(peak - 1));
    let error = result.unwrap_err();
    assert!(error.is::<OverMemoryLimit>(), "{error:#}");
    assert!(reached < peak);

    // The host still works afterwards.
    assert_eq!(fixture.call("echo", "again").unwrap(), "again|limit = 3\n");
}

#[test]
fn a_plugin_over_its_memory_limit_finishes_what_must_be_done_whole() {
    let Some(mut fixture) = fixture("") else {
        return;
    };
    let written = fixture.home.path().join("work/probe/written");
    let go_over = |fixture: &Fixture| {
        let run = Run::default();
        run.limit_memory(Some(50 << 20));
        let error = fixture
            .host
            .call(&fixture.plugin, "hold-memory", "100", "", &run)
            .unwrap_err();
        assert!(error.is::<OverMemoryLimit>(), "{error:#}");
    };
    // Only a plugin that is given the configuration files may have a stop wait.
    go_over(&fixture);
    assert!(!written.exists());
    fixture.plugin.manifest.capabilities.config_files = vec!["hold-memory".to_owned()];
    go_over(&fixture);
    assert!(written.exists());
}

#[test]
fn a_plugin_file_that_was_replaced_is_noticed() {
    let Some(fixture) = fixture("") else { return };
    let wasm = fixture.plugin.wasm_path().unwrap();
    let replace = |content: &[u8]| {
        let modified = std::fs::metadata(&wasm).unwrap().modified().unwrap();
        std::fs::write(&wasm, content).unwrap();
        let file = std::fs::File::options().write(true).open(&wasm).unwrap();
        file.set_modified(modified).unwrap();
    };
    let content = std::fs::read(&wasm).unwrap();
    assert_eq!(fixture.call("echo", "one").unwrap(), "one|limit = 3\n");

    // Neither its size nor its time tells.
    replace(&vec![0; content.len()]);
    let error = fixture.call("echo", "two").unwrap_err();
    assert!(error.contains("can't load"), "{error}");

    replace(&content);
    assert_eq!(fixture.call("echo", "three").unwrap(), "three|limit = 3\n");
}

#[test]
fn a_plugin_that_traps_fails_its_own_call_only() {
    let Some(fixture) = fixture("") else { return };
    let run = Run::default();
    let error = fixture
        .host
        .call(&fixture.plugin, "trap", "", "", &run)
        .unwrap_err();
    assert!(format!("{error:#}").contains("trap"), "{error:#}");
    assert!(run.has_crashed());
    // It says why on its standard error.
    let lines = run.lines().to_string();
    assert!(lines.contains("the probe was asked to trap"), "{lines}");
    // The host still works afterwards.
    assert_eq!(fixture.call("echo", "again").unwrap(), "again|limit = 3\n");
}

#[test]
fn a_plugin_says_how_far_it_is() {
    let Some(fixture) = fixture("") else { return };
    let run = Run::default();
    let payload = "0 0 \n1 4 files\n3 4 files\n2 4 secrets";
    fixture
        .host
        .call(&fixture.plugin, "progress", payload, "", &run)
        .unwrap();
    let progress = run.progress().unwrap();
    assert_eq!(progress.fraction, Some(0.75));
    assert_eq!(progress.step, "secrets");
    assert!(!run.has_crashed());
}

#[test]
fn what_is_kept_of_a_call_holds_debug_lines_and_no_secret() {
    let Some(fixture) = fixture("[capabilities]\nsecrets = true\n") else {
        return;
    };
    let run = Run::default();
    let written = r#"{"openai": "sk-1234567890"}"#;
    fixture
        .host
        .call(&fixture.plugin, "leak", written, "", &run)
        .unwrap_err();
    let kept = format!("{}\n{:?}", run.lines(), run.progress());
    assert!(kept.contains("DEBUG   both are here"), "{kept}");
    assert!(kept.contains("that was all"), "{kept}");
    for secret in ["sk-1234567890", "old-service/key"] {
        assert!(!kept.contains(secret), "{kept}");
    }
}
