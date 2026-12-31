// v3, accounts: signing in with a player certificate, against `wrangler dev --local` with
// a stand-in for Mojang's key. Run with `npm test`.

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { generateKeyPairSync, randomBytes } from 'node:crypto';
import { challenge, friends, join, person, rsa, s, signIn, signInBody } from './people.js';
import { Socket, sleep } from './server.js';
import { PLAYER_CERTIFICATE_KEYS } from '../src/mojang-keys.js';

async function refused(response, status, code) {
  const body = await response.json();
  assert.deepEqual([response.status, body.error], [status, code]);
}

const uuids = (list) => list.map((f) => f.uuid);
const quiet = (socket) => assert.rejects(socket.next(300), /no message/);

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

// ---------------------------------------------------------------------------
// Friends

test('a request is sent, seen live, and accepted', async () => {
  const [ana, ben] = [await join(), await join()];
  const [a, b] = [ana.live(), ben.live()];
  assert.deepEqual(await a.nextJson(), { type: 'friends', friends: [], received: [], sent: [], blocked: [] });
  await b.nextJson();

  const sent = await ana.call('PUT', `friends/${ben.uuid}`);
  assert.deepEqual(uuids(sent.sent), [ben.uuid]);
  assert.deepEqual(uuids((await a.nextJson()).sent), [ben.uuid]);
  const heard = await b.nextJson();
  assert.deepEqual(uuids(heard.received), [ana.uuid]);
  // not friends yet: nothing about being online
  assert.equal('online' in heard.received[0], false);

  await ben.call('POST', `friends/${ana.uuid}/accept`);
  for (const [socket, other] of [[a, ben], [b, ana]]) {
    const { friends, received, sent } = await socket.nextJson();
    assert.deepEqual([friends.length, friends[0].uuid, friends[0].online, received, sent], [1, other.uuid, true, [], []]);
  }
  a.close();
  b.close();
});

test('two people who ask each other are friends', async () => {
  const [ana, ben] = [await join(), await join()];
  await ana.call('PUT', `friends/${ben.uuid}`);
  assert.deepEqual(uuids((await ben.call('PUT', `friends/${ana.uuid}`)).friends), [ana.uuid]);
  assert.deepEqual(uuids((await ana.call('GET', 'friends')).friends), [ben.uuid]);
});

test('requests can be declined, taken back, and only accepted by who got them', async () => {
  const [ana, ben] = [await join(), await join()];
  await ana.call('PUT', `friends/${ben.uuid}`);
  assert.equal((await ana.call('POST', `friends/${ben.uuid}/accept`, 404)).error, 'no_request');
  await ben.call('DELETE', `friends/${ana.uuid}`);
  assert.deepEqual((await ana.call('GET', 'friends')).sent, []);

  await ana.call('PUT', `friends/${ben.uuid}`);
  await ana.call('DELETE', `friends/${ben.uuid}`);
  assert.equal((await ben.call('POST', `friends/${ana.uuid}/accept`, 404)).error, 'no_request');
});

test("asking someone without an account, or oneself, is refused", async () => {
  const ana = await join();
  assert.equal((await ana.call('PUT', `friends/${randomBytes(16).toString('hex')}`, 404)).error, 'no_account');
  assert.equal((await ana.call('PUT', `friends/${ana.uuid}`, 400)).error, 'yourself');
  await ana.call('PUT', 'friends/nobody', 404);
});

test('friends see each other come online and go offline, once for all their sockets', async () => {
  const [ana, ben] = await friends();
  const a = ana.live();
  assert.equal((await a.nextJson()).friends[0].online, false);
  const b1 = ben.live();
  assert.deepEqual(await a.nextJson(), { type: 'presence', uuid: ben.uuid, online: true });
  await b1.nextJson();
  const b2 = ben.live();
  await b2.nextJson();
  b1.close();
  await quiet(a);
  b2.close();
  assert.deepEqual(await a.nextJson(), { type: 'presence', uuid: ben.uuid, online: false });
  a.close();
});

test('strangers and removed friends hear nothing', async () => {
  const [ana, ben] = await friends();
  const stranger = await join();
  await ana.call('DELETE', `friends/${ben.uuid}`);
  const [a, c] = [ana.live(), stranger.live()];
  assert.deepEqual((await a.nextJson()).friends, []);
  await c.nextJson();
  const b = ben.live();
  assert.deepEqual((await b.nextJson()).friends, []);
  await Promise.all([quiet(a), quiet(c)]);
  for (const socket of [a, b, c]) socket.close();
});

