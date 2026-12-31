// ACCOUNTS_OFF, the way back from a bad deploy: /v3 is off, everything else works.

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { useServer } from './server.js';

const s = useServer(['--var', 'ACCOUNTS_OFF:1']);

test('with accounts off, /v3 says so and invites still work', async () => {
  for (const response of [
    await s.post('/v3/sign-in/challenge', {}),
    await s.get('/v3/friends', 'a'.repeat(64)),
    await s.get('/v3/live', 'a'.repeat(64)),
  ]) {
    assert.equal(response.status, 503);
    assert.equal((await response.json()).error, 'accounts_off');
  }
  await s.create();
});
