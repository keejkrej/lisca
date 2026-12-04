# Updater test fixtures

These files are for `crates/lisca-updater` tests only. They were produced by a
Minisign key generated for this suite; its private half was discarded and is
not in the repository. The release key is the public key in
`apps/desktop/product.json` and `config::PUBLIC_KEY`.

- `LiSCA.app.tar.gz`: a minimal `LiSCA.app` bundle (`com.lisca.app`, `LiSCA`,
  `lisca-rune`, version `0.6.2`) used for extraction, identity, and install
  tests.
- `LiSCA.app.tar.gz.sig`: Base64 of the Minisign signature over the archive.
  Its signed trusted comment records `version:0.6.2`, the same version as the
  bundle inside the archive.
- `public_key.b64`: Base64 of the matching Minisign public key file.

Do not use these to sign a release.
