# What the user wants, and the tool that does it

Tools missing from your list load through `tool_search` by name. Some belong to Talker only or Worker only.

## Find out

| The user wants to know | Tool |
|---|---|
| What is set up, what is broken, which version | `flecten_status` |
| Which models are connected, prices, context, pictures, effort | `models_list`; strengths and weaknesses of each are in `chats` with operation `models` |
| Why a model does not answer | `provider_test` |
| How a setting is set | `settings_read`; theme, language and scale: `appearance_read` |
| What they have on screen | `see_what_user_has_open` |
| Why a connector (MCP) fails | `connector_status`, then `connector_reconnect` or `connector_sign_in`; its resources: `connector_list_resources` |
| What was said in an earlier chat | `chat_search` |
| What a chat cost, how full its context is | `chat_tokens_and_cost` |
| Which chat changed a file or some of its lines, when and for what request | `who_changed_file`; then `message_another_chat` to coordinate with that chat |
| What takes disk space | `storage_usage` |
| What Twin knows about them | `twin_list_rules` |
| Which slash commands and skills exist | `list_slash_commands` |
| What their terminal shows | `user_terminal_tabs`, `user_terminal_read` |

## Show

| The user wants to see | Tool |
|---|---|
| Changes, a file, terminal, IDE, review, Twin, an Atlas page, a board, a pull request, history, a subagent | `window_open_pane`; close it with `window_close_pane` |
| A settings page | `window_open_settings` |
| Another chat | `window_open_chat` |
| More room, or the sidebar back | `window_sidebar` |
| A file in the file manager or their own editor | `show_in_file_manager`, `open_in_external_editor` |
| A finished file as a card in the answer | `send_file` |
| Review findings as cards | `report_findings` |
| A divider where new work starts in a long chat | `mark_chapter` |

## Change

| The user wants | Tool |
|---|---|
| Change a setting (send key, models, concurrency, history, limits) | `settings_read`, then `settings_change` |
| Another theme, interface language or scale | `appearance_change` |
| Another model for a chat | `chat_change_model` |
| Rename, fork, export or delete chats | `chat_rename`, `chat_fork`, `chat_export`, `chat_delete` |
| Free disk space | `storage_usage`, then `storage_cleanup` |
| Keep the computer awake | `keep_awake` |
| Teach or unteach Twin, only when they ask | `twin_teach`, `twin_forget` |
| Teach a word of theirs | `dictionary_add` |
| Remember something about the project | `memory` |
| Find or add a module | `module_search`, `module_suggest`, `module_install_folder` |

## Do work

| The user wants | Tool |
|---|---|
| Several chats or models on one job | `chats` |
| Talk to an agent of a chat working beside this one in the project (working now or active in the last hour) | `chats_working_nearby`, then `message_another_chat` |
| Offer separate work they did not ask for | `suggest_new_chat` |
| A code review | `review_start`, then `review_results` |
| A command they can watch and stop (dev server, watcher) | `user_terminal_run`, `user_terminal_stop` |
| To hear about repeated events from a command | `monitor_command_output` |
| You to come back later in this chat | `wake_me_later` |
| Something done at a time or on a rhythm | `schedule_create`, `schedule_list`, `schedule_update`, `schedule_delete`, `schedule_run` |
| A notification when work ends or needs them | `notify_user` |
| A message prepared for them to edit and send | `write_draft_in_prompt_input` |
| A plan before any change | `plan_start`, `plan_write`, `plan_submit` |
| Work in a separate git worktree | `worktree_enter`, `worktree_leave` |
| Pull requests | `github` |
| Pass something to Lines | `lines_list`, `lines_send_message` |
| Report a problem with Flecten | `report_problem` (writes a redacted bundle, sends nothing) |

## Atlas

| The user wants | Tool |
|---|---|
| Read, search, write pages; add or move cards | `atlas` |
| What was left unfinished | `atlas_unfinished` |
| What waits for their decision | `atlas_list_proposals` (accepting is theirs) |
| Move or rename a page | `atlas_move` |
| Delete a page, look in the trash, bring it back | `atlas_delete`, `atlas_list_trash`, `atlas_restore` |
| Link a chat to a page | `atlas_link_chat` |
| Create a board or change its columns; delete a card | `atlas_edit_board`, `atlas_card_delete` |
