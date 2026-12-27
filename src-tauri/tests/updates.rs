//! Automatic updates, against a release server on 127.0.0.1 that answers as GitHub does. The last
//! part replaces a stand-in program in a temporary folder. No real installer runs.

#![allow(clippy::unwrap_used)]

mod support;

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};
use support::{Events, TestApp, invoke_from, start};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};
use wtfsonos_app::updates::{
    self, Host, Pace, Source,
    trial::{self, Objection, Plan},
};
use wtfsonos_core::{
    Error, Result,
    store::{Document, Store},
    types::{Settings, Theme},
};

// Public test data of tauri-plugin-updater: the key, and a signature of `test` for version 2.0.0.
const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEE0OUVGNDc0NkZBNkU2RDcKUldUWDVxWnZkUFNlcERHV2cyYno4bjZBclFuQk13Z1FLMWdlVm9zb3JjYkx6Y3VuRCtLSitjWWU=";
const PACKAGE: &[u8] = b"test";
const SIGNED: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUWDVxWnZkUFNlcFBGMnpzanZQL0wvVFF0QkxSbldSdmFxKzRvbUsxVUV1Z3RRcC9VU3JHaUkxdjc2MnNEeTNpZDNhb3I3YlJDOUVUeWVvdDZsTUhIcldvWjVoalVNMVFjPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzkxNjQ5MDUxCWZpbGU6cGF5bG9hZAl2ZXJzaW9uOjIuMC4wCkREcTJDTE9FbDVjUW1DMmVKUkhsblpQVlZpT1pzdTFDanBQS1FvZWk0QS9YQmZrRHFHTzBCK1FNcmNySGdFUTVxVjNtbmU3NXRkRldoSnBxVVhoOUFBPT0=";

// Public test data of minisign: another key, and a signature of `test` that names no version.
const OTHER_PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXkgRTc2MjBGMTg0MkI0RTgxRgpSV1FmNkxSQ0dBOWk1M21sWWVjTzRJelQ1MVRHUHB2V3VjTlNDaDFDQk0wUVRhTG43M1k3R0ZPMw==";
const SIGNED_WITHOUT_VERSION: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIG1pbmlzaWduIHNlY3JldCBrZXkKUlVRZjZMUkNHQTlpNTU5cjNnN1YxcU55SkRBcEdpcDhNZnFjYWRJZ1Q5Q3VoVjNFTWhIb04xbUdUa1VpZEYvejdTcmxRZ1hkeThvZmpiN2JOSkp5bERPb2NyQ284S0x6WndvPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNjMzNzAwODM1CWZpbGU6dGVzdAlwcmVoYXNoZWQKd0xNRGp5OUZMQXV4WjNxNE5sRXZrZ3R5aHJyMGd0VHU2S0M0S0JKZElUYmJPZUFpMXpCSVlvMHY0aVRndDhqSnBJaWRSSm5wOTRBQlFrSkFnQW9vQlE9PQ==";

#[derive(Clone)]
struct Published {
    version: &'static str,
    prerelease: bool,
    signature: String,
    package: Vec<u8>,
    /// Where the manifest says the installer is, instead of beside itself.
    elsewhere: Option<String>,
}

fn release(version: &'static str) -> Published {
    Published {
        version,
        prerelease: false,
        signature: SIGNED.to_owned(),
        package: PACKAGE.to_vec(),
        elsewhere: None,
    }
}

/// The releases of a repository, newest first.
struct ReleaseServer {
    address: String,
    requests: Arc<Mutex<Vec<String>>>,
    releases: Arc<Mutex<Vec<Published>>>,
}

