//! HTTPS transport with explicit timeouts, status handling, and size limits.
//!
//! Downloads go through a trait so tests never call the network. The ureq
//! implementation streams into memory with a hard cap; a response larger than
//! the cap is rejected before it can be written anywhere.

use std::io::Read;
use std::time::Duration;

use crate::error::UpdateError;

/// A minimal read-only HTTP transport.
pub trait Transport {
    fn fetch(&self, url: &str, max_bytes: u64) -> Result<Vec<u8>, UpdateError>;
}

/// The production transport. It follows at most five redirects (GitHub release
/// assets redirect to its object store) and treats every status other than 200
/// as a failure.
pub struct UreqTransport {
    agent: ureq::Agent,
}

impl UreqTransport {
    pub fn new(timeout: Duration) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .http_status_as_error(false)
            .max_redirects(5)
            // Applies to every hop, not just the configured feed URL:
            // ureq checks each redirect target against the same policy.
            .https_only(true)
            .build();
        Self {
            agent: ureq::Agent::new_with_config(config),
        }
    }

    /// Test-only seam for the local plain-HTTP servers used by unit tests.
    /// Production transports are always `https_only(true)`.
    #[cfg(test)]
    fn for_local_http_test(timeout: Duration) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .http_status_as_error(false)
            .max_redirects(5)
            .https_only(false)
            .build();
        Self {
            agent: ureq::Agent::new_with_config(config),
        }
    }

    /// A conservative timeout for a feed read or installer download.
    pub fn default_timeout() -> Duration {
        Duration::from_secs(300)
    }
}

impl Default for UreqTransport {
    fn default() -> Self {
        Self::new(Self::default_timeout())
    }
}

impl Transport for UreqTransport {
    fn fetch(&self, url: &str, max_bytes: u64) -> Result<Vec<u8>, UpdateError> {
        let mut response = self
            .agent
            .get(url)
            .call()
            .map_err(|source| UpdateError::Network {
                url: url.to_string(),
                source,
            })?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(UpdateError::HttpStatus {
                status,
                url: url.to_string(),
            });
        }
        if let Some(length) = response.body().content_length() {
            if length > max_bytes {
                return Err(UpdateError::TooLarge {
                    url: url.to_string(),
                    limit: max_bytes,
                });
            }
        }
        let mut bytes = Vec::new();
        response
            .body_mut()
            .as_reader()
            .take(max_bytes.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|source| UpdateError::Io {
                path: url.to_string(),
                source,
            })?;
        if bytes.len() as u64 > max_bytes {
            return Err(UpdateError::TooLarge {
                url: url.to_string(),
                limit: max_bytes,
            });
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn serve_many(responses: Vec<String>) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for response in responses {
                let Ok((mut socket, _)) = listener.accept() else {
                    return;
                };
                let _ = read_request(&mut socket);
                let _ = std::io::Write::write_all(&mut socket, response.as_bytes());
            }
        });
        format!("http://{address}/latest.json")
    }

    fn serve_once(response: String) -> String {
        serve_many(vec![response])
    }

    fn read_request(socket: &mut std::net::TcpStream) -> std::io::Result<()> {
        use std::io::{BufRead, BufReader};
        let mut reader = BufReader::new(socket.try_clone()?);
        let mut line = String::new();
        while reader.read_line(&mut line)? > 0 {
            if line == "\r\n" {
                break;
            }
            line.clear();
        }
        Ok(())
    }

    fn http_response(status: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[test]
    fn production_agent_keeps_https_only_across_redirects() {
        // ureq applies this agent-level policy in `call_run` for the initial
        // request and again for every redirect hop.
        let transport = UreqTransport::new(Duration::from_secs(2));
        assert!(transport.agent.config().https_only());
    }

    #[test]
    fn production_transport_rejects_plain_http_before_connecting() {
        // The listener exists only to prove no request arrives: `https_only`
        // rejects the local plain-HTTP target before a socket is opened.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{address}/latest.json");

        let error = UreqTransport::new(Duration::from_secs(2))
            .fetch(&url, 1024)
            .unwrap_err();
        match &error {
            UpdateError::Network { source, .. } => {
                assert!(source.to_string().contains("https only"), "{error}");
            }
            other => panic!("expected a blocked network request, got {other:?}"),
        }
        assert!(
            listener.accept().is_err(),
            "production transport must not connect to a plain HTTP target"
        );
    }

    #[test]
    fn local_http_test_seam_reports_expected_http_status() {
        let url = serve_once(http_response("404 Not Found", "missing"));
        let error = UreqTransport::for_local_http_test(Duration::from_secs(2))
            .fetch(&url, 1024)
            .unwrap_err();
        assert!(
            matches!(error, UpdateError::HttpStatus { status: 404, .. }),
            "{error}"
        );

        let url = serve_once(http_response("500 Internal Server Error", "boom"));
        let error = UreqTransport::for_local_http_test(Duration::from_secs(2))
            .fetch(&url, 1024)
            .unwrap_err();
        assert!(
            matches!(error, UpdateError::HttpStatus { status: 500, .. }),
            "{error}"
        );
    }

    #[test]
    fn local_http_test_seam_rejects_a_body_over_the_limit() {
        let body = "x".repeat(4096);
        let url = serve_once(http_response("200 OK", &body));
        let error = UreqTransport::for_local_http_test(Duration::from_secs(2))
            .fetch(&url, 32)
            .unwrap_err();
        assert!(matches!(error, UpdateError::TooLarge { .. }), "{error}");
    }

    #[test]
    fn local_http_test_seam_times_out_instead_of_hanging() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((_socket, _)) = listener.accept() {
                std::thread::sleep(Duration::from_secs(2));
            }
        });
        let url = format!("http://{address}/latest.json");
        let started = Instant::now();
        let error = UreqTransport::for_local_http_test(Duration::from_millis(150))
            .fetch(&url, 1024)
            .unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(1), "{error}");
        assert!(matches!(error, UpdateError::Network { .. }), "{error}");
    }

    #[test]
    fn local_http_test_seam_follows_a_github_style_redirect() {
        let final_body = "{\"ok\":true}";
        let url = serve_many(vec![
            "HTTP/1.1 302 Found\r\nLocation: /asset\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_string(),
            http_response("200 OK", final_body),
        ]);
        let bytes = UreqTransport::for_local_http_test(Duration::from_secs(2))
            .fetch(&url, 1024)
            .unwrap();
        assert_eq!(bytes, final_body.as_bytes());
    }
}
