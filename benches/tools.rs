#[path = "../tests/features/support.rs"]
pub mod support;

use std::time::{Duration, Instant};

use criterion::{Criterion, criterion_group, criterion_main};
use serde_json::json;
use shodan::settings::build_settings;
use support::{
    RecordedProvider, create_home, receive_request, run_test_application_with_size,
    send_response_bytes,
};

fn benchmark_image_read(criterion: &mut Criterion) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the benchmark runtime starts");
    let (address, mut requests) = runtime.block_on(RecordedProvider::new().start_openai());
    let home = create_home(json!({
        "default_provider": "openai",
        "providers": {"openai": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }));
    let credentials = json!({"type":"oauth", "access":"recorded-access", "refresh":"recorded-refresh", "expires":4_102_444_800_000_u64,"clientId":"recorded-client", "scopes":["chatgpt.tokens.use.direct"]});
    std::fs::write(
        home.path().join(".shodan/openai.json"),
        credentials.to_string(),
    )
    .expect("the benchmark credentials can be written");
    let mut group = criterion.benchmark_group("image_read");
    group.sample_size(10);
    group.bench_function("large_dimensions", |benchmark| {
        benchmark.iter_custom(|iterations| {
            runtime.block_on(async {
                let mut elapsed = Duration::ZERO;
                for _ in 0..iterations {
                    let settings = build_settings(home.path().to_owned(), Vec::new())
                        .expect("the benchmark settings are valid");
                    let application = run_test_application_with_size(settings, 120, 24);
                    application.send_message("Read tests/features/fixtures/mcp/blender/akira.png using the read tool and describe the image in one word.");
                    let first_request = receive_request(&mut requests).await;
                    let started = Instant::now();
                    send_response_bytes(&first_request, include_str!("../tests/features/fixtures/openai/tools/user_asks_model_to_read_image_with_large_dimensions/response-1.txt")).await;
                    let second_request = tokio::time::timeout(Duration::from_secs(60), requests.recv())
                        .await
                        .expect("the model receives the converted image within the benchmark timeout")
                        .expect("the mock provider remains available");
                    elapsed += started.elapsed();
                    let input = second_request.body["input"].as_array().expect("the request contains input");
                    let output = input.iter().find(|item| item["type"] == "function_call_output").expect("the request contains a tool result");
                    let images = output["output"].as_array().expect("the tool result contains content");
                    assert!(images.iter().any(|item| item["image_url"].as_str().is_some_and(|url| url.starts_with("data:image/jpeg;base64,"))));
                }
                elapsed
            })
        });
    });
    group.finish();
}

criterion_group!(benchmarks, benchmark_image_read);
criterion_main!(benchmarks);
