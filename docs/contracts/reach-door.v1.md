# reach-door.v1 — the door hello: how a browser proves a paired key to a reach door


- Status: **experimental; built on both sides and proven with a headless Chromium on one machine**. The door is
  off by default (the installed helper is built with it and serves none until `[reach] doors` lists one), and no
  skin uses the browser client yet. `experimental` is its
  label in the
  API catalog. Decided in
.
- Scope: the three frames a door and a client exchange before any protocol byte, the bytes a proof covers, and
  what the WebTransport door adds around them, pairing through a door, and the signed list of certificate hashes
  a client pins, and the door link a browser is handed.
- Code: the frames, the statement and the pins list are `reach_core::door`; the WebTransport door is
  the reach library; the helper's door is `cli/reach/src/door.rs`. The WebRTC door is
  the reach library and its wire is `reach_core::door_rtc`; the helper serves it when `doors` lists
  `webrtc`, and the browser's side is `libs/gateway/gateway-client-ts/src/reach/doorRtc.ts`.

## Why a hello

A reach carrier proves both keys in its own handshake. A door ends a transport a browser can open, and that
transport proves only the door, by its certificate. So the client proves its key inside the session, on the first
stream, and the door reads nothing of the protocol until it has.

A door adds a way to prove a paired key. It is not a second paired list and it issues no credential.

## The exchange

The door opens one bidirectional stream as soon as the session exists and writes first. Each frame is a `u32`
big-endian length, then that many bytes, at most 4096. Every frame's first byte is the version, `1`.

| step | from | frame |
|---|---|---|
| 1 | door | **challenge**: version, a 32-byte nonce, the 32-byte SHA-256 of the certificate the door serves |
| 2 | client | **answer**: version, the client's 32-byte key, the proof's kind, the protocol word, the service, the proof |
| 3 | door | **verdict**: version, admitted (`1`) or not (`0`), a `u32` close code, one word |

After an admitted verdict the door finishes the stream, and the session's other streams and its datagrams carry
the named protocol's bytes unchanged. After a refusal the door closes the session with the verdict's code.

### The answer's fields

| field | bytes | rule |
|---|---|---|
| version | 1 | `1` |
| key | 32 | the Ed25519 public key the client claims |
| kind | 1 | `1`: an Ed25519 signature. `2`: a WebAuthn assertion, for a row that holds a passkey ("The webauthn proof" below) |
| protocol | 1 length byte, then the word | the protocol's short word (`voice`), 1 to 64 bytes of printable ASCII with no space |
| service | 1 length byte, then the name | empty unless the protocol names a service; the same character rule |
| proof | a `u16` big-endian length, then the bytes | for kind `1`, 64 bytes; for kind `2`, an assertion |

A frame of another version, a frame cut short and a frame with bytes left over are all refused.

### The statement

The proof covers these bytes, in order:

1. `vulpine-reach-door-v1` and one zero byte;
2. the challenge's nonce;
3. the challenge's certificate fingerprint;
4. the client's key;
5. the protocol word behind its length byte;
6. the service behind its length byte.

The nonce makes a proof good for one hello, the fingerprint for one door, and the words for one protocol. The door
makes a new nonce for every session.

## What the door decides, in order

1. **The proof.** A signature, or an assertion ("The webauthn proof"), that does not verify answers `proof`, code
   1. This is checked before the paired list is read, so a caller that holds no private key learns nothing about
   which keys are paired.
2. **The protocol.** A word the door does not serve answers `protocol`, code 1.
3. **The accept rule.** The same rule every carrier uses (`reach_core::accept`): `unpaired` (code 2), `role` (code
   4) or `attest` (code 5).
4. **The row and the proof agree.** A row that holds a passkey takes an assertion its passkey block agrees with;
   every other row takes a signature. Anything else answers `proof`, code 1. Pairing has no row yet and is opened
   by a signature only.

The codes are reach's close codes. A verdict's word never carries a key.

