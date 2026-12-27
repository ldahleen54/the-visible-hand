# Experiments

Each version was tested with the same seeds, with and without the change. The rules as they are now are in [DESIGN.md](DESIGN.md).

[Method](#method) · [Baseline](#baseline) · [Renting](#renting) · [Jobs](#jobs) · [Bakeries](#bakeries) · [Loans](#loans) · [Stores](#stores) · [Tools](#tools) · [Market](#market) · [Land distance](#land-distance) · [Salt and granaries](#salt-and-granaries) · [Harvests and buildings](#harvests-and-buildings) · [Meat](#meat) · [Births and fiat money](#births-and-fiat-money) · [Elections](#elections) · [Unlocks](#unlocks) · [Failures](#failures)

## Method

- A run has 150,000 steps, which is 1,500 years. The figures cover the last 10,000 steps.
- Versions 1.1 to 1.8 used 3 to 6 fixed seeds. From 1.9 on, 12 seeds came from the operating system's random generator.
- Versions up to 1.13 used a world of 64 × 48 tiles with 40 founders. Version 1.14 used 128 × 96 tiles with 160 founders.
- Starvation is the share of all deaths. No rule was chosen to lower it.
- Seeds differ a lot. The same seed with and without a small change can differ by 23 points of starvation and 218 people. Smaller effects are noise.

## Baseline

Version 1, 100,000 steps, seeds 1 to 3:

- The land is full by about step 40,000, and the population settles between 900 and 1,300.
- Coin inequality (Gini) reaches 0.8 to 0.9 without any rule that asks for it.
- Food sinks to 1 coin and hundreds of thousands of units rot, while people starve. About 83% of those who starve own no land, and almost none have coins.

## Renting

Version 1.1. 1,001 leases ran at step 20,000. Tenants then missed more payments than they made (3,694 against 2,395 in seed 1). The town's median credit fell to 0 by step 25,000, nobody qualified for a lease, and renting was gone by step 40,000.

Version 1.2 starts every new family at a credit of 0.5. Renting then lasts all 150,000 steps, and it has no measurable effect on starvation.

## Jobs

Version 1.3, 3 seeds:

| | Jobs and family help | Jobs only | Family help only | Neither |
|---|---|---|---|---|
| Starvation | 19 / 21 / 20% | 36 / 29 / 31% | 36 / 38 / 36% | 49 / 47 / 51% |
| Population | 1,041 / 1,096 / 1,085 | 1,070 / 1,071 / 1,066 | 1,056 / 1,029 / 1,097 | 1,080 / 1,041 / 1,061 |
| Food price at the end | 126 / 82 / 97 | 131 / 82 / 120 | 38 / 17 / 4 | 20 / 4 / 31 |

Together they more than halve starvation. Wages put coins into poor hands, and food gets dearer because more people can buy it.

## Bakeries

Version 1.4, 3 seeds. People can no longer eat raw wheat:

| | Before | With bakeries | With bakeries, no jobs |
|---|---|---|---|
| Starvation | 19 / 21 / 20% | 21 / 18 / 24% | 40 / 37 / 40% |
| Population | 1,041 / 1,096 / 1,085 | 625 / 663 / 715 | 689 / 596 / 573 |

The town is about 40% smaller, because baking takes work and land. A quarter to a third of the wheat rots before it is baked.

## Loans

Versions 1.5 and 1.6, 3 seeds:

| | Land only, debts collected | No loans | Any purchase, debts written off |
|---|---|---|---|
| Starvation | 26 / 20 / 21% | 21 / 18 / 24% | 18 / 20 / 14% |
| Population | 743 / 715 / 609 | 625 / 663 / 715 | 694 / 650 / 649 |
| Lenders' return | +7 / +11 / +15% | | −57 / −58 / −56% |
| Coins held by the top 1% | 35 / 41 / 19% | 28 / 24 / 32% | 19 / 13 / 12% |

- Lending pays only through collection. About half of all loans default, and in seed 1 lenders recovered 3,616 of 3,627 defaults in full.
- Loans that lose money spread coins around. Loans that are collected put them back at the top.

## Stores

Version 1.7, 6 seeds:

| | Stores | No stores |
|---|---|---|
| Starvation, average | 36% | 24% |
| Population | 607 to 702 | 609 to 743 |
| Bread price at the end | 61 to 101 | 35 to 58 |
| Gini | 0.79 to 0.85 | 0.80 to 0.86 |

The owner's margin sits between the farmer and the eater, so bread costs about 60% more. Store owners hold 345 to 637 coins on average, everyone else 83 to 137.

## Tools

Version 1.8, the 4 seeds that survived every setup:

| | Instant work | Work, no tools | Work and tools |
|---|---|---|---|
| Starvation | 35% | 32% | 32% |
| Population | 663 | 647 | 606 |

Tools are used widely: 49 to 65% of trees are cut with an axe, and 58 to 70% of fields are prepared with a hoe. They don't lower starvation. The extra work matters in the founding years, when it killed 1 of 6 towns with tools and 2 of 6 without.

## Market

Version 1.9, 12 seeds. Without a central market, all trade goes through stores:

| | No market, animals | Market, animals | No market, no animals | Market, no animals |
|---|---|---|---|---|
| Towns that died out | 0 | 4 | 0 | 1 |
| Starvation | 49% | 32% | 44% | 31% |
| Population | 627 | 562 | 681 | 586 |
| Bread price, median | 208 | 99 | 57 | 79 |

Towns without a market are hungrier, larger and safer. In 5 of 12 seeds the bread price spiralled to 680 to 1,325 coins. A store cost 20 loaves to open, so dear bread kept competitors out.

## Land distance

Version 1.10, the 11 seeds that survived all setups:

| | Ignored | Weighed | Weighed, and claims near own land |
|---|---|---|---|
| Starvation, average | 44% | 42% | 46% |
| Population | 602 | 590 | 653 |
| Tiles that touch family land | 6% | 8% | 10% |
| Distance to the owner's nearest tile | 12.4 | 8.2 | 7.3 |

Plots move a third closer together, and nothing else changes. Inheritance and claims probably scatter land faster than sales can gather it.

## Salt and granaries

Version 1.11, the 10 seeds that survived all setups:

| | Both | Salt only | Granaries only | Neither |
|---|---|---|---|---|
| Starvation | 51% | 57% | 46% | 49% |
| Population | 500 | 623 | 423 | 580 |
| Granaries torn down per run | 9,900 | 0 | 9,900 | 0 |
| Wheat lost at harvest | 30% | 27% | 36% | 31% |

Granaries cost 80 to 160 people. Families built them by a rule of thumb, left them empty, tore them down and built the next one. In a test run, 81,355 of 84,560 lost units of wheat were thrown away at harvest because hands and tile were full. Storage can't save wheat that never reaches it.

## Harvests and buildings

Version 1.12, the 9 seeds that survived all setups. Harvests wait for room, and a family compares each building with a field before it builds:

| | Both | Harvests only | Comparison only | Neither |
|---|---|---|---|---|
| Starvation | 41% | 53% | 41% | 50% |
| Population | 853 | 608 | 732 | 563 |
| Towns that died out, of 12 | 0 | 0 | 1 | 2 |
| Bread price, median | 52 | 391 | 63 | 1,010 |
| Wheat lost | 6% | 5% | 34% | 26% |
| Granaries built per run | 193 | 10,548 | 89 | 10,084 |

This is the largest gain of any version: 52% more people. The comparison does most of it. More stores open where people want to buy, and the bread price spiral is gone in most seeds.

## Meat

Version 1.13, 12 seeds. Bakers buy meat and fetch it from storage:

| | Bought and fetched | Before |
|---|---|---|
| Meat cooked | 74% | 47% |
| Meals of meat per wheat fed | 0.72 | 0.46 |
| Meat's share of food | 5.0% | 2.9% |
| Starvation | 46% | 40% |
| Population | 926 | 854 |

Animals feed few people. A pasture turns 2 wheat into 2 meat, so its real gain is the fertilizer.

## Births and fiat money

Version 1.14, 12 seeds. A parent needs food for a whole childhood, and the town can mint coins for the poorest 10%:

| | Careful births | Earlier rule | Careful births, fiat | Earlier rule, fiat |
|---|---|---|---|---|
| Starvation | 25% | 50% | 59% | 72% |
| Population | 1,177 | 1,670 | 1,434 | 1,610 |
| Gini, median | 0.70 | 0.71 | 0.30 | 0.33 |
| Starved, but could afford bread | 25% | 47% | 76% | 75% |
| Starved with unplanted land | 32% | 36% | 67% | 67% |

- Careful births lower starvation on every seed, by 5 to 46 points. Until then, more food had always become more people.
- Fiat money cuts inequality by more than half and more than doubles starvation. A possible cause is that new coins make buying look better than farming. This is untested.

## Elections

8 towns over 300 years with the default priorities, 60 elections each:

| | Won | With fear of change (+10 points) | First loss with it |
|---|---|---|---|
| Easy, 25% | 480 of 480 | 480 of 480 | |
| Medium, 40% | 375 of 480 | 464 of 480 | Years 105 to 140 |
| Hard, 50% | 148 of 480 | 371 of 480 | Years 20 to 90 |

Early votes are mostly luck. Until trade starts around year 45, few people get richer or die.

## Unlocks

Seeds 7 to 10 over 300 years, with a player who always buys the cheapest unlock:

- The first unlock comes in year 146 to 154.
- Seed 10 has all twelve by about year 250. Seed 8 gets as far as iron and tools by year 300.

## Failures

| Symptom | Cause | Fix |
|---|---|---|
| Price estimates in the thousands while food cost 1 coin | Buyers without coins raised their estimate after each failed trip | The estimate stays when they can't pay |
| Estimates of 21 million coins by generation 19 | Sellers learned from their own markup, and children inherited it | Sellers learn from the price without the markup |
| Town extinct by step 10,000 | Hungry founders turned fields into workshops | Only fed adults put up buildings |
| Town extinct by step 1,300 | Every founder waited for bread before anyone had baked | People go shopping only when bread is for sale |
| 14 people left of 821 | Pastures crowded out farms. Probable cause: a harvested pasture could never be planted again | Pastures can be planted again |
| Seed 3 extinct by step 24,000 | Food on a family's own shelves didn't count as theirs | Shelves count as family storage |
| 2 of 12 towns extinct | Counting only future harvests let more people have children | The harvests count on top of food in hand |
| No store in 300 years | Nobody could see that hungry people wanted bread | They post an offer on the wanted board |
| 55,938 points in a new town by year 300 | The price index was chained from year to year and drifted to 0.001 | It compares with each good's first price |
