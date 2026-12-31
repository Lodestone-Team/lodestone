//! Friends added by Minecraft name, with a Lodestone account (services/connect,
//! "Protocol (v3): accounts"), on the Friends page. "Online" means a friend's launcher
//! is open.

crate::i18n::messages! {
    pub enum OnlineFriendsMsg {
        Title = "Friends by Minecraft name",
        Hint = "Add players by name and see who's online.",
        /// Before it's turned on: what turning it on does.
        OffBody = "Lodestone checks your Minecraft account once. Friends then see when your launcher is open, and Lodestone's server keeps your friend list.",
        TurnOn = "Turn on",
        NeedsMicrosoft = "Switch to a Microsoft account to use this.",
        Connecting = "Connecting…",
        /// The connection dropped; the launcher keeps trying.
        Reconnecting = "Not connected. Trying again…",
        /// {error} is what went wrong.
        Failed = "Couldn't connect: {error}",
        /// Inside the field for the name of the player to add.
        NamePlaceholder = "Minecraft name",
        SendRequest = "Send request",
        /// {name} is what the person typed.
        NoSuchPlayer = "There's no Minecraft player called {name}.",
        /// {name} is a Minecraft name.
        NoAccount = "{name} hasn't turned this on yet. Ask them to, or send them a friend link.",
        Yourself = "That's you.",
        /// {name} is a Minecraft name.
        YouBlocked = "You blocked {name}. Unblock them first.",
        /// {error} is what went wrong.
        ActionFailed = "That didn't work: {error}",
        WantsToBeFriends = "Wants to be friends",
        /// Under a friend from the friend list who could be asked here too. {name} is the
        /// Minecraft name their launcher gave; nobody checked it.
        OnFriendList = "Already your friend by link. Their launcher says they play as {name}.",
        /// Asking such a friend failed. {name} is the friend.
        InviteNoAccount = "{name} hasn't turned this on yet. You're still friends by link.",
        Accept = "Accept",
        Decline = "Decline",
        Block = "Block",
        Unblock = "Unblock",
        Blocked = "Blocked",
        /// Under a player this person asked.
        Waiting = "Waiting for an answer",
        CancelRequest = "Cancel request",
        Online = "Online",
        Offline = "Offline",
        Remove = "Remove",
        /// The second click on Remove: this removes the friend.
        ReallyRemove = "Yes, remove",
        Empty = "No friends here yet. Add someone by their Minecraft name.",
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

    pub enum OnlineFriendsPlural {
        /// Beside the title.
        OnlineNow = ("{count} friend online", "{count} friends online"),
    }
}
