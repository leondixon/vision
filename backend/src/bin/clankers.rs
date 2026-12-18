use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use serde_json::{json, Map, Value};
use std::env;
use std::io::Read;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

const DEFAULT_API_URL: &str = "http://127.0.0.1:47821";
const READ_TIMEOUT_SECS: u64 = 30;
const MUTATION_TIMEOUT_SECS: u64 = 330;

const TOP_HELP: &str = "\
clankers — CLI bridge for Clankers agents, team personas, chats, and integrations

USAGE:
  clankers <domain> <subcommand> [options]

DOMAINS:
  trigger      Trigger a team persona turn (alias for `team trigger`)
  team         Inspect and drive team personas, messages, cards, outcomes, and triggers
  chats        List, inspect, create, update, delete, handoff, and drive Clankers chats
  projects     List, inspect, create, update, delete projects and git branches
  agents       List configured ACP / CLI agents and availability
  models       List available provider models
  skills       List available slash skills for a workspace or chat
  search       Search chats and messages
  terminals    List, create, read, send input to, and delete PTY terminals
  approvals    List integration approval requests
  permissions  List pending agent tool permission requests
  settings     Inspect Clankers app settings
  usage        Check Antigravity / Claude provider usage quotas
  ui           Inspect desktop UI state and send UI commands (open, toast)
  linear       List, inspect, comment on, and update Linear issues
  slack        List Slack channels, read history, and post messages
  grok-bot     Ask configured Grok Bots headlessly and inspect responses
  browser      Capture browser page screenshots into Clankers
  work         Inspect and coordinate work in flight on the Work Board
  clank        Orchestrate multi-provider agent clanks (Claude, Antigravity Gemini 4, Cursor)

OPTIONS:
  -h, --help      Show help (use `clankers <domain> --help` for subcommands)
  -V, --version   Show version

ENVIRONMENT:
  CLANKERS_API_URL           Backend URL (default: http://127.0.0.1:47821)
  CLANKERS_ALLOW_REMOTE_API  Set to 1 to allow https:// or Tailscale http://100.64.0.0/10 URLs
  CLANKERS_SESSION_TOKEN     Scoped session token (fallback: CLANKERS_AUTH_TOKEN)
  CLANKERS_PERSONA_ID        Default persona ID for `trigger` / `team` commands
  CLANKERS_CHAT_ID           Default chat ID (`team:<pid>` also resolves persona ID)
  CLANKERS_CLANK_ID          Default clank ID for `clankers clank` commands

NOTE:
  Mutating integration commands (`linear comment`, `linear update`, `slack post`) may pause
  until the user approves or rejects the action in the Clankers UI.
";

const TRIGGER_HELP: &str = "\
clankers trigger — Trigger a team persona turn

USAGE:
  clankers trigger [<persona>|self] --event <text> [options]

OPTIONS:
  --persona <id>           Target persona ID (default: positional, $CLANKERS_PERSONA_ID, $CLANKERS_CHAT_ID, or .clankers/persona.json)
  --event <text>           Event description (required)
  --source <src>           Trigger source slug (default: manual)
  --payload-json <json>    Optional JSON payload
  --payload-file <path|->  Read JSON payload from file or stdin (-)
  --dedupe-key <key>       Optional deduplication key
  --json                   Output raw JSON
  -h, --help               Show this help
";

const TEAM_HELP: &str = "\
clankers team — Team personas, feed, cards, and triggers

USAGE:
  clankers team <subcommand> [options]

SUBCOMMANDS:
  status       Show team personas status, pending cards, and last tick [--json]
  personas     List team personas [--json]
  persona      Create, update, or delete a team persona (create|update|delete)
  messages     List team feed messages [--persona <id>] [--limit 20] [--json]
  triggers     List triggers for a persona [<persona>] [--limit 20] [--json]
  post         Post a persona message and/or action card [--persona <id>] [--text <t> | --text-file <p|->] ...
  card-status  Update a card's status <card-id> <pending|started|dismissed|approved> [--chat <id>] [--json]
  outcomes     Record/update a chat outcome --chat <id> --title <t> --status <started|active|completed|blocked> [--summary <s>] [--card <id>] [--project-name <n>] [--json]
  run          Run a persona or all personas [<persona> | --all] [--json]
  stop         Stop a running persona turn <persona> [--json]

Run `clankers team <subcommand> --help` for details.
";

const TEAM_PERSONA_HELP: &str = "\
clankers team persona — Create, update, or delete team personas

USAGE:
  clankers team persona create --name <n> --role <r> [--prompt <p>|--prompt-file <p|->] [--schedule <mins>] [--runtime <llm|acp|cursor>] [--agent <id>] [--model <m>] [--initials <str>] [--accent <hex>] [--enabled|--disabled] [--json]
  clankers team persona update <id> [--name <n>] [--role <r>] [--prompt <p>|--prompt-file <p|->] [--schedule <mins>] [--runtime <llm|acp|cursor>] [--agent <id>] [--model <m>] [--enabled|--disabled] [--json]
  clankers team persona delete <id> [--json]
";

const TEAM_POST_HELP: &str = "\
USAGE:
  clankers team post [--persona <id>] [--text <t> | --text-file <p|->] [card options] [--reply-to <trg>] [--json]

CARD OPTIONS (choose raw JSON or shorthand via --ref):
  --card-json <json>        Raw NewActionCardReq JSON object
  --card-file <path|->      Read NewActionCardReq JSON from file or stdin (-)
  --ref <code>              Action card ref_code (enables card shorthand)
  --title <t>               Action card title (required with --ref)
  --summary <s>             Action card summary
  --prompt <p>              Action card suggested_prompt
  --prompt-file <path|->    Read suggested_prompt from file or stdin (-)
  --kind <k>                chat|linear|pr|qa (default: chat)
  --tag <t>                 Add tag (repeatable)
  --action <a>              start_chat|open_chat|open_url|confirm (default: start_chat)
  --label <l>               Custom primary action button label
  --project <id>            Target project ID
  --branch <b>              Target git branch
  --worktree                Enable worktree for start_chat
  --no-worktree             Disable worktree for start_chat
  --agent <id>              Target agent ID
  --model <m>               Target model ID
  --url <u>                 Target URL (open_url)
  --chat <id>               Target chat ID (open_chat)
  --reply-to <trg>          Trigger ID this post replies to
  --json                    Output raw JSON
  -h, --help                Show this help
";

const CHATS_HELP: &str = "\
clankers chats — Manage and drive Clankers chats

USAGE:
  clankers chats <subcommand> [options]

SUBCOMMANDS:
  list           List chats [--project <id>] [--inbox] [--archived] [--limit 30] [--json]
  get            Get chat details <chat-id> [--json]
  create         Create a chat [--title t] [--project <id>] [--branch b] [--worktree] [--agent <id>] [--model m] [--inbox] [--inbox-badge <text>] [--inbox-summary <text>] [--draft-prompt <t>|--draft-prompt-file <p|->] [--prompt <t>|--prompt-file <p|->] [--context-json <json>] [--wait [--timeout 600]] [--json]
  update         Update a chat <chat-id> [--title <t>] [--pin|--unpin] [--archive|--unarchive] [--model <m>] [--agent <id>] [--branch <b>] [--inbox-state <pending|accepted|dismissed|none>] [--inbox-badge <text>] [--inbox-summary <text>] [--draft-prompt <text>] [--json]
  delete         Delete a chat <chat-id> [--json]
  send           Send a message to a chat <chat-id> (--text <t>|--file <p|->) [--model m] [--agent id] [--context-json <json>] [--wait [--timeout 600]] [--json]
  messages       List messages in a chat <chat-id> [--limit 20] [--json]
  diff           Show git diff for a chat workspace <chat-id> [--json]
  handoff        Hand off a chat <chat-id> [--preview] [--title <t>] [--model <m>] [--agent <id>] [--project <id>] [--branch <b>] [--worktree] [--json]
  guide          Get or generate a change review guide <chat-id> [--generate] [--json]
  files          List markdown files or read a workspace file <chat-id> [--read <path>] [--json]
  doc-comments   List or add inline doc comments <chat-id> [--add --path <p> [--quote <q>] --comment <c>] [--path <p>] [--json]
  context-reset  Reset agent session context for a chat <chat-id> [--json]
  git-status     Show PR/merge git status across chats [--json]
  stop           Stop an active chat stream <chat-id> [--json]
";

const PROJECTS_HELP: &str = "\
clankers projects — Manage projects and git branches

USAGE:
  clankers projects <subcommand> [options]

SUBCOMMANDS:
  list                  List configured projects [--json]
  get <id>              Get project details [--json]
  create                Create a project --name <n> --path <dir> [--color <hex>] [--description <d>] [--json]
  update <id>           Update a project [--name <n>] [--path <dir>] [--color <hex>] [--description <d>] [--json]
  delete <id>           Delete a project [--json]
  branches <project-id> List git branches for a project [--json]
";

const AGENTS_HELP: &str = "\
clankers agents — Inspect configured agents

USAGE:
  clankers agents list [--json]
";

const MODELS_HELP: &str = "\
clankers models — Inspect available provider models

USAGE:
  clankers models list [--refresh] [--json]
";

const SKILLS_HELP: &str = "\
clankers skills — Inspect available slash skills

USAGE:
  clankers skills list [--chat <id>] [--json]
";

const SEARCH_HELP: &str = "\
clankers search — Search chats and messages

USAGE:
  clankers search <query> [--limit <n>] [--json]

OPTIONS:
  --limit <n>, -n  Maximum hits per section (chats and messages)
  --json           Output pretty JSON
  -h, --help       Show this help
";

const TERMINALS_HELP: &str = "\
clankers terminals — Manage interactive PTY terminal sessions

USAGE:
  clankers terminals <subcommand> [options]

SUBCOMMANDS:
  list                List terminal sessions [--chat <id>] [--json]
  create              Create a terminal [--cwd <dir>] [--chat <id>] [--cols <n>] [--rows <n>] [--json]
  delete <id>         Delete a terminal session [--json]
  buffer <id>         Read terminal scrollback buffer [--json]
  input <id>          Send input to a terminal (--text <t> | --file <p|->) [--json]
";

const APPROVALS_HELP: &str = "\
clankers approvals — Inspect integration approval requests

USAGE:
  clankers approvals list [--all] [--json]
";

const PERMISSIONS_HELP: &str = "\
clankers permissions — Inspect pending agent tool permission requests

USAGE:
  clankers permissions list [--json]
";

const SETTINGS_HELP: &str = "\
clankers settings — Inspect Clankers app settings

USAGE:
  clankers settings get [--json]
";

const USAGE_HELP: &str = "\
clankers usage — Check provider usage quotas

USAGE:
  clankers usage [--provider <antigravity|claude>] [--json]

OPTIONS:
  --provider <p>  Limit to a single provider (antigravity|claude); default queries both
  --json          Output pretty JSON
  -h, --help      Show this help
";

const UI_HELP: &str = "\
clankers ui — Inspect desktop UI state and drive UI commands

USAGE:
  clankers ui <subcommand> [options]

SUBCOMMANDS:
  state   Get current UI state snapshot [--json]
  open    Open a view <chat|team|clank> [--id <id>] [--drawer <diff|files|docs|linear|clank|none>] [--split <chat-id>] [--json]
  toast   Show a UI toast notification <message> [--tone <info|success|warning|error>] [--json]
";

const LINEAR_HELP: &str = "\
clankers linear — Linear issue commands

USAGE:
  clankers linear <subcommand> [options]

SUBCOMMANDS:
  list     List Linear issues [--query <q>] [--status <s>] [--json]
  get      Get a Linear issue <issue-id> [--json]
  comment  Add a comment to an issue <issue-id> --body <text> [--json]
  update   Update an issue <issue-id> [--status <s>] [--priority <p>] [--title <t>] [--json]

Run `clankers linear <subcommand> --help` for details.
";

const LINEAR_LIST_HELP: &str = "\
USAGE:
  clankers linear list [--query <q>] [--status <s>] [--json]

OPTIONS:
  --query <q>     Filter issues by search query
  --status <s>    Filter issues by status
  --json          Output pretty JSON
  -h, --help      Show this help
";

const LINEAR_GET_HELP: &str = "\
USAGE:
  clankers linear get <issue-id> [--json]

OPTIONS:
  --json          Output pretty JSON
  -h, --help      Show this help
";

const LINEAR_COMMENT_HELP: &str = "\
USAGE:
  clankers linear comment <issue-id> --body <text> [--json]

OPTIONS:
  --body <text>   Comment body text (required)
  --json          Output pretty JSON
  -h, --help      Show this help

NOTE:
  This is a mutating action and may pause for human approval in Clankers UI.
";

const LINEAR_UPDATE_HELP: &str = "\
USAGE:
  clankers linear update <issue-id> [--status <s>] [--priority <p>] [--title <t>] [--json]

OPTIONS:
  --status <s>    New issue status
  --priority <p>  New issue priority
  --title <t>     New issue title
  --json          Output pretty JSON
  -h, --help      Show this help

NOTE:
  At least one of --status, --priority, or --title is required.
  This is a mutating action and may pause for human approval in Clankers UI.
";

const SLACK_HELP: &str = "\
clankers slack — Slack workspace commands

USAGE:
  clankers slack <subcommand> [options]

SUBCOMMANDS:
  channels  List Slack channels [--json]
  history   Read channel or thread messages <channel> [--thread <ts>] [--limit <n>] [--json]
  post      Post a message to a channel <channel> --text <msg> [--thread <ts>] [--json]

Run `clankers slack <subcommand> --help` for details.
";

const SLACK_CHANNELS_HELP: &str = "\
USAGE:
  clankers slack channels [--json]

OPTIONS:
  --json          Output pretty JSON
  -h, --help      Show this help
";

const SLACK_HISTORY_HELP: &str = "\
USAGE:
  clankers slack history <channel> [--thread <ts>] [--limit <n>] [--json]

OPTIONS:
  --thread <ts>   Read replies in a specific thread timestamp
  --limit <n>     Maximum number of messages to return
  --json          Output pretty JSON
  -h, --help      Show this help
";

const SLACK_POST_HELP: &str = "\
USAGE:
  clankers slack post <channel> --text <msg> [--thread <ts>] [--json]

OPTIONS:
  --text <msg>    Message text to post (required)
  --thread <ts>   Optional parent thread timestamp to reply to
  --json          Output pretty JSON
  -h, --help      Show this help

NOTE:
  This is a mutating action and may pause for human approval in Clankers UI.
";

const GROK_BOT_HELP: &str = "\
clankers grok-bot — Ask configured Grok Bots headlessly and inspect responses

USAGE:
  clankers grok-bot <subcommand> [options]

SUBCOMMANDS:
  list      List configured Grok Bots [--json]
  ask       Ask a Grok Bot <bot> <prompt> [--payload <json>] [--trigger-bot <persona-id>] [--no-wait] [--timeout <secs>] [--json]
  status    Inspect a Grok Bot request <request-id> [--json]
  requests  List recent Grok Bot requests [--limit <n>] [--json]

Run `clankers grok-bot <subcommand> --help` for details.
";

const GROK_BOT_LIST_HELP: &str = "\
USAGE:
  clankers grok-bot list [--json]

OPTIONS:
  --json          Output pretty JSON
  -h, --help      Show this help
";

const GROK_BOT_ASK_HELP: &str = "\
USAGE:
  clankers grok-bot ask <bot> <prompt> [options]

OPTIONS:
  --payload <json>            Optional JSON payload sent to the Grok Bot
  --trigger-bot <persona-id>  Internal Clankers persona to trigger on reply
  --no-wait                   Return immediately without waiting for the reply
  --timeout <secs>            Wait timeout in seconds (default: 120; ignored with --no-wait)
  --json                      Output pretty JSON
  -h, --help                  Show this help
";

const GROK_BOT_STATUS_HELP: &str = "\
USAGE:
  clankers grok-bot status <request-id> [--json]

OPTIONS:
  --json          Output pretty JSON
  -h, --help      Show this help
";

const GROK_BOT_REQUESTS_HELP: &str = "\
USAGE:
  clankers grok-bot requests [--limit <n>] [--json]

OPTIONS:
  --limit <n>     Maximum number of requests to return (default: 20)
  --json          Output pretty JSON
  -h, --help      Show this help
";

const BROWSER_HELP: &str = "\
clankers browser — Browser capture commands

USAGE:
  clankers browser <subcommand> [options]

SUBCOMMANDS:
  capture  Capture a page screenshot <url> [--title <t>] [--file <path>] [--chat <chat_id>] [--json]

Run `clankers browser capture --help` for details.
";

const BROWSER_CAPTURE_HELP: &str = "\
USAGE:
  clankers browser capture <url> [--title <t>] [--file <path>] [--chat <chat_id>] [--json]

OPTIONS:
  --title <t>       Optional title for the captured screenshot
  --file <path>     Optional local image file path to ingest
  --chat <chat_id>  Associate capture with chat ID (default: $CLANKERS_CHAT_ID)
  --json            Output pretty JSON
  -h, --help        Show this help
";

const SWARM_HELP: &str = "\
clankers clank — Multi-provider agent clank commands

USAGE:
  clankers clank <subcommand> [options]

SUBCOMMANDS:
  init      Create a clank [--title <t>] [--id <id>] [--repo <path>] [--chat <id>] [--stall-secs <n>]
  list      List all clanks
  models    List available models & live quota pools [--all]
  status    Show clank member roster & live activity, or set top-level live status [--set <text>] [--clank <id>] [--include-killed]
  title     Set clank title <title> [--clank <id>]
  plan      Get or set plan.json [--clank <id>] [--file <path> | --stdin]
  add       Add clanker(s) <name> (--brief <t> | --stdin) [--backend claude|agy|cursor|mock] [--model <m>] [--effort <e>] [--workspace inherit|share|branch] [--channel <c>]... [--n <N>] [--task <s>]... [--fork <m>] [--role <r>] [--as <caller>]
  post      Post a board message [<text> | --stdin] [--as <member>] [--channel <ch>]
  read      Read board messages [--since <N>] [--seqs 4,6] [--channel <ch>] [--author <a>] [--search <q>] [--limit <N>] [--as <member>]
  wait      Sleep until a matching board message arrives [--since <N>] [--as <member>] [--mentions-only true|false] [--timeout <secs>]
  model     Switch a waiting clanker's model in-place <name> <model> [--backend <b>] [--effort <e>] [--reason <r>] [--as <caller>]
  kill      Kill a clanker or sharded group <name> [--as <caller>]
  channel   Manage channels (create|list|subscribe|unsubscribe|archive)
  overview  Get Overview tab payload (goal, threads, team, screenshots)
  graph     Get Graph tab payload (nodes & spawn/mention edges)
  snapshot  Get complete clank snapshot (all 4 tabs)
  stop      Stop active clankers

GLOBAL CLANK OPTIONS:
  --clank <id>  Target clank ID (default: $CLANKERS_CLANK_ID or active clank for cwd)
  --json        Output pretty JSON
";

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Help(&'static str),
    Version,
    Run(Command),
}

#[derive(Debug, PartialEq, Eq)]
enum Command {
    LinearList {
        query: Option<String>,
        status: Option<String>,
        json: bool,
    },
    LinearGet {
        issue_id: String,
        json: bool,
    },
    LinearComment {
        issue_id: String,
        body: String,
        json: bool,
    },
    LinearUpdate {
        issue_id: String,
        status: Option<String>,
        priority: Option<String>,
        title: Option<String>,
        json: bool,
    },
    SlackChannels {
        json: bool,
    },
    SlackHistory {
        channel: String,
        thread: Option<String>,
        limit: Option<u32>,
        json: bool,
    },
    SlackPost {
        channel: String,
        text: String,
        thread: Option<String>,
        json: bool,
    },
    GrokBotList {
        json: bool,
    },
    GrokBotAsk {
        bot: String,
        prompt: String,
        payload: Option<String>,
        trigger_bot: Option<String>,
        wait: bool,
        timeout: u64,
        json: bool,
    },
    GrokBotStatus {
        request_id: String,
        json: bool,
    },
    GrokBotRequests {
        limit: usize,
        json: bool,
    },
    BrowserCapture {
        url: String,
        title: Option<String>,
        file: Option<String>,
        chat: Option<String>,
        json: bool,
    },
    SwarmInit {
        title: String,
        id: Option<String>,
        repo: Option<String>,
        chat: Option<String>,
        stall_secs: u64,
        json: bool,
    },
    SwarmList {
        json: bool,
    },
    SwarmModels {
        all: bool,
        json: bool,
    },
    SwarmStatus {
        swarm: Option<String>,
        include_killed: bool,
        set: Option<String>,
        as_member: String,
        json: bool,
    },
    SwarmTitle {
        swarm: Option<String>,
        title: String,
        as_member: String,
        json: bool,
    },
    SwarmPlan {
        swarm: Option<String>,
        file: Option<String>,
        stdin: bool,
        json: bool,
    },
    SwarmAdd {
        swarm: Option<String>,
        name: String,
        brief: Option<String>,
        stdin: bool,
        backend: Option<String>,
        model: Option<String>,
        effort: Option<String>,
        workspace: String,
        channels: Vec<String>,
        n: Option<usize>,
        tasks: Vec<String>,
        fork: Option<String>,
        role: Option<String>,
        as_member: String,
        json: bool,
    },
    SwarmPost {
        swarm: Option<String>,
        text: Option<String>,
        stdin: bool,
        as_member: String,
        channel: Option<String>,
        json: bool,
    },
    SwarmRead {
        swarm: Option<String>,
        since: Option<i64>,
        seqs: Option<String>,
        channel: Option<String>,
        author: Option<String>,
        search: Option<String>,
        limit: Option<usize>,
        as_member: String,
        json: bool,
    },
    SwarmWait {
        swarm: Option<String>,
        since: i64,
        as_member: String,
        mentions_only: bool,
        timeout: u64,
        json: bool,
    },
    SwarmSwitchModel {
        swarm: Option<String>,
        name: String,
        model: String,
        backend: Option<String>,
        effort: Option<String>,
        reason: Option<String>,
        as_member: String,
        json: bool,
    },
    SwarmKill {
        swarm: Option<String>,
        name: String,
        as_member: String,
        json: bool,
    },
    SwarmChannel {
        swarm: Option<String>,
        op: String,
        channel: Option<String>,
        topic: String,
        member: Option<String>,
        as_member: String,
        json: bool,
    },
    SwarmOverview {
        swarm: Option<String>,
        json: bool,
    },
    SwarmGraph {
        swarm: Option<String>,
        json: bool,
    },
    SwarmSnapshot {
        swarm: Option<String>,
        json: bool,
    },
    SwarmStop {
        swarm: Option<String>,
        json: bool,
    },
    Trigger {
        persona: Option<String>,
        event: String,
        source: Option<String>,
        payload_json: Option<String>,
        payload_file: Option<String>,
        dedupe_key: Option<String>,
        json: bool,
    },
    TeamStatus {
        json: bool,
    },
    TeamPersonas {
        json: bool,
    },
    TeamMessages {
        persona: Option<String>,
        limit: usize,
        json: bool,
    },
    TeamTriggers {
        persona: Option<String>,
        limit: usize,
        json: bool,
    },
    TeamPost {
        persona: Option<String>,
        text: Option<String>,
        text_file: Option<String>,
        card_json: Option<String>,
        card_file: Option<String>,
        card_ref: Option<String>,
        card_title: Option<String>,
        card_summary: Option<String>,
        card_prompt: Option<String>,
        card_prompt_file: Option<String>,
        card_kind: Option<String>,
        card_tags: Vec<String>,
        card_action: Option<String>,
        card_label: Option<String>,
        card_project: Option<String>,
        card_branch: Option<String>,
        card_use_worktree: Option<bool>,
        card_agent: Option<String>,
        card_model: Option<String>,
        card_url: Option<String>,
        card_chat: Option<String>,
        reply_to: Option<String>,
        json: bool,
    },
    TeamCardStatus {
        card_id: String,
        status: String,
        chat_id: Option<String>,
        json: bool,
    },
    TeamRun {
        persona: Option<String>,
        all: bool,
        json: bool,
    },
    TeamStop {
        persona: String,
        json: bool,
    },
    TeamPersonaCreate {
        name: String,
        role: String,
        prompt: Option<String>,
        prompt_file: Option<String>,
        schedule: Option<i64>,
        runtime: Option<String>,
        agent: Option<String>,
        model: Option<String>,
        initials: Option<String>,
        accent: Option<String>,
        enabled: Option<bool>,
        json: bool,
    },
    TeamPersonaUpdate {
        id: String,
        name: Option<String>,
        role: Option<String>,
        prompt: Option<String>,
        prompt_file: Option<String>,
        schedule: Option<i64>,
        runtime: Option<String>,
        agent: Option<String>,
        model: Option<String>,
        enabled: Option<bool>,
        json: bool,
    },
    TeamPersonaDelete {
        id: String,
        json: bool,
    },
    TeamOutcomes {
        chat: String,
        title: String,
        status: String,
        summary: Option<String>,
        card: Option<String>,
        project_name: Option<String>,
        json: bool,
    },
    ChatsList {
        project: Option<String>,
        inbox: bool,
        archived: bool,
        limit: usize,
        json: bool,
    },
    ChatsGet {
        chat_id: String,
        json: bool,
    },
    ChatsCreate {
        title: Option<String>,
        project: Option<String>,
        branch: Option<String>,
        worktree: bool,
        agent: Option<String>,
        model: Option<String>,
        inbox: bool,
        inbox_badge: Option<String>,
        inbox_summary: Option<String>,
        draft_prompt: Option<String>,
        draft_prompt_file: Option<String>,
        prompt: Option<String>,
        prompt_file: Option<String>,
        context_json: Option<String>,
        wait: bool,
        timeout: u64,
        json: bool,
    },
    ChatsUpdate {
        chat_id: String,
        title: Option<String>,
        pinned: Option<bool>,
        archived: Option<bool>,
        model: Option<String>,
        agent: Option<String>,
        branch: Option<String>,
        inbox_state: Option<Option<String>>,
        inbox_badge: Option<String>,
        inbox_summary: Option<String>,
        draft_prompt: Option<String>,
        json: bool,
    },
    ChatsDelete {
        chat_id: String,
        json: bool,
    },
    ChatsSend {
        chat_id: String,
        text: Option<String>,
        file: Option<String>,
        model: Option<String>,
        agent: Option<String>,
        context_json: Option<String>,
        wait: bool,
        timeout: u64,
        json: bool,
    },
    ChatsMessages {
        chat_id: String,
        limit: usize,
        json: bool,
    },
    ChatsDiff {
        chat_id: String,
        json: bool,
    },
    ChatsHandoff {
        chat_id: String,
        preview: bool,
        title: Option<String>,
        model: Option<String>,
        agent: Option<String>,
        project: Option<String>,
        branch: Option<String>,
        worktree: bool,
        json: bool,
    },
    ChatsGuide {
        chat_id: String,
        generate: bool,
        json: bool,
    },
    ChatsFiles {
        chat_id: String,
        read: Option<String>,
        json: bool,
    },
    ChatsDocComments {
        chat_id: String,
        add: bool,
        path: Option<String>,
        quote: Option<String>,
        comment: Option<String>,
        json: bool,
    },
    ChatsContextReset {
        chat_id: String,
        json: bool,
    },
    ChatsGitStatus {
        json: bool,
    },
    ChatsStop {
        chat_id: String,
        json: bool,
    },
    ProjectsList {
        json: bool,
    },
    ProjectsGet {
        project_id: String,
        json: bool,
    },
    ProjectsCreate {
        name: String,
        path: String,
        color: Option<String>,
        description: Option<String>,
        json: bool,
    },
    ProjectsUpdate {
        project_id: String,
        name: Option<String>,
        path: Option<String>,
        color: Option<String>,
        description: Option<String>,
        json: bool,
    },
    ProjectsDelete {
        project_id: String,
        json: bool,
    },
    ProjectsBranches {
        project_id: String,
        json: bool,
    },
    AgentsList {
        json: bool,
    },
    ModelsList {
        refresh: bool,
        json: bool,
    },
    SkillsList {
        chat: Option<String>,
        json: bool,
    },
    Search {
        query: String,
        limit: Option<usize>,
        json: bool,
    },
    TerminalsList {
        chat: Option<String>,
        json: bool,
    },
    TerminalsCreate {
        cwd: Option<String>,
        chat: Option<String>,
        cols: Option<u16>,
        rows: Option<u16>,
        json: bool,
    },
    TerminalsDelete {
        id: String,
        json: bool,
    },
    TerminalsBuffer {
        id: String,
        json: bool,
    },
    TerminalsInput {
        id: String,
        text: Option<String>,
        file: Option<String>,
        json: bool,
    },
    ApprovalsList {
        all: bool,
        json: bool,
    },
    PermissionsList {
        json: bool,
    },
    SettingsGet {
        json: bool,
    },
    Usage {
        provider: Option<String>,
        json: bool,
    },
    UiState {
        json: bool,
    },
    UiOpen {
        target: String,
        id: Option<String>,
        drawer: Option<String>,
        split: Option<String>,
        json: bool,
    },
    UiToast {
        message: String,
        tone: Option<String>,
        json: bool,
    },
    WorkList {
        project_id: Option<String>,
        status: Option<String>,
        linear_key: Option<String>,
        include_done: bool,
        json: bool,
    },
    WorkGet {
        id: String,
        json: bool,
    },
    WorkUpsert {
        id: Option<String>,
        title: String,
        summary: Option<String>,
        status: Option<String>,
        project_id: Option<String>,
        branch: Option<String>,
        chat_id: Option<String>,
        swarm_id: Option<String>,
        linear_keys: Vec<String>,
        areas: Vec<String>,
        owner: Option<String>,
        json: bool,
    },
    WorkNote {
        id: String,
        author: Option<String>,
        text: String,
        json: bool,
    },
    WorkCheck {
        title: Option<String>,
        text: Option<String>,
        project_id: Option<String>,
        branch: Option<String>,
        linear_keys: Vec<String>,
        areas: Vec<String>,
        exclude_chat_id: Option<String>,
        json: bool,
    },
    WorkDone {
        id: String,
        json: bool,
    },
    WorkDelete {
        id: String,
        json: bool,
    },
}

const WORK_HELP: &str = "\
clankers work — Inspect and coordinate work in flight on the Work Board

USAGE:
  clankers work <subcommand> [options]

SUBCOMMANDS:
  list     List work items [--project <id>] [--status <in_flight|blocked|review|done>] [--linear <KEY>] [--all] [--json]
  get      Get work item details and notes <work-id> [--json]
  upsert   Create or update a work item --title <t> [--id <id>] [--summary <s>] [--status <s>] [--project <id>] [--branch <b>] [--chat <id>] [--swarm <id>] [--linear <KEY>] [--area <a>] [--owner <o>] [--json]
  note     Add a coordination note to a work item <work-id> --text <t> [--author <a>] [--json]
  check    Check for overlapping in-flight work [--title <t>] [--text <t>] [--project <id>] [--branch <b>] [--linear <KEY>] [--area <a>] [--exclude-chat <id>] [--json]
  done     Mark a work item done <work-id> [--json]
  delete   Delete a work item <work-id> [--json]
";

fn parse_work(args: &[String], default_chat_id: Option<String>) -> Result<Action, String> {
    if args.is_empty() || is_help_flag(&args[0]) || args[0] == "help" {
        return Ok(Action::Help(WORK_HELP));
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    if has_help_flag(rest) {
        return Ok(Action::Help(WORK_HELP));
    }
    match sub {
        "list" | "ls" => {
            let mut project_id = None;
            let mut status = None;
            let mut linear_key = None;
            let mut include_done = false;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--project" => project_id = Some(next_flag_value(rest, &mut i, "--project", inline)?),
                    "--status" | "-s" => status = Some(next_flag_value(rest, &mut i, "--status", inline)?),
                    "--linear" => linear_key = Some(next_flag_value(rest, &mut i, "--linear", inline)?),
                    "--all" | "--include-done" => include_done = true,
                    "--json" => json = true,
                    other => return Err(format!("Unknown option `{other}` for `clankers work list`.")),
                }
                i += 1;
            }
            Ok(Action::Run(Command::WorkList {
                project_id,
                status,
                linear_key,
                include_done,
                json,
            }))
        }
        "get" | "show" => {
            let mut id = None;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, _) = split_flag(&rest[i]);
                match flag {
                    "--json" => json = true,
                    other if other.starts_with('-') => {
                        return Err(format!("Unknown option `{other}` for `clankers work get`."));
                    }
                    pos => {
                        if id.is_none() {
                            id = Some(pos.to_string());
                        } else {
                            return Err(format!("Unexpected argument `{pos}` for `clankers work get`."));
                        }
                    }
                }
                i += 1;
            }
            let id = id.ok_or_else(|| "Missing required <work-id> for `clankers work get`.".to_string())?;
            Ok(Action::Run(Command::WorkGet { id, json }))
        }
        "upsert" | "add" | "create" => {
            let mut id = None;
            let mut title = None;
            let mut summary = None;
            let mut status = None;
            let mut project_id = None;
            let mut branch = None;
            let mut chat_id = None;
            let mut swarm_id = None;
            let mut linear_keys = Vec::new();
            let mut areas = Vec::new();
            let mut owner = None;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--id" => id = Some(next_flag_value(rest, &mut i, "--id", inline)?),
                    "--title" | "-t" => title = Some(next_flag_value(rest, &mut i, "--title", inline)?),
                    "--summary" => summary = Some(next_flag_value(rest, &mut i, "--summary", inline)?),
                    "--status" | "-s" => status = Some(next_flag_value(rest, &mut i, "--status", inline)?),
                    "--project" => project_id = Some(next_flag_value(rest, &mut i, "--project", inline)?),
                    "--branch" => branch = Some(next_flag_value(rest, &mut i, "--branch", inline)?),
                    "--chat" => chat_id = Some(next_flag_value(rest, &mut i, "--chat", inline)?),
                    "--swarm" | "--clank" => swarm_id = Some(next_flag_value(rest, &mut i, "--swarm", inline)?),
                    "--linear" => linear_keys.push(next_flag_value(rest, &mut i, "--linear", inline)?),
                    "--area" => areas.push(next_flag_value(rest, &mut i, "--area", inline)?),
                    "--owner" => owner = Some(next_flag_value(rest, &mut i, "--owner", inline)?),
                    "--json" => json = true,
                    other => return Err(format!("Unknown option `{other}` for `clankers work upsert`.")),
                }
                i += 1;
            }
            let title = title.ok_or_else(|| "Missing required --title <t> for `clankers work upsert`.".to_string())?;
            Ok(Action::Run(Command::WorkUpsert {
                id,
                title,
                summary,
                status,
                project_id,
                branch,
                chat_id,
                swarm_id,
                linear_keys,
                areas,
                owner,
                json,
            }))
        }
        "note" => {
            let mut id = None;
            let mut author = None;
            let mut text = None;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--author" | "--as" => author = Some(next_flag_value(rest, &mut i, "--author", inline)?),
                    "--text" | "-m" => text = Some(next_flag_value(rest, &mut i, "--text", inline)?),
                    "--json" => json = true,
                    other if other.starts_with('-') => {
                        return Err(format!("Unknown option `{other}` for `clankers work note`."));
                    }
                    pos => {
                        if id.is_none() {
                            id = Some(pos.to_string());
                        } else if text.is_none() {
                            text = Some(pos.to_string());
                        } else {
                            return Err(format!("Unexpected argument `{pos}` for `clankers work note`."));
                        }
                    }
                }
                i += 1;
            }
            let id = id.ok_or_else(|| "Missing required <work-id> for `clankers work note`.".to_string())?;
            let text = text.ok_or_else(|| "Missing required --text <t> for `clankers work note`.".to_string())?;
            Ok(Action::Run(Command::WorkNote {
                id,
                author,
                text,
                json,
            }))
        }
        "check" => {
            let mut title = None;
            let mut text = None;
            let mut project_id = None;
            let mut branch = None;
            let mut linear_keys = Vec::new();
            let mut areas = Vec::new();
            let mut exclude_chat_id = default_chat_id;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--title" | "-t" => title = Some(next_flag_value(rest, &mut i, "--title", inline)?),
                    "--text" | "-q" => text = Some(next_flag_value(rest, &mut i, "--text", inline)?),
                    "--project" => project_id = Some(next_flag_value(rest, &mut i, "--project", inline)?),
                    "--branch" => branch = Some(next_flag_value(rest, &mut i, "--branch", inline)?),
                    "--linear" => linear_keys.push(next_flag_value(rest, &mut i, "--linear", inline)?),
                    "--area" => areas.push(next_flag_value(rest, &mut i, "--area", inline)?),
                    "--exclude-chat" => {
                        exclude_chat_id = Some(next_flag_value(rest, &mut i, "--exclude-chat", inline)?)
                    }
                    "--json" => json = true,
                    other => return Err(format!("Unknown option `{other}` for `clankers work check`.")),
                }
                i += 1;
            }
            Ok(Action::Run(Command::WorkCheck {
                title,
                text,
                project_id,
                branch,
                linear_keys,
                areas,
                exclude_chat_id,
                json,
            }))
        }
        "done" => {
            let mut id = None;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, _) = split_flag(&rest[i]);
                match flag {
                    "--json" => json = true,
                    other if other.starts_with('-') => {
                        return Err(format!("Unknown option `{other}` for `clankers work done`."));
                    }
                    pos => {
                        if id.is_none() {
                            id = Some(pos.to_string());
                        } else {
                            return Err(format!("Unexpected argument `{pos}` for `clankers work done`."));
                        }
                    }
                }
                i += 1;
            }
            let id = id.ok_or_else(|| "Missing required <work-id> for `clankers work done`.".to_string())?;
            Ok(Action::Run(Command::WorkDone { id, json }))
        }
        "delete" | "rm" => {
            let mut id = None;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, _) = split_flag(&rest[i]);
                match flag {
                    "--json" => json = true,
                    other if other.starts_with('-') => {
                        return Err(format!("Unknown option `{other}` for `clankers work delete`."));
                    }
                    pos => {
                        if id.is_none() {
                            id = Some(pos.to_string());
                        } else {
                            return Err(format!("Unexpected argument `{pos}` for `clankers work delete`."));
                        }
                    }
                }
                i += 1;
            }
            let id = id.ok_or_else(|| "Missing required <work-id> for `clankers work delete`.".to_string())?;
            Ok(Action::Run(Command::WorkDelete { id, json }))
        }
        other => Err(format!(
            "Unknown `clankers work` subcommand `{other}`. Run `clankers work --help`."
        )),
    }
}

