wit_bindgen::generate!({
    path: "../../../wit",
    world: "plugin",
});

use zap_ng::plugin::host;

struct Probe;

impl Guest for Probe {
    fn handle(hook: String, payload: String) -> Result<String, String> {
        match hook.as_str() {
            "echo" => {
                host::log(host::LogLevel::Info, &payload);
                Ok(format!("{payload}|{}", host::plugin_config()))
            }
            "read" => std::fs::read_to_string(&payload).map_err(|error| error.to_string()),
            "write" => {
                let (path, text) = payload.split_once('=').ok_or("expected path=text")?;
                std::fs::write(path, text).map_err(|error| error.to_string())?;
                Ok(String::new())
            }
            // Runs one hook a line, `<hook> <payload>`, and answers with the lines that worked.
            "each" => Ok(payload
                .lines()
                .filter(|line| {
                    let (hook, payload) = line.split_once(' ').unwrap_or((line, ""));
                    Self::handle(hook.to_owned(), payload.to_owned()).is_ok()
                })
                .collect::<Vec<_>>()
                .join("\n")),
            "create" => {
                let mut options = std::fs::OpenOptions::new();
                options.write(true).create_new(true);
                options.open(&payload).map_err(|error| error.to_string())?;
                Ok(String::new())
            }
            "truncate" => {
                let mut options = std::fs::OpenOptions::new();
                options.write(true).truncate(true);
                options.open(&payload).map_err(|error| error.to_string())?;
                Ok(String::new())
            }
            "make-dir" => std::fs::create_dir(&payload)
                .map(|()| String::new())
                .map_err(|error| error.to_string()),
            "remove" => std::fs::remove_file(&payload)
                .map(|()| String::new())
                .map_err(|error| error.to_string()),
            "touch" => {
                let file = std::fs::File::open(&payload).map_err(|error| error.to_string())?;
                file.set_modified(std::time::UNIX_EPOCH)
                    .map_err(|error| error.to_string())?;
                Ok(String::new())
            }
            "hard-link" | "rename" => {
                let (from, to) = payload.split_once('=').ok_or("expected from=to")?;
                let done = match hook.as_str() {
                    "rename" => std::fs::rename(from, to),
                    _ => std::fs::hard_link(from, to),
                };
                done.map(|()| String::new())
                    .map_err(|error| error.to_string())
            }
            "list" => {
                let mut names = Vec::new();
                for entry in std::fs::read_dir(&payload).map_err(|error| error.to_string())? {
                    let entry = entry.map_err(|error| error.to_string())?;
                    names.push(entry.file_name().to_string_lossy().into_owned());
                }
                names.sort();
                Ok(names.join(" "))
            }
            "environment" => {
                let mut variables: Vec<_> = std::env::vars()
                    .map(|(name, value)| format!("{name}={value}"))
                    .collect();
                variables.sort();
                Ok(format!(
                    "{} args={}",
                    variables.join(" "),
                    std::env::args().count()
                ))
            }
            "tcp-connect" => std::net::TcpStream::connect(&payload)
                .map(|_| String::new())
                .map_err(|error| error.to_string()),
            "tcp-listen" => std::net::TcpListener::bind(&payload)
                .map(|_| String::new())
                .map_err(|error| error.to_string()),
            "udp-send" => std::net::UdpSocket::bind("127.0.0.1:0")
                .and_then(|socket| socket.send_to(b"x", &payload))
                .map(|_| String::new())
                .map_err(|error| error.to_string()),
            "resolve" => {
                use std::net::ToSocketAddrs as _;
                let mut found = payload
                    .to_socket_addrs()
                    .map_err(|error| error.to_string())?;
                Ok(found
                    .next()
                    .map(|address| address.to_string())
                    .unwrap_or_default())
            }
            "stdin" => {
                let mut text = String::new();
                std::io::Read::read_to_string(&mut std::io::stdin(), &mut text)
                    .map_err(|error| error.to_string())?;
                Ok(text)
            }
            "secret" => {
                host::write_secret("key", &payload)?;
                Ok(host::read_secret("old-service", "key")?.unwrap_or_default())
            }
            // Writes the settings, or with no text the other application's, which it answers with.
            "config-file" => {
                let imported = host::ConfigFile::ImportedSettings;
                let file = if payload.is_empty() {
                    imported
                } else {
                    host::ConfigFile::Settings
                };
                host::replace_config_files(&[(file, payload)])?;
                Ok(host::read_config_file(imported)?.unwrap_or_default())
            }
            // Says, a line each, that it is at a step: `<done> <total> <step>`.
            "progress" => {
                for line in payload.lines() {
                    let mut words = line.splitn(3, ' ');
                    let mut number = || words.next()?.parse().ok();
                    let (done, total) = number().zip(number()).ok_or("expected two numbers")?;
                    host::progress(done, total, words.next().unwrap_or_default());
                }
                Ok(String::new())
            }
            // Writes secrets wherever it can.
            "leak" => {
                eprintln!("about to write {payload}");
                host::write_secret("key", &payload)?;
                let read = host::read_secret("old-service", "key")?.unwrap_or_default();
                host::log(host::LogLevel::Debug, "both are here");
                for secret in [payload, read] {
                    host::log(host::LogLevel::Debug, &format!("it is {secret}"));
                    host::progress(1, 2, &secret);
                    eprint!("{secret}");
                }
                panic!("that was all")
            }
            "trap" => panic!("the probe was asked to trap"),
            "spin" => loop {
                std::hint::spin_loop();
            },
            // Computes without end too, and says so all the time.
            "spin-log" => loop {
                for _ in 0..1_000_000 {
                    std::hint::spin_loop();
                }
                host::log(host::LogLevel::Info, "still here");
            },
            // Gets some way, and then no further.
            "hang" => {
                for done in 0..3 {
                    host::progress(done, 8, "themes");
                    let line = format!("reading ~/themes/{done}.yaml");
                    host::log(host::LogLevel::Debug, &line);
                }
                host::log(host::LogLevel::Warn, "~/themes/2.yaml is a link to itself");
                loop {
                    std::hint::spin_loop();
                }
            }
            // Each of these takes a number of milliseconds.
            "sleep" => {
                std::thread::sleep(milliseconds(&payload)?);
                Ok(String::new())
            }
            "sleep-log-sleep" => {
                std::thread::sleep(milliseconds(&payload)?);
                host::log(host::LogLevel::Info, "still here");
                std::thread::sleep(milliseconds(&payload)?);
                Ok(String::new())
            }
            // Has this many megabytes of memory, or 300, in pieces, and answers with how many.
            "take-memory" => {
                let megabytes = if payload.is_empty() { "300" } else { &payload };
                let megabytes = megabytes.parse().map_err(|_| "expected megabytes")?;
                Ok(take_memory(megabytes).to_string())
            }
            // Goes over a memory limit in the middle of what a stop waits for.
            "hold-memory" => {
                host::hold_stop(true);
                take_memory(payload.parse().map_err(|_| "expected megabytes")?);
                std::fs::write("/work/written", "").map_err(|error| error.to_string())?;
                host::hold_stop(false);
                std::thread::sleep(milliseconds("60000")?);
                Ok(String::new())
            }
            // What the application calls by itself before its window opens.
            "migrate" => Self::handle("sleep-log-sleep".to_owned(), String::new()),
            // Writes a file that a stop waits for, some time after it said so.
            "hold" => {
                host::hold_stop(true);
                std::fs::write("/work/held", "").map_err(|error| error.to_string())?;
                std::thread::sleep(milliseconds(&payload)?);
                std::fs::write("/work/written", "").map_err(|error| error.to_string())?;
                host::hold_stop(false);
                std::thread::sleep(milliseconds("60000")?);
                Ok(String::new())
            }
            other => Err(format!("unknown hook {other}")),
        }
    }
}

/// Takes this many megabytes, writes to them and returns how many it had.
fn take_memory(megabytes: usize) -> usize {
    let pieces: Vec<Vec<u8>> = (0..megabytes)
        .map(|piece| vec![piece as u8 | 1; 1 << 20])
        .collect();
    std::hint::black_box(&pieces).len()
}

/// The time `text` gives; without one, longer than a plugin may be silent in the application.
fn milliseconds(text: &str) -> Result<std::time::Duration, String> {
    let text = if text.is_empty() { "40000" } else { text };
    let milliseconds = text.parse().map_err(|_| "expected milliseconds")?;
    Ok(std::time::Duration::from_millis(milliseconds))
}

export!(Probe);
