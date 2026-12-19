//! An Ink application migrates into FSR's terminal layout: its component
//! files under `app/src/`, a `routes/page.tsx` that renders the component the
//! entry rendered and every import written the way an FSR application writes
//! it.

use snapfire_fsr_migrate::{detect, migrate, Source, Tree};

fn tree(files: &[(&str, &str)]) -> Tree {
  let mut t = Tree::new();
  for (p, s) in files {
    t.insert(*p, *s);
  }
  t
}

const PACKAGE: &str = r#"{ "name": "emoj", "type": "module", "dependencies": { "ink": "^5", "react": "^18", "meow": "^13", "ink-spinner": "^5", "conf": "^12" } }"#;

#[test]
fn an_application_depending_on_ink_is_an_ink_application() {
  let t = tree(&[("package.json", PACKAGE), ("source/cli.tsx", "")]);
  assert_eq!(detect(&t), Some(Source::Ink));
  assert_eq!(Source::Ink.direction(), "react");
}

#[test]
fn the_entry_that_renders_becomes_a_page_rendering_the_same_component() {
  let t = tree(&[
    ("package.json", PACKAGE),
    ("source/cli.tsx", "#!/usr/bin/env node\nimport React from 'react';\nimport {render} from 'ink';\nimport Ui from './ui.js';\n\nrender(<Ui />);\n"),
    ("source/ui.tsx", "import React from 'react';\nimport {Text} from 'ink';\nimport Conf from 'conf';\nimport {search} from './index.js';\n\nexport default function Ui() {\n  return <Text>{search('a')}</Text>;\n}\n"),
    ("source/index.ts", "export const search = (q: string) => q;\n"),
    ("readme.md", "# emoj\n"),
    ("test.ts", "import test from 'ava';\n"),
  ]);
  let (out, report) = migrate(&t);
  let mut paths: Vec<&str> = out.paths().collect();
  paths.sort();
  assert_eq!(paths, ["app/routes/page.tsx", "app/src/index.ts", "app/src/ui.tsx", "app/tests/test.ts"], "{:?}", report.notes);
  assert_eq!(out.text("app/routes/page.tsx").unwrap(), "import Ui from \"@src/ui\";\n\nexport default function Page() {\n  return <Ui />;\n}\n");
  assert_eq!(out.text("app/src/ui.tsx").unwrap(), "import React from 'react';\nimport {Text} from \"@snapfire/fsr/terminal/ink\";\nimport Conf from 'conf';\nimport {search} from './index.js';\n\nexport default function Ui() {\n  return <Text>{search('a')}</Text>;\n}\n");
  assert_eq!(report.packages.keys().collect::<Vec<_>>(), ["conf"], "ink, react, the packages FSR provides and what only the entry imported are not carried");
  assert!(report.notes.is_empty(), "{:?}", report.notes);
}

#[test]
fn an_alias_from_tsconfig_paths_is_written_as_the_src_alias() {
  let t = tree(&[
    ("package.json", PACKAGE),
    ("tsconfig.json", "{ \"compilerOptions\": { \"baseUrl\": \"./src\", \"paths\": { \"~/*\": [\"./*\"] } } }"),
    ("src/index.ts", "import { render } from 'ink';\nimport { App } from '~/app';\nimport { init } from '~/core/init';\n\ninit();\nrender(App(), { exitOnCtrlC: true });\n"),
    ("src/app.tsx", "import React from 'react';\nimport { Board } from '~/components/board';\nimport { solve } from '~/core/solve';\n\nexport function App() {\n  return <Board cells={solve()} />;\n}\n"),
    ("src/components/board.tsx", "import React from 'react';\nimport { CELLS } from '~/constants';\n\nexport function Board({ cells }: { cells: number[] }) {\n  return null;\n}\n"),
    ("src/core/solve.ts", "export const solve = () => [1];\n"),
    ("src/core/init.ts", "export const init = () => {};\n"),
    ("src/constants.ts", "export const CELLS = 81;\n"),
    ("src/types.d.ts", "import type { Board } from '~/components/board';\n\nexport type Shown = Board;\n"),
  ]);
  let (out, report) = migrate(&t);
  assert_eq!(out.text("app/src/types.d.ts").unwrap(), "import type { Board } from '@src/components/board';\n\nexport type Shown = Board;\n");
  assert_eq!(out.text("app/src/app.tsx").unwrap(), "import React from 'react';\nimport { Board } from '@src/components/board';\nimport { solve } from '@src/core/solve';\n\nexport function App() {\n  return <Board cells={solve()} />;\n}\n", "{:?}", report.notes);
  assert_eq!(out.text("app/src/components/board.tsx").unwrap(), "import React from 'react';\nimport { CELLS } from '@src/constants';\n\nexport function Board({ cells }: { cells: number[] }) {\n  return null;\n}\n");
  assert_eq!(out.text("app/routes/page.tsx").unwrap(), "import { App } from \"@src/app\";\n\nexport default function Page() {\n  return <App />;\n}\n");
  assert!(!out.contains("app/src/index.ts") && !out.contains("tsconfig.json"));
}

