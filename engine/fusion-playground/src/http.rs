use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpStream,
    time::Duration,
};

use serde_json::{Value, json};

use crate::api::App;

const MAX_HEADER: u64 = 8192;
const MAX_BODY: usize = 32768;
const MAX_TSV_BODY: usize = 8 * 1024 * 1024;

pub struct Request {
    pub method: String,
    pub target: String,
    pub body: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Error(pub &'static str, pub &'static str);

pub const BAD_REQUEST: Error = Error("400 Bad Request", "请求格式有误。");
const TOO_LARGE: Error = Error("413 Content Too Large", "请求超过大小限制。");
const FORBIDDEN: Error = Error("403 Forbidden", "请从试用台的本机地址访问。");

impl Request {
    pub fn read(mut input: impl BufRead, authority: &str) -> Result<Self, Error> {
        let mut header = Vec::new();
        let mut limited = (&mut input).take(MAX_HEADER + 1);
        loop {
            let start = header.len();
            if limited
                .read_until(b'\n', &mut header)
                .map_err(|_| BAD_REQUEST)?
                == 0
            {
                return Err(BAD_REQUEST);
            }
            if header.len() as u64 > MAX_HEADER {
                return Err(TOO_LARGE);
            }
            if &header[start..] == b"\r\n" {
                break;
            }
        }
        let header = std::str::from_utf8(&header).map_err(|_| BAD_REQUEST)?;
        let mut lines = header.trim_end_matches("\r\n").split("\r\n");
        let mut parts = lines.next().ok_or(BAD_REQUEST)?.split(' ');
        let (Some(method), Some(target), Some("HTTP/1.0" | "HTTP/1.1"), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(BAD_REQUEST);
        };
        if !target.starts_with('/') || target.bytes().any(|b| !b.is_ascii_graphic() || b == b'#') {
            return Err(BAD_REQUEST);
        }

        let mut host = None;
        let mut origin = None;
        let mut length = None;
        let mut content_type = None;
        for line in lines {
            let (name, value) = line.split_once(':').ok_or(BAD_REQUEST)?;
            let value = value.trim_matches([' ', '\t']);
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                || value.chars().any(|ch| ch.is_control() && ch != '\t')
            {
                return Err(BAD_REQUEST);
            }
            let field = match name.to_ascii_lowercase().as_str() {
                "host" => &mut host,
                "origin" => &mut origin,
                "content-length" => &mut length,
                "content-type" => &mut content_type,
                "transfer-encoding" => return Err(BAD_REQUEST),
                _ => continue,
            };
            if field.replace(value).is_some() {
                return Err(BAD_REQUEST);
            }
        }
        if host != Some(authority)
            || origin.is_some_and(|value| value != format!("http://{authority}"))
        {
            return Err(FORBIDDEN);
        }
        let size = match length {
            Some(value) if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) => {
                value.parse::<usize>().map_err(|_| TOO_LARGE)?
            }
            Some(_) => return Err(BAD_REQUEST),
            None => 0,
        };
        let tsv_upload = method == "POST" && target == "/api/memory/import";
        let (limit, expected_type, type_error) = if tsv_upload {
            (
                MAX_TSV_BODY,
                "application/octet-stream",
                "请上传 TSV 文件。",
            )
        } else {
            (MAX_BODY, "application/json", "请提交 JSON。")
        };
        if size > limit {
            return Err(TOO_LARGE);
        }
        if method == "POST" {
            if !content_type.is_some_and(|value| {
                value
                    .split(';')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .eq_ignore_ascii_case(expected_type)
            }) {
                return Err(Error("415 Unsupported Media Type", type_error));
            }
            if length.is_none() {
                return Err(Error("411 Length Required", "请提供请求长度。"));
            }
        } else if size > 0 {
            return Err(BAD_REQUEST);
        }
        let mut body = vec![0; size];
        input.read_exact(&mut body).map_err(|_| BAD_REQUEST)?;
        Ok(Self {
            method: method.into(),
            target: target.into(),
            body,
        })
    }
}

pub struct Response {
    status: &'static str,
    content_type: &'static str,
    body: Vec<u8>,
    attachment: Option<&'static str>,
}

impl Response {
    pub fn data(content_type: &'static str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: "200 OK",
            content_type,
            body: body.into(),
            attachment: None,
        }
    }

    pub fn json(value: Value) -> Self {
        Self::data("application/json; charset=utf-8", value.to_string())
    }

    pub fn created(value: Value) -> Self {
        Self {
            status: "201 Created",
            ..Self::json(value)
        }
    }

    pub fn error(Error(status, message): Error) -> Self {
        Self {
            status,
            ..Self::json(json!({"error": message}))
        }
    }

    pub fn download(mut self, filename: &'static str) -> Self {
        self.attachment = Some(filename);
        self
    }

    fn write(self, mut output: impl Write) -> io::Result<()> {
        write!(
            output,
            "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n\
            Connection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
            Referrer-Policy: no-referrer\r\n\
            Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'\r\n",
            self.status,
            self.content_type,
            self.body.len()
        )?;
        if let Some(filename) = self.attachment {
            write!(
                output,
                "Content-Disposition: attachment; filename={filename}\r\n"
            )?;
        }
        output.write_all(b"\r\n")?;
        output.write_all(&self.body)
    }
}

pub fn serve(mut stream: TcpStream, app: &App) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let response = match Request::read(BufReader::new(&mut stream), &app.authority) {
        Ok(request) => app.route(request),
        Err(error) => Response::error(error),
    };
    response.write(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_target_and_exact_json_body() {
        let request = Request::read(
            &b"POST /api/feedback HTTP/1.1\r\nHost: local\r\nOrigin: http://local\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}"[..],
            "local",
        ).unwrap();
        assert_eq!(request.method, "POST");
        assert_eq!(request.target, "/api/feedback");
        assert_eq!(request.body, b"{}");
    }

    #[test]
    fn rejects_oversize_headers_and_body() {
        let header = format!("GET /{} HTTP/1.1\r\n", "a".repeat(MAX_HEADER as usize));
        let body = format!(
            "POST / HTTP/1.1\r\nHost: local\r\nContent-Length: {}\r\n\r\n",
            MAX_BODY + 1
        );
        for input in [header, body] {
            assert_eq!(
                Request::read(input.as_bytes(), "local").err(),
                Some(TOO_LARGE)
            );
        }
    }

    #[test]
    fn rejects_foreign_host_or_origin() {
        for headers in ["Host: other", "Host: local\r\nOrigin: http://other"] {
            let input = format!("GET / HTTP/1.1\r\n{headers}\r\n\r\n");
            assert_eq!(
                Request::read(input.as_bytes(), "local").err(),
                Some(FORBIDDEN)
            );
        }
    }

    #[test]
    fn rejects_incomplete_or_ambiguous_requests() {
        for headers in [
            "Host: local\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\n{}",
            "Host: local\r\nTransfer-Encoding: chunked\r\n\r\n",
            "Host: local\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{",
            "Host: local\r\n",
        ] {
            let input = format!("POST / HTTP/1.1\r\n{headers}");
            assert_eq!(
                Request::read(input.as_bytes(), "local").err(),
                Some(BAD_REQUEST)
            );
        }
    }
}
