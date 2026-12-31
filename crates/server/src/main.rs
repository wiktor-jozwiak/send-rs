use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{
        Path, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, StatusCode as Code, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use futures_util::{Stream, StreamExt};
use object_store::{ObjectStore, buffered::BufWriter};
use redis::{AsyncCommands, Script, aio::ConnectionManager};
use send_protocol::*;
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::io::AsyncWriteExt;
use tower_http::services::ServeDir;
mod accounts;
mod branding;
mod download;
use branding::index;
mod storage;
use storage::*;

type Result<T> = std::result::Result<T, Code>;
fn err(e: impl std::fmt::Display) -> Code {
    eprintln!("send: {e}");
    Code::SERVICE_UNAVAILABLE
}
fn env(k: &str, d: &str) -> String {
    std::env::var(k).unwrap_or_else(|_| d.into())
}
fn num(k: &str, d: u64) -> u64 {
    let n = env(k, &d.to_string())
        .parse()
        .unwrap_or_else(|_| panic!("Invalid {k}"));
    assert!(n > 0 && n <= 9_007_199_254_740_991, "Invalid {k}");
    n
}
fn options(k: &str, d: &str, default: u64, max: u64) -> Vec<u64> {
    let mut list = vec![default];
    for x in env(k, d).trim_matches(['[', ']']).split(',') {
        let v = x.trim().parse().expect("invalid option");
        if v > 0 && v <= max {
            list.push(v)
        }
    }
    list.sort();
    list.dedup();
    list
}
#[derive(Clone)]
struct App {
    db: ConnectionManager,
    store: Arc<dyn ObjectStore>,
    base: String,
    config: Arc<Value>,
    max: u64,
    ttl: u64,
    limit: u64,
    seconds: u64,
    count: u64,
    http: reqwest::Client,
}
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let port = num("PORT", 1443);
    let base = env("BASE_URL", &format!("http://localhost:{port}"))
        .trim_end_matches('/')
        .to_owned();
    let url = reqwest::Url::parse(&base)?;
    anyhow::ensure!(
        url.origin().ascii_serialization() == base,
        "BASE_URL must be an HTTP(S) origin"
    );
    let max = num("MAX_FILE_SIZE", 1073741824);
    let ttl = num("MAX_EXPIRE_SECONDS", 2592000);
    let limit = num("MAX_DOWNLOADS", 100);
    let seconds = num("DEFAULT_EXPIRE_SECONDS", 86400.min(ttl));
    let count = num("DEFAULT_DOWNLOADS", 1);
    anyhow::ensure!(
        seconds <= ttl && count <= limit && ttl <= 2147483647,
        "Invalid limits"
    );
    let config = json!({
        "LIMITS": {
            "MAX_FILE_SIZE": max,
            "MAX_DOWNLOADS": limit,
            "MAX_EXPIRE_SECONDS": ttl,
            "MAX_FILES_PER_ARCHIVE": num("MAX_FILES_PER_ARCHIVE",64),
            "MAX_ARCHIVES_PER_USER": num("MAX_ARCHIVES_PER_USER",16)
        },
        "DEFAULTS": {
            "DOWNLOADS": count,
            "EXPIRE_SECONDS": seconds,
            "DOWNLOAD_COUNTS": options("DOWNLOAD_COUNTS","1,2,3,4,5,20,50,100",count,limit),
            "EXPIRE_TIMES_SECONDS": options("EXPIRE_TIMES_SECONDS","3600,86400,604800,2592000",seconds,ttl),
            "ARCHIVE_NAME_PREFIX": env("ARCHIVE_NAME_PREFIX","Send-Archive"),
            "ARCHIVE_NAME_TEMPLATE": env("ARCHIVE_NAME_TEMPLATE","{prefix}")
        },
        "WEB_UI": branding::settings()
    });
    let db = redis::Client::open(env("VALKEY_URL", "redis://127.0.0.1:6379/"))?
        .get_connection_manager()
        .await?;
    let app = App {
        db,
        store: backend()?,
        base,
        config: Arc::new(config),
        max,
        ttl,
        limit,
        seconds,
        count,
        http: reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()?,
    };
    tokio::spawn(cleaner(app.clone()));
    // Public files only: the browser may keep them but must revalidate (names are not hashed).
    // .br and .gz variants are produced by the Dockerfile.
    let files = Router::new()
        .nest_service("/locales", compressed("public/locales"))
        .nest_service("/assets", compressed("assets"))
        .fallback_service(
            compressed("static")
                .not_found_service(Router::new().fallback(missing).with_state(app.clone())),
        )
        .layer(axum::middleware::map_response(cacheable));
    let router = Router::new()
        .route("/app.webmanifest", get(branding::manifest))
        .route("/404", get(missing))
        .route("/config", get(accounts::config))
        .route("/__lbheartbeat__", get(|| async { "OK" }))
        .route("/__heartbeat__", get(health))
        .route(
            "/__version__",
            get(|| async { Json(json!({"version":env!("CARGO_PKG_VERSION"),"runtime":"rust"})) }),
        )
        .route("/api/ws", get(ws))
        .route("/api/upload", post(upload))
        .route("/api/exists/{id}", get(exists))
        .route("/api/metadata/{id}", get(read))
        .route("/api/download/{id}", get(read))
        .route("/api/download/blob/{id}", get(read))
        .route(
            "/api/filelist/{kid}",
            get(accounts::list).post(accounts::list),
        )
        .route("/api/{action}/{id}", post(owner))
        .route("/download/{id}/", get(page))
        .route("/download/{id}", get(page))
        .route("/", get(index))
        .route(
            "/index.html",
            get(|| async { axum::response::Redirect::temporary("/") }),
        )
        .route("/login", get(accounts::login))
        .route("/oauth", get(accounts::callback))
        .route("/logout", post(accounts::logout))
        .route("/error", get(index))
        .route("/unsupported/{reason}", get(index))
        .fallback_service(files)
        .layer(axum::middleware::map_response(headers))
        .with_state(app);
    let listener =
        tokio::net::TcpListener::bind(format!("{}:{port}", env("IP_ADDRESS", "127.0.0.1"))).await?;
    println!("Send listening on {}", listener.local_addr()?);
    axum::serve(listener, router).await?;
    Ok(())
}
async fn page(State(mut a): State<App>, Path(id): Path<String>) -> Result<Response> {
    match fetch(&mut a, &id).await {
        Ok(m) => Ok(challenge(index(State(a)).await, &m["nonce"])),
        Err(Code::NOT_FOUND) => Ok((Code::NOT_FOUND, index(State(a)).await).into_response()),
        Err(e) => Err(e),
    }
}
fn challenge(r: impl IntoResponse, nonce: &str) -> Response {
    let mut r = r.into_response();
    r.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        format!("send-v1 {nonce}").parse().unwrap(),
    );
    r
}
fn token(h: &HeaderMap) -> Option<&str> {
    h.get("authorization")?
        .to_str()
        .ok()?
        .split_once(' ')
        .map(|x| x.1)
}
async fn exists(State(mut a): State<App>, Path(id): Path<String>) -> Result<Response> {
    let m = fetch(&mut a, &id).await?;
    Ok(challenge(
        Json(json!({"requiresPassword":m.get("pwd").is_some_and(|x|x=="true")})),
        &m["nonce"],
    ))
}
async fn read(
    State(mut a): State<App>,
    Path(id): Path<String>,
    uri: axum::http::Uri,
    method: axum::http::Method,
    h: HeaderMap,
) -> Result<Response> {
    if method != axum::http::Method::GET {
        return Err(Code::METHOD_NOT_ALLOWED);
    }
    let m = fetch(&mut a, &id).await?;
    let nonce = &m["nonce"];
    let sig = token(&h).and_then(decode).unwrap_or_default();
    if !verify(
        &decode(&m["auth"]).ok_or(Code::NOT_FOUND)?,
        &decode(nonce).ok_or(Code::NOT_FOUND)?,
        &sig,
    ) {
        return Ok(challenge(Code::UNAUTHORIZED, nonce));
    }
    let download = uri.path().starts_with("/api/download/");
    let blob = if download {
        Some(a.store.get(&path(&id, &m)?).await.map_err(store_err)?)
    } else {
        None
    };
    let next = random_nonce();
    let (status, left, ttl): (i64, i64, i64) = Script::new(include_str!("read.lua"))
        .key(&id)
        .key(format!("send:pending:{id}"))
        .arg(nonce)
        .arg(&m["auth"])
        .arg(&next)
        .arg(download as u8)
        .invoke_async(&mut a.db)
        .await
        .map_err(err)?;
    if status == 0 {
        return Err(Code::NOT_FOUND);
    }
    if status < 0 {
        return Ok(challenge(
            Code::UNAUTHORIZED,
            &fetch(&mut a, &id).await?["nonce"],
        ));
    }
    let r = if let Some(obj) = blob {
        Response::builder()
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .header(header::CONTENT_LENGTH, obj.meta.size)
            .body(download::body(a.db, id, next.clone(), obj))
            .unwrap()
    } else {
        Json(json!({"metadata":m["metadata"],"ttl":ttl,"finalDownload":left==1})).into_response()
    };
    Ok(challenge(r, &next))
}
async fn owner(
    State(mut a): State<App>,
    Path((action, id)): Path<(String, String)>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> Result<Response> {
    use subtle::ConstantTimeEq;
    let m = fetch(&mut a, &id).await?;
    let t = v["owner_token"].as_str().ok_or(Code::UNAUTHORIZED)?;
    if !bool::from(t.as_bytes().ct_eq(m["owner"].as_bytes())) {
        return Err(Code::UNAUTHORIZED);
    }
    let val = match action.as_str() {
        "info" => {
            let ttl: i64 = a.db.pttl(&id).await.map_err(err)?;
            if ttl < 0 {
                return Err(Code::NOT_FOUND);
            }
            return Ok(Json(
                json!({"dlimit":field(&m,"dlimit",1),"dtotal":field(&m,"dl",0),"ttl":ttl,"hasPassword":m.get("pwd").is_some_and(|x|x=="true")}),
            )
            .into_response());
        }
        "delete" => String::new(),
        "params" => {
            accounts::allow(&a, &h, token(&h)).await?;
            v["dlimit"]
                .as_u64()
                .filter(|n| *n > 0 && *n <= a.limit)
                .ok_or(Code::BAD_REQUEST)?
                .to_string()
        }
        "password" => valid_key(v["auth"].as_str())?.to_owned(),
        _ => return Err(Code::NOT_FOUND),
    };
    let changed: i32 = Script::new(include_str!("owner.lua"))
        .key(&id)
        .key(QUEUE)
        .arg(t)
        .arg(action)
        .arg(val)
        .arg(random_nonce())
        .invoke_async(&mut a.db)
        .await
        .map_err(err)?;
    if changed == 0 {
        return Err(Code::NOT_FOUND);
    }
    Ok("OK".into_response())
}

async fn headers(mut r: Response) -> Response {
    const CSP: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; img-src 'self' blob: data: https:; worker-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'";
    for (k, v) in [
        ("referrer-policy", "no-referrer"),
        ("x-content-type-options", "nosniff"),
        ("content-security-policy", CSP),
    ] {
        r.headers_mut().insert(k, v.parse().unwrap());
    }
    r.headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(header::HeaderValue::from_static("private,no-store"));
    r
}

fn compressed(dir: &str) -> ServeDir {
    ServeDir::new(dir).precompressed_br().precompressed_gzip()
}

async fn cacheable(mut r: Response) -> Response {
    if r.status().is_success() || r.status() == Code::NOT_MODIFIED {
        let h = r.headers_mut();
        h.insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("public,no-cache"),
        );
        h.insert(
            header::VARY,
            header::HeaderValue::from_static("accept-encoding"),
        );
    }
    r
}

async fn missing(state: State<App>) -> impl IntoResponse {
    (Code::NOT_FOUND, index(state).await)
}
