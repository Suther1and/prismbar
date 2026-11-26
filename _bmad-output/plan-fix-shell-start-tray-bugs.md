---
type: 'bugfix'
status: 'built'
baseline_revision: '760c718bb85c95fc5529096537b2a788627e1174'
source: 'T3 thread 4c72b28a-07da-44a0-a555-404c72e3ce49 (Kapsula PrismBar bug backlog)'
route: 'full'
route_source: 'auto'
review: 'quick'
review_source: 'pinned'
lenses_ran: ['quick']
followup_review_recommended: true
risk: 'high'
warnings: ['multiple-goals']
created: '2026-11-26'
---

# Plan: Fix PrismBar Shell, Start Menu, Tray, Weather & Context Menu Bugs

## Goal & Scope

Fix six user-reported PrismBar shell/Start/tray defects end-to-end on branch `fix/shell-start-tray-bugs`, plus adjacent layout/state polish uncovered during verification:

1. **Win-key interception hardening (Native Windows Start still occasionally opens):** Eliminate remaining root causes in Medium-IL `WH_KEYBOARD_LL` (`win_shell.rs`), Elevated Helper relay (`elevated_helper.rs`), and native-Start guard/recovery (`lib.rs`) on Windows 11 Build 26200. Cover all edge cases with Rust unit tests.
2. **System Tray Overflow (`^`) — Native app context commands + smooth unified animation:** Add AD-2-compliant access to native Windows app tray context menus (via public `IUIAutomation` COM API, zero DLL injection / zero `ReadProcessMemory` on `explorer.exe`) alongside PrismBar actions, and unify tray & tray-menu animations without resize jumps.
3. **Icon micro-jitter elimination + Unified Context Menu + Weather/Folder menu fixes:** Eliminate SVG icon jitter on popover/context-menu open; build reusable `src/components/UnifiedContextMenu.tsx` and migrate Start, Taskbar, Tray, and Flyout context menus to it; fix Weather `"Сегод..."` truncation & hourly strip edge polish; fix Start folder context menu tile-size bug.
4. **Start folder routing to Obsidian Explorer by default:** Regular click on Start folder tiles opens Obsidian Explorer via existing `open_location` / `PendingHandoff::OpenLocation` (zero edits inside `src/components/explorer/*`), `Shift+Click` opens embedded `StartFileExplorer`, and context menu offers «Открыть в Explorer», «Открыть внутри Пуска», «Открыть в Проводнике Windows».
5. **Start "Игры" space & right-column scroll across all spaces:** Fix inaccurate recent games (prefer real `LastPlayed` from Steam `.acf` + `localconfig.vdf` + PrismBar launch timestamps over `LastUpdated`, add Battle.net & Riot Games discovery); add manual hero game tiles management (add/pin/remove/reorder/custom cover) in "Игры"; fix right-column `.widgets-col` scroll for 3+ widgets across all spaces.
6. **Start polish (Space rename bug, custom icon cropping, hover brightness, space switch animation):** Fix space rename/create input draft resetting & cursor jumping; fix `.custom-tile-img` `object-fit: contain` to match preview; soften overly bright translucent hover wash on Start panels/cards; make space-switch directional transition visibly smooth and lag-free.

**Strict parallel boundaries (OUT OF SCOPE / NEVER TOUCH):**
- Do NOT modify `src/components/explorer/*`, `src/styles/obsidian-explorer.css`, `src/components/taskmanager/*`, `src/styles/task-manager.css`.
- Do NOT `git merge` into `main`.
- Do NOT terminate or relaunch live `prismbar.exe` on the user's machine.

## Architecture & Invariants

- **AD-1 / AD-2:** Pre-warmed WebView2 windows keep `"resizable": false`; zero DLL injection and zero `ReadProcessMemory` on `explorer.exe`; preserve `Ctrl+Alt+Shift+Esc` recovery & watchdog; never hide Start/Flyout via `1×1`.
- **AD-3:** Zero Tauri IPC, `SetWindowPos`, or blocking I/O inside `WH_KEYBOARD_LL` / `WH_MOUSE_LL`. Preserve `[0xE8 down, 0xE8 up, Win up]` + `LRESULT(1)` ordering and `.device_event_filter(tauri::DeviceEventFilter::Always)`.
- **AD-4 / AD-5:** Command-scoped atomic Rust config mutations only (no full-document saves from frontend); RAII COM guard checking `CoInitializeEx` result (`RPC_E_CHANGED_MODE` safe).
- **Obsidian Layered Glass (`DESIGN.md` / `EXPERIENCE.md`):** Strictly dark mode only, zero emoji, zero inline tutorial hints, custom 6px dark scrollbars (`color-scheme: dark` + `::-webkit-scrollbar`).

## Implementation Breakdown

