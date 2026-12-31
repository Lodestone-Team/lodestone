# connect.lodestone.cc

Introduces a Lodestone host (the computer with the Minecraft server) to the friends
who open its invite, so the two can connect **directly**: UDP hole punching, then an
encrypted QUIC tunnel between them. This service only passes each side's candidate
addresses to the other. No game traffic flows through it, and it never holds a key.

It runs on Cloudflare Workers, one Durable Object per invite.

It also serves the friend list (v2, [below](#protocol-v2-friends)): a mailbox for
pairing two people's launchers, slots that carry each person's signed state to each
friend, and meeting sessions where a friend's launcher knocks on a core without a link.
Everything in v2 is sealed or hashed by the launchers and cores before it gets here.
The design is `launcher/docs/friends.md`.

## How an invite works

1. The host collects its candidate addresses (its local network address, IPv6, the
   public address STUN servers see, a router-forwarded port) and registers them:
   `POST /v1/invites`. It gets a short **code** and a **secret**.
2. The host shares an invite link:
   `https://connect.lodestone.cc/j/<code>#<certificate fingerprint>.<token>`.
   The part after `#` never reaches this service, so the service can neither pretend
   to be the host (the friend checks the fingerprint) nor join itself (the host
   checks the token). Opened in a browser, the link shows the [invite page](#the-invite-page).
   The prototype's form, `lhp2://connect.lodestone.cc/<code>#...`, names the same invite.
3. A friend opens the link and joins: `POST /v1/invites/<code>/joins` with its own
   candidates, and gets the host's back.
4. The host, waiting on a WebSocket (`GET /v1/invites/<code>/joins`), hears about
   the join at once and punches towards the friend's addresses; the friend punches
   towards the host's.

## Protocol (v1)

JSON over HTTPS. Bodies are sent as `Content-Type: application/json`. Errors are
`{"error": "<code>", "message": "<text>"}`.

| Request | Body / headers | Answer |
|---|---|---|
| `POST /v1/invites` | `{"candidates": [...], "keep"?: true}` | `201 {"code", "secret", "expires_at", "kept_until"?}` |
| `PUT /v1/invites/<code>` | `Authorization: Bearer <secret>`, `{"candidates": [...]}` | `200 {"code", "expires_at", "kept_until"?}` |
| `POST /v1/invites/<code>/joins` | `{"candidates": [...]}` | `200 {"host": [...]}` |
| `GET /v1/invites/<code>/joins?after=<n>` as a WebSocket | `Authorization: Bearer <secret>` | `101`, then `{"joins": [{"id", "candidates"}]}`: the joins after the `n`th at once, then each new join as it comes |
| `GET /v1/invites/<code>/joins?after=<n>` | `Authorization: Bearer <secret>` | `200 {"joins": [...]}` at once |
| `DELETE /v1/invites/<code>` | `Authorization: Bearer <secret>` | `200 {"ok": true}` |
| `GET /v1/health` | | `200 {"ok": true, "version": "1"}` |
| `GET /j/<code>` | | `200`, the invite page (HTML) |
| `GET /og/invite.png`, `/og/friend.png` | | `200`, the link pages' cards (PNG, 1200x630) |

On the WebSocket the host sends `ping` at least every 30 seconds and gets `pong`
(Cloudflare answers it without waking the invite's Durable Object, so a waiting invite
costs nothing). Anything else closes the socket. When the invite ends, the service
closes the socket with code 4000; when it is renewed, with code 4001 (connect again
with `after=0`).

### Stable links

An invite made with `"keep": true` keeps its code for its host after it ends, so a link
shared once keeps working whenever the host is sharing, across restarts:

- The answer has `kept_until`: the code stays the host's until then (30 days after the
  invite was last open). A new invite never gets a kept code.
- `PUT /v1/invites/<code>` with the secret renews the invite: new candidates, a new
  day, no joins yet (join ids start from 0 again), and the host's sockets close with
  4001. After the invite ended, it opens it again with the same code and secret.
  Without `keep`, an invite can be renewed only while it lasts.
- While a kept invite is closed, joins get `404 host_offline`.
- `DELETE` ends the invite and lets the code go.

The host renews about once a day, and after it opens again following a restart.

Candidates are 1 to 8 addresses: `a.b.c.d:port` or `[ipv6]:port`, written without
leading zeros. Unspecified, multicast, broadcast and IPv4-mapped IPv6 addresses and
port 0 are refused (`bad_candidates`).

Error codes: `bad_candidates` (400), `unauthorized` (401: no `Authorization`),
`forbidden` (403: wrong secret), `not_found` (404: no such invite, or it ended),
`host_offline` (404: a kept invite whose host isn't sharing right now),
`not_json` (415), `rate_limited` and `invite_full` (429), `internal` (500).

## Protocol (v2): friends

JSON over HTTPS, as v1: `POST`/`PUT` bodies are `application/json`, errors are
`{"error", "message"}`, and every answer is `cache-control: no-store`. Binary values are
lower-case hex, whole bytes; sealed blobs are `nonce | ciphertext | tag`, opaque here.

### Pairing mailboxes

One Durable Object (`Pair`) per code: 10 Crockford base32 characters, upper case, chosen
by the launcher that makes the friend link (`https://connect.lodestone.cc/f/<code>#...`).

| Request | Auth | Body | Answer |
|---|---|---|---|
| `PUT /v2/pairs/<code>` | | `{"access": SHA-256(access), "card"}` | `201 {"secret", "expires_at"}`; `409 taken` |
| `GET /v2/pairs/<code>` | `Bearer <access>` | | `200 {"card"}` |
| `POST /v2/pairs/<code>/replies` | `Bearer <access>` | `{"reply"}` | `200 {"count"}`; `429 full` after 4 |
| `GET /v2/pairs/<code>/replies` | `Bearer <secret>` | | `200 {"replies": [...]}`, in the order they came |
| `DELETE /v2/pairs/<code>` | `Bearer <secret>` | | `200 {"ok": true}` |

- `access` is 64 hex digits, known to whoever has the link. The mailbox keeps only
  `SHA-256(access)`: SHA-256 of the 64-digit hex text (UTF-8), sent at creation as 64
  hex digits. Later requests send the access itself; the service hashes it and compares
  the digests in constant time. The stored hash doesn't open the mailbox.
- `secret` (32 hex digits) is the owner's, for reading replies and deleting.
- A card or reply is at most 4096 hex digits (2 KiB). A mailbox takes 4 replies and is
  deleted 24 hours after it was made.

### Slots

One Durable Object (`Slot`) per slot id (32 hex digits).

| Request | Auth | Body | Answer |
|---|---|---|---|
| `PUT /v2/slots/<id>` | `Bearer <write proof>` | `{"sealed"}` | `200 {"ok": true}`; `403` wrong proof |
| `GET /v2/slots/<id>` | | | `200 {"sealed"}`; `404 not_found` |
| `DELETE /v2/slots/<id>` | `Bearer <write proof>` | | `200 {"ok": true}` |

The write proof is 64 hex digits. An empty slot keeps the SHA-256 of the first write's
proof (computed as for `access`), and later writes and deletes must bring the same proof
(trust on first write). A sealed state is at most 8192 hex digits (4 KiB). A slot is
deleted 21 days after its last write: launchers write a new state weekly while they run,
and a friend whose slot is gone keeps the last state they read.

A read is kept in Cloudflare's cache for 30 seconds, in the data center that served it,
under the slot id alone (no query or headers), so only someone who knows the id finds it.
States are numbered and readers keep the highest number, so a stale read only delays news
by 30 seconds. A write or delete clears that data center's copy.

### Meeting

A core registers one **session** (a `MeetSession` Durable Object) holding all its
records, and waits for knocks on one WebSocket. Each lookup id has a `Lookup` Durable
Object remembering the session that holds it.

| Request | Auth | Body | Answer |
|---|---|---|---|
| `PUT /v2/meet` | | `{"records": [{"lookup", "sealed"}]}` | `201 {"session", "secret", "expires_at"}` |
| `PUT /v2/meet/<session>` | `Bearer <secret>` | `{"records": [...]}` | `200 {"expires_at"}`: replaces the records |
| `GET /v2/meet/<session>/knocks` as a WebSocket | `Bearer <secret>` | | `101`, then `{"knocks": [{"lookup", "sealed", "seen"}]}` per knock |
| `DELETE /v2/meet/<session>` | `Bearer <secret>` | | `200 {"ok": true}` |
| `POST /v2/lookups/<lookup>/knocks` | | `{"sealed"}` | `200 {"sealed": <the lookup's record>}`; `404 not_found` |
| `HEAD /v2/lookups/<lookup>` | | | `200` publishing now, `404` not (no body) |

- `session`, `secret` and lookup ids are 32 hex digits. A session has at most 256
  records, each lookup once (a repeated one is refused, `400`); a sealed record or knock
  is at most 2048 hex digits (1 KiB).
- Making or replacing a session registers each of its lookups to it. A lookup is held
  by one session: another session takes it only while the holder isn't live (no socket
  heard from within 2 minutes), so registering someone else's lookup ids elsewhere can't
  cut their core off. A session that couldn't take a lookup tries again on its next
  replacement, and every 2 minutes while it's live, so a core that restarts gets its ids
  back once its old session has gone quiet. Lookups dropped by a replacement, or left when a
  session ends, are unregistered unless another session has taken them since.
- A lookup is **live** while its session is: a WebSocket on it heard from (connected or
  pinged) within 2 minutes, and the session under 24 hours old. A knock on a live lookup
  goes to the session's sockets, with `seen`, the address the knock came from
  (`cf-connecting-ip`; an IP address without a port), and is answered with the record.
  A knock on anything else is `404 not_found` and goes nowhere: knocks aren't queued.
- The WebSocket works as an invite's: `ping` every 30 seconds gets `pong` without waking
  the session, anything else closes the socket, at most 4 sockets (a fifth replaces the
  one heard from longest ago). A session ends when its core has been quiet for 2 minutes
  (no ping, no replacement), when it's deleted, or after 24 hours; its sockets close with
  4000.

Error codes, beyond v1's: `bad_body` (400: a field missing or malformed), `forbidden`
(403: wrong access, secret or write proof), `taken` (409), `too_large` (413),
`websocket` (426: the knocks route is a WebSocket only), `full` (429).

## Protocol (v3): accounts

A person signs in to a Lodestone account with their Minecraft account, once per computer.
JSON over HTTPS, as v1 and v2.

| Request | Auth | Body | Answer |
|---|---|---|---|
| `POST /v3/sign-in/challenge` | | `{}` | `200 {"challenge", "expires_at"}` |
| `POST /v3/sign-in` | | below | `200 {"account", "token", "expires_at"}` |
| `GET /v3/me` | `Bearer <token>` | | `200 {"account", "expires_at"}` |
| `DELETE /v3/session` | `Bearer <token>` | | `200 {"ok": true}` |
| `DELETE /v3/account` | `Bearer <token>` | | `200 {"ok": true}` |

An account is a Minecraft UUID (32 hex digits). The launcher proves it's the player's:

1. It asks Mojang for the player's certificate (`POST /player/certificates`, the key pair
   Minecraft signs chat with). Only Mojang sees the Minecraft token.
2. It asks this service for a challenge, which lasts 5 minutes and works once.
3. It signs `lodestone-account-sign-in-v1\n<service>\n<challenge>\n<uuid>\n<device>` with
   the player's key (RSA, PKCS#1 v1.5, SHA-256), and with this computer's key for the account
   (Ed25519, as `PersonKey::sign` does for `account sign-in`). `<service>` is this
   service's origin, such as `https://connect.lodestone.cc`.
4. It sends `{"uuid", "certificate": {"public_key", "expires_at", "signature"},
   "challenge", "signature", "device", "device_signature"}`: keys and signatures in
   base64, `expires_at` in milliseconds, `certificate.signature` Mojang's
   `publicKeySignatureV2`, and `device` that key's public half (64 hex digits).

The Worker checks Mojang's signature itself, with the keys in `src/mojang-keys.js`:
Mojang refuses requests from Cloudflare's network, so neither its session server nor its
key list can be asked from here. `node tools/mojang-keys.mjs --check`, run on a computer,
says whether Mojang changed them; if it did, new sign-ins fail until they're updated here.

**A certificate proves a UUID, not a name.** The service takes no names from a sign-in:
launchers look a name or UUID up at Mojang themselves.

A session lasts 90 days, or until its computer signs in again. An account has at most 20
computers; one more signs out the one signed in longest ago. The `Hub` Durable Object
(one for everyone) keeps accounts' UUIDs, computers' public keys and SHA-256 hashes of
session tokens. Per client address, a minute: 10 sign-in requests (`SIGN_IN_LIMIT`; a
sign-in is two) and 60 others (`ACCOUNT_LIMIT`).

Errors: `certificate_expired`, `certificate_invalid`, `signature_invalid`,
`challenge_invalid` (403), `signed_out` (401).

### Friends and live updates

Everything here needs a session, and names players by UUID (32 hex digits).

| Request | What it does |
|---|---|
| `GET /v3/friends` | The whole list |
| `PUT /v3/friends/<uuid>` | Asks to be friends; accepts if they already asked |
| `POST /v3/friends/<uuid>/accept` | Accepts their request |
| `DELETE /v3/friends/<uuid>` | Removes a friend, declines a request, or takes one back |
| `POST /v3/friends/<uuid>/message` | Passes `{"message"}` (at most 1000 characters) to a friend's open launchers: `{"delivered"}` |
| `PUT /v3/blocked/<uuid>`, `DELETE ...` | Blocks (which ends a friendship) or unblocks |
| `GET /v3/live` | A WebSocket with live updates |

Each but `message` answers `200` with the whole list: `{"friends": [{"uuid", "since", "online"}],
"received": [{"uuid", "since"}], "sent": [...], "blocked": ["<uuid>"]}`. The WebSocket
sends the same list with `"type": "friends"` when it opens and after each change, and
`{"type": "presence", "uuid", "online"}` when a friend comes online (their first socket)
or goes offline (their last). Only friends hear that.

Friends' launchers use messages (`{"type": "message", "from", "message"}` on the socket,
never stored) to pair for joining each other's servers, as a friend link would:
`launcher-core/src/account_pairing.rs`.

