//! 日志列表最上方的储藏行与「未提交的更改」一行的测试：选中、右键菜单与命令。

use super::*;
use crate::app::git::branch::StashOp;
use crate::app::git::log::LogTarget;
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};
use crate::keymap::Action;

/// 改一个文件，储藏起来（附说明「日志里的储藏」），返回打开日志的 app。
fn app_with_a_stash(name: &str) -> Option<(App, PathBuf)> {
    let (mut app, root) = history_app(name, 10, false)?;
    std::fs::write(root.join("src/main.rs"), "fn main() { stashed(); }\n").unwrap();
    app.git_refresh();
    app.run_branch_command(MenuCommand::GitStash);
    assert_eq!(app.focus, Focus::Prompt);
    app.edit_field(|f| f.insert("日志里的储藏"));
    app.submit_prompt();
    app.git_refresh();
    git_wait(&mut app, |app| app.git.stashes.len() == 1);
    assert!(app.git.stashes[0].message.ends_with("日志里的储藏"));
    Some((app, root))
}

/// 日志列表第 `row` 行（储藏行）的中心，用于右键。
fn row_center(app: &App, row: usize) -> (f32, f32) {
    let (rect, _) = *app
        .hits
        .log
        .iter()
        .find(|(_, t)| *t == LogTarget::Row(row))
        .unwrap();
    (rect.x + 200.0, rect.y + rect.h / 2.0)
}