A client that sends no answer within the door's hello timeout is closed with code 1. A door's own default is
5 s; the helper's doors wait 60 s, because a passkey's answer waits for a person ("The webauthn proof").

## The WebTransport door

- WebTransport over HTTP/3, on one UDP port. The request path is `/reach/1`; any other path is answered 404
  before a session exists. When more hellos are in flight than the door allows (64 by default), a new arrival is
  answered 503.
- **The certificate** is self-signed, ECDSA P-256, valid for 13 days from one hour before it was made. That is the
  kind a browser accepts by its hash alone (`serverCertificateHashes`): no certificate authority and no domain
  name. A client pins the SHA-256 of the certificate's DER bytes, and the challenge carries the same hash.
- **A client checks the door first**: it refuses a challenge whose fingerprint it did not pin, and signs nothing.
- **There is no HTTP/2 door.** The door is HTTP/3 on UDP and nothing listens on TCP. A browser client dials with
  `requireUnreliable` set, so a browser that would try HTTP/2 over TCP when QUIC is slow to answer (Safari does)
  fails the dial instead, and the client goes on to the WebRTC door or the relay door.
- **Revoking a key** closes its live sessions with code 3, and its next hello is refused as `unpaired`.
- A session reports its path as `direct`: a door is dialed at an address, and there is no relay in that path.

## The WebRTC door

For a browser with no WebTransport, or one whose WebTransport does not answer. The helper serves it on UDP
`door_rtc_port` (28845) when `[reach] doors` lists `webrtc`, and a headless Chromium pairs and runs a voice turn
through it.

A WebRTC connection normally begins with the two sides exchanging session descriptions through a server. This
door has no such server, so nothing is negotiated. Everything a client would have learned is fixed here or
handed to it:

| what | value |
|---|---|
| the door's ICE user name fragment | `reachdoor` |
| the door's ICE password | `reachdoorreachdoorreachdoor` |
| ICE | the door is ICE-lite with one host candidate: the address the client was handed, UDP |
| DTLS | the client is the DTLS client (`a=setup:passive` for the door); the door's certificate is pinned by its SHA-256 |
| SCTP port | 5000 |
| channel 0 | label `reach`, reliable and ordered, pre-negotiated |
| channel 1 | label `reach-datagrams`, unordered, no retransmits, pre-negotiated |

- **The ICE name and password are public and prove nothing.** They let ICE match a check to this door. The
  certificate's hash proves the door to the client, and the hello proves the client to the door.
- **A client makes its own offer, then builds the door's answer itself** from the door's address and one pinned
  hash, and applies it. Chromium checks only the last `a=fingerprint` an answer names, so a client that holds two
  pins names one per attempt.
- **The door answers no first packet** that does not name it and carry its password's integrity.
- **The door takes any client certificate.** A client is proved by the hello and by nothing else.
- **It serves the certificates the WebTransport door serves**, so one pins list covers both doors.

### Streams and datagrams

- **Datagrams** are messages on channel 1, at most 1,024 bytes, so that each travels in one packet.
- **Streams** share channel 0. Each message is one frame: a kind byte, a four-byte big-endian word, then the
  rest.

| kind | word | rest | meaning |
|---|---|---|---|
| 0 data | stream id | at most 16,384 bytes | bytes of the stream, in order |
| 1 fin | stream id | nothing | the sender writes no more on the stream |
| 2 reset | stream id | a four-byte code | the sender abandons its side of the stream |
| 3 stop | stream id | a four-byte code | the sender reads no more of the stream |
| 4 close | the close code | a reason of at most 120 bytes, UTF-8 | the session is over |

- **A stream id** is the stream's number among its opener's streams of that kind, shifted left by two, with bit 1
  set for a one-way stream and bit 0 set when the door opened it. A stream exists for the far side from the first
  frame that names it, and naming one opens every lower one of its kind.