fn is_help_flag(arg: &str) -> bool {
    arg == "-h" || arg == "--help"
}

fn has_help_flag(args: &[String]) -> bool {
    let mut after_double_dash = false;
    for arg in args {
        if !after_double_dash && arg == "--" {
            after_double_dash = true;
            continue;
        }
        if !after_double_dash && is_help_flag(arg) {
            return true;
        }
    }
    false
}

fn next_flag_value(
    args: &[String],
    idx: &mut usize,
    flag: &str,
    inline_val: Option<&str>,
) -> Result<String, String> {
    if let Some(v) = inline_val {
        return Ok(v.to_string());
    }
    *idx += 1;
    args.get(*idx)
        .cloned()
        .ok_or_else(|| format!("Missing value for {flag}"))
}

fn split_flag(arg: &str) -> (&str, Option<&str>) {
    if let Some((k, v)) = arg.split_once('=') {
        (k, Some(v))
    } else {
        (arg, None)
    }
}

fn parse_args(raw_args: &[String], default_chat_id: Option<String>) -> Result<Action, String> {
    if raw_args.is_empty() {
        return Ok(Action::Help(TOP_HELP));
    }

    match raw_args[0].as_str() {
        "-h" | "--help" | "help" => Ok(Action::Help(TOP_HELP)),
        "-V" | "--version" => Ok(Action::Version),
        "linear" => parse_linear(&raw_args[1..]),
        "slack" => parse_slack(&raw_args[1..]),
        "grok-bot" => parse_grok_bot(&raw_args[1..]),
        "browser" => parse_browser(&raw_args[1..], default_chat_id),
        "work" => parse_work(&raw_args[1..], default_chat_id),
        "clank" | "swarm" => parse_swarm(&raw_args[1..], default_chat_id),
        "trigger" => parse_trigger(&raw_args[1..]),
        "team" => parse_team(&raw_args[1..]),
        "chats" => parse_chats(&raw_args[1..]),
        "projects" => parse_projects(&raw_args[1..]),
        "agents" => parse_agents(&raw_args[1..]),
        "models" => parse_models(&raw_args[1..]),
        "skills" => parse_skills(&raw_args[1..]),
        "search" => parse_search(&raw_args[1..]),
        "terminals" => parse_terminals(&raw_args[1..]),
        "approvals" => parse_approvals(&raw_args[1..]),
        "permissions" => parse_permissions(&raw_args[1..]),
        "settings" => parse_settings(&raw_args[1..]),
        "usage" => parse_usage(&raw_args[1..]),
        "ui" => parse_ui(&raw_args[1..]),
        other => Err(format!(
            "Unknown command `{other}`. Run `clankers --help` for available commands."
        )),
    }
}

fn parse_linear(args: &[String]) -> Result<Action, String> {
    if args.is_empty() || is_help_flag(&args[0]) || args[0] == "help" {
        return Ok(Action::Help(LINEAR_HELP));
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    match sub {
        "list" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(LINEAR_LIST_HELP));
            }
            let mut query = None;
            let mut status = None;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--query" | "-q" => {
                        query = Some(next_flag_value(rest, &mut i, "--query", inline)?);
                    }
                    "--status" | "-s" => {
                        status = Some(next_flag_value(rest, &mut i, "--status", inline)?);
                    }
                    "--json" if inline.is_none() => json = true,
                    other => {
                        return Err(format!(
                            "Unexpected argument `{other}` for `clankers linear list`. Run `clankers linear list --help`."
                        ));
                    }
                }
                i += 1;
            }
            Ok(Action::Run(Command::LinearList {
                query,
                status,
                json,
            }))
        }
        "get" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(LINEAR_GET_HELP));
            }
            let mut issue_id: Option<String> = None;
            let mut json = false;
            let mut after_dd = false;
            for arg in rest {
                if !after_dd && arg == "--" {
                    after_dd = true;
                    continue;
                }
                if !after_dd && arg == "--json" {
                    json = true;
                } else if !after_dd && arg.starts_with('-') {
                    return Err(format!(
                        "Unknown option `{arg}` for `clankers linear get`. Run `clankers linear get --help`."
                    ));
                } else if issue_id.is_none() {
                    issue_id = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers linear get`."
                    ));
                }
            }
            let issue_id = issue_id
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Missing required <issue-id>. Usage: clankers linear get <issue-id> [--json]".to_string())?;
            Ok(Action::Run(Command::LinearGet { issue_id, json }))
        }
        "comment" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(LINEAR_COMMENT_HELP));
            }
            let mut issue_id: Option<String> = None;
            let mut body: Option<String> = None;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--body" | "-b" => {
                            body = Some(next_flag_value(rest, &mut i, "--body", inline)?);
                        }
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers linear comment`. Run `clankers linear comment --help`."
                            ));
                        }
                    }
                } else if issue_id.is_none() {
                    issue_id = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers linear comment`."
                    ));
                }
                i += 1;
            }
            let issue_id = issue_id
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Missing required <issue-id>. Usage: clankers linear comment <issue-id> --body <text> [--json]".to_string())?;
            let body = body
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Missing required --body <text>. Usage: clankers linear comment <issue-id> --body <text> [--json]".to_string())?;
            Ok(Action::Run(Command::LinearComment {
                issue_id,
                body,
                json,
            }))
        }
        "update" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(LINEAR_UPDATE_HELP));
            }
            let mut issue_id: Option<String> = None;
            let mut status: Option<String> = None;
            let mut priority: Option<String> = None;
            let mut title: Option<String> = None;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--status" | "-s" => {
                            status = Some(next_flag_value(rest, &mut i, "--status", inline)?);
                        }
                        "--priority" | "-p" => {
                            priority = Some(next_flag_value(rest, &mut i, "--priority", inline)?);
                        }
                        "--title" | "-t" => {
                            title = Some(next_flag_value(rest, &mut i, "--title", inline)?);
                        }
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers linear update`. Run `clankers linear update --help`."
                            ));
                        }
                    }
                } else if issue_id.is_none() {
                    issue_id = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers linear update`."
                    ));
                }
                i += 1;
            }
            let issue_id = issue_id
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Missing required <issue-id>. Usage: clankers linear update <issue-id> [--status <s>] [--priority <p>] [--title <t>] [--json]".to_string())?;
            if status.is_none() && priority.is_none() && title.is_none() {
                return Err(
                    "At least one of --status, --priority, or --title must be provided.".to_string(),
                );
            }
            Ok(Action::Run(Command::LinearUpdate {
                issue_id,
                status,
                priority,
                title,
                json,
            }))
        }
        other => Err(format!(
            "Unknown linear subcommand `{other}`. Run `clankers linear --help`."
        )),
    }
}

fn parse_slack(args: &[String]) -> Result<Action, String> {
    if args.is_empty() || is_help_flag(&args[0]) || args[0] == "help" {
        return Ok(Action::Help(SLACK_HELP));
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    match sub {
        "channels" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(SLACK_CHANNELS_HELP));
            }
            let mut json = false;
            for arg in rest {
                if arg == "--json" {
                    json = true;
                } else {
                    return Err(format!(
                        "Unexpected argument `{arg}` for `clankers slack channels`. Run `clankers slack channels --help`."
                    ));
                }
            }
            Ok(Action::Run(Command::SlackChannels { json }))
        }
        "history" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(SLACK_HISTORY_HELP));
            }
            let mut channel: Option<String> = None;
            let mut thread: Option<String> = None;
            let mut limit: Option<u32> = None;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--thread" => {
                            thread = Some(next_flag_value(rest, &mut i, "--thread", inline)?);
                        }
                        "--limit" | "-n" => {
                            let val = next_flag_value(rest, &mut i, "--limit", inline)?;
                            let parsed = val.parse::<u32>().map_err(|_| {
                                format!("Invalid --limit `{val}`: expected positive integer")
                            })?;
                            if parsed == 0 {
                                return Err(
                                    "Invalid --limit `0`: expected positive integer".to_string()
                                );
                            }
                            limit = Some(parsed);
                        }
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers slack history`. Run `clankers slack history --help`."
                            ));
                        }
                    }
                } else if channel.is_none() {
                    channel = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers slack history`."
                    ));
                }
                i += 1;
            }
            let channel = channel
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Missing required <channel>. Usage: clankers slack history <channel> [--thread <ts>] [--limit <n>] [--json]".to_string())?;
            Ok(Action::Run(Command::SlackHistory {
                channel,
                thread,
                limit,
                json,
            }))
        }
        "post" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(SLACK_POST_HELP));
            }
            let mut channel: Option<String> = None;
            let mut text: Option<String> = None;
            let mut thread: Option<String> = None;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--text" | "-t" => {
                            text = Some(next_flag_value(rest, &mut i, "--text", inline)?);
                        }
                        "--thread" => {
                            thread = Some(next_flag_value(rest, &mut i, "--thread", inline)?);
                        }
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers slack post`. Run `clankers slack post --help`."
                            ));
                        }
                    }
                } else if channel.is_none() {
                    channel = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers slack post`."
                    ));
                }
                i += 1;
            }
            let channel = channel
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Missing required <channel>. Usage: clankers slack post <channel> --text <msg> [--thread <ts>] [--json]".to_string())?;
            let text = text
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Missing required --text <msg>. Usage: clankers slack post <channel> --text <msg> [--thread <ts>] [--json]".to_string())?;
            Ok(Action::Run(Command::SlackPost {
                channel,
                text,
                thread,
                json,
            }))
        }
        other => Err(format!(
            "Unknown slack subcommand `{other}`. Run `clankers slack --help`."
        )),
    }
}

fn parse_grok_bot(args: &[String]) -> Result<Action, String> {
    if args.is_empty() || is_help_flag(&args[0]) || args[0] == "help" {
        return Ok(Action::Help(GROK_BOT_HELP));
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    match sub {
        "list" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(GROK_BOT_LIST_HELP));
            }
            let mut json = false;
            for arg in rest {
                if arg == "--json" {
                    json = true;
                } else {
                    return Err(format!(
                        "Unexpected argument `{arg}` for `clankers grok-bot list`. Run `clankers grok-bot list --help`."
                    ));
                }
            }
            Ok(Action::Run(Command::GrokBotList { json }))
        }
        "ask" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(GROK_BOT_ASK_HELP));
            }
            let mut bot: Option<String> = None;
            let mut prompt: Option<String> = None;
            let mut payload: Option<String> = None;
            let mut trigger_bot: Option<String> = None;
            let mut wait = true;
            let mut timeout = 120u64;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--payload" => {
                            let val = next_flag_value(rest, &mut i, "--payload", inline)?;
                            serde_json::from_str::<Value>(&val)
                                .map_err(|e| format!("Invalid --payload JSON: {e}"))?;
                            payload = Some(val);
                        }
                        "--trigger-bot" => {
                            let val = next_flag_value(rest, &mut i, "--trigger-bot", inline)?;
                            if val.trim().is_empty() {
                                return Err(
                                    "Invalid --trigger-bot: persona ID cannot be empty."
                                        .to_string(),
                                );
                            }
                            trigger_bot = Some(val);
                        }
                        "--no-wait" if inline.is_none() => wait = false,
                        "--timeout" => {
                            let val = next_flag_value(rest, &mut i, "--timeout", inline)?;
                            timeout = parse_positive_u64(&val, "--timeout")?;
                        }
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers grok-bot ask`. Run `clankers grok-bot ask --help`."
                            ));
                        }
                    }
                } else if bot.is_none() {
                    bot = Some(arg.clone());
                } else if prompt.is_none() {
                    prompt = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers grok-bot ask`."
                    ));
                }
                i += 1;
            }
            let bot = bot
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Missing required <bot>. Usage: clankers grok-bot ask <bot> <prompt> [--payload <json>] [--trigger-bot <persona-id>] [--no-wait] [--timeout <secs>] [--json]"
                        .to_string()
                })?;
            let prompt = prompt
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Missing required <prompt>. Usage: clankers grok-bot ask <bot> <prompt> [--payload <json>] [--trigger-bot <persona-id>] [--no-wait] [--timeout <secs>] [--json]"
                        .to_string()
                })?;
            Ok(Action::Run(Command::GrokBotAsk {
                bot,
                prompt,
                payload,
                trigger_bot,
                wait,
                timeout,
                json,
            }))
        }
        "status" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(GROK_BOT_STATUS_HELP));
            }
            let mut request_id: Option<String> = None;
            let mut json = false;
            let mut after_dd = false;
            for arg in rest {
                if !after_dd && arg == "--" {
                    after_dd = true;
                    continue;
                }
                if !after_dd && arg == "--json" {
                    json = true;
                } else if !after_dd && arg.starts_with('-') {
                    return Err(format!(
                        "Unknown option `{arg}` for `clankers grok-bot status`. Run `clankers grok-bot status --help`."
                    ));
                } else if request_id.is_none() {
                    request_id = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers grok-bot status`."
                    ));
                }
            }
            let request_id = request_id
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Missing required <request-id>. Usage: clankers grok-bot status <request-id> [--json]"
                        .to_string()
                })?;
            Ok(Action::Run(Command::GrokBotStatus { request_id, json }))
        }
        "requests" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(GROK_BOT_REQUESTS_HELP));
            }
            let mut limit = 20usize;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--limit" | "-n" => {
                        let val = next_flag_value(rest, &mut i, "--limit", inline)?;
                        limit = parse_positive_usize(&val, "--limit")?;
                    }
                    "--json" if inline.is_none() => json = true,
                    other => {
                        return Err(format!(
                            "Unknown option `{other}` for `clankers grok-bot requests`. Run `clankers grok-bot requests --help`."
                        ));
                    }
                }
                i += 1;
            }
            Ok(Action::Run(Command::GrokBotRequests { limit, json }))
        }
        other => Err(format!(
            "Unknown grok-bot subcommand `{other}`. Run `clankers grok-bot --help`."
        )),
    }
}

fn parse_browser(args: &[String], default_chat_id: Option<String>) -> Result<Action, String> {
    if args.is_empty() || is_help_flag(&args[0]) || args[0] == "help" {
        return Ok(Action::Help(BROWSER_HELP));
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    match sub {
        "capture" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(BROWSER_CAPTURE_HELP));
            }
            let mut url: Option<String> = None;
            let mut title: Option<String> = None;
            let mut file: Option<String> = None;
            let mut chat: Option<String> = default_chat_id.filter(|s| !s.trim().is_empty());
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--title" => {
                            title = Some(next_flag_value(rest, &mut i, "--title", inline)?);
                        }
                        "--file" => {
                            file = Some(next_flag_value(rest, &mut i, "--file", inline)?);
                        }
                        "--chat" => {
                            chat = Some(next_flag_value(rest, &mut i, "--chat", inline)?);
                        }
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers browser capture`. Run `clankers browser capture --help`."
                            ));
                        }
                    }
                } else if url.is_none() {
                    url = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers browser capture`."
                    ));
                }
                i += 1;
            }
            let url = url
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Missing required <url>. Usage: clankers browser capture <url> [--title <t>] [--file <path>] [--chat <chat_id>] [--json]".to_string())?;
            Ok(Action::Run(Command::BrowserCapture {
                url,
                title,
                file,
                chat,
                json,
            }))
        }
        other => Err(format!(
            "Unknown browser subcommand `{other}`. Run `clankers browser --help`."
        )),
    }
}

fn default_swarm_member() -> String {
    env::var("CLANKERS_CLANK_MEMBER")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            env::var("CLANKERS_SWARM_MEMBER")
                .ok()
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or_else(|| "coordinator".to_string())
}

fn parse_swarm(args: &[String], default_chat_id: Option<String>) -> Result<Action, String> {
    if args.is_empty() || is_help_flag(&args[0]) || args[0] == "help" {
        return Ok(Action::Help(SWARM_HELP));
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    if has_help_flag(rest) {
        return Ok(Action::Help(SWARM_HELP));
    }
    let env_swarm = env::var("CLANKERS_CLANK_ID")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            env::var("CLANKERS_SWARM_ID")
                .ok()
                .filter(|s| !s.trim().is_empty())
        });

    match sub {
        "init" => {
            let mut title = "Multi-model clank".to_string();
            let mut id = None;
            let mut repo = None;
            let mut chat = default_chat_id.filter(|s| !s.trim().is_empty());
            let mut stall_secs = 180u64;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--title" => title = next_flag_value(rest, &mut i, "--title", inline)?,
                    "--id" => id = Some(next_flag_value(rest, &mut i, "--id", inline)?),
                    "--repo" => repo = Some(next_flag_value(rest, &mut i, "--repo", inline)?),
                    "--chat" => chat = Some(next_flag_value(rest, &mut i, "--chat", inline)?),
                    "--stall-secs" => {
                        let v = next_flag_value(rest, &mut i, "--stall-secs", inline)?;
                        stall_secs = v.parse().map_err(|_| format!("Invalid --stall-secs `{v}`"))?;
                    }
                    "--json" if inline.is_none() => json = true,
                    other => return Err(format!("Unknown option `{other}` for `clankers clank init`.")),
                }
                i += 1;
            }
            Ok(Action::Run(Command::SwarmInit {
                title,
                id,
                repo,
                chat,
                stall_secs,
                json,
            }))
        }
        "list" => {
            let json = rest.iter().any(|a| a == "--json");
            Ok(Action::Run(Command::SwarmList { json }))
        }
        "models" => {
            let mut all = false;
            let mut json = false;
            for arg in rest {
                match arg.as_str() {
                    "--all" => all = true,
                    "--json" => json = true,
                    other => return Err(format!("Unknown option `{other}` for `clankers clank models`.")),
                }
            }
            Ok(Action::Run(Command::SwarmModels { all, json }))
        }
        "status" => {
            let mut swarm = env_swarm;
            let mut include_killed = false;
            let mut set = None;
            let mut as_member = default_swarm_member();
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--clank" | "--swarm" => swarm = Some(next_flag_value(rest, &mut i, "--clank", inline)?),
                    "--include-killed" if inline.is_none() => include_killed = true,
                    "--set" => set = Some(next_flag_value(rest, &mut i, "--set", inline)?),
                    "--as" => as_member = next_flag_value(rest, &mut i, "--as", inline)?,
                    "--json" if inline.is_none() => json = true,
                    other => return Err(format!("Unknown option `{other}` for `clankers clank status`.")),
                }
                i += 1;
            }
            Ok(Action::Run(Command::SwarmStatus {
                swarm,
                include_killed,
                set,
                as_member,
                json,
            }))
        }
        "title" => {
            let mut swarm = env_swarm;
            let mut title = None;
            let mut as_member = default_swarm_member();
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--clank" | "--swarm" => swarm = Some(next_flag_value(rest, &mut i, "--clank", inline)?),
                    "--as" => as_member = next_flag_value(rest, &mut i, "--as", inline)?,
                    "--json" if inline.is_none() => json = true,
                    other if other.starts_with('-') => {
                        return Err(format!("Unknown option `{other}` for `clankers clank title`."));
                    }
                    _ if title.is_none() => title = Some(rest[i].clone()),
                    other => return Err(format!("Unexpected argument `{other}` for `clankers clank title`.")),
                }
                i += 1;
            }
            let title = title.ok_or_else(|| "Missing required <title>".to_string())?;
            Ok(Action::Run(Command::SwarmTitle {
                swarm,
                title,
                as_member,
                json,
            }))
        }
        "plan" => {
            let mut swarm = env_swarm;
            let mut file = None;
            let mut stdin = false;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--clank" | "--swarm" => swarm = Some(next_flag_value(rest, &mut i, "--clank", inline)?),
                    "--file" => file = Some(next_flag_value(rest, &mut i, "--file", inline)?),
                    "--stdin" if inline.is_none() => stdin = true,
                    "--json" if inline.is_none() => json = true,
                    other => return Err(format!("Unknown option `{other}` for `clankers clank plan`.")),
                }
                i += 1;
            }
            Ok(Action::Run(Command::SwarmPlan {
                swarm,
                file,
                stdin,
                json,
            }))
        }
        "add" => {
            let mut swarm = env_swarm;
            let mut name = None;
            let mut brief = None;
            let mut stdin = false;
            let mut backend = None;
            let mut model = None;
            let mut effort = None;
            let mut workspace = "inherit".to_string();
            let mut channels = Vec::new();
            let mut n = None;
            let mut tasks = Vec::new();
            let mut fork = None;
            let mut role = None;
            let mut as_member = default_swarm_member();
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--clank" | "--swarm" => swarm = Some(next_flag_value(rest, &mut i, "--clank", inline)?),
                    "--brief" => brief = Some(next_flag_value(rest, &mut i, "--brief", inline)?),
                    "--stdin" if inline.is_none() => stdin = true,
                    "--backend" => backend = Some(next_flag_value(rest, &mut i, "--backend", inline)?),
                    "--model" => model = Some(next_flag_value(rest, &mut i, "--model", inline)?),
                    "--effort" => effort = Some(next_flag_value(rest, &mut i, "--effort", inline)?),
                    "--workspace" => workspace = next_flag_value(rest, &mut i, "--workspace", inline)?,
                    "--channel" => channels.push(next_flag_value(rest, &mut i, "--channel", inline)?),
                    "--n" => {
                        let v = next_flag_value(rest, &mut i, "--n", inline)?;
                        n = Some(v.parse().map_err(|_| format!("Invalid --n `{v}`"))?);
                    }
                    "--task" => tasks.push(next_flag_value(rest, &mut i, "--task", inline)?),
                    "--fork" => fork = Some(next_flag_value(rest, &mut i, "--fork", inline)?),
                    "--role" => role = Some(next_flag_value(rest, &mut i, "--role", inline)?),
                    "--as" => as_member = next_flag_value(rest, &mut i, "--as", inline)?,
                    "--json" if inline.is_none() => json = true,
                    other if other.starts_with('-') => {
                        return Err(format!("Unknown option `{other}` for `clankers clank add`."));
                    }
                    _ if name.is_none() => name = Some(rest[i].clone()),
                    other => return Err(format!("Unexpected argument `{other}` for `clankers clank add`.")),
                }
                i += 1;
            }
            let name = name.ok_or_else(|| "Missing required <name> for `clankers clank add`".to_string())?;
            if brief.is_none() && !stdin {
                return Err("Provide --brief <text> or --stdin for `clankers clank add`".to_string());
            }
            Ok(Action::Run(Command::SwarmAdd {
                swarm,
                name,
                brief,
                stdin,
                backend,
                model,
                effort,
                workspace,
                channels,
                n,
                tasks,
                fork,
                role,
                as_member,
                json,
            }))
        }
        "post" => {
            let mut swarm = env_swarm;
            let mut text = None;
            let mut stdin = false;
            let mut as_member = default_swarm_member();
            let mut channel = None;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--clank" | "--swarm" => swarm = Some(next_flag_value(rest, &mut i, "--clank", inline)?),
                    "--as" => as_member = next_flag_value(rest, &mut i, "--as", inline)?,
                    "--channel" => channel = Some(next_flag_value(rest, &mut i, "--channel", inline)?),
                    "--stdin" if inline.is_none() => stdin = true,
                    "--json" if inline.is_none() => json = true,
                    other if other.starts_with('-') => {
                        return Err(format!("Unknown option `{other}` for `clankers clank post`."));
                    }
                    _ if text.is_none() => text = Some(rest[i].clone()),
                    other => return Err(format!("Unexpected argument `{other}` for `clankers clank post`.")),
                }
                i += 1;
            }
            if text.is_none() && !stdin {
                return Err("Provide <text> or --stdin for `clankers clank post`".to_string());
            }
            Ok(Action::Run(Command::SwarmPost {
                swarm,
                text,
                stdin,
                as_member,
                channel,
                json,
            }))
        }
        "read" => {
            let mut swarm = env_swarm;
            let mut since = None;
            let mut seqs = None;
            let mut channel = None;
            let mut author = None;
            let mut search = None;
            let mut limit = None;
            let mut as_member = default_swarm_member();
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--clank" | "--swarm" => swarm = Some(next_flag_value(rest, &mut i, "--clank", inline)?),
                    "--since" => {
                        let v = next_flag_value(rest, &mut i, "--since", inline)?;
                        since = Some(v.parse().map_err(|_| format!("Invalid --since `{v}`"))?);
                    }
                    "--seqs" => seqs = Some(next_flag_value(rest, &mut i, "--seqs", inline)?),
                    "--channel" => channel = Some(next_flag_value(rest, &mut i, "--channel", inline)?),
                    "--author" => author = Some(next_flag_value(rest, &mut i, "--author", inline)?),
                    "--search" => search = Some(next_flag_value(rest, &mut i, "--search", inline)?),
                    "--limit" => {
                        let v = next_flag_value(rest, &mut i, "--limit", inline)?;
                        limit = Some(v.parse().map_err(|_| format!("Invalid --limit `{v}`"))?);
                    }
                    "--as" => as_member = next_flag_value(rest, &mut i, "--as", inline)?,
                    "--json" if inline.is_none() => json = true,
                    other => return Err(format!("Unknown option `{other}` for `clankers clank read`.")),
                }
                i += 1;
            }
            Ok(Action::Run(Command::SwarmRead {
                swarm,
                since,
                seqs,
                channel,
                author,
                search,
                limit,
                as_member,
                json,
            }))
        }
        "wait" => {
            let mut swarm = env_swarm;
            let mut since = 0i64;
            let mut as_member = default_swarm_member();
            let mut mentions_only = true;
            let mut timeout = 60u64;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--clank" | "--swarm" => swarm = Some(next_flag_value(rest, &mut i, "--clank", inline)?),
                    "--since" => {
                        let v = next_flag_value(rest, &mut i, "--since", inline)?;
                        since = v.parse().map_err(|_| format!("Invalid --since `{v}`"))?;
                    }
                    "--as" => as_member = next_flag_value(rest, &mut i, "--as", inline)?,
                    "--mentions-only" => {
                        let v = next_flag_value(rest, &mut i, "--mentions-only", inline)?;
                        mentions_only = v.parse().map_err(|_| format!("Invalid --mentions-only `{v}`"))?;
                    }
                    "--timeout" => {
                        let v = next_flag_value(rest, &mut i, "--timeout", inline)?;
                        timeout = v.parse().map_err(|_| format!("Invalid --timeout `{v}`"))?;
                    }
                    "--json" if inline.is_none() => json = true,
                    other => return Err(format!("Unknown option `{other}` for `clankers clank wait`.")),
                }
                i += 1;
            }
            Ok(Action::Run(Command::SwarmWait {
                swarm,
                since,
                as_member,
                mentions_only,
                timeout,
                json,
            }))
        }
        "model" => {
            let mut swarm = env_swarm;
            let mut name = None;
            let mut model = None;
            let mut backend = None;
            let mut effort = None;
            let mut reason = None;
            let mut as_member = default_swarm_member();
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--clank" | "--swarm" => swarm = Some(next_flag_value(rest, &mut i, "--clank", inline)?),
                    "--backend" => backend = Some(next_flag_value(rest, &mut i, "--backend", inline)?),
                    "--effort" => effort = Some(next_flag_value(rest, &mut i, "--effort", inline)?),
                    "--reason" => reason = Some(next_flag_value(rest, &mut i, "--reason", inline)?),
                    "--as" => as_member = next_flag_value(rest, &mut i, "--as", inline)?,
                    "--json" if inline.is_none() => json = true,
                    other if other.starts_with('-') => {
                        return Err(format!("Unknown option `{other}` for `clankers clank model`."));
                    }
                    _ if name.is_none() => name = Some(rest[i].clone()),
                    _ if model.is_none() => model = Some(rest[i].clone()),
                    other => return Err(format!("Unexpected argument `{other}` for `clankers clank model`.")),
                }
                i += 1;
            }
            let name = name.ok_or_else(|| "Missing required <name>".to_string())?;
            let model = model.ok_or_else(|| "Missing required <model>".to_string())?;
            Ok(Action::Run(Command::SwarmSwitchModel {
                swarm,
                name,
                model,
                backend,
                effort,
                reason,
                as_member,
                json,
            }))
        }
        "kill" => {
            let mut swarm = env_swarm;
            let mut name = None;
            let mut as_member = default_swarm_member();
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--clank" | "--swarm" => swarm = Some(next_flag_value(rest, &mut i, "--clank", inline)?),
                    "--as" => as_member = next_flag_value(rest, &mut i, "--as", inline)?,
                    "--json" if inline.is_none() => json = true,
                    other if other.starts_with('-') => {
                        return Err(format!("Unknown option `{other}` for `clankers clank kill`."));
                    }
                    _ if name.is_none() => name = Some(rest[i].clone()),
                    other => return Err(format!("Unexpected argument `{other}` for `clankers clank kill`.")),
                }
                i += 1;
            }
            let name = name.ok_or_else(|| "Missing required <name>".to_string())?;
            Ok(Action::Run(Command::SwarmKill {
                swarm,
                name,
                as_member,
                json,
            }))
        }
        "channel" => {
            if rest.is_empty() {
                return Err("Missing channel subcommand (create|list|subscribe|unsubscribe|archive)".to_string());
            }
            let op = rest[0].clone();
            let ch_rest = &rest[1..];
            let mut swarm = env_swarm;
            let mut channel = None;
            let mut topic = String::new();
            let mut member = None;
            let mut as_member = default_swarm_member();
            let mut json = false;
            let mut i = 0;
            while i < ch_rest.len() {
                let (flag, inline) = split_flag(&ch_rest[i]);
                match flag {
                    "--clank" | "--swarm" => swarm = Some(next_flag_value(ch_rest, &mut i, "--clank", inline)?),
                    "--topic" => topic = next_flag_value(ch_rest, &mut i, "--topic", inline)?,
                    "--as" => as_member = next_flag_value(ch_rest, &mut i, "--as", inline)?,
                    "--json" if inline.is_none() => json = true,
                    other if other.starts_with('-') => {
                        return Err(format!("Unknown option `{other}` for `clankers clank channel`."));
                    }
                    _ if channel.is_none() => channel = Some(ch_rest[i].clone()),
                    _ if member.is_none() => member = Some(ch_rest[i].clone()),
                    other => return Err(format!("Unexpected argument `{other}` for `clankers clank channel`.")),
                }
                i += 1;
            }
            Ok(Action::Run(Command::SwarmChannel {
                swarm,
                op,
                channel,
                topic,
                member,
                as_member,
                json,
            }))
        }
        "overview" | "graph" | "snapshot" | "stop" => {
            let mut swarm = env_swarm;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--clank" | "--swarm" => swarm = Some(next_flag_value(rest, &mut i, "--clank", inline)?),
                    "--json" if inline.is_none() => json = true,
                    other => return Err(format!("Unknown option `{other}` for `clankers clank {sub}`.")),
                }
                i += 1;
            }
            Ok(Action::Run(match sub {
                "overview" => Command::SwarmOverview { swarm, json },
                "graph" => Command::SwarmGraph { swarm, json },
                "snapshot" => Command::SwarmSnapshot { swarm, json },
                "stop" => Command::SwarmStop { swarm, json },
                _ => unreachable!(),
            }))
        }
        other => Err(format!(
            "Unknown swarm subcommand `{other}`. Run `clankers clank --help`."
        )),
    }
}

fn parse_positive_usize(raw: &str, flag: &str) -> Result<usize, String> {
    let parsed = raw
        .parse::<usize>()
        .map_err(|_| format!("Invalid {flag} `{raw}`: expected positive integer"))?;
    if parsed == 0 {
        return Err(format!("Invalid {flag} `0`: expected positive integer"));
    }
    Ok(parsed)
}

fn parse_positive_u64(raw: &str, flag: &str) -> Result<u64, String> {
    let parsed = raw
        .parse::<u64>()
        .map_err(|_| format!("Invalid {flag} `{raw}`: expected positive integer"))?;
    if parsed == 0 {
        return Err(format!("Invalid {flag} `0`: expected positive integer"));
    }
    Ok(parsed)
}

fn parse_positive_u16(raw: &str, flag: &str) -> Result<u16, String> {
    let parsed = raw
        .parse::<u16>()
        .map_err(|_| format!("Invalid {flag} `{raw}`: expected positive integer (1..=65535)"))?;
    if parsed == 0 {
        return Err(format!("Invalid {flag} `0`: expected positive integer"));
    }
    Ok(parsed)
}

fn parse_non_negative_i64(raw: &str, flag: &str) -> Result<i64, String> {
    let parsed = raw
        .parse::<i64>()
        .map_err(|_| format!("Invalid {flag} `{raw}`: expected non-negative integer"))?;
    if parsed < 0 {
        return Err(format!("Invalid {flag} `{raw}`: expected non-negative integer"));
    }
    Ok(parsed)
}

fn parse_trigger(args: &[String]) -> Result<Action, String> {
    if args.is_empty() || has_help_flag(args) || args[0] == "help" {
        return Ok(Action::Help(TRIGGER_HELP));
    }
    let mut persona: Option<String> = None;
    let mut event: Option<String> = None;
    let mut source: Option<String> = None;
    let mut payload_json: Option<String> = None;
    let mut payload_file: Option<String> = None;
    let mut dedupe_key: Option<String> = None;
    let mut json = false;
    let mut after_dd = false;
    let mut i = 0;

    while i < args.len() {
        let arg = &args[i];
        if !after_dd && arg == "--" {
            after_dd = true;
            i += 1;
            continue;
        }
        if !after_dd && arg.starts_with('-') {
            let (flag, inline) = split_flag(arg);
            match flag {
                "--persona" => {
                    persona = Some(next_flag_value(args, &mut i, "--persona", inline)?);
                }
                "--event" | "-e" => {
                    event = Some(next_flag_value(args, &mut i, "--event", inline)?);
                }
                "--source" => {
                    source = Some(next_flag_value(args, &mut i, "--source", inline)?);
                }
                "--payload-json" => {
                    payload_json = Some(next_flag_value(args, &mut i, "--payload-json", inline)?);
                }
                "--payload-file" => {
                    payload_file = Some(next_flag_value(args, &mut i, "--payload-file", inline)?);
                }
                "--dedupe-key" => {
                    dedupe_key = Some(next_flag_value(args, &mut i, "--dedupe-key", inline)?);
                }
                "--json" if inline.is_none() => json = true,
                other => {
                    return Err(format!(
                        "Unknown option `{other}` for `clankers trigger`. Run `clankers trigger --help`."
                    ));
                }
            }
        } else if persona.is_none() {
            persona = Some(arg.clone());
        } else {
            return Err(format!(
                "Unexpected positional argument `{arg}` for `clankers trigger`."
            ));
        }
        i += 1;
    }

    if payload_json.is_some() && payload_file.is_some() {
        return Err("Cannot specify both --payload-json and --payload-file.".to_string());
    }
    let event = event
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            "Missing required --event <text>. Usage: clankers trigger [<persona>|self] --event <text>"
                .to_string()
        })?;

    Ok(Action::Run(Command::Trigger {
        persona,
        event,
        source,
        payload_json,
        payload_file,
        dedupe_key,
        json,
    }))
}

