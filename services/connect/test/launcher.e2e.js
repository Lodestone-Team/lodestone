// Two launchers against the local Worker: runs the launcher's own test
// `two_launchers_become_friends_and_pair` with two signed-in people. Not one of the
// `npm test` files, because it builds the launcher:
//
//   node --test test/launcher.e2e.js

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { join as path } from 'node:path';
import { join, s } from './people.js';

test('two launchers become friends, pair, and part', async () => {
  const people = [await join(), await join()];
  const cargo = spawn('cargo', ['test', '-p', 'lodestone-launcher', '--features', 'screenshot', '--lib', 'two_launchers_become_friends_and_pair', '--', '--nocapture'], {
    cwd: path(import.meta.dirname, '..', '..', '..', 'launcher'),
    stdio: 'inherit',
    env: {
      ...process.env,
      LODESTONE_CONNECT_SERVICE: s.base,
      ONLINE_TEST_PEOPLE: people.map((p) => `${p.uuid}:${p.token}`).join(','),
    },
  });
  assert.equal(await new Promise((resolve) => cargo.on('exit', resolve)), 0);
});
