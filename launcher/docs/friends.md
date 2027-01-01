# Friends: joining a friend's server without a link

Status: built (protocol, service, core, launcher library; Launcher and Host UI in
progress). Revised after a security review of the design (see "Security review" at
the end).

Today a friend joins a server through an invite link that the host sends them, one link
per shared instance (Lodestone Connect, `crates/lodestone-connect`). The friend list
adds a person once; from then on the launcher shows which of their servers are online
and joins them with one click.

connect.lodestone.cc stays, as a mailbox and introducer that can't read what passes
through it, forge anyone's key, or join a server. It does still see which addresses look
each other up (see "What this doesn't protect against").

## Goals

- Add a friend once, then see and join the servers they share with you, without links.
- Keep game traffic direct and end-to-end encrypted, as Connect does today.
- Nothing the service stores lets it, or anyone who later gets a friend link, read
  addresses or impersonate anyone.
- Remove a friend, retire a core or retire your own key without breaking anyone else.
- Keep invite links working as they do now.

## Not goals

- **No service at all.** Two computers behind home routers need a third party to swap
  addresses. A DHT fallback is listed under "Later".
- **Hiding IP addresses from friends.** A direct connection shows them.
- **Remote control.** Friends can see and join servers shared with them, nothing else.
- **Trusting a friend's mods.** Friendship never trusts a server's mods.

## Friends by Minecraft name

Status: built, off until a person turns it on; the service's `/v3` isn't deployed yet.

A person can also turn on a **Lodestone account** on the Friends page
(`lodestone-launcher/src/servers/online_friends.rs`) and add friends by Minecraft name.
The service then knows who is friends with whom and who is online, unlike everything else
in this document (`services/connect/README.md`, "Protocol (v3)" and "Privacy").

- **Signing in** proves the Minecraft account to the service without giving it the
  Minecraft token (`launcher-core/src/account_service.rs`). Offline accounts can't, and
  keep using friend links.
- **Live**: one WebSocket stays open while the launcher is, and brings each request,
  change and friend coming online as it happens (`account_friends.rs`).
- **Joining servers still works as below.** When two account friends' launchers are both
  open, they make and answer a friend link by themselves, through the service
  (`account_pairing.rs`), so the friend is on the friend list too; the page shows them as one person
  (`Servers::people`). Addresses stay sealed
  from the service. It could only learn a pair secret by putting its own key in between
  during that exchange. Nothing would show it: the apps trust the service here, as they
  do with who has which account, and ask for safety codes only from friends by link
  (`Friend::by_link`). A new key from an account friend is taken as another computer of
  theirs, and their row says "Added a new computer" until the person presses OK
  (`Pairs::new_computers`).
- Each computer pairs apart, so a friend with two computers has two entries on the list,
  and one row on the page.
- **Ending the friendship** takes the friend off the friend list, unless a friend link had
  put them there.
- **Friends from before** (by link) have **Send request to …** in their menu, when their launcher says which Minecraft account they play as. Nothing is sent by
  itself: nobody checked that claim. Once they accept, both launchers see that they're
  paired already, so nothing is made twice, and the friendship by link outlives this one.
- **Lodestone Host** needs no account: it shares with whoever is on the friend list, so
  these friends show up in an instance's Settings too, with the name they were added by
  (`Friend::account`, noted only for friends that pairing put on the list). They
  have no safety code there, and sharing with them doesn't ask first. The Host doesn't show who is
  online, only who is connected to its servers.

### What of the older system can go

A proposal; nothing is removed yet. Pairing by itself is built on the older system, so
**none of the service's v1 or v2 can go**: only a way people use it.

| Part | Verdict | Why |
|---|---|---|
| Invite links (`/v1`, `/j/`) | Stays | Work for anyone, without a friendship; released hosts keep stable links |
| Pairing mailboxes (`/v2/pairs`) | Stays | Launchers that pair by themselves use them, as friend links do |
| Slots and meetings (rest of `/v2`) | Stays | How every friend finds and reaches a core, addresses sealed |
| The friend list, safety codes, the core's list | Stays | Hold the pair secrets that joining needs |
| Friend links by hand (`/f/`, "Friend link") | Stays, behind a smaller button | The only way for offline accounts, and for a friend who hasn't turned this on |
| Checking friends' slots every 5 minutes | Could go for account friends | Their launcher could say "look again" over the live connection |

In order, each when the one before has been out for a while:

1. Release this.
2. Replace the 5-minute check for account friends whose launchers are both new enough. It
   saves the most requests, and older launchers keep checking.
3. Look at `/v2` again only if joining itself is ever moved to accounts. That would give
   the service either addresses or the job of passing on sealed ones, and would still
   leave offline accounts without friends.

To test it with two launchers: `node --test test/launcher.e2e.js` in `services/connect`.

## Pieces

| Piece | What it is | Where it lives |
|---|---|---|
| Person key | Ed25519 key pair; the person's id | Keychain (`SecretStore`), shared by Launcher and Host on one computer |
| Safety code | 80 bits of SHA-256(key), `XXXX-XXXX-XXXX-XXXX` | shown, compared out of band |
| Core certificate | One ECDSA certificate per core for friends (apart from invite identities) | core `stores/connect/friends/core.json` |
| Pair secret | 32 bytes two friends share, from an X25519 exchange at pairing | both launchers (encrypted friend file) |
| Core secret | `HKDF(pair, "core", owner key, friend key, core fp)`: one per core, per friend, per direction | the core, and the friend's launcher |
| State | The person's signed, versioned list of their cores | a slot at the service, for each friend |

A core only ever holds core secrets, never pair secrets: a compromised core exposes its
own lookups and nothing about the friendship's other cores.

## Becoming friends

