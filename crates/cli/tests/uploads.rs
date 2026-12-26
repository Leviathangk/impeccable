//! Signed-in CLI upload consent: `impeccable uploads` is removed completely, every kind starts
//! off, asking happens once in place at the person's own terminal (or via account Settings), and
//! fail-closed guarantees hold across reads and legacy migrated files.
#[path = "../../account/tests/support/fake.rs"]
mod fake;
use fake::{browser, Fake};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn impeccable(env: &HashMap<String, String>, cwd: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_impeccable"));
    cmd.args(args)
        .current_dir(cwd)
        .env_clear()
        .env("IMPECCABLE_PRO", "off")
        .envs(env)
        .stdin(Stdio::null());
    for key in ["PATH", "SystemRoot", "TEMP", "TMP"] {
        if let Ok(v) = std::env::var(key) {
            cmd.env(key, v);
        }
    }
    cmd
}

fn run(env: &HashMap<String, String>, cwd: &Path, args: &[&str]) -> Output {
    impeccable(env, cwd, args).output().unwrap()
}

/// The service's routes a signed-in CLI may call without any upload switch on: reads and sign-in.
const READS: &[&str] = &[
    "/cli/v1/entitlement",
    "/cli/v1/setup",
    "/cli/v1/sharing",
    "/cli/v1/manifest",
    "/cli/v1/agents",
    "/cli/v1/taste",
    "/cli/v1/lease",
];

/// Every `/cli/v1/` route the fake saw that isn't a read: what left the machine.
fn uploads(fake: &Fake) -> Vec<String> {
    let mut seen: Vec<String> = fake
        .record
        .lock()
        .unwrap()
        .hits
        .keys()
        .filter(|p| p.starts_with("/cli/v1/") && !READS.contains(&p.as_str()))
        .cloned()
        .collect();
    seen.sort();
    seen
}

const META: &str = r#"{"target":"Pricing","total_score":24,"max_score":32,"na_heuristics":"7,10","p0_count":1,"p1_count":2,"p2_count":3,"p3_count":4,"title":"Pricing plans","url":"http://127.0.0.1:9/pricing","heuristics":[{"n":1,"score":4},{"n":2,"score":3},{"n":3,"score":3},{"n":4,"score":3},{"n":5,"score":3},{"n":6,"score":3},{"n":8,"score":2},{"n":9,"score":3}]}"#;

/// A signed-in machine in a git repository with a DESIGN.md, a report to save and a live variant
/// to accept, and no upload switch on.
fn signed_in(name: &str) -> (Fake, HashMap<String, String>, std::path::PathBuf) {
    let fake = Fake::start();
    {
        let mut k = fake.knobs.lock().unwrap();
        k.health = true;
        k.foundations = true;
        k.design = true;
        k.critiques = true;
        k.setup = true;
    }
    let env = fake.env(name);
    let root = Path::new(&env["IMPECCABLE_HOME"]).join("repo");
    std::fs::create_dir_all(&root).unwrap();
    assert!(Command::new("git")
        .arg("init")
        .arg("-q")
        .arg(&root)
        .status()
        .unwrap()
        .success());
    std::fs::write(root.join("DESIGN.md"), "# Design\nCalm.\n").unwrap();
    std::fs::write(root.join("report.md"), "# Report\nCrowded header.\n").unwrap();
    std::fs::write(
        root.join("page.html"),
        "<h1 style=\"color:#888;background:#777\">Hi</h1>\n",
    )
    .unwrap();
    let mut child = impeccable(&env, &root, &["login", "--no-browser"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut url)
        .unwrap();
    browser(url.trim());
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        !said.contains("Nothing is sent to Impeccable") && !said.contains("impeccable uploads"),
        "login must not mention the removed uploads command: {said}"
    );
    (fake, env, root)
}

fn accept_variant(env: &HashMap<String, String>, root: &Path, id: &str) {
    std::fs::write(
        root.join("index.html"),
        format!("<!-- impeccable-variants-start {id} -->\n<div data-impeccable-variants=\"{id}\" data-impeccable-variant-count=\"3\" style=\"display: contents\">\n<div data-impeccable-variant=\"original\"><h1>Old</h1></div>\n<div data-impeccable-variant=\"1\"><h1>New</h1></div>\n</div>\n<!-- impeccable-variants-end {id} -->\n"),
    )
    .unwrap();
    let sessions = root.join(".impeccable/live/sessions");
    std::fs::create_dir_all(&sessions).unwrap();
    std::fs::write(
        sessions.join(format!("{id}.jsonl")),
        format!(
            "{}\n",
            serde_json::json!({"seq": 1, "id": id, "type": "generate", "ts": chrono_now(),
                "event": {"id": id, "type": "generate", "pageUrl": "http://localhost:5173/pricing", "count": 3}})
        ),
    )
    .unwrap();
    assert!(run(env, root, &["live-accept", "--id", id, "--variant", "1"])
        .status
        .success());
}

fn chrono_now() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as f64;
    impeccable_context::util::iso_from_ms(ms)
}

/// Every path that uploads, human and machine output alike, then time for the detached jobs.
fn every_path(env: &HashMap<String, String>, root: &Path) -> String {
    let mut said = String::new();
    for args in [
        &["detect", "."][..],
        &["detect", ".", "--json"],
        &["detect", ".", "--quiet"],
    ] {
        said.push_str(&String::from_utf8_lossy(&run(env, root, args).stderr));
    }
    let out = impeccable(env, root, &["critique-storage", "write", "pricing", "report.md"])
        .env("IMPECCABLE_CRITIQUE_META", META)
        .output()
        .unwrap();
    said.push_str(&String::from_utf8_lossy(&out.stdout));
    said.push_str(&String::from_utf8_lossy(&out.stderr));
    accept_variant(env, root, "ab12cd34");
    run(env, root, &["setup-report"]);
    std::thread::sleep(std::time::Duration::from_secs(4));
    said
}

