// v3, accounts: signing in with a player certificate, against `wrangler dev --local` with
// a stand-in for Mojang's key. Run with `npm test`.

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import { useServer } from './server.js';
import { PLAYER_CERTIFICATE_KEYS } from '../src/mojang-keys.js';

const rsa = () => generateKeyPairSync('rsa', { modulusLength: 2048 });
const spki = (key) => key.export({ type: 'spki', format: 'der' });
const mojang = rsa();
const s = useServer(['--var', `TEST_CERTIFICATE_KEY:${spki(mojang.publicKey).toString('base64')}`]);

/// Someone with a Minecraft account, and one computer of theirs.
function person({ signer = mojang, lasts = 3600_000 } = {}) {
  const uuid = randomBytes(16).toString('hex');
  const chat = rsa();
  const expiresAt = Date.now() + lasts;
  const publicKey = spki(chat.publicKey);
  const expiry = Buffer.alloc(8);
  expiry.writeBigUInt64BE(BigInt(expiresAt));
  const signature = sign('sha1', Buffer.concat([Buffer.from(uuid, 'hex'), expiry, publicKey]), signer.privateKey);
  return {
    uuid,
    chat,
    computer: generateKeyPairSync('ed25519'),
    certificate: { public_key: publicKey.toString('base64'), expires_at: expiresAt, signature: signature.toString('base64') },
  };
}

const deviceKey = (computer) => spki(computer.publicKey).subarray(-32).toString('hex');

async function challenge() {
  const response = await s.post('/v3/sign-in/challenge', {});
  assert.equal(response.status, 200);
  return (await response.json()).challenge;
}

function signInBody(who, challenge, origin = s.base) {
  const device = deviceKey(who.computer);
  const message = `lodestone-account-sign-in-v1\n${origin}\n${challenge}\n${who.uuid}\n${device}`;
  return {
    uuid: who.uuid,
    certificate: who.certificate,
    challenge,
    signature: sign('sha256', Buffer.from(message), who.chat.privateKey).toString('base64'),
    device,
    device_signature: sign(null, Buffer.from(`lodestone-friend-v1\0account sign-in\0${message}`), who.computer.privateKey).toString('base64'),
  };
}

const signIn = async (who) => s.post('/v3/sign-in', signInBody(who, await challenge()));

async function refused(response, status, code) {
  const body = await response.json();
  assert.deepEqual([response.status, body.error], [status, code]);
}

test('a player signs in, is known by their session, and signs out', async () => {
  const ana = person();
  const response = await signIn(ana);
  assert.equal(response.status, 200);
  const { account, token } = await response.json();
  assert.equal(account, ana.uuid);

  const me = await s.get('/v3/me', token);
  assert.equal(me.status, 200);
  assert.equal((await me.json()).account, ana.uuid);

  const out = () => fetch(`${s.base}/v3/session`, { method: 'DELETE', headers: { authorization: `Bearer ${token}` } });
  assert.equal((await out()).status, 200);
  await refused(await out(), 401, 'signed_out');
  await refused(await s.get('/v3/me', token), 401, 'signed_out');
});

test('two computers are signed in to one account at once', async () => {
  const ana = person();
  const first = await (await signIn(ana)).json();
  const second = await (await signIn({ ...ana, computer: generateKeyPairSync('ed25519') })).json();
  for (const { token } of [first, second]) assert.equal((await (await s.get('/v3/me', token)).json()).account, ana.uuid);
});

test('signing in again on a computer replaces its session', async () => {
  const ana = person();
  const first = await (await signIn(ana)).json();
  assert.equal((await signIn(ana)).status, 200);
  await refused(await s.get('/v3/me', first.token), 401, 'signed_out');
});

test('a 21st computer signs out the one signed in longest ago', async () => {
  const ana = person();
  const tokens = [];
  for (let i = 0; i < 21; i++) tokens.push((await (await signIn({ ...ana, computer: generateKeyPairSync('ed25519') })).json()).token);
  await refused(await s.get('/v3/me', tokens[0]), 401, 'signed_out');
  assert.equal((await s.get('/v3/me', tokens[1])).status, 200);
  assert.equal((await s.get('/v3/me', tokens[20])).status, 200);
});

