# Branches, commits and pull requests

Work is tracked in the Jira project `ACW`. Every change belongs to one ticket, written as its key, for example `ACW-25`.

## Branches

- Name a branch `ACW-<n>-<short-description>`, in lowercase words joined by hyphens, for example `ACW-25-parameter-expressions`.
- One ticket per branch.
- A branch that a tool names for you, such as a cloud session's `claude/...` branch, keeps that name. The ticket key then goes into the pull request title.

## Commits

- Cite the requirement IDs a commit implements (`.claude/rules/specification.md`).

## Pull requests

- Title: `ACW-<n>: <what changes>`, with the requirement IDs it covers, for example `ACW-25: named parameters with units (F-102)`.
- Fill in every section of `.github/pull_request_template.md`.
- One ticket per pull request.

## Exception: repository setup

Setup work that belongs to no ticket, such as the repository's documents, rules and tooling, uses `setup` in place of the key:

- Branch: `setup/<short-description>`.
- Pull request title: `Setup: <what changes>`.

Product code always has a ticket.