fn parse_team(args: &[String]) -> Result<Action, String> {
    if args.is_empty() || is_help_flag(&args[0]) || args[0] == "help" {
        return Ok(Action::Help(TEAM_HELP));
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    match sub {
        "trigger" => parse_trigger(rest),
        "status" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(TEAM_HELP));
            }
            let mut json = false;
            for arg in rest {
                if arg == "--json" {
                    json = true;
                } else {
                    return Err(format!("Unexpected argument `{arg}` for `clankers team status`."));
                }
            }
            Ok(Action::Run(Command::TeamStatus { json }))
        }
        "personas" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(TEAM_HELP));
            }
            let mut json = false;
            for arg in rest {
                if arg == "--json" {
                    json = true;
                } else {
                    return Err(format!("Unexpected argument `{arg}` for `clankers team personas`."));
                }
            }
            Ok(Action::Run(Command::TeamPersonas { json }))
        }
        "messages" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(TEAM_HELP));
            }
            let mut persona: Option<String> = None;
            let mut limit: usize = 20;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--persona" => {
                        persona = Some(next_flag_value(rest, &mut i, "--persona", inline)?);
                    }
                    "--limit" | "-n" => {
                        let v = next_flag_value(rest, &mut i, "--limit", inline)?;
                        limit = parse_positive_usize(&v, "--limit")?;
                    }
                    "--json" if inline.is_none() => json = true,
                    other => {
                        return Err(format!(
                            "Unknown option `{other}` for `clankers team messages`."
                        ));
                    }
                }
                i += 1;
            }
            Ok(Action::Run(Command::TeamMessages {
                persona,
                limit,
                json,
            }))
        }
        "triggers" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(TEAM_HELP));
            }
            let mut persona: Option<String> = None;
            let mut limit: usize = 20;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--persona" => {
                            persona = Some(next_flag_value(rest, &mut i, "--persona", inline)?);
                        }
                        "--limit" | "-n" => {
                            let v = next_flag_value(rest, &mut i, "--limit", inline)?;
                            limit = parse_positive_usize(&v, "--limit")?;
                        }
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers team triggers`."
                            ));
                        }
                    }
                } else if persona.is_none() {
                    persona = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers team triggers`."
                    ));
                }
                i += 1;
            }
            Ok(Action::Run(Command::TeamTriggers {
                persona,
                limit,
                json,
            }))
        }
        "post" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(TEAM_POST_HELP));
            }
            let mut persona: Option<String> = None;
            let mut text: Option<String> = None;
            let mut text_file: Option<String> = None;
            let mut card_json: Option<String> = None;
            let mut card_file: Option<String> = None;
            let mut card_ref: Option<String> = None;
            let mut card_title: Option<String> = None;
            let mut card_summary: Option<String> = None;
            let mut card_prompt: Option<String> = None;
            let mut card_prompt_file: Option<String> = None;
            let mut card_kind: Option<String> = None;
            let mut card_tags: Vec<String> = Vec::new();
            let mut card_action: Option<String> = None;
            let mut card_label: Option<String> = None;
            let mut card_project: Option<String> = None;
            let mut card_branch: Option<String> = None;
            let mut card_use_worktree: Option<bool> = None;
            let mut card_agent: Option<String> = None;
            let mut card_model: Option<String> = None;
            let mut card_url: Option<String> = None;
            let mut card_chat: Option<String> = None;
            let mut reply_to: Option<String> = None;
            let mut json = false;
            let mut i = 0;

            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--persona" => {
                        persona = Some(next_flag_value(rest, &mut i, "--persona", inline)?);
                    }
                    "--text" => {
                        text = Some(next_flag_value(rest, &mut i, "--text", inline)?);
                    }
                    "--text-file" => {
                        text_file = Some(next_flag_value(rest, &mut i, "--text-file", inline)?);
                    }
                    "--card-json" => {
                        card_json = Some(next_flag_value(rest, &mut i, "--card-json", inline)?);
                    }
                    "--card-file" => {
                        card_file = Some(next_flag_value(rest, &mut i, "--card-file", inline)?);
                    }
                    "--ref" => {
                        card_ref = Some(next_flag_value(rest, &mut i, "--ref", inline)?);
                    }
                    "--title" => {
                        card_title = Some(next_flag_value(rest, &mut i, "--title", inline)?);
                    }
                    "--summary" => {
                        card_summary = Some(next_flag_value(rest, &mut i, "--summary", inline)?);
                    }
                    "--prompt" => {
                        card_prompt = Some(next_flag_value(rest, &mut i, "--prompt", inline)?);
                    }
                    "--prompt-file" => {
                        card_prompt_file =
                            Some(next_flag_value(rest, &mut i, "--prompt-file", inline)?);
                    }
                    "--kind" => {
                        let k = next_flag_value(rest, &mut i, "--kind", inline)?;
                        if !matches!(k.as_str(), "chat" | "linear" | "pr" | "qa") {
                            return Err(format!(
                                "Invalid --kind `{k}` (expected chat|linear|pr|qa)."
                            ));
                        }
                        card_kind = Some(k);
                    }
                    "--tag" => {
                        card_tags.push(next_flag_value(rest, &mut i, "--tag", inline)?);
                    }
                    "--action" => {
                        let a = next_flag_value(rest, &mut i, "--action", inline)?;
                        if !matches!(
                            a.as_str(),
                            "start_chat" | "open_chat" | "open_url" | "confirm"
                        ) {
                            return Err(format!(
                                "Invalid --action `{a}` (expected start_chat|open_chat|open_url|confirm)."
                            ));
                        }
                        card_action = Some(a);
                    }
                    "--label" => {
                        card_label = Some(next_flag_value(rest, &mut i, "--label", inline)?);
                    }
                    "--project" => {
                        card_project = Some(next_flag_value(rest, &mut i, "--project", inline)?);
                    }
                    "--branch" => {
                        card_branch = Some(next_flag_value(rest, &mut i, "--branch", inline)?);
                    }
                    "--worktree" if inline.is_none() => {
                        if card_use_worktree == Some(false) {
                            return Err("Cannot specify both --worktree and --no-worktree.".into());
                        }
                        card_use_worktree = Some(true);
                    }
                    "--no-worktree" if inline.is_none() => {
                        if card_use_worktree == Some(true) {
                            return Err("Cannot specify both --worktree and --no-worktree.".into());
                        }
                        card_use_worktree = Some(false);
                    }
                    "--agent" => {
                        card_agent = Some(next_flag_value(rest, &mut i, "--agent", inline)?);
                    }
                    "--model" => {
                        card_model = Some(next_flag_value(rest, &mut i, "--model", inline)?);
                    }
                    "--url" => {
                        card_url = Some(next_flag_value(rest, &mut i, "--url", inline)?);
                    }
                    "--chat" => {
                        card_chat = Some(next_flag_value(rest, &mut i, "--chat", inline)?);
                    }
                    "--reply-to" => {
                        reply_to = Some(next_flag_value(rest, &mut i, "--reply-to", inline)?);
                    }
                    "--json" if inline.is_none() => json = true,
                    other => {
                        return Err(format!(
                            "Unknown option `{other}` for `clankers team post`. Run `clankers team post --help`."
                        ));
                    }
                }
                i += 1;
            }

            if text.is_some() && text_file.is_some() {
                return Err("Cannot specify both --text and --text-file.".into());
            }
            if card_json.is_some() && card_file.is_some() {
                return Err("Cannot specify both --card-json and --card-file.".into());
            }
            if card_prompt.is_some() && card_prompt_file.is_some() {
                return Err("Cannot specify both --prompt and --prompt-file.".into());
            }

            let has_shorthand = card_ref.is_some()
                || card_title.is_some()
                || card_summary.is_some()
                || card_prompt.is_some()
                || card_prompt_file.is_some()
                || card_kind.is_some()
                || !card_tags.is_empty()
                || card_action.is_some()
                || card_label.is_some()
                || card_project.is_some()
                || card_branch.is_some()
                || card_use_worktree.is_some()
                || card_agent.is_some()
                || card_model.is_some()
                || card_url.is_some()
                || card_chat.is_some();

            if (card_json.is_some() || card_file.is_some()) && has_shorthand {
                return Err(
                    "Cannot combine --card-json/--card-file with card shorthand flags (--ref, --title, etc.)."
                        .into(),
                );
            }
            if has_shorthand && card_ref.as_deref().map(str::trim).unwrap_or("").is_empty() {
                return Err("Card shorthand flags require --ref <code>.".into());
            }
            if card_ref.is_some()
                && card_title.as_deref().map(str::trim).unwrap_or("").is_empty()
            {
                return Err("Card shorthand (--ref) requires --title <t>.".into());
            }
            let has_card = card_json.is_some() || card_file.is_some() || card_ref.is_some();
            if text.is_none() && text_file.is_none() && !has_card {
                return Err(
                    "Either --text/--text-file or an action card (--ref/--card-json/--card-file) is required."
                        .into(),
                );
            }

            Ok(Action::Run(Command::TeamPost {
                persona,
                text,
                text_file,
                card_json,
                card_file,
                card_ref,
                card_title,
                card_summary,
                card_prompt,
                card_prompt_file,
                card_kind,
                card_tags,
                card_action,
                card_label,
                card_project,
                card_branch,
                card_use_worktree,
                card_agent,
                card_model,
                card_url,
                card_chat,
                reply_to,
                json,
            }))
        }
        "card-status" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(TEAM_HELP));
            }
            let mut card_id: Option<String> = None;
            let mut status: Option<String> = None;
            let mut chat_id: Option<String> = None;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--chat" => {
                            chat_id = Some(next_flag_value(rest, &mut i, "--chat", inline)?);
                        }
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers team card-status`."
                            ));
                        }
                    }
                } else if card_id.is_none() {
                    card_id = Some(arg.clone());
                } else if status.is_none() {
                    status = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers team card-status`."
                    ));
                }
                i += 1;
            }
            let card_id = card_id
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Missing required <card-id>. Usage: clankers team card-status <card-id> <pending|started|dismissed|approved> [--chat <id>]"
                        .to_string()
                })?;
            let status = status
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Missing required <status> (pending|started|dismissed|approved).".to_string()
                })?;
            if !matches!(
                status.as_str(),
                "pending" | "started" | "dismissed" | "approved"
            ) {
                return Err(format!(
                    "Invalid card status `{status}` (expected pending|started|dismissed|approved)."
                ));
            }
            Ok(Action::Run(Command::TeamCardStatus {
                card_id,
                status,
                chat_id,
                json,
            }))
        }
        "run" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(TEAM_HELP));
            }
            let mut persona: Option<String> = None;
            let mut all = false;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--all" if inline.is_none() => all = true,
                        "--persona" => {
                            persona = Some(next_flag_value(rest, &mut i, "--persona", inline)?);
                        }
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers team run`."
                            ));
                        }
                    }
                } else if persona.is_none() {
                    persona = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers team run`."
                    ));
                }
                i += 1;
            }
            if all && persona.is_some() {
                return Err("Cannot specify both --all and a persona ID.".into());
            }
            Ok(Action::Run(Command::TeamRun { persona, all, json }))
        }
        "stop" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(TEAM_HELP));
            }
            let mut persona: Option<String> = None;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--persona" => {
                            persona = Some(next_flag_value(rest, &mut i, "--persona", inline)?);
                        }
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers team stop`."
                            ));
                        }
                    }
                } else if persona.is_none() {
                    persona = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers team stop`."
                    ));
                }
                i += 1;
            }
            let persona = persona
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Missing required <persona>. Usage: clankers team stop <persona> [--json]"
                        .to_string()
                })?;
            Ok(Action::Run(Command::TeamStop { persona, json }))
        }
        "persona" => parse_team_persona(rest),
        "outcomes" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(TEAM_HELP));
            }
            let mut chat: Option<String> = None;
            let mut title: Option<String> = None;
            let mut status: Option<String> = None;
            let mut summary: Option<String> = None;
            let mut card: Option<String> = None;
            let mut project_name: Option<String> = None;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--chat" => chat = Some(next_flag_value(rest, &mut i, "--chat", inline)?),
                    "--title" => title = Some(next_flag_value(rest, &mut i, "--title", inline)?),
                    "--status" => {
                        let s = next_flag_value(rest, &mut i, "--status", inline)?;
                        if !matches!(s.as_str(), "started" | "active" | "completed" | "blocked") {
                            return Err(format!(
                                "Invalid --status `{s}` (expected started|active|completed|blocked)."
                            ));
                        }
                        status = Some(s);
                    }
                    "--summary" => {
                        summary = Some(next_flag_value(rest, &mut i, "--summary", inline)?);
                    }
                    "--card" => card = Some(next_flag_value(rest, &mut i, "--card", inline)?),
                    "--project-name" => {
                        project_name =
                            Some(next_flag_value(rest, &mut i, "--project-name", inline)?);
                    }
                    "--json" if inline.is_none() => json = true,
                    other => {
                        return Err(format!(
                            "Unknown option `{other}` for `clankers team outcomes`."
                        ));
                    }
                }
                i += 1;
            }
            let chat = chat
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Missing required --chat <id> for `clankers team outcomes`.".to_string())?;
            let title = title
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Missing required --title <t> for `clankers team outcomes`.".to_string())?;
            let status = status.ok_or_else(|| {
                "Missing required --status <started|active|completed|blocked> for `clankers team outcomes`."
                    .to_string()
            })?;
            Ok(Action::Run(Command::TeamOutcomes {
                chat,
                title,
                status,
                summary,
                card,
                project_name,
                json,
            }))
        }
        other => Err(format!(
            "Unknown team subcommand `{other}`. Run `clankers team --help`."
        )),
    }
}

fn parse_team_persona(args: &[String]) -> Result<Action, String> {
    if args.is_empty() || is_help_flag(&args[0]) || args[0] == "help" {
        return Ok(Action::Help(TEAM_PERSONA_HELP));
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    match sub {
        "create" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(TEAM_PERSONA_HELP));
            }
            let mut name: Option<String> = None;
            let mut role: Option<String> = None;
            let mut prompt: Option<String> = None;
            let mut prompt_file: Option<String> = None;
            let mut schedule: Option<i64> = None;
            let mut runtime: Option<String> = None;
            let mut agent: Option<String> = None;
            let mut model: Option<String> = None;
            let mut initials: Option<String> = None;
            let mut accent: Option<String> = None;
            let mut enabled: Option<bool> = None;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--name" => name = Some(next_flag_value(rest, &mut i, "--name", inline)?),
                    "--role" => role = Some(next_flag_value(rest, &mut i, "--role", inline)?),
                    "--prompt" => prompt = Some(next_flag_value(rest, &mut i, "--prompt", inline)?),
                    "--prompt-file" => {
                        prompt_file =
                            Some(next_flag_value(rest, &mut i, "--prompt-file", inline)?);
                    }
                    "--schedule" => {
                        let v = next_flag_value(rest, &mut i, "--schedule", inline)?;
                        schedule = Some(parse_non_negative_i64(&v, "--schedule")?);
                    }
                    "--runtime" => {
                        let r = next_flag_value(rest, &mut i, "--runtime", inline)?
                            .to_ascii_lowercase();
                        if !matches!(r.as_str(), "llm" | "acp" | "cursor") {
                            return Err(format!(
                                "Invalid --runtime `{r}` (expected llm|acp|cursor)."
                            ));
                        }
                        runtime = Some(r);
                    }
                    "--agent" => agent = Some(next_flag_value(rest, &mut i, "--agent", inline)?),
                    "--model" => model = Some(next_flag_value(rest, &mut i, "--model", inline)?),
                    "--initials" => {
                        initials = Some(next_flag_value(rest, &mut i, "--initials", inline)?);
                    }
                    "--accent" => accent = Some(next_flag_value(rest, &mut i, "--accent", inline)?),
                    "--enabled" if inline.is_none() => {
                        if enabled == Some(false) {
                            return Err("Cannot specify both --enabled and --disabled.".into());
                        }
                        enabled = Some(true);
                    }
                    "--disabled" if inline.is_none() => {
                        if enabled == Some(true) {
                            return Err("Cannot specify both --enabled and --disabled.".into());
                        }
                        enabled = Some(false);
                    }
                    "--json" if inline.is_none() => json = true,
                    other => {
                        return Err(format!(
                            "Unknown option `{other}` for `clankers team persona create`."
                        ));
                    }
                }
                i += 1;
            }
            if prompt.is_some() && prompt_file.is_some() {
                return Err("Cannot specify both --prompt and --prompt-file.".into());
            }
            let name = name
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Missing required --name <n> for `clankers team persona create`.".to_string())?;
            let role = role
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Missing required --role <r> for `clankers team persona create`.".to_string())?;
            Ok(Action::Run(Command::TeamPersonaCreate {
                name,
                role,
                prompt,
                prompt_file,
                schedule,
                runtime,
                agent,
                model,
                initials,
                accent,
                enabled,
                json,
            }))
        }
        "update" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(TEAM_PERSONA_HELP));
            }
            let mut id: Option<String> = None;
            let mut name: Option<String> = None;
            let mut role: Option<String> = None;
            let mut prompt: Option<String> = None;
            let mut prompt_file: Option<String> = None;
            let mut schedule: Option<i64> = None;
            let mut runtime: Option<String> = None;
            let mut agent: Option<String> = None;
            let mut model: Option<String> = None;
            let mut enabled: Option<bool> = None;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--name" => name = Some(next_flag_value(rest, &mut i, "--name", inline)?),
                        "--role" => role = Some(next_flag_value(rest, &mut i, "--role", inline)?),
                        "--prompt" => {
                            prompt = Some(next_flag_value(rest, &mut i, "--prompt", inline)?);
                        }
                        "--prompt-file" => {
                            prompt_file =
                                Some(next_flag_value(rest, &mut i, "--prompt-file", inline)?);
                        }
                        "--schedule" => {
                            let v = next_flag_value(rest, &mut i, "--schedule", inline)?;
                            schedule = Some(parse_non_negative_i64(&v, "--schedule")?);
                        }
                        "--runtime" => {
                            let r = next_flag_value(rest, &mut i, "--runtime", inline)?
                                .to_ascii_lowercase();
                            if !matches!(r.as_str(), "llm" | "acp" | "cursor") {
                                return Err(format!(
                                    "Invalid --runtime `{r}` (expected llm|acp|cursor)."
                                ));
                            }
                            runtime = Some(r);
                        }
                        "--agent" => {
                            agent = Some(next_flag_value(rest, &mut i, "--agent", inline)?);
                        }
                        "--model" => {
                            model = Some(next_flag_value(rest, &mut i, "--model", inline)?);
                        }
                        "--enabled" if inline.is_none() => {
                            if enabled == Some(false) {
                                return Err("Cannot specify both --enabled and --disabled.".into());
                            }
                            enabled = Some(true);
                        }
                        "--disabled" if inline.is_none() => {
                            if enabled == Some(true) {
                                return Err("Cannot specify both --enabled and --disabled.".into());
                            }
                            enabled = Some(false);
                        }
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers team persona update`."
                            ));
                        }
                    }
                } else if id.is_none() {
                    id = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers team persona update`."
                    ));
                }
                i += 1;
            }
            if prompt.is_some() && prompt_file.is_some() {
                return Err("Cannot specify both --prompt and --prompt-file.".into());
            }
            let id = id
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Missing required <id>. Usage: clankers team persona update <id> [options]"
                        .to_string()
                })?;
            let has_any = name.is_some()
                || role.is_some()
                || prompt.is_some()
                || prompt_file.is_some()
                || schedule.is_some()
                || runtime.is_some()
                || agent.is_some()
                || model.is_some()
                || enabled.is_some();
            if !has_any {
                return Err(
                    "At least one field to update is required for `clankers team persona update`."
                        .into(),
                );
            }
            Ok(Action::Run(Command::TeamPersonaUpdate {
                id,
                name,
                role,
                prompt,
                prompt_file,
                schedule,
                runtime,
                agent,
                model,
                enabled,
                json,
            }))
        }
        "delete" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(TEAM_PERSONA_HELP));
            }
            let mut id: Option<String> = None;
            let mut json = false;
            let mut after_dd = false;
            for arg in rest {
                if !after_dd && arg == "--" {
                    after_dd = true;
                    continue;
                }
                if !after_dd && arg == "--json" {
                    json = true;
                } else if !after_dd && arg.starts_with('-') {
                    return Err(format!(
                        "Unknown option `{arg}` for `clankers team persona delete`."
                    ));
                } else if id.is_none() {
                    id = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers team persona delete`."
                    ));
                }
            }
            let id = id
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Missing required <id>. Usage: clankers team persona delete <id> [--json]"
                        .to_string()
                })?;
            Ok(Action::Run(Command::TeamPersonaDelete { id, json }))
        }
        other => Err(format!(
            "Unknown team persona subcommand `{other}`. Expected create|update|delete."
        )),
    }
}

fn parse_chats(args: &[String]) -> Result<Action, String> {
    if args.is_empty() || is_help_flag(&args[0]) || args[0] == "help" {
        return Ok(Action::Help(CHATS_HELP));
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    match sub {
        "list" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(CHATS_HELP));
            }
            let mut project: Option<String> = None;
            let mut inbox = false;
            let mut archived = false;
            let mut limit: usize = 30;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--project" => {
                        project = Some(next_flag_value(rest, &mut i, "--project", inline)?);
                    }
                    "--inbox" if inline.is_none() => inbox = true,
                    "--archived" if inline.is_none() => archived = true,
                    "--limit" | "-n" => {
                        let v = next_flag_value(rest, &mut i, "--limit", inline)?;
                        limit = parse_positive_usize(&v, "--limit")?;
                    }
                    "--json" if inline.is_none() => json = true,
                    other => {
                        return Err(format!(
                            "Unknown option `{other}` for `clankers chats list`."
                        ));
                    }
                }
                i += 1;
            }
            Ok(Action::Run(Command::ChatsList {
                project,
                inbox,
                archived,
                limit,
                json,
            }))
        }
        "get" | "diff" | "stop" | "delete" | "context-reset" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(CHATS_HELP));
            }
            let mut chat_id: Option<String> = None;
            let mut json = false;
            let mut after_dd = false;
            for arg in rest {
                if !after_dd && arg == "--" {
                    after_dd = true;
                    continue;
                }
                if !after_dd && arg == "--json" {
                    json = true;
                } else if !after_dd && arg.starts_with('-') {
                    return Err(format!(
                        "Unknown option `{arg}` for `clankers chats {sub}`."
                    ));
                } else if chat_id.is_none() {
                    chat_id = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers chats {sub}`."
                    ));
                }
            }
            let chat_id = chat_id
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    format!("Missing required <chat-id>. Usage: clankers chats {sub} <chat-id> [--json]")
                })?;
            Ok(Action::Run(match sub {
                "get" => Command::ChatsGet { chat_id, json },
                "diff" => Command::ChatsDiff { chat_id, json },
                "stop" => Command::ChatsStop { chat_id, json },
                "delete" => Command::ChatsDelete { chat_id, json },
                "context-reset" => Command::ChatsContextReset { chat_id, json },
                _ => unreachable!(),
            }))
        }
        "git-status" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(CHATS_HELP));
            }
            let mut json = false;
            for arg in rest {
                if arg == "--json" {
                    json = true;
                } else {
                    return Err(format!(
                        "Unexpected argument `{arg}` for `clankers chats git-status`."
                    ));
                }
            }
            Ok(Action::Run(Command::ChatsGitStatus { json }))
        }
        "update" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(CHATS_HELP));
            }
            let mut chat_id: Option<String> = None;
            let mut title: Option<String> = None;
            let mut pinned: Option<bool> = None;
            let mut archived: Option<bool> = None;
            let mut model: Option<String> = None;
            let mut agent: Option<String> = None;
            let mut branch: Option<String> = None;
            let mut inbox_state: Option<Option<String>> = None;
            let mut inbox_badge: Option<String> = None;
            let mut inbox_summary: Option<String> = None;
            let mut draft_prompt: Option<String> = None;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--title" => {
                            title = Some(next_flag_value(rest, &mut i, "--title", inline)?);
                        }
                        "--pin" if inline.is_none() => {
                            if pinned == Some(false) {
                                return Err("Cannot specify both --pin and --unpin.".into());
                            }
                            pinned = Some(true);
                        }
                        "--unpin" if inline.is_none() => {
                            if pinned == Some(true) {
                                return Err("Cannot specify both --pin and --unpin.".into());
                            }
                            pinned = Some(false);
                        }
                        "--archive" if inline.is_none() => {
                            if archived == Some(false) {
                                return Err("Cannot specify both --archive and --unarchive.".into());
                            }
                            archived = Some(true);
                        }
                        "--unarchive" if inline.is_none() => {
                            if archived == Some(true) {
                                return Err("Cannot specify both --archive and --unarchive.".into());
                            }
                            archived = Some(false);
                        }
                        "--model" => {
                            model = Some(next_flag_value(rest, &mut i, "--model", inline)?);
                        }
                        "--agent" => {
                            agent = Some(next_flag_value(rest, &mut i, "--agent", inline)?);
                        }
                        "--branch" => {
                            branch = Some(next_flag_value(rest, &mut i, "--branch", inline)?);
                        }
                        "--inbox-state" => {
                            let raw = next_flag_value(rest, &mut i, "--inbox-state", inline)?
                                .to_ascii_lowercase();
                            match raw.as_str() {
                                "pending" | "accepted" | "dismissed" => {
                                    inbox_state = Some(Some(raw));
                                }
                                "none" => {
                                    inbox_state = Some(None);
                                }
                                _ => {
                                    return Err(format!(
                                        "Invalid --inbox-state `{raw}` (expected pending|accepted|dismissed|none)."
                                    ));
                                }
                            }
                        }
                        "--inbox-badge" => {
                            inbox_badge =
                                Some(next_flag_value(rest, &mut i, "--inbox-badge", inline)?);
                        }
                        "--inbox-summary" => {
                            inbox_summary =
                                Some(next_flag_value(rest, &mut i, "--inbox-summary", inline)?);
                        }
                        "--draft-prompt" => {
                            draft_prompt =
                                Some(next_flag_value(rest, &mut i, "--draft-prompt", inline)?);
                        }
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers chats update`."
                            ));
                        }
                    }
                } else if chat_id.is_none() {
                    chat_id = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers chats update`."
                    ));
                }
                i += 1;
            }
            let chat_id = chat_id
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Missing required <chat-id>. Usage: clankers chats update <chat-id> [options]"
                        .to_string()
                })?;
            let has_any = title.is_some()
                || pinned.is_some()
                || archived.is_some()
                || model.is_some()
                || agent.is_some()
                || branch.is_some()
                || inbox_state.is_some()
                || inbox_badge.is_some()
                || inbox_summary.is_some()
                || draft_prompt.is_some();
            if !has_any {
                return Err(
                    "At least one field to update is required for `clankers chats update`.".into(),
                );
            }
            Ok(Action::Run(Command::ChatsUpdate {
                chat_id,
                title,
                pinned,
                archived,
                model,
                agent,
                branch,
                inbox_state,
                inbox_badge,
                inbox_summary,
                draft_prompt,
                json,
            }))
        }
        "handoff" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(CHATS_HELP));
            }
            let mut chat_id: Option<String> = None;
            let mut preview = false;
            let mut title: Option<String> = None;
            let mut model: Option<String> = None;
            let mut agent: Option<String> = None;
            let mut project: Option<String> = None;
            let mut branch: Option<String> = None;
            let mut worktree = false;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--preview" if inline.is_none() => preview = true,
                        "--title" => {
                            title = Some(next_flag_value(rest, &mut i, "--title", inline)?);
                        }
                        "--model" => {
                            model = Some(next_flag_value(rest, &mut i, "--model", inline)?);
                        }
                        "--agent" => {
                            agent = Some(next_flag_value(rest, &mut i, "--agent", inline)?);
                        }
                        "--project" => {
                            project = Some(next_flag_value(rest, &mut i, "--project", inline)?);
                        }
                        "--branch" => {
                            branch = Some(next_flag_value(rest, &mut i, "--branch", inline)?);
                        }
                        "--worktree" if inline.is_none() => worktree = true,
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers chats handoff`."
                            ));
                        }
                    }
                } else if chat_id.is_none() {
                    chat_id = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers chats handoff`."
                    ));
                }
                i += 1;
            }
            let chat_id = chat_id
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Missing required <chat-id>. Usage: clankers chats handoff <chat-id> [--preview] [options]"
                        .to_string()
                })?;
            Ok(Action::Run(Command::ChatsHandoff {
                chat_id,
                preview,
                title,
                model,
                agent,
                project,
                branch,
                worktree,
                json,
            }))
        }
        "guide" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(CHATS_HELP));
            }
            let mut chat_id: Option<String> = None;
            let mut generate = false;
            let mut json = false;
            let mut after_dd = false;
            for arg in rest {
                if !after_dd && arg == "--" {
                    after_dd = true;
                    continue;
                }
                if !after_dd && arg == "--generate" {
                    generate = true;
                } else if !after_dd && arg == "--json" {
                    json = true;
                } else if !after_dd && arg.starts_with('-') {
                    return Err(format!(
                        "Unknown option `{arg}` for `clankers chats guide`."
                    ));
                } else if chat_id.is_none() {
                    chat_id = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers chats guide`."
                    ));
                }
            }
            let chat_id = chat_id
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Missing required <chat-id>. Usage: clankers chats guide <chat-id> [--generate] [--json]"
                        .to_string()
                })?;
            Ok(Action::Run(Command::ChatsGuide {
                chat_id,
                generate,
                json,
            }))
        }
        "files" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(CHATS_HELP));
            }
            let mut chat_id: Option<String> = None;
            let mut read: Option<String> = None;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--read" => {
                            read = Some(next_flag_value(rest, &mut i, "--read", inline)?);
                        }
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers chats files`."
                            ));
                        }
                    }
                } else if chat_id.is_none() {
                    chat_id = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers chats files`."
                    ));
                }
                i += 1;
            }
            let chat_id = chat_id
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Missing required <chat-id>. Usage: clankers chats files <chat-id> [--read <path>] [--json]"
                        .to_string()
                })?;
            if let Some(ref p) = read {
                if p.trim().is_empty() {
                    return Err("--read requires a non-empty path.".into());
                }
            }
            Ok(Action::Run(Command::ChatsFiles {
                chat_id,
                read,
                json,
            }))
        }
        "doc-comments" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(CHATS_HELP));
            }
            let mut chat_id: Option<String> = None;
            let mut add = false;
            let mut path: Option<String> = None;
            let mut quote: Option<String> = None;
            let mut comment: Option<String> = None;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--add" if inline.is_none() => add = true,
                        "--path" => {
                            path = Some(next_flag_value(rest, &mut i, "--path", inline)?);
                        }
                        "--quote" => {
                            quote = Some(next_flag_value(rest, &mut i, "--quote", inline)?);
                        }
                        "--comment" => {
                            comment = Some(next_flag_value(rest, &mut i, "--comment", inline)?);
                        }
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers chats doc-comments`."
                            ));
                        }
                    }
                } else if chat_id.is_none() {
                    chat_id = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers chats doc-comments`."
                    ));
                }
                i += 1;
            }
            let chat_id = chat_id
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Missing required <chat-id>. Usage: clankers chats doc-comments <chat-id> [--add --path <p> --quote <q> --comment <c>] [--json]"
                        .to_string()
                })?;
            if add {
                if path.as_deref().map(str::trim).unwrap_or("").is_empty() {
                    return Err("--add requires --path <p>.".into());
                }
                if comment.as_deref().map(str::trim).unwrap_or("").is_empty() {
                    return Err("--add requires --comment <c>.".into());
                }
            } else if quote.is_some() || comment.is_some() {
                return Err("--quote and --comment require --add.".into());
            }
            Ok(Action::Run(Command::ChatsDocComments {
                chat_id,
                add,
                path,
                quote,
                comment,
                json,
            }))
        }
        "messages" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(CHATS_HELP));
            }
            let mut chat_id: Option<String> = None;
            let mut limit: usize = 20;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--limit" | "-n" => {
                            let v = next_flag_value(rest, &mut i, "--limit", inline)?;
                            limit = parse_positive_usize(&v, "--limit")?;
                        }
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers chats messages`."
                            ));
                        }
                    }
                } else if chat_id.is_none() {
                    chat_id = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers chats messages`."
                    ));
                }
                i += 1;
            }
            let chat_id = chat_id
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Missing required <chat-id>. Usage: clankers chats messages <chat-id> [--limit 20] [--json]"
                        .to_string()
                })?;
            Ok(Action::Run(Command::ChatsMessages {
                chat_id,
                limit,
                json,
            }))
        }
        "create" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(CHATS_HELP));
            }
            let mut title: Option<String> = None;
            let mut project: Option<String> = None;
            let mut branch: Option<String> = None;
            let mut worktree = false;
            let mut agent: Option<String> = None;
            let mut model: Option<String> = None;
            let mut inbox = false;
            let mut inbox_badge: Option<String> = None;
            let mut inbox_summary: Option<String> = None;
            let mut draft_prompt: Option<String> = None;
            let mut draft_prompt_file: Option<String> = None;
            let mut prompt: Option<String> = None;
            let mut prompt_file: Option<String> = None;
            let mut context_json: Option<String> = None;
            let mut wait = false;
            let mut timeout: u64 = 600;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--title" => title = Some(next_flag_value(rest, &mut i, "--title", inline)?),
                    "--project" => {
                        project = Some(next_flag_value(rest, &mut i, "--project", inline)?);
                    }
                    "--branch" => branch = Some(next_flag_value(rest, &mut i, "--branch", inline)?),
                    "--worktree" if inline.is_none() => worktree = true,
                    "--agent" => agent = Some(next_flag_value(rest, &mut i, "--agent", inline)?),
                    "--model" => model = Some(next_flag_value(rest, &mut i, "--model", inline)?),
                    "--inbox" if inline.is_none() => inbox = true,
                    "--inbox-badge" => {
                        inbox_badge =
                            Some(next_flag_value(rest, &mut i, "--inbox-badge", inline)?);
                    }
                    "--inbox-summary" => {
                        inbox_summary =
                            Some(next_flag_value(rest, &mut i, "--inbox-summary", inline)?);
                    }
                    "--draft-prompt" => {
                        draft_prompt =
                            Some(next_flag_value(rest, &mut i, "--draft-prompt", inline)?);
                    }
                    "--draft-prompt-file" => {
                        draft_prompt_file =
                            Some(next_flag_value(rest, &mut i, "--draft-prompt-file", inline)?);
                    }
                    "--prompt" => prompt = Some(next_flag_value(rest, &mut i, "--prompt", inline)?),
                    "--prompt-file" => {
                        prompt_file = Some(next_flag_value(rest, &mut i, "--prompt-file", inline)?);
                    }
                    "--context-json" => {
                        context_json =
                            Some(next_flag_value(rest, &mut i, "--context-json", inline)?);
                    }
                    "--wait" if inline.is_none() => wait = true,
                    "--timeout" => {
                        let v = next_flag_value(rest, &mut i, "--timeout", inline)?;
                        timeout = parse_positive_u64(&v, "--timeout")?;
                    }
                    "--json" if inline.is_none() => json = true,
                    other => {
                        return Err(format!(
                            "Unknown option `{other}` for `clankers chats create`."
                        ));
                    }
                }
                i += 1;
            }
            if prompt.is_some() && prompt_file.is_some() {
                return Err("Cannot specify both --prompt and --prompt-file.".into());
            }
            if draft_prompt.is_some() && draft_prompt_file.is_some() {
                return Err("Cannot specify both --draft-prompt and --draft-prompt-file.".into());
            }
            if wait && prompt.is_none() && prompt_file.is_none() {
                return Err("--wait requires --prompt or --prompt-file.".into());
            }
            Ok(Action::Run(Command::ChatsCreate {
                title,
                project,
                branch,
                worktree,
                agent,
                model,
                inbox,
                inbox_badge,
                inbox_summary,
                draft_prompt,
                draft_prompt_file,
                prompt,
                prompt_file,
                context_json,
                wait,
                timeout,
                json,
            }))
        }
        "send" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(CHATS_HELP));
            }
            let mut chat_id: Option<String> = None;
            let mut text: Option<String> = None;
            let mut file: Option<String> = None;
            let mut model: Option<String> = None;
            let mut agent: Option<String> = None;
            let mut context_json: Option<String> = None;
            let mut wait = false;
            let mut timeout: u64 = 600;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--text" => text = Some(next_flag_value(rest, &mut i, "--text", inline)?),
                        "--file" => file = Some(next_flag_value(rest, &mut i, "--file", inline)?),
                        "--model" => {
                            model = Some(next_flag_value(rest, &mut i, "--model", inline)?);
                        }
                        "--agent" => {
                            agent = Some(next_flag_value(rest, &mut i, "--agent", inline)?);
                        }
                        "--context-json" => {
                            context_json =
                                Some(next_flag_value(rest, &mut i, "--context-json", inline)?);
                        }
                        "--wait" if inline.is_none() => wait = true,
                        "--timeout" => {
                            let v = next_flag_value(rest, &mut i, "--timeout", inline)?;
                            timeout = parse_positive_u64(&v, "--timeout")?;
                        }
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers chats send`."
                            ));
                        }
                    }
                } else if chat_id.is_none() {
                    chat_id = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers chats send`."
                    ));
                }
                i += 1;
            }
            let chat_id = chat_id
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Missing required <chat-id>. Usage: clankers chats send <chat-id> (--text <t> | --file <p|->)"
                        .to_string()
                })?;
            if text.is_some() && file.is_some() {
                return Err("Cannot specify both --text and --file.".into());
            }
            if text.is_none() && file.is_none() {
                return Err("Missing required --text <t> or --file <path|->.".into());
            }
            Ok(Action::Run(Command::ChatsSend {
                chat_id,
                text,
                file,
                model,
                agent,
                context_json,
                wait,
                timeout,
                json,
            }))
        }
        other => Err(format!(
            "Unknown chats subcommand `{other}`. Run `clankers chats --help`."
        )),
    }
}

fn parse_projects(args: &[String]) -> Result<Action, String> {
    if args.is_empty() || is_help_flag(&args[0]) || args[0] == "help" {
        return Ok(Action::Help(PROJECTS_HELP));
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    match sub {
        "list" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(PROJECTS_HELP));
            }
            let mut json = false;
            for arg in rest {
                if arg == "--json" {
                    json = true;
                } else {
                    return Err(format!(
                        "Unexpected argument `{arg}` for `clankers projects list`."
                    ));
                }
            }
            Ok(Action::Run(Command::ProjectsList { json }))
        }
        "get" | "delete" | "branches" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(PROJECTS_HELP));
            }
            let mut project_id: Option<String> = None;
            let mut json = false;
            let mut after_dd = false;
            for arg in rest {
                if !after_dd && arg == "--" {
                    after_dd = true;
                    continue;
                }
                if !after_dd && arg == "--json" {
                    json = true;
                } else if !after_dd && arg.starts_with('-') {
                    return Err(format!(
                        "Unknown option `{arg}` for `clankers projects {sub}`."
                    ));
                } else if project_id.is_none() {
                    project_id = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers projects {sub}`."
                    ));
                }
            }
            let project_id = project_id
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    format!("Missing required <project-id>. Usage: clankers projects {sub} <project-id> [--json]")
                })?;
            Ok(Action::Run(match sub {
                "get" => Command::ProjectsGet { project_id, json },
                "delete" => Command::ProjectsDelete { project_id, json },
                "branches" => Command::ProjectsBranches { project_id, json },
                _ => unreachable!(),
            }))
        }
        "create" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(PROJECTS_HELP));
            }
            let mut name: Option<String> = None;
            let mut path: Option<String> = None;
            let mut color: Option<String> = None;
            let mut description: Option<String> = None;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--name" => name = Some(next_flag_value(rest, &mut i, "--name", inline)?),
                    "--path" => path = Some(next_flag_value(rest, &mut i, "--path", inline)?),
                    "--color" => color = Some(next_flag_value(rest, &mut i, "--color", inline)?),
                    "--description" => {
                        description = Some(next_flag_value(rest, &mut i, "--description", inline)?);
                    }
                    "--json" if inline.is_none() => json = true,
                    other => {
                        return Err(format!(
                            "Unknown option `{other}` for `clankers projects create`."
                        ));
                    }
                }
                i += 1;
            }
            let name = name
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Missing required --name <n> for `clankers projects create`.".to_string())?;
            let path = path
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Missing required --path <dir> for `clankers projects create`.".to_string())?;
            Ok(Action::Run(Command::ProjectsCreate {
                name,
                path,
                color,
                description,
                json,
            }))
        }
        "update" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(PROJECTS_HELP));
            }
            let mut project_id: Option<String> = None;
            let mut name: Option<String> = None;
            let mut path: Option<String> = None;
            let mut color: Option<String> = None;
            let mut description: Option<String> = None;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--name" => name = Some(next_flag_value(rest, &mut i, "--name", inline)?),
                        "--path" => path = Some(next_flag_value(rest, &mut i, "--path", inline)?),
                        "--color" => {
                            color = Some(next_flag_value(rest, &mut i, "--color", inline)?);
                        }
                        "--description" => {
                            description =
                                Some(next_flag_value(rest, &mut i, "--description", inline)?);
                        }
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers projects update`."
                            ));
                        }
                    }
                } else if project_id.is_none() {
                    project_id = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers projects update`."
                    ));
                }
                i += 1;
            }
            let project_id = project_id
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Missing required <id>. Usage: clankers projects update <id> [options]"
                        .to_string()
                })?;
            if name.is_none() && path.is_none() && color.is_none() && description.is_none() {
                return Err(
                    "At least one of --name, --path, --color, or --description is required for `clankers projects update`."
                        .into(),
                );
            }
            Ok(Action::Run(Command::ProjectsUpdate {
                project_id,
                name,
                path,
                color,
                description,
                json,
            }))
        }
        other => Err(format!(
            "Unknown projects subcommand `{other}`. Run `clankers projects --help`."
        )),
    }
}

