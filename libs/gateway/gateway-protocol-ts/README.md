# @voidfab/vulpine-protocol


The wire types of a Vulpine voice gateway as TypeScript. The files in `src/generated` come from the Rust crate
`vulpine-protocol` and are never edited by hand; `src/wire.ts` and `src/hardpoints.ts` add the guards and the
vocabularies the types need.

This package is source-only for now: it is not published to a registry, and `package.json` keeps `"private": true`.

## Build and test

```sh
bun install --frozen-lockfile
bun test
bun run typecheck
```

`bun run generate` rebuilds the bindings from the Rust types and normalizes their output.

## License

Licensed under either of the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)) or the MIT license
([LICENSE-MIT](LICENSE-MIT)), at your option. Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in this work by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
