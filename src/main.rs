
// MIT License
//
// Copyright (c) 2025 simple-abs contributors
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

use axum::{
    extract::{Path, Extension},
    http::StatusCode,
    response::IntoResponse,
    routing::put,
    Router, body::Body,
    middleware,
};
use serde::Deserialize;
use std::{net::SocketAddr, path::PathBuf, sync::Arc};
use tokio::{fs, sync::RwLock};
use anyhow::Context;


#[derive(Debug, Deserialize, Clone)]
struct ContainerConfig {
    name: String,
    storage_path: String,
    anonymous_read: Option<bool>,
}

#[derive(Debug, Deserialize, Clone)]
struct Config {
    listen_addr: String,
    api_tokens: Vec<String>,
    debug: Option<bool>,
    containers: Vec<ContainerConfig>,
}

type SharedConfig = Arc<RwLock<Config>>;


async fn load_config() -> anyhow::Result<Config> {
    let exe_path = std::env::current_exe().context("Failed to get current exe path")?;
    let exe_dir = exe_path.parent().context("No exe dir")?;
    let config_path = exe_dir.join("config.toml");
    let contents = fs::read_to_string(config_path).await.context("Failed to read config.toml")?;
    let config: Config = toml::from_str(&contents).context("Failed to parse config.toml")?;
    Ok(config)
}


async fn upload_blob(
    Path((container, blob_path)): Path<(String, String)>,
    Extension(config): Extension<SharedConfig>,
    body: Body,
) -> impl IntoResponse {
    let config_guard = config.read().await;
    let debug = config_guard.debug.unwrap_or(false);
    let container_cfg = config_guard.containers.iter().find(|c| c.name == container);
    if container_cfg.is_none() {
        if debug {
            println!("[UPLOAD] Unknown container: {}", container);
        }
        return (StatusCode::NOT_FOUND, "Container not found").into_response();
    }
    let container_cfg = container_cfg.unwrap();
    let full_path = PathBuf::from(&container_cfg.storage_path).join(&blob_path);
    if let Some(parent) = full_path.parent() {
        if let Err(e) = fs::create_dir_all(parent).await {
            if debug {
                println!("[ERROR] Failed to create dir for upload: {e}");
            }
            return (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to create dir: {e}")).into_response();
        }
    }
    let bytes = match axum::body::to_bytes(body, usize::MAX).await {
        Ok(b) => b,
        Err(e) => {
            if debug {
                println!("[ERROR] Failed to read upload body: {e}");
            }
            return (StatusCode::BAD_REQUEST, format!("Failed to read body: {e}")).into_response();
        }
    };
    if let Err(e) = fs::write(&full_path, &bytes).await {
        if debug {
            println!("[ERROR] Failed to write file: {e}");
        }
        return (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to write file: {e}")).into_response();
    }
    if debug {
        println!("[UPLOAD] {}/{} ({} bytes)", container, full_path.display(), bytes.len());
    }
    (StatusCode::CREATED, "Uploaded").into_response()
}


async fn download_blob(
    Path((container, blob_path)): Path<(String, String)>,
    Extension(config): Extension<SharedConfig>,
) -> impl IntoResponse {
    let config_guard = config.read().await;
    let debug = config_guard.debug.unwrap_or(false);
    let container_cfg = config_guard.containers.iter().find(|c| c.name == container);
    if container_cfg.is_none() {
        if debug {
            println!("[DOWNLOAD] Unknown container: {}", container);
        }
        return (StatusCode::NOT_FOUND, "Container not found").into_response();
    }
    let container_cfg = container_cfg.unwrap();
    let full_path = PathBuf::from(&container_cfg.storage_path).join(&blob_path);
    let anonymous_read = container_cfg.anonymous_read.unwrap_or(false);
    // If anonymous_read is true, skip auth (middleware will still run, but we allow here)
    if anonymous_read {
        match fs::read(&full_path).await {
            Ok(data) => {
                if debug {
                    println!("[DOWNLOAD ANON] {}/{} ({} bytes)", container, full_path.display(), data.len());
                }
                return (StatusCode::OK, data).into_response();
            },
            Err(_) => {
                if debug {
                    println!("[NOT FOUND] {}/{}", container, full_path.display());
                }
                return (StatusCode::NOT_FOUND, "Not found").into_response();
            },
        }
    }
    // Otherwise, require auth (middleware already checked)
    match fs::read(&full_path).await {
        Ok(data) => {
            if debug {
                println!("[DOWNLOAD] {}/{} ({} bytes)", container, full_path.display(), data.len());
            }
            (StatusCode::OK, data).into_response()
        },
        Err(_) => {
            if debug {
                println!("[NOT FOUND] {}/{}", container, full_path.display());
            }
            (StatusCode::NOT_FOUND, "Not found").into_response()
        },
    }
}


#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Arc::new(RwLock::new(load_config().await?));
    let app = Router::new()
    .route("/{container}/{blob_path..}", put(upload_blob).get(download_blob))
        .layer(middleware::from_fn({
            let config = config.clone();
            move |req: axum::http::Request<Body>, next: middleware::Next| {
                let config = config.clone();
                async move {
                    let uri = req.uri();
                    let query = uri.query().unwrap_or("");
                    let token = if query.is_empty() { None } else { Some(query) };
                    let config_guard = config.read().await;
                    let tokens = &config_guard.api_tokens;
                    let debug = config_guard.debug.unwrap_or(false);
                    if debug {
                        match token {
                            Some(token) => println!("[AUTH] Received SAS token (entire query): {}", token),
                            None => println!("[AUTH] No SAS token received"),
                        }
                    }
                    if let Some(token) = token {
                        if tokens.contains(&token.to_string()) {
                            return next.run(req).await;
                        }
                    }
                    if debug {
                        println!("[AUTH FAIL] Invalid SAS token");
                    }
                    (StatusCode::UNAUTHORIZED, "Invalid SAS token").into_response()
                }
            }
        }))
        .layer(axum::Extension(config.clone()));

    let listen_addr = config.read().await.listen_addr.clone();
    let addr: SocketAddr = listen_addr.parse().context("Invalid listen_addr in config")?;
    println!("Listening on {addr}");
    axum::serve(tokio::net::TcpListener::bind(addr).await?, app.into_make_service()).await?;
    Ok(())
}
