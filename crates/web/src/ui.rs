use super::*;
use web_sys::HtmlDialogElement;
fn dialog(id: &str) -> HtmlDialogElement {
    el(id).unchecked_into()
}
pub fn qr(url: &str) {
    if let Ok(code) = qrcode::QrCode::new(url.as_bytes()) {
        let svg = code
            .render::<qrcode::render::svg::Color>()
            .max_dimensions(320, 320)
            .build();
        el("contents").set_inner_html(&svg);
        let _ = dialog("modal").show_modal();
    }
}
pub async fn copy(url: String, button: Element) -> Result<()> {
    let value: JsValue = win().navigator().into();
    let clipboard = js_sys::Reflect::get(&value, &"clipboard".into())?;
    if clipboard.is_undefined()
        || JsFuture::from(win().navigator().clipboard().write_text(&url))
            .await
            .is_err()
    {
        let _ =
            win().prompt_with_message_and_default(&tr("copyLinkDescription", "Copy link"), &url)?;
        return Ok(());
    }
    let previous = button.text_content();
    button.set_text_content(Some(&tr("copiedUrl", "Copied")));
    gloo_timers::future::TimeoutFuture::new(1500).await;
    button.set_text_content(previous.as_deref());
    Ok(())
}
pub fn can_share() -> bool {
    js_sys::Reflect::get(&win().navigator(), &"share".into()).is_ok_and(|v| v.is_function())
}
pub async fn share(url: String, name: String) -> Result<()> {
    let nav = win().navigator();
    let f = js_sys::Reflect::get(&nav, &"share".into())?.dyn_into::<js_sys::Function>()?;
    let payload = js_sys::Object::new();
    for (k, v) in [
        ("url", url),
        ("title", doc().title()),
        ("text", i18n::format("shareMessage", &[("name", &name)])),
    ] {
        js_sys::Reflect::set(&payload, &k.into(), &v.into())?;
    }
    let _ = JsFuture::from(f.call1(&nav, &payload)?.dyn_into::<js_sys::Promise>()?).await;
    Ok(())
}
fn link(parent: &Element, url: &str, title: &str) -> Result<()> {
    if url.is_empty() {
        return Ok(());
    }
    let parsed = web_sys::Url::new_with_base(url, &win().location().origin()?)?;
    if !matches!(parsed.protocol().as_str(), "https:" | "http:" | "mailto:") {
        return Ok(());
    }
    let a = node(parent, "a", title);
    a.set_attribute("href", url)?;
    a.set_attribute("target", "_blank")?;
    a.set_attribute("rel", "noopener noreferrer")
}
pub fn setup(ui: &Value) -> Result<()> {
    click(&el("close"), || dialog("modal").close());
    text("close", &tr("okButton", "OK"));
    for (var, key) in [("--primary", "PRIMARY"), ("--accent", "ACCENT")] {
        if let Some(value) = ui["COLORS"][key].as_str() {
            doc()
                .document_element()
                .unwrap()
                .unchecked_into::<web_sys::HtmlElement>()
                .style()
                .set_property(var, value)?;
        }
    }
    let assets = &ui["CUSTOM_ASSETS"];
    if let Some(css) = assets["custom_css"].as_str().filter(|v| !v.is_empty()) {
        let sheet = node(&doc().query_selector("head")?.unwrap(), "link", "");
        sheet.set_attribute("rel", "stylesheet")?;
        sheet.set_attribute("href", css)?;
    }
    let wordmark = assets["wordmark"]
        .as_str()
        .filter(|v| !v.is_empty())
        .or_else(|| (ui["TITLE"] == "Send").then_some("/assets/wordmark.svg#logo"));
    if let Some(url) = wordmark {
        el("brand").set_attribute("aria-label", &doc().title())?;
        text("brand", "");
        if url.contains('#') {
            let ns = Some("http://www.w3.org/2000/svg");
            let svg = doc().create_element_ns(ns, "svg")?;
            svg.set_attribute("viewBox", "66 0 340 64")?;
            let mark = doc().create_element_ns(ns, "use")?;
            mark.set_attribute("href", url)?;
            svg.append_child(&mark)?;
            el("brand").append_child(&svg)?;
        } else {
            let mark = node(&el("brand"), "img", "");
            mark.set_attribute("src", url)?;
            mark.set_attribute("alt", &doc().title())?
        }
    }
    for (key, label) in [
        ("DONATE", "footerLinkDonate"),
        ("CLI", "footerLinkCli"),
        ("DMCA", "footerLinkDmca"),
        ("SOURCE", "footerLinkSource"),
    ] {
        link(
            &el("links"),
            ui[format!("FOOTER_{key}_URL")].as_str().unwrap_or_default(),
            &tr(label, key),
        )?;
    }
    let footer = ui["CUSTOM_FOOTER_TEXT"].as_str().unwrap_or_default();
    let url = ui["CUSTOM_FOOTER_URL"].as_str().unwrap_or_default();
    let default_footer = tr("footerText", "Send");
    if url.is_empty() {
        text(
            "credits",
            if footer.is_empty() {
                &default_footer
            } else {
                footer
            },
        )
    } else {
        link(
            &el("credits"),
            url,
            if footer.is_empty() { url } else { footer },
        )?
    }
    for (id, key) in [
        ("upload", "UPLOAD_AREA"),
        ("main", "MAIN"),
        ("list", "UPLOADS_LIST"),
        ("download", "DOWNLOAD"),
    ] {
        if (id == "download") == win().location().pathname()?.starts_with("/download/")
            && let Some(s) = ui[format!("{key}_NOTICE_HTML")].as_str()
        {
            // HTML is supplied only by the instance operator, as in Send v3.
            el(&format!("{id}-notice")).set_inner_html(s);
        }
    }
    show("sponsor", ui["SHOW_THUNDERBIRD_SPONSOR"] == true);
    text(
        "sponsor-text",
        &tr("sponsoredByThunderbird", "Sponsored by Thunderbird"),
    );
    let preview = pair("Pokaż lub ukryj hasło", "Show or hide password");
    el("eye").set_attribute("aria-label", &preview)?;
    EventListener::new(&el("eye"), "click", |e| {
        e.prevent_default();
        let pass = input("password");
        let hidden = pass.type_() == "password";
        pass.set_type(if hidden { "text" } else { "password" });
        let _ = el("eye-icon").set_attribute(
            "src",
            if hidden {
                "/assets/eye-off.svg"
            } else {
                "/assets/eye.svg"
            },
        );
    })
    .forget();
    EventListener::new(&el("password"), "input", |_| {
        let full = input("password").value().encode_utf16().count() >= 4096;
        text(
            "passwarn",
            &if full {
                i18n::count("maxPasswordLength", "length", 4096)
            } else {
                String::new()
            },
        );
        text("status", "");
    })
    .forget();
    EventListener::new(&el("password"), "keydown", |e| {
        if e.unchecked_ref::<web_sys::KeyboardEvent>().key() == "Enter" {
            if let Some(b) = doc().get_element_by_id("unlock") {
                b.unchecked_into::<web_sys::HtmlElement>().click()
            } else {
                el("go").unchecked_into::<web_sys::HtmlElement>().click()
            }
        }
    })
    .forget();
    Ok(())
}
pub fn accounts(c: &Value) -> Result<bool> {
    let a = &c["ACCOUNTS"];
    if a["signedIn"] == true {
        show("account", true);
        let p = &a["profile"];
        text("mail", p["email"].as_str().unwrap_or_default());
        text(
            "username",
            p["displayName"]
                .as_str()
                .or_else(|| p["email"].as_str())
                .unwrap_or("Firefox"),
        );
        if p["avatarDefault"] != true
            && let Some(src) = p["avatar"].as_str().filter(|s| s.starts_with("https://"))
        {
            el("avatar").set_attribute("src", src)?
        }
        text("logout", &tr("signOut", "Sign out"));
        click(&el("logout"), || {
            run(async {
                history::stop();
                let result = Request::post("/logout").send().await;
                account::clear()?;
                if let Some(s) = win().local_storage()? {
                    s.set_item("send:logout", &js_sys::Date::now().to_string())?
                }
                check(result.map_err(err)?)?;
                win().location().replace("/")
            })
        });
        return Ok(true);
    }
    if a["enabled"] != true {
        if a["required"] == true {
            text("title", &tr("signInOnlyButton", "Sign in"));
            text(
                "status",
                &pair(
                    "Brak konfiguracji logowania.",
                    "Sign-in has not been configured.",
                ),
            );
        }
        return Ok(a["required"] != true);
    }
    let required = a["required"] == true && win().location().pathname()? == "/";
    show("login", true);
    signin_variant()?;
    for id in ["login", "signin"] {
        text(id, &tr("signInOnlyButton", "Sign in"))
    }
    text("benefits", &tr("accountBenefitTitle", "Firefox Accounts"));
    let limits = &c["LIMITS"];
    for benefit in [
        i18n::format(
            "accountBenefitLargeFiles",
            &[("size", &bytes(number(&limits["MAX_FILE_SIZE"])))],
        ),
        tr("accountBenefitDownloadCount", ""),
        i18n::count(
            "accountBenefitTimeLimit",
            "count",
            number(&limits["MAX_EXPIRE_SECONDS"]) / 86400,
        ),
        tr("accountBenefitSync", ""),
    ] {
        node(&el("benefit-list"), "li", &benefit);
    }
    input("email").set_placeholder(&tr("emailPlaceholder", "Email"));
    text("dismiss", &tr("deletePopupCancel", "Cancel"));
    show("dismiss", !required);
    click(&el("login"), || {
        let _ = dialog("signup").show_modal();
    });
    click(&el("dismiss"), || dialog("signup").close());
    click(&el("signin"), || {
        if input("email").report_validity()
            && let Err(e) = account::login()
        {
            dialog("signup").close();
            text("status", &e.as_string().unwrap_or_default())
        }
    });
    EventListener::new(&el("email"), "keydown", |e| {
        if e.unchecked_ref::<web_sys::KeyboardEvent>().key() == "Enter" {
            el("signin")
                .unchecked_into::<web_sys::HtmlElement>()
                .click()
        }
    })
    .forget();
    if required {
        dialog("signup").show_modal()?;
        text("title", &tr("signInOnlyButton", "Sign in"))
    }
    Ok(!required)
}
pub fn finish(title: &str, description: &str, asset: &str) {
    text("title", title);
    text("description", "");
    let signed_in = config()["ACCOUNTS"]["signedIn"] == true && asset != "error";
    text("result-text", if signed_in { "" } else { description });
    show("finish", true);
    text(
        "home",
        &tr(
            if signed_in {
                "okButton"
            } else {
                "sendYourFilesLink"
            },
            "Send",
        ),
    );
    let _ = el("result-image").set_attribute("src", &format!("/assets/{asset}.svg"));
}
pub fn unsupported(outdated: bool) -> Result<()> {
    finish(
        &tr("notSupportedHeader", "Unsupported browser"),
        &tr(
            if outdated {
                "notSupportedOutdatedDetail"
            } else {
                "notSupportedDescription"
            },
            "",
        ),
        "error",
    );
    link(
        &el("finish"),
        "https://github.com/wiktor-jozwiak/send-rust/blob/master/docs/faq.md",
        &tr("notSupportedLink", "FAQ"),
    )?;
    link(
        &el("finish"),
        if outdated {
            "https://support.mozilla.org/kb/update-firefox-latest-version"
        } else {
            "https://www.mozilla.org/firefox/new/"
        },
        &tr(
            if outdated {
                "updateFirefox"
            } else {
                "downloadFirefox"
            },
            "Firefox",
        ),
    )
}
pub fn tally(kind: &str) {
    if let Ok(Some(s)) = win().local_storage() {
        let n = s
            .get_item(kind)
            .ok()
            .flatten()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or_default();
        let _ = s.set_item(kind, &n.saturating_add(1).to_string());
    }
}
pub fn survey() -> Result<()> {
    let c = config();
    let Some(url) = c["WEB_UI"]["SURVEY_URL"].as_str().filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let Some(s) = win().local_storage()? else {
        return Ok(());
    };
    let n = |k: &str| {
        s.get_item(k)
            .ok()
            .flatten()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or_default()
    };
    if !LOCALE.with_borrow(|l| l.starts_with("en"))
        || s.get_item("surveyed")?.is_some()
        || (n("totalUploads") < 2 && n("totalDownloads") == 0)
    {
        return Ok(());
    }
    let target = web_sys::Url::new(url)?;
    let params = target.search_params();
    params.set("ver", env!("CARGO_PKG_VERSION"));
    params.set("anon", &c["ACCOUNTS"]["signedIn"].to_string());
    params.set(
        "active_count",
        &el("items").child_element_count().to_string(),
    );
    let ua = win().navigator().user_agent()?;
    params.set(
        "browser",
        ["Firefox", "Chrome", "Safari"]
            .into_iter()
            .find(|k| ua.contains(k))
            .unwrap_or("Other"),
    );
    EventListener::new(&el("again"), "click", move |e| {
        e.prevent_default();
        let _ = s.set_item("surveyed", "true");
        text("contents", "Tell us what you think. ");
        let _ = link(&el("contents"), &target.href(), "Give feedback");
        let d = dialog("modal");
        EventListener::once(&d, "close", |_| {
            let _ = win().location().assign("/");
        })
        .forget();
        let _ = d.show_modal();
    })
    .forget();
    Ok(())
}

/// Preserve Send's local sign-in button experiment without any analytics calls.
fn signin_variant() -> Result<()> {
    let Some(store) = win().local_storage().ok().flatten() else {
        return Ok(());
    };
    let variants = ["white-primary", "primary", "white-violet", "violet"];
    let mut enrolled = store
        .get_item("ab_experiments")?
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    let name = "signin_button_color";
    if !enrolled[name]
        .as_str()
        .is_some_and(|s| variants.contains(&s))
    {
        enrolled[name] = variants[(js_sys::Math::random() * 4.) as usize].into();
        let _ = store.set_item("ab_experiments", &enrolled.to_string());
    }
    let query = web_sys::UrlSearchParams::new_with_str(&win().location().search()?)?;
    let mut variant = enrolled[name].as_str().unwrap_or(variants[0]);
    if query.get("x").as_deref() == Some(name)
        && let Some(n) = query.get("v").and_then(|v| v.parse::<usize>().ok())
        && let Some(choice) = variants.get(n)
    {
        variant = choice
    }
    el("login").set_class_name(variant);
    Ok(())
}
