# snapfire_registry

The package registry a snapfire tool fetches from, with the login its user keeps for it. `fsr` and `snapfiretc` fetch declarations, published packages, compilers and TypeScript through it.

A token comes from the environment variable an application's configuration names, else from the user's credentials file, else there is none. It is sent only to the registry's own origin, so a tarball a registry document points at another host is fetched without it.

```toml
# ~/.config/snapfire/credentials.toml, chmod 600
[registries."https://npm.acme.internal"]
token = "..."
```

```rust
let registry = snapfire_registry::Registry::with_login("https://npm.acme.internal", Some("ACME_NPM_TOKEN"))?;
let client = fibre_http::SyncClient::new();
let document = registry.get(&client, "https://npm.acme.internal/@acme%2fui")?;
```

The file lives under `$XDG_CONFIG_HOME/snapfire/` when that is set, else under `~/.config/snapfire/`. A file anyone but its owner can read is refused.

The [API reference](API_REFERENCE.md) lists every item.

## License

MPL-2.0.
