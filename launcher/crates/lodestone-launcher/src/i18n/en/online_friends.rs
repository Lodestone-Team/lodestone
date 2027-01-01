//! Friends added by Minecraft name, with a Lodestone account (services/connect,
//! "Protocol (v3): accounts"), on the Friends page. "Online" means a friend's launcher
//! is open.

crate::i18n::messages! {
    pub enum OnlineFriendsMsg {
        Title = "Friends by Minecraft name",
        /// Before it's turned on: what turning it on does.
        OffBody = "Add friends by Minecraft name. They see when your launcher is open, and Lodestone's server keeps your friend list.",
        TurnOn = "Turn on",
        NeedsMicrosoft = "With a Microsoft account, you can add friends by Minecraft name.",
        /// The dialog behind the page's gear, and the gear's name.
        SettingsTitle = "Friend settings",
        /// Under Title there, while it's on.
        OnBody = "Friends see when your launcher is open.",
        Connecting = "Connecting…",
        /// The connection dropped; the launcher keeps trying.
        Reconnecting = "Not connected. Trying again…",
        /// {error} is what went wrong.
        Failed = "Couldn't connect: {error}",
        /// Inside the field for the name of the player to add.
        NamePlaceholder = "Minecraft name or friend link",
        /// {name} is what the person typed.
        NoSuchPlayer = "There's no Minecraft player called {name}.",
        /// Under a friend by Minecraft name whose launcher connected from another computer, with OK.
        NewComputer = "Added a new computer. If that seems odd, ask them about it.",
        /// In the menu of a friend by link. {name} is the Minecraft name their launcher gave; nobody checked it.
        RequestTo = "Send request to {name}",
        /// {name} is a Minecraft name.
        NoAccount = "{name} hasn't turned on friends by Minecraft name. Send them a friend link.",
        Yourself = "That's you.",
        /// {name} is a Minecraft name.
        YouBlocked = "You blocked {name}. Unblock them in the friend settings first.",
        /// {error} is what went wrong.
        ActionFailed = "That didn't work: {error}",
        WantsToBeFriends = "Wants to be friends",
        /// Asking such a friend failed. {name} is the friend.
        InviteNoAccount = "{name} hasn't turned on friends by Minecraft name. You're still friends by link.",
        Accept = "Accept",
        Decline = "Decline",
        Block = "Block",
        Unblock = "Unblock",
        Blocked = "Blocked",
        /// Under a player this person asked.
        Waiting = "Request sent",
        CancelRequest = "Cancel request",
        Online = "Online",
        Offline = "Offline",
        /// A player whose name isn't known (yet).
        UnknownPlayer = "Unknown player",
        TurnOff = "Turn off",
        /// Asked after Turn off, over KeepFriends and DeleteFriends.
        TurnOffBody = "Friends will see you as offline. Keep your friends for next time, or delete them from Lodestone's server?",
        /// Turns it off and keeps the friends on the server.
        KeepFriends = "Turn off, keep friends",
        /// Turns it off and deletes the friends from the server.
        DeleteFriends = "Delete friends",
    }

    pub enum OnlineFriendsPlural {}
}
