// connect.lodestone.cc on Cloudflare Workers, as `cf deploy` reads it. wrangler.jsonc
// says the same for `wrangler dev` (local development and the tests). See README.md.
//
// `--mode dev` is the dev deployment, connect-dev.lodestone.cc: a Worker of its own, with
// its own data and rate limits, for trying a branch from a developer build (README.md).
export default ({ mode }: { mode?: string }) => {
  if (mode !== undefined && mode !== "dev") throw new Error(`There's no mode "${mode}": leave it out, or use dev.`);
  const dev = mode === "dev";
  const name = dev ? "lodestone-connect-dev" : "lodestone-connect";
  // a rate limit's id is the account's: dev's are 2001 and up, as production's are 1001
  const limit = (id: number, perMinute: number) => ({
    type: "rate-limit" as const,
    namespace: String(dev ? id + 1000 : id),
    simple: { limit: perMinute, period: 60 as const },
  });
  return {
    worker: {
      name,
      entrypoint: "./src/index.js",
      compatibilityDate: "2026-10-01",
      // Only on lodestone.cc: the account's workers.dev address carries a personal name.
      workersDev: false,
      previewUrls: false,
      domains: [dev ? "connect-dev.lodestone.cc" : "connect.lodestone.cc"],
      env: {
        INVITES: { type: "durable-object", worker: name, exportName: "Invite" },
        // Per client address: making invites, joining them, and a host's other requests
        // (connecting to wait for joins, listing them, ending an invite).
        CREATE_LIMIT: limit(1001, 10),
        JOIN_LIMIT: limit(1002, 30),
        HOST_LIMIT: limit(1003, 60),
        // v2, the friend list: a pairing mailbox per code, a slot per slot id, a meeting
        // session per core, and a lookup per lookup id (the session that registered it).
        PAIRS: { type: "durable-object", worker: name, exportName: "Pair" },
        SLOTS: { type: "durable-object", worker: name, exportName: "Slot" },
        MEET_SESSIONS: { type: "durable-object", worker: name, exportName: "MeetSession" },
        LOOKUPS: { type: "durable-object", worker: name, exportName: "Lookup" },
        // New slots per client address, an hour and a day at a time (20 and 100, set in
        // src/index.js): Cloudflare's rate limiters only count up to a minute.
        QUOTAS: { type: "durable-object", worker: name, exportName: "Quota" },
        // Per client address, a minute: mailboxes and sessions made; knocks (a join knocks
        // up to 3 times); presence checks and slot reads (unauthenticated); and the other
        // v2 requests. A friend list refreshes every 5 minutes while it's shown, reading
        // one slot per friend and checking each friend's cores once or twice.
        FRIEND_CREATE_LIMIT: limit(1004, 10),
        KNOCK_LIMIT: limit(1005, 20),
        LOOKUP_LIMIT: limit(1006, 60),
        // Slot reads that miss Cloudflare's cache (a read is kept 30 seconds).
        SLOT_READ_LIMIT: limit(1008, 120),
        // Lookup registrations a session adds or drops, in units of 16 (so 640 a minute):
        // a core changes all its ids about once a day, and adds the next period's hourly.
        REGISTER_LIMIT: limit(1009, 40),
        FRIEND_LIMIT: limit(1007, 60),
        // v3, accounts: one object for everyone. Per client address, a minute: sign-ins
        // (two requests each), and requests with a session.
        HUB: { type: "durable-object", worker: name, exportName: "Hub" },
        SIGN_IN_LIMIT: limit(1010, 10),
        ACCOUNT_LIMIT: limit(1011, 60),
      },
      exports: {
        // SQLite-backed, which the Workers Free plan allows.
        Invite: { type: "durable-object", storage: "sqlite" },
        Pair: { type: "durable-object", storage: "sqlite" },
        Slot: { type: "durable-object", storage: "sqlite" },
        MeetSession: { type: "durable-object", storage: "sqlite" },
        Lookup: { type: "durable-object", storage: "sqlite" },
        Quota: { type: "durable-object", storage: "sqlite" },
        Hub: { type: "durable-object", storage: "sqlite" },
      },
      // The Worker's own error logs only. Invocation logs (one per request) are off: they
      // would keep invite codes, lookup ids and players' addresses.
      observability: { enabled: true, logs: { enabled: true, invocationLogs: false }, traces: { enabled: false } },
    },
  };
};
