use crate::i18n::{OnlineFriendsMsg as M, OnlineFriendsPlural as P};

pub fn text(message: M) -> &'static str {
    match message {
        M::Title => "通过 Minecraft 名字加好友",
        M::OffBody => {
            "按 Minecraft 名字添加好友。好友能看到你的启动器是否打开，Lodestone 的服务器会保存你的好友列表。"
        }
        M::TurnOn => "开启",
        M::NeedsMicrosoft => "使用 Microsoft 账号可以按 Minecraft 名字添加好友。",
        M::SettingsTitle => "好友设置",
        M::OnBody => "好友能看到你的启动器是否打开。",
        M::Connecting => "正在连接…",
        M::Reconnecting => "未连接，正在重试…",
        M::Failed => "无法连接：{error}",
        M::NamePlaceholder => "Minecraft 名字或好友链接",
        M::NoSuchPlayer => "没有叫 {name} 的 Minecraft 玩家。",
        M::NewComputer => "添加了一台新电脑。如果觉得可疑，请向对方确认。",
        M::RequestTo => "向 {name} 发送请求",
        M::NoAccount => "{name} 还没有开启“通过 Minecraft 名字加好友”。请发送好友链接。",
        M::Yourself => "这是你自己。",
        M::YouBlocked => "你屏蔽了 {name}。请先在好友设置中取消屏蔽。",
        M::ActionFailed => "操作失败：{error}",
        M::WantsToBeFriends => "想加你为好友",
        M::InviteNoAccount => {
            "{name} 还没有开启“通过 Minecraft 名字加好友”。你们仍是通过链接添加的好友。"
        }
        M::Accept => "接受",
        M::Decline => "拒绝",
        M::Block => "屏蔽",
        M::Unblock => "取消屏蔽",
        M::Blocked => "已屏蔽",
        M::Waiting => "已发送请求",
        M::CancelRequest => "取消请求",
        M::Online => "在线",
        M::Offline => "离线",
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
    match message {}
}