#[test]
fn what_the_entry_passed_the_component_comes_from_a_loader_written_from_the_entry() {
  let t = tree(&[
    ("package.json", PACKAGE),
    ("source/cli.tsx", "import React from 'react';\nimport {render} from 'ink';\nimport meow from 'meow';\nimport Ui from './ui.js';\n\nconst cli = meow('', {importMeta: import.meta, flags: {limit: {type: 'number'}}});\n\nrender(<Ui limit={cli.flags.limit ?? 7} skinNumber={0} />);\n"),
    ("source/ui.tsx", "export default function Ui({ limit, skinNumber }: { limit: number; skinNumber: number }) {\n  return null;\n}\n"),
    ("tsconfig.json", "{ \"compilerOptions\": { \"baseUrl\": \".\", \"paths\": { \"*\": [\"node_modules/*\"] } } }"),
  ]);
  let (out, report) = migrate(&t);
  assert_eq!(out.text("app/routes/page.tsx").unwrap(), "import type { RootProps } from \"@generated/client\";\nimport Ui from \"@src/ui\";\n\nexport default function Page({ limit, skinNumber }: RootProps) {\n  return <Ui limit={limit} skinNumber={skinNumber} />;\n}\n");
  let loader = out.text("app/routes/page.loader.ts").unwrap();
  assert!(loader.contains("import meow from \"meow\";\n"), "a package behind a catch-all alias is imported as itself: {loader}");
  assert!(loader.contains("export async function load({ params }: Ctx"), "{loader}");
  assert!(loader.contains("\n  const cli = meow('', {importMeta: import.meta, flags: {limit: {type: 'number'}}});\n  return { limit: cli.flags.limit ?? 7, skinNumber: 0 };\n}\n"), "{loader}");
  assert!(report.packages.contains_key("meow"), "{:?}", report.packages.keys().collect::<Vec<_>>());
  assert_eq!(report.notes.iter().map(ToString::to_string).collect::<Vec<_>>(), ["source/cli.tsx:8: `render` passed `Ui` the props `limit` and `skinNumber`; `routes/page.loader.ts` returns them from the entry's statements and `routes/page.tsx` gives them to `Ui`"]);
}

#[test]
fn an_entry_that_declares_the_component_it_renders_is_kept_and_exports_it() {
  let t = tree(&[
    ("package.json", PACKAGE),
    ("lrn.tsx", "import React, { useState } from 'react';\nimport { render, Text, useInput } from 'ink';\nimport { readFileSync } from 'node:fs';\n\nconst cards = readFileSync('cards.txt', 'utf8');\n\nfunction AppMatch() {\n  const [n] = useState(0);\n  return <Text>{cards} {n}</Text>;\n}\n\nrender(<AppMatch />);\n"),
  ]);
  let (out, report) = migrate(&t);
  assert_eq!(out.text("app/src/lrn.tsx").unwrap(), "import React, { useState } from 'react';\nimport { Text, useInput } from \"@snapfire/fsr/terminal/ink\";\nimport { file } from \"@snapfire/fsr/host\";\n\nconst cards = file.read('cards.txt');\n\nexport function AppMatch() {\n  const [n] = useState(0);\n  return <Text>{cards} {n}</Text>;\n}\n", "{:?}", report.notes);
  assert_eq!(out.text("app/routes/page.tsx").unwrap(), "import { AppMatch } from \"@src/lrn\";\n\nexport default function Page() {\n  return <AppMatch />;\n}\n");
  assert!(report.notes.is_empty(), "{:?}", report.notes);
}

