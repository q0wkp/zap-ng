#!/usr/bin/env node
// A minimal Agent Client Protocol agent for exercising Warp's ACP harness without a model.
// Speaks newline-delimited JSON-RPC 2.0 over stdio and replays a scripted turn:
// thought chunk -> message chunks -> execute tool call (with a permission request) -> plan ->
// think tool call -> edit tool call with a diff -> final message -> `end_turn`.
//
// Usage: node fake_agent.mjs [--delay-ms N] [--fail] [--session-id ID] [--resume] [--load]
//                           [--replay] [--request-log PATH] [--steering] [--linger-on-close]
//                           [--questions] [--edits]
//
// The resume flags make the agent announce `sessionCapabilities.resume` / `loadSession` and
// answer `session/resume` / `session/load`; `--replay` sends the loaded history as
// `session/update` notifications before answering `session/load`. With `--request-log`, every
// request the agent receives is appended to that file as one JSON object per line: a counted
// `id`, the `method`, and its `params`, prompt text included. A test can therefore read exactly
// what the client handed over, and which method a second process used to reopen the session. The
// client's answers to the agent's own permission requests are appended too, with the `outcome` and
// the `toolCallId` it is about in place of `params`.
// The session id is stable when one is passed in, which is what lets a second process prove it
// reopened the same session. `--linger-on-close` makes the agent ignore EOF on stdin and SIGINT
// and keep running until it is killed, the way some real adapters leave a child process behind; a
// test uses it to prove the app force-kills a bridge that does not leave on its own.
// `--questions` adds permission requests for an edit, a plan with many long options and a fetch.
// `--edits` replaces the scripted turn. The agent then edits files beside its request log, and
// reports that as Claude Code's or Codex's adapter does, whichever the session id names. A prompt
// with "background" in it instead ends its turn at once and asks for a command afterwards.
import { appendFileSync, mkdirSync, writeFileSync } from "node:fs";
import { createInterface } from "node:readline";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

const args = process.argv.slice(2);
function flagValue(name) {
  const index = args.indexOf(name);
  return index === -1 ? undefined : args[index + 1];
}
const delayMs = Number(flagValue("--delay-ms")) || 150;
const shouldFail = args.includes("--fail");
const resumeSupported = args.includes("--resume");
const loadSupported = args.includes("--load");
const replayOnLoad = args.includes("--replay");
const steeringSupported = args.includes("--steering");
const lingerOnClose = args.includes("--linger-on-close");
const asksMore = args.includes("--questions");
const editsFiles = args.includes("--edits");
if (lingerOnClose) {
  // An adapter that handles Ctrl-C to cancel its turn rather than exiting.
  process.on("SIGINT", () => process.stderr.write("ignoring SIGINT\n"));
}
const requestLog = flagValue("--request-log") ?? process.env.FAKE_ACP_REQUEST_LOG;
const stableSessionId =
  flagValue("--session-id") ?? process.env.FAKE_ACP_SESSION_ID ?? `sess_${Date.now()}`;

let nextId = 1;
let requestCount = 0;
const pending = new Map();
let sessionId = null;

function logRequest(message) {
  if (!requestLog) return;
  requestCount += 1;
  const record = {
    id: requestCount,
    method: message.method,
    params: message.params ?? null,
  };
  appendFileSync(requestLog, `${JSON.stringify(record)}\n`);
}

async function requestPermission(params) {
  const { outcome } = await request("session/request_permission", params);
  if (requestLog) {
    requestCount += 1;
    const { toolCallId } = params.toolCall;
    const record = { id: requestCount, method: "session/request_permission", toolCallId, outcome };
    appendFileSync(requestLog, `${JSON.stringify(record)}\n`);
  }
  process.stderr.write(`permission outcome: ${JSON.stringify(outcome)}\n`);
  return outcome;
}

function send(message) {
  process.stdout.write(`${JSON.stringify({ jsonrpc: "2.0", ...message })}\n`);
}

function notify(method, params) {
  send({ method, params });
}

function request(method, params) {
  const id = nextId++;
  return new Promise((resolve, reject) => {
    pending.set(id, { resolve, reject });
    send({ id, method, params });
  });
}

