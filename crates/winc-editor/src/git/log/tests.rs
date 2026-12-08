//! 日志标签数据的测试：重取时保留旧提交、换仓库时清空、同一时刻只有一个请求、批量递增、
//! 详情缓存的上限。

use super::*;

fn commit(oid: &str, parents: &[&str]) -> Commit {
    Commit {
        oid: oid.to_owned(),
        parents: parents.iter().map(|p| (*p).to_owned()).collect(),
        author: String::new(),
        email: String::new(),
        time: 0,
        local: String::new(),
        refs: Vec::new(),
        subject: oid.to_owned(),
    }
}

/// 取一批并交回 `commits`（返回交回结果 `Arrival`，供断言判断）。
fn load(view: &mut LogView, commits: Vec<Commit>) -> Arrival {
    let request = view.begin().expect("应当发出请求");
    view.finish(request.generation, Ok(commits))
}

#[test]
fn a_reload_keeps_the_old_commits_until_the_first_batch_arrives() {
    let mut view = LogView::new();
    let arrival = load(
        &mut view,
        vec![commit("c", &["b"]), commit("b", &["a"]), commit("a", &[])],
    );
    assert_eq!(arrival, Arrival::Applied { first: true });
    assert!(view.complete, "不满一批：取完了");
    view.selected = Some(1);
    view.details = Some(Details {
        oid: "b".into(),
        files: Some(Vec::new()),
        ..Details::default()
    });
    assert_eq!(view.next_skip(), 3);

    // 重取后旧提交仍保留，选中项和它的详情也在，下一批从头取。
    view.reset();
    assert!(view.stale && !view.complete);
    assert_eq!(view.commits.len(), 3);
    assert_eq!(view.selected, Some(1));
    assert!(view.details.as_ref().is_some_and(|d| d.files.is_some()));
    assert_eq!(view.next_skip(), 0);

    // 第一批到达时整体替换，提交图从头计算。
    let arrival = load(&mut view, vec![commit("d", &["c"]), commit("c", &["b"])]);
    assert_eq!(arrival, Arrival::Applied { first: true });
    assert!(!view.stale);
    assert_eq!(view.commits.len(), 2);
    assert_eq!(view.graph.len(), 2);
    assert_eq!(view.selected, None);
    assert_eq!(view.commits[0].oid, "d");
    assert_eq!(view.next_skip(), 2);

    // 没有任何提交时重取，不保留旧内容。
    let mut empty = LogView::new();
    empty.reset();
    assert!(!empty.stale);
}

#[test]
fn another_repository_starts_over_and_drops_the_running_request() {
    let mut view = LogView::new();
    load(&mut view, vec![commit("b", &["a"]), commit("a", &[])]);
    view.selected = Some(0);
    view.details = Some(Details {
        oid: "b".into(),
        ..Details::default()
    });
    view.query.text = "fix".into();
    view.compare = Some(Compare::default());
    view.reset();
    let running = view.begin().unwrap();
    let request = view.compare_request;

    view.restart(Some("/other".into()), vec!["main".into()]);
    assert!(view.commits.is_empty() && !view.stale);
    assert!(view.selected.is_none() && view.details.is_none() && view.compare.is_none());
    assert_eq!(view.root.as_deref(), Some(std::path::Path::new("/other")));
    assert_eq!(view.query.branches, ["main"]);
    assert!(view.query.text.is_empty());
    assert_ne!(view.compare_request, request);

    // 旧仓库的那一批交回来时作废，按新仓库再取一次。
    assert_eq!(view.begin(), None);
    let late = vec![commit("old", &[])];
    assert_eq!(view.finish(running.generation, Ok(late)), Arrival::Refetch);
    assert!(view.commits.is_empty());
    assert!(view.begin().is_some());
}

#[test]
fn only_one_request_runs_and_a_reload_meanwhile_fetches_again() {
    let mut view = LogView::new();
    let first = view.begin().unwrap();
    assert_eq!((first.skip, first.max), (0, BATCH));
    assert!(view.is_loading());
    // 已经在取：不再发。
    assert_eq!(view.begin(), None);

    // 取的过程中修改筛选条件：先不发请求，正在运行的那一批结果作废，按新条件再取一次。
    view.reset();
    assert!(!view.is_loading());
    assert_eq!(view.begin(), None);
    assert!(view.is_loading(), "排着队等再取");
    let late = vec![commit("x", &[])];
    assert_eq!(view.finish(first.generation, Ok(late)), Arrival::Refetch);
    assert!(view.commits.is_empty());
    let again = view.begin().unwrap();
    assert_ne!(again.generation, first.generation);

    // 取的过程中重取、之后没有再次请求：交回来的结果丢弃。
    view.reset();
    assert_eq!(
        view.finish(again.generation, Ok(Vec::new())),
        Arrival::Dropped
    );
    assert!(!view.is_loading());

    // 失败时记下原因，不再往下取。
    let request = view.begin().unwrap();
    let arrival = view.finish(request.generation, Err("还没有提交".into()));
    assert_eq!(arrival, Arrival::Applied { first: true });
    assert_eq!(view.error.as_deref(), Some("还没有提交"));
    assert!(view.complete);
    assert_eq!(view.begin(), None);
}

