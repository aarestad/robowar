# Robots for the engine golden tests (`tests/golden.rs`)

- `theory/`: the 14 sample robots for the RoboWar 5 "Theory of Robot Design"
  page, from `TheoryOfRobotDesignSamples.zip` on
  <https://robowar.sourceforge.net/RoboWar5/Theory/theory.html>, one robot for
  each strategy the page describes. Unchanged, except that `Colobonème.RWR`'s
  name is decoded from the archive's DOS code page. Most were shipped without
  their code compiled (just `END`), so the tests compile them from their
  source; B-ko is locked and runs on its stored code.
- `tutorial/`: the robots of RoboWar 5's tutorial, copied from
  `original source/Tutorial/files` and
  `original source/Tutorial/PartII/Tutorial/Robots`.
