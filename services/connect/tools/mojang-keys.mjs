// Fetches the keys Mojang signs players' certificates with into src/mojang-keys.js, or
// with --check says whether that file still matches (exit code 1 if not). Run it from a
// computer, not a Worker: Mojang refuses requests from Cloudflare's network.

import { readFileSync, writeFileSync } from 'node:fs';
import { PLAYER_CERTIFICATE_KEYS } from '../src/mojang-keys.js';

const response = await fetch('https://api.minecraftservices.com/publickeys');
if (!response.ok) throw new Error(`Mojang answered ${response.status}`);
const keys = (await response.json()).playerCertificateKeys?.map((k) => k.publicKey);
if (!keys?.length || !keys.every((k) => /^[A-Za-z0-9+/]+=*$/.test(k))) throw new Error('Mojang sent no usable keys');

const same = JSON.stringify([...keys].sort()) === JSON.stringify([...PLAYER_CERTIFICATE_KEYS].sort());
if (same) {
  console.log("Mojang's keys are the ones in src/mojang-keys.js.");
} else if (process.argv.includes('--check')) {
  console.error('Mojang publishes other keys than src/mojang-keys.js.');
  process.exit(1);
} else {
  const file = new URL('../src/mojang-keys.js', import.meta.url);
  const text = readFileSync(file, 'utf8');
  const list = `export const PLAYER_CERTIFICATE_KEYS = [\n${keys.map((k) => `  '${k}',\n`).join('')}];\n`;
  writeFileSync(file, text.slice(0, text.indexOf('export const')) + list);
  console.log('Wrote src/mojang-keys.js.');
}
