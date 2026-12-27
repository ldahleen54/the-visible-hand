//! Runs the simulation with no window, as fast as the CPU allows, and prints a CSV of stats.
//!
//!   cargo run --release --bin headless -- --seed 1 --steps 200000 --report 5000

use std::time::Instant;

use town_sim::{AXE, BASKET, Config, FERT, FOOD, HOE, IRON, Kind, MEAT, NONE, SALT, Sim, WHEAT, WOOD};

fn arg(args: &[String], name: &str) -> Option<u64> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut cfg = Config::default();
    if let Some(v) = arg(&args, "--width") {
        cfg.width = v as u16;
    }
    if let Some(v) = arg(&args, "--height") {
        cfg.height = v as u16;
    }
    if let Some(v) = arg(&args, "--npcs") {
        cfg.initial_npcs = v as u32;
    }
    if let Some(v) = arg(&args, "--cap") {
        cfg.max_population = v as u32;
    }
    if let Some(v) = arg(&args, "--yield") {
        cfg.harvest_yield = v as u32;
    }
    if let Some(v) = arg(&args, "--grow") {
        cfg.grow_steps = v as u32;
    }
    if let Some(v) = arg(&args, "--workshop-tiles") {
        cfg.tiles_for_workshop = v as usize;
    }
    // Feature switches: --rent, --no-sales, --no-sheds, --animals, --no-jobs,
    // --no-family-help. Renting and animals are off by default.
    // Work times (v1.8): --chop 0 --till 0 brings back instant cutting and planting.
    if let Some(v) = arg(&args, "--chop") {
        cfg.chop_steps = v as u32;
        cfg.chop_steps_axe = cfg.chop_steps_axe.min(v as u32);
    }
    if let Some(v) = arg(&args, "--till") {
        cfg.till_steps = v as u32;
        cfg.till_steps_hoe = cfg.till_steps_hoe.min(v as u32);
    }
    let flag = |name: &str| args.iter().any(|a| a == name);
    cfg.renting = flag("--rent");
    cfg.jobs = !flag("--no-jobs");
    cfg.family_help = !flag("--no-family-help");
    cfg.loans = !flag("--no-loans");
    cfg.stores = !flag("--no-stores");
    cfg.tools = !flag("--no-tools");
    cfg.land_sales = !flag("--no-sales");
    cfg.sheds = !flag("--no-sheds");
    // Animals are on again (v1.9); the market is off (it only exists in the menu).
    cfg.animals = !flag("--no-animals");
    cfg.market = flag("--market");
    cfg.land_distance = !flag("--no-land-distance");
    cfg.claim_near_land = flag("--claim-near-land");
    cfg.salt = !flag("--no-salt");
    cfg.granaries = !flag("--no-granaries");
    cfg.harvest_waits = !flag("--waste-harvest");
    cfg.weigh_buildings = !flag("--no-weighing");
    cfg.meat_trade = !flag("--no-meat-trade");
    cfg.careful_births = !flag("--old-births");
    cfg.fiat = flag("--fiat");
    cfg.baskets = !flag("--no-baskets");
    cfg.clothes = !flag("--no-clothes");
    // Land: --old-claims brings back 1–6 tiles from ambition; --no-lapse keeps
    // unused land owned forever; --farm-share-pct sets the share of a crop cycle spent farming.
    cfg.claim_by_labor = !flag("--old-claims");
    if flag("--no-lapse") {
        cfg.land_lapse_steps = 0;
    }
    if let Some(p) = arg(&args, "--farm-share-pct") {
        cfg.farm_share = p as f32 / 100.0;
    }
    // The Visible Hand's starting town: farming, bread and stores only.
    if flag("--game") {
        let mut g = town_sim::game::Game::new();
        // --game-baskets: baskets unlocked too.
        g.unlocked[town_sim::game::Tech::Baskets as usize] = flag("--game-baskets") || flag("--game-clothes");
        // --game-clothes: clothes unlocked (with baskets, as in the earlier runs).
        g.unlocked[town_sim::game::Tech::Clothes as usize] = flag("--game-clothes");
        g.apply_cfg(&mut cfg);
    }
    if let Some(m) = arg(&args, "--birth-memory") {
        cfg.careful_birth_memory = m as u32;
    }
    eprintln!(
        "features: fiat {}, careful births {}, meat bought and fetched {}, harvest waits {}, buildings weighed {}, salt {}, granaries {}, market {}, land distance {}, claim near land {}, renting {}, land sales {}, sheds {}, animals {}, jobs {}, family help {}, loans {}, stores {}, tools {} (chop {}/{} with axe, till {}/{} with hoe)",
        cfg.fiat,
        cfg.careful_births,
        cfg.meat_trade,
        cfg.harvest_waits,
        cfg.weigh_buildings,
        cfg.salt,
        cfg.granaries,
        cfg.market,
        cfg.land_distance,
        cfg.claim_near_land,
        cfg.renting,
        cfg.land_sales,
        cfg.sheds,
        cfg.animals,
        cfg.jobs,
        cfg.family_help,
        cfg.loans,
        cfg.stores,
        cfg.tools,
        cfg.chop_steps,
        cfg.chop_steps_axe,
        cfg.till_steps,
        cfg.till_steps_hoe
    );
    // No --seed: a fresh one from the OS's secure generator, printed so the run can be replayed.
    let seed = arg(&args, "--seed").unwrap_or_else(town_sim::os_seed);
    eprintln!("seed {seed}");
    let steps = arg(&args, "--steps").unwrap_or(100_000);
    let report = arg(&args, "--report").unwrap_or(5_000).max(1);

    let mut sim = Sim::new(cfg, seed);
    // Priority experiments (do priorities matter?): --order-reverse flips the
    // player's list; --order-seed N shuffles it (after any flip). Survival stays first, wandering last.
    let order_seed = arg(&args, "--order-seed");
    if flag("--order-reverse") || order_seed.is_some() {
        let mut order = town_sim::game::DEFAULT_ORDER;
        if flag("--order-reverse") {
            order.reverse();
        }
        if let Some(s) = order_seed {
            town_sim::rng::Rng::new(s).shuffle(&mut order);
        }
        sim.rank = town_sim::game::ranks(&order);
        let names: Vec<&str> = order.iter().map(|p| p.name()).collect();
        eprintln!("priority order: {}", names.join(" > "));
    }
    println!(
        "step,population,births,starved,old_age,births_blocked_by_cap,food_trades,food_price,wood_trades,wood_price,listings,owned_tiles,coin_gini,arboretums,workshops,baskets,leases,credit_median,rent_offers,sale_offers,wheat_trades,wheat_price,basket_trades,basket_price,farms,farms_growing,bakeries,mines,iron_price,axes,hoes"
    );
    // --elections (DESIGN.md): hold an election every term and print it to stderr, one line
    // each, for balancing. The run itself doesn't change: elections only read the town.
    let elections = flag("--elections");
    let mut term = town_sim::vote::Term::begin(&sim);
    let mut vote_rng = town_sim::rng::Rng::new(seed ^ 0x5EED_E1EC);
    if elections {
        eprintln!("election,year,voters,yes_pct,richer_pct,poorer_pct,bereaved_pct,mood_pts");
    }
    let start = Instant::now();
    for s in 1..=steps {
        sim.step();
        if elections && sim.step == term.election_step(&sim) {
            let e = town_sim::vote::hold(&sim, &term, town_sim::vote::Difficulty::Medium, &mut vote_rng);
            let pct = |k: u32| if e.voters() == 0 { 0.0 } else { k as f64 * 100.0 / e.voters() as f64 };
            eprintln!(
                "election,{},{},{:.1},{:.1},{:.1},{:.1},{:+.1}",
                sim.years(sim.step),
                e.voters(),
                pct(e.yes()),
                pct(e.richer),
                pct(e.poorer),
                pct(e.bereaved),
                e.mood * 100.0
            );
            term = town_sim::vote::Term::begin(&sim);
        }
        if s % report == 0 || sim.alive.is_empty() {
            let st = &sim.stats;
            println!(
                "{},{},{},{},{},{},{},{},{},{},{},{},{:.3},{},{},{},{},{:.2},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                sim.step,
                sim.alive.len(),
                st.births,
                st.deaths_starved,
                st.deaths_old_age,
                st.births_blocked_by_cap,
                st.trades[FOOD],
                st.last_price[FOOD],
                st.trades[WOOD],
                st.last_price[WOOD],
                sim.listings.len(),
                sim.owned_tiles(),
                sim.coin_gini(),
                sim.tiles_of_kind(Kind::Arboretum),
                sim.tiles_of_kind(Kind::Workshop),
                sim.baskets_in_world(),
                sim.active_leases.len(),
                sim.credit_median,
                sim.rent_offers.len(),
                sim.sale_offers.len(),
                st.trades[WHEAT],
                st.last_price[WHEAT],
                st.trades[BASKET],
                st.last_price[BASKET],
                sim.tiles_of_kind(Kind::Farm),
                sim.tiles.iter().filter(|t| t.kind == Kind::Farm && t.crop_planter != NONE).count(),
                sim.tiles_of_kind(Kind::Bakery),
                sim.tiles_of_kind(Kind::Mine),
                st.last_price[IRON],
                sim.tools_in_world(0),
                sim.tools_in_world(1)
            );
        }
        if sim.alive.is_empty() {
            eprintln!("extinct at step {s}");
            break;
        }
    }
    let secs = start.elapsed().as_secs_f64();
    let coins_ok = sim.coins_in_world() == sim.total_coins;
    let mut beliefs: Vec<f32> = sim.alive.iter().map(|&i| sim.npcs[i as usize].price_belief[FOOD]).collect();
    beliefs.sort_by(f32::total_cmp);
    if let (Some(mid), Some(max)) = (beliefs.get(beliefs.len() / 2), beliefs.last()) {
        eprintln!("what NPCs think food is worth: median {mid:.1}, highest {max:.1}");
    }
    let mut sizes: Vec<u32> = sim
        .alive
        .iter()
        .fold(std::collections::BTreeMap::new(), |mut m, &i| {
            *m.entry(sim.npcs[i as usize].family).or_insert(0u32) += 1;
            m
        })
        .into_values()
        .collect();
    sizes.sort_unstable_by(|a, b| b.cmp(a));
    eprintln!(
        "families alive: {} (largest {}), founders' lines left: {}",
        sizes.len(),
        sizes.first().copied().unwrap_or(0),
        sim.alive.iter().map(|&i| sim.npcs[i as usize].lineage).collect::<std::collections::BTreeSet<_>>().len()
    );
    let (s10, d10, per_k) = sim.starvation(10_000);
    eprintln!(
        "starvation, last 10k steps: {s10} of {d10} deaths ({:.0}%), {per_k:.0} per 1,000 residents",
        if d10 == 0 { 0.0 } else { s10 as f64 * 100.0 / d10 as f64 }
    );
    let st = &sim.stats;
    let census: Vec<String> = town_sim::sim::STARVE_CENSUS
        .iter()
        .zip(st.starve_census)
        .map(|(name, c)| format!("{name} {c}"))
        .collect();
    eprintln!("starved: {}", census.join("; "));
    eprintln!(
        "starved {} (with coins {}, landless {}), food lost {}, food price {}, wood price {}",
        st.deaths_starved,
        st.starved_with_coins,
        st.starved_landless,
        st.food_lost,
        st.last_price[FOOD],
        st.last_price[WOOD]
    );
    eprintln!(
        "wood logged {}, baskets made {}, baskets now {}, arboretums {}, workshops {}, sheds built {} (standing {}, sites {})",
        st.wood_created,
        st.baskets_made,
        sim.baskets_in_world(),
        sim.tiles_of_kind(Kind::Arboretum),
        sim.tiles_of_kind(Kind::Workshop),
        st.sheds_built,
        (0..sim.tiles.len()).filter(|&t| sim.tiles[t].kind == Kind::Shed && sim.sheds[t].built).count(),
        sim.tiles_of_kind(Kind::Shed) - (0..sim.tiles.len()).filter(|&t| sim.tiles[t].kind == Kind::Shed && sim.sheds[t].built).count()
    );
    eprintln!(
        "money: {} coins in the world, {} minted ({}), bread price {}",
        sim.coins_in_world(),
        st.coins_minted,
        if cfg.fiat { "fiat" } else { "fixed supply" },
        st.last_price[FOOD]
    );
    eprintln!(
        "{} steps in {:.2}s ({:.0} steps/s), population {}, coins conserved: {}",
        sim.step,
        secs,
        sim.step as f64 / secs,
        sim.alive.len(),
        coins_ok
    );
    eprintln!(
        "land deals: {} leases signed ({} renewed, {} ended), rent paid {} / missed {}, {} tiles sold, {} leased now",
        st.leases_signed,
        st.leases_renewed,
        st.leases_ended,
        st.rent_paid,
        st.rent_missed,
        st.land_sales,
        sim.active_leases.len()
    );
    let (paid, missed) = sim.rent_record(10_000);
    eprintln!(
        "renting now: {} people ({:.0}%), last 10k steps {paid} paid / {missed} missed ({:.0}% default), sheds torn down {}",
        sim.renters(),
        if sim.alive.is_empty() { 0.0 } else { sim.renters() as f64 * 100.0 / sim.alive.len() as f64 },
        if paid + missed == 0 { 0.0 } else { missed as f64 * 100.0 / (paid + missed) as f64 },
        st.sheds_torn_down
    );
    eprintln!(
        "jobs: {} taken, {} hired hands now, {} on the board, {} food harvested for hire, {} coins in wages (last wage {}), {} ended unpaid; kin fed {}",
        st.jobs_taken,
        sim.hired_hands(),
        sim.job_offers.len(),
        st.hired_food,
        st.wages_paid,
        st.last_wage,
        st.jobs_unpaid,
        st.kin_fed
    );
    let owed: u64 = sim.loans.iter().map(|l| (l.total_due - l.repaid) as u64).sum();
    eprintln!(
        "loans: {} made ({} coins), {} repaid, {} defaulted, {} closed at a death, {} payments missed; {} being repaid ({} coins owed), {} offers; families defaulted {} of {}",
        st.loans_made,
        st.lent_total,
        st.loans_repaid,
        st.loans_defaulted,
        st.loans_closed_at_death,
        st.loan_payments_missed,
        sim.loans.len(),
        owed,
        sim.loan_offers.len(),
        sim.families.iter().filter(|f| f.defaulted).count(),
        sim.families.len()
    );
    let back = st.repaid_closed + st.seized_value;
    eprintln!(
        "lenders on closed loans: lent {}, repaid {} + seized {} = {} ({:+.1}%); defaults made whole {} of {}, tiles seized {}",
        st.lent_closed,
        st.repaid_closed,
        st.seized_value,
        back,
        if st.lent_closed == 0 { 0.0 } else { (back as f64 / st.lent_closed as f64 - 1.0) * 100.0 },
        st.defaults_made_whole,
        st.loans_defaulted,
        st.tiles_seized
    );
    let shelf: usize = sim.shop_stock.iter().map(|s| s.len()).sum();
    eprintln!(
        "stores: {} open ({} opened, {} closed), bought {} and sold {} units for {} coins, {} trader trips, {} units on shelves; all trades bread {} wheat {}",
        sim.stores.len(),
        st.stores_opened,
        st.stores_closed,
        st.store_bought,
        st.store_sold,
        st.store_trades_coins,
        st.arbitrage_trips,
        shelf,
        st.trades[FOOD],
        st.trades[WHEAT]
    );
    // How store owners did: their coins against everyone else's, among the living.
    // A store whose owner just died with no heir can still be on the list for a moment: skip it.
    let owners: std::collections::BTreeSet<u32> =
        sim.stores.iter().map(|&t| sim.tiles[t as usize].owner).filter(|&o| o != NONE).collect();
    let avg = |v: Vec<u64>| if v.is_empty() { 0.0 } else { v.iter().sum::<u64>() as f64 / v.len() as f64 };
    let owner_avg = avg(owners.iter().map(|&o| sim.npcs[o as usize].coins as u64).collect());
    let rest_avg = avg(sim.alive.iter().filter(|i| !owners.contains(i)).map(|&i| sim.npcs[i as usize].coins as u64).collect());
    eprintln!("store owners hold {owner_avg:.0} coins on average, everyone else {rest_avg:.0}");
    if sim.cfg.clothes {
        let wearing = sim.alive.iter().filter(|&&i| sim.npcs[i as usize].clothes_until != 0).count();
        let flax_fields = sim.tiles.iter().filter(|t| t.kind == town_sim::Kind::Flax).count();
        eprintln!(
            "clothes: {} of {} people wear them now; {} sets made, {} worn out, {} lost; {} flax fields, {} flax grown, {} woven; trades: {} clothes, {} flax",
            wearing,
            sim.alive.len(),
            st.clothes_made,
            st.clothes_worn_out,
            st.clothes_lost,
            flax_fields,
            st.flax_created,
            st.flax_used,
            st.trades[town_sim::sim::CLOTHES],
            st.trades[town_sim::sim::FLAX]
        );
    }
    eprintln!(
        "land: {} tiles owned of {}, {} lapsed back to free after sitting unused",
        sim.owned_tiles(),
        sim.tiles.len(),
        st.land_lapsed
    );
    eprintln!(
        "trade (completed transactions): {} deals, {} coins in all; last year {} deals, {} coins = {} at starting prices (price index {:.3}); real trade all years {} = {} points",
        st.trade_deals,
        st.trade_coins,
        st.trade_last_year.0,
        st.trade_last_year.1,
        st.real_trade_last_year,
        st.price_index_ppm as f64 / 1e6,
        st.real_trade_total,
        st.real_trade_total / town_sim::game::COINS_PER_POINT
    );
    eprintln!(
        "salt: {} deposits, {} dug, {} used, {} lost ({} traded, last price {}); meat cured {}, cured cooked {}, rotted {}; granaries built {}, standing {}, wheat in them {}",
        sim.tiles.iter().filter(|t| t.salt).count(),
        st.salt_created,
        st.salt_used,
        st.salt_lost,
        st.trades[SALT],
        st.last_price[SALT],
        st.meat_cured,
        st.cured_cooked,
        st.cured_lost,
        st.granaries_built,
        (0..sim.tiles.len()).filter(|&t| sim.tiles[t].kind == Kind::Granary && sim.sheds[t].built).count(),
        (0..sim.tiles.len()).filter(|&t| sim.tiles[t].kind == Kind::Granary).map(|t| sim.sheds[t].count(WHEAT)).sum::<usize>()
    );
    let w = st.wheat_rot_where;
    eprintln!(
        "wheat rotted: {} in hands, {} on the ground, {} in sheds and granaries, {} on store shelves; wasted at harvest (no room) {}; other losses {}; crops left to rot in fields {}",
        w[0],
        w[1],
        w[2],
        w[3],
        st.harvest_wasted[WHEAT],
        st.wheat_lost - w.iter().sum::<u64>() - st.harvest_wasted[WHEAT],
        st.crops_rotted
    );
    eprintln!(
        "harvest: {} units left standing for a later trip, {} of them rotted in the field",
        st.harvest_left_standing, st.harvest_rotted_standing
    );
    let ws: Vec<_> = (0..sim.tiles.len()).filter(|&t| sim.tiles[t].kind == Kind::Workshop).map(|t| sim.workshops[t]).collect();
    eprintln!(
        "workshops: {} standing; {} hold wood, {} iron, {} finished baskets, {} finished tools; {} working on something; {} hold nothing",
        ws.len(),
        ws.iter().filter(|w| w.wood > 0).count(),
        ws.iter().filter(|w| w.iron > 0).count(),
        ws.iter().filter(|w| w.finished > 0).count(),
        ws.iter().filter(|w| w.tools != [0, 0]).count(),
        ws.iter().filter(|w| w.progress > 0 || w.tool_progress > 0).count(),
        ws.iter().filter(|w| w.wood == 0 && w.iron == 0 && w.finished == 0 && w.tools == [0, 0] && w.progress == 0 && w.tool_progress == 0).count()
    );
    let b = st.buildings_started;
    eprintln!(
        "buildings put up: {} workshops, {} sheds, {} granaries, {} bakeries, {} mines, {} stores",
        b[0], b[1], b[2], b[3], b[4], b[5]
    );
    let (touch, gap) = sim.land_spread();
    eprintln!(
        "land: {:.0}% of owned tiles touch family land, {:.1} tiles on average to the owner's nearest other tile; {} tiles sold",
        touch * 100.0,
        gap,
        st.land_sales
    );
    let (top1, top10, bottom50) = sim.coin_shares();
    eprintln!(
        "coins: top 1% {:.0}%, top 10% {:.0}%, bottom 50% {:.1}%, gini {:.2}",
        top1 * 100.0,
        top10 * 100.0,
        bottom50 * 100.0,
        sim.coin_gini()
    );
    eprintln!(
        "baskets made {}, lost {}, sold at market {} (last price {})",
        st.baskets_made, st.baskets_lost, st.trades[BASKET], st.last_price[BASKET]
    );
    eprintln!(
        "wheat grown {}, baked {}, lost {}, traded {} (last price {}); bread price {}; farms {}, bakeries {}",
        st.wheat_created,
        st.wheat_baked,
        st.wheat_lost,
        st.trades[WHEAT],
        st.last_price[WHEAT],
        st.last_price[FOOD],
        sim.tiles_of_kind(Kind::Farm),
        sim.tiles_of_kind(Kind::Bakery)
    );
    let pct = |a: u64, b: u64| if b == 0 { 0.0 } else { a as f64 * 100.0 / b as f64 };
    eprintln!(
        "iron: {} deposits, {} mines ({} opened), {} dug, {} used, {} lost, {} traded (last price {})",
        sim.tiles.iter().filter(|t| t.ore).count(),
        sim.tiles_of_kind(Kind::Mine),
        st.mines_opened,
        st.iron_created,
        st.iron_used,
        st.iron_lost,
        st.trades[IRON],
        st.last_price[IRON]
    );
    let in_use = |k: usize| sim.alive.iter().filter(|&&i| sim.npcs[i as usize].tools[k]).count();
    eprintln!(
        "tools: axes made {} broken {} lost {} now {} ({} in use, price {}), hoes made {} broken {} lost {} now {} ({} in use, price {}); trees cut with an axe {:.0}% of {}, fields with a hoe {:.0}% of {}",
        st.tools_made[0],
        st.tools_broken[0],
        st.tools_lost[0],
        sim.tools_in_world(0),
        in_use(0),
        st.last_price[AXE],
        st.tools_made[1],
        st.tools_broken[1],
        st.tools_lost[1],
        sim.tools_in_world(1),
        in_use(1),
        st.last_price[HOE],
        pct(st.chops_with_axe, st.chops),
        st.chops,
        pct(st.tilled_with_hoe, st.tilled),
        st.tilled
    );
    eprintln!(
        "animals: pastures {} ({} stocked), wheat fed {}; fertilizer made {} used {} lost {} ({} trades, last price {}); meat made {} cooked {} lost {} ({} trades, last price {})",
        sim.tiles_of_kind(Kind::Pasture),
        sim.tiles.iter().filter(|t| t.kind == Kind::Pasture && t.crop_planter != NONE).count(),
        st.wheat_fed,
        st.fert_created,
        st.fert_used,
        st.fert_lost,
        st.trades[FERT],
        st.last_price[FERT],
        st.meat_created,
        st.meat_cooked,
        st.meat_lost,
        st.trades[MEAT],
        st.last_price[MEAT]
    );
    if !coins_ok {
        std::process::exit(1);
    }
}
