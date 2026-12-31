use super::*;
use account::sync_error;
use futures_util::lock::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::rc::Rc;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    #[serde(rename = "ownerToken", alias = "token")]
    pub token: String,
    pub name: String,
    pub url: String,
    #[serde(rename = "expiresAt", alias = "expires")]
    pub expires: u64,
    #[serde(flatten)]
    pub details: BTreeMap<String, Value>,
}
thread_local! {
    static SYNC:Rc<Mutex<()>>=Rc::new(Mutex::new(()));
    static SHOWN:RefCell<Vec<Entry>>=const{RefCell::new(Vec::new())};
    static ACTIVE:std::cell::Cell<bool>=const{std::cell::Cell::new(true)};
}
pub fn stop() {
    ACTIVE.set(false)
}
fn storage() -> Option<web_sys::Storage> {
    win().local_storage().ok().flatten()
}
fn local_key() -> String {
    match config()["ACCOUNTS"]["account"].as_str() {
        Some(id) => format!("send:history:{id}"),
        None => "send:history".into(),
    }
}
fn valid_id(id: &str) -> bool {
    (10..=16).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit())
}
fn now() -> u64 {
    js_sys::Date::now() as u64
}
fn read(key: &str) -> Result<Vec<Entry>> {
    let Some(s) = storage() else {
        return Ok(SHOWN.with_borrow(Clone::clone));
    };
    let Some(v) = s.get_item(key)? else {
        return Ok(vec![]);
    };
    serde_json::from_str(&v).map_err(|_| sync_error())
}
fn save(list: &[Entry]) -> Result<()> {
    if let Some(s) = storage() {
        s.set_item(&local_key(), &serde_json::to_string(list).map_err(err)?)?;
    }
    Ok(())
}
fn migrate() -> Result<()> {
    let Some(s) = storage() else { return Ok(()) };
    let key = local_key();
    let mut list = read(&key)?;
    let mut remove = Vec::new();
    if key != "send:history" {
        list.extend(read("send:history")?);
        remove.push("send:history".to_string());
    }
    // Read the original one-key-per-upload schema only for the matching user.
    if let Some(user) = s.get_item("user")?
        && let Ok(v) = serde_json::from_str::<Value>(&user)
        && let Some(uid) = v["uid"].as_str()
    {
        use sha2::{Digest, Sha256};
        if config()["ACCOUNTS"]["account"] != encode(&Sha256::digest(uid.as_bytes())) {
            return Ok(());
        }
    }
    for i in 0..s.length()? {
        if let Some(k) = s.key(i)?
            && valid_id(&k)
            && let Some(v) = s.get_item(&k)?
            && let Ok(e) = serde_json::from_str::<Entry>(&v)
            && e.id == k
        {
            list.push(e);
            remove.push(k);
        }
    }
    if !remove.is_empty() {
        save(&list)?;
        for k in remove {
            s.remove_item(&k)?
        }
    }
    Ok(())
}
impl Entry {
    pub fn store(&self) -> Result<()> {
        let mut list = read(&local_key())?;
        list.insert(0, self.clone());
        save(&list)?;
        if storage().is_none() {
            SHOWN.set(list);
            el("items").set_text_content(None);
        }
        Ok(())
    }
    pub async fn request(&self, action: &str, mut data: Value) -> Result<Response> {
        if !valid_id(&self.id) {
            return Err(bad());
        }
        data["owner_token"] = self.token.clone().into();
        Request::post(&format!("/api/{action}/{}", self.id))
            .json(&data)
            .map_err(err)?
            .send()
            .await
            .map_err(err)
    }
    pub async fn post(&self, action: &str, data: Value) -> Result<Response> {
        check(self.request(action, data).await?)
    }
    async fn update(&mut self) -> Result<bool> {
        if !valid_id(&self.id) || self.expires <= now() {
            return Ok(false);
        }
        let response = self.request("info", json!({})).await?;
        if response.status() == 404 {
            return Ok(false);
        }
        let info: Value = check(response)?.json().await.map_err(err)?;
        for k in ["dlimit", "dtotal", "hasPassword"] {
            if !info[k].is_null() {
                self.details.insert(k.into(), info[k].clone());
            }
        }
        let secret = self
            .url
            .split_once('#')
            .map(|x| x.1)
            .unwrap_or_default()
            .to_owned();
        if !decode(&secret).is_some_and(|v| v.len() == 16) {
            return Err(sync_error());
        }
        self.details.insert("secretKey".into(), secret.into());
        self.details
            .entry("manifest".to_owned())
            .or_insert_with(|| json!({"files":[]}));
        Ok(true)
    }
    fn render(&self) {
        let row = node(&el("items"), "article", "");
        row.set_class_name("item");
        row.set_attribute("data-id", &self.id).unwrap();
        let link = node(&row, "a", &self.name);
        if self.url.starts_with("https://") || self.url.starts_with("http://") {
            link.set_attribute("href", &self.url).unwrap()
        }
        if self.details.get("hasPassword") == Some(&Value::Bool(true)) {
            node(&row, "small", "🔒");
        }
        if let Some(size) = self.details.get("size") {
            node(&row, "small", &bytes(number(size)));
        }
        let total = self.details.get("dtotal").map_or(0, number);
        let limit = self.details.get("dlimit").map_or(1, number);
        let remaining = node(&row, "small", "");
        remaining.set_class_name("expiry");
        let choices = node(&row, "select", "");
        choices
            .set_attribute("aria-label", &pair("Limit pobrań", "Download limit"))
            .unwrap();
        let mut options: Vec<Value> = config()["DEFAULTS"]["DOWNLOAD_COUNTS"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| number(v) > total)
            .cloned()
            .collect();
        if !options.contains(&json!(limit)) {
            options.push(json!(limit))
        }
        select(&choices, &Value::Array(options), limit, false);
        for (action, label) in [
            ("delete", tr("deleteButtonHover", "Delete")),
            ("copy", tr("copyLinkButton", "Copy link")),
            ("qr", "QR".into()),
            ("share", tr("shareLinkButton", "Share")),
        ] {
            if action == "share" && !ui::can_share() {
                continue;
            }
            let b = node(&row, "button", &label);
            b.set_attribute("data-action", action).unwrap();
        }
        if let Some(files) = self
            .details
            .get("manifest")
            .and_then(|v| v["files"].as_array())
            .filter(|v| v.len() > 1)
        {
            let details = node(&row, "details", "");
            node(
                &details,
                "summary",
                &i18n::count("fileCount", "num", files.len() as u64),
            );
            for f in files {
                node(
                    &details,
                    "div",
                    &format!(
                        "{} · {}",
                        f["name"].as_str().unwrap_or_default(),
                        bytes(number(&f["size"]))
                    ),
                );
            }
        }
    }
}
fn timer() {
    SHOWN.with_borrow(|items| {
        for file in items {
            let count = file
                .details
                .get("dlimit")
                .map_or(1, number)
                .saturating_sub(file.details.get("dtotal").map_or(0, number));
            if let Ok(Some(label)) =
                el("items").query_selector(&format!("[data-id='{}'] .expiry", file.id))
            {
                let ms = file.expires.saturating_sub(now());
                let s = if ms == 0 {
                    tr("linkExpiredAlt", "Expired")
                } else {
                    i18n::expiry(count, ms)
                };
                label.set_text_content(Some(&s))
            }
        }
    });
}
struct Remote {
    path: String,
    identity: String,
    key: [u8; 16],
    revision: Option<String>,
    entries: Vec<Entry>,
}
impl Remote {
    async fn load() -> Result<Option<Self>> {
        let c = config();
        let a = &c["ACCOUNTS"];
        let Some(id) = a["account"].as_str() else {
            return Ok(None);
        };
        let key = account::key(a)?;
        let path = format!("/api/filelist/{}", account::kid(&key));
        let r = Request::get(&path)
            .header("X-Send-Account", id)
            .send()
            .await
            .map_err(err)?;
        let (revision, entries) = if r.status() == 404 {
            (None, vec![])
        } else {
            let r = check(r)?;
            let revision = r.headers().get("etag").ok_or_else(sync_error)?;
            let bytes = r.binary().await.map_err(err)?;
            let decrypted = account::decrypt(&key, &bytes)?;
            (
                Some(revision),
                serde_json::from_slice(&decrypted).map_err(|_| sync_error())?,
            )
        };
        Ok(Some(Self {
            path,
            identity: id.to_string(),
            key,
            revision,
            entries,
        }))
    }
    async fn publish(&self, list: &[Entry]) -> Result<bool> {
        if self.entries == list && self.revision.as_deref() != Some("\"import\"") {
            return Ok(true);
        }
        let bytes = account::encrypt(
            &self.key,
            &serde_json::to_vec(list).map_err(err)?,
            transfer::random()?,
        )?;
        let req = Request::post(&self.path)
            .header("X-Send-Account", &self.identity)
            .header("Content-Type", "application/octet-stream");
        let req = match self.revision.as_deref() {
            None | Some("\"import\"") => req.header("If-None-Match", "*"),
            Some(tag) => req.header("If-Match", tag),
        };
        let r = req
            .body(Uint8Array::from(bytes.as_slice()))
            .map_err(err)?
            .send()
            .await
            .map_err(err)?;
        if r.status() == 412 {
            return Ok(false);
        }
        check(r)?;
        Ok(true)
    }
}
async fn sync() -> Result<()> {
    let mutex = SYNC.with(Clone::clone);
    let _guard = mutex.lock().await;
    for _ in 0..5 {
        if !ACTIVE.get() {
            return Ok(());
        }
        let remote = Remote::load().await;
        let local = read(&local_key())?;
        let mut merged = BTreeMap::new();
        for entry in remote
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .into_iter()
            .flat_map(|r| &r.entries)
            .chain(&local)
        {
            merged.insert(entry.id.clone(), entry.clone());
        }
        let mut list = Vec::new();
        let mut incomplete = false;
        for mut entry in merged.into_values() {
            match entry.update().await {
                Ok(false) => continue,
                Err(_) => {
                    incomplete = true;
                    if !valid_id(&entry.id) {
                        return Err(sync_error());
                    }
                }
                _ => {}
            }
            list.push(entry);
        }
        list.sort_by(|a, b| {
            b.details
                .get("createdAt")
                .map_or(0, number)
                .cmp(&a.details.get("createdAt").map_or(0, number))
                .then(a.id.cmp(&b.id))
        });
        if !ACTIVE.get() {
            return Ok(());
        }
        if !incomplete
            && let Ok(Some(r)) = &remote
            && !r.publish(&list).await?
        {
            continue;
        }
        if !ACTIVE.get() {
            return Ok(());
        }
        if read(&local_key())? != local {
            continue;
        }
        save(&list)?;
        if SHOWN.with_borrow(|last| last != &list)
            || el("items").child_element_count() as usize != list.len()
        {
            el("items").set_text_content(None);
            for e in &list {
                e.render()
            }
            SHOWN.set(list.clone());
        }
        show("history", !list.is_empty());
        show("intro", list.is_empty());
        timer();
        if incomplete || remote.is_err() {
            return Err(sync_error());
        }
        return Ok(());
    }
    Err(sync_error())
}
pub async fn refresh() {
    match sync().await {
        Err(e) => text("sync-status", &e.as_string().unwrap_or_default()),
        Ok(()) => text("sync-status", ""),
    }
}
pub async fn capacity() -> Result<()> {
    refresh().await;
    let limit = number(&config()["LIMITS"]["MAX_ARCHIVES_PER_USER"]);
    if SHOWN.with_borrow(|v| v.len() as u64) >= limit {
        return Err(i18n::count("tooManyArchives", "count", limit).into());
    }
    Ok(())
}
fn action(event: &web_sys::Event) {
    let Some(target) = event.target().and_then(|v| v.dyn_into::<Element>().ok()) else {
        return;
    };
    let Some(id) = target
        .closest("[data-id]")
        .ok()
        .flatten()
        .and_then(|r| r.get_attribute("data-id"))
    else {
        return;
    };
    let Some(e) = SHOWN.with_borrow(|l| l.iter().find(|f| f.id == id).cloned()) else {
        return;
    };
    if event.type_() == "change" && target.tag_name() == "SELECT" {
        let limit = target.unchecked_into::<HtmlSelectElement>().value();
        run(async move {
            let result = e
                .post(
                    "params",
                    json!({"dlimit":limit.parse::<u64>().map_err(err)?}),
                )
                .await;
            SHOWN.set(vec![]);
            refresh().await;
            result?;
            Ok(())
        });
        return;
    }
    match target.get_attribute("data-action").as_deref() {
        Some("delete") => run(async move {
            if config()["WEB_UI"]["SHOW_DELETE_CONFIRM"] == true
                && !win().confirm_with_message(&format!(
                    "{} {}",
                    tr("deleteConfirmation", "Delete?"),
                    e.name
                ))?
            {
                return Ok(());
            }
            let r = e.request("delete", json!({})).await?;
            if r.status() != 404 {
                check(r)?;
            }
            refresh().await;
            Ok(())
        }),
        Some("copy") => run(ui::copy(e.url, target)),
        Some("share") => run(ui::share(e.url, e.name)),
        Some("qr") => ui::qr(&e.url),
        _ => {}
    }
}
pub fn show_items() -> Result<()> {
    migrate()?;
    text("recent", &pair("Wysłane pliki", "Sent files"));
    el("sync").set_attribute("aria-label", &pair("Odśwież historię", "Refresh history"))?;
    for event in ["click", "change"] {
        EventListener::new(&el("items"), event, action).forget()
    }
    click(&el("sync"), || spawn_local(refresh()));
    EventListener::new(&win(), "focus", |_| spawn_local(refresh())).forget();
    EventListener::new(&win(), "storage", |e| {
        if let Ok(k) = js_sys::Reflect::get(e, &"key".into())
            && k.as_string()
                .is_some_and(|s| s == "send:logout" || s == "send:login")
        {
            stop();
            let _ = win().location().reload();
        }
    })
    .forget();
    gloo_timers::callback::Interval::new(120000, || spawn_local(refresh())).forget();
    gloo_timers::callback::Interval::new(30000, timer).forget();
    spawn_local(refresh());
    Ok(())
}
