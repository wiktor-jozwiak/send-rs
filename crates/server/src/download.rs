//! A dropped body releases its slot. Only the last chunk commits the count.
use super::*;
use std::io;
struct Lease {
    db: ConnectionManager,
    id: String,
    token: String,
    open: bool,
    renewed: tokio::time::Instant,
}
impl Lease {
    async fn update(&mut self, action: &str) -> io::Result<()> {
        let accepted: bool = Script::new(include_str!("finish.lua"))
            .key(&self.id)
            .key(format!("send:pending:{}", self.id))
            .key(QUEUE)
            .arg(&self.token)
            .arg(action)
            .invoke_async(&mut self.db)
            .await
            .map_err(io::Error::other)?;
        if !accepted {
            return Err(io::Error::other("Download expired"));
        }
        self.renewed = tokio::time::Instant::now();
        self.open = action != "finish";
        Ok(())
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        if self.open {
            let mut db = self.db.clone();
            let key = format!("send:pending:{}", self.id);
            let token = self.token.clone();
            tokio::spawn(async move {
                let _ = db.zrem::<_, _, ()>(key, token).await;
            });
        }
    }
}
pub fn body(
    db: ConnectionManager,
    id: String,
    token: String,
    obj: object_store::GetResult,
) -> Body {
    let size = obj.meta.size;
    let lease = Lease {
        db,
        id,
        token,
        open: true,
        renewed: tokio::time::Instant::now(),
    };
    let state = (obj.into_stream(), lease, size);
    Body::from_stream(futures_util::stream::try_unfold(
        state,
        |(mut stream, mut lease, remaining)| async move {
            let Some(next) = stream.next().await else {
                return Ok::<_, io::Error>(None);
            };
            let bytes = next.map_err(io::Error::other)?;
            let remaining = remaining
                .checked_sub(bytes.len() as u64)
                .ok_or_else(|| io::Error::other("Invalid object size"))?;
            if remaining == 0 {
                lease.update("finish").await?
            } else if lease.renewed.elapsed() >= Duration::from_secs(60) {
                lease.update("renew").await?
            }
            Ok(Some((bytes, (stream, lease, remaining))))
        },
    ))
}
