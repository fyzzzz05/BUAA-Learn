//! Synchronous school transport. Construct and use on a blocking worker.
use buaa_core::network::{Method, NetworkError, Request, Response, Transport};
use reqwest::{blocking::Client, redirect::Policy};
use std::time::Duration;

pub struct ReqwestTransport {
    client: Client,
}

impl ReqwestTransport {
    pub fn new() -> Result<Self, NetworkError> {
        let client = Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| NetworkError::Transport)?;
        Ok(Self { client })
    }
}

impl Transport for ReqwestTransport {
    fn send(&self, request: &Request) -> Result<Response, NetworkError> {
        let mut outgoing = match request.method {
            Method::Get => self.client.get(&request.url),
            Method::Post => self.client.post(&request.url),
        };
        for (name, value) in &request.headers {
            outgoing = outgoing.header(name, value);
        }
        if let Some(body) = &request.body {
            outgoing = outgoing.json(body);
        }
        let response = outgoing.send().map_err(|_| NetworkError::Transport)?;
        if response.status().is_redirection() {
            return Err(NetworkError::Transport);
        }
        Ok(Response {
            status: response.status().as_u16(),
            body: response.text().map_err(|_| NetworkError::Transport)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread,
    };

    #[test]
    fn sends_get_and_post_json_with_custom_headers() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/school", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            for method in ["GET", "POST"] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut input = BufReader::new(&stream);
                let mut lines = input.by_ref().lines().map(Result::unwrap);
                assert_eq!(lines.next().unwrap(), format!("{method} /school HTTP/1.1"));
                let headers = lines
                    .take_while(|line| !line.is_empty())
                    .map(|s| s.to_ascii_lowercase())
                    .collect::<Vec<_>>();
                assert!(headers.contains(&"x-course: abc".into()));
                if method == "POST" {
                    assert!(headers.contains(&"content-type: application/json".into()));
                    let expected = json!({"name":"课程"}).to_string();
                    let mut body = vec![0; expected.len()];
                    input.read_exact(&mut body).unwrap();
                    assert_eq!(body, expected.as_bytes());
                }
                stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\n{}",
                    )
                    .unwrap();
            }
        });
        let transport = ReqwestTransport::new().unwrap();
        for method in [Method::Get, Method::Post] {
            let response = transport
                .send(&Request {
                    url: url.clone(),
                    method,
                    headers: vec![("X-Course".into(), "abc".into())],
                    body: (method == Method::Post).then(|| json!({"name":"课程"})),
                })
                .unwrap();
            assert_eq!((response.status, response.body.as_str()), (200, "{}"));
        }
        server.join().unwrap();
    }

    #[test]
    fn rejects_redirect_without_contacting_location() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let destination = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let location = destination.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            for line in BufReader::new(&stream).lines() {
                if line.unwrap().is_empty() {
                    break;
                }
            }
            write!(
                stream,
                "HTTP/1.1 302 Found\r\nLocation: http://{location}/\r\nContent-Length: 0\r\n\r\n"
            )
            .unwrap();
        });
        let result = ReqwestTransport::new().unwrap().send(&Request {
            url,
            method: Method::Get,
            headers: vec![],
            body: None,
        });
        assert!(matches!(result, Err(NetworkError::Transport)));
        server.join().unwrap();
        destination.set_nonblocking(true).unwrap();
        assert_eq!(
            destination.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}
