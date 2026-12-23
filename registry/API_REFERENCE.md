# API Reference: snapfire_registry

A registry base URL with the token sent to it, read from an environment variable or the user's credentials file.

## Contents

* [1. Constants](#1-constants)
  * [`PUBLIC`](#public)
  * [`CREDENTIALS`](#credentials)
* [2. The Registry](#2-the-registry)
  * [`Registry`](#registry)
* [3. Credentials](#3-credentials)
  * [`credentials_path`](#credentials_path)
  * [`token_in`](#token_in)
* [4. Error Handling](#4-error-handling)
  * [`Error`](#error)

## 1. Constants

### PUBLIC

* `pub const PUBLIC: &str = "https://registry.npmjs.org"`: the public npm registry, which needs no login.

### CREDENTIALS

* `pub const CREDENTIALS: &str = "credentials.toml"`: the file name under the user's `snapfire` configuration directory.

## 2. The Registry

### Registry

* `pub struct Registry`. `Clone`, `PartialEq`, `Eq`. `Debug` prints `<set>` in place of a token.
* `pub fn public() -> Self`: `PUBLIC`, with no token.
* `pub fn at(url: &str) -> Self`: `url` without a trailing slash, with no token.
* `pub fn with_login(url: &str, token_env: Option<&str>) -> Result<Self, Error>`: `with_login_from` reading `credentials_path()`.
* `pub fn with_login_from(url: &str, token_env: Option<&str>, credentials: Option<&Path>) -> Result<Self, Error>`.
  * With `token_env`, the token is that variable's value. An unset or empty variable is `Error::Unset`.
  * Without it, the token is `token_in(credentials, url)`, if any.
* `pub fn url(&self) -> &str`.
* `pub fn has_token(&self) -> bool`.
* `pub fn get(&self, client: &fibre_http::SyncClient, url: &str) -> Result<Option<Vec<u8>>, Error>`: one GET.
  * `authorization: Bearer <token>` is sent only when `url`'s scheme, host and port are the registry's.
  * `None` for a 404. Any other status that is not a success is `Error::Http`.
* `pub fn get_with(&self, client: &fibre_http::SyncClient, url: &str, headers: &[(&str, &str)]) -> Result<Option<Vec<u8>>, Error>`: `get` sending `headers` too.

## 3. Credentials

### credentials_path

* `pub fn credentials_path() -> Option<PathBuf>`: `$XDG_CONFIG_HOME/snapfire/credentials.toml`, else `.config/snapfire/credentials.toml` under `$HOME` or `%USERPROFILE%`. `None` when none of them is set.

### token_in

* `pub fn token_in(path: &Path, url: &str) -> Result<Option<String>, Error>`: the `token` of the `[registries."<url>"]` table, compared without a trailing slash.
* `None` when the file is not there or names no such registry.
* On Unix, a file whose mode lets its group or others read it is `Error::Exposed`.
* A key other than `registries` is `Error::Credentials`. So is a table key other than `token`.

## 4. Error Handling

### Error

* `pub enum Error`, `#[non_exhaustive]`, `thiserror`.
* `Io(PathBuf, std::io::Error)`: the credentials file could not be read.
* `Credentials(PathBuf, String)`: the file is not the TOML this reads.
* `Exposed(PathBuf)`: the file can be read by others. The message names `chmod 600`.
* `Unset(String, String)`: the variable named for a registry's token is not set, with the registry.
* `Http(String, String)`: a request failed, with its URL.