test("a blocked player loses the friendship, and can't tell from a request", async () => {
  const [ana, ben] = await friends();
  assert.deepEqual((await ana.call('PUT', `blocked/${ben.uuid}`)).blocked, [ben.uuid]);
  assert.deepEqual((await ben.call('GET', 'friends')).friends, []);
  const a = ana.live();
  await a.nextJson();
  assert.deepEqual(uuids((await ben.call('PUT', `friends/${ana.uuid}`)).sent), [ana.uuid]);
  await quiet(a);
  assert.deepEqual((await ana.call('GET', 'friends')).received, []);
  assert.equal((await ana.call('PUT', `friends/${ben.uuid}`, 409)).error, 'blocked');

  // unblocked: the request ben made meanwhile shows up
  assert.deepEqual(uuids((await ana.call('DELETE', `blocked/${ben.uuid}`)).received), [ben.uuid]);
  assert.deepEqual(uuids((await ana.call('POST', `friends/${ben.uuid}/accept`)).friends), [ben.uuid]);
  a.close();
});

test("blocking someone who asked leaves their request as it was for them", async () => {
  const [ana, ben] = [await join(), await join()];
  await ben.call('PUT', `friends/${ana.uuid}`);
  await ana.call('PUT', `blocked/${ben.uuid}`);
  assert.deepEqual((await ana.call('GET', 'friends')).received, []);
  assert.deepEqual(uuids((await ben.call('GET', 'friends')).sent), [ana.uuid]);
});

test('at most 50 requests wait for an answer', async () => {
  const ana = await join();
  const others = await Promise.all(Array.from({ length: 51 }, () => join()));
  for (const { uuid } of others.slice(0, 50)) await ana.call('PUT', `friends/${uuid}`);
  assert.equal((await ana.call('PUT', `friends/${others[50].uuid}`, 429)).error, 'too_many_requests');
});

test('signing out, or in again, closes the live socket', async () => {
  const [ana, ben] = await friends();
  const b = ben.live();
  await b.nextJson();
  const a = ana.live();
  await a.nextJson();
  await b.nextJson();
  const again = await join(ana.who);
  assert.equal((await b.nextJson()).online, false);
  const second = again.live();
  await second.nextJson();
  await again.call('DELETE', 'session');
  // both at once: wrangler dev takes 10 s to end a connection the Worker closed
  assert.deepEqual((await Promise.all([a.closed, second.closed])).map((c) => c.code), [4001, 4001]);
  b.close();
});

test('a fifth socket of a computer replaces the oldest, and only "ping" may be said', async () => {
  const ana = await join();
  const sockets = [];
  for (let i = 0; i < 5; i++) {
    sockets.push(ana.live());
    await sockets[i].nextJson();
    await sleep(5);
  }
  assert.equal((await sockets[0].closed).code, 4002);
  sockets[1].ws.send('ping');
  assert.equal(await sockets[1].next(), 'pong');
  sockets[1].ws.send('hello');
  assert.equal((await sockets[1].closed).code, 1003);
  for (const socket of sockets.slice(2)) socket.close();
});

test('a deleted account is gone, for its friends too', async () => {
  const [ana, ben] = await friends();
  const b = ben.live();
  await b.nextJson();
  await ana.call('DELETE', 'account');
  assert.deepEqual((await b.nextJson()).friends, []);
  await ana.call('GET', 'me', 401);
  assert.equal((await ben.call('PUT', `friends/${ana.uuid}`, 404)).error, 'no_account');
  b.close();
});

test('the live route needs a session and a WebSocket', async () => {
  const ana = await join();
  await ana.call('GET', 'live', 426);
  const refused = new Socket(`${s.ws}/v3/live`, '0'.repeat(128));
  await assert.rejects(refused.opened);
});

test('deleting an account also takes back what a blocked player asked', async () => {
  const [ana, ben] = [await join(), await join()];
  await ana.call('PUT', `blocked/${ben.uuid}`);
  await ben.call('PUT', `friends/${ana.uuid}`);
  await ana.call('DELETE', 'account');
  assert.deepEqual((await ben.call('GET', 'friends')).sent, []);
});

test("a message reaches a friend's open launchers, and nobody else's", async () => {
  const [ana, ben] = await friends();
  const eve = await join();
  const tell = (from, to, body) =>
    fetch(`${s.base}/v3/friends/${to.uuid}/message`, {
      method: 'POST',
      headers: { authorization: `Bearer ${from.token}`, 'content-type': 'application/json' },
      body: JSON.stringify(body),
    });
  assert.deepEqual(await (await tell(ana, ben, { message: 'hi' })).json(), { delivered: false });
  const b = ben.live();
  await b.nextJson();
  assert.equal((await tell(eve, ben, { message: 'hi' })).status, 404);
  for (const message of ['', 5, undefined, 'x'.repeat(1001)]) assert.equal((await tell(ana, ben, { message })).status, 400);
  assert.deepEqual(await (await tell(ana, ben, { message: 'hello' })).json(), { delivered: true });
  // the first message heard: the undelivered one wasn't kept
  assert.deepEqual(await b.nextJson(), { type: 'message', from: ana.uuid, message: 'hello' });
  b.close();
});
