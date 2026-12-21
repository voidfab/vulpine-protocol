# vulpine-protocol


The wire types of a Vulpine voice gateway, as Rust: the frames a frontend and the gateway exchange, the Admin requests
and projections, and the typed-decision contract (one request of typed questions in, typed answers with probabilities
out).

- Every type derives `serde` and `ts-rs`, so the TypeScript bindings in `@voidfab/vulpine-protocol` are generated
  from them.
- With the `json-schema` feature the crate emits a JSON Schema per wire; a test holds the checked-in files equal to the
  generated ones.
- Protocol 5 is the current version and the oldest one accepted. A peer older than that cannot be admitted.

## Build and test

```sh
cargo test --locked
```

The tests include golden fixtures for the hello and the panel cards, property tests for the wire's invariants and the
schema drift test.

## License

Licensed under either of the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)) or the MIT license
([LICENSE-MIT](LICENSE-MIT)), at your option. Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in this work by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
