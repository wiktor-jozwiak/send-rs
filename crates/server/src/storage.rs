use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use object_store::path::Path as Key;
pub const QUEUE: &str = "send:cleanup";
type Meta = HashMap<String, String>;
pub fn backend() -> anyhow::Result<Arc<dyn ObjectStore>> {
    if let Some(bucket) = std::env::var("S3_BUCKET").ok().filter(|s| !s.is_empty()) {
        let mut b = object_store::aws::AmazonS3Builder::from_env()
            .with_bucket_name(bucket)
            .with_virtual_hosted_style_request(
                env("S3_USE_PATH_STYLE_ENDPOINT", "false") != "true",
            );
        if let Ok(url) = std::env::var("S3_ENDPOINT") {
            b = b
                .with_allow_http(url.starts_with("http://"))
                .with_endpoint(url)
        }
        return Ok(Arc::new(b.build()?));
    }
    if let Some(bucket) = std::env::var("GCS_BUCKET").ok().filter(|s| !s.is_empty()) {
        return Ok(Arc::new(
            object_store::gcp::GoogleCloudStorageBuilder::from_env()
                .with_bucket_name(bucket)
                .build()?,
        ));
    }
    let dir = env("FILE_DIR", "data");
    std::fs::create_dir_all(&dir)?;
    Ok(Arc::new(
        object_store::local::LocalFileSystem::new_with_prefix(dir)?,
    ))
}
pub async fn health(State(mut a): State<App>) -> Result<&'static str> {
    redis::cmd("PING")
        .query_async::<String>(&mut a.db)
        .await
        .map_err(err)?;
    if let Some(item) = a.store.list(None).next().await {
        item.map_err(err)?;
    }
    Ok("OK")
}
pub fn random_nonce() -> String {
    STANDARD.encode(rand::random::<[u8; 16]>())
}
pub fn valid_key(k: Option<&str>) -> Result<&str> {
    k.filter(|s| s.len() <= 256 && decode(s).is_some_and(|v| !v.is_empty()))
        .ok_or(Code::BAD_REQUEST)
}
pub fn field(m: &Meta, k: &str, d: u64) -> u64 {
    m.get(k).and_then(|s| s.parse().ok()).unwrap_or(d)
}
fn valid(id: &str) -> bool {
    (10..=16).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit())
}
pub async fn fetch(a: &mut App, id: &str) -> Result<Meta> {
    if !valid(id) {
        return Err(Code::NOT_FOUND);
    }
    let meta: Meta = a.db.hgetall(id).await.map_err(err)?;
    if ["nonce", "owner", "metadata", "auth"]
        .iter()
        .any(|k| !meta.contains_key(*k))
    {
        return Err(Code::NOT_FOUND);
    }
    if meta.contains_key("prefix") {
        // Register legacy, prefixed object names when accessed.
        let name = path(id, &meta)?;
        let ttl: i64 = a.db.ttl(id).await.map_err(err)?;
        if ttl >= 0 {
            redis::cmd("ZADD")
                .arg(QUEUE)
                .arg("NX")
                .arg(now() + ttl as u64)
                .arg(name.as_ref())
                .query_async::<()>(&mut a.db)
                .await
                .map_err(err)?;
        }
    }
    Ok(meta)
}
pub fn path(id: &str, m: &Meta) -> Result<Key> {
    match m.get("prefix") {
        None => Ok(Key::from(id)),
        Some(p) => Ok(Key::from(format!(
            "{}-{id}",
            p.parse::<u32>().map_err(err)?
        ))),
    }
}
pub fn store_err(e: object_store::Error) -> Code {
    if matches!(e, object_store::Error::NotFound { .. }) {
        Code::NOT_FOUND
    } else {
        err(e)
    }
}
async fn sweep(a: &mut App) -> Result<()> {
    let ids: Vec<String> = redis::cmd("ZRANGEBYSCORE")
        .arg(QUEUE)
        .arg("-inf")
        .arg(now())
        .arg("LIMIT")
        .arg(0)
        .arg(256)
        .query_async(&mut a.db)
        .await
        .map_err(err)?;
    for id in ids {
        let record = match id.split_once('-') {
            Some((prefix, record)) if prefix.parse::<u32>().is_ok() => record,
            _ => id.as_str(),
        };
        if !valid(record) {
            continue;
        }
        let ttl: i64 = a.db.ttl(record).await.map_err(err)?;
        if ttl >= 0 {
            a.db.zadd::<_, _, _, ()>(QUEUE, &id, now() + ttl as u64 + 1)
                .await
                .map_err(err)?;
            continue;
        }
        if ttl != -2 {
            continue;
        }
        match a.store.delete(&Key::from(id.as_str())).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => {
                a.db.zrem::<_, _, ()>(QUEUE, &id).await.map_err(err)?;
            }
            Err(e) => {
                err(e);
            }
        }
    }
    Ok(())
}
pub(super) fn now() -> u64 {
    std::time::UNIX_EPOCH.elapsed().unwrap().as_secs()
}
pub async fn cleaner(mut a: App) {
    loop {
        let _ = sweep(&mut a).await;
        tokio::time::sleep(Duration::from_secs(5)).await
    }
}
struct Upload {
    id: String,
    owner: String,
    nonce: String,
    metadata: String,
    key: String,
    ttl: u64,
    limit: u64,
}
impl Upload {
    fn new(a: &App, v: &Value) -> Result<Self> {
        let metadata = v["fileMetadata"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 131072)
            .ok_or(Code::BAD_REQUEST)?;
        let key = valid_key(
            v["authorization"]
                .as_str()
                .and_then(|s| s.split_once(' '))
                .map(|x| x.1),
        )?;
        let get = |k: &str, d: u64, max: u64| {
            if v[k].is_null() {
                Ok(d)
            } else {
                v[k].as_u64()
                    .filter(|x| *x > 0 && *x <= max)
                    .ok_or(Code::BAD_REQUEST)
            }
        };
        Ok(Self {
            id: hex::encode(rand::random::<[u8; 8]>()),
            owner: hex::encode(rand::random::<[u8; 16]>()),
            nonce: random_nonce(),
            metadata: metadata.into(),
            key: key.into(),
            ttl: get("timeLimit", a.seconds, a.ttl)?,
            limit: get("dlimit", a.count, a.limit)?,
        })
    }
    fn reply(&self, a: &App, ws: bool) -> Value {
        json!({"url":format!("{}/download/{}/",a.base,self.id),"id":self.id,(if ws{"ownerToken"}else{"owner"}):self.owner})
    }
    async fn save(&self, a: &mut App, stream: impl Stream<Item = Result<Bytes>>) -> Result<()> {
        let id = &self.id;
        let reserved: bool = Script::new("if redis.call('exists',KEYS[1])==1 then return 0 end return redis.call('zadd',KEYS[2],'NX',ARGV[1],KEYS[1])")
.key(id).key(QUEUE).arg(now()+86400).invoke_async(&mut a.db).await.map_err(err)?;
        if !reserved {
            return Err(Code::CONFLICT);
        }
        let mut writer =
            BufWriter::with_capacity(a.store.clone(), Key::from(id.as_str()), 8 * 1024 * 1024)
                .with_max_concurrency(2);
        let write = async {
            let mut total = 0;
            tokio::pin!(stream);
            while let Some(chunk) = tokio::time::timeout(Duration::from_secs(120), stream.next())
                .await
                .map_err(|_| Code::REQUEST_TIMEOUT)?
            {
                let chunk = chunk?;
                total += chunk.len() as u64;
                if total > encrypted_size(a.max) {
                    return Err(Code::PAYLOAD_TOO_LARGE);
                }
                writer.put(chunk).await.map_err(err)?;
            }
            if total == 0 {
                return Err(Code::BAD_REQUEST);
            }
            writer.shutdown().await.map_err(err)
        };
        if let Err(e) = tokio::time::timeout(Duration::from_secs(82800), write)
            .await
            .unwrap_or(Err(Code::REQUEST_TIMEOUT))
        {
            let _ = writer.abort().await;
            let _ = a.db.zrem::<_, _, ()>(QUEUE, id).await;
            return Err(e);
        }
        redis::pipe()
            .atomic()
            .cmd("HSET")
            .arg(id)
            .arg("owner")
            .arg(&self.owner)
            .arg("metadata")
            .arg(&self.metadata)
            .arg("auth")
            .arg(&self.key)
            .arg("nonce")
            .arg(&self.nonce)
            .arg("dlimit")
            .arg(self.limit)
            .ignore()
            .cmd("EXPIRE")
            .arg(id)
            .arg(self.ttl)
            .ignore()
            .cmd("ZADD")
            .arg(QUEUE)
            .arg(now() + self.ttl)
            .arg(id)
            .ignore()
            .query_async::<()>(&mut a.db)
            .await
            .map_err(err)
    }
}
pub async fn upload(State(mut a): State<App>, h: HeaderMap, body: Body) -> Result<Response> {
    accounts::allow(&a, &h, None).await?;
    let u = Upload::new(
        &a,
        &json!({"fileMetadata":h.get("x-file-metadata").and_then(|s|s.to_str().ok()),"authorization":h.get("authorization").and_then(|s|s.to_str().ok())}),
    )?;
    u.save(
        &mut a,
        body.into_data_stream()
            .map(|b| b.map_err(|_| Code::BAD_REQUEST)),
    )
    .await?;
    Ok(challenge(Json(u.reply(&a, false)), &u.nonce))
}
pub async fn ws(State(a): State<App>, h: HeaderMap, ws: WebSocketUpgrade) -> Response {
    if let Some(origin) = h.get(header::ORIGIN)
        && origin.as_bytes() != a.base.as_bytes()
    {
        return Code::FORBIDDEN.into_response();
    }
    ws.max_message_size(1024 * 1024)
        .on_upgrade(move |mut socket| async move {
            let msg = match receive(a, h, &mut socket).await {
                Ok(()) => json!({"ok":true}),
                Err(e) => json!({"error":e.as_u16()}),
            };
            let _ = socket.send(Message::Text(msg.to_string().into())).await;
            let _ = socket.send(Message::Close(None)).await;
        })
}
async fn receive(mut a: App, h: HeaderMap, s: &mut WebSocket) -> Result<()> {
    let bad = Code::BAD_REQUEST;
    let first = tokio::time::timeout(Duration::from_secs(30), s.recv())
        .await
        .map_err(|_| bad)?
        .ok_or(bad)?
        .map_err(|_| bad)?;
    let v: Value = serde_json::from_slice(&first.into_data()).map_err(|_| bad)?;
    accounts::allow(&a, &h, v["bearer"].as_str()).await?;
    let u = Upload::new(&a, &v)?;
    s.send(Message::Text(u.reply(&a, true).to_string().into()))
        .await
        .map_err(|_| bad)?;
    let chunks = futures_util::stream::unfold(s, |s| async move {
        loop {
            match s.recv().await {
                Some(Ok(Message::Binary(b))) if b.as_ref() == [0] => return None,
                Some(Ok(Message::Binary(b))) => return Some((Ok(b), s)),
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                _ => return Some((Err(Code::BAD_REQUEST), s)),
            }
        }
    });
    u.save(&mut a, chunks).await
}
