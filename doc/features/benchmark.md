# Benchmark

## Requirements
* User can benchmark a single prompt with `--benchmark` and `--prompt`.
* `--benchmark` requires `--prompt` and cannot be combined with `--session`.
* User receives one JSON object on stdout containing `status`, `final_message`, and benchmark measurements.
* `status` is `completed` or `failed`. A failed result also contains `error`.
* `duration` measures the time in seconds from submitting the prompt until the agent finishes or fails.
* `provider_duration` measures time in seconds spent on provider requests, excluding tool execution.
* `tool_calls` counts attempted tool invocations, including failures.
* `input_tokens`, `output_tokens`, and `cached_tokens` total the usage reported by completed responses. Cached tokens are included in input tokens.
* `peak_context_tokens` is the largest input-plus-output token count reported by one completed response.
* `output_tokens_per_second` is output tokens divided by `provider_duration`, rounded to one fractional digit.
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

### 2. User sees benchmark measurements when the run fails
* The provider rejects the prompt request with `Bad Request`.
* User runs Shodan with `--benchmark --prompt "Say hello."`.
* User receives one JSON object with `status: "failed"`, `error` containing `Bad Request`, `final_message: null`, `tool_calls: 0`, and numeric `duration` and `provider_duration`.
* Token fields, `peak_context_tokens`, and `output_tokens_per_second` are `null`.
* Shodan exits unsuccessfully.

### 3. User sees benchmark measurements when recording fails
* The recordings path is occupied by a file.
* User runs Shodan with `--record --benchmark --prompt "Say hello."`.
* User receives a failed benchmark result with the recording error and available measurements.
* Shodan exits unsuccessfully.
