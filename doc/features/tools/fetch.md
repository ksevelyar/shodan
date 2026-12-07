# Fetch URL

## Requirements

* The model receives this tool description:

  > Fetch a URL. Prefer this tool over bash for accessing the web. Returns JSON or text, converts HTML to text with links, and saves large or binary responses to a temporary file.

* The model provides a URL.
* The user sees the fetch call with its URL.
* The result identifies the response content type.
* JSON responses are returned as received, up to 15 KiB.
* Plain text and Markdown responses are returned as received, up to 300 lines and 15 KiB.
* HTML responses are returned as text with inline Markdown links, up to 300 lines and 15 KiB.
* HTML links use absolute URLs.
* When a text result exceeds its inline limit, the model receives a bounded preview and the path to a temporary file containing the complete result.
* Other content types are saved unchanged to a temporary file, and the model receives its path.
* Saved files use a unique name and retain the extension from the final URL, when available.
* Downloads are limited to 10 MiB and 30 seconds.
* Fetches use the configured SOCKS5 proxy when present and connect directly otherwise.
* The model is informed when a response cannot be fetched or processed, or when a download limit is exceeded.
* When a response is forbidden, the model is prompted to try playwright-cli.

## User scenarios

### 1. User fetches JSON

* A URL returns `application/json` with the body `{"message":"Hello"}`.
* User asks Shodan to fetch the URL.
* Model receives the JSON body and reports the message.

### 2. User fetches HTML

* `https://example.com/page` returns `text/html` with the body `<p>Read <a href="/guide">the guide</a>.</p>`.
* User asks Shodan to fetch the page.
* Model receives the page text and the absolute link, and reports the link.

### 3. User fetches a large Markdown document

* A URL returns the OpenAI text generation guide as Markdown.
* User configures a SOCKS5 proxy and asks Shodan for the guide's title.
* Model receives a preview and a temporary file path.
* Model uses read to inspect the saved document and reports `Text generation`.

### 4. User fetches an image

* A URL returns a PNG image showing strychnine.
* User asks Shodan to identify the molecule.
* Model receives a temporary file path, reads the image, and identifies strychnine.

### 5. User fetches an unavailable webpage

* A URL cannot be reached.
* User asks Shodan to fetch the URL.
* Model receives an error and informs the user that the page could not be fetched.

### 6. User fetches large JSON

* A URL returns JSON larger than 15 KiB.
* User asks Shodan to fetch the JSON.
* Model receives a preview and a temporary file path containing the complete JSON.

### 7. User fetches a response exceeding the download limit

* A URL returns a response larger than 10 MiB.
* User asks Shodan to fetch the response.
* Model receives an error identifying the download limit.

### 8. User fetches a forbidden webpage

* A URL returns HTTP 403 Forbidden.
* User asks Shodan to fetch the URL.
* Model receives the HTTP error and a suggestion to try playwright-cli.
