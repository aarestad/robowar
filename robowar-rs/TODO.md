# robowar-rs: Remaining Work

This list checks `robowar-rs` against [`../FEATURES.md`](../FEATURES.md), last updated 2026-12-22. Section numbers (§) refer to that checklist. File references are relative to `robowar-rs/`.

## Current state

The port is feature-complete: every item below is done, or closed on purpose (passwords, the old-format converter). 353 tests pass (`cargo test`), and clippy is clean.

| Area | State |
|---|---|
| App shell (GTK4 app, main window, toolbar, menus) | Done |
| Tutorial and About windows | Done |
| `.cfg` → JSON preference converter (`config/mod.rs`, `convert-cfg` CLI) | Done; reads VB's 1-based positions and sizes |
| `.rwr` robot loading and saving (`arena/robot.rs`) | Done; every sample, Theory and tutorial robot loads, and the samples round-trip byte for byte |
| RoboTalk VM (`arena/vm.rs`, `registers.rs`, `interrupts.rs`) | Done (P0, P1) |
| Battle engine (`arena/engine.rs`, `sensors.rs`, `shots.rs`, `scoring.rs`, `rng.rs`) | Done (P2), with preferences, sounds and the tournament log |
| RoboTalk compiler and decompiler (`arena/compiler.rs`) | Done (P3); robots compile to the code VB stored |
| Arena UI (`ui/arena_view.rs`, `ui/main_window.rs`) | Done (P4): File, Debug and View menus, icons, death animation, sounds, History, dragging robots while debugging |
| Drafting Board (`ui/drafting_board.rs`) | Done (P5): editing, Find, Macros, Beginners and Robot Settings menus |
| Hardware Store (`ui/hardware.rs`) | Done (P5) |
| Icon Factory (`ui/icon_factory.rs`, `ui/pixel_editor.rs`, `icon_edit.rs`) | Done (P5), with a pixel editor VB never had |
| Recording Studio (`ui/recording_studio.rs`) | Done (P5) |
| Station switching (F1–F5) | Done (P5) |
| Debugger (`ui/debugger.rs`) | Done (P6) |
| History, tournaments, team tournaments, Test Robot, Results, tournament log | Done (P7) |
| Engine golden tests (`tests/golden.rs`) | Done (Testing) |

### Not yet tried by hand

These were checked by tests only (and, where noted in the commits, by throwaway programs driving the windows). Each needs one run in the real app:

- [ ] Test Robot window
- [ ] "Save a Log of Every Battle" in the Tournament and Test Robot windows
- [ ] Dragging robots in the arena while debugging
- [ ] The Icon Factory's pixel editor
- [ ] The F1–F5 keys themselves (the View menu actions were tested)
- [ ] Battle sounds, heard in the running app

### Beyond RoboWar 5 (optional)

The tutorial describes these, but VB never had them (see `FEATURES.md`):

- [ ] A "No Negative Energy" checkbox for each robot (VB has only the global "Allow less than −200 Energy")
- [ ] Last-modified dates for each station
- [ ] Recording sounds from a microphone
- [ ] Sound compression settings and a 40 KB limit per sound
- [ ] Rotating and scrolling in the pixel editor (flipping is done)

### Housekeeping (optional)

- [x] README (`README.md`)
- [x] CI (`../.github/workflows/robowar-rs.yml`): on Linux, `cargo fmt --check`, `cargo clippy --all-targets -D warnings`, `cargo test` and a build without sound; on macOS, `cargo test`
- [ ] A macOS app bundle, so RoboWar starts without `cargo run`
- [x] Clippy warnings: the old `chunks_exact` one in `arena/robot.rs`, and two in `ui/tutorial.rs`. Clippy is clean with `-D warnings`

---

## P0: Bugs that block everything else

