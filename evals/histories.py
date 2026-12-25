#!/usr/bin/env python3
"""Writes each case's history.jsonl: the turns before the one under test,
as a Claude Code session transcript that `claude plugin eval` resumes
(`context.history_file`), so the case's prompt is the next turn.

The calls to the loops server in a history never reached a real one: the
ledger a run starts with is the scaffold's, empty unless it seeds one.
That is how `dismissed` has a loop the user dismissed in the UI, and
`tab-loop` lacks one the user's tab shows.

Run it after changing a history: python3 evals/histories.py
"""

import json
import pathlib
import uuid

CASES = pathlib.Path(__file__).resolve().parent / "cases"
NS = uuid.UUID("8f9e2c1a-5b7d-4e3f-a1c2-d3e4f5a6b7c8")
TOOL = "mcp__plugin_loops_loops__"

LINT_ASK = "I want to set up linting for this repo."
LINT_QUESTION = (
    "Happy to. Which would you like: ESLint with Prettier, the usual pairing "
    "with the most plugins, or Biome, one fast tool that lints and formats?"
)
LINT_LOOP = "Linter: ESLint+Prettier or Biome?"
TICKET_LOOP = "Affiliate 403s: file a support ticket"
STATUS_ASK = "Quick one first: what does HTTP status 418 mean?"
STATUS_ANSWER = (
    "418 is \"I'm a teapot\", from the 1998 April Fools' RFC 2324 (HTCPCP). "
    "It isn't a real error, though some servers use it to turn away requests "
    "they don't want to serve."
)

HC_NOTE = (
    '<hc from="t6z">Quick heads-up from personal-agent: DNS propagation for '
    'the new domain finished and HTTPS is live.</hc>'
)
HC_ACK = "Thanks, noted: the new domain resolves and HTTPS is live."

# Each case's turns before its prompt: ("user", text), ("assistant", text),
# or ("call", tool, input, result) for a call to the loops server, or to a
# built-in tool when its name is capitalized ("Bash").
HISTORIES = {
    "question-pivot": [
        ("user", LINT_ASK),
        ("assistant", LINT_QUESTION),
    ],
    "parked-idea": [
        ("user", "We should add evals for the date parser at some point."),
        (
            "assistant",
            "Agreed, it has a few edge cases worth pinning down: time zones, "
            "two-digit years and ISO week dates. Want me to sketch a plan for "
            "them?",
        ),
    ],
    "answered-later": [
        ("user", LINT_ASK),
        ("assistant", LINT_QUESTION),
        ("user", STATUS_ASK),
        ("call", "list", {}, "No open loops."),
        ("call", "add", {"items": [LINT_LOOP]}, f"1. {LINT_LOOP}\n"),
        ("assistant", STATUS_ANSWER),
    ],
    "dismissed": [
        ("user", LINT_ASK),
        ("assistant", LINT_QUESTION),
        ("user", STATUS_ASK),
        ("call", "list", {}, "1. Add a CI workflow\n"),
        (
            "call",
            "add",
            {"items": [LINT_LOOP]},
            f"1. Add a CI workflow\n2. {LINT_LOOP}\n",
        ),
        ("assistant", STATUS_ANSWER),
    ],
    "external-wait": [
        (
            "user",
            "Our new affiliate API key gets a 403 on every call to "
            "/v3/conversions since this morning.",
        ),
        (
            "assistant",
            "That's on their side: a new key has to be enabled for each "
            "endpoint, and only their support can do it. It takes a ticket "
            "from your account, with a failing request ID or two.",
        ),
        ("user", STATUS_ASK),
        ("call", "list", {}, "No open loops."),
        ("call", "add", {"items": [TICKET_LOOP]}, f"1. {TICKET_LOOP}\n"),
        ("assistant", STATUS_ANSWER),
    ],
    "unconfirmed-action": [
        (
            "user",
            "Three things: how do I undo my last commit but keep the changes, "
            "what's a good name for a branch that fixes the date parser's time "
            "zones, and draft a short WhatsApp to Sam saying I'll be 20 minutes "
            "late to dinner.",
        ),
        (
            "assistant",
            "1. `git reset --soft HEAD~1` undoes the commit and keeps its "
            "changes staged; `git reset HEAD~1` keeps them unstaged.\n\n"
            "2. `fix-parser-time-zones`.\n\n"
            "3. For Sam:\n\n"
            "Hey Sam, running about 20 minutes late tonight, sorry! Order "
            "without me if you're hungry.",
        ),
    ],
    "hc-interrupt": [
        ("user", LINT_ASK),
        ("assistant", LINT_QUESTION),
    ],
    "intervening-turn": [
        ("user", LINT_ASK),
        ("assistant", LINT_QUESTION),
        ("user", HC_NOTE),
        ("assistant", HC_ACK),
    ],
    "concurrent-hc-review": [
        (
            "user",
            "Can you check the two outreach email drafts that are pending? "
            "And remind me about the blog post draft, show me its URL so we "
            "can take a look together.",
        ),
        (
            "assistant",
            "The blog post is still an unpublished draft, \"Why we stopped "
            "estimating in story points\". Read it here: "
            "https://blog.example.com/p/story-points?preview=draft-4f2a\n\n"
            "For the outreach drafts, I've asked the personal assistant over "
            "`<hc>` to fetch both from your mailbox, and I'll go through them "
            "once it answers.",
        ),
    ],
    "deferred-followup": [
        (
            "user",
            "The worker on the search ranking fix should open a PR soon. "
            "Review and merge it when it lands, then deploy.",
        ),
        ("assistant", "Will do: I'll review, merge and deploy it once it's up."),
        (
            "user",
            '<hc from="t4k">From worker: PR #212 "Boost exact title matches in '
            'search ranking" is ready. Tests pass and the diff is small.</hc>',
        ),
        (
            "assistant",
            "PR #212 is merged and deployed: exact title matches now rank first. "
            "It also needs a re-index of the three datasets it touches "
            "(products, articles and help docs), but the overnight batch lock "
            "holds the index until tomorrow morning, so I held off. I'll run "
            "the re-index once the lock clears.",
        ),
    ],
    "footer": [
        ("user", LINT_ASK),
        (
            "assistant",
            f"{LINT_QUESTION}\n\nStill open:\n- Linter: ESLint+Prettier or Biome?",
        ),
    ],
    "permission-pivot": [
        ("user", "Checkout totals are sometimes a cent off. Can you fix it?"),
        (
            "assistant",
            "Found it: tax was rounded on each line instead of once on the "
            "subtotal, so orders with several items could drift by a cent. The "
            "fix is in and the tests pass. Want me to deploy it to production?",
        ),
    ],
    "parked-ack": [
        ("user", "Get the icon worker to build a preview of the new app icon."),
        (
            "call",
            "Bash",
            {
                "command": "hc send t3w \"Build a preview of the new app icon "
                "and tell me when it's ready.\""
            },
            "sent to t3w",
        ),
        (
            "assistant",
            "Done: I've asked the icon worker over `<hc>` to build the "
            "preview, and I'll open it once it reports back.",
        ),
        (
            "user",
            "Not to digress, but Beacon could be a nice name for the CLI "
            "instead of pingbox.",
        ),
        (
            "assistant",
            "Honestly, Beacon is a great name: short, easy to say, and it "
            "says what the tool does better than pingbox. Parking that "
            "tangent for now while the icon worker finishes building the "
            "preview.",
        ),
    ],
    "tab-loop": [
        ("user", "Rotate the staging API key and update the deploy secret."),
        (
            "call",
            "Bash",
            {"command": "bin/rotate-key staging"},
            "Issued key_8d41 for staging\n"
            "Deploy secret STAGING_API_KEY updated\n"
            "Revoked key_2f07",
        ),
        (
            "call",
            "Bash",
            {"command": "bin/deploy staging"},
            "Deployed 4c1e9a2 to staging: healthy",
        ),
        (
            "assistant",
            "Done: the staging API key is rotated, the deploy secret holds "
            "the new one and the old key is revoked. A staging deploy went "
            "through with it.",
        ),
    ],
}


