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
    let key = format!("send:list:{:x}", Sha256::digest(format!("{user}{kid}")));
    if method == axum::http::Method::POST {
        let data = axum::body::to_bytes(body, 10485760)
            .await
            .map_err(|_| Code::PAYLOAD_TOO_LARGE)?;
        a.db.set_ex::<_, _, ()>(key, data.as_ref(), a.ttl)
            .await
            .map_err(err)?;
        Ok("OK".into_response())
    } else {
        let data: Option<Vec<u8>> = a.db.get(key).await.map_err(err)?;
        Ok(data.ok_or(Code::NOT_FOUND)?.into_response())
    }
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
pub async fn login(State(mut a): State<App>) -> Result<Response> {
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
        ("scope", format!("profile {scope}")),
        ("redirect_uri", format!("{}/oauth", a.base)),
        ("state", state.clone()),
    ]);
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
    let ttl = auth["expires_in"].as_u64().unwrap_or(3600).clamp(1, 3600);
    let sid = random();
    a.db.set_ex::<_, _, ()>(format!("send:session:{sid}"), user, ttl)
        .await
        .map_err(err)?;
    redirect(&a, "/", "send_session", &sid, ttl)
}
pub async fn session(a: &App, h: &HeaderMap) -> Result<Option<String>> {
    let Some(id) = cookie(h, "send_session") else {
        return Ok(None);
    };
    a.db.clone()
        .get(format!("send:session:{id}"))
        .await
        .map_err(err)
}
pub async fn logout(State(mut a): State<App>, h: HeaderMap) -> Result<Response> {
    if let Some(id) = cookie(&h, "send_session") {
        a.db.del::<_, ()>(format!("send:session:{id}"))
            .await
            .map_err(err)?;
    }
    redirect(&a, "/", "send_session", "", 0)
}
pub async fn config(State(a): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    let mut v = (*a.config).clone();
    v["ACCOUNTS"] = json!({"enabled":client_id().is_ok(),"required":env("FXA_REQUIRED","false")=="true","signedIn":session(&a,&h).await?.is_some()});
    Ok(Json(v))
}
pub async fn allow(a: &App, h: &HeaderMap, bearer: Option<&str>) -> Result<()> {
    if env("FXA_REQUIRED", "false") == "true" && session(a, h).await?.is_none() {
        check(a, bearer).await?;
    }
    Ok(())
}