/// 回归：日志每帧在全部提交里找 `HEAD` 所在的行；取回来时记下，重取之后重新记。
#[test]
fn the_head_row_is_noted_as_commits_arrive() {
    let with = |oid: &str, parents: &[&str], refs: Vec<Ref>| Commit {
        refs,
        ..commit(oid, parents)
    };
    let mut view = LogView::new();
    assert_eq!(view.head_row(), None);
    load(
        &mut view,
        vec![
            with("c", &["b"], vec![Ref::Branch("x".into())]),
            with("b", &["a"], vec![Ref::Head("main".into())]),
            commit("a", &[]),
        ],
    );
    assert_eq!(view.head_row(), Some(1));
    // 重取后第一批到达才替换旧内容，`HEAD` 随之重新记录。
    view.reset();
    assert_eq!(view.head_row(), Some(1));
    load(&mut view, vec![with("d", &["c"], vec![Ref::Detached])]);
    assert_eq!(view.head_row(), Some(0));
}

/// 一条储藏：默认在 `b` 上、说明是「WIP on main: 说明」。
fn stash(index: usize, oid: &str, message: &str) -> Stash {
    Stash {
        name: format!("stash@{{{index}}}"),
        oid: oid.to_owned(),
        parents: vec!["b".to_owned()],
        time: 1_780_000_000,
        local: "2026-05-29 03:06".to_owned(),
        message: message.to_owned(),
    }
}

/// 储藏排在提交前面：占 `commits` 的前几行，不算取回来的提交，重取时不离场。
#[test]
fn stashes_sit_in_front_of_the_commits_and_are_not_fetched_ones() {
    let mut view = LogView::new();
    view.set_stashes(vec![stash(0, "s0", "WIP on main: abc1234 半成品")]);
    // 还没取回提交时就已经有储藏行，合成提交的说明去掉「WIP on 分支: 」。
    assert_eq!(view.stash_rows(), 1);
    assert_eq!(view.commits.len(), 1);
    assert_eq!(view.graph.len(), 1);
    assert_eq!(view.commits[0].oid, "s0");
    assert_eq!(view.commits[0].subject, "abc1234 半成品");
    assert_eq!(view.stash_at(0).map(|s| s.name.as_str()), Some("stash@{0}"));
    assert!(view.stash_at(1).is_none());
    assert!(view.stash("s0").is_some());
    assert!(view.stash("c").is_none());
    // 下一批从头取：储藏行不算取回来的提交。
    assert_eq!(view.next_skip(), 0);

    // 第一批到达：储藏行留在最前面，提交接在后面；下一批从提交个数继续。
    let mut head = commit("c", &["b"]);
    head.refs.push(Ref::Head("main".into()));
    load(&mut view, vec![head, commit("b", &[])]);
    assert_eq!(view.commits.len(), 3);
    assert_eq!(view.graph.len(), 3);
    assert_eq!(view.stash_rows(), 1);
    assert_eq!(view.commits[1].oid, "c");
    assert_eq!(view.head_row(), Some(1), "`HEAD` 的行号含储藏行");
    assert_eq!(view.next_skip(), 2);

    // 重取：储藏行照旧显示；第一批到达后仍在最前面。
    view.reset();
    assert!(view.stale);
    assert_eq!(view.stash_rows(), 1);
    load(&mut view, vec![commit("d", &["c"])]);
    assert_eq!(view.commits.len(), 2);
    assert_eq!(view.commits[0].oid, "s0");
    assert_eq!(view.commits[1].oid, "d");

    // 重取失败：提交清空，储藏行留着。
    view.reset();
    let request = view.begin().unwrap();
    view.finish(request.generation, Err("还没有提交".into()));
    assert_eq!(view.stash_rows(), 1);
    assert_eq!(view.commits.len(), 1);
    assert_eq!(view.commits[0].oid, "s0");

    // 储藏都没了：储藏行去掉，剩下的提交还在。
    view.set_stashes(Vec::new());
    assert_eq!(view.stash_rows(), 0);
    assert!(view.commits.is_empty());
}

/// 储藏增删时选中的提交不变：储藏行多一行、少一行，选中的提交只换了行号。
#[test]
fn changing_the_stashes_keeps_the_selected_commit() {
    let mut view = LogView::new();
    load(&mut view, vec![commit("c", &["b"]), commit("b", &[])]);
    view.selected = Some(1);
    assert_eq!(view.selected_oid(), Some("b"));

    // 多了一条储藏：选中的提交往下挪一行。
    view.set_stashes(vec![
        stash(0, "s0", "On main: 第一条"),
        stash(1, "s1", "On main: 第二条"),
    ]);
    assert_eq!(view.selected, Some(3));
    assert_eq!(view.selected_oid(), Some("b"));

    // 储藏减少到一条：行号跟着减。
    view.set_stashes(vec![stash(0, "s0", "On main: 第一条")]);
    assert_eq!(view.selected, Some(2));
    assert_eq!(view.selected_oid(), Some("b"));

    // 选中的就是储藏本身：仍然选中它。
    view.selected = Some(0);
    assert_eq!(view.selected_oid(), Some("s0"));
    view.set_stashes(Vec::new());
    assert_eq!(view.selected, None);
}

/// 提交是否在 `HEAD` 上按父提交判断；列表连不起来时说不准。
#[test]
fn commits_on_head_follow_the_parents() {
    // main: a ← b ← d（HEAD），side: b ← c。
    let mut view = LogView::new();
    let mut head = commit("d", &["b"]);
    head.refs.push(Ref::Head("main".into()));
    view.commits = vec![
        head,
        commit("c", &["b"]),
        commit("b", &["a"]),
        commit("a", &[]),
    ];
    assert_eq!(view.on_head("d"), Some(true));
    assert_eq!(view.on_head("b"), Some(true));
    assert_eq!(view.on_head("a"), Some(true));
    assert_eq!(view.on_head("c"), Some(false));
    assert_eq!(view.on_head("x"), None);
    view.query.authors.push("t".into());
    assert_eq!(view.on_head("c"), None);
    view.query.authors.clear();
    view.commits[0].refs.clear();
    assert_eq!(view.on_head("b"), None);
}
