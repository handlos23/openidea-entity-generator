# Publishing Entity Generator

This plugin is published to the community registry at `l0ng-ai/openidea-plugins`.

## Local checks

```bash
cargo fmt --manifest-path Cargo.toml --check
cargo check --manifest-path Cargo.toml
cargo clippy --manifest-path Cargo.toml --all-targets
cargo test --manifest-path Cargo.toml
```

All tests are pure/MockHost based. No network, no database and no real clipboard are used.

## Build and sign

```bash
openidea-plugin build .
openidea-plugin pack . --key D:/secure/openidea-keys/handlos23.key --publisher handlos23 \
  --out dist/handlos23.entity-generator-0.1.0.oiplugin
openidea-plugin check dist/handlos23.entity-generator-0.1.0.oiplugin
sha256sum dist/handlos23.entity-generator-0.1.0.oiplugin
unzip -l dist/handlos23.entity-generator-0.1.0.oiplugin   # must list SIGNATURE.json
```

`openidea-plugin check` does not verify the signature. The registry CI does.

## GitHub Release

Tag the source `v0.1.0`, create a GitHub Release with that tag, and attach the signed package. Upload to `https://uploads.github.com/repos/handlos23/openidea-entity-generator/releases/<id>/assets?name=...` (using `api.github.com` for the asset upload returns 404).

## Registry entry

Add a `[[versions]]` entry to `plugins/handlos23.entity-generator.toml` in the registry fork, on a branch based on upstream `main`:

```toml
[[versions]]
version = "0.1.0"
package = "https://github.com/handlos23/openidea-entity-generator/releases/download/v0.1.0/handlos23.entity-generator-0.1.0.oiplugin"
sha256 = "<sha256 from the signed package>"
```

```bash
python scripts/registry.py validate
```

Then open a PR to `l0ng-ai/openidea-plugins`.

## Post-merge verification

```bash
curl -sSL -o index.json https://github.com/l0ng-ai/openidea-plugins/releases/download/index/index.json
python -c "import json; d=json.load(open('index.json',encoding='utf-8')); [print(p['id'],p['version']) for p in d['plugins'] if p['id']=='handlos23.entity-generator']"
```
