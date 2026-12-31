use super::*;
use js_sys::Date;
thread_local! {static CREATED:RefCell<Option<Date>>=const{RefCell::new(None)};}
pub fn start() {
    CREATED.set(Some(Date::new_0()));
}
pub fn name(first: &str, defaults: &Value) -> String {
    let d = CREATED.with_borrow(|v| v.clone().unwrap_or_else(Date::new_0));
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
    let mut s = safe(if !s.trim().is_empty() {
        &s
    } else if !prefix.trim().is_empty() {
        prefix
    } else {
        "Send-Archive"
    });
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
use std::{
    collections::{HashSet, VecDeque},
    io::Write,
    rc::Rc,
};
use zip::{
    ZipWriter,
    write::{SimpleFileOptions, StreamWriter},
};

#[derive(Default, Clone)]
struct Buffer(Rc<RefCell<Vec<u8>>>);
impl Write for Buffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
/// Plain uploads pass through. For archives, split the cleartext at manifest
/// boundaries and emit ZIP data descriptors without seeking or buffering files.
pub struct Archive {
    buffer: Buffer,
    zip: Option<ZipWriter<StreamWriter<Buffer>>>,
    files: VecDeque<(String, u64)>,
    remaining: u64,
}
impl Archive {
    pub fn new(meta: &Value) -> Result<Self> {
        let buffer = Buffer::default();
        let mut files = VecDeque::new();
        let zip = if meta["type"] == "send-archive" {
            let mut names = HashSet::new();
            let mut total = 0u64;
            for f in meta["manifest"]["files"].as_array().ok_or_else(bad)? {
                let raw = safe(f["name"].as_str().ok_or_else(bad)?);
                let mut name = raw.clone();
                let mut i = 1;
                while !names.insert(name.clone()) {
                    i += 1;
                    name = format!("{i}-{raw}")
                }
                let size = f["size"].as_u64().ok_or_else(bad)?;
                total = total.checked_add(size).ok_or_else(bad)?;
                files.push_back((name, size));
            }
            if total != number(&meta["size"]) || files.is_empty() {
                return Err(bad());
            }
            Some(ZipWriter::new_stream(buffer.clone()))
        } else {
            None
        };
        Ok(Self {
            buffer,
            zip,
            files,
            remaining: 0,
        })
    }
    pub fn push(&mut self, mut data: &[u8], last: bool) -> Result<Vec<u8>> {
        let Some(zip) = self.zip.as_mut() else {
            return Ok(data.to_vec());
        };
        loop {
            if self.remaining == 0 {
                let Some((name, len)) = self.files.pop_front() else {
                    break;
                };
                let options = SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored)
                    .large_file(len >= u32::MAX as u64);
                zip.start_file(name, options).map_err(err)?;
                self.remaining = len;
                if len == 0 {
                    continue;
                }
            }
            if data.is_empty() {
                break;
            }
            let n = self.remaining.min(data.len() as u64) as usize;
            zip.write_all(&data[..n]).map_err(err)?;
            self.remaining -= n as u64;
            data = &data[n..];
        }
        if !data.is_empty() {
            return Err(bad());
        }
        if last {
            if self.remaining != 0 || !self.files.is_empty() {
                return Err(bad());
            }
            self.zip.take().unwrap().finish().map_err(err)?;
        }
        Ok(std::mem::take(&mut *self.buffer.0.borrow_mut()))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boundaries_and_duplicates() {
        let meta = json!({"type":"send-archive","size":5,"manifest":{"files":[
            {"name":"same","size":2},{"name":"same","size":3},{"name":"empty","size":0}
        ]}});
        let mut archive = Archive::new(&meta).unwrap();
        let mut bytes = archive.push(b"abc", false).unwrap();
        bytes.extend(archive.push(b"de", true).unwrap());
        let mut result = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        assert_eq!(result.len(), 3);
        assert_eq!(result.by_name("2-same").unwrap().size(), 3);
        assert_eq!(result.by_name("empty").unwrap().size(), 0);
    }
}