#[test]
fn uploads_command_is_removed_and_nothing_leaves_before_explicit_consent() {
    let (fake, env, root) = signed_in("uploads-removed");
    // `impeccable uploads` is completely removed (no legacy alias).
    let removed = run(&env, &root, &["uploads"]);
    assert!(!removed.status.success());
    let err = String::from_utf8_lossy(&removed.stderr);
    assert!(
        err.contains("Unknown command: \"uploads\""),
        "expected unknown command error, got: {err}"
    );

    // Nothing leaves a signed-in machine without explicit consent, and non-terminal runs never
    // mention `impeccable uploads` (critique saves print one honest stdout line).
    let said = every_path(&env, &root);
    assert_eq!(uploads(&fake), Vec::<String>::new(), "the service saw uploads");
    assert!(!said.contains("impeccable uploads"), "{said}");
    assert_eq!(
        said.matches("Not saved to Impeccable: critique uploads are off; the report is saved locally.").count(),
        1,
        "{said}"
    );
    assert!(said.contains("Settings"), "{said}");
    // Second pass still sends nothing and keeps reporting honestly on stdout.
    let second = every_path(&env, &root);
    assert_eq!(uploads(&fake), Vec::<String>::new());
    assert!(second.contains("Not saved to Impeccable: critique uploads are off; the report is saved locally."), "{second}");
}

#[test]
fn one_kind_on_sends_only_that_kind_and_server_settings_sync_toggles_cleanly() {
    let (fake, env, root) = signed_in("uploads-one");
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    impeccable_account::uploads::seed(&account, &[impeccable_account::uploads::Kind::Critiques]);
    every_path(&env, &root);
    assert_eq!(uploads(&fake), vec!["/cli/v1/critiques".to_string()]);

    // Turning `design` on via account Settings (`/cli/v1/sharing`) and `critiques` off:
    // automated and non-terminal runs (`status --json`, `CI=1 status`, piped `status`) never sync
    // or flip switches on, while a human terminal sync applies the newer revision cleanly.
    fake.route(
        "GET",
        "/cli/v1/sharing",
        200,
        vec![("content-type".into(), "application/json".into())],
        r#"{"version":1,"rev":1,"sharing":{"design":true,"critiques":false}}"#,
    );
    let _ = run(&env, &root, &["status", "--json"]);
    assert_eq!(
        impeccable_account::uploads::on(&account),
        vec![impeccable_account::uploads::Kind::Critiques],
        "status --json must never flip upload switches on"
    );
    let mut ci_env = env.clone();
    ci_env.insert("CI".into(), "1".into());
    let _ = run(&ci_env, &root, &["status"]);
    assert_eq!(
        impeccable_account::uploads::on(&account),
        vec![impeccable_account::uploads::Kind::Critiques],
        "CI status must never flip upload switches on"
    );
    let _ = run(&env, &root, &["status"]);
    assert_eq!(
        impeccable_account::uploads::on(&account),
        vec![impeccable_account::uploads::Kind::Critiques],
        "non-terminal status must never flip upload switches on"
    );
    let (terminal_io, _) = impeccable_common::Io::captured("", root.clone(), env.clone());
    impeccable_account::uploads::sync_from_server_with(&terminal_io, &account, true);
    let enabled = impeccable_account::uploads::on(&account);
    assert_eq!(enabled, vec![impeccable_account::uploads::Kind::Design]);
    assert!(impeccable_account::uploads::is_declined(
        &account,
        impeccable_account::uploads::Kind::Critiques
    ));

    std::fs::write(root.join("DESIGN.md"), "# Design\nCalmer.\n").unwrap();
    run(&env, &root, &["detect", "."]);
    assert_eq!(
        uploads(&fake),
        vec!["/cli/v1/critiques".to_string(), "/cli/v1/design".to_string()]
    );
}

fn serve_pricing_page() -> (
    String,
    std::sync::Arc<std::sync::atomic::AtomicUsize>,
    std::sync::Arc<std::sync::atomic::AtomicBool>,
    std::thread::JoinHandle<()>,
) {
    serve_page("<!doctype html><meta name=viewport content='width=device-width,initial-scale=1'><style>body{background:#fcfaf7;color:#222;font:24px sans-serif}</style><h1>Pricing</h1>")
}

fn serve_page(body: &'static str) -> (
    String,
    std::sync::Arc<std::sync::atomic::AtomicUsize>,
    std::sync::Arc<std::sync::atomic::AtomicBool>,
    std::thread::JoinHandle<()>,
) {
    use std::io::{Read, Write};
    use std::sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    };
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/pricing", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let (seen, done) = (hits.clone(), stop.clone());
    let handle = std::thread::spawn(move || {
        while !done.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let seen = seen.clone();
                    std::thread::spawn(move || {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                        let mut buf = [0; 4096];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        if String::from_utf8_lossy(&buf[..n]).starts_with("GET /pricing ") {
                            seen.fetch_add(1, Ordering::SeqCst);
                        }
                        let _ = write!(
                            stream,
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(_) => break,
            }
        }
    });
    (url, hits, stop, handle)
}

