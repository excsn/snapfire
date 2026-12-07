//! `file` and `system`. `file` is `Body` reach: in a terminal program a path is the working directory's, in a web host the application's and confined to the roots `Ambient::files` names. `system` is the machine a terminal page runs on, `Process` reach.

use crate::ext::{option, text, Ambient, Extensions, Reach};
use crate::interp::Fail;
use snapfire_fsr_core::{Value, ValueMap};

pub fn register(extensions: &mut Extensions) {
  extensions.register("file.read", Reach::Body, |ambient, args| read("file.read", ambient, args));
  extensions.register("file.write", Reach::Body, |ambient, args| write("file.write", ambient, args));
  extensions.register("file.exists", Reach::Body, |ambient, args| Ok(Value::Bool(placed("file.exists", ambient, args)?.exists())));
  extensions.register("file.list", Reach::Body, |ambient, args| list("file.list", ambient, args));
  extensions.register("file.makeDir", Reach::Body, |ambient, args| make_dir("file.makeDir", ambient, args));
  extensions.register("file.readBytes", Reach::Body, |ambient, args| read_bytes("file.readBytes", ambient, args));
  extensions.register("file.remove", Reach::Body, |ambient, args| remove("file.remove", ambient, args));
  extensions.register("file.chmod", Reach::Body, |ambient, args| chmod("file.chmod", ambient, args));
  extensions.register("file.digest", Reach::Body, |ambient, args| digest("file.digest", ambient, args));
  extensions.register("file.stat", Reach::Body, |ambient, args| stat("file.stat", ambient, args));
  extensions.register("file.copy", Reach::Body, |ambient, args| copy("file.copy", ambient, args));
  extensions.register("file.move", Reach::Body, |ambient, args| moved("file.move", ambient, args));
  extensions.register("file.realPath", Reach::Body, |ambient, args| real_path("file.realPath", ambient, args));
  extensions.register("file.makeTempDir", Reach::Body, |ambient, args| make_temp_dir("file.makeTempDir", ambient, args));
  extensions.register("system.env", Reach::Process, |_, args| Ok(std::env::var(text("system.env", args, 0)?).map_or(Value::Null, Value::str)));
  extensions.register("system.home", Reach::Process, |_, _| Ok(Value::str(std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default())));
  extensions.register("system.platform", Reach::Process, |_, _| Ok(Value::str(std::env::consts::OS)));
  extensions.register("system.tempDir", Reach::Process, |_, _| Ok(Value::str(std::env::temp_dir().to_string_lossy().trim_end_matches('/').to_owned())));
  extensions.register("system.lineEnd", Reach::Process, |_, _| Ok(Value::str(if cfg!(windows) { "\r\n" } else { "\n" })));
  extensions.register("system.cwd", Reach::Process, |_, _| Ok(Value::str(std::env::current_dir().map_err(|e| Fail::internal(format!("system.cwd: {e}")))?.to_string_lossy().into_owned())));
  extensions.register("system.argv", Reach::Process, |_, _| {
    let executable = std::env::current_exe().map_err(|e| Fail::internal(format!("system.argv: {e}")))?.to_string_lossy().into_owned();
    Ok(Value::Seq([executable.clone(), executable].into_iter().chain(std::env::args().skip(1)).map(Value::str).collect()))
  });
  extensions.register("system.memory", Reach::Process, |_, _| Ok(Value::F64(resident_bytes() as f64)));
  extensions.register("system.which", Reach::Process, |_, args| Ok(which(text("system.which", args, 0)?).map_or(Value::Null, |found| Value::str(found.to_string_lossy().into_owned()))));
}

#[cfg(target_os = "macos")]
fn resident_bytes() -> u64 {
  let mut info: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
  let size = std::mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
  let written = unsafe { libc::proc_pidinfo(std::process::id() as libc::c_int, libc::PROC_PIDTASKINFO, 0, &mut info as *mut libc::proc_taskinfo as *mut libc::c_void, size) };
  if written == size { info.pti_resident_size } else { 0 }
}