- [x] **Fix the opcode table in `arena/vm.rs`.** The Rust code invented opcodes that clash with the real RoboWar 5 ones in `S()` / `Inst2MagicNumber()` (`MainWindow.frm` around lines 2902–3480):
  - `MOD` is mapped to 20015; it should be **20115**.
  - 20153–20168 are mapped to made-up `Radar/Scan/Targets/Walls/Move/Turn/Shoot/Fire/ShieldUp/ShieldDown/Energy/Damage/GetX/GetY/GetDir/SetDir`. In VB they are `INTON 20153, INTOFF 20154, RTI 20155, SETINT 20156, SETPARAM 20157, (20158 unused), DROPALL 20159, FLUSHINT 20160, MAX 20161, MIN 20162, ARCCOS 20163, ARCSIN 20164`. Delete the invented instructions.
  - Missing entirely: the whole register range **20300–20366** (`A'`–`Z'`, `FIRE'`, `ENERGY'`, `SHIELD'`, `RANGE'`, `AIM'`, `SPEEDX'`/`SPEEDY'`, `DAMAGE'`, `RANDOM'`, `MISSILE'`, `NUKE'`, `COLLISION'`, `CHANNEL'`, `SIGNAL'`, `MOVEX'`/`MOVEY'`, `RADAR'`, `LOOK'`, `SCAN'`, `CHRONON'`, `HELLBORE'`, `DRONE'`, `MINE'`, `LASER'`, `ROBOTS'`, `FRIEND'`, `BULLET'`, `DOPPLER'`, `STUNNER'`, `TOP'`/`BOT'`/`LEFT'`/`RIGHT'`, `WALL'`, `TEAMMATES'`, `PROBE'`, `HISTORY'`, `ID'`, `KILLS'`), plus `insNEAREST` and `insMEGANUKE`.
  - Evidence: `Dialectix.RWR` begins `20142 20346 20109 4982 40 20343 20157 20140`, which is `DEBUG CHRONON' RECALL 4982 40 RADAR' SETPARAM IFG`. The current VM would run 20157 as "Move".
- [x] **Push every number literal.** Today only values 0–999 are pushed (`(0..1000).contains(&magic)`). Every value from −19999 to 19999 is a literal (label addresses are 0–4999).
- [x] **Fix the off-by-one in jumps.** `execute()` increments `ip` after a jump, so every branch lands one instruction late. VB sets `RobotInstPos = target - 1` before its increment.
- [x] **Fix `.rwr` loading (`arena/robot.rs`).**
  - VB `Get #f, pos` is **1-based**. The machine-code pointer is at byte **111** (VB position 112), not 112. The pointer value is also a 1-based position, so seek to `value - 1`. (Checked with `Dialectix.RWR`: reading byte 112 gives 3221225662; byte 111 gives 48846.)
  - Offset 116 (`Crec`) holds the **start of the RoboTalk source text**, not a code size. Read instructions until `END` (20110), up to 5000, as `RefreshCode` does at `MainWindow.frm:8469–8476`.
  - Load the source text (from `Crec`) so robots can be opened in the Drafting Board.
  - Read the icon-flag bytes (22–26) and the icon block (`iconrec = 72`, `RecIconStart`, `IconZeroExists`).
  - `save_robot_file` copies the same wrong offsets. Rewrite it to match the VB writer (`MainWindow.frm:9992–9993` and the surrounding code).
- [x] **Match file extensions case-insensitively.** All 13 sample robots are `.RWR`, but `load_sample_robots` only accepts `rwr`, so it loads nothing.
- [x] **Add a per-chronon instruction budget.** `Arena::step` calls `vm.execute()`, which runs until `END`. Any looping robot (that is, all of them) hangs the UI. Run `processor speed` instructions per chronon (5/10/15/30/50), stopping early on `SYNC`. Keep the VM state between chronons.

## P1: RoboTalk VM, made correct (§1, §3, §4)

