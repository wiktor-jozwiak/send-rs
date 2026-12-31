use super::*;
use js_sys::Date;
pub fn name(first: &str, defaults: &Value) -> String {
    let d = Date::new_0();
    let yyyy = d.get_full_year().to_string();
    let mm = format!("{:02}", d.get_month() + 1);
    let dd = format!("{:02}", d.get_date());
    let hh = format!("{:02}", d.get_hours());
    let mi = format!("{:02}", d.get_minutes());
    let ss = format!("{:02}", d.get_seconds());
    let date = format!("{yyyy}-{mm}-{dd}");
    let datetime = format!("{date}-{hh}{mi}");
    let prefix = defaults["ARCHIVE_NAME_PREFIX"]
        .as_str()
        .unwrap_or("Send-Archive");
    let mut s = defaults["ARCHIVE_NAME_TEMPLATE"]
        .as_str()
        .unwrap_or("{prefix}")
        .to_string();
    for (k, v) in [
        ("datetime", datetime.as_str()),
        ("date", &date),
        ("yyyy", &yyyy),
        ("yy", &yyyy[2..]),
        ("mm", &mm),
        ("dd", &dd),
        ("hh", &hh),
        ("mi", &mi),
        ("ss", &ss),
        ("prefix", prefix),
        ("filename", first.rsplit_once('.').map_or(first, |x| x.0)),
    ] {
        s = s.replace(&format!("{{{k}}}"), v)
    }
    let mut s = safe(if s.trim().is_empty() { prefix } else { &s });
    if !s.to_lowercase().ends_with(".zip") {
        s.push_str(".zip")
    }
    s
}
pub fn safe(s: &str) -> String {
    let name = s
        .trim()
        .replace(|c: char| c.is_control() || "<>:\"/\\|?*".contains(c), "_");
    if matches!(name.as_str(), "" | "." | "..") {
        "file".into()
    } else {
        name
    }
}
use std::io::Write;
struct Parts(Array);
impl Write for Parts {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let part = Uint8Array::from(buf);
        if buf.len() >= 65536 {
            let block = Blob::new_with_u8_array_sequence(&Array::of1(&part))
                .map_err(|_| std::io::Error::other("Blob"))?;
            self.0.push(&block);
        } else {
            self.0.push(&part);
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
pub async fn pack(blob: Blob, m: &Value) -> Result<Blob> {
    if m["type"] != "send-archive" {
        return Ok(blob);
    }
    let mut zip = zip::ZipWriter::new_stream(Parts(Array::new()));
    let mut start = 0u64;
    let mut names = std::collections::HashSet::new();
    for f in m["manifest"]["files"].as_array().ok_or_else(bad)? {
        let raw = safe(f["name"].as_str().ok_or_else(bad)?);
        let mut name = raw.clone();
        let mut i = 1;
        while !names.insert(name.clone()) {
            i += 1;
            name = format!("{i}-{raw}")
        }
        let end = start
            .checked_add(f["size"].as_u64().ok_or_else(bad)?)
            .filter(|n| *n <= blob.size() as u64)
            .ok_or_else(bad)?;
        zip.start_file(
            name,
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored)
                .large_file(end - start >= u32::MAX as u64),
        )
        .map_err(err)?;
        while start < end {
            let next = (start + 1048576).min(end);
            let part = blob.slice_with_f64_and_f64(start as f64, next as f64)?;
            let array = JsFuture::from(part.array_buffer()).await?;
            zip.write_all(&Uint8Array::new(&array).to_vec())
                .map_err(err)?;
            start = next;
        }
    }
    if start != blob.size() as u64 {
        return Err(bad());
    }
    Blob::new_with_u8_array_sequence(&zip.finish().map_err(err)?.into_inner().0)
}
