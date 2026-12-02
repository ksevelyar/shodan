use std::{io::Write, path::PathBuf, time::Duration};

use futures_util::StreamExt;
use html2text::render::TextDecorator;
use serde::Deserialize;

const MAXIMUM_DOWNLOAD_BYTES: usize = 10 * 1024 * 1024;
const MAXIMUM_INLINE_BYTES: usize = 15 * 1024;
const MAXIMUM_INLINE_LINES: usize = 300;
const HTML_RENDER_WIDTH: usize = 120;

#[derive(Deserialize)]
pub(super) struct Arguments {
    url: String,
}

pub(super) async fn fetch(
    arguments: Arguments,
    proxy: Option<&reqwest::Url>,
) -> Result<String, String> {
    let response = send_request(&arguments.url, proxy).await?;
    let url = response.url().clone();
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_owned();
    let content = read_response_body(response).await?;
    tokio::task::spawn_blocking(move || prepare_result(&url, &content_type, content))
        .await
        .map_err(|error| format!("Failed to process response: {error}"))?
}

pub(super) fn describe() -> serde_json::Value {
    serde_json::json!({"type":"function","function":{"name":"fetch","description":"Fetch a URL. Prefer this tool over bash for accessing the web. Returns JSON or text, converts HTML to text with links, and saves large or binary responses to a temporary file.","parameters":{"type":"object","properties":{"url":{"type":"string","description":"HTTP or HTTPS URL"}},"required":["url"]}}})
}

async fn send_request(
    url: &str,
    proxy: Option<&reqwest::Url>,
) -> Result<reqwest::Response, String> {
    let url = reqwest::Url::parse(url).map_err(|error| error.to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("URL must use HTTP or HTTPS".to_owned());
    }
    let mut builder = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(30));
    if let Some(proxy) = proxy {
        builder =
            builder.proxy(reqwest::Proxy::all(proxy.clone()).map_err(|error| error.to_string())?);
    }
    let response = builder
        .build()
        .map_err(|error| error.to_string())?
        .get(url)
        .send()
        .await
        .map_err(|error| format!("Failed to fetch URL: {error}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "Fetch failed: {} returned HTTP {}",
            response.url(),
            response.status()
        ));
    }
    Ok(response)
}

async fn read_response_body(response: reqwest::Response) -> Result<Vec<u8>, String> {
    if response
        .content_length()
        .is_some_and(|length| length > MAXIMUM_DOWNLOAD_BYTES as u64)
    {
        return Err("Response exceeds the 10 MiB download limit".to_owned());
    }
    let mut content = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| format!("Failed to download response: {error}"))?;
        if chunk.len() > MAXIMUM_DOWNLOAD_BYTES - content.len() {
            return Err("Response exceeds the 10 MiB download limit".to_owned());
        }
        content.extend_from_slice(&chunk);
    }
    Ok(content)
}

fn prepare_result(
    url: &reqwest::Url,
    content_type: &str,
    content: Vec<u8>,
) -> Result<String, String> {
    let media_type = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let header = format!("Content-Type: {content_type}");
    let json = media_type == "application/json" || media_type.ends_with("+json");
    let html = media_type == "text/html" || media_type == "application/xhtml+xml";
    if !json && !html && !media_type.starts_with("text/") {
        let path = save_response(&content)?;
        return Ok(format!("{header}\nSaved response to {}", path.display()));
    }
    let content = match String::from_utf8(content) {
        Ok(content) => content,
        Err(error) => {
            let path = save_response(&error.into_bytes())?;
            return Ok(format!(
                "{header}\nResponse is not UTF-8. Saved original response to {}",
                path.display()
            ));
        }
    };
    let content = if html {
        convert_html_to_text(&content, url)?
    } else {
        content
    };
    let preview_end = preview_end(
        &content,
        if json {
            None
        } else {
            Some(MAXIMUM_INLINE_LINES)
        },
    );
    if preview_end == content.len() {
        return Ok(format!("{header}\n\n{content}"));
    }
    let path = save_response(content.as_bytes())?;
    Ok(format!(
        "{header}\nSaved complete response to {}. Use read to inspect it.\n\n{}",
        path.display(),
        &content[..preview_end]
    ))
}