### 1. Win-Key Interception Hardening (`src-tauri/src/win_shell.rs`, `src-tauri/src/elevated_helper.rs`, `src-tauri/src/lib.rs`)
- **Elevated Helper (`elevated_helper.rs`):**
  - Eliminate `HELPER_FG_ELEVATED` WinEvent race by caching `(last_fg_hwnd, last_fg_elevated)` atomically and querying elevation synchronously via `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `GetTokenInformation(TokenElevation)` ONLY when `GetForegroundWindow()` changed ahead of the WinEvent thread (sub-50µs kernel call, zero blocking I/O).
  - Fix modifier-before-Win leak (`elevated_helper.rs:1825`): when `Ctrl`/`Shift`/`Alt` is held on `Win DOWN` over an elevated window, swallow `Win DOWN` with `win_combo_used = true` (matching `win_shell.rs:4910`) instead of passing raw `Win DOWN` to `win32k`.
  - Handle orphan `Win UP` (`!was_this_down`) over elevated windows when `HOTKEY_MASK_START_WIN` is active by swallowing and injecting atomic `[0xE8 DOWN, 0xE8 UP, Win UP]` (`masked_keyup_vk`).
  - Add `Win+E`, `Win+V`, `Win+X` relay actions (`HelperRelayAction::OpenExplorer`, `ToggleClipboard`, `OpenWinXMenu`) and `0xE8` suppression on chained/forwarded combos so elevated windows behave identically to Medium-IL.
  - Handle `was_forwarded` + unhandled non-shell chords cleanly without leaving Start armed, and wire `HelperRelayAction` variants in `lib.rs`.
- **Medium-IL Hook (`win_shell.rs`):**
  - Fix orphan `Win UP` (`win_shell.rs:4937-4945`): when `!was_this_down && !other_down && (router_mask & HOTKEY_MASK_START_WIN) != 0`, return `swallow: true, masked_keyup_vk: Some(vk)` so a `Win UP` after focus switch/elevation/hook-reinstall can NEVER pop native Start.
  - Fix `Win+Space` / `Win+<unrecognized key>` / rapid double-tap / `VK_LWIN`+`VK_RWIN` dual-hold edge cases: ensure `Win+Space` remains unmasked for native layout switcher commit while unconsumed non-shell keys or second-Win releases cannot leave native Start armed; guard rapid `Win` repeats & mouse-click combos (`WIN_COMBO_CLICK_FLAG` reconciled before `Win UP` decision).
  - Add proactive `WH_KEYBOARD_LL` self-heal reinstall triggers (on display/DPI/TaskbarCreated events and session unlock / periodic idle safety check when no keys are held, rate-limited so it never disrupts active typing) instead of waiting until native Start visibly leaks.
  - Harden `NativeStartSuppressed` in `lib.rs:12171-12214` and `win_event_start_guard_proc`: detect both `EVENT_SYSTEM_FOREGROUND` and `EVENT_OBJECT_UNCLOAKED` (even when uncloak arrives slightly before foreground switch) so `StartMenuExperienceHost.exe` is reliably dismissed and replaced with PrismBar Start without flashing or staying open.
- **Rust unit tests:** Add comprehensive unit tests in `win_shell.rs` and `elevated_helper.rs` covering orphan `Win UP`, modifier-before-Win, `VK_LWIN`+`VK_RWIN`, rapid/double taps, `Win`+mouse click, `Win+Space`, `Win+E`/`V`/`X` over elevated focus, focus-switch mid-hold, and `[0xE8, Win UP]` ordering.

### 2. System Tray Overflow (`^`) — Native App Context Commands & Smooth Unified Animation
- **Backend (`src-tauri/Cargo.toml`, `src-tauri/src/system_widgets.rs`, `src-tauri/src/lib.rs`, `src/lib/ipc.ts`):**
  - Enable `"Win32_UI_Accessibility"` feature on `windows = "0.58"` in `Cargo.toml`.
  - Expose `initialTooltip: Option<String>` on `TrayAppItem` from `NotifyIconSettings` so matching against Explorer's XAML tray buttons is exact.
  - Implement AD-2-compliant `open_tray_app_native_menu(name, tooltip, exe_path, pid)` in `system_widgets.rs` using `IUIAutomation` COM API (with RAII `ComGuard`):
    1. Temporarily reveal `Shell_TrayWnd` (`SW_SHOWNOACTIVATE`) if hidden and search `Shell_TrayWnd` via `IUIAutomation` for a tray button matching the app's tooltip/name/exe stem (pure testable matching helper `score_tray_uia_match`).
    2. If not pinned on `Shell_TrayWnd`, trigger the native overflow flyout (`TopLevelWindowForOverflowXamlIsland`) via its chevron button / `Win+B + Enter` and locate the exact app button via `IUIAutomation`.
    3. Compute its clickable center point, position cursor there, and emit a clean right-click (`MOUSEEVENTF_RIGHTDOWN` + `MOUSEEVENTF_RIGHTUP`) to spawn the app's native context menu (e.g., Windropper's «Закрепить окно»); keep `Shell_TrayWnd` guarded by a bounded watcher that re-hides `Shell_TrayWnd` as soon as the native menu (`#32768`, `Xaml_WindowedPopupClass`, or target app popup) dismisses.
    4. If UIA cannot locate the specific button, gracefully fall back to `trigger_native_tray_overflow()`.
  - Register `open_tray_app_native_menu` Tauri command in `lib.rs` and export `openTrayAppNativeMenu` in `src/lib/ipc.ts`.
- **Frontend (`src/components/FlyoutView.tsx`, `src/lib/flyoutLogic.ts`, `src/styles/tokens.css`):**
  - Migrate tray right-click overlay to `UnifiedContextMenu` semantics/styling with «Меню приложения» (triggers `openTrayAppNativeMenu`, plus `Shift+ПКМ` shortcut directly to native app menu) alongside «Открыть», «Открыть расположение», «Скрыть из списка», «Завершить задачу».
  - Unify tray open and tray context-menu animations with the rest of PrismBar (smooth ease-out `translateY` + `opacity`, no abrupt scale jump or jarring mid-open resize flicker).

### 3. Icon Jitter Elimination, Unified Context Menu, Weather & Folder Menu Fixes
- **Icon micro-jitter (`src/styles/spaces-v3.css`, `src/styles/tokens.css`, `src/components/FlyoutView.tsx`):**
  - Remove `scale(0.96)`/`scale(0.97)` subpixel distortion from popover & context-menu open/close transitions (`.weather-hdr-pop`, `.unified-ctx-menu`, `.tile-ctx-menu`, `.tray-ctx-overlay`, `.periph-pop`, `.hdr-widget-pop`, `.space-manage-pop`, `.space-create-pop`, and `FlyoutView` WAAPI context/tray entrances); animate crisp `translate3d(0, ±4..6px, 0)` + `opacity` with `--k-ease-out` so 1px SVG icons never blur or snap on settle.
- **Weather popover fixes (`src/styles/spaces-v3.css`, `src/components/start/StartHeader.tsx`):**
  - Widen `.whp-day-row` first column from `44px` to `58px` (adjusting gap/padding cleanly within `360px`) so `"Сегодня"` never truncates to `"Сегод..."`.
  - Polish `.whp-hourly-strip` spacing/padding so right-edge cards don't clip awkwardly, with clean custom dark horizontal scrollbar.
- **Unified Context Menu (`src/components/UnifiedContextMenu.tsx`, `src/styles/tokens.css`):**
  - Create a reusable, accessible `UnifiedContextMenu` component supporting: header/title, grouped items, icons, shortcuts/hints, danger variant, separators, optional custom inline slots (e.g. Win+X inline power bar), viewport clamping, keyboard navigation (`ArrowUp`/`ArrowDown`/`Home`/`End`/`Enter`/`Escape`), and unified jitter-free Obsidian Layered Glass styling & enter/exit transition.
  - Migrate Start (`tileCtx`, `emptyCtx`, `searchCtx` in `StartView.tsx`) and Flyout (`tray`, `context_app`, `context_bar`, `context_start` in `FlyoutView.tsx`) to `UnifiedContextMenu`.
- **Start folder context menu size bug (`src/components/StartView.tsx`):**
  - Compute `curSize` via `resolveEffectiveTileSize(item, config?.defaultTileSize)` instead of hardcoded `'compact'`.
  - Omit tile-size actions for bottom-dock items (`item.section === 'bottom'`) where size has no effect.

