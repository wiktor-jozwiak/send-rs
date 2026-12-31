use super::*;
pub fn settings() -> Value {
    let mut ui = json!({
        "TITLE":env("CUSTOM_TITLE","Send"),"DESCRIPTION":env("CUSTOM_DESCRIPTION",""),
        "LOCALE":env("CUSTOM_LOCALE",""),"FOOTER_CLI_URL":env("SEND_FOOTER_CLI_URL","https://github.com/timvisee/ffsend"),
        "FOOTER_SOURCE_URL":env("SEND_FOOTER_SOURCE_URL","https://github.com/wiktor-jozwiak/send-rust"),
        "COLORS":{"PRIMARY":env("UI_COLOR_PRIMARY","var(--action)"),"ACCENT":env("UI_COLOR_ACCENT","var(--hover)")},
        "CUSTOM_ASSETS":{"custom_css":env("UI_CUSTOM_CSS","")}
    });
    for name in [
        "FOOTER_DONATE_URL",
        "FOOTER_DMCA_URL",
        "MAIN_NOTICE_HTML",
        "UPLOAD_AREA_NOTICE_HTML",
        "UPLOADS_LIST_NOTICE_HTML",
        "DOWNLOAD_NOTICE_HTML",
    ] {
        ui[name] = env(&format!("SEND_{name}"), "").into();
    }
    for k in ["CUSTOM_FOOTER_TEXT", "CUSTOM_FOOTER_URL", "SURVEY_URL"] {
        ui[k] = env(k, "").into()
    }
    for k in ["SHOW_DELETE_CONFIRM", "SHOW_THUNDERBIRD_SPONSOR"] {
        ui[k] = matches!(env(k, "false").as_str(), "true" | "1").into()
    }
    for k in [
        "android_chrome_192px",
        "android_chrome_512px",
        "apple_touch_icon",
        "favicon_16px",
        "favicon_32px",
        "icon",
        "wordmark",
        "safari_pinned_tab",
        "facebook",
        "twitter",
    ] {
        ui["CUSTOM_ASSETS"][k] = env(&format!("UI_CUSTOM_ASSETS_{}", k.to_uppercase()), "").into()
    }
    ui
}
fn asset<'a>(ui: &'a Value, k: &str, fallback: &'a str) -> &'a str {
    ui["CUSTOM_ASSETS"][k]
        .as_str()
        .filter(|v| !v.is_empty())
        .unwrap_or(fallback)
}
fn escaped(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
pub async fn index(State(a): State<App>) -> axum::response::Html<String> {
    let ui = &a.config["WEB_UI"];
    let mut page = include_str!("../../../static/index.html").to_string();
    for (name, value) in [
        ("TITLE", ui["TITLE"].as_str().unwrap_or("Send")),
        (
            "DESCRIPTION",
            ui["DESCRIPTION"].as_str().unwrap_or_default(),
        ),
        (
            "FAVICON",
            asset(ui, "favicon_32px", "/assets/favicon-32x32.png"),
        ),
        (
            "SMALL",
            asset(ui, "favicon_16px", "/assets/favicon-16x16.png"),
        ),
        (
            "APPLE",
            asset(ui, "apple_touch_icon", "/assets/apple-touch-icon.png"),
        ),
        (
            "PIN",
            asset(ui, "safari_pinned_tab", "/assets/safari-pinned-tab.svg"),
        ),
        ("ICON", asset(ui, "icon", "/assets/icon.svg")),
    ] {
        page = page.replace(&format!("@{name}@"), &escaped(value))
    }
    for (key, fallback) in [
        ("facebook", "/assets/send-fb.jpg"),
        ("twitter", "/assets/send-twitter.jpg"),
    ] {
        let url = reqwest::Url::parse(&a.base)
            .unwrap()
            .join(asset(ui, key, fallback))
            .map(|u| u.to_string())
            .unwrap_or_default();
        page = page.replace(&format!("@{key}@"), &escaped(&url));
    }
    axum::response::Html(page)
}
pub async fn manifest(State(a): State<App>, h: HeaderMap) -> impl IntoResponse {
    let ui = &a.config["WEB_UI"];
    let lang = ui["LOCALE"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            h.get(header::ACCEPT_LANGUAGE)?
                .to_str()
                .ok()?
                .split([',', ';'])
                .next()
        })
        .unwrap_or("en-US");
    (
        [(header::CONTENT_TYPE, "application/manifest+json")],
        Json(json!({
            "name":ui["TITLE"],"short_name":ui["TITLE"],"lang":lang,"start_url":"/","display":"standalone",
            "orientation":"portrait","theme_color":"#101012","background_color":"white",
            "icons":[
                {"src":asset(ui,"android_chrome_192px","/assets/android-chrome-192x192.png"),"type":"image/png","sizes":"192x192"},
                {"src":asset(ui,"android_chrome_512px","/assets/android-chrome-512x512.png"),"type":"image/png","sizes":"512x512"}
            ]
        })),
    )
}
