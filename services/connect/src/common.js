// What the versions of the protocol share: answers, bodies, secrets and rate limits.

export const SECRET_HEX_LEN = 32; // 128 bits
const MAX_BODY = 4 * 1024;
// How much of a body that's too large is read (and thrown away) before it's cut off.
const DRAIN_MAX = 1024 * 1024;

export function json(status, value) {
  return new Response(JSON.stringify(value), {
    status,
    headers: {
      'content-type': 'application/json',
      'cache-control': 'no-store',
      'x-content-type-options': 'nosniff',
    },
  });
}

export function error(status, code, message) {
  return json(status, { error: code, message });
}

/// The body as text, or null past `limit` bytes. Only `limit` bytes are ever kept.
///
/// A body that's too large is still read to its end (and thrown away) up to DRAIN_MAX,
/// so the answer goes out after the request: answering in the middle of a body breaks
/// the connection under some proxies (`wrangler dev`'s among them), which then answer
/// 500 instead, for this request or the next one on the connection. Past DRAIN_MAX it's
/// cut off. A stream that fails while being read counts as too large too.
export async function readBody(request, limit = MAX_BODY) {
  const declared = Number(request.headers.get('content-length') || 0);
  if (!request.body) return declared > limit ? null : '';
  if (declared > DRAIN_MAX) {
    await cancelQuietly(request.body);
    return null;
  }
  const reader = request.body.getReader();
  const chunks = [];
  let size = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.byteLength;
      if (size > DRAIN_MAX) {
        await cancelQuietly(reader);
        return null;
      }
      if (size <= limit) chunks.push(value);
    }
  } catch {
    return null;
  }
  if (size > limit || declared > limit) return null;
  const bytes = new Uint8Array(size);
  let at = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, at);
    at += chunk.byteLength;
  }
  return new TextDecoder().decode(bytes);
}

export async function cancelQuietly(stream) {
  try {
    await stream.cancel();
  } catch {}
}

/// Only JSON bodies, so a web page elsewhere can't send these from a visitor's browser
/// without a CORS preflight, which this service never answers.
export function isJson(request) {
  const type = (request.headers.get('content-type') || '').split(';')[0].trim().toLowerCase();
  return type === 'application/json';
}

export function random(alphabet, length) {
  // 256 is a multiple of both alphabets' lengths (32 and 16), so this is unbiased.
  const bytes = crypto.getRandomValues(new Uint8Array(length));
  return Array.from(bytes, (b) => alphabet[b % alphabet.length]).join('');
}

/// The Authorization header's secret: `length` lower-case hex digits (32, or 64 for v2's
/// access and write proofs), or null.
export function bearer(request, length = SECRET_HEX_LEN) {
  const header = request.headers.get('authorization') || '';
  const match = /^Bearer ([0-9a-f]+)$/.exec(header);
  return match && match[1].length === length ? match[1] : null;
}

export function sameSecret(given, secret) {
  if (typeof given !== 'string' || typeof secret !== 'string' || given.length !== secret.length) return false;
  const encoder = new TextEncoder();
  return crypto.subtle.timingSafeEqual(encoder.encode(given), encoder.encode(secret));
}

/// Cloudflare's rate limiter, keyed by the client's address. Missing in some local
/// setups, where everything passes. Ask it only after the checks a web page elsewhere
/// can't pass from a visitor's browser (JSON bodies, the Authorization header): else any
/// page could use up the visitor's limits, and stop them sharing or joining.
export async function allowed(limiter, request) {
  if (!limiter) return true;
  const { success } = await limiter.limit({ key: limitKey(request.headers.get('cf-connecting-ip')) });
  return success;
}

/// What the rate limiters count by: an IPv4 address, or an IPv6 address's /64 (one
/// home or server usually gets a whole /64, so counting each address would let one
/// computer have billions of budgets).
export function limitKey(ip) {
  if (!ip) return 'local';
  if (!ip.includes(':')) return ip;
  const halves = ip.toLowerCase().split('::');
  const head = halves[0] ? halves[0].split(':') : [];
  const tail = halves.length > 1 && halves[1] ? halves[1].split(':') : [];
  const groups = [...head, ...Array(Math.max(0, 8 - head.length - tail.length)).fill('0'), ...tail];
  return groups.slice(0, 4).map((g) => g.replace(/^0+(?=.)/, '')).join(':') + '::/64';
}

export const rateLimited = (what) => error(429, 'rate_limited', `Too many ${what} from this address. Wait a minute.`);
