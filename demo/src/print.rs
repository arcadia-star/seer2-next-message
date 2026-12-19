use message::entity::{client_parser, server_parser};
use message::message::{error_map, Command, Message, Parser};
use once_cell::sync::Lazy;
use std::collections::HashMap;

static CLIENT_PARSER: Lazy<HashMap<u16, Parser>> =
    Lazy::new(|| client_parser().into_iter().collect());
static SERVER_PARSER: Lazy<HashMap<u16, Parser>> =
    Lazy::new(|| server_parser().into_iter().collect());
static ERROR_MAP: Lazy<HashMap<u32, &'static str>> = Lazy::new(|| error_map());

pub trait PrintMessage {
    fn error_msg(&self) -> String;
    fn data_msg(&self, client: bool) -> String;
}

impl PrintMessage for Message {
    fn error_msg(&self) -> String {
        if self.code == 0 {
            "success".to_string()
        } else {
            match ERROR_MAP.get(&self.code) {
                None => {
                    format!("unknown-[{}]", self.code)
                }
                Some(msg) => msg.to_string(),
            }
        }
    }
    fn data_msg(&self, client: bool) -> String {
        static PREVIEW_ENABLED: Lazy<bool> =
            Lazy::new(|| std::env::var("SEER2_LOG_BODY_PREVIEW").as_deref() == Ok("1"));
        format_message(self, client, *PREVIEW_ENABLED)
    }
}

fn format_message(msg: &Message, client: bool, preview: bool) -> String {
    use std::fmt::Write;

    let direction = if client { "C2S" } else { "S2C" };
    let command = Command::from_cid(msg.cid);
    let mut line = format!(
        "{direction} cid:{} ({}) len:{} body_len:{} code:{}",
        msg.cid,
        command.desc(),
        msg.len,
        msg.body.len(),
        msg.code,
    );
    if !client && msg.code != 0 {
        let _ = write!(line, " ({})", msg.error_msg());
        return line;
    }
    if !preview || msg.body.is_empty() {
        return line;
    }
    // Raw previews bypass field-level redaction. Skip sensitive messages and
    // any body whose schema we cannot positively identify.
    if matches!(
        command,
        Command::Unknown(_)
            | Command::LoginGetVerifyCode
            | Command::LoginGetSession
            | Command::LoginGetServerList
            | Command::LoginCreateRole
            | Command::LoginCheckDbRole
            | Command::UserLoginOnline
            | Command::UserSession
            | Command::ItemMoneyBuy
            | Command::ItemBuyMoney
            | Command::UserChat
            | Command::UserMailList
            | Command::UserMailDetails
            | Command::__DELETE_MAIL_ON_SERVER
            | Command::UserMailAward
            | Command::NotifyUserMail
    ) {
        return line;
    }
    let parsers = if client {
        &*CLIENT_PARSER
    } else {
        &*SERVER_PARSER
    };
    if let Some(parser) = parsers.get(&msg.cid) {
        if parser(&mut msg.body.clone()).is_ok() {
            let len = msg.body.len().min(64);
            let _ = write!(line, " hex:{}", hex::encode(&msg.body[..len]));
            if len < msg.body.len() {
                line.push_str("…");
            }
        } else {
            line.push_str(" body_parse_error");
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Bytes;
    use message::entity::UserActivityCountRsp;
    use message::message::Body;

    #[test]
    fn body_preview_is_opt_in_and_bounded() {
        let body = UserActivityCountRsp { data: vec![1; 80] }
            .to_bytes()
            .unwrap();
        let msg = Message {
            cid: Command::UserActivityCount.cid(),
            body,
            ..Message::default()
        };
        assert!(!format_message(&msg, false, false).contains("hex:"));
        let line = format_message(&msg, false, true);
        let hex = line.split_once("hex:").unwrap().1;
        assert_eq!(hex.strip_suffix('…').unwrap().len(), 128);
    }

    #[test]
    fn credentials_and_unrecognized_bodies_never_preview() {
        for cid in [
            Command::LoginGetSession.cid(),
            Command::UserSession.cid(),
            u16::MAX,
        ] {
            let msg = Message {
                cid,
                body: Bytes::from_static(b"placeholder"),
                ..Message::default()
            };
            let line = format_message(&msg, true, true);
            assert!(!line.contains("hex:"));
            assert!(!line.contains("placeholder"));
        }
    }
}