fn parse_agents(args: &[String]) -> Result<Action, String> {
    if args.is_empty() || is_help_flag(&args[0]) || args[0] == "help" {
        return Ok(Action::Help(AGENTS_HELP));
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    match sub {
        "list" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(AGENTS_HELP));
            }
            let mut json = false;
            for arg in rest {
                if arg == "--json" {
                    json = true;
                } else {
                    return Err(format!(
                        "Unexpected argument `{arg}` for `clankers agents list`."
                    ));
                }
            }
            Ok(Action::Run(Command::AgentsList { json }))
        }
        other => Err(format!(
            "Unknown agents subcommand `{other}`. Run `clankers agents --help`."
        )),
    }
}

fn parse_models(args: &[String]) -> Result<Action, String> {
    if args.is_empty() || is_help_flag(&args[0]) || args[0] == "help" {
        return Ok(Action::Help(MODELS_HELP));
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    match sub {
        "list" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(MODELS_HELP));
            }
            let mut refresh = false;
            let mut json = false;
            for arg in rest {
                match arg.as_str() {
                    "--refresh" => refresh = true,
                    "--json" => json = true,
                    other => {
                        return Err(format!(
                            "Unknown option `{other}` for `clankers models list`."
                        ));
                    }
                }
            }
            Ok(Action::Run(Command::ModelsList { refresh, json }))
        }
        other => Err(format!(
            "Unknown models subcommand `{other}`. Run `clankers models --help`."
        )),
    }
}

fn parse_skills(args: &[String]) -> Result<Action, String> {
    if args.is_empty() || is_help_flag(&args[0]) || args[0] == "help" {
        return Ok(Action::Help(SKILLS_HELP));
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    match sub {
        "list" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(SKILLS_HELP));
            }
            let mut chat: Option<String> = None;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--chat" => chat = Some(next_flag_value(rest, &mut i, "--chat", inline)?),
                    "--json" if inline.is_none() => json = true,
                    other => {
                        return Err(format!(
                            "Unknown option `{other}` for `clankers skills list`."
                        ));
                    }
                }
                i += 1;
            }
            Ok(Action::Run(Command::SkillsList { chat, json }))
        }
        other => Err(format!(
            "Unknown skills subcommand `{other}`. Run `clankers skills --help`."
        )),
    }
}

fn parse_search(args: &[String]) -> Result<Action, String> {
    if args.is_empty() || has_help_flag(args) {
        return Ok(Action::Help(SEARCH_HELP));
    }
    let mut query: Option<String> = None;
    let mut limit: Option<usize> = None;
    let mut json = false;
    let mut after_dd = false;
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if !after_dd && arg == "--" {
            after_dd = true;
            i += 1;
            continue;
        }
        if !after_dd && arg.starts_with('-') {
            let (flag, inline) = split_flag(arg);
            match flag {
                "--limit" | "-n" => {
                    let v = next_flag_value(args, &mut i, "--limit", inline)?;
                    limit = Some(parse_positive_usize(&v, "--limit")?);
                }
                "--json" if inline.is_none() => json = true,
                other => {
                    return Err(format!(
                        "Unknown option `{other}` for `clankers search`. Run `clankers search --help`."
                    ));
                }
            }
        } else if query.is_none() {
            query = Some(arg.clone());
        } else {
            return Err(format!(
                "Unexpected positional argument `{arg}` for `clankers search`."
            ));
        }
        i += 1;
    }
    let query = query
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            "Missing required <query>. Usage: clankers search <query> [--limit <n>] [--json]"
                .to_string()
        })?;
    Ok(Action::Run(Command::Search { query, limit, json }))
}