#[test]
fn an_entry_rendering_through_create_element_gets_a_page_with_a_component_name() {
  let t = tree(&[
    ("package.json", PACKAGE),
    ("source/cli.tsx", "import React from 'react';\nimport {render} from 'ink';\nimport ui from './ui.js';\n\nconst limit = 7;\nrender(React.createElement(ui, {limit}));\n"),
    ("source/ui.tsx", "export default function Ui({ limit }: { limit: number }) {\n  return null;\n}\n"),
  ]);
  let (out, report) = migrate(&t);
  assert_eq!(out.text("app/routes/page.tsx").unwrap(), "import Ui from \"@src/ui\";\n\nexport default function Page() {\n  return <Ui />;\n}\n", "{:?}", report.notes);
  assert_eq!(report.notes.iter().map(ToString::to_string).collect::<Vec<_>>(), ["source/cli.tsx:6: `render` passed `ui` the prop `limit`, read from the command line; `routes/page.tsx` renders it without them"]);
}

#[test]
fn an_entry_rendering_a_tree_of_imported_components_gets_that_tree() {
  let t = tree(&[
    ("package.json", PACKAGE),
    ("src/cli.tsx", "import React from 'react';\nimport { render } from 'ink';\nimport { App } from './terminal/App.js';\nimport { GameContext } from './terminal/components/GameContext.js';\nimport { Screen } from './terminal/components/Screen.js';\n\nrender(\n  <GameContext.Provider>\n    <Screen>\n      <App />\n    </Screen>\n  </GameContext.Provider>,\n  { exitOnCtrlC: true },\n);\n"),
    ("src/terminal/App.tsx", "export function App() { return null; }\n"),
    ("src/terminal/components/GameContext.tsx", "export const GameContext = { Provider: ({ children }) => children };\n"),
    ("src/terminal/components/Screen.tsx", "export function Screen({ children }) { return children; }\n"),
  ]);
  let (out, report) = migrate(&t);
  assert_eq!(out.text("app/routes/page.tsx").unwrap(), "import { App } from \"@src/terminal/App\";\nimport { GameContext } from \"@src/terminal/components/GameContext\";\nimport { Screen } from \"@src/terminal/components/Screen\";\n\nexport default function Page() {\n  return (\n    <GameContext.Provider>\n      <Screen>\n        <App />\n      </Screen>\n    </GameContext.Provider>\n  );\n}\n", "{:?}", report.notes);
  assert!(report.notes.is_empty(), "{:?}", report.notes);
}

#[test]
fn an_alias_declared_in_a_tsconfig_the_application_extends_is_rewritten() {
  let t = tree(&[
    ("package.json", PACKAGE),
    ("tsconfig.base.json", "{ \"compilerOptions\": { \"baseUrl\": \".\", \"paths\": { \"@app/*\": [\"src/*\"] } } }"),
    ("tsconfig.json", "{ \"extends\": \"./tsconfig.base.json\", \"compilerOptions\": { \"outDir\": \"dist\" } }"),
    ("src/cli.tsx", "import React from 'react';\nimport { render } from 'ink';\nimport App from '@app/ui/App';\n\nrender(<App />);\n"),
    ("src/ui/App.tsx", "import Header from '@app/ui/components/Header';\n\nexport default function App() { return <Header />; }\n"),
    ("src/ui/components/Header.tsx", "export default function Header() { return null; }\n"),
  ]);
  let (out, report) = migrate(&t);
  assert_eq!(out.text("app/src/ui/App.tsx").unwrap(), "import Header from '@src/ui/components/Header';\n\nexport default function App() { return <Header />; }\n", "{:?}", report.notes);
  assert_eq!(out.text("app/routes/page.tsx").unwrap(), "import App from \"@src/ui/App\";\n\nexport default function Page() {\n  return <App />;\n}\n");
}