### 4. Start Folders Open in Obsidian Explorer by Default
- **Frontend (`src/components/StartView.tsx`, `src/components/start/StartSpaces.tsx`, `src/lib/startLogic.ts`):**
  - Default click on Start folder tiles calls existing `openLocation(item.target)` IPC (which already queues `PendingHandoff::OpenLocation`, emits `explorer-open-location`, shows Obsidian Explorer, and closes Start — zero edits to `src/components/explorer/*`!).
  - `Shift+Click` on Start folder tiles opens embedded `StartFileExplorer` (`onOpenFolderInStart(item.target)`). Update `getFolderShiftLabel` in `startLogic.ts` to `'Внутри Пуска'` on Windows.
  - Folder tile context menu lists: «Открыть в Explorer» (default), «Открыть внутри Пуска», «Открыть в Проводнике Windows» (`fsOpenInExplorer`), plus «Открыть терминал здесь» & «Копировать путь».

### 5. Start "Игры" Space & Right-Column Scroll Across All Spaces
- **Recent games accuracy (`src-tauri/src/apps_indexer.rs`, `src-tauri/src/lib.rs`, `src/lib/ipc.ts`, `src/components/start/StartSpaces.tsx`):**
  - Add `last_played: u64` (`#[serde(default)]`) to `SteamGame`. Parse `LastPlayed` separately from `LastUpdated` in `parse_appmanifest_acf` and enrich from Steam `userdata/*/config/localconfig.vdf`.
  - Add Battle.net discovery (Hearthstone, WoW, Overwatch, Diablo, StarCraft, CoD via Uninstall registry / `C:\ProgramData\Battle.net\Agent\product.db` & exe/log mtimes) and Riot Games discovery (League of Legends, Valorant via `C:\ProgramData\Riot Games\RiotClientInstalls.json`, `Metadata\*.live\*.product_settings.yaml`, Uninstall registry, and Riot log mtimes).
  - Record game launches in `config.frecency` (`game:<appId>` and target path) when launched from Start; combine with `last_played` in Rust/UI sorting so genuinely played/launched games ALWAYS rank above background-updated Steam titles.
- **Manual Hero Game Tiles (`src-tauri/src/config.rs`, `src-tauri/src/lib.rs`, `src/lib/ipc.ts`, `src/components/start/StartSpaces.tsx`, `src/styles/spaces-v3.css`):**
  - Add persisted `FeaturedGameItem` (`id`, `name`, `target`, `args`, `launcher`, `coverPath`, `coverData`, `accentRgb`) on `TestBarConfig` (`#[serde(default)] featured_games: Vec<FeaturedGameItem>`) with atomic Rust commands: `add_featured_game`, `update_featured_game`, `remove_featured_game`, `reorder_featured_games`, `pick_game_cover_image`.
  - In "Игры" space (`StartSpaces.tsx`), display user's pinned Hero games at the top of the grid (with right-click `UnifiedContextMenu`: Play, Edit/Set Cover, Move Left/Right, Remove) alongside auto-discovered recent/all games, plus an inline «+ Игра» manager popover allowing the user to pin from detected games, installed apps, or any `.exe`/`.lnk` file and choose custom cover art.
