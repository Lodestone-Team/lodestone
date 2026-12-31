//! The friend list on the Servers page: people added once with a friend link, whose
//! servers the launcher shows and joins without links (launcher/docs/friends.md).
//!
//! A "friend link" is the link that adds a friend; an "invite link" (the Servers
//! area's) joins one server. A "safety code" is the code two friends compare by voice
//! or in person.

crate::i18n::messages! {
    pub enum FriendListMsg {
        // ===== The section =====
        AddFriend = "Add friend",
        /// The key of this person's safety code, such as K7Q2-M9XD-4TRW-H3BE, in a field to copy.
        YourSafetyCode = "Your safety code",
        OpenFailed = "Couldn't open your friend list",
        ActionFailed = "Couldn't update your friend list",
        NoFriendsYet = "No friends yet",
        /// Over the friends that couldn't be checked, each with what went wrong.
        RefreshProblem = "Some friends couldn't be checked",

        // ===== Friend links and their answers =====
        CancelLink = "Cancel link",
        /// Over the name of someone who answered a friend link.
        ReplyFrom = "Answered your friend link",
        /// The button that adds a friend by link, and an open link's row.
        FriendLink = "Friend link",
        /// Under an open friend link. {time} is when it ends.
        LinkExpires = "Waiting for an answer until {time}",
        /// Beside someone who sent or answered a friend link. {name} is a Minecraft name nobody checked, so it must not read as proof of who they are.
        SaysPlaysAs = "Says they play as {name}",
        /// {names} are friends whose name is the same, or looks it: in case someone is pretending.
        SameName = "Same name as {names}. Make sure you know who this is.",
        /// Under someone who answered a friend link.
        SafetyCodeIs = "Safety code {code}",
        /// Under Retire identity, in the friend settings.
        RetireHint = "Removes all your friends and starts over, if your key was stolen.",
        Accept = "Accept",
        Ignore = "Ignore",

        // ===== Friends =====
        /// Under a friend who hasn't confirmed yet.
        WaitingToConfirm = "Waiting to confirm",
        Verified = "Codes match",
        Hidden = "Hidden from them",
        Retired = "Stopped using this friend list",
        /// The key of the name a friend chose, under the nickname given to them.
        TheirName = "Their name",
        /// A friend whose hosts don't answer: off, or sharing nothing with this person
        /// (a host only answers friends it shares something with).
        NotSharingNow = "Nothing shared right now",
        Servers = "Servers",
        CompareCodes = "Compare codes",
        HideFromThem = "Hide from them",
        StopHiding = "Stop hiding",
        LoadingServers = "Asking for the servers…",
        NoServersShared = "Nothing on this computer is shared with you.",
        /// {error} is what went wrong.
        ServersFailed = "Couldn't list the servers: {error}",
        ShowServers = "Show servers",

        // ===== Add a friend =====
        AddTitle = "Add a friend",
        SendLinkTitle = "Send them a friend link",
        SendLinkBody = "They open it, then you accept them here.",
        MakeLink = "Make a link",
        LinkWorksOnce = "Works once, for 24 hours. Send it only to them.",
        OpenLinkTitle = "Or open their friend link",
        LinkPlaceholder = "Friend link (https://connect.lodestone.cc/f/…)",
        LookUp = "Look up",
        NotAFriendLink = "That isn't a friend link. Friend links start with https://connect.lodestone.cc/f/.",
        PasteFirst = "Paste a friend link first.",
        /// {host} is the address in the link.
        OtherService = "This link is for {host}, which isn't the Lodestone Connect service this launcher uses, so it can't be opened here.",
        /// Over the person who sent a friend link.
        PreviewFrom = "Friend link from",
        PreviewCompare = "Only add people you know. Once you're friends, compare safety codes to be sure it's them.",
        /// The badge on the person who sent a friend link, when they are a friend already.
        AlreadyFriends = "Already friends",
        /// Under the friend just added.
        Added = "Nothing is shared until they confirm.",
        NeedNameFirst = "Choose your name first: your friend sees it with your answer.",

        // ===== Your name =====
        NameTitle = "Your name",
        NameBody = "Friends see this name. If you change it, they see the new one the next time their launcher checks.",
        NamePlaceholder = "Your name",
        NameEmpty = "Choose a name your friends will see.",
        /// In the Your name dialog: go back to the Minecraft account's player name.
        UseMinecraftName = "Use my Minecraft name",

        // ===== Compare codes =====
        /// The friend is in a card under it.
        VerifyTitle = "Compare safety codes",
        VerifyBody = "Call them or meet them, and read your codes to each other. If they match, nobody came between you when you became friends. Don't compare them over the chat the link went through.",
        YourCode = "Your code",
        /// The key of a friend's safety code.
        TheirCode = "Their code",
        CodesMatch = "Codes match",

        // ===== Rename =====
        /// The friend is in a card under it.
        RenameTitle = "Rename friend",
        /// The name they chose is under it, keyed TheirName.
        RenameBody = "Only you see this name.",
        NicknamePlaceholder = "Nickname",
        UseTheirName = "Use their name",

        // ===== Retire =====
        /// In the friend settings: what ends this person's friend identity.
        Retire = "Retire identity",
        RetireTitle = "Retire your friend identity?",
        RetireBody = "Each of your friends is told that this identity is retired, so they drop you and stop trusting your servers' mods. Then your key, your friend list and your open friend links are deleted from this computer. Do this if your key may have been stolen, or to start over.",
        RetireWarning = "This can't be undone. To be friends with anyone again, you make a new identity and add them again with new friend links.",
        RetireUnderstood = "I understand: all my friends are removed, and this can't be undone",
        RetireConfirm = "Retire identity",
        /// In the friend settings, under the name of a computer (host) friends see this person share from.
        SharingFrom = "Shares servers with your friends",
        /// The button beside one of those hosts.
        RetireCore = "Retire",
        /// The host is in a card under it.
        RetireCoreTitle = "Retire host?",
        RetireCoreBody = "Your friends are told to drop this host: they stop seeing its servers and stop trusting their mods. Do this for a computer that was lost or stolen, or that you no longer share from.",
        RetireCoreWarning = "This can't be undone. Friends are never shown this host again, even if it syncs. To share from that computer again, it needs a new friend certificate: Lodestone Host on that computer offers one in a server's Settings, under Friends.",
        RetireCoreConfirm = "Retire host",

        // ===== Remove =====
        /// The friend is in a card under it.
        RemoveTitle = "Remove friend?",
        RemoveBody = "You stop seeing each other's servers. Invite links you sent them keep working until you make new ones in Lodestone Host.",
        RemoveFriend = "Remove friend",

        // ===== LAN worlds =====
        /// The switch in the friend settings that shares the person's LAN worlds.
        ShareLan = "Share LAN worlds with friends",
        ShareLanBody = "Friends can join while the world is open.",
        /// While sharing is on and no world is open to LAN.
        LanNoneOpen = "In the game, open a world and choose Open to LAN.",
        /// The key of a world this person has open to LAN, as the game announces it.
        LanSharing = "Shared with your friends",
        LanStarting = "Getting ready to share…",
        /// {error} is what went wrong.
        LanProblem = "Couldn't share your LAN worlds: {error}",
        LanNoList = "Add a friend first: only people on your friend list see your LAN worlds.",
        /// Under the person's own shared world, when they play with a Microsoft account.
        LanOnlineMode = "Friends need a Microsoft account to join.",
        /// In the friend settings: this launcher, which friends see sharing LAN worlds.
        LanFromHere = "LAN worlds from this launcher",
        /// Over a friend's LAN worlds (their launcher, as one of their hosts).
        LanWorlds = "LAN worlds",
        /// The tag on a friend's world opened to LAN.
        LanWorld = "LAN world",
        /// After a friend's LAN world's version: it can be joined now.
        OpenNow = "open now",
        /// Under a friend who has a world open to LAN.
        LanOpenStatus = "LAN world open",
        LanNeedsMicrosoft = "Needs a Microsoft account: the world is in online mode.",
        /// Under a friend's LAN world that runs a mod loader (its row shows which).
        LanModded = "You need the same mods to join.",
    }

    pub enum FriendListPlural {
        /// Under an answer to a link more than one person answered.
        AnsweredTimes = (
            "This link was answered {count} time. Someone else may have this link: compare safety codes before you accept.",
            "This link was answered {count} times. Someone else may have this link: compare safety codes before you accept."
        ),
    }
}
