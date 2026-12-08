## Conventions

- Write code and comments in English; reply to the user in pt-BR.
- Commit only when the user asks, or when a manually invoked skill explicitly instructs it.
- Write commits as Conventional Commits with the description in pt-BR.
- Inflect pt-BR text by quantity: `1 classe`, `2 classes`.

## Agent skills

### Issue tracker

Issues and specs are local markdown files under `.scratch/<feature>/`. See `docs/agents/issue-tracker.md`.

### Triage labels

Default five-label vocabulary (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`). See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: one root `GLOSSARY.md` and `docs/adr/`. See `docs/agents/domain.md`.
