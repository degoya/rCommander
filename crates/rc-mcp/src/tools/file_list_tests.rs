use std::fs;

use rc_engine::{CommandClass, Engine, ListMode, PanelId, spec};
use rmcp::{handler::server::wrapper::Parameters, model::CallToolResult};
use serde_json::Value;

use super::{
    ColumnParams, FavoritesFoldParams, FavoritesMoveParams, InspectorFoldParams,
    InspectorSectionArg, MaskParams, ModeArg, OpenParams, SectionArg, SelectAction, SelectParams,
    SetViewParams, ShowHiddenParams, ShowTreeParams, SortKeyArg, SortParams,
};
use crate::test_support::{Fixture, hidden_file};
use crate::{RcMcpServer, coverage::command_of};

fn body(result: &CallToolResult) -> Value {
    let text = result
        .content
        .first()
        .and_then(|content| content.as_text())
        .map(|text| text.text.clone())
        .expect("text");
    serde_json::from_str(&text).expect("json")
}

/// `sub/`, `a.txt` (3 bytes), `b.md` (1 byte), `.hidden` (hidden on every platform).
async fn server() -> (tempfile::TempDir, RcMcpServer, Engine) {
    let fixture = Fixture::new();
    let root = fixture.root();
    fs::create_dir(root.join("sub")).expect("mkdir");
    fs::write(root.join("a.txt"), b"aaa").expect("write");
    fs::write(root.join("b.md"), b"b").expect("write");
    hidden_file(&root.join(".hidden"), "h");
    let built = fixture.build().await;
    let server = built.server();
    (built.root, server, built.engine)
}

fn mask(mask: Option<&str>) -> Parameters<MaskParams> {
    Parameters(MaskParams {
        mask: mask.map(str::to_owned),
        panel: None,
    })
}

/// Num+ and Num- through MCP: files only, unless the mask ends in a backslash.
#[tokio::test]
async fn masks_select_and_deselect_files_as_num_plus_and_num_minus() {
    let (_root, server, _engine) = server().await;
    let selection = |result: &CallToolResult| body(result)["selection"].clone();
    let txt = server
        .panel_select_by_mask(mask(Some("*.txt")))
        .await
        .expect("answer");
    assert_eq!(selection(&txt), serde_json::json!(["a.txt"]));
    let every_file = server
        .panel_select_by_mask(mask(None))
        .await
        .expect("answer");
    assert_eq!(selection(&every_file), serde_json::json!(["a.txt", "b.md"]));
    let dirs = server
        .panel_select_by_mask(mask(Some("*\\")))
        .await
        .expect("answer");
    assert_eq!(
        selection(&dirs),
        serde_json::json!(["a.txt", "b.md", "sub"])
    );
    let fewer = server
        .panel_deselect_by_mask(mask(Some("*.*|*.md")))
        .await
        .expect("answer");
    assert_eq!(selection(&fewer), serde_json::json!(["b.md", "sub"]));
}

#[tokio::test]
async fn panel_select_changes_the_whole_selection() {
    let (_root, server, _engine) = server().await;
    let action = |action| {
        Parameters(SelectParams {
            action,
            panel: None,
        })
    };
    let all = body(
        &server
            .panel_select(action(SelectAction::All))
            .await
            .expect("answer"),
    );
    assert_eq!(
        all["selection"],
        serde_json::json!(["a.txt", "b.md", "sub"])
    );
    let none = body(
        &server
            .panel_select(action(SelectAction::None))
            .await
            .expect("answer"),
    );
    assert_eq!(none["selection"], serde_json::json!([]));
}

