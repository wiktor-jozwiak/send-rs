use super::*;
use serde::{Deserialize, Serialize};
#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub token: String,
    pub name: String,
    pub url: String,
    pub expires: u64,
}
fn storage() -> Option<web_sys::Storage> {
    win().local_storage().ok().flatten()
}
fn entries() -> Vec<Entry> {
    let mut list: Vec<Entry> = storage()
        .and_then(|s| s.get_item("send:history").ok().flatten())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    list.retain(|e| e.expires > js_sys::Date::now() as u64);
    list
}
fn save(list: &[Entry]) {
    if let Some(s) = storage() {
        let _ = s.set_item("send:history", &serde_json::to_string(list).unwrap());
    }
}
impl Entry {
    pub fn store(self) {
        let mut list = entries();
        list.insert(0, self);
        list.truncate(number(&config()["LIMITS"]["MAX_ARCHIVES_PER_USER"]) as usize);
        save(&list)
    }
    pub async fn post(&self, action: &str, mut data: Value) -> Result<Response> {
        data["owner_token"] = self.token.clone().into();
        check(
            Request::post(&format!("/api/{action}/{}", self.id))
                .json(&data)
                .map_err(err)?
                .send()
                .await
                .map_err(err)?,
        )
    }
    fn remove(&self, row: &Element) {
        let mut list = entries();
        list.retain(|e| e.id != self.id);
        save(&list);
        row.remove();
        show("history", el("items").child_element_count() > 0)
    }
    async fn render(self) -> Result<()> {
        let r = match self.post("info", json!({})).await {
            Ok(r) => r,
            Err(_) => return Ok(()),
        };
        let info: Value = r.json().await.map_err(err)?;
        show("history", true);
        let row = node(&el("items"), "div", "");
        row.set_class_name("item");
        let link = node(&row, "a", &self.name);
        if self.url.starts_with("https://") || self.url.starts_with("http://") {
            link.set_attribute("href", &self.url)?
        }
        let downloaded = number(&info["dtotal"]);
        node(&row, "small", &format!("{downloaded} /"));
        let choices = node(&row, "select", "");
        choices.set_attribute("aria-label", &pair("Limit pobrań", "Download limit"))?;
        let options = config()["DEFAULTS"]["DOWNLOAD_COUNTS"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| number(v) > downloaded)
            .cloned()
            .collect();
        select(
            &choices,
            &Value::Array(options),
            number(&info["dlimit"]),
            false,
        );
        let entry = self.clone();
        EventListener::new(&choices, "change", move |e| {
            let entry = entry.clone();
            let n = e
                .target()
                .unwrap()
                .unchecked_into::<HtmlSelectElement>()
                .value();
            run(async move {
                entry
                    .post("params", json!({"dlimit":n.parse::<u64>().map_err(err)?}))
                    .await?;
                Ok(())
            })
        })
        .forget();
        let delete = node(&row, "button", &tr("deleteButtonHover", "Delete"));
        click(&delete, move || {
            let entry = self.clone();
            let row = row.clone();
            run(async move {
                if config()["WEB_UI"]["SHOW_DELETE_CONFIRM"] == true
                    && !win().confirm_with_message(&format!(
                        "{} {}?",
                        tr("deleteButtonHover", "Delete"),
                        entry.name
                    ))?
                {
                    return Ok(());
                }
                entry.post("delete", json!({})).await?;
                entry.remove(&row);
                Ok(())
            })
        });
        Ok(())
    }
}
pub fn show_items() {
    text("recent", &pair("Wysłane pliki", "Sent files"));
    let list = entries();
    save(&list);
    for entry in list {
        run(entry.render())
    }
}