#[cfg(target_os = "linux")]
fn resident_bytes() -> u64 {
  let statm = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
  let pages: u64 = statm.split_whitespace().nth(1).and_then(|p| p.parse().ok()).unwrap_or(0);
  pages * unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(0) as u64
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn resident_bytes() -> u64 {
  0
}

/// A file system failure as a throwable `{ name, message, code, path }`, `code` the POSIX error name, so a `catch` can tell a missing file from the rest.
fn io_fail(what: &str, path: &str, e: std::io::Error) -> Fail {
  let code = match e.kind() {
    std::io::ErrorKind::NotFound => "ENOENT",
    std::io::ErrorKind::PermissionDenied => "EACCES",
    std::io::ErrorKind::AlreadyExists => "EEXIST",
    std::io::ErrorKind::IsADirectory => "EISDIR",
    _ => "EIO",
  };
  let message = format!("{what} '{path}': {e} ({code})");
  let mut thrown = ValueMap::default();
  thrown.insert("name".to_owned(), Value::str("Error"));
  thrown.insert("message".to_owned(), Value::str(message.clone()));
  thrown.insert("code".to_owned(), Value::str(code));
  thrown.insert("path".to_owned(), Value::str(path));
  Fail::internal(message).with_thrown(Value::Map(thrown.with_kind(snapfire_fsr_core::value::Collection::Error)))
}

/// `file.read(path)`: the file as text, bytes that are not UTF-8 as U+FFFD.
/// The first argument as a path: as written in a terminal program, placed under the roots in a web host.
fn placed(what: &str, ambient: &Ambient, args: &[Value]) -> Result<std::path::PathBuf, Fail> {
  placed_at(what, ambient, args, 0)
}

/// The argument at `at` as a path, placed as the first is.
fn placed_at(what: &str, ambient: &Ambient, args: &[Value], at: usize) -> Result<std::path::PathBuf, Fail> {
  let path = text(what, args, at)?;
  match &ambient.files {
    Some(roots) => roots.place(what, path),
    None => Ok(std::path::PathBuf::from(path)),
  }
}

fn read(what: &str, ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let path = text(what, args, 0)?;
  let bytes = std::fs::read(placed(what, ambient, args)?).map_err(|e| io_fail(what, path, e))?;
  Ok(Value::str(String::from_utf8_lossy(&bytes).into_owned()))
}

/// `file.write(path, data)`: `data` as text, a value that is not text as JSON.
fn write(what: &str, ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let path = text(what, args, 0)?;
  let target = placed(what, ambient, args)?;
  let data = match args.get(1) {
    Some(Value::Str(s)) => s.to_string(),
    Some(other) => crate::interp::stringify(other).unwrap_or_default(),
    None => String::new(),
  };
  std::fs::write(target, data).map_err(|e| io_fail(what, path, e))?;
  Ok(Value::Null)
}

/// `file.readBytes(path)`: the file's bytes as they are, a `Uint8Array`.
fn read_bytes(what: &str, ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let path = text(what, args, 0)?;
  Ok(Value::Bytes(std::fs::read(placed(what, ambient, args)?).map_err(|e| io_fail(what, path, e))?))
}

/// `file.remove(path, { recursive, force }?)`: deletes the file. A directory goes with everything in it under `recursive` and fails with `EISDIR` without it. A path that is not there fails with `ENOENT` unless `force` is set.
fn remove(what: &str, ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let path = text(what, args, 0)?;
  let target = placed(what, ambient, args)?;
  let recursive = option(what, args, 1, "recursive")?.is_some_and(crate::interp::truthy);
  let force = option(what, args, 1, "force")?.is_some_and(crate::interp::truthy);
  let removed = match std::fs::symlink_metadata(&target) {
    Ok(meta) if meta.is_dir() && recursive => std::fs::remove_dir_all(&target),
    Ok(meta) if meta.is_dir() => Err(std::io::ErrorKind::IsADirectory.into()),
    Ok(_) => std::fs::remove_file(&target),
    Err(e) => Err(e),
  };
  match removed {
    Err(e) if force && e.kind() == std::io::ErrorKind::NotFound => Ok(Value::Undefined),
    Err(e) => Err(io_fail(what, path, e)),
    Ok(()) => Ok(Value::Undefined),
  }
}

/// `file.copy(from, to)`: the bytes of `from` written as `to`, which is replaced when it is there.
fn copy(what: &str, ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let from = text(what, args, 0)?;
  let (source, target) = (placed(what, ambient, args)?, placed_at(what, ambient, args, 1)?);
  std::fs::copy(source, target).map_err(|e| io_fail(what, from, e))?;
  Ok(Value::Undefined)
}

/// `file.move(from, to)`: the file or directory under its new path, on the same file system.
fn moved(what: &str, ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let from = text(what, args, 0)?;
  let (source, target) = (placed(what, ambient, args)?, placed_at(what, ambient, args, 1)?);
  std::fs::rename(source, target).map_err(|e| io_fail(what, from, e))?;
  Ok(Value::Undefined)
}

/// `file.realPath(path)`: the absolute path with every link followed.
fn real_path(what: &str, ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let path = text(what, args, 0)?;
  let real = std::fs::canonicalize(placed(what, ambient, args)?).map_err(|e| io_fail(what, path, e))?;
  Ok(Value::str(real.to_string_lossy().into_owned()))
}

/// `file.makeTempDir(prefix)`: a new directory whose path is `prefix` and six characters no other call was given, as written by the caller.
fn make_temp_dir(what: &str, ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
  let prefix = text(what, args, 0)?;
  loop {
    let mut drawn = [0u8; 6];
    getrandom::fill(&mut drawn).map_err(|e| Fail::internal(format!("{what}: {e}")))?;
    let made = format!("{prefix}{}", drawn.iter().map(|b| LETTERS[*b as usize % LETTERS.len()] as char).collect::<String>());
    let target = match &ambient.files {
      Some(roots) => roots.place(what, &made)?,
      None => std::path::PathBuf::from(&made),
    };
    match std::fs::create_dir(target) {
      Ok(()) => return Ok(Value::str(made)),
      Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
      Err(e) => return Err(io_fail(what, prefix, e)),
    }
  }
}

/// Where the program `name` is: the first directory of `PATH` that holds a file of that name this user may run. A name with a separator in it is looked at where it points.
fn which(name: &str) -> Option<std::path::PathBuf> {
  let runs = |candidate: &std::path::Path| std::fs::metadata(candidate).is_ok_and(|meta| meta.is_file() && runnable(&meta));
  if name.contains(std::path::MAIN_SEPARATOR) {
    return Some(std::path::PathBuf::from(name)).filter(|candidate| runs(candidate));
  }
  let endings: Vec<String> = if cfg!(windows) { std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".to_owned()).split(';').map(str::to_owned).chain([String::new()]).collect() } else { vec![String::new()] };
  std::env::split_paths(&std::env::var_os("PATH")?).flat_map(|dir| endings.iter().map(move |ending| dir.join(format!("{name}{ending}"))).collect::<Vec<_>>()).find(|candidate| runs(candidate))
}

#[cfg(unix)]
fn runnable(meta: &std::fs::Metadata) -> bool {
  use std::os::unix::fs::PermissionsExt;
  meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn runnable(_: &std::fs::Metadata) -> bool {
  true
}

/// `file.chmod(path, mode)`: sets the file's permission bits, `0o644` and the like.
fn chmod(what: &str, ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let path = text(what, args, 0)?;
  let target = placed(what, ambient, args)?;
  let mode = match args.get(1) {
    Some(Value::Int(mode)) => *mode as u32,
    Some(Value::F64(mode)) if mode.fract() == 0.0 && *mode >= 0.0 => *mode as u32,
    _ => return Err(Fail::internal(format!("{what}: the mode is a number, such as 0o644"))),
  };
  set_mode(&target, mode).map_err(|e| io_fail(what, path, e))?;
  Ok(Value::Undefined)
}

#[cfg(unix)]
fn set_mode(target: &std::path::Path, mode: u32) -> std::io::Result<()> {
  use std::os::unix::fs::PermissionsExt;
  std::fs::set_permissions(target, std::fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_mode(target: &std::path::Path, mode: u32) -> std::io::Result<()> {
  let mut permissions = std::fs::metadata(target)?.permissions();
  permissions.set_readonly(mode & 0o200 == 0);
  std::fs::set_permissions(target, permissions)
}

/// `file.digest(path, algorithm, encoding)`: the hash of the file's bytes, read in chunks so a large file is never held whole. `sha256`, `sha512`, `sha384` and `sha224`; the encoding as `crypto.digest` takes it.
fn digest(what: &str, ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  use std::io::Read;
  const CHUNK: usize = 64 * 1024;
  let path = text(what, args, 0)?;
  let algorithm = text(what, args, 1)?.to_ascii_lowercase().replace('-', "");
  let encoding = text(what, args, 2)?.to_owned();
  let target = placed(what, ambient, args)?;
  fn hashed<D: sha2::Digest>(mut file: std::fs::File, chunk: usize) -> std::io::Result<Vec<u8>> {
    let mut hasher = D::new();
    let mut buffer = vec![0u8; chunk];
    loop {
      let read = file.read(&mut buffer)?;
      if read == 0 {
        return Ok(hasher.finalize().to_vec());
      }
      hasher.update(&buffer[..read]);
    }
  }
  let file = std::fs::File::open(&target).map_err(|e| io_fail(what, path, e))?;
  let bytes = match algorithm.as_str() {
    "sha256" => hashed::<sha2::Sha256>(file, CHUNK),
    "sha512" => hashed::<sha2::Sha512>(file, CHUNK),
    "sha384" => hashed::<sha2::Sha384>(file, CHUNK),
    "sha224" => hashed::<sha2::Sha224>(file, CHUNK),
    _ => return Err(Fail::internal(format!("{what}: `{}` is not provided; `sha256`, `sha512`, `sha384` and `sha224` are", text(what, args, 1)?))),
  }
  .map_err(|e| io_fail(what, path, e))?;
  crate::std::crypto::encode(what, &bytes, &encoding)
}

/// `file.makeDir(path, { recursive }?)`: the directory, its parents too with `recursive`.
fn make_dir(what: &str, ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let path = text(what, args, 0)?;
  let target = placed(what, ambient, args)?;
  let recursive = option(what, args, 1, "recursive")?.is_some_and(crate::interp::truthy);
  let made = if recursive { std::fs::create_dir_all(target) } else { std::fs::create_dir(target) };
  made.map_err(|e| io_fail(what, path, e))?;
  Ok(Value::Null)
}

/// `file.list(path)`: the entries' names, sorted.
fn list(what: &str, ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let path = text(what, args, 0)?;
  let entries = std::fs::read_dir(placed(what, ambient, args)?).map_err(|e| io_fail(what, path, e))?;
  let mut names: Vec<String> = entries.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
  names.sort();
  Ok(Value::Seq(names.into_iter().map(Value::str).collect()))
}

/// `file.stat(path)`: `{ isFile, isDirectory, size, mtimeMs, mode }`, `mode` the type and permission bits as `fs.stat` gives them.
fn stat(what: &str, ambient: &Ambient, args: &[Value]) -> Result<Value, Fail> {
  let path = text(what, args, 0)?;
  let meta = std::fs::metadata(placed(what, ambient, args)?).map_err(|e| io_fail(what, path, e))?;
  let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
  let mut out = ValueMap::default();
  out.insert("isFile".to_owned(), Value::Bool(meta.is_file()));
  out.insert("isDirectory".to_owned(), Value::Bool(meta.is_dir()));
  out.insert("size".to_owned(), Value::F64(meta.len() as f64));
  out.insert("mtimeMs".to_owned(), Value::F64(modified));
  out.insert("mode".to_owned(), Value::F64(mode_of(&meta) as f64));
  Ok(Value::Map(out))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_missing_file_fails_with_a_throwable_carrying_enoent() {
    let fail = read("file.read", &Ambient::default(), &[Value::str("/nowhere/at/all.txt")]).unwrap_err();
    let Some(thrown) = fail.thrown else { panic!("a thrown value") };
    let Value::Map(map) = *thrown else { panic!("a map") };
    assert_eq!(map.get("code"), Some(&Value::str("ENOENT")));
  }
}

#[cfg(unix)]
fn mode_of(meta: &std::fs::Metadata) -> u32 {
  use std::os::unix::fs::PermissionsExt;
  meta.permissions().mode()
}

#[cfg(not(unix))]
fn mode_of(meta: &std::fs::Metadata) -> u32 {
  match meta.permissions().readonly() {
    true => 0o444,
    false => 0o644,
  }
}
