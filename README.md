# The Visible Hand

A town economy that runs on its own, with farms, food that rots, stores that learn prices, families and inheritance. The people decide for themselves. You steer the town with laws, unlocks and priorities, and every five years it votes on whether to keep you.

![The town after 30,000 steps](docs/town.png)

It is written in Rust. The simulation runs without a window at full speed, and the same seed always replays the same world. The rules are in [DESIGN.md](DESIGN.md) and the test results in [EXPERIMENTS.md](EXPERIMENTS.md).

## Run it

```bash
cargo run --release --bin view        # play
cargo run --release --bin headless    # no window, prints stats as CSV
```

## Controls

| Key | Screen |
|---|---|
| **1** | Town: the map |
| **2** | Priorities: drag the rows into order |
| **3** | Laws: switch unlocked features on and off |
| **4** | Unlocks: spend the points earned from trade |
| **5** | Wanted: goods that people looked for and nobody sold |
| **6** | Charts: the town year by year |
| **7** | Items: type a name to see how much of it exists |

| Key | Time |
|---|---|
| **Space** | Pause |
| **N** | One step (about 4 days) while paused |
| **Up / Down** | Double or halve the speed |
| **R** | New game |

| Key | Map |
|---|---|
| **Click** | Inspect a person or a tile. Click again to go through a crowd |
| **Left / Right** | Previous or next quarter of the world |
| **Z** | The whole world at once |
| **Tab** | Next plot of the selected family |
| **F** | The richest family |
| **M** | The market |

On the Items screen, the letters and Space type a name.

## Map

| Mark | Meaning |
|---|---|
| Tinted land | Owned by a family, each with its own colour |
| Green or yellow square | Wheat, growing or ripe |
| Blue or straw-coloured square | Flax, growing or ripe |
| Green or brown triangle | A tree, growing or ready to cut |
| White blob | An animal farm |
| Blue shop front | A store |
| Orange oven | A bakery |
| Grey bench | A workshop |
| Brown hut, wheat-coloured hut | A shed, a granary |
| Dark pit with a rust or white dot | An iron or salt mine |
| Small rust or white mark in a corner | An iron or salt deposit without a mine |
| Large dot, small dot | An adult, a child |
| Gold dot | Coins left by someone without heirs |

## Options

Options go after `--`, for example `cargo run --release --bin view -- 1213076701020468999 --hard`.

| Option for `view` | Effect |
|---|---|
| A number | The seed. Without one, each launch draws a new seed and shows it |
| `--easy`, `--medium`, `--hard` | Skip the difficulty choice. The town keeps you with 25%, 40% or 50% of the votes |
| `--sandbox` | Everything unlocked from the start, no elections |
| `--cheats` | **P** adds 100 points |

<details>
<summary>Options for <code>headless</code></summary>

| Option | Effect |
|---|---|
| `--seed N`, `--steps N`, `--report N` | World, length of the run, steps between two rows of stats |
| `--width N`, `--height N`, `--npcs N`, `--cap N` | Size of the world, founders, most people allowed. The default is 128 × 96 tiles, 160 founders |
| `--yield N`, `--grow N`, `--chop N`, `--till N` | Wheat per harvest, steps to ripen, steps to cut a tree or prepare a field by hand |
| `--workshop-tiles N`, `--farm-share-pct N`, `--birth-memory N` | Tiles a family needs before it builds a workshop, share of time spent farming, steps a starvation holds off births |
| `--rent`, `--market`, `--fiat`, `--claim-near-land` | Switch on what is off by default |
| `--no-sales`, `--no-sheds`, `--no-animals`, `--no-jobs`, `--no-family-help`, `--no-loans`, `--no-stores`, `--no-tools`, `--no-baskets`, `--no-clothes`, `--no-salt`, `--no-granaries`, `--no-land-distance`, `--no-lapse` | Switch off a feature |
| `--waste-harvest`, `--no-weighing`, `--no-meat-trade`, `--old-births`, `--old-claims` | Bring back an older rule |
| `--game`, `--game-baskets`, `--game-clothes` | Start like a new game, with only farming, bread and stores, or with that unlock too |
| `--order-reverse`, `--order-seed N` | Flip or shuffle the priorities |

</details>

## Tests

```bash
cargo test --release
```

- The number of coins stays the same, except with fiat money
- The same seed replays the exact same run
- Price estimates stay close to real prices
- Estates split equally
- A starving person holding food always eats
- The population cap holds

## License

[MIT](LICENSE)
