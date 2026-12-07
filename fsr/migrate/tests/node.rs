//! Node's modules and its `process` global written as FSR's `file`, `path` and `system` members.

use snapfire_fsr_migrate::{migrate, Tree};

fn tree(files: &[(&str, &str)]) -> Tree {
  let mut t = Tree::new();
  for (p, s) in files {
    t.insert(*p, *s);
  }
  t
}

const PACKAGE: &str = r#"{ "name": "tool", "type": "module", "dependencies": { "ink": "^5", "react": "^18" } }"#;
const ENTRY: &str = "import React from 'react';\nimport {render} from 'ink';\nimport Ui from './ui.js';\n\nrender(<Ui />);\n";
const UI: &str = "import React from 'react';\nimport {Text} from 'ink';\n\nexport default function Ui() {\n  return <Text>hi</Text>;\n}\n";

#[test]
fn node_modules_and_process_are_fsr_members() {
  let source = "import fs from 'node:fs/promises';\nimport { existsSync, readFileSync } from 'node:fs';\nimport path from 'node:path';\nimport os, { EOL } from 'node:os';\n\nexport async function load(dir: string) {\n  const at = path.join(os.homedir(), dir, 'config.json');\n  if (!existsSync(at)) return null;\n  const text = readFileSync(at, 'utf8');\n  await fs.writeFile(at + '.bak', text);\n  const s = await fs.stat(at);\n  return [text, EOL, process.env.HOME, process.env[dir], process.platform === 'darwin', process.cwd(), process.memoryUsage().rss, s.isFile()];\n}\n";
  let t = tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/load.ts", source)]);
  let (out, report) = migrate(&t);
  assert_eq!(
    out.text("app/src/load.ts").unwrap(),
    "import { file, path } from \"@snapfire/fsr/host\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nexport async function load(dir: string) {\n  const at = path.join(system.home(), dir, 'config.json');\n  if (!file.exists(at)) return null;\n  const text = file.read(at);\n  await file.write(at + '.bak', text);\n  const s = await file.stat(at);\n  return [text, system.lineEnd(), system.env(\"HOME\"), system.env(dir), system.platform() === 'macos', system.cwd(), system.memory(), s.isFile];\n}\n",
    "{:?}",
    report.notes
  );
  assert!(report.notes.is_empty(), "{:?}", report.notes);
}

#[test]
fn a_name_the_file_already_uses_takes_the_member_under_another() {
  let source = "import { readFileSync } from 'fs';\n\nexport const show = (file: string) => readFileSync(file, 'utf8');\n";
  let t = tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/show.ts", source)]);
  let (out, report) = migrate(&t);
  assert_eq!(out.text("app/src/show.ts").unwrap(), "import { file as std_file } from \"@snapfire/fsr/host\";\n\nexport const show = (file: string) => std_file.read(file);\n", "{:?}", report.notes);
}

#[test]
fn a_node_use_with_no_fsr_member_is_noted_and_the_rest_of_its_file_migrated() {
  let source = "import fs from 'node:fs';\nimport path from 'node:path';\n\nexport const open = (p: string) => {\n  fs.watch(p, () => {});\n  return fs.readFileSync(path.join(p, 'a.txt'), 'utf8');\n};\n";
  let t = tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/open.ts", source)]);
  let (out, report) = migrate(&t);
  assert_eq!(
    out.text("app/src/open.ts").unwrap(),
    "import fs from 'node:fs';\nimport { file, path } from \"@snapfire/fsr/host\";\n\nexport const open = (p: string) => {\n  fs.watch(p, () => {});\n  return file.read(path.join(p, 'a.txt'));\n};\n",
    "the uses FSR has are written as its members and the import the rest still reads is kept: {:?}",
    report.notes
  );
  assert!(report.notes.iter().any(|n| n.message.contains("fs.watch")), "{:?}", report.notes);
}

#[test]
fn unlink_chmod_and_a_read_with_no_encoding_are_file_members() {
  let source = "import fs from 'node:fs/promises';\nimport { unlinkSync, chmodSync, readFileSync } from 'node:fs';\n\nexport async function swap(p: string, mode: number) {\n  const before = await fs.readFile(p);\n  const text = await fs.readFile(p, 'utf8');\n  await fs.unlink(p);\n  unlinkSync(p + '.bak');\n  await fs.chmod(p, mode);\n  chmodSync(p, 0o644);\n  return [before, text, readFileSync(p)];\n}\n";
  let t = tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/swap.ts", source)]);
  let (out, report) = migrate(&t);
  assert_eq!(
    out.text("app/src/swap.ts").unwrap(),
    "import { file } from \"@snapfire/fsr/host\";\n\nexport async function swap(p: string, mode: number) {\n  const before = await file.readBytes(p);\n  const text = await file.read(p);\n  await file.remove(p);\n  file.remove(p + '.bak');\n  await file.chmod(p, mode);\n  file.chmod(p, 0o644);\n  return [before, text, file.readBytes(p)];\n}\n",
    "{:?}",
    report.notes
  );
  assert!(report.notes.is_empty(), "{:?}", report.notes);
}

