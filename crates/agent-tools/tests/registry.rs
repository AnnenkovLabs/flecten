use serde_json::json;

use fl_agent_tools::agent_tools;

use crate::harness::Harness;

const NAMES: &str = "\
    module_search \
    module_suggest \
    module_install_folder \
    send_file \
    suggest_new_chat \
    report_findings \
    mark_chapter \
    wake_me_later \
    schedule_create \
    schedule_list \
    schedule_update \
    schedule_delete \
    schedule_run \
    monitor_command_output \
    plan_start \
    plan_write \
    plan_submit \
    worktree_enter \
    worktree_leave \
    worktree_list \
    worktree_apply \
    worktree_remove \
    see_what_user_has_open \
    window_open_pane \
    window_close_pane \
    window_sidebar \
    window_open_chat \
    window_open_settings \
    show_in_file_manager \
    open_in_external_editor \
    write_draft_in_prompt_input \
    notify_user \
    appearance_read \
    appearance_change \
    settings_read \
    settings_change \
    chat_search \
    chat_tokens_and_cost \
    chat_rename \
    chat_fork \
    chat_export \
    chat_delete \
    chat_change_model \
    chats_working_nearby \
    message_another_chat \
    who_changed_file \
    user_terminal_tabs \
    user_terminal_read \
    user_terminal_run \
    user_terminal_stop \
    atlas_move \
    atlas_delete \
    atlas_list_trash \
    atlas_restore \
    atlas_link_chat \
    atlas_edit_board \
    atlas_card_delete \
    atlas_unfinished \
    atlas_list_proposals \
    connector_status \
    connector_reconnect \
    connector_sign_in \
    connector_list_resources \
    storage_usage \
    storage_cleanup \
    keep_awake \
    flecten_status \
    models_list \
    provider_test \
    review_start \
    review_results \
    twin_list_rules \
    twin_teach \
    twin_forget \
    dictionary_add \
    lines_list \
    lines_send_message \
    list_slash_commands \
    report_problem";

#[tokio::test]
async fn every_tool_is_listed_once() {
    let harness = Harness::new(|_, _| json!({}));
    let tools = agent_tools(&harness.host).expect("the tools");
    let names: Vec<_> = tools.iter().map(|tool| tool.spec().name.clone()).collect();
    let mut unique = names.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), names.len());
    assert_eq!(names, NAMES.split_whitespace().collect::<Vec<_>>());
}

/// The composer lists the same commands; one added there must be told to the model too.
#[test]
fn slash_commands_match_the_interface() {
    let source = include_str!("../../../ui/src/lib/composer/commands.ts");
    let list = source
        .split_once("BUILTIN_COMMANDS")
        .and_then(|(_, rest)| rest.split_once("];\n"))
        .map(|(list, _)| list)
        .expect("the list of the composer");
    let names: Vec<_> = list
        .split("builtin(")
        .skip(1)
        .filter_map(|entry| entry.split('"').nth(1))
        .collect();
    let ours: Vec<_> = fl_agent_tools::BUILTIN_SLASH
        .iter()
        .map(|(name, _)| *name)
        .collect();
    assert_eq!(ours, names);
}