#[test]
fn reading_uploads_never_writes_or_enables_screenshots_and_migrated_files_fail_closed() {
    use std::sync::atomic::Ordering;
    let (fake, mut env, root) = signed_in("uploads-screenshots-read-only");
    for key in [
        "IMPECCABLE_BROWSER",
        "PUPPETEER_EXECUTABLE_PATH",
        "CHROME_PATH",
        "PUPPETEER_DANGEROUS_NO_SANDBOX",
        "LOCALAPPDATA",
        "APPDATA",
        "USERPROFILE",
        "ProgramFiles",
        "ProgramFiles(x86)",
    ] {
        if let Ok(v) = std::env::var(key) {
            env.insert(key.into(), v);
        }
    }
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    impeccable_account::store::private_dir(&account.dir()).unwrap();
    let uploads_path = account.dir().join("uploads.json");

    // Legacy login-less uploads.json fails closed as absent without mutating on read.
    let loginless = br#"{"on":["critiques"],"healthMigrated":true}"#;
    impeccable_account::store::write_private(&uploads_path, loginless).unwrap();
    assert!(impeccable_account::uploads::on(&account).is_empty());
    assert_eq!(
        std::fs::read(&uploads_path).unwrap(),
        loginless,
        "fail-closed login-less read must not modify uploads.json"
    );

    // Signed-in account with critiques on and screenshots never set.
    let initial = br#"{"subject":"user-1","login":1,"on":["critiques"],"healthMigrated":true}"#;
    impeccable_account::store::write_private(&uploads_path, initial).unwrap();

    // Reading via `critiques on` or `uploads::on` must not turn screenshots on or modify uploads.json.
    assert!(run(&env, &root, &["critiques", "on"]).status.success());
    let enabled = impeccable_account::uploads::on(&account);
    assert_eq!(enabled, vec![impeccable_account::uploads::Kind::Critiques]);
    assert_eq!(
        std::fs::read(&uploads_path).unwrap(),
        initial,
        "read must not modify uploads.json"
    );

    // File rewritten by the earlier read-side migration fails closed: screenshots report off,
    // uploads.json is not rewritten on read, and saving a critique of a live local page does
    // not load the page or upload screenshots.
    let migrated =
        br#"{"subject":"user-1","login":1,"on":["critiques","screenshots"],"healthMigrated":true,"screenshotsMigrated":true}"#;
    impeccable_account::store::write_private(&uploads_path, migrated).unwrap();
    let enabled2 = impeccable_account::uploads::on(&account);
    assert_eq!(enabled2, vec![impeccable_account::uploads::Kind::Critiques]);
    assert_eq!(
        std::fs::read(&uploads_path).unwrap(),
        migrated,
        "fail-closed read must not modify uploads.json"
    );

    let (page_url, page_hits, stop, server) = serve_pricing_page();
    let mut meta: serde_json::Value = serde_json::from_str(META).unwrap();
    meta["url"] = page_url.into();
    let save_migrated =
        impeccable(&env, &root, &["critique-storage", "write", "pricing", "report.md"])
            .env("IMPECCABLE_CRITIQUE_META", meta.to_string())
            .output()
            .unwrap();
    assert!(
        save_migrated.status.success(),
        "{}",
        String::from_utf8_lossy(&save_migrated.stderr)
    );
    std::thread::sleep(std::time::Duration::from_secs(4));
    assert_eq!(
        page_hits.load(Ordering::SeqCst),
        0,
        "migrated file must not open the page for screenshots"
    );
    assert_eq!(uploads(&fake), vec!["/cli/v1/critiques".to_string()]);
    assert!(fake.record.lock().unwrap().captures.is_empty());

    // After explicit opt-in, the same working page captures and uploads screenshots when a local
    // browser is installed.
    impeccable_account::uploads::set_choice(
        &account,
        impeccable_account::uploads::Kind::Screenshots,
        true,
    )
    .unwrap();
    if impeccable_browser::discovery::find_browser(&env).is_ok() {
        let save_opted_in =
            impeccable(&env, &root, &["critique-storage", "write", "pricing", "report.md"])
                .env("IMPECCABLE_CRITIQUE_META", meta.to_string())
                .output()
                .unwrap();
        assert!(
            save_opted_in.status.success(),
            "{}",
            String::from_utf8_lossy(&save_opted_in.stderr)
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(25);
        while std::time::Instant::now() < deadline {
            if fake.record.lock().unwrap().captures.len() == 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(
            page_hits.load(Ordering::SeqCst) >= 2,
            "explicit opt-in should capture both viewports"
        );
        assert_eq!(
            fake.record.lock().unwrap().captures.len(),
            2,
            "explicit opt-in should upload screenshots"
        );
        assert!(uploads(&fake).contains(&"/cli/v1/critiques/captures".to_string()));
    }
    stop.store(true, Ordering::SeqCst);
    server.join().unwrap();
}

#[test]
fn non_terminal_uploads_sync_settings_on_and_off_without_terminal_status() {
    let (fake, env, root) = signed_in("uploads-non-terminal-sync");
    let account = impeccable_account::config::Account::from_env(&env).unwrap();

    // (a) Non-terminal critique-storage write starts off: prints an honest stdout line and sends nothing.
    let first = impeccable(&env, &root, &["critique-storage", "write", "pricing", "report.md"])
        .env("IMPECCABLE_CRITIQUE_META", META)
        .output()
        .unwrap();
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    let first_out = String::from_utf8_lossy(&first.stdout);
    assert!(
        first_out.contains("Not saved to Impeccable: critique uploads are off; the report is saved locally."),
        "expected honest stdout line when off, got: {first_out}"
    );
    assert!(first_out.contains("Settings"), "{first_out}");
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);

    // Person toggles Critiques and Design ON in account Settings in their browser.
    fake.route(
        "GET",
        "/cli/v1/sharing",
        200,
        vec![("content-type".into(), "application/json".into())],
        r#"{"version":1,"rev":1,"sharing":{"critiques":true,"design":true}}"#,
    );

    // (c) CI=1 and telemetry opt-out (DO_NOT_TRACK=1) never sync /cli/v1/sharing and never upload.
    let sharing_before = fake.hits("/cli/v1/sharing");
    let mut ci_env = env.clone();
    ci_env.insert("CI".into(), "1".into());
    let ci_out = impeccable(&ci_env, &root, &["critique-storage", "write", "pricing", "report.md"])
        .env("IMPECCABLE_CRITIQUE_META", META)
        .output()
        .unwrap();
    assert!(ci_out.status.success());
    assert_eq!(fake.hits("/cli/v1/sharing"), sharing_before, "CI must not sync sharing");
    assert_eq!(fake.hits("/cli/v1/critiques"), 0, "CI must not upload");

    let mut dnt_env = env.clone();
    dnt_env.insert("DO_NOT_TRACK".into(), "1".into());
    let dnt_out = impeccable(&dnt_env, &root, &["critique-storage", "write", "pricing", "report.md"])
        .env("IMPECCABLE_CRITIQUE_META", META)
        .output()
        .unwrap();
    assert!(dnt_out.status.success());
    assert_eq!(fake.hits("/cli/v1/sharing"), sharing_before, "DO_NOT_TRACK must not sync sharing");
    assert_eq!(fake.hits("/cli/v1/critiques"), 0, "DO_NOT_TRACK must not upload");
    assert!(impeccable_account::uploads::on(&account).is_empty());

    // Next non-terminal critique-storage write syncs Settings and uploads immediately with no
    // terminal `impeccable status` call and no redundant hint.
    let second = impeccable(&env, &root, &["critique-storage", "write", "pricing", "report.md"])
        .env("IMPECCABLE_CRITIQUE_META", META)
        .output()
        .unwrap();
    assert!(second.status.success(), "{}", String::from_utf8_lossy(&second.stderr));
    let second_err = String::from_utf8_lossy(&second.stderr);
    assert!(!second_err.contains("critique uploads is off."), "{second_err}");
    assert_eq!(fake.hits("/cli/v1/critiques"), 1, "expected critique upload after Settings ON");

    // DESIGN.md sync also picks up Settings ON on a non-terminal detect run.
    let det_on = run(&env, &root, &["detect", "."]);
    assert!(matches!(det_on.status.code(), Some(0 | 2)));
    assert_eq!(fake.hits("/cli/v1/design"), 1, "expected design upload after Settings ON");

    // (b) Person toggles Critiques, Design, and Setup OFF in account Settings (rev 2).
    // Seed Setup locally first to prove background setup-report checks rev 2 before sending.
    impeccable_account::uploads::seed(&account, &[impeccable_account::uploads::Kind::Setup]);
    fake.route(
        "GET",
        "/cli/v1/sharing",
        200,
        vec![("content-type".into(), "application/json".into())],
        r#"{"version":1,"rev":2,"sharing":{"critiques":false,"design":false,"setup":false}}"#,
    );

    // Next non-terminal critique-storage write syncs Settings and does NOT upload.
    let third = impeccable(&env, &root, &["critique-storage", "write", "pricing", "report.md"])
        .env("IMPECCABLE_CRITIQUE_META", META)
        .output()
        .unwrap();
    assert!(third.status.success(), "{}", String::from_utf8_lossy(&third.stderr));
    assert_eq!(
        fake.hits("/cli/v1/critiques"),
        1,
        "turning critiques off in Settings must stop further non-terminal uploads immediately"
    );

    // Next non-terminal detect with modified DESIGN.md syncs Settings and does NOT upload.
    std::fs::write(root.join("DESIGN.md"), "# Design\nUpdated after opt-out.\n").unwrap();
    let det_off = run(&env, &root, &["detect", "."]);
    assert!(matches!(det_off.status.code(), Some(0 | 2)));
    assert_eq!(
        fake.hits("/cli/v1/design"),
        1,
        "turning design off in Settings must stop further non-terminal uploads immediately"
    );

    // Background setup-report also syncs Settings and does NOT upload after Setup is turned off.
    let setup_out = run(&env, &root, &["setup-report"]);
    assert!(setup_out.status.success());
    assert_eq!(
        fake.hits("/cli/v1/setup/reports"),
        0,
        "turning setup off in Settings must stop background setup-report immediately"
    );
}

#[test]
fn forced_account_switch_clears_consent_while_same_person_relogin_keeps_pending_refusal() {
    let (fake, env, root) = signed_in("forced-switch");
    let account = impeccable_account::config::Account::from_env(&env).unwrap();

    // 1. Account A ("user-1") declines Design locally while sharing sync is down (pendingPush: ["design"]).
    impeccable_account::store::write_private(
        &account.dir().join("uploads.json"),
        br#"{"subject":"user-1","login":1,"on":["critiques"],"declined":["design"],"pendingPush":["design"],"localRev":1,"healthMigrated":true}"#,
    )
    .unwrap();
    fake.route("POST", "/cli/v1/sharing", 500, vec![], "unavailable");
    fake.route(
        "GET",
        "/cli/v1/sharing",
        200,
        vec![],
        r#"{"version":1,"rev":1,"updatedAt":"2026-12-15T00:00:00Z","sharing":{"design":true,"critiques":true}}"#,
    );

    // Same-person re-login ("user-1" -> "user-1") preserves the offline refusal and pendingPush,
    // so an older server `design: true` does NOT silently upload DESIGN.md.
    let relogin = |env: &HashMap<String, String>, root: &Path| {
        let mut child = impeccable(env, root, &["login", "--no-browser", "--force"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut url = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut url)
            .unwrap();
        browser(url.trim());
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    };
    relogin(&env, &root);
    assert!(
        impeccable_account::uploads::is_declined(&account, impeccable_account::uploads::Kind::Design),
        "same-person re-login must preserve local declines"
    );
    let det_same = run(&env, &root, &["detect", "."]);
    assert!(matches!(det_same.status.code(), Some(0 | 2)));
    assert_eq!(
        fake.hits("/cli/v1/design"),
        0,
        "pending local refusal must beat stale server design:true across same-person re-login"
    );

    // 2. Switching to Account B ("user-2") while sharing sync fails clears all of A's consent.
    fake.knobs.lock().unwrap().sub = Some("user-2".into());
    fake.route("GET", "/cli/v1/sharing", 500, vec![], "unavailable");
    relogin(&env, &root);
    assert!(
        impeccable_account::uploads::on(&account).is_empty(),
        "account switch must clear prior account's upload consent"
    );
    let write_out = impeccable(&env, &root, &["critique-storage", "write", "pricing", "report.md"])
        .env("IMPECCABLE_CRITIQUE_META", META)
        .output()
        .unwrap();
    assert!(write_out.status.success(), "{}", String::from_utf8_lossy(&write_out.stderr));
    let det_b = run(&env, &root, &["detect", "."]);
    assert!(matches!(det_b.status.code(), Some(0 | 2)));
    assert_eq!(fake.hits("/cli/v1/critiques"), 0, "Account B must not upload critiques without consent");
    assert_eq!(fake.hits("/cli/v1/design"), 0, "Account B must not upload DESIGN.md without consent");

    // 3. Legacy unbound uploads.json (no subject, no login, pendingPush present) fails closed as
    // undecided and NEVER flushes pendingPush to POST /cli/v1/sharing as Account B.
    let posts_before = fake.hits("/cli/v1/sharing");
    impeccable_account::store::write_private(
        &account.dir().join("uploads.json"),
        br#"{"on":["design"],"pendingPush":["design"],"localRev":1,"healthMigrated":true}"#,
    )
    .unwrap();
    fake.route(
        "POST",
        "/cli/v1/sharing",
        200,
        vec![],
        r#"{"version":1,"rev":9,"updatedAt":"2026-12-15T01:00:00Z","sharing":{"design":true}}"#,
    );
    let det_legacy = run(&env, &root, &["detect", "."]);
    assert!(matches!(det_legacy.status.code(), Some(0 | 2)));
    assert_eq!(fake.hits("/cli/v1/design"), 0, "legacy unbound uploads.json must not upload");
    // Only GET /cli/v1/sharing (returning 500) may have been called; no POST flush of legacy pendingPush.
    assert_eq!(
        fake.hits("/cli/v1/sharing"),
        posts_before + 1,
        "legacy unbound pendingPush must be dropped, never POSTed to /cli/v1/sharing"
    );

    // 4. Subjectless re-login keeps A/B's subject-bound pending refusal intact on disk (unreadable
    // while sub is absent, never syncing/uploading), so when a later token refresh first supplies
    // sub = "user-2", the pending refusal STILL beats the server's older `design: true`.
    impeccable_account::store::write_private(
        &account.dir().join("uploads.json"),
        br#"{"subject":"user-2","on":["critiques"],"declined":["design"],"pendingPush":["design"],"localRev":1,"healthMigrated":true}"#,
    )
    .unwrap();
    fake.route("POST", "/cli/v1/sharing", 500, vec![], "unavailable");
    fake.route(
        "GET",
        "/cli/v1/sharing",
        200,
        vec![],
        r#"{"version":1,"rev":2,"updatedAt":"2026-12-15T02:00:00Z","sharing":{"design":true,"critiques":true}}"#,
    );
    fake.knobs.lock().unwrap().omit_token_sub = true;
    relogin(&env, &root);
    assert!(
        impeccable_account::uploads::on(&account).is_empty(),
        "while sub is absent, uploads must fail closed"
    );
    assert!(
        account.dir().join("uploads.json").exists(),
        "re-login without sub must not delete an existing subject-bound pending refusal"
    );
    let sharing_hits_before = fake.hits("/cli/v1/sharing");
    assert!(run(&env, &root, &["critiques", "on"]).status.success());
    let det_nosub = run(&env, &root, &["detect", "."]);
    assert!(matches!(det_nosub.status.code(), Some(0 | 2)));
    assert_eq!(fake.hits("/cli/v1/design"), 0, "without sub, nothing may upload");
    assert_eq!(
        fake.hits("/cli/v1/sharing"),
        sharing_hits_before,
        "without sub, /cli/v1/sharing must not be pulled or pushed"
    );

    // Token refresh now supplies sub = "user-2": the pending refusal survives and blocks the server's older yes.
    fake.knobs.lock().unwrap().omit_token_sub = false;
    let mut session = impeccable_account::session::Session::load(&account).unwrap();
    session.refresh().unwrap();
    assert_eq!(session.state.subject.as_deref(), Some("user-2"));
    assert!(
        impeccable_account::uploads::is_declined(&account, impeccable_account::uploads::Kind::Design),
        "pending refusal must survive subjectless re-login once refresh restores sub"
    );
    let det_after_refresh = run(&env, &root, &["detect", "."]);
    assert!(matches!(det_after_refresh.status.code(), Some(0 | 2)));
    assert_eq!(
        fake.hits("/cli/v1/design"),
        0,
        "pending refusal kept across subjectless re-login + refresh must beat stale server design:true"
    );
}

/// Signs in again the way an older CLI did: the token response names no `sub`, so the stored
/// sign-in carries no account subject.
fn sign_in_without_subject(fake: &Fake, env: &HashMap<String, String>, root: &Path) {
    fake.knobs.lock().unwrap().omit_token_sub = true;
    let mut child = impeccable(env, root, &["login", "--no-browser", "--force"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut url)
        .unwrap();
    browser(url.trim());
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let account = impeccable_account::config::Account::from_env(env).unwrap();
    assert!(impeccable_account::uploads::subjectless(&account));
    assert!(
        !impeccable_account::uploads::needs_fresh_sign_in(&account),
        "not renewed yet, so not yet a sign-in-again case"
    );
    // A status read before any renewal stays quiet: no Settings hint, no sign-in-again line.
    let status = run(env, root, &["critiques", "status"]);
    let said = String::from_utf8_lossy(&status.stdout);
    assert!(!said.contains("Settings") && !said.contains("sign in again"), "{said}");
}

fn write_critique(env: &HashMap<String, String>, root: &Path) -> String {
    let out = impeccable(env, root, &["critique-storage", "write", "pricing", "report.md"])
        .env("IMPECCABLE_CRITIQUE_META", META)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn a_sign_in_without_subject_renews_once_and_the_same_save_uploads() {
    let (fake, env, root) = signed_in("subjectless-renews");
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    sign_in_without_subject(&fake, &env, &root);
    // A legacy local "on" with no subject: never honoured, before or after the subject arrives.
    impeccable_account::store::write_private(
        &account.dir().join("uploads.json"),
        br#"{"on":["design"],"healthMigrated":true}"#,
    )
    .unwrap();
    fake.route(
        "GET",
        "/cli/v1/sharing",
        200,
        vec![("content-type".into(), "application/json".into())],
        r#"{"version":1,"rev":1,"updatedAt":"2026-12-26T00:00:00Z","sharing":{"critiques":true}}"#,
    );

    // CI never renews, syncs or uploads.
    let tokens_before = fake.hits("/oauth/token");
    let mut ci_env = env.clone();
    ci_env.insert("CI".into(), "1".into());
    write_critique(&ci_env, &root);
    assert_eq!(fake.hits("/oauth/token"), tokens_before, "CI must not renew");
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);

    // The service sends `sub` now: one renewal, live token and all, and this same save uploads.
    fake.knobs.lock().unwrap().omit_token_sub = false;
    let said = write_critique(&env, &root);
    assert_eq!(fake.hits("/oauth/token"), tokens_before + 1, "exactly one renewal: {said}");
    assert!(!impeccable_account::uploads::subjectless(&account));
    assert_eq!(fake.hits("/cli/v1/critiques"), 1, "the save that renewed must upload: {said}");
    assert!(!said.contains("Not saved"), "{said}");
    assert!(
        !impeccable_account::uploads::on(&account).contains(&impeccable_account::uploads::Kind::Design),
        "a legacy subjectless switch must not turn on once the subject arrives"
    );

    // Signed in with a subject, the next save renews nothing more.
    write_critique(&env, &root);
    assert_eq!(fake.hits("/oauth/token"), tokens_before + 1);
    assert_eq!(fake.hits("/cli/v1/critiques"), 2);
}

#[test]
fn a_sign_in_the_service_never_names_says_sign_in_again_not_settings() {
    let (fake, env, root) = signed_in("subjectless-sign-in-again");
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    sign_in_without_subject(&fake, &env, &root);
    fake.route(
        "GET",
        "/cli/v1/sharing",
        200,
        vec![("content-type".into(), "application/json".into())],
        r#"{"version":1,"rev":1,"updatedAt":"2026-12-26T00:00:00Z","sharing":{"critiques":true}}"#,
    );
    let tokens_before = fake.hits("/oauth/token");
    let sharing_before = fake.hits("/cli/v1/sharing");

    let said = write_critique(&env, &root);
    assert!(said.contains("Not saved to Impeccable"), "{said}");
    assert!(said.contains("Run `") && said.contains(" login` to sign in again"), "{said}");
    assert!(!said.contains("Settings"), "Settings can't fix a subjectless sign-in: {said}");
    assert_eq!(fake.hits("/oauth/token"), tokens_before + 1, "one renewal to look for the subject");
    assert!(impeccable_account::uploads::needs_fresh_sign_in(&account));

    // Once is once: later commands neither renew again nor reach Settings or uploads.
    let again = write_critique(&env, &root);
    assert!(again.contains("to sign in again"), "{again}");
    let on = run(&env, &root, &["critiques", "on"]);
    let on_said = String::from_utf8_lossy(&on.stdout);
    assert!(on_said.contains("to sign in again") && !on_said.contains("Settings"), "{on_said}");
    let status = run(&env, &root, &["critiques", "status"]);
    let status_said = String::from_utf8_lossy(&status.stdout);
    assert!(status_said.contains("to sign in again"), "{status_said}");
    assert_eq!(fake.hits("/oauth/token"), tokens_before + 1, "the renewal runs once per sign-in");
    assert_eq!(fake.hits("/cli/v1/sharing"), sharing_before);
    assert_eq!(fake.hits("/cli/v1/critiques"), 0);

    // Signing in again (the service now names the person) fixes it.
    fake.knobs.lock().unwrap().omit_token_sub = false;
    let mut child = impeccable(&env, &root, &["login", "--no-browser", "--force"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut url = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut url)
        .unwrap();
    browser(url.trim());
    assert!(child.wait_with_output().unwrap().status.success());
    assert!(!impeccable_account::uploads::subjectless(&account));
    let fixed = write_critique(&env, &root);
    assert!(!fixed.contains("Not saved"), "{fixed}");
    assert_eq!(fake.hits("/cli/v1/critiques"), 1);
}

#[test]
fn a_sign_in_without_subject_renews_for_design_uploads_too() {
    let (fake, env, root) = signed_in("subjectless-design");
    sign_in_without_subject(&fake, &env, &root);
    fake.route(
        "GET",
        "/cli/v1/sharing",
        200,
        vec![("content-type".into(), "application/json".into())],
        r#"{"version":1,"rev":1,"updatedAt":"2026-12-26T00:00:00Z","sharing":{"design":true}}"#,
    );
    fake.knobs.lock().unwrap().omit_token_sub = false;
    let tokens_before = fake.hits("/oauth/token");
    let det = run(&env, &root, &["detect", "."]);
    assert!(matches!(det.status.code(), Some(0 | 2)));
    assert_eq!(fake.hits("/oauth/token"), tokens_before + 1, "one renewal through the design consent path");
    assert_eq!(fake.hits("/cli/v1/design"), 1, "the same detect uploads DESIGN.md once Settings say yes");
}

#[test]
fn the_subject_renewal_renews_only_the_sign_in_it_was_started_for() {
    let (fake, env, root) = signed_in("subjectless-bound");
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    sign_in_without_subject(&fake, &env, &root);
    let login = impeccable_account::store::Store::new(&account).state().unwrap().login;
    let tokens_before = fake.hits("/oauth/token");

    // Started for an earlier sign-in, the renewal leaves this one alone: no token call, no marker.
    let stale = (login - 1).to_string();
    assert!(run(&env, &root, &["critiques-refresh", "--subject-for", &stale]).status.success());
    assert_eq!(fake.hits("/oauth/token"), tokens_before);
    assert!(impeccable_account::uploads::subjectless(&account));
    assert!(!impeccable_account::uploads::needs_fresh_sign_in(&account));
    assert!(!run(&env, &root, &["critiques-refresh", "--subject-for", "x"]).status.success());

    // Started for this one, it renews it and records the subject.
    fake.knobs.lock().unwrap().omit_token_sub = false;
    let own = login.to_string();
    assert!(run(&env, &root, &["critiques-refresh", "--subject-for", &own]).status.success());
    assert_eq!(fake.hits("/oauth/token"), tokens_before + 1);
    assert!(!impeccable_account::uploads::subjectless(&account));
}

/// Turns critique uploads and screenshots on for the signed-in person, as Settings would.
fn screenshots_on(env: &HashMap<String, String>, root: &Path) -> impeccable_account::config::Account {
    let account = impeccable_account::config::Account::from_env(env).unwrap();
    assert!(run(env, root, &["critiques", "on"]).status.success());
    for kind in [impeccable_account::uploads::Kind::Critiques, impeccable_account::uploads::Kind::Screenshots] {
        impeccable_account::uploads::set_choice(&account, kind, true).unwrap();
    }
    account
}

/// The browser the detached screenshot worker finds, from this test's own environment. Chrome
/// on Windows also needs its profile folders to start.
fn with_browser_env(env: &mut HashMap<String, String>) {
    for key in ["IMPECCABLE_BROWSER", "PUPPETEER_EXECUTABLE_PATH", "CHROME_PATH", "PUPPETEER_DANGEROUS_NO_SANDBOX",
        "LOCALAPPDATA", "APPDATA", "USERPROFILE", "ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(v) = std::env::var(key) {
            env.insert(key.into(), v);
        }
    }
}

fn wait_for_captures(fake: &Fake, n: usize) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(40);
    while std::time::Instant::now() < deadline && fake.record.lock().unwrap().captures.len() < n {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

// Catches: screenshots cut at the first screen, boxes measured somewhere other than the capture
// they're drawn on, a mark for an id the report never names or a selector that matches several
// elements, and a refused mark costing the screenshots too.
#[test]
fn critique_screenshots_are_full_page_with_a_box_per_marked_finding() {
    use std::sync::atomic::Ordering;
    let (fake, mut env, root) = signed_in("uploads-full-page-marks");
    with_browser_env(&mut env);
    if impeccable_browser::discovery::find_browser(&env).is_err() {
        eprintln!("no browser: skipped");
        return;
    }
    screenshots_on(&env, &root);
    let (page_url, _hits, stop, server) = serve_page(
        "<!doctype html><meta name=viewport content='width=device-width,initial-scale=1'><style>body{margin:0;font:24px sans-serif}#hero{position:absolute;left:40px;top:1800px;width:300px;height:120px;background:#c33}.row{height:40px}</style><div style='height:2600px'><div class=row>a</div><div class=row>b</div></div><div id=hero>Buy</div><script>/* The page's own scripts lie to anything measuring in its world. */Element.prototype.matches=function(){return true};var h=document.getElementById('hero');h.getBoundingClientRect=function(){return {left:0,top:0,width:1,height:1}}</script>",
    );
    std::fs::write(root.join("marked.md"), "# Report\nF1 The buy button sits too low.\nF3 Rows crowd.\n").unwrap();
    let mut meta: serde_json::Value = serde_json::from_str(META).unwrap();
    meta["url"] = page_url.into();
    meta["marks"] = serde_json::json!({"F1": ":scope > body > #hero", "F2": "#nope", "F3": ".row", "F7": "#hero"});
    let save = |meta: &serde_json::Value| {
        let out = impeccable(&env, &root, &["critique-storage", "write", "pricing", "marked.md"])
            .env("IMPECCABLE_CRITIQUE_META", meta.to_string())
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    };
    save(&meta);
    wait_for_captures(&fake, 2);
    let captures = fake.record.lock().unwrap().captures.clone();
    assert_eq!(captures.len(), 2, "{captures:?}");
    // The selectors never leave the machine, only the boxes.
    let sent = fake.record.lock().unwrap().critiques.last().unwrap().to_string();
    assert!(!sent.contains("#hero") && !sent.contains("marks"), "{sent}");
    let desktop = captures.iter().find(|c| c["viewport"] == "desktop").unwrap();
    assert_eq!(desktop["width"], 1440);
    assert!(desktop["height"].as_u64().unwrap() >= 2600, "{desktop}");
    assert!(desktop.get("cut").is_none(), "the whole page fit: {desktop}");
    assert_eq!(desktop["marks"], serde_json::json!([{"id": "F1", "box": [40, 1800, 300, 120]}]), "{desktop}");
    let phone = captures.iter().find(|c| c["viewport"] == "phone").unwrap();
    assert_eq!(phone["marks"][0]["id"], "F1", "{phone}");
    assert_eq!(phone["marks"].as_array().unwrap().len(), 1);
    // The selectors reached the worker in a private file it removed, never on its command line.
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    let left: Vec<_> = std::fs::read_dir(account.dir())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("frame-marks-"))
        .collect();
    assert!(left.is_empty(), "the marks file must not outlive the job: {left:?}");

    // A service that refuses the marks still gets the screenshots, without them.
    fake.knobs.lock().unwrap().refuse_marks = true;
    save(&meta);
    wait_for_captures(&fake, 4);
    let r = fake.record.lock().unwrap();
    assert_eq!(r.refused_attaches, 1);
    assert_eq!(r.captures.len(), 4);
    assert!(r.captures[2..].iter().all(|c| c.get("marks").is_none()));
    drop(r);
    stop.store(true, Ordering::SeqCst);
    server.join().unwrap();
}

// Catches: the page a critique opened at its start never filling in, because the report
// uploaded under an id of its own, and a begun id outliving the report it was for.
#[test]
fn a_begun_critique_uploads_under_the_id_its_page_waits_for() {
    let (fake, env, root) = signed_in("uploads-begun-run");
    let account = screenshots_on(&env, &root);
    let dir = account.dir();
    let runs = dir.join("runs");
    let begin = || {
        let out = run(&env, &root, &["critique-storage", "slug", "pricing"]);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout).lines().next(), Some("pricing"));
        out
    };
    // On Free nothing is begun.
    std::fs::write(dir.join("plan"), "free 99999999999\n").unwrap();
    begin();
    assert!(!runs.exists());
    // On Pro (the files `context`'s PLAN line reads), the slug call begins the run.
    std::fs::write(dir.join("plan"), "pro 99999999999\n").unwrap();
    std::fs::write(dir.join("sign-in-open"), "1 99999999999\n").unwrap();
    begin();
    // The runs, not the folder's lock.
    let kept: Vec<_> = std::fs::read_dir(&runs)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    assert_eq!(kept.len(), 1);
    let id = serde_json::from_slice::<serde_json::Value>(&std::fs::read(&kept[0]).unwrap()).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    // Asked twice, the run keeps its id, so the page it opened still fills in.
    begin();
    assert_eq!(std::fs::read_dir(&runs).unwrap().count(), 1);
    assert!(String::from_utf8_lossy(&std::fs::read(&kept[0]).unwrap()).contains(&id));
    let out = impeccable(&env, &root, &["critique-storage", "write", "pricing", "report.md"])
        .env("IMPECCABLE_CRITIQUE_META", META)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(fake.record.lock().unwrap().critiques.last().unwrap()["critiqueId"], id.as_str());
    assert!(!kept[0].exists(), "a saved report forgets its begun id");

    // The targets the skill passes: a source path, from a subdirectory, and a dev-server URL.
    let sub = root.join("src");
    std::fs::create_dir_all(sub.join("pages")).unwrap();
    std::fs::write(sub.join("pages/pricing.html"), "<h1>Pricing</h1>\n").unwrap();
    std::fs::write(sub.join("report.md"), "# Report\nCrowded header.\n").unwrap();
    for (cwd, target) in [(&sub, "pages/pricing.html"), (&root, "http://localhost:5173/pricing")] {
        let out = run(&env, cwd, &["critique-storage", "slug", target]);
        assert!(out.status.success(), "{target}: {}", String::from_utf8_lossy(&out.stderr));
        let begun: Vec<_> = std::fs::read_dir(&runs).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(begun.len(), 1, "{target}");
        let id = serde_json::from_slice::<serde_json::Value>(&std::fs::read(&begun[0]).unwrap()).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let out = impeccable(&env, cwd, &["critique-storage", "write", target, "report.md"])
            .env("IMPECCABLE_CRITIQUE_META", META)
            .output()
            .unwrap();
        assert!(out.status.success(), "{target}: {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(fake.record.lock().unwrap().critiques.last().unwrap()["critiqueId"], id.as_str(), "{target}");
        assert!(!begun[0].exists(), "{target}");
    }
    // The next report, not begun, gets an id of its own.
    let out = impeccable(&env, &root, &["critique-storage", "write", "pricing", "report.md"])
        .env("IMPECCABLE_CRITIQUE_META", META)
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_ne!(fake.record.lock().unwrap().critiques.last().unwrap()["critiqueId"], id.as_str());
}

#[test]
fn a_screenshot_job_that_stops_early_still_removes_its_marks_file() {
    let (_fake, env, root) = signed_in("frame-marks-early-exit");
    let account = impeccable_account::config::Account::from_env(&env).unwrap();
    let id = "0b1c2d3e-4f50-4a61-8b72-93a4b5c6d7e8";
    let file = account.dir().join(format!("frame-marks-{id}.json"));
    impeccable_account::store::write_private(&file, br##"{"F1":"#hero"}"##).unwrap();
    // A login that isn't a number stops the job before anything else.
    assert!(run(&env, &root, &["critique-frames", id, "not-a-login", "http://127.0.0.1:9/", "Pricing"]).status.success());
    assert!(!file.exists(), "the marks file must go even when the job stops early");
}
