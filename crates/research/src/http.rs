//! The one door to the network, as a trait so tests replay recorded
//! responses instead.

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpBody {
    /// `application/x-www-form-urlencoded`.
    Form(Vec<(String, String)>),
    /// A JSON document, sent as `application/json`.
    Json(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpReq {
    pub method: Method,
    /// Without the query string; `query` is encoded by the client.
    pub url: String,
    pub query: Vec<(String, String)>,
    pub headers: Vec<(String, String)>,
    pub body: Option<HttpBody>,
}

impl HttpReq {
    pub fn get(url: &str) -> Self {
        HttpReq {
            method: Method::Get,
            url: url.to_owned(),
            query: Vec::new(),
            headers: Vec::new(),
            body: None,
        }
    }

    pub fn query(mut self, key: &str, value: &str) -> Self {
        self.query.push((key.to_owned(), value.to_owned()));
        self
    }

    pub fn header(mut self, key: &str, value: &str) -> Self {
        self.headers.push((key.to_owned(), value.to_owned()));
        self
    }

    /// The query parameter's value, if set.
    pub fn param(&self, key: &str) -> Option<&str> {
        self.query.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResp {
    pub status: u16,
    /// Header names in lowercase.
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl HttpResp {
    pub fn ok(body: &str) -> Self {
        HttpResp {
            status: 200,
            headers: Vec::new(),
            body: body.to_owned(),
        }
    }

    /// The first header named `name` (any case).
    pub fn header(&self, name: &str) -> Option<&str> {
        let name = name.to_ascii_lowercase();
        self.headers.iter().find(|(k, _)| *k == name).map(|(_, v)| v.trim())
    }
}

/// Sends one request and waits for the whole response. `Err` only for
/// transport failures; every HTTP status comes back as a response.
pub trait Http: Send + Sync {
    fn send(&self, req: HttpReq) -> Result<HttpResp, String>;
}

pub const USER_AGENT: &str = "TapestryCanvas/0.1 (+mailto:kaelen1cook@gmail.com)";

/// The real client: one shared `ureq::Agent`.
pub struct UreqHttp {
    agent: ureq::Agent,
}

impl UreqHttp {
    pub fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .user_agent(USER_AGENT)
            .http_status_as_error(false)
            .build()
            .into();
        UreqHttp { agent }
    }
}

impl Default for UreqHttp {
    fn default() -> Self {
        Self::new()
    }
}

impl Http for UreqHttp {
    fn send(&self, req: HttpReq) -> Result<HttpResp, String> {
        let result = match req.method {
            Method::Get => {
                let mut r = self.agent.get(&req.url);
                for (k, v) in &req.query {
                    r = r.query(k, v);
                }
                for (k, v) in &req.headers {
                    r = r.header(k, v);
                }
                r.call()
            }
            Method::Post => {
                let mut r = self.agent.post(&req.url);
                for (k, v) in &req.query {
                    r = r.query(k, v);
                }
                for (k, v) in &req.headers {
                    r = r.header(k, v);
                }
                match req.body {
                    Some(HttpBody::Form(form)) => {
                        r.send_form(form.iter().map(|(k, v)| (k.as_str(), v.as_str())))
                    }
                    Some(HttpBody::Json(json)) => r.header("Content-Type", "application/json").send(json),
                    None => r.send_empty(),
                }
            }
        };
        let mut resp = result.map_err(|e| e.to_string())?;
        let headers = resp
            .headers()
            .iter()
            .filter_map(|(k, v)| Some((k.as_str().to_ascii_lowercase(), v.to_str().ok()?.to_owned())))
            .collect();
        let status = resp.status().as_u16();
        let body = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
        Ok(HttpResp { status, headers, body })
    }
}
