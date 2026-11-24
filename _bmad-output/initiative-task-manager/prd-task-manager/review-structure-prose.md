---
title: "Structure, Prose & Mechanical Review — Unified Visual Theme & Obsidian Task Manager"
reviewed_files:
  - _bmad-output/initiative-task-manager/prd-task-manager/prd-task-manager.md
  - _bmad-output/initiative-task-manager/prd-task-manager/addendum.md
lenses: [structure, prose, mechanical]
reader_type: humans
style_guide: Microsoft Writing Style Guide
date: 2026-11-23
---

# Review: Structure, Prose & Mechanical Checks

## Verdict

**PASS WITH TARGETED REVISIONS** — Both documents are tight, scannable, and well-scoped for solo-user product delivery, with clean `UJ` / `FR` / `NFR` / `SM` numbering and a 1:1 `ASSUMPTION` text roundtrip. Before handoff to `bmad-agent-po` / `bmad-ux` / `bmad-architecture`, fix a small set of concrete structural, mechanical, and terminology defects: a broken `"user requirement #4"` reference in `addendum.md`, a `1–4` vs 3-tab contradiction in `NFR-6`, `Пресет стиля` vs `профиль`/`profiles` Glossary drift, out-of-order inline `ASSUMPTION` numbering, `§7`/`§8.2`/`§4.1` scope-exclusion duplication, and missing `SM-*` coverage for `UJ-2` / `UJ-5`.

---

## 1. Mechanical Checks

### 1.1 ID Continuity & Traceability Matrix

| Sequence | Found IDs | Continuity | Traceability & Coverage Notes |
|---|---|---|---|
| `UJ-*` | `UJ-1`..`UJ-5` | Contiguous, ascending, 0 gaps, 0 duplicates | Every `UJ` is implemented by 3–8 `FR`s (`UJ-1`: 8, `UJ-2`: 5, `UJ-3`: 3, `UJ-4`: 5, `UJ-5`: 3). |
| `FR-*` | `FR-1`..`FR-18` | Contiguous, ascending, 0 gaps, 0 duplicates | Every `FR` carries `Реализует UJ-...`; every `§4.x` summary `UJ` set matches the exact union of its child `FR`s. |
| `NFR-*` | `NFR-1`..`NFR-6` | Contiguous, ascending, 0 gaps, 0 duplicates | `NFR-6` (L311) references tabs `1`–`4`, contradicting the 3 defined tabs (`Процессы`, `Производительность`, `Автозагрузка`). |
| `SM-*` / `SM-C*` | `SM-1`..`SM-4`, `SM-C1`..`SM-C3` | Contiguous, ascending, 0 gaps, 0 duplicates | **Coverage gap:** 6 `FR`s (`FR-4`, `FR-8`, `FR-12`, `FR-13`, `FR-14`, `FR-15`) are not validated by any `SM-*`. As a result, **`UJ-2` (Performance & Temperatures)** and **`UJ-5` (Lock & Port Inspector)** have no primary success metric (`SM-C2` only indirectly guards anti-cheat safety for `FR-15`). |
| `ASSUMPTION-*` | `ASSUMPTION-1`..`ASSUMPTION-5` | Contiguous set, 0 orphans — **out of order inline** | Inline order in body is `4 → 5 → 1 → 2 → 3` (L92, L124, L150, L185, L246), whereas `§11` lists `1 → 2 → 3 → 4 → 5`. |

### 1.2 Assumptions Index Roundtrip

- **Presence & exact text parity:** **PASS (5/5).** Every inline `[ASSUMPTION-N: ...]` matches its `§11` entry character-for-character, and all 5 location citations (`§4.1`, `§4.1, FR-4`, `§4.2, FR-6`, `§4.4, FR-9`, `§4.5, FR-15`) resolve accurately.
- **Ordering defect:** Inline appearance order (`ASSUMPTION-4`, `ASSUMPTION-5`, `ASSUMPTION-1`, `ASSUMPTION-2`, `ASSUMPTION-3`) forces first-time readers of `§4.1` to encounter `ASSUMPTION-4` first. Because `status: draft` and no downstream tickets cite these IDs yet, renumber in reading order (`1..5`) in both inline tags and `§11`.