1. **Ana creates a friend link.** Her launcher makes a 32-byte link secret `s`, an X25519
   key pair `eA` (kept, encrypted, until the link is used or expires), and a code
   `c = crockford(HKDF(s, "pair-code"))[..10]`. It posts her **card** to the mailbox `c`:
   sealed with `s` (role Card, context `c`), signed with her person key over
   `("card", key, eA pub, name, c, expires, SHA-256(s))`. Signing `SHA-256(s)` ties the
   card to this link, so it can't be replayed under another.

   The link is `https://connect.lodestone.cc/f/<c>#<h>.<s>`, where `h` is the first 16
   bytes of SHA-256(Ana's key). The part after `#` never reaches the service in a request.
   It expires after 24 hours.
2. **Ben opens it**, by pasting it into the launcher (Friends, in the add field) or through
   the page's "Open in Lodestone Launcher". His launcher fetches the card, proving it has
   the link with `HKDF(s, "pair-access", c)`. It checks the card's key against `h`, the
   signature, the code and the expiry, then shows Ana's name and safety code. If Ben
   accepts, it makes `eB`, posts a **reply** signed over
   `("reply", SHA-256(card), key, eB pub, name)`, and computes the pair secret:
   `pair = HKDF(X25519(eB, eA) ‖ s, "pair", SHA-256(card), SHA-256(reply))`.
   Ben's side of the friendship stays **pending**: nothing is shared, and no core of his
   accepts Ana, until Ana's first signed state arrives.
3. **Ana's launcher collects the replies.** The mailbox takes up to 4. More than one
   means someone else saw the link, and the launcher says so. For each reply it checks
   the signature and shows Ben's name and safety code. If Ana accepts, it computes the
   same pair secret, deletes `eA` and the mailbox, and writes her first **state** to her
   slot for Ben. That state is her signed confirmation.
4. The friend is unverified in both launchers until their people compare safety codes
   (**Compare codes** in the friend's menu), by voice or in person, and tick "Codes match". That comparison is the only
   check against someone who saw the link first, including whoever served the link page.

Once `eA` and `eB` are deleted, the link secret and everything the service stored no
longer reveal the pair secret (forward secrecy).

**Names.** Display names are at most 32 characters, with control and bidirectional
formatting characters removed. The list shows a local nickname the owner can change, and
warns when a new friend's name matches an existing friend's.

A person signed in with a Microsoft account isn't asked for a name: theirs is their
Minecraft profile's player name (the active Microsoft account, else the first), and it
follows that profile until they choose another with **Edit name** ("Use my Minecraft
name" goes back). With only offline accounts they choose one, as before. Lists from
before this keep the name that was chosen (`Book::name_from_profile` is false for them).

**Minecraft profiles.** A card or reply may also carry `player`: the profile its sender
plays as (`{name, uuid}`, the state's `StatePlayer`), signed apart as `player_sig` over
`("card-player" | "reply-player", everything the card's or reply's signature covers,
name, uuid, offline)`. A card or reply with a `player` and no valid `player_sig` is
refused. Launchers from before it ignore the unknown fields and check the first
signature as always, and a launcher sends neither field when it has no Microsoft
account, so its bytes are exactly the old ones. Once a friend's state arrives, its first
Microsoft account (`players`, with the profile first) takes over from the card's.

The launcher shows that profile's face (the skin's head, as in the account box) beside
the name in the card, the answer, and the friend's row. It asks Mojang's public session
server (`sessionserver.mojang.com/session/minecraft/profile/<uuid>`) which skin the
profile has, at most once a day per profile (cached in `cache/avatars/profiles`), and
draws the head from textures.minecraft.net as the account box does. Nothing waits for
it; without a profile, or when the fetch fails, the row looks as it did before.

The profile is a claim: nothing checks that the sender owns that Minecraft account, and
anyone can name anyone's UUID, which would draw that player's skin. So the card and the
answer say "Their launcher says they play Minecraft as …; Lodestone doesn't check this",
and look-alike warnings also compare Minecraft names (against names, nicknames and other
friends' Minecraft names) and flag two friends claiming the same UUID.

**Nothing is shared by default.** A new friend sees no servers until the owner shares an
instance with them by name.

## States and slots

Each person keeps one **slot** at the service for each friend, holding their latest
signed state:

- slot id `= HKDF(pair, "slot", sender key, receiver key)[..16]`;
- write proof `= HKDF(pair, "slot-write", sender key, receiver key)`; the service keeps
  only its SHA-256, from the first write;
- the state is sealed with `pair` (role State, context the slot id) and signed over
  `("state", receiver key, seq, issued, expires, name, cores, retired)`.

`cores` lists `(core fingerprint, core name)` for each core the person shares from.

A state may also list `players`: up to 4 of the person's Minecraft accounts, each a
player name, a UUID and whether it's an offline account. The Launcher fills them from its
accounts (Microsoft first) before each refresh, and a change makes a new state. They're
signed apart, as `players_sig` over `("state-players", everything the state's signature
covers, the players)`, so launchers from before them still check the first signature and
ignore the field. A state with players and no valid `players_sig` is refused.

When the owner shares a server with a friend in Lodestone Host, and the server's
`server.properties` has `white-list=true`, the Host adds the friend's players to
`whitelist.json` (`lodestone-host/src/whitelist.rs`) and tells a running server
`whitelist reload`. In online mode it uses each Microsoft account's own UUID and leaves out
offline accounts, which can't join there. In offline mode every player goes in with their
offline UUID. Players already listed, by UUID or name, aren't added twice, and
unsharing removes nobody. The Host shows each friend's players under their box, so the
owner sees who sharing would whitelist.
A state may also list `launchers`: the fingerprints of those of its `cores` that are the
person's Launcher sharing LAN worlds (see "LAN worlds"), signed apart as
`launchers_sig` over `("state-launchers", everything the state's signature covers, the
fingerprints)`. Each must be one of the cores. A state with launchers and no valid
`launchers_sig` is refused; launchers from before it see those cores as cores.

Receivers keep the highest `seq` seen and refuse lower ones. A state expires 90 days after
it was issued; launchers issue a new one weekly while they run. A friend's cores in an
expired state aren't joined.

State numbers follow the clock: a new state is numbered at least the time it was made,
in seconds. So receivers also refuse a state issued more than a day ahead of their
clock, or numbered more than a day above the time it was issued
(`MAX_ISSUED_AHEAD_SECS`, `MAX_SEQ_AHEAD_SECS` in `friend_list/ops.rs`): someone with a
stolen key can't number a state so high that the owner's later states all look older.
A **retired** state is taken whatever its number: retiring is final.

A slot is written outside the friend file's lock, so the Launcher and the Host could
put an older state over a newer one the other app just sent. After each write the
launcher looks again under the lock, and sends the newer state if there is one.

The service limits slot reads and presence checks per address. A refresh starts at
another friend each time, and stops reading when the service says to slow down
(`429`), so a long friend list is checked across refreshes rather than cut at the
same friends each time.

States are how a person:

- **adds or retires a core.** A retired core is dropped, and trust in its servers' mods
  is cleared. The person retires a core with **Retire** beside it in the "You" row (or
  `friend-list retire-core`); it's then never listed again, even if it syncs (its
  fingerprint is kept in `retired_cores`). When Lodestone Host syncs its core and the
  core has another friend certificate than the one this Host added before (its data
  was reset, say), the old one leaves the state by itself; cores added another way
  stay (`MyCore::source`, the core's data folder). To go on sharing from a computer
  whose core was retired, the core needs a new friend certificate. Lodestone Host
  offers it in a server's Settings › Friends: "Retire certificate…" (retire and get a
  new one in one step, for a computer whose data may have been copied), or, once the
  core was retired in the Launcher, "Get a new certificate". Both call
  `POST /connect/friends/certificate` (`core_sync::new_certificate`), then sync, which
  lists the new fingerprint and publishes the state. A core too old for that route
  shows how to do it by hand instead: quit the Host, delete
  `stores/connect/friends/core.json` in the core's data folder, and open it again;
- **confirms a new friendship** (the first state);
- **retires their key** (`retired: true`, signed by the old key). Friends' launchers mark
  the friend retired and remove them from their own cores.

## Finding a friend's core

Each core shares with friends through one more `lodestone_connect` host, with the core
certificate, a separate QUIC protocol (ALPN `lodestone-friend-1`) and its own socket.
For each friend with at least one instance shared with them, it publishes a record:

- **period** `= (now + offset) / 86400`, where `offset = HKDF(core secret, "offset") mod
  86400`: each pair's ids change at a different time of day;
- **lookup id** `= HKDF(core secret, "lookup", period)[..16]`;
- **record**: `{issued, candidates}`, sealed with the core secret (role Record, context
  the lookup id).

Within an hour of a period's end, the core publishes the next period's ids as well. The
friend tries the current period's id, then the previous and next ones (clock skew).

To join, the friend's launcher **knocks** on the lookup id with
`{id: 16 random bytes, issued, candidates}`, sealed with the core secret (role Knock).
The service passes the knock to the core with the address it saw it from, and hands back
the record. The core refuses a knock issued more than 10 minutes away from its own clock,
or whose id it has seen in the last 25 minutes. The core keeps the ids it has seen for
as long as it runs, also while its friend host stops and starts again (it stops when
nothing is shared); they're lost when the core restarts.

The core collects its addresses again every 10 minutes (STUN through its QUIC socket,
and the router's forwarding, renewed or asked for again), and publishes its records
again when they changed: after a move to another network, say.

Presence: `HEAD` on a lookup id says whether that core is publishing for you now. The
launcher checks every 5 minutes while the friend list is open, and never in the
background. Owners can hide from chosen friends, which stops their records. A hidden
friend stays on the core with `hidden: true`: the core keeps what's shared with them,
but publishes nothing for them and serves them nothing, so showing them again gives it
all back.

## Joining

1. The core probes towards the knock's addresses: at most 8, and only addresses someone
   else can be at (not loopback, unspecified, broadcast, multicast, link-local,
   documentation or reserved ranges; local network addresses stay, for friends on the
   same network). A friend's 2 latest knocks each get a spray (so two joins at once
   don't cancel each other), and there are at most 8 sprays at once. The probe tag is
   derived per knock: `HKDF(core secret, "probe", knock id)[..8]`.
2. The core answers QUIC only from IP addresses in a knock it accepted in the last 2
   minutes (its candidates; the address the service says it saw isn't used, since the
   service could name any), after the usual QUIC retry, and from addresses on a
   connection now. Everyone else's datagrams never reach QUIC, so they get no answer
   at all: not a handshake, a version negotiation or a stateless reset. A friend's
   addresses are those of their 2 latest knocks, and knock ids are remembered per
   friend, so one friend can't crowd out another. Each friend may hold at most 4
   connections, counting those still in their handshake or hello from an address
   their knock named (anyone at that address can start one), and a connection has 10
   seconds for its handshake and hello. A removed or hidden friend who remembers the
   core's address gets no answer.
3. The friend opens QUIC, accepting only the core certificate in Ana's current state.
4. **Friend hello** must be the first stream: kind `3`, the friend's public key, and a
   signature over `("friend hello", exporter, core fingerprint, friend key)`, where
   `exporter` is 32 bytes of the TLS exporter (label `lodestone-friend hello`). It's tied
   to this connection. The core checks the key is a friend's and answers `0x4c`. Any
   other first stream, a bad signature or an unknown key closes the connection. Auth
   state lives on the connection: there's no token. No 0-RTT.
5. Later streams start with one byte: `4` friend info (HTTP), or `5` game, followed by a
   length byte and the instance uuid. Kinds `0`–`2` (invite streams) are refused here,
   and the invite hosts refuse `3`–`5`. A stream has 10 seconds for its whole header,
   and the core reads at most 8 headers of a connection at once.
6. The core checks on every stream that the friend is still on its list and the instance
   is still shared with them. Removing a friend or unsharing an instance with them
   closes their connection.

Friend info routes, for the instances shared with this friend only:

- `GET /api/v1/friend/servers`: their `SharedServer`s;
- `GET /api/v1/public/instances`: those instances, as the public list shows them;
- `GET /api/v1/public/instances/{uuid}/client-pack`: a shared instance's client pack;
- `GET /api/v1/public/instances/{uuid}/image` and
  `GET`/`HEAD /api/v1/public/instances/{uuid}/objects/{sha256}`: a shared instance's client view,
  deltas to it and the files only the server has (`docs/instance-images.md`, "Server to
  player"). The launcher reads them through the tunnel's forwarded port with an ordinary
  streaming HTTP client (`cores::player_image`), never `lodestone_connect::info::get`,
  which stops at 256 KiB; the `.mrpack` route is used only when `…/image` answers 404 (a
  core older than milestone 3).

In the launcher, a server joined this way is a `FriendServer` with the id
`friend:<core fingerprint>/<instance uuid>`.

## The core's friend list

The owner's launcher keeps each of the owner's cores up to date:
`PUT /connect/friends` with `{version, friends: [{key, name, secret, shared, hidden}]}`,
where `secret` is that friend's core secret for this core. The core refuses a version
lower than the one it has. `hidden` (optional, false when missing) is for friends the
owner hides from: the core keeps what's shared with them, so unhiding restores it, but
publishes no records for them, refuses their connections and serves them nothing.
`GET /connect/friends` reports each friend's `shared` and `hidden`, never secrets.
`POST /connect/friends/certificate` gives the core a new friend certificate (see below).
These routes:

- need the **owner**, not just an instance's settings permission;
- are refused unless the request arrived over the core's HTTPS or from loopback, since
  they carry secrets. The launcher sends them only to a core whose certificate it has
  pinned, or over loopback.

Lodestone Host keeps its core in step: it syncs at start and after sharing changes, and
reads the friend list every 60 seconds, syncing again when what the core depends on
changed (friends, their names, status, hidden and verified; not its own state numbers),
so a removal reaches the core within about a minute. It shows whether the last sync
worked; a sync that failed is tried again every minute. A removal reaches a core only
through that sync, so a core whose Host isn't running keeps its old list until it next
starts (and syncs) or is reached.

**Removing a friend doesn't end invite links.** An invite link (a server shared "with a
link") works for whoever has it, so a removed friend who got one can still join. When a
sync takes friends off the core (removed, retired, no longer active, or hidden from) and
servers are still shared by link, the Host shows a toast naming them with **Make new
links**, and each such server's Share section says so until its link is new. **New link**
beside Stop sharing does the same for one server: it stops sharing, which ends the link and
disconnects everyone on it, and shares again with a new link
(`lodestone-host/src/friends.rs`, `new_link`). Friends shared with from the friend list
aren't affected. The Launcher's Remove dialog says this too.

The Host never makes a friend identity. It opens the list that is there, without
making keys, and reads the Keychain only when the file appears or changes, or on Try
again (never every minute after a refusal). **A missing file stops it**: when the file
goes (moved with the data folder in Settings › Storage, say) or can't be opened any
more, the Host drops the list, looks for the data folder again and opens what it finds.
It never empties a core because a file is missing. Only a retired identity's list
empties the core, on purpose: its friendships are over on both sides.

Before the first share with a friend by link whose safety code wasn't compared, the Host
asks ("Share anyway"), and the codes of friends by link are shown beside their names.

A test copy of the Host doesn't share: when its core's data folder isn't
`~/.lodestone` and `LODESTONE_LAUNCHER_DATA_DIR` isn't set (a dev bundle, a debug
build, a test), it would sync the person's real friend list into a test core; when the
core is `~/.lodestone` but `LODESTONE_LAUNCHER_DATA_DIR` is set, a test list would
replace the real core's friends. Either way the Settings say sharing is off.
`launcher/scripts/host_dev_bundle.py` sets `LODESTONE_LAUNCHER_DATA_DIR` to a folder of
its own, so a dev bundle shares with a test Launcher's friends.

A core shares with at most 120 friends (hidden friends don't count): each gets one or
two records, and the service takes at most 256 from a core.

The core keeps its list in `stores/connect/friends/list.json` (0600 on Unix; on Windows, the
user's profile folder already limits it to that user).

If the friend host can't start (offline, say), the core still saves the list, answers
the `PUT`, and tries again every minute, as it does at start. Until it starts,
`GET /connect/friends` shows the host as `reconnecting` with the reason in `problem`.

The friend certificate (`core.json`) is made only when there is none. A damaged one is
moved aside to `core.json.damaged-<seconds since 1970>` and replaced, with a warning in
the log; friends then need the owner's next state, which names the new certificate. Any
other read error (permissions, a disk problem) is reported and the file is left alone.

**A new certificate after retiring a core.** Friends refuse a retired core's fingerprint
for good, so to share from that computer again its core needs a new friend certificate:
`POST /connect/friends/certificate` (no body; the same owner, HTTPS-or-loopback and
forwarded-header rules as the other routes). The core keeps the old `core.json` as
`core.json.retired-<seconds since 1970>`, makes a new one, restarts a running friend host
with it (which drops every friend connection), and answers `200` with the same JSON as
`GET /connect/friends`, whose `fingerprint` is the new one. The friend list, its version
and what's shared stay. Friends reach the core again once the owner's launcher lists the
new fingerprint in its next state.

## LAN worlds

With **Share LAN worlds with friends** on (a switch in the Friends page's settings; off
by default, setting `share_lan_worlds`), the worlds the person opens to LAN show on their
friends' Friends pages while they're open, and friends join them as they join a friend's
server: a tunnel, a Magic localhost address, and the matching instance.

**Detecting** (`launcher-core/src/cores/lan_open.rs`). Two things name a world: a LAN
announcement (224.0.2.60:4445) from an address of this computer (any game, whoever
launched it), and `Started serving on <port>` in the log of a game the Launcher started,
which also gives its instance's version, loader and account. The log works where
announcements don't arrive (macOS without the Local Network permission). Either way the
world counts only once `127.0.0.1:<port>` answers a Minecraft status ping, asked again
every 15 seconds; it closes when its announcements stop (6 seconds), its game exits, or
two pings in a row fail. A world's id is `lan-` and 12 hex digits of its name's SHA-256,
so a friend's Magic localhost port stays the same each time it opens.

**Publishing.** The Launcher shares as a core does. It has a friend certificate of its
own (`<data>/friend_lan_host.json`, sealed with the friend file's key, 0600), and turning
the switch on lists it once in the person's state as a core (`MyCore::source`
`lodestone-launcher:lan-worlds`, name "Lodestone Launcher") marked in `launchers`.
Worlds opening and closing need no new state: the Launcher runs its friend host only
while a world is open, so a friend's presence check on its lookup id is "open now", and
the worlds themselves come over the info stream. Turning the switch off takes it out of
the state (not retired: turning it on again lists the same certificate). Retiring it
from "You" works as for a core; the Launcher then makes a new certificate.

**Serving** (`launcher-core/src/friend_list/lan.rs`, `lodestone-launcher/src/servers/lan_share.rs`).
The friend host is `lodestone_connect`'s, with the Launcher's certificate, so everything
under "Finding a friend's core" and "Joining" holds: records per friend, knocks, gated
QUIC, the friend hello. It shares with friends who accepted (not pending or retired) and
whom the person doesn't hide from, at most 120; hiding or removing a friend disconnects
them at once. Info answers only `GET /api/v1/friend/servers`, with the open worlds as
`SharedServer`s (`state: Running`, no client pack, `online_mode` when known). Game
streams go to `127.0.0.1:<the world's port>` for an open world's id, never anywhere
else. It runs whichever page is shown, and never with the switch off.

**Joining.** Friends' launchers show their friend's launcher as **LAN worlds**, only
while it's online, each world tagged **LAN world** with its name (its MOTD,
`<player> - <world>`), version and "open now", and Play as for any friend's server.
Under it: joinable only while the friend's game has it open; a Microsoft account is
needed when the world is in online mode (it is when the host plays with a Microsoft
account, which the Launcher knows for games it started); the Minecraft version; and,
for a modded world, that the same mods are needed (there's no client pack).

Launchers from before this see the Launcher as one more core of their friend's (offline
while no world is open) and its worlds as servers on it, which they can join.

What it doesn't protect against, beyond the above: a world's port is a local Minecraft
server; whoever can make this computer announce a port (a program running here, or
someone on the network spoofing this computer's address) can have it shared only if it
answers a status ping, so it's at most another Minecraft server of this computer, and
only friends reach it.

## Magic localhost for every server

Every server row on the Lodestone Host page shows a Magic localhost address with a Copy
button: `127.0.0.1:<port>`, which any Minecraft client (the official launcher, another
launcher) can join, and which stays the same from session to session so an entry in
Minecraft's server list keeps working. How it works depends on where the server is:

- **A server on a core on this computer** (a card in "On this computer": claimed here,
  found by the scan, or at a loopback address) is at its own port:
  `127.0.0.1:<server port>`, "(while the server runs)". Nothing listens for it and nothing
  is saved. A core that hides a server's port shows no address.
- **A server on another host**, added by address (signed in or not), gets a port of its
  own, "(while the server runs and Lodestone Launcher is open)". A forwarder listens there on 127.0.0.1 only
  and passes each connection on to the core's host at the server's game port: the same
  place Play joins. It never uses a Lodestone Connect tunnel, since these hosts are
  reached directly, as Play reaches them.
- **A server through Lodestone Connect** (an invite link's server, a friend's server)
  keeps its own Magic localhost: the tunnel's game port, "(while connected)". A server
  added from an invite link without joining now gets its port at once, so its row shows
  the address before the first join. A server shared from a core on this computer is
  at its own port when the core's card lists it (the Launcher is its owner): it shows in
  that card's row, as above. Otherwise (the core isn't claimed here, or its list lacks
  the server) it shows under the core in "Shared with friends", the Launcher doesn't
  know its port, and Play joins it through a tunnel like any friend's server, so its
  address is the tunnel's port, "(while connected)".

**Ports.** Both kinds of saved port are picked in 30000 to 39999 from a hash of an id
(`friends::port_choices`): a host's server from `core:<core address>/<server id>` (the
address, because a core gets a new id each time it starts), a friend's server from its
friend id. The first free choice is saved: host servers' in `servers.json`, under their
core (`magic_ports`: the server id, the port, and the server's game port so the forwarder
opens at startup), friends' in `friends.json` (`game_port`). Each kind avoids every port
the other has saved, and new picks also avoid the game ports of the servers on this
computer's cores (their rows show `127.0.0.1:<that port>`, which a forwarder there would
answer instead, as the more specific bind). A saved port that becomes such a game port
later (a server on this computer made or changed afterwards) is given up and its server
picks again, from its core's last list. A complete list (signed in, and its public
half arrived too) drops the ports of servers it no longer lists; any other list only
adds, so ports stay while signed out, and one failed public fetch can't close the
forwarder of a public-only server someone is playing on. Once a core has its 64, though,
the oldest port of a server its list doesn't show makes room for a new server it does, so
servers made and deleted while you're signed out don't leave the new ones without one. A card that moves to "On this
computer" (the scan found its core here, at an address that first looked like another
host's) drops its saved ports and closes their forwarders when the scan finishes.

**Lifetime.** The forwarders open from `servers.json` shortly after the Launcher starts
and stay open while it runs, rather than on first use: an outside client connects
without touching the Launcher, so there is no use to wait for, and the page's lists are
only fetched while it is shown. An idle forwarder is one socket. A server that is
stopped still shows its address; joining it fails (the forwarder closes the connection)
until it runs, as for friends.

**Port in use.** Opening a forwarder probes its saved port and binds it, else any free
port, exactly as a tunnel's game port does (`connect::bind_game`). The row shows the
address actually in use with a yellow line under it, "Port … was in use, so this
address works only until Lodestone Launcher closes" (also in the row's screen-reader description, and
`magic_port_taken` in `servers.list`), and the page says once per session "Port … was
in use". The saved port stays for next time. A forwarder that can't listen at all (not
even on a free port), or one past its core's share of the 48, shows no address on its row
(and none in `servers.list`): nothing would answer it. One that couldn't listen is tried again a
minute later, on the next list, as the cause usually passes (out of files for a moment).