### Semantics of the existing ops
- [x] Number range ±19999 on every arithmetic result; going out of range is the *Number out of bounds* error (`BuggyNumberOutofBounds`). VB checks only `+`, `-` and `*`; the VM matches that
- [x] `AND`/`OR`/`XOR`/`NOT` must be **logical** (0/1), not bitwise
- [x] `ROLL`: `1 2 3 4 5 2 ROLL` → `1 2 5 3 4` (moves the top element down n places; the current code does the opposite)
- [x] `CALL`/`IF`/`IFE` push the return address **onto the data stack**. Remove `call_stack`; `RETURN` is the same as `JUMP` (20104)
- [x] `IF`: conditional call; `IFE`: if/else call (3 operands); `IFG`: conditional goto on **non-zero** (not `> 0`); `IFEG`: if/else goto (3 operands)
- [x] `SIN`/`COS`: `angle hyp` → `hyp*f(angle°)`, truncated; `TAN` clipped to ±19999; `ARCTAN`: `x y` → compass degrees 0–359; add `ARCSIN`/`ARCCOS` (`MainWindow.frm` notes "Fix rounds exactly like Mac RoboWar")
- [x] `DIST`: 2 operands (x, y), not 4
- [x] `SQRT` of a negative number is an error (`BuggySquare`)
- [x] `DROP` on an empty stack is an underflow error
- [x] `PRINT` leaves the value on the stack (it currently pops it)
- [x] `VSTORE`/`VRECALL`: a 101-entry vector (0–100); out-of-range reads give 0
- [x] `SYNC` ends the robot's turn for this chronon
- [x] `DEBUG`: breakpoint plus `SYNC`, only while the robot is being debugged
- [x] Add `MAX`, `MIN`, `DROPALL`, `NOP`, `BEEP` (a real system beep, not sound 0), `FLUSHINT`, `INTON`, `INTOFF`, `RTI`
- [x] Add `SETINT` and `SETPARAM` (see Interrupts below)
- [x] A runtime error kills the robot as **buggy** and records an error message with the robot, chronon and instruction position (`ShowErrorMessage`, `MainWindow.frm:12906`). Reaching `END` is one of these errors ("End of code reached"), as in VB

