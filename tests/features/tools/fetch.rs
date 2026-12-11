use crate::features::support::{build_app_snapshot, build_test_app};
use axum::{
    Router,
    body::Body,
    http::{HeaderValue, Response, header},
    routing::get,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::super::support::{
    RecordedProvider, get_tool_output, read_history, receive_request, send_response_bytes,
};

static WEB_SERVER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const JSON_CALL: &str =
    include_str!("../fixtures/fetch_json/openai/v1-responses/0001.response.txt");
const HTML_CALL: &str =
    include_str!("../fixtures/fetch_html/openai/v1-responses/0001.response.txt");
const MARKDOWN_CALL: &str =
    include_str!("../fixtures/fetch_openai/openai/v1-responses/0001.response.txt");
const IMAGE_CALL: &str =
    include_str!("../fixtures/fetch_image/openai/v1-responses/0001.response.txt");
const UNAVAILABLE_CALL: &str =
    include_str!("../fixtures/fetch_unavailable/openai/v1-responses/0001.response.txt");

async fn serve(content_type: &'static str, content: Vec<u8>) -> tokio::task::JoinHandle<()> {
    let router = Router::new().fallback(get(move || {
        let content = content.clone();
        async move {
            let mut response = Response::new(Body::from(content));
            response
                .headers_mut()
                .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
            response
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:18365")
        .await
        .expect("the webpage server binds");
    tokio::spawn(async move {
        axum::serve(listener, router)
            .await
            .expect("the webpage server runs");
    })
}

async fn proxy() -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the proxy binds");
    let address = listener.local_addr().expect("the proxy has an address");
    let task = tokio::spawn(async move {
        let (mut client, _) = listener
            .accept()
            .await
            .expect("the proxy receives a connection");
        let mut greeting = [0; 2];
        client
            .read_exact(&mut greeting)
            .await
            .expect("the proxy receives a greeting");
        let mut methods = vec![0; usize::from(greeting[1])];
        client
            .read_exact(&mut methods)
            .await
            .expect("the proxy receives methods");
        client
            .write_all(&[5, 0])
            .await
            .expect("the proxy accepts the greeting");
        let mut request = [0; 10];
        client
            .read_exact(&mut request)
            .await
            .expect("the proxy receives the destination");
        let destination = std::net::SocketAddr::from((
            [request[4], request[5], request[6], request[7]],
            u16::from_be_bytes([request[8], request[9]]),
        ));
        let mut target = tokio::net::TcpStream::connect(destination)
            .await
            .expect("the proxy reaches the webpage");
        client
            .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0])
            .await
            .expect("the proxy accepts the connection");
        let _ = tokio::io::copy_bidirectional(&mut client, &mut target).await;
    });
    (address, task)
}

fn saved_path(result: &str) -> &std::path::Path {
    let line = result
        .lines()
        .find(|line| line.starts_with("Saved "))
        .expect("the result has a file path");
    let path = line
        .strip_prefix("Saved complete response to ")
        .or_else(|| line.strip_prefix("Saved response to "))
        .expect("the result identifies the saved response");
    std::path::Path::new(
        path.split(". Use read")
            .next()
            .expect("the result contains a path"),
    )
}

#[tokio::test]
async fn user_fetches_json() {
    let _guard = WEB_SERVER.lock().await;
    let server = serve("application/json", br#"{"message":"Hello"}"#.to_vec()).await;
    let (provider_address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&provider_address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "fetch,read"])
        .run();
    application
        .send_message("Use fetch to retrieve http://127.0.0.1:18365/json and report the message.");
    let request = receive_request(&mut requests).await;
    send_response_bytes(&request, JSON_CALL).await;
    let request = receive_request(&mut requests).await;
    let result = get_tool_output(&request, "fetch")
        .as_str()
        .expect("the result is text");
    assert!(result.contains(r#"{"message":"Hello"}"#));
    application
        .wait_for_screen(|screen| {
            read_history(screen).contains("fetch http://127.0.0.1:18365/json")
        })
        .await;
    send_response_bytes(
        &request,
        include_str!("../fixtures/fetch_json/openai/v1-responses/0002.response.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("The message is:"))
        .await;
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn user_fetches_html() {
    let _guard = WEB_SERVER.lock().await;
    let server = serve(
        "text/html",
        br#"<p>Read <a href="/guide">the guide</a>.</p>"#.to_vec(),
    )
    .await;
    let (provider_address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&provider_address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "fetch,read"])
        .run();
    application.send_message(
        "Use fetch to retrieve the HTML at http://127.0.0.1:18365/html and report the link.",
    );
    let request = receive_request(&mut requests).await;
    send_response_bytes(&request, HTML_CALL).await;
    let request = receive_request(&mut requests).await;
    let result = get_tool_output(&request, "fetch")
        .as_str()
        .expect("the result is text");
    assert!(result.contains("[the guide](http://127.0.0.1:18365/guide)"));
    send_response_bytes(
        &request,
        include_str!("../fixtures/fetch_html/openai/v1-responses/0002.response.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("The link is"))
        .await;
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn user_fetches_large_markdown_document() {
    let _guard = WEB_SERVER.lock().await;
    let content = include_str!("../fixtures/fetch_openai/text.md");
    let server = serve("text/markdown; charset=utf-8", content.as_bytes().to_vec()).await;
    let (address, proxy_task) = proxy().await;
    let (provider_address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&provider_address)
        .write()
        .expect("the application snapshot can be written");
    let path = home.path().join(".shodan/settings.json");
    let mut settings: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).expect("settings exist"))
            .expect("settings are JSON");
    settings["proxy"] = serde_json::json!({"url": format!("socks5h://{address}"), "providers": []});
    std::fs::write(path, settings.to_string()).expect("proxy is configured");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "fetch,read"])
        .run();
    application.send_message("Use fetch to retrieve the OpenAI text generation guide at http://127.0.0.1:18365/openai. Use read to inspect the saved file, then report the title of the guide.");
    let request = receive_request(&mut requests).await;
    send_response_bytes(&request, MARKDOWN_CALL).await;
    let request = receive_request(&mut requests).await;
    let result = get_tool_output(&request, "fetch")
        .as_str()
        .expect("the result is text");
    let path = saved_path(result)
        .to_str()
        .expect("the path is text")
        .to_owned();
    assert_eq!(
        std::fs::read_to_string(&path).expect("the complete guide is saved"),
        content
    );
    let recording = include_str!("../fixtures/fetch_openai/openai/v1-responses/0002.response.txt")
        .replace("/tmp/shodan-fetch-YEYGpT", &path);
    send_response_bytes(&request, &recording).await;
    let request = receive_request(&mut requests).await;
    assert!(
        get_tool_output(&request, "read")
            .as_str()
            .expect("the read result is text")
            .contains("# Text generation")
    );
    send_response_bytes(
        &request,
        include_str!("../fixtures/fetch_openai/openai/v1-responses/0003.response.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("The guide is titled"))
        .await;
    proxy_task.abort();
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn user_fetches_image() {
    let _guard = WEB_SERVER.lock().await;
    let image = include_bytes!("../fixtures/mcp/blender/describe-image-with-one-word.png").to_vec();
    let server = serve("image/png", image.clone()).await;
    let (provider_address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&provider_address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "fetch,read"])
        .run();
    application.send_message("Use fetch to retrieve the image at http://127.0.0.1:18365/image. Use read to inspect the saved image, then identify the molecule.");
    let request = receive_request(&mut requests).await;
    send_response_bytes(&request, IMAGE_CALL).await;
    let request = receive_request(&mut requests).await;
    let result = get_tool_output(&request, "fetch")
        .as_str()
        .expect("the result is text");
    let path = saved_path(result)
        .to_str()
        .expect("the path is text")
        .to_owned();
    assert_eq!(std::fs::read(&path).expect("the image is saved"), image);
    let filename = std::path::Path::new(&path)
        .file_name()
        .expect("the saved file has a name")
        .to_str()
        .expect("the filename is text");
    uuid::Uuid::parse_str(filename).expect("the filename is a UUID");
    let recording = include_str!("../fixtures/fetch_image/openai/v1-responses/0002.response.txt")
        .replace("/tmp/shodan-fetch-cg3jNo", &path);
    send_response_bytes(&request, &recording).await;
    let request = receive_request(&mut requests).await;
    assert!(
        get_tool_output(&request, "read")
            .as_array()
            .expect("the model receives image parts")
            .iter()
            .any(|part| part["type"] == "input_image")
    );
    send_response_bytes(
        &request,
        include_str!("../fixtures/fetch_image/openai/v1-responses/0003.response.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("strychnine"))
        .await;
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn user_fetches_unavailable_webpage() {
    let _guard = WEB_SERVER.lock().await;
    let (provider_address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&provider_address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "fetch,read"])
        .run();
    application
        .send_message("Use fetch to retrieve http://127.0.0.1:18364/page and report any error.");
    let request = receive_request(&mut requests).await;
    send_response_bytes(&request, UNAVAILABLE_CALL).await;
    let request = receive_request(&mut requests).await;
    assert!(
        get_tool_output(&request, "fetch")
            .as_str()
            .expect("the result is text")
            .contains("Failed to fetch")
    );
    send_response_bytes(
        &request,
        include_str!("../fixtures/fetch_unavailable/openai/v1-responses/0002.response.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Fetch failed"))
        .await;
}

#[tokio::test]
async fn user_fetches_forbidden_webpage() {
    let _guard = WEB_SERVER.lock().await;
    let router = Router::new().fallback(get(|| async { axum::http::StatusCode::FORBIDDEN }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:18365")
        .await
        .expect("the webpage server binds");
    let server = tokio::spawn(async move {
        axum::serve(listener, router)
            .await
            .expect("the webpage server runs");
    });
    let (provider_address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&provider_address)
        .write()
        .expect("the application snapshot can be written");
    let application = build_test_app(home.path())
        .with_arguments(&["--tools", "fetch,read"])
        .run();
    application.send_message("Use fetch to retrieve http://127.0.0.1:18365/json.");
    let request = receive_request(&mut requests).await;
    send_response_bytes(&request, JSON_CALL).await;
    let request = receive_request(&mut requests).await;
    assert_eq!(
        get_tool_output(&request, "fetch")
            .as_str()
            .expect("the result is text"),
        "Error: Fetch failed: http://127.0.0.1:18365/json returned HTTP 403 Forbidden, try playwright-cli."
    );
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn user_fetches_large_json() {
    let _guard = WEB_SERVER.lock().await;
    let content = format!("[\"{}\"]", "é".repeat(8000));
    let server = serve("application/json", content.as_bytes().to_vec()).await;
    let (provider_address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&provider_address)
        .write()
        .expect("the application snapshot can be written");
    let application = build_test_app(home.path())
        .with_arguments(&["--tools", "fetch,read"])
        .run();
    application
        .send_message("Use fetch to retrieve http://127.0.0.1:18365/json and report the message.");
    let request = receive_request(&mut requests).await;
    send_response_bytes(&request, JSON_CALL).await;
    let request = receive_request(&mut requests).await;
    let result = get_tool_output(&request, "fetch")
        .as_str()
        .expect("the result is text");
    assert_eq!(
        std::fs::read_to_string(saved_path(result)).expect("the JSON is saved"),
        content
    );
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn user_fetches_response_exceeding_download_limit() {
    let _guard = WEB_SERVER.lock().await;
    let server = serve("text/plain", vec![b'a'; 10 * 1024 * 1024 + 1]).await;
    let (provider_address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&provider_address)
        .write()
        .expect("the application snapshot can be written");
    let application = build_test_app(home.path())
        .with_arguments(&["--tools", "fetch,read"])
        .run();
    application
        .send_message("Use fetch to retrieve http://127.0.0.1:18365/json and report the message.");
    let request = receive_request(&mut requests).await;
    send_response_bytes(&request, JSON_CALL).await;
    let request = receive_request(&mut requests).await;
    assert!(
        get_tool_output(&request, "fetch")
            .as_str()
            .expect("the result is text")
            .contains("10 MiB download limit")
    );
    server.abort();
    let _ = server.await;
}
