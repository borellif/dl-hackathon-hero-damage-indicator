# Local Markdown Wayfinder Tracker

This repo tracks Wayfinder maps and child decision tickets as Markdown files under `docs/wayfinder/`.

## Wayfinding Operations

- **Map location**: [MAP.md](./MAP.md) (frontmatter `label: wayfinder:map`).
- **Child tickets**: `docs/wayfinder/tickets/WF-NNN-<slug>.md`, each with YAML frontmatter:
  - `id`: `WF-NNN`
  - `title`: Human-readable ticket title (always refer to tickets by title wrapped in a markdown link, never a bare id)
  - `parent`: `MAP`
  - `label`: one of `wayfinder:research`, `wayfinder:prototype`, `wayfinder:grilling`, `wayfinder:task`
  - `status`: `open` | `closed`
  - `assignee`: `null` | agent/dev identifier (non-null = claimed)
  - `blocked_by`: list of ticket ids that must be `closed` before this ticket enters the frontier
  - `blocks`: list of ticket ids this ticket blocks
- **Frontier query**: A ticket is on the **frontier** when `status: open`, `assignee: null`, and every id in `blocked_by` has `status: closed`.
- **Claiming a ticket**: Set `assignee` to the active dev/session identifier before starting work.
- **Resolving a ticket**:
  1. Append a `## Resolution` section to the ticket file with the answer and any context pointers (e.g., `research/<slug>` branch + file path, ADRs, glossary updates).
  2. Set `status: closed` in the ticket's frontmatter.
  3. Append a one-line gist + markdown link (`- [<ticket title>](./tickets/WF-NNN-<slug>.md): <one-line gist>`) to `## Decisions so far` in [MAP.md](./MAP.md).
- **Ruling out of scope**: Set `status: closed`, add a brief `## Resolution` noting why it sits past the destination, and add one line under `## Out of scope` in [MAP.md](./MAP.md) (not `## Decisions so far`).
- **Adding tickets**: Create the ticket file(s) first to assign `WF-NNN` ids, then wire `blocked_by` / `blocks` and cross-references in a second pass.
