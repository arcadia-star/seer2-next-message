use crate::message::{decrypt, encrypt, Command, Message};
use bytes::{Buf, BufMut, Bytes, BytesMut};
use std::io::{Error as IoError, ErrorKind};
use tokio_util::codec::{Decoder, Encoder};

pub struct MessageCodec;

impl MessageCodec {
    /// Maximum accepted wire frame size, including the header and any transport overhead.
    pub const MAX_FRAME_LEN: usize = 8 * 1024 * 1024;
}

impl Decoder for MessageCodec {
    type Item = Message;
    type Error = IoError;
    fn decode(&mut self, src: &mut BytesMut) -> Result<Option<Self::Item>, Self::Error> {
        if src.len() < 4 {
            // Not enough data
            return Ok(None);
        }
        let len = (&src[..4]).get_u32_le() as usize;
        let header_len = Message::HEADER_LEN as usize;
        if !(header_len..=Self::MAX_FRAME_LEN).contains(&len) {
            return Err(IoError::new(
                ErrorKind::InvalidData,
                format!("invalid wire frame length {len}"),
            ));
        }
        if src.len() < 6 {
            return Ok(None);
        }
        let cid = (&src[4..6]).get_u16_le();
        let encrypted = Command::has_encrypt(cid);
        if len < header_len + usize::from(encrypted) {
            return Err(IoError::new(
                ErrorKind::InvalidData,
                "incomplete frame header",
            ));
        }
        if src.len() < len {
            return Ok(None);
        }

        let mut bytes = src.split_to(len).freeze();
        if encrypted {
            bytes = Bytes::from(decrypt(&bytes));
        }
        let msg = Message {
            len: bytes.get_u32_le(),
            cid: bytes.get_u16_le(),
            uid: bytes.get_u32_le(),
            seq: bytes.get_u32_le(),
            code: bytes.get_u32_le(),
            body: bytes,
        };
        Ok(Some(msg))
    }
}
impl Encoder<Message> for MessageCodec {
    type Error = IoError;
    fn encode(&mut self, item: Message, dst: &mut BytesMut) -> Result<(), Self::Error> {
        let encrypted = Command::has_encrypt(item.cid);
        let overhead = Message::HEADER_LEN as usize + usize::from(encrypted);
        if item.body.len() > Self::MAX_FRAME_LEN - overhead {
            return Err(IoError::new(
                ErrorKind::InvalidInput,
                "frame exceeds size limit",
            ));
        }
        let len = Message::HEADER_LEN as usize + item.body.len();
        if item.len as usize != len {
            return Err(IoError::new(
                ErrorKind::InvalidInput,
                format!(
                    "message length {} disagrees with header and body length {len}",
                    item.len
                ),
            ));
        }
        if encrypted {
            let mut frame = BytesMut::with_capacity(len);
            write_frame(&item, &mut frame);
            dst.extend_from_slice(&encrypt(&frame));
        } else {
            dst.reserve(len);
            write_frame(&item, dst);
        }
        Ok(())
    }
}

fn write_frame(item: &Message, dst: &mut BytesMut) {
    dst.put_u32_le(item.len);
    dst.put_u16_le(item.cid);
    dst.put_u32_le(item.uid);
    dst.put_u32_le(item.seq);
    dst.put_u32_le(item.code);
    dst.extend_from_slice(&item.body);
}

const FLASH_POLICY_REQUEST: &str = "<policy-file-request/>\0";
const FLASH_POLICY_RESPONSE: &str = "<?xml version=\"1.0\"?><!DOCTYPE cross-domain-policy><cross-domain-policy><allow-access-from domain=\"*\" to-ports=\"*\" /></cross-domain-policy>\0";
/// Probe one connection for the Flash policy request. Switch codecs or close
/// the socket after the first result. Game data is left in the read buffer.
pub struct FlashPolicyCodec;
impl Decoder for FlashPolicyCodec {
    type Item = bool;
    type Error = IoError;

    fn decode(&mut self, src: &mut BytesMut) -> Result<Option<Self::Item>, Self::Error> {
        let flash_bytes = FLASH_POLICY_REQUEST.as_bytes();
        let prefix_len = src.len().min(flash_bytes.len());
        if src[..prefix_len] != flash_bytes[..prefix_len] {
            return Ok(Some(false));
        }
        if prefix_len < flash_bytes.len() {
            return Ok(None);
        }
        src.advance(flash_bytes.len());
        Ok(Some(true))
    }
}
impl Encoder<bool> for FlashPolicyCodec {
    type Error = IoError;
    fn encode(&mut self, item: bool, dst: &mut BytesMut) -> Result<(), Self::Error> {
        if item {
            dst.extend_from_slice(FLASH_POLICY_RESPONSE.as_bytes());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_and_coalesced_frames_keep_their_boundaries() -> Result<(), IoError> {
        let mut codec = MessageCodec;
        let mut wire = BytesMut::new();
        for command in [Command::LoginGetServerRanged, Command::UserChat] {
            codec.encode(
                Message {
                    len: Message::HEADER_LEN + 3,
                    cid: command.cid(),
                    body: Bytes::from_static(b"abc"),
                    ..Message::default()
                },
                &mut wire,
            )?;
        }

        let mut receive = wire.split_to(Message::HEADER_LEN as usize);
        assert!(codec.decode(&mut receive)?.is_none());
        assert_eq!(receive.len(), Message::HEADER_LEN as usize);
        receive.unsplit(wire);
        for command in [Command::LoginGetServerRanged, Command::UserChat] {
            let msg = codec.decode(&mut receive)?.expect("complete frame");
            assert_eq!(msg.cid, command.cid());
            assert_eq!(msg.len, Message::HEADER_LEN + 3);
            assert_eq!(msg.body.as_ref(), b"abc");
        }
        assert!(receive.is_empty());
        Ok(())
    }

    #[test]
    fn enforces_frame_length_limits() {
        let mut codec = MessageCodec;
        for len in [
            Message::HEADER_LEN - 1,
            MessageCodec::MAX_FRAME_LEN as u32 + 1,
        ] {
            let mut wire = BytesMut::from(len.to_le_bytes().as_slice());
            assert_eq!(
                codec.decode(&mut wire).unwrap_err().kind(),
                ErrorKind::InvalidData
            );
        }
        let mut wire = BytesMut::new();
        let wrong_len = Message {
            len: Message::HEADER_LEN,
            cid: Command::LoginGetServerRanged.cid(),
            body: Bytes::from_static(b"abc"),
            ..Message::default()
        };
        assert_eq!(
            codec.encode(wrong_len, &mut wire).unwrap_err().kind(),
            ErrorKind::InvalidInput
        );
        assert!(wire.is_empty());
    }

    #[test]
    fn policy_probe_consumes_only_a_complete_match() -> Result<(), IoError> {
        let mut codec = FlashPolicyCodec;
        let request = FLASH_POLICY_REQUEST.as_bytes();
        let mut wire = BytesMut::from(&request[..8]);
        assert_eq!(codec.decode(&mut wire)?, None);
        assert_eq!(&wire[..], &request[..8]);
        wire.extend_from_slice(&request[8..]);
        wire.extend_from_slice(b"game data");
        assert_eq!(codec.decode(&mut wire)?, Some(true));
        assert_eq!(&wire[..], b"game data");
        assert_eq!(codec.decode(&mut wire)?, Some(false));
        assert_eq!(&wire[..], b"game data");
        Ok(())
    }
}
