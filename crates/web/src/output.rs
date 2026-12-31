use super::*;
use web_sys::WritableStreamDefaultWriter;
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch,js_name=sendReady)]
    async fn ready() -> Result<JsValue>;
    #[wasm_bindgen(catch,js_name=sendWriter)]
    async fn writer(name: &str) -> Result<JsValue>;
}
pub async fn available() -> bool {
    ready()
        .await
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

pub struct Output {
    name: String,
    stream: Option<WritableStreamDefaultWriter>,
    blocks: Array,
    parts: Array,
}
impl Output {
    pub async fn new(name: &str) -> Self {
        let name = archive::safe(name);
        let stream = writer(&name).await.ok().and_then(|v| v.dyn_into().ok());
        Self {
            name,
            stream,
            blocks: Array::new(),
            parts: Array::new(),
        }
    }
    pub async fn write(&self, data: &[u8]) -> Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        let array = Uint8Array::from(data);
        if let Some(stream) = &self.stream {
            JsFuture::from(stream.write_with_chunk(&array)).await?;
        } else {
            self.parts.push(&array);
            if self.parts.length() >= 64 {
                self.flush()?
            }
        }
        Ok(())
    }
    fn flush(&self) -> Result<()> {
        self.blocks
            .push(Blob::new_with_u8_array_sequence(&self.parts)?.as_ref());
        self.parts.set_length(0);
        Ok(())
    }
    pub async fn finish(mut self) -> Result<()> {
        if let Some(stream) = self.stream.take() {
            JsFuture::from(stream.close()).await?;
            return Ok(());
        }
        self.flush()?;
        let url = web_sys::Url::create_object_url_with_blob(&Blob::new_with_blob_sequence(
            &self.blocks,
        )?)?;
        let a = doc()
            .create_element("a")?
            .unchecked_into::<web_sys::HtmlAnchorElement>();
        a.set_href(&url);
        a.set_download(&self.name);
        a.click();
        gloo_timers::callback::Timeout::new(60000, move || {
            let _ = web_sys::Url::revoke_object_url(&url);
        })
        .forget();
        Ok(())
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        if let Some(stream) = self.stream.take() {
            spawn_local(async move {
                let _ = JsFuture::from(stream.abort()).await;
            });
        }
    }
}
