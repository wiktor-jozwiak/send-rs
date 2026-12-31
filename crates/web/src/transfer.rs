use super::*;
use futures_util::{SinkExt, StreamExt};
use gloo_net::websocket::{Message, futures::WebSocket};
use gloo_timers::future::TimeoutFuture;
fn random() -> Result<[u8; 16]> {
    let mut b = [0; 16];
    win().crypto()?.get_random_values_with_u8_array(&mut b)?;
    Ok(b)
}
async fn response(ws: &mut WebSocket) -> Result<Value> {
    let Message::Text(s) = ws.next().await.ok_or_else(bad)?.map_err(err)? else {
        return Err(bad());
    };
    let v: Value = serde_json::from_str(&s).map_err(err)?;
    if !v["error"].is_null() {
        return Err(err(format!("Send {}", v["error"])));
    }
    Ok(v)
}
fn selected(id: &str) -> Result<u64> {
    el(id)
        .unchecked_into::<HtmlSelectElement>()
        .value()
        .parse()
        .map_err(err)
}
pub async fn upload() -> Result<()> {
    let files = FILES.with_borrow(Clone::clone);
    let first = files.first().ok_or_else(bad)?;
    let parts = Array::new();
    let mut manifest = Vec::new();
    for f in &files {
        parts.push(f);
        manifest.push(json!({"name":f.name(),"size":f.size() as u64,"type":f.type_()}))
    }
    let blob = Blob::new_with_blob_sequence(&parts)?;
    let size = blob.size() as u64;
    let (name, kind) = if files.len() > 1 {
        (
            archive::name(&first.name(), &config()["DEFAULTS"]),
            "send-archive".into(),
        )
    } else {
        (first.name(), first.type_())
    };
    let meta = json!({"name":name,"size":size,"type":kind,"manifest":{"files":manifest}});
    let secret = random()?;
    let salt = random()?;
    let pass = input("password").value();
    let ttl = selected("time")?;
    let limit = selected("limit")?;
    let info = json!({
        "fileMetadata": encode(&metadata(&secret,meta.to_string().as_bytes(),true).ok_or_else(bad)?),
        "authorization": format!("send-v1 {}",encode(&auth(&secret))),
        "timeLimit": ttl,
        "dlimit": limit
    });
    let url = win().location().origin()?.replacen("http", "ws", 1) + "/api/ws";
    let raw = web_sys::WebSocket::new(&url)?;
    let mut ws = WebSocket::try_from(raw.clone()).map_err(err)?;
    ws.send(Message::Text(info.to_string()))
        .await
        .map_err(err)?;
    let reply = response(&mut ws).await?;
    let mut header = salt.to_vec();
    header.extend((RECORD as u32).to_be_bytes());
    header.push(0);
    ws.send(Message::Bytes(header)).await.map_err(err)?;
    let mut records = Records::new(&secret, &salt);
    let mut start = 0;
    loop {
        let end = (start + PAYLOAD as u64).min(size);
        let chunk = blob.slice_with_f64_and_f64(start as f64, end as f64)?;
        let data = Uint8Array::new(&JsFuture::from(chunk.array_buffer()).await?).to_vec();
        let encrypted = records.seal(data, end == size).ok_or_else(bad)?;
        ws.send(Message::Bytes(encrypted)).await.map_err(err)?;
        while raw.buffered_amount() > 1048576 {
            if raw.ready_state() != 1 {
                return Err(bad());
            }
            TimeoutFuture::new(10).await
        }
        start = end;
        progress(start, size);
        if end == size {
            break;
        }
    }
    ws.send(Message::Bytes(vec![0])).await.map_err(err)?;
    if response(&mut ws).await?["ok"] != true {
        return Err(bad());
    }
    let url = format!(
        "{}#{}",
        reply["url"].as_str().ok_or_else(bad)?,
        encode(&secret)
    );
    let entry = history::Entry {
        id: reply["id"].as_str().ok_or_else(bad)?.into(),
        token: reply["ownerToken"].as_str().ok_or_else(bad)?.into(),
        url: url.clone(),
        name,
        expires: js_sys::Date::now() as u64 + ttl * 1000,
    };
    if !pass.is_empty()
        && let Err(e) = entry
            .post("password", json!({"auth":encode(&password(&pass,&url))}))
            .await
    {
        let _ = entry.post("delete", json!({})).await;
        return Err(e);
    }
    entry.store();
    busy(false);
    for id in ["go", "upload", "security", "description"] {
        show(id, false)
    }
    text("title", &tr("copyLinkDescription", "Share your link"));
    show("share", true);
    input("link").set_value(&url);
    text("copy", &tr("copyLinkButton", "Copy link"));
    text("again", &pair("Wyślij kolejne pliki", "Send more files"));
    click(&el("copy"), || {
        run(async {
            input("link").select();
            JsFuture::from(
                win()
                    .navigator()
                    .clipboard()
                    .write_text(&input("link").value()),
            )
            .await?;
            text("copy", &tr("copiedUrl", "Copied"));
            Ok(())
        })
    });
    let qr = qrcode::QrCode::new(url.as_bytes())
        .map_err(err)?
        .render::<qrcode::render::svg::Color>()
        .max_dimensions(280, 280)
        .build();
    el("qr").set_inner_html(&qr);
    click(&el("qrbutton"), || {
        let _ = el("qr").toggle_attribute("hidden");
    });
    Ok(())
}
fn nonce(r: &Response) -> Result<String> {
    r.headers()
        .get("www-authenticate")
        .and_then(|v| v.split_once(' ').map(|x| x.1.to_string()))
        .ok_or_else(bad)
}
async fn signed(path: &str, key: &[u8], mut n: String) -> Result<Response> {
    for i in 0..2 {
        let signature = sign(key, &decode(&n).ok_or_else(bad)?);
        let r = Request::get(path)
            .header("Authorization", &format!("send-v1 {signature}"))
            .send()
            .await
            .map_err(err)?;
        if r.status() != 401 || i == 1 {
            return check(r);
        }
        n = nonce(&r)?;
    }
    Err(bad())
}
pub async fn recipient(id: String) -> Result<()> {
    text("title", &tr("downloadTitle", "Download files"));
    let loc = win().location();
    let r = get(&format!("/api/exists/{id}")).await?;
    let n = nonce(&r)?;
    let pwd = r.json::<Value>().await.map_err(err)?["requiresPassword"] == true;
    let secret = decode(loc.hash()?.trim_start_matches('#'))
        .filter(|v| v.len() == 16)
        .ok_or_else(bad)?;
    if pwd {
        show("security", true);
        text("passlabel", &tr("unlockInputPlaceholder", "Password"));
        let b = node(
            &el("security"),
            "button",
            &tr("unlockButtonLabel", "Unlock"),
        );
        click(&b, move || {
            let id = id.clone();
            let n = n.clone();
            let secret = secret.clone();
            run(async move {
                let key = password(&input("password").value(), &win().location().href()?);
                prepare(id, secret, key, n).await
            })
        });
        Ok(())
    } else {
        let key = auth(&secret);
        prepare(id, secret, key, n).await
    }
}
async fn prepare(id: String, secret: Vec<u8>, key: [u8; 64], n: String) -> Result<()> {
    let r = signed(&format!("/api/metadata/{id}"), &key, n).await?;
    let next = nonce(&r)?;
    let v: Value = r.json().await.map_err(err)?;
    let cipher = decode(v["metadata"].as_str().ok_or_else(bad)?).ok_or_else(bad)?;
    let meta: Value =
        serde_json::from_slice(&metadata(&secret, &cipher, false).ok_or_else(bad)?).map_err(err)?;
    show("security", false);
    text("status", "");
    text("title", meta["name"].as_str().ok_or_else(bad)?);
    text(
        "description",
        &format!(
            "{} · {} min",
            bytes(number(&meta["size"])),
            number(&v["ttl"]).div_ceil(60000)
        ),
    );
    if let Some(files) = meta["manifest"]["files"].as_array().filter(|v| v.len() > 1) {
        for f in files {
            let row = node(&el("incoming"), "div", "");
            row.set_class_name("item");
            node(&row, "span", f["name"].as_str().unwrap_or("file"));
            node(&row, "small", &bytes(number(&f["size"])));
        }
    }
    text("go", &tr("downloadButtonLabel", "Download"));
    show("go", true);
    click(&el("go"), move || {
        busy(true);
        run(download(
            id.clone(),
            secret.clone(),
            key,
            next.clone(),
            meta.clone(),
        ))
    });
    Ok(())
}
async fn download(
    id: String,
    secret: Vec<u8>,
    key: [u8; 64],
    n: String,
    meta: Value,
) -> Result<()> {
    let r = signed(&format!("/api/download/{id}"), &key, n).await?;
    let mut stream =
        wasm_streams::ReadableStream::from_raw(r.body().ok_or_else(bad)?).into_stream();
    let mut buffer = Vec::new();
    let mut records = None;
    let mut rs = RECORD;
    // Let the browser move completed blocks to its Blob storage instead of
    // retaining every decrypted Uint8Array until the transfer has ended.
    let blocks = Array::new();
    let parts = Array::new();
    let total = number(&meta["size"]);
    let mut processed = 0;
    while let Some(chunk) = stream.next().await {
        buffer.extend(Uint8Array::new(&chunk?).to_vec());
        if records.is_none() {
            if buffer.len() < 21 {
                continue;
            }
            rs = u32::from_be_bytes(buffer[16..20].try_into().unwrap()) as usize;
            if !(18..=1048576).contains(&rs) || buffer[20] != 0 {
                return Err(bad());
            }
            records = Some(Records::new(&secret, &buffer[..16]));
            buffer.drain(..21);
        }
        let mut pos = 0;
        while buffer.len() - pos > rs {
            let p = records
                .as_mut()
                .ok_or_else(bad)?
                .open(&buffer[pos..pos + rs], false)
                .ok_or_else(bad)?;
            processed += p.len() as u64;
            if processed > total {
                return Err(bad());
            }
            parts.push(&Uint8Array::from(p.as_slice()));
            if parts.length() >= 64 {
                blocks.push(Blob::new_with_u8_array_sequence(&parts)?.as_ref());
                parts.set_length(0);
            }
            pos += rs;
        }
        buffer.drain(..pos);
        progress(processed, total);
    }
    let p = records
        .ok_or_else(bad)?
        .open(&buffer, true)
        .ok_or_else(bad)?;
    if processed + p.len() as u64 != total {
        return Err(bad());
    }
    parts.push(&Uint8Array::from(p.as_slice()));
    blocks.push(Blob::new_with_u8_array_sequence(&parts)?.as_ref());
    let blob = archive::pack(Blob::new_with_blob_sequence(&blocks)?, &meta).await?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)?;
    let a = doc()
        .create_element("a")?
        .unchecked_into::<web_sys::HtmlAnchorElement>();
    a.set_href(&url);
    a.set_download(&archive::safe(meta["name"].as_str().unwrap_or("file")));
    a.click();
    gloo_timers::callback::Timeout::new(60000, move || {
        let _ = web_sys::Url::revoke_object_url(&url);
    })
    .forget();
    busy(false);
    show("go", false);
    text("status", &tr("downloadFinish", "Download complete"));
    Ok(())
}
