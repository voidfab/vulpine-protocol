# reach-wake-relay.v1 — a gateway asks a hosted relay to wake one phone: a signed, textless request


- Status: **experimental; the wake request is built on both sides. The registration is built at the relay and a
  gateway carries it; no phone sends it yet, and the deployed relay keeps no registrations**. The relay is a gateway helper; its deployment is `deploy/fleet-control`. `experimental` is its label in the
  API catalog. Decided in
.
- Scope: the one request a gateway sends a push relay, the relay's answer, and how a phone registers with a relay
  (the two requests under "Registration"). How the relay talks to Apple is not in this version.
- Off by default. A gateway uses a relay only when `[reach.wake] senders` lists `relay`. Listed after
  `apns_direct`, the relay is asked only for a wake the direct sender could not deliver; listed first, the direct
  sender is the fallback. A token Apple calls dead is never retried through the other sender.

## Why a relay

Apple takes an app's pushes only under the key of the team that owns the app. A gateway whose owner did not build
the phone app holds no key that could wake it. A relay run by the app's publisher holds that key; the gateway asks
it to wake one device.

## The request

`POST <relay_url>/v1/wake` over HTTP/2 and TLS, `content-type: application/json`:

```json
{
  "v": 1,
  "gateway": "<the gateway's reach key, 64 hex characters>",
  "signature": "<Ed25519 signature over the statement, 128 hex characters>",
  "ask": {
    "kind": "reply",
    "sent_at_ms": 1763164800123,
    "keep_s": 0,
    "token": "<the device token, lowercase hex>",
    "environment": "production",
    "bundle_id": "com.example.phone"
  }
}
```

| `ask` field | rule |
|---|---|
| `kind` | `reply`, `announce` or `ask` |
| `sent_at_ms` | when the gateway started the wake, unix milliseconds |
| `keep_s` | how long the push service may keep the wake, 0 to 30; 0 is one try |
| `token` | 32 to 512 lowercase hex characters |
| `environment` | optional: `sandbox` or `production` |
| `bundle_id` | optional: the app build the token belongs to |

The request carries no words, no label and no turn id. There is no bearer token and no shared secret.

## The statement

The gateway's reach key (the Ed25519 key a phone paired with) signs these bytes:

1. the 22 bytes `vulpine-wake-relay-v1` followed by one zero byte;
2. `kind`, behind its length as two big-endian bytes;
3. `sent_at_ms` as eight big-endian bytes, then `keep_s` as four;
4. `environment`, `bundle_id` and `token`, each behind its two-byte length. An absent field is empty.

`reach_core::wake::Ask::statement` builds them and `reach_core::wake::verify` checks the signature.

## The answer

`200` means the relay took the wake. Anything else may carry a JSON body `{"reason": "...", "apns_status": 410}`.

| answer | the gateway reads it as |
|---|---|
| a body with `apns_status` | Apple's own answer, as the direct sender reads it; a dead token is forgotten |
| `401`, `403` | `relay_refused`: this gateway may not wake this token |
| `429` | `too_many_requests` |
| any other `4xx` | `bad_request` |
| `5xx` | `relay_unavailable` |

The relay built here answers with these words:

| status | `reason` | when |
|---|---|---|
| 400 | `bad_request`, `bad_version` | the body is not this shape, or `v` is not 1 |
| 400 | `stale` | `sent_at_ms` is over 120 s old or over 30 s ahead of the relay's clock |
| 401 | `bad_signature` | the signature is not the gateway key's over the statement |
| 403 | `not_registered` | the gateway's key is not on the relay's list, nor on the list of the phone that holds the token |
| 403 | `wrong_app` | `bundle_id` is not the relay's app or its `.dev` build |
| 409 | `replay` | the same statement was taken before |
| 429 | `rate_gateway`, `rate_token`, `rate_relay` | a limit for the minute is reached |
| 400, 410, 413, 429 with `apns_status` | Apple's own word | Apple refused the device token or the request |
| 503 | `apns_unavailable`, `apns_unreachable`, `signer_unavailable`, `timed_out` | the relay could not send |

