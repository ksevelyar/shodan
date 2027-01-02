#[path = "../tests/features/support.rs"]
pub mod support;

use std::time::{Duration, Instant};

use base64::Engine;
use criterion::{Criterion, criterion_group, criterion_main};
use image::GenericImageView;
use support::{RecordedProvider, receive_request, send_response};

fn benchmark_image_read(criterion: &mut Criterion) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the benchmark runtime starts");
    let home = tempfile::tempdir().expect("the benchmark home can be created");
    criterion.bench_function("user_asks_model_to_read_image_with_large_dimensions", |benchmark| {
        benchmark.iter_custom(|iterations| {
            runtime.block_on(async {
                let mut elapsed = Duration::ZERO;
                for _ in 0..iterations {
                    let (address, mut requests) = RecordedProvider::build_openai()
                        .with_response(include_str!("../tests/features/fixtures/openai/ask_model_to_read_image_with_large_dimensions/0001.response.txt"))
                        .with_response(include_str!("../tests/features/fixtures/openai/ask_model_to_read_image_with_large_dimensions/0002.response.txt"))
                        .start_paused().await;
                    support::build_app_snapshot(home.path()).build_openai(&address).write().expect("the benchmark snapshot can be written");
                    let application = support::build_test_app(home.path())
                        .with_arguments(&["--tools", "read"])
                        .run();
                    application.send_message("Read tests/features/fixtures/assets/akira.png using the read tool and describe the image in one word.");
                    let mut first_request = receive_request(&mut requests).await;
                    let started = Instant::now();
                    send_response(&mut first_request).await;
                    let second_request = tokio::time::timeout(Duration::from_secs(60), requests.recv())
                        .await
                        .expect("the model receives the converted image within the benchmark timeout")
                        .expect("the mock provider remains available");
                    elapsed += started.elapsed();
                    let input = second_request.body["input"].as_array().expect("the request contains input");
                    let output = input.iter().find(|item| item["type"] == "function_call_output").expect("the request contains a tool result");
                    let images = output["output"].as_array().expect("the tool result contains content");
                    let encoded = images.iter().filter_map(|item| item["image_url"].as_str())
                        .find_map(|url| url.strip_prefix("data:image/jpeg;base64,"))
                        .expect("the model receives a JPEG image");
                    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded)
                        .expect("the JPEG data is valid base64");
                    let image = image::load_from_memory(&bytes).expect("the JPEG is readable");
                    assert_eq!(image.dimensions(), (2000, 1250));
                }
                elapsed
            })
        });
    });
}

fn benchmark_tool_batch(criterion: &mut Criterion) {
    let runtime = tokio::runtime::Runtime::new().expect("the benchmark runtime starts");
    criterion.bench_function("user_runs_batch_of_independent_tools", |benchmark| {
        benchmark.iter_custom(|iterations| {
            runtime.block_on(async {
                let mut elapsed = Duration::ZERO;
                for _ in 0..iterations {
                    let (address, mut requests) = RecordedProvider::build_llama()
                        .with_response(include_str!("../tests/features/fixtures/llama/benchmark_tool_batch/0001.response.txt"))
                        .with_response(include_str!("../tests/features/fixtures/llama/benchmark_tool_batch/0002.response.txt"))
                        .start_paused().await;
                    let home = tempfile::tempdir().expect("the benchmark home can be created");
                    support::build_app_snapshot(home.path()).build_llama(&address).write().expect("the benchmark snapshot can be written");
                    let application = support::build_test_app(home.path())
                        .with_arguments(&["--tools", "bash,read,grep"])
                        .run();
                    application.send_message("Run the four independent tools.");
                    let mut request = receive_request(&mut requests).await;
                    let started = Instant::now();
                    send_response(&mut request).await;
                    let request = tokio::time::timeout(Duration::from_secs(30), requests.recv())
                        .await.expect("the model receives tool results within the benchmark timeout")
                        .expect("the mock provider remains available");
                    elapsed += started.elapsed();
                    let input = request.body["input"].as_array().expect("the request contains input");
                    let mut outputs = input.iter().filter(|item| item["type"] == "function_call_output")
                        .map(|item| item["output"].as_str().expect("the tool output is text"))
                        .collect::<Vec<_>>();
                    outputs.sort_unstable();
                    assert_eq!(outputs, ["Notes\n", "first-marker", "notes.txt:1:Notes", "second-marker"]);
                }
                elapsed
            })
        });
    });
}

criterion_group! {
    name = image_benchmarks;
    config = Criterion::default().sample_size(10);
    targets = benchmark_image_read
}
criterion_group! {
    name = tool_batch_benchmarks;
    config = Criterion::default()
        .sample_size(10)
        .warm_up_time(Duration::from_secs(1))
        .measurement_time(Duration::from_secs(10));
    targets = benchmark_tool_batch
}
criterion_main!(image_benchmarks, tool_batch_benchmarks);