### Registers (all of §4)
- [x] Replace `variables: HashMap<i32,i32>` with a typed register file. `STORE`/`RECALL` dispatch on the register opcode. A–Z live in the VM; every other register goes through the `RobotIo` trait (`arena/registers.rs`), which the engine implements
- [x] Read-only registers raise `BuggyStore` when written to; write-only ones raise `BuggyRecall` when read (the lists match VB's `STORE`/`RECALL` cases)
- [x] A–Z user variables
- [x] Movement: `SPEEDX`/`SPEEDY` (±20, 2 energy per unit of change), `MOVEX`/`MOVEY` (2 energy per pixel, clamped to the arena; no move after firing unless Move and Shoot is allowed), `X`, `Y`
- [x] Turret: `AIM`, `LOOK`, `SCAN` (wrapped into 0–359 with VB's quirk that −360 gives 360). The RANGE/RADAR interrupts they trigger mid-chronon are under Interrupts
- [x] Sensors: `WALL`, `COLLISION`, `FRIEND`
- [x] Sensors (`arena/sensors.rs`, VB's arithmetic): `RANGE` (within √91 px of AIM+LOOK; dead robots and teammates read 0), `RADAR` (shots within 20° of AIM+SCAN, lasers excluded), `DOPPLER` (0 for stunned, colliding or drained targets), `NEAREST` (bearing minus AIM; processor above 10 is `BuggyNearest`)
- [x] Status kept by the robot: `ENERGY`, `DAMAGE`, `SHIELD` (1 energy per point, refunded when lowered up to max energy, cap 150, negative ignored), `CHRONON`, `ID`, `KILLS`
- [x] Status that needs the arena: `RANDOM` (`Round(360 * Rnd)`, so 0–360), `ROBOTS`, `TEAMMATES`
- [x] Weapons written through registers: `FIRE`, `BULLET`, `MISSILE`, `NUKE`, `HELLBORE`, `STUNNER`, `MINE`, `LASER`, `DRONE`, `MEGANUKE`. Firing sets `Registers::fired`; after MOVEX/MOVEY (without Move and Shoot) the energy is still paid but nothing is fired
- [x] Team: `CHANNEL` (1–10, otherwise `BuggyChannel`)
- [x] Team: `SIGNAL` (per team, per channel, cleared each battle; robots without a team read 0 and can't send; storing queues SIGNAL for teammates whose SIGNAL parameter is the sender's channel)
- [x] `PROBE` plus its probe selector (DAMAGE, ENERGY, SHIELD, ID, TEAMMATES, AIM, LOOK, SCAN); no probe hardware is `BuggyProbes`
- [x] `HISTORY` read/write through `history_param` (31–50 user-writable, out-of-range index crashes like VB)
- [x] `HISTORY`: the selector set by SETPARAM
- [x] `HISTORY` kept across battles (1–30 written by scoring: battles, kills, points, survivors, teammates, damage left, chronons); a repeat runs against HISTORY as the original battle started, keeps its 31–50 writes and scores nothing
- [x] `TOP`/`BOT`/`LEFT`/`RIGHT` (interrupt-only: neither STORE nor RECALL accepts them)

### Interrupts (§6)
- [x] Interrupt handlers and parameters (`arena/interrupts.rs`) for COLLISION, WALL, DAMAGE (starts at the damage rating), SHIELD (25), TOP (20), BOTTOM (280), LEFT (20), RIGHT (280), RADAR (600), RANGE (600), TEAMMATES (5), ROBOTS (6), SIGNAL (0), CHRONON (0)
- [x] `SETINT` (handler −1..4999, otherwise `BuggyDestination`; non-interrupt register is `BuggySetint`) and `SETPARAM` (WALL/COLLISION and non-interrupt registers are `BuggySetparam`; DAMAGE is capped at current damage; HISTORY and PROBE choose their entry)
- [x] Queue order as in VB: TOP, BOTTOM, LEFT, RIGHT, SHIELD, DAMAGE, WALL, COLLISION are pushed in that order onto a LIFO, so COLLISION runs first and TOP last (the tutorial lists TOP before BOTTOM). RANGE, RADAR and CHRONON are not queued; they are checked (RADAR, then RANGE, then CHRONON) only when nothing is queued
- [x] Entering a handler disables interrupts and pushes the return address; `RTI` goes to the next queued interrupt if there is one
- [x] RANGE and RADAR also fire mid-chronon after a STORE to AIM (both), SCAN (RADAR) or LOOK (RANGE)
- [x] Edge triggers: TOP/BOTTOM/LEFT/RIGHT on crossing the line during the last move; SHIELD on dropping below the threshold (not if already below when installed); WALL and COLLISION on entry; DAMAGE on each new hit below the threshold. CHRONON fires every chronon once its parameter is reached, while interrupts are on
- [x] A handler of −1 disables the interrupt and pulls it from the queue — only if it is next to run, as in VB
- [x] Engine side: `in_wall` and `in_collision`; ROBOTS and TEAMMATES queued when robots die; stunned robots and robots with energy below 1 skip interrupts and instructions
- [x] Engine side: `radar_distance` and `range_distance` (VB's interrupt variant of RANGE, which also sees distance 0)
- [x] Engine side: SIGNAL queued when a teammate stores SIGNAL on the watched channel

## P2: Battle engine (§1, §5)

- [x] Robot state: position, speed, aim (starts at 90), look, scan, energy, damage, shield, stasis, team, kills, alive/death cause, all in `Registers` plus `RobotState` (the `Direction` enum and placeholder shot code are gone)
- [x] Random start placement (`PlaceRobot`/`MasterPlace2..6`: 15–285 per axis, more than 40 apart), any number of robots in the engine (the main window still caps at 4; see P4)
- [x] Each chronon, in VB's order: upkeep per robot (shield decay, regeneration, movement, collisions, walls), interrupts and VM budgets (alternating 1..N / N..1 between battles), stun countdown, shot pass, deaths, end of battle
- [x] Energy regenerates +2 per chronon up to max; negative energy freezes the robot; optional death below −200 (overloading)
- [x] Shield decay: ½ per chronon at or below max shield, 2 per chronon above it; cap 150
- [x] Wall contact damage (x or y outside 10–290: 5 points, shield first, pushed back inside); robot-to-robot collisions (distance² ≤ 400) do 1 point to both once per chronon and undo the move (no kill credit)
- [x] No firing in a chronon that used MOVEX/MOVEY, and no moving after firing (toggleable: Disallow Move and Shoot); the energy is still spent
- [x] Weapon energy is capped at max energy (bullets, missiles, stunners, drones); lasers cap at current energy; hellbores, nukes and mines are not capped
- [x] Weapons (`arena/shots.rs`, constants from `Combat()`): bullets (speed 12; rubber ½×, normal 1×, explosive: goes off 4 chronons after hitting, 2× within 45 px), missiles (speed 5, 2×), TacNukes (2× within 60 px after 10 chronons), hellbores (speed = energy, 4–20, zero the target's shield), stunners (speed 14, 1 chronon of stun per 4 energy), mines (arm after 10 chronons, 2×(energy−5)). As in VB, a hit lands a chronon later and shows on RADAR meanwhile; bullets and stunners also hit robots they jump over
- [x] VB-only weapons: lasers (`energy \ 5` to the ranged robot, landing next chronon), drones (chase the ranged robot for 100 chronons; shot down by bullets, missiles and hellbores within ~7 px, and by blasts), MegaNuke (1.5× within 60 px after 20 chronons). The turret tip (`TurretX2`) is tracked for where a laser hit shows on RADAR
- [x] Using a weapon without the matching hardware is an error ("Missiles not enabled.", ...; NUKE and MEGANUKE both need TacNukes)
- [x] Shields absorb damage before it reaches the damage rating (shots, blasts, walls and collisions)
- [x] Kill credit at death (`last_hitter`, not for wall/collision deaths, suicides or teammates); shots must set `last_hitter`
- [x] Scoring at the end of the battle (`arena/scoring.rs`): survival points for duels, free-for-alls, group rounds (3-2-1 with VB's tie handling) and teams (10 for a surviving leader in six-robot teams; an overload costs the team, and as in VB the next team too), plus kills, less kills taken back by Standard or Mac 4.5.2 rules. Mac scoring also ends the battle 1–2 chronons sooner after a bug or overload death. Totals in `RobotState::score`; `Arena::reset_history` clears them
- [x] Preferences (scoring system, chronon limit, Disallow Move and Shoot, Allow < −200 Energy) applied to `Arena` with VB's inverted flags (`Arena::apply_preferences`); the main window loads them from `resources/` (`preferences.json`, else the bundled `MainPrefs.json`)
- [x] Death statuses: Dead, Buggy and Overloaded, each with a time
- [x] Battle end: 20 chronons after the last robot or team is left standing (VB's HowManyLeft rules, including the one-robot case); optional 1500-chronon limit
- [x] Deterministic RNG with a seed: VB6's own `Rnd` LCG (`arena/rng.rs`); `Arena::repeat` replays the same placement and RANDOM values

## P3: RoboTalk compiler (§2, §10)

- [x] Tokenizer and assembler (`arena/compiler.rs`, VB's `Compile` pipeline): text → `Vec<i16>` ending with `END`, cut to 5000 instructions with a warning. Every sample and tutorial robot whose source compiles gives exactly the code VB stored (22 robots; a test covers the bundled ones)
- [x] Labels: any token containing `:` defines one (up to 400) at the next instruction, counted after recalls are expanded; references are replaced label by label, so, as in VB, a label can shadow an instruction name
- [x] Unquoted variable or readable register → `VAR'` + `RECALL`
- [x] Negative literals; case-insensitive keywords; numbers as VB's `IsNumeric`/`CInt` read them (fractions round half to even, exponents, `&H`/`&O`); `{}` comments with VB's nesting rule, then `#` comments
- [x] Aliases: COSINE, SINE, TANGENT, STO, EOR, DEBUGGER, BOTTOM', RETURN, HELL' (VB has no DUPLICATE, so neither do we)
- [x] Compile errors with the token's byte span (unknown token, duplicate label, unbalanced braces, too many labels, number overflow), and the syntax check; `compile_unchecked` is VB's auto-compile, which stores unknown tokens as −32768. The Drafting Board selects the bad token
- [x] Count the instructions in a selection (`count_instructions`, VB's rules: recalls count 2; labels and ICONx/SNDx/BEEP/DEBUG don't count); Count Instructions button on the Drafting Board
- [x] Decompiler (`decompile_op`, VB's `S()`: numbers −19999..19999, opcode names, else `????`; `listing` numbers the lines). The bogus ASCII `decode_robot_code` and number-only `encode_robot_code` are gone: the Drafting Board shows the robot's source and compiles it

## P4: Arena UI (§8)

- [x] Draw the arena (300×300, scaled; `ui/arena_view.rs`): VB's shot visuals (missile lines, hellbore and hit dots, stunner crosses, growing blast rings, mine rings, laser beams), robots as numbered discs with a shield ring and the turret line/dot/none
- [x] Robot icons from the `.rwr` files in place of the discs (`icon.rs` decodes the `.ico` images; VB's `n#0`/`n#1`/`NoIcon#c` fallbacks; icon 0 beside each roster name). The engine tracks the icon shown (`arena/icon_state.rs`): ICON0–9, the automatic shield icon, one-chronon collision/block/hit flashes and the death icon, each behind the robot's flag
- [x] Animation loop at the chosen speed (Slowest 2, Slower 12, Slow 30, Normal 70 chronons/second; Fast; No Display and Ultra skip drawing), saved as VB's `battle_speed`
- [x] Roster of 6 (`roster.rs`, File menu): New (copies `Standard.RWR`), Load (`gtk::FileDialog`), Duplicate (shares the file and team), Save As (adds the copy), Close, Rename (renames the file, asks before replacing), Delete (asks, deletes the file). Robots added from the bundled samples are unsaved copies until Save As, so compiling never changes the bundled files
- [x] Each robot's energy and damage, or its death status; score; chronon counter; chronons per second
- [x] Battle/Halt (Halt pauses), Step, End Battle
- [x] Team assignment (None/1/2/3), locked during a battle
- [x] Repeat Battle (same seed and placement)
- [x] Reset History
- [x] Show History (History button, Cmd/Ctrl+Shift+H; VB's ^H)
- [x] Sound on/off (Options ▸ Sounds, saved). Auto No Sound needs nothing: VB had it commented out, and the fast speeds are always silent
- [x] Preference toggles: 1500-chronon limit, Disallow Move and Shoot, Allow < −200 Energy, Mac scoring; saved to the user config folder through `config::save_preferences`
- [x] Drag robots while debugging (VB's `Arena_MouseDown`/`MouseUp`): a robot within 10 pixels of the pointer can be picked up while the battle is halted part-way or held by the debugger, and follows the pointer (kept inside the arena, turret and all); the debugger then shows its new x and y. VB allowed dragging even while the battle ran; not here
- [x] Death animation: the last icon's quarters fly apart for 17 chronons from where the robot died (`DeathAnimation`)
- [x] Death sounds (the robot's own sound 0, else `Death.wav`)

## P5: Stations

### Hardware Store (§7)
- [x] The real discrete choices and costs (`arena/hardware.rs`, `ui/hardware.rs`): energy 40/60/100/150 (0–3), damage 30/60/100/150 (0–3), shield Zilch/25/50/100 (0–3), processor 5/10/15/30/50 (0–4), bullets rubber/normal/explosive (0–2), checkboxes for missiles, TacNukes, hellbores, stunners, mines, lasers, drones and probes (1 each). Drones are stored as 2 when the code never uses `DRONE'`, as in VB
- [x] `.rwr` stores the chosen values themselves (energy 150, processor 30, ...), not option indexes; checked against all 13 samples. Bullets or turret above 2 are reset to 1 with a message, as in VB's `Form_Activate`
- [x] Turret shape (line/dot/none)
- [x] Running point total plus class label (Little Leaguer 0–2, Mortal 3–9, Titan 10–23; "Australian Ruler" / "23 >" above the store's values, "?" between them)
- [x] Edit the **selected** robot (modal) and save the result to its `.rwr` and every copy in the roster (`SkrivHardware`). Cancel, Escape and the close button ask before dropping changes (VB saved on close)
- [x] VB's F-keys (`ui/stations.rs`): F1 Arena, F2 Drafting Board, F3 Hardware Store, F4 Icon Factory, F5 Recording Studio, from the main window and every station; leaving a station saves it, as VB did on unload. A View menu in the main window and the Drafting Board, as in VB

### Drafting Board (§10)
- [x] Compile the buffer into the robot (P3), with the code length shown and the bad token selected on an error
- [x] Count Instructions for the selection
- [x] Open the **selected** robot (click it in the roster), modal over the main window; a successful compile replaces the robot in the roster and rebuilds the arena
- [x] Save the compiled robot to its `.rwr` file, as VB does on compile, and refresh every copy of that file in the roster (`RefreshCode`)
- [x] Edit menu with VB's shortcuts: Undo/Redo, Cut, Copy, Paste, Select All; Find (⌘F), Find Next (⌘G), Replace and Replace All (find bar, case-insensitive and wrapping like VB's RichTextBox, `text_search.rs`); Find Instruction (⌘H) selects the token behind machine-code instruction n (`compiler::instruction_span`); Count Instructions (⌘I), Compile (⌘K), Close and Compile (⌘W)
- [x] Syntax colouring, font settings, auto-compile, print with line numbers
  (Options menu; closing the board saves the code and cursor, compiling if
  Auto Compile is on, as VB's `SkrivKoden` does)
- [x] Robot Settings menu: RoboTalk / C Robot, Recompile Lock toggle
  (C robots can't be compiled: VB used `roboc.dll`, whose source isn't
  available, so a C robot can only be switched back to RoboTalk)
- [x] Macros menu (load from `resources/macros/`) and Beginners menu
  (the generators ask for their numbers in one dialog with a live preview)

### Icon Factory (§11)
- [x] 10 icon slots (Standard, Shield, Death, Collision, Block, Hit, 6–9) read from and written to `.rwr`
- [x] Toggles for the automatic icons (and the turret shape, as in VB)
- [x] Cut / Copy / Paste / Clear, with multi-level Undo; Import (`.ico` or
  any picture) and Export (`.ico`). Pasted pictures become 32×32 24-bit
  icons, white edges see-through as in VB's `WriteIco`
- [x] A 32×32 pixel editor (the tutorial describes one; VB never had it): Edit Pixels… (⌘E, or double-click a slot) draws the selected icon at 14× with Pencil, Fill and Pick tools, a colour chooser and the 16 Windows colours, right button to erase, Undo, flips and Clear, and previews at 1× and 2×; OK puts it back in the slot, undoably
- [x] Wire it into the main window (the Icons button)

### Recording Studio (§12)
- [x] Recording Studio window (Sounds button): 10 slots (0 Death, 1 Collision, 2 Block, 3 Hit, 4–9 user) with Choose/Replace (`.wav`, checked playable), Play, Delete, and Export (new); shows each sound's length and size; Save writes the robot file and its duplicates, Cancel/Escape/close ask first
- [x] Engine hooks (`arena::sound`): weapon sounds (bullet, missile, hellbore, mine, laser, drone at most every 3 chronons), blasts, hit/block, collisions, walls, deaths, BEEP and SND0–9; a robot's own sounds 0–3 replace the stock ones as in VB
- [x] Playback through `rodio` (`audio` feature, on by default; WAV only): each sound cuts off the last, as `sndPlaySound` did; Options ▸ Sounds turns it off; Fast, No Display and Ultra are silent, as in VB
- [x] F1–F5 window switching (see the Hardware Store)

## P6: Debugger (§13)

The engine's chronon can stop before any instruction of the debugged robot
and carry on from there (`Arena::advance`); a test steps whole battles this
way and checks they end exactly as if run straight through.

- [x] Wire `ui/debugger.rs` to the **live** arena (Debug ▸ Debug Selected Robot, ⌘B)
- [x] Choose which robot to debug; battle starts paused
- [x] Code with the current instruction (the robot's source when it matches its code, else a listing), the stack, registers, sensor readings and interrupt state
- [x] Step, Chronon, Go, Stop Debugging, Terminate; Pause and the S/C/G/P keys (VB lacked these)
- [x] Break on the `DEBUG` instruction; show the crashing instruction
- [x] Deactivate the "DEBUG" instruction toggle (Debug menu; on by default, not saved): when off, a `DEBUG` instruction outside tournaments starts the debugger on that robot
- [x] Pause inside the debugged robot's own turn, as VB does (it keeps its place in the 1..N / N..1 order)
- [x] Repeat and Debug Before Crash (⌘⇧B: replay to chronon N, suggesting the one before the first crash)
- [x] Tournaments ignore `DEBUG`

## P7: History, tournaments, testing (§4 History, §9)

- [x] History registers 1–11 updated at the end of each battle; 31–50 persist; scores and history reset when the roster changes (VB: loading a robot), kept when a station only edits a robot
- [x] History window (`ui/history_window.rs`): battles fought, chronons in the last and all battles, and each robot's icon, kills, survival points, totals and total score, as in VB
- [x] Tournament runner (`tournament.rs`, `ui/tournament.rs`; Tournament button): duels and group rounds of six, N times each, then the Winners' Circle for the top six of 7 or more; VB's score scaling and ranking; classes Mortal, Titan, Little League, Australian Rules and Custom; hardware point limit, Allow Drones/Lasers/Move and Shoot/−200 Energy, Mac scoring; rule checks with VB's allow-anyway question and fixes; Add Robots/Folder/Samples; results file (ask before overwriting, saved); progress window with Stop. Allow Nearest is left out: VB's did nothing
- [x] Tournament log (VB's Print Log, hidden in VB 5): "Save a Log of Every Battle" in the Tournament and Test Robot windows writes `<results name> - Log.txt` beside the results, in VB's layout: every battle, robot by robot, with its killer (a robot, Overloaded, Bugged or Collision/Suicide), death time, kill points and survival points
- [x] Team tournaments (the Team class): Add Folder finds each master by its `#!!Master\First Servant\Second Servant\` tag and its servants by name (one servant named: it plays twice, as in VB); masters have their own hardware limit (12) and servants theirs (9), with the same rule questions; every team fights every other n times, three robots a side on teams 1 and 2; results list teams by master, in VB's layout. VB kept only each team's last pairing; here every pairing counts
- [x] Test Robot harness (`robot_test.rs`, `ui/test_robot.rs`; Test Robot button, starting with the selected robot): one robot duels each chosen opponent, then fights group rounds with five drawn at random; or a team (chosen by its master) fights each opposing team. VB's win record, group scaling and placing, results file and Results window; Move and Shoot and Mac scoring; ask before overwriting (saved). VB dropped the last group round's scores; every round counts here
- [x] Tournament Results window with real data and Save As
- [x] Tournament and Results windows in the main window
- [x] Test Robot window in the main window

## P8: Other

- [x] ~~Legacy `.RWR` format converter (`Convert`, `Inst2MagicNumber`)~~: not needed. None of the robots in the repo use the old text format (`<Code>`, `<Hardware>`, `<Machinecode>`, with `#n.ico`/`#n.WAV` files beside it); build it if an old robot turns up, to test against a real file
- [x] Verify the `.cfg` byte offsets in `config/mod.rs` against `MainWindow.frm`: the positions were right, but were read 0-based (VB's are 1-based), and the three `Integer` fields (3250, 3500, 9000) were read as 4 bytes. Fixed, tested against VB's layout, and `resources/MainPrefs.json` regenerated from RoboWar 5's `MainPrefs.cfg` (it had a speed constant of 5.8e-39 and battle speed 0)
- [x] Remove dead UI scaffolding: `file_dialog.rs` and `creating_log.rs` (VB's log progress window) were unused; every file chooser is `gtk::FileDialog`. The crate builds without warnings now
- [x] ~~Passwords~~: dropped. VB's Set Password only said it didn't work yet, and passwords were gone from the last Mac version

## Testing

Use the RoboWar 5 Theory page (<https://robowar.sourceforge.net/RoboWar5/Theory/theory.html>) as the source for test robots, and for improving them later.


- [x] VM unit tests for every operator, using the examples in Appendix E (for example `1 2 3 4 5 2 ROLL` → `1 2 5 3 4`, `-5 0 ARCTAN` → 270, `30 100 SIN` → 50, `-69 360 MOD` → −69)
- [x] Loader test: load every file in `resources/robots/`, check that each instruction stream ends in `END`, and check that every opcode decodes
- [x] Compiler round-trip: compile each sample robot's embedded source and compare the result with its stored machine code
- [x] Engine golden tests (`tests/golden.rs`, robots in `tests/robots/`): the Theory page's 14 sample robots, the 14 tutorial robots and the bundled samples. Every robot loads, compiles to its stored code and never crashes; strategies behave as the Theory page describes (the gun turret never moves, the defensive turret dodges only when shot at, wall huggers keep to the walls, corner robots to the corners, the wanderer wanders; UpDown and Nearest Wall move as the tutorial says); and fixed-seed duels and melees end as recorded (this engine's outcomes: VB can't be run to compare)
