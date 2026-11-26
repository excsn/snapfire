use snapfire_tailwind::{CompileOptions, Compiler};

#[test]
fn the_candidates_an_inline_source_lists_are_read_back_expanded() {
  let css = "@import \"tailwindcss\";\n@source inline(\"rarity-{common,rare} bg-{red,blue}-500\");\n@source not inline(\"bg-red-500\");\n";
  let compiler = Compiler::new(css, CompileOptions::default().banner(false)).unwrap();
  assert_eq!(compiler.inline_candidates(), ["rarity-common", "rarity-rare", "bg-blue-500"], "a negated candidate is not listed");
}
