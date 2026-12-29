use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum BridgeError {
    #[error("io error: {0}")]
    Io(#[from] io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("message too large ({0} bytes)")]
    MessageTooLarge(u32),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum NativeMessageRequest {
    CreateDownload {
        url: String,
        filename: Option<String>,
        referrer: Option<String>,
    },
    Ping,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeMessageResponse {
    pub ok: bool,
    pub message: String,
    pub download_id: Option<String>,
}

/// Reads a single Chrome/Edge/Firefox Native Messaging frame (4-byte LE length + JSON payload).
pub fn read_native_message<R: Read>(
    reader: &mut R,
) -> Result<Option<NativeMessageRequest>, BridgeError> {
    let mut len_buf = [0u8; 4];
    let mut read_total = 0usize;
    while read_total < 4 {
        match reader.read(&mut len_buf[read_total..]) {
            Ok(0) => {
                if read_total == 0 {
                    return Ok(None);
                }
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    format!("truncated length header: got {read_total} bytes, expected 4"),
                )
                .into());
            }
            Ok(n) => read_total += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        }
    }
    let len = u32::from_le_bytes(len_buf);
    if len > 1024 * 1024 {
        return Err(BridgeError::MessageTooLarge(len));
    }
    let mut payload = vec![0u8; len as usize];
    reader.read_exact(&mut payload)?;
    let req: NativeMessageRequest = serde_json::from_slice(&payload)?;
    Ok(Some(req))
}

/// Writes a single Native Messaging frame (4-byte LE length + JSON payload).
pub fn write_native_message<W: Write>(
    writer: &mut W,
    resp: &NativeMessageResponse,
) -> Result<(), BridgeError> {
    let bytes = serde_json::to_vec(resp)?;
    if bytes.len() > 1024 * 1024 {
        return Err(BridgeError::MessageTooLarge(bytes.len() as u32));
    }
    let len = (bytes.len() as u32).to_le_bytes();
    writer.write_all(&len)?;
    writer.write_all(&bytes)?;
    writer.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn round_trips_native_messaging_frame() {
        let req = NativeMessageRequest::CreateDownload {
            url: "https://example.com/archive.zip".into(),
            filename: Some("archive.zip".into()),
            referrer: None,
        };
        let payload = serde_json::to_vec(&req).unwrap();
        let mut framed = Vec::new();
        framed.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        framed.extend_from_slice(&payload);

        let mut cursor = Cursor::new(framed);
        let decoded = read_native_message(&mut cursor).unwrap().unwrap();
        match decoded {
            NativeMessageRequest::CreateDownload { url, filename, .. } => {
                assert_eq!(url, "https://example.com/archive.zip");
                assert_eq!(filename.as_deref(), Some("archive.zip"));
            }
            _ => panic!("unexpected variant"),
        }
    }
}
