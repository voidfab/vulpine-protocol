# reach-web-push.v1 — a gateway tells a browser with no link that a reply is held for it: one push with no body


- Status: **experimental; both sides are built, and both are off by default**. Vigil registers when its
  Session → Notify switch is on. `experimental` is its label in the API catalog. Decided in
.
- Scope: how a browser registers a push subscription with a gateway, the one request the gateway sends the browser's
  push service, what the gateway keeps, and what a client does to get the reply back. What the page's service worker
  shows is the page's.
- Off by default. A gateway sends Web Push only with `[reach.wake] web_push = true`.

## What it is for

A phone with no link is woken through Apple (the direct sender, or the
[hosted relay](reach-wake-relay.v1.md)). A browser has no such token. It has a **push subscription**: an endpoint
URL at the browser vendor's push service. This contract lets a gateway use it, so a reply that finished after the
tab went to sleep is not lost without a word.

## The registration

Both frames are protocol 5 ([frontend.v5](frontend.v5.md)), behind the hello feature `web_push`: the gateway offers
it, the client declares it.

1. At session start the gateway sends `web_push_key {key}` to a client that declared `web_push`, while its Web Push
   is on. `key` is the gateway's public key: an uncompressed P-256 point, base64url, 87 characters. No event means
   Web Push is off at this gateway.
2. The browser subscribes at its push service with that key as `applicationServerKey`.
3. The browser sends `wake_token {kind: "webpush", token: <the subscription's endpoint URL>}`. `token: null` clears
   it.

The gateway keeps the endpoint for the session's owner, in memory only: a gateway restart forgets it, and the
browser registers again on its next link. One endpoint is one browser: an owner that held the same endpoint before
gives it up. At most 16 owners hold one.

The gateway never receives the subscription's `p256dh` and `auth` values. They exist to encrypt a payload, and this
contract sends none.

Refusals are closed words in the `wake_token` trace row, never an error frame:

| word | meaning |
|---|---|
| `not_declared` | the hello did not declare `web_push` |
| `web_push_off` | `[reach.wake] web_push` is off, or its key is not usable |
| `bad_token` | not a URL, not `https` on port 443, carries credentials or a fragment, or longer than 2,048 characters |
| `host_not_allowed` | the endpoint is not on a push service this gateway allows |
| `store_full` | 16 other owners already hold a subscription |

## Getting the reply back

The gateway keeps a reply only for a client whose hello declared `resume_playback`, and pushes only for a reply it
keeps. So a client that registers a subscription declares three features, not one: `web_push`, `resume_playback`
and `playback_received`.

- When a reply's audio arrived whole (`turn_audio_completed`), the client sends `playback_received {turn_id,
  next_seq}`. The gateway then keeps nothing of it, and a link that drops afterwards sends no push.
- When the link dropped mid-reply and the client returns as the same owner, it sends `resume_playback {turn_id,
  next_seq}` before `start_session`. The gateway answers with the rest of the reply's audio and `playback_resumed`,
  or with `playback_resume_refused` and its reason (`ring_expired` after 30 seconds).

`libs/gateway/gateway-client-ts` does both for a skin that sets `webPush` and `resumeReplies`.

## Where a push may go

An endpoint is a URL a client names. The gateway posts only to these hosts and to names under them:

- `fcm.googleapis.com` (Chrome, Edge and other Chromium browsers)
- `updates.push.services.mozilla.com` (Firefox)
- `push.apple.com` (Safari)
- `notify.windows.com` (Windows)

`[reach.wake] web_push_hosts` adds hosts, for a browser that uses another push service. Nothing else is ever
contacted, so a client cannot aim the gateway at an address inside the home network.

## The push

When a session ends with a reply still held for its owner (the same rule that wakes a phone: the owner can be
resumed, the reply was not cut, and its window is open), the gateway sends the owner's endpoint one request, once
per reply and at most once in 5 seconds:

```
POST <endpoint>
authorization: vapid t=<token>, k=<the gateway's public key>
ttl: 30
urgency: high
```

- **No body.** No words, no id, no label. The browser's service worker learns only that this gateway has something
  held.
- **`ttl: 30`**: the push service may keep the push for 30 seconds, the time the gateway keeps the reply.
- **The token** is an ES256 JWT (RFC 8292): `aud` is the push service's origin, `exp` is 12 hours ahead, and `sub`
  is `[reach.wake] web_push_contact` when it is set.

The push service's answer maps to closed words. `201`, `200` and `202` are success.

| answer | word | effect |
|---|---|---|
| `404`, `410` | `token_inactive` | the subscription is gone: the gateway forgets it, unless it was registered under a minute ago |
| `401`, `403` | `provider_token_rejected` | the push service rejects the gateway's token or key |
| `413` | `payload_rejected` | |
| `429` | `too_many_requests` | |
| other `4xx` | `bad_request` | |
| `5xx` | `service_unavailable` | |
| no answer in 5 seconds | `timed_out` | |

A "gone" answer in a subscription's first minute is not believed. Chrome's push service answered `410` for a
subscription made seconds earlier and took the next push (3 of about 16 fresh subscriptions, 2026-11-18).

## The gateway's key

One P-256 key per gateway, made the first time the gateway starts with Web Push on, kept in `web-push-vapid.key`
beside the wake tokens (the gateway's state folder, mode 0600). Its public half is what every browser subscribed
under, so **deleting the file ends every subscription**: each browser must subscribe again. A file that is there and
is not a key is never written over; Web Push stays off and the log says `web_push_key_bad`.

## Config

```toml
[reach.wake]
web_push = true
web_push_contact = "mailto:you@example.com"   # optional; some push services want one
web_push_hosts = []                            # optional extra push-service hosts
```

## What is never logged

The endpoint, the token and the key. The log and the trace hold counts, the answer's status and the closed words
above. `Debug` prints `[REDACTED]` for all three.

## In Vigil

Operations → Session → more → Notify, off by default. Turning it on asks the browser's leave to notify, binds again
so the hello asks for the key, subscribes and registers. The service worker (`sw.js` at the site root) shows one fixed
notice, "A reply is waiting."; opening it focuses Vigil, or opens it. The page closes the notice itself when it has
asked the reply back. The worker caches nothing and handles no request.

A service worker and the Push API need a secure context: `https`, or a page opened on `localhost`. Vigil served over
plain `http` from another machine's address cannot subscribe, and the switch says so.

## Not in this version

- A payload. A push that says what happened (a Needs-you alert, a reminder) needs RFC 8291 encryption and the
  subscription's keys.
- Keeping subscriptions across a gateway restart.
- A push for a line spoken to a room (`announce`); only a held reply sends one.
