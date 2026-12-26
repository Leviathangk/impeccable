//! A critique or audit begun before its report is written.
//!
//! For a signed-in Pro person whose critiques upload, the first storage call of a run
//! (`critique-storage slug`) mints the id the report will upload under, opens the account's
//! page for it, and prints its address. The page waits for that id and fills in when the report
//! and its screenshots arrive. The id is kept per sign-in, project and target in the account's
//! own directory (never in the project), and the upload takes it from there.
//!
//! Signed out, on Free, with uploads off, or where the service doesn't take critiques, nothing
//! is minted, opened or printed, and no request is made before the sign-in and the plan are known.

use crate::config::Account;
use crate::critiques::Report;
use impeccable_common::Io;
use serde_json::{json, Value};

/// A begun run older than this is not the report being written now.
const FRESH_SECS: u64 = 6 * 3600;

fn kind(report: Report) -> &'static str {
    match report {
        Report::Critique => "critique",
        Report::Audit => "audit",
    }
}

fn file(account: &Account, login: u64, report: Report, root: &str, slug: &str) -> std::path::PathBuf {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(format!("{login}\0{}\0{root}\0{slug}", kind(report)).as_bytes());
    let key: String = digest[..12].iter().map(|b| format!("{b:02x}")).collect();
    account.dir().join("runs").join(format!("{key}.json"))
}

/// A random version-4 UUID, the form every critique id takes.
pub(crate) fn new_id() -> Option<String> {
    let mut random = [0u8; 16];
    use ring::rand::{SecureRandom, SystemRandom};
    SystemRandom::new().fill(&mut random).ok()?;
    random[6] = (random[6] & 15) | 64;
    random[8] = (random[8] & 63) | 128;
    let h: String = random.iter().map(|b| format!("{b:02x}")).collect();
    Some(format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]))
}

fn is_id(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == b'-',
            _ => c.is_ascii_hexdigit() && !c.is_ascii_uppercase(),
        })
}

/// The page a begun run opens: `<home>/-/critiques?run=<id>`.
pub fn page(account: &Account, id: &str) -> Option<String> {
    let mut url = url::Url::parse(&format!("{}/-/critiques", account.home_url()?)).ok()?;
    url.query_pairs_mut().append_pair("run", id);
    Some(url.into())
}

/// Whether this session may open a browser on the person's desktop.
fn may_open(io: &Io) -> bool {
    let set = |k: &str| io.env.get(k).is_some_and(|v| !v.is_empty() && v != "0" && v != "false");
    let blocked = ["IMPECCABLE_NO_BROWSER", "CI", "IMPECCABLE_QUESTION_DISABLED", "SSH_CONNECTION", "SSH_TTY"]
        .iter()
        .any(|k| set(k));
    // Elsewhere than macOS and Windows a browser needs a display to show on.
    let display = cfg!(any(target_os = "macos", windows)) || set("DISPLAY") || set("WAYLAND_DISPLAY");
    !blocked && display
}

/// The signed-in login when this run's report would upload to a Pro account. Local reads first;
/// the one request (whether the service takes critiques, cached five minutes) comes last.
fn uploading_pro(io: &Io, root: &str) -> Option<(Account, u64)> {
    let account = Account::from_env(&io.env).ok()?;
    let state = crate::store::Store::new(&account).state().filter(|s| s.signed_in)?;
    // The same files `context`'s `PLAN:` line reads, sign-in offered included.
    crate::plan_hint::at_boot(io)?;
    let root_path = std::path::Path::new(root);
    // A page opened for a report that will never upload would wait for ever: the project keeps
    // no saved reports, or this sign-in can't write critiques.
    if !impeccable_context::critique_storage::report_settings(root).enabled
        || !state.scopes.iter().any(|s| s == crate::oauth::CRITIQUES_SCOPE)
        || !crate::critiques::enabled(io)
        || !crate::uploads::allowed(io, crate::uploads::Kind::Critiques, Some(root_path))
        || !crate::critiques::uploads_offered_for(&account)
    {
        return None;
    }
    Some((account, state.login))
}

/// Begins a run for `target`'s report: mints its id, keeps it, opens its page where a browser
/// may open, and prints one line with the address. Prints nothing when the report wouldn't
/// upload to a Pro account, and never changes the exit code of the command it rides on.
pub fn begin(io: &mut Io, report: Report, root: &str, slug: &str) {
    let Some((account, login)) = uploading_pro(io, root) else { return };
    // A run already begun for this report (the agent asked twice) keeps its id and its open
    // page: a second id would leave the first page waiting for ever.
    let again = begun(&account, login, report, root, slug);
    let id = match again.clone() {
        Some(id) => id,
        None => {
            let Some(id) = new_id() else { return };
            let path = file(&account, login, report, root, slug);
            let Some(dir) = path.parent() else { return };
            if crate::store::private_dir(&account.dir()).is_err() || crate::store::private_dir(dir).is_err() {
                return;
            }
            let kept = json!({"id": id, "at": crate::session::now()}).to_string();
            match keep_first(&path, &kept) {
                Kept::Ours => id,
                // Another call for the same report got there first: its id, its open page.
                Kept::Theirs => match begun(&account, login, report, root, slug) {
                    Some(theirs) => {
                        let Some(url) = page(&account, &theirs) else { return };
                        io.out(&format!("This {}'s page fills in when the report is saved: {url}\n", kind(report)));
                        return;
                    }
                    // What was there had gone stale: this run takes the place.
                    None if crate::store::write_private(&path, kept.as_bytes()).is_ok() => id,
                    None => return,
                },
                Kept::Failed => return,
            }
        }
    };
    // A service with no account pages here (a development one) still gets the id.
    let Some(url) = page(&account, &id) else { return };
    let opened = again.is_none() && may_open(io) && crate::open_browser(&url);
    let what = kind(report);
    io.out(&if opened {
        format!("Opened this {what}'s page; it fills in when the report is saved: {url}\n")
    } else {
        format!("This {what}'s page fills in when the report is saved: {url}\n")
    })
}

