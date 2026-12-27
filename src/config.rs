//! Every tunable number in one place. Times are in steps.

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub width: u16,
    pub height: u16,
    pub initial_npcs: u32,
    /// Hard cap for the CPU's sake. Food and land should stop growth first; the stats count how
    /// often this cap blocked a birth, so it's visible when it's the cap and not the land doing it.
    pub max_population: u32,

    /// Coins each founder starts with. The total never changes after world creation.
    pub starting_coins: u64,
    pub starting_food: u32,

    pub hunger_max: u32,
    pub hunger_decay: u32,
    /// Below this, an NPC holding food always eats (the one decision that ignores the dice).
    pub starving: u32,
    pub food_value: u32,

    pub grow_steps: u32,
    pub harvest_yield: u32,
    /// Bread rots this many steps after baking; a ripe crop left in the field rots after the same.
    pub rot_steps: u32,
    /// Wheat keeps longer than bread: three times as long.
    pub wheat_rot_steps: u32,
    /// Steps of work at a bakery to turn one wheat into one bread.
    pub bake_steps: u32,
    /// A bakery nobody has baked at for this long goes back to farming.
    pub bakery_idle_steps: u32,

    /// Until this age, the parent's land is open to the child and the parent feeds them first.
    pub adult_age: u32,
    pub lifespan_min: u32,
    pub lifespan_max: u32,
    /// Food the parent hands the newborn.
    pub birth_food: usize,
    pub birth_cooldown: u32,

    /// An unsold market listing drops its price after this many steps.
    pub relist_after: u32,
    /// How far an NPC looks for unclaimed land, stored goods and family workshops.
    pub claim_radius: u32,

    /// Units a basket holds, carried or placed. Without one, a person holds a single unit.
    pub basket_capacity: usize,
    /// Workshops make baskets (The Visible Hand: the first tech). Off: no new baskets.
    pub baskets: bool,
    /// Wood from one grown tree. Trees take `grow_steps`, like crops.
    pub wood_per_tree: u32,
    /// Wood that goes into one basket.
    pub basket_wood: u32,
    /// Steps of work at a workshop to finish a basket.
    pub craft_steps: u32,
    /// A person who owns at least this many tiles will turn one into the family workshop if the
    /// family has none nearby (stage 1–3 rule; stage 5 replaces it with prices).
    pub tiles_for_workshop: usize,
    /// Wood to build a shed.
    pub shed_wood: u32,
    /// Units a shed stores, before baskets kept in it.
    pub shed_places: u32,
    /// A shed site nobody has brought wood to for this long is given up (torn down).
    pub shed_abandon_steps: u32,

    /// A lease lasts 10 × a tree's growth.
    pub lease_steps: u32,
    /// Rent is due every 2/10 of a lease, so this many payments per lease.
    pub lease_payments: u32,
    /// How long after a payment falls due before it counts as missed.
    pub rent_grace: u32,
    /// An unrented or unsold land offer drops its price after this many steps.
    pub land_relist: u32,

    /// Feature switches, for experiments.
    /// The market as a place to trade goods. Off by default:
    /// goods trade only through stores, and the job, loan and land
    /// boards are notices anyone reads or posts to from wherever they are.
    pub market: bool,
    /// Land deals weigh distance: buyers value a plot less the farther it is
    /// from the rest of their land, and owners sell idle plots that are out of reach of the rest.
    pub land_distance: bool,
    /// Claim the free tile in view nearest the rest of their land, rather than nearest where they
    /// stand (off by default: claiming, not buying, is what scatters land).
    pub claim_near_land: bool,
    pub renting: bool,
    pub land_sales: bool,
    pub sheds: bool,
    pub animals: bool,
    /// Job contracts: landowners with idle fields hire people for coins.
    pub jobs: bool,
    /// Wider family support: relatives of any age feed hungry kin, not just young children.
    pub family_help: bool,
    /// Loans: families with spare coins lend them at interest.
    pub loans: bool,
    /// Installments per loan, and steps between them (the same 5 × 800 as a lease).
    pub loan_payments: u32,
    pub loan_period: u32,
    /// Missed payments in a row that make a default.
    pub default_after: u32,
    /// Smallest loan offered.
    pub min_loan: u64,
    /// A lender keeps enough coins for this many loaves (at their own estimate), plus 100.
    pub lend_keep_loaves: u32,
    /// Stores: shops with buy and sell prices. Shelf places, the most of any one good a
    /// store buys up to, and how long a store nobody trades at stays open.
    pub stores: bool,
    pub store_places: u32,
    pub store_cap_per_good: u32,
    pub store_idle_steps: u32,
    /// Iron and tools: mines on iron deposits, axes and hoes made at workshops. Off means
    /// no new mines or tools; the work times below still apply.
    pub tools: bool,
    /// Share of tiles with an iron deposit, and steps of digging per unit of iron.
    pub ore_share: f32,
    pub mine_steps: u32,
    /// A mine nobody has dug at for this long goes back to farming.
    pub mine_idle_steps: u32,
    /// Iron and wood that go into one axe or hoe, and steps of work to make it.
    pub tool_iron: u32,
    pub tool_wood: u32,
    pub tool_craft_steps: u32,
    /// Steps of work to cut down a grown tree, by hand and with an axe, and to prepare a field
    /// for wheat, by hand and with a hoe (tools greatly reduce the cost). Before v1.8 both
    /// were instant; 0 brings that back.
    pub chop_steps: u32,
    pub chop_steps_axe: u32,
    pub till_steps: u32,
    pub till_steps_hoe: u32,
    /// Chance a tool breaks each time it's used (on average it lasts 1 / this many uses).
    pub tool_break_chance: f32,
    /// How long a job contract runs (5 crop cycles).
    pub job_steps: u32,
    /// Idle fields an owner needs before posting a job.
    pub idle_fields_to_hire: usize,

    /// Animal farms (pastures): fertilizer per animal-farm cycle (`grow_steps`).
    pub pasture_yield: u32,
    /// Raw meat per cycle, wheat fed to stock a pasture for a cycle (animals need wheat), and
    /// how long raw meat keeps.
    pub meat_yield: u32,
    pub pasture_feed: u32,
    pub meat_rot_steps: u32,
    /// Salt and curing: salt deposits on this share of tiles (mined like iron);
    /// salt per raw meat cured, steps of work to cure one, and how long cured meat keeps.
    pub salt: bool,
    pub salt_share: f32,
    pub salt_per_cure: u32,
    pub cure_steps: u32,
    pub cured_rot_steps: u32,
    /// Granaries: a shed for wheat only, built from `granary_wood`, in which wheat rots
    /// `granary_slowdown` times more slowly. An empty one nobody has used for
    /// `shed_abandon_steps` is torn down.
    pub granaries: bool,
    pub granary_wood: u32,
    /// Clothes: flax fields; workshops weave `clothes_flax` flax into a set of
    /// clothes in `clothes_craft_steps`. A set lasts `clothes_wear_steps`. Warmth:
    /// someone wearing clothes skips every `clothes_hunger_every`-th step of getting hungry, so
    /// without clothes they get hungry 1.5 times as fast (at 3).
    pub clothes: bool,
    pub flax_yield: u32,
    pub clothes_flax: u32,
    pub clothes_craft_steps: u32,
    pub clothes_wear_steps: u32,
    pub clothes_hunger_every: u32,
    pub granary_slowdown: f32,
    /// A harvest takes only what the harvester can put somewhere (harvests
    /// shouldn't throw wheat away); the rest stays standing in the field for a later trip, and
    /// rots there if nobody comes back. Off brings back v1.11: what didn't fit was lost.
    pub harvest_waits: bool,
    /// Buildings weighed against farming, the opportunity cost of not farming the tile. A family
    /// puts up a granary, shed, bakery, mine or store only when what it expects the building to
    /// bring in per crop cycle beats what the tile earns farmed, plus the wood spread over `building_life` steps; a workshop only when making the item costs less
    /// than buying it. Off brings back the v1.11 rules of thumb.
    pub weigh_buildings: bool,
    pub building_life: u32,
    /// Bakers fetch stored raw meat and buy it at stores, as they do wheat,
    /// so stored meat doesn't sit there unused until it rots.
    /// Off brings back v1.12: meat was cooked only by whoever raised it.
    pub meat_trade: bool,
    /// Careful births. A parent has
    /// a child only when their food, with the family's stored in view, covers their own reserve
    /// plus a whole childhood (`adult_age` steps of eating), they have crops growing or a job, and
    /// nobody in the family has starved in the last `careful_birth_memory` steps. Off brings back
    /// v1.13: the reserve plus `birth_food`, right now.
    pub careful_births: bool,
    pub careful_birth_memory: u32,
    /// Fiat money: the town starts with `fiat_start_coins` per founder and
    /// mints `inflation_percent` of the money supply each year, in whole coins, handed out every
    /// step to the poorest 10% of the living. Off: the v1.13 fixed supply.
    pub fiat: bool,
    pub fiat_start_coins: u64,
    pub inflation_percent: u64,
    /// One year, in steps: an old-age death at 6,000–10,000 steps (8,000 on average) is about an
    /// 80-year human life, so a year is 100 steps (adulthood at 1,600 is 16).
    pub year_steps: u32,
    /// A crop planted with fertilizer grows in this share of `grow_steps` (fertilizer speeds
    /// wheat up rather than adding to the yield, because of the wheat storage problem).
    pub fert_grow_factor: f32,
    /// Fertilizer rots too, but much slower than food.
    pub fertilizer_rot_steps: u32,
    /// Credit a new family starts with. It isn't inherited.
    pub starting_credit: f32,
    /// Claim by labor: a villager wants as many fields as they can work in a
    /// crop cycle, not a fixed number from ambition. Off: the old 1–6 tiles from ambition.
    pub claim_by_labor: bool,
    /// Share of a crop cycle a villager spends on their fields; the rest goes to eating, baking,
    /// carrying, trading and family (an assumption, set before measuring).
    pub farm_share: f32,
    /// Use it or lose it: owned land with nothing on it for this long goes back
    /// to being free. 0 turns it off. A crop, any building or a tenant counts as use; goods lying
    /// on the ground and a listing with no taker don't. A new owner (heir, buyer) starts fresh.
    pub land_lapse_steps: u32,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            // 4× the v1.12 town: twice as wide and tall, four times the founders
            // and the population cap, so it's as crowded as before. Was 64 × 48, 40, 5,000.
            width: 128,
            height: 96,
            initial_npcs: 160,
            max_population: 20_000,
            starting_coins: 2_500,
            starting_food: 4,
            hunger_max: 1_000,
            hunger_decay: 1,
            starving: 150,
            food_value: 300,
            grow_steps: 400,
            harvest_yield: 2,
            rot_steps: 900,
            wheat_rot_steps: 2_700,
            bake_steps: 10,
            bakery_idle_steps: 2_000,
            adult_age: 1_600,
            lifespan_min: 6_000,
            lifespan_max: 10_000,
            birth_food: 2,
            birth_cooldown: 800,
            relist_after: 60,
            claim_radius: 10,
            basket_capacity: 10,
            baskets: true,
            wood_per_tree: 1,
            basket_wood: 10,
            craft_steps: 50,
            tiles_for_workshop: 3,
            shed_wood: 100,
            shed_places: 100,
            shed_abandon_steps: 2_000,
            lease_steps: 4_000,
            lease_payments: 5,
            rent_grace: 200,
            land_relist: 600,
            // Renting off by default; --rent or key 1 turns it on.
            renting: false,
            market: false,
            land_distance: true,
            claim_near_land: false,
            land_sales: true,
            sheds: true,
            // On again, now fed with wheat and giving meat as well as fertilizer.
            animals: true,
            jobs: true,
            stores: true,
            store_places: 100,
            store_cap_per_good: 30,
            store_idle_steps: 3_000,
            tools: true,
            ore_share: 0.03,
            mine_steps: 30,
            mine_idle_steps: 3_000,
            tool_iron: 2,
            tool_wood: 2,
            tool_craft_steps: 50,
            chop_steps: 40,
            chop_steps_axe: 8,
            till_steps: 30,
            till_steps_hoe: 6,
            tool_break_chance: 0.02,
            loans: true,
            loan_payments: 5,
            loan_period: 800,
            default_after: 3,
            min_loan: 20,
            lend_keep_loaves: 30,
            family_help: true,
            job_steps: 2_000,
            idle_fields_to_hire: 2,
            pasture_yield: 3,
            fertilizer_rot_steps: 2_700,
            salt: true,
            salt_share: 0.02,
            salt_per_cure: 1,
            cure_steps: 10,
            cured_rot_steps: 6_000,
            granaries: true,
            granary_wood: 10,
            clothes: true,
            flax_yield: 4,
            clothes_flax: 1,
            clothes_craft_steps: 50,
            // Ten years: a set saves about a loaf over its life, so a flax field (4 sets) is worth
            // about twice the wheat it replaces.
            clothes_wear_steps: 1_000,
            clothes_hunger_every: 3,
            granary_slowdown: 5.0,
            meat_yield: 2,
            pasture_feed: 2,
            meat_rot_steps: 600,
            fert_grow_factor: 0.5,
            harvest_waits: true,
            weigh_buildings: true,
            // As long as a lease (10 crop cycles).
            building_life: 4_000,
            meat_trade: true,
            careful_births: true,
            // Ten years.
            careful_birth_memory: 1_000,
            fiat: false,
            fiat_start_coins: 10,
            inflation_percent: 2,
            year_steps: 100,
            starting_credit: 0.5,
            claim_by_labor: true,
            farm_share: 0.5,
            // Five years.
            land_lapse_steps: 500,
        }
    }
}
