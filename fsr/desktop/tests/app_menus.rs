//! The page's own menus: what it asks for over the bridge and how a click comes back.

use snapfire_fsr_desktop::{AppItem, AppMenu, BRIDGE_SCRIPT, Command, Effect, MenuRole, Method, Platform, Standard, bar, bridge_call, check_menus, effect, menu_script, menus, menus_json, shortcut};

fn action(id: &str, label: &str, shortcut: Option<&str>) -> AppItem {
  AppItem::Action { id: id.to_owned(), label: label.to_owned(), shortcut: shortcut.map(str::to_owned), enabled: true }
}

#[test]
fn the_page_sets_its_menus_with_items_separators_and_submenus() {
  let body = r#"{"id":3,"method":"setMenus","args":{"menus":[
    {"title":"File","items":[
      {"id":"new","label":"New project","shortcut":"CmdOrCtrl+N"},
      {"separator":true},
      {"label":"Open recent","items":[{"id":"recent:0","label":"game.ftpp"},{"id":"recent:1","label":"old.ftpp","enabled":false}]}
    ]},
    {"title":"Help","items":[{"id":"about","label":"About","shortcut":"F1"}]}
  ]}}"#;
  let call = bridge_call(body).unwrap();
  assert_eq!(call.id, 3);
  let expected = vec![
    AppMenu {
      title: "File".to_owned(),
      role: None,
      items: vec![
        action("new", "New project", Some("CmdOrCtrl+N")),
        AppItem::Separator,
        AppItem::Submenu {
          label: "Open recent".to_owned(),
          items: vec![action("recent:0", "game.ftpp", None), AppItem::Action { id: "recent:1".to_owned(), label: "old.ftpp".to_owned(), shortcut: None, enabled: false }],
        },
      ],
    },
    AppMenu { title: "Help".to_owned(), role: None, items: vec![action("about", "About", Some("F1"))] },
  ];
  assert_eq!(call.method, Method::SetMenus { menus: expected });
}

