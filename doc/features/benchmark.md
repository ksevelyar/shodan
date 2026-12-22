# Benchmark

## Requirements
* User can benchmark a single prompt with `--benchmark`.
* User receives the final response and benchmark results as JSON.
* `duration` measures the time in seconds from submitting the prompt until the agent finishes or fails.
* `provider_duration` measures time in seconds spent on provider requests, including retries and retry delays but excluding tool execution.
* `tool_calls` counts attempted tool invocations, including failures.
* `input_tokens`, `output_tokens`, and `cached_tokens` total the usage reported by completed responses. Cached tokens are included in input tokens.
* `peak_context_tokens` is the largest input-plus-output token count reported by one completed response.
* `output_tokens_per_second` is output tokens divided by `provider_duration`. It measures provider throughput, including prefill and protocol overhead, not pure decoding speed.
* Unavailable token-derived values are `null`; reported zero values remain zero.
* When a benchmarked run fails, user receives an error and available measurements, and Shodan exits unsuccessfully.

## User scenarios

### 1. User benchmarks a prompt
* `greeting.txt` contains `Hello, Shodan!`.
* User runs Shodan with `--benchmark --prompt` and asks the model to read `greeting.txt`.
* The model calls `read` and responds with the file contents.
* User receives one JSON object with `status: "completed"`, the final response, `tool_calls: 1`, `input_tokens: 641`, `output_tokens: 126`, `cached_tokens: 347`, and `peak_context_tokens: 419`.
* The result includes `duration`, `provider_duration`, and `output_tokens_per_second`.
* Shodan exits successfully.