- **The hello** runs on the first stream the door opens (id 1), with the same three frames as on every door.
- **Before the verdict a client opens no stream and sends no datagram**: the door closes a session that does,
  with code 1, and drops the datagram.
- **A close frame carries reach's close code**, since a data channel has none of its own. A session whose peer
  left without one ends with no code.
- A frame of an unknown kind or the wrong shape closes the session with code 1. A session that holds more than
  8 MiB of unread stream bytes is closed with code 7.

### How a browser picks a door

- A browser with WebTransport dials that door first. When the link named a WebRTC door, the browser dials it too
  once WebTransport has failed or 250 ms have passed, and the first door to admit it is used.
- A browser with no WebTransport dials the WebRTC door at once.
- **One pin per attempt.** The WebRTC door is dialed with the first pin still valid; when a door answers with
  another certificate, the next pin is tried. When no pin is the certificate served, the client says
  `pins-expired`.
- The hello names the certificate the door serves, and the client refuses one it did not name in that attempt.
- A link's host `localhost` is dialed as `127.0.0.1`: a WebRTC candidate is an address.

### What differs from the WebTransport door

- There is no path and no HTTP status. A client over the hello limit (64 in flight) gets no answer to its first
  packet, and its ICE tries again.
- A session reports its path as `direct` and no round-trip time.
- The door does not get through a NAT from its side. A client reaches it on the LAN or at a published port.

## What the helper's door serves

The helper serves two protocols through its doors, the same at each, and refuses every other word with
`protocol`:

- **`pair`**, open to any key that proves itself, as `vulpine/pair/1` is on the carrier. After the hello the
  client opens one stream, writes the invitation's 32-byte token and finishes; the helper answers one line,
  `ok <label>` or `no <reason>`, exactly as reach-pair.v1 says. The key the hello proved is
  the key that is paired. An invitation is one use.
- **`voice`**, when the helper serves voice, for a row that grants it. The session then carries
  [reach-voice.v1](reach-voice.v1.md) unchanged: the control stream, and media on datagrams.

A delegation is never honored through a door.

Both doors ask the helper's one paired list, so a key paired through either is paired at both, and revoking a row
closes its sessions at both.

## The webauthn proof

A browser may prove a paired key with a passkey in place of the WebCrypto key. The helper's doors
pair and admit a passkey row, and the door page and the client library make, pair and prove one. **Proven with a
headless Chromium and its virtual authenticator on one machine; no real authenticator and no other browser.**

- **The row.** A passkey row holds the credential's id, its public key (an uncompressed P-256 point), the
  algorithm (`es256`), the site (`rp_id`), the one page origin whose assertions are taken, and whether each
  connect must show user verification. The row's key is the SHA-256 of the public key's 65 bytes.
- **One proof per row.** A passkey row is proved by an assertion and never by a signature; every other row by a
  signature and never by an assertion.
- **A passkey row connects through a door only.** Its key is a hash that no carrier handshake proves. The helper
  never returns a passkey row to anything that names a carrier key: the carrier's accept rule, the relay's allow
  list, a forwarder's question, a delegation's signer.
- **The site is the gateway's choice**, fixed when the invitation is minted, from the page its link is put on:
  an `https` page under a host name, or `http://localhost`. A passkey cannot be bound to an address.