#[test]
fn a_kept_entry_loses_an_if_that_chooses_what_to_render() {
  let t = tree(&[
    ("package.json", PACKAGE),
    ("lrn.tsx", "import React from 'react';\nimport { render, Text } from 'ink';\n\nconst mode = 'match';\n\nexport function AppMatch() {\n  return <Text>match</Text>;\n}\n\nfunction AppCards() {\n  return <Text>cards</Text>;\n}\n\nif (mode === 'match') {\n  render(<AppMatch />);\n} else {\n  render(<AppCards />);\n}\n"),
  ]);
  let (out, report) = migrate(&t);
  assert_eq!(out.text("app/src/lrn.tsx").unwrap(), "import React from 'react';\nimport { Text } from \"@snapfire/fsr/terminal/ink\";\n\nconst mode = 'match';\n\nexport function AppMatch() {\n  return <Text>match</Text>;\n}\n\nfunction AppCards() {\n  return <Text>cards</Text>;\n}\n", "{:?}", report.notes);
  assert_eq!(out.text("app/routes/page.tsx").unwrap(), "import { AppMatch } from \"@src/lrn\";\n\nexport default function Page() {\n  return <AppMatch />;\n}\n");
}


#[test]
fn the_entry_is_the_shallowest_file_that_renders_when_several_do() {
  let t = tree(&[
    ("package.json", PACKAGE),
    ("src/commands/commit.tsx", "import React from 'react';\nimport {render} from 'ink';\nimport {Commit} from '../ui/Commit';\n\nexport function runCommit() {\n  render(<Commit />);\n}\n"),
    ("src/index.ts", "import React from 'react';\nimport {render} from 'ink';\nimport {App} from './ui/App';\n\nrender(React.createElement(App));\n"),
    ("src/ui/App.tsx", "import React from 'react';\nimport {Text} from 'ink';\n\nexport function App() {\n  return <Text>app</Text>;\n}\n"),
    ("src/ui/Commit.tsx", "import React from 'react';\nimport {Text} from 'ink';\n\nexport function Commit() {\n  return <Text>commit</Text>;\n}\n"),
  ]);
  let (out, report) = migrate(&t);
  assert_eq!(out.text("app/routes/page.tsx").unwrap(), "import { App } from \"@src/ui/App\";\n\nexport default function Page() {\n  return <App />;\n}\n", "{:?}", report.notes);
}

#[test]
fn the_last_render_in_the_entry_is_the_page_and_the_statements_before_it_keep_their_shape() {
  let t = tree(&[
    ("package.json", PACKAGE),
    ("source/cli.tsx", "import React from 'react';\nimport {render} from 'ink';\nimport Picker from './picker.js';\nimport App from './app.js';\n\nasync function main() {\n  if (process.argv.includes('--pick')) {\n    render(<Picker onPick={() => {}} />);\n    return;\n  }\n  const config = {\n    verbose: true,\n\n    name: 'x',\n  };\n  render(<App config={config} />);\n}\n\nmain();\n"),
    ("source/picker.tsx", "export default function Picker({ onPick }: { onPick: () => void }) {\n  return null;\n}\n"),
    ("source/app.tsx", "export default function App({ config }: { config: unknown }) {\n  return null;\n}\n"),
  ]);
  let (out, report) = migrate(&t);
  assert_eq!(out.text("app/routes/page.tsx").unwrap(), "import type { RootProps } from \"@generated/client\";\nimport App from \"@src/app\";\n\nexport default function Page({ config }: RootProps) {\n  return <App config={config} />;\n}\n");
  let loader = out.text("app/routes/page.loader.ts").unwrap();
  assert!(loader.contains("\n  if (system.argv().includes('--pick')) {\n    return Response.redirect(\"/picker\");\n  }\n  const config = {\n    verbose: true,\n\n    name: 'x',\n  };\n  return { config };\n}\n"), "{loader}");
  assert!(!loader.lines().any(|l| l.ends_with(' ')), "a blank line inside a copied statement stays blank: {loader:?}");
  assert!(!loader.contains("Picker"), "the loader imports nothing only the other page reads: {loader}");
  assert_eq!(out.text("app/routes/picker/page.tsx").unwrap(), "import Picker from \"@src/picker\";\n\nexport default function Page() {\n  return <Picker onPick={() => {}} />;\n}\n");
  assert!(report.notes.iter().any(|n| n.to_string() == "source/cli.tsx:8: `render` is called here too; `Picker` is the page at `/picker` and `routes/page.loader.ts` redirects to it"), "{:?}", report.notes);
}

