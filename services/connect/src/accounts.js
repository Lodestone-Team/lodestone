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

  if (route === 'GET me' || route === 'DELETE session') {
    const token = bearer(request, TOKEN_LEN);
    if (!token) return signedOut();
    if (!(await allowed(env.ACCOUNT_LIMIT, request))) return rateLimited('requests');
    if (request.method === 'DELETE') {
      return (await hubOf(env).signOut(token)) ? json(200, { ok: true }) : signedOut();
    }
    const me = await hubOf(env).me(token);
    return me ? json(200, { account: me.account, expires_at: new Date(me.expiresAt).toISOString() }) : signedOut();
  }

  return error(404, 'unknown', 'Unknown request.');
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
      CREATE TABLE IF NOT EXISTS used_challenges (nonce TEXT PRIMARY KEY, expires_at INTEGER NOT NULL) WITHOUT ROWID;
    `);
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
      this.sql.exec(
        'DELETE FROM devices WHERE key IN (SELECT key FROM devices WHERE account = ? AND key != ? ORDER BY signed_in_at DESC LIMIT -1 OFFSET ?)',
        account,
        device,
        MAX_DEVICES - 1,
      );
    });
    return { token, expiresAt };
  }

  /// The computer `token` is a session of, or null.
  async session(token) {
    const hash = await sha256(token);
    const [device] = this.sql.exec('SELECT * FROM devices WHERE key = ?', token.slice(0, DEVICE_LEN)).toArray();
    return device && device.expires_at > Date.now() && sameSecret(hash, device.token_hash) ? device : null;
  }

  async me(token) {
    const device = await this.session(token);
    return device && { account: device.account, expiresAt: device.expires_at };
  }

  async signOut(token) {
    const device = await this.session(token);
    if (!device) return false;
    this.sql.exec('DELETE FROM devices WHERE key = ?', device.key);
    return true;
  }
}
