use crate::utils::CString;
use crate::utils::Hex;
use crate::utils::UTFString;
macro_rules! cmd_object_mods {
    ($($m:ident),+) => {
        $(
            mod $m;
            pub use $m::*;
        )+
        pub fn client_parser()-> Vec<(u16, crate::message::Parser)>{
            vec![
                $( $m::client_parser(), )+
            ].into_iter().flat_map(|e|e.into_iter()).collect()
        }
        pub fn server_parser()-> Vec<(u16, crate::message::Parser)>{
            vec![
                $( $m::server_parser(), )+
            ].into_iter().flat_map(|e|e.into_iter()).collect()
        }
    };
}

cmd_object_mods![fight, item, login, notify, pet, quest, team, user, vip];

macro_rules! cmd_object {
    ( $(
        struct $name:ident {
            $( $field:ident : $typ:ty ),* $(,)?
        }
    )+ ) => {
        $(
        cmd_object!{@entity struct $name {$( $field : $typ ),*}}
        )+
    };
    ($($cmd:ident{
        $(Client {$( $client_field:ident : $client_typ:ty ),* $(,)? })?
        $(Server {$( $server_field:ident : $server_typ:ty ),* $(,)? })?
    })*)=>{
        paste::paste!{
            $($(
            cmd_object!{@entity struct [<$cmd Req>] { $( $client_field : $client_typ ),* }}
            cmd_object!{@message [<$cmd Req>] $cmd}
            )?)*
            $($(
            cmd_object!{@entity struct [<$cmd Rsp>] { $( $server_field : $server_typ ),* }}
            cmd_object!{@message [<$cmd Rsp>] $cmd}
            )?)*

            pub(super) fn client_parser()-> Vec<(u16, crate::message::Parser)> {
               vec![
                   $($(cmd_object!{@parser $cmd, [<$cmd Req>], [$($client_field)*] },)?)*
               ]
            }
            pub(super) fn server_parser()-> Vec<(u16, crate::message::Parser)> {
               vec![
                   $($(cmd_object!{@parser $cmd, [<$cmd Rsp>], [$($server_field)*] },)?)*
               ]
            }
        }
    };
    (@entity struct $ident:ident { $($field:ident: $typ:ty ),*}) => {
        #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default)]
        pub struct $ident {
            $(pub $field: $typ ),*
        }
    };
    (@parser $cmd:ident, $ident:ident, $ignore:tt) => {
        (
            crate::message::Command::$cmd.cid(),
            |data: &mut bytes::Bytes| {
                use crate::message::Body;
                Ok(Box::new($ident::from_bytes(data)?))
            }
        )
    };
    (@message $ident:ident $cmd:ident) => {
        impl $ident {

        }
        impl crate::message::Body for $ident {
            fn command() -> crate::message::Command {
                crate::message::Command::$cmd
            }
            fn as_any_ref(&self) -> &dyn std::any::Any {
                self
            }
            fn from_bytes(bytes: &mut bytes::Bytes) -> Result<Self, crate::message::SerdeError> {
                crate::message::from_bytes(bytes)
            }
            fn to_bytes(&self) -> Result<bytes::Bytes, crate::message::SerdeError> {
                crate::message::to_bytes(self)
            }
        }
    };
}