fn parse_terminals(args: &[String]) -> Result<Action, String> {
    if args.is_empty() || is_help_flag(&args[0]) || args[0] == "help" {
        return Ok(Action::Help(TERMINALS_HELP));
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    match sub {
        "list" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(TERMINALS_HELP));
            }
            let mut chat: Option<String> = None;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--chat" => chat = Some(next_flag_value(rest, &mut i, "--chat", inline)?),
                    "--json" if inline.is_none() => json = true,
                    other => {
                        return Err(format!(
                            "Unknown option `{other}` for `clankers terminals list`."
                        ));
                    }
                }
                i += 1;
            }
            Ok(Action::Run(Command::TerminalsList { chat, json }))
        }
        "create" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(TERMINALS_HELP));
            }
            let mut cwd: Option<String> = None;
            let mut chat: Option<String> = None;
            let mut cols: Option<u16> = None;
            let mut rows: Option<u16> = None;
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--cwd" => cwd = Some(next_flag_value(rest, &mut i, "--cwd", inline)?),
                    "--chat" => chat = Some(next_flag_value(rest, &mut i, "--chat", inline)?),
                    "--cols" => {
                        let v = next_flag_value(rest, &mut i, "--cols", inline)?;
                        cols = Some(parse_positive_u16(&v, "--cols")?);
                    }
                    "--rows" => {
                        let v = next_flag_value(rest, &mut i, "--rows", inline)?;
                        rows = Some(parse_positive_u16(&v, "--rows")?);
                    }
                    "--json" if inline.is_none() => json = true,
                    other => {
                        return Err(format!(
                            "Unknown option `{other}` for `clankers terminals create`."
                        ));
                    }
                }
                i += 1;
            }
            Ok(Action::Run(Command::TerminalsCreate {
                cwd,
                chat,
                cols,
                rows,
                json,
            }))
        }
        "delete" | "buffer" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(TERMINALS_HELP));
            }
            let mut id: Option<String> = None;
            let mut json = false;
            let mut after_dd = false;
            for arg in rest {
                if !after_dd && arg == "--" {
                    after_dd = true;
                    continue;
                }
                if !after_dd && arg == "--json" {
                    json = true;
                } else if !after_dd && arg.starts_with('-') {
                    return Err(format!(
                        "Unknown option `{arg}` for `clankers terminals {sub}`."
                    ));
                } else if id.is_none() {
                    id = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers terminals {sub}`."
                    ));
                }
            }
            let id = id
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    format!("Missing required <id>. Usage: clankers terminals {sub} <id> [--json]")
                })?;
            Ok(Action::Run(match sub {
                "delete" => Command::TerminalsDelete { id, json },
                "buffer" => Command::TerminalsBuffer { id, json },
                _ => unreachable!(),
            }))
        }
        "input" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(TERMINALS_HELP));
            }
            let mut id: Option<String> = None;
            let mut text: Option<String> = None;
            let mut file: Option<String> = None;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--text" => text = Some(next_flag_value(rest, &mut i, "--text", inline)?),
                        "--file" => file = Some(next_flag_value(rest, &mut i, "--file", inline)?),
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers terminals input`."
                            ));
                        }
                    }
                } else if id.is_none() {
                    id = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers terminals input`."
                    ));
                }
                i += 1;
            }
            let id = id
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Missing required <id>. Usage: clankers terminals input <id> (--text <t> | --file <p|->) [--json]"
                        .to_string()
                })?;
            if text.is_some() && file.is_some() {
                return Err("Cannot specify both --text and --file.".into());
            }
            if text.is_none() && file.is_none() {
                return Err("Missing required --text <t> or --file <p|->.".into());
            }
            Ok(Action::Run(Command::TerminalsInput {
                id,
                text,
                file,
                json,
            }))
        }
        other => Err(format!(
            "Unknown terminals subcommand `{other}`. Run `clankers terminals --help`."
        )),
    }
}

fn parse_approvals(args: &[String]) -> Result<Action, String> {
    if args.is_empty() || is_help_flag(&args[0]) || args[0] == "help" {
        return Ok(Action::Help(APPROVALS_HELP));
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    match sub {
        "list" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(APPROVALS_HELP));
            }
            let mut all = false;
            let mut json = false;
            for arg in rest {
                match arg.as_str() {
                    "--all" => all = true,
                    "--json" => json = true,
                    other => {
                        return Err(format!(
                            "Unexpected argument `{other}` for `clankers approvals list`."
                        ));
                    }
                }
            }
            Ok(Action::Run(Command::ApprovalsList { all, json }))
        }
        other => Err(format!(
            "Unknown approvals subcommand `{other}`. Run `clankers approvals --help`."
        )),
    }
}

fn parse_permissions(args: &[String]) -> Result<Action, String> {
    if args.is_empty() || is_help_flag(&args[0]) || args[0] == "help" {
        return Ok(Action::Help(PERMISSIONS_HELP));
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    match sub {
        "list" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(PERMISSIONS_HELP));
            }
            let mut json = false;
            for arg in rest {
                if arg == "--json" {
                    json = true;
                } else {
                    return Err(format!(
                        "Unexpected argument `{arg}` for `clankers permissions list`."
                    ));
                }
            }
            Ok(Action::Run(Command::PermissionsList { json }))
        }
        other => Err(format!(
            "Unknown permissions subcommand `{other}`. Run `clankers permissions --help`."
        )),
    }
}

fn parse_settings(args: &[String]) -> Result<Action, String> {
    if args.is_empty() || is_help_flag(&args[0]) || args[0] == "help" {
        return Ok(Action::Help(SETTINGS_HELP));
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    match sub {
        "get" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(SETTINGS_HELP));
            }
            let mut json = false;
            for arg in rest {
                if arg == "--json" {
                    json = true;
                } else {
                    return Err(format!(
                        "Unexpected argument `{arg}` for `clankers settings get`."
                    ));
                }
            }
            Ok(Action::Run(Command::SettingsGet { json }))
        }
        other => Err(format!(
            "Unknown settings subcommand `{other}`. Run `clankers settings --help`."
        )),
    }
}

fn parse_usage(args: &[String]) -> Result<Action, String> {
    if has_help_flag(args) || args.first().map(String::as_str) == Some("help") {
        return Ok(Action::Help(USAGE_HELP));
    }
    let mut provider: Option<String> = None;
    let mut json = false;
    let mut i = 0;
    while i < args.len() {
        let (flag, inline) = split_flag(&args[i]);
        match flag {
            "--provider" => {
                let p = next_flag_value(args, &mut i, "--provider", inline)?.to_ascii_lowercase();
                if !matches!(p.as_str(), "antigravity" | "claude") {
                    return Err(format!(
                        "Invalid --provider `{p}` (expected antigravity|claude)."
                    ));
                }
                provider = Some(p);
            }
            "--json" if inline.is_none() => json = true,
            other => {
                return Err(format!(
                    "Unknown option `{other}` for `clankers usage`. Run `clankers usage --help`."
                ));
            }
        }
        i += 1;
    }
    Ok(Action::Run(Command::Usage { provider, json }))
}

fn parse_ui(args: &[String]) -> Result<Action, String> {
    if args.is_empty() || is_help_flag(&args[0]) || args[0] == "help" {
        return Ok(Action::Help(UI_HELP));
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    match sub {
        "state" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(UI_HELP));
            }
            let mut json = false;
            for arg in rest {
                if arg == "--json" {
                    json = true;
                } else {
                    return Err(format!(
                        "Unexpected argument `{arg}` for `clankers ui state`."
                    ));
                }
            }
            Ok(Action::Run(Command::UiState { json }))
        }
        "open" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(UI_HELP));
            }
            let mut target: Option<String> = None;
            let mut id: Option<String> = None;
            let mut drawer: Option<String> = None;
            let mut split: Option<String> = None;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--id" => id = Some(next_flag_value(rest, &mut i, "--id", inline)?),
                        "--drawer" => {
                            let d = next_flag_value(rest, &mut i, "--drawer", inline)?
                                .to_ascii_lowercase();
                            if !matches!(
                                d.as_str(),
                                "diff" | "files" | "docs" | "linear" | "clank" | "none"
                            ) {
                                return Err(format!(
                                    "Invalid --drawer `{d}` (expected diff|files|docs|linear|clank|none)."
                                ));
                            }
                            drawer = Some(d);
                        }
                        "--split" => {
                            split = Some(next_flag_value(rest, &mut i, "--split", inline)?);
                        }
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers ui open`."
                            ));
                        }
                    }
                } else if target.is_none() {
                    target = Some(arg.to_ascii_lowercase());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers ui open`."
                    ));
                }
                i += 1;
            }
            let target = target
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Missing required <target> (chat|team|clank). Usage: clankers ui open <chat|team|clank> [--id <id>] [--drawer <diff|files|docs|linear|clank|none>] [--split <chat-id>] [--json]"
                        .to_string()
                })?;
            if !matches!(target.as_str(), "chat" | "team" | "clank") {
                return Err(format!(
                    "Invalid target `{target}` (expected chat|team|clank)."
                ));
            }
            Ok(Action::Run(Command::UiOpen {
                target,
                id,
                drawer,
                split,
                json,
            }))
        }
        "toast" => {
            if has_help_flag(rest) {
                return Ok(Action::Help(UI_HELP));
            }
            let mut message: Option<String> = None;
            let mut tone: Option<String> = None;
            let mut json = false;
            let mut after_dd = false;
            let mut i = 0;
            while i < rest.len() {
                let arg = &rest[i];
                if !after_dd && arg == "--" {
                    after_dd = true;
                    i += 1;
                    continue;
                }
                if !after_dd && arg.starts_with('-') {
                    let (flag, inline) = split_flag(arg);
                    match flag {
                        "--tone" => {
                            let t = next_flag_value(rest, &mut i, "--tone", inline)?
                                .to_ascii_lowercase();
                            if !matches!(t.as_str(), "info" | "success" | "warning" | "error") {
                                return Err(format!(
                                    "Invalid --tone `{t}` (expected info|success|warning|error)."
                                ));
                            }
                            tone = Some(t);
                        }
                        "--json" if inline.is_none() => json = true,
                        other => {
                            return Err(format!(
                                "Unknown option `{other}` for `clankers ui toast`."
                            ));
                        }
                    }
                } else if message.is_none() {
                    message = Some(arg.clone());
                } else {
                    return Err(format!(
                        "Unexpected positional argument `{arg}` for `clankers ui toast`."
                    ));
                }
                i += 1;
            }
            let message = message
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    "Missing required <message>. Usage: clankers ui toast <message> [--tone <info|success|warning|error>] [--json]"
                        .to_string()
                })?;
            Ok(Action::Run(Command::UiToast {
                message,
                tone,
                json,
            }))
        }
        other => Err(format!(
            "Unknown ui subcommand `{other}`. Run `clankers ui --help`."
        )),
    }
}

fn non_empty_env(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn allow_remote_api_enabled() -> bool {
    non_empty_env("CLANKERS_ALLOW_REMOTE_API")
        .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

fn is_tailscale_cgnat(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    octets[0] == 100 && (octets[1] & 0b1100_0000) == 64
}

fn validate_loopback_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let lower = trimmed.to_ascii_lowercase();
    let allowed_prefixes = ["http://127.0.0.1", "http://localhost", "http://[::1]"];

    for prefix in allowed_prefixes {
        if let Some(rest) = lower.strip_prefix(prefix) {
            if rest.is_empty() || rest.starts_with(':') || rest.starts_with('/') {
                // Reject authority confusion via userinfo (`@`) in the URL authority
                let authority = rest.split('/').next().unwrap_or("");
                if authority.contains('@') {
                    return Err(format!(
                        "Refusing unsafe CLANKERS_API_URL `{trimmed}`: userinfo in URL is not allowed."
                    ));
                }
                return Ok(trimmed.to_string());
            }
        }
    }

    Err(format!(
        "Refusing non-loopback CLANKERS_API_URL `{trimmed}`. Only http://127.0.0.1, http://localhost, or http://[::1] is allowed."
    ))
}

fn validate_api_url(raw: &str, allow_remote: bool) -> Result<String, String> {
    if !allow_remote {
        return validate_loopback_url(raw);
    }
    if let Ok(loopback) = validate_loopback_url(raw) {
        return Ok(loopback);
    }

    let trimmed = raw.trim().trim_end_matches('/');
    let lower = trimmed.to_ascii_lowercase();
    let (is_https, after_scheme) = if let Some(rest) = lower.strip_prefix("https://") {
        (true, rest)
    } else if let Some(rest) = lower.strip_prefix("http://") {
        (false, rest)
    } else {
        return Err(format!(
            "Refusing CLANKERS_API_URL `{trimmed}`: scheme must be http:// or https://."
        ));
    };

    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    if authority.is_empty() {
        return Err(format!(
            "Refusing CLANKERS_API_URL `{trimmed}`: missing host."
        ));
    }
    if authority.contains('@') {
        return Err(format!(
            "Refusing unsafe CLANKERS_API_URL `{trimmed}`: userinfo in URL is not allowed."
        ));
    }

    let host = if let Some(rest) = authority.strip_prefix('[') {
        let Some((ipv6_str, tail)) = rest.split_once(']') else {
            return Err(format!(
                "Refusing CLANKERS_API_URL `{trimmed}`: malformed IPv6 host."
            ));
        };
        if ipv6_str.parse::<Ipv6Addr>().is_err() {
            return Err(format!(
                "Refusing CLANKERS_API_URL `{trimmed}`: invalid IPv6 host."
            ));
        }
        if !tail.is_empty() {
            let Some(port_str) = tail.strip_prefix(':') else {
                return Err(format!(
                    "Refusing CLANKERS_API_URL `{trimmed}`: invalid authority."
                ));
            };
            if port_str.parse::<u16>().is_err() {
                return Err(format!(
                    "Refusing CLANKERS_API_URL `{trimmed}`: invalid port."
                ));
            }
        }
        ipv6_str
    } else if let Some((h, port_str)) = authority.split_once(':') {
        if port_str.parse::<u16>().is_err() {
            return Err(format!(
                "Refusing CLANKERS_API_URL `{trimmed}`: invalid port."
            ));
        }
        h
    } else {
        authority
    };

    if host.is_empty() || host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!(
            "Refusing CLANKERS_API_URL `{trimmed}`: invalid host."
        ));
    }

    if is_https {
        return Ok(trimmed.to_string());
    }

    if let Ok(ipv4) = host.parse::<Ipv4Addr>() {
        if is_tailscale_cgnat(ipv4) {
            return Ok(trimmed.to_string());
        }
    }

    Err(format!(
        "Refusing CLANKERS_API_URL `{trimmed}`. With CLANKERS_ALLOW_REMOTE_API=1, only loopback, https://, or Tailscale http://100.64.0.0/10 URLs are allowed."
    ))
}

fn resolve_persona_id_from(
    explicit: Option<&str>,
    env_persona_id: Option<&str>,
    env_chat_id: Option<&str>,
    cwd: Option<&Path>,
) -> Result<String, String> {
    if let Some(p) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        if p != "self" {
            return Ok(p.to_string());
        }
    }
    if let Some(p) = env_persona_id.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(p.to_string());
    }
    if let Some(cid) = env_chat_id.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(pid) = cid.strip_prefix("team:").map(str::trim).filter(|s| !s.is_empty()) {
            return Ok(pid.to_string());
        }
    }
    if let Some(start_dir) = cwd {
        let mut dir = Some(start_dir);
        while let Some(cur) = dir {
            let candidate = cur.join(".clankers").join("persona.json");
            if candidate.is_file() {
                if let Ok(raw) = std::fs::read_to_string(&candidate) {
                    if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                        if let Some(id) = val
                            .get("id")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            return Ok(id.to_string());
                        }
                    }
                }
            }
            dir = cur.parent();
        }
    }
    Err(
        "Could not resolve persona ID. Pass --persona <id>, set CLANKERS_PERSONA_ID, run from a team:<pid> session, or run inside a persona workspace (.clankers/persona.json)."
            .to_string(),
    )
}

fn resolve_persona_id(explicit: Option<&str>) -> Result<String, String> {
    let env_pid = non_empty_env("CLANKERS_PERSONA_ID");
    let env_cid = non_empty_env("CLANKERS_CHAT_ID");
    let cwd = env::current_dir().ok();
    resolve_persona_id_from(
        explicit,
        env_pid.as_deref(),
        env_cid.as_deref(),
        cwd.as_deref(),
    )
}

fn encode_path_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.as_bytes() {
        let ch = *byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn resolve_token() -> Option<String> {
    if let Ok(tok) = env::var("CLANKERS_SESSION_TOKEN") {
        let trimmed = tok.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Ok(tok) = env::var("CLANKERS_AUTH_TOKEN") {
        let trimmed = tok.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    None
}

fn format_error_response(status: reqwest::StatusCode, body: &str) -> String {
    let code = status.as_u16();
    let canonical = status.canonical_reason().unwrap_or("Error");
    if let Ok(val) = serde_json::from_str::<Value>(body) {
        let err_msg = val
            .get("error")
            .or_else(|| val.get("message"))
            .and_then(Value::as_str);
        let reason = val.get("reason").and_then(Value::as_str);
        match (err_msg, reason) {
            (Some(e), Some(r)) if !r.trim().is_empty() => {
                return format!("Error ({code} {canonical}): {e} ({r})");
            }
            (Some(e), _) => {
                return format!("Error ({code} {canonical}): {e}");
            }
            _ => {}
        }
    }
    let trimmed = body.trim();
    if trimmed.is_empty() {
        format!("Error ({code} {canonical}): request failed")
    } else {
        format!("Error ({code} {canonical}): {trimmed}")
    }
}

fn val_str<'a>(v: &'a Value, keys: &[&str]) -> &'a str {
    for key in keys {
        if let Some(s) = v.get(*key).and_then(Value::as_str) {
            if !s.is_empty() {
                return s;
            }
        }
    }
    ""
}

fn val_display(v: &Value, key: &str) -> String {
    match v.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn format_human_output(cmd: &Command, val: &Value) -> String {
    match cmd {
        Command::LinearList { .. } => {
            let items = val
                .get("issues")
                .and_then(Value::as_array)
                .or_else(|| val.as_array());
            let Some(issues) = items else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            if issues.is_empty() {
                return "No Linear issues found.".to_string();
            }
            let mut lines = Vec::with_capacity(issues.len());
            for issue in issues {
                let id = val_str(issue, &["identifier", "id"]);
                let status = val_str(issue, &["status", "state"]);
                let title = val_str(issue, &["title"]);
                let prio = val_display(issue, "priority");
                if prio.is_empty() {
                    lines.push(format!("{id} [{status}] {title}"));
                } else {
                    lines.push(format!("{id} [{status}] (priority: {prio}) {title}"));
                }
            }
            lines.join("\n")
        }
        Command::LinearGet { .. } => {
            let issue = val.get("issue").unwrap_or(val);
            let id = val_str(issue, &["identifier", "id"]);
            let title = val_str(issue, &["title"]);
            let status = val_str(issue, &["status", "state"]);
            let prio = val_display(issue, "priority");
            let assignee = val_str(issue, &["assignee"]);
            let url = val_str(issue, &["url"]);
            let desc = val_str(issue, &["description"]);

            let mut out = Vec::new();
            out.push(format!("{id}: {title}"));
            if !status.is_empty() {
                out.push(format!("Status:   {status}"));
            }
            if !prio.is_empty() {
                out.push(format!("Priority: {prio}"));
            }
            if !assignee.is_empty() {
                out.push(format!("Assignee: {assignee}"));
            }
            if let Some(labels) = issue.get("labels").and_then(Value::as_array) {
                let label_names: Vec<&str> = labels.iter().filter_map(Value::as_str).collect();
                if !label_names.is_empty() {
                    out.push(format!("Labels:   {}", label_names.join(", ")));
                }
            }
            if !url.is_empty() {
                out.push(format!("URL:      {url}"));
            }
            if !desc.is_empty() {
                out.push(String::new());
                out.push(desc.to_string());
            }
            if let Some(comments) = issue.get("comments").and_then(Value::as_array) {
                if !comments.is_empty() {
                    out.push(String::new());
                    out.push(format!("Comments ({}):", comments.len()));
                    for c in comments {
                        let author = val_str(c, &["author", "user"]);
                        let body = val_str(c, &["body", "text"]);
                        let ts = val_str(c, &["created_at", "createdAt"]);
                        let who = if author.is_empty() { "unknown" } else { author };
                        if ts.is_empty() {
                            out.push(format!("  - {who}: {body}"));
                        } else {
                            out.push(format!("  - {who} ({ts}): {body}"));
                        }
                    }
                }
            }
            out.join("\n")
        }
        Command::LinearComment { issue_id, .. } => {
            let comment = val.get("comment").unwrap_or(val);
            let body = val_str(comment, &["body", "text"]);
            let edited = val.get("edited").and_then(Value::as_bool).unwrap_or(false);
            let suffix = if edited { " (edited on approval)" } else { "" };
            if body.is_empty() {
                format!("Comment added to {issue_id}{suffix}.")
            } else {
                format!("Comment added to {issue_id}{suffix}: {body}")
            }
        }
        Command::LinearUpdate { issue_id, .. } => {
            let issue = val.get("issue").unwrap_or(val);
            let id = val_str(issue, &["identifier", "id"]);
            let shown_id = if id.is_empty() {
                issue_id.as_str()
            } else {
                id
            };
            let status = val_str(issue, &["status", "state"]);
            let prio = val_display(issue, "priority");
            let title = val_str(issue, &["title"]);
            let edited = val.get("edited").and_then(Value::as_bool).unwrap_or(false);
            let suffix = if edited { " (edited on approval)" } else { "" };
            let mut parts = Vec::new();
            if !status.is_empty() {
                parts.push(format!("status={status}"));
            }
            if !prio.is_empty() {
                parts.push(format!("priority={prio}"));
            }
            if !title.is_empty() {
                parts.push(format!("title={title:?}"));
            }
            if parts.is_empty() {
                format!("Updated Linear issue {shown_id}{suffix}.")
            } else {
                format!("Updated {shown_id}{suffix}: {}", parts.join(", "))
            }
        }
        Command::SlackChannels { .. } => {
            let items = val
                .get("channels")
                .and_then(Value::as_array)
                .or_else(|| val.as_array());
            let Some(channels) = items else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            if channels.is_empty() {
                return "No Slack channels found.".to_string();
            }
            let mut lines = Vec::with_capacity(channels.len());
            for ch in channels {
                let id = val_str(ch, &["id"]);
                let raw_name = val_str(ch, &["name"]);
                let name = if raw_name.starts_with('#') || raw_name.is_empty() {
                    raw_name.to_string()
                } else {
                    format!("#{raw_name}")
                };
                let topic = val_str(ch, &["topic", "purpose"]);
                if topic.is_empty() {
                    lines.push(format!("{id}  {name}"));
                } else {
                    lines.push(format!("{id}  {name}  — {topic}"));
                }
            }
            lines.join("\n")
        }
        Command::SlackHistory { .. } => {
            let items = val
                .get("messages")
                .and_then(Value::as_array)
                .or_else(|| val.as_array());
            let Some(messages) = items else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            if messages.is_empty() {
                return "No Slack messages found.".to_string();
            }
            let mut lines = Vec::with_capacity(messages.len());
            for m in messages {
                let ts = val_str(m, &["ts", "created_at"]);
                let user = val_str(m, &["user", "author", "username"]);
                let text = val_str(m, &["text", "body"]);
                let thread_ts = val_str(m, &["thread_ts"]);
                let who = if user.is_empty() { "unknown" } else { user };
                if !thread_ts.is_empty() && thread_ts != ts {
                    lines.push(format!("[{ts}] (thread {thread_ts}) {who}: {text}"));
                } else {
                    lines.push(format!("[{ts}] {who}: {text}"));
                }
            }
            lines.join("\n")
        }
        Command::SlackPost { channel, .. } => {
            let msg = val.get("message").unwrap_or(val);
            let ts = val_str(msg, &["ts"]);
            let text = val_str(msg, &["text"]);
            let edited = val.get("edited").and_then(Value::as_bool).unwrap_or(false);
            let suffix = if edited { " (edited on approval)" } else { "" };
            let ts_part = if ts.is_empty() {
                String::new()
            } else {
                format!(" [ts={ts}]")
            };
            if text.is_empty() {
                format!("Posted to {channel}{ts_part}{suffix}.")
            } else {
                format!("Posted to {channel}{ts_part}{suffix}: {text}")
            }
        }
        Command::GrokBotList { .. } => {
            let items = val
                .get("bots")
                .and_then(Value::as_array)
                .or_else(|| val.as_array());
            let Some(bots) = items else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            if bots.is_empty() {
                return "No Grok Bots configured.".to_string();
            }
            let mut lines = Vec::with_capacity(bots.len() + 1);
            lines.push(format!(
                "{:<18} {:<16} {:<20} {:<18} {}",
                "SLUG", "ID", "NAME", "DEFAULT TRIGGER", "ROLE"
            ));
            for bot in bots {
                let slug = val_str(bot, &["slug"]);
                let id = val_str(bot, &["id"]);
                let name = val_str(bot, &["name"]);
                let role = val_str(bot, &["role"]);
                let trigger = val_str(bot, &["default_target_persona_id"]);
                let trigger_display = if trigger.is_empty() { "-" } else { trigger };
                let role_display = if role.is_empty() { "-" } else { role };
                lines.push(format!(
                    "{:<18} {:<16} {:<20} {:<18} {}",
                    slug, id, name, trigger_display, role_display
                ));
            }
            lines.join("\n")
        }
        Command::GrokBotAsk { .. } | Command::GrokBotStatus { .. } => {
            format_grok_bot_request(val)
        }
        Command::GrokBotRequests { .. } => {
            let items = val
                .get("requests")
                .and_then(Value::as_array)
                .or_else(|| val.as_array());
            let Some(requests) = items else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            if requests.is_empty() {
                return "No Grok Bot requests found.".to_string();
            }
            requests
                .iter()
                .map(|r| {
                    let id = val_str(r, &["id"]);
                    let status = val_str(r, &["status"]);
                    let bot = {
                        let name = val_str(r, &["bot_name"]);
                        if name.is_empty() {
                            val_str(r, &["bot_id"])
                        } else {
                            name
                        }
                    };
                    let created_at = val_str(r, &["created_at"]);
                    let triggered = val_str(r, &["triggered_id"]);
                    let triggered_part = if triggered.is_empty() {
                        String::new()
                    } else {
                        format!(" triggered={triggered}")
                    };
                    let preview_raw = {
                        let s = val_str(r, &["summary"]);
                        if !s.is_empty() {
                            s
                        } else {
                            let e = val_str(r, &["error"]);
                            if !e.is_empty() {
                                e
                            } else {
                                val_str(r, &["prompt"])
                            }
                        }
                    };
                    let preview_line = preview_raw.lines().next().unwrap_or("");
                    let preview: String = if preview_line.chars().count() > 80 {
                        let truncated: String = preview_line.chars().take(77).collect();
                        format!("{truncated}...")
                    } else {
                        preview_line.to_string()
                    };
                    format!("{id} [{status}] {bot} at={created_at}{triggered_part} — {preview}")
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Command::BrowserCapture { .. } => {
            let shot = val.get("screenshot").unwrap_or(val);
            let id = val_str(shot, &["id"]);
            let title = val_str(shot, &["title"]);
            let page_url = val_str(shot, &["page_url", "url"]);
            let url = val_str(shot, &["url"]);
            let path = val_str(shot, &["path"]);
            let mut lines = Vec::new();
            lines.push(format!("Captured screenshot {id}"));
            if !title.is_empty() {
                lines.push(format!("Title: {title}"));
            }
            if !page_url.is_empty() {
                lines.push(format!("Page:  {page_url}"));
            }
            if !url.is_empty() && url != page_url {
                lines.push(format!("Asset: {url}"));
            }
            if !path.is_empty() {
                lines.push(format!("File:  {path}"));
            }
            lines.join("\n")
        }
        Command::SwarmInit { .. } => {
            let id = val_str(val, &["id"]);
            let title = val_str(val, &["title"]);
            let repo = val_str(val, &["repo_root"]);
            format!("Swarm created: {id}\n  Title: {title}\n  Repo:  {repo}")
        }
        Command::SwarmList { .. } => {
            let Some(arr) = val.as_array() else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            if arr.is_empty() {
                return "No swarms found. Create one with `clankers clank init`.".to_string();
            }
            arr.iter()
                .map(|s| {
                    format!(
                        "{:<10} {:<8} head=#{:<4} members={:<2} {} ({})",
                        val_str(s, &["id"]),
                        val_str(s, &["status"]),
                        val_display(s, "head_seq"),
                        val_display(s, "active_members"),
                        val_str(s, &["title"]),
                        val_str(s, &["repo_root"]),
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Command::SwarmModels { .. } => {
            let mut out = Vec::new();
            if let Some(pools) = val.get("pools").and_then(Value::as_array) {
                out.push("Quota Pools:".to_string());
                for p in pools {
                    out.push(format!(
                        "  {:<20} 5h={:<14} weekly={:<10} exhausted={}",
                        val_str(p, &["pool"]),
                        val_str(p, &["five_hour_remaining"]),
                        val_str(p, &["weekly_remaining"]),
                        val_display(p, "exhausted"),
                    ));
                }
            }
            if let Some(models) = val.get("models").and_then(Value::as_array) {
                out.push(String::new());
                out.push("Models:".to_string());
                for m in models {
                    out.push(format!(
                        "  {:<30} {:<7} {:<19} avail={:<5} {}",
                        val_str(m, &["id"]),
                        val_str(m, &["backend"]),
                        val_str(m, &["pool"]),
                        val_display(m, "available"),
                        val_str(m, &["display_name"]),
                    ));
                }
            }
            out.join("\n")
        }
        Command::SwarmStatus { set: Some(_), .. } => {
            let text = val
                .pointer("/live_status/text")
                .and_then(Value::as_str)
                .unwrap_or("");
            if text.is_empty() {
                "Live status cleared".to_string()
            } else {
                format!("Live status updated: {text}")
            }
        }
        Command::SwarmStatus { set: None, .. } => {
            let head = val_display(val, "head_seq");
            let members = val
                .get("members")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut out = vec![format!("Board head: #{head} | Members: {}", members.len())];
            for m in members {
                let act = m
                    .get("activity")
                    .and_then(Value::as_object)
                    .map(|a| {
                        format!(
                            " | {}: {}",
                            a.get("kind").and_then(Value::as_str).unwrap_or(""),
                            a.get("detail").and_then(Value::as_str).unwrap_or("")
                        )
                    })
                    .unwrap_or_default();
                out.push(format!(
                    "  {:<18} {:<8} {:<7} {:<24} ws={:<7}{act}",
                    val_str(&m, &["name"]),
                    val_str(&m, &["state"]),
                    val_str(&m, &["backend"]),
                    val_str(&m, &["model"]),
                    val_str(&m, &["workspace_mode"]),
                ));
            }
            out.join("\n")
        }
        Command::SwarmAdd { .. } => {
            let members = val
                .get("members")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            members
                .iter()
                .map(|m| {
                    format!(
                        "Added @{} ({} / {}, ws={}, path={})",
                        val_str(m, &["name"]),
                        val_str(m, &["backend"]),
                        val_str(m, &["model"]),
                        val_str(m, &["workspace_mode"]),
                        val_str(m, &["workspace_path"]),
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Command::SwarmPost { .. } => format!(
            "Posted #{} in #{} as @{}",
            val_display(val, "seq"),
            val_str(val, &["channel"]),
            val_str(val, &["author"])
        ),
        Command::SwarmRead { .. } | Command::SwarmWait { .. } => {
            let msgs = val
                .get("messages")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if msgs.is_empty() {
                return format!("(no messages; head=#{})", val_display(val, "head_seq"));
            }
            msgs.iter()
                .map(|m| {
                    let mentions = m
                        .get("mentions")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(|x| format!("@{x}"))
                                .collect::<Vec<_>>()
                                .join(" ")
                        })
                        .unwrap_or_default();
                    let arrow = if mentions.is_empty() {
                        String::new()
                    } else {
                        format!(" -> {mentions}")
                    };
                    format!(
                        "#{} · #{} · @{}{}\n{}",
                        val_display(m, "seq"),
                        val_str(m, &["channel"]),
                        val_str(m, &["author"]),
                        arrow,
                        val_str(m, &["text"]),
                    )
                })
                .collect::<Vec<_>>()
                .join("\n\n")
        }
        Command::SwarmTitle { .. } => format!("Title updated: {}", val_str(val, &["title"])),
        Command::SwarmSwitchModel { .. } => format!(
            "Switched @{} to {} ({})",
            val_str(val, &["name"]),
            val_str(val, &["model"]),
            val_str(val, &["backend"])
        ),
        Command::SwarmKill { .. } => format!("Killed: {}", val["killed"]),
        Command::SwarmStop { .. } => format!(
            "Swarm {} stopped (status={})",
            val_str(val, &["id"]),
            val_str(val, &["status"])
        ),
        Command::SwarmPlan { .. }
        | Command::SwarmChannel { .. }
        | Command::SwarmOverview { .. }
        | Command::SwarmGraph { .. }
        | Command::SwarmSnapshot { .. } => {
            serde_json::to_string_pretty(val).unwrap_or_default()
        }
        Command::Trigger { .. } => format!(
            "Triggered {}: {} (status={}, runtime={})",
            val_str(val, &["persona_id"]),
            val_str(val, &["trigger_id"]),
            val_str(val, &["status"]),
            val_str(val, &["runtime"]),
        ),
        Command::TeamStatus { .. } => {
            let personas = val
                .get("personas")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let messages = val
                .get("messages")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let runner = val.get("runner");
            let running_ids: Vec<&str> = runner
                .and_then(|r| r.get("running_persona_ids"))
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let last_tick = runner
                .and_then(|r| r.get("last_tick_at"))
                .and_then(Value::as_str)
                .unwrap_or("never");
            let mut out = vec![format!(
                "Team status (last_tick_at: {last_tick}, running: {})",
                if running_ids.is_empty() {
                    "none".to_string()
                } else {
                    running_ids.join(", ")
                }
            )];
            for p in &personas {
                let pid = val_str(p, &["id"]);
                let name = val_str(p, &["name"]);
                let runtime = {
                    let rt = val_str(p, &["runtime"]);
                    if rt.is_empty() { "llm" } else { rt }
                };
                let status = val_str(p, &["status"]);
                let is_running = running_ids.contains(&pid);
                let pending_cards = messages
                    .iter()
                    .filter(|m| {
                        m.get("persona_id").and_then(Value::as_str) == Some(pid)
                            && m.get("action_card")
                                .and_then(|c| c.get("status"))
                                .and_then(Value::as_str)
                                == Some("pending")
                    })
                    .count();
                let last_err = val_str(p, &["last_error"]);
                let err_suffix = if last_err.is_empty() {
                    String::new()
                } else {
                    format!("  err={last_err}")
                };
                out.push(format!(
                    "  {:<16} {:<16} runtime={:<7} status={:<8} running={:<5} pending_cards={}{err_suffix}",
                    pid, name, runtime, status, is_running, pending_cards
                ));
            }
            out.join("\n")
        }
        Command::TeamPersonas { .. } => {
            let Some(arr) = val.as_array() else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            if arr.is_empty() {
                return "No team personas configured.".to_string();
            }
            arr.iter()
                .map(|p| {
                    let rt = {
                        let r = val_str(p, &["runtime"]);
                        if r.is_empty() { "llm" } else { r }
                    };
                    let agent = val_str(p, &["agent_id"]);
                    let model = val_str(p, &["model"]);
                    let detail = match (agent.is_empty(), model.is_empty()) {
                        (false, false) => format!("{rt}/{agent}:{model}"),
                        (false, true) => format!("{rt}/{agent}"),
                        (true, false) => format!("{rt}:{model}"),
                        (true, true) => rt.to_string(),
                    };
                    format!(
                        "{:<16} {:<18} [{:<8}] enabled={:<5} ({}) — {}",
                        val_str(p, &["id"]),
                        val_str(p, &["name"]),
                        val_str(p, &["status"]),
                        val_display(p, "enabled"),
                        detail,
                        val_str(p, &["role"]),
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Command::TeamMessages { .. } => {
            let Some(arr) = val.as_array() else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            if arr.is_empty() {
                return "No team messages found.".to_string();
            }
            arr.iter()
                .map(|m| {
                    let who = if val_str(m, &["author_kind"]) == "user" {
                        "user"
                    } else {
                        let pid = val_str(m, &["persona_id"]);
                        if pid.is_empty() { "persona" } else { pid }
                    };
                    let ts = val_str(m, &["created_at"]);
                    let text = val_str(m, &["text"]);
                    let card_line = m.get("action_card").and_then(|c| {
                        if c.is_null() {
                            return None;
                        }
                        Some(format!(
                            "\n  [card {} · {} · {}] {}",
                            val_str(c, &["id"]),
                            val_str(c, &["ref_code"]),
                            val_str(c, &["status"]),
                            val_str(c, &["title"]),
                        ))
                    }).unwrap_or_default();
                    format!("[{ts}] {who}: {text}{card_line}")
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Command::TeamTriggers { .. } => {
            let Some(arr) = val.as_array() else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            if arr.is_empty() {
                return "No triggers found.".to_string();
            }
            arr.iter()
                .map(|t| {
                    let err = val_str(t, &["error"]);
                    let err_part = if err.is_empty() {
                        String::new()
                    } else {
                        format!(" (error: {err})")
                    };
                    format!(
                        "{} [{}] src={} at={} — {}{err_part}",
                        val_str(t, &["id"]),
                        val_str(t, &["status"]),
                        val_str(t, &["source"]),
                        val_str(t, &["created_at"]),
                        val_str(t, &["event"]),
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Command::TeamPost { .. } => {
            let id = val_str(val, &["id"]);
            let pid = val_str(val, &["persona_id"]);
            let card_part = val
                .get("action_card")
                .filter(|c| !c.is_null())
                .map(|c| format!(" with card {} ({})", val_str(c, &["ref_code"]), val_str(c, &["id"])))
                .unwrap_or_default();
            format!("Posted team message {id} as {pid}{card_part}.")
        }
        Command::TeamCardStatus { .. } => {
            let card = val.get("card").unwrap_or(val);
            format!(
                "Card {} ({}) status={}",
                val_str(card, &["id"]),
                val_str(card, &["ref_code"]),
                val_str(card, &["status"]),
            )
        }
        Command::TeamRun { .. } => {
            if let Some(id) = val.get("trigger_id").and_then(Value::as_str) {
                format!(
                    "Triggered run for {}: {id} (status={})",
                    val_str(val, &["persona_id"]),
                    val_str(val, &["status"]),
                )
            } else {
                serde_json::to_string_pretty(val).unwrap_or_default()
            }
        }
        Command::TeamStop { persona, .. } => format!(
            "Stop persona {persona}: stopped={}",
            val_display(val, "stopped")
        ),
        Command::TeamPersonaCreate { .. } => format!(
            "Created persona {}: {} ({}) [runtime={}, enabled={}]",
            val_str(val, &["id"]),
            val_str(val, &["name"]),
            val_str(val, &["role"]),
            val_str(val, &["runtime"]),
            val_display(val, "enabled"),
        ),
        Command::TeamPersonaUpdate { .. } => format!(
            "Updated persona {}: {} ({}) [runtime={}, enabled={}]",
            val_str(val, &["id"]),
            val_str(val, &["name"]),
            val_str(val, &["role"]),
            val_str(val, &["runtime"]),
            val_display(val, "enabled"),
        ),
        Command::TeamPersonaDelete { id, .. } => format!(
            "Deleted persona {id}: deleted={}",
            val_display(val, "deleted")
        ),
        Command::TeamOutcomes { .. } => {
            let summary = val_str(val, &["summary"]);
            let summary_part = if summary.is_empty() {
                String::new()
            } else {
                format!(" — {summary}")
            };
            format!(
                "Outcome for {} [{}]: {}{summary_part}",
                val_str(val, &["chat_id"]),
                val_str(val, &["status"]),
                val_str(val, &["title"]),
            )
        }
        Command::ChatsList { .. } => {
            let Some(arr) = val.as_array() else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            if arr.is_empty() {
                return "No chats found.".to_string();
            }
            arr.iter()
                .map(|c| {
                    let archived_tag = if c.get("archived").and_then(Value::as_bool).unwrap_or(false) {
                        " [archived]"
                    } else {
                        ""
                    };
                    let inbox_state = val_str(c, &["inbox_state"]);
                    let inbox_badge = val_str(c, &["inbox_badge"]);
                    let inbox_tag = match (inbox_state.is_empty(), inbox_badge.is_empty()) {
                        (false, false) => format!(" [inbox:{inbox_state} · {inbox_badge}]"),
                        (false, true) => format!(" [inbox:{inbox_state}]"),
                        (true, false) => format!(" [inbox:{inbox_badge}]"),
                        (true, true) => String::new(),
                    };
                    let proj = val_str(c, &["project_id"]);
                    let proj_tag = if proj.is_empty() {
                        String::new()
                    } else {
                        format!(" proj={proj}")
                    };
                    let summary = val_str(c, &["inbox_summary"]);
                    let summary_suffix = if summary.is_empty() {
                        String::new()
                    } else {
                        format!(" — {summary}")
                    };
                    format!(
                        "{}  [{}/{}]{proj_tag}{inbox_tag}{archived_tag}  {}{summary_suffix}",
                        val_str(c, &["id"]),
                        val_str(c, &["agent_id"]),
                        val_str(c, &["model"]),
                        val_str(c, &["title"]),
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Command::ChatsGet { .. } => {
            let mut lines = vec![format!(
                "{} — {}",
                val_str(val, &["id"]),
                val_str(val, &["title"])
            )];
            lines.push(format!(
                "Agent:    {} ({})",
                val_str(val, &["agent_id"]),
                val_str(val, &["model"])
            ));
            let proj = val_str(val, &["project_id"]);
            if !proj.is_empty() {
                lines.push(format!("Project:  {proj}"));
            }
            let branch = val_str(val, &["branch"]);
            if !branch.is_empty() {
                lines.push(format!("Branch:   {branch}"));
            }
            let wt = val_str(val, &["worktree_path"]);
            if !wt.is_empty() {
                lines.push(format!("Worktree: {wt}"));
            }
            let created_by = val_str(val, &["created_by"]);
            if !created_by.is_empty() {
                lines.push(format!("Owner:    {created_by}"));
            }
            let inbox_state = val_str(val, &["inbox_state"]);
            let inbox_badge = val_str(val, &["inbox_badge"]);
            if !inbox_state.is_empty() || !inbox_badge.is_empty() {
                match (inbox_state.is_empty(), inbox_badge.is_empty()) {
                    (false, false) => lines.push(format!("Inbox:    {inbox_state} ({inbox_badge})")),
                    (false, true) => lines.push(format!("Inbox:    {inbox_state}")),
                    (true, false) => lines.push(format!("Inbox:    {inbox_badge}")),
                    (true, true) => {}
                }
            }
            let inbox_summary = val_str(val, &["inbox_summary"]);
            if !inbox_summary.is_empty() {
                lines.push(format!("Summary:  {inbox_summary}"));
            }
            lines.join("\n")
        }
        Command::ChatsUpdate { .. } => {
            let id = val_str(val, &["id"]);
            let title = val_str(val, &["title"]);
            let agent = val_str(val, &["agent_id"]);
            let model = val_str(val, &["model"]);
            let mut tags = Vec::new();
            if val.get("pinned").and_then(Value::as_bool).unwrap_or(false) {
                tags.push("pinned".to_string());
            }
            if val.get("archived").and_then(Value::as_bool).unwrap_or(false) {
                tags.push("archived".to_string());
            }
            let inbox_state = val_str(val, &["inbox_state"]);
            if !inbox_state.is_empty() {
                tags.push(format!("inbox={inbox_state}"));
            }
            let inbox_badge = val_str(val, &["inbox_badge"]);
            if !inbox_badge.is_empty() {
                tags.push(format!("badge={inbox_badge}"));
            }
            let tag_part = if tags.is_empty() {
                String::new()
            } else {
                format!(" [{}]", tags.join(", "))
            };
            format!("Updated chat {id}: {title} ({agent}/{model}){tag_part}")
        }
        Command::ChatsDelete { chat_id, .. } => format!(
            "Deleted chat {chat_id}: deleted={}",
            val_display(val, "deleted")
        ),
        Command::ChatsCreate { wait, .. } => {
            if *wait {
                let cid = val_str(val, &["chat_id"]);
                let content = val_str(val, &["content"]);
                if cid.is_empty() {
                    content.to_string()
                } else {
                    format!("Chat: {cid}\n\n{content}")
                }
            } else if let Some(chat) = val.get("chat") {
                format!(
                    "Created chat {} and started stream (user_message={}).",
                    val_str(chat, &["id"]),
                    val.get("user_message")
                        .map(|m| val_str(m, &["id"]))
                        .unwrap_or(""),
                )
            } else {
                format!(
                    "Created chat {}: {} ({}/{})",
                    val_str(val, &["id"]),
                    val_str(val, &["title"]),
                    val_str(val, &["agent_id"]),
                    val_str(val, &["model"]),
                )
            }
        }
        Command::ChatsSend { wait, .. } => {
            if *wait {
                val_str(val, &["content"]).to_string()
            } else {
                let cid = val
                    .get("chat")
                    .map(|c| val_str(c, &["id"]))
                    .unwrap_or("");
                let mid = val
                    .get("user_message")
                    .map(|m| val_str(m, &["id"]))
                    .unwrap_or("");
                format!("Sent message {mid} to chat {cid} (stream_started=true).")
            }
        }
        Command::ChatsMessages { .. } => {
            let Some(arr) = val.as_array() else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            if arr.is_empty() {
                return "No messages in chat.".to_string();
            }
            arr.iter()
                .map(|m| {
                    format!(
                        "[{}] {} ({}):\n{}",
                        val_str(m, &["created_at"]),
                        val_str(m, &["role"]),
                        val_str(m, &["id"]),
                        val_str(m, &["content"]),
                    )
                })
                .collect::<Vec<_>>()
                .join("\n\n")
        }
        Command::ChatsDiff { .. } => {
            let avail = val.get("available").and_then(Value::as_bool).unwrap_or(false);
            if !avail {
                let err = val_str(val, &["error"]);
                return if err.is_empty() {
                    "Git diff unavailable.".to_string()
                } else {
                    format!("Git diff unavailable: {err}")
                };
            }
            let branch = val_str(val, &["branch"]);
            let summary = val_str(val, &["summary"]);
            let raw = val_str(val, &["raw_diff"]);
            let mut out = vec![format!("Branch: {branch} — {summary}")];
            if !raw.is_empty() {
                out.push(String::new());
                out.push(raw.to_string());
            }
            out.join("\n")
        }
        Command::ChatsStop { chat_id, .. } => format!(
            "Stop chat {chat_id}: stopped={}",
            val_display(val, "stopped")
        ),
        Command::ChatsHandoff { preview, .. } => {
            if *preview {
                let src = val_str(val, &["source_chat_id"]);
                let summary = val_str(val, &["summary"]);
                let diff_summary = val
                    .get("git_diff")
                    .map(|d| val_str(d, &["summary"]))
                    .unwrap_or("");
                let mut out = vec![format!("Handoff preview for {src}")];
                if !diff_summary.is_empty() {
                    out.push(format!("Git diff: {diff_summary}"));
                }
                if !summary.is_empty() {
                    out.push(String::new());
                    out.push(summary.to_string());
                }
                out.join("\n")
            } else {
                let chat = val.get("chat").unwrap_or(val);
                format!(
                    "Handed off to chat {}: {} ({}/{})",
                    val_str(chat, &["id"]),
                    val_str(chat, &["title"]),
                    val_str(chat, &["agent_id"]),
                    val_str(chat, &["model"]),
                )
            }
        }
        Command::ChatsGuide { .. } => {
            let avail = val.get("available").and_then(Value::as_bool).unwrap_or(false);
            if !avail {
                let err = val_str(val, &["error"]);
                return if err.is_empty() {
                    "Change guide unavailable.".to_string()
                } else {
                    format!("Change guide unavailable: {err}")
                };
            }
            let mut out = vec![format!(
                "{} [source={}, scope={}, risk={}, reversibility={}]",
                val_str(val, &["title"]),
                val_str(val, &["source"]),
                val_str(val, &["scope"]),
                val_str(val, &["overall_risk"]),
                val_str(val, &["overall_reversibility"]),
            )];
            let summary = val_str(val, &["summary"]);
            if !summary.is_empty() {
                out.push(summary.to_string());
            }
            if let Some(chapters) = val.get("chapters").and_then(Value::as_array) {
                for ch in chapters {
                    let files_len = ch
                        .get("files")
                        .and_then(Value::as_array)
                        .map(Vec::len)
                        .unwrap_or(0);
                    out.push(format!(
                        "  [{}] {} ({} files, risk={})",
                        val_str(ch, &["tier"]),
                        val_str(ch, &["title"]),
                        files_len,
                        val_str(ch, &["risk"]),
                    ));
                }
            }
            out.join("\n")
        }
        Command::ChatsFiles { read, .. } => {
            if read.is_some() {
                if let Some(content) = val.get("content").and_then(Value::as_str) {
                    content.to_string()
                } else {
                    format!(
                        "{} ({}, {} bytes; non-text content)",
                        val_str(val, &["display_path", "path"]),
                        val_str(val, &["mime", "viewer_kind"]),
                        val_display(val, "byte_size"),
                    )
                }
            } else {
                let files = val
                    .get("files")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if files.is_empty() {
                    return "No markdown files found for chat.".to_string();
                }
                files
                    .iter()
                    .map(|f| {
                        let open = val_display(f, "open_comment_count");
                        let comments_part = if open.is_empty() || open == "0" {
                            String::new()
                        } else {
                            format!(" ({open} open comments)")
                        };
                        format!(
                            "[{}] {}{comments_part}",
                            val_str(f, &["source"]),
                            val_str(f, &["display_path", "path"]),
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        }
        Command::ChatsDocComments { add, .. } => {
            if *add {
                format!(
                    "Added doc comment {} on {} [{}]: {}",
                    val_str(val, &["id"]),
                    val_str(val, &["file_path"]),
                    val_str(val, &["status"]),
                    val_str(val, &["body"]),
                )
            } else {
                let items = val
                    .get("comments")
                    .and_then(Value::as_array)
                    .or_else(|| val.as_array());
                let Some(comments) = items else {
                    return serde_json::to_string_pretty(val).unwrap_or_default();
                };
                if comments.is_empty() {
                    return "No document comments found.".to_string();
                }
                comments
                    .iter()
                    .map(|c| {
                        let quote = val_str(c, &["quote"]);
                        let quote_part = if quote.is_empty() {
                            String::new()
                        } else {
                            format!(" > {:?}", quote)
                        };
                        format!(
                            "{} [{}] {}{quote_part}: {}",
                            val_str(c, &["id"]),
                            val_str(c, &["status"]),
                            val_str(c, &["file_path"]),
                            val_str(c, &["body"]),
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        }
        Command::ChatsContextReset { chat_id, .. } => format!(
            "Reset context for chat {chat_id}: reset={}, evicted={}",
            val_display(val, "reset"),
            val_display(val, "evicted"),
        ),
        Command::ChatsGitStatus { .. } => {
            let Some(map) = val.as_object() else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            if map.is_empty() {
                return "No chat git PR/merge statuses found.".to_string();
            }
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            keys.into_iter()
                .map(|cid| {
                    let st = &map[cid];
                    let kind = val_str(st, &["kind"]);
                    let branch = val_str(st, &["branch"]);
                    let pr_num = val_display(st, "pr_number");
                    let pr_url = val_str(st, &["pr_url"]);
                    let detail = val_str(st, &["detail"]);
                    let mut extra = Vec::new();
                    if !branch.is_empty() {
                        extra.push(format!("branch={branch}"));
                    }
                    if !pr_num.is_empty() {
                        extra.push(format!("PR #{pr_num}"));
                    }
                    if !pr_url.is_empty() {
                        extra.push(pr_url.to_string());
                    }
                    if !detail.is_empty() {
                        extra.push(detail.to_string());
                    }
                    if extra.is_empty() {
                        format!("{cid}  [{kind}]")
                    } else {
                        format!("{cid}  [{kind}]  {}", extra.join(" · "))
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Command::ProjectsList { .. } => {
            let Some(arr) = val.as_array() else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            if arr.is_empty() {
                return "No projects configured.".to_string();
            }
            arr.iter()
                .map(|p| {
                    format!(
                        "{}  {:<24} {}",
                        val_str(p, &["id"]),
                        val_str(p, &["name"]),
                        val_str(p, &["path"]),
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Command::ProjectsGet { .. } => {
            let mut lines = vec![format!(
                "{} — {}",
                val_str(val, &["id"]),
                val_str(val, &["name"])
            )];
            let path = val_str(val, &["path"]);
            if !path.is_empty() {
                lines.push(format!("Path:        {path}"));
            }
            let color = val_str(val, &["color"]);
            if !color.is_empty() {
                lines.push(format!("Color:       {color}"));
            }
            let desc = val_str(val, &["description"]);
            if !desc.is_empty() {
                lines.push(format!("Description: {desc}"));
            }
            let branch = val_str(val, &["default_branch"]);
            if !branch.is_empty() {
                lines.push(format!("Branch:      {branch}"));
            }
            lines.join("\n")
        }
        Command::ProjectsCreate { .. } => format!(
            "Created project {}: {} ({})",
            val_str(val, &["id"]),
            val_str(val, &["name"]),
            val_str(val, &["path"]),
        ),
        Command::ProjectsUpdate { .. } => format!(
            "Updated project {}: {} ({})",
            val_str(val, &["id"]),
            val_str(val, &["name"]),
            val_str(val, &["path"]),
        ),
        Command::ProjectsDelete { project_id, .. } => format!(
            "Deleted project {project_id}: deleted={}",
            val_display(val, "deleted")
        ),
        Command::ProjectsBranches { .. } => {
            let cur = val_str(val, &["current_branch"]);
            let branches = val
                .get("branches")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if branches.is_empty() {
                let err = val_str(val, &["error"]);
                return if err.is_empty() {
                    "No git branches found.".to_string()
                } else {
                    format!("Branches unavailable: {err}")
                };
            }
            branches
                .iter()
                .filter_map(Value::as_str)
                .map(|b| {
                    if b == cur {
                        format!("* {b}")
                    } else {
                        format!("  {b}")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Command::AgentsList { .. } => {
            let Some(arr) = val.as_array() else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            if arr.is_empty() {
                return "No agents configured.".to_string();
            }
            arr.iter()
                .map(|a| {
                    format!(
                        "{:<14} {:<22} transport={:<10} enabled={:<5} available={:<5} model={}",
                        val_str(a, &["id"]),
                        val_str(a, &["name"]),
                        val_str(a, &["transport"]),
                        val_display(a, "enabled"),
                        val_display(a, "available"),
                        val_str(a, &["default_model"]),
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Command::ModelsList { .. } => {
            let mut out = Vec::new();
            for key in ["antigravity", "claude_code"] {
                if let Some(group) = val.get(key) {
                    let prov = val_str(group, &["provider"]);
                    let avail = val_display(group, "available");
                    out.push(format!("{prov} (available={avail}):"));
                    if let Some(models) = group.get("models").and_then(Value::as_array) {
                        for m in models {
                            let def = if m.get("is_default").and_then(Value::as_bool).unwrap_or(false)
                            {
                                " [default]"
                            } else {
                                ""
                            };
                            out.push(format!(
                                "  {:<32} {}{def}",
                                val_str(m, &["id"]),
                                val_str(m, &["name"])
                            ));
                        }
                    }
                }
            }
            if out.is_empty() {
                serde_json::to_string_pretty(val).unwrap_or_default()
            } else {
                out.join("\n")
            }
        }
        Command::SkillsList { .. } => {
            let skills = val
                .get("skills")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if skills.is_empty() {
                return "No skills found.".to_string();
            }
            skills
                .iter()
                .map(|sk| {
                    format!(
                        "/{:<22} [{}] {}",
                        val_str(sk, &["name"]),
                        val_str(sk, &["source"]),
                        val_str(sk, &["description"]),
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Command::Search { .. } => {
            let chats = val
                .get("chats")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let messages = val
                .get("messages")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if chats.is_empty() && messages.is_empty() {
                return "No matching chats or messages found.".to_string();
            }
            let mut out = Vec::new();
            if !chats.is_empty() {
                out.push(format!("Chats ({}):", chats.len()));
                for c in &chats {
                    let preview = val_str(c, &["last_message_preview"]);
                    let suffix = if preview.is_empty() {
                        String::new()
                    } else {
                        format!(" — {preview}")
                    };
                    out.push(format!(
                        "  {}  {}{suffix}",
                        val_str(c, &["id"]),
                        val_str(c, &["title"]),
                    ));
                }
            }
            if !messages.is_empty() {
                if !out.is_empty() {
                    out.push(String::new());
                }
                out.push(format!("Messages ({}):", messages.len()));
                for m in &messages {
                    out.push(format!(
                        "  {} [{}] ({}) {}",
                        val_str(m, &["chat_id"]),
                        val_str(m, &["role"]),
                        val_str(m, &["chat_title"]),
                        val_str(m, &["snippet"]),
                    ));
                }
            }
            out.join("\n")
        }
        Command::TerminalsList { .. } => {
            let items = val
                .get("sessions")
                .and_then(Value::as_array)
                .or_else(|| val.as_array());
            let Some(sessions) = items else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            if sessions.is_empty() {
                return "No terminal sessions found.".to_string();
            }
            sessions
                .iter()
                .map(|t| {
                    let chat_id = val_str(t, &["chat_id"]);
                    let chat_part = if chat_id.is_empty() {
                        String::new()
                    } else {
                        format!(" chat={chat_id}")
                    };
                    format!(
                        "{}  [{}]{chat_part}  {}",
                        val_str(t, &["id"]),
                        val_str(t, &["status"]),
                        val_str(t, &["cwd"]),
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Command::TerminalsCreate { .. } => format!(
            "Created terminal {} [{}] cwd={}",
            val_str(val, &["id"]),
            val_str(val, &["status"]),
            val_str(val, &["cwd"]),
        ),
        Command::TerminalsDelete { id, .. } => format!(
            "Deleted terminal {id}: ok={}",
            val_display(val, "ok")
        ),
        Command::TerminalsBuffer { .. } => {
            let b64 = val_str(val, &["data_b64"]);
            if b64.is_empty() {
                return format!(
                    "(empty buffer; status={})",
                    val_str(val, &["status"])
                );
            }
            match BASE64_STANDARD.decode(b64) {
                Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                Err(_) => b64.to_string(),
            }
        }
        Command::TerminalsInput { id, .. } => format!(
            "Sent input to terminal {id}: ok={}",
            val_display(val, "ok")
        ),
        Command::ApprovalsList { .. } => {
            let Some(arr) = val.as_array() else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            if arr.is_empty() {
                return "No approval requests found.".to_string();
            }
            arr.iter()
                .map(|a| {
                    format!(
                        "{}  [{}] {}/{} — {}",
                        val_str(a, &["id"]),
                        val_str(a, &["status"]),
                        val_str(a, &["source"]),
                        val_str(a, &["action"]),
                        val_str(a, &["summary"]),
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Command::PermissionsList { .. } => {
            let Some(arr) = val.as_array() else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            if arr.is_empty() {
                return "No pending permission requests.".to_string();
            }
            arr.iter()
                .map(|p| {
                    format!(
                        "{}  chat={} agent={} [{}] {}",
                        val_str(p, &["id"]),
                        val_str(p, &["chat_id"]),
                        val_str(p, &["agent_id"]),
                        val_str(p, &["kind"]),
                        val_str(p, &["title"]),
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Command::SettingsGet { .. } => {
            let Some(obj) = val.as_object() else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            let mut keys: Vec<&String> = obj.keys().collect();
            keys.sort();
            keys.into_iter()
                .map(|k| {
                    let v = &obj[k];
                    let rendered = if k.contains("key") || k.contains("token") {
                        let non_empty = v
                            .as_str()
                            .map(|s| !s.trim().is_empty())
                            .unwrap_or(false);
                        if non_empty { "(set)".to_string() } else { "(unset)".to_string() }
                    } else {
                        match v {
                            Value::String(s) => s.clone(),
                            other => other.to_string(),
                        }
                    };
                    format!("{k:<34} {rendered}")
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Command::Usage { provider, .. } => {
            if let Some(p) = provider {
                format_usage_provider(p, val)
            } else {
                let mut sections = Vec::new();
                for key in ["antigravity", "claude"] {
                    if let Some(sub) = val.get(key) {
                        sections.push(format_usage_provider(key, sub));
                    }
                }
                if sections.is_empty() {
                    serde_json::to_string_pretty(val).unwrap_or_default()
                } else {
                    sections.join("\n\n")
                }
            }
        }
        Command::UiState { .. } => {
            let fields = [
                ("workspace_view", "Workspace"),
                ("sidebar_tab", "Sidebar"),
                ("active_chat_id", "Active Chat"),
                ("split_chat_id", "Split Chat"),
                ("active_drawer", "Drawer"),
                ("active_clank_id", "Clank"),
                ("updated_at", "Updated"),
            ];
            let mut lines = Vec::new();
            for (key, label) in fields {
                let v = val_str(val, &[key]);
                if !v.is_empty() {
                    lines.push(format!("{label:<12} {v}"));
                }
            }
            if lines.is_empty() {
                "UI state is empty (no frontend snapshot reported yet).".to_string()
            } else {
                lines.join("\n")
            }
        }
        Command::UiOpen {
            target,
            id,
            drawer,
            split,
            ..
        } => {
            let mut parts = vec![format!("target={target}")];
            if let Some(i) = id {
                parts.push(format!("id={i}"));
            }
            if let Some(d) = drawer {
                parts.push(format!("drawer={d}"));
            }
            if let Some(sp) = split {
                parts.push(format!("split={sp}"));
            }
            format!("Sent UI open command ({}).", parts.join(", "))
        }
        Command::UiToast { message, tone, .. } => {
            let t = tone.as_deref().unwrap_or("info");
            format!("Sent UI toast [{t}]: {message}")
        }
        Command::WorkList { .. } => {
            let Some(items) = val.get("items").and_then(Value::as_array) else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            if items.is_empty() {
                return "No work items on the Work Board.".to_string();
            }
            let mut lines = Vec::with_capacity(items.len());
            for item in items {
                let id = val_str(item, &["id"]);
                let status = val_str(item, &["status"]);
                let title = val_str(item, &["title"]);
                let keys = item
                    .get("linear_keys")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(",")
                    })
                    .unwrap_or_default();
                let key_part = if keys.is_empty() {
                    String::new()
                } else {
                    format!(" [{keys}]")
                };
                lines.push(format!("{id} ({status}){key_part} {title}"));
            }
            lines.join("\n")
        }
        Command::WorkGet { .. } => {
            let Some(item) = val.get("item") else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            let id = val_str(item, &["id"]);
            let status = val_str(item, &["status"]);
            let title = val_str(item, &["title"]);
            let summary = val_str(item, &["summary"]);
            let mut out = vec![format!("{id} [{status}] {title}")];
            if !summary.is_empty() {
                out.push(format!("Summary: {summary}"));
            }
            if let Some(notes) = val.get("notes").and_then(Value::as_array) {
                if !notes.is_empty() {
                    out.push("Notes:".to_string());
                    for n in notes {
                        out.push(format!(
                            "  - {}: {}",
                            val_str(n, &["author"]),
                            val_str(n, &["text"])
                        ));
                    }
                }
            }
            out.join("\n")
        }
        Command::WorkUpsert { .. } | Command::WorkDone { .. } => {
            let id = val_str(val, &["id"]);
            let status = val_str(val, &["status"]);
            let title = val_str(val, &["title"]);
            format!("Saved work item {id} [{status}]: {title}")
        }
        Command::WorkNote { id, .. } => {
            format!("Added note to work item {id}.")
        }
        Command::WorkCheck { .. } => {
            let Some(overlaps) = val.get("overlaps").and_then(Value::as_array) else {
                return serde_json::to_string_pretty(val).unwrap_or_default();
            };
            if overlaps.is_empty() {
                return "No overlapping work in flight.".to_string();
            }
            overlaps
                .iter()
                .map(|m| {
                    format!(
                        "- {} [{}]: {} ({})",
                        val_str(m, &["work_item_id"]),
                        val_str(m, &["kind"]),
                        val_str(m, &["title"]),
                        val_str(m, &["reason"])
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        Command::WorkDelete { id, .. } => format!("Deleted work item {id}."),
    }
}

fn format_usage_provider(provider: &str, val: &Value) -> String {
    let avail = val.get("available").and_then(Value::as_bool).unwrap_or(false);
    let mut out = vec![format!("{provider} (available={avail}):")];
    if let Some(err) = val.get("error").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        out.push(format!("  error: {err}"));
    }
    if let Some(groups) = val.get("groups").and_then(Value::as_array) {
        for g in groups {
            let gname = val_str(g, &["name"]);
            if !gname.is_empty() {
                out.push(format!("  {gname}:"));
            }
            if let Some(buckets) = g.get("buckets").and_then(Value::as_array) {
                for b in buckets {
                    let bname = val_str(b, &["name", "id"]);
                    let window = val_str(b, &["window"]);
                    let rem = b
                        .get("remaining_pct")
                        .and_then(Value::as_f64)
                        .map(|n| format!("{n:.0}%"))
                        .unwrap_or_else(|| val_display(b, "remaining_pct"));
                    let reset = val_str(b, &["reset_time"]);
                    let reset_part = if reset.is_empty() {
                        String::new()
                    } else {
                        format!(" resets={reset}")
                    };
                    out.push(format!("    {bname:<24} [{window}] remaining={rem}{reset_part}"));
                }
            }
        }
    }
    out.join("\n")
}

fn format_grok_bot_request(val: &Value) -> String {
    let id = val_str(val, &["id"]);
    let bot_name = {
        let name = val_str(val, &["bot_name"]);
        if name.is_empty() {
            val_str(val, &["bot_id"])
        } else {
            name
        }
    };
    let status = val_str(val, &["status"]);
    let summary = val_str(val, &["summary"]);
    let answer = val_str(val, &["answer"]);
    let error = val_str(val, &["error"]);
    let target_persona = val_str(val, &["target_persona_id"]);
    let triggered_id = val_str(val, &["triggered_id"]);

    let mut out = Vec::new();
    if !id.is_empty() {
        out.push(format!("Request:   {id}"));
    }
    if !bot_name.is_empty() {
        out.push(format!("Bot:       {bot_name}"));
    }
    if !status.is_empty() {
        out.push(format!("Status:    {status}"));
    }
    if !triggered_id.is_empty() {
        if target_persona.is_empty() {
            out.push(format!("Triggered: {triggered_id}"));
        } else {
            out.push(format!("Triggered: {triggered_id} (persona: {target_persona})"));
        }
    }
    if !error.is_empty() {
        out.push(format!("Error:     {error}"));
    }
    if !summary.is_empty() {
        out.push(format!("Summary:   {summary}"));
    }
    if !answer.is_empty() {
        if !out.is_empty() {
            out.push(String::new());
        }
        out.push(answer.to_string());
    } else if summary.is_empty() {
        if let Some(resp_data) = val.get("response_data").filter(|v| !v.is_null()) {
            if let Ok(pretty) = serde_json::to_string_pretty(resp_data) {
                if !out.is_empty() {
                    out.push(String::new());
                }
                out.push(format!("Response data:\n{pretty}"));
            }
        }
    }
    if status == "pending" && !id.is_empty() {
        out.push(format!("Check status with: clankers grok-bot status {id}"));
    }
    if out.is_empty() {
        serde_json::to_string_pretty(val).unwrap_or_default()
    } else {
        out.join("\n")
    }
}

fn read_all_stdin() -> Result<String, String> {
    let mut s = String::new();
    std::io::stdin()
        .read_to_string(&mut s)
        .map_err(|e| format!("Failed to read stdin: {e}"))?;
    Ok(s)
}

fn read_text_source(path_or_dash: &str, label: &str) -> Result<String, String> {
    if path_or_dash == "-" {
        read_all_stdin()
    } else {
        std::fs::read_to_string(path_or_dash)
            .map_err(|e| format!("Failed to read {label} `{path_or_dash}`: {e}"))
    }
}

fn parse_context_items_json(raw: &str) -> Result<Vec<Value>, String> {
    let val: Value = serde_json::from_str(raw)
        .map_err(|e| format!("Invalid --context-json: {e}"))?;
    match val {
        Value::Array(arr) => {
            if arr.iter().any(|v| !v.is_object()) {
                return Err("Invalid --context-json: array elements must be JSON objects.".into());
            }
            Ok(arr)
        }
        Value::Object(_) => Ok(vec![val]),
        _ => Err("Invalid --context-json: expected a JSON object or array of objects.".into()),
    }
}

#[derive(Debug)]
struct CliError {
    message: String,
    exit_code: u8,
}

impl CliError {
    fn general(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            exit_code: 1,
        }
    }

    fn timeout(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            exit_code: 2,
        }
    }
}

impl From<String> for CliError {
    fn from(message: String) -> Self {
        Self::general(message)
    }
}

async fn send_json_request(
    mut req_builder: reqwest::RequestBuilder,
    token: Option<&str>,
    base_url: &str,
) -> Result<Value, CliError> {
    if let Some(tok) = token {
        req_builder = req_builder.bearer_auth(tok);
    }
    let response = req_builder
        .send()
        .await
        .map_err(|e| CliError::general(format!("Failed to reach Clankers backend at {base_url}: {e}")))?;

    let status = response.status();
    let body_text = response
        .text()
        .await
        .map_err(|e| CliError::general(format!("Failed to read response body: {e}")))?;

    if !status.is_success() {
        return Err(CliError::general(format_error_response(status, &body_text)));
    }

    if body_text.trim().is_empty() {
        Ok(json!({}))
    } else {
        Ok(serde_json::from_str(&body_text).unwrap_or_else(|_| Value::String(body_text)))
    }
}

fn find_reply_after_user_message(messages: &[Value], user_msg_id: Option<&str>) -> Option<Value> {
    let slice = if let Some(uid) = user_msg_id.filter(|s| !s.is_empty()) {
        let pos = messages
            .iter()
            .rposition(|m| m.get("id").and_then(Value::as_str) == Some(uid))?;
        &messages[pos + 1..]
    } else {
        messages
    };
    slice
        .iter()
        .rev()
        .find(|m| m.get("role").and_then(Value::as_str) == Some("assistant"))
        .cloned()
}

async fn wait_for_chat_stream(
    client: &reqwest::Client,
    base_url: &str,
    token: Option<&str>,
    chat_id: &str,
    after_user_msg_id: Option<&str>,
    timeout_secs: u64,
) -> Result<Value, CliError> {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        let streams = send_json_request(
            client.get(format!("{base_url}/api/streams")),
            token,
            base_url,
        )
        .await?;
        let still_streaming = streams
            .as_array()
            .map(|arr| {
                arr.iter()
                    .any(|s| s.get("chat_id").and_then(Value::as_str) == Some(chat_id))
            })
            .unwrap_or(false);
        if !still_streaming {
            break;
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(CliError::timeout(format!(
                "Timed out waiting for chat `{chat_id}` after {timeout_secs}s"
            )));
        }
        let remaining = deadline.saturating_duration_since(now);
        tokio::time::sleep(Duration::from_millis(500).min(remaining)).await;
    }

    let enc = encode_path_segment(chat_id);
    let messages = send_json_request(
        client.get(format!("{base_url}/api/chats/{enc}/messages")),
        token,
        base_url,
    )
    .await?;
    let arr = messages.as_array().map(Vec::as_slice).unwrap_or(&[]);
    find_reply_after_user_message(arr, after_user_msg_id)
        .ok_or_else(|| CliError::general("turn produced no reply (see chat for error)"))
}

fn format_output(cmd: &Command, val: &Value, json_output: bool) -> Result<String, CliError> {
    if json_output {
        serde_json::to_string_pretty(val)
            .map_err(|e| CliError::general(format!("Failed to format JSON output: {e}")))
    } else {
        Ok(format_human_output(cmd, val))
    }
}

async fn resolve_swarm_id(
    explicit: Option<&str>,
    client: &reqwest::Client,
    base_url: &str,
    token: Option<&str>,
) -> Result<String, String> {
    if let Some(id) = explicit {
        if !id.trim().is_empty() {
            return Ok(id.trim().to_string());
        }
    }
    let active_chat_id = env::var("CLANKERS_CHAT_ID")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let mut req = client.get(format!("{base_url}/api/swarms"));
    if let Some(ref cid) = active_chat_id {
        req = req.query(&[("chat_id", cid.as_str())]);
    }
    if let Some(tok) = token {
        req = req.bearer_auth(tok);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Failed to reach Clankers backend at {base_url}: {e}"))?;
    let list: Vec<Value> = resp
        .json()
        .await
        .map_err(|e| format!("Failed to parse swarms list: {e}"))?;

    if let Some(ref cid) = active_chat_id {
        if let Some(found) = list
            .iter()
            .find(|s| s.get("status").and_then(Value::as_str).unwrap_or("") != "stopped")
        {
            if let Some(id) = found.get("id").and_then(Value::as_str) {
                return Ok(id.to_string());
            }
        }
        return Err(format!(
            "No active clank found for chat `{cid}`; create one with `clankers clank init` or pass `--clank <id>`."
        ));
    }

    let cwd = env::current_dir()
        .ok()
        .and_then(|p| std::fs::canonicalize(p).ok())
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();

    if let Some(found) = list.iter().find(|s| {
        let status = s.get("status").and_then(Value::as_str).unwrap_or("");
        let root = s.get("repo_root").and_then(Value::as_str).unwrap_or("");
        status != "stopped" && !root.is_empty() && (cwd.starts_with(root) || cwd == root)
    }) {
        if let Some(id) = found.get("id").and_then(Value::as_str) {
            return Ok(id.to_string());
        }
    }

    let live: Vec<&Value> = list
        .iter()
        .filter(|s| s.get("status").and_then(Value::as_str).unwrap_or("") != "stopped")
        .collect();
    if live.len() == 1 {
        if let Some(id) = live[0].get("id").and_then(Value::as_str) {
            return Ok(id.to_string());
        }
    }

    Err("No active clank found for this directory; create one with `clankers clank init` or pass `--clank <id>`.".to_string())
}

fn command_http_timeout(cmd: &Command) -> Duration {
    let is_mutating = matches!(
        cmd,
        Command::LinearComment { .. }
            | Command::LinearUpdate { .. }
            | Command::SlackPost { .. }
            | Command::BrowserCapture { .. }
    );
    match cmd {
        Command::SwarmWait { timeout, .. } => Duration::from_secs(timeout.saturating_add(15)),
        Command::GrokBotAsk {
            wait: true,
            timeout,
            ..
        } => Duration::from_secs(timeout.saturating_add(30).max(60)),
        Command::GrokBotAsk { wait: false, .. } => Duration::from_secs(60),
        Command::ChatsGuide { generate: true, .. } => Duration::from_secs(MUTATION_TIMEOUT_SECS),
        _ if is_mutating => Duration::from_secs(MUTATION_TIMEOUT_SECS),
        _ => Duration::from_secs(READ_TIMEOUT_SECS),
    }
}

async fn execute(cmd: Command) -> Result<String, CliError> {
    let raw_api_url = non_empty_env("CLANKERS_API_URL")
        .unwrap_or_else(|| DEFAULT_API_URL.to_string());
    let base_url = validate_api_url(&raw_api_url, allow_remote_api_enabled())?;
    let token = resolve_token();

    let timeout = command_http_timeout(&cmd);

    let client = reqwest::Client::builder()
        .timeout(timeout)
        .build()
        .map_err(|e| format!("Failed to initialize HTTP client: {e}"))?;

    // Multi-step and client-filtered commands
    match &cmd {
        Command::TeamPersonas { json } => {
            let state_val = send_json_request(
                client.get(format!("{base_url}/api/team/state")),
                token.as_deref(),
                &base_url,
            )
            .await?;
            let personas = state_val
                .get("personas")
                .cloned()
                .unwrap_or_else(|| Value::Array(vec![]));
            return format_output(&cmd, &personas, *json);
        }
        Command::TeamMessages {
            persona,
            limit,
            json,
        } => {
            let state_val = send_json_request(
                client.get(format!("{base_url}/api/team/state")),
                token.as_deref(),
                &base_url,
            )
            .await?;
            let mut msgs: Vec<Value> = state_val
                .get("messages")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if let Some(pid) = persona.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                msgs.retain(|m| m.get("persona_id").and_then(Value::as_str) == Some(pid));
            }
            if msgs.len() > *limit {
                msgs = msgs.split_off(msgs.len() - *limit);
            }
            return format_output(&cmd, &Value::Array(msgs), *json);
        }
        Command::ChatsList {
            project,
            inbox,
            archived,
            limit,
            json,
        } => {
            let mut req = client.get(format!("{base_url}/api/chats"));
            if *inbox {
                req = req.query(&[("inbox", "true")]);
            }
            let val = send_json_request(req, token.as_deref(), &base_url).await?;
            let mut chats = val.as_array().cloned().unwrap_or_default();
            if *inbox {
                chats.retain(|c| {
                    c.get("inbox_state").and_then(Value::as_str) == Some("pending")
                });
            }
            if let Some(pid) = project.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                chats.retain(|c| c.get("project_id").and_then(Value::as_str) == Some(pid));
            }
            if !*archived {
                chats.retain(|c| !c.get("archived").and_then(Value::as_bool).unwrap_or(false));
            }
            chats.truncate(*limit);
            return format_output(&cmd, &Value::Array(chats), *json);
        }
        Command::ChatsMessages {
            chat_id,
            limit,
            json,
        } => {
            let enc = encode_path_segment(chat_id);
            let val = send_json_request(
                client.get(format!("{base_url}/api/chats/{enc}/messages")),
                token.as_deref(),
                &base_url,
            )
            .await?;
            let mut msgs = val.as_array().cloned().unwrap_or_default();
            if msgs.len() > *limit {
                msgs = msgs.split_off(msgs.len() - *limit);
            }
            return format_output(&cmd, &Value::Array(msgs), *json);
        }
        Command::ChatsCreate {
            title,
            project,
            branch,
            worktree,
            agent,
            model,
            inbox,
            inbox_badge,
            inbox_summary,
            draft_prompt,
            draft_prompt_file,
            prompt,
            prompt_file,
            context_json,
            wait,
            timeout: wait_timeout,
            json,
        } => {
            let prompt_text = if let Some(p) = prompt {
                Some(p.clone())
            } else if let Some(pf) = prompt_file {
                Some(read_text_source(pf, "prompt file")?)
            } else {
                None
            };
            let draft_prompt_text = if let Some(dp) = draft_prompt {
                Some(dp.clone())
            } else if let Some(dpf) = draft_prompt_file {
                Some(read_text_source(dpf, "draft prompt file")?)
            } else {
                None
            };
            let ctx_items = if let Some(cj) = context_json {
                Some(parse_context_items_json(cj)?)
            } else {
                None
            };

            let mut create_body = Map::new();
            if let Some(t) = title {
                create_body.insert("title".into(), Value::String(t.clone()));
            }
            if let Some(p) = project {
                create_body.insert("project_id".into(), Value::String(p.clone()));
            }
            if let Some(b) = branch {
                create_body.insert("branch".into(), Value::String(b.clone()));
            }
            if *worktree {
                create_body.insert("use_worktree".into(), Value::Bool(true));
            }
            if let Some(a) = agent {
                create_body.insert("agent_id".into(), Value::String(a.clone()));
            }
            if let Some(m) = model {
                create_body.insert("model".into(), Value::String(m.clone()));
            }
            if *inbox || draft_prompt_text.is_some() {
                create_body.insert("inbox_state".into(), Value::String("pending".to_string()));
            }
            if let Some(badge) = inbox_badge {
                create_body.insert("inbox_badge".into(), Value::String(badge.clone()));
            }
            if let Some(summary) = inbox_summary {
                create_body.insert("inbox_summary".into(), Value::String(summary.clone()));
            }
            if let Some(dp) = draft_prompt_text {
                create_body.insert("inbox_draft_prompt".into(), Value::String(dp));
            }
            if prompt_text.is_none() {
                if let Some(items) = ctx_items.clone() {
                    create_body.insert("inbox_context_items".into(), Value::Array(items));
                }
            }

            let created = send_json_request(
                client
                    .post(format!("{base_url}/api/chats"))
                    .json(&Value::Object(create_body)),
                token.as_deref(),
                &base_url,
            )
            .await?;

            let Some(prompt_content) = prompt_text else {
                return format_output(&cmd, &created, *json);
            };

            let chat_id = created
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| "Backend returned chat without id".to_string())?
                .to_string();
            let enc = encode_path_segment(&chat_id);
            let mut send_body = Map::new();
            send_body.insert("content".into(), Value::String(prompt_content));
            if let Some(m) = model {
                send_body.insert("model".into(), Value::String(m.clone()));
            }
            if let Some(a) = agent {
                send_body.insert("agent_id".into(), Value::String(a.clone()));
            }
            if let Some(items) = ctx_items {
                send_body.insert("context_items".into(), Value::Array(items));
            }

            let send_resp = send_json_request(
                client
                    .post(format!("{base_url}/api/chats/{enc}/messages"))
                    .json(&Value::Object(send_body)),
                token.as_deref(),
                &base_url,
            )
            .await?;

            if *wait {
                let user_msg_id = send_resp
                    .get("user_message")
                    .and_then(|m| m.get("id"))
                    .and_then(Value::as_str);
                let last_msg = wait_for_chat_stream(
                    &client,
                    &base_url,
                    token.as_deref(),
                    &chat_id,
                    user_msg_id,
                    *wait_timeout,
                )
                .await?;
                return format_output(&cmd, &last_msg, *json);
            }
            return format_output(&cmd, &send_resp, *json);
        }
        Command::ChatsSend {
            chat_id,
            text,
            file,
            model,
            agent,
            context_json,
            wait,
            timeout: wait_timeout,
            json,
        } => {
            let content = if let Some(t) = text {
                t.clone()
            } else if let Some(f) = file {
                read_text_source(f, "message file")?
            } else {
                return Err(CliError::general("Missing --text or --file."));
            };
            let ctx_items = if let Some(cj) = context_json {
                Some(parse_context_items_json(cj)?)
            } else {
                None
            };

            let enc = encode_path_segment(chat_id);
            let mut send_body = Map::new();
            send_body.insert("content".into(), Value::String(content));
            if let Some(m) = model {
                send_body.insert("model".into(), Value::String(m.clone()));
            }
            if let Some(a) = agent {
                send_body.insert("agent_id".into(), Value::String(a.clone()));
            }
            if let Some(items) = ctx_items {
                send_body.insert("context_items".into(), Value::Array(items));
            }

            let send_resp = send_json_request(
                client
                    .post(format!("{base_url}/api/chats/{enc}/messages"))
                    .json(&Value::Object(send_body)),
                token.as_deref(),
                &base_url,
            )
            .await?;

            if *wait {
                let user_msg_id = send_resp
                    .get("user_message")
                    .and_then(|m| m.get("id"))
                    .and_then(Value::as_str);
                let last_msg = wait_for_chat_stream(
                    &client,
                    &base_url,
                    token.as_deref(),
                    chat_id,
                    user_msg_id,
                    *wait_timeout,
                )
                .await?;
                return format_output(&cmd, &last_msg, *json);
            }
            return format_output(&cmd, &send_resp, *json);
        }
        Command::ChatsHandoff {
            chat_id,
            preview,
            title,
            model,
            agent,
            project,
            branch,
            worktree,
            json,
        } => {
            let enc = encode_path_segment(chat_id);
            if *preview {
                let resp = send_json_request(
                    client.post(format!("{base_url}/api/chats/{enc}/handoff/preview")),
                    token.as_deref(),
                    &base_url,
                )
                .await?;
                return format_output(&cmd, &resp, *json);
            }
            let target_agent_id = if let Some(a) = agent {
                a.clone()
            } else {
                let src_chat = send_json_request(
                    client.get(format!("{base_url}/api/chats/{enc}")),
                    token.as_deref(),
                    &base_url,
                )
                .await?;
                src_chat
                    .get("agent_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("agy")
                    .to_string()
            };
            let mut body = Map::new();
            body.insert("target_agent_id".into(), Value::String(target_agent_id));
            if let Some(m) = model {
                body.insert("target_model".into(), Value::String(m.clone()));
            }
            if let Some(t) = title {
                body.insert("title".into(), Value::String(t.clone()));
            }
            body.insert("include_git_diff".into(), Value::Bool(true));

            let mut resp = send_json_request(
                client
                    .post(format!("{base_url}/api/chats/{enc}/handoff"))
                    .json(&Value::Object(body)),
                token.as_deref(),
                &base_url,
            )
            .await?;

            if project.is_some() || branch.is_some() || *worktree {
                if let Some(new_id) = resp
                    .get("chat")
                    .and_then(|c| c.get("id"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
                {
                    let new_enc = encode_path_segment(&new_id);
                    let mut patch = Map::new();
                    if let Some(p) = project {
                        patch.insert("project_id".into(), Value::String(p.clone()));
                    }
                    if let Some(b) = branch {
                        patch.insert("branch".into(), Value::String(b.clone()));
                    }
                    if *worktree {
                        patch.insert("use_worktree".into(), Value::Bool(true));
                    }
                    let updated_chat = send_json_request(
                        client
                            .patch(format!("{base_url}/api/chats/{new_enc}"))
                            .json(&Value::Object(patch)),
                        token.as_deref(),
                        &base_url,
                    )
                    .await?;
                    if let Some(obj) = resp.as_object_mut() {
                        obj.insert("chat".into(), updated_chat);
                    }
                }
            }
            return format_output(&cmd, &resp, *json);
        }
        Command::Search { query, limit, json } => {
            let mut val = send_json_request(
                client
                    .get(format!("{base_url}/api/search"))
                    .query(&[("q", query.as_str())]),
                token.as_deref(),
                &base_url,
            )
            .await?;
            if let Some(max) = limit {
                if let Some(chats) = val.get_mut("chats").and_then(Value::as_array_mut) {
                    chats.truncate(*max);
                }
                if let Some(msgs) = val.get_mut("messages").and_then(Value::as_array_mut) {
                    msgs.truncate(*max);
                }
            }
            return format_output(&cmd, &val, *json);
        }
        Command::Usage {
            provider: None,
            json,
        } => {
            let agy = send_json_request(
                client.get(format!("{base_url}/api/integrations/antigravity/usage")),
                token.as_deref(),
                &base_url,
            )
            .await?;
            let claude = send_json_request(
                client.get(format!("{base_url}/api/integrations/claude/usage")),
                token.as_deref(),
                &base_url,
            )
            .await?;
            let combined = json!({
                "antigravity": agy,
                "claude": claude,
            });
            return format_output(&cmd, &combined, *json);
        }
        _ => {}
    }

    let (json_output, req_builder) = match &cmd {
        Command::LinearList {
            query,
            status,
            json,
        } => {
            let mut params: Vec<(&str, String)> = Vec::new();
            if let Some(q) = query {
                params.push(("q", q.clone()));
            }
            if let Some(s) = status {
                params.push(("status", s.clone()));
            }
            let url = format!("{base_url}/api/integrations/linear/issues");
            (*json, client.get(url).query(&params))
        }
        Command::LinearGet { issue_id, json } => {
            let id = encode_path_segment(issue_id);
            let url = format!("{base_url}/api/integrations/linear/issues/{id}");
            (*json, client.get(url))
        }
        Command::LinearComment {
            issue_id,
            body,
            json,
        } => {
            let id = encode_path_segment(issue_id);
            let url = format!("{base_url}/api/integrations/linear/issues/{id}/comments");
            (*json, client.post(url).json(&json!({ "body": body })))
        }
        Command::LinearUpdate {
            issue_id,
            status,
            priority,
            title,
            json,
        } => {
            let id = encode_path_segment(issue_id);
            let url = format!("{base_url}/api/integrations/linear/issues/{id}");
            let mut payload = Map::new();
            if let Some(s) = status {
                payload.insert("status".to_string(), Value::String(s.clone()));
            }
            if let Some(p) = priority {
                payload.insert("priority".to_string(), Value::String(p.clone()));
            }
            if let Some(t) = title {
                payload.insert("title".to_string(), Value::String(t.clone()));
            }
            (*json, client.patch(url).json(&Value::Object(payload)))
        }
        Command::SlackChannels { json } => {
            let url = format!("{base_url}/api/integrations/slack/channels");
            (*json, client.get(url))
        }
        Command::SlackHistory {
            channel,
            thread,
            limit,
            json,
        } => {
            let ch = encode_path_segment(channel);
            let mut params: Vec<(&str, String)> = Vec::new();
            if let Some(ts) = thread {
                params.push(("thread_ts", ts.clone()));
            }
            if let Some(n) = limit {
                params.push(("limit", n.to_string()));
            }
            let url = format!("{base_url}/api/integrations/slack/channels/{ch}/history");
            (*json, client.get(url).query(&params))
        }
        Command::SlackPost {
            channel,
            text,
            thread,
            json,
        } => {
            let url = format!("{base_url}/api/integrations/slack/messages");
            let mut payload = Map::new();
            payload.insert("channel".to_string(), Value::String(channel.clone()));
            payload.insert("text".to_string(), Value::String(text.clone()));
            if let Some(ts) = thread {
                payload.insert("thread_ts".to_string(), Value::String(ts.clone()));
            }
            (*json, client.post(url).json(&Value::Object(payload)))
        }
        Command::GrokBotList { json } => {
            let url = format!("{base_url}/api/integrations/grok-bot/bots");
            (*json, client.get(url))
        }
        Command::GrokBotAsk {
            bot,
            prompt,
            payload,
            trigger_bot,
            wait,
            timeout: wait_timeout,
            json,
        } => {
            let bot_enc = encode_path_segment(bot);
            let url = format!("{base_url}/api/integrations/grok-bot/bots/{bot_enc}/ask");
            let mut body = Map::new();
            body.insert("prompt".to_string(), Value::String(prompt.clone()));
            if let Some(raw_payload) = payload {
                let parsed: Value = serde_json::from_str(raw_payload)
                    .map_err(|e| format!("Invalid --payload JSON: {e}"))?;
                body.insert("payload".to_string(), parsed);
            }
            if let Some(persona_id) = trigger_bot {
                body.insert(
                    "target_persona_id".to_string(),
                    Value::String(persona_id.clone()),
                );
            }
            body.insert("wait".to_string(), Value::Bool(*wait));
            if *wait {
                body.insert("timeout_secs".to_string(), json!(wait_timeout));
            }
            (*json, client.post(url).json(&Value::Object(body)))
        }
        Command::GrokBotStatus { request_id, json } => {
            let id_enc = encode_path_segment(request_id);
            let url = format!("{base_url}/api/integrations/grok-bot/requests/{id_enc}");
            (*json, client.get(url))
        }
        Command::GrokBotRequests { limit, json } => {
            let url = format!("{base_url}/api/integrations/grok-bot/requests");
            (*json, client.get(url).query(&[("limit", limit.to_string())]))
        }
        Command::BrowserCapture {
            url: page_url,
            title,
            file,
            chat,
            json,
        } => {
            let endpoint = format!("{base_url}/api/integrations/browser/capture");
            let mut payload = Map::new();
            payload.insert("url".to_string(), Value::String(page_url.clone()));
            if let Some(t) = title {
                payload.insert("title".to_string(), Value::String(t.clone()));
            }
            if let Some(f) = file {
                payload.insert("source_path".to_string(), Value::String(f.clone()));
            }
            if let Some(c) = chat {
                payload.insert("chat_id".to_string(), Value::String(c.clone()));
            }
            (*json, client.post(endpoint).json(&Value::Object(payload)))
        }
        Command::SwarmInit {
            title,
            id,
            repo,
            chat,
            stall_secs,
            json,
        } => {
            let repo_root = repo.clone().or_else(|| {
                env::current_dir()
                    .ok()
                    .map(|p| p.to_string_lossy().to_string())
            });
            let mut payload = Map::new();
            payload.insert("title".into(), Value::String(title.clone()));
            payload.insert("stall_secs".into(), json!(stall_secs));
            if let Some(i) = id {
                payload.insert("id".into(), Value::String(i.clone()));
            }
            if let Some(r) = repo_root {
                payload.insert("repo_root".into(), Value::String(r));
            }
            if let Some(c) = chat {
                payload.insert("chat_id".into(), Value::String(c.clone()));
            }
            (
                *json,
                client
                    .post(format!("{base_url}/api/swarms"))
                    .json(&Value::Object(payload)),
            )
        }
        Command::SwarmList { json } => (*json, client.get(format!("{base_url}/api/swarms"))),
        Command::SwarmModels { all, json } => (
            *json,
            client
                .get(format!("{base_url}/api/swarms/models"))
                .query(&[("all", all.to_string())]),
        ),
        Command::SwarmStatus {
            swarm,
            include_killed,
            set,
            as_member,
            json,
        } => {
            let sid = resolve_swarm_id(swarm.as_deref(), &client, &base_url, token.as_deref()).await?;
            let sid = encode_path_segment(&sid);
            if let Some(text) = set {
                (
                    *json,
                    client
                        .put(format!("{base_url}/api/swarms/{sid}/status"))
                        .json(&json!({ "text": text, "caller": as_member })),
                )
            } else {
                (
                    *json,
                    client
                        .get(format!("{base_url}/api/swarms/{sid}/members"))
                        .query(&[("include_killed", include_killed.to_string())]),
                )
            }
        }
        Command::SwarmTitle {
            swarm,
            title,
            as_member,
            json,
        } => {
            let sid = resolve_swarm_id(swarm.as_deref(), &client, &base_url, token.as_deref()).await?;
            let sid = encode_path_segment(&sid);
            (
                *json,
                client
                    .put(format!("{base_url}/api/swarms/{sid}/title"))
                    .json(&json!({ "title": title, "caller": as_member })),
            )
        }
        Command::SwarmPlan {
            swarm,
            file,
            stdin,
            json,
        } => {
            let sid = resolve_swarm_id(swarm.as_deref(), &client, &base_url, token.as_deref()).await?;
            let sid = encode_path_segment(&sid);
            if file.is_none() && !*stdin {
                (*json, client.get(format!("{base_url}/api/swarms/{sid}/plan")))
            } else {
                let raw = if let Some(path) = file {
                    std::fs::read_to_string(path)
                        .map_err(|e| format!("Failed to read plan file `{path}`: {e}"))?
                } else {
                    read_all_stdin()?
                };
                let plan_val: Value = serde_json::from_str(&raw)
                    .map_err(|e| format!("Invalid plan JSON: {e}"))?;
                (
                    *json,
                    client
                        .put(format!("{base_url}/api/swarms/{sid}/plan"))
                        .json(&plan_val),
                )
            }
        }
        Command::SwarmAdd {
            swarm,
            name,
            brief,
            stdin,
            backend,
            model,
            effort,
            workspace,
            channels,
            n,
            tasks,
            fork,
            role,
            as_member,
            json,
        } => {
            let sid = resolve_swarm_id(swarm.as_deref(), &client, &base_url, token.as_deref()).await?;
            let sid = encode_path_segment(&sid);
            let brief_text = if *stdin {
                read_all_stdin()?
            } else {
                brief.clone().unwrap_or_default()
            };
            let mut payload = Map::new();
            payload.insert("name".into(), Value::String(name.clone()));
            payload.insert("brief".into(), Value::String(brief_text));
            payload.insert("workspace".into(), Value::String(workspace.clone()));
            payload.insert("added_by".into(), Value::String(as_member.clone()));
            if let Some(b) = backend {
                payload.insert("backend".into(), Value::String(b.clone()));
            }
            if let Some(m) = model {
                payload.insert("model".into(), Value::String(m.clone()));
            }
            if let Some(e) = effort {
                payload.insert("effort".into(), Value::String(e.clone()));
            }
            if !channels.is_empty() {
                payload.insert("channels".into(), json!(channels));
            }
            if let Some(cnt) = n {
                payload.insert("n".into(), json!(cnt));
            }
            if !tasks.is_empty() {
                payload.insert("tasks".into(), json!(tasks));
            }
            if let Some(f) = fork {
                payload.insert("fork".into(), Value::String(f.clone()));
            }
            if let Some(r) = role {
                payload.insert("role".into(), Value::String(r.clone()));
            }
            (
                *json,
                client
                    .post(format!("{base_url}/api/swarms/{sid}/members"))
                    .json(&Value::Object(payload)),
            )
        }
        Command::SwarmPost {
            swarm,
            text,
            stdin,
            as_member,
            channel,
            json,
        } => {
            let sid = resolve_swarm_id(swarm.as_deref(), &client, &base_url, token.as_deref()).await?;
            let sid = encode_path_segment(&sid);
            let body = if *stdin {
                read_all_stdin()?
            } else {
                text.clone().unwrap_or_default()
            };
            let mut payload = Map::new();
            payload.insert("author".into(), Value::String(as_member.clone()));
            payload.insert("text".into(), Value::String(body));
            if let Some(ch) = channel {
                payload.insert("channel".into(), Value::String(ch.clone()));
            }
            (
                *json,
                client
                    .post(format!("{base_url}/api/swarms/{sid}/board"))
                    .json(&Value::Object(payload)),
            )
        }
        Command::SwarmRead {
            swarm,
            since,
            seqs,
            channel,
            author,
            search,
            limit,
            as_member,
            json,
        } => {
            let sid = resolve_swarm_id(swarm.as_deref(), &client, &base_url, token.as_deref()).await?;
            let sid = encode_path_segment(&sid);
            let mut params: Vec<(&str, String)> = vec![("as", as_member.clone())];
            if let Some(s) = since {
                params.push(("since", s.to_string()));
            }
            if let Some(sq) = seqs {
                params.push(("seqs", sq.clone()));
            }
            if let Some(ch) = channel {
                params.push(("channel", ch.clone()));
            }
            if let Some(a) = author {
                params.push(("author", a.clone()));
            }
            if let Some(q) = search {
                params.push(("search", q.clone()));
            }
            if let Some(l) = limit {
                params.push(("limit", l.to_string()));
            }
            (
                *json,
                client
                    .get(format!("{base_url}/api/swarms/{sid}/board"))
                    .query(&params),
            )
        }
        Command::SwarmWait {
            swarm,
            since,
            as_member,
            mentions_only,
            timeout,
            json,
        } => {
            let sid = resolve_swarm_id(swarm.as_deref(), &client, &base_url, token.as_deref()).await?;
            let sid = encode_path_segment(&sid);
            (
                *json,
                client
                    .get(format!("{base_url}/api/swarms/{sid}/wait"))
                    .query(&[
                        ("since", since.to_string()),
                        ("as", as_member.clone()),
                        ("mentions_only", mentions_only.to_string()),
                        ("timeout", timeout.to_string()),
                    ]),
            )
        }
        Command::SwarmSwitchModel {
            swarm,
            name,
            model,
            backend,
            effort,
            reason,
            as_member,
            json,
        } => {
            let sid = resolve_swarm_id(swarm.as_deref(), &client, &base_url, token.as_deref()).await?;
            let sid = encode_path_segment(&sid);
            let nm = encode_path_segment(name);
            let mut payload = Map::new();
            payload.insert("model".into(), Value::String(model.clone()));
            payload.insert("caller".into(), Value::String(as_member.clone()));
            if let Some(b) = backend {
                payload.insert("backend".into(), Value::String(b.clone()));
            }
            if let Some(e) = effort {
                payload.insert("effort".into(), Value::String(e.clone()));
            }
            if let Some(r) = reason {
                payload.insert("reason".into(), Value::String(r.clone()));
            }
            (
                *json,
                client
                    .patch(format!("{base_url}/api/swarms/{sid}/members/{nm}/model"))
                    .json(&Value::Object(payload)),
            )
        }
        Command::SwarmKill {
            swarm,
            name,
            as_member,
            json,
        } => {
            let sid = resolve_swarm_id(swarm.as_deref(), &client, &base_url, token.as_deref()).await?;
            let sid = encode_path_segment(&sid);
            let nm = encode_path_segment(name);
            (
                *json,
                client
                    .delete(format!("{base_url}/api/swarms/{sid}/members/{nm}"))
                    .json(&json!({ "caller": as_member })),
            )
        }
        Command::SwarmChannel {
            swarm,
            op,
            channel,
            topic,
            member,
            as_member,
            json,
        } => {
            let sid = resolve_swarm_id(swarm.as_deref(), &client, &base_url, token.as_deref()).await?;
            let sid = encode_path_segment(&sid);
            let req = match op.as_str() {
                "list" => client.get(format!("{base_url}/api/swarms/{sid}/channels")),
                "create" => {
                    let ch = channel
                        .as_deref()
                        .ok_or_else(|| "Missing <channel> name for `channel create`".to_string())?;
                    client
                        .post(format!("{base_url}/api/swarms/{sid}/channels"))
                        .json(&json!({ "name": ch, "topic": topic, "caller": as_member }))
                }
                "subscribe" | "unsubscribe" => {
                    let ch = channel
                        .as_deref()
                        .ok_or_else(|| format!("Missing <channel> for `channel {op}`"))?;
                    let mem = member
                        .as_deref()
                        .ok_or_else(|| format!("Missing <member> for `channel {op}`"))?;
                    let ch_enc = encode_path_segment(ch);
                    client
                        .post(format!("{base_url}/api/swarms/{sid}/channels/{ch_enc}/{op}"))
                        .json(&json!({ "member": mem, "caller": as_member }))
                }
                "archive" => {
                    let ch = channel
                        .as_deref()
                        .ok_or_else(|| "Missing <channel> for `channel archive`".to_string())?;
                    let ch_enc = encode_path_segment(ch);
                    client.post(format!("{base_url}/api/swarms/{sid}/channels/{ch_enc}/archive"))
                }
                other => {
                    return Err(CliError::general(format!(
                        "Unknown channel op `{other}` (expected create|list|subscribe|unsubscribe|archive)"
                    )));
                }
            };
            (*json, req)
        }
        Command::SwarmOverview { swarm, json } => {
            let sid = resolve_swarm_id(swarm.as_deref(), &client, &base_url, token.as_deref()).await?;
            let sid = encode_path_segment(&sid);
            (*json, client.get(format!("{base_url}/api/swarms/{sid}/overview")))
        }
        Command::SwarmGraph { swarm, json } => {
            let sid = resolve_swarm_id(swarm.as_deref(), &client, &base_url, token.as_deref()).await?;
            let sid = encode_path_segment(&sid);
            (*json, client.get(format!("{base_url}/api/swarms/{sid}/graph")))
        }
        Command::SwarmSnapshot { swarm, json } => {
            let sid = resolve_swarm_id(swarm.as_deref(), &client, &base_url, token.as_deref()).await?;
            let sid = encode_path_segment(&sid);
            (*json, client.get(format!("{base_url}/api/swarms/{sid}")))
        }
        Command::SwarmStop { swarm, json } => {
            let sid = resolve_swarm_id(swarm.as_deref(), &client, &base_url, token.as_deref()).await?;
            let sid = encode_path_segment(&sid);
            (*json, client.post(format!("{base_url}/api/swarms/{sid}/stop")))
        }
        Command::Trigger {
            persona,
            event,
            source,
            payload_json,
            payload_file,
            dedupe_key,
            json,
        } => {
            let pid = resolve_persona_id(persona.as_deref())?;
            let pid_enc = encode_path_segment(&pid);
            let mut body = Map::new();
            body.insert("event".into(), Value::String(event.clone()));
            if let Some(src) = source {
                body.insert("source".into(), Value::String(src.clone()));
            }
            if let Some(raw_json) = payload_json {
                let v: Value = serde_json::from_str(raw_json)
                    .map_err(|e| format!("Invalid --payload-json: {e}"))?;
                body.insert("payload".into(), v);
            } else if let Some(path) = payload_file {
                let raw = read_text_source(path, "payload file")?;
                let v: Value = serde_json::from_str(&raw)
                    .map_err(|e| format!("Invalid JSON in payload file `{path}`: {e}"))?;
                body.insert("payload".into(), v);
            }
            if let Some(dk) = dedupe_key {
                body.insert("dedupe_key".into(), Value::String(dk.clone()));
            }
            (
                *json,
                client
                    .post(format!("{base_url}/api/team/personas/{pid_enc}/trigger"))
                    .json(&Value::Object(body)),
            )
        }
        Command::TeamStatus { json } => (*json, client.get(format!("{base_url}/api/team/state"))),
        Command::TeamTriggers {
            persona,
            limit,
            json,
        } => {
            let pid = resolve_persona_id(persona.as_deref())?;
            let pid_enc = encode_path_segment(&pid);
            (
                *json,
                client
                    .get(format!("{base_url}/api/team/personas/{pid_enc}/triggers"))
                    .query(&[("limit", limit.to_string())]),
            )
        }
        Command::TeamPost {
            persona,
            text,
            text_file,
            card_json,
            card_file,
            card_ref,
            card_title,
            card_summary,
            card_prompt,
            card_prompt_file,
            card_kind,
            card_tags,
            card_action,
            card_label,
            card_project,
            card_branch,
            card_use_worktree,
            card_agent,
            card_model,
            card_url,
            card_chat,
            reply_to,
            json,
        } => {
            let pid = resolve_persona_id(persona.as_deref())?;
            let pid_enc = encode_path_segment(&pid);
            let final_text = if let Some(t) = text {
                t.clone()
            } else if let Some(tf) = text_file {
                read_text_source(tf, "text file")?
            } else {
                String::new()
            };

            let action_card: Option<Value> = if let Some(raw) = card_json {
                let v: Value = serde_json::from_str(raw)
                    .map_err(|e| format!("Invalid --card-json: {e}"))?;
                Some(v)
            } else if let Some(path) = card_file {
                let raw = read_text_source(path, "card file")?;
                let v: Value = serde_json::from_str(&raw)
                    .map_err(|e| format!("Invalid JSON in card file `{path}`: {e}"))?;
                Some(v)
            } else if let Some(ref_code) = card_ref {
                let mut card = Map::new();
                card.insert("ref_code".into(), Value::String(ref_code.clone()));
                card.insert(
                    "title".into(),
                    Value::String(card_title.clone().unwrap_or_default()),
                );
                card.insert(
                    "kind".into(),
                    Value::String(card_kind.clone().unwrap_or_else(|| "chat".to_string())),
                );
                card.insert(
                    "summary".into(),
                    Value::String(card_summary.clone().unwrap_or_default()),
                );
                card.insert("tags".into(), json!(card_tags));
                let prompt_val = if let Some(p) = card_prompt {
                    p.clone()
                } else if let Some(pf) = card_prompt_file {
                    read_text_source(pf, "prompt file")?
                } else {
                    String::new()
                };
                card.insert("suggested_prompt".into(), Value::String(prompt_val));
                card.insert(
                    "action_type".into(),
                    Value::String(
                        card_action
                            .clone()
                            .unwrap_or_else(|| "start_chat".to_string()),
                    ),
                );
                if let Some(l) = card_label {
                    card.insert("action_label".into(), Value::String(l.clone()));
                }
                if let Some(p) = card_project {
                    card.insert("project_id".into(), Value::String(p.clone()));
                }
                if let Some(b) = card_branch {
                    card.insert("branch".into(), Value::String(b.clone()));
                }
                if let Some(wt) = card_use_worktree {
                    card.insert("use_worktree".into(), Value::Bool(*wt));
                }
                if let Some(a) = card_agent {
                    card.insert("agent_id".into(), Value::String(a.clone()));
                }
                if let Some(m) = card_model {
                    card.insert("model".into(), Value::String(m.clone()));
                }
                if let Some(u) = card_url {
                    card.insert("url".into(), Value::String(u.clone()));
                }
                if let Some(c) = card_chat {
                    card.insert("chat_id".into(), Value::String(c.clone()));
                }
                Some(Value::Object(card))
            } else {
                None
            };

            let mut body = Map::new();
            body.insert("text".into(), Value::String(final_text));
            if let Some(card) = action_card {
                body.insert("action_card".into(), card);
            }
            if let Some(rt) = reply_to {
                body.insert("reply_to_trigger_id".into(), Value::String(rt.clone()));
            }
            (
                *json,
                client
                    .post(format!("{base_url}/api/team/personas/{pid_enc}/post"))
                    .json(&Value::Object(body)),
            )
        }
        Command::TeamCardStatus {
            card_id,
            status,
            chat_id,
            json,
        } => {
            let enc = encode_path_segment(card_id);
            let mut body = Map::new();
            body.insert("status".into(), Value::String(status.clone()));
            if let Some(cid) = chat_id {
                body.insert("started_chat_id".into(), Value::String(cid.clone()));
            }
            (
                *json,
                client
                    .post(format!("{base_url}/api/team/cards/{enc}/status"))
                    .json(&Value::Object(body)),
            )
        }
        Command::TeamRun { persona, all, json } => {
            if *all {
                (*json, client.post(format!("{base_url}/api/team/run")))
            } else {
                let pid = resolve_persona_id(persona.as_deref())?;
                let pid_enc = encode_path_segment(&pid);
                (
                    *json,
                    client.post(format!("{base_url}/api/team/personas/{pid_enc}/run")),
                )
            }
        }
        Command::TeamStop { persona, json } => {
            let pid = resolve_persona_id(Some(persona.as_str()))?;
            let pid_enc = encode_path_segment(&pid);
            (
                *json,
                client.post(format!("{base_url}/api/team/personas/{pid_enc}/stop")),
            )
        }
        Command::TeamPersonaCreate {
            name,
            role,
            prompt,
            prompt_file,
            schedule,
            runtime,
            agent,
            model,
            initials,
            accent,
            enabled,
            json,
        } => {
            let mut body = Map::new();
            body.insert("name".into(), Value::String(name.clone()));
            body.insert("role".into(), Value::String(role.clone()));
            if let Some(p) = prompt {
                body.insert("system_prompt".into(), Value::String(p.clone()));
            } else if let Some(pf) = prompt_file {
                let text = read_text_source(pf, "prompt file")?;
                body.insert("system_prompt".into(), Value::String(text));
            }
            if let Some(s) = schedule {
                body.insert("schedule_minutes".into(), json!(s));
            }
            if let Some(rt) = runtime {
                body.insert("runtime".into(), Value::String(rt.clone()));
            }
            if let Some(a) = agent {
                body.insert("agent_id".into(), Value::String(a.clone()));
            }
            if let Some(m) = model {
                body.insert("model".into(), Value::String(m.clone()));
            }
            if let Some(init) = initials {
                body.insert("initials".into(), Value::String(init.clone()));
            }
            if let Some(acc) = accent {
                body.insert("accent".into(), Value::String(acc.clone()));
            }
            if let Some(en) = enabled {
                body.insert("enabled".into(), Value::Bool(*en));
            }
            (
                *json,
                client
                    .post(format!("{base_url}/api/team/personas"))
                    .json(&Value::Object(body)),
            )
        }
        Command::TeamPersonaUpdate {
            id,
            name,
            role,
            prompt,
            prompt_file,
            schedule,
            runtime,
            agent,
            model,
            enabled,
            json,
        } => {
            let enc = encode_path_segment(id);
            let mut body = Map::new();
            if let Some(n) = name {
                body.insert("name".into(), Value::String(n.clone()));
            }
            if let Some(r) = role {
                body.insert("role".into(), Value::String(r.clone()));
            }
            if let Some(p) = prompt {
                body.insert("system_prompt".into(), Value::String(p.clone()));
            } else if let Some(pf) = prompt_file {
                let text = read_text_source(pf, "prompt file")?;
                body.insert("system_prompt".into(), Value::String(text));
            }
            if let Some(s) = schedule {
                body.insert("schedule_minutes".into(), json!(s));
            }
            if let Some(rt) = runtime {
                body.insert("runtime".into(), Value::String(rt.clone()));
            }
            if let Some(a) = agent {
                body.insert("agent_id".into(), Value::String(a.clone()));
            }
            if let Some(m) = model {
                body.insert("model".into(), Value::String(m.clone()));
            }
            if let Some(en) = enabled {
                body.insert("enabled".into(), Value::Bool(*en));
            }
            (
                *json,
                client
                    .patch(format!("{base_url}/api/team/personas/{enc}"))
                    .json(&Value::Object(body)),
            )
        }
        Command::TeamPersonaDelete { id, json } => {
            let enc = encode_path_segment(id);
            (
                *json,
                client.delete(format!("{base_url}/api/team/personas/{enc}")),
            )
        }
        Command::TeamOutcomes {
            chat,
            title,
            status,
            summary,
            card,
            project_name,
            json,
        } => {
            let mut body = Map::new();
            body.insert("chat_id".into(), Value::String(chat.clone()));
            body.insert("title".into(), Value::String(title.clone()));
            body.insert("status".into(), Value::String(status.clone()));
            if let Some(s) = summary {
                body.insert("summary".into(), Value::String(s.clone()));
            }
            if let Some(c) = card {
                body.insert("card_id".into(), Value::String(c.clone()));
            }
            if let Some(pn) = project_name {
                body.insert("project_name".into(), Value::String(pn.clone()));
            }
            (
                *json,
                client
                    .post(format!("{base_url}/api/team/chat-outcomes"))
                    .json(&Value::Object(body)),
            )
        }
        Command::ChatsGet { chat_id, json } => {
            let enc = encode_path_segment(chat_id);
            (*json, client.get(format!("{base_url}/api/chats/{enc}")))
        }
        Command::ChatsUpdate {
            chat_id,
            title,
            pinned,
            archived,
            model,
            agent,
            branch,
            inbox_state,
            inbox_badge,
            inbox_summary,
            draft_prompt,
            json,
        } => {
            let enc = encode_path_segment(chat_id);
            let mut body = Map::new();
            if let Some(t) = title {
                body.insert("title".into(), Value::String(t.clone()));
            }
            if let Some(p) = pinned {
                body.insert("pinned".into(), Value::Bool(*p));
            }
            if let Some(a) = archived {
                body.insert("archived".into(), Value::Bool(*a));
            }
            if let Some(m) = model {
                body.insert("model".into(), Value::String(m.clone()));
            }
            if let Some(ag) = agent {
                body.insert("agent_id".into(), Value::String(ag.clone()));
            }
            if let Some(b) = branch {
                body.insert("branch".into(), Value::String(b.clone()));
            }
            if let Some(st_opt) = inbox_state {
                match st_opt {
                    Some(st) => {
                        body.insert("inbox_state".into(), Value::String(st.clone()));
                    }
                    None => {
                        body.insert("inbox_state".into(), Value::Null);
                    }
                }
            }
            if let Some(badge) = inbox_badge {
                body.insert("inbox_badge".into(), Value::String(badge.clone()));
            }
            if let Some(summary) = inbox_summary {
                body.insert("inbox_summary".into(), Value::String(summary.clone()));
            }
            if let Some(dp) = draft_prompt {
                body.insert("inbox_draft_prompt".into(), Value::String(dp.clone()));
            }
            (
                *json,
                client
                    .patch(format!("{base_url}/api/chats/{enc}"))
                    .json(&Value::Object(body)),
            )
        }
        Command::ChatsDelete { chat_id, json } => {
            let enc = encode_path_segment(chat_id);
            (*json, client.delete(format!("{base_url}/api/chats/{enc}")))
        }
        Command::ChatsDiff { chat_id, json } => {
            let enc = encode_path_segment(chat_id);
            (*json, client.get(format!("{base_url}/api/chats/{enc}/diff")))
        }
        Command::ChatsGuide {
            chat_id,
            generate,
            json,
        } => {
            let enc = encode_path_segment(chat_id);
            if *generate {
                (
                    *json,
                    client
                        .post(format!("{base_url}/api/chats/{enc}/guide/generate"))
                        .json(&json!({})),
                )
            } else {
                (*json, client.get(format!("{base_url}/api/chats/{enc}/guide")))
            }
        }
        Command::ChatsFiles {
            chat_id,
            read,
            json,
        } => {
            let enc = encode_path_segment(chat_id);
            if let Some(path) = read {
                (
                    *json,
                    client
                        .get(format!("{base_url}/api/chats/{enc}/files/read"))
                        .query(&[("path", path.as_str())]),
                )
            } else {
                (
                    *json,
                    client.get(format!("{base_url}/api/chats/{enc}/markdown-files")),
                )
            }
        }
        Command::ChatsDocComments {
            chat_id,
            add,
            path,
            quote,
            comment,
            json,
        } => {
            let enc = encode_path_segment(chat_id);
            if *add {
                let mut body = Map::new();
                body.insert(
                    "file_path".into(),
                    Value::String(path.clone().unwrap_or_default()),
                );
                body.insert(
                    "quote".into(),
                    Value::String(quote.clone().unwrap_or_default()),
                );
                body.insert(
                    "body".into(),
                    Value::String(comment.clone().unwrap_or_default()),
                );
                (
                    *json,
                    client
                        .post(format!("{base_url}/api/chats/{enc}/doc-comments"))
                        .json(&Value::Object(body)),
                )
            } else {
                let mut req = client.get(format!("{base_url}/api/chats/{enc}/doc-comments"));
                if let Some(p) = path {
                    req = req.query(&[("file_path", p.as_str())]);
                }
                (*json, req)
            }
        }
        Command::ChatsContextReset { chat_id, json } => {
            let enc = encode_path_segment(chat_id);
            (
                *json,
                client.post(format!("{base_url}/api/chats/{enc}/context/reset")),
            )
        }
        Command::ChatsGitStatus { json } => {
            (*json, client.get(format!("{base_url}/api/chats/git-status")))
        }
        Command::ChatsStop { chat_id, json } => {
            let enc = encode_path_segment(chat_id);
            (*json, client.post(format!("{base_url}/api/chats/{enc}/stop")))
        }
        Command::ProjectsList { json } => (*json, client.get(format!("{base_url}/api/projects"))),
        Command::ProjectsGet { project_id, json } => {
            let enc = encode_path_segment(project_id);
            (*json, client.get(format!("{base_url}/api/projects/{enc}")))
        }
        Command::ProjectsCreate {
            name,
            path,
            color,
            description,
            json,
        } => {
            let mut body = Map::new();
            body.insert("name".into(), Value::String(name.clone()));
            body.insert("path".into(), Value::String(path.clone()));
            if let Some(c) = color {
                body.insert("color".into(), Value::String(c.clone()));
            }
            if let Some(d) = description {
                body.insert("description".into(), Value::String(d.clone()));
            }
            (
                *json,
                client
                    .post(format!("{base_url}/api/projects"))
                    .json(&Value::Object(body)),
            )
        }
        Command::ProjectsUpdate {
            project_id,
            name,
            path,
            color,
            description,
            json,
        } => {
            let enc = encode_path_segment(project_id);
            let mut body = Map::new();
            if let Some(n) = name {
                body.insert("name".into(), Value::String(n.clone()));
            }
            if let Some(p) = path {
                body.insert("path".into(), Value::String(p.clone()));
            }
            if let Some(c) = color {
                body.insert("color".into(), Value::String(c.clone()));
            }
            if let Some(d) = description {
                body.insert("description".into(), Value::String(d.clone()));
            }
            (
                *json,
                client
                    .patch(format!("{base_url}/api/projects/{enc}"))
                    .json(&Value::Object(body)),
            )
        }
        Command::ProjectsDelete { project_id, json } => {
            let enc = encode_path_segment(project_id);
            (
                *json,
                client.delete(format!("{base_url}/api/projects/{enc}")),
            )
        }
        Command::ProjectsBranches { project_id, json } => {
            let enc = encode_path_segment(project_id);
            (
                *json,
                client.get(format!("{base_url}/api/projects/{enc}/git/branches")),
            )
        }
        Command::AgentsList { json } => (*json, client.get(format!("{base_url}/api/agents"))),
        Command::ModelsList { refresh, json } => {
            let mut req = client.get(format!("{base_url}/api/integrations/models"));
            if *refresh {
                req = req.query(&[("refresh", "true")]);
            }
            (*json, req)
        }
        Command::SkillsList { chat, json } => {
            let mut req = client.get(format!("{base_url}/api/skills"));
            if let Some(cid) = chat {
                req = req.query(&[("chat_id", cid.as_str())]);
            }
            (*json, req)
        }
        Command::TerminalsList { chat, json } => {
            let mut req = client.get(format!("{base_url}/api/terminals"));
            if let Some(cid) = chat {
                req = req.query(&[("chat_id", cid.as_str())]);
            }
            (*json, req)
        }
        Command::TerminalsCreate {
            cwd,
            chat,
            cols,
            rows,
            json,
        } => {
            let mut body = Map::new();
            if let Some(dir) = cwd {
                body.insert("cwd".into(), Value::String(dir.clone()));
            }
            if let Some(cid) = chat {
                body.insert("chat_id".into(), Value::String(cid.clone()));
            }
            if let Some(c) = cols {
                body.insert("cols".into(), json!(c));
            }
            if let Some(r) = rows {
                body.insert("rows".into(), json!(r));
            }
            (
                *json,
                client
                    .post(format!("{base_url}/api/terminals"))
                    .json(&Value::Object(body)),
            )
        }
        Command::TerminalsDelete { id, json } => {
            let enc = encode_path_segment(id);
            (
                *json,
                client.delete(format!("{base_url}/api/terminals/{enc}")),
            )
        }
        Command::TerminalsBuffer { id, json } => {
            let enc = encode_path_segment(id);
            (
                *json,
                client.get(format!("{base_url}/api/terminals/{enc}/buffer")),
            )
        }
        Command::TerminalsInput {
            id,
            text,
            file,
            json,
        } => {
            let enc = encode_path_segment(id);
            let data = if let Some(t) = text {
                t.clone()
            } else if let Some(f) = file {
                read_text_source(f, "input file")?
            } else {
                return Err(CliError::general("Missing --text or --file."));
            };
            (
                *json,
                client
                    .post(format!("{base_url}/api/terminals/{enc}/input"))
                    .json(&json!({ "data": data })),
            )
        }
        Command::ApprovalsList { all, json } => {
            let mut req = client.get(format!("{base_url}/api/approvals"));
            if *all {
                req = req.query(&[("all", "true")]);
            }
            (*json, req)
        }
        Command::PermissionsList { json } => {
            (*json, client.get(format!("{base_url}/api/permissions")))
        }
        Command::SettingsGet { json } => (*json, client.get(format!("{base_url}/api/settings"))),
        Command::Usage {
            provider: Some(p),
            json,
        } => {
            let path = match p.as_str() {
                "claude" => "/api/integrations/claude/usage",
                _ => "/api/integrations/antigravity/usage",
            };
            (*json, client.get(format!("{base_url}{path}")))
        }
        Command::UiState { json } => (*json, client.get(format!("{base_url}/api/ui/state"))),
        Command::UiOpen {
            target,
            id,
            drawer,
            split,
            json,
        } => {
            let mut body = Map::new();
            body.insert("action".into(), Value::String("open".to_string()));
            body.insert("target".into(), Value::String(target.clone()));
            if let Some(i) = id {
                body.insert("id".into(), Value::String(i.clone()));
            }
            if let Some(d) = drawer {
                body.insert("drawer".into(), Value::String(d.clone()));
            }
            if let Some(sp) = split {
                body.insert("split_chat_id".into(), Value::String(sp.clone()));
            }
            (
                *json,
                client
                    .post(format!("{base_url}/api/ui/command"))
                    .json(&Value::Object(body)),
            )
        }
        Command::UiToast {
            message,
            tone,
            json,
        } => {
            let mut body = Map::new();
            body.insert("action".into(), Value::String("toast".to_string()));
            body.insert("message".into(), Value::String(message.clone()));
            body.insert(
                "tone".into(),
                Value::String(tone.clone().unwrap_or_else(|| "info".to_string())),
            );
            (
                *json,
                client
                    .post(format!("{base_url}/api/ui/command"))
                    .json(&Value::Object(body)),
            )
        }
        Command::WorkList {
            project_id,
            status,
            linear_key,
            include_done,
            json,
        } => {
            let mut params: Vec<(&str, String)> = Vec::new();
            if let Some(p) = project_id {
                params.push(("project_id", p.clone()));
            }
            if let Some(s) = status {
                params.push(("status", s.clone()));
            }
            if let Some(l) = linear_key {
                params.push(("linear_key", l.clone()));
            }
            params.push((
                "include_done",
                if *include_done { "true" } else { "false" }.to_string(),
            ));
            (
                *json,
                client.get(format!("{base_url}/api/work")).query(&params),
            )
        }
        Command::WorkGet { id, json } => {
            let enc = encode_path_segment(id);
            (*json, client.get(format!("{base_url}/api/work/{enc}")))
        }
        Command::WorkUpsert {
            id,
            title,
            summary,
            status,
            project_id,
            branch,
            chat_id,
            swarm_id,
            linear_keys,
            areas,
            owner,
            json,
        } => {
            let mut body = Map::new();
            body.insert("title".into(), Value::String(title.clone()));
            if let Some(v) = id {
                body.insert("id".into(), Value::String(v.clone()));
            }
            if let Some(v) = summary {
                body.insert("summary".into(), Value::String(v.clone()));
            }
            if let Some(v) = status {
                body.insert("status".into(), Value::String(v.clone()));
            }
            if let Some(v) = project_id {
                body.insert("project_id".into(), Value::String(v.clone()));
            }
            if let Some(v) = branch {
                body.insert("branch".into(), Value::String(v.clone()));
            }
            if let Some(v) = chat_id {
                body.insert("chat_id".into(), Value::String(v.clone()));
            }
            if let Some(v) = swarm_id {
                body.insert("swarm_id".into(), Value::String(v.clone()));
            }
            if !linear_keys.is_empty() {
                body.insert(
                    "linear_keys".into(),
                    Value::Array(linear_keys.iter().cloned().map(Value::String).collect()),
                );
            }
            if !areas.is_empty() {
                body.insert(
                    "areas".into(),
                    Value::Array(areas.iter().cloned().map(Value::String).collect()),
                );
            }
            if let Some(v) = owner {
                body.insert("owner".into(), Value::String(v.clone()));
            }
            (
                *json,
                client
                    .post(format!("{base_url}/api/work"))
                    .json(&Value::Object(body)),
            )
        }
        Command::WorkNote {
            id,
            author,
            text,
            json,
        } => {
            let enc = encode_path_segment(id);
            let mut body = Map::new();
            body.insert("text".into(), Value::String(text.clone()));
            if let Some(a) = author {
                body.insert("author".into(), Value::String(a.clone()));
            }
            (
                *json,
                client
                    .post(format!("{base_url}/api/work/{enc}/notes"))
                    .json(&Value::Object(body)),
            )
        }
        Command::WorkCheck {
            title,
            text,
            project_id,
            branch,
            linear_keys,
            areas,
            exclude_chat_id,
            json,
        } => {
            let mut body = Map::new();
            if let Some(v) = title {
                body.insert("title".into(), Value::String(v.clone()));
            }
            if let Some(v) = text {
                body.insert("text".into(), Value::String(v.clone()));
            }
            if let Some(v) = project_id {
                body.insert("project_id".into(), Value::String(v.clone()));
            }
            if let Some(v) = branch {
                body.insert("branch".into(), Value::String(v.clone()));
            }
            if !linear_keys.is_empty() {
                body.insert(
                    "linear_keys".into(),
                    Value::Array(linear_keys.iter().cloned().map(Value::String).collect()),
                );
            }
            if !areas.is_empty() {
                body.insert(
                    "areas".into(),
                    Value::Array(areas.iter().cloned().map(Value::String).collect()),
                );
            }
            if let Some(v) = exclude_chat_id {
                body.insert("exclude_chat_id".into(), Value::String(v.clone()));
            }
            (
                *json,
                client
                    .post(format!("{base_url}/api/work/check"))
                    .json(&Value::Object(body)),
            )
        }
        Command::WorkDone { id, json } => {
            let enc = encode_path_segment(id);
            (
                *json,
                client
                    .patch(format!("{base_url}/api/work/{enc}"))
                    .json(&json!({ "status": "done" })),
            )
        }
        Command::WorkDelete { id, json } => {
            let enc = encode_path_segment(id);
            (*json, client.delete(format!("{base_url}/api/work/{enc}")))
        }
        Command::TeamPersonas { .. }
        | Command::TeamMessages { .. }
        | Command::ChatsList { .. }
        | Command::ChatsMessages { .. }
        | Command::ChatsCreate { .. }
        | Command::ChatsSend { .. }
        | Command::ChatsHandoff { .. }
        | Command::Search { .. }
        | Command::Usage { provider: None, .. } => unreachable!("handled above"),
    };

    let parsed = send_json_request(req_builder, token.as_deref(), &base_url).await?;
    format_output(&cmd, &parsed, json_output)
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let default_chat = non_empty_env("CLANKERS_CHAT_ID");

    match parse_args(&args, default_chat) {
        Ok(Action::Help(text)) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Ok(Action::Version) => {
            println!("clankers {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Action::Run(cmd)) => match execute(cmd).await {
            Ok(output) => {
                if !output.is_empty() {
                    println!("{output}");
                }
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("{}", err.message);
                ExitCode::from(err.exit_code)
            }
        },
        Err(err) => {
            eprintln!("Error: {err}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn validates_loopback_urls_strictly() {
        assert_eq!(
            validate_loopback_url("http://127.0.0.1:47821/").unwrap(),
            "http://127.0.0.1:47821"
        );
        assert_eq!(
            validate_loopback_url("http://localhost:47821").unwrap(),
            "http://localhost:47821"
        );
        assert_eq!(
            validate_loopback_url("http://[::1]:47821").unwrap(),
            "http://[::1]:47821"
        );
        assert!(validate_loopback_url("http://127.0.0.1").is_ok());

        assert!(validate_loopback_url("https://127.0.0.1:47821").is_err());
        assert!(validate_loopback_url("http://example.com:47821").is_err());
        assert!(validate_loopback_url("http://localhost.evil.com:47821").is_err());
        assert!(validate_loopback_url("http://127.0.0.1.evil.com").is_err());
        let userinfo_url = format!("http://localhost{}evil.com", '@');
        assert!(validate_loopback_url(&userinfo_url).is_err());
        let userinfo_port_url = format!("http://localhost:47821{}evil.com", '@');
        assert!(validate_loopback_url(&userinfo_port_url).is_err());
        assert!(validate_loopback_url("http://192.168.1.10:47821").is_err());
    }

    #[test]
    fn parses_linear_commands() {
        assert_eq!(
            parse_args(&s(&["linear", "list", "--query", "auth", "--status=In Progress", "--json"]), None).unwrap(),
            Action::Run(Command::LinearList {
                query: Some("auth".to_string()),
                status: Some("In Progress".to_string()),
                json: true,
            })
        );
        assert_eq!(
            parse_args(&s(&["linear", "get", "ENG-101", "--json"]), None).unwrap(),
            Action::Run(Command::LinearGet {
                issue_id: "ENG-101".to_string(),
                json: true,
            })
        );
        assert_eq!(
            parse_args(&s(&["linear", "comment", "ENG-101", "--body", "Fixed it"]), None).unwrap(),
            Action::Run(Command::LinearComment {
                issue_id: "ENG-101".to_string(),
                body: "Fixed it".to_string(),
                json: false,
            })
        );
        assert_eq!(
            parse_args(&s(&["linear", "update", "ENG-101", "--status", "Done", "--priority", "1", "--title", "New"]), None).unwrap(),
            Action::Run(Command::LinearUpdate {
                issue_id: "ENG-101".to_string(),
                status: Some("Done".to_string()),
                priority: Some("1".to_string()),
                title: Some("New".to_string()),
                json: false,
            })
        );
        assert!(parse_args(&s(&["linear", "update", "ENG-101"]), None).is_err());
    }

    #[test]
    fn parses_slack_and_browser_commands() {
        assert_eq!(
            parse_args(&s(&["slack", "channels", "--json"]), None).unwrap(),
            Action::Run(Command::SlackChannels { json: true })
        );
        assert_eq!(
            parse_args(&s(&["slack", "history", "C01-ENG", "--thread", "1700.1", "--limit", "10"]), None).unwrap(),
            Action::Run(Command::SlackHistory {
                channel: "C01-ENG".to_string(),
                thread: Some("1700.1".to_string()),
                limit: Some(10),
                json: false,
            })
        );
        assert_eq!(
            parse_args(&s(&["slack", "post", "C01-ENG", "--text", "Deploying now", "--thread", "1700.1", "--json"]), None).unwrap(),
            Action::Run(Command::SlackPost {
                channel: "C01-ENG".to_string(),
                text: "Deploying now".to_string(),
                thread: Some("1700.1".to_string()),
                json: true,
            })
        );
        assert_eq!(
            parse_args(
                &s(&["browser", "capture", "https://example.com", "--title", "Home", "--file", "/tmp/a.png"]),
                Some("chat-42".to_string()),
            )
            .unwrap(),
            Action::Run(Command::BrowserCapture {
                url: "https://example.com".to_string(),
                title: Some("Home".to_string()),
                file: Some("/tmp/a.png".to_string()),
                chat: Some("chat-42".to_string()),
                json: false,
            })
        );
    }

    #[test]
    fn encodes_path_segments_safely() {
        assert_eq!(encode_path_segment("ENG-101"), "ENG-101");
        assert_eq!(encode_path_segment("#engineering"), "%23engineering");
        assert_eq!(encode_path_segment("a/b c"), "a%2Fb%20c");
    }

    #[test]
    fn parses_clank_and_swarm_commands() {
        for (cmd, flag) in [("clank", "--clank"), ("swarm", "--swarm")] {
                assert_eq!(
                    parse_args(
                        &s(&[
                            cmd,
                            "add",
                            "ui-card",
                            flag,
                            "sw-1",
                            "--backend",
                            "claude",
                            "--model",
                            "claude-opus-5-5",
                            "--effort",
                            "high",
                            "--workspace",
                            "share",
                            "--channel",
                            "ui",
                            "--brief",
                            "Build card",
                            "--json"
                        ]),
                        None
                    )
                    .unwrap(),
                    Action::Run(Command::SwarmAdd {
                        swarm: Some("sw-1".to_string()),
                        name: "ui-card".to_string(),
                        brief: Some("Build card".to_string()),
                        stdin: false,
                        backend: Some("claude".to_string()),
                        model: Some("claude-opus-5-5".to_string()),
                        effort: Some("high".to_string()),
                        workspace: "share".to_string(),
                        channels: vec!["ui".to_string()],
                        n: None,
                        tasks: vec![],
                        fork: None,
                        role: None,
                        as_member: default_swarm_member(),
                        json: true,
                    })
                );
            }
        }

    #[test]
    fn validates_remote_api_urls_when_opted_in() {
        // Default (allow_remote=false) stays strictly loopback-only
        assert!(validate_api_url("http://127.0.0.1:47821", false).is_ok());
        assert!(validate_api_url("https://brain.tailnet.ts.net", false).is_err());
        assert!(validate_api_url("http://100.64.0.10:47821", false).is_err());

        // Opt-in (allow_remote=true): loopback, https://<any>, or http://100.64.0.0/10
        assert_eq!(
            validate_api_url("http://127.0.0.1:47821/", true).unwrap(),
            "http://127.0.0.1:47821"
        );
        assert_eq!(
            validate_api_url("https://brain.tailnet.ts.net/", true).unwrap(),
            "https://brain.tailnet.ts.net"
        );
        assert_eq!(
            validate_api_url("https://api.example.com:8443", true).unwrap(),
            "https://api.example.com:8443"
        );
        assert_eq!(
            validate_api_url("http://100.64.0.1:47821", true).unwrap(),
            "http://100.64.0.1:47821"
        );
        assert_eq!(
            validate_api_url("http://100.127.255.254:47821", true).unwrap(),
            "http://100.127.255.254:47821"
        );

        // Outside Tailscale 100.64.0.0/10 over plain HTTP is rejected
        assert!(validate_api_url("http://100.63.255.255:47821", true).is_err());
        assert!(validate_api_url("http://100.128.0.1:47821", true).is_err());
        assert!(validate_api_url("http://192.168.1.5:47821", true).is_err());
        assert!(validate_api_url("http://example.com:47821", true).is_err());

        // Userinfo is always rejected even with allow_remote=true
        let https_userinfo = format!("https://user:pass{}brain.tailnet.ts.net", '@');
        assert!(validate_api_url(&https_userinfo, true).is_err());
        let ts_userinfo = format!("http://user{}100.64.0.10:47821", '@');
        assert!(validate_api_url(&ts_userinfo, true).is_err());
        assert!(validate_api_url("https://", true).is_err());
        assert!(validate_api_url("ftp://brain.tailnet.ts.net", true).is_err());
    }

    #[test]
    fn resolves_persona_id_in_strict_precedence_order() {
        let root = std::env::temp_dir().join(format!("clankers-cli-persona-{}", std::process::id()));
        let nested = root.join("automations").join("sub");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir_all(root.join(".clankers")).unwrap();
        std::fs::write(
            root.join(".clankers").join("persona.json"),
            r#"{"id":"from-file","name":"Bot"}"#,
        )
        .unwrap();

        // 1. Explicit wins over everything
        assert_eq!(
            resolve_persona_id_from(
                Some("explicit"),
                Some("env-pid"),
                Some("team:chat-pid"),
                Some(&nested),
            )
            .unwrap(),
            "explicit"
        );

        // "self" falls through to env/file resolution
        assert_eq!(
            resolve_persona_id_from(
                Some("self"),
                Some("env-pid"),
                Some("team:chat-pid"),
                Some(&nested),
            )
            .unwrap(),
            "env-pid"
        );

        // 2. Empty env persona treated as unset -> falls through to team: chat_id
        assert_eq!(
            resolve_persona_id_from(None, Some("   "), Some("team:chat-pid"), Some(&nested))
                .unwrap(),
            "chat-pid"
        );

        // 3. Non-team chat_id ignored -> walks up cwd to .clankers/persona.json
        assert_eq!(
            resolve_persona_id_from(None, Some(""), Some("chat-regular"), Some(&nested)).unwrap(),
            "from-file"
        );

        // 4. Nothing available -> Err
        assert!(resolve_persona_id_from(None, None, Some(""), None).is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_trigger_and_team_commands() {
        assert_eq!(
            parse_args(
                &s(&[
                    "trigger",
                    "pm",
                    "--event",
                    "New PR opened",
                    "--source",
                    "github",
                    "--payload-json",
                    "{\"pr\":42}",
                    "--dedupe-key",
                    "pr-42",
                    "--json"
                ]),
                None
            )
            .unwrap(),
            Action::Run(Command::Trigger {
                persona: Some("pm".into()),
                event: "New PR opened".into(),
                source: Some("github".into()),
                payload_json: Some("{\"pr\":42}".into()),
                payload_file: None,
                dedupe_key: Some("pr-42".into()),
                json: true,
            })
        );
        assert!(parse_args(&s(&["trigger", "self", "--event", "Ping"]), None).is_ok());
        assert!(parse_args(&s(&["trigger", "pm"]), None).is_err());

        assert_eq!(
            parse_args(&s(&["team", "status", "--json"]), None).unwrap(),
            Action::Run(Command::TeamStatus { json: true })
        );
        assert_eq!(
            parse_args(&s(&["team", "personas"]), None).unwrap(),
            Action::Run(Command::TeamPersonas { json: false })
        );
        assert_eq!(
            parse_args(&s(&["team", "messages", "--persona", "pm", "--limit", "5"]), None).unwrap(),
            Action::Run(Command::TeamMessages {
                persona: Some("pm".into()),
                limit: 5,
                json: false,
            })
        );
        assert_eq!(
            parse_args(&s(&["team", "triggers", "eng", "--limit", "10", "--json"]), None).unwrap(),
            Action::Run(Command::TeamTriggers {
                persona: Some("eng".into()),
                limit: 10,
                json: true,
            })
        );
        assert_eq!(
            parse_args(
                &s(&[
                    "team",
                    "post",
                    "--persona",
                    "pm",
                    "--text",
                    "Ready for review",
                    "--ref",
                    "PR-99",
                    "--title",
                    "Fix login",
                    "--summary",
                    "Small fix",
                    "--prompt",
                    "Review PR-99",
                    "--kind",
                    "pr",
                    "--tag",
                    "urgent",
                    "--tag",
                    "auth",
                    "--action",
                    "start_chat",
                    "--label",
                    "Review Now",
                    "--project",
                    "proj-1",
                    "--branch",
                    "main",
                    "--worktree",
                    "--agent",
                    "claude",
                    "--model",
                    "opus",
                    "--reply-to",
                    "trg_1",
                    "--json"
                ]),
                None
            )
            .unwrap(),
            Action::Run(Command::TeamPost {
                persona: Some("pm".into()),
                text: Some("Ready for review".into()),
                text_file: None,
                card_json: None,
                card_file: None,
                card_ref: Some("PR-99".into()),
                card_title: Some("Fix login".into()),
                card_summary: Some("Small fix".into()),
                card_prompt: Some("Review PR-99".into()),
                card_prompt_file: None,
                card_kind: Some("pr".into()),
                card_tags: vec!["urgent".into(), "auth".into()],
                card_action: Some("start_chat".into()),
                card_label: Some("Review Now".into()),
                card_project: Some("proj-1".into()),
                card_branch: Some("main".into()),
                card_use_worktree: Some(true),
                card_agent: Some("claude".into()),
                card_model: Some("opus".into()),
                card_url: None,
                card_chat: None,
                reply_to: Some("trg_1".into()),
                json: true,
            })
        );
        // Validation: --ref without --title, or shorthand without --ref, or both --worktree and --no-worktree
        assert!(parse_args(&s(&["team", "post", "--ref", "X"]), None).is_err());
        assert!(parse_args(&s(&["team", "post", "--title", "X"]), None).is_err());
        assert!(parse_args(
            &s(&["team", "post", "--ref", "X", "--title", "T", "--worktree", "--no-worktree"]),
            None
        )
        .is_err());

        assert_eq!(
            parse_args(
                &s(&["team", "card-status", "card-1", "approved", "--chat", "c1", "--json"]),
                None
            )
            .unwrap(),
            Action::Run(Command::TeamCardStatus {
                card_id: "card-1".into(),
                status: "approved".into(),
                chat_id: Some("c1".into()),
                json: true,
            })
        );
        assert!(parse_args(&s(&["team", "card-status", "card-1", "bogus"]), None).is_err());

        assert_eq!(
            parse_args(&s(&["team", "run", "--all"]), None).unwrap(),
            Action::Run(Command::TeamRun {
                persona: None,
                all: true,
                json: false,
            })
        );
        assert_eq!(
            parse_args(&s(&["team", "stop", "pm", "--json"]), None).unwrap(),
            Action::Run(Command::TeamStop {
                persona: "pm".into(),
                json: true,
            })
        );
    }

    #[test]
    fn parses_chats_projects_agents_models_skills_commands() {
        assert_eq!(
            parse_args(
                &s(&["chats", "list", "--project", "p1", "--archived", "--limit", "10", "--json"]),
                None
            )
            .unwrap(),
            Action::Run(Command::ChatsList {
                project: Some("p1".into()),
                inbox: false,
                archived: true,
                limit: 10,
                json: true,
            })
        );
        assert_eq!(
            parse_args(&s(&["chats", "get", "chat-1", "--json"]), None).unwrap(),
            Action::Run(Command::ChatsGet {
                chat_id: "chat-1".into(),
                json: true,
            })
        );
        assert_eq!(
            parse_args(
                &s(&[
                    "chats",
                    "create",
                    "--title",
                    "Bot Run",
                    "--project",
                    "p1",
                    "--branch",
                    "main",
                    "--worktree",
                    "--agent",
                    "mock",
                    "--model",
                    "mock-default",
                    "--prompt",
                    "Do work",
                    "--wait",
                    "--timeout",
                    "45",
                    "--json"
                ]),
                None
            )
            .unwrap(),
            Action::Run(Command::ChatsCreate {
                title: Some("Bot Run".into()),
                project: Some("p1".into()),
                branch: Some("main".into()),
                worktree: true,
                agent: Some("mock".into()),
                model: Some("mock-default".into()),
                inbox: false,
                inbox_badge: None,
                inbox_summary: None,
                draft_prompt: None,
                draft_prompt_file: None,
                prompt: Some("Do work".into()),
                prompt_file: None,
                context_json: None,
                wait: true,
                timeout: 45,
                json: true,
            })
        );
        assert!(parse_args(&s(&["chats", "create", "--wait"]), None).is_err());

        assert_eq!(
            parse_args(
                &s(&["chats", "send", "chat-1", "--text", "Hello", "--wait", "--timeout", "30"]),
                None
            )
            .unwrap(),
            Action::Run(Command::ChatsSend {
                chat_id: "chat-1".into(),
                text: Some("Hello".into()),
                file: None,
                model: None,
                agent: None,
                context_json: None,
                wait: true,
                timeout: 30,
                json: false,
            })
        );
        assert_eq!(
            parse_args(&s(&["chats", "messages", "chat-1", "--limit", "5"]), None).unwrap(),
            Action::Run(Command::ChatsMessages {
                chat_id: "chat-1".into(),
                limit: 5,
                json: false,
            })
        );
        assert_eq!(
            parse_args(&s(&["chats", "diff", "chat-1"]), None).unwrap(),
            Action::Run(Command::ChatsDiff {
                chat_id: "chat-1".into(),
                json: false,
            })
        );
        assert_eq!(
            parse_args(&s(&["chats", "stop", "chat-1", "--json"]), None).unwrap(),
            Action::Run(Command::ChatsStop {
                chat_id: "chat-1".into(),
                json: true,
            })
        );
        assert_eq!(
            parse_args(&s(&["projects", "list", "--json"]), None).unwrap(),
            Action::Run(Command::ProjectsList { json: true })
        );
        assert_eq!(
            parse_args(&s(&["projects", "branches", "p1", "--json"]), None).unwrap(),
            Action::Run(Command::ProjectsBranches {
                project_id: "p1".into(),
                json: true,
            })
        );
        assert_eq!(
            parse_args(&s(&["agents", "list", "--json"]), None).unwrap(),
            Action::Run(Command::AgentsList { json: true })
        );
        assert_eq!(
            parse_args(&s(&["models", "list", "--refresh", "--json"]), None).unwrap(),
            Action::Run(Command::ModelsList {
                refresh: true,
                json: true,
            })
        );
        assert_eq!(
            parse_args(&s(&["skills", "list", "--chat", "c1", "--json"]), None).unwrap(),
            Action::Run(Command::SkillsList {
                chat: Some("c1".into()),
                json: true,
            })
        );
    }

    #[test]
    fn finds_only_assistant_reply_after_target_user_message() {
        let msgs = vec![
            json!({"id": "u1", "role": "user", "content": "first"}),
            json!({"id": "a1", "role": "assistant", "content": "old reply"}),
            json!({"id": "u2", "role": "user", "content": "second (errored)"}),
        ];

        // No assistant message after u2 -> must NOT return stale a1
        assert!(find_reply_after_user_message(&msgs, Some("u2")).is_none());
        // Unknown user message id -> None
        assert!(find_reply_after_user_message(&msgs, Some("u-missing")).is_none());
        // Assistant message exists after u1 -> returns a1
        assert_eq!(
            find_reply_after_user_message(&msgs, Some("u1")).unwrap()["id"],
            "a1"
        );

        let mut msgs_with_reply = msgs;
        msgs_with_reply.push(json!({"id": "a2", "role": "assistant", "content": "new reply"}));
        assert_eq!(
            find_reply_after_user_message(&msgs_with_reply, Some("u2")).unwrap()["id"],
            "a2"
        );
    }

    #[test]
    fn parses_clank_status_set_flag() {
        assert_eq!(
            parse_args(
                &s(&[
                    "clank",
                    "status",
                    "--clank",
                    "abc123",
                    "--set",
                    "Integrating reviewed commits",
                    "--json"
                ]),
                None
            )
            .unwrap(),
            Action::Run(Command::SwarmStatus {
                swarm: Some("abc123".into()),
                include_killed: false,
                set: Some("Integrating reviewed commits".into()),
                as_member: default_swarm_member(),
                json: true,
            })
        );
    }

    #[test]
    fn parses_grok_bot_commands() {
        assert_eq!(
            parse_args(&s(&["grok-bot", "list"]), None).unwrap(),
            Action::Run(Command::GrokBotList { json: false })
        );
        assert_eq!(
            parse_args(&s(&["grok-bot", "list", "--json"]), None).unwrap(),
            Action::Run(Command::GrokBotList { json: true })
        );
        assert!(parse_args(&s(&["grok-bot", "list", "extra"]), None).is_err());

        // ask with defaults
        assert_eq!(
            parse_args(&s(&["grok-bot", "ask", "pm-bot", "What is the launch plan?"]), None).unwrap(),
            Action::Run(Command::GrokBotAsk {
                bot: "pm-bot".into(),
                prompt: "What is the launch plan?".into(),
                payload: None,
                trigger_bot: None,
                wait: true,
                timeout: 120,
                json: false,
            })
        );

        // ask with all flags
        assert_eq!(
            parse_args(
                &s(&[
                    "grok-bot",
                    "ask",
                    "qa-bot",
                    "Run smoke check",
                    "--payload",
                    r#"{"branch":"main","pr":42}"#,
                    "--trigger-bot",
                    "eng",
                    "--no-wait",
                    "--timeout",
                    "45",
                    "--json"
                ]),
                None
            )
            .unwrap(),
            Action::Run(Command::GrokBotAsk {
                bot: "qa-bot".into(),
                prompt: "Run smoke check".into(),
                payload: Some(r#"{"branch":"main","pr":42}"#.into()),
                trigger_bot: Some("eng".into()),
                wait: false,
                timeout: 45,
                json: true,
            })
        );

        // ask with inline = syntax and `--` positional separator
        assert_eq!(
            parse_args(
                &s(&[
                    "grok-bot",
                    "ask",
                    "--payload=[1,2,3]",
                    "--trigger-bot=pm",
                    "--timeout=90",
                    "--",
                    "pm-bot",
                    "--leading-dash prompt"
                ]),
                None
            )
            .unwrap(),
            Action::Run(Command::GrokBotAsk {
                bot: "pm-bot".into(),
                prompt: "--leading-dash prompt".into(),
                payload: Some("[1,2,3]".into()),
                trigger_bot: Some("pm".into()),
                wait: true,
                timeout: 90,
                json: false,
            })
        );

        // status
        assert_eq!(
            parse_args(&s(&["grok-bot", "status", "gbr_123", "--json"]), None).unwrap(),
            Action::Run(Command::GrokBotStatus {
                request_id: "gbr_123".into(),
                json: true,
            })
        );

        // requests with default and custom limit
        assert_eq!(
            parse_args(&s(&["grok-bot", "requests"]), None).unwrap(),
            Action::Run(Command::GrokBotRequests {
                limit: 20,
                json: false,
            })
        );
        assert_eq!(
            parse_args(&s(&["grok-bot", "requests", "--limit", "5", "--json"]), None).unwrap(),
            Action::Run(Command::GrokBotRequests {
                limit: 5,
                json: true,
            })
        );
        assert_eq!(
            parse_args(&s(&["grok-bot", "requests", "-n", "10"]), None).unwrap(),
            Action::Run(Command::GrokBotRequests {
                limit: 10,
                json: false,
            })
        );
    }

    #[test]
    fn validates_grok_bot_errors_and_help() {
        // Help screens
        assert_eq!(
            parse_args(&s(&["grok-bot"]), None).unwrap(),
            Action::Help(GROK_BOT_HELP)
        );
        assert_eq!(
            parse_args(&s(&["grok-bot", "--help"]), None).unwrap(),
            Action::Help(GROK_BOT_HELP)
        );
        assert_eq!(
            parse_args(&s(&["grok-bot", "list", "--help"]), None).unwrap(),
            Action::Help(GROK_BOT_LIST_HELP)
        );
        assert_eq!(
            parse_args(&s(&["grok-bot", "ask", "--help"]), None).unwrap(),
            Action::Help(GROK_BOT_ASK_HELP)
        );
        assert_eq!(
            parse_args(&s(&["grok-bot", "status", "--help"]), None).unwrap(),
            Action::Help(GROK_BOT_STATUS_HELP)
        );
        assert_eq!(
            parse_args(&s(&["grok-bot", "requests", "--help"]), None).unwrap(),
            Action::Help(GROK_BOT_REQUESTS_HELP)
        );

        // Invalid JSON payload
        let err = parse_args(
            &s(&["grok-bot", "ask", "pm", "hi", "--payload", "{not-json}"]),
            None,
        )
        .unwrap_err();
        assert!(err.contains("Invalid --payload JSON"), "got: {err}");

        // Missing args
        assert!(parse_args(&s(&["grok-bot", "ask"]), None).is_err());
        assert!(parse_args(&s(&["grok-bot", "ask", "pm"]), None).is_err());
        assert!(parse_args(&s(&["grok-bot", "ask", "   ", "hello"]), None).is_err());
        assert!(parse_args(&s(&["grok-bot", "ask", "pm", "   "]), None).is_err());
        assert!(parse_args(&s(&["grok-bot", "ask", "pm", "hi", "extra"]), None).is_err());
        assert!(parse_args(&s(&["grok-bot", "ask", "pm", "hi", "--trigger-bot", ""]), None).is_err());
        assert!(parse_args(&s(&["grok-bot", "ask", "pm", "hi", "--timeout", "0"]), None).is_err());
        assert!(parse_args(&s(&["grok-bot", "ask", "pm", "hi", "--timeout", "abc"]), None).is_err());
        assert!(parse_args(&s(&["grok-bot", "ask", "pm", "hi", "--bogus"]), None).is_err());
        assert!(parse_args(&s(&["grok-bot", "status"]), None).is_err());
        assert!(parse_args(&s(&["grok-bot", "status", "gbr_1", "extra"]), None).is_err());
        assert!(parse_args(&s(&["grok-bot", "requests", "--limit", "0"]), None).is_err());
        assert!(parse_args(&s(&["grok-bot", "requests", "--limit", "nope"]), None).is_err());
        assert!(parse_args(&s(&["grok-bot", "unknown"]), None).is_err());
    }

    #[test]
    fn grok_bot_http_timeout_exceeds_wait_timeout() {
        let cmd_default = Command::GrokBotAsk {
            bot: "pm".into(),
            prompt: "hi".into(),
            payload: None,
            trigger_bot: None,
            wait: true,
            timeout: 120,
            json: false,
        };
        assert_eq!(command_http_timeout(&cmd_default), Duration::from_secs(150));

        let cmd_long = Command::GrokBotAsk {
            bot: "pm".into(),
            prompt: "hi".into(),
            payload: None,
            trigger_bot: None,
            wait: true,
            timeout: 300,
            json: false,
        };
        assert_eq!(command_http_timeout(&cmd_long), Duration::from_secs(330));

        let cmd_short = Command::GrokBotAsk {
            bot: "pm".into(),
            prompt: "hi".into(),
            payload: None,
            trigger_bot: None,
            wait: true,
            timeout: 10,
            json: false,
        };
        assert!(command_http_timeout(&cmd_short) >= Duration::from_secs(60));

        let cmd_async = Command::GrokBotAsk {
            bot: "pm".into(),
            prompt: "hi".into(),
            payload: None,
            trigger_bot: None,
            wait: false,
            timeout: 120,
            json: false,
        };
        assert_eq!(command_http_timeout(&cmd_async), Duration::from_secs(60));
    }

    #[test]
    fn formats_grok_bot_human_outputs() {
        let list_cmd = Command::GrokBotList { json: false };
        let bots = json!([
            {
                "id": "gb_1",
                "name": "PM Grok",
                "slug": "pm-grok",
                "role": "Product triage",
                "default_target_persona_id": "pm"
            }
        ]);
        let list_out = format_human_output(&list_cmd, &bots);
        assert!(list_out.contains("pm-grok"));
        assert!(list_out.contains("gb_1"));
        assert!(list_out.contains("PM Grok"));
        assert!(list_out.contains("pm"));
        assert!(list_out.contains("Product triage"));

        let ask_cmd = Command::GrokBotAsk {
            bot: "pm-grok".into(),
            prompt: "Status?".into(),
            payload: None,
            trigger_bot: None,
            wait: true,
            timeout: 120,
            json: false,
        };
        let completed = json!({
            "id": "gbr_1",
            "bot_id": "gb_1",
            "bot_name": "PM Grok",
            "status": "completed",
            "summary": "All green",
            "answer": "Detailed report here.",
            "target_persona_id": "pm",
            "triggered_id": "trg_42"
        });
        let completed_out = format_human_output(&ask_cmd, &completed);
        assert!(completed_out.contains("gbr_1"));
        assert!(completed_out.contains("PM Grok"));
        assert!(completed_out.contains("completed"));
        assert!(completed_out.contains("trg_42"));
        assert!(completed_out.contains("All green"));
        assert!(completed_out.contains("Detailed report here."));

        let pending = json!({
            "id": "gbr_2",
            "bot_id": "gb_1",
            "bot_name": "PM Grok",
            "status": "pending"
        });
        let pending_out = format_human_output(&ask_cmd, &pending);
        assert!(pending_out.contains("gbr_2"));
        assert!(pending_out.contains("pending"));
        assert!(pending_out.contains("clankers grok-bot status gbr_2"));

        let status_cmd = Command::GrokBotStatus {
            request_id: "gbr_3".into(),
            json: false,
        };
        let failed = json!({
            "id": "gbr_3",
            "bot_id": "gb_1",
            "bot_name": "PM Grok",
            "status": "failed",
            "error": "Webhook 502"
        });
        let failed_out = format_human_output(&status_cmd, &failed);
        assert!(failed_out.contains("failed"));
        assert!(failed_out.contains("Webhook 502"));

        let reqs_cmd = Command::GrokBotRequests {
            limit: 20,
            json: false,
        };
        let reqs = json!([completed, failed]);
        let reqs_out = format_human_output(&reqs_cmd, &reqs);
        assert!(reqs_out.contains("gbr_1 [completed] PM Grok"));
        assert!(reqs_out.contains("triggered=trg_42"));
        assert!(reqs_out.contains("gbr_3 [failed] PM Grok"));
    }

    #[test]
    fn parses_chats_parity_and_inbox_commands() {
        assert_eq!(
            parse_args(&s(&["chats", "list", "--inbox", "--json"]), None).unwrap(),
            Action::Run(Command::ChatsList {
                project: None,
                inbox: true,
                archived: false,
                limit: 30,
                json: true,
            })
        );

        assert_eq!(
            parse_args(
                &s(&[
                    "chats",
                    "create",
                    "--title",
                    "Spec draft",
                    "--inbox",
                    "--inbox-badge",
                    "Prepping",
                    "--inbox-summary",
                    "Drafting API spec",
                    "--json"
                ]),
                None
            )
            .unwrap(),
            Action::Run(Command::ChatsCreate {
                title: Some("Spec draft".into()),
                project: None,
                branch: None,
                worktree: false,
                agent: None,
                model: None,
                inbox: true,
                inbox_badge: Some("Prepping".into()),
                inbox_summary: Some("Drafting API spec".into()),
                draft_prompt: None,
                draft_prompt_file: None,
                prompt: None,
                prompt_file: None,
                context_json: None,
                wait: false,
                timeout: 600,
                json: true,
            })
        );

        assert_eq!(
            parse_args(
                &s(&[
                    "chats",
                    "update",
                    "chat-1",
                    "--title",
                    "Renamed",
                    "--pin",
                    "--unarchive",
                    "--model",
                    "opus",
                    "--agent",
                    "claude",
                    "--branch",
                    "feat/inbox",
                    "--inbox-state",
                    "accepted",
                    "--inbox-badge",
                    "Spec ready",
                    "--inbox-summary",
                    "Ready for review",
                    "--json"
                ]),
                None
            )
            .unwrap(),
            Action::Run(Command::ChatsUpdate {
                chat_id: "chat-1".into(),
                title: Some("Renamed".into()),
                pinned: Some(true),
                archived: Some(false),
                model: Some("opus".into()),
                agent: Some("claude".into()),
                branch: Some("feat/inbox".into()),
                inbox_state: Some(Some("accepted".into())),
                inbox_badge: Some("Spec ready".into()),
                inbox_summary: Some("Ready for review".into()),
                draft_prompt: None,
                json: true,
            })
        );

        assert_eq!(
            parse_args(&s(&["chats", "update", "chat-1", "--inbox-state", "none"]), None).unwrap(),
            Action::Run(Command::ChatsUpdate {
                chat_id: "chat-1".into(),
                title: None,
                pinned: None,
                archived: None,
                model: None,
                agent: None,
                branch: None,
                inbox_state: Some(None),
                inbox_badge: None,
                inbox_summary: None,
                draft_prompt: None,
                json: false,
            })
        );
        // Validation errors on chats update
        assert!(parse_args(&s(&["chats", "update", "chat-1"]), None).is_err());
        assert!(parse_args(&s(&["chats", "update", "chat-1", "--pin", "--unpin"]), None).is_err());
        assert!(parse_args(&s(&["chats", "update", "chat-1", "--archive", "--unarchive"]), None).is_err());
        assert!(parse_args(&s(&["chats", "update", "chat-1", "--inbox-state", "bogus"]), None).is_err());

        assert_eq!(
            parse_args(&s(&["chats", "delete", "chat-9", "--json"]), None).unwrap(),
            Action::Run(Command::ChatsDelete {
                chat_id: "chat-9".into(),
                json: true,
            })
        );

        assert_eq!(
            parse_args(
                &s(&[
                    "chats",
                    "handoff",
                    "chat-1",
                    "--preview",
                    "--title",
                    "Next",
                    "--model",
                    "neon",
                    "--agent",
                    "agy",
                    "--project",
                    "p1",
                    "--branch",
                    "main",
                    "--worktree",
                    "--json"
                ]),
                None
            )
            .unwrap(),
            Action::Run(Command::ChatsHandoff {
                chat_id: "chat-1".into(),
                preview: true,
                title: Some("Next".into()),
                model: Some("neon".into()),
                agent: Some("agy".into()),
                project: Some("p1".into()),
                branch: Some("main".into()),
                worktree: true,
                json: true,
            })
        );

        assert_eq!(
            parse_args(&s(&["chats", "guide", "chat-1", "--generate", "--json"]), None).unwrap(),
            Action::Run(Command::ChatsGuide {
                chat_id: "chat-1".into(),
                generate: true,
                json: true,
            })
        );
        assert_eq!(
            parse_args(&s(&["chats", "files", "chat-1", "--read", "docs/spec.md"]), None).unwrap(),
            Action::Run(Command::ChatsFiles {
                chat_id: "chat-1".into(),
                read: Some("docs/spec.md".into()),
                json: false,
            })
        );
        assert_eq!(
            parse_args(
                &s(&[
                    "chats",
                    "doc-comments",
                    "chat-1",
                    "--add",
                    "--path",
                    "README.md",
                    "--quote",
                    "Overview",
                    "--comment",
                    "Clarify setup",
                    "--json"
                ]),
                None
            )
            .unwrap(),
            Action::Run(Command::ChatsDocComments {
                chat_id: "chat-1".into(),
                add: true,
                path: Some("README.md".into()),
                quote: Some("Overview".into()),
                comment: Some("Clarify setup".into()),
                json: true,
            })
        );
        assert!(parse_args(&s(&["chats", "doc-comments", "chat-1", "--add"]), None).is_err());
        assert!(parse_args(&s(&["chats", "doc-comments", "chat-1", "--comment", "hi"]), None).is_err());

        assert_eq!(
            parse_args(&s(&["chats", "context-reset", "chat-1", "--json"]), None).unwrap(),
            Action::Run(Command::ChatsContextReset {
                chat_id: "chat-1".into(),
                json: true,
            })
        );
        assert_eq!(
            parse_args(&s(&["chats", "git-status", "--json"]), None).unwrap(),
            Action::Run(Command::ChatsGitStatus { json: true })
        );
    }

    #[test]
    fn parses_team_persona_outcomes_and_projects_commands() {
        assert_eq!(
            parse_args(
                &s(&[
                    "team",
                    "persona",
                    "create",
                    "--name",
                    "Release Bot",
                    "--role",
                    "Release Manager",
                    "--prompt",
                    "Watch releases",
                    "--schedule",
                    "60",
                    "--runtime",
                    "acp",
                    "--agent",
                    "agy",
                    "--model",
                    "neon",
                    "--initials",
                    "RB",
                    "--accent",
                    "#2563eb",
                    "--enabled",
                    "--json"
                ]),
                None
            )
            .unwrap(),
            Action::Run(Command::TeamPersonaCreate {
                name: "Release Bot".into(),
                role: "Release Manager".into(),
                prompt: Some("Watch releases".into()),
                prompt_file: None,
                schedule: Some(60),
                runtime: Some("acp".into()),
                agent: Some("agy".into()),
                model: Some("neon".into()),
                initials: Some("RB".into()),
                accent: Some("#2563eb".into()),
                enabled: Some(true),
                json: true,
            })
        );
        assert!(parse_args(&s(&["team", "persona", "create", "--name", "X"]), None).is_err());
        assert!(parse_args(
            &s(&["team", "persona", "create", "--name", "X", "--role", "R", "--runtime", "bad"]),
            None
        )
        .is_err());

        assert_eq!(
            parse_args(
                &s(&[
                    "team",
                    "persona",
                    "update",
                    "pm",
                    "--role",
                    "Principal PM",
                    "--schedule",
                    "0",
                    "--disabled",
                    "--json"
                ]),
                None
            )
            .unwrap(),
            Action::Run(Command::TeamPersonaUpdate {
                id: "pm".into(),
                name: None,
                role: Some("Principal PM".into()),
                prompt: None,
                prompt_file: None,
                schedule: Some(0),
                runtime: None,
                agent: None,
                model: None,
                enabled: Some(false),
                json: true,
            })
        );
        assert!(parse_args(&s(&["team", "persona", "update", "pm"]), None).is_err());

        assert_eq!(
            parse_args(&s(&["team", "persona", "delete", "custom-bot", "--json"]), None).unwrap(),
            Action::Run(Command::TeamPersonaDelete {
                id: "custom-bot".into(),
                json: true,
            })
        );

        assert_eq!(
            parse_args(
                &s(&[
                    "team",
                    "outcomes",
                    "--chat",
                    "c1",
                    "--title",
                    "Shipped auth",
                    "--status",
                    "completed",
                    "--summary",
                    "All tests pass",
                    "--card",
                    "card-1",
                    "--project-name",
                    "Clankers",
                    "--json"
                ]),
                None
            )
            .unwrap(),
            Action::Run(Command::TeamOutcomes {
                chat: "c1".into(),
                title: "Shipped auth".into(),
                status: "completed".into(),
                summary: Some("All tests pass".into()),
                card: Some("card-1".into()),
                project_name: Some("Clankers".into()),
                json: true,
            })
        );
        assert!(parse_args(
            &s(&["team", "outcomes", "--chat", "c1", "--title", "T", "--status", "nope"]),
            None
        )
        .is_err());

        assert_eq!(
            parse_args(&s(&["projects", "get", "p1", "--json"]), None).unwrap(),
            Action::Run(Command::ProjectsGet {
                project_id: "p1".into(),
                json: true,
            })
        );
        assert_eq!(
            parse_args(
                &s(&[
                    "projects",
                    "create",
                    "--name",
                    "Web",
                    "--path",
                    "/tmp/web",
                    "--color",
                    "#10b981",
                    "--description",
                    "Web repo",
                    "--json"
                ]),
                None
            )
            .unwrap(),
            Action::Run(Command::ProjectsCreate {
                name: "Web".into(),
                path: "/tmp/web".into(),
                color: Some("#10b981".into()),
                description: Some("Web repo".into()),
                json: true,
            })
        );
        assert!(parse_args(&s(&["projects", "create", "--name", "Web"]), None).is_err());
        assert_eq!(
            parse_args(
                &s(&["projects", "update", "p1", "--name", "Web v2", "--json"]),
                None
            )
            .unwrap(),
            Action::Run(Command::ProjectsUpdate {
                project_id: "p1".into(),
                name: Some("Web v2".into()),
                path: None,
                color: None,
                description: None,
                json: true,
            })
        );
        assert!(parse_args(&s(&["projects", "update", "p1"]), None).is_err());
        assert_eq!(
            parse_args(&s(&["projects", "delete", "p1", "--json"]), None).unwrap(),
            Action::Run(Command::ProjectsDelete {
                project_id: "p1".into(),
                json: true,
            })
        );
    }

    #[test]
    fn parses_new_top_level_domains() {
        assert_eq!(
            parse_args(&s(&["search", "bot inbox", "--limit", "10", "--json"]), None).unwrap(),
            Action::Run(Command::Search {
                query: "bot inbox".into(),
                limit: Some(10),
                json: true,
            })
        );

        assert_eq!(
            parse_args(&s(&["terminals", "list", "--json"]), None).unwrap(),
            Action::Run(Command::TerminalsList {
                chat: None,
                json: true,
            })
        );
        assert_eq!(
            parse_args(
                &s(&[
                    "terminals",
                    "create",
                    "--cwd",
                    "/tmp",
                    "--chat",
                    "c1",
                    "--cols",
                    "120",
                    "--rows",
                    "40",
                    "--json"
                ]),
                None
            )
            .unwrap(),
            Action::Run(Command::TerminalsCreate {
                cwd: Some("/tmp".into()),
                chat: Some("c1".into()),
                cols: Some(120),
                rows: Some(40),
                json: true,
            })
        );
        assert_eq!(
            parse_args(&s(&["terminals", "delete", "term-1", "--json"]), None).unwrap(),
            Action::Run(Command::TerminalsDelete {
                id: "term-1".into(),
                json: true,
            })
        );
        assert_eq!(
            parse_args(&s(&["terminals", "buffer", "term-1", "--json"]), None).unwrap(),
            Action::Run(Command::TerminalsBuffer {
                id: "term-1".into(),
                json: true,
            })
        );
        assert_eq!(
            parse_args(
                &s(&["terminals", "input", "term-1", "--text", "ls -la\n", "--json"]),
                None
            )
            .unwrap(),
            Action::Run(Command::TerminalsInput {
                id: "term-1".into(),
                text: Some("ls -la\n".into()),
                file: None,
                json: true,
            })
        );
        assert!(parse_args(&s(&["terminals", "input", "term-1"]), None).is_err());
        assert!(parse_args(
            &s(&["terminals", "input", "term-1", "--text", "hi", "--file", "-"]),
            None
        )
        .is_err());

        assert_eq!(
            parse_args(&s(&["approvals", "list", "--json"]), None).unwrap(),
            Action::Run(Command::ApprovalsList {
                all: false,
                json: true,
            })
        );
        assert_eq!(
            parse_args(&s(&["permissions", "list", "--json"]), None).unwrap(),
            Action::Run(Command::PermissionsList { json: true })
        );
        assert_eq!(
            parse_args(&s(&["settings", "get", "--json"]), None).unwrap(),
            Action::Run(Command::SettingsGet { json: true })
        );

        assert_eq!(
            parse_args(&s(&["usage"]), None).unwrap(),
            Action::Run(Command::Usage {
                provider: None,
                json: false,
            })
        );
        assert_eq!(
            parse_args(&s(&["usage", "--provider", "claude", "--json"]), None).unwrap(),
            Action::Run(Command::Usage {
                provider: Some("claude".into()),
                json: true,
            })
        );
        assert!(parse_args(&s(&["usage", "--provider", "openai"]), None).is_err());

        assert_eq!(
            parse_args(&s(&["ui", "state", "--json"]), None).unwrap(),
            Action::Run(Command::UiState { json: true })
        );
        assert_eq!(
            parse_args(
                &s(&[
                    "ui",
                    "open",
                    "chat",
                    "--id",
                    "c1",
                    "--drawer",
                    "diff",
                    "--split",
                    "c2",
                    "--json"
                ]),
                None
            )
            .unwrap(),
            Action::Run(Command::UiOpen {
                target: "chat".into(),
                id: Some("c1".into()),
                drawer: Some("diff".into()),
                split: Some("c2".into()),
                json: true,
            })
        );
        assert!(parse_args(&s(&["ui", "open", "bogus"]), None).is_err());
        assert!(parse_args(&s(&["ui", "open", "chat", "--drawer", "invalid"]), None).is_err());
        assert_eq!(
            parse_args(
                &s(&["ui", "toast", "Spec is ready!", "--tone", "success", "--json"]),
                None
            )
            .unwrap(),
            Action::Run(Command::UiToast {
                message: "Spec is ready!".into(),
                tone: Some("success".into()),
                json: true,
            })
        );
        assert!(parse_args(&s(&["ui", "toast", "Hello", "--tone", "loud"]), None).is_err());
        assert!(parse_args(&s(&["ui", "toast"]), None).is_err());
    }

    #[test]
    fn formats_inbox_and_terminal_human_outputs() {
        let chats_cmd = Command::ChatsList {
            project: None,
            inbox: true,
            archived: false,
            limit: 30,
            json: false,
        };
        let chats = json!([
            {
                "id": "chat-1",
                "agent_id": "agy",
                "model": "neon",
                "title": "Prep Q2 roadmap",
                "inbox_state": "pending",
                "inbox_badge": "Spec ready",
                "inbox_summary": "Draft ready for review"
            }
        ]);
        let chats_out = format_human_output(&chats_cmd, &chats);
        assert!(chats_out.contains("inbox:pending · Spec ready"));
        assert!(chats_out.contains("Draft ready for review"));

        let buf_cmd = Command::TerminalsBuffer {
            id: "t1".into(),
            json: false,
        };
        let buf = json!({
            "id": "t1",
            "data_b64": BASE64_STANDARD.encode("hello terminal\n"),
            "status": "running"
        });
        assert_eq!(format_human_output(&buf_cmd, &buf), "hello terminal\n");
    }

    #[test]
    fn parses_work_board_commands() {
        assert_eq!(
            parse_args(
                &s(&["work", "list", "--project", "p1", "--linear", "ENG-12", "--all", "--json"]),
                None
            )
            .unwrap(),
            Action::Run(Command::WorkList {
                project_id: Some("p1".into()),
                status: None,
                linear_key: Some("ENG-12".into()),
                include_done: true,
                json: true,
            })
        );
        assert_eq!(
            parse_args(
                &s(&[
                    "work", "upsert", "--title", "Auth cleanup", "--linear", "ENG-42",
                    "--area", "backend/src/auth.rs", "--status", "in_flight"
                ]),
                None
            )
            .unwrap(),
            Action::Run(Command::WorkUpsert {
                id: None,
                title: "Auth cleanup".into(),
                summary: None,
                status: Some("in_flight".into()),
                project_id: None,
                branch: None,
                chat_id: None,
                swarm_id: None,
                linear_keys: vec!["ENG-42".into()],
                areas: vec!["backend/src/auth.rs".into()],
                owner: None,
                json: false,
            })
        );
        assert_eq!(
            parse_args(
                &s(&["work", "note", "wrk_1", "--text", "Touching routes", "--author", "pm"]),
                None
            )
            .unwrap(),
            Action::Run(Command::WorkNote {
                id: "wrk_1".into(),
                author: Some("pm".into()),
                text: "Touching routes".into(),
                json: false,
            })
        );
        assert_eq!(
            parse_args(
                &s(&["work", "check", "--title", "ENG-42"]),
                Some("chat-9".into())
            )
            .unwrap(),
            Action::Run(Command::WorkCheck {
                title: Some("ENG-42".into()),
                text: None,
                project_id: None,
                branch: None,
                linear_keys: vec![],
                areas: vec![],
                exclude_chat_id: Some("chat-9".into()),
                json: false,
            })
        );
    }
}