fn convert_html_to_text(content: &str, base: &reqwest::Url) -> Result<String, String> {
    let configuration = html2text::config::with_decorator(InlineLinks::default())
        .raw_mode(true)
        .no_link_wrapping()
        .allow_width_overflow();
    let document = configuration
        .parse_html(content.as_bytes())
        .map_err(|error| format!("Failed to parse HTML: {error}"))?;
    let mut nodes = vec![document.document.clone()];
    while let Some(node) = nodes.pop() {
        if let html2text::Element { name, attrs, .. } = &node.data
            && name.local == html2text::local_name!("a")
        {
            for attribute in &mut *attrs.borrow_mut() {
                if attribute.name.local == html2text::local_name!("href")
                    && let Ok(url) = base.join(&attribute.value)
                {
                    attribute.value = url.as_str().into();
                }
            }
        }
        nodes.extend(node.children.borrow().iter().cloned());
    }
    let tree = configuration
        .dom_to_render_tree(&document)
        .map_err(|error| format!("Failed to parse HTML: {error}"))?;
    configuration
        .render_to_string(tree, HTML_RENDER_WIDTH)
        .map(|text| text.trim().to_owned())
        .map_err(|error| format!("Failed to render HTML: {error}"))
}

#[derive(Clone, Default)]
struct InlineLinks {
    targets: Vec<String>,
}

impl TextDecorator for InlineLinks {
    type Annotation = ();

    fn decorate_link_start(&mut self, url: &str) -> (String, Self::Annotation) {
        self.targets.push(url.to_owned());
        ("[".to_owned(), ())
    }

    fn decorate_link_end(&mut self) -> String {
        let target = self.targets.pop().expect("a link has a target");
        format!("]({target})")
    }

    fn decorate_em_start(&self) -> (String, Self::Annotation) {
        (String::new(), ())
    }

    fn decorate_em_end(&self) -> String {
        String::new()
    }

    fn decorate_strong_start(&self) -> (String, Self::Annotation) {
        (String::new(), ())
    }

    fn decorate_strong_end(&self) -> String {
        String::new()
    }

    fn decorate_strikeout_start(&self) -> (String, Self::Annotation) {
        (String::new(), ())
    }

    fn decorate_strikeout_end(&self) -> String {
        String::new()
    }

    fn decorate_code_start(&self) -> (String, Self::Annotation) {
        (String::new(), ())
    }

    fn decorate_code_end(&self) -> String {
        String::new()
    }

    fn decorate_preformat_first(&self) -> Self::Annotation {}

    fn decorate_preformat_cont(&self) -> Self::Annotation {}

    fn decorate_image(&mut self, _source: &str, title: &str) -> (String, Self::Annotation) {
        (format!("[{title}]"), ())
    }

    fn header_prefix(&self, level: usize) -> String {
        format!("{} ", "#".repeat(level))
    }

    fn quote_prefix(&self) -> String {
        "> ".to_owned()
    }

    fn unordered_item_prefix(&self) -> String {
        "* ".to_owned()
    }

    fn ordered_item_prefix(&self, index: i64) -> String {
        format!("{index}. ")
    }

    fn make_subblock_decorator(&self) -> Self {
        self.clone()
    }
}

fn save_response(content: &[u8]) -> Result<PathBuf, String> {
    let mut file = tempfile::Builder::new()
        .prefix("shodan-fetch-")
        .tempfile()
        .map_err(|error| format!("Failed to create temporary file: {error}"))?;
    file.write_all(content)
        .map_err(|error| format!("Failed to write temporary file: {error}"))?;
    file.keep()
        .map(|(_, path)| path)
        .map_err(|error| format!("Failed to save temporary file: {error}"))
}

fn preview_end(content: &str, line_limit: Option<usize>) -> usize {
    let mut end = content.len().min(MAXIMUM_INLINE_BYTES);
    while !content.is_char_boundary(end) {
        end -= 1;
    }
    if let Some(limit) = line_limit
        && let Some((index, _)) = content.match_indices('\n').nth(limit - 1)
        && index + 1 < content.len()
    {
        end = end.min(index + 1);
    }
    end
}
