use super::{WebDavClient, WebDavClientError};
use reqwest::{header, Method, StatusCode};
use std::io::Read;

impl WebDavClient {
    pub fn read_versioned_document(
        &self,
        path: &str,
        limit: usize,
    ) -> Result<Option<(String, Option<String>)>, WebDavClientError> {
        let response = self
            .auth_request(Method::GET, &self.base_url().join(path)?)
            .send()
            .map_err(transport)?;
        match response.status() {
            StatusCode::NOT_FOUND => return Ok(None),
            StatusCode::OK => {}
            status => return Err(rejected(status)),
        }
        let tag = response
            .headers()
            .get(header::ETAG)
            .and_then(|v| v.to_str().ok())
            .filter(|v| {
                v.len() >= 2
                    && v.starts_with('"')
                    && v.ends_with('"')
                    && !v[1..v.len() - 1].contains('"')
            })
            .map(str::to_owned);
        let mut bytes = Vec::new();
        response
            .take(limit as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| WebDavClientError::Transport(e.to_string()))?;
        if bytes.len() > limit {
            return Err(WebDavClientError::Serialization("文档超过大小限制".into()));
        }
        let body = String::from_utf8(bytes)
            .map_err(|e| WebDavClientError::Serialization(e.to_string()))?;
        Ok(Some((body, tag)))
    }

    pub fn write_versioned_document(
        &self,
        path: &str,
        body: String,
        tag: Option<&str>,
    ) -> Result<(), WebDavClientError> {
        let request = self
            .auth_request(Method::PUT, &self.base_url().join(path)?)
            .header(header::CONTENT_TYPE, "application/json")
            .body(body);
        let response = match tag {
            Some(tag) => request.header(header::IF_MATCH, tag),
            None => request.header(header::IF_NONE_MATCH, "*"),
        }
        .send()
        .map_err(transport)?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err(rejected(response.status()))
        }
    }
}

fn transport(error: reqwest::Error) -> WebDavClientError {
    WebDavClientError::Transport(error.to_string())
}

fn rejected(status: StatusCode) -> WebDavClientError {
    WebDavClientError::ServerRejected(
        status.as_u16(),
        if status == StatusCode::PRECONDITION_FAILED {
            "远端版本已变化，请重新同步".into()
        } else {
            "统一指令请求失败".into()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::webdav::{credentials::WebDavCredentials, url::WebDavUrl};
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };
    use zeroize::Zeroizing;

    fn serve_once(
        status_line: &str,
        headers: &str,
        body: &str,
    ) -> (String, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let port = listener.local_addr().expect("local addr").port();
        let response = format!(
            "HTTP/1.1 {status_line}\r\nContent-Length: {}\r\n{headers}Connection: close\r\n\r\n{body}",
            body.len()
        );
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let _ = stream.write_all(response.as_bytes());
            String::from_utf8_lossy(&buf[..n]).into_owned()
        });
        (format!("http://127.0.0.1:{port}/dav/"), handle)
    }

    fn client(base: &str) -> WebDavClient {
        WebDavClient::new(
            WebDavUrl::parse(base).expect("url"),
            WebDavCredentials {
                username: "u".into(),
                password: Zeroizing::new("p".into()),
            },
        )
        .expect("client")
    }

    #[test]
    fn write_versioned_document_sends_if_match_and_surfaces_412() {
        let (base, handle) = serve_once("412 Precondition Failed", "", "");
        let err = client(&base)
            .write_versioned_document("instructions.json", "{}".into(), Some("\"v1\""))
            .expect_err("412 must fail");
        let req = handle.join().expect("server thread").to_ascii_lowercase();
        assert!(
            req.contains("if-match: \"v1\""),
            "request missing If-Match: {req}"
        );
        match err {
            WebDavClientError::ServerRejected(412, msg) => assert!(msg.contains("版本已变化")),
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn write_versioned_document_without_tag_sends_if_none_match_star() {
        let (base, handle) = serve_once("201 Created", "", "");
        client(&base)
            .write_versioned_document("instructions.json", "{}".into(), None)
            .expect("201 should succeed");
        let req = handle.join().expect("server thread").to_ascii_lowercase();
        assert!(
            req.contains("if-none-match: *"),
            "request missing If-None-Match: {req}"
        );
    }

    #[test]
    fn read_versioned_document_enforces_size_limit() {
        let (base, handle) = serve_once("200 OK", "ETag: \"v2\"\r\n", "1234567890");
        let err = client(&base)
            .read_versioned_document("instructions.json", 5)
            .expect_err("oversized doc must fail");
        let _ = handle.join();
        assert!(matches!(err, WebDavClientError::Serialization(_)));
    }
}