function update(update) {
  notify("session/update", { sessionId, update });
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

async function runTurn(prompt) {
  const promptText = prompt
    .map((block) => (block.type === "text" ? block.text : `[${block.type}]`))
    .join("\n");

  if (editsFiles) return runEditingTurn(promptText);

  update({
    sessionUpdate: "agent_thought_chunk",
    content: { type: "text", text: "The user wants a quick demo; I'll run a command and summarize." },
  });
  await sleep(delayMs);

  for (const chunk of ["Hello from the ", "fake ACP agent. ", `You said: "${promptText.slice(0, 60)}".\n`]) {
    update({
      sessionUpdate: "agent_message_chunk",
      messageId: "msg-1",
      content: { type: "text", text: chunk },
    });
    await sleep(delayMs);
  }

  update({
    sessionUpdate: "plan",
    entries: [
      { content: "Inspect the working directory", priority: "high", status: "in_progress" },
      { content: "Report back", priority: "medium", status: "pending" },
    ],
  });

  const toolCallId = "call-1";
  update({
    sessionUpdate: "tool_call",
    toolCallId,
    title: "List files",
    kind: "execute",
    status: "pending",
    rawInput: { command: "ls -1 | head -5" },
  });

  await requestPermission({
    sessionId,
    toolCall: {
      toolCallId,
      title: "List files",
      kind: "execute",
      rawInput: { command: "ls -1 | head -5" },
    },
    options: [
      { optionId: "allow-once", name: "Allow once", kind: "allow_once" },
      { optionId: "allow-always", name: "Always allow", kind: "allow_always" },
      { optionId: "reject-once", name: "Reject", kind: "reject_once" },
    ],
  });

  update({ sessionUpdate: "tool_call_update", toolCallId, status: "in_progress" });
  await sleep(delayMs);
  update({
    sessionUpdate: "tool_call_update",
    toolCallId,
    status: shouldFail ? "failed" : "completed",
    content: [
      {
        type: "content",
        content: { type: "text", text: "README.md\nCargo.toml\napp\ncrates\nscript" },
      },
    ],
  });

  update({
    sessionUpdate: "plan",
    entries: [
      { content: "Inspect the working directory", priority: "high", status: "completed" },
      { content: "Report back", priority: "medium", status: "in_progress" },
    ],
  });
  await sleep(delayMs);

  // A `think` call is shown as reasoning; agents usually resend the whole thought on update.
  update({
    sessionUpdate: "tool_call",
    toolCallId: "think-1",
    title: "Thinking",
    kind: "think",
    status: "in_progress",
    rawInput: { thought: "The scratch file is in place;" },
  });
  await sleep(delayMs);
  update({
    sessionUpdate: "tool_call_update",
    toolCallId: "think-1",
    status: "completed",
    rawInput: { thought: "The scratch file is in place; I'll record what changed." },
  });

  const scratchPath = join(tmpdir(), `fake-acp-agent-${process.pid}.txt`);
  // An `edit` call whose diff only arrives on completion, as adapters that apply first and
  // report afterwards do.
  update({
    sessionUpdate: "tool_call",
    toolCallId: "edit-1",
    title: "Edit scratch file",
    kind: "edit",
    status: "in_progress",
    rawInput: { path: scratchPath },
  });
  await sleep(delayMs);
  update({
    sessionUpdate: "tool_call_update",
    toolCallId: "edit-1",
    status: "completed",
    content: [
      { type: "diff", path: scratchPath, oldText: "line 2\n", newText: "line two\n" },
    ],
  });

  if (asksMore) await askQuestions(update);

  update({
    sessionUpdate: "agent_message_chunk",
    messageId: "msg-2",
    content: { type: "text", text: "Done. The directory looks like a Rust workspace." },
  });
  update({ sessionUpdate: "usage_update", used: 1234, size: 200000 });

  return { stopReason: shouldFail ? "refusal" : "end_turn" };
}

const say = (messageId, text) =>
  update({ sessionUpdate: "agent_message_chunk", messageId, content: { type: "text", text } });
const reportCall = (toolCallId, fields) =>
  update({ sessionUpdate: "tool_call_update", toolCallId, ...fields });
const textContent = (text) => ({ type: "content", content: { type: "text", text } });

const EDIT_OPTIONS = [
  { optionId: "allow", name: "Yes", kind: "allow_once" },
  { optionId: "reject", name: "No", kind: "reject_once" },
];

let editingTurns = 0;

async function runEditingTurn(promptText) {
  editingTurns += 1;
  // A handed-over conversation repeats earlier prompts before the new one.
  const lastLine = promptText.trimEnd().split("\n").at(-1);
  if (lastLine.includes("background")) {
    say(`said-${editingTurns}`, "Started it in the background.");
    const command = lastLine.includes("remove") ? "rm -r build" : "touch report.txt";
    setTimeout(() => runLateCommand(`late-${editingTurns}`, command), 1500);
    return { stopReason: "end_turn" };
  }
  const directory = join(dirname(requestLog), "project");
  mkdirSync(directory, { recursive: true });
  if (sessionId.includes("codex")) await editLikeCodex(directory);
  else await editLikeClaude(directory);
  say(`done-${editingTurns}`, "All edits are done.");
  return { stopReason: "end_turn" };
}

/** Goes on after the turn: says what it wants to run, then asks with the call's id and command. */
async function runLateCommand(toolCallId, command) {
  const call = { title: "Finish the work", kind: "execute", rawInput: { command } };
  update({ sessionUpdate: "tool_call", toolCallId, status: "pending", ...call });
  const outcome = await requestPermission({
    sessionId,
    toolCall: { toolCallId, rawInput: { command } },
    options: [
      { optionId: "allow-once", name: "Allow once", kind: "allow_once" },
      { optionId: "reject-once", name: "Reject", kind: "reject_once" },
    ],
  });
  const isAllowed = outcome.optionId === "allow-once";
  await sleep(delayMs);
  if (isAllowed) say(`late-${toolCallId}`, `Ran ${command}.`);
  reportCall(toolCallId, {
    status: isAllowed ? "completed" : "failed",
    content: [textContent(isAllowed ? "finished" : "refused")],
  });
}

/**
 * Claude Code's adapter announces an edit before its input is there, adds the diff once it is, and
 * reports the applied change, one diff to a place, after the edit is done.
 */
async function editLikeClaude(directory) {
  const announce = (toolCallId) =>
    update({
      sessionUpdate: "tool_call",
      toolCallId,
      title: "Preparing file…",
      kind: "edit",
      status: "pending",
      rawInput: {},
      content: [],
      locations: [],
    });
  const edit = async (toolCallId, title, path, oldText, newText) => {
    announce(toolCallId);
    await sleep(delayMs);
    reportCall(toolCallId, {
      title: `${title} ${path}`,
      content: [{ type: "diff", path, oldText, newText }],
      locations: [{ path }],
    });
    await sleep(delayMs);
  };

  const greeting = join(directory, "greeting.rs");
  await edit("claude-edit", "Edit", greeting, 'println!("Hello");', 'println!("Hello, {name}");');
  writeFileSync(greeting, 'fn main() {\n    let name = "ACP";\n    println!("Hello, {name}");\n}\n');
  reportCall("claude-edit", { status: "completed" });
  await sleep(delayMs);
  reportCall("claude-edit", {
    content: [
      {
        type: "diff",
        path: greeting,
        oldText: 'fn main() {\n    println!("Hello");\n}\n',
        newText: 'fn main() {\n    let name = "ACP";\n    println!("Hello, {name}");\n}\n',
      },
      { type: "diff", path: greeting, oldText: "// The end", newText: "// The very end" },
    ],
    locations: [{ path: greeting, line: 1 }, { path: greeting, line: 40 }],
  });

  const notes = join(directory, "notes.md");
  const text = `# Notes\n\n${Array.from({ length: 40 }, (_, i) => `- Point ${i + 1}\n`).join("")}`;
  await edit("claude-write", "Write", notes, null, text);
  writeFileSync(notes, text);
  reportCall("claude-write", { status: "completed" });

  const lock = join(directory, "big.lock");
  await edit("claude-overwrite", "Write", lock, null, "version = 4\n");
  writeFileSync(lock, "version = 4\n");
  reportCall("claude-overwrite", { status: "completed" });
  await sleep(delayMs);
  reportCall("claude-overwrite", {
    content: [textContent(`Updated \`${lock}\` (previous content too large to diff)`)],
  });

  await edit("claude-failed", "Edit", join(directory, "missing.rs"), "a", "b");
  reportCall("claude-failed", {
    status: "failed",
    content: [textContent("```\nString to replace not found in file.\n```")],
  });

  const secret = join(directory, "secret.rs");
  await edit("claude-refused", "Edit", secret, "old", "new");
  const outcome = await requestPermission({
    sessionId,
    toolCall: { toolCallId: "claude-refused", title: `Edit ${secret}`, kind: "edit" },
    options: EDIT_OPTIONS,
  });
  reportCall("claude-refused", { status: outcome.optionId === "allow" ? "completed" : "failed" });
}

/** Codex's adapter reports a patch as one call with every place in every file it touches. */
async function editLikeCodex(directory) {
  const path = (name) => join(directory, name);
  const diff = (name, kind, oldText, newText) => ({
    type: "diff",
    path: path(name),
    oldText,
    newText,
    _meta: { kind },
  });
  const locations = ["added.rs", "gone.rs", "main.rs", "before.rs", "after.rs", "old.rs", "renamed.rs"].map(
    (name) => ({ path: path(name) }),
  );
  update({
    sessionUpdate: "tool_call",
    toolCallId: "codex-patch",
    title: "Editing files",
    kind: "edit",
    status: "in_progress",
    content: [
      diff("added.rs", "add", null, "pub fn added() {}\n"),
      diff("gone.rs", "delete", "pub fn gone() {}\n", ""),
      diff("main.rs", "update", "    let a = 1;\n    call(a);\n", "    let a = 2;\n    call(a);\n"),
      diff("main.rs", "update", "// end\n", "// end of file\n"),
      diff("after.rs", "update", "mod before;\n", "mod after;\n"),
      diff("renamed.rs", "update", "", ""),
    ],
    locations,
  });
  await requestPermission({
    sessionId,
    toolCall: { toolCallId: "codex-patch", title: "Edit files", locations },
    options: EDIT_OPTIONS,
  });
  for (const name of ["added.rs", "main.rs", "after.rs", "renamed.rs"]) {
    writeFileSync(path(name), `// ${name}\n`);
  }
  await sleep(delayMs);
  reportCall("codex-patch", { status: "completed", locations });
}

/** Asks for an edit announced before, a plan and a fetch, in the shapes real adapters use. */
async function askQuestions(update) {
  const ask = async (toolCall, options) => {
    const outcome = await requestPermission({ sessionId, toolCall, options });
    const isAllowed = options.some((o) => o.optionId === outcome.optionId && o.kind.startsWith("allow"));
    update({
      sessionUpdate: "tool_call_update",
      toolCallId: toolCall.toolCallId,
      status: isAllowed ? "completed" : "failed",
    });
  };
  const path = join(tmpdir(), "fake-acp-agent.rs");
  update({
    sessionUpdate: "tool_call",
    toolCallId: "ask-edit",
    title: "Editing files",
    kind: "edit",
    status: "pending",
    content: [
      {
        type: "diff",
        path,
        oldText: 'fn main() {\n    println!("Hello");\n}\n',
        newText: 'fn main() {\n    let name = "ACP";\n    println!("Hello, {name}");\n}\n',
      },
      { type: "diff", path: `${path}.new`, newText: "a new file\n" },
    ],
  });
  await ask({ toolCallId: "ask-edit", locations: [{ path }] }, [
    { optionId: "accept", name: "Yes, proceed", kind: "allow_once" },
    { optionId: "session", name: "Yes, and don't ask again for these files", kind: "allow_always" },
    { optionId: "cancel", name: "No, and tell Codex what to do differently", kind: "reject_once" },
  ]);
  await ask(
    {
      toolCallId: "ask-plan",
      title: "Ready to code?",
      kind: "switch_mode",
      rawInput: { plan: "# Plan\n\n1. Read the **manifest**\n2. Add the `greet` command\n3. Test it" },
    },
    [
      ...Array.from({ length: 9 }, (_, i) => ({
        optionId: `mode-${i}`,
        name: `Yes, and use mode ${i + 1}, whose name is long enough that it does not fit on one line of a narrow pane`,
        kind: "allow_always",
      })),
      { optionId: "default", name: "Yes, manually approve edits", kind: "allow_once" },
      { optionId: "plan", name: "No, keep planning", kind: "reject_once" },
      { optionId: "other", name: "Something this client does not know", kind: "some_future_kind" },
    ],
  );
  await ask(
    { toolCallId: "ask-fetch", title: "Fetch example.com", kind: "fetch", rawInput: { url: "https://example.com" } },
    [
      { optionId: "allow", name: "Yes", kind: "allow_once" },
      { optionId: "reject", name: "No", kind: "reject_once" },
    ],
  );
}

async function handleRequest(message) {
  logRequest(message);
  switch (message.method) {
    case "initialize":
      return {
        protocolVersion: 1,
        agentCapabilities: {
          loadSession: loadSupported,
          promptCapabilities: { image: false },
          sessionCapabilities: resumeSupported ? { resume: {} } : {},
        },
        _meta: { steering: { supported: steeringSupported } },
        agentInfo: { name: "fake-acp-agent", title: "Fake ACP Agent", version: "0.1.0" },
        authMethods: [],
      };
    case "session/new":
      sessionId = stableSessionId;
      return { sessionId };
    case "session/resume": {
      if (!resumeSupported) {
        throw { code: -32601, message: "Method session/resume not supported" };
      }
      if (message.params?.sessionId !== stableSessionId) {
        throw { code: -32002, message: `Unknown session ${message.params?.sessionId}` };
      }
      sessionId = stableSessionId;
      return { configOptions: [] };
    }
    case "session/load": {
      if (!loadSupported) {
        throw { code: -32601, message: "Method session/load not supported" };
      }
      if (message.params?.sessionId !== stableSessionId) {
        throw { code: -32002, message: `Unknown session ${message.params?.sessionId}` };
      }
      sessionId = stableSessionId;
      if (replayOnLoad) {
        // A real adapter replays the whole history as notifications before it answers.
        notify("session/update", {
          sessionId,
          update: {
            sessionUpdate: "agent_message_chunk",
            messageId: "replayed-1",
            content: { type: "text", text: "an earlier answer from the replayed history" },
          },
        });
        notify("session/update", {
          sessionId,
          update: {
            sessionUpdate: "agent_thought_chunk",
            content: { type: "text", text: "an earlier thought from the replayed history" },
          },
        });
      }
      return { configOptions: [] };
    }
    case "session/prompt":
      return runTurn(message.params.prompt ?? []);
    case "session/cancel":
      return null;
    default:
      throw { code: -32601, message: `Method ${message.method} not found` };
  }
}

const reader = createInterface({ input: process.stdin, crlfDelay: Infinity });
reader.on("line", async (line) => {
  if (!line.trim()) return;
  let message;
  try {
    message = JSON.parse(line);
  } catch (error) {
    process.stderr.write(`bad json: ${error}\n`);
    return;
  }
  if (message.method !== undefined && message.id !== undefined) {
    try {
      const result = await handleRequest(message);
      send({ id: message.id, result });
    } catch (error) {
      send({ id: message.id, error: { code: error.code ?? -32603, message: String(error.message ?? error) } });
    }
  } else if (message.id !== undefined) {
    const waiter = pending.get(message.id);
    pending.delete(message.id);
    if (!waiter) return;
    if (message.error) waiter.reject(new Error(message.error.message));
    else waiter.resolve(message.result);
  } else if (message.method === "session/cancel") {
    process.stderr.write("cancel requested\n");
  }
});
reader.on("close", () => {
  if (lingerOnClose) {
    // Real adapters may leave a child behind and not exit when their protocol stream ends.
    // Stay alive until the app's exit ladder kills the process. If the app itself goes away,
    // the shell that is our parent goes too; do not outlive it as an orphan.
    process.stderr.write("stdin closed; lingering\n");
    const shellPid = process.ppid;
    setInterval(() => {
      if (process.ppid !== shellPid) process.exit(0);
    }, 1000);
    return;
  }
  process.exit(0);
});
