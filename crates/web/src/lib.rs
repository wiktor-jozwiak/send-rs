mod i18n;
mod output;
mod ui;
use i18n::tr;
mod account;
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
static ABORT:RefCell<Option<futures_util::future::AbortHandle>>=const{RefCell::new(None)};
 static LAST:std::cell::Cell<u64>=const{std::cell::Cell::new(101)};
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
            if ABORT.with_borrow(Option::is_none) {
                busy(false);
            }
        }
    })
}
fn transfer_task(task: impl Future<Output = Result<()>> + 'static) {
    if ABORT.with_borrow(Option::is_some) {
        return;
    }
    let (handle, registration) = futures_util::future::AbortHandle::new_pair();
    ABORT.set(Some(handle));
    busy(true);
    run(async move {
        let result = futures_util::future::Abortable::new(task, registration).await;
        ABORT.set(None);
        busy(false);
        result.unwrap_or(Ok(()))
    })
}
fn busy(b: bool) {
    el("go")
        .unchecked_into::<web_sys::HtmlButtonElement>()
        .set_disabled(b);
    for id in ["upload", "security", "incoming"] {
        el(id).toggle_attribute_with_force("inert", b).unwrap();
    }
    for id in ["cancel", "progress"] {
        show(id, b)
    }
    if b {
        text("status", "");
        progress(0, 1)
    } else {
        text("progress-text", "");
        LAST.set(101);
        doc().set_title(config()["WEB_UI"]["TITLE"].as_str().unwrap_or("Send"));
        if let Some(href) = el("favicon").get_attribute("data-href") {
            let _ = el("favicon").set_attribute("href", &href);
        }
    }
}
fn progress(n: u64, total: u64) {
    let percent = 100 * n / total.max(1);
    if LAST.replace(percent) == percent {
        return;
    }
    el("progress")
        .set_attribute("value", &percent.to_string())
        .unwrap();
    let label = if win().location().pathname().unwrap_or_default() == "/" {
        "encryptingFile"
    } else {
        "downloadingTitle"
    };
    let info = i18n::format(
        "fileSizeProgress",
        &[("partialSize", &bytes(n)), ("totalSize", &bytes(total))],
    );
    text(
        "progress-text",
        &format!("{} {percent}% {info}", tr(label, "")),
    );
    if doc().hidden() {
        doc().set_title(&format!("{percent}%"))
    }
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 36 36'><circle cx='18' cy='18' r='15.915' fill='none' stroke='#ddd' stroke-width='4'/><circle cx='18' cy='18' r='15.915' fill='none' stroke='#0a84ff' stroke-width='4' stroke-dasharray='{percent} 100' transform='rotate(-90 18 18)'/></svg>"
    );
    let url = format!("data:image/svg+xml,{}", js_sys::encode_uri_component(&svg));
    let _ = el("favicon").set_attribute("href", &url);
}
fn bytes(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let i = ((n.ilog2() / 10) as usize).min(4);
    format!(
        "{} {}",
        {
            let value = n as f64 / 1024f64.powi(i as i32);
            if value.fract() == 0.0 {
                value.to_string()
            } else {
                format!("{value:.1}")
            }
        },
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
        let s = if time {
            i18n::duration(n)
        } else {
            i18n::count("downloadCount", "num", n)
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
        for (i, f) in files.iter().enumerate().rev() {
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
    let any = FILES.with_borrow(|v| !v.is_empty());
    for id in ["options", "security", "go"] {
        show(id, any)
    }
    let total = FILES.with_borrow(|v| v.iter().map(|x| x.size() as u64).sum());
    text(
        "total",
        &if any {
            i18n::format("totalSize", &[("size", &bytes(total))])
        } else {
            String::new()
        },
    );
    show(
        "login-cta",
        !any && config()["ACCOUNTS"]["enabled"] == true && config()["ACCOUNTS"]["signedIn"] != true,
    );
    if !any {
        input("password").set_value("");
        input("protect").set_checked(false);
        input("password").set_type("password");
        let _ = el("eye-icon").set_attribute("src", "/assets/eye.svg");
        show("passfield", false);
        text("passwarn", "");
    }
}
fn add(list: Option<web_sys::FileList>) {
    let Some(list) = list else { return };
    add_files((0..list.length()).filter_map(|i| list.get(i)).collect())
}
fn add_files(files: Vec<File>) {
    if ABORT.with_borrow(Option::is_some) || !el("share").has_attribute("hidden") {
        return;
    }
    if FILES.with_borrow(|files| files.is_empty()) && !files.is_empty() {
        archive::start();
    }
    let c = config();
    let limits = &c["LIMITS"];
    FILES.with_borrow_mut(|fs| {
        text("status", "");
        for f in files {
            if fs.iter().any(|a| {
                a.name() == f.name()
                    && a.size() == f.size()
                    && a.last_modified() == f.last_modified()
            }) {
                continue;
            }
            let max_count = number(&limits["MAX_FILES_PER_ARCHIVE"]);
            let max_size = number(&limits["MAX_FILE_SIZE"]);
            if fs.len() as u64 >= max_count {
                text("status", &i18n::count("tooManyFiles", "count", max_count));
                break;
            }
            if fs.iter().map(|x| x.size() as u64).sum::<u64>() + f.size() as u64 > max_size {
                text(
                    "status",
                    &i18n::format("fileTooBig", &[("size", &bytes(max_size))]),
                );
                break;
            }
            fs.push(f);
        }
    });
    render_files();
}
fn sender(c: &Value) {
    show("intro", true);
    el("main").set_class_name("sender");
    text(
        "login-cta",
        &i18n::format(
            "signInSizeBump",
            &[("size", &bytes(number(&c["LIMITS"]["MAX_FILE_SIZE"])))],
        ),
    );
    click(&el("login-cta"), || {
        el("login").unchecked_into::<web_sys::HtmlElement>().click()
    });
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
    text("intro-title", &tr("introTitle", "Share files privately"));
    text(
        "intro-description",
        c["WEB_UI"]["DESCRIPTION"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(&tr("introDescription", "")),
    );
    text("pick", &tr("addFilesButton", "Choose files"));
    text("drag", &tr("dragAndDropFiles", "Drop files here"));
    text(
        "hint",
        &i18n::format(
            "orClickWithSize",
            &[("size", &bytes(number(&c["LIMITS"]["MAX_FILE_SIZE"])))],
        ),
    );
    let phrase = i18n::format(
        "archiveExpiryInfo",
        &[("downloadCount", "{N}"), ("timespan", "{T}")],
    );
    let (before, rest) = phrase
        .split_once("{N}")
        .unwrap_or(("Expires after ", " or {T}"));
    let (between, after) = rest.split_once("{T}").unwrap_or((" or ", ""));
    text("expiry", before);
    text("count", between);
    text("suffix", after);
    text("passlabel", &tr("addPassword", "Optional password"));
    input("password").set_placeholder(&tr("unlockInputPlaceholder", "Password"));
    EventListener::new(&el("protect"), "change", |_| {
        let checked = input("protect").checked();
        show("passfield", checked);
        if checked {
            let _ = input("password").focus();
        } else {
            input("password").set_value("");
            text("passwarn", "");
        }
    })
    .forget();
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
        if e.target()
            .is_some_and(|t| t.is_instance_of::<HtmlInputElement>())
        {
            return;
        }
        let Some(data) = e
            .unchecked_ref::<web_sys::ClipboardEvent>()
            .clipboard_data()
        else {
            return;
        };
        if data.files().is_some_and(|l| l.length() > 0) {
            add(data.files());
            return;
        }
        if let Ok(value) = data.get_data("text/plain")
            && !value.is_empty()
        {
            let options = web_sys::FilePropertyBag::new();
            options.set_type("text/plain");
            if let Ok(file) = File::new_with_str_sequence_and_options(
                &Array::of1(&value.into()),
                "pasted.txt",
                &options,
            ) {
                add_files(vec![file])
            }
        }
    })
    .forget();
    click(&el("go"), || transfer_task(transfer::upload()));
    add(input("files").files());
    input("files").set_value("");
    if let Err(e) = history::show_items() {
        text("sync-status", &e.as_string().unwrap_or_default())
    }
}
#[wasm_bindgen(start)]
pub fn start() {
    run(async {
        let c: Value = get("/config").await?.json().await.map_err(err)?;
        let ui = &c["WEB_UI"];
        let title = ui["TITLE"].as_str().unwrap_or("Send");
        doc().set_title(title);
        let locale = ui["LOCALE"]
            .as_str()
            .filter(|v| !v.is_empty())
            .map(String::from)
            .or_else(|| win().navigator().language())
            .unwrap_or_default();
        i18n::init(&locale).await?;
        CONFIG.set(c.clone());
        text("status", "");
        text("cancel", &tr("deletePopupCancel", "Cancel"));
        click(&el("cancel"), || {
            ABORT.with_borrow(|h| {
                if let Some(h) = h {
                    h.abort()
                }
            })
        });
        el("favicon").set_attribute(
            "data-href",
            &el("favicon").get_attribute("href").unwrap_or_default(),
        )?;
        ui::setup(ui)?;
        let path = win().location().pathname()?;
        if path == "/index.html" {
            return win().location().replace("/");
        }
        if !win().is_secure_context() || path.starts_with("/unsupported/") {
            return ui::unsupported(path.ends_with("/outdated"));
        }
        let allowed = ui::accounts(&c)?;
        if let Some(id) = path.strip_prefix("/download/") {
            if let Err(e) = transfer::recipient(id.trim_end_matches('/').to_owned()).await {
                if e.as_string() == Some(tr("expiredTitle", "Link expired"))
                    || e.as_string() == Some(tr("passwordTryAgain", "Incorrect password"))
                {
                    ui::finish(
                        &tr("expiredTitle", "Link expired"),
                        &tr("trySendDescription", ""),
                        "notFound",
                    )
                } else {
                    return Err(e);
                }
            }
        } else if path == "/" {
            if allowed {
                sender(&c)
            }
        } else if path == "/error" {
            ui::finish(&tr("errorPageHeader", "Error"), "", "error")
        } else {
            ui::finish(&tr("expiredTitle", "Link expired"), "", "notFound")
        }
        Ok(())
    })
}
