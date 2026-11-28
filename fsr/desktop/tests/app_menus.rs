//! The page's own menus: what it asks for over the bridge and how a click comes back.

use snapfire_fsr_desktop::{AppItem, AppMenu, BRIDGE_SCRIPT, Method, bridge_call, check_menus, menu_script};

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
      items: vec![
        action("new", "New project", Some("CmdOrCtrl+N")),
        AppItem::Separator,
        AppItem::Submenu {
          label: "Open recent".to_owned(),
          items: vec![action("recent:0", "game.ftpp", None), AppItem::Action { id: "recent:1".to_owned(), label: "old.ftpp".to_owned(), shortcut: None, enabled: false }],
        },
      ],
    },
    AppMenu { title: "Help".to_owned(), items: vec![action("about", "About", Some("F1"))] },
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
  let bad = vec![AppMenu { title: "File".to_owned(), items: vec![action("save", "Save", Some("Cmd+Nope"))] }];
  let why = check_menus(&bad).unwrap_err();
  assert!(why.contains("Cmd+Nope") && why.contains("save"), "{why}");
  let twice = vec![
    AppMenu { title: "File".to_owned(), items: vec![action("save", "Save", None)] },
    AppMenu { title: "Edit".to_owned(), items: vec![AppItem::Submenu { label: "More".to_owned(), items: vec![action("save", "Save again", None)] }] },
  ];
  let why = check_menus(&twice).unwrap_err();
  assert!(why.contains("save"), "{why}");
  let good = vec![AppMenu { title: "File".to_owned(), items: vec![action("save", "Save", Some("CmdOrCtrl+S")), action("saveAs", "Save as", Some("CmdOrCtrl+Shift+N")), action("about", "About", Some("F1"))] }];
  assert_eq!(check_menus(&good), Ok(()));
}

#[test]
fn a_click_on_the_pages_menu_reaches_every_listener_by_id() {
  assert!(BRIDGE_SCRIPT.contains("onMenu(listener)"), "{BRIDGE_SCRIPT}");
  assert!(BRIDGE_SCRIPT.contains("menu(id){"), "{BRIDGE_SCRIPT}");
  assert_eq!(menu_script("recent:<0>"), r#"window.__sfDesktop&&window.__sfDesktop.menu("recent:\u003c0>")"#);
}
