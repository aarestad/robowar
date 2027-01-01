# robowar-rs

A port of RoboWar 5 to Rust and GTK 4. RoboWar is a game where you program robots in a stack language, RoboTalk, and watch them fight in a 300 × 300 arena.

The port follows the Visual Basic 6 source of RoboWar 5 (in `../original source/`). It reads and writes RoboWar 5's `.RWR` robot files, so old robots load and run unchanged.

## What's in it

- **Arena:** battles of up to six robots, with teams, sounds, the death animation, History, and Repeat Battle.
- **Stations** for each robot, switched with F1–F5:
  - Drafting Board, for writing RoboTalk, with Find, macros and the Beginners menu
  - Hardware Store
  - Icon Factory, with a pixel editor
  - Recording Studio
- **Debugger:** step through a robot an instruction or a chronon at a time, watch its registers, and drag robots around while paused.
- **Tournaments:** ordinary and team tournaments, the Test Robot harness, results files, and an optional log of every battle.

`TODO.md` lists what has been done, how it differs from RoboWar 5, and the few optional items left.

## Building and running

You need a Rust toolchain that supports the 2024 edition (Rust 1.88 or later) and GTK 4.12 or later.

**macOS** (with Homebrew):

```sh
brew install gtk4 pkg-config
```

**Debian or Ubuntu:**

```sh
sudo apt install libgtk-4-dev libasound2-dev pkg-config
```

(`libasound2-dev` is for sound; see below.)

Then, from this folder:

```sh
cargo run --release
```

The app looks for its `resources/` folder next to the executable first, and otherwise uses the one in this source tree.

### Sound

Sound is on by default, through `rodio`. To build without it:

```sh
cargo run --release --no-default-features
```

Sound can also be turned off in the app, under Options ▸ Sounds.

## Preferences

Your preferences are saved as `preferences.json` in the app's config folder:

- **macOS:** `~/Library/Application Support/RoboWar/`
- **Linux:** `~/.config/robowar/`

Until you change anything, the bundled `resources/MainPrefs.json` is used. It was converted from RoboWar 5's own `MainPrefs.cfg`, except that new installs start at Normal speed.

To convert an old RoboWar 5 preferences file yourself:

```sh
cargo run -- convert-cfg path/to/MainPrefs.cfg [output.json]
```

## Robots

The bundled sample robots are in `resources/robots/`. Use File ▸ Load Robot… (⌘O) or the Add button to put one in the arena, or Add Samples in the Tournament and Test Robot windows.

## Tests

```sh
cargo test
```

This runs:

- unit tests for the VM, compiler, engine, loaders, tournaments and editors
- the golden tests in `tests/golden.rs`

The golden tests fight the RoboWar 5 Theory page's sample robots, the tutorial's robots and the bundled samples. They check that each strategy behaves as described, and that fixed-seed battles end as recorded. `tests/robots/README.md` says where those robots come from.

Before committing, also run:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

CI (`../.github/workflows/robowar-rs.yml`) runs all three on Linux for every push to master and every pull request that touches `robowar-rs/`. It also builds without sound, and runs the tests on macOS.

## Layout

| Path | What it holds |
|---|---|
| `src/arena/` | The RoboTalk VM, compiler, battle engine and `.RWR` loader |
| `src/ui/` | The GTK windows |
| `src/tournament.rs`, `src/robot_test.rs` | Tournaments and the Test Robot harness |
| `src/config/` | Preferences, and the `.cfg` converter |
| `resources/` | Sample robots, stock sounds and icons, macros, default preferences |
| `tests/` | Golden tests and their robots |

## Licence

GPL-3.0, as set in `Cargo.toml`. RoboWar 5 was written by Kevin Hertzberg; see the top-level `README.md`.
