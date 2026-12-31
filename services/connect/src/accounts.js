// v3: Lodestone accounts. A person signs in with their Minecraft account, and each of
// their computers gets a session. README.md, "Protocol (v3): accounts", has the routes.
//
// The proof is the certificate Mojang gives every player for signed chat: Mojang's
// signature over the player's UUID and an RSA key, checked here against Mojang's bundled
// public keys. The launcher signs our challenge with that key. (The usual proof, asking
// Mojang's session server, can't work: Mojang refuses requests from Cloudflare.) No
// Microsoft or Minecraft token ever comes here.
//
// A certificate proves a UUID, not a name: names are never taken from a sign-in.

import { DurableObject } from 'cloudflare:workers';
import { allowed, bearer, error, isJson, json, random, rateLimited, readBody, sameSecret } from './common.js';
import { PLAYER_CERTIFICATE_KEYS } from './mojang-keys.js';

/// The largest friend list, and the most requests waiting to or from one person.
const MAX_FRIENDS = 200;
const MAX_SENT = 50;
const MAX_RECEIVED = 200;
const MAX_BLOCKED = 500;
/// The longest message one friend's launcher passes to another's.
const MAX_MESSAGE = 1000;
/// A computer's sockets at once: its Launcher and its Host, and an old one of each that
/// isn't noticed gone yet. One more replaces the one heard from longest ago.
const MAX_SOCKETS_PER_DEVICE = 4;
/// A socket that hasn't said "ping" for this long is gone. Clients say it every 90 s: 20
/// pings count as one request on the free plan, and Cloudflare drops connections that
/// are quiet for 100 s.
const IDLE_MS = 240_000;
/// Close codes: the session ended (sign in again), or a newer socket took this one's place.
const CLOSE_SIGNED_OUT = 4001;
const CLOSE_REPLACED = 4002;

const HEX = '0123456789abcdef';
const CHALLENGE_MS = 5 * 60 * 1000;
const SESSION_MS = 90 * 24 * 60 * 60 * 1000;
/// A person's computers signed in at once. One more signs out the one signed in longest ago.
const MAX_DEVICES = 20;
/// A challenge: 16 random bytes, when it ends (6 bytes, ms) and their HMAC, in hex.
const NONCE_LEN = 32;
const CHALLENGE_BODY_LEN = NONCE_LEN + 12;
const CHALLENGE_LEN = CHALLENGE_BODY_LEN + 64;
/// A session token: the computer's public key, then 32 random bytes, in hex.
const DEVICE_LEN = 64;
const TOKEN_LEN = DEVICE_LEN + 64;

const encoder = new TextEncoder();

const badBody = (message) => error(400, 'bad_body', message);
const signedOut = () => error(401, 'signed_out', 'Sign in again.');

/// Everyone's accounts and computers are in one object, so what happens to one person can
/// reach all their friends without asking an object per friend.
const hubOf = (env) => env.HUB.get(env.HUB.idFromName('hub'));