/// 储藏排在提交前面：一行一条，选中后详情里是它带回来的文件。
#[test]
fn the_log_lists_stashes_above_the_commits() {
    let Some((mut app, root)) = app_with_a_stash("git-log-stash-list") else {
        return;
    };
    show_all_log(&mut app);
    paint(&mut app);
    let oid = app.git.stashes[0].oid.clone();
    {
        let view = app.editor.active().unwrap().log.as_deref().unwrap();
        assert_eq!(view.stash_rows(), 1);
        assert_eq!(view.commits[0].oid, oid);
        assert!(
            view.commits[0].subject.ends_with("日志里的储藏"),
            "{}",
            view.commits[0].subject
        );
        // 储藏占一行，提交仍在它下面；`HEAD` 的行号随之加一。
        assert_eq!(view.commits.len(), 10);
        assert!(view.head_row().is_some_and(|row| row >= 1));
    }
    // 点击储藏行：选中它，详情里列出储藏带回来的文件。
    app.press_log(LogTarget::Row(0));
    paint(&mut app);
    git_wait(&mut app, |app| {
        app.editor
            .active()
            .and_then(|d| d.log.as_deref())
            .and_then(|v| v.details.as_ref())
            .is_some_and(|d| d.files.is_some())
    });
    {
        let view = app.editor.active().unwrap().log.as_deref().unwrap();
        assert_eq!(view.selected_oid(), Some(oid.as_str()));
        let details = view.details.as_ref().unwrap();
        assert_eq!(details.oid, oid);
        assert!(
            (details.files.as_ref().unwrap())
                .iter()
                .any(|f| f.path.ends_with("src/main.rs")),
            "{:?}",
            details.files
        );
        assert!(
            details.message.as_deref().unwrap_or("").contains("日志里的储藏"),
            "{:?}",
            details.message
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// 右键一条储藏：一级只有「储藏…」，二级是应用、应用并删除、删除，三个命令都能用。
#[test]
fn a_stash_row_offers_apply_pop_and_drop() {
    let Some((mut app, root)) = app_with_a_stash("git-log-stash-menu") else {
        return;
    };
    show_all_log(&mut app);
    paint(&mut app);
    let oid = app.git.stashes[0].oid.clone();

    let at = row_center(&app, 0);
    right_click(&mut app, at);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| m.target.clone()),
        Some(MenuTarget::LogStash(oid.clone()))
    );
    // 一级：只有「储藏…」一项，二级里是三个命令。
    let entries = &app.overlays.context_menu.as_ref().unwrap().entries;
    assert_eq!(entries.len(), 1, "一级只有「储藏…」：{entries:?}");
    let MenuEntry::Submenu(title, items) = &entries[0] else {
        panic!("一级应当是子菜单：{entries:?}");
    };
    assert_eq!(title, &winc_i18n::t!("git-stash-ops"));
    let commands: Vec<MenuCommand> = (items.iter())
        .filter_map(|entry| match entry {
            MenuEntry::Item(command, _) => Some(*command),
            _ => None,
        })
        .collect();
    assert_eq!(
        commands,
        [
            MenuCommand::GitStashOp(StashOp::Apply, 0),
            MenuCommand::GitStashOp(StashOp::Pop, 0),
            MenuCommand::GitStashOp(StashOp::Drop, 0),
        ]
    );
    assert_eq!(
        menu_commands(&app),
        [
            (MenuCommand::GitStashOp(StashOp::Apply, 0), true),
            (MenuCommand::GitStashOp(StashOp::Pop, 0), true),
            (MenuCommand::GitStashOp(StashOp::Drop, 0), true),
        ]
    );

    // 应用：改动回到工作区，储藏留着。
    app.run_menu_command(MenuCommand::GitStashOp(StashOp::Apply, 0));
    git_wait(&mut app, |app| {
        std::fs::read_to_string(app.git.root.clone().unwrap().join("src/main.rs"))
            .is_ok_and(|text| text.contains("stashed"))
    });
    app.git_refresh();
    git_wait(&mut app, |app| app.git.stashes.len() == 1);
    assert_eq!(app.git.stashes[0].oid, oid);

    // 先把改动还原（同一份改动不能应用两次），再做「应用并删除」：储藏没了，日志里的储藏行
    // 随之消失，选中的提交前移。
    git_in(&root, &["checkout", "--", "src/main.rs"]);
    app.git_refresh();
    paint(&mut app);
    let at = row_center(&app, 0);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::GitStashOp(StashOp::Pop, 0));
    app.git_refresh();
    git_wait(&mut app, |app| app.git.stashes.is_empty());
    paint(&mut app);
    {
        let view = app.editor.active().unwrap().log.as_deref().unwrap();
        assert_eq!(view.stash_rows(), 0, "储藏没了就不占行");
        assert!(view.stashes.is_empty());
    }

    // 再储藏一次，这次删除（没有窗口时不弹确认框）。
    app.run_branch_command(MenuCommand::GitStash);
    app.submit_prompt();
    app.git_refresh();
    git_wait(&mut app, |app| app.git.stashes.len() == 1);
    paint(&mut app);
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .log
            .as_deref()
            .unwrap()
            .stash_rows(),
        1
    );
    let at = row_center(&app, 0);
    right_click(&mut app, at);
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| m.target.clone()),
        Some(MenuTarget::LogStash(app.git.stashes[0].oid.clone()))
    );
    app.run_menu_command(MenuCommand::GitStashOp(StashOp::Drop, 0));
    app.git_refresh();
    git_wait(&mut app, |app| app.git.stashes.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

/// 右键「未提交的更改」一行：全部暂存、全部取消暂存、放弃所有更改，都作用于整个工作区。
#[test]
fn the_uncommitted_row_offers_the_whole_worktree_commands() {
    let Some((mut app, root)) = history_app("git-log-uncommitted", 10, false) else {
        return;
    };
    std::fs::write(root.join("src/main.rs"), "fn main() { changed(); }\n").unwrap();
    app.git_refresh();
    show_all_log(&mut app);
    paint(&mut app);
    assert!(app.log_uncommitted(app.log_view().unwrap()) > 0);

    let (rect, _) = *app
        .hits
        .log
        .iter()
        .find(|(_, t)| *t == LogTarget::Uncommitted)
        .expect("「未提交的更改」一行");
    right_click(&mut app, (rect.x + 200.0, rect.y + rect.h / 2.0));
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| m.target.clone()),
        Some(MenuTarget::LogUncommitted)
    );
    let commands = menu_commands(&app);
    assert!(commands.contains(&(MenuCommand::GitAction(Action::GitStageAll), true)));
    assert!(commands.contains(&(MenuCommand::GitAction(Action::GitUnstageAll), true)));
    assert!(commands.contains(&(MenuCommand::CommitDiscardAll, true)));

    // 全部暂存，再全部取消暂存：暂存区随之增减。
    app.run_menu_command(MenuCommand::GitAction(Action::GitStageAll));
    git_wait(&mut app, |app| {
        app.git
            .status
            .as_ref()
            .is_some_and(|s| s.entries.iter().all(|e| e.staged.is_some()))
    });
    paint(&mut app);
    right_click(&mut app, (rect.x + 200.0, rect.y + rect.h / 2.0));
    assert_eq!(
        app.overlays.context_menu.as_ref().map(|m| m.target.clone()),
        Some(MenuTarget::LogUncommitted)
    );
    app.run_menu_command(MenuCommand::GitAction(Action::GitUnstageAll));
    git_wait(&mut app, |app| {
        app.git
            .status
            .as_ref()
            .is_some_and(|s| s.entries.iter().all(|e| e.staged.is_none()))
    });
    let _ = std::fs::remove_dir_all(&root);
}
