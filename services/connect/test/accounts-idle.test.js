// v3: a computer that lost its network never closes its socket. With the idle time cut to
// 1 second, its friends hear that it went offline.

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { sleep } from './server.js';
import { friends, s } from './people.js';

test('a quiet socket is let go, and one that pings stays', async () => {
  const [ana, ben] = await friends();
  const a = ana.live();
  await a.nextJson();
  const pings = setInterval(() => a.ws.send('ping'), 300);
  try {
    const b = ben.live();
    await b.nextJson();
    const heard = [];
    for (;;) {
      const text = await a.next(6000);
      if (text !== 'pong') heard.push(JSON.parse(text));
      if (heard.length === 2) break;
    }
    assert.deepEqual(heard.map((m) => [m.type, m.uuid, m.online]), [['presence', ben.uuid, true], ['presence', ben.uuid, false]]);
    await sleep(1500);
    assert.equal(a.ws.readyState, WebSocket.OPEN);
  } finally {
    clearInterval(pings);
    a.close();
  }
});
