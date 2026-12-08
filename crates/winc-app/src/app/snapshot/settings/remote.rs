//! 远程设置页：SSH 程序的路径。

use super::*;

#[test]
fn the_remote_page_lists_an_ssh_program() {
    let sections = SettingsPage::Remote.sections(&crate::layout::Listed::default());
    let items: Vec<Setting> = (sections.iter())
        .flat_map(|section| section.items.iter().copied())
        .collect();
    assert!(items.contains(&Setting::RemoteSsh), "{items:?}");
    assert_eq!(Setting::RemoteSsh.page(), SettingsPage::Remote);
    assert_eq!(Setting::RemoteSsh.key(), Some("remote.ssh"));
    assert!(Setting::RemoteSsh.label().contains("SSH"));
    assert_eq!(Setting::RemoteSsh.control(), SettingControl::Command);
    // 文本设置：不是开关，绘制成输入框。
    assert!(Setting::RemoteSsh.is_text_field());
}

#[test]
fn the_ssh_program_is_typed_and_cleared() {
    let mut app = blank_app(false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Remote);
    paint(&mut app);

    // 默认留空：行里的输入框显示「自动查找」，连接时用 `PATH` 里的 `ssh`。
    assert_eq!(app.config.remote_ssh, None);

    app.settings_start_editing(Setting::RemoteSsh);
    app.edit_field(|field| field.insert(r"C:\Windows\System32\OpenSSH\ssh.exe"));
    app.settings_commit_field();
    assert_eq!(
        app.config.remote_ssh.as_deref(),
        Some(r"C:\Windows\System32\OpenSSH\ssh.exe")
    );
    // 写入配置后这一行仍有内容，说明读回的值就是保存的值。
    app.settings_start_editing(Setting::RemoteSsh);
    assert!(matches!(&app.settings.editing, Some((Setting::RemoteSsh, field)) if !field.text().is_empty()));
    app.settings_cancel_field();

    // 清空后回到自动查找。
    app.settings_start_editing(Setting::RemoteSsh);
    app.edit_field(|field| {
        field.set_text("");
        true
    });
    app.settings_commit_field();
    assert_eq!(app.config.remote_ssh, None);
}