#[tokio::test]
async fn sort_view_and_hidden_change_the_panel() {
    let (_root, server, engine) = server().await;
    let sorted = body(
        &server
            .panel_sort(Parameters(SortParams {
                key: SortKeyArg::Size,
                field: None,
                descending: None,
                panel: None,
            }))
            .await
            .expect("answer"),
    );
    assert_eq!(
        sorted["sort"],
        serde_json::json!({ "by": "size", "descending": true })
    );
    let names: Vec<String> = engine
        .panel(PanelId::Left)
        .entries
        .iter()
        .map(|entry| entry.name.clone())
        .collect();
    assert_eq!(names, ["sub", "a.txt", "b.md"]);

    let brief = body(
        &server
            .panel_set_view(Parameters(SetViewParams {
                mode: ModeArg::Brief,
                set: None,
                panel: None,
            }))
            .await
            .expect("answer"),
    );
    assert_eq!(brief["mode"], "brief");

    // The thumbnails (RC-100-89): the same entries, in the window's grid.
    let thumbnails = body(
        &server
            .panel_set_view(Parameters(SetViewParams {
                mode: ModeArg::Thumbnails,
                set: None,
                panel: None,
            }))
            .await
            .expect("answer"),
    );
    assert_eq!(thumbnails["mode"], "thumbnails");
    assert_eq!(engine.panel(PanelId::Left).mode, ListMode::Thumbnails);

    let shown = body(
        &server
            .panel_show_hidden(Parameters(ShowHiddenParams { show: Some(true) }))
            .await
            .expect("answer"),
    );
    assert_eq!(
        (shown["show_hidden"].clone(), shown["entry_count"].clone()),
        (Value::Bool(true), Value::from(4))
    );
}

/// Ctrl+F8 through MCP (RC-100-88): the tree in the panel's place and back; the folder stays.
#[tokio::test]
async fn panel_show_tree_switches_between_the_tree_and_the_files() {
    let (root, server, _engine) = server().await;
    let show = |show| {
        Parameters(ShowTreeParams {
            show,
            panel: Some(super::super::panels::PanelArg::Right),
        })
    };
    let tree = body(&server.panel_show_tree(show(None)).await.expect("answer"));
    assert_eq!(
        (tree["view"].clone(), tree["panel"].clone()),
        ("tree".into(), "right".into())
    );
    assert_eq!(
        tree["path"]["path"],
        root.path().to_string_lossy().as_ref(),
        "the panel keeps its folder"
    );
    let files = body(
        &server
            .panel_show_tree(show(Some(false)))
            .await
            .expect("answer"),
    );
    assert_eq!(files["view"], "files");
}

/// RC-120-39: the columns' tools announce their column to the window, which keeps what shows,
/// and answer the active panel's state.
#[tokio::test]
async fn the_column_tools_announce_their_column_to_the_window() {
    let (_root, server, engine) = server().await;
    let mut events = engine.subscribe();
    let mut announced = || loop {
        if let rc_engine::EngineEvent::DockColumn { column, shown } =
            events.try_recv().expect("an event")
        {
            break (column, shown);
        }
    };
    let shown = server
        .view_favorites_column(Parameters(ColumnParams { shown: Some(true) }))
        .await
        .expect("answer");
    assert!(
        body(&shown)["panel"].is_string(),
        "the active panel's state"
    );
    assert_eq!(announced(), (rc_engine::DockColumn::Favorites, Some(true)));
    server
        .view_preview_column(Parameters(ColumnParams { shown: None }))
        .await
        .expect("answer");
    assert_eq!(announced(), (rc_engine::DockColumn::Preview, None));
    server
        .view_preview_inspector(Parameters(ColumnParams { shown: Some(false) }))
        .await
        .expect("answer");
    assert_eq!(announced(), (rc_engine::DockColumn::Inspector, Some(false)));
}