enum Kept {
    Ours,
    Theirs,
    Failed,
}

/// Writes `kept` to `path` only when nothing is there yet, so two overlapping calls for one
/// report never both mint and open an id: the private file is written aside, then linked into
/// place, which fails when another call's file is already there.
fn keep_first(path: &std::path::Path, kept: &str) -> Kept {
    let Some(name) = path.file_name() else { return Kept::Failed };
    let aside = path.with_file_name(format!(".{}.{}", name.to_string_lossy(), std::process::id()));
    if crate::store::write_private(&aside, kept.as_bytes()).is_err() {
        return Kept::Failed;
    }
    let linked = std::fs::hard_link(&aside, path);
    let _ = std::fs::remove_file(&aside);
    match linked {
        Ok(()) => Kept::Ours,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Kept::Theirs,
        Err(_) => Kept::Failed,
    }
}

/// The id begun for this report, if one was begun for the same sign-in, project and target
/// within [`FRESH_SECS`].
pub(crate) fn begun(account: &Account, login: u64, report: Report, root: &str, slug: &str) -> Option<String> {
    let bytes = crate::store::read_private(&file(account, login, report, root, slug)).ok()??;
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    let at = v["at"].as_u64()?;
    let now = crate::session::now();
    let id = v["id"].as_str().filter(|id| is_id(id))?;
    (at <= now && now - at <= FRESH_SECS).then(|| id.to_string())
}

/// Forgets the begun id once the service has the report under it.
pub(crate) fn finish(account: &Account, login: u64, report: Report, root: &str, slug: &str, id: &str) {
    if begun(account, login, report, root, slug).as_deref() == Some(id) {
        let _ = std::fs::remove_file(file(account, login, report, root, slug));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_of_two_overlapping_calls_keeps_its_id() {
        let dir = std::env::temp_dir().join(format!("impeccable-keep-first-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("run.json");
        assert!(matches!(keep_first(&path, r#"{"id":"a"}"#), Kept::Ours));
        assert!(matches!(keep_first(&path, r#"{"id":"b"}"#), Kept::Theirs));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), r#"{"id":"a"}"#);
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 1, "no file written aside is left: {left:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ids_are_lowercase_v4_uuids() {
        for _ in 0..20 {
            let id = new_id().unwrap();
            assert!(is_id(&id), "{id}");
            assert_eq!(&id[14..15], "4");
            assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"));
        }
        assert!(!is_id("11111111-2222-4333-8444-55555555555"));
        assert!(!is_id("11111111-2222-4333-8444-55555555555A"));
        assert!(!is_id("../../../../../../../../etc/passwd000"));
    }

    #[test]
    fn page_is_the_run_address_on_known_hosts_only() {
        let mut account = Account::from_env(&[("IMPECCABLE_HOME".to_string(), "/nonexistent".to_string())].into_iter().collect()).unwrap();
        account.issuer = crate::config::DEFAULT_ACCOUNT_URL.to_string();
        assert_eq!(
            page(&account, "11111111-2222-4333-8444-555555555555").as_deref(),
            Some("https://app.impeccable.style/app/-/critiques?run=11111111-2222-4333-8444-555555555555")
        );
        account.issuer = "http://127.0.0.1:9".to_string();
        assert_eq!(page(&account, "11111111-2222-4333-8444-555555555555"), None);
    }

    #[test]
    fn no_browser_opens_under_ci_ssh_or_the_question_switch() {
        for key in ["IMPECCABLE_NO_BROWSER", "CI", "IMPECCABLE_QUESTION_DISABLED", "SSH_CONNECTION", "SSH_TTY"] {
            let (io, _) = Io::captured("", std::path::PathBuf::from("/"), [(key.to_string(), "1".to_string())].into_iter().collect());
            assert!(!may_open(&io), "{key}");
        }
        let (io, _) = Io::captured("", std::path::PathBuf::from("/"), [("CI".to_string(), "0".to_string()), ("DISPLAY".to_string(), ":0".to_string())].into_iter().collect());
        assert!(may_open(&io));
        if !cfg!(any(target_os = "macos", windows)) {
            let (io, _) = Io::captured("", std::path::PathBuf::from("/"), Default::default());
            assert!(!may_open(&io), "no display, no browser");
        }
    }
}