#[test]
fn a_render_in_another_function_is_a_page_of_its_own_with_the_redirect_left_to_write() {
  let t = tree(&[
    ("package.json", PACKAGE),
    ("source/cli.tsx", "import React from 'react';\nimport {render} from 'ink';\nimport InstallPicker from './picker.js';\nimport App from './app.js';\n\nfunction choose(candidates: string[]) {\n  const sorted = candidates.slice().sort();\n  render(<InstallPicker candidates={sorted} />);\n}\n\nasync function main() {\n  const mode = 'x';\n  render(<App mode={mode} />);\n}\n\nmain();\n"),
    ("source/picker.tsx", "export default function InstallPicker({ candidates }: { candidates: string[] }) {\n  return null;\n}\n"),
    ("source/app.tsx", "export default function App({ mode }: { mode: string }) {\n  return null;\n}\n"),
  ]);
  let (out, report) = migrate(&t);
  assert_eq!(out.text("app/routes/install-picker/page.tsx").unwrap(), "import type { InstallPickerProps } from \"@generated/client\";\nimport InstallPicker from \"@src/picker\";\n\nexport default function Page({ candidates }: InstallPickerProps) {\n  return <InstallPicker candidates={candidates} />;\n}\n");
  let loader = out.text("app/routes/install-picker/page.loader.ts").unwrap();
  assert!(loader.contains("export async function load({ params }: Ctx<\"/install-picker\">) {\n  const { candidates } = params;\n  const sorted = candidates.slice().sort();\n  return { candidates: sorted };\n}\n"), "{loader}");
  assert!(out.text("app/routes/page.loader.ts").unwrap().contains("  const mode = 'x';\n  return { mode };\n"));
  assert!(report.notes.iter().any(|n| n.to_string() == "source/cli.tsx:8: `render` is called here too; `InstallPicker` is the page at `/install-picker`, which a loader reaches with `Response.redirect(\"/install-picker\")`"), "{:?}", report.notes);
}

#[test]
fn an_entry_that_awaits_ink_and_its_component_from_dynamic_imports_gets_a_page_and_a_loader() {
  let t = tree(&[
    ("package.json", PACKAGE),
    ("source/cli.tsx", "import React from 'react';\n\nexport async function main() {\n  const [{render}, {default: App}] = await Promise.all([\n    import('ink'),\n    import('./app.js'),\n  ]);\n  const cwd = process.cwd();\n  render(<App cwd={cwd} />);\n}\n\nmain();\n"),
    ("source/app.tsx", "export default function App({ cwd }: { cwd: string }) {\n  return null;\n}\n"),
  ]);
  let (out, report) = migrate(&t);
  assert_eq!(out.text("app/routes/page.tsx").unwrap(), "import type { RootProps } from \"@generated/client\";\nimport App from \"@src/app\";\n\nexport default function Page({ cwd }: RootProps) {\n  return <App cwd={cwd} />;\n}\n", "{:?}", report.notes);
  let loader = out.text("app/routes/page.loader.ts").unwrap();
  assert!(loader.contains("export async function load({ params }: Ctx<\"/\">) {\n  const cwd = system.cwd();\n  return { cwd };\n}\n"), "the import binding is not a loader statement: {loader}");
}

#[test]
fn an_entry_that_awaits_render_alone_from_a_dynamic_import_gets_a_page() {
  let t = tree(&[
    ("package.json", PACKAGE),
    ("source/cli.tsx", "import React from 'react';\nimport Ui from './ui.js';\n\nasync function main() {\n  const {render} = await import('ink');\n  render(<Ui />);\n}\n\nmain();\n"),
    ("source/ui.tsx", "export default function Ui() {\n  return null;\n}\n"),
  ]);
  let (out, report) = migrate(&t);
  assert_eq!(out.text("app/routes/page.tsx").unwrap(), "import Ui from \"@src/ui\";\n\nexport default function Page() {\n  return <Ui />;\n}\n", "{:?}", report.notes);
}

