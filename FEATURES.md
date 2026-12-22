# RoboWar Feature Checklist

Built from the RoboWar Tutorial (<https://corewar.co.uk/robowar/hansen/tutorial/Tutorial.html>, sections 1–12 and appendices A–H). It is checked against the RoboWar 5 VB6 reference implementation in `original source/`.

The checkboxes are for tracking the new implementation and start unchecked. The tag after each item gives its status in the VB reference:

- **VB ✅**: implemented in the VB source
- **VB ⚠️**: partly implemented, or works differently from the tutorial (details given)
- **VB ❌**: not implemented

Most of the VB engine is in `original source/MainWindow.frm`. The instruction table is in `S()` / `Inst2MagicNumber()` (around lines 2902–3480), and the interpreter is in `Combat()` (lines 3501–6565). `DONTSHOWBATTLE()` and `ULTRAMODE()` contain near-identical copies of the interpreter.

> Note: tutorial section 9 (`tut_09.html`) returns 404 online. A local copy of the tutorial is in `original source/Tutorial/`.

---

## 1. Core engine and VM

- [ ] Chronon-based simulation loop: each robot runs N instructions per chronon, then moves. VB ✅
- [ ] 300×300 arena; X: 0 is left, 300 is right; Y: 0 is top, 300 is bottom. VB ✅
- [ ] Up to 6 robots per battle, placed at random. VB ✅ (`MasterPlace2..6`, `PlaceRobot`)
- [ ] Battle ends when one robot or one team is left. VB ✅
- [ ] Stack of at most 100 entries. Overflow is an error. VB ✅ (`RobotStackPos > 99` gives `BuggyOverflow`)
- [ ] Stack underflow error. VB ✅ (`BuggyUnderflow`)
- [ ] Numbers range from −19999 to 19999. Going out of range is the "Number out of bounds" error. VB ✅ (`BuggyNumberOutofBounds`)
- [ ] Integer truncation in division and trig results. VB ✅
- [ ] An unquoted variable compiles to `VAR'` + `RECALL` (2 instructions). VB ✅
- [ ] A robot with a runtime error dies as "buggy", and the error is reported. VB ✅ (`ShowErrorMessage`, `RobotDead = "Buggy - Time: n"`)
- [ ] Negative energy freezes the robot (no instructions or actions) until energy is above 0 again. VB ✅
- [ ] Energy regenerates 2 per chronon, up to max energy. VB ✅
- [ ] Code size limit (the tutorial says about 32,000 characters of source). VB ⚠️ (jump targets are limited to 0–4999 instructions; no character limit found)

## 2. RoboTalk language and compiler

- [ ] RPN tokenizer (whitespace-separated tokens). VB ✅
- [ ] Label definitions (`name:`) and label references, which push the instruction address. VB ✅
- [ ] Negative number literals (`-3` with no space). VB ✅
- [ ] Quoted variables (`aim'`) and unquoted reads. VB ✅
- [ ] Compile errors (unknown label or operand) highlight the bad token in the editor. VB ✅ (`DraftingBoard.frm`)
- [ ] Instruction count of the selected text, including implicit RECALLs. VB ✅ (Drafting Board → Edit → *Count Instructions*)
- [ ] Case-insensitive keywords; aliases COS/COSINE, SIN/SINE, TAN/TANGENT, DUP/DUPLICATE, STO/STORE, XOR/EOR, DEBUG/DEBUGGER, BOT/BOTTOM. VB ⚠️ (the Drafting Board compiler maps COSINE, SINE, TANGENT, STO, EOR, DEBUGGER, BOTTOM and RETURN, around `DraftingBoard.frm:2849`; `DUPLICATE` is not accepted, only `DUP`)

## 3. Operators (Appendix E)

### Arithmetic

- [ ] `+` `-` `*` `/` VB ✅
- [ ] `MOD` (C-style sign: −69 mod 360 = −69) VB ✅
- [ ] `ABS` `CHS` VB ✅
- [ ] `MAX` `MIN` VB ✅
- [ ] `SQRT` (negative argument is an error, and the robot self-destructs) VB ✅ (`BuggySquare`)
- [ ] `DIST` (sqrt(x²+y²)) VB ✅

### Trigonometry

- [ ] `SIN` `COS` (angle, hypotenuse → hyp × f(angle), standard math orientation) VB ✅
- [ ] `TAN` (result clipped to ±19999) VB ✅
- [ ] `ARCSIN` `ARCCOS` (result in degrees) VB ✅
- [ ] `ARCTAN` (x y → compass degrees 0–359, 0 is up) VB ✅

### Comparison and logic

- [ ] `=` `!` `>` `<` VB ✅
- [ ] `AND` `OR` `XOR` `NOT` VB ✅

### Stack manipulation

- [ ] `DROP` `DROPALL` `DUP` `SWAP` VB ✅
- [ ] `ROLL` VB ✅

### Control flow

- [ ] `JUMP` / `RETURN` VB ✅ (same opcode)
- [ ] `CALL` (pushes return address) VB ✅
- [ ] `IF` (conditional call) VB ✅
- [ ] `IFE` (if/else call) VB ✅
- [ ] `IFG` (conditional goto) VB ✅
- [ ] `IFEG` (if/else goto) VB ✅
- [ ] `NOP` VB ✅
- [ ] `SYNC` (wait for end of chronon) VB ✅
- [ ] `END` VB ✅ (opcode 20110)

### Storage

- [ ] `STORE` / `STO` (storing to a read-only register is an error) VB ✅ (`BuggyStore`)
- [ ] `RECALL` VB ✅
- [ ] `VSTORE` / `VRECALL` (101-element vector, indices 0–100; out of range reads 0) VB ✅

### Interrupt control

- [ ] `INTON` `INTOFF` VB ✅
- [ ] `SETINT` (a handler of −1 disables the interrupt) VB ✅
- [ ] `SETPARAM` VB ✅
- [ ] `RTI` VB ✅
- [ ] `FLUSHINT` VB ✅

### Cosmetic and debugging

- [ ] `ICON0`–`ICON9` (ICON0 switches to icon 1 when shields are up; takes 0 chronons) VB ✅
- [ ] `SND0`–`SND9` (takes 0 chronons) VB ✅
- [ ] `BEEP` VB ✅
- [ ] `PRINT` (dialog box; takes 0 chronons) VB ✅
- [ ] `DEBUG` (acts as SYNC + breakpoint only while the robot is being debugged; otherwise free) VB ✅ (it can also be globally disabled: Preference → *Deactivate the "Debug" inst*)

## 4. Registers / operands (Appendix E)

### Position, movement and sensing

- [ ] `X` `Y` (read-only) VB ✅
- [ ] `SPEEDX` `SPEEDY` (range ±20; costs 2 energy per unit of change) VB ✅
- [ ] `MOVEX` `MOVEY` (2 energy per pixel; no firing in the same chronon) VB ✅
- [ ] `AIM` (compass degrees) VB ✅
- [ ] `LOOK` (RANGE offset from AIM) VB ✅
- [ ] `SCAN` (RADAR offset from AIM) VB ✅
- [ ] `RANGE` (distance to the nearest enemy along AIM+LOOK; teammates are invisible) VB ✅
- [ ] `RADAR` (nearest projectile in a 40° cone at AIM+SCAN) VB ✅
- [ ] `DOPPLER` (target speed perpendicular to aim) VB ✅
- [ ] `WALL` (touching the electrified wall) VB ✅
- [ ] `COLLISION` VB ✅
- [ ] `FRIEND` (the collision was with a teammate) VB ✅

### Status

- [ ] `ENERGY` (read-only) VB ✅
- [ ] `DAMAGE` (read-only) VB ✅
- [ ] `SHIELD` (read/write; 1 energy per point; refunded when lowered; hard cap 150) VB ✅
- [ ] `CHRONON` VB ✅
- [ ] `RANDOM` (0–359) VB ✅
- [ ] `ID` (unique robot ID) VB ✅
- [ ] `KILLS` VB ✅
- [ ] `ROBOTS` (living robots, including self) VB ✅
- [ ] `TEAMMATES` (living teammates, excluding self) VB ✅
- [ ] `A`–`Z` user variables (X and Y are registers) VB ✅

### Interrupt-only registers

- [ ] `TOP` `BOTTOM`/`BOT` `LEFT` `RIGHT` (read 0, write has no effect) VB ✅

### Team communication

- [ ] `CHANNEL` (1–10; out of range is an error) VB ✅ (`BuggyChannel`)
- [ ] `SIGNAL` (per-team, per-channel broadcast) VB ✅

### Probes

- [ ] `PROBE` (reads a register of the target along AIM; requires probe hardware) VB ✅
- [ ] Probe-able registers: DAMAGE (default), ENERGY, SHIELD, ID, TEAMMATES, AIM, LOOK, SCAN VB ✅

### History (between battles)

- [ ] `HISTORY` register, selected with `n HISTORY' SETPARAM` VB ✅
- [ ] 1: battles fought; 2/3: kills (last/all); 4/5: survival points (last/all); 6: timed out; 7/8: teammates alive (last/all); 9: damage at end; 10/11: chronons (last/all) VB ✅ (also offered as Drafting Board *History* macros)
- [ ] 12–30 reserved; 31–50 user-writable and persistent; 1–30 read-only VB ✅ (writes are only accepted when the index is 31 or higher)
- [ ] History is zeroed when robots are added or removed, and between tournament rounds VB ✅
- [ ] Arena → Reset History / Show History VB ✅ (`HistoryWindow.frm`)

## 5. Weapons and combat

- [ ] Weapons cannot be fired in the same chronon as a move (MOVEX/MOVEY) VB ✅ (it can be toggled: Preference → *Disallow Move and Shoot*; tournaments have *Allow Move and Shoot*)
- [ ] Weapon energy is capped at max energy. It may drive current energy negative. VB ✅
- [ ] **Bullets** (`FIRE`, speed 12): rubber (½ damage), normal (1×), explosive (36 px blast) VB ✅
- [ ] `BULLET` forces a normal bullet even when the robot has explosive bullets VB ✅
- [ ] **Missiles** (`MISSILE`, speed 5, 2× damage) VB ✅
- [ ] **TacNukes** (`NUKE`, grows to 50 px over 10 chronons, 2× damage in the radius) VB ✅
- [ ] **Hellbores** (`HELLBORE`, speed = energy (4–20), knocks shields to 0, no damage) VB ✅
- [ ] **Stunners** (`STUNNER`, speed 14; stasis for 1 chronon per 4 energy; shields don't decay in stasis) VB ✅
- [ ] **Mines** (`MINE`, arms after a delay, 2×(energy−5) damage) VB ✅
- [ ] Using a weapon without the matching hardware is an error VB ✅ (`BuggyMissiles`, `BuggyTacNukes`, `BuggyHellbores`, `BuggyStunners`, `BuggyMines`, `BuggyProbes`)
- [ ] Shields absorb damage first. The rest goes to damage. VB ✅
- [ ] Shield decay: ½ per chronon at or below max shield; 2 per chronon above max VB ✅ (1 every other chronon, or 2 per chronon)
- [ ] Collision: 1 damage per chronon to both robots while touching VB ✅
- [ ] Wall contact damage VB ✅
- [ ] Kill credit: none for self-kills, teammate kills or collision crushes VB ✅ (`KillPoints`; killer codes 254 = buggy, 255 = suicide/collision/wall)
- [ ] Death on damage ≤ 0; "deceased", "buggy" and "overloaded" statuses VB ✅ (`"Dead - Time:"`, `"Buggy - Time:"`, `"Overloaded - Time:"`)

## 6. Interrupts (Appendix F)

- [ ] Interrupt queue with fixed priority: COLLISION, WALL, DAMAGE, SHIELD, TOP, BOTTOM, LEFT, RIGHT, RADAR, RANGE, TEAMMATES, ROBOTS, SIGNAL, CHRONON VB ✅
- [ ] Entering a handler disables interrupts and pushes the return address. RTI re-enables them and pops the next queued interrupt. VB ✅
- [ ] RANGE, RADAR and CHRONON are never queued; they are skipped if a higher-priority interrupt fires; FLUSHINT does not affect them VB ✅
- [ ] RANGE and RADAR can also fire mid-chronon when AIM, LOOK or SCAN changes VB ✅
- [ ] COLLISION (0 to 1 transition; no parameter) VB ✅
- [ ] WALL (no parameter) VB ✅
- [ ] DAMAGE (threshold parameter, default 150) VB ✅
- [ ] SHIELD (crossing below a threshold, default 25) VB ✅
- [ ] TOP / BOTTOM / LEFT / RIGHT (fire once on crossing; defaults 20 / 280 / 20 / 280) VB ✅
- [ ] RADAR (max distance parameter, default 600) VB ✅
- [ ] RANGE (max distance parameter, default 600) VB ✅
- [ ] TEAMMATES (fires when the count drops below the parameter, default 5) VB ✅
- [ ] ROBOTS (fires when the count drops below the parameter, default 6) VB ✅
- [ ] SIGNAL (channel parameter, default 0) VB ✅
- [ ] CHRONON (fires every chronon from the parameter on, default 0) VB ✅
- [ ] SETINT on any other register is an error VB ✅ (`BuggySetint`)
- [ ] SETPARAM on any other register is an error VB ✅ (`BuggySetparam`)

## 7. Hardware Store (Appendix A)

- [ ] Point budget (standard 9 points) with a running total VB ✅ (`Hardware.frm`)
- [ ] Max energy: 40 / 60 / 100 / 150 (0–3 pts) VB ✅
- [ ] Max damage: 30 / 60 / 100 / 150 (0–3 pts) VB ✅
- [ ] Max shield: 0 / 25 / 50 / 100 (0–3 pts) VB ✅
- [ ] Processor speed: 5 / 10 / 15 / 30 / 50 (0–4 pts) VB ✅
- [ ] Bullets: rubber / normal / explosive (0–2 pts) VB ✅
- [ ] Optional weapons: missiles, TacNukes, hellbores, stunners, mines VB ✅
- [ ] Probes (1 pt) VB ✅
- [ ] Turret marker: line / dot / none VB ✅
- [ ] "No Negative Energy" checkbox for each robot VB ❌ (VB only has a global Preference: *Allow less than −200 Energy*, which kills robots that overload below −200)
- [ ] Classes by points: Little League (2), standard, Titan (21) VB ✅ (the Hardware Store shows the class: Little Leaguer / Mortal / Titan / Australian Rules)
- [ ] Arena-wide max hardware points setting VB ⚠️ (only in the Tournament dialog: *Allowed Hardware Points* / *No Hardware Points Limit*)

## 8. Arena station (Appendix A)

- [ ] Roster of up to 6 robots, with selection VB ✅
- [ ] File: New, Open/Load, Duplicate, Close VB ✅ (plus Save As, Rename and Delete)
- [ ] Battle button (Halt while running) VB ✅
- [ ] Per-robot energy and damage display, or death status VB ✅
- [ ] Survival + kill points display VB ✅
- [ ] Chronon counter and chronons-per-second display VB ✅
- [ ] Mortician: time and cause of death, with killer name VB ⚠️ (time and cause are shown; no killer name was found in the death text)
- [ ] Replay the previous battle with the same placement (History is still updated) VB ✅ (Arena → *Repeat Battle*, a menu toggle rather than Option-click)
- [ ] Team assignment: No Team / Team 1 / Team 2 / Team 3 VB ✅
- [ ] Teammates are invisible to RANGE VB ✅
- [ ] Sound on/off VB ✅ (Preference → *Sounds*, *Auto No Sound*)
- [ ] Display modes: full / statistics only / nothing VB ⚠️ (full, *No Display (Faster)* and *Ultra (Fastest)*; no separate "statistics only" mode)
- [ ] Speed: Fast (redraw every other chronon), Normal, Slow (30 cps), Slower (12 cps), Slowest (2 cps) VB ✅ (plus *Auto Redraw Fast* and *Set Game Speed*)
- [ ] Drag robots around the arena with the mouse VB ⚠️ (only while a robot is being debugged)
- [ ] Set Password; password-protected stations; scrambled storage VB ❌ (`Password_Click` shows "This feature doesn't work yet")

## 9. Tournament

- [ ] Multi-battle tournament runner VB ✅ (`Tournament.frm`, `InizTournament`)
- [ ] Scoring: survival points + kill points VB ✅ (`RewardPoints`, `KillPoints`; Standard and Mac 4.5.2 scoring)
- [ ] History reset between tournament rounds VB ✅
- [ ] Hardware point limit for each tournament VB ✅
- [ ] Team tournaments VB ✅ (`InizTeamTournament`)

## 10. Drafting Board (Appendix A)

- [ ] Text editor for robot code VB ✅
- [ ] Compile command VB ✅ (Compile / Compile and Close; optional Auto Compile)
- [ ] Program info: software length (lines, characters), code length (instructions), icon count VB ⚠️ (code length is shown; no line/character counts or icon count found)
- [ ] Password status and last-modified dates for each station VB ❌
- [ ] Edit: Undo, Cut, Copy, Paste, Clear, Find/Replace VB ⚠️ (Undo, Cut, Copy, Paste, Select All, Find, Find Next, Find Instruction; no Replace found)
- [ ] Navigate between stations (View menu) VB ✅ (F1–F5 shortcuts)

## 11. Icon Factory (Appendix A)

- [ ] 10 icons per robot (0 = standard, 1 = shields, 2–9 = user) VB ✅ (`ChooseIcon.frm`)
- [ ] Automatic icons for death, shield hit and unshielded hit VB ✅ (plus Collision; the slots are Standard / Shield / Death / Collision / Block / Hit)
- [ ] 32×32 pixel editor with pencil, scrolling, rotate and flip VB ❌ (icons can only be pasted, copied, cut and cleared; there is no drawing editor)
- [ ] Cut / Copy / Paste / Clear icons VB ✅

## 12. Recording Studio (Appendix A)

- [ ] 10 sounds per robot VB ✅ (`Sounds.frm`)
- [ ] Special sounds: 0 = death, 1 = collision, 2 = shield hit, 3 = robot hit VB ✅ (labelled Death / Collision / Block / Hit)
- [ ] Record from microphone VB ❌ (WAV files are chosen with a file dialog instead)
- [ ] Compression settings; 40 KB limit for each sound VB ❌
- [ ] Play / delete a sound VB ✅

## 13. Debugger (Appendix G)

- [ ] Choose a robot to debug (Use Debugger) VB ✅
- [ ] Shows the program, the top of the stack and register values VB ✅ (`PrintDebuggingInfo`, `PrintInts`)
- [ ] Battle starts paused when debugging VB ✅
- [ ] Controls: Go, Pause, Chronon, Step VB ⚠️ (`Debugger.frm` has Step, Chronon, Stop Debugging and Terminate; no explicit Pause button; re-pausing relies on the `DEBUG` instruction)
- [ ] Keyboard shortcuts G / P / C / S VB ❌ (none found)
- [ ] Pause on the `DEBUG` instruction VB ✅
- [ ] Show the crashing instruction VB ✅
- [ ] Debugged robot executes last each chronon (a documented side effect) VB ✅

## 14. Example robots (Appendix H)

Possible regression and acceptance tests for the new engine:

- [ ] Stationary Gun Turret, Wall Seeker, Wanderer, Wall Hugger (polling and interrupt versions)
- [ ] Corner Hopper, Shape-changer, Defensive Gun Turret (with probes), history-based strategy switcher, team pair (wanderer + wall-hugger)

---

## Appendix: VB features beyond the tutorial

These are in RoboWar 5 (VB) but not in the tutorial, which describes the Mac 4.x rules.

- [ ] `LASER` weapon and hardware option (opcode 20350; *Allow Lasers* tournament toggle)
- [ ] `DRONE` weapon and hardware option (opcode 20348; tracks a target, lives 100 chronons; *Allow Drones* tournament toggle)
- [ ] `NEAREST` register (`insNEAREST`; *Allow Nearest* tournament toggle; `BuggyNearest`)
- [ ] `MEGANUKE` (`insMEGANUKE`)
- [ ] Test Robot harness (`TestTourney.frm`): duels and group rounds against chosen opponents, results file
- [ ] Tournament classes: Mortal, Titan, Little League, Team, Australian Rules, Custom, Winners' Circle
- [ ] Tournament log output (`ProcessLog`)
- [ ] 1500-chronon limit toggle
- [ ] *Repeat and Debug before crash* (replay the battle and start the debugger at chronon N)
- [ ] Drafting Board Macros menu (aim loops, look routine, edge interrupts, doppler helpers, history setters, user macros from `Macros/`)
- [ ] Drafting Board *Beginners* menu (inserts code skeletons)
- [ ] Syntax colouring, font settings, printing with line numbers
- [ ] *Recompile Lock*; "RoboTalk Robot" / "C Robot" setting
- [ ] Old `.RWR` format converter (`Convert`, `Inst2MagicNumber`)
- [ ] Death animation (`DeathAnimation`)
- [ ] Screen resolution switching (`ChangeResolution.bas`)
