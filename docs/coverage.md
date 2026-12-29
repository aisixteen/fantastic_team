# Test coverage of the closed issues

Direction from the maintainer (2026-10-25, issue #147): the behaviour of every closed issue is covered by tests, units and e2e, so a later change, rewrite or conflict merge cannot silently undo it. The README video lost in #82 (#146) is the example: nothing tested it, so nothing caught it.

This file is the map. `crates/team/tests/coverage_doc.rs` keeps it honest: it checks the table header, that every status is a known word, that no row says `missing` (#147: a check fails if a closed issue's row says "missing"), and that every unit test and e2e folder the table names still exists.

## How to update it

When an issue closes, add one row, sorted by issue number, in the same PR that closes it.

- Unit tests go in the unit column as `path/to/file.rs::test_name`, one per backtick span. A shell test is `tests/file.sh::case_name`, the name given to its `ok` call.
- An e2e test goes in the e2e column as `e2e/tests/area/name`. If the behaviour is user-visible or runs in the binary and has none yet, write "deferred to the e2e phase". Write "n/a" with a reason only for docs, design, build config or scripts that a shell test runs for real.
- Only cite a test you have read and that exercises the behaviour.
- A free e2e runs on a scripted model: it proves what reaches an agent and what its calls do. It never proves that a real model decides well; the script made the decision.
- No row may say `missing`: the check fails on it. Write the test in the PR that closes the issue. A gap line under "Gaps still open" is ticked (`- [x]`) only when the test it names exists on main.

Status words:

| status | meaning |
| --- | --- |
| covered | unit tests and an e2e (or an n/a with a reason) |
| units only | unit tests; the e2e is deferred to the e2e phase |
| e2e only | an e2e but no unit test of its own; a gap for kernel, routing, exec or secrets code |
| missing | no test found on main; the check fails on it |
| n/a | design or superseded; nothing to test |

## Closed issues

The inventory is `gh issue list --state closed` on aisixteen/fantastic_team (144 issues at 2026-12-22). The closing PRs of each are in the inventory after the table.

| issue | behaviour | unit tests | e2e | status |
| --- | --- | --- | --- | --- |
| #2 | README is a guide a third party can follow | `crates/team/tests/readme_guide.rs::readme_has_the_guide_sections_in_order`, `crates/team/tests/readme_guide.rs::every_script_the_readme_names_exists`, `crates/team/tests/readme_guide.rs::readme_examples_hold_no_secret_values` | n/a (docs or design) | covered |
| #3 | No secret ever leaves an agent (the connectors' own secret tests) | `crates/github_connector/src/tests_secrets.rs::the_key_the_jwt_and_the_token_never_leave_the_agent`, `crates/github_connector/src/tests_secrets.rs::a_personal_token_never_leaves_the_agent`, `crates/git_connector/src/tests_secrets.rs::the_https_token_never_leaves_the_agent` | `e2e/tests/secrets/worker_never_sees_tokens` | covered |
| #4 | Headless fantastic host plus this repo's bundles | none | n/a (base behaviour, base tests it) | n/a |
| #5 | git connector: worktrees, branches, commits, push; credentials by ref | `crates/git_connector/src/tests.rs::worktree_add_makes_a_branch_from_base`, `crates/git_connector/src/tests.rs::push_never_forces`, `crates/git_connector/src/tests_secrets.rs::the_https_token_never_leaves_the_agent` | `e2e/tests/task/one_issue_to_draft_pr` | covered |
| #6 | github connector is an agent record; token minted per call | `crates/github_connector/src/tests.rs::a_token_is_minted_per_call_for_the_repo`, `crates/github_connector/src/tests.rs::pr_create_is_a_draft_on_the_default_branch`, `crates/github_connector/src/tests.rs::repos_off_the_allowlist_are_refused_before_any_request` | `e2e/tests/task/github_pr_through_connector` | covered |
| #7 | Tasks as data: the task registry is the one tasks agent; a task is taken with `assign` (a held task's holder replaced, the change kept in its history), moved with `status`, handed back with `report` (the queue of files went in #351) | `crates/task_registry/src/tests.rs::add_appends_one_row_to_the_store_agent`, `crates/task_registry/src/tests.rs::pull_adds_each_ready_issue_as_a_waiting_task_and_skips_known_ones` | `e2e/tests/task/one_issue_to_draft_pr` | covered |
| #8 | Worker exec: no forge credentials | `crates/team/tests/worker_exec.rs::a_push_from_a_worker_sends_no_credentials`, `crates/team/tests/worker_exec.rs::gh_version_is_not_refused` | n/a | covered |
| #9 | config is agent records: the team's fixed agents are written once from `crates/team/blueprint.yaml` at the first run (#261) and rehydrated from disk after, so the cards' lines are true as written | `crates/team/src/new_team.rs::bundles_mode_the_lead_holds_the_registry_and_no_create_line`, `crates/team/src/hydrate.rs::every_rule_line_names_an_agent_the_team_or_the_stock_tree_declares`, `crates/team/src/hydrate.rs::the_first_run_seeds_the_fixed_ids_with_their_lines_and_config_from_the_yaml` | `e2e/tests/task/one_issue_to_draft_pr` | covered |
| #10 | PR footer: lane, model, time, tokens, cost | `crates/github_connector/src/footer.rs::footer_from_fixed_usage_record`, `crates/github_connector/src/footer.rs::pr_create_appends_footer_when_usage_given`, `crates/github_connector/src/footer.rs::footer_contains_no_secret_like_values`, `crates/github_connector/src/footer.rs::footer_names_the_binary_hash_last_when_known` | `e2e/tests/task/github_pr_through_connector` | covered |
| #11 | Task templates per kind and the generator | `tests/new_task.sh::every_kind_is_listed`, `tests/new_task.sh::fields_and_defaults_are_filled`, `tests/new_task.sh::no_template_holds_a_secret_like_string` | n/a (shell script; the shell test runs it for real) | covered |
| #12 | How-it-works animation (manim to mp4); the file was later deleted by #152 | none | n/a (superseded by #152) | n/a |
| #14 | Directives as bundles: worker and lead directives load | `crates/team/src/bundles.rs::the_bundle_bundles_load_as_the_registrys_bundles`, `crates/team/src/bundles.rs::cards_parse_and_have_the_five_coder_names_plus_project_lead` | `e2e/tests/bundles/project_lead_plans_and_runs_issues` | covered |
| #15 | Weak binding to fantastic: one pinned commit in Cargo.lock | `crates/team/tests/fantastic_pin.rs::lock_pins_one_fantastic_commit`, `crates/team/tests/fantastic_pin.rs::the_e2e_lock_pins_the_same_fantastic_commit` | n/a (build config) | covered |
| #16 | The first agent's instructions flags are gone: a directive is the record's `system_prompt_file` or a `send`; the flags are refused as fantastic refuses unknown words | `crates/team/src/main.rs::ai_readme_names_fantastic_s_command_line` | deferred to the e2e phase | units only |
| #21 | Remote start over ssh with keys piped into the remote's environment; the remote-start, stop and logs scripts went in #312 (a team on another box is reached by the user's own ssh -L, #49) | none | n/a (removed by #312) | n/a |
| #22 | Team tree is agent records (the blueprint's, seeded at the first run): the lead, its registries and connectors | `crates/team/src/new_team.rs::bundles_mode_the_lead_holds_the_registry_and_no_create_line`, `crates/team/src/hydrate.rs::every_declared_module_is_registered` | `e2e/tests/task/one_issue_to_draft_pr` | covered |
| #25 | Open issues become tasks: the task registry's `pull` reads every open issue of the tracker and adds each one that is not a task yet as a waiting task (the puller and its task files went in #351) | `crates/task_registry/src/tests.rs::pull_adds_each_ready_issue_as_a_waiting_task_and_skips_known_ones`, `crates/task_registry/src/tests.rs::pull_skips_a_repo_whose_listing_fails_and_keeps_the_others`, `crates/task_registry/src/tests.rs::pull_is_disabled_without_a_tracker_and_reflect_names_it`, `crates/task_registry/src/tests.rs::pull_is_refused_to_an_agent_without_the_grant` | `e2e/tests/task/one_issue_to_draft_pr` | covered |
| #28 | Issue-keeper bundle: edit one issue line, set a board field | `crates/github_connector/src/tests.rs::issue_edit_replaces_exactly_the_one_matching_line`, `crates/github_connector/src/tests.rs::project_field_set_sends_one_graphql_mutation_with_item_field_value` | `e2e/tests/task/issues_through_connector` | covered |
| #29 | The plan (the board went in #351): the created tree and the registry's tasks read through the registries' public verbs, each agent's state from the tasks it holds; nothing here assigns | `crates/team/src/plan.rs::read_goes_through_the_public_verbs_only`, `crates/team/src/plan.rs::section_agent_state_comes_from_its_tasks`, `crates/team/src/plan.rs::rows_subtree_holder_marks_descendants_busy`, `crates/team/src/plan.rs::load_counts_the_tasks_and_the_busy` | `e2e/tests/cadencer/digest_reaches_driver` | covered |
| #30 | App registration for third parties: manifest flow; removed by #303 | none | n/a (removed by #303: auth is configuration, env refs) | n/a |
| #31 | Per-repo configuration: the `repo_config` field of the puller's record; removed with the puller by #351 (the connector's `repos` is the list, `pull` takes every open issue) | none | n/a (removed by #351) | n/a |
| #32 | Optional HMAC-verified webhook receiver turning events into board updates; removed by #312 (the task registry's `pull` reads the tracker) | none | n/a (removed by #312) | n/a |
| #33 | Least-privilege app permissions and a security review | none | `e2e/tests/secrets/github_no_credential_in_worker` | e2e only |
| #34 | Install guide from zero to a first team | `crates/team/tests/readme_guide.rs::install_doc_says_the_cli_is_fantastics` | n/a (docs or design) | covered |
| #36 | Agent views: the team page is fantastic's canvas page (kernels, agents, canvas); a clicked agent is drawn full width in fit by its own renderer (#390); the team's own page and its Canvas button went in #390 | `crates/team/tests/webui.rs::webui_port_serves_the_canvas_page_and_its_socket`, `crates/team/src/hydrate.rs::the_seeded_page_leg_holds_exactly_its_stock_and_team_lines`, `crates/agent_view/src/lib.rs::the_renderer_mounts_the_markup_and_runs_the_script_on_the_agents_own_calls` | `e2e/tests/web/team_page_draws_its_views` | covered |
| #38 | Surfaces are fantastic's words: `--headless` (no screen, a local port), `canvas --port N` (web UI), the terminal UI by default | n/a (base's parser, base tests it) | n/a (base behaviour, base tests it) | n/a |
| #40 | Worker packs: pack and install a worker with its sub-agents; removed by #292 | none | n/a (removed by #292) | n/a |
| #41 | Pack evals and a signed measured record, local until published; removed by #292 | none | n/a (removed by #292) | n/a |
| #42 | Pack registry and listing: browse, install, update, report, take down; removed by #292 | none | n/a (removed by #292) | n/a |
| #46 | CI by hand: units by default, e2e with -f e2e=true | `crates/team/tests/ci_workflow.rs::ci_workflow_parses_and_is_dispatch_only`, `crates/team/tests/ci_workflow.rs::ci_workflow_has_e2e_boolean_input_default_false`, `crates/team/tests/ci_workflow.rs::ci_full_jobs_gated_on_e2e_and_units` | n/a (workflow file) | covered |
| #48 | Secured shift-to-shift links: design only | none | n/a (docs or design) | n/a |
| #49 | Remote runner through a tunnel (the tunnel and the attach are dropped by #377: the app runs the kernel in its own process) | n/a | n/a | n/a |
| #51 | README for AIs: the doc, printed as a section of fantastic's `readme` | `crates/team/tests/cli_is_fantastics.rs::the_team_s_text_is_a_section_of_fantastic_s_readme`, `crates/team/src/main.rs::ai_readme_names_fantastic_s_command_line` | n/a (docs or design) | covered |
| #52 | SaaS hosted shifts: design only | none | n/a (docs or design) | n/a |
| #53 | Later: a list of your teams (not built) | none | n/a (docs or design) | n/a |
| #54 | Paid authenticated relay (not built) | none | n/a (docs or design) | n/a |
| #56 | Rename the code from shift to AISixteen Fantastic Team | none | n/a (a rename) | n/a |
| #57 | Cadencer: each lead gets a digest of the level below it, every minute | `crates/team/src/cadencer.rs::a_beat_sends_each_digest_to_its_driver`, `crates/team/src/cadencer.rs::quiet_mode_sends_nothing_without_change`, `crates/team/src/cadencer.rs::live_set_takes_effect_next_tick` | `e2e/tests/cadencer/digest_reaches_driver`, `e2e/tests/cadencer/quiet_heartbeat` | covered |
| #58 | Dispatcher is the main view: tree of teams, groups, workers; controls (gone in #457: the registry's `create` starts workers, the lead stops and deletes its own) | none | none | n/a |
| #80 | README plays the video inline; the video was later deleted by #152 | none | n/a (superseded by #152) | n/a |
| #95 | Group driver wakes only on a digest or an escalation; the cadencer's question gets its reply to the worker and its escalation one level up | none (the unwired driver library went in #292) | `e2e/tests/cadencer/digest_reaches_driver`, `e2e/tests/driver/rulebook_reply_and_escalation` | e2e only |
| #96 | Design-brief task carving screens into `design/`; the briefs and their tooling were deleted by #394 | none | n/a (removed by #394) | n/a |
| #101 | Cargo.lock refreshed once (its Go note is gone: the build needs no Go) | `crates/team/tests/fantastic_pin.rs::lock_pins_one_fantastic_commit` | n/a (build config) | units only |
| #102 | A new task starts the worker with a clear context: the lead card sends `context_clear` before handing a worker a new task, and a nudge on the same task keeps the context | `crates/team/src/bundles.rs::cards_keep_their_key_text` | deferred to the e2e phase | units only |
| #109 | Dispatcher: groups are a record field of the dispatcher (gone in #457: no groups; a lead's tree is its group) | none | none | n/a |
| #112 | Cadencer on a live kernel: timer starts, set accepted, tick yields a digest | `crates/team/src/cadencer.rs::cadencer_ticks_on_its_own_timer`, `crates/team/src/cadencer.rs::set_enabled_from_the_page_is_persisted` | `e2e/tests/cadencer/digest_reaches_driver` | covered |
| #114 | Driver directive (now the lead card): clear and hand out in two turns, because calls in one turn run at the same time | `crates/team/src/bundles.rs::cards_keep_their_key_text` | deferred to the e2e phase | units only |
| #115 | A member working on an inquiry shows as busy | `crates/team/src/cadencer.rs::digests_follow_real_work`, `crates/team/src/cadencer.rs::open_inquiry_comes_from_the_status_of_the_leads` | `e2e/tests/cadencer/quiet_heartbeat` | covered |
| #119 | SIGTERM stops the `--headless` binary | `crates/team/tests/shutdown_bounded.rs::sigterm_stops_a_headless_team` | `e2e/tests/task/spot_notice_sigterm` | covered |
| #120 | Cadencer settings and timer survive a restart | `crates/team/tests/cadencer_live.rs::configure_survives_restart`, `crates/team/tests/cadencer_live.rs::set_survives_restart` | `e2e/tests/cli/lead_chain_kill`, `e2e/tests/bundles/kill_running_task` | covered |
| #121 | github connector creates, closes and reopens issues as the app | `crates/github_connector/src/tests.rs::issue_create_posts_as_the_app_and_adds_to_board`, `crates/github_connector/src/tests.rs::issue_close_then_reopen_round_trips`, `crates/github_connector/src/tests.rs::closing_an_epic_is_refused_whoever_the_caller_says_it_is`, `crates/github_connector/src/tests.rs::issue_create_and_state_refuse_repo_outside_allowlist` | `e2e/tests/task/issues_through_connector` | covered |
| #122 | App sidebar: workers and subagents, collapsed by default; an agent opens full screen | `crates/team/src/hydrate.rs::the_seeded_page_leg_holds_exactly_its_stock_and_team_lines` | `e2e/tests/web/team_page_draws_its_views` | covered |
| #127 | Load view: code gives numbers, the LLM decides what to show | `crates/team/src/cadencer.rs::each_digests_load_line_counts_its_own_ai_members`, `crates/team/src/cadencer.rs::scripted_driver_receives_the_beat_digest_via_deliver` | `e2e/tests/cadencer/digest_reaches_driver` | covered |
| #136 | One build (the GitHub build and its exec patch went in #312): workers get the stock exec with no forge refusal, and the github connector ships in it | `crates/team/src/worker_exec.rs::stock_record_passes_exec_validation_and_refuses_nothing`, `crates/team/tests/worker_exec.rs::gh_version_is_not_refused` | `e2e/tests/task/github_pr_through_connector` | covered |
| #146 | README video back as an inline preview; later deleted by #152 | none | n/a (superseded by #152) | n/a |
| #152 | Delete the how-it-works video and GIF from the repo and README | none | n/a (docs and repo files) | n/a |
| #164 | CI cleanup steps optional, off by default | `crates/team/tests/closed_issues.rs::ci_cleanup_input_is_a_boolean_off_by_default`, `crates/team/tests/closed_issues.rs::every_workflow_saves_caches_only_when_cleanup_is_on` | n/a (workflow file) | covered |
| #180 | App launcher is ready when the page path answers, not only / (the app now boots its kernel in its own process and serves the page: no wait loop) | `app/tests/launcher.rs::the_app_serves_the_page_from_its_own_process_and_stop_leaves_nothing` | `e2e/tests/app/shell_serves_the_page` | covered |
| #181 | --port serves the base canvas page and its socket so the worker view and sidebar open | `crates/team/tests/webui.rs::webui_port_serves_the_canvas_page_and_its_socket`, `crates/team/src/hydrate.rs::the_lead_calls_its_tools_by_its_lines_only` | `e2e/tests/web/team_page_draws_its_views` | covered |
| #182 | A successful hosted pack install has no e2e; superseded, the packs are gone (#292) | none | n/a (not planned) | n/a |
| #185 | Bundles: coder bundle set, one store: bundles, the asker's model, create from the new team | `crates/team/src/bundles.rs::cards_parse_and_have_the_five_coder_names_plus_project_lead`, `crates/team/src/new_team.rs::the_lead_creates_a_worker_and_a_project_lead_through_the_registry`, `crates/team/tests/readme_guide.rs::the_bundles_registry_reads_each_stock_card` | `e2e/tests/bundles/project_lead_plans_and_runs_issues`, `e2e/tests/bundles/one_store_survives_restart` | covered |
| #189 | The first `webui --port` start in a fresh folder seeds it and serves the page on that same start (`webui` since #224, fantastic's canvas page since #390) | `crates/team/tests/webui.rs::webui_port_serves_the_canvas_page_and_its_socket` | `e2e/tests/web/team_page_draws_its_views`, `e2e/tests/bundles/app_team_create_trees` | covered |
| #192 | Nothing coding is made by default: the first run, CLI or app, seeds only the blueprint's lead and its tool agents, and workers are created (#261 replaced team.yaml and the app's roles preset) | `crates/team/src/hydrate.rs::the_blueprint_declares_the_fixed_ids_under_their_parents`, `crates/team/src/hydrate.rs::the_first_run_seeds_the_fixed_ids_with_their_lines_and_config_from_the_yaml` | `e2e/tests/cli/first_run_seeds_no_worker` | covered |
| #193 | The plan (the board went in #351) reads the created tree below the project_lead with each agent's bundle and active/paused/done state, and the task registry's tasks with source, holder and status | `crates/team/src/plan.rs::section_lists_the_tree_below_the_project_lead_with_bundles`, `crates/team/src/plan.rs::section_agent_state_comes_from_its_tasks`, `crates/team/src/plan.rs::section_lists_tasks_with_source_holder_status` | deferred to the e2e phase | units only |
| #194 | Versioned reuse: the github connector's `staleness` verb gives commits and files since a mark's commit per repo and whether the issue changed; the project_lead card records versions and `fork_from` and states the cache rule | `crates/github_connector/src/tests_staleness.rs::staleness_lists_commits_and_files_since_the_commit`, `crates/github_connector/src/tests_staleness.rs::staleness_issue_changed_compares_updated_at`, `crates/team/src/bundles.rs::project_lead_card_records_versions_and_checks_staleness` | deferred to the e2e phase | units only |
| #198 | The team agents draw their own views as base renderers, read-only and token-free: github connector, task registry, bundles registry, cadencer (queue and board went in #351) | `crates/github_connector/src/tests.rs::the_connector_is_drawn_by_its_renderer`, `crates/github_connector/src/tests.rs::reflect_after_calls_holds_no_token_or_key`, `crates/task_registry/src/tests.rs::reflect_carries_the_html_view_with_its_two_read_calls` | `e2e/tests/web/team_page_draws_its_views` | covered |
| #199 | A cadencer digests the created tree for each lead, and its `set {enabled}` switch is persisted; the lead has one from the start, on (#515) | `crates/team/src/cadencer.rs::set_enabled_from_the_page_is_persisted`, `crates/team/src/new_team.rs::the_seeded_cadencer_delivers_a_digest` | `e2e/tests/cadencer/digest_reaches_driver` | covered |
| #207 | Every remaining team kind shows its view in the page with no per-kind code in fantastic: each serves its own renderer with read-only web calls (#390); the declared views, `view.tui` and the puller, webhook and packs kinds are gone (#351, #312, #292) | `crates/agentic_resources/src/tests.rs::the_registry_is_drawn_by_its_renderer_and_reads_its_cards`, `crates/team/src/hydrate.rs::the_seeded_page_leg_holds_exactly_its_stock_and_team_lines`, `crates/agent_view/src/lib.rs::the_page_fills_the_agent_and_the_helpers_and_carries_no_skin_of_its_own` | `e2e/tests/web/team_page_draws_its_views` | covered |
| #211 | Inventory of the written and deferred e2e of the Python harness; stale, the harness is Rust (#376) | none | n/a (not planned) | n/a |
| #212 | The desktop window opens the team's page (never a path that answers 404), and every bundle the first run declares is registered | `app/src/window.rs::window_spec_opens_the_teams_page_url`, `crates/team/src/hydrate.rs::every_declared_module_is_registered` | `e2e/tests/app/shell_serves_the_page`, `e2e/tests/app/window_per_platform` | covered |
| #216 | A visual design of the two-column team page; superseded, the page is the base canvas page (#377) | none | n/a (not planned) | n/a |
| #219 | The binary takes fantastic's command line unchanged (plus the `webui` word, #224); no team.yaml: config is agent records, seeded at the first run (#261) or set with `send`; the free `cli/` scenarios | `crates/team/tests/cli_is_fantastics.rs::fantastic_s_one_shot_words_run_here`, `crates/team/src/webui.rs::no_word_leaves_the_argv_to_fantastic`, `crates/team/src/hydrate.rs::the_cli_leg_sets_a_team_up_and_reaches_no_stock_tool` | `e2e/tests/cli/single_lead`, `e2e/tests/cli/leads_create_leads` | covered |
| #221 | No imported blueprint: the team's agents keep fixed ids (seeded at the first run since #261, made with `create_agent` in the tests), so the cards' lines are true as written; every card carries the how-the-system-works brief | `crates/team/src/bundles.rs::every_card_carries_the_how_the_system_works_brief`, `crates/team/src/hydrate.rs::every_rule_line_names_an_agent_the_team_or_the_stock_tree_declares`, `crates/team/src/new_team.rs::bundles_mode_the_lead_holds_the_registry_and_no_create_line` | `e2e/tests/cli/lead_creates_two` | covered |
| #222 | A fresh folder gets a working team on its first run with no key mode chosen: the team seeds its own key stores and makes no setup agent (#261 replaced the plain-mode choice) | `crates/team/tests/yaml_grants.rs::the_yaml_lines_hold_and_a_second_boot_keeps_them`, `crates/team/src/hydrate.rs::the_first_run_seeds_the_fixed_ids_with_their_lines_and_config_from_the_yaml` | `e2e/tests/bundles/app_team_create_trees` | covered |
| #223 | The main lead granting created agents their key on the credential store; merged, then undone by #233 (reach gives every AI agent its keys) | none | n/a (superseded by #233) | n/a |
| #224 | `webui` recipe word serves the team page from the binary; `webui` with `canvas` refused | `crates/team/src/webui.rs::the_word_takes_port_and_host_in_any_order`, `crates/team/src/webui.rs::canvas_and_run_do_not_go_with_it`, `crates/team/tests/webui.rs::webui_port_serves_the_canvas_page_and_its_socket`, `crates/team/tests/webui.rs::webui_and_canvas_together_are_refused_before_anything_is_written` | `e2e/tests/cli/webui_serves_the_team_page` | covered |
| #225 | The three red free e2e are out of the suite: the two packs tests went with packs (#292), the sidebar test's successor is the base canvas page test (#390) | none (test-side fix, no product change) | `e2e/tests/web/team_page_draws_its_views` | e2e only |
| #227 | The team's own cards create within their asker's lines: the main lead creates a sub-lead and a project_lead, each of which creates a worker; every card is startable by the main lead | `crates/team/src/new_team.rs::leads_and_project_leads_create_workers_with_the_team_cards`, `crates/team/src/new_team.rs::the_main_lead_can_create_every_card` | `e2e/tests/bundles/app_team_create_trees` | covered |
| #229 | The app's lead takes its first pass with no refusal: it holds `read`, `read_stream`, `watch_path`, `unwatch_path` and `watch` on `files` (its directive is now its bundle) | `crates/team/src/new_team.rs::the_leads_first_pass_carries_its_bundles_directive`, `crates/team/src/new_team.rs::bundles_mode_the_lead_holds_the_registry_and_no_create_line` | `e2e/tests/bundles/app_team_create_trees` | covered |
| #233 | No key-grant procedure in the team: the lead holds only `reflect` on the root, reads no key, and the connector reads its key by its own written line (fantastic's reach went with grant model v9) | `crates/team/src/hydrate.rs::the_lead_calls_its_tools_by_its_lines_only`, `crates/team/src/hydrate.rs::the_first_run_seeds_the_fixed_ids_with_their_lines_and_config_from_the_yaml` | `e2e/tests/bundles/app_team_create_trees` | covered |
| #237 | A `gpu` tier (`costs: gpu`, by hand only) runs the cli scenarios on a real model with no script, nothing between the team and the model | `e2e/src/real.rs::an_openai_plug_gives_its_provider_shape` | `e2e/tests/gpu_cli/single_lead`, `e2e/tests/gpu_cli/lead_creates_two` | covered |
| #239 | A restart-from-disk test stops the binary as a person does (SIGTERM, a bounded wait, exit 0) and finds every record; `key_mode.rs` went with the key-mode agent (#261) | `crates/team/tests/yaml_grants.rs::the_yaml_lines_hold_and_a_second_boot_keeps_them` | `e2e/tests/task/spot_notice_sigterm` | covered |
| #241 | A refused second `webui` leaves the running team untouched (no record rewritten) and its page is judged over a limit, not one try; a refused socket upgrade is named, not parsed as a frame | `crates/team/tests/webui.rs::a_kernel_already_running_here_refuses_webui`, `crates/team/tests/webui.rs::webui_port_serves_the_canvas_page_and_its_socket` | n/a (a unit test's flake; webui.rs runs the real binary) | covered |
| #242 | Every cli scenario has an ssh twin: one task split across this host and a clean Podman box reached by ssh through the host exec, SKIP without Podman (the remote kernel of the weak wiring went with the owner's decision of 2026-12-02) | `e2e/src/selftest.rs::no_script_puts_the_team_on_the_box`, `e2e/src/selftest.rs::the_box_is_reached_by_its_config_only`, `e2e/src/selftest.rs::every_ssh_placeholder_is_one_the_box_binds` | `e2e/tests/cli_ssh/single_lead`, `e2e/tests/cli_ssh/lead_creates_two` | covered |
| #245 | `agentic_resources` and `task_registry` are this repo's crates, registered by the team, with no built-in card; a created agent is the asker's child, so the asker reaches it by position (create's grant merge went with grant model v9) | `crates/agentic_resources/src/tests.rs::no_card_is_built_in`, `crates/team/src/lib.rs::register_team_registers_the_task_registry`, `crates/agentic_resources/src/tests.rs::create_creates_a_child_of_the_caller_with_the_cards_lines_on_its_provider` | `e2e/tests/bundles/project_lead_plans_and_runs_issues`, `e2e/tests/bundles/app_team_create_trees` | covered |
| #247 | A created agent tells its parent with a plain `send`, which starts the parent's pass; the registry has no `report` | `crates/team/src/bundles.rs::cards_tell_the_parent_with_send_not_report`, `crates/team/src/new_team.rs::a_created_childs_send_starts_its_ai_parents_pass`, `crates/agentic_resources/src/tests.rs::created_child_sends_its_parent_and_nobody_else` | `e2e/tests/cli/lead_creates_two`, `e2e/tests/cli_ssh/lead_creates_two` | covered |
| #248 | Cabinet moved from fantastic into team, then removed by the wave 1 cleanup (#312); no cabinet crate or registration on main | none | n/a (removed by #312) | n/a |
| #250 | The lead's first pass sends the model exactly one request: the scripted lead ends its chain with `done` (the test is now the bundle-directive one) | `crates/team/src/new_team.rs::the_leads_first_pass_carries_its_bundles_directive` | n/a (a unit test's flake) | covered |
| #251 | A `costs: gpu` test takes its plug from `BACKEND` (vllm, anthropic or openai), a free test never; every plug's records name the model's own endpoint | `e2e/src/real.rs::a_plug_is_keyed_only_by_its_own_set_variable` | `e2e/tests/gpu_cli/single_lead`, `e2e/tests/gpu_cli/lead_creates_two` | covered |
| #252 | Every agent and every model call stay on the host; the box holds no fantastic, no backend and no model key, checked after every ssh twin (the bridge streaming and reconnect checks went with the clean box, owner decision of 2026-12-02) | `e2e/src/selftest.rs::no_script_puts_the_team_on_the_box` | `e2e/tests/cli_ssh/lead_creates_two`, `e2e/tests/cli_ssh/single_lead` | covered |
| #253 | The box never holds the git server's token: the git connector here reads it from this host's store per operation, a revoked store line refuses the push, and the box's commit comes back over ssh | `crates/git_connector/src/tests_secrets.rs::the_https_token_never_leaves_the_agent`, `crates/git_connector/src/tests_secrets.rs::the_helper_gives_no_credentials_for_another_host` | `e2e/tests/cli_ssh/git_credentials` | covered |
| #260 | A click on an agent in the team page (fantastic's canvas page since #390) draws that agent's own renderer on its own calls; the team draws no chat or panel of its own, and the page leg holds only `reflect`, `watch` and the verbs each view calls on the team's agents | `crates/agent_view/src/lib.rs::the_renderer_mounts_the_markup_and_runs_the_script_on_the_agents_own_calls`, `crates/team/src/hydrate.rs::the_seeded_page_leg_holds_exactly_its_stock_and_team_lines` | `e2e/tests/web/team_page_draws_its_views` | covered |
| #261 | The team's fixed agents are written once from `crates/team/blueprint.yaml` at the first run and rehydrated from disk after; a boot creates, updates or grants nothing, and no key-mode agent exists | `crates/team/src/hydrate.rs::the_first_run_seeds_the_fixed_ids_with_their_lines_and_config_from_the_yaml`, `crates/team/src/hydrate.rs::a_second_boot_changes_nothing`, `crates/team/tests/yaml_grants.rs::the_yaml_lines_hold_and_a_second_boot_keeps_them` | `e2e/tests/bundles/app_team_create_trees` | covered |
| #264 | The lead deletes a worker once its task ended and its report is recorded (lead-side; the registry frees nothing), so the registry counts nothing running | `crates/team/src/bundles.rs::the_lead_deletes_a_worker_that_is_done`, `crates/agentic_resources/src/tests.rs::who_runs_after_create_delete_restart` | `e2e/tests/cli/lead_creates_two`, `e2e/tests/cli_ssh/lead_creates_two` | covered |
| #265 | The lead runs on the provider's default model (`E2E_MODEL`) and the workers on `E2E_WORKER_MODEL`, given by the lead's create | none (the harness has no unit for the worker model) | `e2e/tests/gpu_cli/lead_creates_two`, `e2e/tests/gpu_cli/single_lead` | e2e only |
| #267 | Every team_app test that writes and runs a fake binary holds `EXEC_LOCK` (the app runs no binary any more, #377) | n/a | n/a (a unit test's flake) | n/a |
| #272 | A team's usage per model and per agent is read on demand from the provider's `usage` verb (`by_model`, `by_agent`, cost when priced) | `crates/team/tests/readme_guide.rs::readme_says_how_to_read_usage_per_model_and_agent` | `e2e/tests/cli/usage_report` | covered |
| #273 | The github connector's `merge` squashes by default, makes a draft ready first, refuses `rebase`, an off-list repo and a non-default base before any request, and keeps the token out of every reply (a red or pending check is now named in the reply, not refused) | `crates/github_connector/src/tests.rs::merge_squashes_a_green_pr`, `crates/github_connector/src/tests.rs::merge_makes_a_draft_ready_first`, `crates/github_connector/src/tests.rs::merge_github_405_and_409_come_back_as_error_and_reason_without_the_token` | `e2e/tests/task/github_merge_through_connector` | covered |
| #284 | A lead's check-in treats a generating agent as busy and stops only one that loops, never one for being quiet (it may wait for its own long command); the e2e show the states and the rows reaching the lead (the script, not a model, chose to stop neither) | `crates/team/src/bundles.rs::the_four_check_in_copies_say_the_same` | `e2e/tests/cli/checkins_busy_stuck`, `e2e/tests/cli_ssh/checkins_busy_stuck` | covered |
| #289 | A lead verifies a result on GitHub (`pr_status`, `issue_view` through the github connector), never from the local clone alone; a clean local worktree is not a failed task; the e2e shows GitHub's answer reaching the lead (the script, not a model, chose to ask GitHub) | `crates/team/src/bundles.rs::leads_verify_a_result_on_github` | `e2e/tests/bundles/lead_verifies_on_github` | covered |
| #290 | The worker card takes a message headed `[from remote]` as a hand-off from its own team, treated as from its lead, while instructions embedded in data stay never orders | `crates/team/src/bundles.rs::the_worker_takes_a_from_remote_hand_off_as_its_leads` | deferred to the e2e phase | units only |
| #291 | Leads wait by ending the pass (an answer with no call, not `await`) and never start a timer or sleep job; the check-in paragraph is one text in all four copies | `crates/team/src/bundles.rs::leads_wait_by_ending_the_pass_and_never_with_a_timer`, `crates/team/src/bundles.rs::the_four_check_in_copies_say_the_same` | `e2e/tests/cli/checkins_busy_stuck` | covered |
| #292 | Team setup as a yaml preset; superseded by record files the base loads | none | n/a (not planned) | n/a |
| #294 | A list of other issues (cost, agents working right, several kernels, usage in the views); each has its own row or is fantastic's | none | n/a (a list of issues) | n/a |
| #303 | GitHub auth by configuration: personal token or own app by env refs, local only without one | `crates/github_connector/src/tests_auth.rs::personal_token_is_used_as_is_with_no_mint`, `crates/github_connector/src/tests_auth.rs::no_credential_means_local_only_for_every_verb`, `crates/github_connector/src/tests_auth.rs::the_wrong_mode_s_missing_field_is_refused_by_name` | `e2e/tests/task/github_auth_by_env_ref` | covered |
| #306 | The kernel list is the base sidebar's, mounted by the page and collapsible; the team page is now the base canvas page and keeps no markup of its own (#390) | `crates/team/tests/webui.rs::webui_port_serves_the_canvas_page_and_its_socket`, `crates/team/src/hydrate.rs::the_seeded_page_leg_holds_exactly_its_stock_and_team_lines` | `e2e/tests/web/team_page_draws_its_views` | covered |
| #307 | The agent tree is the base sidebar's agents list, drawing the team tree from the page leg's lines on the lead and its tools; the team draws no tree of its own (#390) | `crates/team/tests/webui.rs::webui_port_serves_the_canvas_page_and_its_socket`, `crates/team/src/hydrate.rs::the_seeded_page_leg_holds_exactly_its_stock_and_team_lines` | `e2e/tests/web/team_page_draws_its_views` | covered |
| #311 | Depend on the base with the terminal UI feature off; dropped by the owner (the split was dropped, the dependency stays as it is) | none | n/a (not planned) | n/a |
| #318 | The e2e scenarios run leads and workers as `ai_chat` chats with a `provider_id` (the Python fleets are gone; the Rust setup steps lay the lead's chat fields) | none (test data; no unit checks the laid chat fields) | `e2e/tests/cadencer/digest_reaches_driver`, `e2e/tests/task/one_issue_to_draft_pr` | e2e only |
| #323 | The coding e2e folds a large reply, a thought and a recalled reply, reads folds again and reports the tokens per context part | `e2e/src/ledger.rs::shares_sum_to_the_total_exactly`, `e2e/src/ledger.rs::each_request_is_the_step_between_two_totals` | `e2e/tests/cli/single_lead`, `e2e/tests/cli_ssh/single_lead` | covered |
| #325 | Free tests all start at once, each on its own ports and folders; `--lanes` bounds the model tests; a start whose port was taken meanwhile gets another | `e2e/src/selftest.rs::a_restart_gets_a_new_port_in_its_words`, `e2e/src/selftest.rs::each_box_has_its_own_container_and_a_port_podman_picks` (the lanes are base's launcher, tested there) | `e2e/tests/cli/webui_serves_the_team_page` | covered |
| #329 | The bundles registry writes no extra field (no role, created_by, lead or limits) on what it creates, counts nothing and caps nothing; a fork sits under the caller with the source's record | `crates/agentic_resources/src/tests.rs::create_creates_a_child_of_the_caller_with_the_cards_lines_on_its_provider`, `crates/agentic_resources/src/tests.rs::create_from_makes_a_clone_of_its_source`, `crates/agentic_resources/src/tests.rs::who_runs_after_create_delete_restart` | `e2e/tests/bundles/one_store_survives_restart` | covered |
| #332 | The repo builds on Rust 1.100.0 (`rust-toolchain.toml`) with `global-min-publish-age = "14 days"` in `.cargo/config.toml` | `crates/team/tests/closed_issues.rs::the_toolchain_pin_is_an_exact_rust_1_100_or_later`, `crates/team/tests/closed_issues.rs::cargo_skips_dependency_versions_younger_than_14_days` | n/a (build config) | covered |
| #362 | The Python scenario `ui/chat_in_right_cell` was deleted with the Python UI suite by #390; the Rust browser test replaces that suite | none | n/a (the scenario was deleted by #390) | n/a |
| #372 | The e2e's `openai` plug: the provider record goes straight to an OpenAI-wire server, keyless or keyed | `e2e/src/real.rs::the_openai_plug_is_bases_with_the_sampling_file`, `e2e/src/real.rs::an_openai_plug_gives_its_provider_shape` | `e2e/tests/cli/hosted_openai_wire_home` | covered |
| #374 | Grant model in the team: cards are `can` lines, `create` is `create` with the asker check and the card's create line on the child, the bundle list from the filtered `reflect`, no worker cap | `crates/agentic_resources/src/tests.rs::create_refuses_a_bundle_the_rules_do_not_name_and_makes_nothing`, `crates/agentic_resources/src/tests.rs::a_created_lead_starts_what_the_rules_let_its_bundle_start`, `crates/team/src/hydrate.rs::the_blueprint_holds_v9_lines_only` | `e2e/tests/bundles/app_team_create_trees`, `e2e/tests/cli/lead_creates_two` | covered |
| #375 | The team runs in a canvas: `webui` serves the base canvas page and the team's agents are drawn there | `crates/team/tests/webui.rs::webui_port_serves_the_canvas_page_and_its_socket` | `e2e/tests/cli/webui_serves_the_team_page`, `e2e/tests/web/team_page_draws_its_views` | covered |
| #376 | The team on the current base: one pinned fantastic commit, v9 `can` lines only, the e2e in Rust | `crates/team/tests/fantastic_pin.rs::lock_pins_one_fantastic_commit`, `crates/team/tests/fantastic_pin.rs::the_e2e_lock_pins_the_same_fantastic_commit`, `crates/team/src/hydrate.rs::the_blueprint_holds_v9_lines_only` | `e2e/tests/bundles/app_team_create_trees` | covered |
| #377 | The team's views are renderers on the base canvas page, and the app runs the kernel in its own process | `crates/agent_view/src/lib.rs::the_renderer_mounts_the_markup_and_runs_the_script_on_the_agents_own_calls`, `app/tests/launcher.rs::the_app_serves_the_page_from_its_own_process_and_stop_leaves_nothing` | `e2e/tests/ui/seeded_page_opens_agents`, `e2e/tests/ui/tool_views_real_data`, `e2e/tests/ui/tasks_view_counts_and_detail`, `e2e/tests/ui/worker_view_opens` | covered |
| #390 | The team page is the base canvas page (`kernels`, `agents`, canvas in fit); the team serves no page of its own; the page leg holds only its lines and never reaches the worker's tools | `crates/team/tests/webui.rs::webui_port_serves_the_canvas_page_and_its_socket`, `crates/team/src/hydrate.rs::the_seeded_page_leg_holds_exactly_its_stock_and_team_lines`, `crates/team/src/hydrate.rs::the_page_leg_is_refused_on_the_workers_tools` | `e2e/tests/web/team_page_draws_its_views` | covered |
| #392 | Loose ends: the launcher's Rust twin (the app serves the page from its own process, a held folder is refused, stop leaves nothing), the app probes in Rust, the dead CI step and the fleet wildcard gone | `app/tests/launcher.rs::the_app_serves_the_page_from_its_own_process_and_stop_leaves_nothing` | `e2e/tests/app/window_per_platform` | covered |
| #393 | `github`, `bundles` and `tasks` sit under the lead (team #491; no `user` agent since base#1270), which reaches them by position and holds no written `github_credentials` line; a sub-lead's create line is its own, so it reaches no sibling | `crates/team/src/hydrate.rs::the_blueprint_declares_the_fixed_ids_under_their_parents`, `crates/team/src/hydrate.rs::the_lead_calls_its_tools_by_its_lines_only`, `crates/agentic_resources/src/tests.rs::a_sub_lead_reaches_no_sibling_nor_its_children` | `e2e/tests/bundles/app_team_create_trees` | covered |
| #394 | Leftovers gone: the page URL comes from the base's `canvas_authority`, the pin check reads the lock files only; the Python e2e is ported to Rust | `crates/team/src/webui.rs::the_page_url_names_a_dialable_host`, `crates/team/tests/fantastic_pin.rs::lock_pins_one_fantastic_commit` | `e2e/tests/app/window_per_platform` | covered |
| #399 | A worker waits for a command by starting it and ending its pass with `done`; the `[exec job N ended]` message wakes it (no `status` polling, no `wait_s`) | `crates/team/src/bundles.rs::cards_keep_their_key_text` | deferred to the e2e phase | units only |
| #401 | Every card names its done-criteria, and the leads' ask for one review of the finished diff, not one per step | `crates/team/src/bundles.rs::every_brief_names_its_done_criteria` | n/a (card text; a scripted run cannot show its effect on a model) | covered |
| #402 | A worker reports a blocker at once as `blocked: <what> — <why> — <what would unblock it>` and ends its pass; the lead relays it at once to the person and goes on | `crates/team/src/bundles.rs::a_blocker_is_reported_at_once_and_relayed_to_the_person`, `crates/team/src/bundles.rs::cards_keep_their_key_text` | `e2e/tests/cli/worker_blocked` | covered |
| #407 | Every commit in a worktree carries the git connector's configured author, a shell `git commit` included (`worktree_add` writes the author into the worktree's config, not the repo's) | `crates/git_connector/src/tests.rs::a_shell_commit_in_a_worktree_carries_the_records_author`, `crates/git_connector/src/tests.rs::the_repos_own_checkout_keeps_no_worktree_author`, `crates/git_connector/src/tests.rs::commit_signs_off_with_the_identity_and_trailers` | `e2e/tests/turns/worker_finishes_small_spec`, `e2e/tests/task/one_issue_to_draft_pr` | covered |
| #412 | The connector's `merge` merges whatever the checks say (none, pending, red, green) and names the check state in its reply; the other refusals stay | `crates/github_connector/src/tests.rs::merge_sends_a_red_or_pending_check_and_names_it_in_the_reply`, `crates/github_connector/src/tests.rs::merge_merges_a_pr_with_no_checks_and_says_so`, `crates/github_connector/src/tests.rs::merge_refuses_a_base_that_is_not_the_default_branch` | `e2e/tests/task/github_merge_through_connector` | covered |
| #414 | Work on a second repository: the main lead makes one git and one github agent per repo, and gives the new connector its line on the key store | `crates/team/src/bundles.rs::the_lead_card_gives_the_connector_pair_to_the_main_lead_alone` | `e2e/tests/task/second_repo_pair` | covered |
| #415 | The check-in text asks for the answer "unchanged" and no call when nothing changed; the e2e shows that text reaching the lead and the person getting only what the lead says (the script, not a model, chose the answer) | `crates/team/src/bundles.rs::the_four_check_in_copies_say_the_same` | `e2e/tests/cli/checkin_unchanged_quiet` | covered |
| #435 | The README presents the team as a software factory | none | n/a (docs) | n/a |
| #440 | `github push` with no `git` on the record is refused, naming the field to set | `crates/github_connector/src/tests.rs::push_refuses_a_remote_off_the_allowlist_or_off_github` | `e2e/tests/task/github_pr_through_connector` | covered |
| #441 | A `spec_reviewer` reads the files and the diff of the worktree it reviews and is refused every write | `crates/team/src/new_team.rs::a_spec_reviewer_reads_its_worktree_and_is_refused_a_write` | `e2e/tests/task/one_issue_to_draft_pr` | covered |
| #444 | The leads' cards say how to run several tasks at once (text only; no test reads the section) | none | n/a (card text) | n/a |
| #447 | A scheduled job: a scheduler under the lead fires the lead only when its command prints; a job due while its last run works is skipped; the page pauses, resumes and deletes a job on a scheduler named `scheduler_…` and reaches no other | `crates/team/src/hydrate.rs::the_page_leg_pauses_resumes_and_deletes_a_leads_job_and_no_other_scheduler`, `crates/team/src/hydrate.rs::the_seeded_page_leg_holds_exactly_its_stock_and_team_lines`, `crates/team/src/new_team.rs::a_scheduled_job_reaches_the_lead_only_when_its_command_prints_and_not_while_paused` | `e2e/tests/cli/scheduled_job_condition`, `e2e/tests/ui/scheduled_job_buttons` | covered |
| #450 | A kill with no notice leaves nothing doubled and nothing stuck: one pull request, a stale lock and a half-made worktree repaired, the running task and the lead's cut call told after the restart | `crates/github_connector/src/tests.rs::pr_create_answers_the_open_pull_request_of_its_branch`, `crates/github_connector/src/tests.rs::comment_answers_its_own_same_body_made_before_the_start`, `crates/git_connector/src/tests.rs::a_lock_and_a_gone_worktree_left_by_a_killed_run_are_repaired_before_a_write`, `crates/team/src/cadencer.rs::the_last_digest_row_restores_the_tree_and_the_digest_time` | `e2e/tests/task/kill_mid_pr_create`, `e2e/tests/task/kill_mid_commit_worktree`, `e2e/tests/bundles/kill_running_task`, `e2e/tests/cli/lead_chain_kill`, `e2e/tests/task/spot_notice_sigterm`, `e2e/tests/task/kill_loop_fake_forge` | covered |
| #457 | The registry is the one way an agent of the team starts an agent: its rules say who starts what and the lines each child gets | `crates/team/src/new_team.rs::bundles_mode_the_lead_holds_the_registry_and_no_create_line`, `crates/agentic_resources/src/tests.rs::an_asker_starts_through_the_registry_only_what_the_rules_name`, `crates/agentic_resources/src/tests.rs::create_refuses_a_bundle_the_rules_do_not_name_and_makes_nothing` | `e2e/tests/cli/lead_chain_kill`, `e2e/tests/cli/refused_create_then_bundles` | covered |
| #462 | A browser test shows a lead's create in its chat: the ack, the done message and the new agent in the list | none (it is an e2e) | `e2e/tests/web/lead_create_shows_in_chat` | e2e only |
| #470 | Flaky launcher test that read a child's arguments before they were written; the app starts no child any more (#377) | none | n/a (a unit test's flake) | n/a |
| #472 | The lead makes a program agent (`py_agent.tools`) through the registry | `crates/team/src/hydrate.rs::every_rule_line_names_an_agent_the_team_or_the_stock_tree_declares`, `crates/team/src/new_team.rs::a_sub_lead_starts_what_the_rules_offer_it` | `e2e/tests/bundles/lead_creates_program_agent` | covered |
| #473 | Every start makes the work folder and the sandbox home the seeded worker tools point at | `crates/team/src/hydrate.rs::the_seed_makes_the_worker_folders_on_every_start` | `e2e/tests/cli/fresh_team_has_its_folders` | covered |
| #474 | `fleet_changed` is published for a tool agent the registry's rules hand lines to, as for an agent on a card | `crates/agentic_resources/src/tests.rs::a_tool_bundle_the_rules_hand_lines_to_is_in_the_fleet` | `e2e/tests/bundles/lead_creates_program_agent` | covered |
| #477 | The lead's card names the registry's `create`, never a direct `create_agent`, as the way to start an agent | `crates/team/src/bundles.rs::lead_card_starting_an_agent_section_names_create_agent_only_as_the_wrong_route` | `e2e/tests/cli/refused_create_then_bundles` | covered |
| #481 | Every line on the worker's exec holds the verbs that drive and stop a terminal job | `crates/team/tests/worker_exec.rs::every_worker_exec_line_holds_the_ten_verbs` | `e2e/tests/cli/worker_drives_a_terminal` | covered |
| #482 | The lead's check-in reaches it only while the task registry lists a running task | `crates/team/src/new_team.rs::the_cards_check_in_comes_only_while_a_task_runs` | `e2e/tests/cli/checkin_unchanged_quiet` | covered |
| #484 | The lead's card routes an agent of custom code through the registry's `create`, and says that delete is final, pause keeps and `from` copies | `crates/team/src/bundles.rs::the_lead_card_routes_custom_code_through_bundles_create` | `e2e/tests/bundles/lead_creates_program_agent` | covered |
| #490 | The team page opens on the blueprint's own skin and background | `crates/team/src/hydrate.rs::the_blueprint_declares_the_fixed_ids_under_their_parents` | `e2e/tests/web/team_page_draws_its_views` | covered |
| #491 | The team's agents sit under the lead; the page is found by bundle, the cadencer's scope is its place, and a child copies its asker's lines on the team's tools | `crates/team/src/hydrate.rs::the_blueprint_declares_the_fixed_ids_under_their_parents`, `crates/team/src/webui.rs::the_main_page_is_found_by_bundle_and_position`, `crates/agentic_resources/src/tests.rs::a_second_leads_worker_gets_its_exec_not_the_first_teams`, `crates/team/src/cadencer.rs::the_scope_is_the_cadencers_parents_subtree` | `e2e/tests/bundles/app_team_create_trees` | covered |
| #499 | The team works with the tools at hand, with or without a repository or an issue: the lead's card takes work on files alone and shows the `add` call that records work with no issue; such a task is seen by the cadencer, asked about until and after it is done, and woken after a restart; a repo with no clone gets one by a command of the worker's exec, a new one starts with `git init` and one commit and needs no remote | `crates/team/src/bundles.rs::the_lead_card_takes_work_with_no_repository`, `crates/team/src/new_team.rs::the_lead_records_work_with_no_issue_and_its_cadencer_sees_it`, `crates/git_connector/src/tests.rs::a_new_repo_with_one_commit_and_no_remote_opens_a_worktree_and_commits`, `crates/team/tests/worker_exec.rs::a_worker_shell_makes_a_repo_and_clones_one_that_needs_no_key` | `e2e/tests/task/context_on_disk`, `e2e/tests/task/context_on_disk_restart`, `e2e/tests/task/second_repo_pair`, `e2e/tests/task/gitflow_from_scratch` (scripted; the real-model twins are not written) | covered |
| #501 | The kill of `lead_chain_kill` comes once the kernel's store holds the call, so the notice after the restart can name it | `e2e/src/scenarios.rs::a_call_is_stored_once_the_kernels_store_holds_its_row` | `e2e/tests/cli/lead_chain_kill` | covered |
| #521 | Rights: a project lead's workers get a worktree from its parent, a create's fields hold no lines and no nested agents, a clone gets only the lines the asker still holds, an epic is closed by no agent, the blueprint offers shipped bundles only | `crates/team/src/bundles.rs::a_project_lead_gets_its_workers_worktrees_from_its_parent`, `crates/agentic_resources/src/tests.rs::fields_set_the_record_and_never_the_lines`, `crates/agentic_resources/src/tests.rs::a_clone_of_the_asker_gets_only_the_lines_the_asker_still_holds`, `crates/github_connector/src/tests.rs::closing_an_epic_is_refused_whoever_the_caller_says_it_is`, `crates/team/src/hydrate.rs::the_blueprints_create_lines_name_shipped_bundles_only` | n/a (checks of the registry and the connector, each at its own call) | units only |
| #522 | The cards tell the lead and the workers what the program does: a task starts from the remote's newest commit, the reviewer gets the whole diff, a finished worker is deleted when nothing goes back to it, no agent is stopped for a refused call | `crates/team/src/new_team.rs::a_worktree_opened_as_the_lead_card_says_starts_from_the_remotes_newest_commit`, `crates/team/src/bundles.rs::the_reviewer_is_handed_the_whole_diff`, `crates/team/src/bundles.rs::the_lead_deletes_a_worker_that_is_done`, `crates/team/src/bundles.rs::a_lead_sends_a_sub_lead_its_instructions_only`, `crates/team/src/bundles.rs::the_lead_stops_no_agent_for_a_refused_call`, `crates/team/src/bundles.rs::every_agent_a_card_sends_to_is_laid_or_a_name_it_explains` | n/a (instructions to a model; a scripted run cannot show what a model makes of them) | covered |
| #524 | Each cadencer has its own settings and timer; no tool counts as an idle worker; a chat with no model is sent nothing until it has one; a paused lead is not asked; a beat that only asks writes no row; a bridge added or removed is told; a task keeps one row; a bundle that failed to load is listed with its error | `crates/team/src/cadencer.rs::a_second_cadencer_leaves_the_first_its_settings_and_its_timer`, `crates/team/src/cadencer.rs::heartbeat_counts_no_tool_as_an_idle_worker`, `crates/team/src/cadencer.rs::a_chat_with_no_model_is_sent_nothing_until_it_has_one`, `crates/team/src/cadencer.rs::a_paused_lead_is_not_asked_until_it_is_resumed`, `crates/team/src/cadencer.rs::a_beat_that_only_asks_an_idle_lead_appends_no_row`, `crates/team/src/team_notice.rs::a_bridge_added_and_then_removed_is_told_to_its_lead`, `crates/task_registry/src/tests.rs::a_task_keeps_one_row_however_often_it_changes`, `crates/agentic_resources/src/tests.rs::reflect_lists_a_bundle_that_failed_to_load_with_its_error` | `e2e/tests/cadencer/no_model_quiet` | covered |
| #526 | What the binary and its web page say is in resource files, word for word; the last old-form test cards are bundle files | `crates/team/src/webui.rs::bad_flags_are_refused_in_fantastic_s_words`, `crates/team/src/webui.rs::canvas_and_run_do_not_go_with_it` | n/a (texts and tests only) | units only |
| #531 | The main lead sets what the page's file list shows, the folder and what of it; the open page follows, and a folder outside the work folder is refused | `crates/team/src/new_team.rs::the_main_lead_sets_what_the_file_list_shows` | `e2e/tests/web/lead_shows_files_and_gives_rights` | covered |
| #532 | A lead gives an agent it started a line it holds while that agent runs, and its card, the worker's and the registry's refusal say so | `crates/team/src/new_team.rs::a_lead_gives_an_agent_it_started_a_line_of_its_own`, `crates/team/src/bundles.rs::the_cards_say_how_a_right_is_given_and_asked_for`, `crates/agentic_resources/src/tests.rs::fields_set_the_record_and_never_the_lines` | `e2e/tests/web/lead_shows_files_and_gives_rights` | covered |
| #534 | The calls the cards show and the script plug writes hold the verb and its arguments beside the routing, the base's one form | `crates/team/src/bundles.rs::every_call_a_card_shows_is_whole`, `e2e/src/scripted.rs::a_send_renders_in_the_json_call_form` | `e2e/tests/cli/worker_wrong_calls_get_hints` | covered |
| #536 | The cadencer the first run seeds carries `delete_lock`: the lead changes its settings, and its delete is refused until an update clears the lock | `crates/team/src/hydrate.rs::the_lead_sets_its_cadencer_and_deletes_it_not` | n/a (the kernel's own lock, base tests it) | units only |
| #539 | The team notice names what was added and removed; a lead is told only what others changed, and only the agent added whom to report to | `crates/team/src/new_team.rs::a_lead_is_told_what_others_changed_in_its_team_and_not_what_it_did`, `crates/team/src/team_notice.rs::message_names_what_changed_and_each_member_with_parent_and_bundle` | `e2e/tests/cli/lead_creates_two` | covered |

### Inventory: closing PRs

Each closed issue with the merged PRs that name it as their issue (`For`, `Part of`, `Covers`, `Closes` or the title); where none does, the merged PRs that link it, or the PR its closing comment names. Not planned issues list none.

- #2 README: a guide a third party can follow: #82, #151, #157
- #3 The secrets guard: a unit test that no secret ever leaves an agent: #19
- #4 The fantastic_team binary: a headless fantastic host plus this repo's bundles; --canvas optional: #17, #62
- #5 git connector: worktrees, branches, commits, push to any remote — credentials by ref, never in the worker: #20
- #6 github connector (optional): a reusable GitHub App, bound in team.yaml with its directive: #44
- #7 queue agent: tasks as data — add, list, get, take (atomic, leased), renew, done; shared by N workers or M leads: none (not planned)
- #8 exec restriction for workers: no forge credentials, forge CLIs refused — the one rule enforced in code: #18
- #9 team.yaml: agent templates, connector bindings with directives, the queue's location — no topology, no provider names in code: #24
- #10 The PR footer: lane, model, time, tokens and cost on every pull request: #64
- #11 Task templates per kind of work (code with git, code with GitHub, research, docs, triage) and the generator: #59
- #12 media: a short animation of how a team works (manim → mp4): #13, #78
- #14 Directives as files: the worker's (take → do → done → repeat) and the lead's (create, hand out, keep going, stop, clean up): #23
- #15 Weak binding to fantastic: releases by semver by default, git or a local checkout as overrides: #65
- #16 The first agent's instructions: --instructions / --instructions-file, and --workers / --leads / --per-lead rendered into instruction text: #63
- #21 Remote start: launch a team on another machine over SSH, keys piped into its environment (never on its disk): #60
- #22 The team tree from config: the binary creates the tools under the first agent, so the lead can grant them to its workers: #69
- #25 puller/monitor agent replaces the dispatcher: pulls labelled issues into task files, watches lanes and leases — no dispatching: #68
- #28 Issue-keeper role: a small-model agent does the issue bookkeeping (links, checklists, board fields, labels, closing on merge): #66, #169
- #29 The team board: an agent that pulls all open issues, tracks who does what, audits and asks — never assigns — with a TUI and a web view: #73, #108
- #30 App registration for third parties: the manifest flow shipped in this repo: #72
- #31 Per-repo configuration: .github/team.yaml in the served repo: #79
- #32 Events: react to new issues and PR comments without polling (webhooks, optional): #76
- #33 Least-privilege permissions and a security review of the app: #70
- #34 Install guide: from zero to a first team on your repo in 15 minutes: #71
- #36 Agent view: full-width agent views, sidecars in chats, optional model-made canvases in an iframe: #77, #176, #206
- #38 Surfaces are opt-in: fully headless by default; --port serves the web UI, --tui the terminal UI: #62, #177
- #40 Worker packs: pack and install a worker with its sub-agents: #83, #86, #91, #132, #150, #158, #161, #173
- #41 Pack evals and a measured record: a pack proves it works on the buyer's own models: #90, #93, #133, #144, #150, #156, #162, #165, #174
- #42 Pack registry and listing: browse, install and update packs: #89, #92, #93, #144, #150, #156, #163, #175
- #46 CI by hand, like fantastic: units by default, units + e2e with -f e2e=true: #125, #135, #138, #139
- #48 Secured shift-to-shift links: design first (no code yet): none (not planned)
- #49 Remote runner through a tunnel: start the team on the GPU box, reach it from the laptop: #60
- #51 README for AIs: a CLI AI that reads it knows how to run a team: #74
- #52 SaaS: hosted shifts behind the Fantastic Shift GitHub App: none (not planned)
- #53 Later: a list of your teams, pick one to open: none (not planned)
- #54 Paid authenticated relay: reach your own shift from anywhere through the SaaS: none (not planned)
- #56 Rename the code from shift to AISixteen Fantastic Team — after all open PRs merge: #61
- #57 Cadencer: every minute (configurable), each lead gets a digest of the level directly below it: #67
- #58 The dispatcher is the main view: teams, groups and workers in one tree; click one to open its canvas (dispatcher[recursive canvases]): #75, #103, #104, #106, #108, #129, #143, #149, #155, #160, #165, #167, #172
- #80 README: play the how-it-works video inline instead of downloading it: none (not planned)
- #95 Group driver: an AI at the head of every group, woken only by a digest or an escalation: #98, #99, #100
- #96 Design briefs: an idempotent task that carves an app's screens into design/ for Claude Design (HTML pasted back): #131, #145, #419
- #101 main: refresh Cargo.lock and rustfmt once — every PR carries the spillover; document Go ≥ 1.21: #105
- #102 Group driver: a new task must start the worker with a clear context: #107
- #109 Board: groups and drivers from config, so the cadencer can deliver: #110, #111
- #112 Cadencer on a live kernel: timer never starts, set refused, tick yields no digest: #113
- #114 Driver directive: clear and hand out in two turns (calls in one turn race): #116
- #115 Board: a member working on an inquiry shows as busy, so digests follow real work: #117
- #119 fantastic_team ignores SIGTERM/SIGINT after running with active agents (needed kill -9): #123
- #120 Cadencer settings, board and timer are lost on restart (quiet/cadence reset, no beats until configure): #128
- #121 github_connector: no way to create, close or reopen an issue as the app: #130
- #122 App sidebar: workers and their subagents on one level (subagents collapsed by default); an agent opens as a full-screen chat: #129, #178
- #127 Load and progress view: code gives the numbers, the LLM decides what to show (no coded modes): #140
- #136 Two builds: a general build (stock exec) and a GitHub build that applies the exec patch; the github connector in both: #141
- #146 README: bring the how-it-works video back, playing inline as an animated preview (lost in #82): #148
- #152 Later: delete the how-it-works video and its GIF from the repo and the README: #153
- #164 CI: make cleanup steps optional, off by default: #168
- #180 App launcher never ready: waits for 200 at / but the binary's --port answers 404 there: #188
- #181 --port does not serve /team_page and /team_ws: worker view and sidebar can't open in the binary's web UI: #187
- #182 No e2e can cover a successful hosted pack install: https-only with public roots refuses a local test registry: none (not planned)
- #185 Roles: configure agentic_resources with the coder role set and team limits: #190, #191, #195, #200, #270
- #189 First --port start in a fresh directory only seeds; the page is served from the second start: #203
- #192 Two modes: CLI runs only what team.yaml defines (no default coders); the app ships a roles-mode preset: #197
- #193 Board shows the roles-mode state: the created tree and the task_registry tasks: #196
- #194 Versioned reuse: issue + project + agent versions, fork from marks to reuse context and cache: #202
- #198 Renderers for the team agents: queue, board, github, dispatcher: #200
- #199 Cadencer on by default in both modes, a UI switch, and digests over the created tree: #201
- #207 Declared web and TUI views for every team agent kind: #210
- #211 e2e phase: inventory of written and deferred e2e: none (not planned)
- #212 Team app first window run: the window opens a 404, the preset's lead and views are skipped at boot, worker_view errors on boot: #213, #214, #215, #259, #420
- #216 Team page: visual design from Claude Design (two columns): none (not planned)
- #219 CLI is fantastic's CLI; team.yaml dropped, config is fantastic records; e2e cli scenarios (free tier): #220, #268
- #221 No blueprints: the app and all tests create agents with create_agent; a "how the system works" brief in the agents' prompts: #226
- #222 Fresh folder: the app can't create a team — choose fantastic's plain key mode first: #231
- #223 Created agents can't read their key — the main lead grants them on the credential store: #232
- #224 webui: a recipe word that serves the team page from the binary, like canvas: #235
- #225 Three free e2e red since before #220 (packs_view panel removed, old sidebar layout): #236
- #227 Role cards: the lead can't create a sub-lead, a project_lead can't create a worker (create refuses wider grants): #228
- #229 The app's main lead can't take a turn: it holds only read on files, its system prompt file needs watch: #230
- #233 God mode like fantastic: undo #223's key-grant procedure and the lead's update_agent on the root: #234
- #237 e2e gpu tier: the five CLI scenarios on the shared model server (vllm plug), no script: #238
- #239 key_mode test: SIGKILL before the persist flush loses records on restart (flake): #240
- #241 webui test: the running team's page stops answering after a refused second webui (flake): #243, #257
- #242 e2e: the six CLI scenarios split across a local and an ssh-remote kernel (Podman), weak wiring: #244
- #245 Move agentic_resources and task_registry from fantastic into team; create merges grants: #246
- #247 Fewer verbs: report becomes send; review the registries' verbs against the kernel's: #255, #445, #446
- #248 Move cabinet from fantastic into team: #249
- #250 Flaky: the_leads_first_turn_reads_its_system_prompt_file (mock gets 2 requests): #254
- #251 e2e: gpu scenarios pick their model server with BACKEND (vllm or anthropic); relay caching and usage: #256
- #252 e2e ssh twins: backends only on the master; remote agents stream LLM tokens through the kernel bridge: #262
- #253 e2e ssh twin: the remote gets git credentials through the kernel bridge from the master's store, never stored there: #263
- #260 Team page pane: draw the agent's html view, or its name card; no canvas renderers, no canvas by default: #349
- #261 Team hydrates like fantastic, described in yaml only: first-run blueprint with fixed ids and grants, fs loader, no boot code: #266
- #264 BUG: a finished worker is not deleted; the roles registry keeps counting it running: #288, #300
- #265 e2e: the lead's model and the workers' model set apart (E2E_MODEL, E2E_WORKER_MODEL): #271 (named in its closing comment)
- #267 Flaky: launch_tunnel_spawns_ssh_with_forward_and_returns_local_url fails "Text file busy" (two team_app tests skip EXEC_LOCK): #286
- #272 Check per model report extractable from a team on demand: #297
- #273 github connector: a merge verb (squash a green PR): #283, #299
- #284 Check-ins: a generating agent is busy, not stuck — leads kill working agents: #287, #293, #300
- #289 Leads verify results on local git only and report done work as failed: #295
- #290 Workers refuse legitimate [from remote] hand-offs as untrusted: #295
- #291 Leads wait with sleep exec jobs instead of await on their check-ins: #295, #302
- #292 Team setup as a yaml preset (provider with caching, connectors, roots, limits) instead of a script: none (not planned)
- #294 Next batch (very important): cost, agents working right, several kernels, usage trackers in the UI: none
- #303 GitHub auth switch: personal token or own app, set in creds; no web, no setup word: #309
- #306 Kernel sidebar: a separate agent with its own view, built to move into the base canvas later: #348
- #307 Agent and file tree: one tree view rooted at the Lead, files enter through folder and file views: #348
- #311 Depend on the base with the terminal UI feature off: none (not planned)
- #318 e2e: fleets and probes still use providers as chats (13 reds after the chat/provider split): #320
- #323 Coding e2e: every coding scenario covers the three atomic folds and rereads, and reports tokens per context part: #324, #431, #434
- #329 Task registry: chat fields through a team meta bundle, not a Kernel::update stamp after create: #330
- #332 Move to Rust 1.100: never-type fallback, Cargo unused-dependency lint, min-publish-age: #370 (named in its closing comment), with fantastic#661
- #362 ui/chat_in_right_cell red after the view skins (#360): none (closed when the test passed on main)
- #372 e2e: an `openai` plug (openai_backend) for the gpu tests: #373, #423, #428
- #374 Grant model: team — cards, create as create, credentials, team in a canvas: #391
- #375 Team binary canvas mode: team instantiable inside canvases: none
- #376 Team CLI on the current base: repin, v9 grants, Rust e2e launcher, Python deleted: none
- #377 Team web wave: the 2-col agent, views as renderers, embedded app, ui/app twins in Rust: #432, #433
- #390 Team UI aligned with base canvas layout: kernels / agents / canvas (fit on the selected agent): #391
- #392 Loose ends: dead CI step, old Python app tests, launcher test twin, exec files wildcard: none
- #393 Grants: the lead owns github/bundles/tasks by position; sub-lead lines keyed to the main lead; team patches base records: #395, #396
- #394 Leftovers and reach: Python e2e, re-coded base helpers, direct record reads, dead items: #419
- #399 Worker brief tells workers to poll status with the removed wait_s: #400, #403
- #401 Briefs: goal, reasons and done-criteria instead of a fixed worker-per-bug shape and boosters: #404, #405
- #402 Workers report a blocker at once; the lead relays it to the person: #404, #405
- #407 A commit made in an agent's exec shell gets an invented author: every commit in a worktree should carry the configured author: #408
- #412 github merge: the check state is information in the reply, not a refusal: #413
- #415 CRITICAL (TBD): a check-in makes the lead repeat its whole status at full cost: #479
- #435 Rebrand README and GitHub page: the team as a software factory: #436, #437
- #440 github push with no git agent on the record fails late as a git auth error: #442
- #441 spec_reviewer cannot read the change it reviews (no read lines): #443
- #444 Lead directive: default multitask practice (forks first, same-worker follow-ups, warm builds, code-then-integrate): #446
- #457 The registry is the one way team AI agents start agents (rules: who starts what, each child's lines): #458, #459, #460, #461, #463, #464, #465, #466, #467, #468
- #462 e2e: a click test shows a lead's create in its chat (ack, done message, new agent in the list): none
- #470 flaky: app launcher start_runs_one_child_and_stop_leaves_none reads args before the child writes them: #478
- #472 Lead cannot make a program agent (py_agent.tools) through the registry: #475, #476
- #473 First start does not make the work folder and sandbox home: #475
- #474 Registry fleet_changed skips tool agents (py_agent, scheduler): #475
- #477 A refused direct create_agent does not point the lead to the registry (bundles create): #480
- #481 Workers drive terminals and browsers: full exec lines on worker_exec: #485
- #482 No pending task, no check-in: the lead's timer does not wake it while nothing is pending: #485
- #484 Cards: custom-code agents go through bundles.create; delete is final, pause keeps, from-copy restores: #486, #487
- #490 Team page: its own skin and a low-GPU 2D styled background: #493
- #491 Ids follow consumption: team composition errors (base #1271): #492

## Gaps still open

The issues the coverage check reopened (see #147), and the rows above that were `missing`. A line is ticked only when the test it asks for exists on main.

- [x] #28: units for `issue_edit` and `project_field_set` now exist (`crates/github_connector/src/tests.rs`); its e2e is `e2e/tests/task/issues_through_connector`.
- [x] #36: closed on 2026-10-31; its row above cites `e2e/tests/web/team_page_draws_its_views`, which draws each team agent's view on the base canvas page.
- [x] #57: `e2e/tests/cadencer/digest_reaches_driver` runs the cadencer in the built binary and sees a digest reach a driver.
- [x] #122: `e2e/tests/web/team_page_draws_its_views` opens the base canvas page in a real browser against the live binary: the sidebar's kernels and agents lists and each team agent's view.
- [x] #102: `crates/team/src/bundles.rs::cards_keep_their_key_text` pins the lead card's `context_clear` before a new task; its e2e is still deferred to the e2e phase.
- [x] #114: `crates/team/src/bundles.rs::cards_keep_their_key_text` pins the lead card's two-turn hand-out ("Turn 1", "Turn 2"); its e2e is still deferred to the e2e phase.
- [x] #164: `crates/team/tests/closed_issues.rs::ci_cleanup_input_is_a_boolean_off_by_default` and `crates/team/tests/closed_issues.rs::every_workflow_saves_caches_only_when_cleanup_is_on`.
- [x] #332: `crates/team/tests/closed_issues.rs::the_toolchain_pin_is_an_exact_rust_1_100_or_later` (an exact pin, 1.100.0 or later) and `crates/team/tests/closed_issues.rs::cargo_skips_dependency_versions_younger_than_14_days`.

## Unit coverage numbers

Measured with `sh scripts/coverage.sh` (one `cargo llvm-cov -p <crate>` run per workspace member, counting only that crate's own source files). Line numbers are the same on the pinned toolchain (rustc 1.100.0) and on nightly; branch numbers need `RUSTUP_TOOLCHAIN=nightly sh scripts/coverage.sh`. Measured 2026-12-11 on Linux (nightly rustc 1.102.0, e25a27c33 2026-12-10).

| crate or package | line coverage | branch coverage |
| --- | --- | --- |
| team | 97.69% (4900 of 5016 lines) | 78.70% (351 of 446 branches) |
| app (team_app) | 92.74% (715 of 771 lines) | 84.27% (75 of 89 branches) |
| git_connector | 92.34% (904 of 979 lines) | 76.00% (114 of 150 branches) |
| github_connector | 94.43% (2593 of 2746 lines) | 69.75% (166 of 238 branches) |
| agentic_resources | 93.25% (359 of 385 lines) | 72.92% (35 of 48 branches) |
| task_registry | 97.25% (672 of 691 lines) | 86.36% (76 of 88 branches) |
| agent_view | 76.79% (43 of 56 lines) | 44.44% (8 of 18 branches) |
| shell scripts (`tests/*.sh`) | not measured: `cargo llvm-cov` instruments Rust code only | not measured |

The gate: `scripts/coverage-floor.txt` records each crate's line-coverage floor (the numbers above), and the CI `coverage` job runs `sh scripts/coverage.sh | sh scripts/coverage-check.sh`, which fails when a crate drops below its floor, a crate's run fails, a crate has no floor, or a floor names a crate that was not measured (`tests/coverage_check.sh`, `crates/team/tests/ci_workflow.rs::ci_coverage_job_gates_every_crate_on_its_floor`). Floors are raised by hand after a run; never lowered to make a run pass.

## Unreached public functions and error paths

Not yet inventoried: it needs the llvm-cov run above. When it exists, each public function, verb handler and error path no unit test reaches gets a test or a line saying why not.