- **Right-column widget scroll (`src/components/start/StartSpaces.tsx`, `src/styles/spaces-v3.css`):**
  - Enable `.widgets-scrollable` when `spaceWidgets.length >= 3` (down from `>= 4`) and ensure `.widgets-col` has `overflow-y: auto; overflow-x: hidden; color-scheme: dark;` with `flex-shrink: 0` on cards in scrollable mode so 3+ widgets (including Games' default Audio + Combos + PC Health) never crush "ИГРОВЫЕ СВЯЗКИ" or clip `C:`/`D:` disks on any space.

### 6. Start Polish: Space Rename, Custom Icon Cropping, Hover Brightness, Space Switch Animation
- **Space rename/create bug (`src/components/start/StartHeader.tsx`, `src/components/StartView.tsx`):**
  - Track last hydrated `managingSpaceId` in a ref inside `StartHeader.tsx` so `editSpaceName` / `editSpaceColor` are initialized ONLY when the managed space ID actually changes — never overwritten by periodic 1s background re-renders (`telemetry-updated`, `audio-master-updated`, `windows-updated`).
  - Memoize `onSetManagingSpaceId` and `onSetAddingSpace` with `useCallback` in `StartView.tsx`, and guard `addingSpace` draft initialization identically.
- **Custom icon cropping (`src/styles/spaces-v3.css`):**
  - Change `.custom-tile-img` from `object-fit: cover` to `object-fit: contain` with consistent padding matching `.tile-edit-preview-ic img` across `hero`, `compact`, `small`, and `qlink` tiles.
- **Hover brightness (`src/styles/themes.css`, `src/styles/tokens.css`):**
  - Remove heavy `.spot-card:hover { background: var(--surface-card-hover-glass); }` fill in translucent mode (`themes.css:579`); keep `.spot-card:hover` subtle (border hairline lift only, matching matte mode) and dial back `--surface-card-hover-glass` alpha so hovering active panels/tiles feels refined instead of glaring white.
- **Space switch animation (`src/components/start/StartSpaces.tsx`, `src/styles/tokens.css`, `src/components/start/StartHeader.tsx`):**
  - Upgrade `.space-panel` entrance to a crisp directional glide (`210ms cubic-bezier(0.22, 1, 0.36, 1)`, `22px * var(--space-dir)`) triggered reliably on every space change via `key={space}` + clean `spaceDir` calculation (avoiding `rapid` swallowing normal clicks and avoiding animation stalls), and keep top pill transition smooth.

## Acceptance Criteria

- **AC-1 (Win-key interception & recovery):**
  - Given PrismBar owns the Start hotkey (`HOTKEY_MASK_START_WIN`) across Medium-IL and Elevated foreground windows, When a lone `VK_LWIN`/`VK_RWIN` tap, rapid double-tap, modifier-before-Win release, orphan `Win UP` after focus switch, `Win+Click`, or `Win+E`/`Win+V`/`Win+X` occurs, Then native Windows Start is never triggered (orphan/forwarded releases emit atomic `[0xE8 DOWN, 0xE8 UP, Win UP]` before `LRESULT(1)` swallow where needed), `Win+Space` still commits layout switch cleanly, and proactive hook self-heal + `StartMenuExperienceHost.exe` suppression dismisses any leaked Start surface.
- **AC-2 (System Tray Overflow native app commands & smooth animation):**
  - Given the user opens PrismBar System Tray Overflow (`^`) and right-clicks an app icon (e.g., Windropper), When the tray context menu opens or the user selects «Меню приложения» (or `Shift+ПКМ`), Then the menu opens with unified jitter-free animation (no scale-jump or mid-open resize flicker) and triggers the app's native Windows tray context menu via AD-2-compliant `IUIAutomation` (zero DLL injection, zero `ReadProcessMemory` on `explorer.exe`) with clean fallback to native tray overflow, while keeping «Открыть», «Открыть расположение», «Скрыть из списка», and «Завершить задачу».
- **AC-3 (Icon jitter, Unified Context Menu, Weather & Folder menu):**
  - Given the user opens the Weather header popover or any Start/Taskbar/Tray/Flyout context menu, When the open animation completes, Then 1px SVG icons do not twitch/re-rasterize (pure translate+opacity, no `scale()`), Weather renders `"Сегодня"` in full without `"Сегод..."` truncation and clean hourly strip margins, all Start & Flyout context menus render through the shared `UnifiedContextMenu` with full keyboard navigation, and Start folder context menus accurately exclude the effective current tile size and hide tile-size actions for bottom-dock items.
- **AC-4 (Start folders route to Obsidian Explorer by default):**
  - Given a folder tile pinned in Start, When the user clicks it normally, Then it opens in Obsidian Explorer via `open_location` / `PendingHandoff::OpenLocation` and closes Start (without editing `src/components/explorer/*`); When the user `Shift+Clicks` it, Then it opens inside embedded `StartFileExplorer`; When the user right-clicks it, Then the context menu offers «Открыть в Explorer», «Открыть внутри Пуска», and «Открыть в Проводнике Windows».
- **AC-5 (Games space recent accuracy, manual Hero tiles, right-column scroll):**
  - Given the user opens the "Игры" space (or any space with 3+ right-column widgets), When recent games are listed, Then actual `LastPlayed` / PrismBar launch timestamps outrank background Steam updates and Battle.net + Riot Games titles are discovered; When the user adds, reorders, sets cover art for, or removes manual Hero game tiles, Then changes persist atomically in config and display in "Игры"; When 3 or more widgets exist in the right column of any space, Then every widget retains usable height (no crushed "ИГРОВЫЕ СВЯЗКИ" or clipped `C:`/`D:` disks) and scrolls with a custom dark scrollbar.
- **AC-6 (Start rename, custom icon fit, hover brightness, space switch transition):**
  - Given Start is open with live background telemetry/audio ticks, When the user edits a space name or creates a space, Then typed characters and caret position never jump or reset; When a tile has a custom non-square icon, Then it renders with `object-fit: contain` matching the edit preview; When hovering Start cards/panels in translucent glass mode, Then the container panel does not wash bright white; When switching between spaces, Then a smooth directional slide+fade transition plays visibly without stutter.

## Verification & Quality Gates

1. **Automated unit & type checks:**
   - `cargo test --manifest-path src-tauri/Cargo.toml` — all existing + new Rust unit tests (Win-key state machine, Elevated Helper relay, UIA tray matching, Steam/Battle.net/Riot game discovery & sorting, featured games config CRUD).
   - `pnpm test` — all existing + new Vitest unit tests (`startLogic`, `flyoutLogic`, `UnifiedContextMenu`, folder routing, tile size resolution, space rename stability, right-column scroll threshold).
   - `pnpm build` — clean `tsc` + Vite production bundle.
2. **Real Browser / Playwright Visual & State Verification:**
   - Launch Vite dev server (`?view=start`, `?view=flyout`, `?view=taskbar`) and inspect rendered PNG screenshots via `read_file` across: all 4 Start spaces (default + Games with 3+ widgets scrolled, custom hero game card + add popover), Space Rename popover while typing, Tile Edit + custom icon tile (`object-fit: contain`), Weather popover (`Сегодня` + hourly strip), `UnifiedContextMenu` (Start folder, Start app, Start empty space, Flyout tray, Flyout taskbar app), and translucent glass hover state. Confirm dark-only Obsidian Layered Glass compliance (zero emoji, zero inline tutorial hints, custom dark scrollbars, zero clipping).
3. **Independent BMAD Code Review (`step-04-review.md`):**
   - Run independent BMAD reviewers via T3 `delegate_task` (`role: review`, Codex `gpt-6.2-astra`, `reasoningEffort: "xhigh"` with explicit `providerInstanceId`; fallback to `gemini-4-neon` `thought_level: "xhigh"` only if unavailable). Fix all valid findings and re-verify.
4. **Git Commit:** Commit cleanly to branch `fix/shell-start-tray-bugs` without touching parallel-owned explorer/taskmanager files, without merging to `main`, and without restarting live `prismbar.exe`.

## Review Triage Log

### 2026-11-26 — Review pass 1 (Codex gpt-6.2-astra xhigh)
- verdicts: 17 findings — high 7, medium 10, low 0, false 0, maybe-false 0
- findings:
  - `[high]` `[patch]` `win_shell.rs:6089` Escape sent while Start still uncloaked after focus already moved — restricted `VK_ESCAPE` injection strictly to when `GetForegroundWindow()` is still `StartMenuExperienceHost`.
  - `[high]` `[patch]` `elevated_helper.rs:2006` Lone Win swallowed when Start override OFF but Win+E/V/X ON — added `forward_native_win_tap_vk` and tagged `[Win DOWN, Win UP]` replay via `build_native_win_tap_inputs` + unit test.
  - `[medium]` `[patch]` `elevated_helper.rs:1982` `Win + Click` over elevated window toggled Start on release — installed lock-free `WH_MOUSE_LL` observer (`HELPER_WIN_COMBO_CLICK_FLAG`) on helper hook thread marking `win_combo_used = true`.
  - `[medium]` `[patch]` `elevated_helper.rs:1634` Separate `HELPER_FG_ELEVATED` + `HELPER_FG_ELEVATED_HWND` atomics could tear-read — unified into single packed `AtomicU64` (`pack_helper_fg_state`/`unpack_helper_fg_state`) + unit test.
  - `[medium]` `[patch]` `lib.rs:11839` Hook self-heal missed DPI change, session unlock, and periodic idle check — wired `DpiChanged(_)`, `is_foreground_lock_screen()` unlock transition, and 30s periodic idle self-heal into `request_reinstall_keyboard_hook_if_idle`.
  - `[high]` `[patch]` `system_widgets.rs:3043` / `lib.rs:12878` Taskbar watchdog could re-hide `Shell_TrayWnd` during UIA tray search — added `NATIVE_TRAY_TEMP_REVEAL_ACTIVE` lease checked in `ensure_native_taskbar_hidden_if_needed` and desktop monitor loop.
  - `[high]` `[patch]` `system_widgets.rs:2920` UIA search on `Shell_TrayWnd` could match taskbar app buttons instead of tray icons — narrowed `Shell_TrayWnd` scan strictly to `TrayNotifyWnd` screen rect and rejected `TaskListButton`/`Appid:` via `is_tray_uia_candidate_allowed` + unit tests.
  - `[medium]` `[patch]` `system_widgets.rs:3056` / `FlyoutView.tsx:1373` Ignored `send_win_chord('B')` error and closed PrismBar menu prematurely — gated `VK_RETURN` on `send_win_chord` success, returned `Err` when neither menu nor overflow opened, and kept PrismBar tray menu open on error.
  - `[medium]` `[patch]` `FlyoutView.tsx:1307,1469` Short tray card shrank immediately during 95ms menu exit animation — switched resize & `minHeight` condition to `trayCtxPresence.mounted`.
  - `[high]` `[patch]` `UnifiedContextMenu.tsx:163` / `StartView.tsx:2746` Enter in search context menu launched search item instead of focused menu action — handled `Enter`/`Space` directly in capture phase inside `UnifiedContextMenu` and guarded `StartView` search handler with `searchOpen && !searchCtx`.
  - `[medium]` `[patch]` `FlyoutView.tsx:3570` / `UnifiedContextMenu.tsx:38` Arrow keys skipped expanded Win+X power pills — added `kind: 'row'` entry support in `UnifiedContextMenu` (including `ArrowLeft`/`ArrowRight`/`ArrowUp`/`ArrowDown`/`Enter`) + unit test.
  - `[medium]` `[patch]` `StartSpaces.tsx:3177` / `tokens.css:1691` Game context menu clamped for `232px` while actual width is `268px` — exported `UNIFIED_CONTEXT_MENU_WIDTH = 268` and applied consistently across `StartSpaces.tsx` and `StartView.tsx`.
  - `[medium]` `[patch]` `StartSpaces.tsx:3191` / `startLogic.ts:1004` Game frecency recorded before launch succeeded, used temp `fg-*` id, and mismatched uppercase Epic `appId` — moved `recordFrecency` into `.then()` post-launch with normalized lowercase target/appId keys and case-insensitive lookup in Rust & TS.
  - `[medium]` `[patch]` `apps_indexer.rs:2065` Shared `Riot Client\Logs` bumped all Riot games together — replaced with strictly per-game log/config folders (`VALORANT\Saved\Logs`, `<install>\Logs\GameLogs`).
  - `[medium]` `[patch]` `apps_indexer.rs:2085` Missing Riot `Metadata\*.live\*.product_settings.yaml` & Battle.net `product.db` fallback scanners — implemented `scan_riot_metadata_games` and `scan_battlenet_product_db` (with protobuf length-prefix-safe path extraction) + unit tests.
  - `[high]` `[patch]` `apps_indexer.rs:1766` `"diablo ii"` matched before `"diablo iii"` — reordered `"diablo iii" || "diablo 3"` ahead of `"diablo ii" || "diablo 2"` + unit tests.
  - `[high]` `[patch]` `config.rs:5786,6183` Two 1.8 MB base64 covers broke 4 MiB config import roundtrip — persisted picked game covers on disk (`game-covers/cover-<hash>.<ext>`) via `PickedGameCover { coverPath, previewData }`, tightened inline `MAX_FEATURED_GAME_COVER_DATA_LEN` to `150_000` (24 × 150 KB < 4 MiB), and added 24-game export/import roundtrip test.

### 2026-11-26 — Review pass 2 (Codex gpt-6.2-astra xhigh)
- verdicts: 16 findings — high 6, medium 10, low 0, false 0, maybe-false 0
- findings:
  - `[high]` `[patch]` `UnifiedContextMenu.tsx:180` Enter/Space on Tab-focused Win+X «Назад» button fired stale `focusedIdx` («Выкл») — added `onFocus`/`onMouseEnter` reset (`setFocusedIdx(-1)`) on `.ctx-power-back` and pure guard `shouldHandleContextMenuActivateKey` letting unrelated focused interactive controls handle their own native Enter/Space + unit test.
  - `[high]` `[patch]` `lib.rs:13098` Slow poller hid `Shell_TrayWnd` directly every 10th tick without checking temp reveal lease — guarded slow poller with `&& !system_widgets::is_native_tray_temp_reveal_active()`.
  - `[high]` `[patch]` `lib.rs:11179` `open_tray_app_native_menu` closed PrismBar tray flyout before probing native tray, hiding React error banner on failure — added `NATIVE_TRAY_PROBE_IN_PROGRESS` focus-loss guard on `flyout`, temporarily withdrew only the raw Win32 flyout HWND/backdrop during the probe, closed cleanly via `close_start_and_flyout` on `Ok`, and synchronously restored + focused the flyout HWND/backdrop before returning `Err`.
  - `[high]` `[patch]` `system_widgets.rs:2884,3168` Partial match on pinned `Shell_TrayWnd` (e.g. `"Steam"` matching `"SteamVR"`) short-circuited exact match in overflow island — switched `score_tray_uia_match` to alphanumeric boundary-aware `contains_whole_token` + `has_normalized_token_prefix`, returned `(center, score)` from `find_tray_button_center_uia`, probed overflow unless pinned score >= `EXACT_TRAY_UIA_MATCH_SCORE` (`96`), and selected higher-scoring candidate via `pick_best_tray_uia_candidate` + unit tests.
  - `[medium]` `[patch]` `system_widgets.rs:3057,3200` `send_right_click_at` ignored `SetCursorPos` and `SendInput` return status — returned `Result<(), String>` checking both calls and propagating failures (with temp-reveal cleanup) from `open_tray_app_native_menu`.
  - `[medium]` `[patch]` `FlyoutView.tsx:1435,1460` «Скрыть из списка» and «Завершить задачу» immediately shrank tray flyout before 95ms menu exit fade completed — removed premature manual `resize_flyout` calls so the `trayCtxPresence.mounted` effect preserves `TRAY_CTX_OPEN_MIN_HEIGHT` until unmount.
  - `[high]` `[patch]` `elevated_helper.rs:2274` `reconcile_physical_win_keys` ran before filtering injected events, risking `Win+Space` layout-commit loss over elevated windows — extracted `should_reconcile_helper_physical_win_keys` skipping `LLKHF_INJECTED_FLAG | LLKHF_LOWER_IL_INJECTED_FLAG` (and gated `HELPER_WIN_COMBO_CLICK_FLAG` to physical events) + unit test.
  - `[high]` `[patch]` `win_shell.rs:5600` Stuck `WIN_KEY_HELD_ATOMIC` after a dropped hook between `Win DOWN` and `Win UP` permanently blocked proactive hook self-heal — tracked `WIN_KEY_HELD_SINCE_MS` (same `GetTickCount64` clock) with pure `is_win_hold_genuinely_active` (2.5s stale threshold when physical Win is UP) clearing stale flags so self-heal proceeds + unit test.
  - `[medium]` `[patch]` `UnifiedContextMenu.tsx:151` `focus({ preventScroll: true })` prevented tall context menus from scrolling keyboard focus into view — added `btn.scrollIntoView({ block: 'nearest' })` on `ArrowDown`/`ArrowUp`/`Home`/`End`.
  - `[medium]` `[patch]` `StartFileExplorer.tsx:1215,2148` Embedded Start file explorer context menu remained separate without `Home`/`End` and had `scale(0.96)` jitter — migrated `StartFileExplorer` context menu to `UnifiedContextMenu` (`mode="floating"`, `UNIFIED_CONTEXT_MENU_WIDTH = 268`) and removed `scale(0.96)` from `fxCtxIn` in `src/styles/explorer.css`.
  - `[medium]` `[patch]` `StartView.tsx:1902` / `startLogic.ts:1004` / `lib.rs:8510` Regular Start tile launches wrote `target:<backslash>` frecency keys missed by game recency lookup — added `normalizeGameFrecencyTarget` / `normalize_game_frecency_target` (stripping `target:` and normalizing `\` -> `/`) in both TypeScript and Rust + unit test.
  - `[medium]` `[patch]` `apps_indexer.rs:1821,2350` Steam games like `"Call of Duty"` could duplicate as Battle.net entries — rejected `Steam App ` / `steamapps` Uninstall keys, required Battle.net/Blizzard/non-Steam Activision proof in `build_battlenet_game_entry`, and added cross-launcher normalized-title dedupe (`dedupe_games_cross_launcher`) in `scan_games_lightweight` + unit tests.
  - `[medium]` `[patch]` `apps_indexer.rs:2236` `scan_battlenet_product_db` stripped non-ASCII bytes, breaking Cyrillic install paths like `D:\Игры\Diablo IV` — replaced ASCII-only scan with control/illegal-Win32-char split + `push_valid_utf8_tokens` recovering valid UTF-8 suffixes after invalid protobuf varint bytes + Cyrillic unit test.
  - `[medium]` `[patch]` `StartSpaces.tsx:3205` `launchGameEntry` omitted `args` for featured games — carried `args?: string | null` on `DisplayedGameEntry` and passed `args: entry.args ?? null` to `ipc('launch_item', ...)`.
  - `[medium]` `[patch]` `config.rs:5928` / `StartSpaces.tsx:4058` Replacing inline `cover_data` with file `cover_path` left stale `cover_data` winning on render — cleared `game.cover_data = None` in `update_featured_game` when a new `cover_path` is saved without `cover_data`, prioritized `loadedCovers[g.coverPath]` over `g.coverData` in `StartSpaces.tsx`, and added unit test.
  - `[medium]` `[patch]` `config.rs:5789,6185` 24 max inline covers (150 KB each) + 5 custom pin icons could exceed 4 MiB import cap — tightened `MAX_FEATURED_GAME_COVER_DATA_LEN` to `64_000` (24 × 64 KB = 1.54 MB, leaving 2.65 MiB headroom) and verified 24 max covers + 10 max custom pin icons roundtrip below 4 MiB in unit test.

### 2026-11-26 — Review pass 3 (Antigravity Neon fallback `gemini-4-neon` `xhigh` — Codex Astra returned HTTP 400 Bad Request)
- verdicts: 11 findings — high 7, medium 4, low 0, false 0, maybe-false 0
- findings:
  - `[high]` `[patch]` `win_shell.rs:5019-5036,6457-6471` / `lib.rs:12987` / `elevated_helper.rs:1737,2044-2148` Unconditional 30s rehook pushed Medium-IL ahead of `elevated_helper` in LIFO chain, wedging `elevated_helper`'s `Win` state on Medium-IL tagged `Win UP` and masking `Win+Space` over elevated windows — removed unconditional 30s idle rehook (reinstalling strictly on recovery events), cleared `elevated_helper`'s tracked `Win` key on Medium-IL `TESTBAR_INJECTED_EXTRA_INFO` `Win UP`, cleared stale/unforwarded `Win` state in `elevated_helper` when `!fg_elevated` so normal Medium-IL typing is never hijacked, and skipped Medium-IL orphan `Win UP` masking when `Shell_InputSwitchTopLevelWindow` is visible + unit tests.
  - `[high]` `[patch]` `win_shell.rs:5577-5596` `is_foreground_lock_screen()` missed Winlogon secure desktop lock/unlock (`GetForegroundWindow() == NULL`) — enabled `Win32_System_StationsAndDesktops` in `Cargo.toml` and queried `OpenInputDesktop` + `GetUserObjectInformationW(UOI_NAME)` (returning `true` on `ERROR_ACCESS_DENIED` or non-`"Default"` desktop) with `LockApp.exe`/`LogonUI.exe` fallback.
  - `[high]` `[patch]` `UnifiedContextMenu.tsx:200-221` Global `activeEl.closest(...)` activation guard blocked `Enter`/`Space` on mouse-hovered items when focus remained on background Search `<input>`, `.game-card-more-btn`, or `.tray-cell` — scoped the guard strictly to interactive controls INSIDE `rootElRef.current` (`activeIsOtherControlInsideMenu`), preserving Win+X «Назад» safety while allowing Enter/Space on hovered menu items + updated unit tests.
  - `[medium]` `[patch]` `UnifiedContextMenu.tsx:143-147` Retargeting a floating/tray context menu without unmounting kept stale `focusedIdx` (potentially arming a danger item on Item B) — added `resetKey` prop wired across `StartView`, `StartSpaces`, `StartFileExplorer`, and `FlyoutView` and reset `focusedIdx` to `-1` whenever `resetKey`, `header`, `focusableIdsSig`, or `keyboardEnabled` changes.
  - `[medium]` `[patch]` `StartSpaces.tsx:2834,4472` / `StartView.tsx:2761` `gameCtx` stayed open above Start Search and hijacked navigation keys when typing started — passed `searchOpen` prop to `StartSpaces` and dismissed `gameCtx` / `gameAddOpen` whenever `searchOpen` becomes `true`.
  - `[high]` `[patch]` `system_widgets.rs:2766,3247` Re-entrant native tray calls computed `was_visible` without checking `NATIVE_TRAY_TEMP_REVEAL_ACTIVE`, allowing an earlier watcher to hide `Shell_TrayWnd` mid-probe — added `should_manage_temp_tray_reveal` and bumped `NATIVE_TRAY_WATCHER_GEN` immediately before probing so prior watchers exit cleanly + unit test.
  - `[high]` `[patch]` `lib.rs:12546` / `win_shell.rs:6588` `GlobalMouseDown` and `ll_mouse_proc` were unguarded during `open_tray_app_native_menu` probe, risking clearing `active_flyout()` before `Err` restore — gated `GlobalMouseDown` on `!system_widgets::is_native_tray_probe_in_progress()` and ignored `TESTBAR_INJECTED_EXTRA_INFO` in `ll_mouse_proc`.
  - `[high]` `[patch]` `system_widgets.rs:3045,3093,3274` Pinned tray UIA scan truncated at 256 nodes across all of `Shell_TrayWnd`, capped pinned icon width at `64px` (breaking 200-250% HiDPI), and right-clicked `Shell_TrayWnd` while modal overflow remained open — queried `TrayNotifyWnd` HWND directly first (with `MAX_UIA_ELEMENTS = 1024` fallback on `Shell_TrayWnd`), raised HiDPI pinned icon width cap to `120px`, and dismissed overflow via `VK_ESCAPE` before right-clicking a winning pinned candidate + unit test.
  - `[high]` `[patch]` `config.rs:3498-3755` / `StartSpaces.tsx:4100,4411` `normalize_and_migrate` skipped `cfg.featured_games`, allowing imported/edited configs to bypass validation and inject non-`data:image/` CSS `url(...)` values — added `normalize_featured_games` to `normalize_and_migrate` (enforcing `MAX_FEATURED_GAMES`, dedupe, `data:image/` + 64 KB cap, and mutual exclusion with `cover_path`) plus `toSafeCssImageUri` guard in `StartSpaces.tsx` + unit test.
  - `[medium]` `[patch]` `spaces-v3.css:939-943` `.app-tile.small .custom-tile-img` double-padded `20×20px` custom icons down to `12×12px` — separated `.app-tile.small .custom-tile-img` to `width: 100%; height: 100%; padding: 3px;` (crisp `22×22px` inside `28×28` tile).
  - `[medium]` `[patch]` `StartView.tsx:2181` Games-space bottom-dock pins still exposed non-functional tile-size and top/bottom section-toggle actions — hid tile-size and section-toggle menu items when `ctxSpace?.layoutKind === 'games' || spaceKey === 'game_launchers'`.

## Review & Change Log
- Pass 1 review completed by Codex (`gpt-6.2-astra`, `xhigh`); all 17 findings verified and patched; Rust (387/387), Vitest (276/276), Vite build, and Playwright (13/13) re-verified green.
- Pass 2 review completed by Codex (`gpt-6.2-astra`, `xhigh`); all 16 findings verified and patched; Rust (387/387), Vitest (276/276), Vite build, and Playwright (13/13) re-verified green.
- Pass 3 review completed by Antigravity Neon fallback (`gemini-4-neon`, `xhigh`, after Codex Astra returned HTTP 400 Bad Request); all 11 findings verified and patched; Rust, Vitest (276/276), Vite build, and Playwright (13/13) re-verified green.

## Auto Run Result

### Summary of Implemented Change
Implemented and verified all six PrismBar bug/UX blocks on branch `fix/shell-start-tray-bugs` while strictly preserving all parallel boundaries (zero edits to `src/components/explorer/*`, `src/styles/obsidian-explorer.css`, `src/components/taskmanager/*`, `src/styles/task-manager.css`; no merge to `main`; live `prismbar.exe` untouched):
1. **Win-key interception & recovery hardening:** Closed Medium-IL and Elevated Helper gaps (modifier-before-Win, orphan `Win UP`, `Win+Click`, `Win+E`/`V`/`X`, `Win+Space` over elevated focus, atomic packed foreground-elevation state, Winlogon `OpenInputDesktop` lock/unlock hook self-heal, stale `WIN_KEY_HELD_ATOMIC` recovery, and foreground-checked `StartMenuExperienceHost` dismissal).
2. **System Tray Overflow (`^`) native app menu & unified animation:** Added AD-2-compliant `IUIAutomation` lookup (zero DLL injection, zero `ReadProcessMemory` on `explorer.exe`) with boundary-aware matching, direct `TrayNotifyWnd` + HiDPI `120px` scanning, re-entrant temp-reveal watcher leasing, `GlobalMouseDown` / `Focused(false)` probe protection with error-banner restoration, and unified jitter-free tray menu animations.
3. **Unified Context Menu, zero icon micro-jitter, Weather & Folder menu fixes:** Created shared `src/components/UnifiedContextMenu.tsx` and migrated Start (`tileCtx`, `emptyCtx`, `searchCtx`, `gameCtx`, `StartFileExplorer`) and Flyout (`tray`, `context_app`, `context_bar`, `context_start`) to it with full keyboard navigation (`ArrowUp`/`ArrowDown`/`ArrowLeft`/`ArrowRight`/`Home`/`End`/`Enter`/`Escape`), removed `scale()` jitter across popovers/context menus, widened Weather `"Сегодня"` column and hourly strip padding, and fixed Start folder effective tile-size & bottom-dock/Games-dock exclusions.
4. **Start folder routing to Obsidian Explorer by default:** Regular click invokes existing `open_location` (`PendingHandoff::OpenLocation`), `Shift+Click` opens embedded `StartFileExplorer` («Внутри Пуска»), and context menu exposes «Открыть в Explorer», «Открыть внутри Пуска», and «Открыть в Проводнике Windows».
5. **Start "Игры" space & right-column scroll:** Added real `last_played` extraction (Steam `.acf` + `localconfig.vdf` + Battle.net Uninstall/`product.db` UTF-8 + Riot Uninstall/`Metadata` + normalized PrismBar frecency), persisted `FeaturedGameItem` Hero tiles CRUD with disk-backed covers & import sanitization, and enabled right-column `.widgets-scrollable` for `>= 3` widgets across all spaces.
6. **Start polish:** Fixed space rename/create draft resetting on 1s background ticks, set `.custom-tile-img` to `object-fit: contain` (including `22×22px` fit in small tiles), softened translucent `.spot-card:hover` glass wash, and smoothed directional space-switch transitions.

### Files Changed
- `src-tauri/Cargo.toml` — Enabled `Win32_UI_Accessibility` (UIA tray lookup) and `Win32_System_StationsAndDesktops` (Winlogon lock-screen detection).
- `src-tauri/src/win_shell.rs` — Hardened Medium-IL Win-key state machine, stale hold self-heal, `OpenInputDesktop` lock-screen detection, `Shell_InputSwitchTopLevelWindow` guard, injected-click filter, and foreground-checked Start dismissal.
- `src-tauri/src/elevated_helper.rs` — Unified atomic foreground-elevation state, added `Win+E`/`V`/`X` + `Win+Click` + lone-Win replay, cleared tracked Win on tagged `Win UP` and elevation exit, and gated physical-key reconciliation to non-injected events.
- `src-tauri/src/system_widgets.rs` — Added AD-2-compliant `IUIAutomation` `open_tray_app_native_menu`, boundary-aware scorer, HiDPI `TrayNotifyWnd` scan, re-entrant temp-reveal watcher leasing, and checked right-click dispatch.
- `src-tauri/src/apps_indexer.rs` — Added Steam `LastPlayed` / `localconfig.vdf`, Battle.net (with UTF-8 Cyrillic `product.db` + anti-Steam dedupe), and Riot Games discovery + cross-launcher title deduplication.
- `src-tauri/src/config.rs` — Added `FeaturedGameItem` CRUD, 64 KB inline cap, `cover_path` mutual exclusion, and `normalize_featured_games` validation inside `normalize_and_migrate`.
- `src-tauri/src/lib.rs` — Wired `open_tray_app_native_menu` (with probe-protected HWND hide/restore), slow-poller temp-reveal guard, `GlobalMouseDown`/`Focused(false)` probe guards, `pick_game_cover_image` disk persistence, normalized game frecency, and recovery hook self-heal.
- `src/components/UnifiedContextMenu.tsx` — New shared Obsidian Layered Glass context menu component with jitter-free motion, `row` sub-items, scoped `Enter`/`Space` guard, `scrollIntoView`, and `resetKey` reset.
- `src/components/UnifiedContextMenu.test.ts` — Unit tests for `UnifiedContextMenu` focus stepping, scoped activation guard, and Obsidian Glass markup.
- `src/components/FlyoutView.tsx` — Migrated tray/taskbar/Win+X context menus to `UnifiedContextMenu`, wired «Меню приложения» + `Shift+ПКМ`, and fixed short-tray closing-animation height preservation.
- `src/components/StartView.tsx` — Migrated Start context menus to `UnifiedContextMenu`, routed folder clicks to `open_location` (with `Shift+Click` to embedded explorer), fixed effective tile size & Games-dock menu exclusions, and memoized space-manage callbacks.
- `src/components/start/StartFileExplorer.tsx` — Migrated embedded Start explorer context menu to `UnifiedContextMenu` with full keyboard navigation.
- `src/components/start/StartHeader.tsx` — Stabilized space rename/create input drafts against 1s background ticks and polished Weather popover structure.
- `src/components/start/StartSpaces.tsx` — Added pinned Hero games CRUD + cover picker + `args` launch forwarding + safe CSS URI guard, dismissed `gameCtx` when Search opens, enabled 3+ widget right-column scroll, and smoothed directional space transitions.
- `src/lib/flyoutLogic.ts` & `src/lib/flyoutLogic.test.ts` — Tray flyout height & context-menu helpers and unit tests.
- `src/lib/ipc.ts` — Added `FeaturedGameItem`, `PickedGameCover`, `initialTooltip`, `openTrayAppNativeMenu`, and featured-game IPC wrappers.
- `src/lib/startLogic.ts` & `src/lib/startLogic.test.ts` — Added `resolveEffectiveTileSize`, `shouldEnableRightColumnScroll`, `getFolderShiftLabel`, normalized game recency sorting, and unit tests.
- `src/styles/explorer.css` — Removed `scale(0.96)` jitter from `fxCtxIn` and aligned `.fx-ctx-menu` width to `268px`.
- `src/styles/spaces-v3.css` — Fixed `.custom-tile-img` `object-fit: contain` (including small tiles), Weather `"Сегодня"` width + hourly strip padding, Games Hero badge & right-column scroll, and removed popover `scale()` jitter.
- `src/styles/themes.css` — Softened translucent `.spot-card:hover` glass wash.
- `src/styles/tokens.css` — Styled `UnifiedContextMenu`, opaque-safe `.tray-ctx-overlay`, and smooth directional `.space-panel` transition.
- `_bmad-output/plan-fix-shell-start-tray-bugs.md` — Execution plan, triage logs (Pass 1, Pass 2, Pass 3), and final auto-run record.

### Review Findings Breakdown
- **Pass 1 (Codex `gpt-6.2-astra` `xhigh`):** 17 findings (`high: 7`, `medium: 10`, `low: 0`, `false: 0`) — all 17 patched.
- **Pass 2 (Codex `gpt-6.2-astra` `xhigh`):** 16 findings (`high: 6`, `medium: 10`, `low: 0`, `false: 0`) — all 16 patched.
- **Pass 3 (Antigravity Neon fallback `gemini-4-neon` `xhigh`, after Codex Astra returned HTTP 400 Bad Request):** 11 findings (`high: 7`, `medium: 4`, `low: 0`, `false: 0`) — all 11 patched.
- **Deferred:** 0. **Rejected:** 0.

### Follow-Up Review Recommendation
- `followup_review_recommended: true` (Pass 3 patched counts: `high: 7`, `medium: 4`, `low: 0`).
- **Specific unverified risk:** Live Windows 11 Build 26200 interactive `.exe` behaviors — specifically `Win`-key / `Win+Space` coordination across real elevated admin windows, `OpenInputDesktop` Winlogon lock/unlock recovery, and live `IUIAutomation` tray right-click against real apps (Windropper/Steam/Telegram) — were verified via unit tests and 3 independent code-review passes, not eye-tested on a live packaged `.exe` (because touching/restarting live `prismbar.exe` is explicitly out of bounds for this branch).

### Verification Performed
- `pnpm test` — **25/25 test files, 276/276 tests passed**.
- `pnpm build` — **`tsc && vite build` succeeded cleanly**.
- `cargo test --manifest-path src-tauri/Cargo.toml` — **387 passed, 0 failed, 2 ignored**.
- Playwright headless Edge (`verify_ui.py` against built `dist/`) — **13/13 interactive & layout assertions passed, 0 console/page errors**; rendered PNG screenshots across Start Home (translucent glass + custom `WIDE` icon), Folder context menu, Weather popover (`Сегодня` + hourly strip), Games space (pinned Hero card + 3-widget scroll + game context menu + add popover), Space Rename live tick stability, Tray context menu (`Windropper` + `Меню приложения`), and Win+X menu visually inspected via `read_file`.

### Residual Risks
- Live Win11 OS-level interactions (real elevated windows, Winlogon `Win+L` lock/unlock cycle, real `explorer.exe` XAML tray overflow/pinned UIA clicking) require a quick live sanity check once the orchestrator merges and builds the standalone `.exe`.
