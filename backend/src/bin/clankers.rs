use serde_json::{json, Map, Value};
use std::env;
use std::io::Read;
use std::process::ExitCode;
use std::time::Duration;

const DEFAULT_API_URL: &str = "http://127.0.0.1:47821";
const READ_TIMEOUT_SECS: u64 = 30;
const MUTATION_TIMEOUT_SECS: u64 = 330;

const TOP_HELP: &str = "\
clankers — Local CLI bridge for Clankers integrations

USAGE:
  clankers <domain> <subcommand> [options]

DOMAINS:
  linear    List, inspect, comment on, and update Linear issues
  slack     List Slack channels, read history, and post messages
  browser   Capture browser page screenshots into Clankers
  clank     Orchestrate multi-provider agent clanks (Claude, Antigravity Gemini 4, Cursor)

OPTIONS:
  -h, --help      Show help (use `clankers <domain> --help` for subcommands)
  -V, --version   Show version

ENVIRONMENT:
  CLANKERS_API_URL        Loopback backend URL (default: http://127.0.0.1:47821)
  CLANKERS_SESSION_TOKEN  Scoped session token (fallback: CLANKERS_AUTH_TOKEN)
  CLANKERS_CHAT_ID        Default chat ID for `browser capture` / `clank init`
  CLANKERS_CLANK_ID       Default clank ID for `clankers clank` commands

NOTE:
  Mutating commands (`linear comment`, `linear update`, `slack post`) may pause
  until the user approves or rejects the action in the Clankers UI.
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
  status    Show clank member roster & live activity [--clank <id>] [--include-killed]
  title     Set clank title <title> [--clank <id>]
  plan      Get or set plan.json [--clank <id>] [--file <path> | --stdin]
  add       Add worker(s) <name> (--brief <t> | --stdin) [--backend claude|agy|cursor|mock] [--model <m>] [--effort <e>] [--workspace inherit|share|branch] [--channel <c>]... [--n <N>] [--task <s>]... [--fork <m>] [--role <r>] [--as <caller>]
  post      Post a board message [<text> | --stdin] [--as <member>] [--channel <ch>]
  read      Read board messages [--since <N>] [--seqs 4,6] [--channel <ch>] [--author <a>] [--search <q>] [--limit <N>] [--as <member>]
  wait      Sleep until a matching board message arrives [--since <N>] [--as <member>] [--mentions-only true|false] [--timeout <secs>]
  model     Switch a waiting worker's model in-place <name> <model> [--backend <b>] [--effort <e>] [--reason <r>] [--as <caller>]
  kill      Kill a worker or sharded group <name> [--as <caller>]
  channel   Manage channels (create|list|subscribe|unsubscribe|archive)
  overview  Get Overview tab payload (goal, threads, team, screenshots)
  graph     Get Graph tab payload (nodes & spawn/mention edges)
  snapshot  Get complete clank snapshot (all 4 tabs)
  stop      Stop active clank workers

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
        "browser" => parse_browser(&raw_args[1..], default_chat_id),
        "clank" | "swarm" => parse_swarm(&raw_args[1..], default_chat_id),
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
            let mut json = false;
            let mut i = 0;
            while i < rest.len() {
                let (flag, inline) = split_flag(&rest[i]);
                match flag {
                    "--clank" | "--swarm" => swarm = Some(next_flag_value(rest, &mut i, "--clank", inline)?),
                    "--include-killed" if inline.is_none() => include_killed = true,
                    "--json" if inline.is_none() => json = true,
                    other => return Err(format!("Unknown option `{other}` for `clankers clank status`.")),
                }
                i += 1;
            }
            Ok(Action::Run(Command::SwarmStatus {
                swarm,
                include_killed,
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
        Command::SwarmStatus { .. } => {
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
    }
}

fn read_all_stdin() -> Result<String, String> {
    let mut s = String::new();
    std::io::stdin()
        .read_to_string(&mut s)
        .map_err(|e| format!("Failed to read stdin: {e}"))?;
    Ok(s)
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

async fn execute(cmd: Command) -> Result<String, String> {
    let raw_api_url = env::var("CLANKERS_API_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_API_URL.to_string());
    let base_url = validate_loopback_url(&raw_api_url)?;
    let token = resolve_token();

    let is_mutating = matches!(
        cmd,
        Command::LinearComment { .. }
            | Command::LinearUpdate { .. }
            | Command::SlackPost { .. }
            | Command::BrowserCapture { .. }
    );
    let is_long_wait = matches!(cmd, Command::SwarmWait { .. });
    let timeout = if let Command::SwarmWait { timeout, .. } = cmd {
        Duration::from_secs(timeout.saturating_add(15))
    } else if is_mutating || is_long_wait {
        Duration::from_secs(MUTATION_TIMEOUT_SECS)
    } else {
        Duration::from_secs(READ_TIMEOUT_SECS)
    };

    let client = reqwest::Client::builder()
        .timeout(timeout)
        .build()
        .map_err(|e| format!("Failed to initialize HTTP client: {e}"))?;

    let (json_output, mut req_builder) = match &cmd {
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
            json,
        } => {
            let sid = resolve_swarm_id(swarm.as_deref(), &client, &base_url, token.as_deref()).await?;
            let sid = encode_path_segment(&sid);
            (
                *json,
                client
                    .get(format!("{base_url}/api/swarms/{sid}/members"))
                    .query(&[("include_killed", include_killed.to_string())]),
            )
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
                    return Err(format!(
                        "Unknown channel op `{other}` (expected create|list|subscribe|unsubscribe|archive)"
                    ));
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
    };

    if let Some(tok) = token {
        req_builder = req_builder.bearer_auth(tok);
    }

    let response = req_builder
        .send()
        .await
        .map_err(|e| format!("Failed to reach Clankers backend at {base_url}: {e}"))?;

    let status = response.status();
    let body_text = response
        .text()
        .await
        .map_err(|e| format!("Failed to read response body: {e}"))?;

    if !status.is_success() {
        return Err(format_error_response(status, &body_text));
    }

    let parsed: Value = if body_text.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(&body_text).unwrap_or_else(|_| Value::String(body_text.clone()))
    };

    if json_output {
        serde_json::to_string_pretty(&parsed)
            .map_err(|e| format!("Failed to format JSON output: {e}"))
    } else {
        Ok(format_human_output(&cmd, &parsed))
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let default_chat = env::var("CLANKERS_CHAT_ID").ok();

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
                eprintln!("{err}");
                ExitCode::from(1)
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
}
