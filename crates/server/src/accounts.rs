use super::*;
use sha2::{Digest, Sha256};
pub async fn check(a: &App, bearer: Option<&str>) -> Result<String> {
    let denied = Code::UNAUTHORIZED;
    let token = bearer.filter(|v| !v.is_empty()).ok_or(denied)?;
    let cfg = discovery(a).await?;
    let endpoint = cfg["jwks_uri"]
        .as_str()
        .ok_or(denied)?
        .replace("jwks", "verify");
    let result: Value = a
        .http
        .post(endpoint)
        .json(&json!({"token":token}))
        .send()
        .await
        .map_err(err)?
        .error_for_status()
        .map_err(|_| denied)?
        .json()
        .await
        .map_err(err)?;
    let scope = env("FXA_KEY_SCOPE", "https://identity.mozilla.com/apps/send");
    if !result["scope"]
        .as_array()
        .is_some_and(|v| v.contains(&Value::String(scope)))
    {
        return Err(denied);
    }
    Ok(result["user"].as_str().ok_or(denied)?.into())
}
pub async fn list(
    State(mut a): State<App>,
    Path(kid): Path<String>,
    h: HeaderMap,
    method: axum::http::Method,
    body: Body,
) -> Result<Response> {
    if kid.len() != 16
        || !kid
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(Code::NOT_FOUND);
    }
    let user = match session(&a, &h).await? {
        Some(user) => user,
        None => check(&a, token(&h)).await?,
    };
    if let Some(expected) = h.get("x-send-account")
        && expected.as_bytes() != identity(&user).as_bytes()
    {
        return Err(Code::UNAUTHORIZED);
    }
    let digest = format!("{:x}", Sha256::digest(format!("{user}{kid}")));
    let key = format!("send:list:{digest}");
    let script = Script::new(include_str!("list.lua"));
    let mut op = script.prepare_invoke();
    op.key(&key).key(format!("{key}:revision"));
    if method == axum::http::Method::POST {
        let data = axum::body::to_bytes(body, 10485760)
            .await
            .map_err(|_| Code::PAYLOAD_TOO_LARGE)?;
        let condition = if h.contains_key(header::IF_MATCH) {
            "replace"
        } else if h.contains_key(header::IF_NONE_MATCH) {
            "create"
        } else {
            "put"
        };
        let expected = h
            .get(header::IF_MATCH)
            .map(|v| v.as_bytes())
            .unwrap_or_default();
        let rev = format!("\"{}\"", random());
        let saved: bool = op
            .arg(condition)
            .arg(expected)
            .arg(data.as_ref())
            .arg(&rev)
            .arg(a.ttl)
            .invoke_async(&mut a.db)
            .await
            .map_err(err)?;
        if !saved {
            return Err(Code::PRECONDITION_FAILED);
        }
        Ok(([(header::ETAG, rev)], "OK").into_response())
    } else {
        let (data, rev): (Option<Vec<u8>>, String) =
            op.arg("read").invoke_async(&mut a.db).await.map_err(err)?;
        if let Some(data) = data {
            return Ok(([(header::ETAG, rev)], data).into_response());
        }
        // Read a list written by the old FS/S3 backend after importing Redis.
        let legacy = format!("filelist-{digest}");
        let prefix: Option<u32> = a.db.hget(&legacy, "prefix").await.map_err(err)?;
        let Some(prefix) = prefix else {
            return Err(Code::NOT_FOUND);
        };
        let obj = a
            .store
            .get(&format!("{prefix}-{legacy}").into())
            .await
            .map_err(store_err)?;
        Ok((
            [(header::ETAG, "\"import\"")],
            Body::from_stream(obj.into_stream()),
        )
            .into_response())
    }
}

fn identity(user: &str) -> String {
    encode(&Sha256::digest(user.as_bytes()))
}