- **No attestation is read.** The public key is what the browser's `getPublicKey()` returns, and the one-use
  invitation vouches for it. So a passkey row is an ordinary client row and holds no sensitive grant (
  what reading the attestation would need is in the ADR's "Decided and deferred").

### The assertion (proof kind 2)

`public key (65) | u16 length | authenticator data | u16 length | client data | u8 length | signature`, all
lengths big-endian.

| part | bounds | what it is |
|---|---|---|
| public key | 65 bytes | the credential's public key, an uncompressed P-256 point. The answer's key is its SHA-256 |
| authenticator data | 37 to 512 bytes | the site's SHA-256 (32), one flags byte, a four-byte counter, then extensions the door ignores |
| client data | 1 to 1,024 bytes | the JSON the browser signed over, byte for byte |
| signature | 8 to 72 bytes | ECDSA P-256 with SHA-256, DER, over the authenticator data followed by the client data's SHA-256 |

The browser is asked to sign a challenge of 32 bytes: the SHA-256 of the hello's statement.

**The assertion carries its key so the proof stands alone**, as a signature does: the door checks it before it
reads the paired list. Checked then, in order:

1. each part's bounds;
2. the public key's SHA-256 is the key the answer names;
3. the client data begins with exactly
   `{"type":"webauthn.get","challenge":"<the challenge, base64url, no padding>","origin":"`. WebAuthn fixes the
   order of these members, so nothing is parsed;
4. the user-present flag (`0x01`) is set;
5. the signature verifies under the public key.

Checked once the accept rule has admitted the key, against its row:

6. the row holds a passkey, and its public key is the assertion's;
7. the client data's origin is exactly the row's, and the next byte is `,` or `}`;
8. the authenticator data's first 32 bytes are the SHA-256 of the row's `rp_id`;
9. the user-verified flag (`0x04`) is set when the row asks for it.

A failure of 1 to 5 or of 6 to 9 is answered `proof`, code 1. The counter is not read: a synced passkey always
reports zero.

### Pairing a passkey

- **The invitation is minted for a passkey** (`vulpine-reach door invite --label NAME --passkey [--verify]`), and
  only a passkey redeems it. An ordinary invitation takes no passkey. The site and the verification policy are
  the invitation's; a client chooses neither.
- **The pairing session is opened by a signature**, by any key, as pairing always is. That key only carries the
  message and is not paired.
- After the invitation's 32-byte token the message carries one passkey:
  `3 | the public key as SubjectPublicKeyInfo (91 bytes) | u16 length | the credential id (1 to 1,023 bytes)`.
  The first byte tells it from an attestation, whose kinds are `1` and `2`.
- Three refusal words go with it (reach-pair.v1): `passkey-off`, `passkey-needed` and
  `passkey-invalid`. A passkey offered on a carrier is `passkey-off`.

### The browser's side

- **Making it.** The page asks `navigator.credentials.create` for one key type, ES256 (`-7`), with attestation
  `none`, the relying-party id the page's own host name, and user verification `required` when the link says the
  row asks for it (`k=2`) and `discouraged` otherwise. It reads the key with `getPublicKey()` and refuses a key
  that is not the 91 bytes of a P-256 key (`passkey-key`).
- **A click first.** A browser shows a passkey prompt only after a person acts, so the door page shows "Create a
  passkey" and a button before it pairs. The link has already left the address bar; it is held in the page's
  memory, and a canceled prompt leaves it there for another try while its invitation is unspent.
- **Proving it.** At each connect the page asks `navigator.credentials.get` for the kept credential, with the
  SHA-256 of the hello's statement as the challenge, and sends the result as the assertion above. So **every
  connect is confirmed by the person**, once per session.
- **A person answers inside the hello**, so the helper's doors give a client 60 seconds to answer, where a door's
  own default is 5. A door cannot tell which proof is coming, so every hello gets that long, and at most 64 may
  wait at once.
- **What the page keeps** in its origin's storage, beside the gateway's key and pins: the credential's id, its
  public key and whether the row asks for verification. The page's own WebCrypto key is still made: it opens the
  pairing session and is never paired. **Clearing the site's data forgets the pairing**, passkey or not: the
  passkey itself stays in its authenticator, and nothing here finds it again.
- Words a page may hear beside the door's: `no-passkey` (the browser has none on this page), `passkey-canceled`,
  `passkey-key`.

## The pins list

A door's certificate lives 13 days, so its hash changes. The helper replaces the certificate every 7 days and
always holds two: the one it serves and the one it serves next. Its reach key signs their hashes:

```json
{
  "v": 1,
  "gateway": "<the gateway's reach key, 64 hex characters>",
  "port": 28844,
  "pins": [
    {"sha256": "<the certificate served now, 64 hex characters>", "not_after": 1764547200},
    {"sha256": "<the certificate served next>", "not_after": 1765152000}
  ],
  "signature": "<Ed25519 signature over the statement, 128 hex characters>"
}
```

The statement is `vulpine-reach-door-pins-v1` and one zero byte, the gateway's key, the port as two big-endian
bytes, one byte counting the pins (1 to 4), then each pin's 32-byte hash and its `not_after` as eight big-endian
bytes.

- **A paired client already holds the gateway's key**, so it takes a list from anywhere, checks the signature and
  pins every hash whose `not_after` has not passed. The list is public: hashes, a port and a signature, never an
  address.
- **A rotation serves what the last list named next**, so a client that pinned both rides through it and fetches
  the new list afterwards.
- **The certificates are kept across a restart**, in `door-certs.json` in the helper's reach folder (owner-only),
  so a paired browser's pins still hold after the helper restarts. The file holds the certificates' private keys,
  which end TLS for the door and nothing else; the helper's own key is never in it.
- `vulpine-reach door pins` prints the running helper's list.

## The door link

A browser cannot read a config file or browse the network. What it needs travels in the fragment of the door
page's URL, which a browser never sends to the server the page came from:

```text
https://<page>/#v=1&g=<gateway key>&p=<port>&h=<host>[,<host>]&c=<sha256>.<not_after>[,...]&s=<signature>[&w=<port>][&t=<token>][&k=<1|2>][&r=<host>@<port>[@<port>]]
```

| field | holds |
|---|---|
| `v` | `1` |
| `g`, `p`, `c`, `s` | the pins list above: the gateway's key, the door's port, each certificate's hash and expiry, and the gateway's signature, all in hex |
| `h` | where to dial: one to eight addresses or names, tried together; the first door to answer is used |
| `w` | optional: the UDP port of the gateway's WebRTC door, written when the helper serves it. Not signed, as `h` is not: a client trusts the certificate's hash |
| `t` | optional: a one-use invitation token, 64 hex characters. With it the link pairs |
| `k` | optional, only beside `t`: the invitation is for a passkey. `1`: a touch at each connect is enough. `2`: the row asks for user verification. A hint to the page; the gateway holds the invitation to what it was minted for. A page built before refuses a link that has it |
| `r` | optional: a relay door, dialed when the hosts in `h` do not answer: an address or a name, its UDP port for WebTransport and, after a second `@`, for WebRTC. Not signed, as `h` is not. reach-door-relay.v1 says what a relay does. A page built before refuses a link that has it |

- A field that is missing, repeated or unknown, or a value of the wrong shape, refuses the whole link.
- **Nothing in a link is trusted until `s` verifies** under `g`. A browser that is already paired also requires
  `g` to be its own gateway's key, so a link from anyone else changes nothing.
- **A link with a token is a credential until it is used.** The page takes it out of the address bar and the
  history before it does anything else. `vulpine-reach door invite` prints it once and never logs it.
- **A link without a token pairs nothing.** A paired browser opens it to learn the door's new certificates or
  addresses (`vulpine-reach door link`).
- A paired browser that opens a link holding an invitation leaves the invitation unspent.

## The browser's key and what it needs

- The browser's key is a WebCrypto Ed25519 key made **non-extractable**: the page signs with it and can never
  read it. It is kept in the page origin's IndexedDB beside the gateway's key, the hosts and the pins. Clearing the
  site's data forgets the pairing; the gateway's row stays until it is revoked there.
- **A secure context is required**: a page served over https, or from the same machine (`http://localhost`).
  WebTransport and WebCrypto do not exist in a page served over plain http from another address. The WebRTC door
  does not change this: the key still needs WebCrypto.
- A browser needs one of the two ways in: WebTransport, or WebRTC when the gateway serves that door.
- The page may be hosted anywhere. It holds no secret and no address of its own; a pairing belongs to the origin
  that served the page, so the same browser pairs once per origin.
- Voice needs WebCodecs' Opus encoder and decoder. There is no fallback encoder.
- A browser that makes the key and will not store it is refused with `key-storage`. Playwright's WebKit 26.6 does
  this (no `CryptoKey` can be stored there); Safari itself is not tested.
- A session sends its datagrams through `datagrams.createWritable()` where the browser has it and through the
  older `datagrams.writable` where it does not. Safari has only the first; Chromium before 159 and Firefox before
  155 only the second. A browser with neither is refused `datagrams` before the voice hello.

### Which browsers have what a door needs

Read on 2026-12-09 from MDN's browser-compat-data (`api/WebTransport.json`,
`api/WebTransportDatagramDuplexStream.json`, `api/SubtleCrypto.json`, `api/AudioEncoder.json`,
`api/AuthenticatorAttestationResponse.json`) and, for Safari's certificate rule, from WebKit's own source
(`Source/WebKit/NetworkProcess/webtransport/cocoa/NetworkTransportSessionCocoa.mm`). A version is the first that
has the thing; it says nothing of a run. "Run" is the last column.