#[test]
fn a_hash_fed_from_a_read_stream_is_the_files_digest() {
  let source = "import * as fsSync from 'fs';\nimport * as crypto from 'crypto';\n\nexport async function hashFileInChunks(filePath: string, algorithm: string = 'sha256', chunkSize: number = 64 * 1024) {\n  return new Promise((resolve, reject) => {\n    const hash = crypto.createHash(algorithm);\n    const stream = fsSync.createReadStream(filePath, {\n      highWaterMark: chunkSize,\n    });\n\n    stream.on('data', chunk => {\n      hash.update(chunk);\n    });\n\n    stream.on('end', () => {\n      resolve(hash.digest('hex'));\n    });\n\n    stream.on('error', error => {\n      reject(error);\n    });\n  });\n}\n";
  let t = tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/hash.ts", source)]);
  let (out, report) = migrate(&t);
  assert_eq!(
    out.text("app/src/hash.ts").unwrap(),
    "import { file } from \"@snapfire/fsr/host\";\n\nexport async function hashFileInChunks(filePath: string, algorithm: string = 'sha256', chunkSize: number = 64 * 1024) {\n  return new Promise((resolve, reject) => {\n    resolve(file.digest(filePath, algorithm, 'hex'));\n  });\n}\n",
    "a throw in the executor rejects the promise as the stream's error did: {:?}",
    report.notes
  );
  assert!(report.notes.is_empty(), "{:?}", report.notes);
}

#[test]
fn the_command_line_is_read_through_system_argv() {
  let source = "export const invoked = () => {\n  const args = process.argv;\n  return args[1] || process.argv.slice(2).join(\" \");\n};\n";
  let t = tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/invoked.ts", source)]);
  let (out, report) = migrate(&t);
  assert_eq!(out.text("app/src/invoked.ts").unwrap(), "import { system } from \"@snapfire/fsr/terminal\";\nexport const invoked = () => {\n  const args = system.argv();\n  return args[1] || system.argv().slice(2).join(\" \");\n};\n");
  assert!(!report.notes.iter().any(|n| n.message.contains("process.argv")), "{:?}", report.notes);
}

#[test]
fn a_process_use_with_no_fsr_member_is_noted() {
  let source = "export const quit = () => {\n  const dir = process.cwd();\n  process.exit(dir.length);\n};\n";
  let t = tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/quit.ts", source)]);
  let (out, report) = migrate(&t);
  assert_eq!(out.text("app/src/quit.ts").unwrap(), "import { system } from \"@snapfire/fsr/terminal\";\nexport const quit = () => {\n  const dir = system.cwd();\n  process.exit(dir.length);\n};\n");
  assert!(report.notes.iter().any(|n| n.message.contains("process.exit") && n.message.contains("useApp")), "{:?}", report.notes);
}

#[test]
fn spawn_crypto_and_async_local_storage_are_fsr_members() {
  let source = "import { spawn } from 'node:child_process';\nimport { randomUUID, randomBytes, createHash } from 'node:crypto';\nimport { AsyncLocalStorage } from 'node:async_hooks';\n\nconst storage: AsyncLocalStorage<string> = new AsyncLocalStorage();\n\nexport function go(part: string) {\n  const child = spawn('git', ['log'], { cwd: '/tmp' });\n  storage.enterWith(randomUUID());\n  return [child, storage.getStore(), randomBytes(8).toString('hex'), randomBytes(4).toString('base64'), createHash('sha256').update(part).update('!').digest('hex'), storage.run('x', () => 1)];\n}\n";
  let t = tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/go.ts", source)]);
  let (out, report) = migrate(&t);
  assert_eq!(
    out.text("app/src/go.ts").unwrap(),
    "import { crypto } from \"@snapfire/fsr/host\";\nimport { Scope, system } from \"@snapfire/fsr/terminal\";\n\nconst storage: Scope<string> = new Scope();\n\nexport function go(part: string) {\n  const child = system.spawn('git', ['log'], { cwd: '/tmp' });\n  storage.set(crypto.randomUUID());\n  return [child, storage.get(), crypto.random(8), crypto.random(4, 'base64'), crypto.digest('sha256', 'hex', part, '!'), storage.run('x', () => 1)];\n}\n",
    "{:?}",
    report.notes
  );
  assert!(report.notes.is_empty(), "{:?}", report.notes);
}