fn client_id() -> Result<String> {
    std::env::var("FXA_CLIENT_ID")
        .ok()
        .filter(|v| !v.is_empty())
        .ok_or(Code::NOT_FOUND)
}
async fn discovery(a: &App) -> Result<Value> {
    let base = std::env::var("FXA_URL").map_err(|_| Code::UNAUTHORIZED)?;
    a.http
        .get(format!("{base}/.well-known/openid-configuration"))
        .send()
        .await
        .map_err(err)?
        .error_for_status()
        .map_err(err)?
        .json()
        .await
        .map_err(err)
}
fn cookie<'a>(h: &'a HeaderMap, name: &str) -> Option<&'a str> {
    h.get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .filter_map(|s| s.trim().split_once('='))
        .find(|(k, v)| *k == name && v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(|(_, v)| v)
}
fn redirect(a: &App, url: &str, name: &str, value: &str, ttl: u64) -> Result<Response> {
    let secure = if a.base.starts_with("https://") {
        "; Secure"
    } else {
        ""
    };
    let cookie = format!("{name}={value}; Max-Age={ttl}; Path=/; HttpOnly; SameSite=Lax{secure}");
    Response::builder()
        .status(Code::SEE_OTHER)
        .header(header::LOCATION, url)
        .header(header::SET_COOKIE, cookie)
        .body(Body::empty())
        .map_err(err)
}
fn random() -> String {
    hex::encode(rand::random::<[u8; 32]>())
}
pub async fn login(
    State(mut a): State<App>,
    axum::extract::Query(query): axum::extract::Query<HashMap<String, String>>,
) -> Result<Response> {
    let client = client_id()?;
    let cfg = discovery(&a).await?;
    let mut url = reqwest::Url::parse(
        cfg["authorization_endpoint"]
            .as_str()
            .ok_or(Code::BAD_GATEWAY)?,
    )
    .map_err(err)?;
    let state = random();
    let verifier = random();
    let scope = env("FXA_KEY_SCOPE", "https://identity.mozilla.com/apps/send");
    url.query_pairs_mut().extend_pairs([
        ("client_id", client),
        ("code_challenge", encode(&Sha256::digest(&verifier))),
        ("code_challenge_method", "S256".into()),
        ("response_type", "code".into()),
        ("action", "email".into()),
        ("access_type", "offline".into()),
        ("scope", format!("profile {scope}")),
        ("redirect_uri", format!("{}/oauth", a.base)),
        ("state", state.clone()),
    ]);
    for k in [
        "keys_jwk",
        "email",
        "entrypoint",
        "utm_campaign",
        "utm_source",
        "utm_content",
        "utm_medium",
        "utm_term",
    ] {
        if let Some(v) = query.get(k).filter(|v| v.len() <= 1024) {
            url.query_pairs_mut().append_pair(k, v);
        }
    }
    a.db.set_ex::<_, _, ()>(format!("send:oauth:{state}"), verifier, 300)
        .await
        .map_err(err)?;
    redirect(&a, url.as_str(), "send_state", &state, 300)
}
#[derive(serde::Deserialize)]
pub struct Callback {
    state: String,
    code: String,
}
pub async fn callback(
    State(mut a): State<App>,
    h: HeaderMap,
    axum::extract::Query(q): axum::extract::Query<Callback>,
) -> Result<Response> {
    let client = client_id()?;
    if cookie(&h, "send_state") != Some(q.state.as_str()) {
        return Err(Code::UNAUTHORIZED);
    }
    let verifier: Option<String> = redis::cmd("GETDEL")
        .arg(format!("send:oauth:{}", q.state))
        .query_async(&mut a.db)
        .await
        .map_err(err)?;
    let verifier = verifier.ok_or(Code::UNAUTHORIZED)?;
    let cfg = discovery(&a).await?;
    let request = json!({
        "code": q.code,
        "client_id": client,
        "code_verifier": verifier,
        "grant_type": "authorization_code",
        "redirect_uri": format!("{}/oauth",a.base)
    });
    let auth: Value = a
        .http
        .post(cfg["token_endpoint"].as_str().ok_or(Code::BAD_GATEWAY)?)
        .json(&request)
        .send()
        .await
        .map_err(err)?
        .error_for_status()
        .map_err(err)?
        .json()
        .await
        .map_err(err)?;
    let user = check(&a, auth["access_token"].as_str()).await?;
    let access = auth["access_token"]
        .as_str()
        .ok_or(Code::UNAUTHORIZED)?
        .to_owned();
    let mut profile = Value::Null;
    if let Some(endpoint) = cfg["userinfo_endpoint"].as_str() {
        let r = a
            .http
            .get(endpoint)
            .bearer_auth(&access)
            .send()
            .await
            .map_err(err)?;
        if r.status().is_success() {
            profile = r.json().await.map_err(err)?;
        }
    }
    let session = Session {
        user,
        access,
        refresh: auth["refresh_token"].as_str().map(str::to_owned),
        expires: expires(&auth),
        bundle: auth["keys_jwe"].as_str().map(str::to_owned),
        profile: json!({"email":profile["email"],"displayName":profile["displayName"],"avatar":profile["avatar"],"avatarDefault":profile["avatarDefault"]}),
    };
    let ttl = if session.refresh.is_some() {
        30 * 86400
    } else {
        session.expires.saturating_sub(now()).max(1)
    };
    let sid = random();
    a.db.set_ex::<_, _, ()>(
        format!("send:session:{sid}"),
        serde_json::to_string(&session).map_err(err)?,
        ttl,
    )
    .await
    .map_err(err)?;
    redirect(&a, "/", "send_session", &sid, ttl)
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Session {
    user: String,
    access: String,
    refresh: Option<String>,
    expires: u64,
    bundle: Option<String>,
    profile: Value,
}
fn expires(auth: &Value) -> u64 {
    now() + auth["expires_in"].as_u64().unwrap_or(3600).clamp(1, 86400)
}

async fn renew(a: &App, s: &mut Session) -> Result<()> {
    let cfg = discovery(a).await?;
    let response=a.http.post(cfg["token_endpoint"].as_str().ok_or(Code::BAD_GATEWAY)?)
        .json(&json!({"client_id":client_id()?,"grant_type":"refresh_token","refresh_token":s.refresh}))
        .send().await.map_err(err)?;
    if response.status().is_client_error() {
        return Err(Code::UNAUTHORIZED);
    }
    let auth: Value = response
        .error_for_status()
        .map_err(err)?
        .json()
        .await
        .map_err(err)?;
    let access = auth["access_token"].as_str().ok_or(Code::BAD_GATEWAY)?;
    if check(a, Some(access)).await? != s.user {
        return Err(Code::UNAUTHORIZED);
    }
    s.access = access.to_owned();
    if let Some(token) = auth["refresh_token"].as_str() {
        s.refresh = Some(token.into())
    }
    s.expires = expires(&auth);
    Ok(())
}

async fn current(a: &App, h: &HeaderMap) -> Result<Option<Session>> {
    let Some(id) = cookie(h, "send_session") else {
        return Ok(None);
    };
    let key = format!("send:session:{id}");
    let lock = format!("{key}:refresh");
    let mut db = a.db.clone();
    for _ in 0..220 {
        let raw: Option<String> = db.get(&key).await.map_err(err)?;
        let Some(raw) = raw else { return Ok(None) };
        let Ok(mut s) = serde_json::from_str::<Session>(&raw) else {
            return Ok(None);
        };
        if s.expires > now() {
            return Ok(Some(s));
        }
        if s.refresh.is_none() {
            return Ok(None);
        }
        // A rotating refresh token may be consumed only once across replicas.
        let acquired:bool=Script::new("if redis.call('get',KEYS[1])~=ARGV[1] then return 0 end return redis.call('set',KEYS[2],'1','NX','EX',25)")
            .key(&key).key(&lock).arg(&raw).invoke_async(&mut db).await.map_err(err)?;
        if !acquired {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        }
        let result = renew(a, &mut s).await;
        let next = match result {
            Ok(()) => serde_json::to_string(&s).map_err(err)?,
            Err(Code::UNAUTHORIZED) => String::new(),
            Err(e) => {
                let _ = db.del::<_, ()>(&lock).await;
                return Err(e);
            }
        };
        // Log out wins when a refresh races with session deletion.
        let saved:bool=Script::new("redis.call('del',KEYS[2]); if redis.call('get',KEYS[1])~=ARGV[1] then return 0 end; if ARGV[2]=='' then redis.call('del',KEYS[1]); return 0 end; redis.call('set',KEYS[1],ARGV[2],'KEEPTTL'); return 1")
            .key(&key).key(&lock).arg(raw).arg(next).invoke_async(&mut db).await.map_err(err)?;
        return Ok(saved.then_some(s));
    }
    Err(Code::SERVICE_UNAVAILABLE)
}
pub async fn session(a: &App, h: &HeaderMap) -> Result<Option<String>> {
    Ok(current(a, h).await?.map(|s| s.user))
}
pub async fn logout(State(mut a): State<App>, h: HeaderMap) -> Result<Response> {
    if let Some(id) = cookie(&h, "send_session") {
        let raw: Option<String> = redis::cmd("GETDEL")
            .arg(format!("send:session:{id}"))
            .query_async(&mut a.db)
            .await
            .map_err(err)?;
        if let Some(s) = raw.and_then(|v| serde_json::from_str::<Session>(&v).ok())
            && let Ok(cfg) = discovery(&a).await
            && let Some(url) = cfg["revocation_endpoint"].as_str()
        {
            for (field, token) in [("refresh_token", s.refresh), ("token", Some(s.access))] {
                if let Some(t) = token {
                    let _ = a.http.post(url).json(&json!({(field):t})).send().await;
                }
            }
        }
    }
    redirect(&a, "/", "send_session", "", 0)
}
pub async fn config(State(a): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    let mut v = (*a.config).clone();
    let s = current(&a, &h).await?;
    v["ACCOUNTS"] = json!({
        "enabled":client_id().is_ok(),"required":env("FXA_REQUIRED","false")=="true",
        "signedIn":s.is_some(),"account":s.as_ref().map(|s|identity(&s.user)),
        "profile":s.as_ref().map(|s|&s.profile),"bundle":s.as_ref().and_then(|s|s.bundle.as_deref()),
        "scope":env("FXA_KEY_SCOPE","https://identity.mozilla.com/apps/send")
    });
    Ok(Json(v))
}
pub async fn allow(a: &App, h: &HeaderMap, bearer: Option<&str>) -> Result<()> {
    if env("FXA_REQUIRED", "false") == "true" && session(a, h).await?.is_none() {
        check(a, bearer).await?;
    }
    Ok(())
}
