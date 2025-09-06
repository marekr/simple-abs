# simple-abs

A minimal Azure Blob Storage-compatible server written in Rust using Axum.

## Overview

`simple-abs` is a self-hosted server that emulates the Azure Blob Storage API for basic upload and download operations. It is designed to be used as a drop-in endpoint for tools that expect Azure Blob Storage, supporting authentication via tokens, container-based storage, and per-container anonymous read access. The server is configurable via a `config.toml` file.

The original attention was to serve as an asset cache for vcpkg that can be self-hosted instead of paying the premiums for Azure's services.

## Configuration

Place a `config.toml` file in the same directory as the server executable. Example:

```toml
listen_addr = "127.0.0.1:8080"
debug = true
api_tokens = ["my-secret-token"]

[[containers]]
name = "mycontainer"
storage_path = "./data/mycontainer"
anonymous_read = true

[[containers]]
name = "private"
storage_path = "./data/private"
anonymous_read = false
```

- `listen_addr`: Address and port to listen on.
- `debug`: Enable debug logging (optional).
- `api_tokens`: List of valid tokens for write access.
- `containers`: List of containers, each with a name, storage path, and anonymous read flag.

## Usage

1. Build the server:
   ```sh
   cargo build --release
   ```
2. Place your `config.toml` next to the executable.
3. Run the server:
   ```sh
   ./target/release/simple-abs
   ```
4. Upload a file (using curl as an example):
   ```sh
   curl -X PUT "http://localhost:8080/mycontainer/hello.txt?my-secret-token" --data-binary @hello.txt
   ```
5. Download a file:
   ```sh
   curl "http://localhost:8080/mycontainer/hello.txt"
   ```
   - If `anonymous_read` is false, you must provide a valid token in the query string.

## License

This project is licensed under the MIT License. See the [LICENSE](LICENSE) file for details.