#[test]
fn terminal_packages_are_the_terminal_modules_members() {
  let source = "import ms from 'ms';\nimport strip from 'strip-ansi';\n\nexport const show = (t: string) => `${strip(t)} ${ms(1000)}`;\n";
  let t = tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/show.ts", source)]);
  let (out, _) = migrate(&t);
  assert_eq!(out.text("app/src/show.ts").unwrap(), "import { ms } from \"@snapfire/fsr/terminal\";\nimport { stripAnsi as strip } from \"@snapfire/fsr/terminal\";\n\nexport const show = (t: string) => `${strip(t)} ${ms(1000)}`;\n");
}

#[test]
fn terminal_link_is_the_terminal_modules_member() {
  let source = "import terminalLink from 'terminal-link';\n\nexport const docs = (url: string) => terminalLink('docs', url, { fallback: false });\n";
  let t = tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/docs.ts", source)]);
  let (out, _) = migrate(&t);
  assert_eq!(out.text("app/src/docs.ts").unwrap(), "import { terminalLink } from \"@snapfire/fsr/terminal\";\n\nexport const docs = (url: string) => terminalLink('docs', url, { fallback: false });\n");
}

#[test]
fn a_chalk_chain_called_on_text_is_style_ansi_with_the_style_it_names() {
  let source = "import chalk from 'chalk';\n\nexport const warn = (name: string) => chalk.bold.yellow(`careful, ${name}`);\nexport const fail = (a: string, b: string) => chalk.red(a, b);\nexport const mark = chalk.bgRed.whiteBright('!');\nexport const twice = chalk.red.blue.dim('x');\nexport const inside = chalk.gray(\n  'a' + chalk.bgGreenBright.underline('b'),\n);\nexport const plain = chalk('x');\nexport const none = chalk.italic();\nexport const mixed = chalk.hex('#ff8800').bgRgb(1, 2, 3).inverse.strikethrough('y');\n";
  let t = tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/say.ts", source)]);
  let (out, report) = migrate(&t);
  assert_eq!(
    out.text("app/src/say.ts").unwrap(),
    "import { styleAnsi } from \"@snapfire/fsr/terminal\";\n\nexport const warn = (name: string) => styleAnsi(`careful, ${name}`, { bold: true, color: \"yellow\" });\nexport const fail = (a: string, b: string) => styleAnsi(`${a} ${b}`, { color: \"red\" });\nexport const mark = styleAnsi('!', { backgroundColor: \"red\", color: \"whiteBright\" });\nexport const twice = styleAnsi('x', { color: \"blue\", dimColor: true });\nexport const inside = styleAnsi(\n  'a' + styleAnsi('b', { backgroundColor: \"greenBright\", underline: true }), { color: \"gray\" },\n);\nexport const plain = styleAnsi('x', {});\nexport const none = styleAnsi(\"\", { italic: true });\nexport const mixed = styleAnsi('y', { color: '#ff8800', backgroundColor: `rgb(${1}, ${2}, ${3})`, inverse: true, strikethrough: true });\n",
    "{:?}",
    report.notes
  );
}

#[test]
fn a_chalk_value_held_in_a_variable_is_a_style_and_a_name_chosen_as_it_runs_is_ansi_style() {
  let source = "import chalk from 'chalk';\n\nexport function paint(text: string, color: string, bold: boolean) {\n  let styled: typeof chalk = chalk;\n  styled =\n    (styled as unknown as Record<string, typeof chalk>)[color] ||\n    styled;\n  if (bold) styled = styled.bold;\n  return styled(text);\n}\n\nconst good = chalk.green;\nexport const ok = (text: string) => good.bold(text) + chalk[text.length > 3 ? 'dim' : 'red'](text) + good(text);\n";
  let t = tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/paint.ts", source)]);
  let (out, report) = migrate(&t);
  assert_eq!(
    out.text("app/src/paint.ts").unwrap(),
    "import { ansiStyle, styleAnsi } from \"@snapfire/fsr/terminal\";\n\nexport function paint(text: string, color: string, bold: boolean) {\n  let styled: Parameters<typeof styleAnsi>[1] = {};\n  styled =\n    ansiStyle(color, styled) ||\n    styled;\n  if (bold) styled = { ...styled, bold: true };\n  return styleAnsi(text, styled);\n}\n\nconst good = { color: \"green\" };\nexport const ok = (text: string) => styleAnsi(text, { ...good, bold: true }) + styleAnsi(text, ansiStyle(text.length > 3 ? 'dim' : 'red')) + styleAnsi(text, good);\n",
    "{:?}",
    report.notes
  );
}

