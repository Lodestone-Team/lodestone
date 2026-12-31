use crate::i18n::{OnlineFriendsMsg as M, OnlineFriendsPlural as P};

pub fn text(message: M) -> &'static str {
    match message {
        M::Title => "通过 Minecraft 名字加好友",
        M::Hint => "按名字添加玩家，看看谁在线。",
        M::OffBody => {
            "Lodestone 会验证一次你的 Minecraft 账号。之后好友能看到你的启动器是否打开，Lodestone 的服务器会保存你的好友列表。"
        }
        M::TurnOn => "开启",
        M::NeedsMicrosoft => "切换到 Microsoft 账号才能使用。",
        M::Connecting => "正在连接…",
        M::Reconnecting => "未连接，正在重试…",
        M::Failed => "无法连接：{error}",
        M::NamePlaceholder => "Minecraft 名字",
        M::SendRequest => "发送请求",
        M::NoSuchPlayer => "没有叫 {name} 的 Minecraft 玩家。",
        M::NoAccount => "{name} 还没有开启此功能。请对方开启，或发送好友链接。",
        M::Yourself => "这是你自己。",
        M::YouBlocked => "你屏蔽了 {name}。请先取消屏蔽。",
        M::ActionFailed => "操作失败：{error}",
        M::WantsToBeFriends => "想加你为好友",
        M::OnFriendList => "已通过链接成为好友。对方的启动器显示其玩家名为 {name}。",
        M::InviteNoAccount => "{name} 还没有开启此功能。你们仍是通过链接添加的好友。",
        M::Accept => "接受",
        M::Decline => "拒绝",
        M::Block => "屏蔽",
        M::Unblock => "取消屏蔽",
        M::Blocked => "已屏蔽",
        M::Waiting => "等待对方回应",
        M::CancelRequest => "取消请求",
        M::Online => "在线",
        M::Offline => "离线",
        M::Remove => "移除",
        M::ReallyRemove => "确认移除",
        M::Empty => "这里还没有好友。按 Minecraft 名字添加吧。",
        M::UnknownPlayer => "未知玩家",
        M::TurnOff => "关闭",
        M::TurnOffBody => {
            "好友会看到你离线。要保留好友以便下次使用，还是从 Lodestone 的服务器上删除？"
        }
        M::KeepFriends => "关闭并保留好友",
        M::DeleteFriends => "删除好友",
    }
}

pub fn plural(message: P) -> [&'static str; 2] {
    match message {
        P::OnlineNow => ["{count} 位好友在线"; 2],
    }
}
