use crate::i18n::{OnlineFriendsMsg as M, OnlineFriendsPlural as P};

pub fn text(message: M) -> &'static str {
    match message {
        M::Title => "透過 Minecraft 名稱加好友",
        M::Hint => "依名稱新增玩家，看看誰在線上。",
        M::OffBody => {
            "Lodestone 會驗證一次你的 Minecraft 帳號。之後好友能看到你的啟動器是否開啟，Lodestone 的伺服器會保存你的好友清單。"
        }
        M::TurnOn => "開啟",
        M::NeedsMicrosoft => "切換到 Microsoft 帳號才能使用。",
        M::Connecting => "正在連線…",
        M::Reconnecting => "未連線，正在重試…",
        M::Failed => "無法連線：{error}",
        M::NamePlaceholder => "Minecraft 名稱",
        M::SendRequest => "傳送邀請",
        M::NoSuchPlayer => "沒有叫 {name} 的 Minecraft 玩家。",
        M::NoAccount => "{name} 還沒有開啟此功能。請對方開啟，或傳送好友連結。",
        M::Yourself => "這是你自己。",
        M::YouBlocked => "你封鎖了 {name}。請先解除封鎖。",
        M::ActionFailed => "操作失敗：{error}",
        M::WantsToBeFriends => "想加你為好友",
        M::OnFriendList => "已透過連結成為好友。對方的啟動器顯示其玩家名稱為 {name}。",
        M::InviteNoAccount => "{name} 還沒有開啟此功能。你們仍是透過連結新增的好友。",
        M::Accept => "接受",
        M::Decline => "拒絕",
        M::Block => "封鎖",
        M::Unblock => "解除封鎖",
        M::Blocked => "已封鎖",
        M::Waiting => "等待對方回應",
        M::CancelRequest => "取消邀請",
        M::Online => "線上",
        M::Offline => "離線",
        M::Remove => "移除",
        M::ReallyRemove => "確認移除",
        M::Empty => "這裡還沒有好友。依 Minecraft 名稱新增吧。",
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
    match message {
        P::OnlineNow => ["{count} 位好友在線上"; 2],
    }
}