#[test]
fn a_local_function_and_constant_the_loader_body_reads_come_along_with_what_they_read() {
  let t = tree(&[
    ("package.json", PACKAGE),
    ("source/cli.tsx", "import React from 'react';\nimport {render} from 'ink';\nimport {join} from 'node:path';\nimport App from './app.js';\n\nconst NAME = 'tool';\n\nfunction getInvocationCommand(): string {\n  return join('bin', NAME);\n}\n\nfunction unused() {\n  return 1;\n}\n\nasync function main() {\n  const command = getInvocationCommand();\n  render(<App command={command} />);\n}\n\nmain();\n"),
    ("source/app.tsx", "export default function App({ command }: { command: string }) {\n  return null;\n}\n"),
  ]);
  let (out, report) = migrate(&t);
  let loader = out.text("app/routes/page.loader.ts").unwrap();
  assert!(loader.contains("\nconst NAME = 'tool';\n\nfunction getInvocationCommand(): string {\n  return path.join('bin', NAME);\n}\n\nexport async function load("), "{loader}\n{:?}", report.notes);
  assert!(loader.contains("import { path } from \"@snapfire/fsr/host\";"), "{loader}");
  assert!(!loader.contains("function unused") && !loader.contains("async function main"), "{loader}");
}

#[test]
fn a_commonjs_application_is_refused_naming_each_file_and_what_makes_it_commonjs() {
  let t = tree(&[
    ("package.json", r#"{ "name": "turdle", "bin": "cli.js", "dependencies": { "ink": "^3", "react": "^17", "import-jsx": "^4" } }"#),
    ("cli.js", "#!/usr/bin/env node\nconst importJsx = require('import-jsx');\nconst { render } = require('ink');\nconst ui = importJsx('./ui');\nrender(React.createElement(ui));\n"),
    ("ui.js", "const React = require('react');\nmodule.exports = () => null;\n"),
    ("source/game.js", "exports.start = () => 1;\n"),
    ("babel.config.js", "module.exports = { presets: [] };\n"),
  ]);
  let (out, report) = migrate(&t);
  let refused: Vec<String> = report.refusals.iter().map(ToString::to_string).collect();
  assert_eq!(refused, ["cli.js:2: `require`, which is CommonJS; fsr migrate reads ES modules, `import` and `export`", "source/game.js:1: `exports.start =`, which is CommonJS; fsr migrate reads ES modules, `import` and `export`", "ui.js:1: `require`, which is CommonJS; fsr migrate reads ES modules, `import` and `export`"], "{:?}", report.notes);
  assert!(report.passes.is_empty() && out.text("app/routes/page.tsx").is_none());
}

#[test]
fn a_render_whose_props_come_from_what_renders_another_page_is_noted_and_no_page_is_written() {
  let t = tree(&[
    ("package.json", PACKAGE),
    ("source/cli.tsx", "import React from 'react';\nimport {render} from 'ink';\nimport Picker from './picker.js';\nimport App from './app.js';\n\nfunction choose(candidates: string[]) {\n  const onPick = (picked: string) => {\n    start(picked);\n  };\n  render(<Picker candidates={candidates} onPick={onPick} />);\n}\n\nfunction start(mode: string) {\n  render(<App mode={mode} />);\n}\n\nchoose(['a']);\n"),
    ("source/picker.tsx", "export default function Picker({ candidates, onPick }: { candidates: string[]; onPick: (picked: string) => void }) {\n  return null;\n}\n"),
    ("source/app.tsx", "export default function App({ mode }: { mode: string }) {\n  return null;\n}\n"),
  ]);
  let (out, report) = migrate(&t);
  assert!(out.text("app/routes/page.tsx").unwrap().contains("<App mode={mode} />"));
  assert!(out.text("app/routes/picker/page.tsx").is_none() && out.text("app/routes/picker/page.loader.ts").is_none());
  assert!(report.notes.iter().any(|n| n.to_string() == "source/cli.tsx:10: `render` is called here too; `Picker` would be the page at `/picker`, but what gives it its props renders another page, so it is left to write"), "{:?}", report.notes);
}

#[test]
fn a_top_level_statement_before_render_is_written_once_in_the_loader() {
  let t = tree(&[
    ("package.json", PACKAGE),
    ("source/cli.tsx", "#!/usr/bin/env node\nimport React from \"react\";\nimport { render } from \"ink\";\nimport os from \"node:os\";\nimport path from \"node:path\";\nimport App from \"./app.js\";\n\nconst dir = process.env.NOTES_DIR ?? path.join(os.homedir(), \"notes\");\n\nrender(<App dir={dir} />);\n"),
    ("source/app.tsx", "export default function App({ dir }: { dir: string }) {\n  return null;\n}\n"),
  ]);
  let (out, report) = migrate(&t);
  assert_eq!(
    out.text("app/routes/page.loader.ts").unwrap(),
    "import type { Ctx } from \"@snapfire/fsr/host\";\nimport { path } from \"@snapfire/fsr/host\";\nimport { system } from \"@snapfire/fsr/terminal\";\n\nexport async function load({ params }: Ctx<\"/\">) {\n  const dir = system.env(\"NOTES_DIR\") ?? path.join(system.home(), \"notes\");\n  return { dir };\n}\n",
    "{:?}",
    report.notes
  );
}

#[test]
fn a_top_level_function_a_statement_before_render_reads_is_written_once_in_the_loader() {
  let t = tree(&[
    ("package.json", PACKAGE),
    ("source/cli.tsx", "import React from 'react';\nimport {render} from 'ink';\nimport App from './app.js';\n\nfunction pick(): number {\n  return 3;\n}\n\nconst limit = pick();\n\nrender(<App limit={limit} />);\n\nfunction later(): number {\n  return limit;\n}\n"),
    ("source/app.tsx", "export default function App({ limit }: { limit: number }) {\n  return null;\n}\n"),
  ]);
  let (out, report) = migrate(&t);
  let loader = out.text("app/routes/page.loader.ts").unwrap();
  assert_eq!(loader.matches("function pick()").count(), 1, "{loader}\n{:?}", report.notes);
  assert_eq!(loader.matches("const limit = pick();").count(), 1, "{loader}");
  assert!(loader.contains("  const limit = pick();\n  return { limit };\n}\n"), "{loader}");
  assert!(!loader.contains("function later"), "{loader}");
}

#[test]
fn a_top_level_declaration_after_render_that_the_loader_reads_is_carried_above_load() {
  let t = tree(&[
    ("package.json", PACKAGE),
    ("source/cli.tsx", "import React from 'react';\nimport {render} from 'ink';\nimport App from './app.js';\n\nconst limit = pick();\n\nrender(<App limit={limit} />);\n\nfunction pick(): number {\n  return 3;\n}\n"),
    ("source/app.tsx", "export default function App({ limit }: { limit: number }) {\n  return null;\n}\n"),
  ]);
  let (out, report) = migrate(&t);
  let loader = out.text("app/routes/page.loader.ts").unwrap();
  assert!(loader.contains("\nfunction pick(): number {\n  return 3;\n}\n\nexport async function load("), "{loader}\n{:?}", report.notes);
  assert_eq!(loader.matches("const limit = pick();").count(), 1, "{loader}");
}

#[test]
fn a_top_level_constant_before_render_that_a_carried_function_reads_is_carried_with_it() {
  let t = tree(&[
    ("package.json", PACKAGE),
    ("source/cli.tsx", "import React from 'react';\nimport {render} from 'ink';\nimport App from './app.js';\n\nconst base = 3;\n\nrender(<App limit={twice()} />);\n\nfunction twice(): number {\n  return base * 2;\n}\n"),
    ("source/app.tsx", "export default function App({ limit }: { limit: number }) {\n  return null;\n}\n"),
  ]);
  let (out, report) = migrate(&t);
  let loader = out.text("app/routes/page.loader.ts").unwrap();
  assert!(loader.contains("\nconst base = 3;\n\nfunction twice(): number {\n  return base * 2;\n}\n\nexport async function load({ params }: Ctx<\"/\">) {\n  return { limit: twice() };\n}\n"), "{loader}\n{:?}", report.notes);
}
