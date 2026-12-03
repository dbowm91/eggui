# ADR-0039 — Networked scripts and broker-mediated tool programs

Status: **accepted**, 2026-12-03 (owner direction, "Review and accept ADR-0039,
then implement m026, m027 and m028 in full"). It authorizes
[Bots M026](../implementation/bots/026-canonical-fetch-and-open-reads.md),
[M027](../implementation/bots/027-networked-python-checks.md) and
[M028](../implementation/bots/028-program-tool-calls-and-ledger.md), and nothing
else. Nothing in it was implemented when it was accepted.

Related: [ADR-0017](ADR-0017-local-coding-workspaces-and-codegg-delegation.md)
(CodeGG delegation), [ADR-0019](ADR-0019-owner-bots-autonomous-wakes-and-budgets.md)
(wakes and budgets), [ADR-0020](ADR-0020-owner-bot-capability-grants.md) (grants),
[ADR-0021](ADR-0021-granular-workspace-tools.md) (workspace tools),
[ADR-0038](ADR-0038-progressive-tool-exposure.md) (tool exposure).

## Context

Three constraints in the current tree were treated as design, and the owner has
rejected all three:

1. **The read tool is provenance-bound.** `web_fetch` refuses a URL that did not
   appear in the run's search results, and allows two unlisted fetches per run
   (`main.rs:15281`ff, `web_search.rs:534`). The owner calls this a design flaw:
   it removes most of the tool's usefulness.
2. **Check VMs are offline.** `run_check_once` launches with
   `NetworkMode::None` and an environment of exactly `HOME`, `PATH` and
   `LANG` (`crates/eggui-server/src/coding/supervisor.rs:1178`–`1184`). The owner
   rejects offline as a default: a watcher should be able to read a page.
3. **Bots cannot author programs that call tools.** They can author a shell script
   whose only effect is a wake (`architecture/bots.md:666`), and they can call
   tools only inside a model turn.

The local-first product shape changes the usual answer. There are no SaaS webhooks
to receive, so the script is the integration: a Python check that fetches what it
needs, decides, and either wakes the bot or records a quiet run. CodeGG already
ships both halves of the execution model — `src/python_script/` for sandboxed
Python, and a closed Tool Programs line
(`plans/subsystems/tool-programs-roadmap.md`, ADR-0001) for broker-mediated tool
calls — and it deliberately keeps them separate. Its ADR rejected unrestricted
Python with injected tool functions because interpreter state cannot be checkpointed
and static call bounds are not reliable.

## Decision

1. **`fetch` is the canonical read tool, and provenance is not authorization.**
   The search-hit rule, the unlisted-fetch counter and
   `unlisted_fetch_url_allowed` are removed. What remains is parsing and cost:
   http/https, no credentials in the URL, at most five URLs, bounded bytes, a
   deadline and a redirect cap. Eggsearch performs the fetch and owns DNS and
   redirect checks for every hop; our layer stops second-guessing which pages it may
   read.
2. **Check VMs get network by default.** A check carries a network mode; new checks
   default to `nat` and may opt into `none`. Existing rows migrate to `none` so
   no stored script silently gains egress. The rest of the launch isolation is
   unchanged: one workspace mount, no provider descriptor, no credentials, uid 1000,
   a one-shot VM, and bounded output.
3. **Python is the first additional script language.** `sh` remains the default
   for existing rows and a supported language; new checks may be `python`. There is
   no JavaScript engine in the workspace and none is added: the coding image already
   ships Python 3 (`runtime/eggui-coding-image/README.md:34`), and CodeGG's
   execution model is Python.
4. **Tool calls from a check are broker-mediated by deterministic replay.** The
   script re-executes from the top on each round; a durable ledger replays completed
   calls; the first uncached call ends the round, the harness executes it, records
   it, and re-runs the script with the result available. There is no VM-to-host RPC
   in v1: host reachability from the container is unproven, and an RPC would add a
   second authentication model and a second audit path.
5. **The v1 palette is read-only.** A program may call `fetch` and
   `memory_search`; write, external-communication and destructive tools stay out
   until a later plan grants them under ADR-0020. The ledger, not the transcript, is
   the audit unit.
6. **CodeGG's Tool Programs is the reference, not an import.** The ledger,
   capability manifest and exactly-one-notification semantics are adopted; its
   restricted-Python IR is not, because replay gives the same checkpoint property
   with ordinary CPython and no new language frontend.

## Alternatives considered

- **Unrestricted RPC from the VM.** Direct and familiar, but it needs a
  host-reachable address that this codebase does not currently provide, a per-run
  token, a second authorization path, and it gives no replay after a crash.
- **Declarative JSON step lists.** No new runtime, but no loops, no intermediate
  state, and no way to express "read these three pages, compare, then act" without a
  model turn.
- **Import CodeGG's restricted-Python frontend and IR.** The strongest guarantee,
  but a large frontend to port and an authority model that must be re-pointed at
  EggUI's tools. Deferred; replay covers the first use cases.
- **Keep the provenance gate and the offline default.** Rejected by the owner; it is
  the status quo this ADR exists to change.

## Consequences

Positive: `fetch` becomes a general reader; a watcher is ordinary Python with
network; a bot can author a program that calls tools without a model turn per call;
every nested call is durably recorded and replayable; the design reuses a proven
CodeGG pattern instead of inventing one.

Negative: a model-authored script can reach anything the VM can reach, including
the LAN and cloud metadata; scripts and programs become durable artifacts that need
versioning, failure pause and owner visibility; tool calls consume external quota
without consuming tokens, so a second budget is required; a program must be written
to be replayable, and direct use of time or randomness breaks that unless it goes
through the prelude.

## Compatibility

- The tool rename is provider-facing only; no schema or client-API change. A stale
  call to `web_fetch` is refused like any unknown tool.
- Migration 0062 is additive; existing checks keep `sh` and `none`.
- Migration 0063 is additive; no existing row changes meaning.
- The `bot_check` tool gains optional fields; older callers keep working.

## Affected subsystems

Integration/search (the fetch tool), Bots (checks, wakes, programs), Coding (VM
launch and runner), Store (migrations 0062–0063), Web (check panel copy and
interpreter/network display), and the architecture documents for tools, bots and
search.
