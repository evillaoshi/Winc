//! 提交右键的「导出为压缩包…」：菜单项、默认文件名，以及选好位置之后写出的 zip。

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuTarget};
use crate::app::workspace::files::Pick;

#[test]
fn a_commit_can_be_exported_as_a_zip() {
    let Some((mut app, root)) = history_app("git-log-archive", 10, false) else {
        return;
    };
    show_all_log(&mut app);
    paint(&mut app);
    let oid = {
        let view = app.editor.active().unwrap().log.as_deref().unwrap();
        view.commits[0].oid.clone()
    };

    // 提交的右键菜单里有这一项，读提交不需要仓库正忙。
    app.open_context_menu(MenuTarget::LogCommit(oid.clone()), (0.0, 0.0));
    assert!(
        menu_commands(&app).contains(&(MenuCommand::LogArchive, true)),
        "{:?}",
        menu_commands(&app)
    );
    // 测试里没有窗口：`pick` 不弹面板，只把要保存的提交记在 `Pick` 里。
    app.run_menu_command(MenuCommand::LogArchive);
    assert!(app.overlays.context_menu.is_none(), "菜单应当已经关掉");

    // 默认名字是「仓库名-短提交号.zip」，从仓库所在的目录开始。
    let (name, dir) = app.archive_place(&oid);
    assert!(name.starts_with("git-log-archive-"), "{name}");
    assert!(name.ends_with(".zip"), "{name}");
    assert_eq!(dir.as_deref(), root.parent(), "默认放在仓库旁边");

    // 选好位置之后在后台运行 `git archive`：包内的文件在「文件名/」下面。
    let file = root.join("exported.zip");
    app.on_picked(Pick::Archive(oid), Some(file.clone()));
    git_wait(&mut app, |_| file.exists());
    let bytes = std::fs::read(&file).unwrap();
    assert!(bytes.starts_with(b"PK\x03\x04"), "不是 zip：{bytes:?}");
    let text = String::from_utf8_lossy(&bytes).into_owned();
    assert!(text.contains("exported/src/main.rs"), "{}", &text[..200.min(text.len())]);
    assert!(text.contains("exported/README.md"), "{}", &text[..200.min(text.len())]);

    // 取消（没有选位置）时什么也不做。
    let absent = root.join("cancelled.zip");
    app.on_picked(Pick::Archive("0".repeat(40)), None);
    assert!(!absent.exists());

    let _ = std::fs::remove_dir_all(&root);
}
