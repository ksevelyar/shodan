use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use futures_util::StreamExt;
use htmd::element_handler::{Context, ContextKind, Element, Handlers};
use serde::Deserialize;

const MAXIMUM_DOWNLOAD_BYTES: usize = 20 * 1024 * 1024;
const MAXIMUM_INLINE_BYTES: usize = 20 * 1024;
const MAXIMUM_INLINE_LINES: usize = 300;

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
    serde_json::json!({"type":"function","function":{"name":"fetch","description":"Fetch a URL. Prefer this tool over bash for accessing the web. Converts HTML to text with links. Large text includes a preview and a saved-file path; binary responses are saved to a file.","parameters":{"type":"object","properties":{"url":{"type":"string","description":"HTTP or HTTPS URL"}},"required":["url"]}}})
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
        let hint = if response.status() == reqwest::StatusCode::FORBIDDEN {
            ", try playwright-cli."
        } else {
            ""
        };
        return Err(format!(
            "Fetch failed: {} returned HTTP {}{hint}",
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
        return Err("Response exceeds the 20 MiB download limit".to_owned());
    }
    let mut content = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| format!("Failed to download response: {error}"))?;
        if chunk.len() > MAXIMUM_DOWNLOAD_BYTES - content.len() {
            return Err("Response exceeds the 20 MiB download limit".to_owned());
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
    let json = media_type == "application/json" || media_type.ends_with("+json");
    let html = media_type == "text/html" || media_type == "application/xhtml+xml";
    if !json && !html && !media_type.starts_with("text/") {
        let (path, overwritten) = save_response(&content, url)?;
        return Ok(describe_saved_response(&path, overwritten, content.len()));
    }
    let content = match String::from_utf8(content) {
        Ok(content) => content,
        Err(error) => {
            let content = error.into_bytes();
            let (path, overwritten) = save_response(&content, url)?;
            return Ok(format!(
                "Response is not UTF-8. {}",
                describe_saved_response(&path, overwritten, content.len())
            ));
        }
    };
    let content = if html {
        convert_html_to_text(&content, url)?
    } else {
        content
    };
    let preview_end = preview_end(&content);
    if preview_end == content.len() {
        return Ok(content);
    }
    let (path, overwritten) = save_response(content.as_bytes(), url)?;
    let preview = &content[..preview_end];
    let lines = content.lines().count();
    let kib = content.len().div_ceil(1024);
    let offset = preview.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let replacement = if overwritten {
        ", replacing the existing file"
    } else {
        ""
    };
    Ok(format!(
        "{preview}\n[Preview truncated. The complete response was saved to `{}`{replacement} (lines: {lines}, size: {kib} KiB). Continue with `read` using offset {offset}, or use `grep` to search the file.]",
        path.display()
    ))
}

fn convert_html_to_text(content: &str, base: &reqwest::Url) -> Result<String, String> {
    let base = base.clone();
    let converter = htmd::HtmlToMarkdown::builder()
        .skip_tags(vec![
            "head", "script", "style", "noscript", "template", "img", "svg",
        ])
        .add_handler(
            vec!["a"],
            move |handlers: &dyn Handlers, element: &Element| {
                let Some(href) = element.node.attr("href") else {
                    return handlers.fallback(element);
                };
                let Ok(url) = base.join(&href) else {
                    return handlers.fallback(element);
                };
                let label = handlers.walk_children_content(
                    element.node,
                    Context {
                        kind: ContextKind::Inline,
                        ..element.context
                    },
                );
                let label = label.trim();
                if label.is_empty() {
                    return None;
                }
                let destination = url.as_str().replace('(', "%28").replace(')', "%29");
                Some(format!("[{label}]({destination})").into())
            },
        )
        .build();
    converter
        .convert(content)
        .map_err(|error| format!("Failed to convert HTML: {error}"))
}

fn save_response(content: &[u8], url: &reqwest::Url) -> Result<(PathBuf, bool), String> {
    let directory = Path::new("/tmp/shodan");
    fs::create_dir_all(directory)
        .map_err(|error| format!("Failed to create temporary directory: {error}"))?;
    let host = url
        .host_str()
        .ok_or("The URL has no host")?
        .trim_matches(['[', ']'])
        .replace(['.', ':'], "-");
    let url_path = url.path().trim_matches('/').replace('/', "-");
    let filename = if url_path.is_empty() {
        host
    } else {
        format!("{host}-{url_path}")
    };
    let path = directory.join(filename);
    let overwritten = match fs::symlink_metadata(&path) {
        Ok(_) => true,
        Err(error) if error.kind() == ErrorKind::NotFound => false,
        Err(error) => return Err(format!("Failed to inspect temporary file: {error}")),
    };
    let mut file = tempfile::NamedTempFile::new_in(directory)
        .map_err(|error| format!("Failed to create temporary file: {error}"))?;
    file.write_all(content)
        .map_err(|error| format!("Failed to write temporary file: {error}"))?;
    file.persist(&path)
        .map_err(|error| format!("Failed to save temporary file: {error}"))?;
    Ok((path, overwritten))
}

fn describe_saved_response(path: &Path, overwritten: bool, bytes: usize) -> String {
    let kib = bytes.div_ceil(1024);
    let replacement = if overwritten {
        ", replacing the existing file"
    } else {
        ""
    };
    format!(
        "The complete response was saved to `{}`{replacement} ({kib} KiB). Use `read` or `grep` to inspect it.",
        path.display()
    )
}

fn preview_end(content: &str) -> usize {
    let mut end = content.len().min(MAXIMUM_INLINE_BYTES);
    while !content.is_char_boundary(end) {
        end -= 1;
    }
    if let Some((index, _)) = content[..end]
        .match_indices('\n')
        .nth(MAXIMUM_INLINE_LINES - 1)
        && index + 1 < content.len()
    {
        end = index + 1;
    }
    end
}
