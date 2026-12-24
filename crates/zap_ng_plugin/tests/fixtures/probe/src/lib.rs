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
                let file = if payload.is_empty() { imported } else { host::ConfigFile::Settings };
                host::replace_config_files(&[(file, payload)])?;
                Ok(host::read_config_file(imported)?.unwrap_or_default())
            }
            "trap" => panic!("the probe was asked to trap"),
            "spin" => loop {
                std::hint::spin_loop();
            },
            other => Err(format!("unknown hook {other}")),
        }
    }
}

export!(Probe);
