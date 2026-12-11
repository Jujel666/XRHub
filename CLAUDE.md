# Notes for Claude Code

## Graphify first

This project has a local Graphify knowledge graph of the code (`graphify-out/`, not committed: it is listed in `.git/info/exclude`).

- Before searching the code (grep, glob, reading files one by one), ask the graph and then open only the files it points to:
  - `graphify query "<question>"` — relevant symbols with file and line
  - `graphify explain "<Symbol>"` — a symbol and its neighbours
  - `graphify path "<A>" "<B>"` — how two parts connect
  - `graphify-out/GRAPH_REPORT.md` — subsystems and key nodes, for a broad overview
- If `graphify-out/` is missing or stale (after a pull, a branch switch or your own commits), rebuild it offline, code only:
  `env -u GEMINI_API_KEY -u GOOGLE_API_KEY graphify update .`
  (first build: `graphify extract . --code-only` then `graphify cluster-only . --no-label`, with the same env).
- Never run graphify without `--code-only` or with API keys in the environment: the semantic pass would send files to an external API.
- Do not commit `graphify-out/`.

## graphify

This project has a knowledge graph at graphify-out/ with god nodes, community structure, and cross-file relationships.

Rules:
- When graphify-out/graph.json exists, use the graph before your first grep, search or source-file read for a codebase question, and put this rule in every subagent prompt that explores code. For a precise structural lookup, run a terse `file:line` command — `graphify def NAME`, `graphify callers NAME` / `graphify callees NAME` (add `--depth 3` for callers of callers), `graphify chain FROM TO`, `graphify importers FILE`, `graphify tests NAME`, or `graphify outline FILE`; `callers` already cross-checks with rg, so do not grep again to confirm. Use `graphify query "<question>"` for a broad question about how a feature spans files. Read raw files only for the lines these commands point to. Use `graphify path "<A>" "<B>"` for relationships and `graphify explain "<concept>"` for focused concepts. When the answer is under a Markdown heading, `graphify section "<heading>"` prints that section's text, so the .md need not be opened. These return a scoped subgraph, usually much smaller than GRAPH_REPORT.md or raw grep output.
- If graphify-out/wiki/index.md exists, use it for broad navigation instead of raw source browsing.
- Read graphify-out/GRAPH_REPORT.md only for broad architecture review or when query/path/explain do not surface enough context.
- After modifying code, run `graphify update .` to keep the graph current (AST-only, no API cost).
- A committed graphify-out/graph.json is rewritten whole on every build, so a large diff to it in a pull request is expected. Do not flag it as churn or suggest skipping the graph rebuild or its hooks.

## Спільні домовленості (_coord, 2026-12-11)

Однакові для всіх проєктів власника; взято з `montage-ai` і `hub`.

- Координація. Перед роботою прочитай `D:\AI_Projects\_coord\board.md` (хто що тримає) і `D:\AI_Projects\_coord\projects.md` (реєстр). Захоплення записуй через `D:\AI_Projects\_coord\claim.ps1`; після роботи знімай. Чуже захоплення не чіпай: чекай або обходь і пиши в журнал.
- Одна сесія на проєкт. Проєкт веде окрема сесія, яка працює лише у своїй папці. Робота, що зачіпає кілька проєктів, іде через дошку.
- Журнал проєкту: `D:\AI_Projects\_coord\journal\XRHub.md`; прочитай його на старті разом із `board.md` і `projects.md`. Після кожного блоку роботи (коміт, мерж, тест, рішення власника) допиши зверху запис за шаблоном `D:\AI_Projects\_coord\journal\README.md`. Коли сесія важка, не тягни далі: запиши передачу в журнал, зніми свої claim і попроси відкрити нову сесію.
- Тема Пультика для всіх проєктів. Інтерфейси переводимо на візуальну тему Pultik Design System (токени, CSS і crate `pultik-ui` у `D:\AI_Projects\pultik-design`, гілка `claude/design-system`). Мову проєкту й стек зберігаємо: беремо лише токени й стилі.
- Цей репозиторій (XRHub) заморожено: нових функцій не робимо. Основний застосунок тепер Пультик.
- Безпека на ПК власника: не чіпати `powercfg`; у реєстр писати лише в `HKCU`; мережа лише `127.0.0.1`.
- Демо й тести запускай з окремою папкою налаштувань, а не з реальними налаштуваннями користувача (`%APPDATA%\...`, `D:\Progs\...`).
