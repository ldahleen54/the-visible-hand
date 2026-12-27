# Game design

The rules of The Visible Hand as the code has them today. Test results are in [EXPERIMENTS.md](EXPERIMENTS.md), and every number is in [`src/config.rs`](src/config.rs).

[Time](#time) · [People](#people) · [Decisions](#decisions) · [Land](#land) · [Goods](#goods) · [Buildings](#buildings) · [Money](#money) · [Stores](#stores) · [Contracts](#contracts) · [Children](#children) · [Death](#death) · [Player](#player) · [Elections](#elections) · [Code](#code)

## Time

The world moves in steps. A year is 100 steps, so a step is about 4 days.

| Event | Steps | Years |
|---|---|---|
| Wheat, flax or a tree grows | 400 | 4 |
| One loaf feeds a person | 300 | 3 |
| Childhood | 1,600 | 16 |
| A life | 6,000 to 10,000 | 60 to 100 |

The default world has 128 × 96 tiles, 160 founders and room for 20,000 people. The limit protects the CPU. The stats count every birth it blocks.

## People

A person walks one tile per step and holds one thing, or ten with a basket. Hunger starts at 1,000 and drops by 1 per step. A person dies at 0, and a loaf restores 300. Clothes slow hunger by a third.

Everyone has five traits between 0 and 1. A child gets its parent's traits with a change of up to 0.1.

| Trait | Effect |
|---|---|
| Discipline | Chance to take the first option on the list: 55% to 95% |
| Greed | Asks up to 50% more, pays lower wages, runs a store with a wider margin |
| Caution | Counts as hungry between 30% and 60% of full, keeps 1 to 4 loaves in reserve |
| Ambition | Farms up to a quarter more or less land |
| Family | Wants 0 to 3 children, feeds hungry relatives more often |

## Decisions

A person with nothing to do lists every option that is possible now, in order. Discipline is the chance to take each option. If they pass, they look at the next one. They finish what they start, as long as it stays possible.

| Place | Options |
|---|---|
| Always first | Eat, get food within reach, feed a young child or a hungry relative, deliver an employer's wheat, pay rent, buy food when hungry |
| Ranked by the player | The 21 priorities below |
| Always last | Wander |

A starving person (hunger below 150) who holds food always eats.

The priorities in their default order:

| # | Priority | Choice |
|---|---|---|
| 1 | Cure meat | Salt raw meat before it rots |
| 2 | Harvest | Bring in ripe crops and grown trees |
| 3 | Store or sell surplus | Family storage, the family store, or the best buyer |
| 4 | Put up buildings | A granary, workshop, shed or mine that earns more than a field |
| 5 | Bake | Wheat or meat in hand, from storage, or bought |
| 6 | Craft | Baskets, tools and clothes |
| 7 | Open a store | When the family's business at stores would pay for it |
| 8 | Trade between stores | Buy at one store, sell at another |
| 9 | Clear unused buildings | Turn them back into fields |
| 10 | Plant | Wheat, flax, trees or animals, by price |
| 11 | Mine | Iron or salt |
| 12 | Get land | Claim free land, else rent or buy |
| 13 | Look for a job | Adults with nothing to farm |
| 14 | Manage land, hire, lend | Offer spare land, post jobs, offer loans |
| 15 | Get a basket | From the family, else bought |
| 16 | Get tools | An axe or hoe they would use |
| 17 | Stock up on bread | Up to their reserve |
| 18 | Have children | See [Children](#children) |
| 19 | Chores | Carry materials to the workshop, tidy up |
| 20 | Get salt | For curing meat |
| 21 | Get clothes | When a set costs less than the bread it saves |

## Land

- **Claiming:** a person who farms a free tile owns it.
- **Amount:** a person wants as many fields as they can work in half their time. That is about 4 by hand, and about 12 with a hoe and a basket.
- **Unused land:** a tile with nothing on it for 5 years is free again. Crops, buildings and tenants count as use.
- **Distance:** a plot is worth less to a buyer the farther it is from their other land. Owners sell idle plots that are more than 10 tiles away from it.
- **Harvest:** a farmer takes what fits in their hands or on the tile. The rest waits in the field, where it can rot.
- **Planting:** the choice between wheat, flax, trees and animals follows the farmer's own price estimates, with up to 25% noise.

## Goods

| Good | Source | Keeps for |
|---|---|---|
| Wheat | A field, 2 per harvest | 27 years |
| Bread | 1 wheat, baked | 9 years |
| Raw meat | A pasture, 2 per cycle for 2 wheat of feed. Becomes food at a bakery | 6 years |
| Cured meat | 1 raw meat and 1 salt | 60 years |
| Fertilizer | A pasture, 3 per cycle. Wheat ripens in half the time | 27 years |
| Wood | A tree, 1 each | Forever |
| Flax | A field, 4 per harvest | Forever |
| Clothes | 1 flax, woven | 10 years of wear |
| Basket | 10 wood | Forever |
| Iron, salt | A mine. 3% of tiles have iron, 2% have salt | Forever |
| Axe, hoe | 2 iron and 2 wood. Each use has a 2% chance to break it | Until it breaks |

| Work | By hand | With the tool |
|---|---|---|
| Cut a tree | 40 steps | 8 steps, axe |
| Prepare a field | 30 steps | 6 steps, hoe |
| Dig one iron or salt | 30 steps | |
| Bake one meal | 10 steps | |
| Make a basket, a tool or clothes | 50 steps | |

## Buildings

A building takes one tile. A family puts one up when it expects more from it per crop cycle than from a field, including the wood spread over 40 years. The estimate comes from what the family has seen lately, such as wheat that rotted or goods nobody sold.

| Building | Cost | Purpose | Cleared after |
|---|---|---|---|
| Bakery | Free | Turns wheat and raw meat into food | 20 years unused |
| Workshop | Free | Makes baskets, tools and clothes | When nothing is left to make |
| Mine | Free, on a deposit | Gives iron or salt | 30 years unused |
| Store | Free, and coins worth 20 loaves | Buys and sells goods | 30 years without a customer |
| Granary | 10 wood | Holds wheat, which rots 5 times more slowly there | 20 years unused |
| Shed | 100 wood | Holds 100 units, or more in baskets | 20 years without wood, or when empty and not needed |

A hungry family with wheat sets up a bakery without this comparison.

## Money

- **Supply:** each founder starts with 2,500 coins. Without fiat money the total stays the same, and the tests check it.
- **Prices:** every person has their own estimate for every good. A trade moves it toward the price paid. A store that asks too much or bids too little moves it by a tenth of the gap.
- **Sellers** learn from the price without their own markup.
- **Fiat money:** the town mints 2% more coins each year and hands them to the poorest 10%. A world that starts with it gives each founder 10 coins.
- **Price index:** this year's goods at this year's prices, compared with the same goods at their first year's prices. Real trade is trade in coins divided by the index.

## Stores

All goods are traded at stores.

- **Margin:** 10% to 50% between the buying and the selling price, set by the owner's greed.
- **Shelves:** 100 places, 30 for any one good. The owner pays from their own coins.
- **Prices:** each unit a store buys lowers its owner's estimate by 2%, and each unit it sells raises it by 2%.
- **Traders:** when one store pays at least 15% more than another asks, a person may carry goods between them. Greed is the chance.
- **Wanted board:** a buyer who finds no seller posts what they would pay. Families count these offers when they think about opening a store.

## Contracts

| Contract | Terms | End |
|---|---|---|
| Job | An owner with 2 idle fields pays a wage per unit harvested. The harvest belongs to the owner | After 20 years, or when the employer can't pay |
| Loan | Only for buying land, at 5% to 30% interest. 5 payments, one every 8 years | 3 missed payments in a row are a default |
| Lease | 40 years, 5 payments. Off by default | The landlord decides about a renewal |

- **Default:** the lender takes coins, goods and land from the borrower's family at market prices until the debt is covered. The rest is forgiven. Nobody lends to that family again.
- **Rent credit:** every family starts at 0.5. A missed rent lowers it by 0.2, a paid one raises it by 0.02. Landlords check it.
- **New families** start with a clean record.

## Children

A person has a child alone. The parent has to be an adult and needs all of these:

- fewer children than they want, and none in the last 8 years
- enough food, stored or growing, for 16 years for both
- crops growing, or a job
- no starved family member in the last 10 years

A child can do everything an adult can. Until 16 it may farm its parent's land, and the parent feeds it first.

## Death

- **Estate:** debts first. Coins, food and land are split equally among the living children. Baskets and tools go to an heir who can hold them.
- **Without heirs** the land is free again and the coins stay on the ground as a pile.
- **Families:** each living child starts a new family with its own children. This keeps the map readable, because after 210,000 steps only 3 of 40 founders still had descendants.

## Player

The player ranks the priorities, buys unlocks and switches laws. The villagers do everything else, including all building.

A new town has farming, bread and stores. Every 10,000 coins of real trade earn 1 point at the end of the year.

| Unlock | Points | Law |
|---|---|---|
| Baskets | 10 | |
| Job contracts | 25 | ✓ |
| Land sales | 25 | ✓ |
| Sheds | 50 | |
| Renting | 50 | ✓ |
| Iron and tools | 100 | |
| Animals | 100 | |
| Loans | 100 | ✓ |
| Clothes | 100 | |
| Granaries | 200 | |
| Salt and curing | 200 | |
| Fiat money | 200 | ✓ |

A law can be switched off and on again after the unlock. Salt needs meat, which comes from Animals.

## Elections

The town votes every 5 years, and the game stops for it at any speed. The player stays with 25% of the votes on Easy, 40% on Medium and 50% on Hard.

Everybody votes except children in a living parent's care. The chance of a yes:

| Part | Points |
|---|---|
| Start | 50 |
| Fear of change | +10 |
| Family richer or poorer per head than 5 years ago | 15 to 30, up or down |
| Each death in the family, 2 at most | −20 |
| The town's mood, the same for everyone | −10 to +10 |

The result stays between 3% and 97%. Coins count at face value, so new money wins votes even while prices rise.

## Code

| File | Content |
|---|---|
| `src/sim.rs` | The simulation and its tests |
| `src/config.rs` | Every number, with its default |
| `src/game.rs` | Priorities, unlocks, laws and points |
| `src/vote.rs` | Elections |
| `src/rng.rs` | The seeded random generator |
| `src/bin/view.rs` | The window |
| `src/bin/headless.rs` | Runs without a window |

The simulation has its own random generator, and elections have another. A seed gives the same town with or without the window.