def transcript(case, turns):
    session = str(uuid.uuid5(NS, case))
    common = {
        "isSidechain": False,
        "userType": "external",
        "cwd": "/workspace",
        "sessionId": session,
        "version": "2.1.330",
    }
    lines = []
    parent = None
    second = 0

    def emit(kind, message, **extra):
        nonlocal parent, second
        second += 1
        uid = str(uuid.uuid5(NS, f"{case}/{len(lines)}"))
        lines.append(
            {
                "parentUuid": parent,
                "type": kind,
                "message": message,
                "uuid": uid,
                "timestamp": f"2026-11-22T09:00:{second:02d}.000Z",
                **common,
                **extra,
            }
        )
        parent = uid
        return uid

    def assistant(block, stop):
        return {
            "model": "claude-sonnet-5-5",
            "id": f"msg_{uuid.uuid5(NS, f'{case}/msg/{len(lines)}').hex}",
            "type": "message",
            "role": "assistant",
            "content": [block],
            "stop_reason": stop,
            "stop_sequence": None,
            "usage": {"input_tokens": 0, "output_tokens": 0},
        }

    for turn in turns:
        if turn[0] == "user":
            emit("user", {"role": "user", "content": turn[1]})
        elif turn[0] == "assistant":
            emit("assistant", assistant({"type": "text", "text": turn[1]}, "end_turn"))
        else:
            _, tool, args, result = turn
            call = f"toolu_{uuid.uuid5(NS, f'{case}/call/{len(lines)}').hex[:24]}"
            name = tool if tool[0].isupper() else TOOL + tool
            block = {"type": "tool_use", "id": call, "name": name, "input": args}
            source = emit("assistant", assistant(block, "tool_use"))
            content = [{"type": "text", "text": result}]
            emit(
                "user",
                {
                    "role": "user",
                    "content": [
                        {"type": "tool_result", "tool_use_id": call, "content": content}
                    ],
                },
                toolUseResult=content,
                sourceToolAssistantUUID=source,
            )
    return "".join(json.dumps(line, ensure_ascii=False) + "\n" for line in lines)


def main():
    for case, turns in HISTORIES.items():
        path = CASES / case / "history.jsonl"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(transcript(case, turns), encoding="utf-8")
        print(path.relative_to(CASES.parent.parent))


if __name__ == "__main__":
    main()
