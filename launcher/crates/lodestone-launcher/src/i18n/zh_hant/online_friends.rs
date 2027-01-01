use crate::i18n::{OnlineFriendsMsg as M, OnlineFriendsPlural as P};

pub fn text(message: M) -> &'static str {
    match message {
        M::Title => "透過 Minecraft 名稱加好友",
        M::OffBody => {
            "依 Minecraft 名稱新增好友。好友能看到你的啟動器是否開啟，Lodestone 的伺服器會保存你的好友清單。"
        }
        M::TurnOn => "開啟",
        M::NeedsMicrosoft => "使用 Microsoft 帳號可以依 Minecraft 名稱新增好友。",
        M::SettingsTitle => "好友設定",
        M::OnBody => "好友能看到你的啟動器是否開啟。",
        M::Connecting => "正在連線…",
        M::Reconnecting => "未連線，正在重試…",
        M::Failed => "無法連線：{error}",
        M::NamePlaceholder => "Minecraft 名稱或好友連結",
        M::NoSuchPlayer => "沒有叫 {name} 的 Minecraft 玩家。",
        M::NewComputer => "新增了一台電腦。如果覺得可疑，請向對方確認。",
        M::RequestTo => "向 {name} 傳送邀請",
        M::NoAccount => "{name} 還沒有開啟「透過 Minecraft 名稱加好友」。請傳送好友連結。",
        M::Yourself => "這是你自己。",
        M::YouBlocked => "你封鎖了 {name}。請先在好友設定中解除封鎖。",
        M::ActionFailed => "操作失敗：{error}",
        M::WantsToBeFriends => "想加你為好友",
        M::InviteNoAccount => {
            "{name} 還沒有開啟「透過 Minecraft 名稱加好友」。你們仍是透過連結新增的好友。"
        }
        M::Accept => "接受",
        M::Decline => "拒絕",
        M::Block => "封鎖",
        M::Unblock => "解除封鎖",
        M::Blocked => "已封鎖",
        M::Waiting => "已傳送邀請",
        M::CancelRequest => "取消邀請",
        M::Online => "線上",
        M::Offline => "離線",
        M::UnknownPlayer => "未知玩家",
        M::TurnOff => "關閉",
        M::TurnOffBody => {
            "好友會看到你離線。要保留好友以便下次使用，還是從 Lodestone 的伺服器上刪除？"
        }
        M::KeepFriends => "關閉並保留好友",
        M::DeleteFriends => "刪除好友",
    }
}

pub fn plural(message: P) -> [&'static str; 2] {
    match message {}
}