**Sharing the forwarders.** A core has up to 64 saved ports and there are 48 forwarders,
so they are shared fairly (`magic_localhost::wanted_forwarders`): they go round the cores
one at a time, first to the servers each core's latest list shows (every saved one before
a list arrives), then to the saved ports of servers it no longer lists (private ones while
signed out, or deleted ones). A core added by address that lists dozens of servers, or
one with many stale ports, gets at most what the other cores leave, so it can't take
every forwarder and leave the other hosts' rows with no address.

**Limits and safety.** At most 64 saved ports per core, 48 forwarders, and 16
connections per forwarder and 48 over every forwarder (more are closed at once). They fit
the open-file limit of an app started from the Finder or the Dock, 256 on macOS, which
the app doesn't raise: a forwarder takes one file and a relayed connection two, so at
most 144 with the ~50 the app holds at rest. 10 seconds in all to resolve the host and
connect to one of its addresses; names resolve on at most 8 threads, so a lookup that
hangs makes the others wait instead of piling up threads. A relayed connection ends as soon as either
side closes (Minecraft never half-closes), so a host that vanishes without a word can't
keep a slot once its client leaves; connections to the server keep TCP keepalive on.
Saved entries are checked when read (port in range, a plain server id of at most 64
characters, a non-zero game port). A forwarder only ever forwards to its core's own host
at the port the core names, which is where Play connects already, so it is not an open
proxy; a core at an address of this computer gets none (its servers are "on this
computer": loopback, `localhost`, `*.localhost`, `0.0.0.0`, `::`, and IPv4-mapped
loopback), and a connection never goes to an address of this computer either, so a name
that resolves there can't chain forwarders into each other. The host's name is resolved
for each connection, so a changed address counts. Connections a forwarder couldn't pass
on are logged: a refused one (a stopped server) at debug level, any other failure as a
warning at most once a minute for each host and port, then at debug level, since
Minecraft's server list asks every few seconds.