export async function routeV3(request, env, parts) {
  // The way back from a bad deploy (README.md, "Going back"): launchers keep the session
  // and try again later, and v1 and v2 aren't touched.
  if (env.ACCOUNTS_OFF === '1') return error(503, 'accounts_off', 'Lodestone accounts are off for now. Try again later.');
  const route = `${request.method} ${parts.slice(1).join('/')}`;

  if (route === 'POST sign-in/challenge') {
    if (!isJson(request)) return error(415, 'not_json', 'Send JSON (Content-Type: application/json).');
    if (!(await allowed(env.SIGN_IN_LIMIT, request))) return rateLimited('sign-ins');
    const { challenge, expiresAt } = await hubOf(env).challenge();
    return json(200, { challenge, expires_at: new Date(expiresAt).toISOString() });
  }

  if (route === 'POST sign-in') {
    if (!isJson(request)) return error(415, 'not_json', 'Send JSON (Content-Type: application/json).');
    if (!(await allowed(env.SIGN_IN_LIMIT, request))) return rateLimited('sign-ins');
    const signIn = readSignIn(await readBody(request));
    if (!signIn) return badBody('Send the certificate, the challenge, the computer\'s key and both signatures.');
    const problem = await checkSignIn(signIn, new URL(request.url).origin, certificateKeys(env));
    if (problem) return problem;
    const session = await hubOf(env).signIn(signIn.challenge, signIn.uuid, signIn.device);
    if (!session) return error(403, 'challenge_invalid', 'The challenge expired or was used. Ask for a new one.');
    return json(200, { account: signIn.uuid, token: session.token, expires_at: new Date(session.expiresAt).toISOString() });
  }

  // Everything else is for someone signed in.
  const token = bearer(request, TOKEN_LEN);
  if (!token) return signedOut();
  const hub = hubOf(env);

  if (route === 'GET live') {
    if ((request.headers.get('upgrade') || '').toLowerCase() !== 'websocket') {
      return error(426, 'websocket', 'Connect with a WebSocket.');
    }
    if (!(await allowed(env.ACCOUNT_LIMIT, request))) return rateLimited('requests');
    return hub.fetch(request);
  }

  const call = signedInCall(request.method, parts.slice(1));
  if (!call) return error(404, 'unknown', 'Unknown request.');
  if (!(await allowed(env.ACCOUNT_LIMIT, request))) return rateLimited('requests');
  let body;
  if (call.name === 'message') {
    try {
      body = JSON.parse(await readBody(request));
    } catch {}
    if (typeof body?.message !== 'string' || !body.message || body.message.length > MAX_MESSAGE) {
      return error(400, 'bad_body', `Send {"message"}, at most ${MAX_MESSAGE} characters.`);
    }
  }
  const result = await hub.call(token, call.name, call.other, body?.message);
  return result.error ? error(result.status, result.error, result.message) : json(200, result);
}

/// Which of the hub's `calls` a request with a session is, and the player it's about.
function signedInCall(method, [kind, other, action]) {
  const name = `${method} ${kind}`;
  if (other === undefined) {
    return { 'GET me': { name: 'me' }, 'GET friends': { name: 'friends' }, 'DELETE session': { name: 'signOut' }, 'DELETE account': { name: 'deleteAccount' } }[name] ?? null;
  }
  if (!isHex(other, 32)) return null;
  if (action === 'accept' && name === 'POST friends') return { name: 'accept', other };
  if (action === 'message' && name === 'POST friends') return { name: 'message', other };
  if (action !== undefined) return null;
  const about = { 'PUT friends': 'request', 'DELETE friends': 'remove', 'PUT blocked': 'block', 'DELETE blocked': 'unblock' }[name];
  return about ? { name: about, other } : null;
}

// ---------------------------------------------------------------------------
// Checking a sign-in

/// Mojang's keys. Only the tests, where loopback is allowed, can name another.
function certificateKeys(env) {
  return env.ALLOW_LOOPBACK === '1' && env.TEST_CERTIFICATE_KEY ? [env.TEST_CERTIFICATE_KEY] : PLAYER_CERTIFICATE_KEYS;
}

const isHex = (value, length) => typeof value === 'string' && value.length === length && /^[0-9a-f]+$/.test(value);

/// Standard base64 of 1 to `max` bytes, or null.
function base64(value, max) {
  if (typeof value !== 'string' || !value || value.length > Math.ceil(max / 3) * 4) return null;
  if (value.length % 4 || !/^[A-Za-z0-9+/]+={0,2}$/.test(value)) return null;
  return Uint8Array.from(atob(value), (c) => c.charCodeAt(0));
}

const fromHex = (text) => Uint8Array.from(text.match(/../g), (pair) => parseInt(pair, 16));
const toHex = (bytes) => Array.from(new Uint8Array(bytes), (b) => b.toString(16).padStart(2, '0')).join('');