### 1.3 Cross-References & Cross-Document Consistency

1. **Dangling reference in `addendum.md` §2 (L93):** `directly contradicts user requirement #4` — no numbered "user requirements" list exists in `prd-task-manager.md` (and bullet #4 in `§2.1` JTBD is file/port locks, not UAC). Replace with `FR-7 / UJ-1 / SM-3`.
2. **Tab count contradiction in `prd-task-manager.md` `NFR-6` (L311):** Specifies `1–4 или Ctrl+Tab (переключение вкладок)`, while the PRD defines only 3 tabs (`Процессы`, `Производительность`, `Автозагрузка`). `Студия стиля` opens from a header button (L63, L118), `Инспектор блокировок` opens from the `Процессы` toolbar (L223), and `Настройки` (L169, L251) is never declared as a tab. Align to `1–3` or explicitly define the 4th tab.
3. **Ambiguous/broken file path in `prd-task-manager.md` §0 (L12):** `(_bmad-output/initiative-testbar/ux-testbar/DESIGN.md, architecture-testbar.md)` implies `architecture-testbar.md` sits in `ux-testbar/`, whereas the real repo path is `_bmad-output/initiative-testbar/architecture-testbar/architecture-testbar.md`.
4. **Zero PRD ID cross-references in `addendum.md`:** `addendum.md` cites `AD-1` and `AD-3` from the baseline architecture, but contains zero `FR-*` / `NFR-*` / `UJ-*` links tying §1–§5 back to `prd-task-manager.md`.
5. **Contract mismatch between `prd-task-manager.md` FR-4 (L127) and `addendum.md` §1 `resolvedTokens` (L61–72):** `FR-4` promises ready-to-use derived/normalized values including `скругления, плотности и скорости движения`, but `resolvedTokens` in `addendum.md` only exposes colors (`bgSolid`, `bgElevated`, `surfaceRgbHi/Lo`, `text*`, `ok/warn/dangerHex`), leaving `radiusProfile` and `density` as symbolic strings (`"balanced"`, `"standard"`). Also `semanticPalette` sits under `palette` in `addendum.md` (L34) vs «Акцент и семантика» in `FR-2` (L109).
6. **Mechanism conflict between `prd-task-manager.md` FR-17 (L276) and `addendum.md` §5 (L124):** `FR-17` specifies moving startup-folder shortcuts to a backup staging folder (`перенесение ярлыков из папки автозагрузки в резервное хранилище`), while `addendum.md` §5 recommends Windows `StartupApproved\StartupFolder` registry bitmask (with staging folder as fallback).

### 1.4 Glossary Drift & UI Label Drift (`§3` mandates verbatim usage)

| Canonical Term (`§3`) or UI Label | Drift Found (Location) | Why It Matters |
|---|---|---|
| **Пресет стиля** (`§3`, L81) | `с сохранённым профилем` (`prd` UJ-4 L66); `"activeProfileId"` & `"profiles": []` (`addendum` §1 L26, L73) | Directly collides with **Профиль темы экосистемы** (the root `theme.json` file). |
| **Заморозка списка** (`§3`, L84) | `до снятия паузы` (`prd` FR-10 L198); collides with refresh rate `Пауза` (FR-10 L200) and `пауза` summarizing `Приостановить / Возобновить` (`§8.1` L329) | Three distinct states share one word («пауза»); unclear whether `Space` freezes sort only or stops polling too. |
| **Источник автозагрузки** (`§3`, L86) | `всеми точками автозагрузки` (`prd` §1 L19); lowercase `реальные источники автозагрузки` (`§1` L15) | Line 18 in the same numbered list already uses exact Glossary terms; `точки` introduces an unmapped synonym. |
| **Профиль темы экосистемы** (`§3`, L79) | `создаётся сам общий формат` (`prd` FR-4 L124, `§11` L363); `Unified Theme Profile` without Glossary anchor (`addendum` §1 L13) | Minor synonym drift right next to the canonical term. |
| **Привилегированный помощник** & **Инспектор блокировок** (`§3`, L82, L85) | `addendum.md` uses English (`Elevated Helper` L83–85, L104; `Lock & Port Inspector` L120) then switches mid-English-sentence to Russian (`Инспектор блокировок` L87; `Привилегированный помощник` L121) | Inconsistent bilingual convention across `addendum.md`. |
| **Obsidian Task Manager** (`§3`, L77) | Shortened to `Task Manager` (`addendum` §1 L76, §4 L116) | Risks confusion with `native Windows Task Manager` (also used in `addendum` §5 L124). |
| **Экосистема** (`§3`, L78) | Lowercase `экосистемы` (`prd` §0 L12, `§10` Q2 L354) | Capitalized everywhere else in the PRD. |
| **Слой датчиков** (`§3`, L87) | Expanded to `Слой датчиков температур` (`prd` FR-15 L245, `§8.1` L330) | Glossary defines it as «температур и аппаратных показателей» (and FR-15 L250 also collects fan RPMs). |
| UI badge: `«Новая»` vs `«Новая запись»` | `«Новая запись»` (UJ-3 L57) vs `«Новая»` (FR-16 L269, `§8.1` L331) | Asymmetric with `«Битая запись»` (L57, L269) vs `«Битая»` (`§8.1` L331). |
| UI action: `«Снять дерево»` vs `«Снять дерево процессов»` | `«Снять дерево»` (UJ-1 L42) vs `«Снять дерево процессов»` (FR-11 L207) | Pick one canonical button label before `bmad-ux`. |
| UI action: `«Перезапустить Проводник»` vs `«Перезапустить Проводник Windows»` | `«Перезапустить Проводник»` (UJ-5 L71) vs `«Перезапустить Проводник Windows»` (FR-12 L217) | Pick one canonical button label before `bmad-ux`. |
| UI action: Admin CTA | `«Включить режим администратора (один раз)»` (`prd` FR-8 L177) vs `"Включить режим администратора"` (`addendum` §2 L84) | Minor label drift between PRD and addendum. |

---

## 2. Editorial Review (Structure + Prose Lenses)

### Purpose, Audience & Structure Model Read

- **`prd-task-manager.md` (5,767 words via `word_metrics.py`):** This document exists to help the product owner, UX designer, architect, and solo-user stakeholder align on exact product capabilities, scope boundaries, and quality bars for `initiative-task-manager` before UX and architecture design begin.
  - **Chosen structure model:** `Strategic/Context (Pyramid)` (top-down vision/thesis → user context → glossary → grouped capabilities → NFRs → MECE scope boundaries → metrics → open questions & assumptions).
- **`addendum.md` (1,129 words via `word_metrics.py`):** This document exists to help downstream UX and architecture authors preserve Windows 11 Build 26200 constraints, concrete contract proposals, and rejected technical alternatives discovered during PRD work without leaking implementation specs into the PRD.
  - **Chosen structure model:** `Reference/Database` (with `Explanation` blocks for architectural rationale — random access by topic, MECE sections, consistent traceability headers).

### Style, Tone & Voice Analysis (Prose Pass)

- **`prd-task-manager.md`:** Crisp, direct Russian product-spec voice. Intentional choices to **preserve**: energetic problem framing in §1–§2 (`прибить виновника`, `без визуального «мусора»`, `«дёргает» список`), concrete user-journey storytelling (`Артём` in `§2.3`), capitalized Glossary terms, guillemets `«…»` for UI strings, and structured `Проверяемые следствия` checklists with measurable thresholds (`≤ 80 мс`, `< 0.5%`).
- **`addendum.md`:** Terse technical-engineering English reference prose using concrete Win32/Rust identifiers. Intentional choices to **preserve**: English engineering register, exact API/registry/pipe identifiers, and bullet-first density.
- **Pass coordination:** Prose edits below skip passages tagged `CUT` in the structure pass (`§4.1 Вне скоупа`, duplicated `§7` v2 bullets) and avoid re-editing prose inside `§8.1` (tagged `CONDENSE`), attaching surviving fixes to `§4` / `§8.2`. Code blocks (`theme.json`), YAML frontmatter, and structural markup are skipped.

### Findings Table

| Pass | Original Text | Revised Text | Changes |
|---|---|---|---|
| structure | `prd` §4 — missing navigation/surface overview before `§4.1` (0 words) | **ADD** a 4–5 line surface map at the start of `§4` (or `§4.2`) naming the exact top-level tabs (`Процессы`, `Производительность`, `Автозагрузка`) and header/modal entry points (`Студия стиля`, `Инспектор блокировок`, `Права админа`, `Поверх всех окон`, `Настройки`). | Missing scaffolding: readers and `bmad-ux` must infer the window's top-level IA from scattered FRs, which directly caused the `1`–`4` vs 3-tab contradiction in `NFR-6` (+~35 words). |
| structure | `prd` §7 Осознанные не-цели (125 words, L313–320) & §8.2 Вынесено за рамки MVP (59 words, L333–337) | **MERGE / RE-PARTITION**: Keep permanent/v1 architectural non-goals in `§7` (Services/Users/App History, kernel debugger/dumps, in-game DirectX/Vulkan FPS overlay, fan curves/OC, light/divergent themes) and **CUT** the duplicated deferred-roadmap bullets from `§7` (L317 parenthetical on Mini-HUD, L320 on `Kapsula`/`Screenshotter`), keeping deferred items exclusively in `§8.2`. | MECE violation and true redundancy: `[NON-GOAL for MVP]` items repeat `§8.2` verbatim and blur permanent exclusions with v2/next-initiative deferrals (saves ~42 words). |
| structure | `prd` §8.1 Входит в MVP — full subsection (143 words, L324–331) | **CONDENSE** into a 1–2 sentence boundary statement (`Все требования FR-1–FR-18 (§4.1–§4.7) и NFR-1–NFR-6 входят в MVP (v1) без исключений.`) or a compact 7-row `Область → FR` mapping table. | Restates `§4.1`–`§4.7` in prose and has already introduced 3 terminology drifts (`«Битая»`, `пауза`, `Слой датчиков температур`). A concise statement or FR table preserves scannability without a duplicate prose surface (saves ~100–120 words). |
| structure | `prd` §4.1 `**Вне скоупа:**` block (22 words, L130–132) | **CUT** (covered identically in `§7` L319 and `ASSUMPTION-4`). | Asymmetric scaffolding (only `4.1` out of 7 subsections has a `Вне скоупа` block) and verbatim duplication of `§7` (saves 22 words). |
| structure | `addendum` §5 `Lock & Port Inspector Technical Notes` — `Startup Sources` bullets (58 words, L123–126) | **MOVE / SPLIT** L123–126 into a new `## 6. Startup Sources Technical Notes` section. | Scope violation / broken random access: Startup Manager notes (`FR-16`/`FR-17`) are buried under a `Lock & Port Inspector` heading (+~5 words for heading). |
| structure | `addendum` §1–§5 — section headers have no PRD traceability anchors (0 words) | **ADD** a 1-line `Covers: FR-..., NFR-...` line under each `##` section heading (and link to `prd-task-manager.md` §3 Glossary terms once per section). | Restores `Reference/Database` random-access traceability between technical notes and PRD requirements (+~30 words). |
| structure | `prd` §5 L302 (`и при системной настройке «Уменьшить движение»`) | **MOVE** this requirement into `FR-2` (`Движение и тактильность`, L111) and cross-reference it briefly in `§5`. | Buried requirement: `prefers-reduced-motion` support is an enforceable functional behavior hidden inside aesthetic guidelines where `bmad-agent-po` can miss it (net ~0 words). |
| structure | `prd` FR-17 L276 (`включая безопасное перенесение ярлыков из папки автозагрузки в резервное хранилище и отключение задач Планировщика`) | **CONDENSE** to the capability outcome (`отключение сохраняет запись и её параметры в отключённом состоянии, а повторное включение восстанавливает её в исходном виде`), leaving the exact storage mechanism (`StartupApproved` vs staging folder) in `addendum.md` §6. | Scope violation / premature implementation detail that currently conflicts with `addendum.md` §5 L124 (saves ~14 words). |
| structure | `prd` §4.1–§4.5 & §11 inline `ASSUMPTION-4, 5, 1, 2, 3` ordering (175 words in §11) | **PRESERVE** `§11 Индекс допущений` (mandatory BMAD roundtrip contract), but renumber `ASSUMPTION-1..5` in order of first appearance (`§4.1` → `§4.1 FR-4` → `§4.2 FR-6` → `§4.4 FR-9` → `§4.5 FR-15`). | Preserves required assumption governance while fixing jarring `4 → 5 → 1` reading order (net 0 words). |
| structure | `prd` §2.3 Ключевые пользовательские сценарии (668 words, L37–72) vs §3 Глоссарий (273 words, L74–87) | **QUESTION / PRESERVE**: Keep `§2.3` before `§3` for human narrative momentum, and **ADD** a 1-line signpost at the top of `§2.3` (`Термины с заглавной буквы определены в Глоссарии (§3).`) — OR move `§3` above `§2.3` if downstream agents are the primary linear reader. Also **PRESERVE** all 5 UJs (`§2.3`) and `§5` Anti-Slop standards. | `§2.3` uses 9 of 11 capitalized Glossary terms before `§3` defines them; a 1-line signpost resolves reader confusion without stalling momentum (+~10 words). |
| structure | `prd` §10 Открытый вопрос #2 (L354, ~25 words) | **QUESTION / MOVE**: Link explicitly to `addendum.md` §1 (`%APPDATA%\ObsidianShell\theme.json`) or move this naming choice into `addendum.md` §1 as an architecture open question since it already states `фиксируется окончательно на этапе архитектуры`. | Minor scope boundary bleed between product open questions and architecture file-layout decisions (net 0 words if kept with link; −25 words if moved). |
| prose | `prd` §0 L12: `(_bmad-output/initiative-testbar/ux-testbar/DESIGN.md, architecture-testbar.md)` | `(_bmad-output/initiative-testbar/ux-testbar/DESIGN.md, _bmad-output/initiative-testbar/architecture-testbar/architecture-testbar.md)` | Fixed ambiguous path that implied `architecture-testbar.md` lives inside `ux-testbar/`. |
| prose | `addendum` §2 L93: `breaks the core \`< 80 ms\` instant-open promise and directly contradicts user requirement #4.` | `breaks the core \`< 80 ms\` instant-open promise (NFR-1) and directly contradicts FR-7 / UJ-1 / SM-3 in \`prd-task-manager.md\`.` | Replaced broken `"user requirement #4"` reference with exact PRD IDs. |
| prose | `prd` NFR-6 L311: `` `1`–`4` или `Ctrl+Tab` (переключение вкладок) `` | `` `1`–`3` или `Ctrl+Tab` (переключение вкладок) `` *(or name the 4th tab explicitly in §4)* | Resolved contradiction between 4 numbered tab shortcuts and the 3 tabs defined in §4. |
| prose | `prd` UJ-4 L66: `с сохранённым профилем, который можно откатить или переключить в один клик.` | `с сохранённым Пресетом стиля, который можно откатить или переключить в один клик.` | Eliminated Glossary collision between `Профиль темы экосистемы` and `Пресет стиля`. |
| prose | `prd` FR-10 L198: `включают Заморозку списка с явным визуальным индикатором; порядок строк и их состав фиксируются до снятия паузы.` | `включают Заморозку списка с явным визуальным индикатором; порядок строк и их состав фиксируются до отключения Заморозки списка (при этом обновление значений в ячейках или полная остановка опроса через частоту «Пауза» ведут себя предсказуемо и раздельно).` *(Consider clarifying whether `Space` freezes sort only or also pauses metric polling?)* | Removed Glossary drift (`паузы` → `Заморозки списка`) and disambiguated `Заморозка списка` from the `Пауза` refresh-rate option on L200. |
| prose | `prd` FR-9 L189: `объединяются в Группу процессов с счётчиком (например, \`Chrome (18)\`), суммирующей CPU, RAM, GPU, VRAM, Диск и Сеть;` | `объединяются в Группу процессов со счётчиком (например, \`Chrome (18)\`), суммирующую CPU, RAM, GPU, VRAM, Диск и Сеть;` | Fixed Russian case agreement (`в Группу` accusative → `суммирующую`) and preposition euphony (`с счётчиком` → `со счётчиком`). |
| prose | `prd` §1 L19: `управление всеми точками автозагрузки.` | `управление всеми Источниками автозагрузки.` | Aligned with `§3` Glossary term (`Источник автозагрузки`), matching L18's Glossary discipline. |
| prose | `prd` UI label drift across 4 pairs: `«Новая запись»` (L57) vs `«Новая»` (L269); `«Снять дерево»` (L42) vs `«Снять дерево процессов»` (L207); `«Перезапустить Проводник»` (L71) vs `«Перезапустить Проводник Windows»` (L217); `«Включить режим администратора (один раз)»` (`prd` L177) vs `"Включить режим администратора"` (`addendum` L84) | Standardize each pair to one canonical label across `UJ`, `FR`, and `addendum` (e.g., `«Новая запись»` / `«Битая запись»`, `«Снять дерево процессов»`, `«Перезапустить Проводник Windows»`, `«Включить режим администратора (один раз)»`). Also unify filter-chip styling (`«Зависшие»` on L42 vs `` `Зависшие` `` on L192). | Deduplicated label inconsistencies so `bmad-ux` and tests receive one canonical UI copy per control. |
| prose | `addendum` §1 L76, §2 L87, §4 L116, §5 L121: mixed English/Russian terms (`Task Manager`, `Инспектор блокировок`, `Привилегированный помощник`) | Use full `Obsidian Task Manager` (L76, L116) to avoid ambiguity with `native Windows Task Manager`, and keep English prose consistent with parenthetical Russian Glossary anchors on first mention per section (e.g., `Elevated Helper («Привилегированный помощник»)`, `Lock & Port Inspector («Инспектор блокировок»)`). | Deduplicated bilingual code-switching and prevented `Task Manager` ambiguity. |
| prose | `addendum` §2 L87, §3 L103, L104, §4 L116, §5 L124, L125: six exclamation marks (`Explorer!`, `Windows 11!`, `zero third-party drivers!`, `visible!`, `Task Manager state!`, `reversible disable!`) | Replace all six `!` with `.` | Aligns technical reference notes with Microsoft Writing Style Guide register (no exclamation marks in engineering specs). |
| prose | `prd` FR-4 L124 & §11 L363 (`создаётся сам общий формат`); FR-15 L245 (`Слой датчиков температур`); §0 L12 & §10 L354 (`экосистемы` lowercase) | `создаётся сам Профиль темы экосистемы`; `Слой датчиков`; capitalize `Экосистемы` on L354 (Consider: keep lowercase `экосистемы TestBar` on L12 as repo descriptor, or capitalize consistently?). | Deduplicated minor Glossary drift across 5 locations. |
| prose | `prd` §5 L296: `благодаря контрасту уровней (\`t1\`/\`t2\`/\`t3\`)` and FR-2 L107: `чёткости границ (\`stroke\`)` | `благодаря трём уровням контрастности текста (\`t1\`/\`t2\`/\`t3\` из \`DESIGN.md\`)` and `чёткости контуров и границ` | Glossed opaque internal design-token names (`t1`/`t2`/`t3`, `stroke`) that were not defined in the PRD. |
| prose | `prd` FR-5 L145 (`доступен в правом клике по панели TestBar`); FR-6 L153 (`изменяет размер вплоть до минимального безопасного размера (не ниже \`780×520\`...)`); NFR-3 L308 (`60–240 FPS (в частоте монитора)`) | `доступен в контекстном меню панели TestBar (по правому клику)`; `изменяет размер с минимальным порогом не ниже \`780×520\` логических пикселей...`; `60–240 FPS (на частоте обновления монитора)` | Replaced colloquial/redundant Russian phrasing with crisp spec wording. |
| prose | `prd` UJ-2 L50: `смотрит живые графики CPU, GPU, VRAM, дисков, сети и температуры из Слоя датчиков.` | `смотрит живые графики CPU, GPU, VRAM, дисков и сети, а также температуры из Слоя датчиков.` | Removed syntactic ambiguity («графики температуры» vs «смотрит температуры»). |
| prose | `prd` §10 Q1 L353 (`как в «Пуске» TestBar`) & Q2 L354 (`(например, \`%APPDATA%\ObsidianShell\theme.json\`) — фиксируется окончательно на этапе архитектуры?`) | `как в меню «Пуск» TestBar`; `(например, \`%APPDATA%\ObsidianShell\theme.json\`)? Окончательный путь фиксируется на этапе архитектуры.` | Fixed declined UI name inside guillemets (`«Пуске»` → `меню «Пуск»`) and separated the question mark from the declarative parenthetical. |
| prose | `prd` FR-12 L216 (`Приоритет (5 уровней: Низкий → Высокий)`), FR-14 L240 (`занято / доступно / кэшировано / выделено`), FR-15 L252 (`если датчик процессора недоступен`), FR-16 L268 (`бейдж Источника автозагрузки (\`Папка\`, \`Реестр\`, \`Планировщик\`)`) | **Consider:** clarify `5 безопасных уровней (Низкий → Высокий, без «Реального времени»)` on L216; clarify `выделено (Commit)` on L240; broaden L252 to `если любой температурный датчик недоступен`; clarify on L268 whether user vs system scope appears on the badge or separately (4 sources → 3 badge names). | Targeted precision clarifications for downstream engineering handoff without altering intent. |
| prose | `addendum` §5 L121: `so hung kernel pipes never freeze UI` | `so hung kernel pipes never freeze the UI` | Restored missing definite article. |

### Structure Summary

- **Total recommendations:** 11 structural rows (including 2 explicit `PRESERVE` / `QUESTION` guardrails) + 17 deduplicated prose rows + 4 mechanical check audits.
- **Estimated word-count impact (grounded in `word_metrics.py`):**
  - `prd-task-manager.md` (5,767 words): accepting all cuts/condenses (`−22` in `§4.1`, `−42` in `§7`, `−100` to `−120` in `§8.1`, `−14` in `FR-17`) and targeted scaffolding additions (`+35` IA map in `§4`, `+10` Glossary signpost in `§2.3`) yields a net reduction of **~133–153 words (−2.3% to −2.7%)**.
  - `addendum.md` (1,129 words): splitting `§5` (`+5`) and adding per-section PRD traceability headers (`+30`) yields a net addition of **+35 words (+3.1%)**.
  - **Combined (6,896 words):** net **~98–118 words (−1.4% to −1.7%)**. No length target was specified; the PRD is already dense and well-proportioned, so the highest leverage comes from MECE deduplication, fixing broken/ambiguous cross-references, and closing terminology drift rather than aggressive cutting.
- **Comprehension trade-offs:**
  - Condensing `§8.1` removes a prose bullet recap of MVP features for readers who jump straight to `§8`; using a compact 7-row `Область → FR` table instead of a 1-sentence reference preserves fast scanning while still eliminating prose drift.
  - Keeping `§3 Глоссарий` after `§2.3` (with a 1-line signpost) preserves human narrative flow at the cost of deferring formal definitions past the user journeys; if LLM/agent consumption dominates, moving `§3` above `§2.3` removes forward references altogether.
