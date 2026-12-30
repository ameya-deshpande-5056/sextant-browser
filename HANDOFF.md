# Documentation and handoff rules

Assume your session can end without warning and a different AI agent, with no access to this chat or your memory, will continue. The repository must hold everything it needs. Follow this under `AUTONOMY.md`; it adds no approval gates.

## Set up now

Create or update these, reusing existing files instead of duplicating them:

- `AGENTS.md`: the entry point. Project goal in a few lines, reading order, repository map, exact setup, build and test commands, toolchain versions, low-RAM settings (`-j 2`), permission rules and hard rules. Link to the mission prompt, `AUTONOMY.md` and `UI_DESIGN.md`, and save copies in the repository if missing. If a tool expects another filename, such as `CLAUDE.md`, make it point to `AGENTS.md`.
- `STATUS.md`: what works now, what is partial, current branch and task, next 3 actions, known failures. Keep it under 150 lines; move history elsewhere.
- `BACKLOG.md`: every task with milestone, status, dependencies and acceptance tests.
- `docs/ARCHITECTURE.md` and `docs/adr/`: how it fits together and why, including rejected options.
- `NEEDS_HUMAN.md`: open questions and your recommendation.

## Keep current

- Before starting a task, write what you are about to do in `STATUS.md`.
- Commit small steps on the feature branch. Mark unfinished commits `WIP` and never merge them.
- Update documents in the same commit as the change they describe.
- For failed approaches, record what was tried and why it failed.
- Label claims as tested, untested or failed, with the command and commit that prove them.
- Never write secrets, tokens or personal data into the repository.

## Resuming

Read `AGENTS.md`, then `STATUS.md`. Check `git status`, recent commits and unmerged branches. Run the tests before trusting the documents. Where they disagree with the code, fix the documents. Do not discard uncommitted work you did not create.

## Check the handoff

After writing these, and at each milestone, have a fresh agent with no context use only the repository to explain the current state, build the project, run the tests and name the next task. Fix whatever it gets wrong.