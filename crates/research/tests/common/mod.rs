//! Test helpers shared by the integration tests.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Mutex;

use tapestry_research::{Http, HttpReq, HttpResp};

pub fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A recorded response: `<name>` as the body, with headers from
/// `<stem>.headers` (curl `-D` output) when that file exists.
pub fn recorded(name: &str) -> HttpResp {
    let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
    let headers_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/{stem}.headers"));
    let headers = std::fs::read_to_string(headers_path)
        .map(|text| {
            text.lines()
                .filter_map(|l| l.split_once(':'))
                .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
                .collect()
        })
        .unwrap_or_default();
    HttpResp { status: 200, headers, body: fixture(name) }
}

pub fn resp(status: u16, headers: &[(&str, &str)], body: &str) -> HttpResp {
    HttpResp {
        status,
        headers: headers.iter().map(|(k, v)| (k.to_ascii_lowercase(), v.to_string())).collect(),
        body: body.to_owned(),
    }
}

/// Answers every request with the next queued response (the last one
/// repeats) and records the requests.
pub struct FakeHttp {
    pub answers: Mutex<Vec<Result<HttpResp, String>>>,
    pub sent: Mutex<Vec<HttpReq>>,
}

impl FakeHttp {
    pub fn new(answers: Vec<Result<HttpResp, String>>) -> Self {
        FakeHttp { answers: Mutex::new(answers), sent: Mutex::new(Vec::new()) }
    }

    pub fn calls(&self) -> usize {
        self.sent.lock().unwrap().len()
    }
}

impl Http for FakeHttp {
    fn send(&self, req: HttpReq) -> Result<HttpResp, String> {
        self.sent.lock().unwrap().push(req);
        let mut answers = self.answers.lock().unwrap();
        if answers.len() > 1 { answers.remove(0) } else { answers[0].clone() }
    }
}

/// A fresh, empty directory under the system temp dir.
pub fn temp_dir(tag: &str) -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("tapestry-research-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