#[test]
fn a_chalk_member_fsr_has_no_style_for_is_left_with_a_note_and_its_import() {
  let source = "import chalk from 'chalk';\n\nchalk.level = 0;\nexport const hidden = chalk.red.hidden('x');\nexport const shown = chalk.red('y');\n";
  let t = tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/odd.ts", source)]);
  let (out, report) = migrate(&t);
  assert_eq!(out.text("app/src/odd.ts").unwrap(), "import chalk from 'chalk';\nimport { styleAnsi } from \"@snapfire/fsr/terminal\";\n\nchalk.level = 0;\nexport const hidden = chalk.red.hidden('x');\nexport const shown = styleAnsi('y', { color: \"red\" });\n");
  let noted: Vec<(usize, &str)> = report.notes.iter().filter(|n| n.file == "app/src/odd.ts").map(|n| (n.line, n.message.as_str())).collect();
  assert_eq!(noted, [(3, "chalk's `level` has no style in FSR's `styleAnsi`, so `fsr migrate` leaves it as written"), (4, "chalk's `hidden` has no style in FSR's `styleAnsi`, so `fsr migrate` leaves it as written")]);
}

#[test]
fn random_uuid_alone_is_the_platforms_and_imports_nothing() {
  let source = "import { randomUUID } from 'node:crypto';\n\nexport const id = () => randomUUID();\n";
  let t = tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/ids.ts", source)]);
  let (out, report) = migrate(&t);
  assert_eq!(out.text("app/src/ids.ts").unwrap(), "\nexport const id = () => crypto.randomUUID();\n", "{:?}", report.notes);
}

#[test]
fn rm_rename_copy_realpath_mkdtemp_and_access_are_file_members() {
  let source = "import fs from 'node:fs/promises';\nimport * as fsSync from 'node:fs';\n\nexport async function tidy(from: string, to: string, dir: string) {\n  await fs.rm(to, { force: true });\n  fsSync.rmSync(dir, { recursive: true, force: true });\n  await fs.copyFile(from, to);\n  fsSync.copyFileSync(from, to);\n  await fs.rename(from, to);\n  fsSync.renameSync(to, from);\n  const real = await fs.realpath(from);\n  const made = fsSync.mkdtempSync(dir + '/run-');\n  await fs.access(real);\n  return [real, made, await fs.mkdtemp(dir)];\n}\n";
  let t = tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/tidy.ts", source)]);
  let (out, report) = migrate(&t);
  assert_eq!(
    out.text("app/src/tidy.ts").unwrap(),
    "import { file } from \"@snapfire/fsr/host\";\n\nexport async function tidy(from: string, to: string, dir: string) {\n  await file.remove(to, { force: true });\n  file.remove(dir, { recursive: true, force: true });\n  await file.copy(from, to);\n  file.copy(from, to);\n  await file.move(from, to);\n  file.move(to, from);\n  const real = await file.realPath(from);\n  const made = file.makeTempDir(dir + '/run-');\n  await file.stat(real);\n  return [real, made, await file.makeTempDir(dir)];\n}\n",
    "{:?}",
    report.notes
  );
  assert!(report.notes.is_empty(), "{:?}", report.notes);
}

#[test]
fn an_access_that_asks_for_a_mode_is_left_with_a_note() {
  let source = "import fs from 'node:fs/promises';\n\nexport async function writable(p: string) {\n  await fs.access(p, fs.constants.W_OK);\n}\n";
  let t = tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/writable.ts", source)]);
  let (out, report) = migrate(&t);
  assert!(out.text("app/src/writable.ts").unwrap().contains("await fs.access(p, fs.constants.W_OK);"), "{}", out.text("app/src/writable.ts").unwrap());
  assert!(report.notes.iter().any(|n| n.message.contains("fs.access")), "{:?}", report.notes);
}

#[test]
fn deep_strict_equality_is_deep_equal() {
  let source = "import { isDeepStrictEqual } from 'node:util';\nimport util from 'util';\n\nexport function changed(config: object, defaults: object) {\n  return !isDeepStrictEqual(config, defaults) || util.isDeepStrictEqual(config, {});\n}\n";
  let t = tree(&[("package.json", PACKAGE), ("src/cli.tsx", ENTRY), ("src/ui.tsx", UI), ("src/changed.ts", source)]);
  let (out, report) = migrate(&t);
  assert_eq!(
    out.text("app/src/changed.ts").unwrap(),
    "import { deep } from \"@snapfire/fsr/host\";\n\nexport function changed(config: object, defaults: object) {\n  return !deep.equal(config, defaults) || deep.equal(config, {});\n}\n",
    "{:?}",
    report.notes
  );
  assert!(report.notes.is_empty(), "{:?}", report.notes);
}