impl ReleaseServer {
    async fn start(releases: Vec<Published>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = Self {
            address: format!("http://{}/owner/app", listener.local_addr().unwrap()),
            requests: Arc::default(),
            releases: Arc::new(Mutex::new(releases)),
        };
        let (address, requests, releases) =
            (server.address.clone(), server.requests.clone(), server.releases.clone());
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let (address, requests, releases) =
                    (address.clone(), requests.clone(), releases.clone());
                tokio::spawn(async move {
                    let _ = answer(stream, &address, &requests, &releases).await;
                });
            }
        });
        server
    }

    fn source(&self) -> Source {
        Source { repository: self.address.clone(), public_key: PUBLIC_KEY.to_owned() }
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

async fn answer(
    mut stream: TcpStream,
    address: &str,
    requests: &Mutex<Vec<String>>,
    releases: &Mutex<Vec<Published>>,
) -> std::io::Result<()> {
    let mut head = String::new();
    let mut reader = BufReader::new((&mut stream).take(16_384));
    while !head.ends_with("\r\n\r\n") && reader.read_line(&mut head).await? > 0 {}
    let path = head.split(' ').nth(1).unwrap().strip_prefix("/owner/app").unwrap().to_owned();
    requests.lock().unwrap().push(path.clone());
    let releases = releases.lock().unwrap().clone();

    let (status, more, body) = if path == "/releases/latest/download/latest.json" {
        // GitHub sends this address on to the newest release that is not a pre-release.
        match releases.iter().find(|release| !release.prerelease) {
            Some(Published { version, .. }) => {
                let to =
                    format!("Location: {address}/releases/download/v{version}/latest.json\r\n");
                ("302 Found", to, Vec::new())
            }
            None => ("404 Not Found", String::new(), Vec::new()),
        }
    } else {
        let mut parts = path.strip_prefix("/releases/download/v").unwrap().split('/');
        let (version, file) = (parts.next().unwrap(), parts.next().unwrap());
        let release = releases.iter().find(|release| release.version == version).unwrap();
        let folder = format!("{address}/releases/download/v{version}");
        let url = release.elsewhere.clone().unwrap_or(format!("{folder}/app-setup.exe"));
        let body = match file {
            "latest.json" => json!({
                "version": version,
                "platforms": { "windows-x86_64": { "url": url, "signature": release.signature } },
            })
            .to_string()
            .into_bytes(),
            _ => release.package.clone(),
        };
        ("200 OK", String::new(), body)
    };
    let head = format!(
        "HTTP/1.1 {status}\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(&body).await?;
    stream.shutdown().await
}

/// A copy made by the installer that nobody uses, unless a test says otherwise.
#[derive(Default)]
struct FakeHost {
    from_source: bool,
    refuses: bool,
    window: AtomicBool,
    assistant: AtomicBool,
    installed: Mutex<Vec<(String, Vec<u8>)>>,
}

impl Host for FakeHost {
    fn updates_itself(&self) -> bool {
        !self.from_source
    }
    fn window_open(&self) -> bool {
        self.window.load(Ordering::SeqCst)
    }
    fn assistant_connected(&self) -> bool {
        self.assistant.load(Ordering::SeqCst)
    }
    fn install(&self, version: &str, package: &[u8]) -> Result<()> {
        if self.refuses {
            return Err(Error::System("the disk is full".to_owned()));
        }
        self.installed.lock().unwrap().push((version.to_owned(), package.to_vec()));
        Ok(())
    }
}

impl FakeHost {
    fn installed(&self) -> Vec<(String, Vec<u8>)> {
        self.installed.lock().unwrap().clone()
    }
}

const FAST: Pace = Pace {
    look: Duration::from_millis(20),
    check: Duration::from_secs(600),
    retry: Duration::from_secs(600),
    idle: Duration::from_millis(60),
};

/// The app with updates running.
struct Updating {
    app: TestApp,
    host: Arc<FakeHost>,
    server: ReleaseServer,
    told: Events,
}

async fn updating(
    releases: Vec<Published>,
    host: FakeHost,
    prepare: impl Fn(&TestApp),
) -> Updating {
    updating_at(FAST, releases, host, prepare).await
}

async fn updating_at(
    pace: Pace,
    releases: Vec<Published>,
    host: FakeHost,
    prepare: impl Fn(&TestApp),
) -> Updating {
    let (app, server, host) = (start().await, ReleaseServer::start(releases).await, Arc::new(host));
    prepare(&app);
    let told = app.events("update-changed");
    tokio::spawn(updates::run(app.handle().clone(), host.clone(), server.source(), pace));
    Updating { app, host, server, told }
}

impl Updating {
    fn until(&self, kind: &str) -> Value {
        self.told.next(|status| status["state"]["kind"] == kind)
    }
}

/// Long enough for many rounds of [`FAST`].
async fn a_while() {
    tokio::time::sleep(Duration::from_millis(400)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newer_version_is_installed_when_nobody_uses_the_app() {
    let test =
        updating(vec![release("2.0.0"), release("0.0.1")], FakeHost::default(), |_| {}).await;
    test.until("waiting");
    let status = test.until("installing");
    assert_eq!(
        status,
        json!({ "state": { "kind": "installing", "version": "2.0.0" }, "problem": null })
    );
    a_while().await;
    assert_eq!(test.host.installed(), [("2.0.0".to_owned(), PACKAGE.to_vec())]);
    assert_eq!(
        test.server.requests(),
        [
            "/releases/latest/download/latest.json",
            "/releases/download/v2.0.0/latest.json",
            "/releases/download/v2.0.0/app-setup.exe",
        ]
    );
    assert_eq!(test.app.invoke("get_update_status", json!({})).unwrap(), status);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_or_equal_version_changes_nothing() {
    for version in ["0.0.1", env!("CARGO_PKG_VERSION")] {
        let test = updating(vec![release(version)], FakeHost::default(), |_| {}).await;
        test.until("current");
        a_while().await;
        assert_eq!((test.host.installed().len(), test.server.requests().len()), (0, 2));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pre_release_is_never_taken() {
    let beta = Published { prerelease: true, ..release("3.0.0-beta.1") };
    let test = updating(vec![beta, release("0.0.1")], FakeHost::default(), |_| {}).await;
    test.until("current");
    // Not even when it was published as a full release by mistake.
    let test = updating(vec![release("3.0.0-beta.1")], FakeHost::default(), |_| {}).await;
    test.until("current");
    a_while().await;
    assert_eq!((test.host.installed().len(), test.server.requests().len()), (0, 2));
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_release_the_app_says_that_it_could_not_find_out() {
    let test = updating(vec![], FakeHost::default(), |_| {}).await;
    let status = test.told.next(|status| status["problem"] != Value::Null);
    assert_eq!(status["state"]["kind"], "unknown");
    assert!(status["problem"].as_str().unwrap().contains("could not find out"), "{status}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_package_with_a_wrong_signature_is_never_installed() {
    let changed = Published { package: b"changed".to_vec(), ..release("2.0.0") };
    // A right signature, but of version 2.0.0: an old release offered as a new one.
    let renamed = release("2.0.1");
    let garbage = Published { signature: "bm90IGEgc2lnbmF0dXJl".to_owned(), ..release("2.0.0") };
    let missing = Published { signature: String::new(), ..release("2.0.0") };
    for bad in [changed, renamed, garbage, missing] {
        let test = updating(vec![bad], FakeHost::default(), |_| {}).await;
        let status = test.told.next(|status| status["problem"] != Value::Null);
        assert!(status["problem"].as_str().unwrap().contains("signature is not right"), "{status}");
        a_while().await;
        assert_eq!(test.host.installed(), []);
        assert_eq!(test.server.requests().len(), 3, "it is not fetched again at once");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_signature_that_names_no_version_is_refused() {
    let release = Published { signature: SIGNED_WITHOUT_VERSION.to_owned(), ..release("2.0.0") };
    let server = ReleaseServer::start(vec![release]).await;
    let source = Source { public_key: OTHER_PUBLIC_KEY.to_owned(), ..server.source() };
    let (app, host) = (start().await, Arc::new(FakeHost::default()));
    let told = app.events("update-changed");
    tokio::spawn(updates::run(app.handle().clone(), host.clone(), source, FAST));
    let status = told.next(|status| status["problem"] != Value::Null);
    assert!(status["problem"].as_str().unwrap().contains("signature is not right"), "{status}");
    assert_eq!(host.installed(), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_installer_outside_the_release_is_not_even_fetched() {
    let server = ReleaseServer::start(vec![release("2.0.0")]).await;
    let elsewhere = Some(format!("{}/releases/download/v2.0.0/app-setup.exe", server.address));
    let test =
        updating(vec![Published { elsewhere, ..release("2.0.0") }], FakeHost::default(), |_| {})
            .await;
    let status = test.told.next(|status| status["problem"] != Value::Null);
    assert!(status["problem"].as_str().unwrap().contains("not a release of this project"));
    a_while().await;
    assert_eq!((test.host.installed().len(), server.requests().len()), (0, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn switched_off_there_is_no_update_traffic() {
    let off = |app: &TestApp| drop(app.change("automaticUpdates", json!(false)).unwrap());
    let test = updating(vec![release("2.0.0")], FakeHost::default(), off).await;
    test.until("off");
    a_while().await;
    assert_eq!(test.server.requests(), Vec::<String>::new());

    test.app.change("automaticUpdates", json!(true)).unwrap();
    test.until("installing");
}

#[tokio::test(flavor = "multi_thread")]
async fn switching_off_stops_what_was_found() {
    let host = FakeHost { window: true.into(), ..Default::default() };
    let pace = Pace { check: Duration::from_millis(50), ..FAST };
    let test = updating_at(pace, vec![release("2.0.0")], host, |_| {}).await;
    test.until("waiting");
    a_while().await;
    assert!(test.server.requests().len() > 2, "it looks again and again");
    test.app.change("automaticUpdates", json!(false)).unwrap();
    test.until("off");
    let before = test.server.requests();
    test.host.window.store(false, Ordering::SeqCst);
    a_while().await;
    assert_eq!((test.server.requests(), test.host.installed().len()), (before, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_that_cannot_be_read_do_not_count_as_a_yes() {
    let damage = |app: &TestApp| {
        fs::create_dir_all(app.store.folder()).unwrap();
        fs::write(app.store.folder().join(Settings::FILE), "{").unwrap();
    };
    let test = updating(vec![release("2.0.0")], FakeHost::default(), damage).await;
    test.until("off");
    a_while().await;
    assert_eq!(test.server.requests(), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_waits_for_windows_pc_sound_and_assistants() {
    let host = FakeHost { window: true.into(), assistant: true.into(), ..Default::default() };
    let test = updating(vec![release("2.0.0")], host, |app| {
        let room = app.fake.room(wtfsonos_fake::rooms::WORKSHOP);
        app.invoke("send_pc_sound", json!({ "room": room, "onlyThisRoom": false })).unwrap();
    })
    .await;
    test.until("waiting");
    let waits = async || {
        a_while().await;
        assert_eq!(test.host.installed(), []);
        assert_eq!(test.server.requests().len(), 2, "nothing is downloaded before it is needed");
    };
    waits().await;
    test.host.window.store(false, Ordering::SeqCst);
    waits().await;
    test.host.assistant.store(false, Ordering::SeqCst);
    waits().await;
    test.app.invoke("stop_pc_sound", json!({})).unwrap();
    test.until("installing");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_short_break_is_not_idle() {
    let host = FakeHost { window: true.into(), ..Default::default() };
    let pace = Pace { idle: Duration::from_millis(1500), ..FAST };
    let test = updating_at(pace, vec![release("2.0.0")], host, |_| {}).await;
    test.until("waiting");
    for _ in 0..4 {
        test.host.window.store(false, Ordering::SeqCst);
        a_while().await;
        test.host.window.store(true, Ordering::SeqCst);
        a_while().await;
    }
    assert_eq!(test.host.installed(), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_run_from_source_is_only_told() {
    let host = FakeHost { from_source: true, ..Default::default() };
    let test = updating(vec![release("2.0.0")], host, |_| {}).await;
    assert_eq!(test.until("available")["state"]["version"], "2.0.0");
    a_while().await;
    assert_eq!((test.host.installed().len(), test.server.requests().len()), (0, 2));

    test.app.invoke("open_external_page", json!({ "page": "newestRelease" })).unwrap();
    let opened = test.app.desktop.take_calls().pop().unwrap();
    assert!(opened.ends_with("/releases/latest"), "{opened}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_installation_that_cannot_begin_is_told_and_not_repeated_at_once() {
    let host = FakeHost { refuses: true, ..Default::default() };
    let test = updating(vec![release("2.0.0")], host, |_| {}).await;
    let status = test.told.next(|status| status["problem"] != Value::Null);
    assert!(status["problem"].as_str().unwrap().contains("the disk is full"), "{status}");
    a_while().await;
    assert_eq!(test.server.requests().len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_version_that_failed_here_is_left_alone_until_the_next_one() {
    let failed = |app: &TestApp| {
        fs::create_dir_all(app.store.folder()).unwrap();
        let note = r#"{"version":1,"failedVersion":"2.0.0"}"#;
        fs::write(app.store.folder().join("updates.json"), note).unwrap();
    };
    let test = updating(vec![release("2.0.0")], FakeHost::default(), failed).await;
    let status = test.until("available");
    assert!(status["problem"].as_str().unwrap().contains("Version 2.0.0 did not work"), "{status}");
    a_while().await;
    assert_eq!((test.host.installed().len(), test.server.requests().len()), (0, 2));

    let test = updating(vec![release("2.0.1")], FakeHost::default(), failed).await;
    assert_eq!(
        test.until("waiting"),
        json!({ "state": { "kind": "waiting", "version": "2.0.1" }, "problem": null })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_installer_that_failed_is_tried_again_later_and_not_for_ever() {
    let failed = |times: u32, seconds_ago: u64| {
        move |app: &TestApp| {
            fs::create_dir_all(app.store.folder()).unwrap();
            let last =
                SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() - seconds_ago;
            let note = json!({
                "version": 1,
                "failedVersion": (times >= 3).then_some("2.0.0"),
                "failedInstaller": { "version": "2.0.0", "times": times, "last": last },
            });
            fs::write(app.store.folder().join("updates.json"), note.to_string()).unwrap();
        }
    };
    let test = updating(vec![release("2.0.0")], FakeHost::default(), failed(1, 0)).await;
    let status = test.until("waiting");
    assert!(status["problem"].as_str().unwrap().contains("tries again"), "{status}");
    a_while().await;
    assert_eq!(test.host.installed(), []);

    let long_ago = FAST.check.as_secs() + 1;
    let test = updating(vec![release("2.0.0")], FakeHost::default(), failed(2, long_ago)).await;
    assert_eq!(test.until("installing")["problem"], Value::Null);

    let test = updating(vec![release("2.0.0")], FakeHost::default(), failed(3, long_ago)).await;
    let status = test.until("available");
    assert!(status["problem"].as_str().unwrap().contains("could not be installed"), "{status}");
    a_while().await;
    assert_eq!(test.host.installed(), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_window_can_use_the_updater_itself() {
    let app = start().await;
    for window in [&app.main, &app.mini] {
        for command in ["check", "download", "install", "download_and_install"] {
            let error = invoke_from(window, &format!("plugin:updater|{command}"), json!({}));
            assert!(error.unwrap_err().to_string().contains("not allowed"), "{command}");
        }
    }
    invoke_from(&app.mini, "get_update_status", json!({})).unwrap_err();
}

/// An installed stand-in for version 0.1.0 of the program, and the guard that replaces it.
struct Installed {
    folder: tempfile::TempDir,
    plan: Plan,
    key: String,
}

impl Drop for Installed {
    fn drop(&mut self) {
        let _ = windows_registry::CURRENT_USER.remove_tree(&self.key);
    }
}

const OLD: &str = env!("CARGO_PKG_VERSION");
const NEW: &str = "2.0.0";

/// `examples/stand_in.rs`, which `cargo test` builds, with what it shall do.
fn stand_in(act: &Value) -> Vec<u8> {
    let test = std::env::current_exe().unwrap();
    let program = test.parent().unwrap().parent().unwrap().join("examples").join("stand_in.exe");
    let mut program = fs::read(program).expect("run the tests of the whole package once");
    program.extend(format!("STAND-IN:{act}").as_bytes());
    program
}

impl Installed {
    fn new(name: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        // As in the folder of a Windows user with a space and an accent in the name.
        let at = |name: &str| folder.path().join("Zoë Q").join(name);
        for name in ["app", "data"] {
            fs::create_dir_all(at(name)).unwrap();
        }
        let key = format!(r"Software\wtfsonos-test-updates-{name}-{}", std::process::id());
        let registered = windows_registry::CURRENT_USER.create(&key).unwrap();
        registered.set_string("DisplayVersion", NEW).unwrap();
        let plan = Plan {
            version: NEW.to_owned(),
            program: at("app").join("wtfsonos.exe"),
            data: at("data"),
            registered_at: key.clone(),
            seconds_to_start: 5,
        };
        let installed = Self { folder, plan, key };
        fs::write(&installed.plan.program, installed.program(OLD, &[], 0)).unwrap();
        fs::write(installed.beside("uninstall.exe"), "old uninstaller").unwrap();
        installed
            .store()
            .update::<Settings>(|settings| {
                settings.theme = Theme::Dark;
                Ok(())
            })
            .unwrap();
        installed
    }

    fn at(&self, name: &str) -> PathBuf {
        self.folder.path().join("Zoë Q").join(name)
    }
    fn beside(&self, name: &str) -> PathBuf {
        self.plan.program.with_file_name(name)
    }
    fn updates(&self) -> PathBuf {
        self.at("updates")
    }
    fn store(&self) -> Store {
        Store::new(&self.plan.data)
    }
    fn starts(&self) -> String {
        fs::read_to_string(self.at("starts.txt")).unwrap_or_default()
    }
    fn registered(&self) -> String {
        let key = windows_registry::CURRENT_USER.open(&self.key).unwrap();
        key.get_string("DisplayVersion").unwrap()
    }

    fn program(&self, version: &str, writes: &[(PathBuf, &str)], stays_ms: u64) -> Vec<u8> {
        stand_in(&json!({
            "act": "run", "version": version, "starts": self.at("starts.txt"),
            "writes": writes, "stays_ms": stays_ms,
        }))
    }

    fn installer(&self, new: &[u8]) -> Vec<u8> {
        fs::write(self.at("new.exe"), new).unwrap();
        stand_in(&json!({ "act": "install", "from": self.at("new.exe"), "to": self.plan.program }))
    }

    /// What the app does before it ends, and then the guard, until it ends.
    fn update(&self, package: &[u8]) -> Duration {
        let started = Instant::now();
        trial::prepare(&self.updates(), &self.plan, package).unwrap();
        // The guard is a copy of the running program, which here is the test.
        let guard = self.updates().join("wtfsonos-update.exe");
        fs::copy(env!("CARGO_BIN_EXE_wtfsonos"), &guard).unwrap();
        assert!(Command::new(&guard).arg(trial::ARGUMENT).status().unwrap().success());
        started.elapsed()
    }

    fn objection(&self) -> Option<Objection> {
        trial::objection(&self.store(), NEW, Duration::from_secs(3600))
    }

    /// The new version was started and did not work, so the old one is back.
    fn is_refused(&self) {
        self.is_back();
        assert_eq!(self.objection(), Some(Objection::DidNotStart));
    }

    /// The old version was started again, with everything it had.
    fn is_back(&self) {
        self.is_back_for_the(1);
    }

    fn is_back_for_the(&self, times: usize) {
        let old = self.program(OLD, &[], 0);
        assert!(fs::read(&self.plan.program).unwrap() == old, "the old program is back");
        assert_eq!(fs::read(self.beside("uninstall.exe")).unwrap(), b"old uninstaller");
        assert_eq!(self.registered(), OLD);
        assert_eq!(self.store().read::<Settings>().unwrap().theme, Theme::Dark);
        // It is started last, and writes that down itself.
        let started = Instant::now();
        let start = format!("{OLD} --minimized\n");
        while self.starts().matches(&start).count() != times {
            assert!(started.elapsed() < Duration::from_secs(10), "{}", self.starts());
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn sign(installed: &Installed) -> (PathBuf, &'static str) {
    (installed.updates().join("started"), NEW)
}

#[test]
fn a_new_version_that_starts_stays() {
    let installed = Installed::new("starts");
    let new = installed.program(NEW, &[sign(&installed)], 1_000);
    installed.update(&installed.installer(&new));
    assert!(fs::read(&installed.plan.program).unwrap() == new);
    assert_eq!(installed.starts(), format!("{NEW} --minimized\n"));
    assert_eq!(installed.registered(), NEW);
    assert_eq!(installed.store().read::<Settings>().unwrap().theme, Theme::Dark);
    assert_eq!(installed.objection(), None);
    // The new version tidies up a little later.
    trial::clean_up(&installed.updates());
    assert!(!installed.updates().exists());
}

#[test]
fn a_new_version_that_ends_at_once_is_taken_back() {
    let mut installed = Installed::new("ends");
    installed.plan.seconds_to_start = 60;
    // It leaves settings behind that this version cannot read.
    let settings = installed.plan.data.join(Settings::FILE);
    let new = installed.program(NEW, &[(settings, r#"{"version":99}"#)], 0);
    let took = installed.update(&installed.installer(&new));
    assert!(
        took < Duration::from_secs(30),
        "it does not wait for a program that is gone: {took:?}"
    );
    installed.is_refused();
    assert_eq!(installed.starts(), format!("{NEW} --minimized\n{OLD} --minimized\n"));
}

#[test]
fn a_new_version_that_hangs_is_ended_and_taken_back() {
    let installed = Installed::new("hangs");
    let new = installed.program(NEW, &[], 60_000);
    installed.update(&installed.installer(&new));
    installed.is_refused();
    assert_eq!(trial::running(&installed.plan.program).unwrap(), Vec::<u32>::new());
}

#[test]
fn an_assistant_that_starts_its_server_again_does_not_keep_the_new_version() {
    let installed = Installed::new("respawns");
    let (program, old) = (&installed.plan.program, installed.program(OLD, &[], 0));
    let new = installed.program(NEW, &[], 60_000);
    std::thread::scope(|threads| {
        threads.spawn(|| {
            while installed.starts().is_empty() {
                std::thread::sleep(Duration::from_millis(10));
            }
            // As AI clients do: as soon as the server ends, they start it again.
            while fs::read(program).unwrap_or_default() != old {
                if let Ok(mut server) = Command::new(program).arg("mcp").spawn() {
                    server.wait().unwrap();
                }
            }
        });
        installed.update(&installed.installer(&new));
    });
    installed.is_refused();
    assert_eq!(trial::running(program).unwrap(), Vec::<u32>::new());
    let mut left: Vec<_> = fs::read_dir(program.parent().unwrap())
        .unwrap()
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(left, ["uninstall.exe", "wtfsonos.exe"]);
}

/// Windows and the data must then still fit the program that is there.
#[test]
fn without_the_old_program_nothing_else_goes_back() {
    let installed = Installed::new("stuck");
    let new = installed.program(NEW, &[], 0);
    // A folder where the old program has to be written first.
    let blocked = installed.beside("wtfsonos.restoring");
    fs::create_dir_all(blocked.join("x")).unwrap();
    installed.update(&installed.installer(&new));
    assert!(fs::read(&installed.plan.program).unwrap() == new);
    assert_eq!(installed.registered(), NEW);
    assert_eq!(installed.objection(), None);
}

#[test]
fn a_new_version_that_is_not_a_program_is_taken_back() {
    let installed = Installed::new("garbage");
    installed.update(&installed.installer(b"not a program"));
    installed.is_refused();
}

#[test]
fn an_installer_that_fails_or_does_nothing_leaves_the_old_version() {
    let installed = Installed::new("installer-fails");
    let after = [Objection::TryLater, Objection::TryLater, Objection::NeverInstalled];
    for (objection, times) in after.into_iter().zip(1..) {
        // The version itself never ran, so it gets another chance, but not for ever.
        assert_ne!(installed.objection(), Some(Objection::NeverInstalled));
        installed.update(&stand_in(&json!({ "act": "fail" })));
        installed.is_back_for_the(times);
        assert_eq!(installed.objection(), Some(objection));
    }
    assert_eq!(installed.starts(), format!("{OLD} --minimized\n").repeat(3));
    let next = trial::objection(&installed.store(), "2.0.1", Duration::from_secs(3600));
    assert_eq!(next, None, "another version starts afresh");

    let installed = Installed::new("installer-is-none");
    installed.update(b"not a program");
    installed.is_back();
    assert_eq!(installed.objection(), Some(Objection::TryLater));

    // It ends well, but the old version is what starts.
    let installed = Installed::new("installer-does-nothing");
    let same = installed.program(OLD, &[(installed.updates().join("started"), OLD)], 0);
    installed.update(&installed.installer(&same));
    // Once in place of the new one, and once as itself.
    installed.is_back_for_the(2);
    assert_eq!(installed.objection(), Some(Objection::DidNotStart));
}

/// The installer and `latest.json` take the version from `ui/package.json`, and the app confirms its
/// start with the one from `Cargo.toml`. If they differed, every copy would go back after an update.
#[test]
fn the_program_and_its_installer_have_one_version() {
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/package.json");
    let package: Value = serde_json::from_slice(&fs::read(package).unwrap()).unwrap();
    assert_eq!(package["version"], OLD, "ui/package.json and Cargo.toml");
}

#[test]
fn an_uninstall_ends_the_guard_and_removes_its_folder() {
    let installed = Installed::new("uninstall");
    let new = installed.program(NEW, &[], 3_000);
    trial::prepare(&installed.updates(), &installed.plan, &installed.installer(&new)).unwrap();
    let guard = installed.updates().join("wtfsonos-update.exe");
    fs::copy(env!("CARGO_BIN_EXE_wtfsonos"), &guard).unwrap();
    let mut guard = Command::new(&guard).arg(trial::ARGUMENT).spawn().unwrap();
    let started = Instant::now();
    while installed.starts().is_empty() {
        assert!(started.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(50));
    }
    trial::abandon(&installed.updates()).unwrap();
    assert!(!guard.wait().unwrap().success());
    assert!(!installed.updates().exists());
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(installed.starts(), format!("{NEW} --minimized\n"), "the old one stays away");
    // On a PC that never had an update there is nothing to do.
    trial::abandon(&installed.updates()).unwrap();
}

#[test]
fn only_a_version_on_trial_confirms_its_start() {
    let installed = Installed::new("confirms");
    let updates = installed.updates();
    trial::confirm(&updates, NEW);
    assert!(!updates.exists(), "an ordinary start writes nothing");
    trial::prepare(&updates, &installed.plan, b"setup").unwrap();
    trial::confirm(&updates, NEW);
    assert_eq!(fs::read_to_string(updates.join("started")).unwrap(), NEW);
}

/// A file that the installer brings and the guard does not know would not come back.
#[test]
fn every_file_of_the_installer_is_saved() {
    let config = Path::new(env!("CARGO_MANIFEST_DIR")).join("tauri.conf.json");
    let config: Value = serde_json::from_slice(&fs::read(config).unwrap()).unwrap();
    let installed = Installed::new("files");
    let mut names = vec!["wtfsonos.exe".to_owned(), "uninstall.exe".to_owned()];
    let resources = config["bundle"]["resources"].as_object().unwrap().values();
    names.extend(resources.map(|name| name.as_str().unwrap().to_owned()));
    for name in &names {
        fs::write(installed.beside(name), "x").unwrap();
    }
    trial::prepare(&installed.updates(), &installed.plan, b"setup").unwrap();
    for name in names {
        assert!(installed.updates().join("program").join(&name).exists(), "{name}");
    }
}
