#!/bin/sh
# Makes certificate.json, a player certificate as Mojang's POST /player/certificates
# answers it, for the UUID and expiry below, and mojang-key.txt, the key that signed it
# (base64 SPKI), which stands in for Mojang's. The private key inside is only for tests.
set -eu
cd "$(dirname "$0")"
node - <<'JS'
const { generateKeyPairSync, sign } = require('node:crypto');
const { writeFileSync } = require('node:fs');
const uuid = '069a79f444e94726a5befca90e38aaf5';
const expiresAt = '2100-01-01T00:00:00.123456Z';
const rsa = () => generateKeyPairSync('rsa', { modulusLength: 2048 });
const mojang = rsa();
const player = rsa();
const spki = player.publicKey.export({ type: 'spki', format: 'der' });
const expiry = Buffer.alloc(8);
expiry.writeBigUInt64BE(BigInt(Date.parse(expiresAt)));
const signed = sign('sha1', Buffer.concat([Buffer.from(uuid, 'hex'), expiry, spki]), mojang.privateKey);
// Mojang labels PKCS#8 and SPKI keys this way.
const pem = (label, der) => `-----BEGIN RSA ${label} KEY-----\n${der.toString('base64').replace(/.{76}/g, '$&\n')}\n-----END RSA ${label} KEY-----\n`;
const certificate = {
  keyPair: {
    privateKey: pem('PRIVATE', player.privateKey.export({ type: 'pkcs8', format: 'der' })),
    publicKey: pem('PUBLIC', spki),
  },
  publicKeySignature: signed.toString('base64'),
  publicKeySignatureV2: signed.toString('base64'),
  expiresAt,
  refreshedAfter: expiresAt,
};
writeFileSync('certificate.json', JSON.stringify(certificate, null, 2) + '\n');
writeFileSync('mojang-key.txt', mojang.publicKey.export({ type: 'spki', format: 'der' }).toString('base64') + '\n');
JS