/// The sections' tools announce the section and what is asked to the window, which keeps the
/// folds and the order, and answer the active panel's state.
#[tokio::test]
async fn the_favorites_tools_announce_their_section_to_the_window() {
    let (_root, server, engine) = server().await;
    let mut events = engine.subscribe();
    let mut announced = || loop {
        match events.try_recv().expect("an event") {
            rc_engine::EngineEvent::FavoritesFold { section, folded } => {
                break (section, folded, None);
            }
            rc_engine::EngineEvent::FavoritesMove { section, before } => {
                break (section, None, before);
            }
            _ => {}
        }
    };
    let answer = server
        .view_favorites_fold(Parameters(FavoritesFoldParams {
            section: SectionArg::Shares,
            folded: Some(true),
        }))
        .await
        .expect("answer");
    assert!(
        body(&answer)["panel"].is_string(),
        "the active panel's state"
    );
    assert_eq!(
        announced(),
        (rc_engine::FavoritesSection::Shares, Some(true), None)
    );
    server
        .view_favorites_move(Parameters(FavoritesMoveParams {
            section: SectionArg::Shares,
            before: Some(SectionArg::Devices),
        }))
        .await
        .expect("answer");
    assert_eq!(
        announced(),
        (
            rc_engine::FavoritesSection::Shares,
            None,
            Some(rc_engine::FavoritesSection::Devices)
        )
    );
}