use cmd_object;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::Body;
    use bytes::Bytes;

    #[test]
    fn each_direction_has_unique_command_ids() {
        for entries in [client_parser(), server_parser()] {
            let mut seen = std::collections::HashSet::new();
            for (id, _) in entries {
                assert!(seen.insert(id), "duplicate parser for command {id}");
            }
        }
    }

    #[test]
    fn mail_delete_uses_counted_unsigned_ids() {
        let request = UserMailDeleteReq {
            uid: 42,
            mail_ids: vec![7, 0x8000_0001],
        };
        let expected = b"\x2a\0\0\0\x02\0\0\0\x07\0\0\0\x01\0\0\x80";
        assert_eq!(request.to_bytes().unwrap().as_ref(), expected);
        let parsed = UserMailDeleteReq::from_bytes(&mut Bytes::from_static(expected)).unwrap();
        assert_eq!(parsed.mail_ids, request.mail_ids);
    }

    #[test]
    fn mail_details_keep_attachment_fields_and_read_flag_aligned() {
        let mut wire = Vec::new();
        for value in [7u32, 0x8000_0000, 1, 1, 42] {
            wire.extend_from_slice(&value.to_le_bytes());
        }
        for text in ["寄件人", "主题", "内容"] {
            wire.extend_from_slice(&(text.len() as u32).to_le_bytes());
            wire.extend_from_slice(text.as_bytes());
        }
        for value in [1u32, 500, 2, 3, 4, 5, 1] {
            wire.extend_from_slice(&value.to_le_bytes());
        }

        let mut bytes = Bytes::from(wire);
        let mail = UserMailDetailsRsp::from_bytes(&mut bytes).unwrap();
        assert_eq!(mail.raw_send_time, 0x8000_0000);
        assert_eq!(mail.content.as_str(), "内容");
        assert_eq!(mail.attachments.len(), 1);
        assert_eq!(mail.attachments[0].item_id, 500);
        assert_eq!(mail.has_read, 1);
    }

    #[test]
    fn team_roster_and_mascot_response_match_as3() {
        let mut roster = Bytes::from_static(b"\x32\0\0\0\x02\0\0\0\x07\0\0\0\x09\0\0\0");
        let roster = TeamMemberListRsp::from_bytes(&mut roster).unwrap();
        assert_eq!(roster.capacity, 50);
        assert_eq!(roster.member_ids, [7, 9]);
        let mascot =
            MascotStatusRsp::from_bytes(&mut Bytes::from_static(b"\xff\0\0\0\x02\0\0\0")).unwrap();
        assert_eq!((mascot.blood, mascot.status), (255, 2));
    }

    #[test]
    fn day_limits_and_king_lineup_follow_as3_array_layouts() {
        let mut limits = Bytes::from_static(b"\x01\0\0\0\x26\x02\0\0\x03\0\0\0");
        let limits = UserDayLimitRangeRsp::from_bytes(&mut limits).unwrap();
        assert_eq!(limits.entries.len(), 1);
        assert_eq!(
            (limits.entries[0].limit_id, limits.entries[0].count),
            (550, 3)
        );

        let mut lineup = Bytes::from_static(b"\x02\0\0\0\x01\0\0\0\x04\0\0\0\x63\0\0\0");
        let lineup = UserKingBattleLineupRsp::from_bytes(&mut lineup).unwrap();
        assert_eq!(lineup.monster_ids, [1, 4]);
        assert_eq!(lineup.capacity, 99);
    }

    #[test]
    fn chat_length_counts_utf8_bytes_and_fixed_nick_preserves_utf8() {
        let request = UserChatReq {
            uid: 1,
            msg: UTFString::new("你好"),
        };
        let expected = b"\x01\0\0\0\x06\0\0\0\xe4\xbd\xa0\xe5\xa5\xbd";
        assert_eq!(request.to_bytes().unwrap().as_ref(), expected);
        let mut bytes = Bytes::from_static(expected);
        assert_eq!(
            UserChatReq::from_bytes(&mut bytes).unwrap().msg.as_str(),
            "你好"
        );
        let nick = CString::<4>::new("你好");
        assert_eq!(
            crate::message::to_bytes(&nick).unwrap().as_ref(),
            b"\xe4\xbd\xa0\0"
        );
    }

    #[test]
    fn custom_pvp_and_sys_msg_wire_layouts_match_as3() {
        let fight_req = CustomFightMonstersReq {
            monsters: vec![1, 4, 7],
        };
        let mut raw = fight_req.to_bytes().unwrap();
        assert_eq!(
            raw.as_ref(),
            b"\x03\0\0\0\x01\0\0\0\x04\0\0\0\x07\0\0\0"
        );
        let parsed = CustomFightMonstersReq::from_bytes(&mut raw).unwrap();
        assert_eq!(parsed.monsters, vec![1, 4, 7]);

        let sys_msg = NotifySysMsgRsp {
            receive_id: 0,
            npc_type: 0,
            msg_time: 12345,
            msg: UTFString::new("reload ok"),
        };
        let mut raw = sys_msg.to_bytes().unwrap();
        let parsed = NotifySysMsgRsp::from_bytes(&mut raw).unwrap();
        assert_eq!(parsed.receive_id, 0);
        assert_eq!(parsed.msg_time, 12345);
        assert_eq!(parsed.msg.as_str(), "reload ok");

        let match_end = DoorFightMatchEndRsp {
            users: vec![DoorMatchUserInfo {
                uid: 10086,
                trainer_integral: 0,
                pets_detail: vec![DoorMatchPetDetail {
                    monster_id: 1,
                    level: 100,
                    catch_time: 1,
                }],
                user_id: 10086,
                sex: 1,
                nick: CString::new("tester"),
                color: 1,
                trainer_score: 0,
                equips: vec![1001],
                pet_monster_ids: vec![1],
            }],
        };
        let mut raw = match_end.to_bytes().unwrap();
        let parsed = DoorFightMatchEndRsp::from_bytes(&mut raw).unwrap();
        assert_eq!(parsed.users.len(), 1);
        assert_eq!(parsed.users[0].uid, 10086);
        assert_eq!(parsed.users[0].pets_detail[0].monster_id, 1);
        assert_eq!(parsed.users[0].pet_monster_ids, vec![1]);

        let pvp_notice = NoticePvpCopeRsp {
            inviter_uid: 10086,
            typ: 1,
            mode: 106,
        };
        let mut raw = pvp_notice.to_bytes().unwrap();
        let parsed = NoticePvpCopeRsp::from_bytes(&mut raw).unwrap();
        assert_eq!((parsed.inviter_uid, parsed.typ, parsed.mode), (10086, 1, 106));

        let proto_mode = FightProtocolModeNotifyRsp { mode: 1 };
        let mut raw = proto_mode.to_bytes().unwrap();
        assert_eq!(raw.as_ref(), &[1u8]);
        let parsed = FightProtocolModeNotifyRsp::from_bytes(&mut raw).unwrap();
        assert_eq!(parsed.mode, 1);

        let batch = FightFrameBatchNotifyRsp {
            seq: 7,
            encoding: 1,
            payload: vec![0x78, 0x9c, 0xab, 0xae, 0x05, 0x00, 0x01, 0x75, 0x00, 0xf9],
        };
        let mut raw = batch.to_bytes().unwrap();
        assert_eq!(raw.len(), 4 + 1 + 4 + 10);
        assert_eq!(&raw[0..4], &7u32.to_le_bytes());
        assert_eq!(raw[4], 1u8);
        assert_eq!(&raw[5..9], &10u32.to_le_bytes());
        let parsed = FightFrameBatchNotifyRsp::from_bytes(&mut raw).unwrap();
        assert_eq!(parsed.seq, 7);
        assert_eq!(parsed.encoding, 1);
        assert_eq!(parsed.payload.len(), 10);
    }

    #[test]
    fn spt_boss_and_shoot_wire_layouts_match_as3() {
        // 1046 FightBossReq: single battle with 卡尼娅 un-destroyed pillars [0, 2, 4]
        let mut wire = Vec::new();
        wire.extend_from_slice(&127u32.to_le_bytes()); // boss_id
        wire.extend_from_slice(&3u32.to_le_bytes()); // params.len
        for p in [0u32, 2, 4] {
            wire.extend_from_slice(&p.to_le_bytes());
        }
        wire.push(1u8); // singlePetFight = true -> 1
        wire.extend_from_slice(&0u32.to_le_bytes()); // pids.len = 0
        let mut bytes = Bytes::from(wire.clone());
        let parsed = FightBossReq::from_bytes(&mut bytes).unwrap();
        assert_eq!(parsed.boss_id, 127);
        assert_eq!(parsed.data, vec![0, 2, 4]);
        assert_eq!(parsed.single, 1);
        assert!(parsed.pids.is_empty());
        assert_eq!(parsed.to_bytes().unwrap().as_ref(), wire.as_slice());

        // 1046 FightBossReq: binary/double battle (菲亚斯 157, 2 selected pets)
        let binary_req = FightBossReq {
            boss_id: 157,
            data: vec![],
            single: 2,
            pids: vec![1, 4],
        };
        let mut raw = binary_req.to_bytes().unwrap();
        let parsed = FightBossReq::from_bytes(&mut raw).unwrap();
        assert_eq!(parsed.boss_id, 157);
        assert!(parsed.data.is_empty());
        assert_eq!(parsed.single, 2);
        assert_eq!(parsed.pids, vec![1, 4]);

        // 1059 PetGetSptInfoRsp
        let spt_rsp = PetGetSptInfoRsp {
            spt: vec![
                PetSptInfo { spt: 17, status: 1 },
                PetSptInfo { spt: 157, status: 11 },
            ],
        };
        let mut raw = spt_rsp.to_bytes().unwrap();
        assert_eq!(raw.len(), 4 + 2 * (4 + 1));
        let parsed = PetGetSptInfoRsp::from_bytes(&mut raw).unwrap();
        assert_eq!(parsed.spt.len(), 2);
        assert_eq!((parsed.spt[0].spt, parsed.spt[0].status), (17, 1));
        assert_eq!((parsed.spt[1].spt, parsed.spt[1].status), (157, 11));

        // 1075 UserShootReq & UserShootRsp
        let shoot_req = UserShootReq {
            event: 0,
            shot: 3,
            x: 420,
            y: 310,
        };
        let mut raw = shoot_req.to_bytes().unwrap();
        let parsed = UserShootReq::from_bytes(&mut raw).unwrap();
        assert_eq!((parsed.event, parsed.shot, parsed.x, parsed.y), (0, 3, 420, 310));

        let shoot_rsp = UserShootRsp {
            uid: 10086,
            event: 0,
            shot: 3,
            x: 420,
            y: 310,
        };
        let mut raw = shoot_rsp.to_bytes().unwrap();
        assert_eq!(raw.len(), 20);
        let parsed = UserShootRsp::from_bytes(&mut raw).unwrap();
        assert_eq!(
            (parsed.uid, parsed.event, parsed.shot, parsed.x, parsed.y),
            (10086, 0, 3, 420, 310)
        );
    }
}