Clients send `ping` every 90 seconds and get `pong` without waking the object; a socket
quiet for 4 minutes is let go. Nothing else may be sent. Close codes: `4001` the session
ended (sign in again), `4002` a newer socket of this computer took its place (at most 4).

Limits: 200 friends, 50 requests sent and 200 received waiting, 500 blocked. A blocked
player isn't told: their request looks sent, and shows up if they're unblocked. Asking
someone without an account says so (`no_account`), so anyone signed in can learn whether a
UUID has one. Other errors: `yourself` (400), `no_request` (404), `blocked` (409),
`too_many_requests`, `too_many_friends`, `too_many_blocked` (429).

To try it with a real Minecraft account, run `npm run dev` here, then
`cargo run -p launcher-core --example account_sign_in` in `launcher/`.

## Limits

- **Per client address, a minute:** 10 invites, 30 joins, 60 other host requests
  (WebSocket connections, listings, deletes). Only requests with a JSON body or an
  `Authorization` header count, so a web page elsewhere can't use up a visitor's limits.
- **A client address** is an IPv4 address, or an IPv6 address's /64 (one home or server
  usually has a whole /64).
- **v2, per client address, a minute:** 10 mailboxes or sessions made
  (`FRIEND_CREATE_LIMIT`), 20 knocks (`KNOCK_LIMIT`; a join knocks up to 3 times), 60
  presence checks (`LOOKUP_LIMIT`), 120 slot reads that miss the cache
  (`SLOT_READ_LIMIT`), 60 other requests (`FRIEND_LIMIT`: mailbox reads and replies,
  slot writes and deletes, session updates, WebSockets and deletes), and 40 units of
  lookup registrations (`REGISTER_LIMIT`, one per 16 lookups a session adds or drops).
  A friend list refreshes every 5 minutes while it's shown: one slot read per friend,
  and one or two presence checks per friend's core.