function readSignIn(text) {
  let body;
  try {
    body = JSON.parse(text);
  } catch {
    return null;
  }
  const { uuid, certificate, challenge, signature, device, device_signature: deviceSignature } = body ?? {};
  const signIn = {
    uuid,
    challenge,
    device,
    expiresAt: certificate?.expires_at,
    publicKey: base64(certificate?.public_key, 1024),
    certificateSignature: base64(certificate?.signature, 512),
    signature: base64(signature, 512),
    deviceSignature: base64(deviceSignature, 64),
  };
  const ok =
    isHex(uuid, 32) &&
    isHex(challenge, CHALLENGE_LEN) &&
    isHex(device, DEVICE_LEN) &&
    Number.isSafeInteger(signIn.expiresAt) &&
    signIn.expiresAt > 0 &&
    signIn.publicKey &&
    signIn.certificateSignature &&
    signIn.signature &&
    signIn.deviceSignature;
  return ok ? signIn : null;
}

/// What both keys sign: this service's address (so another service can't pass our
/// challenge on and use the answer here), the challenge, the player and the computer.
export function signInMessage(origin, { challenge, uuid, device }) {
  return `lodestone-account-sign-in-v1\n${origin}\n${challenge}\n${uuid}\n${device}`;
}

/// What Mojang signs: the UUID (16 bytes), the expiry in ms (8 bytes, big-endian) and
/// the player's public key as SPKI.
function certifiedBytes({ uuid, expiresAt, publicKey }) {
  const out = new Uint8Array(24 + publicKey.length);
  out.set(fromHex(uuid));
  new DataView(out.buffer).setBigUint64(16, BigInt(expiresAt));
  out.set(publicKey, 24);
  return out;
}

async function verifyRsa(spki, hash, signature, bytes) {
  try {
    const key = await crypto.subtle.importKey('spki', spki, { name: 'RSASSA-PKCS1-v1_5', hash }, false, ['verify']);
    return await crypto.subtle.verify('RSASSA-PKCS1-v1_5', key, signature, bytes);
  } catch {
    return false; // not an RSA key
  }
}

/// The computer's own key signs too, so nobody can register someone else's. In the form
/// `PersonKey::sign` (crates/lodestone-connect) gives every signature.
async function verifyDevice({ device, deviceSignature }, message) {
  try {
    const key = await crypto.subtle.importKey('raw', fromHex(device), 'Ed25519', false, ['verify']);
    return await crypto.subtle.verify('Ed25519', key, deviceSignature, encoder.encode(`lodestone-friend-v1\0account sign-in\0${message}`));
  } catch {
    return false;
  }
}

/// The error to answer with, or null when everything holds.
async function checkSignIn(signIn, origin, keys) {
  if (signIn.expiresAt <= Date.now()) {
    return error(403, 'certificate_expired', "The player certificate has expired. Check this computer's clock, then try again.");
  }
  const certified = certifiedBytes(signIn);
  let certifiedByMojang = false;
  for (const key of keys) {
    // SHA-1 is what Mojang signs these with.
    certifiedByMojang ||= await verifyRsa(base64(key, 1024), 'SHA-1', signIn.certificateSignature, certified);
  }
  if (!certifiedByMojang) return error(403, 'certificate_invalid', "Mojang didn't sign this player certificate.");
  const message = signInMessage(origin, signIn);
  const signed =
    (await verifyRsa(signIn.publicKey, 'SHA-256', signIn.signature, encoder.encode(message))) && (await verifyDevice(signIn, message));
  return signed ? null : error(403, 'signature_invalid', "The sign-in isn't signed by the player's key and this computer's.");
}

const sha256 = async (text) => toHex(await crypto.subtle.digest('SHA-256', encoder.encode(text)));

// ---------------------------------------------------------------------------
// The hub

