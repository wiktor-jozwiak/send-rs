mod archive;
mod history;
mod transfer;
use gloo_events::EventListener;
use gloo_net::http::{Request, Response};
use js_sys::{Array, Uint8Array};
use send_protocol::*;
use serde_json::{Value, json};
use std::cell::RefCell;
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{Blob, Element, File, HtmlInputElement, HtmlSelectElement};
type Result<T> = std::result::Result<T, JsValue>;
thread_local! {
 static CONFIG:RefCell<Value>=const{RefCell::new(Value::Null)};
 static FILES:RefCell<Vec<File>>=const{RefCell::new(Vec::new())};
 static LOCALE:RefCell<String>=const{RefCell::new(String::new())};
 static FTL:RefCell<String>=const{RefCell::new(String::new())};
}
fn config() -> Value {
    CONFIG.with_borrow(Clone::clone)
}
fn win() -> web_sys::Window {
    web_sys::window().unwrap()
}
fn doc() -> web_sys::Document {
    win().document().unwrap()
}
fn el(id: &str) -> Element {
    doc().get_element_by_id(id).unwrap()
}
fn input(id: &str) -> HtmlInputElement {
    el(id).unchecked_into()
}
fn show(id: &str, yes: bool) {
    el(id).toggle_attribute_with_force("hidden", !yes).unwrap();
}
fn text(id: &str, s: &str) {
    el(id).set_text_content(Some(s))
}
fn pair(pl: &str, en: &str) -> String {
    LOCALE.with_borrow(|l| if l.starts_with("pl") { pl } else { en }.into())
}
fn tr(key: &str, fallback: &str) -> String {
    FTL.with_borrow(|f| {
        f.lines()
            .find_map(|s| s.strip_prefix(&format!("{key} = ")))
            .filter(|s| !s.contains('{') && !s.is_empty())
            .unwrap_or(fallback)
            .into()
    })
}
fn node(parent: &Element, tag: &str, s: &str) -> Element {
    let n = doc().create_element(tag).unwrap();
    n.set_text_content(Some(s));
    parent.append_child(&n).unwrap();
    n
}
fn click(e: &Element, f: impl Fn() + 'static) {
    EventListener::new(e, "click", move |_| f()).forget()
}
fn err(e: impl std::fmt::Display) -> JsValue {
    e.to_string().into()
}
fn bad() -> JsValue {
    tr("errorPageHeader", "Transfer failed").into()
}
fn run(f: impl Future<Output = Result<()>> + 'static) {
    spawn_local(async move {
        if let Err(e) = f.await {
            text(
                "status",
                &e.as_string()
                    .unwrap_or_else(|| tr("errorPageHeader", "Transfer failed")),
            );
            busy(false);
        }
    })
}
fn busy(b: bool) {
    el("go")
        .unchecked_into::<web_sys::HtmlButtonElement>()
        .set_disabled(b);
    show("cancel", b);
    show("progress", b);
    if b {
        text("status", "");
        progress(0, 1)
    }
}
fn progress(n: u64, total: u64) {
    el("progress")
        .set_attribute("value", &(100 * n / total.max(1)).to_string())
        .unwrap()
}
fn bytes(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let i = ((n.ilog2() / 10) as usize).min(4);
    format!(
        "{:.1} {}",
        n as f64 / 1024f64.powi(i as i32),
        ["B", "KB", "MB", "GB", "TB"][i]
    )
}
async fn get(url: &str) -> Result<Response> {
    let r = Request::get(url).send().await.map_err(err)?;
    check(r)
}
fn check(r: Response) -> Result<Response> {
    match r.status() {
        200..=299 => Ok(r),
        404 => Err(tr("expiredTitle", "Link expired").into()),
        401 => Err(tr("passwordTryAgain", "Incorrect password").into()),
        s => Err(err(format!("HTTP {s}"))),
    }
}
fn number(v: &Value) -> u64 {
    v.as_u64().unwrap_or_default()
}
fn select(e: &Element, values: &Value, default: u64, time: bool) {
    for v in values.as_array().unwrap() {
        let n = number(v);
        let s = if !time {
            n.to_string()
        } else if n.is_multiple_of(86400) {
            format!("{} d", n / 86400)
        } else if n.is_multiple_of(3600) {
            format!("{} h", n / 3600)
        } else if n.is_multiple_of(60) {
            format!("{} min", n / 60)
        } else {
            format!("{n} s")
        };
        let o = node(e, "option", &s);
        o.set_attribute("value", &n.to_string()).unwrap();
        if n == default {
            o.set_attribute("selected", "").unwrap();
        }
    }
}
fn render_files() {
    let list = el("selected");
    list.set_text_content(None);
    FILES.with_borrow(|files| {
        for (i, f) in files.iter().enumerate() {
            let row = node(&list, "div", "");
            row.set_class_name("item");
            node(&row, "span", &f.name());
            node(&row, "small", &bytes(f.size() as u64));
            let b = node(&row, "button", "×");
            b.set_attribute("aria-label", &tr("deleteButtonHover", "Remove"))
                .unwrap();
            click(&b, move || {
                FILES.with_borrow_mut(|fs| {
                    fs.remove(i);
                });
                render_files()
            });
        }
    });
    show("go", FILES.with_borrow(|v| !v.is_empty()));
}
fn add(list: Option<web_sys::FileList>) {
    let Some(list) = list else { return };
    let c = config();
    let limits = &c["LIMITS"];
    FILES.with_borrow_mut(|fs| {
        text("status", "");
        for i in 0..list.length() {
            let Some(f) = list.get(i) else { continue };
            if fs.iter().any(|a| {
                a.name() == f.name()
                    && a.size() == f.size()
                    && a.last_modified() == f.last_modified()
            }) {
                continue;
            }
            if fs.len() as u64 >= number(&limits["MAX_FILES_PER_ARCHIVE"])
                || fs.iter().map(|x| x.size() as u64).sum::<u64>() + f.size() as u64
                    > number(&limits["MAX_FILE_SIZE"])
            {
                text(
                    "status",
                    &pair(
                        "Przekroczono limit plików lub rozmiaru.",
                        "File count or size limit exceeded.",
                    ),
                );
                break;
            }
            fs.push(f);
        }
    });
    render_files();
}
fn sender(c: &Value) {
    let account = &c["ACCOUNTS"];
    if account["enabled"] == true {
        show("login", true);
        if account["signedIn"] == true {
            text("login", &tr("signOut", "Sign out"));
            el("login").set_attribute("href", "#").unwrap();
            click(&el("login"), || {
                run(async {
                    Request::post("/logout").send().await.map_err(err)?;
                    win().location().replace("/")
                })
            });
        } else {
            text("login", &tr("signInOnlyButton", "Sign in"));
            if account["required"] == true {
                text("title", &tr("signInOnlyButton", "Sign in"));
                return;
            }
        }
    }
    let d = &c["DEFAULTS"];
    select(
        &el("time"),
        &d["EXPIRE_TIMES_SECONDS"],
        number(&d["EXPIRE_SECONDS"]),
        true,
    );
    select(
        &el("limit"),
        &d["DOWNLOAD_COUNTS"],
        number(&d["DOWNLOADS"]),
        false,
    );
    show("upload", true);
    show("security", true);
    text("title", &tr("introTitle", "Share files privately"));
    text(
        "description",
        c["WEB_UI"]["DESCRIPTION"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(&pair(
                "Pliki są szyfrowane w przeglądarce. Link wygasa automatycznie.",
                "Files are encrypted in your browser. The link expires automatically.",
            )),
    );
    text("pick", &tr("addFilesButton", "Choose files"));
    text(
        "hint",
        &format!(
            "{} · max. {}",
            tr("dragAndDropFiles", "Drop files here"),
            bytes(number(&c["LIMITS"]["MAX_FILE_SIZE"]))
        ),
    );
    text("expiry", &pair("Wygasa po", "Expires after"));
    text("count", &pair("Limit pobrań", "Download limit"));
    text("passlabel", &tr("addPassword", "Optional password"));
    text("go", &tr("uploadButton", "Upload"));
    EventListener::new(&el("files"), "change", |_| {
        add(input("files").files());
        input("files").set_value("")
    })
    .forget();
    EventListener::new(&doc(), "dragover", |e| e.prevent_default()).forget();
    EventListener::new(&doc(), "drop", |e| {
        e.prevent_default();
        add(e
            .unchecked_ref::<web_sys::DragEvent>()
            .data_transfer()
            .and_then(|d| d.files()))
    })
    .forget();
    EventListener::new(&doc(), "paste", |e| {
        add(e
            .unchecked_ref::<web_sys::ClipboardEvent>()
            .clipboard_data()
            .and_then(|d| d.files()))
    })
    .forget();
    click(&el("go"), || {
        busy(true);
        run(transfer::upload())
    });
    add(input("files").files());
    input("files").set_value("");
    history::show_items();
}
#[wasm_bindgen(start)]
pub fn start() {
    run(async {
        let c: Value = get("/config").await?.json().await.map_err(err)?;
        let ui = &c["WEB_UI"];
        let title = ui["TITLE"].as_str().unwrap_or("Send");
        doc().set_title(title);
        text("brand", title);
        let locale = ui["LOCALE"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| win().navigator().language())
            .unwrap_or_default();
        for lang in [locale.as_str(), locale.split('-').next().unwrap(), "en-US"] {
            if !lang.is_empty()
                && lang.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                && let Ok(r) = get(&format!("/locales/{lang}/send.ftl")).await
            {
                FTL.set(r.text().await.map_err(err)?);
                LOCALE.set(lang.into());
                doc()
                    .document_element()
                    .unwrap()
                    .set_attribute("lang", lang)?;
                break;
            }
        }
        CONFIG.set(c.clone());
        text("status", "");
        text("cancel", &tr("deletePopupCancel", "Cancel"));
        if let Some(url) = ui["FOOTER_SOURCE_URL"]
            .as_str()
            .filter(|s| s.starts_with("https://"))
        {
            el("source").set_attribute("href", url)?
        }
        if !win().is_secure_context() {
            return Err(pair(
                "Wymagany jest HTTPS lub localhost.",
                "Use HTTPS or localhost.",
            )
            .into());
        }
        let loc = win().location();
        let path = loc.pathname()?;
        if let Some(id) = path.strip_prefix("/download/") {
            transfer::recipient(id.trim_end_matches('/').to_owned()).await?
        } else {
            sender(&c)
        }
        Ok(())
    })
}
