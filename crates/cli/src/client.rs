use std::ops::ControlFlow;

use circus_http::RequestExt as _;
use misstep::{Result, ResultExt, bail};
use reqwest::{Method, header::ACCEPT};
use serde_json::{Value, json};

pub(super) struct ApiClient {
  client:   reqwest::Client,
  base_url: reqwest::Url,
  api_key:  Option<String>,
}

impl ApiClient {
  pub(super) fn new(
    mut base_url: reqwest::Url,
    api_key: Option<String>,
  ) -> Result<Self> {
    if !base_url.path().ends_with('/') {
      let path = format!("{}/", base_url.path());
      base_url.set_path(&path);
    }

    Ok(Self {
      client: circus_http::transfer().build()?,
      base_url,
      api_key,
    })
  }

  pub(super) async fn get(
    &self,
    path: &str,
    auth_required: bool,
  ) -> Result<Value> {
    self.send(Method::GET, path, None, auth_required).await
  }

  pub(super) async fn post(
    &self,
    path: &str,
    body: Value,
    auth_required: bool,
  ) -> Result<Value> {
    self
      .send(Method::POST, path, Some(body), auth_required)
      .await
  }

  pub(super) async fn put(
    &self,
    path: &str,
    body: Value,
    auth_required: bool,
  ) -> Result<Value> {
    self
      .send(Method::PUT, path, Some(body), auth_required)
      .await
  }

  pub(super) async fn delete(
    &self,
    path: &str,
    auth_required: bool,
  ) -> Result<Value> {
    self.send(Method::DELETE, path, None, auth_required).await
  }

  pub(super) async fn get_sse(
    &self,
    path: &str,
    auth_required: bool,
    mut on_line: impl FnMut(&str) -> Result<ControlFlow<()>>,
  ) -> Result<()> {
    let (url, request) = self.request(Method::GET, path, auth_required)?;
    let mut response = request
      .header(ACCEPT, "text/event-stream")
      .send_redacted()
      .await?;
    let status = response.status();

    if !status.is_success() {
      let text = response
        .text()
        .await
        .with_context(|| format!("reading response body for GET {url}"))?;
      bail!("GET {url} failed with {status}: {}", response_error(&text));
    }

    let mut buffer = Vec::new();
    let mut parser = SseParser::default();

    while let Some(chunk) = response
      .chunk()
      .await
      .with_context(|| format!("streaming response body for GET {url}"))?
    {
      buffer.extend_from_slice(&chunk);

      let mut offset = 0;
      while let Some(rel) = buffer[offset..].iter().position(|&b| b == b'\n') {
        let end = offset + rel;
        let control = parser.push_line(&buffer[offset..end], &mut on_line)?;
        offset = end + 1;

        if control.is_break() {
          return Ok(());
        }
      }

      if offset > 0 {
        buffer.drain(..offset);
      }
    }

    if !buffer.is_empty() {
      let _ = parser.push_line(&buffer, &mut on_line)?;
    }

    let _ = parser.dispatch(&mut on_line)?;
    Ok(())
  }

  async fn send(
    &self,
    method: Method,
    path: &str,
    body: Option<Value>,
    auth_required: bool,
  ) -> Result<Value> {
    let (url, mut request) =
      self.request(method.clone(), path, auth_required)?;
    if let Some(body) = body {
      request = request.json(&body);
    }

    let response = request.send_redacted().await?;
    let status = response.status();
    let text = response
      .text()
      .await
      .with_context(|| format!("reading response body for {method} {url}"))?;

    if !status.is_success() {
      bail!(
        "{method} {url} failed with {status}: {}",
        response_error(&text)
      );
    }

    if text.trim().is_empty() {
      return Ok(json!({}));
    }
    serde_json::from_str(&text).map_or_else(|_| Ok(json!({ "body": text })), Ok)
  }

  fn request(
    &self,
    method: Method,
    path: &str,
    auth_required: bool,
  ) -> Result<(reqwest::Url, reqwest::RequestBuilder)> {
    if auth_required && self.api_key.is_none() {
      bail!("missing API key: pass --api-key or set CIRCUS_API_KEY");
    }

    let url = self.endpoint(path)?;
    let mut request = self.client.request(method, url.clone());
    if let Some(api_key) = &self.api_key {
      request = request.bearer_auth(api_key);
    }

    Ok((url, request))
  }

  fn endpoint(&self, path: &str) -> Result<reqwest::Url> {
    self
      .base_url
      .join(path.trim_start_matches('/'))
      .with_context(|| format!("invalid endpoint path: {path}"))
      .erase()
  }
}

#[derive(Default)]
struct SseParser {
  event: Option<String>,
  data:  Vec<String>,
}

impl SseParser {
  fn push_line(
    &mut self,
    raw: &[u8],
    on_line: &mut impl FnMut(&str) -> Result<ControlFlow<()>>,
  ) -> Result<ControlFlow<()>> {
    let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
    let line = String::from_utf8_lossy(raw);

    if line.is_empty() {
      return self.dispatch(on_line);
    }

    if line.starts_with(':') {
      return Ok(ControlFlow::Continue(()));
    }

    let (field, value) = match line.split_once(':') {
      Some((field, rest)) => (field, rest.strip_prefix(' ').unwrap_or(rest)),
      None => (line.as_ref(), ""),
    };

    match field {
      "event" => self.event = Some(value.to_string()),
      "data" => self.data.push(value.to_string()),
      _ => {},
    }

    Ok(ControlFlow::Continue(()))
  }

  fn dispatch(
    &mut self,
    on_line: &mut impl FnMut(&str) -> Result<ControlFlow<()>>,
  ) -> Result<ControlFlow<()>> {
    let event = self.event.take();

    if self.data.is_empty() {
      return Ok(ControlFlow::Continue(()));
    }

    let data = self.data.join("\n");
    self.data.clear();

    match event.as_deref() {
      Some("done") => Ok(ControlFlow::Break(())),
      Some("error") => bail!("{data}"),
      _ => on_line(&data),
    }
  }
}

fn response_error(text: &str) -> String {
  if text.trim().is_empty() {
    return "empty response body".to_string();
  }
  if let Ok(value) = serde_json::from_str::<Value>(text) {
    if let Some(error) = value.get("error").and_then(Value::as_str) {
      return error.to_string();
    }
    if let Some(message) = value.get("message").and_then(Value::as_str) {
      return message.to_string();
    }
  }
  text.to_string()
}
