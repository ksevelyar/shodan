# Fetch URL

## Requirements

* The model receives this tool description:

  > Fetch a URL. Prefer this tool over bash for accessing the web. Returns JSON or text, converts HTML to text with links, and saves large or binary responses to a temporary file.

* JSON responses of at most 15 KiB are returned unchanged.
* Plain text and Markdown responses of at most 300 lines and 15 KiB are returned unchanged.
* HTML is converted to text with inline Markdown links. Links use absolute URLs.
* HTML results of at most 300 lines and 15 KiB are returned inline.
* When a JSON or text result exceeds its inline limit, the complete result is saved to a file. The model receives the path and a suggestion to use grep or read.
* Other content is saved unchanged to a file, and the model receives its path.
* Saved files are placed under `/tmp/shodan`. The domain and URL path components are joined by hyphens.
* If a saved file already exists, it is overwritten and the model is informed.
* Downloads are limited to 10 MiB and 30 seconds.
* Fetches use the configured SOCKS5 proxy unless `proxy.fetch` is `false`, and connect directly otherwise. If `proxy.fetch` is omitted, fetches use the configured proxy.
* The model is informed when a fetch fails or a download limit is exceeded.
* When a response is forbidden, the model is prompted to try playwright-cli.

## User scenarios

### 1. User fetches JSON

* User asks Shodan: “Fetch `http://127.0.0.1:18365/json` and tell me the message.”
* User sees the fetch call for `http://127.0.0.1:18365/json`.
* Model receives `{"message":"Hello"}` and tells the user the message is `Hello`.

### 2. User fetches HTML

* User asks Shodan: “Fetch `http://127.0.0.1:18365/html` and tell me where the guide link goes.”
* Model receives `Read [the guide](http://127.0.0.1:18365/guide).` and reports `http://127.0.0.1:18365/guide`.

### 3. User fetches a large Markdown document

* User configures a SOCKS5 proxy and asks Shodan: “What is the title of the guide at `http://127.0.0.1:18365/openai`?”
* Model receives the path `/tmp/shodan/127-0-0-1-openai` and reads the saved guide.
* Model reports the title `Text generation`.

### 4. User fetches an image

* User asks Shodan: “Identify the molecule at `http://127.0.0.1:18365/image`.”
* Model receives the path `/tmp/shodan/127-0-0-1-image` and reads the saved image.
* Model identifies the molecule as strychnine.

### 5. User fetches an unavailable webpage

* User asks Shodan: “Fetch `http://127.0.0.1:18364/page`.”
* Model receives a fetch error and tells the user that the page could not be fetched.

### 6. User fetches large JSON

* User asks Shodan: “Fetch `http://127.0.0.1:18365/large-json`.”
* Model receives the path `/tmp/shodan/127-0-0-1-large-json`.
* The saved file contains a JSON array with a string of 8,000 `é` characters.

### 7. User fetches a response exceeding the download limit

* User asks Shodan: “Fetch `http://127.0.0.1:18365/download-limit`.”
* Model receives an error identifying the 10 MiB download limit.

### 8. User fetches a forbidden webpage

* User asks Shodan: “Fetch `http://127.0.0.1:18365/forbidden`.”
* Model receives the HTTP 403 Forbidden error and a suggestion to try playwright-cli.

### 9. User fetches a response over an existing file

* `/tmp/shodan/127-0-0-1-overwrite` contains `old content`.
* User asks Shodan: “Fetch `http://127.0.0.1:18365/overwrite`.”
* Model is informed that `/tmp/shodan/127-0-0-1-overwrite` was overwritten.
* The file contains `new content`.