Apple refusing the relay's own provider token or topic is the relay's fault: it answers 503 with no `apns_status`,
so a gateway forgets no token for it.

## What a relay must do

- Verify the signature against `gateway` over the statement it rebuilds from `ask`. Refuse an `ask` with an unknown
  field or a field out of shape.
- Wake a token only for a gateway key that token's phone registered ("Registration" below), or one its operator
  lists.
- Refuse a request whose `sent_at_ms` is old or ahead of its clock, and a second request with the same statement, so
  a captured request cannot be sent again.
- Log no token and no signature.

## Registration: the phone says which gateways may wake it

Off unless the relay's config names a `bindings_file`; without one both paths answer `404 registration_off` and
the relay wakes only for the gateways its operator lists.

A gateway that once held a phone's wake token could otherwise wake that phone for as long as the token lives. So
the phone, not the gateway, tells the relay who may wake it, and proves first that it is a real install of the app.
Both messages are signed by the phone's reach key (the Ed25519 key its gateways paired with). Whoever carries them
to the relay can read them and cannot change them.

### 1. `POST <relay_url>/v1/prove`: ask for a code

```json
{
  "v": 1,
  "phone": "<the phone's reach key, 64 hex characters>",
  "signature": "<Ed25519 signature over the statement, 128 hex characters>",
  "prove": {
    "sent_at_ms": 1763164800123,
    "alert_token": "<the app's notification token, lowercase hex>",
    "environment": "production",
    "bundle_id": "com.example.phone"
  }
}
```

The statement: the 27 bytes `vulpine-wake-relay-prove-v1` and one zero byte; `sent_at_ms` as eight big-endian
bytes; then `environment`, `bundle_id` and `alert_token`, each behind its two-byte length (an absent field is
empty).

The relay pushes a code to `alert_token` as a background push (`apns-push-type: background`, the app's own
topic, priority 5), which shows nothing:

```json
{"aps": {"content-available": 1}, "wake_relay": {"v": 1, "nonce": "<64 hex characters>", "issued_at_s": 1763164800}}
```

Only an install of the app that Apple gave that token receives it. The code is good for 10 minutes, for the key
that asked and the token it was pushed to. The wake token cannot be proven this way: a push to it starts a
push-to-talk wake.

### 2. `POST <relay_url>/v1/bind`: name the wake token and the gateways

```json
{
  "v": 1,
  "phone": "<the phone's reach key>",
  "signature": "<Ed25519 signature over the statement>",
  "bind": {
    "sent_at_ms": 1763164801000,
    "proof": {"alert_token": "<as proven>", "nonce": "<the code>", "issued_at_s": 1763164800},
    "token": "<the wake token gateways hold, lowercase hex>",
    "gateways": ["<a gateway's reach key, 64 hex characters>"]
  }
}
```

The statement: the 26 bytes `vulpine-wake-relay-bind-v1` and one zero byte; `sent_at_ms` as eight bytes;
`token` behind its two-byte length (absent is empty); one byte, 1 when a proof follows, then the proof's
`alert_token` and `nonce` each behind its length and `issued_at_s` as eight bytes, or 0; one byte counting the
gateways; then each gateway's 64 characters.

| rule | |
|---|---|
| `proof` | needed at the first bind and after the registration runs out; otherwise left out |
| `gateways` | at most 8, no repeats. **The list replaces the last one**: a gateway left out may no longer wake the phone. Empty: nobody may |
| `token` | replaces the last one; one phone holds a wake token at a time |
| how long | a proven phone stays registered 30 days from its last code; a bind without a code does not extend that |
| order | a bind is taken only when its `sent_at_ms` is newer than the phone's last, so a captured bind cannot be sent again |

The relay's answers, beside the wake request's `bad_request`, `bad_version`, `stale`, `bad_signature` and
`wrong_app`:

| status | `reason` | when |
|---|---|---|
| 403 | `bad_proof` | the code is not the one pushed for this key and token, or is over 10 minutes old |
| 403 | `not_proven` | no proof, and the phone has no live registration |
| 409 | `older` | `sent_at_ms` is not newer than the phone's last bind |
| 409 | `token_held` | another registered phone holds that wake token |
| 429 | `rate_prove` | over 3 codes an hour to one notification token, or 120 a minute in all |
| 429 | `rate_phone` | over 12 binds a minute from one phone |
| 503 | `full`, `store_failed` | 50,000 phones are registered, or the file could not be written |
| 404 | `registration_off` | the relay keeps no registrations |

`/v1/prove` also passes Apple's own refusal of the notification token back with `apns_status`, as a wake does.

### How the two messages reach the relay

A phone has no HTTP client of its own here and does not know where the relay is. It hands each signed request to
a gateway it is linked to, on protocol 5 behind the hello feature `wake_relay`:

```json
{"type": "wake_relay", "id": "reg-1", "step": "bind", "body": "<the request's JSON, as signed>"}
```

The gateway posts `body` unchanged to `<relay_url>/v1/prove` or `/v1/bind` and answers:

```json
{"type": "wake_relay_answer", "id": "reg-1", "step": "bind", "status": 403, "reason": "not_proven"}
```

`status` is the relay's; 0 means the relay was not asked or did not answer, with the gateway's word: `relay_off`
(`[reach.wake] senders` does not list `relay`), `bad_request` (the body is not that step's request), `too_large`,
`busy` (four are already on their way), `connect_failed`, `timed_out`.

The gateway is a carrier. It adds no signature and cannot change what the phone signed. It forwards only a body
that parses as that step's request, so a linked client cannot make it post a wake request, or anything else, to
the relay. Any gateway the phone is linked to can carry a registration, including for the phone's other gateways.

### The phone's side

the phone app (2026-11-20). A link whose gateway offers `wake_relay`
declares it. On a link that agreed, the phone sends `prove` once it has its notification token and no registration
with more than 5 of its 30 days left (not again within 15 minutes of the last); the app hands the code from the
background push (`didReceiveRemoteNotification`, `-RELAY` in its log) to the core, which sends `bind` with the code,
the wake token and the paired gateway's key. A proven phone binds again without a code when the wake token or the list
changes. Forgetting the gateway sends a last `bind` with no gateway and no token over a live link, signed by the key
about to go; a new pairing is a new key and proves afresh. One message is in flight at a time. Beside the record,
`wake_relay.json` keeps the times, the gateway keys and the wake token's SHA-256, never a token, code or signature.

### What the relay keeps

One file (`bindings_file`, owner-only, rewritten whole on each bind): per phone its public key, its gateways'
public keys, two times, and the SHA-256 of each token. No token and no code. The code is an HMAC under a secret
made at each start, so nothing is kept per request and a restart only makes a phone ask for a new code.

### What this does not stop

- **A gateway that holds a phone's wake token, and controls a real install of the app, can register that token
  before the phone does.** The phone's own bind is then refused `token_held`, and that gateway can send it
  textless wakes inside the rate limits until the token changes. Only a gateway the phone once registered with
  knows the token.
- A phone that stops using the app stays registered until its 30 days run out.
- The code is pushed on the app's own topic (its bundle id), a wake on its push-to-talk topic, both under the key
  that signs for that app. A team-wide key covers both. A Topic Specific key is made for the app's own topic, so
  it covers the code; whether Apple takes it for the push-to-talk topic is not verified (the deploy runsheet's
  step 9).

## Where the key is

The gateway process never holds the reach key. It runs `vulpine-reach wake-sign` with the ask on standard input;
the reach helper signs over its owner-only control socket, only with `[reach] wake_sign = true` in the helper's
config, and only a well-formed wake ask.
