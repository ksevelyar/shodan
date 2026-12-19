use crate::features::support::{build_app_snapshot, build_test_app};
use axum::{
    Router,
    body::Body,
    http::{HeaderValue, Response, header},
    routing::get,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::super::support::{RecordedProvider, get_tool_output, read_history, receive_request};

static WEB_SERVER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const JSON_CALL: &str = include_str!("../fixtures/openai/fetch_json/0001.response.txt");
const HTML_CALL: &str = include_str!("../fixtures/openai/fetch_html/0001.response.txt");
const MARKDOWN_CALL: &str = include_str!("../fixtures/openai/fetch_openai/0001.response.txt");
const IMAGE_CALL: &str = include_str!("../fixtures/openai/fetch_image/0001.response.txt");
const UNAVAILABLE_CALL: &str =
    include_str!("../fixtures/openai/fetch_unavailable/0001.response.txt");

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
    let (_, saved) = result
        .split_once("The complete response was saved to `")
        .expect("the result identifies the saved response");
    let (path, _) = saved
        .split_once('`')
        .expect("the saved response path is quoted");
    std::path::Path::new(path)
}

#[tokio::test]
async fn user_fetches_json() {
    let _guard = WEB_SERVER.lock().await;
    let server = serve("application/json", br#"{"message":"Hello"}"#.to_vec()).await;
    let (provider_address, mut requests) = RecordedProvider::build_openai()
        .with_response(JSON_CALL)
        .with_response(include_str!(
            "../fixtures/openai/fetch_json/0002.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&provider_address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "fetch,read"])
        .run();
    application.send_message("Fetch http://127.0.0.1:18365/json and tell me the message.");
    receive_request(&mut requests).await;
    let request = receive_request(&mut requests).await;
    assert_eq!(get_tool_output(&request, "fetch"), r#"{"message":"Hello"}"#);
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("fetch http://127.0.0.1:18365/json")
                && history.contains("The message is:")
                && history.contains("Hello")
        })
        .await;
    application.stop().await;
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
    let (provider_address, mut requests) = RecordedProvider::build_openai()
        .with_response(HTML_CALL)
        .with_response(include_str!(
            "../fixtures/openai/fetch_html/0002.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&provider_address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "fetch,read"])
        .run();
    application
        .send_message("Fetch http://127.0.0.1:18365/html and tell me where the guide link goes.");
    receive_request(&mut requests).await;
    let request = receive_request(&mut requests).await;
    assert_eq!(
        get_tool_output(&request, "fetch"),
        "Read [the guide](http://127.0.0.1:18365/guide)."
    );
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("The link is") && history.contains("http://127.0.0.1:18365/guide")
        })
        .await;
    application.stop().await;
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn user_fetches_large_markdown_document() {
    let _guard = WEB_SERVER.lock().await;
    let content = include_str!("../fixtures/assets/text.md");
    let server = serve("text/markdown; charset=utf-8", content.as_bytes().to_vec()).await;
    let (address, proxy_task) = proxy().await;
    let (provider_address, mut requests) = RecordedProvider::build_openai()
        .with_response(MARKDOWN_CALL)
        .with_response(include_str!(
            "../fixtures/openai/fetch_openai/0002.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/fetch_openai/0003.response.txt"
        ))
        .start()
        .await;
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
    application.send_message("What is the title of the guide at http://127.0.0.1:18365/openai?");
    receive_request(&mut requests).await;
    let request = receive_request(&mut requests).await;
    let result = get_tool_output(&request, "fetch")
        .as_str()
        .expect("the result is text");
    let preview: String = content.split_inclusive('\n').take(300).collect();
    assert!(result.starts_with(&preview));
    assert!(result.contains("[Preview truncated."));
    assert!(result.contains(&format!(
        "(lines: {}, size: {} KiB)",
        content.lines().count(),
        content.len().div_ceil(1024)
    )));
    assert!(result.contains("Continue with `read` using offset 301, or use `grep`"));
    assert_eq!(
        saved_path(result),
        std::path::Path::new("/tmp/shodan/127-0-0-1-openai")
    );
    let request = receive_request(&mut requests).await;
    let read = request.body["input"]
        .as_array()
        .expect("the input is an array")
        .iter()
        .find(|item| item["type"] == "function_call" && item["name"] == "read")
        .expect("the model reads the guide");
    let arguments: serde_json::Value =
        serde_json::from_str(read["arguments"].as_str().expect("the arguments are text"))
            .expect("the arguments are JSON");
    assert_eq!(arguments["path"], "/tmp/shodan/127-0-0-1-openai");
    assert!(
        get_tool_output(&request, "read")
            .as_str()
            .expect("the model receives the guide")
            .contains("Text generation")
    );
    application
        .wait_for_screen(|screen| read_history(screen).contains("Text generation"))
        .await;
    application.stop().await;
    proxy_task.abort();
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn user_fetches_image() {
    let _guard = WEB_SERVER.lock().await;
    let image = include_bytes!("../fixtures/assets/molecule.png").to_vec();
    let server = serve("image/png", image).await;
    let (provider_address, mut requests) = RecordedProvider::build_openai()
        .with_response(IMAGE_CALL)
        .with_response(include_str!(
            "../fixtures/openai/fetch_image/0002.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/fetch_image/0003.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&provider_address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "fetch,read"])
        .run();
    application.send_message("Identify the molecule at http://127.0.0.1:18365/image.");
    receive_request(&mut requests).await;
    let request = receive_request(&mut requests).await;
    let result = get_tool_output(&request, "fetch")
        .as_str()
        .expect("the result is text");
    assert_eq!(
        saved_path(result),
        std::path::Path::new("/tmp/shodan/127-0-0-1-image")
    );
    assert!(result.contains(&format!(
        "({} KiB)",
        include_bytes!("../fixtures/assets/molecule.png").len().div_ceil(1024)
    )));
    let request = receive_request(&mut requests).await;
    let call = request.body["input"]
        .as_array()
        .expect("the input is an array")
        .iter()
        .find(|item| item["type"] == "function_call" && item["name"] == "read")
        .expect("the model reads the image");
    let arguments: serde_json::Value =
        serde_json::from_str(call["arguments"].as_str().expect("the arguments are text"))
            .expect("the arguments are JSON");
    assert_eq!(arguments["path"], "/tmp/shodan/127-0-0-1-image");
    assert!(
        get_tool_output(&request, "read")
            .as_array()
            .expect("the read result contains the image")
            .iter()
            .any(|item| item["type"] == "input_image")
    );
    application
        .wait_for_screen(|screen| read_history(screen).contains("strychnine"))
        .await;
    application.stop().await;
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn user_fetches_unavailable_webpage() {
    let _guard = WEB_SERVER.lock().await;
    let (provider_address, mut requests) = RecordedProvider::build_openai()
        .with_response(UNAVAILABLE_CALL)
        .with_response(include_str!(
            "../fixtures/openai/fetch_unavailable/0002.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&provider_address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "fetch,read"])
        .run();
    application.send_message("Fetch http://127.0.0.1:18364/page.");
    receive_request(&mut requests).await;
    let request = receive_request(&mut requests).await;
    assert!(
        get_tool_output(&request, "fetch")
            .as_str()
            .expect("the result is text")
            .contains("Failed to fetch")
    );
    application
        .wait_for_screen(|screen| read_history(screen).contains("Fetch failed"))
        .await;
    application.stop().await;
}

#[tokio::test]
async fn user_fetches_forbidden_webpage() {
    let _guard = WEB_SERVER.lock().await;
    let router = Router::new().route(
        "/forbidden",
        get(|| async { axum::http::StatusCode::FORBIDDEN }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:18365")
        .await
        .expect("the webpage server binds");
    let server = tokio::spawn(async move {
        axum::serve(listener, router)
            .await
            .expect("the webpage server runs");
    });
    let (address, mut provider) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/openai/fetch_forbidden/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/fetch_forbidden/0002.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "fetch"])
        .run();
    application.send_message("Fetch http://127.0.0.1:18365/forbidden.");
    receive_request(&mut provider).await;
    let request = receive_request(&mut provider).await;
    let result = get_tool_output(&request, "fetch")
        .as_str()
        .expect("the result is text");
    assert!(result.contains("403 Forbidden"));
    assert!(result.contains("try playwright-cli"));
    application.stop().await;
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn user_fetches_large_json() {
    let _guard = WEB_SERVER.lock().await;
    let content = format!("[\"a{}\"]", "é".repeat(12_000));
    let server = serve("application/json", content.as_bytes().to_vec()).await;
    let (address, mut provider) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/openai/fetch_large_json/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/fetch_large_json/0002.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "fetch"])
        .run();
    application.send_message("Fetch http://127.0.0.1:18365/large-json.");
    receive_request(&mut provider).await;
    let request = receive_request(&mut provider).await;
    let result = get_tool_output(&request, "fetch")
        .as_str()
        .expect("the result is text");
    let preview = format!("[\"a{}", "é".repeat(10_238));
    assert_eq!(preview.len(), 20 * 1024 - 1);
    assert!(result.starts_with(&format!("{preview}\n[Preview truncated.")));
    assert!(result.contains(&format!(
        "(lines: 1, size: {} KiB)",
        content.len().div_ceil(1024)
    )));
    assert!(result.contains("Continue with `read` using offset 1, or use `grep`"));
    let path = saved_path(result);
    assert_eq!(
        path,
        std::path::Path::new("/tmp/shodan/127-0-0-1-large-json")
    );
    assert_eq!(
        std::fs::read_to_string(path).expect("the JSON is saved"),
        content
    );
    application.stop().await;
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn user_fetches_response_exceeding_download_limit() {
    let _guard = WEB_SERVER.lock().await;
    let server = serve("text/plain", vec![b'a'; 20 * 1024 * 1024 + 1]).await;
    let (address, mut provider) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/openai/fetch_download_limit/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/fetch_download_limit/0002.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "fetch"])
        .run();
    application.send_message("Fetch http://127.0.0.1:18365/download-limit.");
    receive_request(&mut provider).await;
    let request = receive_request(&mut provider).await;
    assert!(
        get_tool_output(&request, "fetch")
            .as_str()
            .expect("the result is text")
            .contains("20 MiB download limit")
    );
    application.stop().await;
    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn user_fetches_response_over_existing_file() {
    let _guard = WEB_SERVER.lock().await;
    let path = std::path::Path::new("/tmp/shodan/127-0-0-1-overwrite");
    std::fs::create_dir_all(path.parent().expect("the file has a parent"))
        .expect("the directory can be created");
    std::fs::write(path, "old content").expect("the existing file can be written");
    let server = serve("application/octet-stream", b"new content".to_vec()).await;
    let (address, mut provider) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/openai/fetch_overwrite/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/fetch_overwrite/0002.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "fetch"])
        .run();
    application.send_message("Fetch http://127.0.0.1:18365/overwrite.");
    receive_request(&mut provider).await;
    let request = receive_request(&mut provider).await;
    let result = get_tool_output(&request, "fetch")
        .as_str()
        .expect("the result is text");
    assert_eq!(
        result,
        "The complete response was saved to `/tmp/shodan/127-0-0-1-overwrite`, replacing the existing file (1 KiB). Use `read` or `grep` to inspect it."
    );
    assert_eq!(
        std::fs::read_to_string(path).expect("the file is readable"),
        "new content"
    );
    application.stop().await;
    server.abort();
    let _ = server.await;
    std::fs::remove_file(path).expect("the file can be removed");
}