#[test]
fn no_menus_clears_the_pages_menus() {
  let call = bridge_call(r#"{"id":4,"method":"setMenus","args":{"menus":[]}}"#).unwrap();
  assert_eq!(call.method, Method::SetMenus { menus: Vec::new() });
}

#[test]
fn a_menu_item_without_an_id_or_a_label_is_refused_with_the_calls_id() {
  let (id, why) = bridge_call(r#"{"id":5,"method":"setMenus","args":{"menus":[{"title":"File","items":[{"label":"New"}]}]}}"#).unwrap_err();
  assert_eq!(id, Some(5));
  assert!(why.contains("id"), "{why}");
  let (_, why) = bridge_call(r#"{"id":6,"method":"setMenus","args":{"menus":[{"items":[]}]}}"#).unwrap_err();
  assert!(why.contains("title"), "{why}");
}

#[test]
fn a_shortcut_the_menu_bar_cannot_read_or_an_id_used_twice_is_refused() {
  let bad = vec![AppMenu { title: "File".to_owned(), role: None, items: vec![action("save", "Save", Some("Cmd+Nope"))] }];
  let why = check_menus(&bad).unwrap_err();
  assert!(why.contains("Cmd+Nope") && why.contains("save"), "{why}");
  let twice = vec![
    AppMenu { title: "File".to_owned(), role: None, items: vec![action("save", "Save", None)] },
    AppMenu { title: "Edit".to_owned(), role: None, items: vec![AppItem::Submenu { label: "More".to_owned(), items: vec![action("save", "Save again", None)] }] },
  ];
  let why = check_menus(&twice).unwrap_err();
  assert!(why.contains("save"), "{why}");
  let good = vec![AppMenu { title: "File".to_owned(), role: None, items: vec![action("save", "Save", Some("CmdOrCtrl+S")), action("saveAs", "Save as", Some("CmdOrCtrl+Shift+N")), action("about", "About", Some("F1"))] }];
  assert_eq!(check_menus(&good), Ok(()));
}

#[test]
fn a_click_on_the_pages_menu_reaches_every_listener_by_id() {
  assert!(BRIDGE_SCRIPT.contains("onMenu(listener)"), "{BRIDGE_SCRIPT}");
  assert!(BRIDGE_SCRIPT.contains("menu(id){"), "{BRIDGE_SCRIPT}");
  assert_eq!(menu_script("recent:<0>"), r#"window.__sfDesktop&&window.__sfDesktop.menu("recent:\u003c0>")"#);
}

#[test]
fn the_page_composes_standard_items_by_role_and_marks_help_and_window_menus() {
  let body = r#"{"id":7,"method":"setMenus","args":{"menus":[
    {"title":"fsrfxr","items":[{"role":"about"},{"separator":true},{"role":"quit"}]},
    {"title":"Edit","items":[{"role":"undo"},{"role":"redo"},{"separator":true},{"role":"cut"},{"role":"copy"},{"role":"paste"},{"role":"selectAll"}]},
    {"title":"Window","role":"window","items":[{"role":"minimize"},{"role":"zoom"},{"separator":true},{"role":"bringAllToFront"}]},
    {"title":"Help","role":"help","items":[{"id":"help:support","label":"fsrfxr Support"}]}
  ]}}"#;
  let call = bridge_call(body).unwrap();
  let Method::SetMenus { menus } = call.method else { panic!("setMenus") };
  let titles: Vec<(&str, Option<MenuRole>)> = menus.iter().map(|m| (m.title.as_str(), m.role)).collect();
  assert_eq!(titles, [("fsrfxr", None), ("Edit", None), ("Window", Some(MenuRole::Window)), ("Help", Some(MenuRole::Help))]);
  assert_eq!(menus[0].items, [AppItem::Standard(Standard::About), AppItem::Separator, AppItem::Standard(Standard::Quit)]);
  assert_eq!(menus[2].items, [AppItem::Standard(Standard::Minimize), AppItem::Standard(Standard::Zoom), AppItem::Separator, AppItem::Standard(Standard::BringAllToFront)]);
  assert_eq!(menus[3].items, [action("help:support", "fsrfxr Support", None)]);
}

#[test]
fn an_unknown_item_or_menu_role_is_refused_with_the_calls_id() {
  let (id, why) = bridge_call(r#"{"id":8,"method":"setMenus","args":{"menus":[{"title":"Edit","items":[{"role":"teleport"}]}]}}"#).unwrap_err();
  assert_eq!(id, Some(8));
  assert!(why.contains("teleport"), "{why}");
  let (_, why) = bridge_call(r#"{"id":9,"method":"setMenus","args":{"menus":[{"title":"Extras","role":"sidebar","items":[]}]}}"#).unwrap_err();
  assert!(why.contains("sidebar"), "{why}");
}

#[test]
fn the_pages_menus_are_the_whole_bar_in_the_pages_order() {
  let page = vec![
    AppMenu { title: "fsrfxr".to_owned(), role: None, items: vec![AppItem::Standard(Standard::About), AppItem::Standard(Standard::Quit)] },
    AppMenu { title: "Edit".to_owned(), role: None, items: vec![AppItem::Standard(Standard::Copy)] },
    AppMenu { title: "Help".to_owned(), role: Some(MenuRole::Help), items: vec![action("help:support", "fsrfxr Support", None)] },
  ];
  assert_eq!(bar(Platform::MacOs, "fsrfxr", false, &page), page);
}

#[test]
fn no_page_menus_is_the_default_bar() {
  assert_eq!(bar(Platform::MacOs, "fsrfxr", true, &[]), menus(Platform::MacOs, "fsrfxr", true));
}

#[test]
fn the_agents_item_is_left_out_when_the_app_has_no_tools() {
  let page = vec![AppMenu { title: "fsrfxr".to_owned(), role: None, items: vec![AppItem::Standard(Standard::About), AppItem::Standard(Standard::Agents), AppItem::Standard(Standard::Quit)] }];
  assert_eq!(bar(Platform::MacOs, "fsrfxr", false, &page)[0].items, [AppItem::Standard(Standard::About), AppItem::Standard(Standard::Quit)]);
  assert_eq!(bar(Platform::MacOs, "fsrfxr", true, &page), page);
}

#[test]
fn the_page_reads_the_default_bar_in_the_form_it_sends() {
  let call = bridge_call(r#"{"id":10,"method":"defaultMenus"}"#).unwrap();
  assert_eq!(call.method, Method::DefaultMenus);
  let default = menus(Platform::MacOs, "fsrfxr", true);
  let sent = format!(r#"{{"id":11,"method":"setMenus","args":{{"menus":{}}}}}"#, menus_json(&default));
  assert_eq!(bridge_call(&sent).unwrap().method, Method::SetMenus { menus: default });
}

#[test]
fn the_help_item_opens_the_apps_help_book() {
  let call = bridge_call(r#"{"id":12,"method":"setMenus","args":{"menus":[{"title":"Help","role":"help","items":[{"role":"help"}]}]}}"#).unwrap();
  let Method::SetMenus { menus } = call.method else { panic!("setMenus") };
  assert_eq!(menus[0].items, [AppItem::Standard(Standard::Help)]);
  assert_eq!(Standard::Help.command(), Some(Command::Help));
  assert_eq!(effect(Command::Help), Effect::Help);
  let keys = shortcut(Command::Help, Platform::MacOs).unwrap();
  assert!(keys.parse::<muda::accelerator::Accelerator>().is_ok(), "{keys}");
}
