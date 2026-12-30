# SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
# SPDX-FileCopyrightText: 2026 q0wkp
# SPDX-License-Identifier: AGPL-3.0-only
# Modified by q0wkp in 2026: added strings for the SSH manager, zmx sessions, BYOP prompts and inspector, command explanations, update flow, and Tab's settings and completions menu; removed Windows strings; renamed the Warp and Zap names to ZapNG; removed the fork menu item of Warp's removed dogfood channels; removed the label of the debug-link conversation loader.

# ZapNG Desktop — English (source-of-truth locale)
# 本文件由多 agent 并行编辑,各自维护自己的 SECTION,key 以 surface 前缀隔离避免冲突。
# 加 key 时 ctrl-F 找到对应 SECTION 头追加;新 surface 在文件末尾加新 SECTION。
#
# 命名规范:kebab-case,前缀按 surface,例 settings-ai-title / drive-folder-rename-title
# 变量插值用 Fluent { $name } 语法,不要拼接

# =============================================================================
# SECTION: common (Owner: foundation)
# =============================================================================

app-name = ZapNG
app-tagline = The local-first agentic terminal for developers

common-ok = OK
common-cancel = Cancel
common-apply = Apply
common-save = Save
common-delete = Delete
common-confirm = Confirm
common-close = Close
common-reset = Reset
common-back = Back
common-next = Next
common-yes = Yes
common-no = No
common-continue = Continue
common-approve = Approve
common-deny = Deny
common-import = Import
common-upgrade = Upgrade
common-default = Default
common-editing = Editing
common-viewing = Viewing
common-tooltip-enter-edit-mode = Click to start editing
common-tooltip-exit-edit-mode = Click to exit editing
common-restored = Restored
common-continued = Continued
common-deleted = Deleted
common-send-feedback = Send Feedback
common-something-went-wrong = Something went wrong
common-no-results-found = No results found.
common-edit = Edit
common-add = Add
common-remove = Remove
common-rename = Rename
common-copy = Copy
common-paste = Paste
common-search = Search
common-view = View
common-loading = Loading…
common-error = Error
common-warning = Warning
common-info = Info
common-success = Success
common-all = All
common-none = None
common-unknown = Unknown
common-open = Open
common-restore = Restore
common-duplicate = Duplicate
common-export = Export
common-trash = Trash
common-copy-link = Copy link
common-untitled = Untitled
common-retry = Retry
common-maximize = Maximize
common-discard = Discard
common-undo = Undo
common-commit = Commit
common-push = Push
common-publish = Publish
common-create = Create
common-configure = Configure
common-dismiss = Dismiss
common-manage = Manage
common-failed = Failed
common-done = Done
common-working = Working
common-cut = Cut
common-previous = Previous
common-suggested = Suggested
common-copied-to-clipboard = Copied to clipboard
common-new = New
common-no-results = No results
common-learn-more = Learn more
common-skip = Skip
common-get-warping = Get Zapping
common-try-again = Try again
common-settings = Settings
common-recommended = Recommended
common-enabled = Enabled
common-disabled = Disabled
common-free = Free
common-stop = Stop
common-ignore = Ignore
common-list-prefix = {" - "}
common-current-directory = the current directory

# =============================================================================
# SECTION: agent-management (Owner: agent-i18n-remaining)
# Files: app/src/ai/agent_management/**
# =============================================================================

agent-management-filter-all-tooltip = View your agent tasks plus all shared team tasks
agent-management-filter-personal = Personal
agent-management-filter-personal-tooltip = View agent tasks you created
agent-management-get-started = Get started
agent-management-view-agents = View Agents
agent-management-clear-filters = Clear filters
agent-management-clear-all = Clear all
agent-management-new-agent = New agent
agent-management-status = Status
agent-management-source = Source
agent-management-created-on = Created on
agent-management-has-artifact = Has artifact
agent-management-harness = Harness
agent-management-environment = Environment
agent-management-created-by = Created by
agent-management-last-24-hours = Last 24 hours
agent-management-past-3-days = Past 3 days
agent-management-last-week = Last week
agent-management-artifact-pull-request = Pull Request
agent-management-artifact-plan = Plan
agent-management-artifact-screenshot = Screenshot
agent-management-artifact-file = File
agent-management-source-scheduled = Scheduled
agent-management-source-local-agent = ZapNG (local agent)
agent-management-source-cloud-agent = ZapNG agent
agent-management-source-oz-web = ZapNG
agent-management-source-github-action = GitHub Action
agent-management-no-session-available = No session available
agent-management-session-expired = Session expired
agent-management-session-expired-tooltip = Sessions expire after one week and cannot be opened.
agent-management-metadata-source = Source: { $source }
agent-management-metadata-harness = Harness: { $harness }
agent-management-metadata-run-time = Run time: { $run_time }
agent-management-metadata-credits-used = Credits used: { $usage }
agent-management-environment-selected = Environment: { $environment }
agent-management-loading-cloud-runs = Loading agent runs

# =============================================================================
# SECTION: workspace-runtime (Owner: agent-i18n-remaining)
# Files: app/src/workspace/view.rs
# =============================================================================

workspace-menu-update-warp-manually = Update ZapNG manually
workspace-quick-close-title = Close this tab?
workspace-quick-close-body = The close button of “{ $title }” was clicked right after the pointer reached it. If you meant to click the tab itself, keep it open.
workspace-quick-close-confirm = Close tab
workspace-quick-close-cancel = Keep open
workspace-menu-whats-new = What's new
workspace-menu-settings = Settings
workspace-menu-keyboard-shortcuts = Keyboard shortcuts
workspace-menu-documentation = Documentation
workspace-menu-feedback = Feedback
workspace-menu-view-warp-logs = View ZapNG logs
workspace-menu-byop-request-inspector = BYOP request inspector
workspace-toast-failed-load-conversation = Failed to load conversation.
workspace-toast-failed-load-conversation-for-forking = Failed to load conversation for forking.
workspace-toast-conversation-forking-failed = Conversation forking failed.
workspace-toast-no-terminal-pane-for-context = No terminal pane open. Open a new pane to attach as context.
workspace-toast-plan-already-in-context = This plan is already in context.
workspace-toast-command-still-running = A command in this session is still running.
workspace-toast-cannot-open-terminal-session = Cannot open a new terminal session
workspace-toast-out-of-ai-credits = Looks like you're out of AI credits.
workspace-toast-upgrade-more-credits = Upgrade for more credits.
workspace-toast-disabled-synchronized-inputs = Disabled all synchronized inputs.
workspace-toast-conversation-deleted = Conversation deleted
workspace-search-repos-placeholder = Search repos
workspace-search-tabs-placeholder = Search tabs...
terminal-onekey-search-placeholder = Search saved SSH credentials...
terminal-onekey-search-no-results = No matching SSH credentials
workspace-rearrange-toolbar-items = Re-arrange toolbar items
workspace-new-session-agent = Agent
workspace-new-session-terminal = Terminal
workspace-new-session-cloud-oz = Agent tab
workspace-new-session-local-docker-sandbox = Local Docker Sandbox
workspace-new-worktree-config = New worktree config
workspace-new-tab-config = New tab config
workspace-reopen-closed-session = Reopen closed session
app-menu-new-window = New Window
app-menu-save-new = Save New...
app-menu-launch-configurations = Launch Configurations
app-menu-warp = ZapNG
app-menu-preferences = Preferences
app-menu-debug = Debug
app-menu-set-default-terminal = Set ZapNG as Default Terminal
app-menu-file = File
app-menu-edit = Edit
app-menu-use-warp-prompt = Use ZapNG's Prompt
app-menu-copy-on-select-terminal = Copy on Select within the Terminal
app-menu-synchronize-inputs = Synchronize Inputs
app-menu-view = View
app-menu-toggle-mouse-reporting = Toggle Mouse Reporting
app-menu-toggle-scroll-reporting = Toggle Scroll Reporting
app-menu-toggle-focus-reporting = Toggle Focus Reporting
app-menu-compact-mode = Compact Mode
app-menu-tab = Tab
app-menu-ai = AI
app-menu-blocks = Blocks
app-menu-drive = Drive
app-menu-show-in-band-command-blocks = Show In-band Command Blocks
app-menu-hide-in-band-command-blocks = Hide In-band Command Blocks
app-menu-show-warpified-ssh-blocks = Show Warpified SSH Blocks
app-menu-hide-warpified-ssh-blocks = Hide Warpified SSH Blocks
app-menu-show-initialization-block = Show Initialization Block
app-menu-hide-initialization-block = Hide Initialization Block
app-menu-window = Window
app-menu-enable-shell-debug-mode = Enable Shell Debug Mode (-x) for New Sessions
app-menu-disable-shell-debug-mode = Disable Shell Debug Mode (-x) for New Sessions
app-menu-enable-pty-recording = Enable PTY Recording Mode (warp.pty.recording)
app-menu-disable-pty-recording = Disable PTY Recording Mode (warp.pty.recording)
app-menu-enable-in-band-generators = Enable in-band generators for new sessions
app-menu-disable-in-band-generators = Disable in-band generators for new sessions
app-menu-manually-toggle-network-status = Manually Toggle Network Status
app-menu-export-default-settings-csv = Export Default Settings as CSV to home dir
app-menu-create-anonymous-user = Create anonymous user
app-menu-send-feedback = Send Feedback...
app-menu-help = Help
app-menu-warp-documentation = ZapNG Documentation...
app-menu-github-issues = GitHub Issues...
workspace-update-and-relaunch-warp = Update and relaunch ZapNG
workspace-updating-to-version = Updating to ({ $version })
workspace-update-warp-manually = Update ZapNG manually
pane-get-started-title = Get started
pane-new-tab-title = New tab

# =============================================================================
# SECTION: terminal-runtime (Owner: agent-i18n-remaining)
# Files: app/src/terminal/view.rs
# =============================================================================

terminal-banner-completions-not-working-prefix = Seems like your completions are not working (
terminal-banner-more-info-lower = more info
terminal-banner-more-info = More info
terminal-banner-completions-not-working-middle = ). Enabling the SSH extension in {" "}
terminal-banner-settings = settings
terminal-banner-completions-not-working-suffix =  may resolve this issue.
terminal-banner-shell-config-incompatible = Your shell configuration is incompatible with ZapNG...{"  "}
terminal-banner-did-you-intend = Did you intend {" "}
terminal-banner-move-cursor =  to move the cursor?
terminal-toast-powershell-subshells-not-supported = PowerShell subshells not supported
terminal-dont-ask-again = Don't ask me this again
terminal-clear-upload = Clear upload
terminal-manage-defaults = Manage defaults
terminal-free-credits = Free credits
terminal-cloud-agent-run = Agent run
terminal-agent-header-for-terminal = for terminal
ssh-remote-choice-title = Choose your experience for this remote session:
ssh-remote-choice-install-extension = Install ZapNG SSH Extension
ssh-remote-choice-use-official = Use Warp SSH Extension (compatibility mode)
ssh-remote-choice-use-official-desc = This host has Warp SSH Extension. ZapNG can use it without installing anything; the server file browser, chunked file transfer and remote image previews are not available with it.
ssh-remote-choice-remember-host = Remember for this host
ssh-remote-choice-install-extension-desc = Install ZapNG SSH Extension to enable agent features like file browsing, code review, and intelligent command completions in this session.
ssh-remote-choice-continue-without-installing = Continue without installing
ssh-remote-choice-continue-without-installing-desc = You'll still get a Warpified experience just without the agent features.
ssh-remote-choice-manage-warpify-settings = Manage Warpify settings
ssh-remote-choice-legacy-zap-title = This host has the original Zap's SSH extension. Replace it with ZapNG SSH Extension?
ssh-remote-choice-legacy-zap-notice = The SSH extension of the original Zap, the program ZapNG grew out of, is installed on this host. It is not compatible with ZapNG SSH Extension, so the two can't be installed on a host side by side: ZapNG SSH Extension can be installed only once the original Zap's is uninstalled.
ssh-remote-choice-replace-legacy-zap = Uninstall the original Zap's SSH extension and install ZapNG SSH Extension
ssh-remote-choice-replace-legacy-zap-desc = Stops the original Zap's extension and removes it from the host (~/.zap/remote-server), then installs ZapNG SSH Extension, which enables agent features like file browsing, code review, and intelligent command completions in this session.
ai-document-show-version-history = Show version history
ai-document-update-agent = Update Agent
ai-document-save-and-sync-tooltip = Save and auto-sync this plan to your ZapNG Drive
ai-document-show-in-warp-drive = Show in ZapNG Drive
ai-document-save-as-markdown-file = Save as markdown file
ai-document-attach-to-active-session = Attach to active session
ai-document-copy-plan-id = Copy plan ID
ai-document-plan-id-copied = Plan ID copied to clipboard
ai-document-copy-as-markdown = Copy as Markdown
ai-document-copy-markdown-toast = Copied to clipboard as Markdown
ai-conversation-view-in-oz = View run
ai-conversation-view-in-oz-tooltip = View this agent run
ai-block-open-in-github = Open in GitHub
ai-block-open-in-code-review = Open in code review
ai-block-manage-rules = Manage rules
ai-block-review-changes = Review changes
ai-block-open-all-in-code-review = Open all in code review
ai-block-dont-show-again = Don't show again
ai-block-rewind = Rewind
ai-block-rewind-tooltip = Rewind to before this block
ai-block-remove-queued-prompt = Remove queued prompt
ai-block-send-now = Send now
ai-block-check-now = {" "}· Check now
ai-block-check-now-tooltip = Ask the agent to check this command now, skipping its timer.
ai-block-compaction-summary-compacting = Compacting conversation…
ai-block-compaction-summary-compacted = Conversation compacted
ai-block-compaction-summary-compacted-auto = Conversation compacted automatically
ai-block-compaction-summary-stopped = Conversation compaction stopped
ai-block-show-full-output = { $lines ->
    [0] Show full output
   *[other] Show full output ({ $lines } more lines)
}
ai-block-resume-conversation = Resume conversation
ai-block-continue-conversation = Continue conversation
ai-block-fork-conversation = Fork conversation
ai-block-show-credit-usage-details = Show credit usage details
ai-block-follow-up-existing-conversation = Follow up with existing conversation
ai-block-accept = Accept
ai-block-auto-approve = Auto-approve
ai-block-auto-approve-session = Auto-approve for this session
ai-rule-add-rule = Add rule
ai-rule-edit-rule = Edit rule
ai-rule-delete-rule = Delete rule
ai-aws-refresh-credentials = Refresh AWS Credentials
ai-footer-enable-notifications = Enable notifications
ai-footer-enable-notifications-tooltip = Install the Warp plugin to enable rich agent notifications within ZapNG
ai-footer-notifications-setup-instructions = Notifications setup instructions
ai-footer-install-plugin-instructions-tooltip = View instructions to install the Warp plugin
ai-footer-update-warp-plugin = Update Warp plugin
ai-footer-plugin-update-available-tooltip = A new version of the Warp plugin is available
ai-footer-plugin-update-instructions = Plugin update instructions
ai-footer-plugin-update-instructions-tooltip = View instructions to update the Warp plugin
ai-footer-context-window-usage-tooltip = Context window usage
ai-footer-choose-environment-tooltip = Choose an environment
ai-footer-reasoning-depth-tooltip = Reasoning depth
ai-footer-file-explorer = File explorer
ai-footer-open-file-explorer = Open file explorer
ai-footer-rich-input = Rich Input
ai-footer-open-rich-input = Open Rich Input
ai-footer-open-coding-agent-settings = Open coding agent settings
ai-ask-user-question-placeholder = Type your answer and press Enter
ai-ask-user-questions-skipped = Questions skipped
ai-ask-user-answered-question = Answered question
ai-ask-user-answered-all-questions = Answered all { $total } questions
ai-ask-user-answered-count = Answered { $answered_count } of { $total } questions
ai-code-diff-requested-edit-title = Requested Edit
ai-cloud-setup-visit-oz = Open agent setup
ai-inline-code-diff-review-changes = Review changes
ai-execution-profile-name-placeholder = e.g. "YOLO code"
ai-execution-profile-delete-profile = Delete profile
ai-notifications-mark-all-as-read = Mark all as read
ai-assistant-copy-transcript-tooltip = Copy transcript to clipboard
code-comment = Comment
code-copy-file-path = Copy file path
code-reveal-in-finder = Reveal in Finder
code-reveal-in-file-manager = Reveal in file manager
code-select-all = Select all
code-replace-all = Replace all
code-goto-line-placeholder = Line number:Column
code-open-file-unavailable-remote-tooltip = Opening files is unavailable for remote sessions
code-view-markdown-preview = View Markdown preview
markdown-display-mode-rendered = Rendered
markdown-display-mode-raw = Raw
code-review-commit-and-create-pr = Commit and create PR
notebook-link-text-placeholder = Text
notebook-link-url-placeholder = Link (web or file)
notebook-block-embed = Embed
notebook-block-divider = Divider
notebook-insert-block-tooltip = Insert block
notebook-refresh-notebook = Refresh notebook
notebook-refresh-file = Refresh file
notebook-open-in-editor = Open in editor
notebook-sign-in-to-edit = Sign in to edit
editor-custom-keybinding = Custom...
editor-change-keybinding = Change keybinding
autosuggestion-ignore-this-suggestion = Ignore this suggestion
codex-use-latest-model = Use latest codex model
zap-ng-launch-visit-repo = Visit the repo
zap-ng-launch-title = ZapNG is now open-source
zap-ng-launch-description = You, our community, can participate in building ZapNG using an agent-first workflow.
zap-ng-launch-contribute-title = Contribute
zap-ng-launch-contribute-description = ZapNG's client code is now open source. Get started by using the /feedback skill to open an issue, and follow the contribution guidelines here.
zap-ng-launch-contribute-link-text = here
zap-ng-launch-oad-title = Open Automated Development
zap-ng-launch-oad-description = The ZapNG repo is managed by an agent-first local workflow powered by the ZapNG Agent.
zap-ng-launch-auto-model-title = Introducing 'auto (open-weights)'
zap-ng-launch-auto-model-description = We've added a new auto model that picks the best open weight model for a task, like Kimi or MiniMax.
hoa-see-whats-new = See what's new
hoa-finish = Finish
session-config-get-warping = Get Zapping
uri-custom-uri-invalid = Custom URI is invalid.
context-node-install-nvm = Install nvm
context-node-install-node = nvm install node
context-node-installed = Installed
context-chip-change-git-branch = Change git branch
context-chip-view-pull-request = View pull request
context-chip-change-working-directory = Change working directory
context-chip-working-directory = Working directory
context-chip-tracking-rebased = Tracking { $upstream } • branch was rebased
context-chip-tracking-counts = Tracking { $upstream } • ahead { $ahead }, behind { $behind }
context-chip-tracking-no-counts = Tracking { $upstream }; ahead/behind counts are unavailable
context-chip-rebased-no-upstream = Branch was rebased; upstream name is unavailable
context-chip-counts-no-upstream = Ahead { $ahead }, behind { $behind }; upstream name is unavailable
context-chip-no-upstream = No upstream configured
context-chip-create-branch = Create new branch "{ $name }"
context-chip-ssh-extension-warp = Warp SSH Extension serves this session (compatibility mode). The server file browser, chunked file transfer and remote image previews are not available.
context-chip-ssh-extension-zap-ng = ZapNG SSH Extension serves this session.
context-chip-ssh-extension-waiting = Waiting for { $host }
context-chip-ssh-extension-waiting-tooltip = SSH Extension is back once the connection through that host is.
context-chip-title-working-directory = Working Directory
context-chip-title-user = User
context-chip-title-host = Host
context-chip-title-python-virtualenv = Python Virtualenv
context-chip-title-conda-environment = Conda Environment
context-chip-title-node-version = Node.js Version
context-chip-title-date = Date
context-chip-title-time-12 = Time (12-hour format)
context-chip-title-time-24 = Time (24-hour format)
context-chip-title-git-branch = Git Branch
context-chip-title-git-branch-status = Git Branch Status
context-chip-title-git-diff-stats = Git Diff Stats
context-chip-title-github-pull-request = GitHub Pull Request
context-chip-title-kubernetes-context = Kubernetes Context
context-chip-title-svn-branch = Svn Branch
context-chip-title-svn-dirty-items = Svn Uncommitted File Count
context-chip-title-remote-login = Remote Login
context-chip-title-subshell = Subshell
context-chip-title-agent-plan = Agent Plan and Todo List
context-chip-copy = Copy { $name }
context-chip-placeholder-plan = Plan and Todo List
chip-editor-restore-default = Restore default
chip-editor-left-side = Left side
chip-editor-right-side = Right side
node-popup-install-nvm-title = Install nvm to enable version switching
node-popup-install-nvm-body = This menu helps you switch between Node.js versions — but it requires nvm to be installed.
node-popup-none-title = No node versions installed
node-popup-none-body = Try installing versions with nvm
settings-ai-repo-placeholder = e.g. ~/code-repos/repo
settings-ai-commands-comma-separated-placeholder = Commands, comma separated
settings-ai-regex-example-placeholder = e.g. ls .*
settings-ai-command-supports-regex-placeholder = command (supports regex)
settings-ai-aws-login-placeholder = aws login
settings-ai-default-placeholder = default
settings-working-directory-path-placeholder = Directory path
settings-startup-shell-executable-path-placeholder = Executable path
drive-sharing-only-people-invited = Only people invited
drive-sharing-anyone-with-link = Anyone with the link
drive-sharing-only-invited-teammates = Local access only
drive-sharing-teammates-with-link = Local access with link
terminal-warpify-subshell = Warpify subshell
terminal-warpify-subshell-tooltip = Enable ZapNG shell integration in this session
terminal-use-agent = Use agent
terminal-use-agent-tooltip = Ask the ZapNG agent to assist
terminal-give-control-back-to-agent = Give control back to agent
terminal-resume-agent-tooltip = Ask the ZapNG agent to resume
terminal-voice-input-tooltip = Voice input
terminal-attach-file-tooltip = Attach file
terminal-slash-commands-tooltip = Slash commands
terminal-manage-api-keys-tooltip = Manage API keys
terminal-profiles = Profiles
terminal-manage-profiles = Manage profiles
terminal-continue-locally = Continue locally
terminal-fork-conversation-locally-tooltip = Fork this conversation locally
terminal-open-in-warp = Open in ZapNG
terminal-open-conversation-in-warp-tooltip = Open this conversation in the ZapNG desktop app
terminal-stop-sharing = Stop sharing
terminal-copy-session-sharing-link = Copy session sharing link
terminal-shared-session-make-editor = Make editor
terminal-shared-session-make-viewer = Make viewer
terminal-shared-session-change-role = Change role
terminal-choose-execution-profile-tooltip = Choose an AI execution profile
terminal-choose-agent-model-tooltip = Choose an agent model
terminal-input-cli-agent-rich-input-hint = Tell the agent what to build...
terminal-input-enter-prompt-for-agent = Enter prompt for { $agent }...
terminal-input-cloud-agent-hint = Kick off an agent
terminal-input-a11y-label = Command Input.
terminal-input-a11y-helper = Input your shell command, press enter to execute. Press cmd-up to navigate to output of previously executed commands. Press cmd-l to re-focus command input.
terminal-input-ai-command-search-hint = Type '#' for AI command suggestions
terminal-input-run-commands-hint = Run commands
terminal-input-agent-hint-deploy-react-vercel = ZapNG anything e.g. Deploy my React app to Vercel and set up environment variables
terminal-input-agent-hint-debug-python-ci = ZapNG anything e.g. Help me debug why my Python tests are failing in CI
terminal-input-agent-hint-setup-microservice = ZapNG anything e.g. Set up a new microservice with Docker and create the deployment pipeline
terminal-input-agent-hint-fix-node-memory-leak = ZapNG anything e.g. Find and fix the memory leak in my Node.js application
terminal-input-agent-hint-backup-postgres = ZapNG anything e.g. Create a backup script for my PostgreSQL database and schedule it
terminal-input-agent-hint-migrate-mysql-postgres = ZapNG anything e.g. Help me migrate my data from MySQL to PostgreSQL
terminal-input-agent-hint-monitor-aws = ZapNG anything e.g. Set up monitoring and alerts for my AWS infrastructure
terminal-input-agent-hint-build-fastapi = ZapNG anything e.g. Build a REST API for my mobile app using FastAPI
terminal-input-agent-hint-optimize-sql = ZapNG anything e.g. Help me optimize my SQL queries that are running slowly
terminal-input-agent-hint-github-actions = ZapNG anything e.g. Create a GitHub Actions workflow to automatically deploy on merge
terminal-input-agent-hint-redis-cache = ZapNG anything e.g. Set up Redis caching for my web application
terminal-input-agent-hint-kubernetes-pods = ZapNG anything e.g. Help me troubleshoot why my Kubernetes pods keep crashing
terminal-input-agent-hint-bigquery-pipeline = ZapNG anything e.g. Build a data pipeline to process CSV files and load them into BigQuery
terminal-input-agent-hint-ssl-https = ZapNG anything e.g. Set up SSL certificates and configure HTTPS for my domain
terminal-input-agent-hint-refactor-legacy-code = ZapNG anything e.g. Help me refactor this legacy code to use modern design patterns
terminal-input-agent-hint-unit-tests = ZapNG anything e.g. Create unit tests for my authentication service
terminal-input-agent-hint-elk-logs = ZapNG anything e.g. Set up log aggregation with ELK stack for my distributed system
terminal-input-agent-hint-oauth-express = ZapNG anything e.g. Help me implement OAuth2 authentication in my Express.js app
terminal-input-agent-hint-optimize-docker = ZapNG anything e.g. Optimize my Docker images to reduce build times and size
terminal-input-agent-hint-ab-testing = ZapNG anything e.g. Set up A/B testing infrastructure for my web application
terminal-input-steer-agent-hint = Steer the running agent
terminal-input-steer-agent-backspace-hint = Steer the running agent, or backspace to exit
terminal-input-follow-up-hint = Ask a follow up
terminal-input-follow-up-backspace-hint = Ask a follow up, or backspace to exit
terminal-input-queue-agent-hint = Queue a follow up for the running agent
terminal-input-queue-agent-backspace-hint = Queue a follow up for the running agent, or backspace to exit
terminal-input-steer-child-agent-hint = Steer the { $agent_name } agent
terminal-input-queue-child-agent-hint = Queue a follow up for the { $agent_name } agent
terminal-input-follow-up-child-agent-hint = Ask the { $agent_name } agent a follow up
terminal-input-search-queries = Search queries
terminal-input-search-queries-rewind = Search queries to rewind to
terminal-input-search-conversations = Search conversations
terminal-input-search-skills = Search skills
terminal-input-search-models = Search models
terminal-input-search-profiles = Search profiles
terminal-input-search-commands = Search commands
terminal-input-search-prompts = Search prompts
terminal-input-search-indexed-repos = Search indexed repos
terminal-input-search-plans = Search plans
terminal-input-choose-agent-model = Choose agent model
terminal-message-new-agent-conversation = {" "}new /agent conversation
terminal-message-new-agent-conversation-with-blocks = { $others ->
        [0] {" "}new /agent conversation with `{ $command }` attached
        [one] {" "}new /agent conversation with `{ $command }` and 1 other command attached
       *[other] {" "}new /agent conversation with `{ $command }` and { $others } other commands attached
    }
terminal-message-new-agent-conversation-with-selection = {" "}new /agent conversation with text selection attached
terminal-message-agent-for-new-conversation = /agent for new conversation
terminal-message-agent-for-new-conversation-with-blocks = { $others ->
        [0] /agent for new conversation with `{ $command }` attached
        [one] /agent for new conversation with `{ $command }` and 1 other command attached
       *[other] /agent for new conversation with `{ $command }` and { $others } other commands attached
    }
terminal-message-agent-for-new-conversation-with-selection = /agent for new conversation with text selection attached
terminal-message-selected-text-attached = selected text attached as context
terminal-message-blocks-attached = { $others ->
        [0] `{ $command }` attached as context
        [one] `{ $command }` and 1 other command attached as context
       *[other] `{ $command }` and { $others } other commands attached as context
    }
terminal-message-attached-separator = ,{" "}
terminal-message-to-remove = {" "}to remove
terminal-message-to-dismiss = {" "}to dismiss
terminal-message-plan-with-agent = {" "}plan with agent
terminal-message-plan-with-agent-with-blocks = { $others ->
        [0] {" "}plan with agent with `{ $command }` attached
        [one] {" "}plan with agent with `{ $command }` and 1 other command attached
       *[other] {" "}plan with agent with `{ $command }` and { $others } other commands attached
    }
terminal-message-plan-with-agent-with-selection = {" "}plan with agent with text selection attached
terminal-message-continue-conversation = {" "}to continue conversation
terminal-message-continue-conversation-with-blocks = { $others ->
        [0] {" "}to continue conversation with `{ $command }` attached
        [one] {" "}to continue conversation with `{ $command }` and 1 other command attached
       *[other] {" "}to continue conversation with `{ $command }` and { $others } other commands attached
    }
terminal-message-continue-conversation-with-selection = {" "}to continue conversation with text selection attached
terminal-message-to-execute = {" "}to execute
terminal-message-to-send = {" "}to send
terminal-message-open-conversation-title = {" "}to open '{ $title }'
terminal-message-autodetected = {" "}(autodetected){" "}
terminal-message-to-override = {" "}to override
terminal-message-to-navigate = {" "}to navigate
terminal-message-to-cycle-tabs = {" "}to cycle tabs
terminal-message-to-select = {" "}to select
terminal-message-to-edit = {" "}to edit
terminal-message-to-rewind = {" "}to rewind
terminal-message-conversation-directory-missing = couldn't find original conversation directory{" "}
terminal-message-conversation-directory-changed = changed directory to continue conversation{" "}
terminal-message-change-repos = {" "}change repos
terminal-message-select-save-profile = {" "}select and save to profile
terminal-message-open-plan = {" "}open plan
terminal-message-attach-output-as-context = {" "}attach `{ $command }` output as agent context
terminal-message-attach-output-as-context-with-selection = {" "}attach `{ $command }` output as agent context with text selection attached
terminal-starting-shell = Starting shell...
terminal-input-no-skills-found = No skills found
terminal-model-specs-title = Model Specs
terminal-model-specs-description = ZapNG's benchmarks for how well a model performs in our harness, the rate at which it consumes credits, and task speed.
terminal-model-specs-reasoning-level-title = Reasoning level
terminal-model-specs-reasoning-level-description = Increased reasoning levels consume more credits and have higher latency, but higher performance for complicated tasks.
terminal-model-auto-mode-title = Auto mode
terminal-model-auto-mode-description = Auto will select the best model for the task. Cost-efficiency optimizes for cost, Responsiveness optimizes for response speed.
terminal-model-banner-base-agent = You're using the base agent. Full terminal use models only apply to the full terminal use agent.
terminal-model-banner-full-terminal-agent = You're using the full terminal use agent. Base models only apply to the base agent.
terminal-filter-block-output-placeholder = Filter block output

# =============================================================================
# SECTION: object-surfaces (Owner: agent-i18n-remaining)
# Files: app/src/code_review/**, app/src/notebooks/**, app/src/workflows/**, app/src/drive/**
# =============================================================================

code-review-tooltip-show-file-navigation = Show file navigation
code-review-discard-changes = Discard changes
code-review-create-pr = Create PR
code-review-add-diff-set-context = Add diff set as context
code-review-show-saved-comment = Show saved comment
code-review-add-comment = Add comment
code-review-discard-all = Discard all
code-review-initialize-codebase = Initialize codebase
code-review-initialize-codebase-tooltip = Enables codebase indexing and WARP.md
code-review-open-repository = Open repository
code-review-open-repository-tooltip = Navigate to a repo and initialize it for coding
code-review-open-file = Open file
code-review-add-file-diff-context = Add file diff as context
code-review-copy-file-path = Copy file path
code-review-no-open-changes = No open changes
code-review-header-reviewing-changes = Reviewing code changes
code-review-search-diff-placeholder = Search diff sets or branches to compare…
code-review-one-comment = 1 Comment
code-review-copy-text = Copy text
code-review-file-level-comment-cannot-edit = File-level comments currently can't be edited.
code-review-outdated-comment-cannot-edit = Outdated comments can't be edited.
code-review-view-in-github = View in GitHub
notebook-menu-attach-active-session = Attach to active session
object-menu-open-on-desktop = Open on Desktop
notebook-tooltip-restore-from-trash = Restore notebook from trash
notebook-tooltip-copy-to-personal = Copy notebook contents into your personal workspace
notebook-copy-to-personal = Copy to Personal
notebook-tooltip-copy-to-clipboard = Copy notebook contents to your clipboard
notebook-copy-all = Copy All
object-toast-link-copied = Link copied to clipboard
drive-toast-finished-exporting = Finished exporting objects

# =============================================================================
# SECTION: remaining-settings-tabs-env (Owner: agent-i18n-remaining)
# Files: app/src/settings_view/**, app/src/tab_configs/**, app/src/env_vars/**
# =============================================================================

settings-environment-delete-button = Delete environment
settings-language-system-default = System default
settings-language-english = English
tab-config-open-tab = Open Tab
tab-config-make-default = Make default
tab-config-already-default = Already the default
tab-config-edit-config = Edit config
env-vars-restore-tooltip = Restore environment variables from trash
env-vars-variables-label = Variables

# =============================================================================
# SECTION: onboarding-callout (Owner: agent-i18n-remaining)
# Files: crates/onboarding/src/callout/view.rs
# =============================================================================

onboarding-callout-meet-input-title = Meet the ZapNG input
onboarding-callout-meet-input-text-prefix = Your terminal input accepts both terminal commands and agent prompts and automatically detects which you're using. Use
onboarding-callout-meet-input-text-suffix = to lock the input to Agent mode (natural language) or Terminal mode (commands).
onboarding-callout-talk-agent-title = Talk to the agent
onboarding-callout-talk-agent-text = You can type in natural language to engage the agent. Submit the query below to start: What tests exist in this repo, how are they structured, and what do they cover?
onboarding-callout-skip = Skip
onboarding-callout-submit = Submit
onboarding-callout-finish = Finish
onboarding-callout-meet-terminal-title = Meet your terminal input
onboarding-callout-meet-updated-terminal-title = Meet your updated terminal input
onboarding-callout-meet-terminal-text-prefix = Run commands from the terminal, or use
onboarding-callout-meet-terminal-text-suffix = to start or send to the agent.
onboarding-callout-nl-overrides-title = Natural language overrides
onboarding-callout-nl-overrides-text-prefix = You can always override any auto-detection using
onboarding-callout-nl-support-title = Natural language support
onboarding-callout-nl-support-text-prefix = Natural language input is off by default. If enabled, you can type requests in plain English and ZapNG will autodetect queries for the agent. You can always override them using
onboarding-callout-enable-nl-detection = Enable Natural Language Detection
onboarding-callout-new-agent-title = Introducing ZapNG's new agent experience
onboarding-callout-new-agent-text = Agent conversations are now their own scoped view outside of your terminal. Simply hit ESC to return to the terminal at any point.
onboarding-callout-updated-agent-input-title = Updated agent input
onboarding-callout-updated-agent-input-project-text = Your agent input will detect natural language as well as commands by default. Use ! to lock the input in bash mode to write commands.{"\u000A"}{"\u000A"}Submit the query below to have the agent initialize this project, or ⊗ to clear the input and start your own!
onboarding-callout-skip-initialization = Skip initialization
onboarding-callout-initialize = Initialize
onboarding-callout-updated-agent-input-text = Your agent input will detect natural language as well as commands by default. Use ! to lock the input in bash mode to write commands.
onboarding-callout-back-terminal = Back to terminal

# =============================================================================
# SECTION: language (Owner: foundation)
# Files: app/src/settings_view/appearance_page.rs (Language widget + restart modal)
# =============================================================================

language-widget-label = Language
language-widget-secondary = Restart ZapNG for the change to fully take effect.
language-restart-required-title = Language changed
language-restart-required-body = ZapNG's UI language has been updated. Some text will switch immediately, but a full restart is required for the change to take effect everywhere.

# =============================================================================
# SECTION: settings (Owner: agent-settings)
# Files: app/src/settings_view/**
# =============================================================================

# --- ANCHOR-SUB-MOD-NAV (agent-settings-mod) ---
# settings_view/mod.rs SettingsSection Display labels + context menu pane actions

# Sidebar / SettingsSection labels (Display impl)
settings-section-about = About
# ZapNG: settings-section-account removed alongside the Account settings page.
settings-section-mcp-servers = MCP Servers
settings-section-billing-and-usage = Billing and usage
settings-section-appearance = Appearance
settings-section-features = Features
settings-section-keybindings = Keyboard shortcuts
settings-section-referrals = Referrals
settings-section-shared-blocks = Shared blocks
settings-section-warp-drive = ZapNG Drive
settings-section-warpify = Warpify
settings-section-privacy = Privacy
settings-section-network = Network
settings-section-scripting = Scripting
settings-section-cloud-sync = Cloud Sync
settings-section-plugins = Plugins
settings-plugins-intro = Plugins are WebAssembly components that run in a sandbox. The ones listed as built in come with ZapNG; your own go into { $directory }, one directory each.
settings-plugins-origin-bundled = built in
settings-plugins-origin-user = installed by you
settings-plugins-not-loaded-same-id = Not loaded: another plugin has the same id.
settings-plugins-not-loaded-capabilities = Not loaded: it asks for directories or the keychain, which only built-in plugins may have.
settings-plugins-not-loaded-missing = Not loaded: no enabled plugin provides { $names }.
settings-plugins-migration-failed = Configuration from an earlier version could not be converted: { $error }
settings-plugins-unusable-title = Directories that can't be used as a plugin

settings-section-components = Add-on components
settings-components-ssh-extension-description = Download it here, and ZapNG sends it to SSH hosts that can't download it themselves.
settings-components-platform-macos-apple = macOS Apple silicon
settings-components-platform-macos-intel = macOS Intel
settings-components-not-downloaded = Not downloaded
settings-components-outdated = Needs an update
settings-components-download = Download
settings-components-cancel = Cancel
settings-components-update = Update
settings-components-retry = Retry
settings-components-download-again = Download again
settings-components-remove = Remove
settings-components-failed-not-published = There is no download for this platform yet.
settings-components-failed-timed-out = GitHub didn't answer. Check your network and try again.
settings-components-failed-network = Couldn't download from GitHub. Check your network and try again.
settings-components-failed-disk = Couldn't change the files on this computer: { $reason }
settings-components-verifying = Verifying…
settings-components-verified = Verified
settings-components-unknown-no-answer = Can't reach GitHub, verification unknown
settings-components-unknown-no-longer-published = No longer published, verification unknown
settings-components-verification-failed = Verification failed
settings-components-refused-not-as-published = This file isn't the published one, so it's disabled. Download it again.
settings-components-refused-unsigned = The published SHA-256 has no valid signature, so this file is disabled.
settings-components-failed-unverified = The file from GitHub didn't pass its signature check, so it wasn't kept.
plugins-action-finished = { $action }: finished
plugins-action-failed = { $action }: failed
plugins-action-stopped = { $action }: stopped
plugins-running = Running
plugins-not-responding = Not responding
plugins-not-responding-note = No activity for now. It may still be working in the background.
plugins-not-responding-toast = { $plugin } is not responding
plugins-startup-import = Importing from Zap…
plugins-startup-migration = Converting settings from an earlier version…
plugins-startup-not-responding-terminal = Not responding. It may still be working in the background. Press Ctrl+C to stop.
plugins-migration-stopped = you stopped it
plugins-migration-over-memory-limit = it reached its memory limit
plugins-over-memory-limit = { $plugin } reached its memory limit and was stopped
plugins-change-memory-limit = Change limit
plugins-failure-not-responding = { $plugin } was not responding and was stopped
plugins-failure-crashed = { $plugin } crashed
plugins-failure-save = Save to file…
plugins-failure-saved = Saved to { $path }
plugins-failure-not-saved = Couldn't save: { $error }
plugins-failure-save-no-permission = no permission to write there
plugins-failure-save-disk-full = the disk is full
plugins-failure-save-no-folder = the folder doesn't exist
settings-plugins-open-page = Settings…
settings-plugins-memory-limit = Memory limit
settings-plugins-memory-limit-no-amount = Enter an amount, such as 512 MB or 2 GB
settings-plugins-memory-limit-too-much = 4 GB at most
factory-reset-title = Restore factory settings
factory-reset-description = Removes everything ZapNG saved on this computer: settings, themes, history, sessions, saved keys and passwords, the plugins you installed and the add-on components you downloaded. ZapNG then restarts as a new install.
factory-reset-button = Restore…
factory-reset-confirm-title = Restore the factory settings?
factory-reset-confirm-body = Everything ZapNG saved on this computer is removed: settings, themes, history, sessions, saved keys and passwords, the plugins you installed and the add-on components you downloaded. This can't be undone. The log files are kept, and nothing of other applications is touched. ZapNG restarts as a new install.
factory-reset-confirm-accept = Remove Everything and Restart
settings-section-ai = AI
settings-section-warp-agent = ZapNG Agent
settings-section-agent-profiles = Profiles
settings-section-agent-command-permissions = Command permissions
settings-section-agent-mcp-servers = MCP servers
settings-section-agent-providers = Providers
settings-section-knowledge = Knowledge
settings-section-third-party-cli-agents = Third party CLI agents
settings-section-code = Code
settings-section-editor-and-code-review = Editor and Code Review
settings-section-cloud-environments = Environments
settings-section-oz-cloud-api-keys = Agent API Keys
settings-title = Settings

# Context menu items (split / close pane)
settings-pane-split-right = Split pane right
settings-pane-split-left = Split pane left
settings-pane-split-down = Split pane down
settings-pane-split-up = Split pane up
settings-pane-close = Close pane

# Debug toggle setting descriptions (command palette)
settings-debug-show-init-block = Show initialization block
settings-debug-hide-init-block = Hide initialization block
settings-debug-show-inband-blocks = Show in-band command blocks
settings-debug-hide-inband-blocks = Hide in-band command blocks

# --- ANCHOR-SUB-ABOUT (agent-settings-about) ---
# 此锚点下放 settings_view/about_page.rs + main_page.rs 字符串
# 命名前缀:settings-about-* / settings-main-*

# about_page.rs
settings-about-copyright = Copyright 2026 ZapNG
settings-about-automatic-updates-label = Automatic updates
settings-about-automatic-updates-description = When enabled, ZapNG checks for new versions in the background, downloads them to a local cache and checks each against the release's signature. The running ZapNG is not touched until you click "Install now".
settings-about-update-checking = Checking for updates…
settings-about-update-up-to-date = ZapNG is up to date.
settings-about-update-available = New version { $version } is available.
settings-about-update-downloading = Downloading { $version }… { $progress }
settings-about-update-downloading-init = Downloading { $version }…
settings-about-update-ready = { $version } is downloaded and ready to install.
settings-about-update-check-now = Check for updates
settings-about-update-open-release = Download from GitHub
settings-about-update-install-now = Install now
settings-about-update-install-hint-macos = ZapNG will put the new version in place of this one and restart. Where it may not write its own folder, the installer opens instead: drag ZapNG into Applications.
settings-about-update-install-hint-linux = The AppImage will be replaced in place and ZapNG will restart.
settings-about-update-installed = { $version } is installed.
settings-about-update-restart-now = Restart now
settings-about-update-install-hint-command = Runs { $command } in a new tab; ZapNG offers to restart once it succeeds.
settings-about-update-install-hint-restart = ZapNG will restart into the new version.
settings-about-update-manual-hint = Install it with: { $command }
settings-about-export-logs = Export logs…
settings-about-export-logs-description = Bundles recent app logs (and MCP / update logs when present) plus a diagnostic summary into a zip you choose where to save, so you can share it for troubleshooting.
settings-about-export-logs-success = Logs exported to { $path }
settings-about-export-logs-failure = Failed to export logs: { $error }
settings-about-local-update-label = Install an update from a file or an address
settings-about-local-update-description = A ZapNG DMG (macOS) or AppImage (Linux) on this computer, or at an http(s) address. It is checked against the release's signature when its .sha256 and .sha256.asc files lie next to it; otherwise ZapNG warns you before installing it.
settings-about-local-update-placeholder = A path or an http(s) address
settings-about-local-update-choose = Choose file…
settings-about-local-update-install = Install
settings-about-local-update-checking = Checking { $name }…
settings-about-local-update-installing = Installing { $name }…
settings-about-local-update-failed = Could not install the update: { $error }
settings-about-local-update-unverified-title = This update could not be verified
settings-about-local-update-unverified-body = { $name } does not carry the release's signature: { $reason }. Install it only if you know where it comes from.
settings-about-local-update-install-anyway = Install anyway

# ZapNG: main_page.rs (Account / version / autoupdate) strings removed alongside
# the Account settings page. The About page now owns version / update CTAs.


# --- ANCHOR-SUB-MCP (agent-settings-mcp) ---
# 此锚点下放 settings_view/mcp_servers_page.rs 字符串
# 命名前缀:settings-mcp-*
settings-mcp-page-title = MCP Servers
settings-mcp-logout-success-named = Successfully logged out of {$name} MCP server
settings-mcp-logout-success = Successfully logged out of MCP server
settings-mcp-install-modal-busy = Finish the current MCP install before opening another install link.
settings-mcp-unknown-server = Unknown MCP server '{$name}'
settings-mcp-install-from-link-failed = MCP server '{$name}' cannot be installed from this link.

# ---- destructive_mcp_confirmation_dialog.rs ----
settings-mcp-confirm-delete-local-title = Delete MCP server?
settings-mcp-confirm-delete-local-description = This will uninstall and remove this MCP server from this device.
settings-mcp-confirm-delete-shared-title = Delete MCP server?
settings-mcp-confirm-delete-shared-description = This removes the saved MCP server from this device.
settings-mcp-confirm-unshare-title = Remove saved MCP server?
settings-mcp-confirm-unshare-description = This removes the saved MCP server from this device.
settings-mcp-confirm-delete-button = Delete MCP
settings-mcp-confirm-remove-from-team-button = Remove saved copy
settings-mcp-confirm-cancel-button = Cancel

# ---- edit_page.rs ----
settings-mcp-edit-save = Save
settings-mcp-edit-edit-variables = Edit Variables
settings-mcp-edit-delete = Delete MCP
settings-mcp-edit-remove-from-team = Remove saved copy
settings-mcp-edit-editing-disabled-banner = This MCP server cannot be edited from this view.
settings-mcp-edit-add-new-title = Add New MCP Server
settings-mcp-edit-edit-named-title = Edit { $name } MCP Server
settings-mcp-edit-edit-title = Edit MCP Server
settings-mcp-edit-logout-tooltip = Log out
settings-mcp-edit-secrets-error = This MCP server contains secrets. Change your secret redaction settings under privacy in settings.toml.
settings-mcp-edit-no-server-error = No MCP Server specified.
settings-mcp-edit-multiple-servers-error = Cannot add multiple MCP servers while editing a single server.

# ---- installation_modal.rs ----
settings-mcp-install-modal-title = Install { $name }
settings-mcp-install-modal-source-shared = Saved preset
settings-mcp-install-modal-source-other-device = From another device
settings-mcp-install-modal-cancel = Cancel
settings-mcp-install-modal-install = Install
settings-mcp-install-modal-no-server = No MCP server selected

# ---- list_page.rs ----
settings-mcp-list-description = Add MCP servers to extend the ZapNG Agent's capabilities. MCP servers expose data sources or tools to agents through a standardized interface, essentially acting like plugins. Add a custom server, or use the presets to get started with popular servers.
settings-mcp-list-learn-more = Learn more.
settings-mcp-list-empty-state = Once you add a MCP server, it will be shown here.
settings-mcp-list-no-search-results = No search results found
settings-mcp-list-search-placeholder = Search MCP Servers
settings-mcp-list-add-button = Add
settings-mcp-list-file-based-toggle-label = Auto-spawn servers from third-party agents
settings-mcp-list-file-based-description = Automatically detect and spawn MCP servers from globally-scoped third-party AI agent configuration files (e.g. in your home directory). Servers detected inside a repository are never spawned automatically and must be enabled individually in the "Detected from" sections below.
settings-mcp-list-file-based-supported-providers = See supported providers.
settings-mcp-list-template-available-to-install = Available to install
settings-mcp-list-file-based-detected = Detected from config file
settings-mcp-list-toast-server-updated = MCP server updated
settings-mcp-list-section-my-mcps = My MCPs
settings-mcp-list-section-shared-by-warp-and-team = Available from ZapNG and { $name }
settings-mcp-list-section-shared-by-warp-and-other-devices = Shared by ZapNG and from other devices
settings-mcp-list-section-shared-from-warp = Shared from ZapNG
settings-mcp-list-section-detected-from = Detected from { $provider }
settings-mcp-list-chip-global = global
settings-mcp-list-chip-shared-by-creator = Shared by: { $creator }
settings-mcp-list-chip-shared-by-team-member = Saved preset
settings-mcp-list-chip-from-another-device = From another device

# ---- server_card.rs ----
settings-mcp-card-tooltip-show-logs = Show logs
settings-mcp-card-tooltip-log-out = Log out
settings-mcp-card-tooltip-share-server = Share server
settings-mcp-card-tooltip-edit = Edit
settings-mcp-card-tooltip-update-available = Server update available
settings-mcp-card-button-view-logs = View logs
settings-mcp-card-button-edit-config = Edit config
settings-mcp-card-button-set-up = Set up
settings-mcp-card-tools-none = No tools available
settings-mcp-card-tools-available = { $count } tools available
settings-mcp-card-status-offline = Offline
settings-mcp-card-status-starting = Starting server...
settings-mcp-card-status-authenticating = Authenticating...
settings-mcp-card-status-shutting-down = Shutting down...

# ---- update_modal.rs ----
settings-mcp-update-modal-default-name = Server
settings-mcp-update-modal-title = Update { $name }
settings-mcp-update-modal-description = This server has { $count } updates available, which would you like to proceed with?
settings-mcp-update-modal-publisher-another-device = another device
settings-mcp-update-modal-publisher-team-member = a local source
settings-mcp-update-modal-update-from = Update from { $publisher }
settings-mcp-update-modal-version = Version { $version }
settings-mcp-update-modal-cancel = Cancel
settings-mcp-update-modal-update = Update
settings-mcp-update-modal-no-updates = No updates available

# --- ANCHOR-SUB-PLATFORM (agent-settings-platform) ---
# 此锚点下放 settings_view/platform_page.rs 字符串
# 命名前缀:settings-platform-*
settings-platform-section-title = Agent API Keys
settings-platform-description = Create and manage API keys to allow local agents to access your ZapNG account.
    For more information, visit the
settings-platform-documentation-link = Documentation.
settings-platform-create-button = + Create API Key
settings-platform-modal-title-new = New API key
settings-platform-modal-title-save = Save your key
settings-platform-toast-deleted = API key deleted
settings-platform-column-name = Name
settings-platform-column-key = Key
settings-platform-column-scope = Scope
settings-platform-column-created = Created
settings-platform-column-last-used = Last used
settings-platform-column-expires-at = Expires at
settings-platform-value-never = Never
settings-platform-scope-personal = Personal
settings-platform-scope-team = Team
settings-platform-zero-state-title = No API Keys
settings-platform-zero-state-description = Create a key to manage external access to ZapNG
settings-platform-create-api-key-description-personal = This API key is tied to your user and can make requests against your ZapNG account.
settings-platform-create-api-key-description-team = This API key is tied to your team and can make requests on behalf of your team.
settings-platform-create-api-key-name-placeholder = ZapNG API Key
settings-platform-create-api-key-expiration-one-day = 1 day
settings-platform-create-api-key-expiration-thirty-days = 30 days
settings-platform-create-api-key-expiration-ninety-days = 90 days
settings-platform-create-api-key-label-type = Type
settings-platform-create-api-key-label-expiration = Expiration
settings-platform-create-api-key-error-no-current-team = Unable to create a team API key because there is no current team.
settings-platform-create-api-key-error-create-failed = Failed to create API key. Please try again.
settings-platform-create-api-key-secret-once = This secret key is shown only once. Copy and store it securely.
settings-platform-create-api-key-copied = Copied
settings-platform-create-api-key-done = Done
settings-platform-create-api-key-creating = Creating…
settings-platform-create-api-key-create = Create key
settings-platform-create-api-key-toast-secret-copied = Secret key copied.

# --- ANCHOR-SUB-KEYBINDINGS (agent-settings-keybindings) ---
settings-keybindings-search-placeholder = Search by name or by keys (ex. "cmd d")
settings-keybindings-conflict-warning = This shortcut conflicts with other keybinds
settings-keybindings-button-default = Default
settings-keybindings-button-cancel = Cancel
settings-keybindings-button-clear = Clear
settings-keybindings-button-save = Save
settings-keybindings-press-new-shortcut = Press new keyboard shortcut
settings-keybindings-description = Add your own custom keybindings to existing actions below.
settings-keybindings-use-prefix = Use
settings-keybindings-use-suffix = to reference these keybindings in a side pane at anytime.
settings-keybindings-not-synced-tooltip = Keyboard shortcuts are stored locally on this machine
settings-keybindings-subheader = Configure keyboard shortcuts
settings-keybindings-command-column = Command

# --- ANCHOR-SUB-REFERRALS (agent-settings-referrals) ---
settings-referrals-page-title = Invite a friend to ZapNG
settings-referrals-anonymous-header = Referral program is unavailable in local ZapNG builds
settings-referrals-sign-up = Unavailable locally
settings-referrals-link-label = Link
settings-referrals-email-label = Email
settings-referrals-link-error = Failed to load referral code.
settings-referrals-loading = Loading...
settings-referrals-copy-link-button = Copy link
settings-referrals-email-send-button = Send
settings-referrals-email-sending-button = Sending...
settings-referrals-link-copied-toast = Link copied.
settings-referrals-email-success-toast = Successfully sent emails.
settings-referrals-email-failure-toast = Failed to send emails. Please try again.
settings-referrals-email-empty-error = Please enter an email.
settings-referrals-email-invalid-error = Please ensure the following email is valid: { $email }
settings-referrals-reward-intro = Get exclusive ZapNG goodies when you refer someone*
settings-referrals-claimed-count-singular = Current referral
settings-referrals-claimed-count-plural = Current referrals
settings-referrals-terms-link = Certain restrictions apply.
settings-referrals-terms-contact = { " " }If you have any questions about the referral program, please contact referrals@warp.dev.
settings-referrals-reward-theme = Exclusive theme
settings-referrals-reward-keycaps = Keycaps + stickers
settings-referrals-reward-tshirt = T-shirt
settings-referrals-reward-notebook = Notebook
settings-referrals-reward-cap = Baseball cap
settings-referrals-reward-hoodie = Hoodie
settings-referrals-reward-hydroflask = Premium Hydro Flask
settings-referrals-reward-backpack = Backpack

# --- ANCHOR-SUB-PRIVACY (settings-privacy) ---
# settings_view/privacy_page.rs and privacy/add_regex_modal.rs
settings-privacy-page-title = Privacy
settings-privacy-safe-mode-title = Secret redaction
settings-privacy-safe-mode-description = Hides secrets in blocks and takes them out of what is sent to AI providers.
settings-privacy-secret-display-mode-title = How redacted secrets look
settings-privacy-secret-display-mode-description = Only changes how secrets look in blocks; they can still be found by search.
settings-privacy-user-secret-regex-title = Your patterns
settings-privacy-user-secret-regex-description = Applies from the next command. Start a pattern with (?i) to ignore case.
settings-privacy-recommended = Recommended
settings-privacy-add-all = Add all
settings-privacy-add-regex-button = Add pattern
settings-privacy-tab-personal = Personal
settings-privacy-tab-enterprise = Organization
settings-privacy-enterprise-enabled-by-org = Turned on by your organization
settings-privacy-enterprise-readonly = Your organization's patterns can't be changed here.
settings-privacy-enterprise-empty = Your organization has set no patterns.
settings-privacy-modal-add-regex-title = Add pattern
settings-privacy-add-regex-name-label = Name (optional)
settings-privacy-add-regex-name-placeholder = e.g. Google API key
settings-privacy-add-regex-pattern-label = Regular expression
settings-privacy-add-regex-invalid = Not a valid regular expression
settings-privacy-add-regex-cancel = Cancel

# --- ANCHOR-SUB-WARPIFY (agent-settings-warpify) ---
settings-warpify-page-title = Warpify
settings-warpify-description-prefix = Configure whether ZapNG attempts to "Warpify" (add support for blocks, input modes, etc) certain shells.
settings-warpify-learn-more = Learn more
settings-warpify-section-subshells = Subshells
settings-warpify-section-subshells-subtitle = Subshells supported: bash, zsh, and fish.
settings-warpify-section-ssh = SSH
settings-warpify-section-ssh-subtitle = Warpify your interactive SSH sessions.
settings-warpify-auto-subshells = Warpify subshells without asking
settings-warpify-added-commands = Added commands
settings-warpify-denylisted-commands = Denylisted commands
settings-warpify-denylisted-hosts = Denylisted hosts
settings-warpify-command-placeholder = command (supports regex)
settings-warpify-host-placeholder = host (supports regex)
settings-warpify-enable-ssh = Warpify SSH Sessions
settings-warpify-install-ssh-extension = Install SSH extension
settings-warpify-install-ssh-extension-description = Controls the installation behavior for ZapNG SSH Extension when a remote host doesn't have it installed.
settings-warpify-remembered-hosts = SSH extension remembered by host
settings-warpify-remembered-hosts-description = What was chosen with Remember for this host ticked. A host removed here is asked about again.
settings-warpify-remembered-zap-ng = install ZapNG SSH Extension
settings-warpify-remembered-warp = use Warp SSH Extension
settings-warpify-remembered-none = no extension
settings-warpify-use-tmux = Use Tmux Warpification
settings-warpify-tmux-description = The tmux ssh wrapper works in many situations where the default one does not, but may require you to hit a button to warpify. Takes effect in new tabs.
settings-warpify-ssh-tmux-toggle-binding-label = SSH session detection for Warpification

# --- ANCHOR-SUB-NETWORK (network-settings) ---
# Global HTTP proxy settings page (see Issue #72).
settings-network-page-title = Network
settings-network-header = HTTP proxy
settings-network-description = Configure a global proxy for all outbound HTTP / WebSocket requests. Press Enter after editing a field to save.{"\u000A"}A change applies to every request made after it; one under way keeps its proxy until it ends. Requests to this machine never use a proxy.{"\u000A"}New terminals use the proxy too.
settings-network-mode-label = Proxy mode
settings-network-mode-description = System follows OS / env vars (default); Custom uses the URL below; Off disables all proxying.
settings-network-mode-system = System
settings-network-mode-custom = Custom
settings-network-mode-off = Off
settings-network-url-label = Proxy URL
settings-network-url-placeholder = http://proxy.example.com:8080
settings-network-url-description = e.g. http://proxy.corp:8080
settings-network-username-label = Username
settings-network-username-placeholder = Username (optional)
settings-network-username-description = If the proxy requires Basic Auth, fill in the username here.
settings-network-password-label = Password
settings-network-password-placeholder = Password (saved to the OS keyring on submit)
settings-network-password-description = Submitted password is stored in the OS keyring (not in zap-ng.toml).
settings-network-credentials-warning = New local terminals get the username and password as environment variables, which may leak.
settings-network-no-proxy-label = No-proxy list
settings-network-no-proxy-placeholder = localhost,127.0.0.1,.internal
settings-network-no-proxy-description = Comma-separated hosts.
settings-network-save = Save
settings-network-clear = Clear
settings-network-test-button = Test connection
settings-network-test-idle-tcp = Probes the proxy host:port via TCP. Tests reachability of the proxy itself, not internet egress — suitable for intranet-only proxies.
settings-network-test-idle-http = Sends a GET to {$url} through the current configuration. Tests internet egress.
settings-network-test-running = Testing…
settings-network-test-success-tcp = ✅ Proxy reachable ({$latency} ms)
settings-network-test-success-http = ✅ Internet reachable ({$latency} ms)
settings-network-test-failed-tcp = ❌ Cannot reach proxy: {$error}
settings-network-test-failed-http = ❌ Connection failed: {$error}

# --- ANCHOR-SUB-CLOUD-SYNC (agent-settings-cloud-sync) ---
# Cloud Sync settings page
settings-cloud-sync-description = Keep the SSH profiles the same on several devices, through a secret gist on GitHub or Gitee or through the storage of Drive sync. A gist holds the secrets and the host memories encrypted, the Drive storage everything.
settings-cloud-sync-scope-note = Currently syncing SSH managed server configurations only.
settings-cloud-sync-platform-label = Sync Platform
settings-cloud-sync-platform-description = Select the cloud service for synchronization
settings-cloud-sync-token-label = Access Token
settings-cloud-sync-token-description = Personal access token with gist scope
settings-cloud-sync-token-placeholder = Enter access token...
settings-cloud-sync-drive-storage-note = The profiles are kept in the storage set up under Drive sync below, encrypted with its sync passphrase. Drive sync itself can stay off.
settings-cloud-sync-operations-header = Sync Operations
settings-cloud-sync-upload-label = Upload
settings-cloud-sync-download-label = Download
settings-cloud-sync-status-header = Sync Status
settings-cloud-sync-local-version-label = Local version
settings-cloud-sync-last-time-label = Last sync time
settings-cloud-sync-last-platform-label = Last sync platform
settings-cloud-sync-local-version = Local version: {$version}
settings-cloud-sync-last-time = Last sync time: {$time}
settings-cloud-sync-last-platform = Last sync platform: {$platform}
settings-cloud-sync-na = N/A
settings-cloud-sync-never = Never
settings-cloud-sync-syncing-upload = Uploading to {$platform}...
settings-cloud-sync-syncing-download = Downloading from {$platform}...
settings-cloud-sync-success-upload = Upload to {$platform} successful (version v{$version})
settings-cloud-sync-success-download = Download from {$platform} successful (version v{$version})
settings-cloud-sync-already-up-to-date = Already up to date (v{$version}), no sync needed
settings-cloud-sync-failed = Failed: {$error}
settings-cloud-sync-conflict-status = Conflict: local v{$local} vs remote v{$remote}
settings-cloud-sync-conflict-status-equal = Versions are equal: local v{$local} = remote v{$remote}
settings-cloud-sync-token-not-configured = {$platform} Token not configured
settings-cloud-sync-conflict-title = Version Conflict
settings-cloud-sync-conflict-description = Remote version (v{$remote}) is newer than local (v{$local}). Forcing upload will overwrite the remote data.
settings-cloud-sync-conflict-description-equal = Remote and local versions are identical. Forcing upload will overwrite the remote data.
settings-cloud-sync-force-upload = Force Upload
settings-cloud-sync-download-confirm-title = Confirm Download
settings-cloud-sync-download-confirm-description = Downloading will replace all local SSH profiles with the remote version. This action cannot be undone.
settings-cloud-sync-download-confirm-button = Confirm Download
settings-cloud-sync-upload-confirm-title = Confirm Upload
settings-cloud-sync-upload-confirm-description = Uploading will overwrite all remote SSH profiles with the local version. Gists do not keep history, so this action cannot be undone.
settings-cloud-sync-upload-confirm-button = Confirm Upload
settings-cloud-sync-clear = Clear
settings-cloud-sync-validating = Validating token...
settings-cloud-sync-token-valid = Token valid ({$username})
settings-cloud-sync-token-invalid = Invalid token: {$error}
settings-cloud-sync-auto-sync-label = Auto Sync
settings-cloud-sync-auto-sync-description = Automatically upload on config change and download on app startup

# Drive sync through the user's own storage.
settings-drive-sync-title = Drive sync
settings-drive-sync-description = Keep ZapNG Drive (workflows, notebooks, folders, environment variables, rules, MCP servers and synced settings) in storage you own, encrypted on this device. Off by default.
settings-drive-sync-enable-label = Sync ZapNG Drive
settings-drive-sync-enable-description = Upload this device's Drive and load other devices' changes. Objects made while this is off are uploaded when it is turned on.
settings-drive-sync-backend-label = Storage
settings-drive-sync-backend-description = Where the encrypted objects are kept.
settings-drive-sync-backend-s3 = S3 (or S3-compatible)
settings-drive-sync-backend-webdav = WebDAV
settings-drive-sync-backend-gist = Gist
settings-drive-sync-s3-endpoint-label = Endpoint
settings-drive-sync-s3-endpoint-description = For example https://s3.us-east-1.amazonaws.com or https://<account>.r2.cloudflarestorage.com.
settings-drive-sync-s3-region-label = Region
settings-drive-sync-s3-region-description = The signing region; auto for R2, us-east-1 for most self-hosted services.
settings-drive-sync-s3-bucket-label = Bucket
settings-drive-sync-s3-bucket-description = The bucket that holds the Drive.
settings-drive-sync-s3-prefix-label = Prefix
settings-drive-sync-s3-prefix-description = A folder inside the bucket, if the bucket is shared with other data.
settings-drive-sync-s3-path-style-label = Path-style addressing
settings-drive-sync-s3-path-style-description = Address the bucket as endpoint/bucket instead of bucket.endpoint; needed by MinIO and many self-hosted services.
settings-drive-sync-s3-access-key-id-label = Access key id
settings-drive-sync-s3-secret-key-label = Secret access key
settings-drive-sync-s3-secret-key-description = Kept in the OS keychain, never in a settings file.
settings-drive-sync-webdav-url-label = Folder URL
settings-drive-sync-webdav-url-description = The folder that holds the Drive, for example https://cloud.example.com/remote.php/dav/files/<user>/ZapNG.
settings-drive-sync-webdav-username-label = User name
settings-drive-sync-webdav-password-label = Password
settings-drive-sync-webdav-password-description = Kept in the OS keychain, never in a settings file.
settings-drive-sync-gist-platform-label = Gist platform
settings-drive-sync-gist-platform-description = The gist is read and written whole, so it suits small Drives.
settings-drive-sync-gist-token-label = Gist token
settings-drive-sync-gist-token-description = A token with gist scope, kept in the OS keychain. This gist is separate from the one that syncs SSH hosts.
settings-drive-sync-passphrase-label = Sync passphrase
settings-drive-sync-passphrase-description = Every device that syncs this Drive needs it. It is kept in the OS keychain and is never stored with the data; losing it loses the synced copy.
settings-drive-sync-save-secrets = Save secrets
settings-drive-sync-secrets-saved = Secrets saved
settings-drive-sync-test = Test connection
settings-drive-sync-testing = Opening the store...
settings-drive-sync-test-success = The store opened. Drive sync can use it.
settings-drive-sync-test-failure = Could not open the store: { $detail }
settings-drive-sync-startup-failure = Drive sync could not start: { $detail }
settings-drive-sync-startup-retrying = Drive sync could not reach the store and will keep trying in the background: { $detail }
settings-drive-sync-error-open = Could not open the Drive store: { $detail }
settings-drive-sync-error-missing-passphrase = Choose a sync passphrase first.
settings-drive-sync-error-not-configured = Fill in the storage settings first.

# --- ANCHOR-SUB-AI-PAGE (agent-settings-ai-page) ---
# Section / sub-headers
settings-ai-warp-agent-header = ZapNG Agent
settings-ai-active-ai-section = Active AI
settings-ai-input-section = Input
settings-ai-mcp-servers-section = MCP Servers
settings-ai-knowledge-section = Knowledge
settings-ai-voice-section = Voice
settings-ai-other-section = Other
settings-ai-third-party-cli-section = Third party CLI agents
settings-ai-experimental-section = Experimental
settings-ai-aws-bedrock-section = AWS Bedrock
settings-ai-agents-header = Agents
settings-ai-profiles-header = Profiles
settings-ai-models-subheader = Models
settings-ai-permissions-subheader = Permissions
settings-ai-usage-header = Usage
settings-ai-credits-label = Credits

# Active AI toggle labels
settings-ai-next-command-label = Next Command
settings-ai-prompt-suggestions-label = Prompt Suggestions
settings-ai-suggested-code-banners-label = Suggested Code Banners
settings-ai-natural-language-autosuggestions-label = Natural Language Autosuggestions
settings-ai-git-operations-autogen-label = Commit & Pull Request Generation

# Permissions dropdown options
settings-ai-permission-agent-decides = Agent decides
settings-ai-permission-always-allow = Always allow
settings-ai-permission-always-ask = Always ask
settings-ai-permission-ask-on-first-write = Ask on first write
settings-ai-permission-read-only = Read only
settings-ai-permission-supervised = Supervised
settings-ai-permission-allow-specific-dirs = Allow in specific directories

# Permission row labels
settings-ai-apply-code-diffs = Apply code diffs
settings-ai-read-files = Read files
settings-ai-execute-commands = Execute commands
settings-ai-interact-running-commands = Interact with running commands
settings-ai-call-mcp-servers = Call MCP servers
settings-ai-command-denylist = Command ask list
settings-ai-command-denylist-description = The agent asks before it runs these commands.
settings-ai-command-allowlist = Command allow list
settings-ai-command-allowlist-description = The agent runs these commands without asking.
settings-ai-directory-allowlist = Directory allowlist
settings-ai-directory-allowlist-description = Give the agent file access to certain directories.
settings-ai-mcp-allowlist = MCP allow list
settings-ai-mcp-allowlist-description = Allow the ZapNG Agent to call these MCP servers.
settings-ai-mcp-denylist = MCP ask list
settings-ai-mcp-denylist-description = The ZapNG Agent will always ask for permission before calling any MCP servers on this list.
settings-ai-info-banner-managed-by-workspace = Some of your permissions are managed by your workspace.

# Models / Profiles
settings-ai-base-model = Base model
settings-ai-base-model-description = This model serves as the primary engine behind the ZapNG Agent. It powers most interactions and invokes other models for tasks like planning or code generation when necessary. ZapNG may automatically switch to alternate models based on model availability or for auxiliary tasks such as conversation summarization.
settings-ai-show-model-picker-in-prompt = Show model picker in prompt
settings-ai-codebase-context = Codebase Context
settings-ai-codebase-context-description = Allow the ZapNG Agent to generate an outline of your codebase that can be used for context. No code is ever stored on our servers.
settings-ai-add-profile = Add Profile
settings-ai-agents-description = Set the boundaries for how your Agent operates. Choose what it can access, how much autonomy it has, and when it must ask for your approval. You can also fine-tune behavior around natural language input, codebase awareness, and more.
settings-ai-profiles-description = Profiles let you define how your Agent operates — from the actions it can take and when it needs approval, to the models it uses for tasks like coding and planning. You can also scope them to individual projects.

# Anonymous / org gates
settings-ai-sign-up = Enable local AI
settings-ai-anonymous-create-account = Local AI features do not require an account.
settings-ai-org-enforced-tooltip = This option is enforced by your organization's settings and cannot be customized.
settings-ai-restricted-billing = Restricted due to billing issue
settings-ai-unlimited = Unlimited

# AI Input section
settings-ai-show-input-hint-text = Show input hint text
settings-ai-hash-trigger-label = Enable '#' trigger for AI Command Search
settings-ai-show-agent-tips = Show agent tips
settings-ai-show-agent-zero-state-hints = Show Agent shortcut hints
settings-ai-include-agent-commands-in-history = Include agent-executed commands in history
settings-ai-allow-auto-approve-bypass-command-denylist = Let auto-approve run commands on the ask list
settings-ai-require-approval-denylisted-commands = Ask before commands on the ask list in auto-approve
settings-ai-command-blacklist = Command deny list
settings-ai-command-blacklist-description = The agent never runs these commands, even with your approval.
settings-ai-command-blacklist-allow-in-sandbox = Allow in a sandbox
settings-ai-command-blacklist-allow-in-sandbox-tooltip = For agent runs started with --sandboxed
settings-ai-command-lists-not-converted = The command lists of an earlier version could not be converted: { $error }. ZapNG will try again on the next start.
settings-ai-autodetect-agent-prompts = Autodetect agent prompts in terminal input
settings-ai-autodetect-terminal-commands = Autodetect terminal commands in agent input
settings-ai-natural-language-detection = Natural language detection
settings-ai-natural-language-denylist = Natural language denylist
settings-ai-natural-language-denylist-description = Commands listed here will never trigger natural language detection.
settings-ai-openai-long-context-warning = OpenAI automatically applies long-context pricing when context exceeds 272,000 tokens.
settings-ai-let-us-know = Let us know
settings-ai-incorrect-detection = Encountered an incorrect detection?{" "}

# MCP Servers
settings-ai-add-server = Add a server
settings-ai-manage-mcp-servers = Manage MCP servers
settings-ai-file-based-mcp-toggle = Auto-spawn servers from third-party agents
settings-ai-file-based-mcp-supported-providers = See supported providers.
settings-ai-mcp-dropdown-header = Select MCP servers

# Knowledge / Rules
settings-ai-rules-label = Rules
settings-ai-suggested-rules-label = Suggested Rules
settings-ai-suggested-rules-description = Let AI suggest rules to save based on your interactions.
settings-ai-manage-rules = Manage rules
settings-ai-rules-description = Rules help the ZapNG Agent follow your conventions, whether for codebases or specific workflows.

# Voice
settings-ai-voice-input-label = Voice Input
settings-ai-voice-key = Key for Activating Voice Input
settings-ai-voice-key-hint = Press and hold to activate.
settings-ai-voice-description-prefix = Voice input allows you to control ZapNG by speaking directly to your terminal (powered by{" "}
settings-ai-voice-description-suffix = ).

# Other section
settings-ai-show-use-agent-footer = Show "Use Agent" footer
settings-ai-use-agent-footer-description = Shows hint to use the "Full Terminal Use"-enabled agent in long running commands.
settings-ai-show-conversation-history = Show conversation history in tools panel
settings-ai-thinking-display = Agent thinking display
settings-ai-thinking-display-description = Controls how reasoning/thinking traces are displayed.
settings-ai-thinking-mode-show-and-collapse = Show & collapse
settings-ai-thinking-mode-always-show = Always show
settings-ai-thinking-mode-never-show = Never show
settings-ai-default-prompt-submission-mode = Default prompt submission mode
settings-ai-default-prompt-submission-mode-description = What happens when you submit a new prompt while the agent is still responding. You can override this per conversation using the auto-queue toggle.
settings-ai-default-agent = Default agent
settings-ai-default-agent-description = The agent a new conversation runs with. Inside a conversation you can switch agents; the switch takes effect with your next message.
settings-ai-default-agent-oz = ZapNG's own agent
settings-ai-default-agent-claude = Claude Code
settings-ai-default-agent-codex = Codex
settings-ai-default-agent-ask = Ask every time
agent-prompt-submission-interrupt = Set default prompt submission: interrupt response
agent-prompt-submission-queue = Set default prompt submission: queue until response finishes
agent-prompt-submission-steer = Set default prompt submission: steer at next turn
settings-ai-conversation-layout-label = Preferred layout when opening existing agent conversations
settings-ai-conversation-layout-newtab = New Tab
settings-ai-conversation-layout-splitpane = Split Pane
settings-ai-toolbar-layout = Toolbar layout

# Third-party CLI agents
settings-ai-show-coding-agent-toolbar = Show coding agent toolbar
settings-ai-auto-show-rich-input = Auto show/hide Rich Input based on agent status
settings-ai-auto-show-rich-input-tooltip = Requires the Warp plugin for your coding agent
settings-ai-auto-open-rich-input = Auto open Rich Input when a coding agent session starts
settings-ai-auto-dismiss-rich-input = Auto dismiss Rich Input after prompt submission
settings-ai-submit-rich-input-on-ctrl-enter = Submit Rich Input with Ctrl+Enter
settings-ai-toolbar-commands-label = Commands that enable the toolbar
settings-ai-toolbar-commands-description = Add regex patterns to show the coding agent toolbar for matching commands.
settings-ai-per-agent-section = Installed agents
settings-ai-per-agent-scanning = Looking for installed agents...
settings-ai-per-agent-empty = No installed CLI agents found.
settings-ai-per-agent-agent-col = Agent
settings-ai-per-agent-toolbar-col = Toolbar
settings-ai-per-agent-tab-menu-col = Tab menu
settings-ai-per-agent-titlebar-col = Title bar
settings-ai-coding-agent-other = Other
settings-ai-coding-agent-select-header = Select coding agent

# Experimental / Agent
settings-ai-cloud-agent-computer-use = Computer use in agents
settings-ai-cloud-agent-computer-use-description = Enable computer use in agent conversations started from the ZapNG app.

# AWS Bedrock
settings-ai-aws-bedrock-toggle = Use AWS Bedrock credentials
settings-ai-aws-bedrock-description = ZapNG loads and sends local AWS CLI credentials for Bedrock-supported models.
settings-ai-aws-bedrock-description-managed = ZapNG loads and sends local AWS CLI credentials for Bedrock-supported models. This setting is managed by your organization.
settings-ai-aws-login-command = Login Command
settings-ai-aws-profile = AWS Profile
settings-ai-aws-auto-login = Automatically run login command
settings-ai-aws-auto-login-description = When enabled, the login command will run automatically when AWS Bedrock credentials expire.
settings-ai-refresh = Refresh

# --- ANCHOR-SUB-FEATURES (agent-settings-features) ---
# settings_view/features_page.rs P0 + P1(category + toggle labels)
# 命名前缀:settings-features-*
settings-features-category-general = General
settings-features-category-session = Session
settings-features-category-keys = Keys
settings-features-category-text-editing = Text Editing
settings-features-category-terminal-input = Terminal Input
settings-features-category-terminal = Terminal
settings-features-category-notifications = Notifications
settings-features-category-workflows = Workflows
settings-features-category-system = System
settings-features-open-links-in-desktop = Open links in desktop app
settings-features-open-links-in-desktop-tooltip = Automatically open links in desktop app whenever possible.
settings-features-restore-session = Restore windows, tabs, and panes on startup
settings-features-persist-conversations = Save agent conversations to local history
settings-features-show-sticky-command-header = Show sticky command header
settings-features-show-link-tooltip = Show tooltip on click on links
settings-features-show-quit-warning = Show warning before quitting/logging out
settings-features-quit-on-last-window-closed = Quit when all windows are closed
settings-features-show-changelog-after-update = Show changelog toast after updates
settings-features-mouse-scroll-multiplier = Lines scrolled by mouse wheel interval
settings-features-auto-open-code-review = Auto open code review panel
settings-features-max-rows-per-block = Maximum rows in a block
settings-features-ssh-wrapper = ZapNG SSH Wrapper
settings-features-ssh-auto-discovery = Auto-discover SSH hosts
settings-features-ssh-keepalive = Keep idle SSH connections alive
settings-features-ssh-keepalive-description = Where your SSH configuration sets no keepalive, uses the one in [SSH profiles - Default profile settings]. Takes effect in new sessions.
settings-features-split-pane-on-same-ssh-host = Split SSH panes on the same host
settings-features-split-pane-on-same-ssh-host-description = Splitting a pane whose shell is in an SSH session opens the new pane on the same host: it runs the same ssh command, or connects to the same SSH profile with its saved credentials, then changes to the same directory there. Splitting with a chosen shell always opens a local shell.
settings-features-prefer-official-ssh-extension = Prefer Warp SSH Extension where a host has it
settings-features-prefer-official-ssh-extension-description = A host that has Warp SSH Extension, and not ZapNG SSH Extension, is served by Warp SSH Extension without asking. The server file browser, chunked file transfer and remote image previews are not available with it. What is remembered for a host comes first.
settings-features-show-ssh-extension-chip = Show the ZapNG SSH Extension chip in SSH sessions
settings-features-show-ssh-extension-chip-description = A chip in the prompt of an SSH session that ZapNG SSH Extension serves. The chip of Warp SSH Extension, in the compatibility mode, is always shown.
settings-features-receive-desktop-notifications = Receive desktop notifications from ZapNG
settings-features-show-in-app-agent-notifications = Show in-app agent notifications
settings-features-confirm-close-shared-session = Confirm before closing read-only session
settings-features-global-hotkey-label = Global hotkey:
settings-features-global-hotkey-not-supported-on-wayland = Not supported on Wayland.
settings-features-autocomplete-symbols = Autocomplete quotes, parentheses, and brackets
settings-features-code-editor-line-numbers = Code editor line numbers:
settings-features-error-underlining = Error underlining for commands
settings-features-syntax-highlighting = Syntax highlighting for commands
settings-features-completions-while-typing = Open completions menu as you type
settings-features-warp-completions = ZapNG completions
settings-features-native-shell-completions = Native shell completions
settings-features-command-corrections = Suggest corrected commands
settings-features-expand-aliases = Expand aliases as you type
settings-features-alias-display = Aliases in commands:
settings-features-alias-display-as-typed = Leave as typed
settings-features-alias-display-preview = Show the expansion under the command
settings-features-alias-display-expand = Expand as you type
settings-features-middle-click-paste = Middle-click to paste
settings-features-vim-mode = Edit code and commands with Vim keybindings
settings-features-at-context-menu = Enable '@' context menu in terminal mode
settings-features-slash-commands-in-terminal = Enable slash commands in terminal mode
settings-features-outline-codebase-symbols = Outline codebase symbols for '@' context menu
settings-features-show-input-message-bar = Show terminal input message line
settings-features-preserve-input-focus-block-selection = Preserve input focus on block selection
settings-features-show-autosuggestion-hint = Show autosuggestion keybinding hint
settings-features-show-autosuggestion-ignore = Show autosuggestion ignore button
settings-features-enable-mouse-reporting = Enable Mouse Reporting
settings-features-enable-scroll-reporting = Enable Scroll Reporting
settings-features-enable-focus-reporting = Enable Focus Reporting
settings-features-use-audible-bell = Use Audible Bell
settings-features-double-click-smart-selection = Double-click smart selection
settings-features-show-help-block-in-new-sessions = Show help block in new sessions
settings-features-copy-on-select = Copy on select
settings-features-show-global-workflows-in-command-search = Show Global Workflows in Command Search (ctrl-r)
settings-features-linux-selection-clipboard = Honor linux selection clipboard
settings-features-prefer-low-power-gpu = Prefer rendering new windows with integrated GPU (low power)
settings-features-use-wayland = Use Wayland for window management
settings-features-use-wayland-tooltip = Enables the use of Wayland
settings-features-ctrl-tab-behavior-label = Ctrl+Tab behavior:
settings-features-extra-meta-key-left-mac = Left Option key is Meta
settings-features-extra-meta-key-right-mac = Right Option key is Meta
settings-features-extra-meta-key-left-other = Left Alt key is Meta
settings-features-extra-meta-key-right-other = Right Alt key is Meta
settings-features-default-shell-header = Default shell for new sessions
settings-features-working-directory-header = Working directory for new sessions
settings-features-notify-agent-task-completed = Notify when an agent completes a task
settings-features-notify-needs-attention = Notify when a command or agent needs your attention to continue
settings-features-play-notification-sounds = Play notification sounds
settings-features-default-session-mode = Default mode for new sessions
settings-features-block-rows-description = Setting the limit above 100k lines may impact performance. Maximum rows supported is { $max_rows }.
settings-features-toast-duration-label = Toast notifications stay visible for
settings-features-tab-key-behavior = Tab key behavior
settings-features-graphics-backend-label = Preferred graphics backend
settings-features-graphics-backend-current = Current backend: { $backend }
settings-features-working-dir-home = Home directory
settings-features-working-dir-previous = Previous session's directory
settings-features-working-dir-custom = Custom directory
settings-features-undo-close-enable = Enable reopening of closed sessions
settings-features-undo-close-grace-period = Grace period (seconds)
settings-features-configure-global-hotkey = Configure Global Hotkey
settings-features-make-default-terminal = Make ZapNG the default terminal
settings-features-pin-top = Pin to top
settings-features-pin-bottom = Pin to bottom
settings-features-pin-left = Pin to left
settings-features-pin-right = Pin to right
settings-features-default-option = Default
settings-features-tab-behavior-completions = Open completions menu
settings-features-tab-behavior-autosuggestions = Accept autosuggestion
settings-features-tab-behavior-autosuggestions-and-completions = Accept autosuggestion or complete
settings-features-tab-long-press = Long-press time
settings-features-milliseconds = ms
settings-features-shell-completions-while-typing = Ask the shell for completions as you type
settings-features-tab-behavior-user-defined = User defined
settings-features-new-tab-placement-all = After all tabs
settings-features-new-tab-placement-current = After current tab
settings-features-width-percent = Width %
settings-features-height-percent = Height %
settings-features-autohide-on-focus-loss = Autohides on loss of keyboard focus
settings-features-long-running-prefix = When a command takes longer than
settings-features-long-running-suffix = seconds to complete
settings-features-keybinding-label = Keybinding
settings-features-click-set-global-hotkey = Click to set global hotkey
settings-features-cancel = Cancel
settings-features-save = Save
settings-features-press-new-shortcut = Press new keyboard shortcut
settings-features-change-keybinding = Change keybinding
settings-features-active-screen = Active Screen
settings-features-wayland-window-restore-warning = Window positions won't be restored on Wayland.
settings-features-allowed-values-1-20 = Allowed Values: 1-20
settings-features-supports-floating-1-20 = Supports floating point values between 1 and 20.
settings-features-auto-open-code-review-description = When this setting is on, the code review panel will open on the first accepted diff of a conversation
settings-features-default-terminal-current = ZapNG is the default terminal
settings-features-takes-effect-new-sessions = This change will take effect in new sessions
settings-features-seconds = seconds
settings-features-vim-system-clipboard = Set unnamed register as system clipboard
settings-features-vim-status-bar = Show Vim status bar
settings-features-tab-behavior-right-arrow-accepts = → accepts autosuggestions.
settings-features-tab-behavior-key-accepts = { $keybinding } accepts autosuggestions.
settings-features-completions-open-while-typing-sentence = Completions open as you type.
settings-features-completions-open-while-typing-or-key = Completions open as you type (or { $keybinding }).
settings-features-open-completions-unbound = Opening the completion menu is unbound.
settings-features-native-shell-completions-when-asked = When ZapNG has no completions for a command, press { $keybinding } to ask your shell.
settings-features-tab-behavior-key-opens-completions = { $keybinding } opens completion menu.
settings-features-word-characters-label = Characters considered part of a word
settings-features-new-tab-placement = New tab placement
settings-features-linux-selection-clipboard-tooltip = Whether the Linux primary clipboard should be supported.
settings-features-changes-apply-new-windows = Changes will apply to new windows.
settings-features-wayland-description = Enabling this setting disables global hotkey support. When disabled, text may be blurry if your Wayland compositor is using fraction scaling (ex: 125%).
settings-features-restart-warp-to-apply = Restart ZapNG for changes to take effect.

# --- ANCHOR-SUB-SETTINGS-PAGE-NAV (agent-settings-page-nav) ---
# 此锚点下放 settings_view/{settings_page,nav,delete_environment_confirmation_dialog,directory_color_add_picker,pane_manager}.rs 字符串
# 命名前缀:settings-page-* / settings-nav-* / settings-confirm-* / settings-color-picker-*

# ---- settings_page.rs ----
settings-page-info-icon-tooltip = Click to learn more in docs
settings-page-local-only-icon-tooltip = This setting is not synced to your other devices
settings-page-reset-to-default = Reset to default

# ---- delete_environment_confirmation_dialog.rs ----
settings-confirm-cancel = Cancel
settings-confirm-delete-environment-button = Delete environment
settings-confirm-delete-environment-title = Delete environment?
settings-confirm-delete-environment-description = Are you sure you want to remove the { $name } environment?

# ---- directory_color_add_picker.rs ----
settings-color-picker-add-directory-footer = + Add directory…
settings-color-picker-add-directory-color = Add directory color

# ---- settings_file_footer.rs ----
settings-footer-open-file = Open settings file
settings-footer-alert-open-file = Open file
settings-footer-alert-fix-with-oz = Fix with ZapNG Agent

# --- ANCHOR-SUB-CODE (agent-settings-code) ---
settings-code-auto-open-review-panel = Auto open code review panel
settings-code-auto-open-review-panel-desc = When this setting is on, the code review panel will open on the first accepted diff of a conversation
settings-code-show-code-review-button = Show code review button
settings-code-show-code-review-button-desc = Show a button in the top right of the window to toggle the code review panel.
settings-code-show-diff-stats = Show diff stats on code review button
settings-code-show-diff-stats-desc = Show lines added and removed counts on the code review button.
settings-code-project-explorer = Project explorer
settings-code-project-explorer-desc = Adds an IDE-style project explorer / file tree to the left side tools panel.
settings-code-global-search = Global file search
settings-code-global-search-desc = Adds global file search to the left side tools panel.
settings-code-show-hidden-files = Show hidden files in project explorer
settings-code-show-hidden-files-desc = Show dotfiles and hidden files (starting with .) in the project explorer.
settings-code-auto-save = Auto save
settings-code-auto-save-desc = Automatically saves changes in the code editor as you type and when the editor loses focus.

# --- ANCHOR-SUB-EXEC-MODAL-BLOCKS (agent-settings-misc) ---
# ---- execution_profile_view ----
settings-exec-profile-edit-button = Edit
settings-exec-profile-auto = Auto
settings-exec-profile-section-models = MODELS
settings-exec-profile-section-permissions = PERMISSIONS
settings-exec-profile-base-model = Base model:
settings-exec-profile-full-terminal-use = Full terminal use:
settings-exec-profile-title-model = Title generation:
settings-exec-profile-active-ai-model = Active AI:
settings-exec-profile-next-command-model = Next Command:
settings-exec-profile-computer-use = Computer use:
settings-exec-profile-apply-code-diffs = Apply code diffs:
settings-exec-profile-read-files = Read files:
settings-exec-profile-execute-commands = Execute commands:
settings-exec-profile-interact-running-commands = Interact with running commands:
settings-exec-profile-ask-questions = Ask questions:
settings-exec-profile-call-mcp-servers = Call MCP servers:
settings-exec-profile-call-web-tools = Call web tools:
settings-exec-profile-chips-none = None
settings-exec-profile-perm-agent-decides = Agent decides
settings-exec-profile-perm-always-allow = Always allow
settings-exec-profile-perm-always-ask = Always ask
settings-exec-profile-perm-unknown = Unknown
settings-exec-profile-perm-ask-on-first-write = Ask on first write
settings-exec-profile-perm-never = Never
settings-exec-profile-perm-never-ask = Never ask
settings-exec-profile-perm-ask-unless-auto-approve = Ask unless auto-approve
settings-exec-profile-perm-on = On
settings-exec-profile-perm-off = Off
settings-exec-profile-directory-allowlist = Directory allowlist:
settings-exec-profile-mcp-allowlist = MCP allow list:
settings-exec-profile-mcp-denylist = MCP ask list:

# ---- execution_profile_editor (Profile Editor pane) ----
settings-exec-profile-editor-header = Profile Editor
settings-exec-profile-editor-title = Edit Profile
settings-exec-profile-editor-name-label = Name
settings-exec-profile-editor-default-name-info = Default profile name cannot be changed.
settings-exec-profile-editor-workspace-override-tooltip = This option is enforced by your organization's settings and cannot be customized.
settings-exec-profile-editor-section-models = MODELS
settings-exec-profile-editor-section-permissions = PERMISSIONS
settings-exec-profile-editor-base-model = Base model
settings-exec-profile-editor-base-model-desc = This model serves as the primary engine behind the agent. It powers most interactions and invokes other models for tasks like planning or code generation when necessary. ZapNG may automatically switch to alternate models based on model availability or for auxiliary tasks such as conversation summarization.
settings-exec-profile-editor-full-terminal-use-model = Full terminal use model
settings-exec-profile-editor-full-terminal-use-model-desc = The model used when the agent operates inside interactive terminal applications like database shells, debuggers, REPLs, or dev servers—reading live output and writing commands to the PTY.
settings-exec-profile-editor-title-model = Title generation model
settings-exec-profile-editor-title-model-desc = The model used to generate concise conversation titles. Defaults to the base model — pick a cheaper/faster model here to save tokens on title summarization without affecting the agent's main reasoning.
settings-exec-profile-editor-active-ai-model = Active AI model
settings-exec-profile-editor-active-ai-model-desc = The model used by proactive AI features: prompt suggestions after a command finishes, natural-language autocomplete in the agent input, and codebase relevance ranking. Defaults to the base model — pick a small/fast model here to keep these features snappy without affecting the agent's main reasoning.
settings-exec-profile-editor-next-command-model = Next Command model
settings-exec-profile-editor-next-command-model-desc = The model used to predict your next shell command (gray inline autosuggestion + zero-state suggestion after a block finishes). Latency-sensitive — pick the smallest/fastest BYOP model you have. Defaults to the base model.
settings-exec-profile-editor-computer-use-model = Computer use model
settings-exec-profile-editor-computer-use-model-desc = The model used when the agent takes control of your computer to interact with graphical applications through mouse movements, clicks, and keyboard input.
settings-exec-profile-editor-section-prompts = PROMPTS
settings-exec-profile-editor-prompts-desc = Each prompt can use its built-in version or a template file you put in { $dir }. The agent system prompt can also use a prompt configuration, which changes the built-in prompt section by section. A template can include the built-in templates and other files there (as custom/<path>). Files are read again on every use, so an edit applies to the next request; a file that can't be used falls back to the built-in prompt. Only the system prompt is replaced.
settings-exec-profile-editor-open-prompts-folder = Open prompts folder
settings-exec-profile-editor-prompt-builtin = Built-in
settings-exec-profile-editor-prompt-custom = Custom: { $path }
settings-exec-profile-editor-prompt-config = Configuration: { $name }
settings-exec-profile-editor-new-prompt-config = New configuration
settings-exec-profile-editor-edit-prompt-config = Edit configuration
prompt-config-editor-title = Prompt configuration
prompt-config-editor-name = Name
prompt-config-editor-name-placeholder = A name for this configuration
prompt-config-editor-name-desc = Saved as <name>.toml in { $dir }. The file holds only what you changed; everything else follows the default configuration.
prompt-config-editor-edit-file = Edit configuration file
prompt-config-editor-edit-file-tooltip = Open the saved file in the editor. Changes made there apply to the next request.
prompt-config-editor-load-error = This configuration file can't be used, and the default configuration is in effect: { $error }. Repair it with "Edit configuration file".
prompt-config-editor-sections = SECTIONS
prompt-config-editor-sections-desc = The system prompt is these sections joined in order. Switch one off to leave it out; click a name to edit it.
prompt-config-editor-chip-changed = Changed
prompt-config-editor-chip-added = Added
prompt-config-editor-order = Order
prompt-config-editor-order-invalid = Enter a whole number.
prompt-config-editor-order-desc = Sections are placed by ascending order number; the built-in ones are spaced so that a number in between puts a section between them.
prompt-config-editor-when = Included
prompt-config-editor-text-desc = The text is a template: {"{{ model_id }}"} and the other variables of the built-in sections can be used.
prompt-config-editor-reset-section = Reset to default
prompt-config-editor-remove-section = Remove section
prompt-config-editor-add-section-placeholder = Add a section: type a name (lowercase letters, digits, underscores) and press Enter
prompt-config-editor-when-always = Always
prompt-config-editor-when-full = Full prompt
prompt-config-editor-when-lean = Lean prompt
prompt-config-editor-when-parallel-tool-calls = Parallel tool calls
prompt-config-editor-when-serial-tool-calls = Serial tool calls
prompt-config-editor-when-persistence = Persistence
prompt-config-editor-when-response-channels = Response channels
prompt-config-editor-rules = MODEL RULES
prompt-config-editor-rules-desc = A rule gives traits to the models whose id contains one of its texts; the traits decide which sections a model gets. The first matching rule applies, yours before the built-in ones.
prompt-config-editor-builtin-rules = Built-in rules
prompt-config-editor-rule-patterns = Model id contains
prompt-config-editor-rule-patterns-placeholder = qwen, glm (empty matches every model)
prompt-config-editor-rule-any-model = Every model
prompt-config-editor-rule-api = API
prompt-config-editor-api-any = Any
prompt-config-editor-rule-tool-calls = Tool calls
prompt-config-editor-tool-calls-parallel = Parallel
prompt-config-editor-tool-calls-serial = Serial
prompt-config-editor-trait-persistence = Persistence
prompt-config-editor-trait-response-channels = Response channels
prompt-config-editor-trait-lean = Lean prompt
prompt-config-editor-add-rule = Add rule
settings-exec-profile-editor-prompt-unavailable = { $name } (not found)
settings-exec-profile-editor-prompt-agent = Agent system prompt
settings-exec-profile-editor-prompt-agent-desc = The system prompt of agent conversations. The built-in prompt is assembled from sections and adapts to the model.
settings-exec-profile-editor-prompt-title = Conversation title
settings-exec-profile-editor-prompt-title-desc = Names a new conversation from its first message.
settings-exec-profile-editor-prompt-suggestions = Prompt suggestions
settings-exec-profile-editor-prompt-suggestions-desc = Suggests asking the agent after a command finishes.
settings-exec-profile-editor-prompt-input-completion = Agent input completion
settings-exec-profile-editor-prompt-input-completion-desc = Completes what you type into the agent input.
settings-exec-profile-editor-prompt-relevant-files = Relevant files
settings-exec-profile-editor-prompt-relevant-files-desc = Picks the files relevant to a query.
settings-exec-profile-editor-prompt-workflow-metadata = Workflow autofill
settings-exec-profile-editor-prompt-workflow-metadata-desc = Fills in a workflow's title, description and arguments from its command.
settings-exec-profile-editor-prompt-next-command = Next command
settings-exec-profile-editor-prompt-next-command-desc = Predicts your next shell command.
settings-exec-profile-editor-apply-code-diffs = Apply code diffs
settings-exec-profile-editor-read-files = Read files
settings-exec-profile-editor-execute-commands = Execute commands
settings-exec-profile-editor-interact-running-commands = Interact with running commands
settings-exec-profile-editor-computer-use = Computer use
settings-exec-profile-editor-ask-questions = Ask questions
settings-exec-profile-editor-call-mcp-servers = Call MCP servers
settings-exec-profile-editor-call-web-tools = Call web tools
settings-exec-profile-editor-call-web-tools-desc = The agent may use web search when helpful for completing tasks.
settings-exec-profile-editor-directory-allowlist = Directory allowlist
settings-exec-profile-editor-directory-allowlist-desc = Give the agent file access to certain directories.
settings-exec-profile-editor-mcp-allowlist = MCP allow list
settings-exec-profile-editor-mcp-allowlist-desc = MCP servers that are allowed to be called by the ZapNG Agent.
settings-exec-profile-editor-mcp-denylist = MCP ask list
settings-exec-profile-editor-mcp-denylist-desc = MCP servers that the ZapNG Agent asks about before calling.

# ---- agent_assisted_environment_modal ----
settings-env-modal-add-repo = Add repo
settings-env-modal-cancel = Cancel
settings-env-modal-create-environment = Create environment
settings-env-modal-selected-repos = Selected repos
settings-env-modal-no-repos-selected = No repos selected yet
settings-env-modal-available-repos = Available indexed repos
settings-env-modal-loading = Loading locally indexed repos…
settings-env-modal-empty-no-indexed = No locally indexed repos found yet. Index a repo, then try again.
settings-env-modal-unavailable-build = Local repo selection is unavailable in this build.
settings-env-modal-all-selected = All locally indexed repos are already selected.
settings-env-modal-unknown-repo-name = (unknown)
settings-env-modal-not-git-repo = Selected folder is not a Git repository: { $path }
settings-env-modal-no-directory-selected = No directory selected
settings-env-modal-dialog-title = Select repos for your environment
settings-env-modal-dialog-description-indexed = Select locally indexed repos to provide context for the environment creation agent.
settings-env-modal-dialog-description-default = Select repos to provide context for the environment creation agent.

# ---- show_blocks_view ----
settings-show-blocks-page-title = Shared blocks
settings-show-blocks-unshare-menu-item = Unshare
settings-show-blocks-copy-link = Copy link
settings-show-blocks-deleting = Deleting...
settings-show-blocks-executed-on = Executed on: { $time }
settings-show-blocks-empty = You don't have any shared blocks yet.
settings-show-blocks-loading = Getting blocks...
settings-show-blocks-load-failed = Failed to load blocks. Please try again.
settings-show-blocks-link-copied = Link copied.
settings-show-blocks-unshare-success = Block was successfully unshared.
settings-show-blocks-unshare-failed = Failed to unshare block. Please try again.
settings-show-blocks-confirm-dialog-title = Unshare block
settings-show-blocks-confirm-dialog-text = Are you sure you want to unshare this block?

    It will no longer be accessible by link and will be permanently deleted from ZapNG servers.
settings-show-blocks-confirm-cancel = Cancel
settings-show-blocks-confirm-unshare = Unshare

# --- ANCHOR-SUB-APPEARANCE (agent-settings-appearance) ---
# 此锚点下放 settings_view/appearance_page.rs 剩余字符串(不含已完成的 Language widget)
# 命名前缀:settings-appearance-*

# Categories
settings-appearance-category-themes = Themes
settings-appearance-category-language = Language
settings-appearance-category-icon = Icon
settings-appearance-category-window = Window
settings-appearance-category-input = Input
settings-appearance-category-panes = Panes
settings-appearance-category-blocks = Blocks
settings-appearance-category-text = Text
settings-appearance-category-cursor = Cursor
settings-appearance-category-tabs = Tabs
settings-appearance-category-fullscreen-apps = Full-screen Apps

# Theme widget
settings-appearance-theme-create-custom = Create your own custom theme
settings-appearance-theme-mode-light = Light
settings-appearance-theme-mode-dark = Dark
settings-appearance-theme-mode-current = Current theme
settings-appearance-theme-sync-os-label = Sync with OS
settings-appearance-theme-sync-os-description = Automatically switch between light and dark themes when your system does.

# Custom App Icon widget
settings-appearance-custom-icon-label = Customize your app icon
settings-appearance-custom-icon-bundle-warning = Changing the app icon requires the app to be bundled.
settings-appearance-custom-icon-restart-warning = You may need to restart ZapNG for MacOS to apply the preferred icon style.
settings-appearance-show-dock-icon = Show ZapNG in Dock

# Window widgets
settings-appearance-window-custom-size-label = Open new windows with custom size
settings-appearance-window-columns-label = Columns
settings-appearance-window-rows-label = Rows
settings-appearance-window-opacity-label = Window Opacity:
settings-appearance-window-opacity-value = Window Opacity: { $value }
settings-appearance-window-opacity-graphics-warning = The selected graphics settings may not support rendering transparent windows.
settings-appearance-window-opacity-graphics-warning-hint = Try changing the settings for the graphics backend or integrated GPU in Features > System.
settings-appearance-window-blur-radius = Window Blur Radius: { $value }
settings-appearance-tools-panel-consistent-label = Tools panel visibility is consistent across tabs
settings-appearance-tools-panel-project-explorer-desc = Show the project explorer / file tree tab in the tools panel.
settings-appearance-tools-panel-conversations-desc = Show the agent conversation history tab in the tools panel.
settings-appearance-tools-panel-global-search-desc = Show the global file search tab in the tools panel.
settings-appearance-tools-panel-drive-desc = Show the ZapNG Drive tab in the tools panel.

# Input
settings-appearance-input-type-label = Input type
settings-appearance-input-type-warp = ZapNG
settings-appearance-input-type-shell = Shell (PS1)
settings-appearance-input-position-label = Input position
settings-appearance-input-mode-pinned-bottom = Pin to the bottom (ZapNG mode)
settings-appearance-input-mode-pinned-top = Pin to the top (Reverse mode)
settings-appearance-input-mode-waterfall = Start at the top (Classic mode)

# Panes
settings-appearance-pane-dim-inactive-label = Dim inactive panes
settings-appearance-pane-focus-follows-mouse-label = Focus follows mouse

# Blocks
settings-appearance-block-compact-label = Compact mode
settings-appearance-block-jump-bottom-label = Show Jump to Bottom of Block button
settings-appearance-block-show-dividers-label = Show block dividers

# Text / Fonts
settings-appearance-font-agent-label = Agent font
settings-appearance-font-match-terminal = Match terminal
settings-appearance-font-ui-label = UI font
settings-appearance-font-terminal-label = Terminal font
settings-appearance-font-terminal-fallback-label = Fallback fonts
settings-appearance-font-fallback-description = Characters the terminal font lacks, such as Chinese, Japanese or Korean, are drawn with the first font below that has them, before the system's own fallback. This applies to the terminal, the input and the agent's replies.
settings-appearance-font-ui-fallback-label = UI fallback fonts
settings-appearance-font-ui-fallback-description = Characters the UI font lacks, such as Chinese, Japanese or Korean, are drawn with the first font below that has them, before the system's own fallback. This applies to the interface text: menus, tabs, settings and the like.
settings-appearance-font-fallback-add = Add fallback font
settings-appearance-font-fallback-missing = Not installed
settings-appearance-font-view-all-system = View all available system fonts
settings-appearance-font-weight-label = Font weight
settings-appearance-font-default = { $font } (default)
settings-appearance-font-system-default = System font (default)
settings-appearance-font-weight-normal = Normal
settings-appearance-font-weight-bold = Bold
settings-appearance-font-size-label = Font size (px)
settings-appearance-font-line-height-label = Line height
settings-appearance-font-reset-default = Reset to default
settings-appearance-font-notebook-size-label = Notebook font size
settings-appearance-markdown-heading-scale-label = Markdown heading font scale
settings-appearance-markdown-heading-scale-description = Scale is relative to the monospace (terminal) font size. Actual size = monospace font size × scale
settings-appearance-markdown-heading-h1-label = H1 scale
settings-appearance-markdown-heading-h2-label = H2 scale
settings-appearance-markdown-heading-h3-label = H3 scale
settings-appearance-markdown-heading-h4-label = H4 scale
settings-appearance-markdown-heading-h5-label = H5 scale
settings-appearance-markdown-heading-h6-label = H6 scale
settings-appearance-font-thin-strokes-label = Use thin strokes
settings-appearance-font-thin-strokes-never = Never
settings-appearance-font-thin-strokes-low-dpi = On low-DPI displays
settings-appearance-font-thin-strokes-high-dpi = On high-DPI displays
settings-appearance-font-thin-strokes-always = Always
settings-appearance-font-min-contrast-label = Enforce minimum contrast
settings-appearance-font-min-contrast-always = Always
settings-appearance-font-min-contrast-named-only = Only for named colors
settings-appearance-font-min-contrast-never = Never
settings-appearance-font-ligatures-label = Show ligatures in terminal
settings-appearance-font-ligatures-perf-tooltip = Ligatures may reduce performance

# Cursor
settings-appearance-cursor-type-label = Cursor type
settings-appearance-cursor-disabled-vim = Cursor type is disabled in Vim mode
settings-appearance-cursor-blink-label = Blinking cursor

# Tabs
settings-appearance-tab-close-position-label = Tab close button position
settings-appearance-tab-close-position-right = Right
settings-appearance-tab-close-position-left = Left
settings-appearance-tab-show-indicators-label = Show tab indicators
settings-appearance-tab-confirm-quick-close-label = Ask before closing a tab on a quick click
settings-appearance-tab-confirm-quick-close-description = When a tab's close button is clicked less than { $ms } ms after the pointer reached it, the click may have been meant for the tab, so ZapNG asks before closing it.
settings-appearance-tab-show-code-review-label = Show code review button
settings-appearance-tab-preserve-active-color-label = Preserve active tab color for new tabs
settings-appearance-tab-vertical-layout-label = Use vertical tab layout
settings-appearance-tab-show-vertical-panel-in-restored-windows-label = Show vertical tabs panel in restored windows
settings-appearance-tab-show-vertical-panel-in-restored-windows-description = When enabled, reopening or restoring a window opens the vertical tabs panel even if it was closed when the window was last saved.
settings-appearance-tab-show-title-bar-search-bar-label = Show search bar in title bar
settings-appearance-tab-show-title-bar-search-bar-description = Show the "Search sessions, agents, files…" search bar in the middle of the title bar; click to open the command palette. Disable to leave the slot empty. Only applies to vertical tabs layout.
workspace-title-bar-search-placeholder = Search sessions, agents, files...
settings-appearance-tab-use-prompt-as-title-label = Use latest user prompt as conversation title in tab names
settings-appearance-tab-use-prompt-as-title-description = Show the latest user prompt instead of the generated conversation title for built-in AI and third-party agent sessions in vertical tabs.
settings-appearance-tab-toolbar-layout-label = Header toolbar layout
settings-appearance-tab-directory-colors-label = Directory tab colors
settings-appearance-tab-directory-colors-description = Automatically color tabs based on the directory or repo you're working in.
settings-appearance-tab-directory-color-default-tooltip = Default (no color)
settings-appearance-zen-mode-label = Show the tab bar
settings-appearance-zen-decoration-always = Always
settings-appearance-zen-decoration-windowed = When windowed
settings-appearance-zen-decoration-on-hover = Only on hover

# Full-screen apps
settings-appearance-alt-screen-padding-label = Use custom padding in alt-screen
settings-appearance-alt-screen-uniform-padding-label = Uniform padding (px)

# Zoom
settings-appearance-zoom-label = Zoom
settings-appearance-zoom-secondary = Adjusts the default zoom level across all windows

# --- ANCHOR-SUB-ENVIRONMENTS (agent-settings-environments) ---
settings-environments-page-title = Environments
settings-environments-page-description = Environments define where your ambient agents run. Set one up in minutes via GitHub (recommended), ZapNG-assisted setup, or manual configuration.
settings-environments-search-placeholder = Search environments...
settings-environments-no-matches = No environments match your search.
settings-environments-section-personal = Personal
settings-environments-section-team-default = Provided by ZapNG and this device
settings-environments-section-team-named = Shared by ZapNG and { $team }
settings-environments-env-id-prefix = Env ID: { $id }
settings-environments-detail-image = Image: { $image }
settings-environments-detail-repos = Repos: { $repos }
settings-environments-detail-setup-commands = Setup commands: { $commands }
settings-environments-last-edited = Last edited: { $time }
settings-environments-last-used = Last used: { $time }
settings-environments-last-used-never = Last used: never
settings-environments-view-my-runs = View my runs
settings-environments-tooltip-share = Share
settings-environments-tooltip-edit = Edit
settings-environments-empty-header = You haven’t set up any environments yet.
settings-environments-empty-subheader = Choose how you’d like to set up your environment:
settings-environments-empty-quick-setup-title = Quick setup
settings-environments-empty-suggested-badge = Suggested
settings-environments-empty-quick-setup-subtitle = Select the GitHub repositories you’d like to work with and we’ll suggest a base image and config
settings-environments-empty-use-agent-title = Use the agent
settings-environments-empty-use-agent-subtitle = Choose a locally set up project and we’ll help you set up an environment based on it
settings-environments-button-loading = Loading...
settings-environments-button-retry = Retry
settings-environments-button-authorize = Authorize
settings-environments-button-get-started = Get started
settings-environments-button-launch-agent = Launch agent
settings-environments-toast-update-success = Successfully updated environment
settings-environments-toast-create-success = Successfully created environment
settings-environments-toast-delete-success = Environment deleted successfully
settings-environments-toast-share-success = Successfully shared environment
settings-environments-toast-share-failure = Failed to share environment with team
settings-environments-toast-create-not-logged-in = Unable to create environment: not logged in.
settings-environments-toast-save-not-found = Unable to save: environment no longer exists.
settings-environments-toast-share-no-team = Unable to share environment: you are not currently on a team.
settings-environments-toast-share-not-synced = Unable to share environment: environment is not yet synced.
settings-update-environment-name-placeholder = Environment name
settings-update-environment-docker-image-placeholder = e.g. python:3.11, node:20-alpine
settings-update-environment-repos-placeholder-authed = Enter repos (owner/repo format)
settings-update-environment-repos-placeholder-unauthenticated = Paste repo URL(s)
settings-update-environment-setup-command-placeholder = e.g. cd my-repo && pip install -r requirements.txt
settings-update-environment-description-placeholder = e.g., this environment is for all front end focused agents

# --- ANCHOR-SUB-AGENT-PROVIDERS (agent-settings-agent-providers) ---
# 此锚点下放 settings_view/agent_providers_widget.rs 字符串
# 命名前缀:settings-agent-providers-*
settings-agent-providers-title = Agent providers
settings-agent-providers-description = Configure custom Agent providers across multiple protocols — OpenAI-compatible (DeepSeek, Zhipu GLM, Moonshot, DashScope, SiliconFlow, OpenRouter, etc.), Anthropic, Gemini, and local Ollama. You can add models manually (display name + model ID mapping) or sync them from the API. Provider metadata is stored in the local zap-ng.toml; API keys are stored securely in the system keychain.
settings-agent-providers-empty = No providers configured yet. Click [+ Add provider] in the top-right to add one.
settings-agent-providers-add-button = + Add provider
settings-agent-providers-search-placeholder = Search providers…
settings-agent-providers-quick-add-title = Quick add
settings-agent-providers-refresh-catalog = Refresh catalog
settings-agent-providers-loading-catalog = Loading models.dev catalog… (the first load may take a few seconds)
settings-agent-providers-catalog-empty = models.dev catalog is empty. Click [Refresh catalog] to retry.
settings-agent-providers-catalog-load-failed = Failed to load models.dev catalog. Click [Refresh catalog] to retry.
settings-agent-providers-catalog-download = Download
settings-agent-providers-catalog-builtin = Showing the catalog built into ZapNG ({ $date }).
settings-agent-providers-catalog-saved = Showing the catalog downloaded on { $date }.
settings-agent-providers-catalog-download-off = Downloading the catalog is off.
settings-agent-providers-catalog-download-failed = The catalog could not be downloaded.
settings-agent-providers-no-match = No match for "{ $query }"
settings-agent-providers-collapse = Collapse ▲
settings-agent-providers-expand-remaining = Expand remaining { $count } ▼
settings-agent-providers-row-missing = (no editors bound for this provider yet: { $id })
settings-agent-providers-field-name = Name
settings-agent-providers-field-base-url = Base URL
settings-agent-providers-field-api-key = API Key
settings-agent-providers-field-api-type = API Type
settings-agent-providers-api-type-hint = (genai uses this to bind the adapter explicitly, avoiding misdetection by model name. If Base URL is empty, the default will be used: { $url })
settings-agent-providers-name-placeholder = Custom provider name (e.g. DeepSeek, local Ollama)
settings-agent-providers-api-key-placeholder = sk-... (optional, leave empty for local providers like ollama)
settings-agent-providers-models-label = Models ({ $count })
settings-agent-providers-models-label-with-hidden = Models ({ $count }, { $hidden } hidden from the picker)
settings-agent-providers-model-filter-placeholder = Filter models by name or ID…
settings-agent-providers-models-show-matching = Show matching ({ $count })
settings-agent-providers-models-hide-matching = Hide matching ({ $count })
settings-agent-providers-models-no-match = No model matches "{ $query }"
settings-agent-providers-hidden-models-expand = ▸ Hidden from the picker ({ $count })
settings-agent-providers-hidden-models-collapse = ▾ Hidden from the picker ({ $count })
settings-agent-providers-models-empty-hint = No models configured yet. Click [+ Add model] to add manually, or [Fetch from API] to fetch automatically.
settings-agent-providers-models-header-name = Display name
settings-agent-providers-models-header-id = Model ID
settings-agent-providers-models-header-context = Context (tok)
settings-agent-providers-models-header-output = Output (tok)
settings-agent-providers-model-name-placeholder = Display name (e.g. DS-V3 General)
settings-agent-providers-model-id-placeholder = Model ID (the `model` field sent to the API, e.g. deepseek-chat)
settings-agent-providers-model-context-placeholder = Context (tokens)
settings-agent-providers-model-output-placeholder = Output (tokens)
settings-agent-providers-add-model = + Add model
settings-agent-providers-fetch-from-api = Sync from API
settings-agent-providers-clear-models = Clear models
settings-agent-providers-api-listed-no-models = The API listed no models. Check the base URL.
settings-agent-providers-fetch-models-failed = Couldn't get the model list. Check the base URL and API key.
settings-agent-providers-sync-models-dev = Sync from models.dev
settings-agent-providers-remove = Remove
settings-agent-providers-disable = Disable
settings-agent-providers-enable = Enable
settings-agent-providers-disabled-note = Disabled: its models are hidden from the model picker. Settings and API key are kept.
settings-agent-providers-save = Save
settings-agent-providers-saved-toast = Saved

# ---- AI page (settings_view/ai_page.rs) ----
settings-ai-title = AI
settings-ai-active-ai = Active AI
settings-ai-input-autodetection = terminal command autodetection in agent input
settings-ai-input-autodetection-legacy = natural language detection
settings-ai-next-command-description = Let AI suggest the next command to run based on your command history, outputs, and common workflows.
settings-ai-prompt-suggestions-description = Let AI suggest natural language prompts, as inline banners in the input, based on recent commands and their outputs.
settings-ai-suggested-code-banners-description = Let AI suggest code diffs and queries as inline banners in the blocklist, based on recent commands and their outputs.
settings-ai-natural-language-autosuggestions = Let AI suggest natural language autosuggestions, based on recent commands and their outputs.
settings-ai-git-operations-autogen-description = Let AI generate commit messages and pull request titles and descriptions.

# =============================================================================
# SECTION: ai (Owner: agent-ai)
# Files: app/src/ai/**, app/src/ai_assistant/**
# =============================================================================

# (placeholder — to be filled by agent-ai)

# =============================================================================
# SECTION: command-palette (Owner: agent-cmdpal)
# Files: app/src/command_palette.rs, app/src/palette/**
# =============================================================================

# (placeholder)

# =============================================================================
# SECTION: drive (Owner: agent-drive)
# Files: app/src/drive/**
# =============================================================================

# (placeholder)

# =============================================================================
# SECTION: workspace (Owner: agent-workspace)
# Files: app/src/workspace/**, app/src/workspaces/**
# =============================================================================

# (placeholder)

# =============================================================================
# SECTION: modal (Owner: agent-modal)
# Files: app/src/modal/**, app/src/prompt/**, app/src/quit_warning/**
# =============================================================================

# (placeholder)

# =============================================================================
# SECTION: auth (Owner: agent-auth)
# Files: app/src/auth/**
# =============================================================================

# (placeholder)

# =============================================================================
# SECTION: banner (Owner: agent-banner)
# Files: app/src/banner/**
# =============================================================================

banner-dont-show-again = Don't show me again

# =============================================================================
# SECTION: quit-warning (Owner: agent-quit-warning)
# Files: app/src/quit_warning/mod.rs
# =============================================================================

# ---- Dialog titles ----
quit-warning-title-pane = Close pane?
quit-warning-title-tab-singular = Close tab?
quit-warning-title-tab-plural = Close tabs?
quit-warning-title-window = Close window?
quit-warning-title-app = Quit ZapNG?
quit-warning-title-editor-tab = Save changes?

# ---- Buttons ----
quit-warning-button-confirm-close = Yes, close
quit-warning-button-confirm-quit = Yes, quit
quit-warning-button-save = Save
quit-warning-button-discard = Don't Save
quit-warning-button-show-processes = Show running processes
quit-warning-button-cancel = Cancel

# ---- Warning body lines ----
# Suffix appended to each warning line, indicating the scope.
quit-warning-suffix-tab = { " " }in this tab.
quit-warning-suffix-window = { " " }in this window.
quit-warning-suffix-pane = { " " }in this pane.
quit-warning-suffix-default = .

# Process info: "{count} process(es) running" with optional window/tab qualifier.
quit-warning-processes-running = You have { $count } { $count ->
        [one] process
       *[other] processes
    } running
quit-warning-processes-in-windows = { " " }in { $count } windows
quit-warning-processes-in-tabs = { " " }in { $count } tabs

# Shared sessions line.
quit-warning-shared-sessions = You are sharing { $count } { $count ->
        [one] session
       *[other] sessions
    }

# Unsaved code changes (generic scope).
quit-warning-unsaved-changes = You have unsaved file changes

# Unsaved code changes for a specific editor tab.
quit-warning-unsaved-editor-tab = Do you want to save the changes you made to { $file }? Your changes will be discarded if you don't save them.
quit-warning-unsaved-editor-tab-fallback-name = this file

# --- ANCHOR-SUB-RULES-PAGE (agent-rules-page) ---
# Manage Rules 页面(ZapNG Drive 中的 AI Fact Collection)。
rules-collection-name = Rules

# --- ANCHOR-SUB-KEYBINDING-DESC (agent-keybinding-descriptions) ---
# Description 文案 for keyboard binding entries shown in the Settings >
# Keyboard Shortcuts page and the command palette. Each key corresponds to
# a binding registered via `EditableBinding::new(name, description, action)`
# or `BindingDescription::new("…")`. The binding `name` (e.g.
# `workspace:open_settings_file`) is **not** translated — it is a protocol
# field used to persist user-customised shortcuts.

# Tabs / sessions
keybinding-desc-workspace-cycle-next-session = Switch to next tab
keybinding-desc-workspace-cycle-prev-session = Switch to previous tab
keybinding-desc-workspace-add-window = Create New Window
keybinding-desc-workspace-new-file = New File
keybinding-desc-workspace-zoom-in = Zoom In
keybinding-desc-workspace-zoom-out = Zoom Out
keybinding-desc-workspace-reset-zoom = Reset Zoom
keybinding-desc-workspace-increase-font-size = Increase font size
keybinding-desc-workspace-decrease-font-size = Decrease font size
keybinding-desc-workspace-reset-font-size = Reset font size to default
keybinding-desc-workspace-increase-zoom = Increase zoom level
keybinding-desc-workspace-decrease-zoom = Decrease zoom level
keybinding-desc-workspace-reset-zoom-level = Reset zoom level to default
keybinding-desc-workspace-save-launch-config = Save new launch configuration

# Project Explorer / panels
keybinding-desc-workspace-toggle-project-explorer = Toggle project explorer
keybinding-desc-workspace-toggle-project-explorer-menu = Project Explorer
keybinding-desc-workspace-show-theme-chooser = Open theme picker
keybinding-desc-workspace-toggle-tab-configs-menu = Open tab configs menu

# Switch to N-th tab
keybinding-desc-workspace-activate-1st-tab = Switch to 1st tab
keybinding-desc-workspace-activate-2nd-tab = Switch to 2nd tab
keybinding-desc-workspace-activate-3rd-tab = Switch to 3rd tab
keybinding-desc-workspace-activate-4th-tab = Switch to 4th tab
keybinding-desc-workspace-activate-5th-tab = Switch to 5th tab
keybinding-desc-workspace-activate-6th-tab = Switch to 6th tab
keybinding-desc-workspace-activate-7th-tab = Switch to 7th tab
keybinding-desc-workspace-activate-8th-tab = Switch to 8th tab
keybinding-desc-workspace-activate-last-tab = Switch to last tab
keybinding-desc-workspace-activate-prev-tab = Activate previous tab
keybinding-desc-workspace-activate-next-tab = Activate next tab

# Pane navigation
keybinding-desc-pane-group-navigate-prev = Activate previous pane
keybinding-desc-pane-group-navigate-next = Activate next pane

# Mouse / Notebooks / Workflows / Folders
keybinding-desc-workspace-create-personal-notebook = Create a new personal notebook
keybinding-desc-workspace-create-personal-notebook-menu = New Personal Notebook
keybinding-desc-workspace-create-personal-workflow = Create a new personal workflow
keybinding-desc-workspace-create-personal-workflow-menu = New Personal Workflow
keybinding-desc-workspace-create-personal-folder = Create a new personal folder
keybinding-desc-workspace-create-personal-folder-menu = New Personal Folder

# New tab variants
keybinding-desc-workspace-new-tab = Create new tab
keybinding-desc-workspace-new-terminal-tab = New Terminal Tab
keybinding-desc-workspace-new-agent-tab = New Agent Tab
new-session-create-new-tab = Create New Tab
new-session-create-new-window = Create New Window
new-session-split-pane-down = Split Pane Down
new-session-split-pane-right = Split Pane Right
new-session-split-pane-up = Split Pane Up
new-session-split-pane-left = Split Pane Left
new-session-create-new-tab-with-shell = Create New Tab: { $shell }
new-session-create-new-window-with-shell = Create New Window: { $shell }
new-session-split-pane-with-shell = Split Pane { $direction }: { $shell }
new-session-direction-down = Down
new-session-direction-right = Right
new-session-direction-up = Up
new-session-direction-left = Left

# Left / right panel toggles
keybinding-desc-workspace-toggle-left-panel = Open Left Panel
keybinding-desc-workspace-toggle-right-panel = Toggle code review
keybinding-desc-workspace-toggle-right-panel-menu = Toggle Code Review
keybinding-desc-workspace-toggle-vertical-tabs = Toggle vertical tabs panel
keybinding-desc-workspace-toggle-vertical-tabs-menu = Toggle Vertical Tabs Panel
keybinding-desc-workspace-left-panel-agent-conversations = Left Panel: Agent conversations
keybinding-desc-workspace-left-panel-project-explorer = Left Panel: Project explorer
keybinding-desc-workspace-left-panel-global-search = Left Panel: Global search
keybinding-desc-workspace-toggle-hidden-files = Toggle hidden files in Project Explorer
keybinding-desc-workspace-left-panel-warp-drive = Left Panel: ZapNG Drive
keybinding-desc-workspace-left-panel-ssh-manager = Left Panel: SSH Profiles
workspace-left-panel-port-forwards = Port forwarding
keybinding-desc-workspace-left-panel-skill-manager = Left Panel: Skill Manager
keybinding-desc-workspace-open-global-search = Open global search
keybinding-desc-workspace-open-global-search-menu = Global Search
keybinding-desc-workspace-toggle-warp-drive = Toggle ZapNG Drive
keybinding-desc-workspace-toggle-warp-drive-menu = ZapNG Drive
keybinding-desc-workspace-toggle-conversation-list-view = Toggle Agent conversation list view
keybinding-desc-workspace-toggle-conversation-list-view-menu = Agent conversation list view
keybinding-desc-workspace-close-panel = Close focused panel

# Command palette / navigation
keybinding-desc-workspace-toggle-command-palette = Toggle command palette
keybinding-desc-workspace-toggle-command-palette-menu = Command Palette
keybinding-desc-workspace-toggle-navigation-palette = Toggle navigation palette
keybinding-desc-workspace-toggle-navigation-palette-menu = Navigation Palette
keybinding-desc-workspace-toggle-launch-config-palette = Launch configuration palette
keybinding-desc-workspace-toggle-files-palette = Toggle Files Palette
keybinding-desc-workspace-search-drive = Search ZapNG Drive
keybinding-desc-workspace-move-tab-left = Move tab left
keybinding-desc-workspace-move-tab-up = move tab up
keybinding-desc-workspace-move-tab-right = Move tab right
keybinding-desc-workspace-move-tab-down = move tab down

# Keybindings settings
keybinding-desc-workspace-toggle-keybindings-page = Toggle keyboard shortcuts
keybinding-desc-workspace-show-keybinding-settings = Open keybindings editor
keybinding-desc-workspace-toggle-block-snackbar = Toggle sticky command header

# Window / tab close
keybinding-desc-workspace-rename-active-tab = Rename the current tab
keybinding-desc-workspace-rename-active-pane = Rename the current pane
keybinding-desc-workspace-terminate-app = Quit ZapNG
keybinding-desc-workspace-close-window = Close Window
keybinding-desc-workspace-close-active-tab = Close the current tab
keybinding-desc-workspace-close-other-tabs = Close other tabs
keybinding-desc-workspace-close-tabs-right = Close tabs to the right
keybinding-desc-workspace-close-tabs-below = close tabs below

# Notifications
keybinding-desc-workspace-toggle-notifications-on = Turn notifications on
keybinding-desc-workspace-toggle-notifications-off = Turn notifications off

# Updates / changelog
keybinding-desc-workspace-update-and-relaunch = Install update and relaunch
keybinding-desc-workspace-check-for-updates = Check for updates
keybinding-desc-workspace-view-changelog = View latest changelog

# Resource center / Drive export / CLI
keybinding-desc-workspace-toggle-resource-center = Toggle resource center
keybinding-desc-workspace-export-all-warp-drive-objects = Export all ZapNG Drive objects
keybinding-desc-workspace-install-cli = Install the ZapNG CLI globally for use outside of ZapNG
keybinding-desc-workspace-uninstall-cli = Undo the global ZapNG CLI installation (it will still work within ZapNG)
keybinding-desc-workspace-install-control-cli = Install ZapNG control CLI globally for use outside of ZapNG
keybinding-desc-workspace-uninstall-control-cli = Undo global ZapNG control CLI installation (zapngctrl will still work within ZapNG)
control-cli-installed-toast = Installed the ZapNG control CLI globally. You can now run '{ $command }' from any terminal outside of ZapNG.
control-cli-install-failed = Failed to install the ZapNG control command
control-cli-uninstalled-toast = Removed the global ZapNG control CLI installation — it still works inside ZapNG.
control-cli-uninstall-failed = Failed to uninstall the ZapNG control command
settings-scripting-control-cli-title = ZapNG control CLI command
settings-scripting-control-cli-description = Install the { $command } command to script ZapNG from your terminal.

# AI assistant / agents
keybinding-desc-workspace-toggle-ai-assistant = Toggle ZapNG AI

# Env vars / prompts
keybinding-desc-workspace-create-personal-env-vars = Create new personal environment variables
keybinding-desc-workspace-create-personal-env-vars-menu = New Personal Environment Variables
keybinding-desc-workspace-create-personal-ai-prompt = Create a new personal prompt
keybinding-desc-workspace-create-personal-ai-prompt-menu = New Personal Prompt

# Focus / import
keybinding-desc-workspace-shift-focus-left = Switch Focus to Left Panel
keybinding-desc-workspace-shift-focus-right = Switch Focus to Right Panel
keybinding-desc-workspace-import-to-personal-drive = Import To Personal Drive

# Drive / repository / AI rules / MCP
keybinding-desc-workspace-open-repository = Open repository
keybinding-desc-workspace-open-repository-menu = Open Repository
keybinding-desc-workspace-open-ai-fact-collection = Open AI Rules
keybinding-desc-workspace-open-mcp-servers = Open MCP Servers
keybinding-desc-workspace-jump-to-latest-toast = Jump to latest agent task
keybinding-desc-workspace-toggle-notification-mailbox = Toggle notification mailbox

# Settings pages
keybinding-desc-workspace-show-settings = Open Settings
keybinding-desc-workspace-show-settings-menu = Settings
# ZapNG: keybinding-desc-workspace-show-settings-account removed alongside the
# Account settings page.
keybinding-desc-workspace-show-settings-appearance = Open Settings: Appearance
keybinding-desc-workspace-show-settings-appearance-menu = Appearance...
keybinding-desc-workspace-show-settings-features = Open Settings: Features
keybinding-desc-workspace-show-settings-keyboard-shortcuts = Open Settings: Keyboard Shortcuts
keybinding-desc-workspace-show-settings-keyboard-shortcuts-menu = Configure Keyboard Shortcuts...
keybinding-desc-workspace-show-settings-about = Open Settings: About
keybinding-desc-workspace-show-settings-about-menu = About ZapNG
keybinding-desc-workspace-show-settings-warpify = Open Settings: Warpify
keybinding-desc-workspace-show-settings-warpify-menu = Configure Warpify...
keybinding-desc-workspace-show-settings-privacy = Open Settings: Privacy
keybinding-desc-workspace-show-settings-ai = Open Settings: AI
keybinding-desc-workspace-show-settings-code = Open Settings: Code
keybinding-desc-workspace-show-settings-mcp-servers = Open Settings: MCP Servers
keybinding-desc-workspace-open-settings-file = Open settings file

# Overflow menu / external links
keybinding-desc-workspace-link-to-user-docs = View user docs (opens external link)
keybinding-desc-workspace-send-feedback = Send feedback (opens external link)
keybinding-desc-workspace-view-logs = View ZapNG logs
keybinding-desc-workspace-open-byop-request-inspector = Open BYOP request inspector

# Input / terminal / project bindings (registered outside workspace/mod.rs)
keybinding-desc-input-edit-prompt = Edit Prompt
keybinding-desc-terminal-attach-block-as-context = Attach Selected Block as Agent Context
keybinding-desc-terminal-attach-text-as-context = Attach Selected Text as Agent Context
keybinding-desc-terminal-attach-as-context-menu = Attach Selection as Agent Context
keybinding-desc-terminal-attach-file = Attach File to Agent Conversation
keybinding-desc-workspace-add-current-folder = Add current folder as project

# Workspace debug / crash / heap profile bindings
keybinding-desc-workspace-crash-macos = Crash the app (for testing local crash reporting)
keybinding-desc-workspace-crash-other = Crash the app (for testing local crash reporting)
keybinding-desc-workspace-log-review-comment-send-status = [Debug] Log review comment send status for active tab
keybinding-desc-workspace-panic = Trigger a panic (for testing local panic logging)
keybinding-desc-workspace-open-view-tree-debugger = Open view tree debugger
keybinding-desc-workspace-view-first-time-user-experience = [Debug] View first-time user experience
keybinding-desc-workspace-undismiss-aws-login-banner = [Debug] Un-dismiss AWS login banner
keybinding-desc-workspace-install-opencode-warp-plugin = [Debug] Install OpenCode Warp plugin
keybinding-desc-workspace-use-local-opencode-warp-plugin = [Debug] Use local OpenCode Warp plugin (testing only)
keybinding-desc-workspace-open-session-config-modal = [Debug] Open Session Config Modal
keybinding-desc-workspace-start-hoa-onboarding-flow = [Debug] Start HOA Onboarding Flow
keybinding-desc-workspace-open-feature-intro-modal = [Debug] Open Feature Intro Modal
keybinding-desc-workspace-reset-feature-intro-modal-state = [Debug] Reset Feature Intro Modal State
keybinding-desc-workspace-sample-process = Sample Process
keybinding-desc-workspace-dump-heap-profile = Write heap profile to disk
heap-profile-write-success = Wrote heap profile to { $path }
heap-profile-write-failed = Failed to write heap profile: { $error }
heap-profile-show-in-file-explorer = Show in file explorer

# Terminal input bindings
keybinding-desc-input-clear-screen = Clear screen
keybinding-desc-input-toggle-classic-completions = (Experimental) Toggle classic completions mode
keybinding-desc-input-command-search = Command Search
keybinding-desc-input-history-search = History Search
keybinding-desc-input-open-completions-menu = Open completions menu
keybinding-desc-input-external-file-search = External File Search
keybinding-desc-input-external-directory-search = External Directory Search
keybinding-desc-input-workflows = Workflows
keybinding-desc-input-open-ai-command-suggestions = Open AI Command Suggestions
keybinding-desc-input-new-agent-conversation = New agent conversation
keybinding-desc-input-trigger-auto-detection = Trigger Auto Detection
keybinding-desc-input-clear-and-reset-ai-context-menu-query = Clear and reset AI context menu query

# Terminal view bindings
keybinding-desc-terminal-toggle-cli-agent-rich-input = Toggle CLI Agent Rich Input
keybinding-desc-terminal-warpify-subshell = Warpify subshell
keybinding-desc-terminal-accept-prompt-suggestion = Accept Prompt Suggestion
keybinding-desc-terminal-cancel-process = Cancel active process
keybinding-desc-terminal-focus-input = Focus terminal input
keybinding-desc-terminal-paste = Paste
keybinding-desc-terminal-copy = Copy
keybinding-desc-terminal-reinput-commands = Reinput selected commands
keybinding-desc-terminal-reinput-commands-sudo = Reinput selected commands as root
keybinding-desc-terminal-find = Find in Terminal
keybinding-desc-terminal-select-bookmark-up = Select the closest bookmark up
keybinding-desc-terminal-select-bookmark-down = Select the closest bookmark down
keybinding-desc-terminal-jump-to-latest-agent-message = Jump to latest agent message
keybinding-desc-terminal-open-block-context-menu = Open block context menu
keybinding-desc-terminal-toggle-workflows-modal = Toggle workflows modal
keybinding-desc-terminal-copy-git-branch = Copy git branch
keybinding-desc-terminal-clear-blocks = Clear Blocks
keybinding-desc-terminal-cursor-word-left = Move cursor one word to the left within an executing command
keybinding-desc-terminal-cursor-word-right = Move cursor one word to the right within an executing command
keybinding-desc-terminal-cursor-home = Move cursor home within an executing command
keybinding-desc-terminal-cursor-end = Move cursor end within an executing command
keybinding-desc-terminal-delete-word-left = Delete word left within an executing command
keybinding-desc-terminal-delete-line-start = Delete to line start within an executing command
keybinding-desc-terminal-delete-line-end = Delete to line end within an executing command
keybinding-desc-terminal-backward-tabulation = Backward tabulation within an executing command
keybinding-desc-terminal-select-previous-block = Select previous block
keybinding-desc-terminal-select-next-block = Select next block
keybinding-desc-terminal-bookmark-selected-block = Bookmark selected block
keybinding-desc-terminal-find-within-selected-block = Find within selected block
keybinding-desc-terminal-copy-command-and-output = Copy command and output
keybinding-desc-terminal-copy-command-output = Copy command output
keybinding-desc-terminal-copy-command = Copy command
keybinding-desc-terminal-scroll-up-one-line = Scroll terminal output up one line
keybinding-desc-terminal-scroll-down-one-line = Scroll terminal output down one line
keybinding-desc-terminal-scroll-up-one-page = Scroll terminal output up one page
keybinding-desc-terminal-scroll-down-one-page = Scroll terminal output down one page
keybinding-desc-terminal-scroll-to-top-of-block = Scroll to top of selected block
keybinding-desc-terminal-scroll-to-bottom-of-block = Scroll to bottom of selected block
keybinding-desc-terminal-select-all-blocks = Select all blocks
keybinding-desc-terminal-expand-blocks-above = Expand selected blocks above
keybinding-desc-terminal-expand-blocks-below = Expand selected blocks below
keybinding-desc-terminal-insert-command-correction = Insert Command Correction
keybinding-desc-terminal-onboarding-warp-input-project = [Debug] Onboarding Callout: WarpInput - Project
keybinding-desc-terminal-onboarding-warp-input-no-project = [Debug] Onboarding Callout: WarpInput - No Project
keybinding-desc-terminal-onboarding-modality-project = [Debug] Onboarding Callout: Modality - Project
keybinding-desc-terminal-onboarding-modality-no-project = [Debug] Onboarding Callout: Modality - No Project
keybinding-desc-terminal-onboarding-modality-terminal = [Debug] Onboarding Callout: Modality - Terminal
keybinding-desc-terminal-import-external-settings = Import External Settings
keybinding-desc-terminal-toggle-block-filter = Toggle block filter on selected or last block
keybinding-desc-terminal-toggle-sticky-command-header = Toggle Sticky Command Header in Active Pane
keybinding-desc-terminal-toggle-autoexecute-mode = Toggle Auto-execute Mode
keybinding-desc-terminal-toggle-queue-next-prompt = Toggle Queue Next Prompt

# Pane group bindings
keybinding-desc-pane-group-close-current-session = Close Current Session
keybinding-desc-pane-group-split-left = Split pane left
keybinding-desc-pane-group-split-up = Split pane up
keybinding-desc-pane-group-split-down = Split pane down
keybinding-desc-pane-group-split-right = Split pane right
keybinding-desc-pane-group-switch-left = Switch panes left
keybinding-desc-pane-group-switch-right = Switch panes right
keybinding-desc-pane-group-switch-up = Switch panes up
keybinding-desc-pane-group-switch-down = Switch panes down
keybinding-desc-pane-group-resize-left = Resize pane > Move divider left
keybinding-desc-pane-group-resize-right = Resize pane > Move divider right
keybinding-desc-pane-group-resize-up = Resize pane > Move divider up
keybinding-desc-pane-group-resize-down = Resize pane > Move divider down
keybinding-desc-pane-group-toggle-maximize = Toggle Maximize Active Pane

# Root view bindings
keybinding-desc-root-view-toggle-fullscreen = Toggle fullscreen
keybinding-desc-root-view-enter-onboarding-state = [Debug] Enter Onboarding State

# Workflow view bindings
keybinding-desc-workflow-view-save = Save workflow
keybinding-desc-workflow-view-close = Close

# Editor view binding desc (shared by editor/view/mod.rs, code/editor/view/actions.rs, notebooks/editor/view.rs)
keybinding-desc-editor-copy = Copy
keybinding-desc-editor-cut = Cut
keybinding-desc-editor-paste = Paste
keybinding-desc-editor-undo = Undo
keybinding-desc-editor-redo = Redo
keybinding-desc-editor-select-left-by-word = Select one word to the left
keybinding-desc-editor-select-right-by-word = Select one word to the right
keybinding-desc-editor-select-left = Select one character to the left
keybinding-desc-editor-select-right = Select one character to the right
keybinding-desc-editor-select-up = Select up
keybinding-desc-editor-select-down = Select down
keybinding-desc-editor-select-all = Select all
keybinding-desc-editor-select-to-line-start = Select to start of line
keybinding-desc-editor-select-to-line-end = Select to end of line
keybinding-desc-editor-select-to-line-start-cap = Select To Line Start
keybinding-desc-editor-select-to-line-end-cap = Select To Line End
keybinding-desc-editor-clear-and-copy-lines = Copy and clear selected lines
keybinding-desc-editor-add-next-occurrence = Add selection for next occurrence
keybinding-desc-editor-up = Move cursor up
keybinding-desc-editor-down = Move cursor down
keybinding-desc-editor-left = Move cursor left
keybinding-desc-editor-right = Move cursor right
keybinding-desc-editor-move-to-line-start = Move to start of line
keybinding-desc-editor-move-to-line-end = Move to end of line
keybinding-desc-editor-move-to-line-start-short = Move to line start
keybinding-desc-editor-move-to-line-end-short = Move to line end
keybinding-desc-editor-home = Home
keybinding-desc-editor-end = End
keybinding-desc-editor-cmd-down = Move cursor to the bottom
keybinding-desc-editor-cmd-up = Move cursor to the top
keybinding-desc-editor-move-to-and-select-buffer-start = Select and move to the top
keybinding-desc-editor-move-to-and-select-buffer-end = Select and move to the bottom
keybinding-desc-editor-move-forward-one-word = Move forward one word
keybinding-desc-editor-move-backward-one-word = Move backward one word
keybinding-desc-editor-move-forward-one-word-cap = Move Forward One Word
keybinding-desc-editor-move-backward-one-word-cap = Move Backward One Word
keybinding-desc-editor-move-to-paragraph-start = Move to the start of the paragraph
keybinding-desc-editor-move-to-paragraph-end = Move to the end of the paragraph
keybinding-desc-editor-move-to-paragraph-start-short = Move to start of paragraph
keybinding-desc-editor-move-to-paragraph-end-short = Move to end of paragraph
keybinding-desc-editor-move-to-buffer-start = Move to the start of the buffer
keybinding-desc-editor-move-to-buffer-end = Move to the end of the buffer
keybinding-desc-editor-cursor-at-buffer-start = Cursor at buffer start
keybinding-desc-editor-cursor-at-buffer-end = Cursor at buffer end
keybinding-desc-editor-backspace = Remove the previous character
keybinding-desc-editor-cut-word-left = Cut word left
keybinding-desc-editor-cut-word-right = Cut word right
keybinding-desc-editor-delete-word-left = Delete word left
keybinding-desc-editor-delete-word-right = Delete word right
keybinding-desc-editor-cut-all-left = Cut all left
keybinding-desc-editor-cut-all-right = Cut all right
keybinding-desc-editor-delete-all-left = Delete all left
keybinding-desc-editor-delete-all-right = Delete all right
keybinding-desc-editor-delete = Delete
keybinding-desc-editor-clear-lines = Clear selected lines
keybinding-desc-editor-insert-newline = Insert newline
keybinding-desc-editor-fold = Fold
keybinding-desc-editor-unfold = Unfold
keybinding-desc-editor-fold-selected-ranges = Fold selected ranges
keybinding-desc-editor-insert-last-word-prev-cmd = Insert last word of previous command
keybinding-desc-editor-move-backward-one-subword = Move Backward One Subword
keybinding-desc-editor-move-forward-one-subword = Move Forward One Subword
keybinding-desc-editor-select-left-by-subword = Select one subword to the left
keybinding-desc-editor-select-right-by-subword = Select one subword to the right
keybinding-desc-editor-accept-autosuggestion = Accept autosuggestion
keybinding-desc-editor-inspect-command = Inspect Command
keybinding-desc-editor-clear-buffer = Clear command editor
keybinding-desc-editor-add-cursor-above = Add cursor above
keybinding-desc-editor-add-cursor-below = Add cursor below
keybinding-desc-editor-insert-nonexpanding-space = Insert non-expanding space
keybinding-desc-editor-vim-exit-insert-mode = Exit Vim insert mode
keybinding-desc-editor-toggle-comment = Toggle comment
keybinding-desc-editor-go-to-line = Go to line
keybinding-desc-editor-find-in-code-editor = Find in code editor

# Code editor (Code) binding desc
keybinding-desc-code-save-as = Save file as
keybinding-desc-toggle-markdown-display-mode = Toggle Markdown rendered/raw view
keybinding-desc-code-close-all-tabs = Close all tabs
keybinding-desc-code-close-saved-tabs = Close saved tabs

# Welcome view binding desc

# AI assistant panel binding desc
keybinding-desc-ai-assistant-close = Close ZapNG AI
keybinding-desc-ai-assistant-focus-terminal-input = Focus Terminal Input From ZapNG AI
keybinding-desc-ai-assistant-restart = Restart ZapNG AI

# Code review binding desc
keybinding-desc-code-review-save-all = Save all unsaved files in code review
keybinding-desc-code-review-show-find = Show find bar in code review

# Project buttons binding desc
keybinding-desc-project-buttons-open-repository = Open repository
keybinding-desc-project-buttons-create-new-project = Create new project

# Find view binding desc
keybinding-desc-find-next-occurrence = Find the next occurrence of your search query
keybinding-desc-find-prev-occurrence = Find the previous occurrence of your search query

# Notebook file / notebook binding desc
keybinding-desc-notebook-focus-terminal-input-from-file = Focus Terminal Input from File
keybinding-desc-notebook-reload-file = Reload file
keybinding-desc-notebook-increase-font-size = Increase notebook font size
keybinding-desc-notebook-decrease-font-size = Decrease notebook font size
keybinding-desc-notebook-reset-font-size = Reset notebook font size
keybinding-desc-notebook-focus-terminal-input = Focus Terminal Input from Notebook
keybinding-desc-notebook-fb-increase-font-size = Increase font size
keybinding-desc-notebook-fb-decrease-font-size = Decrease font size

# Notebook editor binding desc (extra to shared editor keys)
keybinding-desc-nbeditor-deselect-command = De-select shell commands
keybinding-desc-nbeditor-select-command = Select shell command at cursor
keybinding-desc-nbeditor-select-previous-command = Select previous command
keybinding-desc-nbeditor-select-next-command = Select next command
keybinding-desc-nbeditor-run-commands = Run selected commands
keybinding-desc-nbeditor-toggle-debug = Toggle rich-text debug mode
keybinding-desc-nbeditor-debug-copy-buffer = Copy rich-text buffer
keybinding-desc-nbeditor-debug-copy-selection = Copy rich-text selection
keybinding-desc-nbeditor-log-state = Log editor state
keybinding-desc-nbeditor-edit-link = Create or edit link
keybinding-desc-nbeditor-inline-code = Toggle inline code styling
keybinding-desc-nbeditor-strikethrough = Toggle strikethrough styling
keybinding-desc-nbeditor-underline = Toggle underline styling
keybinding-desc-nbeditor-find = Find in Notebook
keybinding-desc-nbeditor-next-find-match = Focus next match
keybinding-desc-nbeditor-previous-find-match = Focus previous match
keybinding-desc-nbeditor-toggle-regex-find = Toggle regular expression search
keybinding-desc-nbeditor-toggle-case-sensitive-find = Toggle case-sensitive search

# Pane group / undo close binding desc
keybinding-desc-get-started-terminal-session = Terminal session
keybinding-desc-undo-close-reopen-session = Reopen closed session
keybinding-desc-right-panel-toggle-maximize-code-review = Toggle Maximize Code Review Panel

# Workspace sync inputs binding desc
keybinding-desc-workspace-disable-sync-inputs = Stop Synchronizing Any Panes
keybinding-desc-workspace-toggle-sync-inputs-tab = Toggle Synchronizing All Panes in Current Tab
keybinding-desc-workspace-toggle-sync-inputs-all-tabs = Toggle Synchronizing All Panes in All Tabs

# Workspace a11y / debug binding desc
keybinding-desc-workspace-a11y-concise = [a11y] Set concise accessibility announcements
keybinding-desc-workspace-a11y-verbose = [a11y] Set verbose accessibility announcements
keybinding-desc-workspace-copy-access-token = Copy access token to clipboard

# Env var collection binding desc
keybinding-desc-env-var-collection-close = Close

# Auth / share modal binding desc
keybinding-desc-conversation-details-copy = Copy

# Terminal extras binding desc
keybinding-desc-terminal-show-history = Show History
keybinding-desc-terminal-ask-ai-selection = Ask ZapNG AI about Selection
keybinding-desc-terminal-ask-ai-last-block = Ask ZapNG AI about last block
keybinding-desc-terminal-ask-ai = Ask ZapNG AI
keybinding-desc-terminal-toggle-session-recording = Toggle PTY Recording for Session

# Notebook editor extra
keybinding-desc-nbeditor-select-to-paragraph-start = Select to start of paragraph
keybinding-desc-nbeditor-select-to-paragraph-end = Select to end of paragraph

# Misc binding desc(收尾批次:常量/LazyLock/动态描述去硬编码)
keybinding-desc-save-file = Save file
keybinding-desc-new-agent-pane = New Agent Pane
keybinding-desc-edit-code-diff = Edit Code Diff
keybinding-desc-edit-requested-command = Edit requested command
keybinding-desc-set-input-mode-agent = Set Input Mode to Agent Mode
keybinding-desc-set-input-mode-terminal = Set Input Mode to Terminal Mode
keybinding-desc-toggle-hide-cli-responses = Toggle Hide CLI Responses
keybinding-desc-slash-command = Slash command: { $name }
keybinding-desc-take-control-of-running-command = Take control of running command

# --- Terminal zero-state block (welcome chips) ---
terminal-zero-state-title = New terminal session
terminal-zero-state-start-agent = start a new agent conversation
terminal-zero-state-cycle-history = cycle past commands and conversations
terminal-zero-state-open-code-review = open code review
terminal-zero-state-autodetect-prompts = autodetect agent prompts in terminal sessions
terminal-zero-state-dismiss = Don't show again

# --- Rules page (ai/facts/view/rule.rs) ---
rules-description = Rules enhance the agent by providing structured guidelines that help maintain consistency, enforce best practices, and adapt to specific workflows, including codebases or broader tasks.
rules-search-placeholder = Search rules
rules-name-placeholder = e.g. Rust rules
rules-description-placeholder = e.g. Never use unwrap in Rust
rules-zero-state-global = Once you add a rule, it will be shown here.
rules-zero-state-project = Once you generate a WARP.md rules file for a project, it will appear here.
rules-disabled-banner-prefix = Your rules are disabled and won't be used as context in sessions. You can {" "}
rules-disabled-banner-link = turn it back on
rules-disabled-banner-suffix = {" "}anytime.
rules-tab-global = Global
rules-tab-project = Project based
rules-add-button = Add
rules-init-project-button = Initialize Project

# --- Agent view zero-state + message bar ---
agent-zero-state-title = New ZapNG Agent conversation
agent-zero-state-description = Send a prompt below to start a new conversation
agent-zero-state-description-with-location = Send a prompt below to start a new conversation in `{ $location }`
agent-zero-state-recent-activity = RECENT ACTIVITY
agent-zero-state-hide-hints-tooltip = Hide shortcut hints (re-enable in Settings)
inline-agent-header-prompt-to-interact-command = Prompt agent to interact with `{ $command }`
inline-agent-header-prompt-to-interact-running-command = Prompt agent to interact with the running command
inline-agent-header-waiting-on-instructions = Agent is waiting for instructions
inline-agent-header-waiting-for-command = Agent is waiting for command to exit
inline-agent-header-agent-blocked = Agent needs your permission to continue
inline-agent-header-agent-in-control = Agent is in control
inline-agent-header-user-in-control = User is in control
agent-toolbar-edit-agent-toolbelt = Edit agent toolbelt
agent-toolbar-edit-cli-agent-toolbelt = Edit CLI agent toolbelt
agent-toolbar-available-chips = Available chips
agent-message-bar-get-figma-mcp = Get Figma MCP
agent-message-bar-enable-figma-mcp = Enable Figma MCP
agent-message-bar-enabling = Enabling...
child-agent-default-name = Agent
agent-zero-state-switch-model = switch model
agent-zero-state-go-back-to-terminal = go back to terminal
agent-message-bar-for-help = for help
agent-message-bar-for-commands = for commands
agent-message-bar-open-conversation = open conversation
agent-message-bar-for-code-review = for code review
agent-message-bar-resume-conversation = to resume conversation
agent-message-bar-hide-plan = to hide plan
agent-message-bar-view-plans = to view plans
agent-message-bar-view-plan = to view plan
agent-message-bar-fork-continue = to fork and continue
agent-message-bar-new-pane = {" "}new pane
agent-message-bar-new-tab = {" "}new tab
agent-message-bar-current-pane = {" "}current pane
agent-message-bar-hide-help = to hide help
agent-message-bar-autodetected-shell-command-prefix = autodetected shell command, {" "}
agent-message-bar-autodetected-shell-command = autodetected shell command
agent-message-bar-override = {" "}to override
agent-message-bar-exit-shell-mode = to exit shell mode
agent-message-bar-again-stop-exit = again to stop and exit
agent-message-bar-again-exit = again to exit
agent-message-bar-again-start-new-conversation = again to start new conversation
agent-shortcuts-input-shell-command = input shell command
agent-shortcuts-slash-commands = for slash commands
agent-shortcuts-file-paths-context = for file paths and attaching other context
agent-shortcuts-open-code-review = open code review
agent-shortcuts-toggle-conversation-list = toggle conversation list
agent-shortcuts-search-continue-conversations = search and continue conversations
agent-shortcuts-start-new-conversation = start a new conversation
agent-shortcuts-toggle-auto-accept = toggle auto-accept
agent-shortcuts-pause-agent = pause agent
agent-error-will-resume-when-network-restored = Will resume conversation when network connectivity is restored...
agent-error-attempting-resume-conversation = Attempting to resume conversation...

# --- ANCHOR-SUB-TOGGLE-PAIR (settings-toggle-pair) ---
toggle-setting-enable = Enable { $suffix }
toggle-setting-disable = Disable { $suffix }

toggle-suffix-active-ai = Active AI
toggle-suffix-ai-input-autodetect-agent = terminal command autodetection in agent input
toggle-suffix-ai-input-autodetect-nld = natural language detection
toggle-suffix-nld-in-terminal = agent prompt autodetection in terminal input
toggle-suffix-next-command = Next Command
toggle-suffix-prompt-suggestions = prompt suggestions
toggle-suffix-code-suggestions = code suggestions
toggle-suffix-nl-autosuggestions = natural language autosuggestions
toggle-suffix-voice-input = voice input
toggle-suffix-codebase-index = codebase index
toggle-suffix-auto-indexing = auto-indexing
toggle-suffix-compact-mode = compact mode
toggle-suffix-themes-sync-os = themes: sync with OS
toggle-suffix-cursor-blink = cursor blink
toggle-suffix-jump-bottom-block = jump to bottom of block button
toggle-suffix-block-dividers = block dividers
toggle-suffix-dim-inactive-panes = dim inactive panes
toggle-suffix-tab-indicators = tab indicators
toggle-suffix-focus-follows-mouse = focus follows mouse
toggle-suffix-zen-mode = zen mode
toggle-suffix-vertical-tabs = vertical tab layout
toggle-suffix-ligature-rendering = ligature rendering
toggle-suffix-copy-on-select = copy on select within the terminal
toggle-suffix-linux-selection-clipboard = linux selection clipboard
toggle-suffix-autocomplete-symbols = autocomplete quotes, parentheses, and brackets
toggle-suffix-restore-session = restore windows, tabs, and panes on startup
toggle-suffix-left-option-meta = Left Option key is Meta
toggle-suffix-left-alt-meta = Left Alt key is Meta
toggle-suffix-right-option-meta = Right Option key is Meta
toggle-suffix-right-alt-meta = Right Alt key is Meta
toggle-suffix-mouse-reporting = mouse reporting
toggle-suffix-scroll-reporting = scroll reporting
toggle-suffix-completions-while-typing = completions while typing
toggle-suffix-command-corrections = command corrections
toggle-suffix-error-underlining = error underlining
toggle-suffix-syntax-highlighting = syntax highlighting
toggle-suffix-audible-bell = audible terminal bell
toggle-suffix-autosuggestions = autosuggestions
toggle-suffix-autosuggestion-keybinding-hint = autosuggestion keybinding hint
toggle-suffix-ssh-wrapper = ZapNG SSH wrapper
toggle-suffix-ssh-auto-discovery = auto-discover SSH hosts
toggle-suffix-ssh-keepalive = SSH keepalives
toggle-suffix-split-pane-on-same-ssh-host = splitting SSH panes on the same host
toggle-suffix-link-tooltip = show tooltip on click on links
toggle-suffix-quit-warning = quit warning modal
toggle-suffix-alias-expansion = alias expansion
toggle-suffix-middle-click-paste = middle-click paste
toggle-suffix-code-as-default-editor = code as default editor
toggle-suffix-input-hint-text = input hint text
toggle-suffix-vim-keybindings = editing commands with Vim keybindings
toggle-suffix-vim-clipboard = Vim unnamed register as system clipboard
toggle-suffix-vim-status-bar = Vim status bar
toggle-suffix-focus-reporting = focus reporting
toggle-suffix-smart-select = smart select
toggle-suffix-input-message-line = terminal input message line
toggle-suffix-slash-commands-terminal = slash commands in terminal mode
toggle-suffix-integrated-gpu = integrated GPU rendering (low power)
toggle-suffix-wayland = Wayland for window management
toggle-suffix-app-analytics = local diagnostics
toggle-suffix-crash-reporting = crash reporting
toggle-suffix-secret-redaction = secret redaction
toggle-suffix-recording-mode = recording mode
toggle-suffix-inband-generators = in-band generators for new sessions
toggle-suffix-debug-network = debug network status
toggle-suffix-memory-stats = memory statistics

toggle-suffix-open-windows-custom-size = open new windows with custom size
toggle-suffix-left-panel-visibility-across-tabs = tools panel visibility across tabs
toggle-suffix-match-ai-font-to-terminal = agent font matching terminal font
toggle-suffix-match-notebook-font-size = notebook font size matching terminal font size
toggle-suffix-latest-user-prompt-tab-title = latest user prompt as conversation title in tab names
toggle-suffix-preserve-active-tab-color = preserve active tab color for new tabs
toggle-suffix-alt-screen-padding = custom padding in alt-screen
toggle-suffix-auto-open-code-review-panel = auto open code review panel
toggle-suffix-code-review-button = code review button
toggle-suffix-code-review-diff-stats = diff stats on code review button
toggle-suffix-project-explorer = project explorer
toggle-suffix-global-file-search = global file search
toggle-suffix-ssh-warpification = SSH Warpification
toggle-suffix-git-operations-autogen = commit and pull request generation
toggle-suffix-include-agent-commands-in-history = include agent-executed commands in history
toggle-suffix-conversation-history-tools-panel = conversation history in tools panel
toggle-suffix-model-picker-in-prompt = model picker in prompt
toggle-suffix-coding-agent-toolbar = coding agent toolbar
toggle-suffix-ai-rules = Rules
toggle-suffix-suggested-rules = Suggested Rules
toggle-suffix-warp-drive-context = ZapNG Drive as agent context
toggle-suffix-file-based-mcp = Auto-spawn servers from third-party agents
toggle-suffix-auto-toggle-rich-input = auto show or hide Rich Input based on agent status
toggle-suffix-auto-open-rich-input-on-cli-agent-start = auto open Rich Input when a coding agent session starts
toggle-suffix-auto-dismiss-rich-input-after-submit = auto dismiss Rich Input after prompt submission

toggle-suffix-autosuggestion-ignore-button = autosuggestion ignore button
toggle-suffix-long-running-notifications = long-running command notifications
toggle-suffix-agent-task-completion-notifications = agent task completion notifications
toggle-suffix-needs-attention-notifications = needs-attention notifications
toggle-suffix-notification-sounds = notification sounds
toggle-suffix-in-app-agent-notifications = in-app agent notifications
toggle-suffix-help-block-new-sessions = help block in new sessions
toggle-suffix-at-context-menu-terminal = '@' context menu in terminal mode
toggle-suffix-global-workflows-command-search = global workflows in Command Search

# Set agent thinking display
agent-thinking-display-show-collapse = Set agent thinking display: show & collapse
agent-thinking-display-always-show = Set agent thinking display: always show
agent-thinking-display-never-show = Set agent thinking display: never show

# --- ANCHOR-SUB-EXTERNAL-EDITOR (settings-external-editor) ---
settings-external-editor-choose-default = Choose an editor to open file links
settings-external-editor-choose-code-panels = Choose an editor to open files from the code review panel, project explorer, and global search
settings-external-editor-choose-layout = Choose a layout to open files in ZapNG
settings-external-editor-tabbed-header = Group files into single editor pane
settings-external-editor-tabbed-desc = When this setting is on, any files opened in the same tab will be automatically grouped into a single editor pane.
settings-external-editor-prefer-markdown = Open Markdown files in ZapNG's Markdown Viewer by default
settings-external-editor-layout-split-pane = Split Pane
settings-external-editor-layout-new-tab = New Tab
settings-external-editor-default-app = Default App

# =============================================================================
# SECTION: context-menu (Owner: agent-context-menu)
# 鼠标右键弹出菜单。surface 前缀:menu-{block,input,ai-block,tab,pane,filetree,codeeditor}-*
# =============================================================================

# --- block 右键菜单(terminal/view.rs) ---
menu-block-copy = Copy
menu-terminal-clear-blocks = Clear Blocks
menu-block-copy-url = Copy URL
menu-block-copy-path = Copy path
menu-block-show-in-finder = Show in Finder
menu-block-show-containing-folder = Show containing folder
menu-block-open-in-warp = Open in ZapNG
menu-block-open-in-editor = Open in editor
menu-block-insert-into-input = Insert into input
menu-block-copy-command = Copy command
menu-block-copy-commands = Copy commands
menu-block-find-within-block = Find within block
menu-block-find-within-blocks = Find within blocks
menu-block-scroll-to-top-of-block = Scroll to top of block
menu-block-scroll-to-top-of-blocks = Scroll to top of blocks
menu-block-scroll-to-bottom-of-block = Scroll to bottom of block
menu-block-scroll-to-bottom-of-blocks = Scroll to bottom of blocks
menu-block-save-as-workflow = Save as workflow
menu-block-ask-warp-ai = Ask ZapNG AI
menu-block-copy-output = Copy output
menu-block-copy-filtered-output = Copy filtered output
menu-block-toggle-block-filter = Toggle block filter
menu-block-toggle-bookmark = Toggle bookmark
menu-block-copy-prompt = Copy prompt
menu-block-copy-right-prompt = Copy right prompt
menu-block-copy-working-directory = Copy working directory
menu-block-copy-git-branch = Copy git branch
menu-block-edit-prompt = Edit prompt
menu-block-edit-cli-agent-toolbelt = Edit CLI agent toolbelt
menu-block-edit-agent-toolbelt = Edit agent toolbelt
menu-block-split-pane-right = Split pane right
menu-block-split-pane-left = Split pane left
menu-block-split-pane-down = Split pane down
menu-block-split-pane-up = Split pane up
menu-block-close-pane = Close pane
menu-zmx-sessions-on-host = zmx sessions on { $host }
menu-zmx-switch-session = Switch to zmx session { $name }
menu-zmx-detach = Detach from zmx session { $name }
menu-zmx-move-into-session = Move into a zmx session
terminal-zmx-move-failed = Couldn't move into zmx: { $error }
terminal-zmx-move-unsupported = This zmx can't take over a terminal. Update zmx.
terminal-zmx-switch-failed = Couldn't switch zmx sessions: { $error }
terminal-zmx-detach-gone = This terminal is no longer in zmx session { $name }
terminal-zmx-detach-unsupported = This zmx can't detach a single terminal. Update zmx.
terminal-zmx-detach-failed = Couldn't detach from zmx: { $error }
terminal-zmx-chip-tooltip = In zmx session { $name }

# --- input 右键菜单(terminal/view.rs) ---
menu-input-cut = Cut
menu-input-copy = Copy
menu-input-paste = Paste
menu-input-select-all = Select all
menu-input-command-search = Command search
menu-input-ai-command-search = AI command search
menu-input-ask-warp-ai = Ask ZapNG AI
menu-input-save-as-workflow = Save as workflow
menu-input-hide-hint-text = Hide input hint text
menu-input-show-hint-text = Show input hint text

# --- AI block overflow 菜单(terminal/view.rs) ---
menu-ai-block-copy = Copy
menu-ai-block-copy-prompt = Copy prompt
menu-ai-block-copy-output-as-markdown = Copy output as Markdown
menu-ai-block-copy-url = Copy URL
menu-ai-block-copy-path = Copy path
menu-ai-block-copy-command = Copy command
menu-ai-block-copy-git-branch = Copy git branch
menu-ai-block-copy-timestamp = Copy timestamp
menu-ai-block-save-as-prompt = Save as prompt
menu-ai-block-copy-conversation-text = Copy conversation text
menu-ai-block-rewind-to-before-here = Rewind to before here
menu-ai-block-fork-from-last-query = Fork from last query
menu-ai-block-fork-from-query = Fork from "{ $query }"

# --- tab 右键菜单(tab.rs) ---
menu-tab-stop-sharing = Stop sharing
menu-tab-stop-sharing-all = Stop sharing all
menu-tab-copy-link = Copy link
menu-tab-copy-tab-title = Copy tab title
queued-prompt-tooltip-edit = Edit queued prompt
queued-prompt-tooltip-delete = Delete queued prompt
queued-prompt-tooltip-send-now = Send now
queued-prompt-tooltip-send-now-lrc = Send to full terminal use agent
menu-tab-new-group-with-tab = New group with tab
menu-tab-move-to-group = Move to group
menu-tab-new-tab-group = New tab group
menu-tab-remove-from-group = Remove from group
menu-tab-untitled-group = Untitled group
menu-tab-group-move-up = Move group up
menu-tab-group-move-down = Move group down
menu-tab-group-close-all = Close all tabs in group
menu-tab-group-close-above = Close tabs above
menu-tab-group-close-below = Close tabs below
menu-tab-group-move-left = Move group left
menu-tab-group-move-right = Move group right
menu-tab-group-close-left = Close tabs to the left
menu-tab-group-close-right = Close tabs to the right
menu-tab-group-ungroup = Ungroup tabs
menu-tab-group-new-tab = New tab in group
menu-tab-group-rename = Rename
menu-tab-group-create-from-tabs = Create group from tabs
menu-tab-copy-pane-title = Copy pane title
menu-tab-copy-branch = Copy branch
menu-tab-copy-working-directory = Copy working directory
menu-tab-copy-pull-request-link = Copy pull request link
menu-tab-rename = Rename tab
menu-tab-reset-name = Reset tab name
menu-tab-move-down = Move Tab Down
menu-tab-move-right = Move Tab Right
menu-tab-move-up = Move Tab Up
menu-tab-move-left = Move Tab Left
menu-tab-close = Close tab
menu-tab-close-other = Close other tabs
menu-tab-close-below = Close Tabs Below
menu-tab-close-right = Close Tabs to the Right
menu-tab-save-as-new-config = Save as new config
menu-tab-default-no-color = Default (no color)

# --- pane header 溢出菜单(terminal/view/pane_impl.rs) ---
menu-pane-copy-link = Copy link
menu-pane-stop-sharing-session = Stop session broadcast
menu-pane-open-on-desktop = Open on Desktop

# --- 文件树右键菜单(code/file_tree/view.rs) ---
menu-filetree-open-in-new-pane = Open in new pane
menu-filetree-open-in-new-tab = Open in new tab
menu-filetree-open-file = Open file
menu-filetree-new-file = New file
menu-filetree-cd-to-directory = cd to directory
menu-filetree-reveal-finder = Reveal in Finder
menu-filetree-reveal-file-manager = Reveal in file manager
menu-filetree-rename = Rename
menu-filetree-delete = Delete
menu-filetree-attach-as-context = Attach as context
menu-filetree-copy-path = Copy path
menu-filetree-copy-relative-path = Copy relative path

# --- 代码编辑器右键菜单(code/local_code_editor.rs) ---
menu-codeeditor-go-to-definition = Go to definition
menu-codeeditor-find-references = Find references

# --- 共享标签:附加为 agent 上下文(blocklist/view_util.rs) ---
menu-attach-as-agent-context = Attach as agent context

# --- ANCHOR-SUB-SLASH-COMMANDS (agent-slash-commands) ---
# Slash command palette descriptions and argument hints
# (app/src/search/slash_command_menu/static_commands/commands.rs)
slash-cmd-agent-desc = Start a new conversation
slash-cmd-add-mcp-desc = Add new MCP server
slash-cmd-pr-comments-desc = Pull GitHub PR review comments
slash-cmd-create-environment-desc = Create a ZapNG Agent environment (Docker image + repos) via guided setup
slash-cmd-create-environment-hint = <optional repo paths or GitHub URLs>
slash-cmd-docker-sandbox-desc = Create a new docker sandbox terminal session
slash-cmd-create-new-project-desc = Have the ZapNG Agent walk you through creating a new coding project
slash-cmd-create-new-project-hint = <describe what you want to build>
slash-cmd-open-skill-desc = Open a skill's markdown file in ZapNG's built-in editor
slash-cmd-skills-desc = Invoke a skill
slash-cmd-add-prompt-desc = Add new Agent prompt
slash-cmd-add-rule-desc = Add a new global rule for the agent
slash-cmd-open-file-desc = Open a file in ZapNG's code editor
slash-cmd-open-file-hint = <path/to/file[:line[:col]]> or "@" to search
slash-cmd-rename-tab-desc = Rename the current tab
slash-cmd-rename-tab-hint = <tab name>
slash-cmd-fork-desc = Fork the current conversation in a new pane or a new tab
slash-cmd-fork-hint = <optional prompt to send in forked conversation>
slash-cmd-open-code-review-desc = Open code review
slash-cmd-init-desc = Generate or update an AGENTS.md file
slash-cmd-open-project-rules-desc = Open the project rules file (AGENTS.md)
slash-cmd-open-mcp-servers-desc = Open MCP servers
slash-cmd-open-settings-file-desc = Open settings file (TOML)
slash-cmd-changelog-desc = Open the latest changelog
slash-cmd-open-repo-desc = Switch to another indexed repository
slash-cmd-open-rules-desc = View all of your global and project rules
slash-cmd-new-desc = Start a new conversation (alias for /agent)
slash-cmd-model-desc = Switch the base agent model
slash-cmd-harness-desc = Switch the agent running this conversation
slash-cmd-harness-hint = zapng | claude | codex
slash-cmd-profile-desc = Switch the active execution profile
slash-cmd-plan-desc = Prompt the agent to do some research and create a plan for a task
slash-cmd-plan-hint = <describe your task>
slash-cmd-compact-desc = Free up context by summarizing convo history
slash-cmd-compact-hint = <optional custom summarization instructions>
slash-cmd-compact-and-desc = Compact conversation and then send a follow-up prompt
slash-cmd-compact-and-hint = <prompt to send after compaction>
slash-cmd-queue-desc = Queue a prompt to send after the agent finishes responding
slash-cmd-queue-hint = <prompt to send when agent is done>
slash-cmd-fork-and-compact-desc = Fork current conversation and compact it in the forked copy
slash-cmd-fork-and-compact-hint = <optional prompt to send after compaction>
slash-cmd-fork-from-desc = Fork conversation from a specific query
slash-cmd-remote-control-desc = Start remote control for this session
slash-cmd-conversations-desc = Open conversation history
slash-cmd-prompts-desc = Search saved prompts
slash-cmd-rewind-desc = Rewind to a previous point in the conversation
slash-cmd-export-to-clipboard-desc = Export current conversation to clipboard in markdown format
slash-cmd-export-to-file-desc = Export current conversation to a markdown file
slash-cmd-export-to-file-hint = <optional filename>

# --- ANCHOR-SUB-PROMPT-TIPS ---
# Prompt editor modal (app/src/prompt/editor_modal.rs)
prompt-editor-title = Edit prompt
prompt-editor-warp-prompt-section = ZapNG terminal prompt
prompt-editor-shell-prompt-section = Shell prompt (PS1)
prompt-editor-restore-default = Restore default
prompt-editor-same-line-prompt = Same line prompt
prompt-editor-separator = Separator
prompt-editor-cancel = Cancel
prompt-editor-save-changes = Save changes

# Welcome tips (app/src/tips/tip_view.rs)
welcome-tips-command-palette-title = Command Palette
welcome-tips-command-palette-description = Easily discover everything you can do in ZapNG without your hands leaving the keyboard.
welcome-tips-split-pane-title = Split Pane
welcome-tips-split-pane-description = Split tabs into multiple panes to make your ideal layout.
welcome-tips-history-search-title = History Search
welcome-tips-history-search-description = Find, edit and re-run previously executed commands.
welcome-tips-ai-command-search-title = AI Command Search
welcome-tips-ai-command-search-description = Generate shell commands with natural language.
welcome-tips-theme-picker-title = Theme Picker
welcome-tips-theme-picker-description = Make ZapNG your own by choosing a built-in theme. Or create your own.
welcome-tips-shortcut-label = Shortcut
welcome-tips-skip = Skip Welcome Tips
welcome-tips-complete-title = Complete!
welcome-tips-complete-description = Nice work on finishing the welcome tips!
welcome-tips-close = Close Welcome Tips

# --- ANCHOR-SUB-SMALL-DIALOGS ---
# Rewind confirmation dialog (app/src/workspace/rewind_confirmation_dialog.rs)
rewind-dialog-title = Rewind
rewind-dialog-body = Are you sure you want to rewind? This will restore your code and conversation to before this point, and cancel any commands the agent is currently running. A copy of the original conversation will be saved in your conversation history.
rewind-dialog-info = Rewinding does not affect files edited manually or via shell commands.
rewind-dialog-cancel = Cancel
rewind-dialog-confirm = Rewind
rewind-toast-incomplete = Rewind did not finish: some file edits could not be reverted. The conversation was kept, so you can rewind again.
rewind-toast-in-progress = The conversation is being rewound. Your draft and queued prompts are kept; send again once it is done.
# Multi-line command confirmation dialog (app/src/workspace/multiline_command_confirmation_dialog.rs)
multiline-command-dialog-title = Run { $count } lines as separate commands?
multiline-command-dialog-body = This shell isn't using bracketed paste, so it will run each line as its own command, one after another.
multiline-command-dialog-run = Run

# --- ANCHOR-SUB-SEARCH-PALETTES ---
# Search palettes (app/src/search/command_palette/view.rs, app/src/search/welcome_palette/view.rs)
command-palette-search-placeholder = Search for a command
command-palette-no-results = No results found
command-palette-toast-cannot-switch-conversations = Cannot switch conversations while agent is monitoring a command.
command-palette-toast-cannot-start-new-conversation = Cannot start a new conversation while agent is monitoring a command.
command-palette-zero-state-recent = Recent
command-palette-zero-state-suggested = Suggested
welcome-palette-search-placeholder = Code, build, or search for anything...
welcome-palette-no-results = No results found
search-filter-placeholder-history = Search history
search-filter-placeholder-workflows = Search workflows
search-filter-placeholder-agent-mode-workflows = Search prompts
search-filter-placeholder-notebooks = Search notebooks
search-filter-placeholder-plans = Search plans
search-filter-placeholder-natural-language = e.g. replace string in file
search-filter-placeholder-actions = Search actions
search-filter-placeholder-sessions = Search sessions
search-filter-placeholder-tabs = Search tabs
search-filter-placeholder-conversations = Search conversations
search-filter-placeholder-historical-conversations = Search historical conversations
search-filter-placeholder-launch-configurations = Search launch configurations
search-filter-placeholder-drive = Search objects in drive
search-filter-placeholder-environment-variables = Search environment variables
search-filter-placeholder-prompt-history = Search prompt history
search-filter-placeholder-files = Search files
search-filter-placeholder-commands = Search commands
search-filter-placeholder-blocks = Search blocks
search-filter-placeholder-code = Search code symbols
search-filter-placeholder-rules = Search AI rules
search-filter-placeholder-repos = Search code repos
search-filter-placeholder-diff-sets = Search diff sets
search-filter-placeholder-static-slash-commands = Search static slash commands
search-filter-placeholder-skills = Search skills
search-filter-placeholder-base-models = Search base models
search-filter-placeholder-full-terminal-use-models = Search full terminal use models
search-filter-placeholder-current-directory-conversations = Search conversations in current directory
search-filter-display-history = history
search-filter-display-workflows = workflows
search-filter-display-agent-mode-workflows = prompts
search-filter-display-notebooks = notebooks
search-filter-display-plans = plans
search-filter-display-natural-language = AI command suggestions
search-filter-display-actions = actions
search-filter-display-sessions = sessions
search-filter-display-tabs = tabs
search-filter-display-conversations = conversations
search-filter-display-launch-configurations = launch configurations
search-filter-display-drive = ZapNG Drive
search-filter-display-environment-variables = environment variables
search-filter-display-prompt-history = prompt history
search-filter-display-files = files
search-filter-display-commands = commands
search-filter-display-blocks = blocks
search-filter-display-code = code
search-filter-display-rules = rules
search-filter-display-repos = repos
search-filter-display-diff-sets = diff sets
search-filter-display-static-slash-commands = slash commands
search-filter-display-historical-conversations = historical conversations
search-filter-display-skills = skills
search-filter-display-base-models = base models
search-filter-display-full-terminal-use-models = full terminal use models
search-filter-display-current-directory-conversations = current directory conversations
search-results-menu-no-results = No results found
search-results-menu-prompts-title = Prompts
ai-context-diffset-uncommitted-changes = Uncommitted changes
ai-context-diffset-changes-vs-main-branch = Changes vs. main branch
ai-context-diffset-changes-vs-branch = Changes vs. { $branch }
ai-context-diffset-uncommitted-changes-description = All uncommitted changes in the working directory
ai-context-diffset-changes-vs-main-branch-description = All changes compared to the main branch
ai-context-diffset-changes-vs-branch-description = All changes compared to { $branch }
ai-context-code-search-failed = Code search failed
ai-context-files-directory-accessibility-label = Directory: { $path }
ai-context-files-file-accessibility-label = File: { $path }
ai-context-blocks-just-now = Just now
ai-context-blocks-minutes-ago = { $count ->
        [one] 1 minute ago
       *[other] { $count } minutes ago
    }
ai-context-blocks-hours-ago = { $count ->
        [one] 1 hour ago
       *[other] { $count } hours ago
    }
ai-context-blocks-days-ago = { $count ->
        [one] 1 day ago
       *[other] { $count } days ago
    }
ai-context-blocks-no-output = No output
ai-context-blocks-accessibility-label = Block: { $command }

# --- ANCHOR-SUB-DRIVE-NAMING-IMPORT ---
# Drive naming dialog (app/src/drive/cloud_object_naming_dialog.rs)
drive-naming-notebook-name = Notebook name
drive-naming-folder-name = Folder name
drive-naming-collection-name = Collection name
drive-naming-create = Create
drive-naming-cancel = Cancel
drive-naming-rename = Rename

# Drive import modal (app/src/drive/import/modal.rs, app/src/drive/import/modal_body.rs)
drive-import-title = Import
drive-import-close = Close
drive-import-cancel = Cancel
drive-import-preparing = Preparing...
drive-import-choose-files = Choose files...
drive-import-learn-file-support = Learn about file support and formatting
drive-import-file-upload-error = Failed to upload file to server
drive-import-folder-upload-error = Failed to upload folder to server

# Drive main panel and workflow editor (app/src/drive/index.rs, app/src/drive/workflows/*)
drive-title = Drive
drive-environment-variables = Environment variables
drive-folder = Folder
drive-notebook = Notebook
drive-workflow = Workflow
drive-prompt = Prompt
drive-import = Import
drive-remove = Remove
drive-new-folder = New folder
drive-new-notebook = New notebook
drive-new-workflow = New workflow
drive-new-prompt = New prompt
drive-new-environment-variables = New environment variables
drive-offline-banner = You are offline. Some files will be read only.
drive-sort-by = Sort by
drive-retry-sync = Retry sync
drive-empty-trash = Empty trash
drive-trash-section-title = TRASH
drive-trash-title = Trash
drive-trash-deletion-warning = Items in the trash will be deleted forever after 30 days.
drive-team-space-zero-state = Team spaces are unavailable in local builds. Manage workflows and notebooks in Personal.
drive-sign-up-storage-limit = Local storage limits are enforced on this device.
drive-local-storage-limit-description = Local storage limits are enforced on this device. Remove unused items to create space for new ZapNG Drive objects.
drive-sign-up = Manage locally
drive-copy-link = Copy link
drive-collapse-all = Collapse all
drive-revert-to-server = Revert to server
drive-attach-to-active-session = Attach to active session
drive-copy-prompt = Copy prompt
drive-copy-workflow-text = Copy workflow text
drive-copy-id = Copy id
drive-copy-variables = Copy variables
drive-load-in-subshell = Load in subshell
drive-delete-forever = Delete forever
drive-rename = Rename
drive-retry = Retry
drive-move-to-space = Move to { $space }
drive-open-on-desktop = Open on Desktop
drive-duplicate = Duplicate
drive-export = Export
drive-trash-menu = Trash
drive-open = Open
drive-edit = Edit
drive-restore = Restore
drive-compare-plans = Compare plans
drive-manage-billing = Manage billing
drive-object-type-notebook-plural = notebook
drive-object-type-workflow-plural = workflow
drive-object-type-folder-plural = folder
drive-object-type-env-var-collection-plural = environment variable collection
drive-object-type-object-plural = object
drive-object-type-notebooks = Notebooks
drive-object-type-workflows = Workflows
drive-object-type-environment-variables = Environment Variables
drive-object-type-folders = Folders
drive-object-type-agent-workflows = Agent Workflows
drive-object-type-ai-fact = AI Fact
drive-object-type-rules = Rules
drive-object-type-mcp-server = MCP Server
drive-object-type-mcp-servers = MCP Servers
drive-shared-object-limit-hit-banner-prefix = You've reached the local { $object_type } limit.
drive-shared-object-limit-hit-banner = You've reached the local { $object_type } limit.
drive-payment-issue-banner-prefix = Shared objects have been restricted due to a subscription payment issue.
drive-payment-issue-banner-admin = Shared objects have been restricted due to a subscription payment issue. Please update your payment information to restore access.
drive-payment-issue-banner-admin-enterprise = Shared objects have been restricted due to a subscription payment issue. Please contact support@warp.dev to restore access.
drive-payment-issue-banner-nonadmin = Shared objects have been restricted due to a subscription payment issue. Please contact a team admin to restore access.
drive-empty-trash-title = Are you sure you want to empty the trash?
drive-empty-trash-body = This action cannot be undone.
drive-empty-trash-confirm = Yes, empty trash
drive-empty-trash-cancel = Cancel
workflow-title-placeholder = Untitled workflow
workflow-description-placeholder = Add a description
workflow-title-input-placeholder = Add a title
workflow-description-input-placeholder = Add a description
workflow-new-argument = New argument
workflow-arguments-label = Arguments
workflow-argument-description-placeholder = Description
workflow-argument-value-placeholder = Value (optional)
workflow-default-value-placeholder = Default value (optional)
workflow-agent-mode-query-placeholder = Enter your prompt here... (e.g., 'Create a function to sort an array of objects by date' or 'Help me debug this React component').
workflow-save = Save workflow
workflow-unsaved-changes = You have unsaved changes.
workflow-keep-editing = Keep editing
workflow-discard-changes = Discard changes
workflow-ai-assist-autofill = Autofill
workflow-ai-assist-loading = Loading
workflow-ai-assist-tooltip = Generate a title, descriptions, or parameters with ZapNG AI
workflow-tooltip-restore-from-trash = Restore workflow from trash
workflow-ai-assist-error-byop-required = Autofill requires a BYOP model. Configure a provider and model in Settings → AI.
workflow-ai-assist-error-bad-command = Failed to generate metadata. Please try again with a different command.
workflow-ai-assist-error-generic = Something went wrong. Please try again.
workflow-ai-assist-error-rate-limited = Looks like you're out of AI credits. Please try again later.
workflow-enum-new = New
workflow-alias-name-placeholder = alias name
workflow-add-argument-tooltip = Add a workflow argument

# Workspace panels (app/src/workspace/view/*)
workspace-conversation-list-search = Search
workspace-conversation-list-active = ACTIVE
workspace-conversation-list-past = PAST
workspace-conversation-list-view-all = View all
workspace-conversation-list-show-less = Show less
workspace-conversation-list-empty-title = No conversations yet
workspace-conversation-list-empty-description = Your active and past conversations with local and ambient agents will appear here.
workspace-conversation-list-new-conversation = New conversation
conversation-untitled = Untitled conversation
conversation-deleted = Deleted conversation
workspace-conversation-list-no-matching = No matching conversations
workspace-conversation-list-delete = Delete
workspace-conversation-list-delete-in-progress-error = Conversations cannot be deleted while in progress.
workspace-conversation-list-delete-ambient-tooltip = Ambient agent conversations cannot be deleted
workspace-conversation-list-fork-new-pane = Fork in new pane
workspace-conversation-list-fork-new-tab = Fork in new tab
workspace-conversation-list-fallback-title = Conversation
command-palette-conversations-active-pane = Active pane conversations
command-palette-conversations-other-active = Other active conversations
command-palette-conversations-past = Past conversations
command-palette-conversations-fork-current = Fork current conversation
command-palette-conversations-fork-current-with-title = Fork current conversation ({ $title })
command-palette-conversations-a11y-navigate = Press enter to navigate to conversation
command-palette-conversations-a11y-fork = Press enter to fork the current conversation into a new conversation.
command-palette-conversations-a11y-new = Press enter to create a new conversation.
workspace-left-panel-project-explorer = Project explorer
project-explorer-unavailable-title = Project explorer unavailable
project-explorer-unavailable-disabled-description = The Project Explorer requires access to your local workspace. Open a new session or navigate to an active session to view.
project-explorer-unavailable-remote-description = The Project Explorer requires access to your local workspace, which isn’t supported in remote sessions.
workspace-left-panel-global-search = Global search
workspace-left-panel-warp-drive = ZapNG Drive
workspace-left-panel-agent-conversations = Agent conversations
workspace-left-panel-ssh-manager = SSH profiles
workspace-left-panel-server-file-browser = Server files
workspace-left-panel-skill-manager = Skill Manager
skill-manager-search-placeholder = Search skills
skill-manager-filter-all = All
skill-manager-filter-provider = Source
skill-manager-meta-default = Default
skill-manager-meta-duplicate = Duplicate
skill-manager-empty = No skills match the current filters.
skill-manager-preview-empty = Select a skill to preview SKILL.md.
search-filter-placeholder-ssh-profiles = Search SSH profiles...
search-filter-display-ssh-profiles = SSH Profiles
terminal-su-root-password-confirm = Auto-fill Root Password
terminal-su-root-password-confirm-subtitle = Click to confirm and inject the saved Root password
terminal-su-root-password-cancel = Cancel
server-file-browser-path-placeholder = Remote path
server-file-browser-empty = Connect to an SSH session to browse server files.
server-file-browser-no-session = No connected remote server session.
server-file-browser-connection-lost = Connection to the remote server was lost. Reconnect your SSH session, then refresh or reopen this panel.
server-file-browser-loading = Loading…
server-file-browser-empty-directory = This directory is empty.
server-file-browser-empty-response = Remote server returned an empty response.
server-file-browser-unsupported-path = This remote path type is not supported yet.
server-file-browser-copied-path = Path copied.
server-file-browser-transfer-complete = Transfer complete.
server-file-browser-modified = modified
server-file-browser-menu-refresh = Refresh
server-file-browser-menu-upload = Upload
server-file-browser-menu-new = New
server-file-browser-menu-download = Download
server-file-browser-menu-upload-file = Upload file
server-file-browser-menu-upload-folder = Upload folder
server-file-browser-menu-new-file = New file
server-file-browser-menu-new-folder = New folder
server-file-browser-menu-copy-path = Copy path
server-file-browser-menu-terminal = Terminal
server-file-browser-menu-cd-to-terminal = Run cd in terminal
server-file-browser-menu-other = More
server-file-browser-menu-copy-filename = Copy filename
server-file-browser-menu-rename = Rename
server-file-browser-menu-delete = Delete
server-file-browser-copied-name = Copied filename
server-file-browser-delete-title = Delete “{ $name }”?
server-file-browser-delete-info-file = This file will be removed from the remote host.
server-file-browser-delete-info-directory = This folder and its contents will be removed from the remote host.
server-file-browser-renamed = Renamed successfully.
server-file-browser-deleted = Deleted successfully.
server-file-browser-created-file = File created.
server-file-browser-created-folder = Folder created.
server-file-browser-default-file-name = untitled
server-file-browser-default-folder-name = untitled folder
server-file-browser-rename-empty = Name cannot be empty.
server-file-browser-rename-invalid-name = Name cannot contain “/”.
server-file-browser-rename-unchanged = Name is unchanged.
server-file-browser-operation-failed = Operation failed: { $error }
server-file-browser-rename-requires-session = Renaming requires a connected remote server.
server-file-browser-create-requires-session = Creating files requires a connected remote server.
server-file-browser-delete-requires-session = Deleting folders requires an active SSH session.
server-file-browser-upload-progress-title = Upload progress
server-file-browser-transfer-progress-title = Transfer progress
server-file-browser-transfer-progress-empty = No transfers yet.
server-file-browser-transfer-overall = { $done } / { $total } files
server-file-browser-upload-progress-empty = No uploads yet.
server-file-browser-upload-status-pending = Waiting
server-file-browser-upload-status-uploading = Uploading { $percent }%
server-file-browser-upload-status-completed = Completed
server-file-browser-upload-status-failed = Failed: { $error }
server-file-browser-download-status-pending = Waiting
server-file-browser-download-status-downloading = Downloading { $percent }%
server-file-browser-download-status-completed = Completed
server-file-browser-download-status-failed = Failed: { $error }
server-file-browser-upload-clear-completed = Clear completed
server-file-browser-upload-overall = { $done } / { $total } files
server-file-browser-upload-phase-uploading = Uploading
server-file-browser-upload-phase-verifying = Verifying
server-file-browser-upload-phase-promoting = Applying
server-file-browser-upload-status-verifying = Verifying
server-file-browser-upload-status-promoting = Applying
server-file-browser-upload-status-skipped = Skipped
server-file-browser-upload-all-skipped = All files already exist; nothing was uploaded.
server-file-browser-upload-queued = Added to the upload queue; will start after the current task finishes.
server-file-browser-upload-promote-not-replacing = Destination already exists and overwrite was not selected; upload could not be applied: { $path }
server-file-browser-upload-promote-not-replacing-generic = Destination already exists and overwrite was not selected; upload could not be applied.
server-file-browser-upload-conflict-title = Conflicting paths found
server-file-browser-upload-conflict-info = The following paths already exist at the destination. Choose how to proceed:
server-file-browser-upload-conflict-overwrite = Overwrite all
server-file-browser-upload-conflict-skip = Skip existing
server-file-browser-upload-conflict-kind-file = file
server-file-browser-upload-conflict-kind-directory = folder
server-file-browser-upload-conflict-kind-symlink = symlink
server-file-browser-upload-conflict-kind-other = other
server-file-browser-upload-conflict-more = …and { $count } more
server-file-browser-upload-verify-missing = Verification failed: missing { $path } on remote
server-file-browser-upload-verify-size = Verification failed: size mismatch for { $path }
workspace-left-panel-close-panel = Close panel
workspace-tabs-panel-tooltip = Tabs panel
workspace-tools-panel-tooltip = Tools panel
workspace-agent-management-panel-tooltip = Agent management panel
workspace-code-review-panel-tooltip = Code review panel
workspace-notifications-tooltip = Notifications
workspace-new-tab-tooltip = New Tab
workspace-tab-configs-tooltip = Tab configs
workspace-offline-tooltip = Some features may be unavailable offline
workspace-right-panel-open-repository = Open repository
workspace-right-panel-open-repository-tooltip = Navigate to a repo and initialize it for coding
workspace-right-panel-close-panel = Close panel
workspace-right-panel-code-review = Code review
workspace-right-panel-minimize = Minimize
workspace-right-panel-maximize = Maximize
terminal-pane-new-agent-conversation-title = New agent conversation
vertical-tabs-no-tabs-open = No tabs open
vertical-tabs-untitled-tab = Untitled tab
vertical-tabs-view-options-tooltip = View options
vertical-tabs-new-session = New session
vertical-tabs-terminal-kind-oz = ZapNG Agent
vertical-tabs-pane-kind-terminal = Terminal
vertical-tabs-pane-kind-code = Code
vertical-tabs-pane-kind-code-diff = Code Diff
vertical-tabs-pane-kind-file = File
vertical-tabs-pane-kind-notebook = Notebook
vertical-tabs-pane-kind-workflow = Workflow
vertical-tabs-pane-kind-environment-variables = Environment Variables
vertical-tabs-pane-kind-environments = Environments
vertical-tabs-pane-kind-rules = Rules
vertical-tabs-pane-kind-plan = Plan
vertical-tabs-pane-kind-execution-profile = Execution Profile
vertical-tabs-pane-kind-other = Other
vertical-tabs-setting-view-as = View as
vertical-tabs-setting-panes = Panes
vertical-tabs-setting-tabs = Tabs
vertical-tabs-setting-tab-item = Tab item
vertical-tabs-setting-focused-session = Focused session
vertical-tabs-setting-summary = Summary
vertical-tabs-setting-density = Density
vertical-tabs-setting-pane-title-as = Pane title as
vertical-tabs-setting-command-conversation = Command / Conversation
vertical-tabs-setting-working-directory = Working Directory
vertical-tabs-setting-branch = Branch
vertical-tabs-setting-additional-metadata = Additional metadata
vertical-tabs-setting-show = Show
vertical-tabs-setting-pr-link-requires-gh = Requires the GitHub CLI to be installed and authenticated
vertical-tabs-setting-pr-link = PR link
vertical-tabs-setting-diff-stats = Diff stats
vertical-tabs-setting-show-details-on-hover = Show details on hover
workspace-right-panel-unknown = Unknown
global-search-placeholder = Search in files
global-search-toggle-case-sensitivity = Toggle Case Sensitivity
global-search-toggle-regex = Toggle Regex
global-search-label = Search
global-search-no-results-gitignore = No results found. Review your gitignore files.
global-search-result-count-one = 1 result in { $files } { $files ->
        [one] file
       *[other] files
    }
global-search-result-count-many = { $n } results in { $files } { $files ->
        [one] file
       *[other] files
    }
global-search-subset-warning = The result set only contains a subset of all matches. Be more specific in your search to narrow down results.
global-search-title = Global search
global-search-description = Search in files across your current directories.
global-search-unavailable-title = Global search unavailable
global-search-unavailable-description = Global search requires access to your local workspace. Open a new session or navigate to an active session to view.
global-search-remote-description = Global search requires access to your local workspace, which isn't supported in remote sessions
global-search-remote-loading-title = Connecting to remote session
global-search-remote-loading-description = Global search will be available once the connection is ready.
global-search-failed = Global search failed.

# Wasm NUX dialog (app/src/wasm_nux_dialog.rs)
wasm-nux-open-desktop-title = Open in ZapNG Desktop?
wasm-nux-open-desktop-detail = Future links will automatically open on desktop.
wasm-nux-open-desktop-confirm = Open in ZapNG
wasm-nux-download-title = Download ZapNG Desktop?
wasm-nux-download-description = ZapNG is the intelligent terminal with AI and your dev team's knowledge built-in.
wasm-nux-learn-more = Learn more
wasm-nux-download-confirm = Download
wasm-nux-object-kind-drive-objects = ZapNG Drive objects
wasm-nux-object-kind-warp-links = ZapNG links
wasm-nux-always-open-on-web-title = Always open { $object_kind } on the web?
wasm-nux-always-open-on-web-detail = You can change this at any time in settings.
wasm-nux-yes = Yes

# Auth override warning (app/src/auth/auth_override_warning_body.rs)
auth-override-warning-title = New login detected
auth-override-warning-confirm-title = Delete personal ZapNG Drive objects and preferences?
auth-override-warning-description = It looks like you logged into a ZapNG account through a web browser. If you continue, any personal ZapNG Drive objects and preferences from this anonymous session will be permanently deleted.
auth-override-warning-cannot-undo = This cannot be undone.
auth-override-warning-export = Export your data
auth-override-warning-export-description =  to import later.
auth-override-warning-cancel = Cancel
auth-override-warning-continue = Continue
auth-override-warning-accessibility-help = ZapNG has detected a new login from a web browser. Press escape to cancel and continue using ZapNG without login.

# Auth SSO link/login failures/paste token/logout/offline/privacy
auth-needs-sso-link-button = Link SSO
auth-needs-sso-link-title = Your organization has enabled SSO for your account
auth-needs-sso-link-detail = Click the button below to link your ZapNG account to your SSO provider.
auth-login-failure-troubleshooting-prefix =  Not the first time? See our
auth-login-failure-troubleshooting-link =  troubleshooting docs
auth-login-failure-troubleshooting-suffix = .
auth-login-failure-invalid-token = An invalid auth token was entered into the modal.
auth-login-failure-copy-token-manually = Failed to log in. Try manually copying the auth token from the authentication web page and pasting into the modal.
auth-login-failure-login-request = Request to log in failed.
auth-login-failure-signup-request = Request to sign up failed.
auth-login-failure-wrong-redirect-url = The redirect URL pasted did not originate from this app. Please click the button below to try again.
auth-paste-token-placeholder = Enter auth token
auth-paste-token-title = Paste your auth token below
auth-paste-token-detail = Paste your auth token from the browser to get complete login.
auth-paste-token-cancel = Cancel
auth-paste-token-continue = Continue
auth-offline-first-use-description = You are currently offline. An internet connection is required to use ZapNG for the first time.
auth-offline-first-use-learn-more = Learn more
auth-offline-overlay-title = Using ZapNG Offline
auth-offline-overlay-paragraph-1 = ZapNG can be used offline for local terminal and agent workflows.
auth-offline-overlay-paragraph-2 = Some setup flows may still need an internet connection when they depend on external providers.
auth-offline-overlay-paragraph-3 = Logged-out usage keeps local workflows on this machine.
auth-offline-overlay-dismiss = Dismiss
auth-privacy-settings-title = Privacy Settings
auth-privacy-settings-done = Done
auth-privacy-settings-help-improve = Help improve ZapNG
auth-privacy-settings-help-improve-description = High-level feature usage data helps ZapNG's product team prioritize the roadmap.
auth-privacy-settings-learn-more = Learn more
auth-privacy-settings-send-crash-reports = Send crash reports
auth-privacy-settings-crash-reports-description = Crash reporting helps ZapNG's engineering team understand stability and improve performance.
auth-logout-confirm = Yes, log out
auth-logout-show-running-processes = Show running processes
auth-logout-cancel = Cancel
auth-logout-title = Log out?
auth-logout-running-processes-warning = You have { $count } { $count ->
        [one] process
       *[other] processes
    } running.
auth-logout-shared-sessions-warning = You have { $count } remote { $count ->
        [one] session
       *[other] sessions
    }.
auth-logout-unsynced-drive-objects-warning = You have { $count } unsynced ZapNG Drive { $count ->
        [one] object
       *[other] objects
    }. Logging out will cause you to lose the { $count ->
        [one] object
       *[other] objects
    }.
auth-logout-unsaved-files-warning = You have { $count } unsaved { $count ->
        [one] file
       *[other] files
    }. Logging out will cause you to lose the { $count ->
        [one] file
       *[other] files
    }.

# CLI agent plugin instructions
cli-agent-plugin-run-on-remote = Be sure to run these commands on your remote machine.
cli-agent-plugin-codex-install-title = Enable ZapNG Notifications for Codex
cli-agent-plugin-codex-install-subtitle = Update Codex to the latest version, then enable in-focus notifications so ZapNG can display them while you work.
cli-agent-plugin-codex-update-step = Update Codex to the latest version.
cli-agent-plugin-codex-notification-step = Set the notification condition to "always" in your Codex config. Open or create ~/.codex/config.toml and add:
cli-agent-plugin-codex-restart-note = Restart Codex to apply the changes.
cli-agent-plugin-deepseek-install-title = Enable ZapNG Notifications for DeepSeek
cli-agent-plugin-deepseek-install-subtitle = Add the following to your DeepSeek config file (~/.deepseek/config.toml) to enable turn-completion notifications.
cli-agent-plugin-deepseek-notification-step = Set the notification condition to "always" in ~/.deepseek/config.toml:
cli-agent-plugin-deepseek-restart-note = Restart DeepSeek to apply the changes.
cli-agent-plugin-claude-install-title = Install ZapNG Plugin for Claude Code
cli-agent-plugin-claude-install-subtitle = Ensure that jq is installed on your machine. Then, run these commands.
cli-agent-plugin-claude-add-marketplace-step = Add the Warp plugin marketplace repository
cli-agent-plugin-install-warp-plugin-step = Install the Warp plugin
cli-agent-plugin-claude-restart-note = Restart Claude Code to activate the plugin.
cli-agent-plugin-claude-known-issues-note = There are some known issues with Claude Code's plugin system. If the plugin is not found after step 1, you can try manually adding an "extraKnownMarketplaces" entry to ~/.claude/settings.json.
cli-agent-plugin-claude-update-title = Update ZapNG Plugin for Claude Code
cli-agent-plugin-run-following-commands = Run the following commands.
cli-agent-plugin-remove-existing-marketplace-step = Remove the existing marketplace (if present)
cli-agent-plugin-readd-marketplace-step = Re-add the marketplace
cli-agent-plugin-install-latest-version-step = Install the latest plugin version
cli-agent-plugin-claude-restart-update-note = Restart Claude Code to activate the update.
cli-agent-plugin-gemini-install-title = Install ZapNG Plugin for Gemini CLI
cli-agent-plugin-gemini-run-command-restart = Run the following command, then restart Gemini CLI.
cli-agent-plugin-install-warp-extension-step = Install the Warp extension
cli-agent-plugin-gemini-restart-note = Restart Gemini CLI to activate the plugin.
cli-agent-plugin-gemini-update-title = Update ZapNG Plugin for Gemini CLI
cli-agent-plugin-update-warp-extension-step = Update the Warp extension
cli-agent-plugin-gemini-restart-update-note = Restart Gemini CLI to activate the update.
cli-agent-plugin-opencode-install-title = Install ZapNG Plugin for OpenCode
cli-agent-plugin-opencode-install-subtitle = Add the Warp plugin to your OpenCode configuration, then restart OpenCode.
cli-agent-plugin-opencode-open-config-step = Open or create your opencode.json. This can be in your project root, or the global config path:
cli-agent-plugin-opencode-add-plugin-step = Add "@warp-dot-dev/opencode-warp" to the "plugin" array in the top-level JSON object:
cli-agent-plugin-opencode-restart-note = Restart OpenCode to activate the plugin.
cli-agent-plugin-opencode-update-title = Update ZapNG Plugin for OpenCode
cli-agent-plugin-opencode-update-subtitle = Pin the plugin to the latest version in your opencode.json. OpenCode caches plugins per version spec, so changing the pin forces it to re-fetch on restart.
cli-agent-plugin-opencode-replace-plugin-step = Replace the existing "@warp-dot-dev/opencode-warp" entry in the "plugin" array with the explicit version:
cli-agent-plugin-opencode-restart-update-note = Restart OpenCode to load the updated plugin.

# Remaining visible UI strings
ai-ask-user-questions-unavailable = Questions unavailable
ai-ask-user-questions-skipped-auto-approve = Questions skipped due to auto-approve
terminal-bootstrapping-checking = Checking...
terminal-bootstrapping-installing-progress = Installing... ({ $p }%)
terminal-bootstrapping-installing = Installing...
terminal-bootstrapping-updating = Updating...
terminal-bootstrapping-initializing = Initializing...
terminal-bootstrapping-installing-warp-ssh-extension-progress = Installing ZapNG SSH Extension... ({ $p }%)
terminal-bootstrapping-installing-warp-ssh-extension = Installing ZapNG SSH Extension...
terminal-bootstrapping-updating-warp-ssh-extension = Updating ZapNG SSH Extension...
terminal-bootstrapping-starting-shell-name = Starting { $shell }...
agent-tip-prefix = Tip:
agent-tip-slash-menu = `/` to open the slash-command menu and access quick agent actions.
agent-tip-toggle-input-mode = <keybinding> to toggle natural language detection and switch between agent and terminal input.
agent-tip-plan = `/plan` <prompt> to create a plan for the agent before executing.
agent-tip-command-palette = <keybinding> to open the Command Palette and access ZapNG actions and shortcuts.
agent-tip-warp-drive = Store reusable workflows, notebooks, and prompts in your
agent-tip-redirect-running-agent = Enter a new prompt to redirect the agent while it's running.
agent-tip-add-context = `@` to add context from files, blocks, or ZapNG Drive objects to your prompt.
agent-tip-attach-prior-output = <keybinding> to attach the prior command output as agent context.
agent-tip-init-index = `/init` to index the repo so the agent can understand your codebase.
agent-tip-agent-profiles = Add agent profiles to customize permissions and models per session.
agent-tip-fork-block = Right-click a block to fork the conversation from that point.
agent-tip-copy-output = Right-click a block to copy a conversation's output.
agent-tip-drag-image = Drag an image into the pane to attach it as agent context.
agent-tip-interactive-tools = Prompt the agent to control interactive tools like node, python, postgres, gdb, or vim.
agent-tip-code-review-panel = <keybinding> to open the code review panel and review the agent's changes.
agent-tip-add-mcp = `/add-mcp` to add an MCP server to your workspace.
agent-tip-open-mcp-servers = `/open-mcp-servers` to view and manage local MCP servers.
agent-tip-add-prompt = `/add-prompt` to create a reusable prompt for repeatable workflows.
agent-tip-add-rule = `/add-rule` to create a global agent rule.
agent-tip-fork = `/fork` to create a fresh copy of the current conversation, optionally with a new prompt.
agent-tip-open-code-review = `/open-code-review` to open the code review panel and inspect agent-generated diffs.
agent-tip-new-conversation = `/new` to start a new agent conversation with clean context.
agent-tip-compact = `/compact` to summarize the current conversation and free up space in the context window.
agent-tip-usage = `/usage` to show your current AI credits usage.
agent-tip-oz-headless = Use the `zap-ng` command to run the ZapNG Agent in headless mode, useful for remote machines.
agent-tip-selected-text-context = Right-click selected text to attach it as agent context.
agent-tip-project-rules = Use `AGENTS.md` or `CLAUDE.md` to apply project-scoped rules.
agent-tip-url-context = Paste a URL to attach that webpage as context for the agent.
agent-tip-warpify-ssh = Warpify a remote SSH session to enable the ZapNG Agent inside that environment.
agent-tip-switch-profiles = Switch agent profiles to quickly change models and agent permissions.
agent-tip-init-rules = `/init` to generate a `WARP.md` file and define project rules for the agent.
agent-tip-auto-approve = <keybinding> to auto-approve the agent's commands and diffs for the rest of the session.
agent-tip-desktop-notifications = Enable desktop notifications to get an alert when an agent needs your attention.
agent-tip-cancel-task = <keybinding> to cancel the current agent task.
agent-tip-action-open-palette = Open palette
agent-tip-action-warp-drive = ZapNG Drive.
agent-tip-action-show-diff-view = Show diff view
agent-tip-voice-input = Hold <keybinding> to speak your prompt directly to the agent.
hoa-welcome-banner-title = Introducing universal agent support: level up any coding agent with ZapNG
hoa-feature-vertical-tabs-title = Vertical tabs
hoa-feature-vertical-tabs-description = Rich tab titles and metadata like git branch, worktree, and PR. Fully customizable.
hoa-feature-tab-configs-title = Tab configs
hoa-feature-tab-configs-description = Tab-level schema to set your directory, startup commands, theme, and worktree with one click
hoa-feature-agent-inbox-title = Agent inbox
hoa-feature-agent-inbox-description = Notifications when any agent needs your attention, also accessible in a central inbox
hoa-feature-native-code-review-title = Native code review
hoa-feature-native-code-review-description = Send inline comments from ZapNG's code review directly to Claude Code, Codex, or OpenCode
resource-center-whats-new-section = What's New?
resource-center-getting-started-section = Getting Started
resource-center-maximize-warp-section = Maximize ZapNG
resource-center-advanced-setup-section = Advanced Setup
resource-center-create-first-block-title = Create your first block
resource-center-create-first-block-description = Run a command to see your command and output grouped.
resource-center-navigate-blocks-title = Navigate blocks
resource-center-navigate-blocks-description = Click to select a block and navigate with arrow keys.
resource-center-block-action-title = Take an action on block
resource-center-block-action-description = Right click on a block to copy/paste, share, more.
resource-center-command-palette-title = Open command palette
resource-center-command-palette-description = Access all of ZapNG via the keyboard.
resource-center-set-theme-title = Set your theme
resource-center-set-theme-description = Make ZapNG your own by choosing a theme.
resource-center-command-search-title = Command search
resource-center-command-search-description = Find and run previously executed commands, workflows, and more.
resource-center-ai-command-search-title = AI command search
resource-center-ai-command-search-description = Generate shell commands with natural language.
resource-center-split-panes-title = Split panes
resource-center-split-panes-description = Split tabs into multiple panes to make your ideal layout.
resource-center-launch-configuration-title = Launch configuration
resource-center-launch-configuration-description = Save your current configuration of windows, tabs, and panes.
notebook-link-new-session = New session
notebook-link-new-session-tooltip = Open a new terminal session in this directory
notebook-link-open-terminal-session = Open in terminal session
notebook-link-open-in-editor = Open in editor
notebook-link-edit-markdown-file = Edit Markdown file
auth-token-placeholder = Auth Token
sharing-inherited-from-prefix = Inherited from {" "}
sharing-inherited-permission-label = Inherited permission
sharing-inherited-permissions-edit-parent-tooltip = Edit inherited permissions on the parent folder
sharing-inherited-permissions-cannot-edit-tooltip = Cannot edit inherited permissions
command-palette-navigation-running = Running...
command-palette-navigation-completed-over-hour = Completed over 1 hour ago
command-palette-navigation-completed-minute-ago = Completed { $mins } minute ago
command-palette-navigation-completed-minutes-ago = Completed { $mins } minutes ago
command-palette-navigation-no-timestamp = No timestamp found
command-palette-navigation-completed = Completed
command-palette-navigation-empty-session = Empty Session
terminal-history-tab-commands = Commands
terminal-history-tab-prompts = Prompts
common-current = Current
auth-browser-token-placeholder = Browser auth token
requested-script-expand-to-show = Expand to show script
common-hide = Hide
terminal-message-new-conversation = {" "}new conversation
terminal-message-new-conversation-with-blocks = { $others ->
        [0] {" "}new conversation with `{ $command }` attached
        [one] {" "}new conversation with `{ $command }` and 1 other command attached
       *[other] {" "}new conversation with `{ $command }` and { $others } other commands attached
    }
terminal-message-new-conversation-with-selection = {" "}new conversation with text selection attached
agent-message-bar-again-send-to-agent = again to send to agent

# =============================================================================
# SECTION: remaining-ui-surfaces (Owner: codex-i18n-remaining-ui-surfaces)
# Files: onboarding slides, auth modal, voice, launch configs, notebook file state,
#        resource center, theme picker, terminal banners, AI footer/tool output
# =============================================================================

onboarding-intention-title = Welcome to ZapNG
onboarding-intention-subtitle = How do you want to work?
onboarding-intention-agent-title = Build faster with agents
onboarding-intention-agent-description = Get AI features to accelerate terminal and agent-driven workflows:
onboarding-intention-terminal-title = Just use the terminal
onboarding-intention-terminal-badge = No AI features
onboarding-intention-terminal-description = A modern terminal optimized for speed, context, and control without AI.
onboarding-ai-feature-warp-agents = ZapNG agents
onboarding-ai-feature-frontier-models = Use frontier and open-weight models with ZapNG Agent
onboarding-ai-feature-fix-terminal-errors = Automatically diagnose and fix terminal errors
onboarding-ai-feature-agentic-control = Agentic control of long-running commands and TUIs
onboarding-ai-feature-code-diffs = Review code diffs and send comments directly to agents
onboarding-ai-feature-oz-cloud-agents-platform = ZapNG local agents platform
onboarding-ai-feature-next-command-predictions = Next command predictions
onboarding-ai-feature-prompt-suggestions = Prompt suggestions
onboarding-ai-feature-remote-control-agents = Remote control for Claude Code, Codex, and other agents
onboarding-ai-feature-agents-over-ssh = Agents over SSH
onboarding-agent-title = Customize your ZapNG Agent
onboarding-agent-subtitle = Select your in-app agent's defaults.
onboarding-agent-default-model = Default model
onboarding-agent-autonomy = Autonomy
onboarding-agent-set-by-team-workspace = Managed by local workspace policy
onboarding-agent-team-workspace-autonomy-description = Autonomy settings are configured by the local workspace policy.
onboarding-agent-autonomy-full-title = Full
onboarding-agent-autonomy-full-subtitle = Runs commands, writes code, and reads files without asking.
onboarding-agent-autonomy-partial-title = Partial
onboarding-agent-autonomy-partial-subtitle = Can plan, read files, and execute low-risk commands. Asks before making any changes or executing sensitive commands.
onboarding-agent-autonomy-none-title = None
onboarding-agent-autonomy-none-subtitle = Takes no actions without your approval.
onboarding-agent-disable-warp-agent = Disable ZapNG Agent
onboarding-project-title = Open a project
onboarding-project-subtitle = Set up a project to optimize it for coding in ZapNG.
onboarding-project-open-local-folder = Open local folder
onboarding-project-initialize-automatically = Initialize project automatically
onboarding-project-initialize-description = Prepares the project environment, builds an index of your code, and generates project rules—giving the agent deeper understanding and better performance.
onboarding-intro-already-have-account = Already have an account?{" "}
onboarding-intro-subtitle = A modern terminal with state of the art agents built in.
onboarding-get-started = Get started
onboarding-theme-title = Choose a theme
onboarding-theme-subtitle = Click or use arrow keys to select, Enter to confirm.
onboarding-theme-sync-with-os = Sync light/dark theme with OS
onboarding-third-party-title = Customize third party agents
onboarding-third-party-subtitle = Select defaults for using agents like Claude Code, Codex, and Gemini.
onboarding-third-party-cli-toolbar = CLI agent toolbar
onboarding-third-party-notifications = Notifications
onboarding-customize-title = Customize your ZapNG
onboarding-customize-subtitle = Tailor your features and UI to your working style.
onboarding-customize-tab-styling = Tab styling
onboarding-customize-vertical = Vertical
onboarding-customize-horizontal = Horizontal
onboarding-customize-conversation-history = Conversation history
onboarding-customize-file-explorer = File explorer
onboarding-customize-global-file-search = Global file search
onboarding-customize-warp-drive = ZapNG Drive
onboarding-customize-tools-panel = Tools panel
onboarding-customize-code-review = Code review

auth-opt-out-line-1 = ZapNG stores onboarding choices locally.
auth-opt-out-line-2-prefix = You can adjust your{" "}
auth-privacy-settings-prefix = You can adjust your{" "}
auth-privacy-settings-ai-prefix = You can adjust your local AI preferences in{" "}
auth-privacy-settings = Privacy Settings
auth-local-privacy-note = ZapNG stores onboarding choices locally on this device.
auth-terms-prefix = Continuing keeps this setup on your device.{" "}
auth-terms-of-service = Local setup
auth-log-in = Log in
auth-paste-token-from-browser = Click here to paste your token from the browser
auth-login-slide-title-warp-drive = Get started with ZapNG Drive
auth-login-slide-title-ai = Get started with AI
auth-login-slide-subtitle-warp-drive = Connect your account to save and share notebooks, workflows, and more across devices.
auth-login-slide-subtitle-ai = Connect your account to enable AI-powered planning, coding, and automation.
auth-disable-warp-drive = Disable ZapNG Drive
auth-disable-ai-features = Disable AI features
auth-enable-warp-drive = Enable ZapNG Drive
auth-enable-ai-features = Enable AI features
auth-browser-sign-in-one-line-title = Sign in on your browser to continue
auth-open-page-manually-line-prefix = {" "}and open
auth-open-page-manually-line-suffix = the page manually.
auth-disable-warp-drive-confirm-title = Are you sure you want to disable ZapNG Drive?
auth-disable-ai-features-confirm-title = Are you sure you want to disable AI features?
auth-disable-warp-drive-confirm-body = ZapNG Drive lets you save workflows and knowledge across devices and share them with your team. By continuing, you won't have access to the following features:
auth-disable-ai-features-confirm-body = ZapNG is better with AI. By continuing, you won't have access to any of the following features:
auth-feature-session-sharing = Session Sharing
auth-sign-up = Continue locally
auth-sign-in = Sign in
auth-already-have-account = Already have an account?{" "}
auth-dont-want-sign-in-now = Don't want to sign in right now?{" "}
auth-skip-for-now = Skip for now
auth-skip-login-confirm-title = Are you sure you want to skip login?
auth-skip-login-confirm-line-1 = You can sign up later, but some features, such as AI,
auth-skip-login-confirm-line-2-prefix = are only available to logged-in users.{" "}
auth-yes-skip-login = Yes, skip login
auth-require-login-ai-collaboration = Local AI features do not require a ZapNG account.
auth-require-login-drive-limit = ZapNG Drive objects are stored locally in ZapNG.
auth-require-login-share = Sharing is unavailable in local ZapNG builds.
auth-welcome-title = Welcome to ZapNG!
auth-sign-up-for-warp = Continue in ZapNG
auth-browser-sign-in-title = Sign in on your browser{"\u000A"}to continue
auth-open-page-manually-suffix = and open the page manually.

voice-try-input = Try Voice Input
voice-input-enabled-toast = Voice input is enabled. You can also press and hold the `{ $key }` key to activate voice input (configure in Settings > AI > Voice)
voice-input-microphone-access-error = Failed to start voice input (you may need to enable Microphone access)
voice-transcription-disabled-microphone = Voice transcription is disabled because Microphone access was not granted.
voice-transcription = Voice transcription
voice-transcription-hold-key = Voice transcription (hold `{ $key }` key)

get-started-welcome-title = Welcome to ZapNG
get-started-subtitle = The Agentic Development Environment
theme-creator-theme-name = Theme name
theme-creator-background-color = Background color
theme-creator-image-subheader = Automatically generate a theme based on extracted colors from an image (.png, .jpg).
theme-creator-select-image = Select an image
theme-creator-selecting-image = Selecting image...
theme-creator-select-new-image = Select a new image
theme-creator-create-theme = Create theme
theme-creator-process-image-failed = Failed to process selected image. Please try again with a different image.
theme-chooser-current-description = Change your current theme.
theme-chooser-light-description = Pick a theme for when your system is in light mode.
theme-chooser-dark-description = Pick a theme for when your system is in dark mode.
theme-chooser-no-matching-themes = No matching themes!
resource-center-keyboard-shortcuts = Keyboard Shortcuts
resource-center-keybindings-essentials = Essentials
resource-center-keybindings-blocks = Blocks
resource-center-keybindings-input-editor = Input Editor
resource-center-keybindings-terminal = Terminal
resource-center-keybindings-fundamentals = Fundamentals

launch-config-save-success-prefix = Saved successfully to{" "}
launch-config-save-failure-already-exists = Failed to save. A launch configuration with the same name already exists.
launch-config-save-failure-other = An issue was encountered while saving.
launch-config-save-configuration = Save Configuration
launch-config-open-yaml-file = Open YAML File
launch-config-save-current-configuration = Save Current Configuration
launch-config-link-to-documentation = Link to Documentation
launch-config-save-modal-a11y-title = Save Config Modal
launch-config-save-modal-a11y-description = Type the name of the file to which you want to save your current configuration of windows, tabs, and panes. Use enter to save the launch configuration, esc to quit the save configuration modal.
launch-config-save-description-no-keybinding = This will save your current configuration of windows, tabs and panes to a file so you can easily open it again.
launch-config-save-description-with-keybinding = This will save your current configuration of windows, tabs and panes to a file so you can easily open it again with { $keybinding }.
launch-config-yaml-saved-to-prefix = {"\u000A"}The YAML file is saved to{" "}
notebook-file-could-not-read = Could not read { $name }
notebook-file-loading = Loading { $name }...
notebook-file-missing-source = Missing source file

terminal-shared-session-reconnecting = Offline, trying to reconnect...
terminal-banner-p10k-supported = Powerlevel10k now supports ZapNG!{"  "}
terminal-banner-p10k-older-version-prefix = You seem to be running an older (unsupported) version, please follow{" "}
terminal-banner-these-instructions = these instructions
terminal-banner-update-latest-suffix = {" "}to update to the latest version.
terminal-banner-pure-unsupported = Pure is not yet supported in ZapNG. You might consider one of the supported prompts as an alternative.{"  "}
terminal-loading-session = Loading session...

ai-footer-hide-rich-input = Hide Rich Input
ai-footer-choose-environment = Choose an environment
ai-footer-agent-environment = Agent environment
ai-footer-enable-terminal-command-autodetection = Enable terminal command autodetection
ai-footer-disable-terminal-command-autodetection = Disable terminal command autodetection
ai-footer-turn-off-auto-approve-agent-actions = Turn off auto-approve all agent actions
ai-footer-auto-approve-agent-actions-for-task = Auto-approve all agent actions for this task
ai-footer-start-remote-control = Start remote control
ai-footer-login-required-remote-control = Log in to use /remote-control
ai-footer-see-logs-for-details = See logs for details
ai-footer-plugin-installed-restart-session = Warp plugin installed. Please restart the session to activate.
ai-footer-installing-warp-plugin = Installing Warp plugin...
ai-footer-failed-install-warp-plugin = Failed to install Warp plugin
ai-footer-plugin-updated-restart-session = Warp plugin updated. Please restart the session to activate.
ai-footer-updating-warp-plugin = Updating Warp plugin...
ai-footer-failed-update-warp-plugin = Failed to update Warp plugin
voice-input-limit-reached = Voice input limit reached
voice-input-transcription-failed = Failed to transcribe voice input
ai-toolbar-context-chip = Context Chip
ai-toolbar-model-selector = Model Selector
ai-toolbar-autodetection = Autodetection
ai-toolbar-voice-input = Voice Input
ai-toolbar-attach-file = Attach File
ai-toolbar-context-usage = Context Usage
ai-toolbar-conversation-usage = Conversation Usage
ai-toolbar-file-explorer = File Explorer
ai-toolbar-rich-input = Rich Input
ai-toolbar-fast-forward = Fast Forward
ai-tool-output-grep-for = Grep for{" "}
ai-tool-output-grepping-for = Grepping for{" "}
ai-tool-output-in-path-cancelled = {" "}in { $path } cancelled
ai-tool-output-in-path = {" "}in { $path }
ai-tool-output-grep-patterns-cancelled = Cancelled grep for the following patterns in { $path }
ai-tool-output-grep-patterns-queued = Grep for the following patterns in { $path }
ai-tool-output-grep-patterns-running = Grepping for the following patterns in { $path }
ai-tool-output-search-files-match = Search for files that match{" "}
ai-tool-output-finding-files-match = Finding files that match{" "}
ai-tool-output-file-patterns-cancelled = Cancelled search for files that match the following patterns in { $path }
ai-tool-output-file-patterns-queued = Find files that match the following patterns in { $path }
ai-tool-output-file-patterns-running = Finding files that match the following patterns in { $path }
ai-tool-output-listing-messages = Listing messages
ai-tool-output-grepping-patterns = Grepping for patterns
ai-tool-output-grepping-patterns-with-query = Grepping for patterns: { $query }
ai-tool-output-reading-messages = Reading { $count } messages

code-review-discard-uncommitted-changes-title = Discard uncommitted changes?
code-review-discard-file-uncommitted-changes-title = Discard all uncommitted changes to file?
code-review-discard-all-changes-title = Discard all changes?
code-review-discard-file-changes-title = Discard all changes to file?
code-review-discard-uncommitted-changes-description = You're about to discard all local changes that haven't been committed.
code-review-discard-file-uncommitted-changes-description = This will restore this file to the last committed version and discard local edits.
code-review-discard-all-changes-description = You're about to discard all committed and uncommitted changes.
code-review-discard-file-main-branch-description = This will restore this file to the main branch version and discard all committed and uncommitted edits.
code-review-discard-file-branch-description = This will reset this file to the { $branch } branch version and discard all committed and uncommitted edits.
code-review-stash-changes = Stash changes
code-review-no-changes-to-commit = No changes to commit

code-review-commit-changes-locally = Commit changes locally
code-review-push-commits-to-remote = Push commits to remote
code-review-create-pull-request = Create a pull request
code-review-view-pr-on-github = View pull request on GitHub
code-review-publish-branch-to-remote = Publish branch to remote
code-review-no-git-actions-available = No git actions available
command-search-out-of-credits-contact-admin = Looks like you're out of credits. Contact a team admin to upgrade for more credits.
command-search-out-of-credits-prefix = Looks like you're out of credits.{" "}
command-search-for-more-credits-suffix = {" "}for more credits.
search-not-visible-to-other-users = Not visible to other users
sharing-invite = Invite
sharing-who-has-access = Who has access
terminal-shared-session-cancel-request = Cancel request
terminal-shared-session-continue-sharing = Continue sharing
settings-import-reset-to-warp-defaults = Reset to ZapNG defaults
settings-import-type-theme = Theme
settings-import-type-theme-with-comma = Theme,
settings-import-type-option-as-meta = Option as Meta
settings-import-type-mouse-scroll-reporting = Mouse/Scroll Reporting
settings-import-type-font = Font
settings-import-type-default-shell = Default Shell
settings-import-type-working-directory = Working Directory
settings-import-type-global-hotkey = Global hotkey
settings-import-type-window-dimensions = Window Dimensions
settings-import-type-copy-on-select = Copy On Select
settings-import-type-window-opacity = Window Opacity
settings-import-type-cursor-blinking = Cursor Blinking
settings-import-one-other-setting = 1 other setting
settings-import-other-settings = { $count } other settings
workflow-argument-editor-helper = Fill out the arguments in this workflow and copy it to run in your terminal session
workflow-add-environment-variables = Add environment variables
workflow-environment-variables = Environment variables
workflow-new-environment-variables = New environment variables
ai-history-completed-successfully = Completed successfully
ai-history-pending = Pending
ai-history-cancelled-by-user = Cancelled by user
ai-block-always-allow = Always allow
ai-cancel-summarization = Cancel summarization
ai-continue-summarization = Continue summarization
ai-dont-show-suggested-code-banners-again = Don't show me suggested code banners again
ai-inline-code-diff-no-file-name = No file name
ai-tool-call-cancelled = Tool call was cancelled
ai-mcp-tree-request = Request
ai-mcp-tree-response = Response
ai-mcp-tree-no-arguments = (no arguments)
ai-mcp-tree-error = Error: { $error }
ai-mcp-tree-cancelled = Cancelled
ai-mcp-tree-copy-json = Copy JSON
ai-requested-command-explain = Explain
ai-requested-command-blacklisted = Blocked: this command is on your command deny list.
ai-remember-approval-in-pane = Don't ask again in this pane
ai-external-question-title = { $agent } asks for approval
ai-external-edit-edited = Edited
ai-external-edit-created = Created
ai-external-edit-deleted = Deleted
ai-external-edit-moved = Moved
ai-external-edit-editing = Editing
ai-external-edit-creating = Creating
ai-external-edit-deleting = Deleting
ai-external-edit-moving = Moving
ai-external-edit-edit-failed = Couldn't edit
ai-external-edit-create-failed = Couldn't create
ai-external-edit-delete-failed = Couldn't delete
ai-external-edit-move-failed = Couldn't move
ai-external-edit-edit-cancelled = Edit cancelled
ai-external-edit-create-cancelled = Creation cancelled
ai-external-edit-delete-cancelled = Deletion cancelled
ai-external-edit-move-cancelled = Move cancelled
ai-command-explanation-loading = Asking { $model } to explain this command…
ai-command-explanation-failed = Could not explain this command: { $error }
ai-command-explanation-no-model = no AI provider is configured for the agent.
ai-command-explanation-risk-low = Low risk
ai-command-explanation-risk-medium = Medium risk
ai-command-explanation-risk-high = High risk
ai-command-explanation-footer = Explained by { $model }. Explaining does not approve or run the command, and the agent does not see it.
ai-tool-call-invalid-arguments = The call to { $tool } was rejected because its arguments were invalid. The agent was asked to retry.
ai-tool-call-invalid-arguments-unknown-tool = A tool call was rejected because its arguments were invalid. The agent was asked to retry.
ai-agent-view-open-in-different-pane = Open in different pane
passive-suggestion-feature-or-bug-label = Code a feature or fix a bug in {1}
passive-suggestion-help-feature-or-bug-label = Help me code a feature or fix a bug in {1}
passive-suggestion-implement-feature-or-bug-query = Implement a feature or fix a bug in {1}. Ask me for all the details you need.
passive-suggestion-create-pull-request-query = Help me create a pull request.
passive-suggestion-start-new-project-label = Help me start a new project
passive-suggestion-start-new-project-query = Help me start a new project. Ask me for all the details you need.
passive-suggestion-node-project-label = Help me start a Node.js project
passive-suggestion-node-project-query = Help me start a Node.js project. Ask me for all the details you need.
passive-suggestion-react-app-label = Help me create a new React app
passive-suggestion-react-app-query = Help me create a new React app called {1}. Ask me for all the details you need.
passive-suggestion-next-app-label = Help me create a new Next.js app
passive-suggestion-next-app-query = Help me create a new Next.js app called {1}. Ask me for all the details you need.
passive-suggestion-rust-project-label = Help me start a Rust project for {1}
passive-suggestion-rust-project-query = Help me start a Rust project for {1}. Ask me for all the details you need.
passive-suggestion-poetry-project-label = Help me start a Poetry project for {1}
passive-suggestion-poetry-project-query = Help me start a Poetry project for {1}. Ask me for all the details you need.
passive-suggestion-django-project-label = Help me start a Django project for {1}
passive-suggestion-django-project-query = Help me start a Django project for {1}. Ask me for all the details you need.
passive-suggestion-rails-app-label = Help me start a Rails app for {1}
passive-suggestion-rails-app-query = Help me start a Rails app for {1}. Ask me for all the details you need.
passive-suggestion-gradle-maven-project-label = Help me start a Gradle/Maven project
passive-suggestion-gradle-maven-project-query = Help me start a Gradle/Maven project. Ask me for all the details you need.
passive-suggestion-go-project-label = Help me start a Go project for {1}
passive-suggestion-go-project-query = Help me start a Go project for {1}. Ask me for all the details you need.
passive-suggestion-swift-project-label = Help me start a Swift project
passive-suggestion-swift-project-query = Help me start a Swift project. Ask me for all the details you need.
passive-suggestion-terraform-config-label = Help me start a Terraform configuration
passive-suggestion-terraform-config-query = Help me start a Terraform configuration. Ask me for all the details you need.
passive-suggestion-prisma-setup-label = Help me set up Prisma in this project
passive-suggestion-prisma-setup-query = Help me set up Prisma in this project.
passive-suggestion-install-dependencies-query = Help me install dependencies for {1}.
passive-suggestion-ruby-project-label = Help me set up a new Ruby project
passive-suggestion-ruby-project-query = Help me set up a new Ruby project. Ask me for all the details you need.
passive-suggestion-modelfile-query = Help me set up a Modelfile for {1}.
passive-suggestion-kubernetes-utilization-query = Help me understand resource utilization in my cluster.
passive-suggestion-kubernetes-inspect-query = Help me inspect Kubernetes resources.
passive-suggestion-docker-containers-query = Help me manage running containers.
passive-suggestion-docker-images-query = Help me manage Docker images.
passive-suggestion-docker-compose-label = Help me manage or troubleshoot {1} with Docker Compose
passive-suggestion-docker-compose-query = Help me manage or troubleshoot {1} with Docker Compose.
passive-suggestion-docker-network-query = Help me configure containers to use {1}.
passive-suggestion-vagrant-box-query = Help me set up or customize a Vagrant box {1}.
passive-suggestion-vagrant-up-query = Help me provision my environment or troubleshoot Vagrant startup.
passive-suggestion-grep-search-query = Help me search code across files for {1}.
passive-suggestion-find-search-query = Help me search code across files with {1}.
passive-suggestion-ssh-keygen-query = Walk me through generating an SSH key.

# =============================================================================
# SECTION: remaining-ui-surfaces (Owner: agent-i18n-remaining)
# Files: app/src/workspace, app/src/terminal, app/src/code, app/src/notebooks,
#        app/src/ai, app/src/settings_view, app/src/workflows, app/src/view_components
# =============================================================================

common-update = Update
common-reject = Reject
common-open-link = Open link
common-open-file = Open file
common-open-folder = Open folder
common-name = Name
common-rule = Rule
common-skip-for-now = Skip for now
common-never = Never
common-save-changes = Save changes
common-do-not-show-again = Do not show again
common-dont-show-again-with-period = Don't show again.
common-refresh = Refresh
common-resource-not-found-or-access-denied = Resource not found or access denied
workspace-close-session = Close session
workspace-auto-reload = Auto-reload
workspace-add-new-repo = {" "}+ Add new repo
workspace-notification-permission-denied-toast = ZapNG doesn't have permission to send desktop notifications.
workspace-troubleshoot-notifications-link = Troubleshoot notifications
workspace-plan-synced-to-warp-drive-toast = Plan synced to your ZapNG Drive
workspace-remote-control-link-copied-toast = Remote control link copied.
workspace-update-now = Update now
workspace-update-warp = Update ZapNG
workspace-app-out-of-date-needs-update = Your app is out of date and needs to update.
workspace-restart-app-and-update-now = Restart app and update now
workspace-sampling-process-toast = Sampling process for 3 seconds...
workspace-version-deprecation-banner = Your app is out of date and some features may not work as expected. Please update immediately.
workspace-version-deprecation-without-permissions-banner = Some ZapNG features may not work as expected without updating immediately, but ZapNG is unable to perform the update.
workspace-new-version-unable-to-update-banner = A new version is available but ZapNG is unable to perform the update.
workspace-new-version-manual-upgrade-banner = ZapNG { $version } is available. Install it with: { $command }
workspace-update-via-command-banner = ZapNG { $version } is available. Updating runs `{ $command }` in a new tab.
workspace-update-installed-banner = ZapNG { $version } is installed. Restart ZapNG to use it.
workspace-restart-to-update = Restart ZapNG
workspace-unable-to-launch-new-installed-version = ZapNG was unable to launch the new installed version.
tab-config-session-type = Session type
terminal-copy-error = Copy error
terminal-authenticate-with-github = Authenticate with GitHub
terminal-create-environment = Create an environment
terminal-regenerate-agents-file = Re-generate AGENTS.md file
terminal-view-index-status = View index status
terminal-shared-session-request-edit-access = Request edit access
terminal-create-team = Create team
terminal-warpify-without-tmux = Warpify without TMUX
terminal-continue-without-warpification = Continue without Warpification
terminal-always-install = Always install
terminal-never-install = Never install
terminal-ssh-report-issue-prefix = We are actively working on improving the stability of SSH in ZapNG. Please consider{" "}
terminal-ssh-report-issue-link = filing an issue
terminal-ssh-report-issue-suffix = {" "}on GitHub so we can better identify the problem.
terminal-ssh-why-need-tmux = Why do I need tmux?
terminal-ssh-file-uploads-title = File Uploads
terminal-ssh-close-upload-session = Close upload session
terminal-ssh-view-upload-session = View upload session
terminal-reveal-secret = Reveal secret
terminal-hide-secret = Hide secret
terminal-copy-secret = Copy secret
terminal-tag-agent-for-assistance = Tag agent for assistance
terminal-save-as-workflow-secrets-tooltip = Blocks containing secrets cannot be saved.
terminal-agent-mode-setup-title = Optimize ZapNG for this codebase?
terminal-agent-mode-setup-description = Unlock smarter, more consistent responses by letting the Agent understand your codebase and generate rules for it. You can also do this at any point by running /init
terminal-agent-mode-setup-optimize = Optimize
terminal-no-active-conversation-to-export = No active conversation to export
terminal-slow-shell-startup-banner-prefix = Seems like your shell is taking a while to start...{"  "}
terminal-more-info = More info
terminal-show-initialization-block = Show initialization block
terminal-shell-process-exited = Shell process exited
terminal-shell-process-could-not-start = Shell process could not start!
terminal-shell-process-exited-prematurely = Shell process exited prematurely!
terminal-shell-premature-subtext = Something went wrong while starting { $shell_detail } and Warpifying it, causing the process to terminate. Warpify script output is displayed here, which may point at a cause.
terminal-file-issue = File issue
notifications-banner-troubleshoot = Troubleshoot
notifications-banner-dismissed-title = We won't show this banner again, but you can always go to Settings to enable notifications.
notifications-banner-disabled-title = Notifications were turned off, but you can always go to Settings to enable notifications.
notifications-banner-enable = Enable
notifications-banner-permissions-accepted-title = Success! You are now ready to receive desktop notifications.
notifications-banner-permissions-denied-title = ZapNG was denied permissions to send you notifications.
notifications-banner-permissions-error-title = Something went wrong while requesting permissions.
notifications-banner-allow-permissions-title = Don't forget to 'Allow' the permissions request to finish setting up notifications.
notifications-banner-configure-notifications = Configure notifications
notifications-banner-set-permissions = Set permissions
ai-edit-api-keys = Edit API Keys
ai-block-manage-agent-permissions = Manage Agent permissions
agent-zero-state-visit-docs = Visit docs
ai-execution-profile-agent-decides = Agent decides
ai-execution-profile-always-ask = Always ask
ai-execution-profile-ask-on-first-write = Ask on first write
ai-execution-profile-never-ask = Never ask
ai-execution-profile-ask-unless-auto-approve = Ask unless auto-approve
code-accept-and-save = Accept and save
code-hunk-label = Hunk:
code-discard-this-version = Discard this version
code-overwrite = Overwrite
code-review-send-to-agent = Send to Agent
code-review-open-pr = Open PR
code-review-pr-created-toast = PR successfully created.
code-review-comments-sent-to-agent = Comments sent to agent
code-review-could-not-submit-comments = Could not submit comments to the agent
code-review-tooltip-view-changes = View changes
code-review-diffs-local-workspaces-only = Diffs only work for local workspaces.
code-review-diffs-git-repositories-only = Diffs only work for git repositories.
code-review-diffs-wsl-unsupported = Diffs don't currently work in WSL.
code-review-generating-commit-message-placeholder = Generating commit message…
code-review-type-commit-message-placeholder = Type a commit message
code-review-committing-loading = Committing…
code-review-commit-message-label = Commit message
code-review-no-non-outdated-comments-to-send = No non-outdated comments to send
code-review-send-diff-comments-to = Send diff comments to { $label }
code-review-ai-must-be-enabled-to-send-comments = AI must be enabled to send comments to Agent
code-review-agent-code-review-requires-ai-credits = Agent code review requires AI credits
code-review-all-terminals-are-busy = All terminals are busy
code-review-send-diff-comments-to-agent = Send diff comments to Agent
code-failed-to-load-file-toast = Failed to load file.
code-failed-to-save-file-toast = Failed to save file.
code-file-saved-toast = File saved.
notebook-apply-link = Apply link
notebook-sync-conflict-resolution-message = This notebook could not be saved because changes were made while you were editing. Please copy your work and refresh.
notebook-sync-feature-not-available-message = This notebook could not be saved to the server because the feature is temporarily unavailable. The changes are saved locally. Please retry later.
notebook-link-copied-toast = Link copied
settings-share-with-team = Save locally
tooltip-secrets-not-sent-to-warp-server = *Secrets are not sent to ZapNG's server.
editor-voice-limit-hit-toast = You have hit the limit for Voice requests. Your limit will be refreshed as a part of your next cycle.
editor-voice-error-toast = An error occurred while processing your voice input.
ai-copied-branch-name-toast = Copied branch name
workflow-new-enum = New enum
workflow-edit-enum = Edit enum
workflow-enum-variant-placeholder = Variant
workflow-enum-variants = Variants
quit-warning-dont-save = Don't Save
quit-warning-show-running-processes = Show running processes
quit-warning-save-changes-title = Save changes?

# --- ANCHOR-SUB-SFTP-MANAGER (i18n-cjk-sweep) ---
# SFTP 文件管理器:browser / dialogs / context_menu / transfer_panel / file_list。
# 命名前缀:sftp-*
sftp-pane-title = File Manager
sftp-dialog-current-name = Current name: { $name }
sftp-dialog-delete-title = Confirm delete
sftp-dialog-delete-one = Are you sure you want to delete "{ $name }"? This cannot be undone.
sftp-dialog-delete-many = Are you sure you want to delete { $count } items? This cannot be undone.
sftp-dialog-create-folder-title = New folder
sftp-dialog-create = Create
sftp-dialog-details-title = File details
sftp-dialog-details-type = Type
sftp-dialog-details-size = Size
sftp-dialog-details-modified = Modified
sftp-dialog-details-permissions = Permissions
sftp-dialog-details-path = Path
sftp-dialog-move-title = Move file
sftp-dialog-move-confirm = Move
sftp-dialog-move-description = Move "{ $source }" to { $target }
sftp-dialog-overwrite-title = Confirm overwrite
sftp-dialog-overwrite-confirm = Overwrite
sftp-dialog-overwrite-upload = The remote file { $name } already exists. Overwrite it?
sftp-dialog-overwrite-download = The target file { $name } already exists. Overwrite it?
sftp-dialog-close-transfer-title = Close transfer panel
sftp-dialog-close-transfer-body = Transfers are still in progress. Closing will interrupt them all and clear the record. Close anyway?
sftp-file-type-file = File
sftp-file-type-directory = Directory
sftp-file-type-symlink = Symlink
sftp-file-type-other = Other
sftp-menu-open = Open
sftp-menu-download = Download
sftp-menu-details = Details
sftp-column-name = Name
sftp-column-size = Size
sftp-column-modified = Modified
sftp-transfer-status-waiting = Waiting
sftp-transfer-status-active = Transferring
sftp-transfer-status-done = Completed
sftp-transfer-status-failed = Failed
sftp-transfer-status-cancelled = Cancelled
sftp-transfer-panel-title = Transfers ({ $count })
sftp-transfer-panel-close-tooltip = Close transfer panel
sftp-drop-to-upload = Drop files to upload
sftp-error-connection-cancelled = Connection cancelled
sftp-error-not-connected = Not connected to the server
sftp-error-list-dir = Failed to list directory: { $error }
sftp-error-delete = Delete failed: { $error }
sftp-error-illegal-filename = The file name contains invalid characters
sftp-error-name-empty = The name cannot be empty
sftp-error-name-separator = Invalid name: it cannot contain a path separator
sftp-error-rename = Rename failed: { $error }
sftp-error-folder-name-empty = The folder name cannot be empty
sftp-error-create-folder = Failed to create folder: { $error }
sftp-error-invalid-target-path = The target path is not valid
sftp-error-move = Move failed: { $error }

# --- ANCHOR-SUB-BYOP-MISC (i18n-cjk-sweep) ---
# BYOP provider picker 占位条目 + autofill / 日志导出 / Drive 计划提示。
# 命名前缀:byop-* / workflow-autofill-* / workspace-log-export-* / ai-plan-*
byop-placeholder-no-provider = No custom provider configured — add one in Settings → AI
byop-placeholder-not-configured = Not configured
byop-inspector-title = BYOP Request Inspector
byop-inspector-group-agent = Agent turns
byop-inspector-group-title = Titles
byop-inspector-group-active-ai = Active AI
byop-inspector-kind-agent-turn = Agent turn
byop-inspector-kind-title = Title
byop-inspector-kind-prompt-suggestions = Prompt suggestions
byop-inspector-kind-input-prediction = Input prediction
byop-inspector-kind-relevant-files = Relevant files
byop-inspector-kind-workflow-metadata = Workflow metadata
byop-inspector-kind-next-command = Next command
byop-inspector-kind-explain-command = Explain command
byop-inspector-kind-other = One-shot call
byop-inspector-binary-elided = base64 data elided, length
byop-inspector-status-in-progress = in progress
byop-inspector-status-completed = completed
byop-inspector-status-failed = failed
byop-inspector-status-interrupted = interrupted
byop-inspector-conversation = Conversation
byop-inspector-conversation-filter = Conversation: { $name } ✕
byop-inspector-section-reasoning = Reasoning
byop-inspector-section-text = Text
byop-inspector-section-tool-call = Tool call
byop-inspector-section-usage = Usage
byop-inspector-section-error = Error
byop-inspector-response-truncated = Response cut off: it exceeded the inspector's limit
byop-inspector-request = Request
byop-inspector-response = Response
byop-inspector-pause = Pause
byop-inspector-resume = Resume
byop-inspector-clear = Clear
byop-inspector-copy-shown = Copy shown
byop-inspector-copy-request = Copy request
byop-inspector-copy-response = Copy response
byop-inspector-only-this-conversation = Only this conversation
byop-inspector-paused-note = Paused: new calls are not captured. Calls already in progress keep updating.
byop-inspector-empty = No calls yet. Calls to BYOP providers made while this pane is open show up here as they happen.
byop-inspector-no-response-yet = No response yet.
byop-inspector-display-truncated = { $count } more characters not shown; copy to get all of it
workflow-autofill-requires-byop = Autofill requires a BYOP model. Configure a provider and model in Settings → AI.
ai-plan-saved-locally-tooltip = The plan has been saved locally automatically.
workspace-log-export-header = ZapNG log export
workspace-log-export-generated-at = Generated at: { $time }
workspace-log-export-version = Version: { $version }
workspace-log-export-channel = channel: { $channel }
workspace-log-export-execution-mode = Execution mode: { $mode }
workspace-log-export-log-dir = Log directory: { $dir }
sftp-error-upload = Upload failed: { $error }
sftp-error-upload-not-connected = Upload failed: not connected to the server
sftp-error-download = Download failed: { $error }
sftp-error-download-not-connected = Download failed: not connected to the server
sftp-ops-error-connection = Connection error: { $detail }
sftp-ops-error-operation = Operation error: { $detail }
sftp-ops-error-local-io = Local IO error: { $detail }
sftp-ops-error-no-credentials = Credentials not found: { $detail }
sftp-ops-error-cancelled = Transfer cancelled
cloud-sync-error-crypto = Encryption error: { $detail }
cloud-sync-error-gist = Gist error: { $detail }
cloud-sync-error-store = Storage error: { $detail }
cloud-sync-error-nothing-stored = Nothing has been uploaded to the storage yet. Upload first from a device that has the profiles.
cloud-sync-error-provider = Data provider error: { $detail }
cloud-sync-error-serialization = Serialization error: { $detail }
cloud-sync-error-version-store = Version store error: { $detail }
cloud-sync-gist-error-request = Network request failed: { $detail }
cloud-sync-gist-error-not-found = Gist not found
cloud-sync-gist-error-no-token = Token is not configured
cloud-sync-gist-error-api = API error: { $status } { $body }

# Offering to import a Zap install on the first start
zap-import-offer-title = Import from Zap?
zap-import-offer-body = A Zap install was found on this computer. ZapNG can copy its settings, files, history and saved keys. Zap itself is not changed. ZapNG restarts to do this. Settings and data ZapNG already has are replaced.
zap-import-offer-accept = Import and Restart
zap-import-offer-continue = Import…
zap-import-offer-later = Later
zap-import-sync-title = What about Zap's cloud sync?
zap-import-done-title = Import from Zap finished
zap-import-done-body = Zap's own files were left as they are. If you no longer need them, you can remove them yourself by running this command in a terminal:
zap-import-done-errors = { $count } items could not be imported; see the log before removing anything.
zap-import-done-copy = Copy Command
zap-import-done-close = Close
zap-import-none-title = No Zap install found
zap-import-none-body = ZapNG found nothing of Zap on this computer to import.
zap-import-update-title = Zap's settings have changed
zap-import-update-body = Zap's settings file was changed after ZapNG imported it. ZapNG can import it again: its own settings file is then replaced by Zap's, and nothing else is copied. ZapNG restarts to do this.
zap-import-update-accept = Import the Settings and Restart
zap-import-update-skip = Skip This Change
zap-import-offer-sync-body = Zap synced to a gist described ZAP_CONFIG. ZapNG names its gist ZAP_NG_CONFIG, so its sync does not find what Zap synced unless that gist is copied or renamed. Copying leaves Zap's sync working; renaming makes the gist ZapNG's alone, and Zap no longer finds it. Without the sync, its tokens are not imported.
zap-import-offer-sync-copy = Import, Copy the Synced Gist
zap-import-offer-sync-rename = Import, Rename the Synced Gist
zap-import-offer-sync-leave = Import Without the Sync

# SECTION: ssh-profiles-prompt
ssh-profiles-prompt-host-key-title = Host key verification
ssh-profiles-prompt-host-key-current = Current host key fingerprint
ssh-profiles-prompt-host-key-last-known = Last known host key fingerprint
ssh-profiles-prompt-host-key-changed-warning = Warning: remote host's key has suddenly changed!
ssh-profiles-prompt-host-key-changed-explanation = You could be under a man-in-the-middle attack right now, or the host key could have just been changed.
ssh-profiles-prompt-host-key-accept-remember = Accept and remember key
ssh-profiles-prompt-host-key-accept-once = Accept just this once
ssh-profiles-prompt-host-key-disconnect = Disconnect
ssh-profiles-prompt-username-title = Username
ssh-profiles-prompt-username-placeholder = Username for { $host }
ssh-profiles-prompt-no-username = No username
ssh-profiles-prompt-password-title = Password
ssh-profiles-prompt-password-placeholder = Password for { $user }@{ $host }
ssh-profiles-prompt-password-placeholder-no-user = Password for { $host }
ssh-profiles-prompt-passphrase-title = Private key passphrase
ssh-profiles-prompt-saved-password-rejected = The saved password was not accepted.
ssh-profiles-prompt-saved-passphrase-rejected = The saved passphrase was not accepted.
ssh-profiles-prompt-remember = Remember
ssh-profiles-prompt-save-password = Save password
ssh-profiles-prompt-interactive-title = Keyboard-interactive auth
ssh-profiles-prompt-response = Response
ssh-profiles-prompt-confirm-title = Confirmation
ssh-profiles-prompt-security-key-title = Touch your security key
ssh-profiles-prompt-security-key-fingerprint = Key fingerprint
# SECTION: ssh-profiles-selector
ssh-profiles-selector-keybinding-desc = Show SSH profile selector
ssh-profiles-selector-placeholder = Select profile or enter an address
ssh-profiles-selector-group-recent = Recent
ssh-profiles-selector-group-ungrouped = Ungrouped
ssh-profiles-selector-group-built-in = Built-in
ssh-profiles-selector-clear-recent = Clear recent profiles
ssh-profiles-selector-open-all-in-group = Open all in group
ssh-profiles-selector-profile-count = { $count } profiles
ssh-profiles-selector-open-profiles-question = Open { $count } profiles?
ssh-profiles-selector-open = Open
ssh-profiles-selector-manage-profiles = Manage profiles
ssh-profiles-selector-quick-connect = Connect to "{ $address }"...
ssh-profiles-selector-quick-connect-type = (SSH)
ssh-profiles-selector-could-not-parse = Could not parse "{ $query }"
ssh-profiles-selector-key-backspace = BACKSPACE
ssh-profiles-selector-key-enter = ENTER
# SECTION: ssh-profiles-settings
ssh-profiles-settings-title = SSH profiles
ssh-profiles-settings-keybinding = Open Settings: Profiles & Connections
ssh-profiles-settings-load-error = The profiles file could not be read, so changes are not saved: { $error }
ssh-profiles-settings-not-converted = The SSH profiles of an earlier version could not be converted, so changes are not saved: { $error }. ZapNG will try again on the next start.
ssh-profiles-settings-partly-converted = Not everything an earlier version kept about SSH could be converted: { $error }. ZapNG will try again on the next start.
ssh-profiles-settings-unreadable-profile = Profile folder “{ $directory }” can't be read and is skipped: { $error }
ssh-profiles-edit-memory = Edit memory
ssh-profiles-settings-tab-profiles = Profiles
ssh-profiles-settings-tab-advanced = Advanced
ssh-profiles-settings-filter = Filter
ssh-profiles-settings-new = New
ssh-profiles-settings-new-profile = New profile
ssh-profiles-settings-new-group = New profile group
ssh-profiles-settings-group-name = Name
ssh-profiles-settings-base-template = Template
ssh-profiles-settings-base-duplicate = Duplicate an existing profile
ssh-profiles-settings-template-name = SSH connection
ssh-profiles-settings-ungrouped = Ungrouped
ssh-profiles-settings-built-in-group = Built-in
ssh-profiles-settings-imported-group = Imported from .ssh/config
ssh-profiles-settings-badge-built-in = Built-in
ssh-profiles-settings-badge-imported = Imported
ssh-profiles-settings-badge-hidden = Hidden
ssh-profiles-settings-edit-group = Edit group
ssh-profiles-settings-more = More
ssh-profiles-settings-run = Run
ssh-profiles-settings-edit = Edit
ssh-profiles-settings-empty-title = No profiles yet
ssh-profiles-settings-empty-hint = Add a profile or a group with New, or type an address into the profile selector to connect at once.
ssh-profiles-settings-duplicate = Duplicate
ssh-profiles-settings-new-from-this = New profile from this one
ssh-profiles-settings-hide = Hide
ssh-profiles-settings-show = Show
ssh-profiles-settings-confirm-delete = Delete "{ $name }"?
ssh-profiles-settings-keep = Keep
ssh-profiles-settings-confirm-group-profiles = Delete the group's profiles?
ssh-profiles-settings-move-to-ungrouped = Move to "Ungrouped"
ssh-profiles-settings-show-recent = Show recent profiles in selector
ssh-profiles-settings-show-recent-description = Set to 0 to disable recent profiles
ssh-profiles-settings-show-builtin = Show built-in profiles in selector
ssh-profiles-settings-show-builtin-description = If disabled, only custom profiles will show up in the profile selector
ssh-profiles-settings-defaults = Default profile settings
ssh-profiles-settings-defaults-description = These apply to all profiles of a given type
ssh-profiles-settings-defaults-ssh = SSH
ssh-profiles-settings-restore-defaults = Restore settings to defaults
ssh-profiles-settings-confirm-restore-defaults = Restore settings to defaults ?
ssh-profiles-settings-pin-toolbar = Always show the session toolbar
ssh-profiles-settings-toolbar-hide-delay = Delay before the session toolbar hides (ms)
ssh-profiles-settings-animate-toolbar = Animate the session toolbar
ssh-profiles-settings-confirm-reconnect = Ask before reconnecting
ssh-profiles-settings-confirm-disconnect = Ask before disconnecting
ssh-profiles-settings-warn-on-close = Warn when closing active connections
ssh-profiles-settings-verify-host-keys = Verify host keys when connecting
ssh-profiles-settings-agent-path = Agent socket path
ssh-profiles-settings-agent-path-description = Sets the SSH agent's socket path.
ssh-profiles-settings-default-placeholder = Default: { $value }
ssh-profiles-settings-x11-display = Override X11 display
ssh-profiles-settings-x11-display-description = Path or address of the local X11 socket
# SECTION: ssh-profiles-tree
ssh-profiles-tree-filter-placeholder = Filter
ssh-profiles-tree-ungrouped = Ungrouped
ssh-profiles-tree-built-in = Built-in
ssh-profiles-tree-imported = Imported from .ssh/config
ssh-profiles-tree-run = Run
ssh-profiles-tree-run-in-split-pane = Run in split pane
ssh-profiles-tree-edit-profile = Edit profile
ssh-profiles-tree-duplicate = Duplicate
ssh-profiles-tree-hide = Hide
ssh-profiles-tree-move-to-group = Move to group
ssh-profiles-tree-delete = Delete
ssh-profiles-tree-keep = Keep
ssh-profiles-tree-delete-question = Delete "{ $name }"?
ssh-profiles-tree-delete-group-profiles-question = Delete the group's profiles?
ssh-profiles-tree-move-to-ungrouped = Move to "Ungrouped"
ssh-profiles-tree-expand-group = Expand group
ssh-profiles-tree-collapse-group = Collapse group
ssh-profiles-tree-open-all = Open all in group
ssh-profiles-tree-open-all-question = Open { $count } profiles?
ssh-profiles-tree-open = Open
ssh-profiles-tree-cancel = Cancel
ssh-profiles-tree-new-profile-in-group = New profile in this group
ssh-profiles-tree-edit-group = Edit group
ssh-profiles-tree-delete-group = Delete group
ssh-profiles-tree-new-profile = New profile
ssh-profiles-tree-new-group = New profile group
ssh-profiles-tree-new-group-placeholder = Name
ssh-profiles-tree-manage-profiles = Manage profiles
ssh-profiles-tree-select-profile = Select profile
ssh-profiles-tree-empty = No profiles yet
ssh-profiles-tree-no-matches = No profiles match the filter
# SECTION: ssh-profiles-editor
ssh-profiles-editor-tab-general = General
ssh-profiles-editor-tab-ports = Ports
ssh-profiles-editor-tab-advanced = Advanced
ssh-profiles-editor-tab-ciphers = Ciphers
ssh-profiles-editor-tab-colors = Colors
ssh-profiles-editor-tab-login-scripts = Login scripts
ssh-profiles-editor-tab-input = Input
ssh-profiles-editor-title-defaults = Defaults for SSH
ssh-profiles-editor-title-new-profile = New profile
ssh-profiles-editor-title-new-group = New profile group
ssh-profiles-editor-group = Group
ssh-profiles-editor-parent-group = Parent Group
ssh-profiles-editor-ungrouped = Ungrouped
ssh-profiles-editor-new-group = New group…
ssh-profiles-editor-new-group-title = New profile group
ssh-profiles-editor-icon = Icon
ssh-profiles-editor-browse-icons = Browse icons
ssh-profiles-editor-search-icons = Search icons
ssh-profiles-editor-color = Color
ssh-profiles-editor-group-color = Group color
ssh-profiles-editor-profile-color = Profile color
ssh-profiles-editor-name-empty-hint = Left empty, the profile is named after its user, host and port
ssh-profiles-editor-forward-side-local = local
ssh-profiles-editor-forward-side-remote = remote
ssh-profiles-editor-forward-side-dynamic = dynamic
ssh-profiles-editor-color-none = No color
ssh-profiles-editor-color-blue = Blue
ssh-profiles-editor-color-green = Green
ssh-profiles-editor-color-orange = Orange
ssh-profiles-editor-color-purple = Purple
ssh-profiles-editor-color-red = Red
ssh-profiles-editor-color-yellow = Yellow
ssh-profiles-editor-disable-dynamic-title = Disable dynamic tab title
ssh-profiles-editor-disable-dynamic-title-description = Connection name will be used instead
ssh-profiles-editor-session-end = When a session ends
ssh-profiles-editor-session-end-auto = Auto
ssh-profiles-editor-session-end-keep = Keep
ssh-profiles-editor-session-end-reconnect = Reconnect
ssh-profiles-editor-session-end-close = Close
ssh-profiles-editor-session-end-auto-description = Close the tab only when the session is explicitly terminated; reconnect by itself when the connection is lost
ssh-profiles-editor-clear-on-connect = Clear terminal after connection
ssh-profiles-editor-group-defaults-title = Default profile group settings
ssh-profiles-editor-group-defaults-description = These apply to all profiles of a given type in this group
ssh-profiles-editor-defaults-title = Default profile settings
ssh-profiles-editor-defaults-description = These apply to all SSH profiles
ssh-profiles-editor-restore = Restore inherited defaults
ssh-profiles-editor-restore-inherited-title = Restore settings to inherited defaults ?
ssh-profiles-editor-restore-defaults-title = Restore settings to defaults ?
ssh-profiles-editor-keep = Keep
ssh-profiles-editor-reset-to-default = Reset to default
ssh-profiles-editor-connection = Connection
ssh-profiles-editor-mode-direct = Direct
ssh-profiles-editor-mode-proxy-command = Proxy command
ssh-profiles-editor-mode-proxy-command-description = Command's stdin/stdout is used instead of a network connection
ssh-profiles-editor-mode-jump-host = Jump host
ssh-profiles-editor-mode-jump-host-description = Connect to a different host first and use it as a proxy
ssh-profiles-editor-mode-socks-proxy = SOCKS proxy
ssh-profiles-editor-mode-socks-proxy-description = Connect through a proxy server
ssh-profiles-editor-mode-http-proxy = HTTP proxy
ssh-profiles-editor-mode-http-proxy-description = Using CONNECT method
ssh-profiles-editor-host = Host
ssh-profiles-editor-port = Port
ssh-profiles-editor-jump-host-select = Select
ssh-profiles-editor-socks-proxy-host = SOCKS proxy host
ssh-profiles-editor-socks-proxy-port = SOCKS proxy port
ssh-profiles-editor-http-proxy-host = HTTP proxy host
ssh-profiles-editor-http-proxy-port = HTTP proxy port
ssh-profiles-editor-username = Username
ssh-profiles-editor-user-placeholder = Ask every time
ssh-profiles-editor-username-hint = Left empty, the username is asked for on every connection
ssh-profiles-editor-username-credential-hint = Left empty, the shared credential's username is used
ssh-profiles-editor-auth-method = Authentication method
ssh-profiles-editor-auth-auto = Auto
ssh-profiles-editor-auth-password = Password
ssh-profiles-editor-auth-key = Key
ssh-profiles-editor-auth-agent = Agent
ssh-profiles-editor-auth-interactive = Interactive
ssh-profiles-editor-password-unsaved = Save a password in the keychain
ssh-profiles-editor-password-saved = There is a saved password for this connection
ssh-profiles-editor-set-password = Set password
ssh-profiles-editor-forget = Forget
ssh-profiles-editor-password-for = Password for { $user }@{ $host }
ssh-profiles-editor-empty-password-title = Save an empty password?
ssh-profiles-editor-empty-password-detail = This only works if the server permits empty passwords. ZapNG will offer it on every connection.
ssh-profiles-editor-private-keys = Private keys
ssh-profiles-editor-add-private-key = Add a private key
ssh-profiles-editor-forget-passphrase = Forget passphrase
ssh-profiles-editor-private-key-passphrase = Private key passphrase
ssh-profiles-editor-credential = Shared credential
ssh-profiles-editor-credential-hint = A username with a password or a key that several profiles use
ssh-profiles-editor-credential-none = None
ssh-profiles-editor-credential-manage = Manage shared credentials…
ssh-profiles-editor-credentials-title = Shared credentials
ssh-profiles-editor-credential-add = New credential
ssh-profiles-editor-credential-empty = No shared credentials yet
ssh-profiles-editor-credential-unnamed = Unnamed credential
ssh-profiles-editor-credential-label = Name
ssh-profiles-editor-credential-kind = Kind
ssh-profiles-editor-credential-key-file = Key file
ssh-profiles-editor-credential-password-for = Password for { $user }
ssh-profiles-editor-credential-password-saved = There is a saved password for this credential
ssh-profiles-editor-passphrase-unsaved = Save the key's passphrase in the keychain
ssh-profiles-editor-passphrase-saved = There is a saved passphrase for this key
ssh-profiles-editor-set-passphrase = Set passphrase
ssh-profiles-editor-credentials-done = Done
ssh-profiles-editor-delete-title = Delete "{ $name }"?
ssh-profiles-editor-root-password = Root password
ssh-profiles-editor-root-password-unsaved = Offered at this host's su prompt, whichever user logs in; kept in the keychain
ssh-profiles-editor-root-password-saved = A root password is saved for this host's su prompt
ssh-profiles-editor-root-password-for = Password for root@{ $host }
ssh-profiles-editor-zmx-session = zmx session
ssh-profiles-editor-zmx-session-hint = Attach to the zmx session of this name after login; left empty, none is attached
ssh-profiles-editor-notes = Notes
ssh-profiles-editor-forwarded-ports = Forwarded ports
ssh-profiles-editor-add-port-forward = Add a port forward
ssh-profiles-editor-forward-description = Description
ssh-profiles-editor-forward-local = Local
ssh-profiles-editor-forward-remote = Remote
ssh-profiles-editor-forward-dynamic = Dynamic
ssh-profiles-editor-forward-socks-proxy = SOCKS proxy
ssh-profiles-editor-forward-port = Forward port
ssh-profiles-editor-x11-forwarding = X11 forwarding
ssh-profiles-editor-agent-forwarding = Agent forwarding
ssh-profiles-editor-skip-banner = Skip MoTD/banner
ssh-profiles-editor-skip-banner-description = Will prevent the SSH greeting from showing up
ssh-profiles-editor-reuse-session = Reuse session for multiple tabs
ssh-profiles-editor-reuse-session-description = Multiplex multiple shells through the same connection
ssh-profiles-editor-remember-cwd = Remember current directory
ssh-profiles-editor-remember-cwd-description = Duplicated and restored tabs will start in the last working directory, if the remote shell is set up to report it
ssh-profiles-editor-cwd = Working directory
ssh-profiles-editor-cwd-description = The directory to change to after login
ssh-profiles-editor-term = Terminal type
ssh-profiles-editor-term-description = Value of $TERM reported to the remote host (e.g. xterm-256color, vt100)
ssh-profiles-editor-keepalive-interval = Keep Alive Interval (Milliseconds)
ssh-profiles-editor-keepalive-interval-description = Set to 0, no keepalive messages are sent
ssh-profiles-editor-keepalive-count = Max Keep Alive Count
ssh-profiles-editor-ready-timeout = Ready Timeout (Milliseconds)
ssh-profiles-editor-ready-timeout-description = Left empty, ssh's own limit applies
ssh-profiles-editor-warn-on-close = Warn when closing active connections
ssh-profiles-editor-warn-on-close-inherit = Follow the SSH settings
ssh-profiles-editor-ciphers = Ciphers
ssh-profiles-editor-kex = Key exchange
ssh-profiles-editor-hmac = HMAC
ssh-profiles-editor-host-key = Host key
ssh-profiles-editor-compression = Compression
ssh-profiles-editor-ciphers-empty-means-default = A list with nothing ticked leaves the choice to ssh
ssh-profiles-editor-ciphers-loading = Asking ssh which algorithms it supports…
ssh-profiles-editor-color-scheme = Color scheme
ssh-profiles-editor-color-scheme-app = The app's theme is used
ssh-profiles-editor-color-scheme-clear = Clear
ssh-profiles-editor-search-color-schemes = Search color schemes
ssh-profiles-editor-script-expect = Expect
ssh-profiles-editor-script-send = Send
ssh-profiles-editor-script-regex = Regex
ssh-profiles-editor-script-optional = Optional
ssh-profiles-editor-script-new = New item
ssh-profiles-editor-script-move-up = Move up
ssh-profiles-editor-script-move-down = Move down
ssh-profiles-editor-delete-script-title = Delete this script?
ssh-profiles-editor-backspace-mode = Backspace key mode
ssh-profiles-editor-backspace-pass-through = Pass-through
ssh-profiles-editor-backspace-ctrl-h = Ctrl-H
ssh-profiles-editor-backspace-ctrl-question = Ctrl-?
ssh-profiles-editor-backspace-delete = Delete (CSI 3~)
ssh-profiles-editor-discard-title = Discard your changes?
ssh-profiles-editor-discard-detail = What you changed in this dialog has not been saved
ssh-profiles-editor-discard-accept = Discard
ssh-profiles-editor-discard-cancel = Keep editing
ssh-profiles-editor-error-name = A group needs a name
ssh-profiles-editor-error-host = A host is needed to connect to
ssh-profiles-editor-error-port = A port is a number from 1 to 65535
ssh-profiles-editor-error-number = A whole number is needed here
ssh-profiles-editor-error-color = A colour is written as #RRGGBB

# SECTION: ssh-profiles-terminal
ssh-profiles-terminal-profile-missing = This host is no longer among the SSH profiles.
# SECTION: ssh-profiles-sftp

ssh-profiles-sftp-open = SFTP

# SECTION: ssh-profiles-palette

ssh-profiles-palette-accessibility-label = SSH profile { $name }, { $host }
# SECTION: ssh-profiles-session
ssh-profiles-session-reconnect = Reconnect
ssh-profiles-session-reconnect-question = Disconnect and reconnect?
ssh-profiles-session-disconnect = Disconnect
ssh-profiles-session-disconnect-question = Disconnect?
ssh-profiles-session-end-failed = Couldn't close the connection
ssh-profiles-session-sftp = SFTP
ssh-profiles-session-ports = Ports
ssh-profiles-session-badge = SSH
ssh-profiles-session-connecting = Connecting to { $name }
ssh-profiles-session-closed = { $host }: session closed
ssh-profiles-session-press-any-key = Press any key to reconnect
ssh-profiles-session-reconnecting = Reconnecting to { $name } (attempt { $attempt })
ssh-profiles-session-lost = Connection to { $host } lost. Reconnecting in { $seconds } s (attempt { $attempt })
ssh-profiles-session-retry-keys = Press Ctrl-C to stay in the local shell, or any other key to reconnect now
ssh-profiles-session-retry-interrupt = Press Ctrl-C to stop reconnecting
ssh-profiles-session-stop-reconnecting = Stop reconnecting
ssh-profiles-session-rejected = Authentication rejected
ssh-profiles-session-forwarded-ports = Forwarded ports
ssh-profiles-session-add-port-forward = Add a port forward
ssh-profiles-session-forward-local = Local
ssh-profiles-session-forward-remote = Remote
ssh-profiles-session-forward-dynamic = Dynamic
ssh-profiles-session-forward-socks-proxy = SOCKS proxy
ssh-profiles-session-forward-description = Description
ssh-profiles-session-forward-port = Forward port
ssh-profiles-session-forward-error-port = A port is a number from 1 to 65535
ssh-profiles-session-forwarded = Forwarded { $forward }
ssh-profiles-session-forward-failed = Failed to forward port { $forward }
ssh-profiles-session-forward-stopped = Stopped forwarding { $forward }
ssh-profiles-session-forward-stop-failed = Failed to stop forwarding { $forward }
port-forwards-title = Port forwarding
port-forwards-new = New port forward
port-forwards-new-host = Host
port-forwards-new-host-placeholder = A profile, or user@host
port-forwards-new-start = Start forwarding
port-forwards-app-heading = Persistent forwards
port-forwards-app-empty = None yet. Add one with +, or run ssh -N -L … in a terminal.
port-forwards-tab-heading = Forwards of tabs
port-forwards-tab-empty = No tab's SSH connection forwards a port.
port-forwards-go-to-tab = Go to the tab
port-forwards-keep = Keep it after the tab closes
port-forwards-remove = Remove
port-forwards-start = Start
port-forwards-stop = Stop
port-forwards-restart = Restart
port-forwards-status-stopped = Stopped
port-forwards-status-connecting = Connecting…
port-forwards-status-up = Forwarding
port-forwards-status-reconnecting = Reconnecting in { $seconds } s (attempt { $attempt })
port-forwards-status-removed = Removed
port-forwards-profile-gone = The SSH profile no longer exists
port-forwards-log = ssh output
port-forwards-log-empty = Nothing yet.
port-forwards-log-exited = ssh exited with code { $code }
port-forwards-log-killed = ssh was ended by a signal

# SECTION: ssh-profiles-zmx
ssh-profiles-zmx-button = zmx
ssh-profiles-zmx-heading = zmx sessions
ssh-profiles-zmx-refresh = Refresh
ssh-profiles-zmx-loading = Listing sessions…
ssh-profiles-zmx-empty = No zmx sessions on this host
ssh-profiles-zmx-this-tab = This tab
ssh-profiles-zmx-switch = Switch this tab to it
ssh-profiles-zmx-open-in-new-tab = Open in a new tab
ssh-profiles-zmx-detach-others = Detach the other clients
ssh-profiles-zmx-kill = Kill
ssh-profiles-zmx-kill-question = Kill the zmx session { $name }? Every program running in it ends.
ssh-profiles-zmx-cancel = Cancel
ssh-profiles-zmx-new-session = New session
ssh-profiles-zmx-new-placeholder = Session name
ssh-profiles-zmx-create = Create and attach
ssh-profiles-zmx-invalid-name = A session name can't be empty or contain "/"
ssh-profiles-zmx-not-installed = zmx is not installed on this host
ssh-profiles-zmx-command-failed = The zmx command failed
ssh-profiles-zmx-clients = { $count ->
    [one] 1 client
   *[other] { $count } clients
}
ssh-profiles-zmx-age-now = just now
ssh-profiles-zmx-age-minutes = { $count } min ago
ssh-profiles-zmx-age-hours = { $count } h ago
ssh-profiles-zmx-age-days = { $count } d ago
ssh-profiles-zmx-unreachable = Not responding
ssh-profiles-zmx-clients-tooltip = Clients attached
ssh-profiles-zmx-created-tooltip = Created
ssh-profiles-zmx-directory-tooltip = Working directory
ssh-profiles-zmx-foreground-tooltip = Running in the foreground
ssh-profiles-zmx-command-tooltip = Started with this command
ssh-profiles-zmx-unreachable-tooltip = zmx could not reach this session: { $error }
ssh-profiles-zmx-this-computer = This computer
ssh-profiles-zmx-show-sessions = Show zmx sessions
ssh-profiles-zmx-hide-sessions = Hide zmx sessions
ssh-profiles-zmx-new-row = New zmx session
ssh-profiles-zmx-retry = Retry
ssh-profiles-zmx-detach-all = Detach all clients
ssh-profiles-zmx-connection-closed = The connection of this tab is closed
ssh-profiles-zmx-no-way-to-host = Couldn't open a new tab on { $host }. Run ssh there in a new tab yourself.

## ANCHOR-I18N-SETTINGS
# Files: app/src/settings_view/**, app/src/settings/**, app/src/themes/**

settings-search-no-match = No settings match your search.
settings-search-no-match-hint = You may want to try using different keywords or checking for any possible typos.
toggle-suffix-ssh-reuse-control-master = reusing an existing SSH ControlMaster in the ZapNG SSH wrapper
toggle-suffix-preserve-input-focus-block-selection = preserve input focus on block selection
settings-features-osc52-clipboard-access = Clipboard access (OSC 52)
settings-features-osc52-clipboard-access-description = Controls whether programs running in the terminal can read or write your system clipboard.
settings-features-async-find = Asynchronous find
settings-features-async-find-description = Use an improved implementation of find to keep the UI responsive while searching for matches on large outputs.
settings-ai-hide-agent-tips = Hide agent tips
settings-ai-hide-use-agent-footer = Hide "Use Agent" footer
settings-ai-change-default-model-title = Change your default model?
settings-ai-default-model-updated = Default model updated
settings-ai-credits-limit-description = This is the monthly limit of AI credits for your account.
settings-ai-context-window-tokens = Context window (tokens)
settings-ai-mcp-empty-description = You haven't added any MCP servers yet. Once you do, you'll be able to control how much autonomy the ZapNG Agent has when interacting with them.{" "}
settings-ai-mcp-empty-or = {" "}or{" "}
settings-ai-mcp-empty-learn-more = learn more about MCPs.
settings-ai-lrc-submission-mode = Default long-running command submission mode
settings-ai-lrc-submission-mode-description = What happens when you submit a prompt while an agent is driving an agent-requested long-running command. Queued prompts are sent to the agent when the command finishes.
settings-ai-nld-description = Enabling natural language detection will detect when natural language is written in the terminal input, and then automatically switch to Agent Mode for AI queries.
settings-ai-nld-incorrect-detection = {" "}Encountered an incorrect input detection?{" "}
settings-ai-file-based-mcp-description = Automatically detect and spawn MCP servers from globally-scoped third-party AI agent configuration files (e.g. in your home directory). Servers detected inside a repository are never spawned automatically and must be enabled individually from the MCP settings page.{" "}
settings-ai-cli-toolbar-description-prefix = Show a toolbar with quick actions when running coding agents like{" "}
settings-ai-cli-toolbar-description-separator = ,{" "}
settings-ai-cli-toolbar-description-or = , or{" "}
settings-ai-cli-toolbar-description-suffix = .
settings-appearance-binding-input-start-top = Start Input at the Top
settings-appearance-binding-input-pin-top = Pin Input to the Top
settings-appearance-binding-input-pin-bottom = Pin Input to the Bottom
settings-appearance-binding-toggle-input-mode = Toggle Input Mode (ZapNG/Classic)
settings-appearance-show-code-review-button-tab-bar = Show code review button in tab bar
settings-appearance-hide-code-review-button-tab-bar = Hide code review button in tab bar
settings-appearance-binding-tab-bar-always-show = Always show tab bar
settings-appearance-binding-tab-bar-hide-fullscreen = Hide tab bar if fullscreen
settings-appearance-binding-tab-bar-on-hover = Only show tab bar on hover
toggle-suffix-vertical-tabs-panel-restored-windows = show vertical tabs panel in restored windows
settings-agent-providers-modalities = Modalities
settings-agent-providers-modality-image = Image
settings-agent-providers-modality-audio = Audio
settings-agent-providers-capabilities = Capabilities
settings-agent-providers-capability-reasoning = Reasoning
settings-agent-providers-capability-tool-calling = Tool Calling
settings-agent-providers-remove-model = Remove model
settings-agent-providers-extra-headers = Extra Headers
settings-agent-providers-add-header = + Add Header
resource-center-keybindings-toggle-panel = To toggle this panel
resource-center-keybindings-configure-hint = Go to settings > keyboard shortcuts to configure custom keybindings
resource-center-keybindings-settings-link = here.
settings-scripting-cli-installing = Installing…
settings-scripting-local-control-description = zapngctrl allows for scripting ZapNG's UI. Use with care.
settings-ai-default-model-not-now = Not now
settings-ai-default-model-change = Change default model
settings-warp-drive-description = ZapNG Drive is a local workspace in your terminal where you can save Workflows, Notebooks, Prompts, and Environment Variables on this device.
settings-warpify-reuse-control-master = Reuse existing SSH ControlMaster
settings-warpify-reuse-control-master-description = Attach to a live SSH ControlMaster you already have configured for the destination host instead of creating a ZapNG-owned one. Takes effect in new tabs.
settings-features-working-dir-new-window = New window
settings-features-working-dir-new-tab = New tab
settings-features-working-dir-split-pane = Split pane
settings-features-working-dir-advanced = Advanced
settings-features-startup-shell-custom = Custom
themes-chooser-scope-all-windows = All windows
themes-chooser-scope-this-window = This window
themes-chooser-group-zap-ng = ZapNG
themes-chooser-group-tabby = Tabby
themes-chooser-a11y-description = Theme chooser. Unfortunately, theme chooser window isn't compatible with screen readers yet.
themes-chooser-a11y-help = Press escape to close.
themes-creator-modal-title = Create new theme from image
themes-deletion-subheader = This will permanently delete the theme.
themes-deletion-button = Delete theme
themes-deletion-modal-title = Are you sure you want to delete this theme?
settings-ai-voice-key-left = { $key } (Left)
settings-ai-voice-key-right = { $key } (Right)
settings-ai-voice-key-symbol-left = Left { $key }
settings-ai-voice-key-symbol-right = Right { $key }
settings-ai-voice-input-hold-key = Voice input (hold { $key } key)
settings-ai-session-mode-ambient-agent = Ambient Agent
settings-ai-session-mode-tab-config = Tab Config
settings-ai-session-mode-docker-sandbox = Local Docker Sandbox
settings-ai-prompt-submission-interrupt = Interrupt response
settings-ai-prompt-submission-queue = Queue until response finishes
settings-ai-prompt-submission-steer = Steer at next turn
settings-ai-lrc-submission-send-immediately = Send immediately
settings-ai-lrc-submission-queue = Queue until command finishes
settings-ai-lrc-submission-set-send-immediately = Set long-running command submission: send immediately
settings-ai-lrc-submission-set-queue = Set long-running command submission: queue until command finishes
settings-ai-reasoning-effort-auto = Auto
settings-ai-reasoning-effort-off = Off
settings-ai-reasoning-effort-minimal = Minimal
settings-ai-reasoning-effort-low = Low
settings-ai-reasoning-effort-medium = Medium
settings-ai-reasoning-effort-high = High
settings-ai-reasoning-effort-xhigh = XHigh
settings-ai-reasoning-effort-max = Max
settings-appearance-cursor-bar = Bar
settings-appearance-cursor-block = Block
settings-appearance-cursor-underline = Underline
settings-features-line-numbers-absolute = Absolute
settings-features-line-numbers-relative = Relative
settings-file-error-heading = Your settings file contains an error.
settings-file-errors-heading = Your settings file contains errors.
settings-file-error-parse-failed = Couldn't parse due to invalid syntax. Open the file to fix it.
settings-file-error-invalid-value = Invalid value for '{ $key }'. The default value is being used.
settings-file-error-invalid-values = Invalid values for: { $keys }. Default values are being used.
settings-features-ctrl-tab-prev-next-tab = Activate previous/next tab
settings-features-ctrl-tab-recent-session = Cycle most recent session
settings-features-ctrl-tab-recent-tab = Cycle most recent tab
settings-features-global-hotkey-dedicated-window = Dedicated hotkey window
settings-features-global-hotkey-show-hide-all = Show/hide all windows
settings-features-osc52-deny = Deny
settings-features-osc52-write-only = Write only
settings-features-osc52-read-write = Read and write
settings-import-loading = Looking for settings to import...
settings-import-select-profile = Select a settings profile to import:
settings-import-new-session-note = Some settings will take effect when you open a new session.
settings-network-test-invalid-proxy-url = invalid proxy URL
settings-network-test-timeout = timeout after { $seconds }s
themes-creator-image-error = Failed to process selected image due to error: { $error }. Please try again with a different image.
## ANCHOR-I18N-WORKSPACE
workspace-tab-config-chip-text = Access your tab configs here.
workspace-toast-conversation-not-in-local-history = Conversation is not available in local ZapNG history.
workspace-untitled-pane = Untitled pane
workspace-tab-config-open-title = Open: { $name }
workspace-tab-group-default-name = New Group
workspace-rename-pane = Rename pane
workspace-reset-pane-name = Reset pane name
workspace-rename-active-pane = Rename active pane
workspace-reset-active-pane-name = Reset active pane name
workspace-current-version = Current version is { $version }
workspace-install-update-version = Install update ({ $version })
workspace-cli-installed = Installed the ZapNG CLI globally. You can now run '{ $command }' from any terminal outside of ZapNG.
workspace-cli-install-failed = Failed to install the ZapNG CLI
workspace-cli-uninstalled = Removed the global ZapNG CLI installation — it still works inside ZapNG.
workspace-cli-uninstall-failed = Failed to uninstall the ZapNG CLI
workspace-pin-tab-group = Pin group
workspace-unpin-tab-group = Unpin group
workspace-new-worktree-config-name = New worktree: { $repo }
workspace-new-worktree-config-name-with-branch = New worktree: { $repo }, { $branch }
workspace-worktree-config-name = Worktree: { $repo }
workspace-install-update-tab-title = Install Update
workspace-toast-forked = Forked "{ $title }"
workspace-toast-workflow-unavailable = This workflow is no longer available.
workspace-toast-check-latest-version = Check out the latest version and try again.
workspace-default-user-display-name = User
workspace-ai-intro-body = Ask ZapNG AI to explain errors, suggest commands or write scripts.
workspace-fix-settings-with-agent = Fix with ZapNG Agent
workspace-toast-enable-local-network-access = Have ZapNG installed but redirecting to download page?{"\u000A"}Enable Local Network Access for the ZapNG web launcher in your browser.
workspace-a11y-verbosity-set = { $verbosity } accessibility announcements set
workspace-linear-issue-title = Linear Issue
workspace-command-from-ai = Command from the ZapNG Agent
workspace-toast-mouse-reporting-enabled = You enabled mouse reporting.
workspace-toast-mouse-reporting-disabled = You disabled mouse reporting.
workspace-toast-press-to-undo = {" "}Press { $keystroke } to undo.
workspace-toast-sync-inputs-all-tabs-enabled = You enabled synchronized inputs in all tabs.
workspace-toast-sync-inputs-all-tabs-disabled = You disabled synchronized inputs in all tabs.
workspace-toast-sync-inputs-tab-enabled = You enabled synchronized inputs in this tab.
workspace-toast-sync-inputs-tab-disabled = You disabled synchronized inputs in this tab.
workspace-cli-admin-prompt-install = ZapNG needs administrator privileges to install the command in /usr/local/bin.
workspace-cli-admin-prompt-uninstall = ZapNG needs administrator privileges to uninstall the command from /usr/local/bin.
workspace-cli-install-cancelled = Installation cancelled by user.
workspace-cli-uninstall-cancelled = Uninstallation cancelled by user.
workspace-cli-install-target-not-symlink = Cannot install { $command }: { $path } exists but is not a symlink. Please remove it manually first.
workspace-cli-symlink-failed-with-admin = Failed to create symlink even with admin privileges
workspace-cli-not-installed = { $command } is not currently installed.
workspace-cli-uninstall-target-not-symlink = Cannot uninstall { $command }: { $path } exists but is not a symlink. Please remove it manually.
workspace-cli-remove-failed-with-admin = Failed to remove symlink even with admin privileges
workspace-toolbar-item-tabs-panel = Tabs Panel
workspace-toolbar-item-tools-panel = Tools Panel
workspace-toolbar-item-agent-management = Agent Management
workspace-toolbar-item-code-review = Code Review
workspace-toolbar-editor-title = Edit toolbar
workspace-toolbar-available-items = Available items
workspace-close-shared-session-title = Close session?
workspace-close-shared-session-body = You are about to close a session that is currently being shared. Closing it will end sharing for everyone.
workspace-delete-conversation-named-title = Delete '{ $title }'?
workspace-delete-conversation-title = Delete conversation?
workspace-delete-conversation-body = This conversation will be permanently deleted. This action cannot be undone.
workspace-hoa-vertical-tabs-title = Vertical tabs
workspace-hoa-vertical-tabs-description = Vertical tabs show all open agent and terminal panes, grouped by tab. Customize what information you want to see to support your workflow.
workspace-hoa-switch-to-horizontal-tabs = Use horizontal tabs
workspace-hoa-agent-inbox-title = Meet your new agent inbox
workspace-hoa-agent-inbox-description = ZapNG pipes through notifications from any CLI coding agent into a unified notification center that works across all coding agents and harnesses.{" "}
workspace-hoa-tab-config-title = Create your first tab config
workspace-hoa-tab-config-description = Set up a reusable starting point for your tabs. Pick a repo, choose a session type, and optionally attach a worktree. Use it whenever you want to open a tab with this setup.
workspace-home-title = Welcome to ZapNG
workspace-home-content =
    {""}
    Welcome to ZapNG.

    Use this local workspace to:
    {"*"} Create, view, and edit ZapNG Drive objects
    {"*"} Manage local settings
    {"*"} Work with local agent sessions, notebooks, and workflows
workspace-codex-modal-title = Use Codex models in ZapNG
workspace-codex-modal-description-1 = Codex is OpenAI's most advanced agentic coding model for real-world engineering.
workspace-codex-modal-description-2 = Use Codex directly in the ZapNG Agent and leverage features like in-app code review, agent session sharing and file editing.
workspace-xwayland-crash-recovery-banner = We detected a crash during application startup, and adjusted your settings to use Xwayland for windowing. This can result in blurry text if you are using fractional scaling.
workspace-feature-intro-get-started = Get started
workspace-global-search-searching = Searching…
workspace-global-search-failed = Global search failed.
workspace-vertical-tabs-no-search-match = No tabs match your search.
workspace-vertical-tabs-unsaved = Unsaved
workspace-vertical-tabs-more-count = + { $count } more
workspace-vertical-tabs-and-more = and { $count } more
workspace-tab-group-tab-count =
    { $count ->
        [one] 1 tab
       *[other] { $count } tabs
    }
keybinding-desc-workspace-new-tab-group = Create new tab group
keybinding-desc-workspace-new-tab-group-from-tabs = Create tab group from active or selected tab(s)
keybinding-desc-workspace-remove-tabs-from-group = Remove active or selected tab(s) from group
keybinding-desc-workspace-pin-active-tab = Pin current tab
keybinding-desc-workspace-unpin-active-tab = Unpin current tab
keybinding-desc-workspace-pin-active-tab-group = Pin current tab group
keybinding-desc-workspace-unpin-active-tab-group = Unpin current tab group
keybinding-desc-workspace-copy-current-path = Copy current path
keybinding-desc-workspace-copy-current-path-menu = Copy Current Path
pane-get-started-new-session-in = {" "}New session in { $directory }  { $keystroke }
pane-group-unsupported-default-shell-banner = ZapNG doesn't currently support your default shell, falling back to zsh.{"  "}
pane-code-diff-requested-edit-title = Requested Edit
pane-header-toolbelt-feature-popup = Open files and review code diffs
keybinding-desc-root-view-hide-all-windows = Hide All Windows
keybinding-desc-root-view-show-hotkey-window = Show Dedicated Hotkey Window
keybinding-desc-root-view-hide-hotkey-window = Hide Dedicated Hotkey Window
menu-minimize-pane = Minimize pane
menu-maximize-pane = Maximize pane
menu-a11y-item-selected = { $item } Selected
menu-a11y-item-expanded = { $item } Expanded
menu-a11y-help-select-or-open-submenu = Press the up key or the down key to select a menu item. Press the right key to open the submenu
menu-a11y-help-select = Press the up key or the down key to select a menu item
menu-a11y-submenu-expanded = Submenu Expanded
menu-a11y-help-open-submenu = Press the right key to open the selected submenu
menu-a11y-submenu-closed = Submenu Closed
menu-a11y-help-submenu-close = Removing focus from a submenu will close the submenu
menu-a11y-menu-closed = Menu Closed
menu-a11y-help-close-menu = Press the escape key to close the menu
menu-a11y-action-selected = Action Selected
menu-a11y-help-execute = Press the enter key to execute the selected menu item action
ai-context-menu-category-files-and-folders = Files and folders
ai-context-menu-category-commands = Commands
ai-context-menu-category-blocks = Blocks
ai-context-menu-category-workflows = Workflows
ai-context-menu-category-notebooks = Notebooks
ai-context-menu-category-plans = Plans
ai-context-menu-category-diffs = Diffs
ai-context-menu-category-docs = Docs
ai-context-menu-category-tasks = Past tasks
ai-context-menu-category-rules = Rules
ai-context-menu-category-servers = Servers and integrations
ai-context-menu-category-terminal = Terminal
ai-context-menu-category-web = Web
ai-context-menu-category-recent-diff = Most recent diff
ai-context-menu-category-recent-block = Most recent block
ai-context-menu-category-code = Code
ai-context-menu-category-diff-sets = Diff sets
ai-context-menu-category-conversations = Conversations
ai-context-menu-category-skills = Skills
ai-context-menu-loading-results = Loading results...
search-ai-query-ran-ago = Ran { $time }
search-files-create-file-named = Create a file named { $name }…
search-tabs-title-with-index = { $title } · Tab { $index }
search-launch-config-window-count =
    { $count ->
        [one] 1 window{" "}
       *[other] { $count } windows
    }
search-launch-config-tab-count =
    { $count ->
        [one] 1 tab{" "}
       *[other] { $count } tabs
    }
search-bar-a11y-loading-suggestions = Loading { $filter } suggestions
search-bar-a11y-error-finding-results = Error finding results
search-bar-a11y-selected = Selected { $item }
search-command-search-placeholder = Search your history, workflows, and more
search-external-secrets-placeholder = Search for a secret
search-notebook-embedding-placeholder = Search for a reference
search-command-search-a11y-result-executed = Result executed
search-command-search-a11y-result-executed-help = Press Cmd-Up to navigate to the command's output.
search-command-search-a11y-result-accepted = Result accepted.
search-command-search-a11y-result-accepted-help = You can edit the command here before pressing Enter to execute it.
search-command-search-request-limit = Request limit reached. Please configure a BYOP provider or try again later.
search-command-search-title = Command Search
search-command-search-a11y-help = Search your history, workflows, and more.  Use the Up and Down arrows to browse search results after typing.  Press Enter to accept a selected result, inserting it into the terminal input.  Press Escape to close.
search-command-search-looking-for = I'm looking for...
search-command-search-example-queries = Example queries
search-command-search-ai-translate = Translate into shell command using ZapNG AI
search-command-search-ai-open = Ask ZapNG AI for command suggestions
search-command-search-ai-a11y-label = ZapNG AI: { $text }
search-a11y-command = Command: { $name }
search-a11y-conversation = Conversation: { $name }
search-a11y-rule = Rule: { $name }
search-a11y-skill = Skill: { $name }
search-a11y-section = Section: { $name }
search-a11y-notebook = Notebook: { $name }
search-a11y-notebook-with-description = Notebook: { $name } - { $description }
search-a11y-workflow = Workflow: { $name }
search-a11y-workflow-with-description = Workflow: { $name } - { $description }
search-a11y-history-item = History item: { $name }
search-a11y-project = Project: { $name }
search-a11y-ai-query = AI query: { $name }
search-a11y-secret = Secret: { $name }
search-a11y-env-var-collection = Environment Variables: { $name }
search-a11y-action-selected = Selected { $name }, { $keystroke }.
search-a11y-press-enter-to-confirm = Press enter to confirm.
search-a11y-press-enter-to-confirm-with-binding = Press enter to confirm. Use { $keystroke } binding to run this action in the future.
search-a11y-session-selected = Selected { $prompt }. { $context }.
search-a11y-press-enter-to-navigate-session = Press enter to navigate to this session.
search-a11y-directory = Directory: { $name }
search-a11y-file = File: { $name }
search-a11y-press-enter-to-open-directory = Press Enter to navigate to this directory
search-a11y-press-enter-to-open-file = Press Enter to open this file
search-a11y-create-file = Create file: { $name }
search-a11y-press-enter-to-create-file = Press Enter to create { $name } in the current directory
search-a11y-tab-selected = Selected tab: { $name }.
search-a11y-press-enter-to-navigate-tab = Press enter to navigate to tab: { $name }.
search-a11y-item-selected = Selected { $name }.
search-a11y-press-enter-to-use-launch-config = Press enter to use this launch configuration.
search-a11y-press-enter-to-launch-session = Press enter to launch this session.
slash-cmd-rename-conversation-desc = Rename the current conversation
slash-cmd-rename-conversation-hint = <new title>
quit-warning-running-processes-in-scope =
    You have { $count } { $count ->
        [one] process
       *[other] processes
    } running{ $location ->
        [windows] {" "}in { $places } windows
        [tabs] {" "}in { $places } tabs
       *[none] {""}
    }{ $scope ->
        [tab] {" "}in this tab.
        [window] {" "}in this window.
        [pane] {" "}in this pane.
       *[other] .
    }
quit-warning-sharing-sessions-in-scope =
    You are sharing { $count } { $count ->
        [one] session
       *[other] sessions
    }{ $scope ->
        [tab] {" "}in this tab.
        [window] {" "}in this window.
        [pane] {" "}in this pane.
       *[other] .
    }
quit-warning-unsaved-file-changes-in-scope =
    You have unsaved file changes{ $scope ->
        [tab] {" "}in this tab.
        [window] {" "}in this window.
        [pane] {" "}in this pane.
       *[other] .
    }
autoupdate-a11y-update-available = Update available.
autoupdate-a11y-update-available-help = Use the command palette to install and relaunch ZapNG
autoupdate-a11y-no-updates = No updates available
resource-center-binding-open-new-window = Open New Window
resource-center-binding-hide-app = Hide ZapNG
resource-center-binding-hide-others = Hide Others
resource-center-binding-quit-app = Quit ZapNG
resource-center-binding-minimize = Minimize
resource-center-changelog-fetch-error = Unable to fetch the latest changelog.
resource-center-read-all-changelogs = Read all changelogs
resource-center-invite-friend = Invite a friend to ZapNG
resource-center-mark-all-read = Mark all as read
resource-center-footer-docs = Docs
resource-center-essentials-title = ZapNG Essentials
tab-configs-fetching-branches = Fetching branches…
tab-configs-invalid-branch-name = Name can only contain letters, numbers, hyphens, and underscores
tab-configs-new-worktree-title = New worktree
tab-configs-select-repository = Select repository
tab-configs-select-branch = Select branch
tab-configs-autogenerate-branch-name = Autogenerate worktree branch name
tab-configs-worktree-branch-name = Worktree branch name
tab-configs-param-enter-placeholder = Enter { $name }
tab-configs-param-default = Default: { $value }
tab-configs-add-new-repo = + Add new repo...
tab-configs-remove-title = Remove '{ $name }'?
tab-configs-remove-body = This tab config will be permanently deleted. This action cannot be undone.
tab-configs-first-config-subtitle-with-session-type = Set up a reusable starting point for your tabs. Pick a repo, choose a session type, and optionally attach a worktree. Use it whenever you want to open a new tab with this setup.
tab-configs-first-config-subtitle = Set up a reusable starting point for your tabs. Pick a repo, optionally attach a worktree, and use it whenever you want to open a new tab with this setup.
tab-configs-select-directory = Select directory
tab-configs-select-git-repo-for-worktree = Select a git repository to enable worktree support
tab-configs-auto-create-worktree = Automatically create a worktree when opening a new tab
tab-configs-auto-branch-requires-worktree = You must select that you want to automatically create a worktree in order to select this
tab-configs-auto-generate-branch-name = Auto-generate worktree branch name
tab-configs-session-type-built-in-agent = ZapNG Agent
tab-configs-new-tab-config-name = New tab: { $repo }
tab-configs-new-worktree-branch-name-param = New worktree branch name
tab-configs-default-config-name = My Tab Config
find-regex-toggle-tooltip = Regex toggle
find-case-sensitive-tooltip = Case sensitive search
find-within-block-tooltip = Find in selected block
find-placeholder = Find
find-a11y-result-position = Result { $index } of { $count }.
find-a11y-result-help = Use enter and shift-enter to navigate between matches. Escape to quit.
find-a11y-no-results = No results.
find-scanning = Scanning...
find-a11y-type-phrase = Type searched phrase.
find-a11y-type-phrase-help = Press escape to quit, use enter and shift-enter to navigate between matches
toast-show-more = Show more
action-button-beta-badge = Beta
feature-popup-new-badge = NEW
uri-new-tab-created-title = New tab created
uri-new-tab-created-description = Go to ZapNG to see your new tab.
app-menu-standard-close-window = Close Window
app-menu-standard-quit = Quit ZapNG
app-menu-standard-hide = Hide ZapNG
app-menu-standard-hide-others = Hide Others
app-menu-standard-show-all = Show All
app-menu-standard-minimize = Minimize
app-menu-standard-zoom = Zoom
app-menu-standard-bring-all-to-front = Bring All to Front
app-menu-standard-toggle-full-screen = Toggle Full Screen
app-menu-standard-paste = Paste
workspace-lightbox-no-images = No images
tab-menu-pin-tab = Pin tab
tab-menu-unpin-tab = Unpin tab
## ANCHOR-I18N-MISC
onboarding-callout-query-tests = What tests exist in this repo, how are they structured, and what do they cover?
onboarding-callout-query-run-command = Run a command...
onboarding-callout-query-build = Tell the agent what to build...
coding-create-project-placeholder = What do you want to build?
coding-create-project-suggestion-1 = Build a Minesweeper clone in React
coding-create-project-suggestion-2 = Code a Node.js server that returns random quotes from a JSON file
coding-create-project-suggestion-3 = Write a CSV to JSON converter CLI
coding-create-project-suggestion-4 = Create a starter template for a résumé web page
coding-create-project-suggestion-5 = Make a Conway's Game of Life simulation
coding-clone-repo-placeholder = Provide a repository URL e.g. "git@github.com:username/project.git"
coding-project-create = Create new project
coding-project-create-tooltip = Create and initialize a brand new project
coding-project-open-repository = Open repository
coding-project-open-repository-tooltip = Open an existing local folder or repository
coding-project-clone-repository = Clone repository
coding-project-clone-repository-tooltip = Clone a repo from GitHub or another source
util-time-precise-over-week = >1 week
util-time-precise-days = { $value } days
util-time-precise-hours = { $value } hours
util-time-precise-minutes = { $value } min
util-time-precise-seconds = { $value } sec
util-time-precise-milliseconds = { $value } ms
util-time-years-ago = { $count ->
        [one] { $count } year ago
       *[other] { $count } years ago
    }
util-time-months-ago = { $count ->
        [one] { $count } month ago
       *[other] { $count } months ago
    }
util-time-weeks-ago = { $count ->
        [one] { $count } week ago
       *[other] { $count } weeks ago
    }
util-time-days-ago = { $count ->
        [one] { $count } day ago
       *[other] { $count } days ago
    }
util-time-hours-ago = { $count ->
        [one] { $count } hour ago
       *[other] { $count } hours ago
    }
util-time-minutes-ago = { $count ->
        [one] { $count } minute ago
       *[other] { $count } minutes ago
    }
util-time-minutes-ago-short = { $count } min ago
util-time-just-now = just now
util-time-just-now-sentence = Just now
ui-json-tree-object-keys = {"{}"} { $count ->
        [one] { $count } key
       *[other] { $count } keys
    }
ui-json-tree-array-items = [] { $count ->
        [one] { $count } item
       *[other] { $count } items
    }
util-path-remote-host = Remote host
util-tooltip-secret-not-sent = This wasn't included in the AI conversation.
util-tooltip-secret-will-not-be-sent = This won't be included in any AI conversations or shared blocks.
util-tooltip-secret-matched-org = Pattern matched your organization's secret redaction regex list.
util-tooltip-secret-matched-user = Pattern matched your secret redaction regex list.
util-tooltip-secret-matched-default = Pattern matched the secret redaction regex list.
voltron-ai-command-search = A.I. Command Search
voltron-workflows = Workflows
voltron-history-search = History Search
external-secrets-cli-not-installed = { $manager } CLI is not installed
external-secrets-view-install-docs = View { $manager } CLI installation documentation
external-secrets-integrate-onepassword = Integrate 1Password app with CLI
external-secrets-fetch-failed = { $manager } didn't return secrets (likely not configured or authenticated)
external-secrets-platform-not-supported = Platform not supported
input-suggestions-none = No suggestions
input-completions-none = No completions
input-completions-loading = Loading…
code-find-placeholder = Find
code-find-replace-placeholder = Replace
code-find-regex-tooltip = Regex toggle
code-find-case-sensitive-tooltip = Case sensitive search
code-find-preserve-case-tooltip = Preserve case
code-find-a11y-result = Result { $index } of { $total }.
code-find-a11y-result-help = Use enter and shift-enter to navigate between matches. Escape to quit.
code-find-a11y-no-results = No results.
code-find-a11y-replaced = Successfully replaced match. Selected match is { $index } of { $total }
code-find-a11y-replaced-help = Continue pressing Enter to replace more matches, or use up/down arrows to navigate.
code-find-a11y-replaced-last = Successfully replaced the last match.
code-goto-line-label = Go to line
code-goto-line-empty = Please enter a line number
code-goto-line-invalid-line = Please enter a valid line number
code-goto-line-invalid-column = Please enter a valid column number
code-gutter-add-hunk-as-context = Add diff hunk as context
code-gutter-save-to-attach-context = Save changes to attach as context.
code-gutter-revert-hunk = Revert diff hunk
code-gutter-save-to-revert = Save changes to revert
code-gutter-add-comment = Add comment on line
code-gutter-save-to-comment = Save changes to add comment
code-gutter-show-comment = Show saved comment
code-diff-suggested-fixes-title = Suggested fixes based on your last command:
code-comment-imported-from-github = Comment imported from GitHub
code-footer-tab-config-skill-tooltip = Open agent input with the /update-tab-config skill
code-footer-tab-config-skill-disabled-tooltip = Enable AI to use the /update-tab-config skill
code-footer-tab-config-hint = Use the ZapNG Agent to update this config
code-file-tree-file-fallback = File
code-file-tree-folder-fallback = Folder
code-editor-add-as-context = Add as context
code-editor-stale-file-banner = This file has saved changes that are not reflected here.
code-editor-remote-disconnected-banner = Remote host disconnected. You will not be able to see updates and save changes.
code-view-new-file-suffix = {" "}(new)
code-save-remote-disconnected-toast = Cannot save — remote session disconnected.
code-view-close-saved = Close saved
code-review-tooltip-hide-file-navigation = Hide file navigation
code-review-discard-blocked-by-git-operation = Cannot discard changes while a git operation (merge, rebase, etc.) is in progress
code-review-no-changes-to-discard = No changes to discard
code-review-uncommitted-changes = Uncommitted changes
code-review-loading-open-changes = Loading open changes...
code-review-error-loading-diffs = Error loading diffs
code-review-cannot-detect-diffs = Cannot detect diffs for this folder
code-review-zero-state-description = As you or the Agent make changes, you'll be able to track them here.
code-review-repo-initialized-with-rules = Repo is initialized with a { $file_name } file.
code-review-file-unsaved-changes-tooltip = This file has unsaved changes. { $shortcut } to save
code-review-binary-file-no-diff = Binary file - no diff available
code-review-file-renamed-without-changes = File renamed without changes
code-review-new-empty-file = New empty file
code-review-unable-to-load-file-content = Unable to load file content
code-review-no-file-selected = No file selected
code-review-no-files-to-discard = No files to discard
code-review-diff-removed-toast = Diff removed
code-review-cannot-attach-context-while-running = Cannot attach context when terminal is running
code-review-cannot-attach-diff-without-input = Cannot attach diff while input is not available
code-review-pr-number = PR #{ $number }
code-review-refreshing-pr-info = Refreshing PR info
code-review-outdated-section-header = { $count ->
    [one] 1 comment will be omitted because it is outdated.
   *[other] { $count } comments will be omitted because they are outdated.
}
code-review-outdated-comment-count = { $count ->
    [one] 1 outdated comment
   *[other] { $count } outdated comments
}
code-review-comment-count = { $count ->
    [one] 1 comment
   *[other] { $count } comments
}
code-review-outdated-count = { $count } outdated
code-review-cli-agent = CLI agent
code-review-diff-too-large = Diff is too large to render
code-review-file-too-large = File is too large to render
code-review-diff-menu-no-matches = No matches
code-review-header-reviewing-open-changes = Reviewing open changes
code-review-comment-outdated-chip = Outdated
code-review-comment-from-github = From GitHub
code-review-comment-default-title = Review Comment
keybinding-desc-code-review-toggle-file-navigation = Toggle file navigation in code review
code-review-git-error-no-staged-changes = No staged changes to commit.
code-review-git-error-no-changes = No changes to commit.
code-review-git-error-identity = Git identity not configured. Set user.name and user.email.
code-review-git-error-rejected = Remote has new changes — pull before pushing.
code-review-git-error-no-remote = No remote configured for this branch.
code-review-git-error-auth = Authentication failed. Check your Git credentials.
code-review-git-error-network = Network error. Check your connection.
code-review-git-error-repo-not-found = Remote repository not found.
code-review-git-error-gh-missing = GitHub CLI (gh) not installed. See https://cli.github.com/.
code-review-git-error-gh-auth = GitHub CLI not authenticated. Run `gh auth login`.
code-review-git-error-in-progress = Another git operation is in progress. Finish or abort it first.
code-review-git-error-generic = Git operation failed.
code-review-git-dialog-branch-label = Branch
code-review-git-dialog-commit-title = Commit your changes
code-review-git-dialog-publish-title = Publish branch
code-review-git-dialog-push-title = Push changes
code-review-git-dialog-create-pr-title = Create pull request
code-review-git-dialog-file-count = { $count ->
    [one] 1 file
   *[other] { $count } files
}
code-review-git-dialog-creating = Creating…
code-review-git-dialog-default-branch = default branch
code-review-git-dialog-changes-label = Changes
code-review-git-dialog-commit-and-push = Commit and push
code-review-git-dialog-commit-and-publish = Commit and publish
code-review-git-dialog-enter-commit-message = Enter a commit message
code-review-git-dialog-committed-toast = Changes successfully committed.
code-review-git-dialog-committed-and-pushed-toast = Changes committed and pushed.
code-review-git-dialog-include-unstaged = Include unstaged
code-review-git-dialog-publishing = Publishing…
code-review-git-dialog-pushing = Pushing…
code-review-git-dialog-published-toast = Branch successfully published.
code-review-git-dialog-pushed-toast = Changes successfully pushed.
code-review-git-dialog-included-commits = Included commits
editor-image-attachment-unsupported-model = Image attachment isn't supported by this model
editor-image-attachment-query-limit = Image attachment is disabled — limit is { $limit } per query
editor-image-attachment-conversation-limit = Image attachment is disabled — limit is { $limit } per conversation
editor-attach-images = Attach images
editor-cycle-suggestions = Cycle suggestions
keybinding-desc-code-vim-scroll-half-page-down = Scroll down half a page (vim)
keybinding-desc-code-vim-scroll-half-page-up = Scroll up half a page (vim)
editor-rich-image-too-large = Image too large to display
editor-rich-embed-not-found = Embed not found
editor-rich-expand-all-lines = Expand all lines
editor-rich-mermaid-rendering = Rendering Mermaid diagram…
editor-rich-mermaid-syntax-error = Error rendering Mermaid diagram. Please check syntax.
editor-rich-mermaid-failed = Failed to render Mermaid diagram
editor-rich-paragraph-placeholder = Type text or Markdown, or '/' to insert content
editor-rich-paragraph-placeholder-without-slash = Type text or Markdown
editor-rich-todo-list-placeholder = To-do list
editor-rich-list-placeholder = List
editor-rich-unmodified-lines = { $count ->
    [one] 1 unmodified line
   *[other] { $count } unmodified lines
}
notebook-run-in-terminal = Run in terminal
notebook-find-no-matches = No matches
notebook-find-a11y-enable-regex = Enable regex search
notebook-find-a11y-disable-regex = Disable regex search
notebook-find-a11y-enable-case-sensitive = Enable case-sensitive search
notebook-find-a11y-disable-case-sensitive = Disable case-sensitive search
notebook-find-a11y-close = Close find bar
notebook-block-text = Text
notebook-block-heading-1 = Heading 1
notebook-block-heading-2 = Heading 2
notebook-block-heading-3 = Heading 3
notebook-block-heading-4 = Heading 4
notebook-block-heading-5 = Heading 5
notebook-block-heading-6 = Heading 6
notebook-block-command = Command
notebook-block-bulleted-list = Bulleted list
notebook-block-numbered-list = Numbered list
notebook-block-code = Code
notebook-block-todo-list = To-do list
notebook-a11y-convert-to = Convert to { $block }
notebook-a11y-remove-link = Remove link
notebook-a11y-shift-tab = Shift-tab
notebook-a11y-edit-link = Edit link
notebook-a11y-copy-link = Copy link
notebook-a11y-open-link = Open link: { $link }
notebook-a11y-secondary-click = Secondary click on { $link }
notebook-a11y-delete-line-left = Delete line left
notebook-a11y-delete-line-right = Delete line right
notebook-a11y-delete-word-right = Delete word right
notebook-a11y-cut-line-left = Cut line left
notebook-a11y-cut-line-right = Cut line right
notebook-a11y-cut-word-left = Cut word left
notebook-a11y-cut-word-right = Cut word right
notebook-a11y-show-character-palette = Show character palette
notebook-a11y-show-find-bar = Show find bar
notebook-a11y-open-block-insertion-menu = Open block-insertion menu
notebook-a11y-open-embedded-object-search = Open embedded object search menu
notebook-a11y-insert-block = Insert { $block } block
notebook-a11y-deselect-command = De-select command
notebook-a11y-deselect-command-help = Switch from selecting commands to selecting text
notebook-a11y-change-code-block-language = Change code block language to { $language }
notebook-a11y-copy-code-block = Copy code block
notebook-a11y-toggle-task-list = Toggle task list
notebook-open-full-screen = Open full screen
notebook-file-unnamed = Unnamed
cloud-object-type-plan = Plan
cloud-object-type-workflow = Workflow
cloud-object-type-rule = Rule
cloud-object-type-mcp-server = MCP server
cloud-object-toast-saved-to = { $object } saved to { $container }
cloud-object-toast-updated = { $object } updated
cloud-object-toast-moved-to = { $object } moved to { $container }
cloud-object-toast-trashed = { $object } trashed
cloud-object-toast-restored = { $object } restored
cloud-object-toast-left = Left { $object }
cloud-object-toast-create-failed = Failed to create { $object }
cloud-object-toast-update-failed = Failed to update { $object }
cloud-object-toast-move-failed = Failed to move { $object }
cloud-object-toast-trash-failed = Failed to trash { $object }
cloud-object-toast-restore-failed = Failed to restore { $object }
cloud-object-toast-delete-failed = Failed to delete { $object }
cloud-object-toast-leave-failed = Failed to leave { $object }
cloud-object-toast-workflow-rejected = This workflow could not be saved because changes were made while you were editing.
cloud-object-toast-env-vars-rejected = Environment variables could not be saved because changes were made while you were editing.
cloud-object-toast-rule-rejected = Rule could not be saved because changes were made while you were editing.
cloud-object-toast-take-edit-access-failed = Failed to start editing { $object }
cloud-object-toast-deleted-forever = { $count ->
        [one] 1 object deleted forever
       *[other] { $count } objects deleted forever
    }
cloud-object-toast-trash-emptied = { $count ->
        [one] Trash emptied: 1 object deleted forever
       *[other] Trash emptied: { $count } objects deleted forever
    }
cloud-object-toast-empty-trash-failed = Failed to empty trash
cloud-object-toast-trash-already-empty = No objects in trash to empty
notebook-link-file-not-found = File not found
notebook-link-no-base-directory = No base directory
notebook-link-broken = Broken file link
notebook-content-contains-secrets = This notebook cannot be saved because its content contains secrets
notebook-title-contains-secrets = This notebook cannot be saved because its title contains secrets
notebook-no-longer-accessible = You no longer have access to this notebook
notebook-moved-to-trash = Notebook was moved to trash
notebook-other-user = Other user
notebook-modifier-click = [{ $modifier } Click]
notebook-a11y-pasting = Pasting: { $text }
notebook-a11y-selected-workflow = Selected workflow: { $command }
notebook-command-from = Command from { $name }
notebook-user-is-editing = { $editor } is editing
workflow-categories-all = All
workflow-categories-mine = My Workflows
workflow-categories-repository = Repository Workflows
workflow-categories-a11y-showing-category = Showing workflows with category { $category }
workflow-categories-a11y-showing-all = Showing all workflows
workflow-categories-a11y-showing-mine = Showing my workflows
workflow-categories-a11y-showing-project = Showing project workflows
workflow-categories-a11y-selected = Selected { $name } { $content }
workflow-categories-no-match = No matching workflows found.
workflow-categories-heading = Categories
workflow-categories-a11y-title = Workflows
workflow-categories-a11y-help = Search or use arrow up and arrow down keys to navigate and find a workflow. Use enter to confirm the workflow and esc to quit.
workflow-categories-search-placeholder = Search workflows
workflow-info-edit-prompt = Edit prompt
workflow-info-edit-workflow = Edit workflow
workflow-info-command-edited = Command edited.
workflow-info-cycle-parameters = to cycle parameters
workflow-info-save-as-workflow = Save as workflow
workflow-info-view-context = View Context
workflow-command-placeholder = 
    echo "Hello {"{{"}your_name{"}}"}" # insert arguments with curly braces
    # enter a single-line command or an entire shell script
workflow-alias-help = Aliases allow you to create short strings to execute workflows. Each alias can have different argument values and environment variables, and aliases are personal to you.
workflow-run-in-zapng = Run in ZapNG
workflow-error-saving-aliases = Error saving aliases
workflow-contains-secrets = This workflow cannot be saved because it contains secrets
workflow-create-failed = Could not create workflow
workflow-prompt-copied = Prompt copied.
workflow-command-copied = Command copied.
workflow-aliases = Aliases
workflow-no-longer-accessible = You no longer have access to this workflow
workflow-moved-to-trash = Workflow moved to trash
workflow-add-alias = Add alias
drive-export-open-in-finder = Open in Finder
drive-export-open-in-folder = Open in folder
drive-export-failed-named = Failed to export { $name }
drive-export-failed = Export failed
drive-export-succeeded-named = Exported { $name }
drive-export-succeeded = Exported object
drive-sort-last-updated = Last updated
drive-sort-last-trashed = Last trashed
drive-sort-a-to-z = A to Z
drive-sort-z-to-a = Z to A
drive-sort-type = Type
drive-item-unknown-user = unknown user
drive-item-unknown-team = unknown team
drive-item-from-owner = From { $owner }
drive-import-parse-failed = Failed to parse file: { $error }
workflow-enum-dynamic-placeholder = 
    # Enter a shell command that generates variants, delimited by newlines.

    git branch -a
cloud-object-runs-last-day = { $count -> 
        [one] { $count } run in the last day
       *[other] { $count } runs in the last day
    }
cloud-object-runs-last-week = { $count -> 
        [one] { $count } run in the last week
       *[other] { $count } runs in the last week
    }
cloud-object-runs-last-month = { $count -> 
        [one] { $count } run in the last month
       *[other] { $count } runs in the last month
    }
cloud-object-runs-last-year = { $count -> 
        [one] { $count } run in the last year
       *[other] { $count } runs in the last year
    }
cloud-object-edited-ago = Edited { $time }
cloud-object-edited-by-ago = { $name } edited { $time }
cloud-object-last-edited-by = Last edited by { $name }
cloud-object-days-until-permanent-deletion = { $count -> 
        [one] 1 day until permanent deletion
       *[other] { $count } days until permanent deletion
    }
cloud-object-space-personal = Personal
cloud-object-space-team = Team
cloud-object-space-shared = Shared with me
cloud-object-sync-failed-to-save = Failed to save
cloud-object-grab-edit-currently-edited = This notebook is currently being edited
cloud-object-grab-edit-anyway = Edit anyway
cloud-object-grab-edit-description = If you take edit controls, the current editor will be forced into view mode
env-vars-title-label = Title
env-vars-description-label = Description
env-vars-variable-placeholder = Variable
env-vars-value-placeholder = Value
env-vars-description-placeholder = Description
env-vars-education = Add secret or command. ZapNG never stores external secrets
env-vars-secret-conflict-enterprise = This environment variable cannot be created due to conflicts with your enterprise's secret redaction settings. Contact a team admin for details.
env-vars-secret-conflict-user = This environment variable cannot be created due to conflicts with your secret redaction settings. Save the secret as an environment variable (in your shell config or a .env file), or change your secret redaction settings under privacy in settings.toml.
env-vars-invoke-failed = An error occurred while trying to invoke the env var
env-vars-menu-command = Command
env-vars-menu-clear-secret = Clear secret
env-vars-menu-minimize-pane = Minimize pane
env-vars-menu-maximize-pane = Maximize pane
env-vars-no-longer-accessible = You no longer have access to these environment variables
env-vars-moved-to-trash = Environment variables were moved to trash
env-vars-load = Load
env-vars-secret-command = Secret command
env-vars-block-run = Run
env-vars-block-waiting-for-user = OK if I run this command and read the output?
## ANCHOR-I18N-AI
# ai lane, part A: agent blocks, inline actions and code blocks
ai-block-waiting-for-instructions = Agent waiting for instructions...
ai-block-loading-warping = Warping...
ai-block-status-naming-model = { $message } with { $model }...
ai-block-status-naming-model-no-ellipsis = { $message } with { $model }
ai-block-loading-adjusting = Adjusting tasks...
ai-block-loading-generating-fix = Generating fix...
ai-block-loading-creating-diff = Creating diff...
ai-block-loading-preparing-question = Preparing question...
ai-block-loading-generating-plan = Generating plan...
ai-block-loading-updating-plan = Updating plan...
ai-block-loading-summarizing-conversation = Summarizing conversation...
ai-block-loading-summarizing-output = Summarizing command output...
ai-block-loading-reading-files = Reading files...
ai-block-loading-grepping = Grepping...
ai-block-loading-finding-files = Finding files...
ai-block-loading-executing-command = Executing command...
ai-block-loading-writing-command-input = Writing command input...
ai-block-loading-waiting-for-exit = Waiting for command to exit...
ai-block-loading-searching-web = Searching the web...
ai-block-loading-fetching-pr-comments = Fetching PR comments...
ai-block-blocked-write-to-command = Can I write the following to this running command?
ai-block-blocked-read-files = Grant access to the following files?
ai-block-blocked-search-directory = OK if I search the files in this directory?
ai-block-error-apology = I'm sorry, I couldn't complete that request.
ai-block-error-internal = Internal ZapNG error.
ai-block-error-server-overloaded = ZapNG is currently overloaded. Please try again later.
ai-block-error-aws-credentials = AWS credentials expired or missing for { $model_name }. Please refresh your AWS credentials.
ai-block-error-invalid-api-key = Provided API key is not valid
ai-block-error-invalid-api-key-detail = Failed to authenticate with { $provider } when using { $model_name }. Double-check that your API key is correct.
ai-block-elapsed-seconds = { $count ->
        [one] 1 second
       *[other] { $count } seconds
    }
ai-block-next-check-in = {" "}· Next check in { $time }
ai-block-loading-calling-mcp-tool = Calling "{ $name }" MCP tool...
ai-block-loading-calling-mcp-tool-on-server = Calling "{ $name }" MCP tool on { $server }...
ai-block-loading-reading-mcp-resource = Reading "{ $name }" MCP resource...
ai-block-take-over = Take over
ai-block-take-over-tooltip = Take over control of the command
ai-block-exit = Exit
ai-block-exit-agent-input = Exit agent input
ai-block-show-responses = Show responses
ai-block-hide-responses = Hide responses
ai-block-show-agent-responses = Show agent responses
ai-block-hide-agent-responses = Hide agent responses
ai-block-stop-agent-task = Stop agent task
ai-block-auto-queue-on = Auto-queue is on: your next prompt will be queued
ai-block-auto-queue-off = Auto-queue next prompt while agent is responding
ai-block-mermaid-diagram = Mermaid diagram
ai-block-debug-information = Debug information: { $debug_info }
ai-block-copy-debug-id = Copy debug ID
ai-block-short-seconds = { $count }s
ai-block-short-minutes = { $count }m
ai-block-fallback-primary-failed-named = The primary model ({ $primary }) failed. Retrying with the fallback model.
ai-block-fallback-primary-failed = The primary model failed. Retrying with the fallback model.
ai-block-fallback-warping-with = Warping with { $name }.
ai-block-fallback-warping-with-other = Warping with another model.
ai-block-thought-for = Thought for { $duration }
ai-block-thinking = Thinking
ai-block-failed-to-read-files = Failed to read files
ai-block-conversation-summarized = Conversation summarized
ai-block-conversation-search-named = { $state ->
        [done] Searched conversation { $name }
       *[running] Searching conversation { $name }
    }
ai-block-conversation-search-current = { $state ->
        [done] Searched this conversation
       *[running] Searching this conversation
    }
ai-block-conversation-search-query = : { $query }
ai-block-refunded-credits = { $count ->
        [one] Sorry you had a bad experience with this interaction. We've refunded you 1 credit. We appreciate your feedback!
       *[other] Sorry you had a bad experience with this interaction. We've refunded you { $count } credits. We appreciate your feedback!
    }
ai-block-response-not-counted = This response won't count towards your usage.
ai-block-stopped-task-numbered = Stopped task { $index }/{ $total }: "{ $title }"
ai-block-stopped-task-named = Stopped task: "{ $name }"
ai-block-stopped-task = Stopped task
ai-block-open-skill = Open skill
ai-inline-action-always-allow-readonly-commands = Always allow the ZapNG Agent to execute read-only commands (relies on model)
ai-block-citation-zapng-docs = ZapNG Docs
ai-block-manage-autonomy-permissions = Manage AI Autonomy permissions
ai-block-could-not-apply-changes = Could not apply changes to file.
ai-block-suggestion-edited-in-another-tab = This suggestion is being edited in another tab.
ai-block-new-conversation-started = New conversation started
ai-block-continuing-current-conversation = Continuing current conversation
ai-block-new-conversation-suggestion-cancelled = New conversation suggestion cancelled
ai-block-start-new-conversation = Start a new conversation
ai-block-topic-changed = It seems like the topic changed. Would you like to make a new conversation?
ai-block-current-directory = the current directory
ai-block-comment-addressed = Comment addressed: "{ $content }"
ai-block-blocked-read-mcp-resource = OK if I read this MCP resource?
ai-block-references = References
ai-block-suggestions = Suggestions:
ai-block-todos-tasks = Tasks
ai-block-todos-outdated = Outdated
ai-block-list-separator = {", "}
ai-block-todos-completed = Completed { $items }
ai-block-attached-selected-text = selected text
ai-block-attached-blocks = { $count ->
        [one] 1 block
       *[other] { $count } blocks
    }
ai-block-allow = Allow
ai-block-refine = Refine
ai-block-take-control = Take control
ai-block-response-not-counted-take-over = This response won't count towards your usage. "Take over" to continue.
ai-block-blocked-transfer-control = Agent is asking you to take control.
ai-block-searching-web-for = Searching the web for "{ $query }"
ai-block-grep-for-in = Grep for `{ $query }` in { $path }
ai-block-grep-patterns-in = Grep for the following patterns in { $path }:
    { $patterns }
ai-block-search-files-matching-in = Search for files that match `{ $pattern }` in { $path }
ai-block-find-files-patterns-in = Find files that match the following patterns in { $path }:
    { $patterns }
ai-block-mcp-tool-command = MCP Tool: { $name }
ai-block-mcp-tool-command-with-input = MCP Tool: { $name } ({ $input })
ai-block-continue-current-conversation = Continue current conversation
ai-block-navigate-to-open-comments = Navigate to { $path } to open these comments
ai-block-to-toggle-selection = to toggle selection
ai-block-credits-whole = { $count ->
        [one] 1 credit
       *[other] { $count } credits
    }
ai-block-credits-decimal = { $amount } credits
ai-code-block-add-as-context = Add as Context
ai-code-block-run-in-terminal = Run in terminal
ai-block-queued = Queued
ai-ask-user-skip-all = Skip all
ai-ask-user-other = Other...
ai-ask-user-agent-questions = Agent questions
ai-ask-user-select-all-that-apply = {" "}(select all that apply)
ai-ask-user-allow-agent-to-ask = Allow the agent to ask questions:
ai-ask-user-question-prefixed = Q: { $question }
ai-ask-user-answer-prefixed = A: { $answer }
ai-ask-user-skipped = Skipped
ai-inline-action-aws-running-login = Running `{ $command }`...
ai-inline-action-aws-credentials-expired = AWS credentials expired or missing
ai-inline-action-aws-auth-failed = Failed to authenticate with AWS Bedrock when using { $model_name }. Run `{ $command }` to refresh credentials.
ai-inline-action-aws-always-run-automatically = Always run automatically
ai-inline-action-accept-and-continue = Accept and continue with agent
ai-inline-action-iterate-with-agent = Iterate with agent
ai-inline-action-revert-failed = Failed to revert changes to { $file_name }
ai-inline-action-edits-still-saving = The file edits are still being saved
ai-inline-action-edits-already-reverting = The file edits are already being reverted
ai-inline-action-open-config = Open config
ai-inline-action-file-new = { $file_name } (new)
ai-inline-action-file-deleted = { $file_name } (deleted)
ai-inline-action-file-renamed-without-changes = File renamed without changes
ai-inline-action-manage-suggested-code-banner = Manage suggested code banner settings
ai-inline-action-stub-renamed = (renamed)
ai-inline-action-stub-deleted-file = (deleted file)
ai-inline-action-file-fallback = file
ai-inline-action-generating-command = Generating command...
ai-inline-action-ok-to-run-command = OK if I run this command and read the output?
ai-inline-action-ok-to-call-mcp-tool = OK if I call this MCP tool?
ai-inline-action-ok-to-call-mcp-tool-named = OK if I call MCP tool { $tool }
ai-inline-action-ok-to-call-mcp-tool-on-server = OK if I call MCP tool { $tool } on server { $server }
ai-inline-action-agent-monitoring-command = Agent is monitoring command...
ai-inline-action-agent-needs-input = Agent needs your input to continue
ai-inline-action-user-in-control = User is in control.
ai-inline-action-paused-agent-user-in-control = Paused agent. User is in control.
ai-inline-action-user-in-control-short = User in control
ai-inline-action-agent-ran-into-issue = Agent ran into an issue. Take over control.
ai-inline-action-viewing-command-detail = Viewing command detail
ai-inline-action-viewing-mcp-tool-detail = Viewing MCP tool call detail
ai-inline-action-viewing-mcp-tool-named = Viewing MCP tool { $tool }
ai-inline-action-viewing-mcp-tool-on-server = Viewing MCP tool { $tool } on { $server }
ai-inline-action-mcp-tool-on-server = { $tool } on { $server }
ai-inline-action-copied-from = Copied from
ai-inline-action-derived-from = Derived from
ai-inline-action-profile-always-ask = Your profile is set to always ask for permission to execute commands.
ai-inline-action-manage-command-execution = Manage command execution setting
ai-inline-action-risk-line = { $label }: { $reason }
ai-inline-action-error-formatting-json = Error formatting JSON
ai-inline-action-mcp-response = { $command }
    
    Response: { $result }
ai-inline-action-url-count = { $count ->
        [one] 1 URL
       *[other] { $count } URLs
    }
ai-inline-action-fetching-from-web = Fetching from the web...
ai-inline-action-fetching-web-pages = Fetching { $count } web pages...
ai-inline-action-fetched-web-pages = Fetched { $count } web pages
ai-inline-action-fetched-some-web-pages = Fetched { $fetched } of { $count } web pages
ai-inline-action-no-urls-fetched = No URLs fetched
ai-inline-action-web-fetch-failed = Web page fetch failed
ai-inline-action-searching-web-for = Searching the web for "{ $query }"...
ai-inline-action-searched-web = Searched the web
ai-inline-action-searched-web-for = Searched the web for "{ $query }"
ai-inline-action-no-urls-found = No URLs found
ai-inline-action-web-search-failed = Web search failed
ai-inline-action-web-search-failed-for = Web search failed for "{ $query }"
ai-agent-view-error-already-in-agent-view = Already in agent mode.
ai-agent-view-error-enter-long-running-command = Cannot enter agent mode while a command is running.
ai-agent-view-error-exit-long-running-command = Cannot exit agent mode while a command is running.
ai-agent-view-error-exit-as-viewer = Cannot exit the conversation as a viewer.
ai-agent-view-error-exit-ambient-agent = Cannot exit the agent.
ai-orchestration-focus-pane = Focus pane
ai-orchestration-open-in-new-pane = Open in new pane
ai-orchestration-open-in-new-tab = Open in new tab
ai-orchestration-view-in-oz = View in ZapNG
ai-orchestration-stop-agent = Stop agent
ai-orchestration-delete-agent = Delete agent
ai-orchestration-kill-agent = Kill agent
ai-orchestration-orchestrator = Orchestrator
ai-agent-view-zero-state-init-hint = to index this codebase and generate an AGENTS.md for optimal performance
ai-agent-view-zero-state-never-indexed = Never
ai-footer-enable-agent-notifications = Enable { $agent } notifications
ai-footer-plugin-operation-error = { $label }: { $error }
ai-footer-voice-input-enabled-toast = Voice input is enabled. You can also press and hold the `{ $key }` key to activate voice input (configure in Settings > AI > Voice)
ai-footer-context-remaining = { $percent }% context remaining
ai-usage-summary-header = USAGE SUMMARY
ai-usage-credits-spent-last-response = Credits spent (last response)
ai-usage-credits-spent-total = Credits spent (total)
ai-usage-credits-spent = Credits spent
ai-usage-tool-calls = Tool calls
ai-usage-tool-call-count = { $count ->
    [one] { $count } call
   *[other] { $count } calls
}
ai-usage-models = Models
ai-usage-models-in-category = Models ({ $category })
ai-usage-category-primary-agent = Primary Agent
ai-usage-category-full-terminal-use = Full Terminal Use
ai-usage-full-terminal-use-tooltip = You can change which model is used for full terminal use in the AI settings page
ai-usage-context-window-used = Context window used
ai-usage-tool-call-summary-header = TOOL CALL SUMMARY
ai-usage-files-changed = Files changed
ai-usage-file-count = { $count ->
    [one] { $count } file
   *[other] { $count } files
}
ai-usage-diffs-applied = Diffs applied
ai-usage-commands-executed = Commands executed
ai-usage-command-count = { $count ->
    [one] { $count } command
   *[other] { $count } commands
}
ai-usage-last-response-time-header = LAST RESPONSE TIME
ai-usage-time-to-first-token = Time to first token
ai-usage-total-agent-response-time = Total agent response time
ai-usage-total-time-including-tool-calls = Total time (including tool calls)
ai-usage-turn-title = Turn
ai-usage-turn-tooltip = Turn: { $tokens }
ai-usage-turn-input = Input
ai-usage-turn-output = Output
ai-usage-turn-cache-read = Cache read
ai-usage-turn-cache-write = Cache write
ai-usage-turn-web-search = Web search
ai-usage-turn-inference-usage-header = INFERENCE USAGE
ai-usage-turn-context-window-usage = Context window usage
ai-usage-turn-response-time-header = RESPONSE TIME
ai-usage-turn-token-count = { $count ->
    [one] { $tokens } token
   *[other] { $tokens } tokens
}
ai-usage-turn-search-count = { $count ->
    [one] { $count } search
   *[other] { $count } searches
}
ai-usage-seconds = { $seconds } seconds
ai-usage-popover-title = Conversation
ai-usage-popover-tooltip = Conversation usage: { $usage }
ai-usage-popover-tooltip-empty = Conversation usage
ai-usage-popover-all-models = All models
ai-usage-popover-no-breakdown = No detailed breakdown available
ai-prompt-alert-no-connection = No internet connection
ai-prompt-alert-at-limit = At Limit -
ai-prompt-alert-out-of-credits = Out of credits
ai-prompt-alert-configure-local-provider = Configure local AI provider
ai-prompt-alert-use-own-api-keys = use your own API keys
ai-plan-agent-unaware-of-edits = Agent is unaware of recent plan edits
ai-plan-view-plan = View plan
ai-plan-view-todo-list = View todo list
ai-summarization-cancel-title = Cancel summarization?
ai-summarization-cancel-body = Summarization is already running. If you cancel now, the request may still incur cost, any progress so far will be lost, and restarting will take longer.
    
    Are you sure you want to cancel?
ai-suggested-rule-header = Suggested rule
ai-suggested-rule-editing-disabled-offline = Editing is disabled while offline.
ai-suggestion-chip-add-rule-tooltip = Add rule: { $content }
ai-suggestion-chip-suggested-prompt-tooltip = Suggested prompt:
    { $prompt }
ai-controller-error-stream-finished-other = Response stream finished unexpectedly (with finish reason `Other`).
ai-controller-error-context-window-exceeded = Input exceeded context window limit.
ai-controller-error-llm-unavailable = The LLM is currently unavailable.
ai-controller-error-stream-internal-error = Response stream finished unexpectedly with internal error: { $message }
ai-controller-error-byop-required = ZapNG requires a configured BYOP provider in Settings
ai-conversation-rename-empty-title = Please provide a conversation title
ai-conversation-rename-empty-conversation = You can't rename an empty conversation
ai-conversation-rename-not-found = Conversation not found
ai-conversation-rename-not-ready = Your conversation is still syncing. Try renaming it again in a moment.
ai-conversation-rename-success = Conversation renamed to { $title }
ai-conversation-rename-title-too-long = Conversation title must be { $max } characters or fewer
ai-conversation-details-default-title = Conversation
ai-conversation-details-cloud-agent-run = Cloud agent run
ai-conversation-details-created-by = Created by { $creator } • { $time }
ai-conversation-details-status = Status
ai-conversation-details-harness = Harness
ai-conversation-details-open-in-github = Open in GitHub
ai-conversation-details-initial-query = Initial query
ai-conversation-details-artifacts = Artifacts
ai-conversation-details-credits-used = Credits used
ai-conversation-details-inference = Inference
ai-conversation-details-inference-tooltip = Credits spent on AI model requests
ai-conversation-details-compute = Compute
ai-conversation-details-compute-tooltip = Credits spent on sandbox compute time
ai-conversation-details-cost-label = { $label }:{" "}
ai-conversation-details-directory = Directory
ai-conversation-details-conversation-id = Conversation ID
ai-conversation-details-run-id = Run ID
ai-conversation-details-run-time = Run time
# A chrono format string for the creation time of a run.
ai-conversation-details-created-on-format = %I:%M %p on %-m/%-d/%Y
ai-conversation-details-created-on = Created on
ai-conversation-details-open-conversation = Open conversation
ai-conversation-details-copy-link-to-run = Copy link to run
ai-conversation-details-fork-conversation = Fork conversation
ai-document-default-planning-title = Planning document
ai-document-update-plan-click = Click
ai-document-update-plan-tooltip = This plan has changes the agent isn't aware of. { $action } to stop the agent's current task and send the updated plan
ai-document-version-restored-from = { $version } (restored from { $from })
ai-artifact-untitled-plan = Untitled Plan
ai-artifact-open-plan = Open plan
ai-artifact-copy-branch-name = Copy branch name
ai-artifact-open-pull-request = Open pull request
ai-agent-run-task-blocked = Task blocked
ai-agent-run-status-queued = Queued
ai-agent-run-status-pending = Pending
ai-agent-run-status-claimed = Claimed
ai-agent-run-status-in-progress = In progress
ai-agent-run-status-done = Done
ai-agent-run-status-failed = Failed
ai-agent-run-status-error = Error
ai-agent-run-status-blocked = Blocked
ai-agent-run-status-cancelled = Cancelled
ai-agent-run-not-started = Not started
ai-agent-run-time-seconds = { $count ->
    [one] { $count } second
   *[other] { $count } seconds
}
ai-agent-run-time-minutes = { $count ->
    [one] { $count } minute
   *[other] { $count } minutes
}
ai-footer-no-plugin-manager = No plugin manager available
ai-llms-disabled-admin = This model has been disabled by your team admin.
ai-llms-disabled-out-of-requests = Please upgrade your plan to make more requests.
ai-llms-disabled-provider-outage = This model is temporarily unavailable due to a provider outage.
ai-llms-disabled-requires-upgrade = Please upgrade your plan to access this model.
ai-llms-disabled-unavailable = This model is unavailable.
ai-model-menu-profile-default = Profile default
ai-model-menu-disabled = disabled
ai-rules-editor-add-title = Add Rule
ai-rules-editor-edit-title = Edit Rule
ai-mcp-toast-path-required = PATH required to launch MCP server. Please open a new terminal session to autopopulate PATH.
ai-mcp-toast-authenticated = Successfully authenticated { $server_name } MCP server
ai-mcp-provider-other-agents = Other Agents
settings-byop-compaction-auto = Compact this conversation automatically when it nears the context window
settings-byop-compaction-prune = Trim oversized tool output when compaction starts
settings-byop-compaction-threshold-ratio = Compaction threshold (share of the context window)
settings-byop-compaction-retain-ratio = Recent history kept verbatim (share of the input budget)
settings-byop-compaction-headroom-tokens = Extra headroom before compaction (tokens)
ai-byop-compaction-reason-output-limit = it was cut off at the output limit
ai-byop-compaction-reason-tool-call = the model called a tool
ai-byop-compaction-reason-filtered = the provider filtered it
ai-byop-compaction-reason-stopped-early = the model stopped before finishing
ai-byop-compaction-reason-empty = it is empty
ai-byop-compaction-summary-not-used = The conversation summary was not used ({ $reason }); the conversation history is unchanged.
ai-byop-error-open-stream = BYOP open stream failed
ai-byop-error-stream = BYOP stream error
ai-provider-error-invalid-base-url = Invalid base URL: { $detail }
ai-provider-error-http = HTTP error: { $detail }
ai-provider-error-status = HTTP status { $status }: { $body }
ai-provider-error-decode = Failed to parse response: { $detail }
ai-provider-error-stream = Network/streaming request failed: { $detail }
ai-provider-error-other = Call failed: { $detail }
ai-provider-error-base-url-empty = The base URL cannot be empty
ai-provider-error-base-url-scheme = The base URL must start with http:// or https://: { $url }
ai-provider-error-repeating-reply = The reply kept repeating itself, so it was stopped. The text so far is kept; send a new message to try again.
ai-provider-error-context-overflow = The request is larger than the model's context window. Run /compact to summarize the conversation, or start a new conversation. ({ $detail })
ai-byop-readiness-blocked = Can't continue this conversation: an earlier tool result is missing or corrupted in this conversation's history, so ZapNG can't safely send the request to your provider. Start a new conversation or fork from an earlier point to continue.
ai-byop-readiness-pending = Waiting for a running tool to finish before sending your next request.
ai-aws-credentials-not-configured = No AWS credentials configured
ai-aws-credentials-load-failed = Failed to load AWS credentials: { $message }
ai-aws-credentials-not-found-default-profile = AWS credentials were not found for the default AWS profile. Log in with the AWS CLI or update your AWS credentials configuration, then refresh.
ai-aws-credentials-not-found-profile = AWS credentials were not found for the AWS profile `{ $profile }`. Log in with the AWS CLI or update your AWS credentials configuration, then refresh.
ai-aws-credentials-timed-out = Timed out while loading AWS credentials. Refresh and try again.
ai-aws-credentials-invalid-default-profile = The default AWS profile is invalid or incomplete in your local AWS configuration. Update your AWS profile settings and credentials, then refresh.
ai-aws-credentials-invalid-profile = The AWS profile `{ $profile }` is invalid or incomplete in your local AWS configuration. Update your AWS profile settings and credentials, then refresh.
ai-aws-credentials-provider-error = Unable to load AWS credentials from your configured provider. Refresh your AWS login and try again.
ai-aws-credentials-unexpected-error = Unexpected error while loading AWS credentials. Refresh your AWS login and try again.
ai-aws-credentials-unable-to-load = Unable to load AWS credentials. Refresh your AWS login and try again.
ai-aws-credentials-refresh-interrupted = Credential refresh was interrupted
ai-harness-zapng-agent = ZapNG Agent
ambient-agent-harness-selector-label = Agent harness
agent-harness-selector-tooltip = Choose the agent for this conversation
agent-harness-switch-banner = Switching to { $harness } sends the full conversation to it. The switch takes effect when you send your next message.
agent-harness-switch-banner-dismiss = Dismiss
agent-harness-ask-title = Which agent should run this conversation?
agent-harness-command-invalid = Unknown agent. Use /harness zapng, /harness claude, or /harness codex.
agent-harness-handover-compacted = [Earlier turns of this conversation were compacted to fit the agent's context window.]
agent-harness-compaction-no-provider = no model provider is configured for ZapNG's own agent
agent-harness-compaction-failed = the summary could not be completed
agent-harness-compaction-skipped = ZapNG's own agent could not compact this conversation ({ $reason }), so the new agent receives only the newest turns.
agent-harness-start-failed = Could not start { $harness }: { $error }. The conversation stays on { $agent }; the prompt is back in the input.
agent-harness-pane-gone = its terminal pane is gone
ambient-agent-host-selector-label = Execution host
ambient-agent-footer-starting-title = Agent starting up…
ambient-agent-footer-starting-body = You'll be able to interact with the local agent soon
ambient-agent-failed = Agent failed
ambient-agent-loading-failed-to-start = Failed to start environment
ambient-agent-loading-github-auth-title = GitHub Authentication Required
ambient-agent-loading-github-auth-body = Please authenticate with GitHub to continue
ambient-agent-loading-cancelled-title = Agent Run Cancelled
ambient-agent-loading-cancelled-body = No environment was started
ambient-agent-child-github-auth-required = GitHub authentication required before starting the child agent.
ambient-agent-progress-starting-environment = Starting Environment (Step 3/3)
ambient-agent-progress-creating-environment = Creating Environment (Step 2/3)
ambient-agent-progress-connecting = Connecting to Host (Step 1/3)
ambient-agent-entry-new-agent = New agent
ambient-agent-entry-starting-environment = Starting environment...
ambient-agent-entry-working = Agent is working on task
ambient-agent-entry-auth-required = Authentication required
ambient-agent-entry-cancelled = Cancelled
ambient-agent-query-failed = Failed
ai-assistant-zero-state-help = Shift + ctrl + space a block or text selection to ask ZapNG AI.
ai-assistant-prompt-script = Write a script to connect to an AWS EC2 instance.
ai-assistant-prompt-git = How do I undo the most recent commits in git?
ai-assistant-prompt-files = How do I find all files containing specific text?
ai-assistant-placeholder-init = {" "}Ask a question...
ai-assistant-placeholder-followup = {" "}Type a response or click one above...
ai-assistant-restart = Restart
ai-assistant-prompt-how-to-fix = How do I fix this?
ai-assistant-prompt-show-examples = Show examples.
ai-assistant-prompt-what-next = What should I do next?
ai-assistant-generating = Generating answer...
ai-assistant-accuracy-notice = AI responses can be inaccurate.
ai-assistant-missing-context-notice = ZapNG AI might forget earlier answers as conversations get long.
ai-assistant-tooltip-copy-code = Copy code to clipboard [Cmd + C]
ai-assistant-tooltip-insert-code = Insert code into terminal input [Cmd + Enter]
ai-assistant-tooltip-save-workflow = Save as workflow [Cmd + S]
ai-assistant-tooltip-copy-answer = Copy answer to clipboard
ai-assistant-character-limit-exceeded = Character limit exceeded.
ai-assistant-cloud-requests-disabled = ZapNG AI Assistant cloud requests are disabled in ZapNG. Use Agent Mode with a configured BYOP model instead.
ai-assistant-credits-used = Credits used: { $used } / { $limit }.
ai-assistant-until-refresh = { $time } until refresh.
ai-assistant-ask = Ask ZapNG AI
ai-ambient-source-scheduled = Scheduled
ai-ambient-source-local-agent = ZapNG (local agent)
ai-ambient-failure-out-of-credits = Agent usage limit reached. Please try again later.
ai-ambient-failure-server-overloaded = ZapNG is temporarily overloaded. Please try again shortly.
ai-ambient-spawning-disabled = Agent spawning is disabled in ZapNG
ai-oneshot-request-failed = byop oneshot exec_chat failed (model={ $model })
ai-oneshot-stream-failed = byop oneshot exec_chat_stream failed (model={ $model })
ai-oneshot-stream-event-failed = byop oneshot exec_chat_stream event failed (model={ $model })
ai-explain-command-empty-reply = the model returned an empty reply
# ai/agent: errors shown in the conversation
ai-agent-error-quota-limit = Quota limit reached.
ai-agent-error-server-overloaded = ZapNG is currently overloaded. Please try again later.
ai-agent-error-internal = Internal ZapNG error.
ai-agent-error-context-window-exceeded = Context window exceeded: { $message }
ai-agent-error-invalid-api-key = Invalid API key for { $provider }
ai-agent-error-aws-bedrock-credentials = AWS Bedrock credentials expired or invalid for { $model }
ai-agent-error-transient-network =
    ZapNG lost connection while receiving the agent response. This is usually temporary.

    Debug info: { $debug_info }
ai-agent-error-agent-exited-shell = The shell exited while the agent was running the command `{ $command }`, so the run could not continue. Ensure the agent is not asked to run commands or source scripts that can exit the shell.
ai-agent-conversation-status-in-progress = In progress
ai-agent-conversation-status-reconnecting = Reconnecting
ai-agent-conversation-status-cancelled = Cancelled
ai-agent-conversation-status-blocked = Blocked
ai-agent-comment-invalid-file-name = Invalid File Name
ai-agent-comment-default-title = Review Comment
ai-agent-head-commit = Commit { $sha }
ai-agent-clone-repository-query = Clone { $url }
ai-agent-code-review-query = Address these comments
ai-agent-todos-popup-title = Tasks
ai-agent-action-presence-running-command = Running command
ai-agent-action-presence-writing-to-shell = Writing to shell
ai-agent-action-presence-reading-files = Reading files
ai-agent-action-presence-editing-files = Editing files
ai-agent-action-presence-searching-content = Searching content
ai-agent-action-presence-finding-files = Finding files
ai-agent-action-presence-reading-mcp-resource = Reading MCP resource
ai-agent-action-presence-calling-mcp-tool = Calling MCP tool
ai-agent-action-presence-suggesting-new-conversation = Suggesting new conversation
ai-agent-action-presence-suggesting-prompts = Suggesting prompts
ai-agent-action-presence-opening-code-review = Opening code review
ai-agent-action-presence-reading-documents = Reading documents
ai-agent-action-presence-editing-documents = Editing documents
ai-agent-action-presence-creating-documents = Creating documents
ai-agent-action-presence-reading-shell-output = Reading shell output
ai-agent-action-presence-inserting-review-comments = Inserting review comments
ai-agent-action-presence-reading-skill = Reading skill
ai-agent-action-presence-transferring-control = Transferring control
ai-agent-action-presence-asking-question = Asking question
ai-agent-action-name-run-command = Run command: { $command }
ai-agent-action-name-write-to-shell = Write to long running shell command
ai-agent-action-name-read-files = Read files
ai-agent-action-name-edit-files = Edit { $files }
ai-agent-action-name-grep = Grep
ai-agent-action-name-file-glob = File glob
ai-agent-action-name-read-mcp-resource = Read MCP resource
ai-agent-action-name-call-mcp-tool = Call MCP tool
ai-agent-action-name-suggest-new-conversation = Suggest new conversation
ai-agent-action-name-suggest-prompt = Suggest prompt
ai-agent-action-name-open-code-review = Open code review
ai-agent-action-name-read-documents = Read documents
ai-agent-action-name-edit-documents = Edit documents
ai-agent-action-name-create-documents = Create documents
ai-agent-action-name-read-shell-output = Read shell command output
ai-agent-action-name-insert-review-comments =
    { $count ->
        [one] Insert { $count } code review comment
       *[other] Insert { $count } code review comments
    }
ai-agent-action-name-read-skill = Read skill
ai-agent-action-name-transfer-control = Transfer shell command control to user
ai-agent-action-name-ask-user-question =
    { $count ->
        [one] Ask user { $count } question
       *[other] Ask user { $count } questions
    }
# AWS credentials status (crates/ai AwsCredentialsState), rendered in app; see D-aws-status.rs
ai-aws-credentials-status-missing-title = AWS credentials not configured
ai-aws-credentials-status-missing-detail = Log in to the AWS CLI or configure AWS credentials for this profile, then refresh.
ai-aws-credentials-status-disabled-title = AWS Bedrock Disabled
ai-aws-credentials-status-disabled-detail = ZapNG will not load your AWS CLI credentials until AWS Bedrock is enabled by you or your workspace admin
ai-aws-credentials-status-refreshing-title = Refreshing credentials...
ai-aws-credentials-status-refreshing-detail = Loading your AWS CLI credentials into ZapNG
ai-aws-credentials-status-loaded-title = Credentials loaded
ai-aws-credentials-status-loaded-detail = Loaded at { $loaded }
ai-aws-credentials-status-loaded-expires-detail = Loaded at { $loaded }, expires { $expires }
ai-aws-credentials-status-failed-title = Unable to load credentials
# chrono format strings for the times above
ai-aws-credentials-time-format-today = %-I:%M %p
ai-aws-credentials-time-format-other-day = %b %-d at %-I:%M %p
ai-agent-error-request-failed = Request failed with error: { $error }

## ANCHOR-I18N-COORDINATOR
settings-ai-own-api-key-default-model = You added your own { $provider } API key, but your default model is currently set to { $model }, which isn't backed by that key. Would you like to change your default model?


## ANCHOR-I18N-TERMINAL
terminal-chip-requires-local-session = Requires a local session
terminal-chip-requires-github-cli = Requires the GitHub CLI
terminal-chip-requires-command = Requires the `{ $command }` command
terminal-chip-worktree-path-missing = The branch is already checked out in another worktree, but ZapNG couldn't find its path.
terminal-chip-ai-credits-reset = Monthly AI credits reset!
terminal-chip-search-directories = Search directories...
terminal-chip-search-branches = Search branches...
terminal-chip-search-environments = Search environments...
terminal-chip-env-name = Name:
terminal-chip-env-id = ID:
terminal-chip-env-image = Image:
terminal-chip-env-repos = Repos:
terminal-chip-no-results = No results
terminal-chip-no-results-found = No results found
notifications-filter-all-tabs = All tabs
notifications-filter-unread = Unread
notifications-filter-errors = Errors
notifications-cli-agent-completed = { $agent } completed
notifications-cli-agent-failed = { $agent } failed
notifications-agent-error = The agent encountered an error.
notifications-from-agent = Notification from { $agent }
notifications-task-completed = Task completed.
notifications-cli-agent-needs-attention = { $agent } needs attention
notifications-waiting-for-input = Waiting for input.
notifications-cli-agent-cancelled = { $agent } cancelled
notifications-cancelled-by-user = Cancelled by user.
notifications-agent-task = Agent task
notifications-task-cancelled = Task was cancelled.
notifications-something-went-wrong = Something went wrong.
notifications-open-conversation = Open conversation
notifications-title = Notifications
notifications-empty = No notifications
sftp-placeholder-new-name = Enter new name
sftp-placeholder-folder-name = Folder name
sftp-placeholder-search-files = Search files...
sftp-status-connecting = Connecting...
sftp-status-disconnected = Disconnected
sftp-folder-empty = This folder is empty
sftp-status-loading = Loading...
sftp-error-rename-remote-temp = Failed to rename the remote temporary file: { $error }. Temporary file: { $path }
sftp-error-rename-local-temp = Rename failed: { $error }. The downloaded temporary file was kept at: { $path }
terminal-ssh-ext-failed-title = Couldn't connect to ZapNG SSH Extension
terminal-ssh-ext-failed-body = While advanced features like file browsing and code review are currently disabled, the rest of your Warpified experience is fully available.
terminal-ssh-ext-failed-error = { $body }. { $detail }
terminal-ssh-ext-failed-error-no-detail = { $body }.
terminal-ssh-ext-stage-detect-platform = Failed to detect remote platform
terminal-ssh-ext-stage-preinstall-check = Failed to run preinstall check
terminal-ssh-ext-stage-check-binary = Failed to verify SSH extension
terminal-ssh-ext-stage-install-binary = Failed to install SSH extension
terminal-ssh-ext-stage-launch = Failed to start SSH extension
terminal-ssh-ext-detail-timed-out = The operation timed out — check your network connection
terminal-ssh-ext-detail-unsupported-os = Unsupported OS: { $os }
terminal-ssh-ext-detail-unsupported-arch = Unsupported architecture: { $arch }
terminal-ssh-ext-detail-script-failed = Script exited with code { $exit_code }: { $stderr }
terminal-ssh-ext-detail-release-not-published = The newest ZapNG release on GitHub, { $version }, has no ZapNG SSH Extension for this host
terminal-ssh-ext-detail-download-failed = Could not download the SSH extension from GitHub; check your network connection. The error was: { $reason }
terminal-ssh-ext-detail-stored-file-refused = The SSH extension stored on this computer failed verification and wasn't sent, and a new copy couldn't be downloaded
terminal-ssh-tmux-deprecated-title = Tmux SSH warpification has been deprecated
terminal-ssh-tmux-deprecated-body = Warp now connects to remote sessions using the SSH extension, which is more robust than the tmux-based flow. The tmux option has been removed.
terminal-completion-alias-for = Alias for "{ $command }"
terminal-completion-shell-function = Shell function
terminal-completion-shell-builtin = Shell builtin
terminal-plugin-update-no-effect = Plugin update did not take effect
terminal-plugin-auto-install-unsupported = Auto-install not supported for this agent
terminal-plugin-auto-update-unsupported = Auto-update not supported for this agent
terminal-plugin-installed-restart-session = ZapNG plugin installed. Please restart the session to activate.
terminal-plugin-updated-restart-session = ZapNG plugin updated. Please restart the session to activate.
terminal-plugin-claude-installed = ZapNG plugin installed. Please run /reload-plugins to activate.
terminal-plugin-claude-updated = ZapNG plugin updated. Please run /reload-plugins to activate.
terminal-plugin-gemini-installed = ZapNG plugin installed. Please restart Gemini CLI to activate.
terminal-plugin-gemini-updated = ZapNG plugin updated. Please restart Gemini CLI to activate.
terminal-plugin-codex-installed = Warp plugin installed. Please restart Codex to activate.
terminal-plugin-codex-updated = Warp plugin updated. Please restart Codex to activate.
terminal-plugin-codex-install-title = Install Warp Plugin for Codex
terminal-plugin-codex-run-then-restart = Run the following commands, then restart Codex.
terminal-plugin-codex-activate-note = Restart Codex to activate the plugin.
terminal-plugin-codex-update-title = Update Warp Plugin for Codex
terminal-plugin-upgrade-marketplace-step = Upgrade the marketplace
terminal-plugin-reinstall-warp-plugin-step = Reinstall the Warp plugin
terminal-plugin-codex-activate-update-note = Restart Codex to activate the update.
terminal-plugin-codex-marketplace-note = If this fails because codex-warp is not configured as a Git marketplace, remove and re-add the marketplace.
terminal-block-filter-context-lines-tooltip = Show context lines around matches
terminal-block-filter-regex-tooltip = Regex toggle
terminal-block-filter-case-sensitive-tooltip = Case sensitive search
terminal-block-filter-invert-tooltip = Invert filter
terminal-block-filter-a11y-label = Type searched phrase.
terminal-block-filter-a11y-help = Press escape to quit
terminal-separator-conversation-restored = Conversation restored
terminal-separator-previous-session = Previous session
terminal-shell-default = Default
terminal-shell-custom = Custom
terminal-shell-docker-sandbox = Docker Sandbox
terminal-shell-system-default = System default shell
terminal-shell-custom-path = Custom: { $path }
terminal-shell-custom-command = Custom ({ $command })
terminal-inline-menu-history = History
terminal-rewind-current = Current
terminal-rewind-no-code-to-restore = No code to be restored
terminal-rewind-a11y-current = Current state (no rewind)
terminal-rewind-a11y-with-changes = Rewind to: { $query } (+{ $added } -{ $removed })
terminal-rewind-a11y-no-changes = Rewind to: { $query } (no code changes)
terminal-a11y-conversation = Conversation: { $title }
terminal-a11y-command = Command: { $command }
terminal-a11y-plan = Plan: { $title }
terminal-a11y-indexed-repo = Indexed repository: { $name }
terminal-a11y-profile = Profile: { $name }
terminal-a11y-query = Query: { $query }
terminal-a11y-prompt = Prompt: { $name }
terminal-a11y-skill = Skill: { $name }
terminal-a11y-model = Model: { $name }
terminal-a11y-selected-suffix = { " " }(selected)
terminal-a11y-disabled-suffix = { " " }(disabled)
terminal-conversations-tab-all = All
terminal-conversations-tab-current-directory = Current Directory
terminal-skills-project-badge = Project Skill
terminal-inline-menu-loading = Loading...
terminal-inline-menu-no-results = No results
terminal-model-spec-context = Context
terminal-model-spec-output = Output
terminal-model-spec-cost = Cost
terminal-model-spec-intelligence = Intelligence
terminal-model-spec-speed = Speed
terminal-model-billed-to-api = Billed to API
terminal-model-auto-bedrock-tooltip = ZapNG uses Bedrock when the model Auto selects supports it; otherwise it may use ZapNG-hosted inference.
terminal-model-inference-may-use-bedrock = Inference may use Bedrock
terminal-model-inference-via-bedrock = Inference via Bedrock
terminal-model-inference-via-api-key = Inference via API key
terminal-model-byok-available = { $model } can be used by adding your own key.{ " " }
terminal-model-bring-your-own-key = Bring your own key
terminal-model-unavailable-locally = { $model } is not available in the current local configuration.
terminal-model-tab-base = Base
terminal-model-tab-full-terminal-use = Full Terminal Use
terminal-model-new-models-available = New models available
terminal-model-auto-select-best = auto-select the best model for the task
terminal-profile-choose-tooltip = Choose an AI execution profile
terminal-model-request-edit-access = Request edit access to change model
terminal-model-choose-tooltip = Choose an agent model
terminal-at-context-no-objects = No available objects in the current context.
terminal-at-context-ssh-no-remote-server = Not supported in SSH sessions without remote server
terminal-at-context-subshell = Not supported in subshells
terminal-at-context-requires-filesystem = Requires a filesystem
terminal-at-context-disabled-terminal-mode = Disabled in terminal mode, re-enable in settings
terminal-at-context-tooltip = Attach context
terminal-input-mode-request-edit-access = Request edit access to change input mode
terminal-input-mode-locked = Input mode locked while agent is monitoring a command
terminal-input-mode-terminal = Terminal
terminal-input-mode-agent = Agent Mode
terminal-input-mode-shortcut-or = { $keybinding } or { $prefix }
terminal-alias-expansion-enable = Enable alias expansion
terminal-alias-expansion-title = ZapNG can auto-expand aliases.
terminal-aws-log-in = Log into AWS
terminal-aws-bedrock-enabled = AWS Bedrock support is enabled for this local workspace.
terminal-aws-bedrock-title = Use AWS Bedrock?
terminal-aws-cli-required = The AWS CLI is required to authenticate with your organization's AWS Bedrock. Install it to continue.
terminal-aws-cli-not-installed-title = AWS CLI Not Installed
terminal-open-in-zapng-markdown = Did you know that ZapNG can directly display Markdown files?
terminal-open-in-zapng-language = Did you know that ZapNG can directly edit { $language } files?
terminal-open-in-zapng-code = Did you know that ZapNG can directly edit code?
terminal-open-in-zapng-view = View in ZapNG
terminal-open-in-zapng-edit = Edit in ZapNG
terminal-open-in-zapng-a11y-open = Open { $path } in ZapNG
terminal-open-in-zapng-a11y-close = Close View in ZapNG banner
terminal-prompt-suggestion-out-of-credits = Out of credits
terminal-shared-session-today = Today
terminal-shared-session-date-format = %B %e
terminal-shared-session-time-format = %l:%M%P
terminal-shared-session-datetime = { $day }, { $time }
terminal-shared-session-environment-started = Environment started
terminal-shared-session-remote-control-active = Remote control active
terminal-shared-session-sharing-started = Sharing started
terminal-shared-session-environment-ended = Environment ended
terminal-shared-session-remote-control-stopped = Remote control stopped
terminal-shared-session-sharing-ended = Sharing ended
terminal-shell-init-output-visible = The output from ZapNG's initialization script is visible above to assist with debugging.
terminal-vim-mode-title = Enable ZapNG's Vim keybindings?
terminal-enable = Enable
terminal-onboarding-prompt-intro = Next, let’s set up your prompt. ZapNG has a custom prompt builder or you can select PS1 to honor your pre-existing prompt configuration.
terminal-onboarding-prompt-compat = ZapNG works with many custom prompts like oh-my-zsh, Starship, Powerlevel10K.{ " " }
terminal-onboarding-ps1-header = Shell prompt (PS1)
terminal-onboarding-no-ps1 = No existing prompt.
terminal-onboarding-look-incorrect = Look incorrect?{ " " }
terminal-onboarding-let-us-know = Let us know.
terminal-onboarding-zapng-prompt-header = ZapNG prompt
terminal-onboarding-customizable = Customizable in appearance settings.
terminal-prompt-loading = Loading prompt...
terminal-hide-details = Hide details
terminal-show-details = Show details
terminal-history-exit-code = Exit code { $code }
terminal-history-finished-in = Finished in { $duration }
terminal-history-last-ran = Last ran { $when }
terminal-history-ran = Ran { $when }
terminal-sharing-ended-inactivity = Sharing ended due to inactivity
terminal-sharing-edit-revoked-inactivity = Shared editing permissions were revoked due to inactivity
terminal-sharing-edit-revoked-sharer-idle = Editing permissions were revoked because the sharer is idle
terminal-warpify-run-to-auto = Run the following to automatically Warpify in the future:
terminal-warpify-remote-subshell-background = In remote subshells, ZapNG runs commands in the background to power completions, syntax highlighting, and other features.
terminal-warpify-session-warpified = Session Warpified
terminal-warpify-never-this-host = Never Warpify this host
terminal-sharing-inactivity-countdown = Sharing will end in { $minutes }:{ $seconds } due to inactivity.
terminal-sharing-still-there = Are you still there?
terminal-queued-send-pending-lrc = Prompts cannot be sent until the full terminal use agent is initialized.
terminal-queued-read-only-viewer = Read-only viewers cannot send prompts.
terminal-queued-until-command-finishes = (queued until the command finishes)
terminal-queued-next-turn = (next turn)
terminal-queued-to-send = to send
terminal-queued-count = { $count } queued
terminal-upload-waiting-password = Waiting for password input
terminal-upload-uploading = Uploading
terminal-upload-uploaded = Uploaded
terminal-upload-failed = Failed to upload
terminal-show-in-finder = Show in Finder
terminal-show-containing-folder = Show containing folder
terminal-keybinding-toggle-conversation-details = Toggle Conversation Details Panel
terminal-tombstone-viewing-snapshot = You're viewing a snapshot
terminal-tombstone-agent-task = Agent task
terminal-tombstone-snapshot-subtitle = This shared conversation shows the state when you opened it. If the agent is still running, refresh to see the latest progress.
terminal-tombstone-directory = Directory: { $value }
terminal-tombstone-source = Source: { $value }
terminal-tombstone-skill = Skill: { $value }
terminal-tombstone-run-time = Run time: { $value }
terminal-tombstone-credits-used = Credits used: { $value }
terminal-user-fallback-name = User
terminal-cannot-start-conversation-monitoring = Cannot start a new conversation while agent is monitoring a command.
terminal-failed-load-conversation = Failed to load conversation with id: { $id }
terminal-cli-agent-waiting-for-answer = Waiting for your answer
terminal-slash-cannot-start-while-running = cannot start new conversation while terminal command is running
terminal-slash-rename-tab-needs-name = Please provide a tab name after /rename-tab
terminal-slash-requires-active-conversation = { $command } requires an active conversation
terminal-slash-create-project-needs-description = Please describe the project you want to create after /create-new-project
terminal-slash-open-file-local-only = The /open-file command is only available for local sessions
terminal-slash-open-file-not-directory = The /open-file command only works for files, not directories
terminal-slash-file-not-found = File not found: { $path }
terminal-slash-open-file-unsupported = The /open-file command is not supported in this build
terminal-slash-no-conversation-to-export = No active conversation to export
terminal-slash-exported-to-clipboard = Conversation exported to clipboard
terminal-slash-export-file-unsupported-web = Export conversation to file unsupported in web
terminal-slash-queue-requires-prompt = /queue requires a prompt argument
terminal-notify-discovery-long-running = ZapNG can notify you when long-running commands finish.
terminal-notify-discovery-agent-finished = ZapNG can notify you when an agent finishes responding.
terminal-notify-discovery-needs-attention = ZapNG can notify you when a command or agent needs your attention.
terminal-notify-discovery-password = ZapNG can notify you when you're prompted to enter a password.
terminal-notify-finished-after = { " " }finished after { $seconds }s
terminal-notify-failed-after = { " " }failed after { $seconds }s
terminal-notify-finished = { " " }finished
terminal-notify-failed = { " " }failed
terminal-notify-blocked = { " " }blocked
terminal-notify-waiting-password = { " " }is waiting for a password
terminal-notify-latest-output = Latest output:{ " " }
terminal-notify-error-prefix = Error:{ " " }
terminal-notify-command-waiting-password = Command is waiting for a password
terminal-notify-fallback-title = Notification
terminal-emacs-bindings-yes = Yes, use Emacs-style bindings
terminal-emacs-bindings-no = No, keep IDE bindings
terminal-osc52-blocked = A terminal program tried to access your clipboard. This is disabled by default for security reasons.
terminal-osc52-allow = Allow
terminal-osc52-blocked-write = A terminal program tried to write to your clipboard. This is disabled by default for security reasons, to protect against malicious software.
terminal-osc52-blocked-read = A terminal program tried to read your clipboard. This is disabled by default for security reasons, to protect against malicious software.
terminal-osc52-allow-writes = Allow clipboard writes
terminal-osc52-allow-reads-and-writes = Allow clipboard reads and writes
terminal-execute-plan-label = Execute this plan
terminal-agent-permission-run-command = The ZapNG Agent needs your permission to run `{ $command }`
terminal-agent-permission-read-files = The ZapNG Agent needs your permission to read files
terminal-agent-permission-edit-file = The ZapNG Agent needs your permission to edit a file
terminal-agent-permission-shell-command = The ZapNG Agent needs your permission to interact with a running shell command
terminal-agent-needs-confirmation = The ZapNG Agent needs your confirmation to continue
terminal-external-agent-asks-for-command = { $agent } asks to run `{ $command }`
terminal-external-agent-asks = { $agent } asks for approval: { $title }
terminal-agent-unknown-error = An unknown error occurred
terminal-warpify-kind-subshell-title = Subshell
terminal-warpify-kind-subshell = subshell
terminal-warpify-a11y-recognized = { $kind } recognized.
terminal-warpify-a11y-press-key = You can press { $key } to Warpify this { $kind } for more ZapNG features.
terminal-warpify-a11y-hint = You can Warpify this { $kind } for more ZapNG features.
terminal-notify-a11y-enable-via-palette = You can enable notifications through the command palette.
terminal-notify-a11y-error-sending = Error sending notification
terminal-notify-a11y-check-system-settings = Make sure you have enabled access for ZapNG notifications in System Preferences.
terminal-correction-a11y-suggested = Suggested corrected command: { $command }
terminal-correction-a11y-help = Press right arrow to insert or keep editing to ignore
terminal-block-timestamp-format = %a %b %-d at %-I:%M:%S %p
terminal-block-started-at = Started at: { $time }
terminal-block-completed-at = Completed at: { $time }
terminal-block-bookmark-tooltip = Bookmark this block to quickly scroll to it
terminal-block-lock-scroll-bottom = Lock scrolling at bottom of block
terminal-block-jump-to-bottom = Jump to the bottom of this block
terminal-block-a11y-failed = failed, status code { $code }
terminal-block-a11y-background = background
terminal-block-a11y-succeeded = succeeded
terminal-block-a11y-in-progress = in progress
terminal-block-a11y-summary = Block { $index }: { $command }, { $status }.
terminal-block-a11y-help = Press cmd-C to read and copy both command and output, and cmd-option-shift-C to read and copy output only. Press cmd-B to bookmark the block: you could navigate between bookmarked blocks quickly using option-up and option-down.
terminal-env-var-subshell-non-local = Can not invoke environment variable subshell in a non-local session
terminal-a11y-toggle-bookmark = Toggle Bookmark block
terminal-a11y-selected-blocks = Selected { $count } blocks.
terminal-a11y-selected-all-blocks = Selected all { $count } blocks.
terminal-a11y-scrolled-bottom-selected = Scrolled to bottom of selected block
terminal-a11y-scrolled-top-selected = Scrolled to top of selected block
terminal-a11y-scrolled-bottom-visible = Scrolled to bottom of bottommost visible block
terminal-a11y-block-output =
    Block { $index }.
    Output: { $output }
terminal-a11y-copied-outputs =
    Copied { $count } block outputs.
    { $outputs }
terminal-a11y-block-command-output = Block { $index }: { $command }. Output: { $output }
terminal-a11y-copied-blocks =
    Copied { $count } blocks.
    { $blocks }
terminal-a11y-open-block-filter = Open block filter editor for block { $index }
terminal-a11y-showed-init-block = Showed initialization block
terminal-a11y-opened-warpify-settings = Opened Warpify Settings
terminal-a11y-opened-file-search = Opened file search palette
terminal-a11y-open-attached-blocks = Open list of blocks attached as context to this AI query.
terminal-a11y-open-ai-overflow = Open overflow menu with copy options for this AI block.
terminal-a11y-rewind-confirm = Show confirmation dialog to rewind to before this point in the AI conversation.
terminal-a11y-rewind-execute = Execute rewind to before this point in the AI conversation.
terminal-a11y-click-attached-block = Click on a block attached as context to this AI query.
terminal-a11y-pick-repo = Use file picker to select a git repository
terminal-skills-bundled-not-editable = Bundled skills cannot be edited
terminal-skills-edit-unsupported = Editing skills is not supported in this build
terminal-input-images-removed = Attached images were removed — the selected model does not support images.
terminal-input-navigate-conversation-failed = Couldn't navigate to conversation.
terminal-export-will-overwrite = File { $path } already exists and will be overwritten
terminal-export-done = Conversation exported to { $path }
terminal-export-permission-denied = Permission denied writing to { $path }. Check file permissions.
terminal-export-directory-not-found = Directory not found: { $path }
terminal-export-file-exists = File { $path } already exists
terminal-export-failed = Failed to export to { $path }: { $error }
terminal-input-command-already-running = Cannot run `{ $command }` (command already running).
terminal-workflow-a11y-inserted = Workflow command { $command } inserted.
terminal-workflow-a11y-next-argument = Press shift-tab to select the next workflow argument
terminal-workflow-a11y-selected-argument = Selected Workflow argument { $name }
terminal-a11y-executed = Executed: { $command }
terminal-voice-listening = Listening...
terminal-voice-transcribing = Transcribing...
## ANCHOR-I18N-SETTINGS-SEARCH
# Files: app/src/settings_view/settings_page.rs
# Words of the interface language that no setting's label contains, each with the English search
# terms it stands for: `word: term term; word: term`. English needs none.
settings-search-synonyms = {""}

# Third-party agent harnesses: why a followed-up conversation could not reopen its CLI session.
acp-harness-resume-missed = The earlier agent session could not be reopened ({ $reason }). A new session was started, so the agent does not remember the earlier turns.
acp-harness-resume-missed-no-record = no session was recorded for this conversation
acp-harness-resume-missed-stale-record = the recorded session belongs to another harness or working directory
acp-harness-resume-missed-not-supported = the agent supports neither session/resume nor session/load
acp-harness-resume-missed-refused = the agent refused { $method }: { $error }

# Third-party agent harnesses: no ACP adapter is installed, so the harness runs in the terminal.
acp-harness-fallback-adapter-missing = no ACP adapter is on PATH
acp-harness-fallback-adapter-missing-claude = install the Claude Code ACP adapter with `npm install -g @agentclientprotocol/claude-agent-acp`
acp-harness-fallback-adapter-missing-codex = install the Codex ACP adapter with `npm install -g @agentclientprotocol/codex-acp`
acp-harness-fallback-notice = ZapNG: { $cause }, so { $harness } runs in the terminal instead of over ACP. Follow-ups to this run cannot carry file attachments.

# Agent notification plugin: the automatic install failed, and the run continues without it.
harness-plugin-install-failed = ZapNG could not install the agent notification plugin: { $error }. The run continues, but notifications from this agent may be missing.

# Permission setup (macOS): the dialog that asks for the system permissions, and its entry in the Privacy settings.
permission-setup-title = Grant Permissions
permission-setup-keybinding = Set Up System Permissions
permission-setup-full-disk-access = Full Disk Access
permission-setup-full-disk-access-description = Programs in the terminal can read and write every file without asking each time
permission-setup-local-network = Local Network
permission-setup-local-network-description = Reach hosts and devices on your local network with ssh, curl and others
permission-setup-developer-tools = Developer Tools
permission-setup-developer-tools-description = Programs you build start without waiting for a security scan
permission-setup-notifications = Notifications
permission-setup-notifications-description = Get notified when a command finishes or an agent needs you
permission-setup-accessibility = Accessibility
permission-setup-accessibility-description = Programs in the terminal can press keys and control windows
permission-setup-optional = Optional
permission-setup-allow = Allow
permission-setup-open-settings = Open Settings
permission-setup-granted = On
permission-setup-done = Done
permission-setup-add-to-list-hint = Turn on ZapNG in the list. If it isn't there, drag ZapNG from Finder into it.
settings-privacy-permissions-label = System permissions
settings-privacy-permissions-description = Full Disk Access, local network and the other macOS permissions
settings-privacy-permissions-button = Check

# --- Settings: confirmations and tips ---
settings-section-confirmations-and-tips = Confirmations & tips
settings-remembered-none = Nothing is remembered
settings-remembered-count = { $count } remembered
settings-remembered-restore-all = Restore All…
settings-remembered-restore-all-title = Restore all confirmations and tips?
settings-remembered-restore-all-body = ZapNG asks again, permissions included, and shows hidden tips again.
settings-remembered-restore-all-confirm = Restore All
settings-remembered-reset-tutorials = Reset Tutorials
settings-remembered-group-confirmations = Confirmations
settings-remembered-group-permissions = Permissions
settings-remembered-group-per-host = Per host
settings-remembered-group-banners = Banners and tips
settings-remembered-state-asks = Asks
settings-remembered-state-shown = Shown
settings-remembered-ask-again = Ask Again
settings-remembered-show-again = Show Again
settings-remembered-count-hosts = { $count ->
        [one] 1 host
       *[other] { $count } hosts
    }
settings-remembered-count-profiles = { $count ->
        [one] 1 profile
       *[other] { $count } profiles
    }
settings-remembered-always-blocked = Always block
settings-remembered-ssh-extension = SSH extension
settings-remembered-other-hosts = Other hosts
settings-remembered-zap-import-synced-gist = Zap's cloud sync when importing
settings-remembered-language-restart-notice = Restart notice after changing the language
settings-remembered-agent-read-files = Agent reads files
settings-remembered-agent-write-to-commands = Agent interacts with running commands
settings-remembered-agent-ask-questions = Agent asks questions
settings-remembered-aws-bedrock-auto-login = AWS Bedrock login command
settings-remembered-cli-agent-plugin-install = CLI agent plugin install hint
settings-remembered-cli-agent-plugin-update = CLI agent plugin update hint
settings-remembered-ssh-completions-banner = SSH completions not working
settings-remembered-default-shell-banner = Default shell not supported
settings-remembered-vim-keybindings-banner = Vim keybindings
settings-remembered-emacs-bindings-banner = Ctrl-A and Ctrl-E as cursor keys
settings-remembered-open-markdown-banner = Open Markdown files in ZapNG
settings-remembered-open-code-banner = Open code and text files in ZapNG
settings-remembered-aws-bedrock-login-banner = AWS Bedrock login
settings-remembered-permission-setup = Permission setup at startup
