// Written from the standard library's table by `FSR_WRITE_FACADES=1 cargo nextest run -p snapfire_fsr_lower --test facades`. Do not edit.
import { file } from "../std.js";
export type { FileStat } from "../std.js";

/** The file as text, bytes that are not UTF-8 as U+FFFD. Runs in every host body: loaders, actions, route handlers, middleware and terminal programs. */
export const read: typeof file.read = file.read;

/** Writes `data` as the file's text, a value that is not text as JSON. Runs in every host body: loaders, actions, route handlers, middleware and terminal programs. */
export const write: typeof file.write = file.write;

/** Whether anything is at `path`. Runs in every host body: loaders, actions, route handlers, middleware and terminal programs. */
export const exists: typeof file.exists = file.exists;

/** The names of a directory's entries, sorted. Runs in every host body: loaders, actions, route handlers, middleware and terminal programs. */
export const list: typeof file.list = file.list;

/** Makes the directory, its parents too with `recursive`. Runs in every host body: loaders, actions, route handlers, middleware and terminal programs. */
export const makeDir: typeof file.makeDir = file.makeDir;

/** What is at `path`: whether it is a file or a directory, its size in bytes and when it last changed. Runs in every host body: loaders, actions, route handlers, middleware and terminal programs. */
export const stat: typeof file.stat = file.stat;

/** The file's bytes as they are. Runs in every host body: loaders, actions, route handlers, middleware and terminal programs. */
export const readBytes: typeof file.readBytes = file.readBytes;

/** Deletes the file. A directory goes with everything in it under `recursive` and throws `EISDIR` without it. A path that is not there throws `ENOENT` unless `force` is set. Runs in every host body: loaders, actions, route handlers, middleware and terminal programs. */
export const remove: typeof file.remove = file.remove;

/** Sets the file's permission bits, such as `0o644`. Runs in every host body: loaders, actions, route handlers, middleware and terminal programs. */
export const chmod: typeof file.chmod = file.chmod;

/** The hash of the file's bytes, read in chunks so a large file is never held whole: `sha256`, `sha512`, `sha384` or `sha224`, as `hex`, `base64` or `utf8`. Runs in every host body: loaders, actions, route handlers, middleware and terminal programs. */
export const digest: typeof file.digest = file.digest;

/** Writes the bytes of `from` as `to`, replacing a file that is there. Runs in every host body: loaders, actions, route handlers, middleware and terminal programs. */
export const copy: typeof file.copy = file.copy;

/** Puts the file or directory at `from` under the path `to`, on the same file system. Runs in every host body: loaders, actions, route handlers, middleware and terminal programs. */
export const move: typeof file.move = file.move;

/** The absolute path with every link followed. A path that is not there throws `ENOENT`. Runs in every host body: loaders, actions, route handlers, middleware and terminal programs. */
export const realPath: typeof file.realPath = file.realPath;

/** Makes a new directory named `prefix` and six characters no other call was given. Answers its path. Runs in every host body: loaders, actions, route handlers, middleware and terminal programs. */
export const makeTempDir: typeof file.makeTempDir = file.makeTempDir;