test('a challenge works once, also when used twice at the same moment', async () => {
  const body = signInBody(person(), await challenge());
  const statuses = (await Promise.all([1, 2, 3].map(() => s.post('/v3/sign-in', body)))).map((r) => r.status).sort();
  assert.deepEqual(statuses, [200, 403, 403]);
});

test('a challenge that was made up or changed is refused', async () => {
  const real = await challenge();
  const later = real.slice(0, 32) + 'ffffffffffff' + real.slice(44);
  for (const fake of [randomBytes(54).toString('hex'), later]) {
    await refused(await s.post('/v3/sign-in', signInBody(person(), fake)), 403, 'challenge_invalid');
  }
});

test('only a certificate Mojang signed, for that player, key and time, is taken', async () => {
  await refused(await signIn(person({ signer: rsa() })), 403, 'certificate_invalid');
  await refused(await signIn(person({ lasts: -1000 })), 403, 'certificate_expired');
  // someone else's UUID with one's own certificate
  await refused(await signIn({ ...person(), uuid: person().uuid }), 403, 'certificate_invalid');
  // a certificate made to last longer
  const longer = person();
  longer.certificate.expires_at += 1;
  await refused(await signIn(longer), 403, 'certificate_invalid');
  // another player's certificate, which anyone who chatted with them has, but not its key
  await refused(await signIn({ ...person(), chat: rsa() }), 403, 'signature_invalid');
});

test("the signatures are for this service, challenge and computer only", async () => {
  await refused(await s.post('/v3/sign-in', signInBody(person(), await challenge(), 'https://evil.example')), 403, 'signature_invalid');

  const other = signInBody(person(), await challenge());
  await refused(await s.post('/v3/sign-in', { ...other, challenge: await challenge() }), 403, 'signature_invalid');

  // registering a computer whose key one doesn't have
  const ana = person();
  const theirs = generateKeyPairSync('ed25519');
  const body = signInBody({ ...ana, computer: { publicKey: theirs.publicKey, privateKey: ana.computer.privateKey } }, await challenge());
  await refused(await s.post('/v3/sign-in', body), 403, 'signature_invalid');
});

test('malformed sign-ins are refused', async () => {
  const good = signInBody(person(), await challenge());
  const bad = [
    'not json',
    'null',
    '[]',
    {},
    { ...good, uuid: good.uuid.toUpperCase().replace(/^./, 'G') },
    { ...good, certificate: null },
    { ...good, certificate: { ...good.certificate, expires_at: '1' } },
    { ...good, certificate: { ...good.certificate, public_key: '!!!!' } },
    { ...good, signature: '' },
    { ...good, device: 'ab' },
    { ...good, challenge: good.challenge + '00' },
  ];
  for (const body of bad) await refused(await s.post('/v3/sign-in', body), 400, 'bad_body');
  await refused(await s.post('/v3/sign-in', good, { 'content-type': 'text/plain' }), 415, 'not_json');
  // a certificate's key that isn't one: Mojang never signed it
  await refused(await s.post('/v3/sign-in', { ...good, certificate: { ...good.certificate, public_key: 'AAAA' } }), 403, 'certificate_invalid');
});

test("a session token is needed, whole", async () => {
  await refused(await s.get('/v3/me'), 401, 'signed_out');
  const { token } = await (await signIn(person())).json();
  await refused(await s.get('/v3/me', token.slice(0, 64) + '0'.repeat(64)), 401, 'signed_out');
});

test("Mojang's bundled keys are RSA keys", async () => {
  assert.ok(PLAYER_CERTIFICATE_KEYS.length >= 1);
  for (const key of PLAYER_CERTIFICATE_KEYS) {
    await crypto.subtle.importKey('spki', Buffer.from(key, 'base64'), { name: 'RSASSA-PKCS1-v1_5', hash: 'SHA-1' }, false, ['verify']);
  }
});