- **New slots, per client address:** 20 an hour and 100 a day, counted by a `Quota`
  Durable Object per address (Cloudflare's rate limiters only count up to a minute).
  Rewriting a slot doesn't count. With slots lasting 21 days, one address can keep at
  most about 2,100 slots (about 17 MB) alive without rewriting them. A person makes one
  slot per friend, when they pair, or again after three weeks away.
- **Sessions** register only the lookups added and unregister only those dropped, so
  resending the same records costs no Durable Object calls, and churning them is
  budgeted.
- **Presence checks and slot reads** must carry `X-Lodestone-Client: 1` (else 400). A web
  page elsewhere can't send that header without a CORS preflight, which this service
  never answers, so it can't use up a visitor's limits.
- **v2 bodies:** 8 KiB for mailboxes, 16 KiB for slots, 4 KiB for knocks, 576 KiB for a
  session's records.
- **An invite** ends when its host has been quiet (no ping, no listing) for 2 minutes,
  when the host deletes it, or 24 hours after it was made (or last renewed). It takes
  at most 16 joins, a kept invite 64.
  A host has at most 4 WebSockets on it; a fifth replaces the one heard from longest ago.
- **Bodies** are at most 4 KiB.

## The invite page

`GET /j/<code>` answers the same small page for every valid code. Its script reads the
part after `#` in the browser and offers:

- **Open in Lodestone Launcher**: `lodestone://join?invite=<the whole link,
  percent-encoded>`. The launcher registers the `lodestone://` scheme and parses the
  invite (the `lodestone_connect` crate reads all three forms).
- **Copy invite link**, to paste into the launcher.
- **Download for macOS or Windows**, a link to the launcher's download page
  (`https://www.lodestone.cc/launcher/`), which offers that computer's installer from
  the newest version's release.

It loads nothing from anywhere else (a strict Content-Security-Policy allows only its
own script), sends no referrer, and never sends the part after `#` anywhere.

## The friend link page

`GET /f/<code>` is the same kind of page for friend links
(`https://connect.lodestone.cc/f/<code>#<key hash>.<link secret>`, 32 and 64 hex
digits). It says "You've been invited to be friends on Lodestone" (it can't know who
from), and offers **Open in Lodestone Launcher** (`lodestone://friend?link=<the whole
link, percent-encoded>`), **Copy link**, the download link, and a note that the link can be
pasted into Lodestone Launcher › Friends › Add friend. It has the same
Content-Security-Policy, with its own script's hash, and loads nothing from elsewhere.

### Link previews

Discord and other apps that read OpenGraph show a large image card when a link is
pasted. Both pages carry `og:title`, `og:description`, `og:image` (with its size, type
and alt text), `og:site_name`, `og:type`, `theme-color` (the embed's side colour) and
`twitter:card` = `summary_large_image`. The cards are `GET /og/invite.png` and
`GET /og/friend.png`, cached for a week. The crawler fetches them, not the page, so the
Content-Security-Policy is unchanged.

In Discord the pages show a richer card instead, from Discord's
[component embed](https://discord.com/developers/docs/link-previews/component-embeds):
a `<script id="discord:component-embed" type="application/json">` in `<head>` holding
a Container with the card image, a heading and a line on what the link does, and link
buttons to Lodestone Launcher's download page and lodestone.cc. The buttons can't open
the link itself, since its key is after the `#` and never reaches the service, so the
message's own link does that. Discord allows link buttons only, eight component types,
40 components and 3,000 bytes; `componentEmbed()` throws when the embed is over, and an
invalid one can leave Discord showing no preview, so test changes in Discord's
[Embed Debugger](https://discord.com/developers/embeds). Discord caches a preview for
about 30 minutes. Browsers never run a JSON script, so the CSP is unchanged.

Like the pages, the cards are the same for every code: they name no server and no
friend, because the service doesn't know which server an invite is for. They are made
by `python tools/make_og_images.py` (Pillow) from `og-src/cover.png` and the launcher's
Clash Grotesk font, which also writes `src/og-images.js`, the PNGs as base64 the Worker
serves. Change the text or art there and run it again.

## Privacy

The service stores, per invite and only while it lasts: the host's candidate
addresses, the friends' candidate addresses and the secret. For a kept code, the
secret stays (and nothing else) until the code runs out. It logs nothing about
invites or addresses: Workers' invocation logs (one per request) are off, and the
Worker logs only unexpected errors. The secret travels in a header, never the URL.

For v2 it stores, sealed or hashed so that it can't read or forge them: cards and
replies (for 24 hours), the SHA-256 of mailbox accesses and slot write proofs, sealed
states (21 days after their last write, and cached reads of them for 30 seconds),
sessions' sealed records (while they last), and, per address, how many slots it made in
the last hour and day. It can't read addresses, names or keys from any of these, and never sees a friend link's
part after `#`.

What it **can** see is who meets whom: which addresses register sessions holding which
lookup ids, and which addresses knock on or check the presence of which lookup ids. A
core's lookup ids sit in one session, so they're linked across periods by that session
and its address, and presence checks link a friend's address to a core. It also sees
which addresses read and write which slots and mailboxes. It keeps none of this beyond
what the tables above store (a knock's address goes to the core and is not stored), and
logs none of it; Cloudflare's platform still sees request metadata.

**v3 is readable**, unlike v2: the service stores which Minecraft UUIDs have an account,
their computers' public keys, and who is friends with, asked or blocked whom and since
when. It knows who is online while their launcher is connected, and keeps no history of
it. `DELETE /v3/account` removes all of it for one person.

## Development

```sh
npm install          # wrangler (pinned), with its workerd runtime
npm run dev          # the Worker locally on http://localhost:8787 (wrangler.jsonc)
npm test             # the tests, against a local Worker
```

Locally, loopback candidates are allowed (`ALLOW_LOOPBACK`) and the join, host and v2
limits are higher, so the tests fit in a minute. `test/idle.test.js` runs a second
local Worker with the idle time cut to 2 seconds (`--var IDLE_MS:2000`), for invites
and meeting sessions. `test/friends.test.js` covers v2 and the friend link page, and
`test/slots.test.js` the new-slot budget, with its own Worker (`--var SLOTS_PER_HOUR:3`).
`test/accounts.test.js` covers v3, with a stand-in for Mojang's key (`--var
TEST_CERTIFICATE_KEY:...`, read only where loopback is allowed), and
`test/accounts-idle.test.js` its idle sockets. `node --test test/launcher.e2e.js` (not part of
`npm test`: it builds the launcher) runs two launchers against it.
`wrangler.jsonc` notes the production value of each limit it raises.

To point the apps at another service (this local Worker, or a test deployment such
as `https://connect-dev.lodestone.cc`), set "Connect service (relay)" in Lodestone
Launcher's Settings › Developer, or in Lodestone Host's Settings › Updates ›
Developer (shown in developer and debug builds). The Host passes it to its core as
`LODESTONE_CONNECT_SERVICE` and restarts the core. Setting that variable yourself wins
over both settings. The value must be `https://…`, or `http://` to this computer only
(`http://127.0.0.1:8787`), with no path.

## Deploying

Deploys go to Cloudflare under the account that owns lodestone.cc, with the `cf` CLI
signed in to it (`cf auth whoami` shows which account):

```sh
npm ci                # cf refuses to deploy with a wrangler older than 4.163.0
npm test
node tools/mojang-keys.mjs --check
cf deploy --dry-run   # build and check, upload nothing
cf deploy
curl https://connect.lodestone.cc/v1/health
```

**The dev deployment** is connect-dev.lodestone.cc, a Worker of its own
(`lodestone-connect-dev`) with its own data. Add `--mode dev` to both `cf deploy`
commands to put a branch there. To use it, set a developer build's Settings › Developer ›
**Connect service (relay)** to `https://connect-dev.lodestone.cc`. Friends must use the same
one to find each other.

`cf deploy` reads `cloudflare.config.ts`; keep `wrangler.jsonc` (used by `npm run dev`
and the tests) in step with it. The Worker serves only `connect.lodestone.cc`: its
workers.dev address is off, since the account's workers.dev subdomain carries a
personal name.

### Going back

Every deploy that adds a Durable Object class is a point Cloudflare can't roll back past
(["Rollbacks"](https://developers.cloudflare.com/workers/versions-and-deployments/rollbacks/#bindings)),
and the first one with `/v3` adds `Hub`. So go forward instead:

- **Something is wrong with accounts:** add
  `ACCOUNTS_OFF: { type: "text", value: "1" }` to `env` in `cloudflare.config.ts` and
  deploy. `/v3` answers 503, signed-in launchers try again now and then, and invite links
  and friend links work as before. Friend lists and sessions are kept: take the line out
  and deploy to turn it on again.
- **Invite links or friend links broke:** deploy the older `src/` with the current
  `cloudflare.config.ts`, and an empty `Hub` in its `index.js`
  (`export class Hub extends DurableObject {}`), which keeps the accounts' data.

Never take `Hub` out of `exports`: that deletes everyone's friend lists.