| what a door needs | Chromium | Firefox | Safari (macOS and iOS) |
|---|---|---|---|
| WebTransport | 97 | 114 | 26.4 |
| `serverCertificateHashes` | 100 | 125 | 26.4 |
| datagrams out: `createWritable()` / the older `writable` | 159 / 97 | 155 / 114 | 26.4 / never |
| a WebCrypto Ed25519 key | 137 | 129 | 17 |
| WebCodecs Opus encoder (a voice turn) | 110 | 130 on desktop; none on Android | 26 |
| a passkey's `getPublicKey()` for ES256 | 85 | 119 | 16 |
| run through a door | headless Chromium 155: every step of the probe | never | WebKit 26.6 as Playwright builds it: see "Proven by". Safari itself: never |

- **Safari's rule for a hash-pinned certificate** (WebKit's source): the SHA-256 of the leaf certificate's DER
  bytes must equal one of the hashes, the leaf must be valid now, and its validity must not be longer than 14
  days. The key's type and the name are not checked. The door's certificate (13 days, ECDSA P-256) meets it, and
  it meets Chromium's stricter rule (ECDSA only).
- **Safari falls back to HTTP/2 over TCP** when QUIC does not answer, unless the page sets `requireUnreliable`
  (the same source, and WebKit's note for Safari 26.4). The client sets it.
- Firefox on Android pairs and checks the connection and cannot run a voice turn: it has no Opus encoder.

## Not in this version

- **A skin that talks through the door.** The client library opens a voice session and carries Opus both ways,
  and the door page pairs and checks the connection. Vigil's own voice path still uses its WebSocket: capturing
  the microphone and playing the reply through the door are not wired. The helpers for it
  (the web frontend) are written and tested, and nothing in Vigil calls
  them.
- **How a paired browser fetches a new pins list by itself.** It rides through one rotation on the two pins it
  holds. At the rotation after that the door serves a certificate the browser never learned, so 7 to 14 days after
  its last link it can no longer connect and needs `vulpine-reach door link` again. It stays paired throughout.
  The same file holds a coordinator that checks and keeps a fetched list; **nothing serves a pins list to a
  browser**, so it has nothing to fetch from.
- **A passkey that survives cleared site data.** The page keeps the credential's id in its own storage and asks
  for a credential that is not discoverable, so a browser whose site data was cleared pairs again.
- **A real authenticator.** A passkey has been made and proved only by Chromium's virtual one.
- **Safari and Firefox themselves.** See "Which browsers have what a door needs".

The door on a relay host that passes sealed packets to the gateway is built:
reach-door-relay.v1.

## Proven by

the reach library: the door passes the reach conformance kit (echo, unpaired, role, revoke
and the datagram cap) on loopback with a client that pins the hash and signs the hello, and separate tests cover a
forged proof, a signature replayed from another hello, an unpinned certificate, another path and a silent client.
The frames, the statement and the pins list are tested in the reach library. The assertion, the
client data, the flags and the pairing block are tested in the reach library, and the door's
decision for each kind of row in `door_passkey_tests.rs`, with assertions signed by a software P-256 key.
`cli/reach/tests/door.rs` runs the same software key against a helper with both doors: it pairs through
the door, runs a voice turn, is refused when it replays an assertion, answers from another page or shows no user
present, and is closed at both doors by one revoke.

For a passkey in a browser, the web frontend/ gives a headless Chromium a virtual authenticator
and serves the door page on `http://localhost`: the page opens a passkey link, waits for a click, makes the
passkey and pairs it; a voice session opens proved by an assertion; a voice turn runs through each door; a row
that asks for verification pairs and connects; and revoking the row ends its open session at each door with code
3. The browser's bytes for the public key, the pairing block and the assertion are held to the Rust side's
vectors in `libs/gateway/gateway-client-ts/tests/reachDoorWire.test.ts`. The same probe answers two hellos with
one assertion: the first session is admitted and the second is refused `proof` (code 1). With the door's check of
the client data taken out, that step fails.

For WebKit's engine, the probe drives the WebKit 26.6 that Playwright builds, when one is cached. That build
cannot store a `CryptoKey`, so the probe keeps the door client's store in the page's memory there; it is not
Safari. Through the WebTransport door it pairs on the door page, checks the connection, runs a voice turn on
datagrams and a reset mid-reply. Through the WebRTC door it does not connect on loopback (the answer is
taken, one mDNS host candidate is gathered and nothing more happens), which the probe prints as a note and does
not count.
`libs/gateway/gateway-client-ts/tests/reachDoorTransport.test.ts` holds the datagram writer to each engine's
shape and the dial to `requireUnreliable`.

the reach library: the WebRTC door passes the same kit on loopback with a native client, and
separate tests cover a forged and a replayed proof, an unpinned certificate, a client that never answers, a
megabyte each way on one stream, a stopped and a reset stream, a rotated certificate, and a door bound on every
interface dialed over IPv4 and IPv6. Its frames and stream ids are tested in the reach library.
Its frames and the door's answer are held to the same vectors on the browser's side in
`libs/gateway/gateway-client-ts/tests/reachDoorWire.test.ts`.

`cli/reach/tests/door.rs`: a helper with both doors on loopback. Through the WebRTC door a client pairs,
runs a voice turn on the unreliable channel through the helper's bridge, and is closed at both doors by one
revoke.

The same file, for the WebTransport door: a helper with a door on loopback. A client holding only a key, the signed
pins and an invitation pairs through the door, runs a voice turn on datagrams through the helper's own bridge,
and is closed with code 3 when its row is revoked. `cli/reach/tests/door_cli.rs` runs the built binary:
the door is served only when listed, `door pins` prints a list the key in `endpoint.id` signed, `door invite`
and `door link` print links that parse and verify, and a restart serves the same certificates.

the web frontend/ (run by on a build host) drives a headless Chromium
against a helper with both doors. Through the WebRTC door: a voice turn on the unreliable channel, a reset
mid-reply with no older frame after a newer one, a first pin that is not the certificate served, a page whose
WebTransport never answers, a revoke that ends a session at each door, and a browser with no WebTransport that
pairs through the door page. Through the
WebTransport door: the door page pairs from a link and removes it from the address bar, a voice
session opens, 50 mic frames go up as WebCodecs Opus on datagrams and the echo comes back decoded, a reset
mid-reply leaves no frame of the older epoch after the newer one, and revoking the row ends the open session with
code 3. `libs/gateway/gateway-client-ts/tests/reachDoorWire.test.ts` holds the browser's bytes to the same vectors the
Rust tests assert.
