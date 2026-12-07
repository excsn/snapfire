// Written from the standard library's table by `FSR_WRITE_FACADES=1 cargo nextest run -p snapfire_fsr_lower --test facades`. Do not edit.
import { system } from "../std.js";
export type { SpawnOptions, Spawned, SpawnedInput, SpawnedOutput } from "../std.js";
export { Scope } from "../std.js";
/** The environment variable `name`, null when it is not set. Runs in a terminal program only. */
export declare const env: typeof system.env;
/** The home directory. Runs in a terminal program only. */
export declare const home: typeof system.home;
/** The operating system: `macos`, `linux`, `windows` or another name Rust gives one. Runs in a terminal program only. */
export declare const platform: typeof system.platform;
/** The temporary directory, no trailing `/`. Runs in a terminal program only. */
export declare const tempDir: typeof system.tempDir;
/** The line ending: `"\r\n"` on Windows, `"\n"` elsewhere. Runs in a terminal program only. */
export declare const lineEnd: typeof system.lineEnd;
/** The working directory. Runs in a terminal program only. */
export declare const cwd: typeof system.cwd;
/** The command line: the executable, the program's path and the arguments it was given. Under `fsr dev --terminal` the program's path is the application's directory. A program built as its own binary has the executable there. Runs in a terminal program only. */
export declare const argv: typeof system.argv;
/** The resident set of the running page, in bytes. Runs in a terminal program only. */
export declare const memory: typeof system.memory;
/** Where the program `name` is: the first directory of `PATH` that holds it. Null when none does. Runs in a terminal program only. */
export declare const which: typeof system.which;
/** Starts `command` with `args`, its output piped, as a process the page hears from: `stdout.on("data", f)` and `stderr.on("data", f)` hear its output, `on("exit", f)` and `on("close", f)` its code and signal and `on("error", f)` a failure to start. `options` are `cwd`, `env`, `shell` and `stdio: "inherit"` for a process that owns the terminal. Terminal pages only. Runs in a terminal program only. */
export declare const spawn: typeof system.spawn;