#[test]
fn the_favorites_tools_refuse_a_section_that_is_none_and_arguments_they_do_not_take() {
    let fold = |text: &str| serde_json::from_str::<FavoritesFoldParams>(text);
    assert!(fold(r#"{"section":"devices"}"#).is_ok());
    let unknown = fold(r#"{"section":"drives"}"#).expect_err("no such section");
    assert!(unknown.to_string().contains("unknown variant"), "{unknown}");
    assert!(fold(r#"{"section":"devices","shown":true}"#).is_err());
    assert!(fold("{}").is_err(), "the section is required");
    let moved = |text: &str| serde_json::from_str::<FavoritesMoveParams>(text);
    assert!(moved(r#"{"section":"shares"}"#).is_ok());
    assert!(moved(r#"{"section":"shares","before":"nowhere"}"#).is_err());
    assert!(moved(r#"{"section":"shares","after":"devices"}"#).is_err());
}

/// The inspector's fold tool announces the section and what is asked, and an omitted section is
/// every one.
#[tokio::test]
async fn the_inspector_tool_announces_its_fold_to_the_window() {
    let (_root, server, engine) = server().await;
    let mut events = engine.subscribe();
    let mut announced = || loop {
        if let rc_engine::EngineEvent::FoldInspector { section, folded } =
            events.try_recv().expect("an event")
        {
            break (section, folded);
        }
    };
    let answer = server
        .view_fold_preview_inspector(Parameters(InspectorFoldParams {
            section: Some(InspectorSectionArg::Permissions),
            folded: Some(true),
        }))
        .await
        .expect("answer");
    assert!(
        body(&answer)["panel"].is_string(),
        "the active panel's state"
    );
    assert_eq!(
        announced(),
        (Some(rc_engine::InspectorSection::Permissions), Some(true))
    );
    server
        .view_fold_preview_inspector(Parameters(InspectorFoldParams {
            section: None,
            folded: None,
        }))
        .await
        .expect("answer");
    assert_eq!(announced(), (None, None));
}

/// A section that does not exist is refused, not read as every section.
#[test]
fn the_inspector_tool_refuses_an_unknown_section() {
    let owner = serde_json::json!({ "section": "owner" });
    assert!(serde_json::from_value::<InspectorFoldParams>(owner).is_err());
    let general = serde_json::json!({ "section": "general" });
    assert!(serde_json::from_value::<InspectorFoldParams>(general).is_ok());
}

/// A directory only: a file would really be handed to the system here.
#[tokio::test]
async fn file_open_enters_a_directory() {
    let (root, server, _engine) = server().await;
    let inside = body(
        &server
            .file_open(Parameters(OpenParams {
                path: Some("sub".into()),
                panel: None,
            }))
            .await
            .expect("answer"),
    );
    assert_eq!(
        inside["path"]["path"],
        root.path().join("sub").to_string_lossy().as_ref()
    );
}

#[test]
fn file_open_runs_something_and_the_rest_only_reads() {
    let class = |tool: &str| {
        command_of(tool)
            .and_then(spec)
            .map(|spec| spec.class)
            .expect("a covered tool")
    };
    assert_eq!(class("file_open"), CommandClass::Exec);
    for tool in [
        "panel_select",
        "panel_select_by_mask",
        "panel_deselect_by_mask",
        "panel_sort",
        "panel_set_view",
        "panel_show_hidden",
        "panel_show_tree",
        "view_favorites_column",
        "view_preview_column",
        "view_preview_inspector",
        "view_fold_preview_inspector",
        "view_favorites_fold",
        "view_favorites_move",
    ] {
        assert_eq!(class(tool), CommandClass::Read, "{tool}");
    }
}

/// RC-100-91: `file_open` follows the internal associations as Enter does; a file whose rule
/// starts as administrator or asks for its parameters is the person's to open - denied here.
/// The rules themselves are read with `settings_get` and never set over MCP.
#[tokio::test]
async fn file_open_with_an_elevated_rule_is_the_persons() {
    use rc_engine::{
        CommandRef, FileAssociation, associations::write_rules, settings::FILE_ASSOCIATIONS_KEY,
    };
    use serde_json::json;

    use crate::test_support::call;

    let fixture = Fixture::new();
    fs::write(fixture.root().join("run.md"), b"x").expect("write");
    let built = fixture.build().await;
    let rule = |elevated: bool, params: &str| FileAssociation {
        mask: "*.md".into(),
        open: Some(CommandRef {
            command: "md-viewer.exe".into(),
            params: params.into(),
            elevated,
            ..CommandRef::default()
        }),
        ..FileAssociation::default()
    };
    let client = built.client().await;
    for stored in [rule(true, "%1"), rule(false, "?%1")] {
        built
            .engine
            .set_protected_setting(FILE_ASSOCIATIONS_KEY, &json!(write_rules(&[stored])))
            .await
            .expect("the window stores");
        let denied = call(&client, "file_open", json!({ "path": "run.md" })).await;
        assert_eq!(denied["code"], "policy_denied", "{denied}");
    }
    let read = call(
        &client,
        "settings_get",
        json!({ "key": FILE_ASSOCIATIONS_KEY }),
    )
    .await;
    assert!(read.to_string().contains("md-viewer.exe"), "{read}");
    let refused = call(
        &client,
        "settings_set",
        json!({ "key": FILE_ASSOCIATIONS_KEY, "value": "" }),
    )
    .await;
    assert_eq!(refused["code"], "setting_protected", "{refused}");
}

/// RC-130-70: `settings_set` keeps the folders by name, without a person's approval as for
/// `sort.names`; `panel_sort` and `list_dir`, which answers in the panel's order, follow it.
#[tokio::test]
async fn panel_sort_and_list_dir_keep_the_folders_by_name_when_set() {
    use serde_json::json;

    use crate::test_support::call;

    let fixture = Fixture::new();
    for folder in ["a", "b"] {
        fs::create_dir(fixture.root().join(folder)).expect("mkdir");
    }
    for file in ["c.txt", "d.txt"] {
        fs::write(fixture.root().join(file), b"x").expect("write");
    }
    let built = fixture.build().await;
    let client = built.client().await;
    for (on, wanted) in [
        (true, ["a", "b", "d.txt", "c.txt"]),
        (false, ["b", "a", "d.txt", "c.txt"]),
    ] {
        let set = json!({ "key": "sort.folders_by_name", "value": on });
        let set = call(&client, "settings_set", set).await;
        assert!(set.get("code").is_none(), "{set}");
        let by_name = json!({ "key": "name", "descending": true });
        call(&client, "panel_sort", by_name).await;
        let panel = built.engine.panel(PanelId::Left);
        let shown: Vec<&str> = panel.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(shown, wanted, "{on}");
        let listed = call(&client, "list_dir", json!({})).await;
        let listed: Vec<&str> = listed["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .filter_map(|entry| entry["name"].as_str())
            .collect();
        assert_eq!(listed, wanted, "{on}");
    }
}
