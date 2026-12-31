use crate::i18n::{FriendListMsg as M, FriendListPlural as P};

pub fn text(message: M) -> &'static str {
    match message {
        M::AddFriend => "新增好友",
        M::YourSafetyCode => "你的安全碼",
        M::OpenFailed => "無法開啟你的好友清單",
        M::ActionFailed => "無法更新你的好友清單",
        M::NoFriendsYet => "還沒有好友",
        M::RefreshProblem => "部分好友無法檢查",
        M::CancelLink => "取消連結",
        M::ReplyFrom => "回覆了你的好友連結",
        M::FriendLink => "好友連結",
        M::LinkExpires => "等待回覆，有效期至 {time}",
        M::SaysPlaysAs => "自稱玩家名稱為 {name}",
        M::SameName => "與 {names} 同名。請確認你知道這是誰。",
        M::SafetyCodeIs => "安全碼 {code}",
        M::RetireHint => "移除所有好友並重新開始，適用於金鑰遭竊的情況。",
        M::Accept => "接受",
        M::Ignore => "忽略",
        M::WaitingToConfirm => "等待確認",
        M::Verified => "安全碼相符",
        M::Hidden => "已對其隱藏",
        M::Retired => "已停用此好友清單",
        M::TheirName => "對方的名稱",
        M::NotSharingNow => "目前沒有分享內容",
        M::Servers => "伺服器",
        M::CompareCodes => "核對安全碼",
        M::HideFromThem => "對其隱藏",
        M::StopHiding => "取消隱藏",
        M::LoadingServers => "正在取得伺服器…",
        M::NoServersShared => "這台電腦上沒有與你分享的內容。",
        M::ServersFailed => "無法列出伺服器：{error}",
        M::ShowServers => "顯示伺服器",
        M::AddTitle => "新增好友",
        M::SendLinkTitle => "傳送好友連結給對方",
        M::SendLinkBody => "對方開啟後，你在這裡接受即可。",
        M::MakeLink => "建立連結",
        M::LinkWorksOnce => "僅能使用一次，24 小時內有效。只傳給對方本人。",
        M::OpenLinkTitle => "或者開啟對方的好友連結",
        M::LinkPlaceholder => "好友連結（https://connect.lodestone.cc/f/…）",
        M::LookUp => "查看",
        M::NotAFriendLink => "這不是好友連結。好友連結以 https://connect.lodestone.cc/f/ 開頭。",
        M::PasteFirst => "請先貼上好友連結。",
        M::OtherService => {
            "這個連結屬於 {host}，不是此啟動器使用的 Lodestone Connect 服務，因此無法在這裡開啟。"
        }
        M::PreviewFrom => "好友連結來自",
        M::PreviewCompare => "只新增你認識的人。成為好友後，請核對安全碼，確認是對方本人。",
        M::AlreadyFriends => "已是好友",
        M::Added => "對方確認前不會分享任何內容。",
        M::NeedNameFirst => "請先選擇你的名稱：好友會在你的回覆中看到它。",
        M::NameTitle => "你的名稱",
        M::NameBody => "好友會看到這個名稱。如果你修改了它，好友的啟動器下次查看時會看到新名稱。",
        M::NamePlaceholder => "你的名稱",
        M::NameEmpty => "請選擇一個好友會看到的名稱。",
        M::UseMinecraftName => "使用我的 Minecraft 名稱",
        M::VerifyTitle => "核對安全碼",
        M::VerifyBody => {
            "打電話給對方或當面見面，互相念出你們的安全碼。如果相符，表示你們成為好友時沒有人從中冒充。不要在傳送連結的那個聊天裡核對。"
        }
        M::YourCode => "你的安全碼",
        M::TheirCode => "對方的安全碼",
        M::CodesMatch => "安全碼相符",
        M::RenameTitle => "重新命名好友",
        M::RenameBody => "只有你能看到這個名稱。",
        M::NicknamePlaceholder => "暱稱",
        M::UseTheirName => "使用對方的名稱",
        M::Retire => "停用身分",
        M::RetireTitle => "要停用你的好友身分嗎？",
        M::RetireBody => {
            "你的每位好友都會收到此身分已停用的通知，他們會移除你，並不再信任你的伺服器上的模組。接著，你的金鑰、好友清單和尚未使用的好友連結會從這台電腦上刪除。如果你的金鑰可能遭竊，或想重新開始，就這樣做。"
        }
        M::RetireWarning => {
            "此操作無法復原。要再與任何人成為好友，你需要建立新身分，並用新的好友連結重新新增他們。"
        }
        M::RetireUnderstood => "我了解：所有好友都會被移除，且此操作無法復原",
        M::RetireConfirm => "停用身分",
        M::SharingFrom => "與你的好友分享伺服器",
        M::RetireCore => "停用",
        M::RetireCoreTitle => "停用主機？",
        M::RetireCoreBody => {
            "你的好友會被告知不再使用這個主機：他們不再看到它的伺服器，也不再信任其中的模組。電腦遺失、遭竊，或你不再從它共享時，請這麼做。"
        }
        M::RetireCoreWarning => {
            "此操作無法復原。即使此主機再次同步，好友也不會再看到它。要再次從那台電腦共享，它需要新的好友憑證：那台電腦上的 Lodestone Host 會在伺服器設定的「好友」區塊提供。"
        }
        M::RetireCoreConfirm => "停用主機",
        M::RemoveTitle => "移除好友？",
        M::RemoveBody => {
            "你們將看不到彼此的伺服器。你傳給對方的邀請連結仍然有效，直到你在 Lodestone Host 中產生新連結。"
        }
        M::RemoveFriend => "移除好友",
        M::ShareLan => "與好友分享區域網路世界",
        M::ShareLanBody => "世界開放期間，好友可以加入。",
        M::LanNoneOpen => "在遊戲中開啟一個世界，然後選擇「對區域網路開放」。",
        M::LanSharing => "已與好友分享",
        M::LanStarting => "正在準備分享…",
        M::LanProblem => "無法分享你的區域網路世界：{error}",
        M::LanNoList => "請先新增好友：只有好友名單中的人能看到你的區域網路世界。",
        M::LanOnlineMode => "好友需要 Microsoft 帳號才能加入。",
        M::LanFromHere => "此啟動器的區域網路世界",
        M::LanWorlds => "區域網路世界",
        M::LanWorld => "區域網路世界",
        M::OpenNow => "現已開放",
        M::LanOpenStatus => "區域網路世界已開放",
        M::LanNeedsMicrosoft => "需要 Microsoft 帳號：這個世界處於正版驗證模式。",
        M::LanModded => "你需要相同的模組才能加入。",
    }
}

pub fn plural(message: P) -> [&'static str; 2] {
    match message {
        P::AnsweredTimes => {
            ["這個連結收到了 {count} 個回覆。可能有其他人拿到了這個連結：接受前請核對安全碼。"; 2]
        }
    }
}