export class Hub extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.sql = ctx.storage.sql;
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS accounts (uuid TEXT PRIMARY KEY, created_at INTEGER NOT NULL) WITHOUT ROWID;
      CREATE TABLE IF NOT EXISTS devices (
        key TEXT PRIMARY KEY, account TEXT NOT NULL, token_hash TEXT NOT NULL,
        signed_in_at INTEGER NOT NULL, expires_at INTEGER NOT NULL
      ) WITHOUT ROWID;
      CREATE INDEX IF NOT EXISTS devices_by_account ON devices (account);
      -- One row for each side: 'friend', or a request 'sent' or 'received'.
      CREATE TABLE IF NOT EXISTS friends (
        account TEXT NOT NULL, other TEXT NOT NULL, state TEXT NOT NULL, since INTEGER NOT NULL,
        PRIMARY KEY (account, other)
      ) WITHOUT ROWID;
      CREATE TABLE IF NOT EXISTS blocked (
        account TEXT NOT NULL, other TEXT NOT NULL, PRIMARY KEY (account, other)
      ) WITHOUT ROWID;
      CREATE TABLE IF NOT EXISTS used_challenges (nonce TEXT PRIMARY KEY, expires_at INTEGER NOT NULL) WITHOUT ROWID;
    `);
    // Clients' keep-alive, answered without waking this object.
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair('ping', 'pong'));
    // Shorter only in the tests (wrangler dev --var IDLE_MS:...).
    this.idleMs = Number(env.IDLE_MS) || IDLE_MS;
  }

  /// The key challenges are signed with: only this object has it.
  async challengeKey() {
    let raw = await this.ctx.storage.get('challenge_key');
    if (!raw) {
      raw = crypto.getRandomValues(new Uint8Array(32));
      await this.ctx.storage.put('challenge_key', raw);
    }
    return crypto.subtle.importKey('raw', raw, { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);
  }

  async challengeMac(body) {
    return toHex(await crypto.subtle.sign('HMAC', await this.challengeKey(), encoder.encode(body)));
  }

  /// A new challenge. Nothing is stored until it's used, so asking costs no writes.
  async challenge() {
    const expiresAt = Date.now() + CHALLENGE_MS;
    const body = random(HEX, NONCE_LEN) + expiresAt.toString(16).padStart(12, '0');
    return { challenge: body + (await this.challengeMac(body)), expiresAt };
  }

  /// Uses up `challenge` and signs the computer in. The Worker checked the signatures.
  /// Null when the challenge isn't ours, is too old or was used.
  async signIn(challenge, account, device) {
    const body = challenge.slice(0, CHALLENGE_BODY_LEN);
    const nonce = body.slice(0, NONCE_LEN);
    const challengeEnds = parseInt(body.slice(NONCE_LEN), 16);
    if (!sameSecret(challenge.slice(CHALLENGE_BODY_LEN), await this.challengeMac(body))) return null;
    const token = device + random(HEX, 64);
    const tokenHash = await sha256(token);
    // From here on nothing waits, so two uses of one challenge can't both pass.
    const now = Date.now();
    if (challengeEnds <= now) return null;
    if (this.sql.exec('SELECT 1 FROM used_challenges WHERE nonce = ?', nonce).toArray().length) return null;
    const expiresAt = now + SESSION_MS;
    this.ctx.storage.transactionSync(() => {
      this.sql.exec('DELETE FROM used_challenges WHERE expires_at <= ?', now);
      this.sql.exec('INSERT INTO used_challenges VALUES (?, ?)', nonce, challengeEnds);
      this.sql.exec('INSERT OR IGNORE INTO accounts VALUES (?, ?)', account, now);
      this.sql.exec('INSERT OR REPLACE INTO devices VALUES (?, ?, ?, ?, ?)', device, account, tokenHash, now, expiresAt);
    });
    this.closeDevice(device);
    const oldest = this.rows(
      'SELECT key FROM devices WHERE account = ? AND key != ? ORDER BY signed_in_at DESC LIMIT -1 OFFSET ?',
      account,
      device,
      MAX_DEVICES - 1,
    );
    for (const { key } of oldest) this.forgetDevice(key);
    return { token, expiresAt };
  }

  /// The computer `token` is a session of, or null.
  async session(token) {
    const hash = await sha256(token);
    const [device] = this.sql.exec('SELECT * FROM devices WHERE key = ?', token.slice(0, DEVICE_LEN)).toArray();
    return device && device.expires_at > Date.now() && sameSecret(hash, device.token_hash) ? device : null;
  }

  rows(query, ...values) {
    return this.sql.exec(query, ...values).toArray();
  }

  /// Does `name`, one of `calls`, for whoever `token` is a session of.
  async call(token, name, other, message) {
    const device = await this.session(token);
    if (!device) return { status: 401, error: 'signed_out', message: 'Sign in again.' };
    if (other === device.account) return { status: 400, error: 'yourself', message: "That's you." };
    // Nothing in a call waits, so calls never see each other half done.
    return this.calls[name].call(this, device, other, message) ?? { ok: true };
  }

  calls = {
    me(device) {
      return { account: device.account, expires_at: new Date(device.expires_at).toISOString() };
    },

    signOut(device) {
      this.forgetDevice(device.key);
    },

    /// Forgets the person: their friends lose them, and nothing about them stays.
    deleteAccount({ account }) {
      const others = this.rows('SELECT other FROM friends WHERE account = ? UNION SELECT other FROM blocked WHERE account = ?', account, account);
      this.ctx.storage.transactionSync(() => {
        this.sql.exec('DELETE FROM friends WHERE account = ?', account);
        for (const { other } of others) this.sql.exec('DELETE FROM friends WHERE account = ? AND other = ?', other, account);
        this.sql.exec('DELETE FROM blocked WHERE account = ?', account);
        this.sql.exec('DELETE FROM accounts WHERE uuid = ?', account);
      });
      for (const { key } of this.rows('SELECT key FROM devices WHERE account = ?', account)) this.forgetDevice(key);
      for (const { other } of others) this.sendFriends(other);
    },

    friends({ account }) {
      return this.friendsOf(account);
    },

    /// Asks to be friends; or accepts, when the other already asked.
    request({ account }, other) {
      const mine = this.relation(account, other);
      if (mine === 'friend' || mine === 'sent') return this.friendsOf(account);
      if (this.isBlocked(account, other)) return { status: 409, error: 'blocked', message: 'You blocked this player. Unblock them first.' };
      const theirs = this.relation(other, account);
      if (mine === 'received' || theirs === 'sent') return this.befriend(account, other);
      if (!this.rows('SELECT 1 FROM accounts WHERE uuid = ?', other).length) {
        return { status: 404, error: 'no_account', message: "This player hasn't signed in to Lodestone yet." };
      }
      if (this.count(account, 'sent') >= MAX_SENT) return { status: 429, error: 'too_many_requests', message: 'Too many of your friend requests are waiting for an answer.' };
      // Someone they blocked isn't told so: the request just never reaches them.
      const hidden = this.isBlocked(other, account);
      if (!hidden && this.count(other, 'received') >= MAX_RECEIVED) return { status: 429, error: 'too_many_requests', message: 'This player has too many friend requests waiting.' };
      this.ctx.storage.transactionSync(() => {
        this.relate(account, other, 'sent');
        if (!hidden) this.relate(other, account, 'received');
      });
      this.sendFriends(account);
      if (!hidden) this.sendFriends(other);
      return this.friendsOf(account);
    },

    accept({ account }, other) {
      const mine = this.relation(account, other);
      if (mine === 'friend') return this.friendsOf(account);
      if (mine !== 'received') return { status: 404, error: 'no_request', message: 'This friend request is gone.' };
      return this.befriend(account, other);
    },

    /// Removes a friend, declines their request or takes one's own back.
    remove({ account }, other) {
      const [mine, theirs] = [this.relation(account, other), this.relation(other, account)];
      this.unrelate(account, other);
      if (mine) this.sendFriends(account);
      if (theirs) this.sendFriends(other);
      return this.friendsOf(account);
    },

    /// Passes a message to a friend's launchers, if any is open. Nothing is kept.
    message({ account }, other, message) {
      if (this.relation(account, other) !== 'friend') return { status: 404, error: 'not_friends', message: "You aren't friends." };
      this.send(other, { type: 'message', from: account, message });
      return { delivered: this.isOnline(other) };
    },

    block({ account }, other) {
      if (this.isBlocked(account, other)) return this.friendsOf(account);
      const [{ n }] = this.rows('SELECT COUNT(*) AS n FROM blocked WHERE account = ?', account);
      if (n >= MAX_BLOCKED) return { status: 429, error: 'too_many_blocked', message: 'You blocked too many players.' };
      const wereFriends = this.relation(account, other) === 'friend';
      this.ctx.storage.transactionSync(() => {
        this.sql.exec('INSERT INTO blocked VALUES (?, ?)', account, other);
        // A request of theirs stays on their side, so they can't tell.
        if (this.relation(other, account) === 'sent') this.sql.exec('DELETE FROM friends WHERE account = ? AND other = ?', account, other);
        else this.unrelate(account, other);
      });
      this.sendFriends(account);
      if (wereFriends) this.sendFriends(other);
      return this.friendsOf(account);
    },

    /// A request they made meanwhile shows up now, so both sides always have a row
    /// unless one blocked the other.
    unblock({ account }, other) {
      if (!this.isBlocked(account, other)) return this.friendsOf(account);
      this.ctx.storage.transactionSync(() => {
        this.sql.exec('DELETE FROM blocked WHERE account = ? AND other = ?', account, other);
        if (this.relation(other, account) === 'sent') this.relate(account, other, 'received');
      });
      this.sendFriends(account);
      return this.friendsOf(account);
    },
  };

  // Friends

  relation(account, other) {
    return this.rows('SELECT state FROM friends WHERE account = ? AND other = ?', account, other)[0]?.state ?? null;
  }

  relate(account, other, state) {
    this.sql.exec('INSERT OR REPLACE INTO friends VALUES (?, ?, ?, ?)', account, other, state, Date.now());
  }

  unrelate(account, other) {
    this.sql.exec('DELETE FROM friends WHERE account = ? AND other = ?', account, other);
    this.sql.exec('DELETE FROM friends WHERE account = ? AND other = ?', other, account);
  }

  isBlocked(account, other) {
    return this.rows('SELECT 1 FROM blocked WHERE account = ? AND other = ?', account, other).length > 0;
  }

  count(account, state) {
    return this.rows('SELECT COUNT(*) AS n FROM friends WHERE account = ? AND state = ?', account, state)[0].n;
  }

  befriend(account, other) {
    if (this.count(account, 'friend') >= MAX_FRIENDS) return { status: 429, error: 'too_many_friends', message: 'Your friend list is full.' };
    if (this.count(other, 'friend') >= MAX_FRIENDS) return { status: 429, error: 'too_many_friends', message: 'Their friend list is full.' };
    this.ctx.storage.transactionSync(() => {
      this.relate(account, other, 'friend');
      this.relate(other, account, 'friend');
    });
    this.sendFriends(account);
    this.sendFriends(other);
    return this.friendsOf(account);
  }

  /// Someone's whole list, as `GET /v3/friends` and the socket give it.
  friendsOf(account) {
    const list = { friends: [], received: [], sent: [], blocked: [] };
    for (const { other, state, since } of this.rows('SELECT other, state, since FROM friends WHERE account = ?', account)) {
      if (state === 'friend') list.friends.push({ uuid: other, since, online: this.isOnline(other) });
      else list[state].push({ uuid: other, since });
    }
    list.blocked = this.rows('SELECT other FROM blocked WHERE account = ?', account).map(({ other }) => other);
    return list;
  }

  // Live updates. Each socket is tagged with its account and its computer's key, and keeps
  // {account, device, connectedAt, expiresAt}, plus `gone` once this object let go of it (a
  // closing socket is still listed for a while).

  sockets(tag) {
    return this.ctx.getWebSockets(tag).filter((ws) => !ws.deserializeAttachment()?.gone);
  }

  isOnline(account) {
    return this.sockets(account).length > 0;
  }

  send(account, message) {
    const text = JSON.stringify(message);
    for (const ws of this.sockets(account)) {
      try {
        ws.send(text);
      } catch {}
    }
  }

  sendFriends(account) {
    if (this.isOnline(account)) this.send(account, { type: 'friends', ...this.friendsOf(account) });
  }

  /// Tells someone's friends that they came online or went offline.
  announce(account, online) {
    for (const { other } of this.rows("SELECT other FROM friends WHERE account = ? AND state = 'friend'", account)) {
      this.send(other, { type: 'presence', uuid: account, online });
    }
  }

  /// `GET /v3/live`: the whole list at once, then every change as it happens.
  async fetch(request) {
    const device = await this.session(bearer(request, TOKEN_LEN));
    if (!device) return signedOut();
    const { account, key } = device;
    const wasOnline = this.isOnline(account);
    const [client, server] = Object.values(new WebSocketPair());
    this.ctx.acceptWebSocket(server, [account, key]);
    server.serializeAttachment({ account, device: key, connectedAt: Date.now(), expiresAt: device.expires_at });
    const others = this.sockets(key).filter((ws) => ws !== server);
    if (others.length >= MAX_SOCKETS_PER_DEVICE) {
      this.letGo(others.reduce((a, b) => (this.lastHeard(a) <= this.lastHeard(b) ? a : b)), CLOSE_REPLACED, 'replaced');
    }
    server.send(JSON.stringify({ type: 'friends', ...this.friendsOf(account) }));
    if (!wasOnline) this.announce(account, true);
    if ((await this.ctx.storage.getAlarm()) === null) await this.ctx.storage.setAlarm(Date.now() + this.idleMs);
    return new Response(null, { status: 101, webSocket: client });
  }

  lastHeard(ws) {
    const ping = this.ctx.getWebSocketAutoResponseTimestamp(ws)?.getTime() ?? 0;
    return Math.max(ping, ws.deserializeAttachment()?.connectedAt ?? 0);
  }

  /// Closes a socket (or notes that it closed), and tells friends if it was the last.
  letGo(ws, code, reason) {
    const attachment = ws.deserializeAttachment();
    const first = attachment && !attachment.gone;
    if (first) ws.serializeAttachment({ ...attachment, gone: true });
    try {
      ws.close(code, reason);
    } catch {}
    if (first && !this.isOnline(attachment.account)) this.announce(attachment.account, false);
  }

  closeDevice(key) {
    for (const ws of this.sockets(key)) this.letGo(ws, CLOSE_SIGNED_OUT, 'signed out');
  }

  forgetDevice(key) {
    this.sql.exec('DELETE FROM devices WHERE key = ?', key);
    this.closeDevice(key);
  }

  /// One check for every socket, while there are any: lets go of the quiet ones (a
  /// computer that lost its network never closes its socket) and of ended sessions.
  async alarm() {
    const now = Date.now();
    for (const ws of this.sockets()) {
      if (ws.deserializeAttachment().expiresAt <= now) this.letGo(ws, CLOSE_SIGNED_OUT, 'signed out');
      else if (now - this.lastHeard(ws) >= this.idleMs) this.letGo(ws, 1001, 'quiet');
    }
    if (this.sockets().length) await this.ctx.storage.setAlarm(now + this.idleMs);
  }

  async webSocketMessage(ws) {
    // Only "ping" is expected, and that's answered without coming here.
    this.letGo(ws, 1003, 'only "ping" is expected');
  }

  async webSocketClose(ws, code) {
    this.letGo(ws, code === 1005 || code === 1006 ? 1000 : code, '');
  }

  async webSocketError(ws) {
    this.letGo(ws, 1011, '');
  }
}