Known gaps: a core reached at a loopback address through an SSH tunnel counts as this
computer, so its servers show `127.0.0.1:<server port>`; a server on this computer bound
to one specific address (`server-ip`) doesn't answer on 127.0.0.1; a core added by a
name that only resolves to this computer (a hosts-file alias) and that the scan doesn't
find here shows a forwarded address whose connections are refused; and a server whose
port changed is forwarded to the old port until the page fetches its list again.

## Mods

- Trust stays per server, tied to its certificate (`trusted_as`). A friend's server
  starts untrusted.
- For servers joined from the friend list, trust is also tied to the server's client view
  (its id; a client pack's ETag for a core older than milestone 3, `trusted_pack`): when
  the view changes, the launcher asks again before installing it, listing the mods it
  adds or changes. Whoever changed the server's files (the owner or another user of their
  core), nothing new runs without asking.
- Retiring a core clears trust in its servers.

## Launcher storage

- Person key: Keychain.
- Friend file `<data>/friend_list.json`: sealed with a key kept in the Keychain. It holds
  friends (key, names, pair secret, verified, pending, last state), pending links (`s`,
  `eA`, the mailbox secret), own cores and retired cores, and own state numbers. The
  friend graph isn't readable from the disk alone.
- Keychain items can be read by any program running as the same user (on Windows, DPAPI
  protects them with the user's sign-in). That's the boundary.
- **Who makes it.** Only the Launcher starts a friend list, when the person first
  chooses a name or makes or answers a friend link (with their Minecraft name, when they
  have a Microsoft account and chose none). Opening the Servers page, looking up
  a friend link (pasted, or opened from outside the Launcher), and the read-only control
  methods (`friend_list.list`, `links`) make no key and no file.
- **Changes.** Every change takes an operating system lock on `friend_list.lock` (the
  system lets go of it if the app dies), reads the file fresh, and writes it only if it
  changed, with the book's `generation` one higher. A missing file is never written
  anew: that would seal a list with keys the Keychain may no longer have. The Launcher
  runs file work and network calls on its background executor, on a copy of the list,
  so the window never waits for them and a refresh never holds up Play or Accept.
- **Retiring the identity.** The book is marked retired first (so nothing uses the
  identity again, even if a later step fails), the retired state goes to every friend,
  the book is emptied down to that mark (no friends, pair secrets or links left), then
  the person key is deleted from the Keychain. The emptied file stays, so the Host sees
  the retirement; the Launcher deletes it, and the file key, when the person starts a
  new identity.
- **Uninstalling on Windows** with "delete data" (or `/DELETEDATA`) also removes the
  `friend-identity` and `friend-list-key` credentials, when the deleted folder is the
  data folder the launcher really uses (not one named by
  `LODESTONE_LAUNCHER_DATA_DIR`).

## Service protocol (v2)

JSON over HTTPS. Binary values are lower-case hex. Sealed blobs are `nonce | ciphertext
| tag` (ChaCha20-Poly1305). Errors are `{"error", "message"}` as in v1. All `POST`/`PUT`
bodies are `application/json`. Rate limits are per client address.

### Pairing mailboxes (one Durable Object per code)

| Request | Auth | Body | Answer |
|---|---|---|---|
| `PUT /v2/pairs/<code>` | | `{"access": SHA-256(access), "card"}` | `201 {"secret", "expires_at"}`; `409 taken` |
| `GET /v2/pairs/<code>` | `Bearer <access>` | | `200 {"card"}` |
| `POST /v2/pairs/<code>/replies` | `Bearer <access>` | `{"reply"}` | `200 {"count"}`; `429 full` after 4 |
| `GET /v2/pairs/<code>/replies` | `Bearer <secret>` | | `200 {"replies": [...]}` |
| `DELETE /v2/pairs/<code>` | `Bearer <secret>` | | `200 {"ok": true}` |

`access` is 64 hex digits, `secret` 32. A mailbox lasts 24 hours. A card or reply is at
most 2 KiB (4096 hex digits).

### Slots (one Durable Object per slot id)

| Request | Auth | Body | Answer |
|---|---|---|---|
| `PUT /v2/slots/<id>` | `Bearer <write proof>` | `{"sealed"}` | `200 {"ok": true}`; `403` wrong proof |
| `GET /v2/slots/<id>` | | | `200 {"sealed"}`; `404` |
| `DELETE /v2/slots/<id>` | `Bearer <write proof>` | | `200 {"ok": true}` |

A slot keeps the SHA-256 of the first write's proof and lasts 21 days after its last
write (launchers write weekly while they run; a friend whose slot is gone keeps the last
state they read). A sealed state is at most 4 KiB (8192 hex digits). Reads are cached
at the edge for 30 seconds under the slot id; a write or delete clears its data center's
copy.

### Meeting

A core registers one **session** with all its records, and waits on one WebSocket.

| Request | Auth | Body | Answer |
|---|---|---|---|
| `PUT /v2/meet` | | `{"records": [{"lookup", "sealed"}]}` | `201 {"session", "secret", "expires_at"}` |
| `PUT /v2/meet/<session>` | `Bearer <secret>` | `{"records": [...]}` | `200 {"expires_at"}`: replaces the records |
| `GET /v2/meet/<session>/knocks` (WebSocket) | `Bearer <secret>` | | `{"knocks": [{"lookup", "sealed", "seen"}]}` per knock |
| `DELETE /v2/meet/<session>` | `Bearer <secret>` | | `200 {"ok": true}` |
| `POST /v2/lookups/<lookup>/knocks` | | `{"sealed"}` | `200 {"sealed": <record>}`; `404 not_found` |
| `HEAD /v2/lookups/<lookup>` | | | `200` publishing now, `404` otherwise |

- A session has at most 256 records; a sealed record or knock is at most 1 KiB.
- `seen` is the address the knock came from (`cf-connecting-ip`).
- A lookup id is held by one session; another session takes it only while the holder
  isn't live, and a session that couldn't take one tries again on its next update and
  every 2 minutes while it's live (a restarted core gets its ids back once its old
  session has gone quiet). A record is live while its session is (pinged within 2
  minutes, at most 24 hours old).
