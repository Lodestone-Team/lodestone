// People with Minecraft accounts, for the v3 tests: their certificates are signed by a
// stand-in for Mojang's key, which the local Worker is told.

import assert from 'node:assert/strict';
import { generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import { Socket, useServer } from './server.js';

export const rsa = () => generateKeyPairSync('rsa', { modulusLength: 2048 });
export const spki = (key) => key.export({ type: 'spki', format: 'der' });
const mojang = rsa();
export const s = useServer([
  '--var',
  `TEST_CERTIFICATE_KEY:${spki(mojang.publicKey).toString('base64')}`,
  ...(process.argv[1]?.endsWith('accounts-idle.test.js') ? ['--var', 'IDLE_MS:1000'] : []),
]);

/// Someone with a Minecraft account, and one computer of theirs.
export function person({ signer = mojang, lasts = 3600_000 } = {}) {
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

export const deviceKey = (computer) => spki(computer.publicKey).subarray(-32).toString('hex');

export async function challenge() {
  const response = await s.post('/v3/sign-in/challenge', {});
  assert.equal(response.status, 200);
  return (await response.json()).challenge;
}

export function signInBody(who, challenge, origin = s.base) {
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

export const signIn = async (who) => s.post('/v3/sign-in', signInBody(who, await challenge()));

/// Signs someone in: {uuid, token, call, live}.
export async function join(who = person()) {
  const { token } = await (await signIn(who)).json();
  const call = async (method, path, status = 200) => {
    const response = await fetch(`${s.base}/v3/${path}`, { method, headers: { authorization: `Bearer ${token}` } });
    const body = await response.json();
    assert.equal(response.status, status, JSON.stringify(body));
    return body;
  };
  return { uuid: who.uuid, who, token, call, live: () => new Socket(`${s.ws}/v3/live`, token) };
}

/// Two people who are friends.
export async function friends() {
  const [ana, ben] = [await join(), await join()];
  await ana.call('PUT', `friends/${ben.uuid}`);
  await ben.call('POST', `friends/${ana.uuid}/accept`);
  return [ana, ben];
}
