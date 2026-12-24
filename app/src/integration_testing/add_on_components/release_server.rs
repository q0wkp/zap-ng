// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The releases the app and the hosts download from in a test: a web server on 127.0.0.1 that
//! publishes made-up files, signed with the test's own key, and that can fail the ways a
//! network does. How it answers is set apart for the app and for the hosts, whose `curl` or
//! `wget` it tells from the app by the name each gives itself.

use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use ::remote_server::setup::test_releases::{TestReleases, stand_in};
use zap_ng_components::{Component, Package, test_releases};

/// The release the app under test is taken to be made from, and the one before it.
pub const TAG: &str = "v2026.12.24.1";
pub const PREVIOUS_TAG: &str = "v2026.12.14.1";

const MEGABYTE: usize = 1024 * 1024;
/// How often a held answer looks whether it may go on.
const LOOK_EVERY: Duration = Duration::from_millis(20);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Answer {
    #[default]
    Files,
    /// The files, but of a package only this many percent, until the answer is another.
    HeldAt(usize),
    NotFound,
    /// The connection is closed without a word.
    HangUp,
    /// The connection stays open without a word.
    Silence,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Client {
    App,
    Host,
}

/// A request: who asked for which file.
pub type Request = (Client, String);

#[derive(Default)]
struct Releases {
    files: HashMap<String, Arc<Vec<u8>>>,
    to_app: Answer,
    to_hosts: Answer,
    /// How the app is answered about the files whose names start so, in place of `to_app`.
    to_app_about: HashMap<String, Answer>,
    requests: Vec<Request>,
}

struct Server {
    url: String,
    releases: Arc<Mutex<Releases>>,
}

static SERVER: OnceLock<Server> = OnceLock::new();

fn releases() -> MutexGuard<'static, Releases> {
    let server = SERVER.get().expect("the test's releases are served");
    server.releases.lock().expect("the test's releases")
}

/// Serves the releases and has the app take them for ZapNG's. Called before the app starts.
pub fn serve_releases() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("the server listens");
    let port = listener.local_addr().expect("the server's address").port();
    let releases = Arc::new(Mutex::new(Releases::default()));
    let served = releases.clone();
    std::thread::spawn(move || {
        for client in listener.incoming().flatten() {
            let releases = served.clone();
            // One that hangs up early is the client's business.
            std::thread::spawn(move || drop(answer(client, &releases)));
        }
    });
    let url = format!("http://127.0.0.1:{port}/releases");
    stand_in(TestReleases {
        url: url.clone(),
        tag: TAG,
        signing_public_key: test_releases::public_key(),
    });
    assert!(
        SERVER.set(Server { url, releases }).is_ok(),
        "a test serves its releases once"
    );
}

/// Publishes `contents` as `package` in the release `tag`.
pub fn publish(package: &Package, tag: &str, contents: Vec<u8>) {
    let files = test_releases::published(package, tag, contents, &test_releases::KEY);
    let mut releases = releases();
    for (url, contents) in files {
        releases.files.insert(url, Arc::new(contents));
    }
}

/// Publishes `package` in the release `tag` anew, with a signature that is not the releases'.
pub fn publish_badly_signed(package: &Package, tag: &str) {
    const ANOTHER_KEY: [u8; 32] = [8; 32];
    let url = package.download_url(tag);
    let contents = releases().files.get(&url).cloned().unwrap_or_default();
    let files = test_releases::published(package, tag, contents.to_vec(), &ANOTHER_KEY);
    let mut releases = releases();
    for (url, contents) in files {
        releases.files.insert(url, Arc::new(contents));
    }
}

/// Publishes made-up files of about a real one's size for every platform.
pub fn publish_made_up_files(tag: &str) {
    for (index, package) in Component::SshExtension.packages().enumerate() {
        publish(&package, tag, vec![index as u8; (41 - index) * MEGABYTE]);
    }
}

/// The files the release `tag` has for `package`, by URL.
pub fn published_files(package: &Package, tag: &str) -> Vec<(String, Arc<Vec<u8>>)> {
    let name = package.download_url(tag);
    releases()
        .files
        .iter()
        .filter(|(url, _)| url.starts_with(&name))
        .map(|(url, contents)| (url.clone(), contents.clone()))
        .collect()
}

/// Answers the app this way, whatever it asks for.
pub fn answer_app(answer: Answer) {
    let mut releases = releases();
    releases.to_app = answer;
    releases.to_app_about.clear();
}

/// Answers the app this way when it asks for a file of `package` in the release `tag`.
pub fn answer_app_about(package: &Package, tag: &str, answer: Answer) {
    let url = package.download_url(tag);
    let name = url.rsplit('/').next().unwrap_or(&url).to_owned();
    releases().to_app_about.insert(name, answer);
}

pub fn answer_hosts(answer: Answer) {
    releases().to_hosts = answer;
}

/// The requests since the test began, or since [`forget_requests`].
pub fn requests() -> Vec<Request> {
    releases().requests.clone()
}

pub fn forget_requests() {
    releases().requests.clear();
}

fn answer(mut client: TcpStream, releases: &Mutex<Releases>) -> std::io::Result<()> {
    let mut lines = BufReader::new(client.try_clone()?).lines();
    // The app may end what it began before it asked for anything.
    let Some(request) = lines.next().transpose()? else {
        return Ok(());
    };
    let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
    let mut asked_by = Client::Host;
    for line in lines {
        let line = line?;
        if line.is_empty() {
            break;
        }
        if line.eq_ignore_ascii_case("user-agent: ZapNG") {
            asked_by = Client::App;
        }
    }
    let how = || {
        let releases = releases.lock().expect("the test's releases");
        match asked_by {
            Client::App => releases
                .to_app_about
                .iter()
                .find(|(name, _)| {
                    path.rsplit('/')
                        .next()
                        .is_some_and(|p| p.starts_with(*name))
                })
                .map_or(releases.to_app, |(_, answer)| *answer),
            Client::Host => releases.to_hosts,
        }
    };
    let answer = how();
    let base = SERVER.get().map_or("", |server| &server.url);
    let file = {
        let mut releases = releases.lock().expect("the test's releases");
        let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
        releases.requests.push((asked_by, name));
        let url = base.replace("/releases", &path);
        releases.files.get(&url).cloned()
    };
    match answer {
        Answer::HangUp => return Ok(()),
        Answer::Silence => {
            while how() == Answer::Silence {
                std::thread::sleep(LOOK_EVERY);
            }
            return Ok(());
        }
        Answer::Files | Answer::HeldAt(_) | Answer::NotFound => {}
    }
    if path == "/releases/latest" {
        return write!(
            client,
            "HTTP/1.1 302 Found\r\nLocation: {base}/tag/{TAG}\r\nContent-Length: 0\r\n\
             Connection: close\r\n\r\n"
        );
    }
    let Some(file) = file.filter(|_| answer != Answer::NotFound) else {
        return write!(
            client,
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
    };
    write!(
        client,
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        file.len()
    )?;
    let held_at = match answer {
        Answer::HeldAt(percent) if file.len() > MEGABYTE => file.len() * percent / 100,
        _ => file.len(),
    };
    client.write_all(&file[..held_at])?;
    if held_at < file.len() {
        while matches!(how(), Answer::HeldAt(_)) {
            std::thread::sleep(LOOK_EVERY);
        }
        client.write_all(&file[held_at..])?;
    }
    Ok(())
}