- Sessions use `ping`/`pong` and close codes 4000 (ended) as invites do.
- Session updates register only the lookups added and unregister only those dropped;
  each 16 changes cost one unit of a per-address budget (40 units a minute), so records
  can't be churned to burn Durable Object calls.
- Slot reads and presence checks need `X-Lodestone-Client: 1`, a header a web page
  elsewhere can't send without a CORS preflight (never answered), so pages can't spend a
  visitor's budget.
- Rate limits count an IPv4 address, or an IPv6 address's /64.
- Per address, a minute: 10 mailboxes or sessions made, 20 knocks, 60 presence checks,
  120 slot reads that miss the cache and 60 other requests. New slots: 20 an hour and
  100 a day per address (rewrites don't count).

## What this protects against

| Attack | What happens |
|---|---|
| The service pretends to be a friend's core | Refused: the friend accepts only the certificate in the friend's signed state. |
| The service pretends to be a friend joining | Refused: the hello is signed with the friend's key and tied to the TLS session. |
| The service, or a later leak of a link, reveals pair secrets | The pair secret comes from an X25519 exchange whose keys are deleted after pairing. |
| Someone uses the link before Ben | The mailbox takes up to 4 replies and Ana sees them all; comparing safety codes catches the rest. Whoever serves the link page could also see the link. |
| Whoever runs or breaks into the service puts a key in between two friends by Minecraft name | The service is trusted there. A key put in later shows as "Added a new computer" on the friend's row; one put in when they first pair isn't caught. Friends by link can compare safety codes. |
| A card or state is replayed elsewhere | Cards sign the link's hash; states sign the receiver's key; seals bind role and context. |
| A knock is replayed | Refused when more than 10 minutes from the core's clock, or once seen (ids are remembered for 25 minutes, longer than the window, also while the friend host stops and starts, but only while the core runs: just after a core restart a replay can open the knocker's addresses for 2 minutes, and the hello still needs the friend's key). Records carry their issue time. |
| A stolen core | Its owner retires it in a new state; friends drop it and clear mod trust. It never held pair secrets. |
| A stolen launcher key | A final retired state, signed with it, tells friends to drop it. Friends take a retired state whatever its number, so the thief can't block it with a state numbered higher; and they refuse states numbered more than a day ahead of when they were issued, or issued more than a day ahead of their clock, so the thief can't block the owner's later states for long either. |
| A friend takes another friend's name | Names are checked when a friend is added and again whenever a state renames them; the list flags both friends, and the Host shows each friend's safety code, or the Minecraft name they were added by. |
| A removed friend keeps trying | Their records stop, cores that got the new list refuse their key and forget their knocks, and cores don't answer anything without an accepted knock, not even QUIC's version negotiation or stateless resets. Someone sharing an address with a friend who knocked does get a handshake, but not past the hello. |
| Someone scans for cores | Nothing comes back from a core's friend port without an accepted knock: its datagrams never reach QUIC. |
| A friend floods a core | Per friend: 2 sprays and 2 knocks' addresses, 256 remembered knocks, 4 connections (counting those still in their handshake). Per connection: 10 seconds to say hello and for each stream's header, 8 headers read at once. The core probes only addresses someone else can be at, and takes at most 64 KiB and 16 knocks a message from the service. The service rate-limits per address. |
| The Launcher and the Host change the friend file at once | Every change reloads the file under an operating system lock first; state numbers never go back, and a slot written with an older state is written again with the newer one. |
| The friend file goes missing (retired, deleted, moved) | Changes stop; the file is never written again with old keys, and the Host never empties its core for it. |
| An agent using the control API ticks "Codes match" | `friend_list.verify` needs `"confirm": true`, only on the user's word that they compared codes aloud. |
| Name tricks | Names are cleaned and shown beside local nicknames; duplicates are flagged. |
| A friend claims someone else's Minecraft profile (to show their skin) | The profile is signed by the claimer's key but never presented as proof; the UI says the launcher claims it, and a UUID or Minecraft name matching another friend's is flagged like a name. Safety codes are the check. |

## What this doesn't protect against

- **IP addresses.** Friends see each other's addresses, as with invite links.
- **Who meets whom.** The service sees which addresses register and knock on which
  lookup ids. A core's ids all sit in one session, so they're linked across periods by
  that session and its address, and presence checks link a friend's address to a core.
  Slots link people too: when one address writes slot X and another reads it, the
  service can guess those two are friends, though not who they are. Our Worker logs none
  of this (invocation logs are off), but Cloudflare's platform sees request metadata.
- **Who served the page.** A friend link opened in a browser runs the service's page,
  which could read it. Compare safety codes, or paste links straight into the launcher.
- **Clocks.** A core or launcher whose clock is more than 10 minutes off can't meet its
  friends; it shows as a failed join, not as a clock problem yet.
- **Local reverse proxies and tunnels.** The friend list routes treat loopback as safe.
  A request that a reverse proxy on the same computer passes on with a header that says
  so (`Forwarded`, `X-Forwarded-For`, `X-Forwarded-Host`, `X-Forwarded-Proto`,
  `X-Real-IP`, `X-Client-IP`, `Cf-Connecting-Ip`, `True-Client-IP`, `Via` and a few
  more) isn't counted as loopback. A proxy that sends none of them, or a raw TCP tunnel
  (`ssh -L`, a TCP tunnel service), still looks like loopback. Don't expose the core's
  port to others through such a tunnel without HTTPS.
- **Windows file permissions.** The core's friend certificate and list are only as
  private as its data folder: fine in the user's profile, not in a folder others can read
  (as for the core's other secrets).
- **Offline cores.** A core that hasn't received a removal yet still accepts that
  friend, but only after an accepted knock, and the launcher shows it's pending.
- **A friend who turns bad** can join what you shared with them and sees your address.
  They can also list someone else's Minecraft name among their players, and sharing
  with them would whitelist it. The Host shows those names under the friend's box before
  you share.
- **Mojang sees whose skins you look at.** Fetching a friend's face asks Mojang's
  session server about their UUID from your address (once a day per friend at most).
- **Networks that can't punch through** still fail (`NoPath`).
- **A friend whose connection comes from an address not in their knock** gets no
  answer: the core lets in only the addresses the knock named. Some carrier-grade NATs
  give each destination another public address, and an IPv6 temporary address can
  change between the knock and the connection. The join fails as if no path was found.

## Code

- `crates/lodestone-connect/src/friend/`: `crypto` (keys, derivation, sealing, lookups,
  X25519), `pair` (links, cards, replies), `state` (states and slots), `meet` (records,
  knocks), `host` (the core's friend host), `gate` (its socket, which passes QUIC only
  the datagrams of addresses that may reach the core) and `join` (joining a friend's
  core). The service client's v2 calls are in `service.rs`.
- `services/connect`: the v2 routes.
- `core/src/connect/friends.rs`: the core certificate, the friend list, the friend host
  and the friend info routes; `core/src/handlers/connect.rs`: the owner-only routes.
- `launcher/crates/launcher-core/src/friend_list/`: the person key, the sealed friend
  file, pairing, states, presence and joining (`ops.rs`), and `core_sync.rs`, which
  puts the friend list on a core for the app with an owner session to it.
- Launcher: the Friends section of the Servers page, the friend deep link, and CLI
  commands. LAN worlds: `launcher-core/src/cores/lan_open.rs` (detecting),
  `launcher-core/src/friend_list/lan.rs` (the certificate, the state, the host) and
  `lodestone-launcher/src/servers/lan_share.rs`. Host: sharing an instance with chosen friends, and syncing its core.
- Magic localhost for every server: `launcher-core/src/cores/magic_localhost.rs` (the
  saved ports, the address a row shows, the forwarders) and
  `lodestone-launcher/src/servers/magic.rs` (opening them from `servers.json`, the
  rows' addresses, the port-in-use notice); the control API's `servers.list` returns
  `magic_address`, `magic_address_kind` and `magic_port_taken`.

The Launcher and the Host share one friend list: the file in the Launcher's data folder
and the Keychain items `friend-identity` and `friend-list-key` (account "Lodestone
Launcher"). The Host syncs its core whenever the list changes. When the data folder
isn't the default one (`LODESTONE_LAUNCHER_DATA_DIR`, tests, dev bundles), the items
are `friend-identity@<8 hex digits>` and so on, so development never makes or uses a
person's real identity.

Tests: `crates/lodestone-connect/tests/friends.rs` pairs, publishes and joins through an
in-process service (or the real Worker with `CONNECT_TEST_SERVICE`);
`services/connect/test/friends.test.js` checks the v2 routes;
`launcher/crates/launcher-core/tests/lan_worlds.rs` shares a fake LAN world between two
friend lists and exchanges bytes through the tunnel (in-process service, or
`CONNECT_TEST_SERVICE`); the core's
`connect::tests` check the owner-only routes and the friend info routes; and
launcher-core's `friend_list::tests` check the sealed file and, with
`CONNECT_TEST_SERVICE`, the whole flow between two people.

## Later

- A DHT fallback (BEP 44) for when the service is down.
- A relay through a mutual friend's core for networks that can't punch through.
- Friends asking to start a stopped server, as a permission per friend.

## Security review

The design was reviewed before building, and the code again after. The second review
found: one address could make the service churn Durable Object calls (now diffed and
budgeted, with IPv6 counted per /64); one friend could crowd others out of a core's
allowed addresses, replay memory or connections (now per friend); the Launcher and Host
could overwrite each other's changes to the friend file (now locked reload-modify-write);
the service-supplied `seen` address was trusted (no longer used); plus a replay-window
edge, missing invisible characters and look-alikes in names, secrets in `Debug` output,
friend links to any host over plain HTTP (now only the configured service), a record cap
mismatch, cross-site use of unauthenticated reads, forwarded requests counted as
loopback, and a missing "retire my identity". All are fixed or described above.

A third review, of the pull request as a whole, found these, all fixed or described
above.

In the service and the core: slots could fill storage for 90 days (now 21 days, with a
per-address budget for new slots); read limits allowed about a million Durable Object
calls a day per address (now smaller, with slot reads cached at the edge); any session
could take a live session's lookup ids (now only once the holder has gone quiet); a
friend host that failed to start during a sync was never tried again; an unreadable
friend certificate was silently replaced; restarting the friend host leaked a task; and
the loopback check knew few proxy headers.

In the protocol: anyone at an address a friend's knock named could hold every place for
connections that hadn't said hello (now counted per friend, with 10 seconds to say it);
quinn answered strangers with version negotiations and stateless resets (their datagrams
no longer reach it); published addresses were never collected again (now every 10
minutes); two joins at once from one friend cancelled each other (now 2 knocks per
friend); a check-then-insert race on the per-friend limit; knock memory lost when the
friend host restarted (now kept while the core runs); unbounded WebSocket messages from
the service; a game header with no deadline after its first byte; and sprays towards
loopback, broadcast and similar addresses.

In the clients: a missing or retired friend file could be written again with keys the
Keychain no longer had, and the Host could empty its core because the file was gone
(now changes stop, and only a retired identity empties a core); two apps could both
take over a stale lock file (now an operating system lock); a stolen key could
number a state so high that the owner's later states looked older (now refused past a
day ahead); a retired core came back on the next sync, and there was no way to give a
core a new certificate (now **Retire**, `friend-list retire-core`, and the Host's
"Retire certificate…"); test copies of the Host and dev bundles could use the real
identity or sync a test list into the real core; read-only control methods made keys;
`friend_list.verify` could be ticked by an agent without the user (now needs
`"confirm": true`, `--yes` in the CLI); the Launcher's window waited on file and network
work; and uninstalling on Windows left the friend credentials behind.

What the first review changed:

1. A malicious page server could stand in for either side at pairing → the link carries
   a hash of the sender's key, comparing safety codes is part of the flow, and friends
   stay "Not verified" until they do.
2. The pair secret had no forward secrecy and was copied to every core → X25519 at
   pairing (`aws-lc-rs`, already in both lockfiles); cores get only per-direction core
   secrets; friend routes need the owner and HTTPS or loopback.
3. Cores couldn't be retired, and a trusted pack updated silently → signed, versioned
   states with expiry; mod trust is tied to the pack for friends' servers.
4. Metadata → described plainly above; ids rotate at a different time for each pair.
5. A removed friend could still reach the core → QUIC only after an accepted knock.
6. Cards could be replayed → cards sign the link's hash; the pair secret comes from DH.
7. Sealing gaps → roles and contexts in keys and associated data, per-direction core
   secrets, random nonces, knock ids and times.
8. The accepting side switched on early; names could be spoofed → pending until the
   first state; names cleaned; nothing shared by default; several replies shown.
9. Removal didn't reach offline cores; keys couldn't be retired → versioned lists with
   retries and "pending"; retired states.
10. One friend could crowd out others → a spray per friend.
11. A 40-bit safety code could be ground → 80 bits.
12. Stream separation → its own ALPN and socket, hello first, auth on the connection,
    checks on every stream, no token, no 0-RTT.
13. Probe tags per knock, clock skew, Windows file permissions, and the friend file
    sealed on disk.
