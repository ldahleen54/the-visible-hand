//! The simulation. No graphics, no I/O: a step in, a new world state out.
//!
//! Rules are described for people in DESIGN.md; this file is the implementation.

use std::cmp::Reverse;

use crate::config::Config;
use crate::game::Priority;
use crate::rng::Rng;

/// "Nobody" for owner, planter and parent fields, and "nowhere" for tiles.
pub const NONE: u32 = u32::MAX;
/// Coins and prices (v1.14: 64-bit, so fiat money can grow for 1,500 years without overflowing).
pub type Coins = u64;
pub const HISTORY_EVERY: u32 = 500;

/// Goods traded at the market, used as indexes into price arrays.
/// The only thing people eat: bread, baked from wheat. Named
/// FOOD because everything that's about eating uses it.
pub const FOOD: usize = 0;
pub const WOOD: usize = 1;
pub const FERT: usize = 2;
/// What farms grow. It can't be eaten until a bakery turns it into bread.
pub const WHEAT: usize = 3;
/// A spare basket, carried to market and sold like a good. A basket in use isn't a unit.
pub const BASKET: usize = 4;
/// Dug at a mine on an iron deposit. Goes into tools.
pub const IRON: usize = 5;
/// Tools: made at a workshop from iron and wood. A spare one is a unit like a spare
/// basket; the one in use isn't. An axe makes cutting trees much quicker, a hoe preparing a field.
pub const AXE: usize = 6;
pub const HOE: usize = 7;
/// Raw meat from animals. It can't be eaten until it's cooked at a bakery, like wheat.
pub const MEAT: usize = 8;
/// Mined from salt deposits: cures raw meat so it keeps far longer.
pub const SALT: usize = 9;
/// Raw meat cured with salt. Still has to be cooked at a bakery, but keeps ten times as long.
pub const CURED: usize = 10;
/// Grown on flax fields, woven into clothes at a workshop. Keeps.
pub const FLAX: usize = 11;
/// Spare clothes. The set being worn isn't a unit, like a basket in
/// use. People wearing clothes get hungry more slowly (warmth).
pub const CLOTHES: usize = 12;
pub const GOODS: usize = 13;

/// What was true of each person at the moment they starved: who starves, and why.
pub const STARVE_CENSUS: [&str; 16] = [
    "a child",
    "holding raw food (wheat or meat)",
    "with crops growing",
    "with a ripe crop they could harvest",
    "with family food stored in view",
    "while bread was for sale",
    "able to afford the cheapest bread",
    "with a family bakery in view",
    "on a shopping trip",
    "farming (harvest, plant, claim)",
    "idle or wandering",
    "baking",
    "carrying or fetching",
    "doing something else",
    "while a relative held spare food",
    "owning land with nothing planted",
];
pub const GOOD_NAMES: [&str; GOODS] =
    ["bread", "wood", "fertilizer", "wheat", "basket", "iron", "axe", "hoe", "meat", "salt", "cured meat", "flax", "clothes"];
/// The two tools, for loops and per-tool stats (index 0 = axe, 1 = hoe).
pub const TOOLS: [usize; 2] = [AXE, HOE];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Starvation,
    OldAge,
}

/// One unit of something that can be carried or stored. Food carries the step it rots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// Bread.
    Food(u32),
    Wood,
    /// From animal farms. Rots too, but much slower than food.
    Fertilizer(u32),
    /// From farms; keeps longer than bread.
    Wheat(u32),
    /// A spare basket being carried (to sell, or to use once the one in use is gone).
    Basket,
    Iron,
    /// Spare tools (to sell, store, or use once the one in use breaks).
    Axe,
    Hoe,
    /// Raw meat; rots faster than wheat.
    Meat(u32),
    Salt,
    /// Cured (salted) meat.
    Cured(u32),
    Flax,
    /// A spare set of clothes (to sell, store, or wear once the set being worn is gone).
    Clothes,
}

impl Unit {
    pub fn good(self) -> usize {
        match self {
            Unit::Food(_) => FOOD,
            Unit::Wood => WOOD,
            Unit::Fertilizer(_) => FERT,
            Unit::Wheat(_) => WHEAT,
            Unit::Basket => BASKET,
            Unit::Iron => IRON,
            Unit::Axe => AXE,
            Unit::Hoe => HOE,
            Unit::Meat(_) => MEAT,
            Unit::Salt => SALT,
            Unit::Cured(_) => CURED,
            Unit::Flax => FLAX,
            Unit::Clothes => CLOTHES,
        }
    }

    /// When it rots, or NONE if never.
    pub fn expiry(self) -> u32 {
        match self {
            Unit::Food(e) | Unit::Fertilizer(e) | Unit::Wheat(e) | Unit::Meat(e) | Unit::Cured(e) => e,
            Unit::Wood | Unit::Basket | Unit::Iron | Unit::Axe | Unit::Hoe | Unit::Salt | Unit::Flax | Unit::Clothes => NONE,
        }
    }

    fn rotten(self, step: u32) -> bool {
        self.expiry() <= step
    }

    fn of(good: usize, expiry: u32) -> Unit {
        match good {
            FOOD => Unit::Food(expiry),
            FERT => Unit::Fertilizer(expiry),
            WHEAT => Unit::Wheat(expiry),
            BASKET => Unit::Basket,
            IRON => Unit::Iron,
            AXE => Unit::Axe,
            HOE => Unit::Hoe,
            MEAT => Unit::Meat(expiry),
            SALT => Unit::Salt,
            CURED => Unit::Cured(expiry),
            FLAX => Unit::Flax,
            CLOTHES => Unit::Clothes,
            _ => Unit::Wood,
        }
    }
}

/// What a tile is used for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Empty,
    Farm,
    Arboretum,
    Workshop,
    /// A shed, for storage. Until 100 wood has been delivered it's
    /// a building site.
    Shed,
    /// An animal farm: animals produce fertilizer.
    Pasture,
    /// Turns wheat into bread. Free to set up for now.
    Bakery,
    /// A shop: the owner posts a buy price and a higher sell price for each good, and
    /// anyone can sell to it or buy from it. Free to set up, like a bakery.
    Store,
    /// A mine, only on a tile with a deposit: it gives iron or salt, whichever the tile
    /// holds. Free to set up; digging is work.
    Mine,
    /// A shed for wheat only, where it rots more slowly. Built from wood like a shed.
    Granary,
    /// A field growing flax for clothes. Planted and harvested like wheat.
    Flax,
}

impl Kind {
    /// Land that grows something (a crop, trees, animals or flax), or could.
    pub fn is_field(self) -> bool {
        matches!(self, Kind::Empty | Kind::Farm | Kind::Arboretum | Kind::Pasture | Kind::Flax)
    }
}

/// A shed tile's state.
#[derive(Clone, Debug, Default)]
pub struct Shed {
    /// Built once `shed_wood` has been delivered; until then this counts the wood so far.
    pub built: bool,
    pub wood: u32,
    /// Stored units. Holds 100, plus 9 more for every basket stored in it (a basket takes one
    /// place and holds 10, so 100 baskets = 1,000 units).
    pub units: Vec<Unit>,
    pub baskets: u32,
    /// Step the site was started or last got wood, so a stalled site can be given up.
    pub last_work: u32,
}

impl Shed {
    pub fn capacity(&self, cfg: &Config) -> usize {
        cfg.shed_places as usize + self.baskets as usize * (cfg.basket_capacity - 1)
    }

    pub fn room(&self, cfg: &Config) -> usize {
        if self.built { self.capacity(cfg).saturating_sub(self.units.len()) } else { 0 }
    }

    pub fn count(&self, good: usize) -> usize {
        self.units.iter().filter(|u| u.good() == good).count()
    }
}

/// Personality, each trait 0.0..=1.0. Children inherit their parent's with small mutations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Traits {
    /// How often the NPC does its top priority instead of something further down the list.
    pub discipline: f32,
    /// Markup when selling.
    pub greed: f32,
    /// Eats earlier and keeps more food in reserve.
    pub caution: f32,
    /// How much land it wants.
    pub ambition: f32,
    /// How many children it wants.
    pub family: f32,
}

impl Traits {
    fn random(rng: &mut Rng) -> Self {
        Traits {
            discipline: rng.f32(),
            greed: rng.f32(),
            caution: rng.f32(),
            ambition: rng.f32(),
            family: rng.f32(),
        }
    }

    fn inherit(&self, rng: &mut Rng) -> Self {
        let mut m = |v: f32| (v + rng.range(-0.1, 0.1)).clamp(0.0, 1.0);
        Traits {
            discipline: m(self.discipline),
            greed: m(self.greed),
            caution: m(self.caution),
            ambition: m(self.ambition),
            family: m(self.family),
        }
    }

    /// Chance of taking each option on the priority list, from the top.
    pub fn top_choice_chance(&self) -> f32 {
        0.55 + 0.4 * self.discipline
    }

    pub fn hungry_below(&self, cfg: &Config) -> u32 {
        (cfg.hunger_max as f32 * (0.3 + 0.3 * self.caution)) as u32
    }

    pub fn food_reserve(&self) -> usize {
        1 + (self.caution * 3.0).round() as usize
    }

    pub fn target_tiles(&self) -> usize {
        1 + (self.ambition * 5.0).round() as usize
    }

    pub fn wanted_children(&self) -> usize {
        (self.family * 3.0).round() as usize
    }

    pub fn markup(&self) -> f32 {
        1.0 + 0.5 * self.greed
    }
}

/// What an NPC is busy with. It keeps a task until it's done or no longer possible, then decides
/// again; that stops it changing its mind every step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    Idle,
    Harvest(u32),
    Plant(u32),
    Claim(u32),
    /// Carry surplus to the market; `wood` and `wheat` say whether those are surplus too.
    Sell { wood: bool, wheat: bool },
    Buy { good: u8, want: u8, waited: u16 },
    Feed(u32),
    Wander(u32),
    /// Pick up `good` at `from` (NONE: already carrying it), then put it down at `to` (NONE: keep
    /// it). Used for fetching stored food, delivering wood to a workshop and tidying up.
    Haul { from: u32, to: u32, good: u8, picked: bool },
    /// Put surplus down at a storage tile; `wood` and `wheat` say whether those are surplus too.
    Store { to: u32, wood: bool, wheat: bool },
    GetBasket(u32),
    Craft(u32),
    /// Go to the market and pay the next rent on this tile.
    PayRent(u32),
    /// Go to the market and rent or buy land from the offers there.
    SeekLand { waited: u16 },
    /// Go to the market and advertise this tile for rent or for sale.
    Offer { tile: u32, sale: bool },
    /// Go to the market and post a job for their idle fields.
    PostJob,
    /// Go to the market and take the best-paid job on the board.
    SeekJob,
    /// Turn wheat in hand into bread at this bakery, one loaf every `bake_steps`.
    Bake { at: u32, progress: u16 },
    /// Carry the employer's wheat to this tile of theirs (or the market, to sell in their name).
    Deliver(u32),
    /// Go to the market and offer spare coins as a loan.
    OfferLoan,
    /// Sell surplus to this store (it buys at its posted price).
    SellAtStore { at: u32, wood: bool, wheat: bool },
    /// Buy `want` of `good` at this store.
    BuyAtStore { at: u32, good: u8, want: u8 },
    /// A trader's trip: buy `good` at store `from`, then sell it to store `to`.
    Trade { from: u32, to: u32, good: u8, bought: bool },
    /// Dig iron at this mine, one unit every `mine_steps`, until their hands are full.
    Mine { at: u32, progress: u16 },
    /// Make an axe or a hoe (`tool` is AXE or HOE) at this workshop.
    CraftTool { at: u32, tool: u8 },
    /// Weave a set of clothes from flax at this workshop.
    CraftClothes(u32),
    /// Put on a spare set kept here (workshop stock, shed, shelf or ground). Needs no free hand.
    GetClothes(u32),
    /// Cure raw meat in hand with salt in hand, one every `cure_steps` (salting meat).
    Cure { progress: u16 },
}

/// One branch of the decision tree that is possible right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Eat,
    Fetch(u32),
    /// Put down what's in hand (not food) to free the hands for food.
    FreeHands,
    Feed(u32),
    Harvest(u32),
    BuyFood,
    Sell { wood: bool, wheat: bool },
    Store { to: u32, wood: bool, wheat: bool },
    SetUp(u32, Kind),
    Craft(u32),
    Plant(u32),
    Claim(u32),
    GetBasket(u32),
    StockUp,
    Reproduce,
    DeliverWood { from: u32, to: u32 },
    BuyWood(u8),
    BuyFertilizer,
    PostJob,
    SeekJob,
    Bake(u32),
    SetUpBakery(u32),
    FetchWheat(u32),
    BuyWheat,
    /// Take a finished basket from the family workshop to sell.
    FetchBasket(u32),
    BuyBasket,
    Deliver(u32),
    OfferLoan,
    SellAtStore { at: u32, wood: bool, wheat: bool },
    SetUpStore(u32),
    Trade { from: u32, to: u32, good: u8 },
    Mine(u32),
    CraftTool(u32, u8),
    DeliverIron { from: u32, to: u32 },
    BuyIron(u8),
    /// Pick up a spare tool (AXE or HOE) from family storage or the workshop's stock.
    FetchTool(u32, u8),
    BuyTool(u8),
    CraftClothes(u32),
    DeliverFlax { from: u32, to: u32 },
    BuyFlax(u8),
    /// Pick up spare clothes from family storage or the workshop's stock (to sell).
    FetchClothes(u32),
    /// Go and put on a spare set kept on family land.
    GetClothes(u32),
    BuyClothes,
    Cure,
    FetchSalt(u32),
    BuySalt,
    FetchCured(u32),
    /// Raw meat to cook: picked up from family storage, or bought (v1.13).
    FetchMeat(u32),
    BuyMeat,
    Tidy { from: u32, to: u32, good: u8 },
    PayRent(u32),
    SeekLand,
    Offer { tile: u32, sale: bool },
    Wander(u32),
}

#[derive(Clone, Debug)]
pub struct Npc {
    pub id: u32,
    pub alive: bool,
    pub pos: u32,
    pub hunger: u32,
    pub age: u32,
    pub lifespan: u32,
    pub coins: Coins,
    /// What they're holding: one unit, or up to a basket's worth if `basket`.
    pub carried: Vec<Unit>,
    pub basket: bool,
    pub traits: Traits,
    /// What it thinks one unit of each good is worth, learned from trades.
    pub price_belief: [f32; GOODS],
    /// What it thinks one rent payment for a tile is worth, and a whole tile, learned from deals.
    pub rent_belief: f32,
    pub land_belief: f32,
    /// Tiles it rents from someone else.
    pub rented: Vec<u32>,
    /// As a landlord: the lowest family credit it accepts. Starts from caution; rises with every
    /// missed payment it suffers, eases with every payment received.
    pub min_credit: f32,
    pub parent: u32,
    pub children: Vec<u32>,
    /// The founder this NPC descends from, however many generations back.
    pub lineage: u32,
    /// Current family (index into `Sim::families`). Born into the parent's family; when a parent
    /// dies, each of their living children starts a new family with their own descendants.
    pub family: u32,
    pub generation: u32,
    pub owned: Vec<u32>,
    /// Tiles where this NPC has a crop or trees growing.
    pub crops: Vec<u32>,
    pub task: Task,
    /// Set while deciding: the family's workshop order or shed site is waiting for wood.
    pub wants_wood: bool,
    /// Job contract: who they work for (NONE if nobody), until when, and the wage per unit of food
    /// harvested for the employer.
    pub employer: u32,
    pub job_until: u32,
    pub wage: Coins,
    /// Wheat in hand that belongs to someone else: a hired hand carrying the employer's harvest
    /// to the employer's storage (or to market in the employer's name). `held` units of what they
    /// carry are `held_for`'s, not theirs to sell or keep (no stealing).
    pub held_for: u32,
    pub held: u32,
    /// Has a loan being repaid (one at a time).
    pub in_debt: bool,
    /// Tools in use (index 0 = axe, 1 = hoe), like the basket in use.
    pub tools: [bool; 2],
    /// Steps of work done so far on the current chop or field (axes and hoes make it quicker).
    pub work: u16,
    /// Set while deciding: the family workshop is waiting for iron, so iron in hand isn't for sale.
    pub keep_iron: bool,
    /// Set while deciding: they'd use salt (they raise animals or hold raw meat), so it isn't for sale.
    pub keep_salt: bool,
    /// The step the clothes they're wearing wear out; 0 if they wear none.
    pub clothes_until: u32,
    /// Set while deciding: the family workshop is waiting for flax (so flax in hand isn't for
    /// sale), and none is lying around (so they'd plant some).
    pub keep_flax: bool,
    pub wants_flax: bool,
    pub last_birth: u32,
    pub death: Option<(u32, Cause)>,
}

impl Npc {
    pub fn capacity(&self, cfg: &Config) -> usize {
        if self.basket { cfg.basket_capacity } else { 1 }
    }

    pub fn room(&self, cfg: &Config) -> usize {
        self.capacity(cfg).saturating_sub(self.carried.len())
    }

    pub fn count(&self, good: usize) -> usize {
        self.carried.iter().filter(|u| u.good() == good).count()
    }

    /// Takes one unit of a good: the one that rots soonest.
    fn take(&mut self, good: usize) -> Option<Unit> {
        let k = self
            .carried
            .iter()
            .enumerate()
            .filter(|(_, u)| u.good() == good)
            .min_by_key(|(_, u)| u.expiry())
            .map(|(k, _)| k)?;
        Some(self.carried.swap_remove(k))
    }

    /// Fertilizer kept for the next crops: two with a basket; none without one, since a single
    /// unit would fill their hands.
    pub fn fert_keep(&self) -> usize {
        if self.basket { 2 } else { 0 }
    }

    /// Food it keeps rather than sells: its reserve, but no more than it can hold.
    pub fn reserve(&self, cfg: &Config) -> usize {
        self.traits.food_reserve().min(self.capacity(cfg))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Tile {
    pub owner: u32,
    pub kind: Kind,
    pub crop_planter: u32,
    pub crop_planted: u32,
    /// The crop growing here was planted with fertilizer (ripens faster).
    pub fertilized: bool,
    /// An iron deposit: the tile can be made a mine. Set at world creation; never runs out.
    pub ore: bool,
    /// A salt deposit, likewise (never on the same tile as iron).
    pub salt: bool,
    /// Units of the ripe crop already brought in. A harvest takes what the harvester has room
    /// for and leaves the rest standing (harvests shouldn't throw wheat away).
    pub taken: u8,
}

/// What lies on a tile: one loose unit, or a placed basket holding up to 10.
#[derive(Clone, Debug, Default)]
pub struct Ground {
    pub basket: bool,
    pub items: Vec<Unit>,
}

impl Ground {
    pub fn capacity(&self, cfg: &Config) -> usize {
        if self.basket { cfg.basket_capacity } else { 1 }
    }

    pub fn room(&self, cfg: &Config) -> usize {
        self.capacity(cfg).saturating_sub(self.items.len())
    }

    pub fn count(&self, good: usize) -> usize {
        self.items.iter().filter(|u| u.good() == good).count()
    }
}

/// A workshop tile's state. It makes baskets for its family.
#[derive(Clone, Copy, Debug, Default)]
pub struct Workshop {
    /// Wood delivered toward the next basket.
    pub wood: u32,
    /// Steps of work done on the current basket.
    pub progress: u32,
    /// Finished baskets waiting to be picked up (when the tile's ground already holds one).
    pub finished: u32,
    /// Iron delivered toward the next tool, steps of work on it, and finished tools in stock
    /// (index 0 = axes, 1 = hoes).
    pub iron: u32,
    pub tool_progress: u32,
    pub tools: [u32; 2],
    /// Flax delivered toward the next set of clothes, steps of work on it, finished sets in stock.
    pub flax: u32,
    pub cloth_progress: u32,
    pub clothes: u32,
}

/// One unit for sale at the market. The seller is paid wherever they are.
#[derive(Clone, Copy, Debug)]
pub struct Listing {
    pub seller: u32,
    pub good: u8,
    pub price: Coins,
    /// When it rots (food), or never (NONE).
    pub expiry: u32,
    pub repriced_at: u32,
}

/// A lease on one tile (made at the market, all the same length, rent due every 2/10 of it,
/// paid at the market by anyone in the family, no eviction before it ends).
#[derive(Clone, Copy, Debug)]
pub struct Lease {
    /// NONE when the tile isn't leased.
    pub tenant: u32,
    /// Coins per payment.
    pub rent: Coins,
    pub start: u32,
    /// Payments accounted for so far, paid or missed.
    pub settled: u32,
    pub paid: u32,
    pub missed: u32,
}

impl Default for Lease {
    fn default() -> Self {
        Lease { tenant: NONE, rent: 0, start: 0, settled: 0, paid: 0, missed: 0 }
    }
}

/// Land advertised at the market, for rent (price per payment) or for sale.
#[derive(Clone, Copy, Debug)]
pub struct LandOffer {
    pub tile: u32,
    pub owner: u32,
    pub price: Coins,
    /// The lowest family credit the landlord accepts (rent offers).
    pub min_credit: f32,
    pub listed_at: u32,
    pub repriced_at: u32,
}

/// A job posted at the market: a landowner with idle fields hires someone to
/// farm them for coins. `wage` is per unit of food the hired hand harvests for them.
#[derive(Clone, Copy, Debug)]
pub struct JobOffer {
    pub employer: u32,
    pub wage: Coins,
    pub posted_at: u32,
    pub repriced_at: u32,
}

/// Coins offered for lending at the market. `rate` is the interest
/// on the whole loan: borrow 100 at 0.10 and repay 110 over the installments.
#[derive(Clone, Copy, Debug)]
pub struct LoanOffer {
    pub lender: u32,
    pub amount: Coins,
    pub rate: f32,
    pub posted_at: u32,
    pub repriced_at: u32,
}

/// A loan being repaid: `installments` payments, one due every `payment_period` steps, paid
/// automatically from the borrower's coins. A missed payment is added to the next one; missing
/// `default_after` in a row is a default.
#[derive(Clone, Copy, Debug)]
pub struct Loan {
    pub lender: u32,
    pub borrower: u32,
    pub principal: Coins,
    pub total_due: Coins,
    pub installment: Coins,
    pub repaid: Coins,
    pub next_due: u32,
    pub missed_in_row: u32,
}

/// A family: a founder, or a child whose parent died, plus their descendants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Family {
    /// Who started it: a founder at world start, or a child at their parent's death.
    pub head: u32,
    pub founded: u32,
    /// The family it split from (NONE for founders).
    pub parent_family: u32,
    /// Members who starved since the family was founded.
    pub starved: u32,
    /// Members who died of old age since the family was founded.
    pub died_old: u32,
    /// Kept by the market (no paper needed): 1.0 is spotless, 0.0 is the worst; every family
    /// starts at 0.5. Missed rent lowers it for the whole family; paying on time
    /// slowly raises it.
    pub credit: f32,
    /// Has a member ever defaulted on a loan? Lenders never lend to such a family. A new
    /// family starts clean, like credit.
    pub defaulted: bool,
    /// What the family has seen lately, for weighing buildings against farming (v1.12).
    pub seen: Experience,
    /// When a member last starved (NONE: not since the family's line began). Passed down like
    /// `seen`: careful parents remember hunger in the family they grew up in.
    pub last_starved: u32,
}

/// The building kinds, in the order `Stats::buildings_started` counts them.
pub const BUILDINGS: [Kind; 6] = [Kind::Workshop, Kind::Shed, Kind::Granary, Kind::Bakery, Kind::Mine, Kind::Store];

/// How long a family remembers: experience fades with this time constant (5 crop cycles).
pub const MEMORY_STEPS: f32 = 2_000.0;

/// A running total that fades with time, so it tracks a recent rate: per step, about
/// `value / MEMORY_STEPS`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ledger {
    sum: f32,
    at: u32,
}

impl Ledger {
    pub fn add(&mut self, x: f32, step: u32) {
        self.sum = self.value(step) + x;
        self.at = step;
    }

    pub fn value(&self, step: u32) -> f32 {
        self.sum * (-(step.saturating_sub(self.at) as f32) / MEMORY_STEPS).exp()
    }

    /// The recent rate, per `cycle` steps.
    pub fn per(&self, step: u32, cycle: u32) -> f32 {
        self.value(step) * cycle as f32 / MEMORY_STEPS
    }
}

/// A family's recent experience (v1.12), for the opportunity cost of not farming. Each building is weighed by what the family has actually seen, not by a rule.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Experience {
    /// Wheat and raw meat the family harvested (units): what a bakery would turn into food.
    pub raw_food: Ledger,
    /// The family's wheat that rotted, in hand or on its land (units): what a granary would save.
    pub wheat_rotted: Ledger,
    /// Goods lost for want of a place to put them (coins, at the loser's estimate): what a shed
    /// would save.
    pub no_room: Ledger,
    /// Coins the family spent or took in at other families' stores, plus what members offered
    /// for goods nobody sold them (the wanted board): the business a store of their own would
    /// keep the margin on.
    pub store_business: Ledger,
    /// Iron, then salt, the family used, bought or sold (units): what a mine would supply.
    pub mineral: [Ledger; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    pub step: u32,
    pub population: u32,
    pub starved: u64,
    pub deaths: u64,
    pub rent_paid: u64,
    pub rent_missed: u64,
}

/// One row per finished year, for the charts screen. Totals are for that year except `starved`,
/// which is the running total (the charts take the difference).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct YearRecord {
    pub population: u32,
    pub stores: u32,
    pub trade: u64,
    pub real_trade: u64,
    pub price_index_ppm: u64,
    pub starved: u64,
    /// Items screen: how many of each good exist in the whole town at year end,
    /// and each good's average sale price that year in millionths of a coin (0: none sold).
    pub supply: [u64; GOODS],
    pub price_ppm: [u64; GOODS],
}

/// What a family has across all its land, refreshed every 10 steps so decisions can use
/// family-wide facts (is all our storage full? are we short of food?) without a costly search.
#[derive(Clone, Copy, Debug, Default)]
pub struct FamilyState {
    pub members: u32,
    pub coins: u64,
    pub tiles: u32,
    pub food_held: u32,
    pub food_stored: u32,
    /// Free places on family land: in sheds, placed baskets, or loose spots on open land.
    pub storage_room: u32,
    pub shed_sites: u32,
    pub sheds: u32,
    /// Coins plus land at the going price.
    pub wealth: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FamilySummary {
    pub members: u32,
    pub children: u32,
    pub coins: u64,
    pub tiles: u32,
    pub food: u32,
    pub wood: u32,
    pub baskets: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub births: u64,
    pub deaths_starved: u64,
    pub deaths_old_age: u64,
    pub births_blocked_by_cap: u64,
    pub trades: [u64; GOODS],
    pub last_price: [Coins; GOODS],
    /// Starved while still holding coins (couldn't or didn't buy).
    pub starved_with_coins: u64,
    /// Starved owning no land.
    pub starved_landless: u64,
    /// Fiat (v1.14): coins minted and handed to the poorest 10%.
    pub coins_minted: u64,
    /// Counts for each line of `STARVE_CENSUS`.
    pub starve_census: [u64; 16],
    // Accounting, so tests can prove nothing appears or vanishes unaccounted.
    pub food_created: u64,
    pub food_eaten: u64,
    pub food_lost: u64,
    pub wood_created: u64,
    pub wood_used: u64,
    pub wood_lost: u64,
    pub fert_created: u64,
    pub fert_used: u64,
    pub fert_lost: u64,
    pub wheat_created: u64,
    /// Wheat baked into bread.
    pub wheat_baked: u64,
    pub wheat_lost: u64,
    pub baskets_made: u64,
    pub baskets_lost: u64,
    /// Flax grown, woven and lost; clothes made, worn out, and lost (with their wearer at death,
    /// or otherwise).
    pub flax_created: u64,
    pub flax_used: u64,
    pub flax_lost: u64,
    pub clothes_made: u64,
    pub clothes_worn_out: u64,
    pub clothes_lost: u64,
    pub sheds_built: u64,
    pub sheds_torn_down: u64,
    pub jobs_taken: u64,
    /// Units of food hired hands harvested for employers, and the coins paid for them.
    pub hired_food: u64,
    pub wages_paid: u64,
    /// Jobs that ended because the employer couldn't pay.
    pub jobs_unpaid: u64,
    pub last_wage: Coins,
    pub loans_made: u64,
    pub loans_repaid: u64,
    pub loans_defaulted: u64,
    /// Loans closed because the borrower died (estate paid what it could) or the lender died
    /// without heirs (forgiven).
    pub loans_closed_at_death: u64,
    /// Coins lent, and coins paid back, over all loans that have closed (for lenders' profit).
    pub lent_closed: u64,
    pub repaid_closed: u64,
    pub lent_total: u64,
    pub loan_payments_missed: u64,
    /// Value collected from defaulting families (at market prices when taken), how many defaults
    /// were fully covered, and tiles taken.
    pub seized_value: u64,
    /// Units stores bought from sellers, units they sold to buyers, trips where a trader bought at
    /// one store to sell at another, stores opened and closed.
    pub store_bought: u64,
    pub store_sold: u64,
    pub store_trades_coins: u64,
    pub arbitrage_trips: u64,
    pub stores_opened: u64,
    pub stores_closed: u64,
    pub defaults_made_whole: u64,
    pub tiles_seized: u64,
    /// Iron dug, used in tools, lost; tools made, broken and lost (index 0 = axes, 1 = hoes).
    pub iron_created: u64,
    pub iron_used: u64,
    pub iron_lost: u64,
    pub tools_made: [u64; 2],
    pub tools_broken: [u64; 2],
    pub tools_lost: [u64; 2],
    /// Trees cut and fields prepared, and how many of each with the tool.
    pub chops: u64,
    pub chops_with_axe: u64,
    pub tilled: u64,
    pub tilled_with_hoe: u64,
    pub mines_opened: u64,
    /// Raw meat from animals, cooked, lost; wheat fed to animals.
    pub meat_created: u64,
    pub meat_cooked: u64,
    pub meat_lost: u64,
    pub wheat_fed: u64,
    /// Salt dug, used in curing, lost; meat cured, cured meat cooked and lost; granaries built.
    pub salt_created: u64,
    pub salt_used: u64,
    pub salt_lost: u64,
    pub meat_cured: u64,
    pub cured_cooked: u64,
    pub cured_lost: u64,
    pub granaries_built: u64,
    /// Where wheat rotted: in hands, on the ground, in sheds or granaries, on store shelves.
    pub wheat_rot_where: [u64; 4],
    /// Harvested units lost on the spot because there was no room in hand or on the tile.
    pub harvest_wasted: [u64; GOODS],
    /// Units of ripe crops left standing in the field because the harvester had no room (v1.12),
    /// and of those, units that then rotted there.
    pub harvest_left_standing: u64,
    /// Buildings put up, by kind (in `BUILDINGS` order).
    pub buildings_started: [u64; 6],
    pub harvest_rotted_standing: u64,
    /// Food handed to a hungry relative who wasn't a young child (wider family support).
    pub kin_fed: u64,
    pub leases_signed: u64,
    pub leases_renewed: u64,
    pub leases_ended: u64,
    /// Tiles that went back to being free after sitting unused (use it or lose it).
    pub land_lapsed: u64,
    pub rent_paid: u64,
    pub rent_missed: u64,
    pub land_sales: u64,
    pub last_land_price: Coins,
    /// Ripe crops left in the field until they rotted (never became food).
    pub crops_rotted: u64,
    /// Trade: completed transactions only, where coins actually changed
    /// hands: goods sold, wages, rent and loan payments when paid, loans handed over, land
    /// bought. Listings and amounts owed don't count; neither do gifts, inheritance or minting.
    pub trade_deals: u64,
    pub trade_coins: u64,
    /// (deals, coins) in the year so far, and in the last full year.
    pub trade_this_year: (u64, u64),
    pub trade_last_year: (u64, u64),
    /// Price index (CPI), to measure real trade volume.
    /// (units, coins) of each good sold this year and last, for the index's prices and weights.
    pub goods_this_year: [(u64, u64); GOODS],
    pub goods_last_year: [(u64, u64); GOODS],
    /// The last full year's price level in millionths, Year 1 = 1,000,000 (0 until a year ends).
    pub price_index_ppm: u64,
    /// Each good's starting price (its average in the first year it sold), in millionths of a coin.
    pub base_price_ppm: [u64; GOODS],
    /// The last full year's trade in coins at Year 1 prices: real trade volume.
    pub real_trade_last_year: u64,
    /// Real trade summed over every full year (The Visible Hand's points come from it).
    pub real_trade_total: u64,
    /// Notices posted on the wanted board for each good (a buyer who found nobody selling).
    pub wanted_this_year: [u64; GOODS],
    pub wanted_last_year: [u64; GOODS],
}

impl Stats {
    /// Records one completed transaction of `coins` (nothing paid, no deal).
    fn trade(&mut self, coins: Coins) {
        if coins == 0 {
            return;
        }
        self.trade_deals += 1;
        self.trade_coins = self.trade_coins.saturating_add(coins);
        self.trade_this_year.0 += 1;
        self.trade_this_year.1 = self.trade_this_year.1.saturating_add(coins);
    }

    /// Records one unit of `good` sold for `coins`, for the price index. (`trade` counts the deal.)
    fn goods_sold(&mut self, good: usize, coins: Coins) {
        let g = &mut self.goods_this_year[good];
        g.0 += 1;
        g.1 = g.1.saturating_add(coins);
    }

    /// End of a year: last year's totals become the last full year, and the price index moves
    /// by how much last year's mix of goods would cost at this year's prices.
    fn end_year(&mut self) {
        self.wanted_last_year = std::mem::take(&mut self.wanted_this_year);
        let goods = std::mem::take(&mut self.goods_this_year);
        // Each good's starting price: its average in the first year it sold.
        for (base, &(q, c)) in self.base_price_ppm.iter_mut().zip(&goods) {
            if *base == 0 && q > 0 {
                *base = (c as u128 * 1_000_000 / q as u128).max(1) as u64;
            }
        }
        self.price_index_ppm = match price_level(&goods, &self.base_price_ppm) {
            Some(level) => (level * 1e6).round().max(1.0) as u64,
            // No goods sold this year: prices are taken as unchanged.
            None if self.price_index_ppm == 0 => 1_000_000,
            None => self.price_index_ppm,
        };
        self.goods_last_year = goods;
        self.trade_last_year = std::mem::take(&mut self.trade_this_year);
        self.real_trade_last_year =
            (self.trade_last_year.1 as u128 * 1_000_000 / self.price_index_ppm as u128).min(u64::MAX as u128) as u64;
        self.real_trade_total += self.real_trade_last_year;
    }
}

/// The price level (1.0 = starting prices, 2.0 = twice as dear): what this year's goods cost,
/// against what the same goods would have cost at each good's starting price. Not chained from
/// year to year, so it can't drift: a chained version, with thin trade and bouncing prices, fell to
/// 0.001 in 300 years. None when no good with a starting price sold.
pub fn price_level(goods: &[(u64, u64)], base_ppm: &[u64]) -> Option<f64> {
    let (mut now, mut then) = (0.0, 0.0);
    for (&(q, c), &base) in goods.iter().zip(base_ppm) {
        if q > 0 && base > 0 {
            now += c as f64;
            then += q as f64 * base as f64 / 1e6;
        }
    }
    (then > 0.0).then(|| now / then)
}

/// What a person can see within `claim_radius` when deciding. Local knowledge, and it keeps the
/// cost of a decision bounded no matter how big the town grows.
#[derive(Default)]
struct View {
    /// Nearest tile with food it may take (family land or unowned land).
    stored_food: Option<u32>,
    /// Food lying on family land in view (counts as wealth for having children).
    family_food: usize,
    /// Nearest family tile with room to put something down (a basket preferred).
    storage_room: Option<u32>,
    /// Nearest loose unit on family land (not in a basket), for tidying.
    loose: Option<(u32, usize)>,
    /// Nearest placed basket on family land with room.
    basket_room: Option<u32>,
    /// Nearest family workshop still short of wood, and how much it needs.
    workshop_needs_wood: Option<(u32, u32)>,
    /// Nearest family workshop with enough wood to make a basket.
    workshop_ready: Option<u32>,
    /// Nearest place to pick up a basket: a workshop's finished stock or an empty placed basket.
    basket_source: Option<u32>,
    /// Nearest wood lying on family or unowned land (not at a workshop).
    stored_wood: Option<u32>,
    /// Nearest family shed still being built, and how much wood it still needs.
    shed_needs_wood: Option<(u32, u32)>,
    /// A family shed (built or being built) in view.
    family_shed: bool,
    family_workshop: bool,
    /// Nearest family bakery.
    bakery: Option<u32>,
    /// Nearest wheat on family or unowned land.
    stored_wheat: Option<u32>,
    /// Nearest family workshop with finished baskets in stock.
    workshop_stock: Option<u32>,
    /// Nearest family workshop of any kind (tools are made at this one).
    workshop: Option<u32>,
    /// Nearest iron on family or unowned land (not at a workshop).
    stored_iron: Option<u32>,
    /// Nearest spare axe and hoe on family land: on the ground, in a shed or in a workshop's stock.
    tool_stored: [Option<u32>; 2],
    /// Nearest family mine.
    mine: Option<u32>,
    /// Nearest salt and cured meat on family or unowned land.
    stored_salt: Option<u32>,
    stored_cured: Option<u32>,
    /// Nearest raw meat on family or unowned land (v1.13: bakers fetch it).
    stored_meat: Option<u32>,
    /// Nearest family granary with room, and whether the family has one (or a site) in view.
    granary_room: Option<u32>,
    family_granary: bool,
    /// Nearest family store with room on its shelves, and whether the family has a store in view.
    family_store: Option<u32>,
    family_shop: bool,
    /// Nearest flax on family or unowned land (not at a workshop).
    stored_flax: Option<u32>,
    /// Nearest spare clothes on family land: on the ground, in a shed or store, or a workshop's stock.
    clothes_stored: Option<u32>,
}

pub struct Sim {
    pub cfg: Config,
    /// Where each group of choices sits on the villagers' list (`game::ranks`; the player sets it).
    pub rank: [u8; crate::game::PRIORITY_COUNT],
    pub step: u32,
    pub rng: Rng,
    pub npcs: Vec<Npc>,
    pub tiles: Vec<Tile>,
    pub ground: Vec<Ground>,
    pub workshops: Vec<Workshop>,
    pub sheds: Vec<Shed>,
    /// Coins lying on each tile (dropped by NPCs who died without heirs).
    pub coin_piles: Vec<Coins>,
    pub market: u32,
    pub listings: Vec<Listing>,
    /// The "wanted" board: the highest price a buyer recently offered for each good and found
    /// nothing for sale, and when. Anyone at the market can see it.
    pub wanted: [(Coins, u32); GOODS],
    /// One lease slot per tile, and the tiles currently leased.
    pub leases: Vec<Lease>,
    pub active_leases: Vec<u32>,
    pub rent_offers: Vec<LandOffer>,
    pub sale_offers: Vec<LandOffer>,
    /// The job board at the market.
    pub job_offers: Vec<JobOffer>,
    /// Per tile: a store's stock, and the step it last bought or sold anything.
    pub shop_stock: Vec<Vec<Unit>>,
    pub shop_last_trade: Vec<u32>,
    /// Store tiles, refreshed every 10 steps, and the town's cheapest store ask and best store bid
    /// for each good (price, tile), for traders looking for a margin.
    pub stores: Vec<u32>,
    pub best_ask: [(Coins, u32); GOODS],
    pub best_bid: [(Coins, u32); GOODS],
    /// Loans offered at the market, and loans being repaid.
    pub loan_offers: Vec<LoanOffer>,
    pub loans: Vec<Loan>,
    /// Per tile: the step its bakery was set up or last baked a loaf.
    pub bakery_used: Vec<u32>,
    /// Per tile: the step its mine was opened or last dug.
    pub mine_used: Vec<u32>,
    /// Per tile: the last step the land was in use, and the owner it was last checked under (a
    /// new owner starts fresh). For use it or lose it.
    pub land_used: Vec<u32>,
    pub land_seen_owner: Vec<u32>,
    /// Per family: members who are hungry and hold no food, refreshed with `family_state`.
    pub hungry_kin: Vec<Vec<u32>>,
    /// Per tile: when it was offered for rent and for sale (NONE if not). Rebuilt every step from
    /// the offer lists, so checking a tile doesn't mean searching thousands of offers.
    pub offered_for_rent: Vec<u32>,
    pub offered_for_sale: Vec<u32>,
    /// How many offers at the front of each list are sorted cheapest first (sorted once a step;
    /// offers added since are at the end). Lets a search stop at the first offer that fits.
    rent_sorted: usize,
    sale_sorted: usize,
    /// The town's median family credit, refreshed every `HISTORY_EVERY` steps.
    pub credit_median: f32,
    pub alive: Vec<u32>,
    pub families: Vec<Family>,
    /// Per family (same index as `families`), refreshed every 10 steps.
    pub family_state: Vec<FamilyState>,
    /// A snapshot of the town every `HISTORY_EVERY` steps, for rates over time.
    pub history: Vec<Sample>,
    /// One row per finished year (charts of trade and prices).
    pub years: Vec<YearRecord>,
    pub stats: Stats,
    /// Coins created at world start. Every step must end with exactly this many in the world.
    pub total_coins: u64,
    /// Fiat (v1.14): coins to mint this year, set at the start of each year.
    pub mint_this_year: u64,
}

/// Removes what has rotted from a pile of units, counting each loss against its good.
fn rot_away(units: &mut Vec<Unit>, step: u32, stats: &mut Stats) {
    units.retain(|u| {
        if !u.rotten(step) {
            return true;
        }
        match u {
            Unit::Food(_) => stats.food_lost += 1,
            Unit::Fertilizer(_) => stats.fert_lost += 1,
            Unit::Wheat(_) => stats.wheat_lost += 1,
            Unit::Basket => stats.baskets_lost += 1,
            Unit::Meat(_) => stats.meat_lost += 1,
            Unit::Cured(_) => stats.cured_lost += 1,
            Unit::Wood | Unit::Iron | Unit::Axe | Unit::Hoe | Unit::Salt | Unit::Flax | Unit::Clothes => {}
        }
        false
    });
}

/// A unit taken out of a granary: what's left of its stretched life is shrunk back to normal speed.
fn out_of_granary(u: Unit, step: u32, slowdown: f32) -> Unit {
    match u {
        Unit::Wheat(e) => Unit::Wheat(step + ((e.saturating_sub(step)) as f32 / slowdown) as u32),
        other => other,
    }
}

fn l_tenant(t: u32, leases: &[Lease]) -> u32 {
    leases[t as usize].tenant
}

impl Sim {
    pub fn new(cfg: Config, seed: u64) -> Self {
        let n_tiles = cfg.width as usize * cfg.height as usize;
        let empty = Tile { owner: NONE, kind: Kind::Empty, crop_planter: NONE, crop_planted: 0, fertilized: false, ore: false, salt: false, taken: 0 };
        let mut sim = Sim {
            cfg,
            rank: crate::game::ranks(&crate::game::DEFAULT_ORDER),
            step: 0,
            rng: Rng::new(seed),
            npcs: Vec::new(),
            tiles: vec![empty; n_tiles],
            ground: vec![Ground::default(); n_tiles],
            workshops: vec![Workshop::default(); n_tiles],
            sheds: vec![Shed::default(); n_tiles],
            coin_piles: vec![0; n_tiles],
            market: 0,
            listings: Vec::new(),
            wanted: [(0, 0); GOODS],
            leases: vec![Lease::default(); n_tiles],
            active_leases: Vec::new(),
            rent_offers: Vec::new(),
            sale_offers: Vec::new(),
            job_offers: Vec::new(),
            bakery_used: vec![0; n_tiles],
            mine_used: vec![0; n_tiles],
            land_used: vec![0; n_tiles],
            land_seen_owner: vec![NONE; n_tiles],
            loan_offers: Vec::new(),
            loans: Vec::new(),
            shop_stock: vec![Vec::new(); n_tiles],
            shop_last_trade: vec![0; n_tiles],
            stores: Vec::new(),
            best_ask: [(0, NONE); GOODS],
            best_bid: [(0, NONE); GOODS],
            hungry_kin: Vec::new(),
            offered_for_rent: vec![NONE; n_tiles],
            offered_for_sale: vec![NONE; n_tiles],
            rent_sorted: 0,
            sale_sorted: 0,
            credit_median: 1.0,
            alive: Vec::new(),
            families: Vec::new(),
            family_state: Vec::new(),
            history: Vec::new(),
            years: Vec::new(),
            stats: Stats::default(),
            total_coins: 0,
            mint_this_year: 0,
        };
        sim.market = sim.idx(cfg.width as u32 / 2, cfg.height as u32 / 2);
        // Iron deposits, from their own dice so the rest of the world is the same seed for seed.
        let mut ore_rng = Rng::new(seed ^ 0x1205_0BE5_u64);
        for t in 0..n_tiles as u32 {
            if t != sim.market && ore_rng.chance(cfg.ore_share) {
                sim.tiles[t as usize].ore = true;
            }
        }
        // Salt deposits, from dice of their own too.
        let mut salt_rng = Rng::new(seed ^ 0x5A17_5A17_u64);
        for t in 0..n_tiles as u32 {
            if t != sim.market && salt_rng.chance(cfg.salt_share) && !sim.tiles[t as usize].ore {
                sim.tiles[t as usize].salt = true;
            }
        }
        for _ in 0..cfg.initial_npcs {
            let pos = loop {
                let t = sim.rng.below(n_tiles as u32);
                if t != sim.market {
                    break t;
                }
            };
            let traits = Traits::random(&mut sim.rng);
            let id = sim.spawn(pos, traits, None);
            let belief = sim.rng.range(30.0, 80.0);
            // Fiat (v1.14): few coins, and price estimates scaled to match, but never under a
            // coin: prices are whole coins, and estimates under half a coin round every offer to 0.
            let (coins, belief) = if cfg.fiat {
                (cfg.fiat_start_coins, (belief * cfg.fiat_start_coins as f32 / cfg.starting_coins as f32).max(1.0))
            } else {
                (cfg.starting_coins, belief)
            };
            let n = &mut sim.npcs[id as usize];
            n.coins = coins;
            n.price_belief = [belief; GOODS];
            // Fertilizer is only worth the extra food it grows: it starts at half the food
            // estimate (equal to food, animal farms looked best before anyone had traded, and the
            // founders raised animals instead of food). After that it's learned like any price.
            n.price_belief[FERT] = belief * 0.5;
            n.price_belief[MEAT] = belief * 0.8;
            n.price_belief[SALT] = belief * 0.5;
            n.price_belief[CURED] = belief * 0.8;
            // Wheat a little under bread (baking is work); a basket at the wood that goes into it.
            n.price_belief[WHEAT] = belief * 0.8;
            n.price_belief[BASKET] = belief * cfg.basket_wood as f32;
            // Iron at bread; a tool at half again what goes into it.
            n.price_belief[IRON] = belief;
            let tool = (cfg.tool_iron + cfg.tool_wood) as f32 * belief * 1.5;
            n.price_belief[AXE] = tool;
            n.price_belief[HOE] = tool;
            // Flax at a quarter loaf; clothes at about the bread they save over their life.
            // At half a loaf a flax field beat a wheat field before anyone had
            // traded, and the founders planted 458 of them in ten years.
            n.price_belief[FLAX] = belief * 0.25;
            n.price_belief[CLOTHES] = belief * cfg.clothes_wear_steps as f32
                / (cfg.clothes_hunger_every.max(1) * cfg.food_value) as f32;
            n.rent_belief = belief * 2.0;
            n.land_belief = n.rent_belief * 20.0;
            // A founder holds only what it can carry.
            let carry = (cfg.starting_food as usize).min(n.capacity(&cfg));
            for k in 0..carry as u32 {
                n.carried.push(Unit::Food(cfg.rot_steps / 2 + k * 50));
            }
            sim.stats.food_created += carry as u64;
        }
        sim.total_coins = sim.coins_in_world();
        sim
    }

    /// Adds an NPC with full hunger and nothing else; callers fill in what it starts with.
    fn spawn(&mut self, pos: u32, traits: Traits, parent: Option<u32>) -> u32 {
        let id = self.npcs.len() as u32;
        let span = self.cfg.lifespan_max - self.cfg.lifespan_min + 1;
        let lifespan = self.cfg.lifespan_min + self.rng.below(span);
        let (lineage, generation, belief, rent_b, land_b, family) = match parent {
            Some(p) => {
                let p = &self.npcs[p as usize];
                (p.lineage, p.generation + 1, p.price_belief, p.rent_belief, p.land_belief, p.family)
            }
            None => (id, 0, [50.0; GOODS], 100.0, 2_000.0, self.new_family(id, NONE)),
        };
        self.npcs.push(Npc {
            id,
            alive: true,
            pos,
            hunger: self.cfg.hunger_max,
            age: 0,
            lifespan,
            coins: 0,
            carried: Vec::new(),
            basket: false,
            traits,
            price_belief: belief,
            rent_belief: rent_b,
            land_belief: land_b,
            rented: Vec::new(),
            min_credit: 0.3 + 0.4 * traits.caution,
            parent: parent.unwrap_or(NONE),
            children: Vec::new(),
            lineage,
            family,
            generation,
            owned: Vec::new(),
            crops: Vec::new(),
            task: Task::Idle,
            wants_wood: false,
            employer: NONE,
            job_until: 0,
            wage: 0,
            held_for: NONE,
            held: 0,
            in_debt: false,
            tools: [false; 2],
            work: 0,
            keep_iron: false,
            keep_salt: false,
            clothes_until: 0,
            keep_flax: false,
            wants_flax: false,
            last_birth: 0,
            death: None,
        });
        self.alive.push(id);
        id
    }

    fn new_family(&mut self, head: u32, parent_family: u32) -> u32 {
        let id = self.families.len() as u32;
        // Every new family starts at the same credit, founders included; it isn't inherited.
        let credit = self.cfg.starting_credit;
        // Experience is passed down: a child who takes over knows what their parent's family saw.
        let (seen, last_starved) = if parent_family == NONE {
            (Experience::default(), NONE)
        } else {
            let p = &self.families[parent_family as usize];
            (p.seen, p.last_starved)
        };
        self.families.push(Family { head, founded: self.step, parent_family, starved: 0, died_old: 0, credit, defaulted: false, seen, last_starved });
        id
    }

    pub fn credit_of(&self, id: u32) -> f32 {
        self.families[self.npcs[id as usize].family as usize].credit
    }

    fn adjust_credit(&mut self, id: u32, delta: f32) {
        let f = self.npcs[id as usize].family as usize;
        self.families[f].credit = (self.families[f].credit + delta).clamp(0.0, 1.0);
    }

    /// Moves `head` and their living descendants who are still in `old` into a new family.
    fn split_family(&mut self, head: u32, old: u32) {
        let family = self.new_family(head, old);
        let mut stack = vec![head];
        while let Some(id) = stack.pop() {
            let n = &mut self.npcs[id as usize];
            if n.alive && n.family == old {
                n.family = family;
                stack.extend_from_slice(&n.children);
            }
        }
    }

    // ---- geometry ----

    pub fn idx(&self, x: u32, y: u32) -> u32 {
        y * self.cfg.width as u32 + x
    }

    pub fn xy(&self, t: u32) -> (u32, u32) {
        let w = self.cfg.width as u32;
        (t % w, t / w)
    }

    pub fn dist(&self, a: u32, b: u32) -> u32 {
        let (ax, ay) = self.xy(a);
        let (bx, by) = self.xy(b);
        ax.abs_diff(bx) + ay.abs_diff(by)
    }

    fn step_toward(&mut self, from: u32, to: u32) -> u32 {
        let (fx, fy) = self.xy(from);
        let (tx, ty) = self.xy(to);
        let move_x = if fx != tx && fy != ty { self.rng.chance(0.5) } else { fx != tx };
        if move_x {
            self.idx(if tx > fx { fx + 1 } else { fx - 1 }, fy)
        } else {
            self.idx(fx, if ty > fy { fy + 1 } else { fy - 1 })
        }
    }

    fn random_nearby(&mut self, pos: u32, r: u32) -> u32 {
        let (x, y) = self.xy(pos);
        let span = 2 * r + 1;
        let nx = (x as i64 + self.rng.below(span) as i64 - r as i64).clamp(0, self.cfg.width as i64 - 1);
        let ny = (y as i64 + self.rng.below(span) as i64 - r as i64).clamp(0, self.cfg.height as i64 - 1);
        self.idx(nx as u32, ny as u32)
    }

    // ---- queries ----

    /// Wheat going into a granary: what's left of its life is stretched by `granary_slowdown`.
    fn into_granary(&self, u: Unit) -> Unit {
        match u {
            Unit::Wheat(e) => {
                let left = e.saturating_sub(self.step) as f32 * self.cfg.granary_slowdown;
                Unit::Wheat(self.step.saturating_add(left as u32))
            }
            other => other,
        }
    }

    /// Is this the market tile, and is there a market? With no market (it only exists in the
    /// menu) the middle tile is ordinary land.
    pub fn is_market(&self, t: u32) -> bool {
        self.cfg.market && t == self.market
    }

    pub fn is_young(&self, id: u32) -> bool {
        self.npcs[id as usize].age < self.cfg.adult_age
    }

    pub fn crop_ripe(&self, t: u32) -> bool {
        let tile = &self.tiles[t as usize];
        tile.crop_planter != NONE && self.step - tile.crop_planted >= self.grow_time(t)
    }

    /// Steps until what's planted here is ready: shorter for a crop planted with fertilizer.
    pub fn grow_time(&self, t: u32) -> u32 {
        if self.tiles[t as usize].fertilized {
            (self.cfg.grow_steps as f32 * self.cfg.fert_grow_factor).round() as u32
        } else {
            self.cfg.grow_steps
        }
    }

    /// Farming rights: own land, plus a living parent's land while young.
    pub fn can_use(&self, id: u32, t: u32) -> bool {
        let tenant = self.leases[t as usize].tenant;
        if tenant != NONE {
            return tenant == id;
        }
        let owner = self.tiles[t as usize].owner;
        if owner == id {
            return true;
        }
        let parent = self.npcs[id as usize].parent;
        (owner != NONE && owner == parent && self.npcs[parent as usize].alive && self.is_young(id))
            || self.employed_on(id, t)
    }

    /// Has a job contract that's still running, with a living employer.
    pub fn has_job(&self, id: u32) -> bool {
        let n = &self.npcs[id as usize];
        n.employer != NONE && self.npcs[n.employer as usize].alive && self.step < n.job_until
    }

    /// May work this tile as a hired hand: the employer's own field (not one of its buildings, and
    /// not one leased to someone else).
    fn employed_on(&self, id: u32, t: u32) -> bool {
        let tile = &self.tiles[t as usize];
        self.has_job(id)
            && tile.owner == self.npcs[id as usize].employer
            && self.leases[t as usize].tenant == NONE
            && matches!(tile.kind, Kind::Empty | Kind::Farm)
    }

    /// The family that owns a tile, if anyone does.
    pub fn tile_family(&self, t: u32) -> Option<u32> {
        let owner = self.tiles[t as usize].owner;
        (owner != NONE).then(|| self.npcs[owner as usize].family)
    }

    /// May this person take what lies on the tile? Their family's land, or nobody's.
    fn may_take(&self, id: u32, t: u32) -> bool {
        let tenant = self.leases[t as usize].tenant;
        if tenant != NONE {
            return self.npcs[tenant as usize].family == self.npcs[id as usize].family;
        }
        match self.tile_family(t) {
            Some(f) => f == self.npcs[id as usize].family,
            None => true,
        }
    }

    pub fn coins_in_world(&self) -> u64 {
        let wallets: u64 = self.alive.iter().map(|&i| self.npcs[i as usize].coins as u64).sum();
        let piles: u64 = self.coin_piles.iter().map(|&c| c as u64).sum();
        wallets + piles
    }

    /// Units of a good that exist anywhere: carried, on the ground, at workshops or for sale.
    pub fn units_in_world(&self, good: usize) -> u64 {
        let carried: u64 = self.alive.iter().map(|&i| self.npcs[i as usize].count(good) as u64).sum();
        let ground: u64 = self.ground.iter().map(|g| g.count(good) as u64).sum();
        let listed = self.listings.iter().filter(|l| l.good as usize == good).count() as u64;
        let workshops: u64 = match good {
            WOOD => self.workshops.iter().map(|w| w.wood as u64).sum(),
            IRON => self.workshops.iter().map(|w| w.iron as u64).sum(),
            FLAX => self.workshops.iter().map(|w| w.flax as u64).sum(),
            _ => 0,
        };
        // Stored in sheds, plus wood delivered to sheds still being built.
        let sheds: u64 = self
            .sheds
            .iter()
            .map(|sh| sh.count(good) as u64 + if good == WOOD && !sh.built { sh.wood as u64 } else { 0 })
            .sum();
        let stores: u64 = self.shop_stock.iter().map(|s| s.iter().filter(|u| u.good() == good).count() as u64).sum();
        carried + ground + listed + workshops + sheds + stores
    }

    /// Everything of one good in the town: baskets and tools in use count too.
    pub fn supply_of(&self, good: usize) -> u64 {
        match good {
            BASKET => self.baskets_in_world(),
            AXE => self.tools_in_world(0),
            HOE => self.tools_in_world(1),
            CLOTHES => self.clothes_in_world(),
            _ => self.units_in_world(good),
        }
    }

    /// Sets of clothes anywhere: worn, spare, or in a workshop's stock.
    pub fn clothes_in_world(&self) -> u64 {
        let worn = self.alive.iter().filter(|&&i| self.npcs[i as usize].clothes_until != 0).count() as u64;
        let stock: u64 = self.workshops.iter().map(|w| w.clothes as u64).sum();
        worn + stock + self.units_in_world(CLOTHES)
    }

    pub fn baskets_in_world(&self) -> u64 {
        let carried = self.alive.iter().filter(|&&i| self.npcs[i as usize].basket).count() as u64;
        let ground = self.ground.iter().filter(|g| g.basket).count() as u64;
        let stock: u64 = self.workshops.iter().map(|w| w.finished as u64).sum();
        let sheds: u64 = self.sheds.iter().map(|sh| sh.baskets as u64).sum();
        // Spare baskets being carried, and baskets for sale.
        let spare: u64 = self.alive.iter().map(|&i| self.npcs[i as usize].count(BASKET) as u64).sum();
        let listed = self.listings.iter().filter(|l| l.good as usize == BASKET).count() as u64;
        let shelves: u64 = self.shop_stock.iter().map(|s| s.iter().filter(|u| **u == Unit::Basket).count() as u64).sum();
        carried + ground + stock + sheds + spare + listed + shelves
    }

    /// Axes or hoes anywhere: in use, spare (carried, stored, for sale, on shelves) or in a
    /// workshop's stock. `k` is 0 for axes, 1 for hoes.
    pub fn tools_in_world(&self, k: usize) -> u64 {
        let in_use = self.alive.iter().filter(|&&i| self.npcs[i as usize].tools[k]).count() as u64;
        let stock: u64 = self.workshops.iter().map(|w| w.tools[k] as u64).sum();
        in_use + stock + self.units_in_world(TOOLS[k])
    }

    /// How scattered land is: the share of owned tiles that touch another tile of the same family
    /// (side by side), and the average distance from an owned tile to its owner's nearest other
    /// tile (owners with two or more).
    pub fn land_spread(&self) -> (f64, f64) {
        let w = self.cfg.width as u32;
        let fam = |t: u32| self.tile_family(t);
        let (mut owned, mut touching) = (0u64, 0u64);
        for t in 0..self.tiles.len() as u32 {
            let Some(f) = fam(t) else { continue };
            owned += 1;
            let (x, y) = self.xy(t);
            let mut near = Vec::with_capacity(4);
            if x > 0 { near.push(t - 1); }
            if x + 1 < w { near.push(t + 1); }
            if y > 0 { near.push(t - w); }
            if t + w < self.tiles.len() as u32 { near.push(t + w); }
            touching += u64::from(near.into_iter().any(|k| fam(k) == Some(f)));
        }
        let (mut sum, mut count) = (0u64, 0u64);
        for &id in &self.alive {
            let n = &self.npcs[id as usize];
            if n.owned.len() < 2 {
                continue;
            }
            for &t in &n.owned {
                sum += self.isolation(id, t) as u64;
                count += 1;
            }
        }
        (if owned == 0 { 0.0 } else { touching as f64 / owned as f64 }, if count == 0 { 0.0 } else { sum as f64 / count as f64 })
    }

    pub fn owned_tiles(&self) -> usize {
        self.tiles.iter().filter(|t| t.owner != NONE).count()
    }

    pub fn tiles_of_kind(&self, kind: Kind) -> usize {
        self.tiles.iter().filter(|t| t.kind == kind).count()
    }

    /// Inequality of coins among the living: 0 = everyone equal, 1 = one NPC has it all.
    pub fn coin_gini(&self) -> f32 {
        let mut c: Vec<u64> = self
            .alive
            .iter()
            .filter(|&&i| self.npcs[i as usize].alive)
            .map(|&i| self.npcs[i as usize].coins as u64)
            .collect();
        let n = c.len() as f64;
        let total: u64 = c.iter().sum();
        if c.len() < 2 || total == 0 {
            return 0.0;
        }
        c.sort_unstable();
        let weighted: f64 = c.iter().enumerate().map(|(k, &v)| (k as f64 + 1.0) * v as f64).sum();
        ((2.0 * weighted) / (n * total as f64) - (n + 1.0) / n) as f32
    }

    /// Living members of a family, with their coins, goods and land added up.
    pub fn family_summary(&self, family: u32) -> FamilySummary {
        let mut s = FamilySummary::default();
        for &id in &self.alive {
            let n = &self.npcs[id as usize];
            if n.alive && n.family == family {
                s.members += 1;
                s.children += u32::from(self.is_young(id));
                s.coins += n.coins as u64;
                s.tiles += n.owned.len() as u32;
                s.food += n.count(FOOD) as u32;
                s.wood += n.count(WOOD) as u32;
                s.baskets += u32::from(n.basket);
                for &t in &n.owned {
                    let g = &self.ground[t as usize];
                    s.food += g.count(FOOD) as u32;
                    s.wood += g.count(WOOD) as u32 + self.workshops[t as usize].wood;
                    s.baskets += u32::from(g.basket) + self.workshops[t as usize].finished;
                }
            }
        }
        s
    }

    fn sample_now(&self) -> Sample {
        Sample {
            step: self.step,
            population: self.alive.len() as u32,
            starved: self.stats.deaths_starved,
            deaths: self.stats.deaths_starved + self.stats.deaths_old_age,
            rent_paid: self.stats.rent_paid,
            rent_missed: self.stats.rent_missed,
        }
    }

    /// Rent payments made and missed over the last `window` steps.
    pub fn rent_record(&self, window: u32) -> (u64, u64) {
        let now = self.sample_now();
        let from = self.step.saturating_sub(window);
        let k = self.history.partition_point(|s| s.step < from);
        let (p, m) = if from == 0 {
            (0, 0)
        } else {
            self.history.get(k).or(self.history.last()).map(|s| (s.rent_paid, s.rent_missed)).unwrap_or((0, 0))
        };
        (now.rent_paid - p, now.rent_missed - m)
    }

    /// People renting at least one plot.
    pub fn renters(&self) -> usize {
        self.alive.iter().filter(|&&i| !self.npcs[i as usize].rented.is_empty()).count()
    }

    /// A step as a date the player can read. A year is
    /// `year_steps` steps (100), so a month is about 8 steps and a step about 4 days.
    pub fn date_at(&self, step: u32) -> String {
        // Steps 1 to 100 are year 1 (step 0 is the founding, also year 1).
        let year = self.cfg.year_steps.max(1);
        let s = step.saturating_sub(1);
        format!("Year {}, month {}", s / year + 1, (s % year) * 12 / year + 1)
    }

    /// Whole years in a number of steps (for ages).
    pub fn years(&self, steps: u32) -> u32 {
        steps / self.cfg.year_steps.max(1)
    }

    /// A number of steps as a span of time: "3 years 4 months", "5 months", "under a month".
    pub fn span(&self, steps: u32) -> String {
        let months = (steps as u64 * 12 + self.cfg.year_steps as u64 / 2) / self.cfg.year_steps.max(1) as u64;
        let plural = |n: u64, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
        match (months / 12, months % 12) {
            (0, 0) => "under a month".to_string(),
            (0, m) => plural(m, "month"),
            (y, 0) => plural(y, "year"),
            (y, m) => format!("{} {}", plural(y, "year"), plural(m, "month")),
        }
    }

    /// Starvation over the last `window` steps (or all time if the run is shorter):
    /// (starved, all deaths, starved per 1,000 residents on average over the window).
    pub fn starvation(&self, window: u32) -> (u64, u64, f64) {
        let now = self.sample_now();
        let from = self.step.saturating_sub(window);
        let start_idx = self.history.partition_point(|s| s.step < from);
        let zero = Sample { step: 0, population: self.cfg.initial_npcs, starved: 0, deaths: 0, rent_paid: 0, rent_missed: 0 };
        let start = if from == 0 {
            zero
        } else {
            self.history.get(start_idx).or(self.history.last()).copied().unwrap_or(zero)
        };
        let samples = &self.history[start_idx.min(self.history.len())..];
        let pop_sum: u64 = samples.iter().map(|s| s.population as u64).sum::<u64>() + now.population as u64;
        let avg_pop = pop_sum as f64 / (samples.len() + 1) as f64;
        let starved = now.starved - start.starved;
        let deaths = now.deaths - start.deaths;
        let per_1000 = if avg_pop > 0.0 { starved as f64 * 1000.0 / avg_pop } else { 0.0 };
        (starved, deaths, per_1000)
    }

    // ---- the step ----

    /// Fiat money: `inflation_percent` of the money supply a year, in whole coins, spread
    /// evenly over the year's steps and handed to the poorest 10% of the living each step.
    fn mint(&mut self) {
        if !self.cfg.fiat || self.alive.is_empty() {
            return;
        }
        let year = self.cfg.year_steps.max(1) as u128;
        let k = (self.step as u128 - 1) % year;
        if k == 0 {
            self.mint_this_year = self.total_coins * self.cfg.inflation_percent / 100;
        }
        let m = self.mint_this_year as u128;
        let due = (m * (k + 1) / year - m * k / year) as u64;
        if due == 0 {
            return;
        }
        let mut poor: Vec<(u64, u32)> = self.alive.iter().map(|&i| (self.npcs[i as usize].coins, i)).collect();
        let n = (poor.len() / 10).max(1);
        if n < poor.len() {
            poor.select_nth_unstable(n - 1);
            poor.truncate(n);
        }
        poor.sort_unstable();
        let (each, rest) = (due / n as u64, due % n as u64);
        for (j, &(_, i)) in poor.iter().enumerate() {
            self.npcs[i as usize].coins += each + u64::from((j as u64) < rest);
        }
        self.total_coins += due;
        self.stats.coins_minted += due;
    }

    pub fn step(&mut self) {
        self.step += 1;
        if self.step % self.cfg.year_steps.max(1) == 1 && self.step > 1 {
            self.stats.end_year();
            let supply = std::array::from_fn(|g| self.supply_of(g));
            let st = &self.stats;
            let price_ppm = std::array::from_fn(|g| {
                let (q, c) = st.goods_last_year[g];
                if q == 0 { 0 } else { (c as u128 * 1_000_000 / q as u128) as u64 }
            });
            self.years.push(YearRecord {
                population: self.alive.len() as u32,
                stores: self.stores.len() as u32,
                trade: st.trade_last_year.1,
                real_trade: st.real_trade_last_year,
                price_index_ppm: st.price_index_ppm,
                starved: st.deaths_starved,
                supply,
                price_ppm,
            });
        }
        self.mint();
        self.market_upkeep();
        self.land_upkeep();
        self.job_upkeep();
        self.loan_upkeep();
        self.store_upkeep();
        self.rot_ground();
        if self.step % 10 == 1 {
            self.refresh_family_state();
        }
        let mut order = std::mem::take(&mut self.alive);
        self.rng.shuffle(&mut order);
        self.alive = order.clone();
        for &id in &order {
            if self.npcs[id as usize].alive {
                self.tick_npc(id);
            }
        }
        let npcs = &self.npcs;
        self.alive.retain(|&i| npcs[i as usize].alive);
        if self.step % HISTORY_EVERY == 0 {
            self.refresh_credit_median();
            self.history.push(Sample {
                step: self.step,
                population: self.alive.len() as u32,
                starved: self.stats.deaths_starved,
                deaths: self.stats.deaths_starved + self.stats.deaths_old_age,
                rent_paid: self.stats.rent_paid,
                rent_missed: self.stats.rent_missed,
            });
        }
    }

    fn market_upkeep(&mut self) {
        let step = self.step;
        let mut k = 0;
        while k < self.listings.len() {
            if self.listings[k].expiry <= step {
                let l = self.listings.swap_remove(k);
                self.lose(Unit::of(l.good as usize, 0));
            } else {
                k += 1;
            }
        }
        for l in self.listings.iter_mut() {
            if step - l.repriced_at >= self.cfg.relist_after {
                l.price = l.price.saturating_sub((l.price / 20).max(1)).max(1);
                l.repriced_at = step;
                let seller = &mut self.npcs[l.seller as usize];
                let base = l.price as f32 / seller.traits.markup();
                let b = &mut seller.price_belief[l.good as usize];
                *b = 0.9 * *b + 0.1 * base;
            }
        }
    }

    /// Food and fertilizer rot on the ground, in placed baskets and in sheds too.
    fn rot_ground(&mut self) {
        let step = self.step;
        let stats = &mut self.stats;
        // Wheat that rotted on someone's land: the owner's family sees it (for granaries).
        let mut rotted: Vec<(u32, u64)> = Vec::new();
        for (t, g) in self.ground.iter_mut().enumerate() {
            if !g.items.is_empty() {
                let before = stats.wheat_lost;
                rot_away(&mut g.items, step, stats);
                stats.wheat_rot_where[1] += stats.wheat_lost - before;
                if stats.wheat_lost > before {
                    rotted.push((t as u32, stats.wheat_lost - before));
                }
            }
        }
        for (t, sh) in self.sheds.iter_mut().enumerate() {
            if !sh.units.is_empty() {
                let before = stats.wheat_lost;
                rot_away(&mut sh.units, step, stats);
                stats.wheat_rot_where[2] += stats.wheat_lost - before;
                if stats.wheat_lost > before {
                    rotted.push((t as u32, stats.wheat_lost - before));
                }
            }
        }
        for (t, k) in rotted {
            let owner = self.tiles[t as usize].owner;
            if owner != NONE {
                let f = self.npcs[owner as usize].family as usize;
                self.families[f].seen.wheat_rotted.add(k as f32, step);
            }
        }
        let stats = &mut self.stats;
        for &t in &self.stores {
            let stock = &mut self.shop_stock[t as usize];
            if !stock.is_empty() {
                let before = stats.wheat_lost;
                rot_away(stock, step, stats);
                stats.wheat_rot_where[3] += stats.wheat_lost - before;
            }
        }
    }

    fn tick_npc(&mut self, id: u32) {
        let cfg = self.cfg;
        let step = self.step;
        let i = id as usize;
        let n = &mut self.npcs[i];
        n.age += 1;
        // Clothes keep them warm: someone wearing them skips a step of getting
        // hungry every `clothes_hunger_every` steps.
        let warm = n.clothes_until != 0 && cfg.clothes_hunger_every > 0 && n.age % cfg.clothes_hunger_every == 0;
        if !warm {
            n.hunger = n.hunger.saturating_sub(cfg.hunger_decay);
        }
        if n.clothes_until != 0 && step >= n.clothes_until {
            n.clothes_until = 0;
            self.stats.clothes_worn_out += 1;
        }
        let n = &mut self.npcs[i];
        let before = self.stats.wheat_lost;
        rot_away(&mut n.carried, step, &mut self.stats);
        self.stats.wheat_rot_where[0] += self.stats.wheat_lost - before;
        if self.stats.wheat_lost > before {
            let f = n.family as usize;
            self.families[f].seen.wheat_rotted.add((self.stats.wheat_lost - before) as f32, step);
        }
        let n = &mut self.npcs[i];

        if n.hunger == 0 {
            self.starve_census(id);
            self.die(id, Cause::Starvation);
            return;
        }
        if n.age >= n.lifespan {
            self.die(id, Cause::OldAge);
            return;
        }
        // The one decision that skips the dice: starving and holding food means eating.
        if n.hunger < cfg.starving && n.count(FOOD) > 0 {
            self.eat(id);
            self.npcs[i].task = Task::Idle;
            return;
        }
        if self.npcs[i].task == Task::Idle && self.decide(id) {
            return;
        }
        self.execute(id);
    }

    fn eat(&mut self, id: u32) {
        let max = self.cfg.hunger_max;
        let value = self.cfg.food_value;
        let n = &mut self.npcs[id as usize];
        if n.take(FOOD).is_some() {
            n.hunger = (n.hunger + value).min(max);
            self.stats.food_eaten += 1;
        }
    }

    // ---- what a person can see ----

    fn scan(&self, id: u32) -> View {
        let cfg = &self.cfg;
        let n = &self.npcs[id as usize];
        let (fam, pos) = (n.family, n.pos);
        let (x, y) = self.xy(pos);
        let r = cfg.claim_radius as i64;
        let (w, h) = (cfg.width as i64, cfg.height as i64);
        let mut v = View::default();
        let mut best = [u32::MAX; 23];
        let mut nearest = |slot: usize, out: &mut Option<u32>, t: u32, d: u32| {
            if d < best[slot] {
                best[slot] = d;
                *out = Some(t);
            }
        };
        let mut loose_d = u32::MAX;
        let mut need_d = u32::MAX;
        let mut shed_d = u32::MAX;
        for yy in (y as i64 - r).max(0)..=(y as i64 + r).min(h - 1) {
            for xx in (x as i64 - r).max(0)..=(x as i64 + r).min(w - 1) {
                let t = self.idx(xx as u32, yy as u32);
                if self.is_market(t) {
                    continue;
                }
                let tile = &self.tiles[t as usize];
                let family = tile.owner != NONE && self.npcs[tile.owner as usize].family == fam;
                let free = tile.owner == NONE;
                if !family && !free {
                    continue;
                }
                let g = &self.ground[t as usize];
                let sh = &self.sheds[t as usize];
                let d = self.dist(pos, t);
                // The family's own store shelves are family storage too: they can take from them.
                let shelf = &self.shop_stock[t as usize];
                let on_shelf = |good: usize| if tile.kind == Kind::Store { shelf.iter().filter(|u| u.good() == good).count() } else { 0 };
                let food_here = g.count(FOOD) + sh.count(FOOD) + on_shelf(FOOD);
                if food_here > 0 {
                    nearest(0, &mut v.stored_food, t, d);
                }
                if (g.count(WOOD) > 0 && tile.kind != Kind::Workshop) || sh.count(WOOD) > 0 {
                    nearest(1, &mut v.stored_wood, t, d);
                }
                let wheat_here = g.count(WHEAT) + sh.count(WHEAT) + on_shelf(WHEAT);
                if wheat_here > 0 {
                    nearest(8, &mut v.stored_wheat, t, d);
                }
                if cfg.tools && ((g.count(IRON) > 0 && tile.kind != Kind::Workshop) || sh.count(IRON) > 0) {
                    nearest(13, &mut v.stored_iron, t, d);
                }
                if g.count(SALT) + sh.count(SALT) + on_shelf(SALT) > 0 {
                    nearest(17, &mut v.stored_salt, t, d);
                }
                let cured_here = g.count(CURED) + sh.count(CURED) + on_shelf(CURED);
                if cured_here > 0 {
                    nearest(18, &mut v.stored_cured, t, d);
                }
                if g.count(MEAT) + sh.count(MEAT) + on_shelf(MEAT) > 0 {
                    nearest(20, &mut v.stored_meat, t, d);
                }
                if cfg.clothes && ((g.count(FLAX) > 0 && tile.kind != Kind::Workshop) || sh.count(FLAX) > 0) {
                    nearest(21, &mut v.stored_flax, t, d);
                }
                if !family {
                    continue;
                }
                let stock = if tile.kind == Kind::Workshop { self.workshops[t as usize].clothes as usize } else { 0 };
                if g.count(CLOTHES) + sh.count(CLOTHES) + on_shelf(CLOTHES) + stock > 0 {
                    nearest(22, &mut v.clothes_stored, t, d);
                }
                for k in 0..2 {
                    let spare = g.count(TOOLS[k]) + sh.count(TOOLS[k]) + on_shelf(TOOLS[k]);
                    let stock = if tile.kind == Kind::Workshop { self.workshops[t as usize].tools[k] as usize } else { 0 };
                    if spare + stock > 0 {
                        nearest(14 + k, &mut v.tool_stored[k], t, d);
                    }
                }
                // Wheat counts as wealth (it becomes bread one for one), not as something to eat.
                v.family_food += food_here + wheat_here + cured_here;
                match tile.kind {
                    Kind::Workshop => {
                        v.family_workshop = true;
                        nearest(12, &mut v.workshop, t, d);
                        let ws = &self.workshops[t as usize];
                        if ws.wood < cfg.basket_wood && d < need_d {
                            need_d = d;
                            v.workshop_needs_wood = Some((t, cfg.basket_wood - ws.wood));
                        }
                        if ws.wood >= cfg.basket_wood {
                            nearest(2, &mut v.workshop_ready, t, d);
                        }
                        if ws.finished > 0 {
                            nearest(3, &mut v.basket_source, t, d);
                            nearest(10, &mut v.workshop_stock, t, d);
                        }
                    }
                    Kind::Bakery => nearest(9, &mut v.bakery, t, d),
                    Kind::Mine => nearest(16, &mut v.mine, t, d),
                    Kind::Store => {
                        v.family_shop = true;
                        if self.shop_stock[t as usize].len() < cfg.store_places as usize {
                            nearest(11, &mut v.family_store, t, d);
                        }
                    }
                    Kind::Shed => {
                        v.family_shed = true;
                        if !sh.built && d < shed_d {
                            shed_d = d;
                            v.shed_needs_wood = Some((t, cfg.shed_wood - sh.wood));
                        }
                    }
                    Kind::Granary => {
                        v.family_granary = true;
                        if !sh.built && d < shed_d {
                            shed_d = d;
                            v.shed_needs_wood = Some((t, cfg.granary_wood - sh.wood));
                        }
                        if sh.room(cfg) > 0 {
                            nearest(19, &mut v.granary_room, t, d);
                        }
                    }
                    _ => {}
                }
                if g.basket && g.items.is_empty() {
                    nearest(3, &mut v.basket_source, t, d);
                }
                // Where to put things: a shed first, then a basket, then loose on the ground.
                if sh.room(cfg) > 0 && tile.kind == Kind::Shed {
                    nearest(4, &mut v.storage_room, t, d);
                    nearest(5, &mut v.basket_room, t, d);
                } else if g.room(cfg) > 0 && !matches!(tile.kind, Kind::Workshop | Kind::Shed | Kind::Store | Kind::Granary) {
                    let d_pref = if g.basket { d + 2 } else { d + 5 };
                    nearest(4, &mut v.storage_room, t, d_pref);
                    if g.basket {
                        nearest(5, &mut v.basket_room, t, d + 2);
                    }
                }
                if !g.basket && !g.items.is_empty() && d < loose_d {
                    loose_d = d;
                    v.loose = Some((t, g.items[0].good()));
                }
            }
        }
        v
    }

    // ---- deciding ----

    /// Picks a branch of the priority tree. Returns true if the choice was done on the spot.
    fn decide(&mut self, id: u32) -> bool {
        self.prune_rotten_crops(id);
        let n = &mut self.npcs[id as usize];
        // A spare basket in hand gets used once they have none.
        if !n.basket {
            if let Some(k) = n.carried.iter().position(|u| *u == Unit::Basket) {
                n.carried.swap_remove(k);
                n.basket = true;
            }
        }
        // Likewise a spare axe or hoe in hand, once they have none in use.
        for k in 0..2 {
            if !n.tools[k] {
                if let Some(j) = n.carried.iter().position(|u| u.good() == TOOLS[k]) {
                    n.carried.swap_remove(j);
                    n.tools[k] = true;
                }
            }
        }
        // And a spare set of clothes, once they wear none.
        if n.clothes_until == 0 {
            if let Some(j) = n.carried.iter().position(|u| *u == Unit::Clothes) {
                n.carried.swap_remove(j);
                n.clothes_until = self.step + self.cfg.clothes_wear_steps;
            }
        }
        // An employer who died leaves the wheat they were owed with whoever carries it.
        if n.held > 0 && !self.npcs[self.npcs[id as usize].held_for as usize].alive {
            let n = &mut self.npcs[id as usize];
            n.held = 0;
            n.held_for = NONE;
        }
        let options = self.options(id);
        let chance = self.npcs[id as usize].traits.top_choice_chance();
        let mut pick = *options.last().expect("wandering is always possible");
        for (k, &option) in options.iter().enumerate() {
            if k + 1 == options.len() || self.rng.chance(chance) {
                pick = option;
                break;
            }
        }
        let task = match pick {
            Choice::Eat => {
                self.eat(id);
                return true;
            }
            Choice::Reproduce => {
                self.give_birth(id);
                return true;
            }
            Choice::SetUp(t, kind) => {
                self.set_up(t, kind);
                return true;
            }
            Choice::Fetch(t) => Task::Haul { from: t, to: NONE, good: FOOD as u8, picked: false },
            Choice::FreeHands => {
                self.free_hands(id);
                return true;
            }
            Choice::Feed(child) => Task::Feed(child),
            Choice::Harvest(t) => Task::Harvest(t),
            Choice::BuyFood | Choice::StockUp => {
                let n = &self.npcs[id as usize];
                let want = n.reserve(&self.cfg).saturating_sub(n.count(FOOD)).max(1).max(n.room(&self.cfg).min(3));
                Task::Buy { good: FOOD as u8, want: want as u8, waited: 0 }
            }
            Choice::BuyWood(want) => Task::Buy { good: WOOD as u8, want, waited: 0 },
            Choice::BuyFertilizer => Task::Buy { good: FERT as u8, want: 1, waited: 0 },
            Choice::Sell { wood, wheat } => Task::Sell { wood, wheat },
            Choice::Store { to, wood, wheat } => Task::Store { to, wood, wheat },
            Choice::Craft(t) => Task::Craft(t),
            Choice::Plant(t) => Task::Plant(t),
            Choice::Claim(t) => Task::Claim(t),
            Choice::GetBasket(t) => Task::GetBasket(t),
            Choice::DeliverWood { from, to } => Task::Haul { from, to, good: WOOD as u8, picked: from == NONE },
            Choice::Tidy { from, to, good } => Task::Haul { from, to, good, picked: false },
            Choice::PayRent(t) => Task::PayRent(t),
            Choice::SeekLand => Task::SeekLand { waited: 0 },
            Choice::Offer { tile, sale } => Task::Offer { tile, sale },
            Choice::PostJob => Task::PostJob,
            Choice::SeekJob => Task::SeekJob,
            Choice::Bake(t) => Task::Bake { at: t, progress: 0 },
            Choice::SetUpBakery(t) => {
                self.set_up(t, Kind::Bakery);
                self.npcs[id as usize].task = Task::Bake { at: t, progress: 0 };
                return false;
            }
            Choice::FetchWheat(t) => Task::Haul { from: t, to: NONE, good: WHEAT as u8, picked: false },
            Choice::BuyWheat => {
                let n = &self.npcs[id as usize];
                Task::Buy { good: WHEAT as u8, want: n.room(&self.cfg).min(5) as u8, waited: 0 }
            }
            Choice::FetchBasket(t) => Task::Haul { from: t, to: NONE, good: BASKET as u8, picked: false },
            Choice::BuyBasket => Task::Buy { good: BASKET as u8, want: 1, waited: 0 },
            Choice::Deliver(t) => Task::Deliver(t),
            Choice::OfferLoan => Task::OfferLoan,
            Choice::SellAtStore { at, wood, wheat } => Task::SellAtStore { at, wood, wheat },
            Choice::SetUpStore(t) => {
                self.set_up(t, Kind::Store);
                self.stats.stores_opened += 1;
                return true;
            }
            Choice::Trade { from, to, good } => {
                self.stats.arbitrage_trips += 1;
                Task::Trade { from, to, good, bought: false }
            }
            Choice::Mine(t) => Task::Mine { at: t, progress: 0 },
            Choice::CraftTool(t, tool) => Task::CraftTool { at: t, tool },
            Choice::DeliverIron { from, to } => Task::Haul { from, to, good: IRON as u8, picked: from == NONE },
            Choice::BuyIron(want) => Task::Buy { good: IRON as u8, want, waited: 0 },
            Choice::FetchTool(t, tool) => Task::Haul { from: t, to: NONE, good: tool, picked: false },
            Choice::BuyTool(tool) => Task::Buy { good: tool, want: 1, waited: 0 },
            Choice::CraftClothes(t) => Task::CraftClothes(t),
            Choice::DeliverFlax { from, to } => Task::Haul { from, to, good: FLAX as u8, picked: from == NONE },
            Choice::BuyFlax(want) => Task::Buy { good: FLAX as u8, want, waited: 0 },
            Choice::FetchClothes(t) => Task::Haul { from: t, to: NONE, good: CLOTHES as u8, picked: false },
            Choice::GetClothes(t) => Task::GetClothes(t),
            Choice::BuyClothes => Task::Buy { good: CLOTHES as u8, want: 1, waited: 0 },
            Choice::Cure => Task::Cure { progress: 0 },
            Choice::FetchSalt(t) => Task::Haul { from: t, to: NONE, good: SALT as u8, picked: false },
            Choice::BuySalt => Task::Buy { good: SALT as u8, want: 2, waited: 0 },
            Choice::FetchCured(t) => Task::Haul { from: t, to: NONE, good: CURED as u8, picked: false },
            Choice::FetchMeat(t) => Task::Haul { from: t, to: NONE, good: MEAT as u8, picked: false },
            Choice::BuyMeat => {
                let n = &self.npcs[id as usize];
                Task::Buy { good: MEAT as u8, want: n.room(&self.cfg).min(5) as u8, waited: 0 }
            }
            Choice::Wander(t) => Task::Wander(t),
        };
        // A shopping trip goes to a store instead of the market when one is closer and sells
        // the good at a price they'd pay.
        let task = match task {
            Task::Buy { good, want, .. } if self.cfg.stores => match self.store_to_buy(id, good as usize) {
                Some(at) => Task::BuyAtStore { at, good, want },
                None if !self.cfg.market => {
                    // No store sells it and there's no market: they post what they'd pay on the
                    // wanted board in the menu, and do something else.
                    self.post_wanted(id, good as usize);
                    Task::Idle
                }
                None => task,
            },
            Task::Buy { good, .. } if !self.cfg.market => {
                self.post_wanted(id, good as usize);
                Task::Idle
            }
            other => other,
        };
        self.npcs[id as usize].task = task;
        self.npcs[id as usize].work = 0;
        false
    }

    /// The decision tree: every branch possible right now, highest priority first.
    /// Every option possible right now, in the order the player ranked them (survival first,
    /// wandering last; ties keep the tree's own order).
    pub fn options(&mut self, id: u32) -> Vec<Choice> {
        let mut options = self.tagged_options(id);
        let rank = self.rank;
        options.sort_by_key(|&(p, _)| rank[p as usize]);
        options.into_iter().map(|(_, c)| c).collect()
    }

    /// The decision tree: each option tagged with its group on the player's priority list.
    fn tagged_options(&mut self, id: u32) -> Vec<(Priority, Choice)> {
        let cfg = self.cfg;
        let v = self.scan(id);
        let n = &self.npcs[id as usize];
        let hungry = n.hunger < n.traits.hungry_below(&cfg);
        let food = n.count(FOOD);
        let wood = n.count(WOOD);
        let reserve = n.reserve(&cfg);
        let room = n.room(&cfg);
        let coins = n.coins;
        let pos = n.pos;
        let owned = n.owned.clone();
        let wants_land = self.wants_land(id);
        let has_basket = n.basket;
        let beliefs = n.price_belief;
        // A workshop is set to craft something for the family. The order stands while someone
        // in the immediate family has no basket and there's no spare one nearby.
        let order = cfg.baskets && self.family_needs_basket(id) && v.basket_source.is_none();
        // Weighed (v1.12): an order stands only while the item is cheaper to make than to buy.
        let order = order && (!cfg.weigh_buildings || self.cheaper_to_make(id, BASKET));
        // Workshops also make baskets to sell when a basket fetches more than its wood.
        let basket_sells = beliefs[BASKET] > cfg.basket_wood as f32 * beliefs[WOOD] * 1.2;
        let craft = cfg.baskets && (order || basket_sells);
        // Tools: the family workshop makes an axe or hoe a family member lacks, or one to
        // sell when tools fetch more than their iron and wood.
        let tool_make = if cfg.tools { self.tool_to_make(id, &v) } else { None };
        let tool_ws = tool_make.and(v.workshop);
        let (ws_wood, ws_iron) = tool_ws.map(|t| (self.workshops[t as usize].wood, self.workshops[t as usize].iron)).unwrap_or((0, 0));
        let tool_wants_wood = tool_ws.is_some() && ws_wood < cfg.tool_wood;
        let tool_wants_iron = tool_ws.is_some() && ws_iron < cfg.tool_iron;
        let iron = self.npcs[id as usize].count(IRON);
        let surplus_iron = iron > 0 && !tool_wants_iron;
        self.npcs[id as usize].keep_iron = tool_wants_iron;
        // Clothes: the family workshop weaves a set someone in the family lacks,
        // or sets to sell when they fetch more than their flax.
        let make_clothes = self.clothes_to_make(id, &v);
        let clothes_ws = if make_clothes { v.workshop } else { None };
        let ws_flax = clothes_ws.map(|t| self.workshops[t as usize].flax).unwrap_or(0);
        let clothes_wants_flax = clothes_ws.is_some() && ws_flax < cfg.clothes_flax;
        let flax = self.npcs[id as usize].count(FLAX);
        let surplus_flax = flax > 0 && !clothes_wants_flax;
        self.npcs[id as usize].keep_flax = clothes_wants_flax;
        self.npcs[id as usize].wants_flax = clothes_wants_flax && flax == 0 && v.stored_flax.is_none();
        let clothed = self.npcs[id as usize].clothes_until != 0;
        let n = &self.npcs[id as usize];
        let spare_tools = n.count(AXE) + n.count(HOE);
        let spare_clothes = n.count(CLOTHES);
        let workshop_wants_wood = (craft && v.workshop_needs_wood.is_some()) || tool_wants_wood;
        let held = n.held as usize;
        let own_wheat = n.count(WHEAT).saturating_sub(held);
        let spare_baskets = n.count(BASKET);
        // Baking pays when bread is worth more than its wheat; their own bread comes first anyway.
        let bake_pays = beliefs[FOOD] > beliefs[WHEAT] * 1.1;
        // Raw meat is always worth cooking: it can't be eaten raw and rots fast.
        let meat = self.npcs[id as usize].count(MEAT);
        // Cooking bought or stored meat pays the same way (v1.13).
        let meat_pays = cfg.meat_trade && beliefs[FOOD] > beliefs[MEAT] * 1.1;
        let want_bake = v.bakery.is_some() && (food < reserve || bake_pays || meat > 0);
        // Salt: cured meat keeps ten times as long as raw. It's cooked when food runs short.
        let cured = self.npcs[id as usize].count(CURED);
        let salt = self.npcs[id as usize].count(SALT);
        let uses_salt = cfg.salt
            && (meat > 0 || self.npcs[id as usize].crops.iter().any(|&t| self.tiles[t as usize].kind == Kind::Pasture));
        self.npcs[id as usize].keep_salt = uses_salt;
        let needs_salt = uses_salt && salt < cfg.salt_per_cure as usize;
        let bake_cured = cured > 0 && food < reserve;

        let mut options: Vec<(Priority, Choice)> = Vec::with_capacity(12);
        let mut priority = Priority::Survival;
        macro_rules! add {
            ($c:expr) => {
                options.push((priority, $c))
            };
        }
        // 1. Eat. Also eat a loaf that will rot before they'd get hungry anyway, if they have room
        // for it.
        if food > 0 && (hungry || self.bread_spoils_first(id)) {
            add!(Choice::Eat);
        }
        // 1b. A hired hand carrying the employer's wheat delivers it before anything else of
        // their own (no stealing)
        let held = if held > 0 && self.delivery_spot(id) == NONE {
            self.leave_held(id);
            0
        } else {
            held
        };
        if held > 0 {
            add!(Choice::Deliver(self.delivery_spot(id)));
        }
        // 2. Fetch stored bread; with full hands, put something else of theirs down first so they
        // can. Hungry with wheat and no bread: bake it, setting up a bakery if the family has none.
        if hungry && food == 0 && room == 0 && !self.npcs[id as usize].carried.is_empty() && held == 0 && own_wheat == 0 && meat == 0 && cured == 0 {
            add!(Choice::FreeHands);
        }
        if hungry && food == 0 && room > 0 {
            if let Some(t) = v.stored_food {
                add!(Choice::Fetch(t));
            } else if let (Some(t), Some(_), true) = (v.stored_meat, v.bakery, cfg.meat_trade) {
                // No bread stored, but raw meat is: fetch it to cook (it rots soonest).
                add!(Choice::FetchMeat(t));
            } else if let (Some(t), Some(_)) = (v.stored_cured, v.bakery) {
                // No bread stored, but cured meat is: fetch it to cook.
                add!(Choice::FetchCured(t));
            }
        }
        if hungry && food == 0 && (own_wheat > 0 || meat > 0 || cured > 0) {
            match v.bakery {
                Some(t) => add!(Choice::Bake(t)),
                None => {
                    if let Some(t) = self.bakery_site(id, &owned) {
                        add!(Choice::SetUpBakery(t));
                    } else if let Some(t) = self.nearest_unowned(pos) {
                        // No spare tile of their own: claim free land for the oven
                        // rather than give up a field. The claim turns into a bakery on arrival.
                        add!(Choice::Claim(t));
                    }
                }
            }
        }
        // 3. Feed a young child (a parent can only hold one unit without a basket, so: holding food
        // and not hungry themselves)
        if food > 0 && !hungry {
            if let Some(child) = self.hungriest_young_child(id) {
                add!(Choice::Feed(child));
            } else if cfg.family_help && food > 1 {
                // Wider family support: with food to spare, feed a hungry relative of any
                // age who has none. How often depends on how family-minded they are.
                let family_minded = self.npcs[id as usize].traits.family;
                if let Some(kin) = self.nearest_hungry_kin(id) {
                    if self.rng.chance(family_minded) {
                        add!(Choice::Feed(kin));
                    }
                }
            }
        }
        priority = Priority::Cure;
        // 3b. Cure raw meat before it rots, when they have their food reserve and the salt for it
        if cfg.salt && !hungry && meat > 0 && salt >= cfg.salt_per_cure as usize && food >= reserve {
            add!(Choice::Cure);
        }
        priority = Priority::Survival;
        // 4. Pay rent: a lease of theirs or their immediate family has a payment due soon
        if let Some(t) = self.rent_due(id) {
            add!(Choice::PayRent(t));
        }
        priority = Priority::Harvest;
        // 5. Collect a ripe crop or grown trees
        if let Some(t) = self.nearest_ripe_crop(id) {
            add!(Choice::Harvest(t));
        }
        priority = Priority::Survival;
        // 6. Buy food: hungry with none to hand, or the family doesn't have enough food
        // for everyone and this person can pay for some
        let fam = self.family_state_of(id);
        // Only worth the trip if there's food for sale (the price board is public); otherwise a
        // family with coins and no food walks to an empty market instead of farming, and starves.
        let food_on_sale = self.for_sale(FOOD);
        let family_short = food_on_sale && fam.food_held + fam.food_stored < fam.members;
        // Hungry with coins and nobody selling bread: they post what they'd pay on the wanted board,
        // which costs no trip. It's the demand that tells a family a store
        // would pay; without it a town with no stores never gets one.
        if hungry && food == 0 && v.stored_food.is_none() && coins > 0 && !food_on_sale && cfg.stores && !cfg.market {
            self.post_wanted(id, FOOD);
        }
        if hungry && food == 0 && v.stored_food.is_none() && coins > 0 && room > 0 && food_on_sale {
            add!(Choice::BuyFood);
        } else if family_short && room > 0 && coins as f32 >= beliefs[FOOD] {
            add!(Choice::StockUp);
        }
        priority = Priority::Surplus;
        // 7. Store or sell surplus: food beyond the reserve, and wood no family workshop or shed
        // site is waiting for
        let wood_wanted = workshop_wants_wood || v.shed_needs_wood.is_some();
        let surplus_wood = !wood_wanted && wood > 0;
        let surplus_fert = self.npcs[id as usize].count(FERT) > self.npcs[id as usize].fert_keep();
        // Wheat they won't bake: no family bakery, or bread isn't worth the trouble and they have
        // their reserve
        // (raw meat goes with it: both are raw food for a bakery)
        // (and cured meat beyond what's needed now: it's for storing, or selling)
        let surplus_wheat = ((own_wheat > 0 || meat > 0) && !want_bake) || (cured > 0 && food >= reserve);
        let surplus_salt = salt > 0 && !uses_salt;
        // Wheat in hand and no family bakery: set one up (it's free) before selling the wheat off
        let bakery_pays = !cfg.weigh_buildings || self.pays(id, self.building_benefit(id, Kind::Bakery), 0);
        let bakery_site = if (own_wheat > 0 || meat > 0) && v.bakery.is_none() && bakery_pays {
            self.bakery_site(id, &owned)
        } else {
            None
        };
        if let Some(t) = bakery_site {
            add!(Choice::SetUpBakery(t));
        }
        if spare_baskets > 0 || spare_tools > 0 || spare_clothes > 0 {
            // A spare basket, tool or set of clothes is for selling (they already have one in use)
            let n = &self.npcs[id as usize];
            let good = if spare_baskets > 0 {
                BASKET
            } else if n.count(AXE) > 0 {
                AXE
            } else if n.count(HOE) > 0 {
                HOE
            } else {
                CLOTHES
            };
            match self.store_to_sell(id, good) {
                Some(at) if cfg.stores => add!(Choice::SellAtStore { at, wood: surplus_wood, wheat: surplus_wheat }),
                // No market: with no store to sell to, they keep it.
                _ if !cfg.market => {}
                _ => add!(Choice::Sell { wood: surplus_wood, wheat: surplus_wheat }),
            }
        } else if food > reserve || surplus_wood || surplus_fert || surplus_wheat || surplus_iron || surplus_salt || surplus_flax {
            let good = if food > reserve {
                FOOD
            } else if surplus_wheat && own_wheat > 0 && !want_bake {
                WHEAT
            } else if surplus_wheat && meat > 0 && !want_bake {
                MEAT
            } else if surplus_wheat {
                CURED
            } else if surplus_wood {
                WOOD
            } else if surplus_iron {
                IRON
            } else if surplus_salt {
                SALT
            } else if surplus_flax {
                FLAX
            } else {
                FERT
            };
            // Nothing traded yet means no price to beat, so try the market.
            let market_pays = cfg.market
                && (self.stats.trades[good] == 0 || self.stats.last_price[good] as f32 >= 0.9 * beliefs[good]);
            // The family keeps some food in storage (two per member) before selling any; beyond that, store only if the market pays badly.
            let stock_short = good == FOOD && fam.food_stored < 2 * fam.members;
            // Stores: stock the family's own store, or sell to a store that's nearer than
            // the market and pays enough.
            let own_store = v.family_store.filter(|_| cfg.stores && !stock_short);
            let store_buyer = if cfg.stores { self.store_to_sell(id, good) } else { None };
            // Wheat goes to the family granary first while it has room: that's what it's for. They bake from it later, or sell once it's full.
            let granary = v.granary_room.filter(|_| good == WHEAT && cfg.granaries);
            let stock_short = stock_short || granary.is_some();
            let storage = granary.or(v.storage_room);
            match storage {
                Some(t) if stock_short || (!market_pays && own_store.is_none() && store_buyer.is_none()) => {
                    add!(Choice::Store { to: t, wood: surplus_wood, wheat: surplus_wheat })
                }
                _ => match (own_store, store_buyer) {
                    (Some(t), _) => add!(Choice::Store { to: t, wood: surplus_wood, wheat: surplus_wheat }),
                    (None, Some(at)) => add!(Choice::SellAtStore { at, wood: surplus_wood, wheat: surplus_wheat }),
                    _ if !cfg.market => {}
                    _ => add!(Choice::Sell { wood: surplus_wood, wheat: surplus_wheat }),
                },
            }
        }
        priority = Priority::Build;
        // 8. Work: set up a tile the family needs (a workshop for an order, a shed when storage is
        // full), craft, or plant. What gets planted, food or trees, is decided by price when
        // planting (stage 5).
        let has_surplus = food > reserve || surplus_wood;
        // A granary when they hold wheat and the family has none in view (wheat is what rots most).
        let granary_pays = if cfg.weigh_buildings {
            self.pays(id, self.building_benefit(id, Kind::Granary), cfg.granary_wood)
        } else {
            own_wheat > 0
        };
        if cfg.granaries && granary_pays && !v.family_granary {
            if let Some(t) = self.granary_site(id, &v, &owned) {
                add!(Choice::SetUp(t, Kind::Granary));
            }
        }
        // A workshop for a tool a family member lacks, if there's iron to be had.
        let tool_order = cfg.tools
            && self.family_tool_need(id).is_some_and(|k| v.tool_stored[k].is_none())
            && self.iron_obtainable(id, &v);
        // Weighed (v1.12): a workshop only for an item that's cheaper to make than to buy (the
        // basket order is already weighed above).
        let tool_order = tool_order
            && (!cfg.weigh_buildings || self.family_tool_need(id).is_some_and(|k| self.cheaper_to_make(id, TOOLS[k])));
        // Likewise for clothes someone in the family lacks (the flax can be grown).
        let clothes_order = cfg.clothes
            && self.family_needs_clothes(id)
            && v.clothes_stored.is_none()
            && (!cfg.weigh_buildings || self.cheaper_to_make(id, CLOTHES));
        let workshop_order = order || tool_order || clothes_order;
        if let Some(choice) = self.set_up_choice(id, &v, &owned, workshop_order, has_surplus) {
            add!(choice);
        }
        // A mine on an iron deposit of theirs, while iron is worth at least half a loaf to them.
        // Likewise a salt mine on a salt deposit, while salt is worth half a loaf to them.
        let iron_ok = cfg.tools && beliefs[IRON] >= 0.5 * beliefs[FOOD];
        let salt_ok = cfg.salt && (needs_salt || beliefs[SALT] >= 0.5 * beliefs[FOOD]);
        // Weighed (v1.12): a mine for what the family uses, buys or sells, or needs now and can't
        // get otherwise, against farming the tile.
        let (mine_iron, mine_salt) = if cfg.weigh_buildings {
            let n = &self.npcs[id as usize];
            let iron_elsewhere = n.count(IRON) > 0
                || v.stored_iron.is_some()
                || v.workshop.is_some_and(|t| self.workshops[t as usize].iron > 0)
                || self.for_sale(IRON)
                || self.best_ask[IRON].1 != NONE;
            // Short of iron: a tool the family needs, none spare, and no iron to be had. It's
            // worth the work the tool would save.
            let need = self.family_tool_need(id).filter(|&k| v.tool_stored[k].is_none());
            let iron_short = match need {
                Some(k) if !iron_elsewhere => self.tool_worth(id, k),
                _ => 0.0,
            };
            // Short of salt: raw meat to keep and no salt to be had. It's worth the meat a
            // pasture gives in a cycle, which would otherwise have to be eaten before it rots.
            let salt_elsewhere = v.stored_salt.is_some() || self.for_sale(SALT);
            let salt_short = if needs_salt && !salt_elsewhere { cfg.meat_yield as f32 * beliefs[MEAT] } else { 0.0 };
            (
                cfg.tools && self.pays(id, self.mine_benefit(id, 0, iron_short), 0),
                cfg.salt && self.pays(id, self.mine_benefit(id, 1, salt_short), 0),
            )
        } else {
            (iron_ok, salt_ok)
        };
        if !hungry && (mine_iron || mine_salt) {
            if let Some(t) = self.mine_site(id, &owned, mine_iron, mine_salt) {
                add!(Choice::SetUp(t, Kind::Mine));
            }
        }
        priority = Priority::Bake;
        // Bake: wheat in hand, or stored nearby, or bought when baking pays
        // v1.13: stored raw meat is fetched to cook (first: it rots soonest), and meat is bought
        // when cooking it pays and it costs less than wheat (one of either makes one meal).
        let fetch_meat = if cfg.meat_trade { v.stored_meat } else { None };
        let buy_meat = meat_pays && coins as f32 >= beliefs[MEAT] && self.for_sale(MEAT);
        if want_bake {
            let bakery = v.bakery.expect("want_bake needs a bakery");
            if own_wheat > 0 || meat > 0 || bake_cured {
                add!(Choice::Bake(bakery));
            } else if room > 0 && held == 0 {
                let buy_wheat = bake_pays && coins as f32 >= beliefs[WHEAT] && self.for_sale(WHEAT);
                if let Some(t) = fetch_meat {
                    add!(Choice::FetchMeat(t));
                } else if let Some(t) = v.stored_wheat {
                    add!(Choice::FetchWheat(t));
                } else if buy_meat && !(buy_wheat && beliefs[WHEAT] <= beliefs[MEAT]) {
                    add!(Choice::BuyMeat);
                } else if buy_wheat {
                    add!(Choice::BuyWheat);
                }
            }
        } else if v.bakery.is_some() && room > 0 && held == 0 {
            if let Some(t) = fetch_meat {
                add!(Choice::FetchMeat(t));
            } else if buy_meat {
                add!(Choice::BuyMeat);
            }
        }
        priority = Priority::Craft;
        if craft {
            if let Some(t) = v.workshop_ready {
                add!(Choice::Craft(t));
            }
        }
        if let (Some(k), Some(t)) = (tool_make, tool_ws) {
            if ws_wood >= cfg.tool_wood && ws_iron >= cfg.tool_iron {
                add!(Choice::CraftTool(t, TOOLS[k] as u8));
            }
        }
        if let Some(t) = clothes_ws.filter(|_| ws_flax >= cfg.clothes_flax) {
            add!(Choice::CraftClothes(t));
        }
        priority = Priority::OpenStore;
        // Stores: a greedy person with coins to buy stock with may open one; traders buy at
        // the cheapest store and sell to the one paying most
        if cfg.stores && !hungry && held == 0 {
            if !v.family_shop && coins as f32 >= 20.0 * beliefs[FOOD] {
                let greed = self.npcs[id as usize].traits.greed;
                if let Some(t) = self.store_site(id, &owned) {
                    // Weighed (v1.12): the margin on the business the family does at stores,
                    // against farming the tile. Before, a greedy person opened one at random.
                    let open = if cfg.weigh_buildings {
                        self.pays(id, self.building_benefit(id, Kind::Store), 0)
                    } else {
                        self.rng.chance(greed * 0.05)
                    };
                    if open {
                        add!(Choice::SetUpStore(t));
                    }
                }
            }
            priority = Priority::Trade;
            if room > 0 {
                if let Some(choice) = self.trade_choice(id) {
                    add!(choice);
                }
            }
        }
        priority = Priority::Trade;
        // Finished baskets nobody in the family needs go to market
        if !order && room > 0 && held == 0 {
            if let Some(t) = v.workshop_stock {
                add!(Choice::FetchBasket(t));
            }
        }
        // Likewise finished clothes nobody in the family needs.
        if cfg.clothes && !self.family_needs_clothes(id) && room > 0 && held == 0 {
            if let Some(t) = v.clothes_stored.filter(|&t| self.tiles[t as usize].kind == Kind::Workshop && self.workshops[t as usize].clothes > 0) {
                add!(Choice::FetchClothes(t));
            }
        }
        priority = Priority::TearDown;
        if !craft && tool_make.is_none() && !make_clothes {
            // No order and baskets don't sell: an idle workshop goes back to being a farm, at once.
            if let Some(t) = self.idle_workshop(&owned, pos) {
                add!(Choice::SetUp(t, Kind::Farm));
            }
        }
        // An unneeded shed is torn down and the tile farmed again.
        if let Some(t) = self.unneeded_shed(id, &owned, pos) {
            add!(Choice::SetUp(t, Kind::Farm));
        }
        // Likewise a bakery nobody bakes at, or a second one of theirs, and a store nobody trades at.
        if let Some(t) = self.unneeded_bakery(&owned) {
            add!(Choice::SetUp(t, Kind::Farm));
        }
        if let Some(&t) = owned.iter().find(|&&t| {
            self.tiles[t as usize].kind == Kind::Store && self.step - self.shop_last_trade[t as usize] >= cfg.store_idle_steps
        }) {
            add!(Choice::SetUp(t, Kind::Farm));
        }
        // And a mine nobody digs at.
        if let Some(&t) = owned.iter().find(|&&t| {
            self.tiles[t as usize].kind == Kind::Mine && self.step - self.mine_used[t as usize] >= cfg.mine_idle_steps
        }) {
            add!(Choice::SetUp(t, Kind::Farm));
        }
        priority = Priority::Plant;
        if let Some(t) = self.nearest_plantable(id) {
            // Fertilizer first, if it's worth more in extra food than it costs at their estimates.
            // (it saves this share of a crop's growing time: worth that share of a harvest)
            let fert_pays = beliefs[FERT] < beliefs[WHEAT] * cfg.harvest_yield as f32 * (1.0 - cfg.fert_grow_factor);
            let has_farm = owned.iter().chain(self.npcs[id as usize].rented.iter()).any(|&t| self.tiles[t as usize].kind == Kind::Farm);
            if self.cfg.animals && fert_pays && has_farm && room > 0 && self.npcs[id as usize].count(FERT) == 0 && coins as f32 >= beliefs[FERT] {
                add!(Choice::BuyFertilizer);
            }
            add!(Choice::Plant(t));
        }
        priority = Priority::Mine;
        // Dig iron: the family workshop needs it, or it's worth at least half a loaf to them.
        // A salt mine digs salt when they'd use it or it's worth half a loaf.
        if !hungry && room > 0 && held == 0 {
            if let Some(t) = v.mine {
                let wanted = if self.tiles[t as usize].salt { salt_ok } else { cfg.tools && (tool_wants_iron || iron_ok) };
                if wanted {
                    add!(Choice::Mine(t));
                }
            }
        }
        priority = Priority::GetLand;
        // 9. Get land: claim free land nearby; otherwise rent or buy at the market
        if wants_land {
            let free = if cfg.claim_near_land && !owned.is_empty() { self.unowned_near_land(id) } else { self.nearest_unowned(pos) };
            match free {
                Some(t) => add!(Choice::Claim(t)),
                None if !self.rent_offers.is_empty() || !self.sale_offers.is_empty() => {
                    add!(Choice::SeekLand)
                }
                None => {}
            }
        }
        priority = Priority::SeekJob;
        // 9b. Jobs: someone with nothing to farm looks for work
        if cfg.jobs && !self.is_young(id) && !self.has_job(id) && !self.job_offers.is_empty() {
            let n = &self.npcs[id as usize];
            if n.crops.is_empty() && self.nearest_plantable(id).is_none() {
                add!(Choice::SeekJob);
            }
        }
        priority = Priority::ManageLand;
        // 10. Manage land: advertise land they can't use, or sell some when desperate; hire hands
        // for idle fields
        if let Some(choice) = self.manage_land_choice(id, hungry, food) {
            add!(choice);
        }
        if cfg.jobs && !hungry && self.wants_to_hire(id) {
            add!(Choice::PostJob);
        }
        // Coins they have no use for are lent out at the market
        if cfg.loans && !hungry && self.wants_to_lend(id) {
            add!(Choice::OfferLoan);
        }
        priority = Priority::Basket;
        // 11. Get a basket
        if !has_basket {
            if let Some(t) = v.basket_source {
                add!(Choice::GetBasket(t));
            } else if room > 0
                && coins as f32 >= beliefs[BASKET]
                && self.for_sale(BASKET)
            {
                // None in the family to pick up: buy one
                add!(Choice::BuyBasket);
            }
        }
        priority = Priority::Tools;
        // 11b. Get the tools they'd use (axes and hoes): from family storage, else bought.
        // Finished tools nobody in the family needs are taken from the workshop to sell.
        let need = self.family_tool_need(id);
        for k in 0..2 {
            let n = &self.npcs[id as usize];
            let good = TOOLS[k];
            if !n.tools[k] && self.uses_tool(id, k) {
                if let Some(t) = v.tool_stored[k].filter(|_| room > 0) {
                    add!(Choice::FetchTool(t, good as u8));
                } else if room > 0
                    && coins as f32 >= beliefs[good]
                    && (self.for_sale(good) || self.best_ask[good].1 != NONE)
                {
                    add!(Choice::BuyTool(good as u8));
                }
            } else if n.tools[k] && need != Some(k) && room > 0 && held == 0 {
                if let Some(t) = v.tool_stored[k].filter(|&t| self.tiles[t as usize].kind == Kind::Workshop && self.workshops[t as usize].tools[k] > 0) {
                    add!(Choice::FetchTool(t, good as u8));
                }
            }
        }
        priority = Priority::Clothes;
        // 11c. Clothes: from family storage, else bought while a set costs no more
        // than the bread it would save them.
        if cfg.clothes && !clothed {
            if let Some(t) = v.clothes_stored {
                // Put on at the spot: no free hand needed (most hold their bread).
                add!(Choice::GetClothes(t));
            } else if coins as f32 >= beliefs[CLOTHES]
                && beliefs[CLOTHES] <= self.clothes_worth(id)
                && (self.for_sale(CLOTHES) || self.best_ask[CLOTHES].1 != NONE)
            {
                add!(Choice::BuyClothes);
            }
        }
        priority = Priority::StockUp;
        // 12. Stock up (only if bread is for sale: otherwise they wait at an empty market)
        if food < reserve && room > 0 && coins as f32 >= beliefs[FOOD] * 2.0 && food_on_sale {
            add!(Choice::StockUp);
        }
        priority = Priority::Children;
        // 13. Have a child
        if self.can_reproduce(id, food + v.family_food) {
            add!(Choice::Reproduce);
        }
        priority = Priority::Chores;
        // 14. Chores: deliver wood to the family workshop's order or the family's shed site, then
        // tidy loose things into baskets and sheds
        let tool_wood = tool_ws.filter(|_| tool_wants_wood).map(|t| (t, cfg.tool_wood - ws_wood));
        let wood_target = v.workshop_needs_wood.filter(|_| craft).or(tool_wood).or(v.shed_needs_wood);
        self.npcs[id as usize].wants_wood = wood_target.is_some() && v.stored_wood.is_none();
        if let Some((ws, need)) = wood_target {
            if wood > 0 {
                add!(Choice::DeliverWood { from: NONE, to: ws });
            } else if room > 0 {
                if let Some(src) = v.stored_wood {
                    add!(Choice::DeliverWood { from: src, to: ws });
                } else if coins as f32 >= beliefs[WOOD] {
                    add!(Choice::BuyWood(need.min(room as u32) as u8));
                }
            }
        }
        priority = Priority::Salt;
        // 11c. Salt for curing: from family storage, else bought while it costs less than the meat
        // it saves.
        if needs_salt && room > 0 && held == 0 {
            if let Some(t) = v.stored_salt {
                add!(Choice::FetchSalt(t));
            } else if coins as f32 >= beliefs[SALT] && beliefs[SALT] < beliefs[MEAT] && self.for_sale(SALT) {
                add!(Choice::BuySalt);
            }
        }
        priority = Priority::Chores;
        // Iron for the family workshop's tool: from hand, from storage, or bought.
        if let Some(ws) = tool_ws.filter(|_| tool_wants_iron) {
            if iron > 0 {
                add!(Choice::DeliverIron { from: NONE, to: ws });
            } else if room > 0 {
                if let Some(src) = v.stored_iron {
                    add!(Choice::DeliverIron { from: src, to: ws });
                } else if coins as f32 >= beliefs[IRON]
                    && (self.for_sale(IRON) || self.best_ask[IRON].1 != NONE)
                {
                    add!(Choice::BuyIron((cfg.tool_iron - ws_iron).min(room as u32) as u8));
                }
            }
        }
        // Flax for the family workshop's clothes: from hand, from storage, or bought.
        if let Some(ws) = clothes_ws.filter(|_| clothes_wants_flax) {
            if flax > 0 {
                add!(Choice::DeliverFlax { from: NONE, to: ws });
            } else if room > 0 {
                if let Some(src) = v.stored_flax {
                    add!(Choice::DeliverFlax { from: src, to: ws });
                } else if coins as f32 >= beliefs[FLAX] && (self.for_sale(FLAX) || self.best_ask[FLAX].1 != NONE) {
                    add!(Choice::BuyFlax((cfg.clothes_flax - ws_flax).min(room as u32) as u8));
                }
            }
        }
        if let (Some((from, good)), Some(to)) = (v.loose, v.basket_room) {
            if from != to && room > 0 {
                add!(Choice::Tidy { from, to, good: good as u8 });
            }
        }
        priority = Priority::Fallback;
        // 15. Wander
        add!(Choice::Wander(self.random_nearby(pos, 4)));
        options
    }

    /// Stage 1–3 rule for what a tile becomes (stage 5 replaces it with prices): a family with no
    /// workshop nearby gets one from a member with spare land; a family whose workshop is short of
    /// wood, with no arboretum and no wood lying around, turns a tile into an arboretum.
    /// What a tile becomes, beyond farms and arboretums (which planting decides by price):
    /// - a **workshop** when the family has a basket order and no workshop nearby
    /// - a **shed** site when there's something to store, no room for it anywhere nearby on family
    ///   land, and no family shed nearby (built or being built)
    fn set_up_choice(&self, id: u32, v: &View, owned: &[u32], order: bool, has_surplus: bool) -> Option<Choice> {
        let n = &self.npcs[id as usize];
        let pos = n.pos;
        // Needs first, like the rest of the tree: only an adult who isn't hungry and has their food
        // reserve (held or stored) gives land over to buildings. Without this, every founder
        // turned land into a workshop and an arboretum at once and they all starved.
        let fed = n.hunger >= n.traits.hungry_below(&self.cfg)
            && n.count(FOOD) + v.family_food >= n.traits.food_reserve();
        if self.is_young(id) || !fed {
            return None;
        }
        // At most one workshop and one shed per person, from their own land, and only while they'd
        // still keep two tiles for growing: buildings come after food, never instead of it.
        let count = |kind: Kind| owned.iter().filter(|&&t| self.tiles[t as usize].kind == kind).count();
        let growing = owned
            .iter()
            .filter(|&&t| self.tiles[t as usize].kind.is_field())
            .count();
        if growing <= 2 {
            return None;
        }
        let free_tile = owned
            .iter()
            .copied()
            .filter(|&t| {
                let tile = &self.tiles[t as usize];
                tile.kind.is_field() && tile.crop_planter == NONE
            })
            .min_by_key(|&t| self.dist(pos, t));
        if order && !v.family_workshop && count(Kind::Workshop) == 0 && owned.len() >= self.cfg.tiles_for_workshop {
            return free_tile.map(|t| Choice::SetUp(t, Kind::Workshop));
        }
        // A shed only when the family needs the storage: something to store, no free place
        // on any family land, no shed already being built anywhere, and the family can afford the
        // wood at their own price (sheds cost material; crops and trees don't).
        let fam = self.family_state_of(id);
        // Weighed (v1.12): the goods the family has lost for want of a place, against farming the
        // tile and the wood. No coins needed: the family can cut the wood itself.
        if self.cfg.weigh_buildings {
            if self.cfg.sheds
                && v.storage_room.is_none()
                && fam.shed_sites == 0
                && self.pays(id, self.building_benefit(id, Kind::Shed), self.cfg.shed_wood)
            {
                return free_tile.map(|t| Choice::SetUp(t, Kind::Shed));
            }
            return None;
        }
        let shed_cost = self.cfg.shed_wood as f32 * n.price_belief[WOOD];
        if self.cfg.sheds
            && has_surplus
            && v.storage_room.is_none()
            && fam.storage_room == 0
            && fam.shed_sites == 0
            && fam.coins as f32 >= shed_cost
        {
            return free_tile.map(|t| Choice::SetUp(t, Kind::Shed));
        }
        None
    }

    /// Nearest owned workshop with no stock and nothing in progress, and (v1.11) no wood or iron
    /// left in it. Weighing buildings (v1.12), leftover wood and iron don't keep a workshop
    /// standing: what's already in it is spent either way, and the tile could be farmed. It's
    /// moved to the owner's storage when the workshop goes.
    fn idle_workshop(&self, owned: &[u32], pos: u32) -> Option<u32> {
        let leftovers_ok = self.cfg.weigh_buildings;
        owned
            .iter()
            .copied()
            .filter(|&t| {
                let ws = &self.workshops[t as usize];
                self.tiles[t as usize].kind == Kind::Workshop
                    && (leftovers_ok || (ws.wood == 0 && ws.iron == 0))
                    && ws.finished == 0
                    && ws.progress == 0
                    && ws.tool_progress == 0
                    && ws.tools == [0, 0]
                    && (leftovers_ok || ws.flax == 0)
                    && ws.cloth_progress == 0
                    && ws.clothes == 0
            })
            .min_by_key(|&t| self.dist(pos, t))
    }

    /// A shed the family can do without: built but empty while other family land has a shed's worth
    /// of free places, or a
    /// site nobody has brought wood to in `shed_abandon_steps`. Leased tiles are the tenant's to
    /// use, so they're left alone. Tearing down salvages nothing: the wood is gone.
    fn unneeded_shed(&self, id: u32, owned: &[u32], pos: u32) -> Option<u32> {
        if self.is_young(id) {
            return None;
        }
        let fam = self.family_state_of(id);
        owned
            .iter()
            .copied()
            .filter(|&t| {
                let sh = &self.sheds[t as usize];
                let kind = self.tiles[t as usize].kind;
                if !matches!(kind, Kind::Shed | Kind::Granary) || self.leases[t as usize].tenant != NONE {
                    return false;
                }
                if sh.built && kind == Kind::Granary {
                    // A granary that has stood empty and unused as long as a stalled site.
                    sh.units.is_empty() && self.step - sh.last_work >= self.cfg.shed_abandon_steps
                } else if sh.built {
                    // Empty, and the rest of the family's land has at least a shed's worth of
                    // free places, so losing it costs no storage the family is short of.
                    let cap = sh.capacity(&self.cfg);
                    sh.units.is_empty() && sh.baskets == 0 && (fam.storage_room as usize).saturating_sub(cap) >= cap
                } else {
                    self.step - sh.last_work >= self.cfg.shed_abandon_steps
                }
            })
            .min_by_key(|&t| self.dist(pos, t))
    }

    /// A bakery this person can do without: one nobody has baked at for `bakery_idle_steps`, or any
    /// but the most recently used if they own several (inherited ones pile up otherwise).
    fn unneeded_bakery(&self, owned: &[u32]) -> Option<u32> {
        let bakeries: Vec<u32> = owned
            .iter()
            .copied()
            .filter(|&t| self.tiles[t as usize].kind == Kind::Bakery && self.leases[t as usize].tenant == NONE)
            .collect();
        let newest = bakeries.iter().copied().max_by_key(|&t| self.bakery_used[t as usize]);
        bakeries
            .into_iter()
            .find(|&t| Some(t) != newest || self.step - self.bakery_used[t as usize] >= self.cfg.bakery_idle_steps)
    }

    /// Does anyone in the immediate family (self, parent, children) lack a basket?
    fn family_needs_basket(&self, id: u32) -> bool {
        let n = &self.npcs[id as usize];
        let lacks = |p: u32| p != NONE && self.npcs[p as usize].alive && !self.npcs[p as usize].basket;
        !n.basket || lacks(n.parent) || n.children.iter().any(|&c| lacks(c))
    }

    // ---- clothes ----

    /// Does anyone in the immediate family (self, parent, children) wear no clothes?
    fn family_needs_clothes(&self, id: u32) -> bool {
        let n = &self.npcs[id as usize];
        let lacks = |p: u32| p != NONE && self.npcs[p as usize].alive && self.npcs[p as usize].clothes_until == 0;
        lacks(id) || lacks(n.parent) || n.children.iter().any(|&c| lacks(c))
    }

    /// What a set of clothes is worth to this person: the bread it saves them while it lasts.
    fn clothes_worth(&self, id: u32) -> f32 {
        let cfg = &self.cfg;
        let saved = cfg.clothes_wear_steps as f32 / (cfg.clothes_hunger_every.max(1) * cfg.food_value) as f32;
        self.npcs[id as usize].price_belief[FOOD] * saved
    }

    /// Should the family workshop weave clothes: a set the family lacks (with none spare nearby, and
    /// cheaper to make than to buy), or sets to sell when they fetch more than their flax (by 20%).
    fn clothes_to_make(&self, id: u32, v: &View) -> bool {
        let cfg = &self.cfg;
        if !cfg.clothes {
            return false;
        }
        if self.family_needs_clothes(id)
            && v.clothes_stored.is_none()
            && (!cfg.weigh_buildings || self.cheaper_to_make(id, CLOTHES))
        {
            return true;
        }
        // For sale only while no unsold set is lying around: otherwise the stock piled up (115 sets
        // in workshops by year 50 in the first test).
        let b = &self.npcs[id as usize].price_belief;
        v.clothes_stored.is_none() && b[CLOTHES] > 1.2 * cfg.clothes_flax as f32 * b[FLAX]
    }

    fn hungriest_young_child(&self, id: u32) -> Option<u32> {
        let half = self.cfg.hunger_max / 2;
        let cfg = &self.cfg;
        self.npcs[id as usize]
            .children
            .iter()
            .copied()
            .filter(|&c| {
                let child = &self.npcs[c as usize];
                child.alive && self.is_young(c) && child.hunger < half && child.room(cfg) > 0
            })
            .min_by_key(|&c| self.npcs[c as usize].hunger)
    }

    /// The nearest relative (same family, any age) within reach who is hungry, holds no food and
    /// can take some. From the list refreshed every 10 steps.
    fn nearest_hungry_kin(&self, id: u32) -> Option<u32> {
        let n = &self.npcs[id as usize];
        let cfg = &self.cfg;
        self.hungry_kin
            .get(n.family as usize)?
            .iter()
            .copied()
            .filter(|&k| {
                let kin = &self.npcs[k as usize];
                k != id && kin.alive && kin.family == n.family && kin.count(FOOD) == 0 && kin.room(cfg) > 0
                    && self.dist(n.pos, kin.pos) <= cfg.claim_radius
            })
            .min_by_key(|&k| self.npcs[k as usize].hunger)
    }

    /// Where a hired hand takes the employer's wheat: the nearest of the employer's tiles with room
    /// to store it, or the market (to sell in the employer's name) if they have none. With no
    /// market, the nearest store that buys wheat, to sell it there in the employer's name; NONE if
    /// no store does either.
    fn delivery_spot(&self, id: u32) -> u32 {
        let n = &self.npcs[id as usize];
        let boss = &self.npcs[n.held_for as usize];
        let cfg = &self.cfg;
        boss.owned
            .iter()
            .copied()
            .filter(|&t| {
                let sh = &self.sheds[t as usize];
                let kind = self.tiles[t as usize].kind;
                sh.room(cfg) > 0
                    || (self.ground[t as usize].room(cfg) > 0 && !matches!(kind, Kind::Workshop | Kind::Shed | Kind::Store))
            })
            .min_by_key(|&t| self.dist(n.pos, t))
            .or_else(|| {
                if self.cfg.market {
                    return Some(self.market);
                }
                self.stores
                    .iter()
                    .copied()
                    .filter(|&t| self.store_bid(t, WHEAT).is_some())
                    .min_by_key(|&t| self.dist(n.pos, t))
            })
            .unwrap_or(NONE)
    }

    /// A hired hand with nowhere to take the employer's wheat leaves it where they stand (lost if
    /// the tile has no room): it isn't theirs to keep (no stealing), and isn't paid for.
    fn leave_held(&mut self, id: u32) {
        let pos = self.npcs[id as usize].pos;
        let held = std::mem::take(&mut self.npcs[id as usize].held);
        self.npcs[id as usize].held_for = NONE;
        for _ in 0..held {
            if let Some(u) = self.npcs[id as usize].take(WHEAT) {
                self.drop_unit(pos, u);
            }
        }
    }

    /// A tile to turn into the family's bakery: their own, with nothing
    /// growing, as long as they'd keep another tile to farm. One bakery per person.
    fn bakery_site(&self, id: u32, owned: &[u32]) -> Option<u32> {
        // Children may too; founders start at age 0.
        if owned.len() < 2 || owned.iter().any(|&t| self.tiles[t as usize].kind == Kind::Bakery) {
            return None;
        }
        let pos = self.npcs[id as usize].pos;
        owned
            .iter()
            .copied()
            .filter(|&t| {
                let tile = &self.tiles[t as usize];
                tile.kind.is_field()
                    && tile.crop_planter == NONE
                    && self.leases[t as usize].tenant == NONE
            })
            .min_by_key(|&t| self.dist(pos, t))
    }

    // ---- weighing buildings against farming (v1.12) ----

    /// What one of their tiles earns farmed, per crop cycle, at their own estimates: the best of
    /// wheat, trees and animals. This is what a building on the tile gives up.
    pub fn farm_value(&self, id: u32) -> f32 {
        let cfg = &self.cfg;
        let b = &self.npcs[id as usize].price_belief;
        let wheat = b[WHEAT] * cfg.harvest_yield as f32;
        let wood = b[WOOD] * cfg.wood_per_tree as f32;
        let animals = if cfg.animals {
            b[FERT] * cfg.pasture_yield as f32 + b[MEAT] * cfg.meat_yield as f32 - b[WHEAT] * cfg.pasture_feed as f32
        } else {
            0.0
        };
        wheat.max(wood).max(animals).max(0.0)
    }

    /// Does a building pay, against farming the tile? What it's expected to
    /// bring in per crop cycle has to beat the tile farmed, plus its wood at their price spread
    /// over the building's life.
    pub fn pays(&self, id: u32, benefit: f32, wood: u32) -> bool {
        let cfg = &self.cfg;
        let cycles = (cfg.building_life as f32 / cfg.grow_steps as f32).max(1.0);
        let cost = self.farm_value(id) + wood as f32 * self.npcs[id as usize].price_belief[WOOD] / cycles;
        benefit > cost
    }

    /// What each building would bring this person's family per crop cycle, from what the family
    /// has seen lately, at this person's estimates.
    pub fn building_benefit(&self, id: u32, kind: Kind) -> f32 {
        let cfg = &self.cfg;
        let n = &self.npcs[id as usize];
        let b = &n.price_belief;
        let seen = &self.families[n.family as usize].seen;
        let (step, cycle) = (self.step, cfg.grow_steps);
        match kind {
            // Wheat that would have rotted, saved (it keeps `granary_slowdown` times longer).
            Kind::Granary => seen.wheat_rotted.per(step, cycle) * (1.0 - 1.0 / cfg.granary_slowdown) * b[WHEAT],
            // Goods that would have been lost for want of a place.
            Kind::Shed => seen.no_room.per(step, cycle),
            // Their wheat and meat turned into bread: worth the difference.
            Kind::Bakery => seen.raw_food.per(step, cycle) * (b[FOOD] - b[WHEAT]).max(0.0),
            // The margin on as much business as the family does at other stores.
            Kind::Store => {
                let m = n.traits.markup();
                seen.store_business.per(step, cycle) * (m - 1.0) / m
            }
            _ => 0.0,
        }
    }

    /// A mine's worth per crop cycle for iron (k = 0) or salt (k = 1): what the family used,
    /// bought or sold lately (at most what one person digs in a cycle), at their price, plus
    /// `short`: what the mineral is worth to them right now if they need it and can't get it.
    fn mine_benefit(&self, id: u32, k: usize, short: f32) -> f32 {
        let cfg = &self.cfg;
        let n = &self.npcs[id as usize];
        let good = if k == 0 { IRON } else { SALT };
        let used = self.families[n.family as usize].seen.mineral[k].per(self.step, cfg.grow_steps);
        let most = cfg.grow_steps as f32 / cfg.mine_steps.max(1) as f32;
        used.min(most) * n.price_belief[good] + short
    }

    /// What an axe (k = 0) or hoe (k = 1) is worth per crop cycle to this person: the work it
    /// saves on each tree or field they grow, a step of work valued at a crop's worth over the
    /// work a field takes by hand. Nobody has traded tools at first, so their price says little.
    fn tool_worth(&self, id: u32, k: usize) -> f32 {
        let cfg = &self.cfg;
        let n = &self.npcs[id as usize];
        let kind = if k == 0 { Kind::Arboretum } else { Kind::Farm };
        let uses = n.crops.iter().chain(n.owned.iter()).filter(|&&t| self.tiles[t as usize].kind == kind).count().max(1);
        let (by_hand, with) = if k == 0 { (cfg.chop_steps, cfg.chop_steps_axe) } else { (cfg.till_steps, cfg.till_steps_hoe) };
        let step_worth = self.farm_value(id) / cfg.till_steps.max(1) as f32;
        uses as f32 * by_hand.saturating_sub(with) as f32 * step_worth
    }

    /// Make or buy (a workshop, v1.12): the item's materials at their estimates plus a crop cycle
    /// of the tile, against the cheapest price it's sold at. Anything nobody sells has to be made.
    fn cheaper_to_make(&self, id: u32, good: usize) -> bool {
        let cfg = &self.cfg;
        let b = &self.npcs[id as usize].price_belief;
        let materials = if good == BASKET {
            cfg.basket_wood as f32 * b[WOOD]
        } else if good == CLOTHES {
            cfg.clothes_flax as f32 * b[FLAX]
        } else {
            cfg.tool_iron as f32 * b[IRON] + cfg.tool_wood as f32 * b[WOOD]
        };
        let (ask, at) = self.best_ask[good];
        let buy = if at != NONE {
            ask as f32
        } else if let Some(l) = self.listings.iter().filter(|l| l.good as usize == good).min_by_key(|l| l.price) {
            l.price as f32
        } else {
            return true;
        };
        materials + self.farm_value(id) < buy
    }

    // ---- iron and tools ----

    /// Would this person use an axe (k = 0: they grow trees) or a hoe (k = 1: they farm, for
    /// themselves or as a hired hand)?
    fn uses_tool(&self, id: u32, k: usize) -> bool {
        let n = &self.npcs[id as usize];
        let grows = |kind: Kind| n.crops.iter().chain(n.owned.iter()).any(|&t| self.tiles[t as usize].kind == kind);
        if k == 0 { grows(Kind::Arboretum) } else { grows(Kind::Farm) || grows(Kind::Flax) || self.has_job(id) }
    }

    /// A tool someone in the immediate family (self, parent, children) would use and has none of,
    /// the hoe first. Index 0 = axe, 1 = hoe.
    fn family_tool_need(&self, id: u32) -> Option<usize> {
        let n = &self.npcs[id as usize];
        let mut people = vec![id];
        if n.parent != NONE && self.npcs[n.parent as usize].alive {
            people.push(n.parent);
        }
        people.extend(n.children.iter().copied().filter(|&c| self.npcs[c as usize].alive));
        [1, 0].into_iter().find(|&k| people.iter().any(|&p| !self.npcs[p as usize].tools[k] && self.uses_tool(p, k)))
    }

    /// Does a tool fetch more than what goes into it, at this person's estimates (by 20%)?
    fn tool_margin(&self, id: u32, k: usize) -> f32 {
        let b = &self.npcs[id as usize].price_belief;
        let cost = self.cfg.tool_iron as f32 * b[IRON] + self.cfg.tool_wood as f32 * b[WOOD];
        b[TOOLS[k]] - 1.2 * cost
    }

    /// What the family workshop should make: a tool the family lacks (with none spare nearby),
    /// else the tool with the better margin, if either sells.
    fn tool_to_make(&self, id: u32, v: &View) -> Option<usize> {
        if let Some(k) = self.family_tool_need(id).filter(|&k| v.tool_stored[k].is_none()) {
            // Weighed (v1.12): only if it's cheaper to make than to buy.
            if !self.cfg.weigh_buildings || self.cheaper_to_make(id, TOOLS[k]) {
                return Some(k);
            }
        }
        let (m0, m1) = (self.tool_margin(id, 0), self.tool_margin(id, 1));
        if m0.max(m1) <= 0.0 {
            return None;
        }
        Some(if m1 >= m0 { 1 } else { 0 })
    }

    /// Is there iron to be had: in hand, stored nearby, at the family workshop, from a family
    /// mine, or for sale?
    fn iron_obtainable(&self, id: u32, v: &View) -> bool {
        self.npcs[id as usize].count(IRON) > 0
            || v.stored_iron.is_some()
            || v.mine.is_some()
            || v.workshop.is_some_and(|t| self.workshops[t as usize].iron > 0)
            || self.best_ask[IRON].1 != NONE
            || self.for_sale(IRON)
    }

    /// A tile of theirs with an iron deposit to open a mine on: nothing growing, not leased, and
    /// they keep another tile. One mine each.
    fn mine_site(&self, id: u32, owned: &[u32], iron: bool, salt: bool) -> Option<u32> {
        if owned.len() < 2 || owned.iter().any(|&t| self.tiles[t as usize].kind == Kind::Mine) {
            return None;
        }
        let pos = self.npcs[id as usize].pos;
        owned
            .iter()
            .copied()
            .filter(|&t| {
                let tile = &self.tiles[t as usize];
                ((tile.ore && iron) || (tile.salt && salt))
                    && tile.kind.is_field()
                    && tile.crop_planter == NONE
                    && self.leases[t as usize].tenant == NONE
            })
            .min_by_key(|&t| self.dist(pos, t))
    }

    /// A tile for a granary: an adult who isn't hungry, with a free tile of their own (keeping
    /// two for growing). One each. No coins needed up front: the family can cut the wood itself,
    /// and a site that gets no wood for `shed_abandon_steps` is given up (unlike sheds, which need
    /// the coins for all their wood: at today's wood prices that stopped sheds being built).
    fn granary_site(&self, id: u32, v: &View, owned: &[u32]) -> Option<u32> {
        let n = &self.npcs[id as usize];
        if self.is_young(id) || n.hunger < n.traits.hungry_below(&self.cfg) || v.family_granary {
            return None;
        }
        let growing = |kind: Kind| kind.is_field();
        if owned.iter().filter(|&&t| growing(self.tiles[t as usize].kind)).count() <= 2
            || owned.iter().any(|&t| self.tiles[t as usize].kind == Kind::Granary)
        {
            return None;
        }
        owned
            .iter()
            .copied()
            .filter(|&t| {
                let tile = &self.tiles[t as usize];
                growing(tile.kind) && tile.crop_planter == NONE && self.leases[t as usize].tenant == NONE
            })
            .min_by_key(|&t| self.dist(n.pos, t))
    }

    /// Steps of work to cut a tree (k = 0) or prepare a field (k = 1), with or without the tool.
    /// Hungry, no bread, holding something to bake (their own wheat, raw or cured meat), and no
    /// family bakery in view.
    fn needs_oven(&self, id: u32) -> bool {
        let n = &self.npcs[id as usize];
        let hungry = n.hunger < n.traits.hungry_below(&self.cfg);
        let bakeable = n.count(WHEAT).saturating_sub(n.held as usize) > 0 || n.count(MEAT) > 0 || n.count(CURED) > 0;
        hungry && n.count(FOOD) == 0 && bakeable && self.scan(id).bakery.is_none()
    }

    /// Their soonest-rotting loaf in hand will spoil before they'd next get hungry, and eating it
    /// now wouldn't waste any of it (their hunger has room for a whole loaf).
    fn bread_spoils_first(&self, id: u32) -> bool {
        let cfg = &self.cfg;
        let n = &self.npcs[id as usize];
        if n.hunger + cfg.food_value > cfg.hunger_max {
            return false;
        }
        let soonest = n.carried.iter().filter_map(|u| if let Unit::Food(e) = u { Some(*e) } else { None }).min();
        let Some(expiry) = soonest else { return false };
        let until_hungry = n.hunger.saturating_sub(n.traits.hungry_below(cfg)) / cfg.hunger_decay.max(1);
        expiry <= self.step + until_hungry
    }

    /// Does this villager want more land? Claim by labor: as many fields as
    /// they can work in a crop cycle. Buildings don't count; only fields take field work.
    fn wants_land(&self, id: u32) -> bool {
        let n = &self.npcs[id as usize];
        if !self.cfg.claim_by_labor {
            return n.owned.len() + n.rented.len() < n.traits.target_tiles();
        }
        let fields = n
            .owned
            .iter()
            .chain(&n.rented)
            .filter(|&&t| self.tiles[t as usize].kind.is_field())
            .count();
        fields < self.labor_fields(id)
    }

    /// Fields one person can work in a crop cycle: tilling each one (quicker with a hoe) plus
    /// carrying its harvest in (one unit a trip by hand, a basket's worth with one) over a typical
    /// walk of half the claim radius, within `farm_share` of the cycle. Ambition nudges it by up
    /// to a quarter either way. Tools and baskets raise it, as they did historically.
    pub fn labor_fields(&self, id: u32) -> usize {
        let cfg = &self.cfg;
        let n = &self.npcs[id as usize];
        let till = self.work_needed(id, 1) as f32;
        let carry = if n.basket { cfg.basket_capacity as f32 } else { 1.0 };
        let trips = (cfg.harvest_yield as f32 / carry).ceil();
        let walk = (cfg.claim_radius as f32 / 2.0).max(1.0);
        let per_field = (till + trips * 2.0 * walk).max(1.0);
        let budget = cfg.grow_steps as f32 * cfg.farm_share;
        let nudge = 0.75 + 0.5 * n.traits.ambition;
        (budget / per_field * nudge).round().max(1.0) as usize
    }

    fn work_needed(&self, id: u32, k: usize) -> u32 {
        let has = self.npcs[id as usize].tools[k];
        match (k, has) {
            (0, false) => self.cfg.chop_steps,
            (0, true) => self.cfg.chop_steps_axe,
            (_, false) => self.cfg.till_steps,
            (_, true) => self.cfg.till_steps_hoe,
        }
    }

    /// Counts a chop or a field, and wears the tool if one was used: it may break.
    fn use_tool(&mut self, id: u32, k: usize) {
        let has = self.npcs[id as usize].tools[k];
        if k == 0 {
            self.stats.chops += 1;
            self.stats.chops_with_axe += u64::from(has);
        } else {
            self.stats.tilled += 1;
            self.stats.tilled_with_hoe += u64::from(has);
        }
        if has && self.rng.chance(self.cfg.tool_break_chance) {
            self.npcs[id as usize].tools[k] = false;
            self.stats.tools_broken[k] += 1;
        }
    }

    /// Fields this person owns that nobody is growing anything on (and that aren't leased).
    fn idle_fields(&self, id: u32) -> usize {
        self.npcs[id as usize]
            .owned
            .iter()
            .filter(|&&t| {
                let tile = &self.tiles[t as usize];
                matches!(tile.kind, Kind::Empty | Kind::Farm | Kind::Flax)
                    && tile.crop_planter == NONE
                    && self.leases[t as usize].tenant == NONE
            })
            .count()
    }

    /// The wage this person would offer: their food estimate less a cut that grows with greed.
    fn wage_offer(&self, id: u32) -> Coins {
        let n = &self.npcs[id as usize];
        (n.price_belief[FOOD] * (1.0 - 0.5 * n.traits.greed)).round().max(1.0) as Coins
    }

    /// An adult with idle fields (more than they're working) and the coins to pay for a few
    /// harvests, who has no job posted already.
    fn wants_to_hire(&self, id: u32) -> bool {
        if self.is_young(id) || self.idle_fields(id) < self.cfg.idle_fields_to_hire {
            return false;
        }
        let affordable = self.npcs[id as usize].coins >= self.wage_offer(id) * self.cfg.harvest_yield as Coins * 5;
        affordable && !self.job_offers.iter().any(|o| o.employer == id)
    }

    fn nearest_ripe_crop(&self, id: u32) -> Option<u32> {
        let n = &self.npcs[id as usize];
        n.crops
            .iter()
            .copied()
            .filter(|&t| self.crop_ripe(t))
            .filter(|&t| {
                // With nowhere to put any of it, there's no point walking there (v1.12).
                let owner = self.tiles[t as usize].owner;
                let hired = owner != NONE && self.tile_family(t) != Some(n.family) && self.leases[t as usize].tenant != id;
                !self.cfg.harvest_waits || self.harvest_room(id, t, hired)
            })
            .min_by_key(|&t| self.dist(n.pos, t))
    }

    fn nearest_plantable(&self, id: u32) -> Option<u32> {
        let n = &self.npcs[id as usize];
        let mut tiles: Vec<u32> = n.owned.clone();
        tiles.extend_from_slice(&n.rented);
        if n.parent != NONE && self.is_young(id) && self.npcs[n.parent as usize].alive {
            tiles.extend_from_slice(&self.npcs[n.parent as usize].owned);
        }
        let hired = self.has_job(id);
        if hired {
            tiles.extend_from_slice(&self.npcs[n.employer as usize].owned);
        }
        let tiles: Vec<u32> = tiles.into_iter().filter(|&t| self.can_use(id, t)).collect();
        // Stage 5: a person only tends land within reach (`claim_radius`). Land further away goes
        // unworked: it's the land worth renting out or selling. A hired hand walks to the
        // employer's fields wherever they are: that's the job.
        tiles
            .into_iter()
            .filter(|&t| {
                let tile = &self.tiles[t as usize];
                tile.crop_planter == NONE
                    && tile.kind.is_field()
                    && (self.dist(n.pos, t) <= self.cfg.claim_radius || (hired && self.employed_on(id, t)))
            })
            .min_by_key(|&t| self.dist(n.pos, t))
    }

    /// The free tile in view (within `claim_radius` of where they stand) closest to the rest of
    /// their land; nearest to them on a tie.
    fn unowned_near_land(&self, id: u32) -> Option<u32> {
        let pos = self.npcs[id as usize].pos;
        let (x, y) = self.xy(pos);
        let r = self.cfg.claim_radius as i64;
        let (w, h) = (self.cfg.width as i64, self.cfg.height as i64);
        let mut best: Option<(u32, (u32, u32))> = None;
        for yy in (y as i64 - r).max(0)..=(y as i64 + r).min(h - 1) {
            for xx in (x as i64 - r).max(0)..=(x as i64 + r).min(w - 1) {
                let t = self.idx(xx as u32, yy as u32);
                let tile = &self.tiles[t as usize];
                if self.is_market(t) || tile.owner != NONE || tile.crop_planter != NONE {
                    continue;
                }
                let key = (self.isolation(id, t), self.dist(pos, t));
                if best.is_none_or(|(_, b)| key < b) {
                    best = Some((t, key));
                }
            }
        }
        best.map(|(t, _)| t)
    }

    fn nearest_unowned(&self, pos: u32) -> Option<u32> {
        let (x, y) = self.xy(pos);
        let r = self.cfg.claim_radius as i64;
        let (w, h) = (self.cfg.width as i64, self.cfg.height as i64);
        let mut best: Option<(u32, u32)> = None;
        for yy in (y as i64 - r).max(0)..=(y as i64 + r).min(h - 1) {
            for xx in (x as i64 - r).max(0)..=(x as i64 + r).min(w - 1) {
                let t = self.idx(xx as u32, yy as u32);
                let tile = &self.tiles[t as usize];
                if self.is_market(t) || tile.owner != NONE || tile.crop_planter != NONE {
                    continue;
                }
                let d = self.dist(pos, t);
                if best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((t, d));
                }
            }
        }
        best.map(|(t, _)| t)
    }

    /// `food` counts what they hold plus food stored on family land nearby: holding only one thing
    /// at a time, a person's wealth lives mostly in storage.
    fn can_reproduce(&mut self, id: u32, food: usize) -> bool {
        let cfg = self.cfg;
        let n = &self.npcs[id as usize];
        let living_children = n.children.iter().filter(|&&c| self.npcs[c as usize].alive).count();
        // Careful births (v1.14): enough food for the parent's reserve and the child's whole
        // childhood, a living (crops or a job), and no hunger in the family for ten years.
        // The budget covers the 16 years of childhood: the parent and the child both eat, and the
        // parent's own fields (wheat and animals) keep producing, a harvest every crop cycle. On
        // top of the v1.13 test (the reserve and the baby's food in hand now), never instead of it:
        // counting future harvests alone let anyone with fields have more children than before.
        let now_ok = food >= n.traits.food_reserve() + cfg.birth_food;
        let (food, need) = if cfg.careful_births {
            let childhood = (cfg.adult_age * cfg.hunger_decay).div_ceil(cfg.food_value) as usize;
            let cycles = (cfg.adult_age / cfg.grow_steps) as usize;
            let fields = n
                .crops
                .iter()
                .filter(|&&t| matches!(self.tiles[t as usize].kind, Kind::Farm | Kind::Empty | Kind::Pasture))
                .count();
            let coming = fields * cfg.harvest_yield as usize * cycles;
            (food + coming, n.traits.food_reserve() + 2 * childhood.max(cfg.birth_food))
        } else {
            (food, n.traits.food_reserve() + cfg.birth_food)
        };
        let last_starved = self.families[n.family as usize].last_starved;
        let careful_ok = !cfg.careful_births
            || ((!n.crops.is_empty() || n.employer != NONE)
                && (last_starved == NONE || self.step - last_starved >= cfg.careful_birth_memory));
        let ready = n.age >= cfg.adult_age
            && n.hunger > cfg.hunger_max * 7 / 10
            && n.count(FOOD) >= 1
            && now_ok
            && food >= need
            && careful_ok
            && living_children < n.traits.wanted_children()
            && (n.last_birth == 0 || self.step - n.last_birth >= cfg.birth_cooldown);
        if !ready {
            return false;
        }
        if self.alive.len() >= cfg.max_population as usize {
            self.stats.births_blocked_by_cap += 1;
            return false;
        }
        true
    }

    /// Ripe crops left too long rot in the field. Trees don't: wood waits to be logged.
    fn prune_rotten_crops(&mut self, id: u32) {
        let step = self.step;
        let crops = std::mem::take(&mut self.npcs[id as usize].crops);
        let mut kept = Vec::with_capacity(crops.len());
        for t in crops {
            let limit = self.grow_time(t) + self.cfg.rot_steps;
            let tile = &mut self.tiles[t as usize];
            if tile.crop_planter != id {
                continue;
            }
            if tile.kind == Kind::Farm && step - tile.crop_planted > limit {
                tile.crop_planter = NONE;
                tile.fertilized = false;
                let standing = self.cfg.harvest_yield.saturating_sub(tile.taken as u32);
                let partly = tile.taken > 0;
                self.stats.crops_rotted += standing as u64;
                // Half brought in and the rest left to rot: there was nowhere to put it.
                if partly {
                    self.stats.harvest_rotted_standing += standing as u64;
                    let value = standing as f32 * self.npcs[id as usize].price_belief[WHEAT];
                    let f = self.npcs[id as usize].family as usize;
                    self.families[f].seen.no_room.add(value, step);
                }
            } else {
                kept.push(t);
            }
        }
        self.npcs[id as usize].crops = kept;
    }

    // ---- doing ----

    fn move_toward(&mut self, id: u32, target: u32) {
        let from = self.npcs[id as usize].pos;
        let next = self.step_toward(from, target);
        self.npcs[id as usize].pos = next;
        let pile = std::mem::take(&mut self.coin_piles[next as usize]);
        self.npcs[id as usize].coins += pile;
    }

    /// Changes what a tile is used for. A crop or trees on it are lost.
    fn set_up(&mut self, t: u32, kind: Kind) {
        let tile = &mut self.tiles[t as usize];
        if tile.crop_planter != NONE {
            let planter = tile.crop_planter;
            tile.crop_planter = NONE;
            self.npcs[planter as usize].crops.retain(|&c| c != t);
        }
        if self.tiles[t as usize].kind == Kind::Store && kind != Kind::Store {
            // Closing a store: what's left on the shelves goes to market in the owner's name, or
            // with no market onto the owner's land.
            let owner = self.tiles[t as usize].owner;
            let stock = std::mem::take(&mut self.shop_stock[t as usize]);
            for unit in stock {
                if owner == NONE {
                    self.lose(unit);
                    continue;
                }
                if !self.cfg.market {
                    self.stash(owner, unit);
                    continue;
                }
                let n = &self.npcs[owner as usize];
                let price = (n.price_belief[unit.good()] * n.traits.markup()).round().max(1.0) as Coins;
                self.listings.push(Listing { seller: owner, good: unit.good() as u8, price, expiry: unit.expiry(), repriced_at: self.step });
            }
            self.stats.stores_closed += 1;
        }
        if self.tiles[t as usize].kind == Kind::Workshop && kind != Kind::Workshop {
            // A workshop given up: leftover wood and iron go to the owner's storage.
            let owner = self.tiles[t as usize].owner;
            let ws = &mut self.workshops[t as usize];
            let (wood, iron) = (std::mem::take(&mut ws.wood), std::mem::take(&mut ws.iron));
            let (flax, clothes) = (std::mem::take(&mut ws.flax), std::mem::take(&mut ws.clothes));
            ws.cloth_progress = 0;
            let units = std::iter::repeat(Unit::Wood)
                .take(wood as usize)
                .chain(std::iter::repeat(Unit::Iron).take(iron as usize))
                .chain(std::iter::repeat(Unit::Flax).take(flax as usize))
                .chain(std::iter::repeat(Unit::Clothes).take(clothes as usize));
            for unit in units.collect::<Vec<_>>() {
                if owner == NONE {
                    self.lose(unit);
                } else {
                    self.stash(owner, unit);
                }
            }
        }
        if matches!(self.tiles[t as usize].kind, Kind::Shed | Kind::Granary) {
            // Tearing down: wood delivered to an unfinished site is lost with it.
            let sh = std::mem::take(&mut self.sheds[t as usize]);
            if !sh.built {
                self.stats.wood_lost += sh.wood as u64;
            }
            self.stats.sheds_torn_down += 1;
        }
        if let Some(k) = BUILDINGS.iter().position(|&b| b == kind) {
            if self.tiles[t as usize].kind != kind {
                self.stats.buildings_started[k] += 1;
            }
        }
        self.tiles[t as usize].kind = kind;
        if kind == Kind::Bakery {
            self.bakery_used[t as usize] = self.step;
        }
        if kind == Kind::Store {
            self.shop_last_trade[t as usize] = self.step;
        }
        if kind == Kind::Mine {
            self.mine_used[t as usize] = self.step;
            self.stats.mines_opened += 1;
        }
        if matches!(kind, Kind::Shed | Kind::Granary) {
            self.sheds[t as usize] = Shed { last_work: self.step, ..Shed::default() };
        }
    }

    fn execute(&mut self, id: u32) {
        let i = id as usize;
        let step = self.step;
        let cfg = self.cfg;
        let pos = self.npcs[i].pos;
        match self.npcs[i].task {
            Task::Idle => {}
            Task::Wander(t) => {
                if pos == t {
                    self.npcs[i].task = Task::Idle;
                } else {
                    self.move_toward(id, t);
                }
            }
            Task::Harvest(t) => {
                if pos != t {
                    return self.move_toward(id, t);
                }
                if self.tiles[t as usize].crop_planter == id && self.crop_ripe(t) {
                    let tile = self.tiles[t as usize];
                    let owner = tile.owner;
                    let hired = owner != NONE
                        && self.tile_family(t) != Some(self.npcs[i].family)
                        && self.leases[t as usize].tenant != id;
                    // Nowhere to put anything: don't start (with the v1.12 harvest).
                    if cfg.harvest_waits && !self.harvest_room(id, t, hired) {
                        self.npcs[i].task = Task::Idle;
                        return;
                    }
                    // Cutting a tree down is work: quick with an axe, slow by hand. A tree
                    // already felled (some wood taken) needs no more.
                    if tile.kind == Kind::Arboretum && tile.taken == 0 {
                        if (self.npcs[i].work as u32) < self.work_needed(id, 0) {
                            self.npcs[i].work += 1;
                            return;
                        }
                        self.use_tool(id, 0);
                    }
                    let (unit, count) = match tile.kind {
                        Kind::Arboretum => (Unit::Wood, cfg.wood_per_tree),
                        Kind::Pasture => (Unit::Fertilizer(step + cfg.fertilizer_rot_steps), cfg.pasture_yield),
                        Kind::Flax => (Unit::Flax, cfg.flax_yield),
                        // Farms grow wheat, which bakeries make into bread.
                        // Fertilizer makes it grow faster, not bigger.
                        _ => (Unit::Wheat(step + cfg.wheat_rot_steps), cfg.harvest_yield),
                    };
                    // Animals give raw meat as well as fertilizer. Meat first: it rots
                    // soonest, so it's what the hands should carry.
                    let mut units: Vec<Unit> = Vec::new();
                    if tile.kind == Kind::Pasture {
                        units.extend(std::iter::repeat(Unit::Meat(step + cfg.meat_rot_steps)).take(cfg.meat_yield as usize));
                    }
                    units.extend(std::iter::repeat(unit).take(count as usize));
                    let total = units.len();
                    let mut taken = tile.taken as usize;
                    let family = if hired { self.npcs[owner as usize].family } else { self.npcs[i].family };
                    let mut raw = 0.0;
                    while taken < total {
                        let u = units[taken];
                        let placed = if hired { self.hired_harvest(id, t, u) } else { self.produce(id, t, u) };
                        if !placed {
                            if cfg.harvest_waits {
                                break;
                            }
                            // v1.11: what doesn't fit is thrown away.
                            self.count_made(u);
                            self.stats.harvest_wasted[u.good()] += 1;
                            self.lose(u);
                        } else if matches!(u, Unit::Wheat(_) | Unit::Meat(_)) {
                            raw += 1.0;
                        }
                        taken += 1;
                    }
                    if raw > 0.0 {
                        self.families[family as usize].seen.raw_food.add(raw, step);
                    }
                    if taken < total {
                        // The rest stays standing for another trip.
                        self.tiles[t as usize].taken = taken as u8;
                        self.stats.harvest_left_standing += (total - taken) as u64;
                    } else {
                        self.tiles[t as usize].crop_planter = NONE;
                        self.tiles[t as usize].fertilized = false;
                        self.tiles[t as usize].taken = 0;
                        self.npcs[i].crops.retain(|&c| c != t);
                    }
                }
                self.npcs[i].task = Task::Idle;
            }
            Task::Plant(t) => {
                if pos != t {
                    return self.move_toward(id, t);
                }
                let tile = self.tiles[t as usize];
                if self.can_use(id, t)
                    && tile.crop_planter == NONE
                    && tile.kind.is_field()
                {
                    // What to grow is decided on arrival; preparing the field keeps that choice.
                    if self.npcs[i].work == 0 {
                        // A hired hand grows food: that's what the employer is paying for.
                        let kind = if self.tile_family(t) != Some(self.npcs[i].family) && self.employed_on(id, t) {
                            Kind::Farm
                        } else {
                            self.choose_crop(id)
                        };
                        self.tiles[t as usize].kind = kind;
                    }
                    // Preparing a field for wheat is work: quick with a hoe, slow by hand.
                    if matches!(self.tiles[t as usize].kind, Kind::Farm | Kind::Flax) {
                        if (self.npcs[i].work as u32) < self.work_needed(id, 1) {
                            self.npcs[i].work += 1;
                            return;
                        }
                        self.use_tool(id, 1);
                    }
                    self.plant(id, t);
                }
                self.npcs[i].work = 0;
                self.npcs[i].task = Task::Idle;
            }
            Task::Claim(t) => {
                if pos != t {
                    return self.move_toward(id, t);
                }
                let tile = self.tiles[t as usize];
                if !self.is_market(t) && tile.owner == NONE && tile.crop_planter == NONE {
                    self.tiles[t as usize].owner = id;
                    self.npcs[i].owned.push(t);
                    // Claimed by someone hungry with wheat and no bakery to bake it in: the new
                    // tile becomes their bakery, and they bake straight away.
                    if tile.kind.is_field() && self.needs_oven(id) {
                        self.set_up(t, Kind::Bakery);
                        self.npcs[i].task = Task::Bake { at: t, progress: 0 };
                        return;
                    }
                    // An abandoned workshop or shed is kept as it is, leftovers included.
                    if tile.kind.is_field() && self.work_needed(id, 1) > 0 {
                        // Fields take work to prepare: planting is its own task.
                        self.npcs[i].work = 0;
                        self.npcs[i].task = Task::Plant(t);
                        return;
                    }
                    if tile.kind.is_field() {
                        let kind = self.choose_crop(id);
                        self.tiles[t as usize].kind = kind;
                        self.plant(id, t);
                    }
                }
                self.npcs[i].task = Task::Idle;
            }
            Task::Sell { wood, wheat } => {
                if self.cfg.market && pos != self.market {
                    return self.move_toward(id, self.market);
                }
                self.observe_market(id);
                self.list_surplus(id, wood, wheat);
                self.npcs[i].task = Task::Idle;
            }
            Task::Buy { good, want, waited } => {
                if self.cfg.market && pos != self.market {
                    return self.move_toward(id, self.market);
                }
                if waited == 0 {
                    self.observe_market(id);
                }
                self.try_buy(id, good as usize, want as usize, waited);
            }
            Task::Feed(child) => {
                let c = child as usize;
                // A young child is fed until they hold food; an adult relative only while they
                // have none (wider family support).
                let kin_ok = cfg.family_help && self.npcs[c].family == self.npcs[i].family && self.npcs[c].count(FOOD) == 0;
                if !self.npcs[c].alive || !(self.is_young(child) || kin_ok) || self.npcs[i].count(FOOD) == 0 {
                    self.npcs[i].task = Task::Idle;
                } else if self.dist(pos, self.npcs[c].pos) <= 1 {
                    if self.npcs[c].room(&cfg) > 0 {
                        let unit = self.npcs[i].take(FOOD).expect("checked above");
                        self.npcs[c].carried.push(unit);
                        if !self.is_young(child) {
                            self.stats.kin_fed += 1;
                        }
                    }
                    self.npcs[i].task = Task::Idle;
                } else {
                    let target = self.npcs[c].pos;
                    self.move_toward(id, target);
                }
            }
            Task::Haul { from, to, good, picked } => {
                let good = good as usize;
                if !picked {
                    if pos != from {
                        return self.move_toward(id, from);
                    }
                    let took = self.pick_up(id, from, good);
                    if took == 0 || to == NONE {
                        self.npcs[i].task = Task::Idle;
                    } else {
                        self.npcs[i].task = Task::Haul { from, to, good: good as u8, picked: true };
                    }
                    return;
                }
                if pos != to {
                    return self.move_toward(id, to);
                }
                self.put_down(id, to, good, usize::MAX);
                self.npcs[i].task = Task::Idle;
            }
            Task::Store { to, wood, wheat } => {
                if pos != to {
                    return self.move_toward(id, to);
                }
                let n = &self.npcs[i];
                let extra_food = n.count(FOOD).saturating_sub(n.reserve(&cfg));
                let extra_fert = n.count(FERT).saturating_sub(n.fert_keep());
                // Only their own wheat: an employer's wheat in hand isn't theirs to store.
                let own_wheat = n.count(WHEAT).saturating_sub(n.held as usize);
                self.put_down(id, to, FOOD, extra_food);
                self.put_down(id, to, FERT, extra_fert);
                if wheat {
                    self.put_down(id, to, WHEAT, own_wheat);
                    self.put_down(id, to, MEAT, usize::MAX);
                    self.put_down(id, to, CURED, usize::MAX);
                }
                if wood {
                    self.put_down(id, to, WOOD, usize::MAX);
                }
                if !self.npcs[i].keep_iron {
                    self.put_down(id, to, IRON, usize::MAX);
                }
                if !self.npcs[i].keep_salt {
                    self.put_down(id, to, SALT, usize::MAX);
                }
                if !self.npcs[i].keep_flax {
                    self.put_down(id, to, FLAX, usize::MAX);
                }
                self.npcs[i].task = Task::Idle;
            }
            Task::GetBasket(t) => {
                if pos != t {
                    return self.move_toward(id, t);
                }
                if !self.npcs[i].basket && self.may_take(id, t) {
                    if self.workshops[t as usize].finished > 0 {
                        self.workshops[t as usize].finished -= 1;
                        self.npcs[i].basket = true;
                    } else if self.ground[t as usize].basket && self.ground[t as usize].items.is_empty() {
                        self.ground[t as usize].basket = false;
                        self.npcs[i].basket = true;
                    }
                }
                self.npcs[i].task = Task::Idle;
            }
            Task::PayRent(t) => {
                if self.cfg.market && pos != self.market {
                    return self.move_toward(id, self.market);
                }
                self.pay_rent(id, t);
                self.npcs[i].task = Task::Idle;
            }
            Task::SeekLand { waited } => {
                if self.cfg.market && pos != self.market {
                    return self.move_toward(id, self.market);
                }
                if waited == 0 {
                    self.observe_market(id);
                    self.observe_land(id);
                }
                // One look at the board per trip: it only changes every few steps.
                self.seek_land(id);
                self.npcs[i].task = Task::Idle;
            }
            Task::Offer { tile, sale } => {
                if self.cfg.market && pos != self.market {
                    return self.move_toward(id, self.market);
                }
                self.list_land(id, tile, sale);
                self.npcs[i].task = Task::Idle;
            }
            Task::PostJob => {
                if self.cfg.market && pos != self.market {
                    return self.move_toward(id, self.market);
                }
                self.observe_market(id);
                if self.wants_to_hire(id) {
                    let wage = self.wage_offer(id);
                    self.job_offers.push(JobOffer { employer: id, wage, posted_at: step, repriced_at: step });
                }
                self.npcs[i].task = Task::Idle;
            }
            Task::SeekJob => {
                if self.cfg.market && pos != self.market {
                    return self.move_toward(id, self.market);
                }
                self.take_job(id);
                self.npcs[i].task = Task::Idle;
            }
            Task::SellAtStore { at, wood, wheat } => {
                if pos != at {
                    return self.move_toward(id, at);
                }
                // Everything surplus the store will take: bread beyond the reserve, their own wheat,
                // wood, spare baskets, fertilizer beyond what they keep.
                let n = &self.npcs[i];
                let mut goods: Vec<(usize, usize)> = vec![
                    (FOOD, n.count(FOOD).saturating_sub(n.reserve(&cfg))),
                    (BASKET, n.count(BASKET)),
                    (FERT, n.count(FERT).saturating_sub(n.fert_keep())),
                    (AXE, n.count(AXE)),
                    (HOE, n.count(HOE)),
                    (CLOTHES, n.count(CLOTHES)),
                ];
                if !n.keep_flax {
                    goods.push((FLAX, n.count(FLAX)));
                }
                if !n.keep_iron {
                    goods.push((IRON, n.count(IRON)));
                }
                if wheat {
                    goods.push((WHEAT, n.count(WHEAT).saturating_sub(n.held as usize)));
                    goods.push((MEAT, n.count(MEAT)));
                    goods.push((CURED, n.count(CURED)));
                }
                if !n.keep_salt {
                    goods.push((SALT, n.count(SALT)));
                }
                if wood {
                    goods.push((WOOD, n.count(WOOD)));
                }
                if !cfg.market {
                    self.observe_market(id);
                }
                for (good, count) in goods {
                    let min = self.npcs[i].price_belief[good] * 0.9;
                    for _ in 0..count {
                        if !self.store_bid(at, good).is_some_and(|p| p as f32 >= min) || !self.sell_one_to_store(id, at, good) {
                            break;
                        }
                    }
                    // No market to fall back on: a bid lower than they hoped moves their estimate a
                    // tenth of the way toward it, as an unsold market listing would.
                    if !cfg.market && count > 0 && self.npcs[i].count(good) > 0 {
                        if let Some(p) = self.store_bid(at, good) {
                            let b = &mut self.npcs[i].price_belief[good];
                            *b += (p as f32 - *b) * 0.1;
                        }
                    }
                }
                self.npcs[i].task = Task::Idle;
            }
            Task::BuyAtStore { at, good, want } => {
                if pos != at {
                    return self.move_toward(id, at);
                }
                let good = good as usize;
                if !cfg.market {
                    self.observe_market(id);
                }
                let n = &self.npcs[i];
                let urgency = if good == FOOD { 1.0 - n.hunger as f32 / cfg.hunger_max as f32 } else { 0.25 };
                let max = n.price_belief[good] * (1.0 + urgency);
                let mut bought = 0;
                for _ in 0..want.max(1) {
                    if !self.store_ask(at, good).is_some_and(|p| p as f32 <= max) || !self.buy_one_from_store(id, at, good) {
                        break;
                    }
                    bought += 1;
                }
                // No market to fall back on: dearer than they thought moves their estimate a tenth of
                // the way toward the ask, as waiting at the market would.
                if !cfg.market && bought == 0 {
                    if let Some(p) = self.store_ask(at, good) {
                        let b = &mut self.npcs[i].price_belief[good];
                        *b += (p as f32 - *b) * 0.1;
                    }
                }
                self.npcs[i].task = Task::Idle;
            }
            Task::Trade { from, to, good, bought } => {
                let good = good as usize;
                if !bought {
                    if pos != from {
                        return self.move_toward(id, from);
                    }
                    // Buy while the margin still holds against what `to` pays.
                    let mut got = 0;
                    while let (Some(ask), Some(bid)) = (self.store_ask(from, good), self.store_bid(to, good)) {
                        if (bid as f32) < ask as f32 * 1.15 || !self.buy_one_from_store(id, from, good) {
                            break;
                        }
                        got += 1;
                        if got >= 5 {
                            break;
                        }
                    }
                    self.npcs[i].task = if got > 0 { Task::Trade { from, to, good: good as u8, bought: true } } else { Task::Idle };
                    return;
                }
                if pos != to {
                    return self.move_toward(id, to);
                }
                // Whatever doesn't sell there stays theirs, to sell like any other surplus.
                while self.npcs[i].count(good) > if good == FOOD { self.npcs[i].reserve(&cfg) } else { 0 } {
                    if !self.sell_one_to_store(id, to, good) {
                        break;
                    }
                }
                self.npcs[i].task = Task::Idle;
            }
            Task::OfferLoan => {
                if self.cfg.market && pos != self.market {
                    return self.move_toward(id, self.market);
                }
                self.observe_market(id);
                if self.wants_to_lend(id) {
                    let amount = self.spare_coins(id);
                    let rate = self.loan_rate(id);
                    self.loan_offers.push(LoanOffer { lender: id, amount, rate, posted_at: step, repriced_at: step });
                }
                self.npcs[i].task = Task::Idle;
            }
            Task::Bake { at, progress } => {
                if pos != at {
                    return self.move_toward(id, at);
                }
                let n = &self.npcs[i];
                // Cured meat only when they're short of food: it keeps, cooked food doesn't.
                let cook_cured = n.count(FOOD) < n.reserve(&cfg);
                let own = n.count(WHEAT).saturating_sub(n.held as usize) + n.count(MEAT) + if cook_cured { n.count(CURED) } else { 0 };
                if self.tiles[at as usize].kind != Kind::Bakery || !self.may_take(id, at) || own == 0 {
                    self.npcs[i].task = Task::Idle;
                    return;
                }
                let progress = progress + 1;
                if (progress as u32) < cfg.bake_steps {
                    self.npcs[i].task = Task::Bake { at, progress };
                    return;
                }
                // One wheat becomes one bread; one raw meat one cooked meal (meat is cooked
                // at a bakery like bread). Meat first: it rots sooner.
                self.bakery_used[at as usize] = step;
                let n = &self.npcs[i];
                let own_wheat = n.count(WHEAT) > n.held as usize;
                if self.npcs[i].take(MEAT).is_some() {
                    self.stats.meat_cooked += 1;
                } else if own_wheat {
                    self.npcs[i].take(WHEAT);
                    self.stats.wheat_baked += 1;
                } else {
                    self.npcs[i].take(CURED);
                    self.stats.cured_cooked += 1;
                }
                self.stats.food_created += 1;
                self.npcs[i].carried.push(Unit::Food(step + cfg.rot_steps));
                let n = &self.npcs[i];
                let hungry = n.hunger < n.traits.hungry_below(&cfg);
                self.npcs[i].task = if hungry || own == 1 { Task::Idle } else { Task::Bake { at, progress: 0 } };
            }
            Task::Deliver(to) => {
                if self.npcs[i].held == 0 {
                    self.npcs[i].task = Task::Idle;
                    return;
                }
                if pos != to {
                    return self.move_toward(id, to);
                }
                let boss = self.npcs[i].held_for;
                if !self.npcs[boss as usize].alive {
                    // The employer died on the way: nobody to deliver to, so the hand keeps it.
                    let n = &mut self.npcs[i];
                    n.held = 0;
                    n.held_for = NONE;
                    n.task = Task::Idle;
                    return;
                }
                let before = self.npcs[i].held;
                let to_store = !cfg.market && self.tiles[to as usize].kind == Kind::Store;
                let delivered = if to_store {
                    // No market: sold to the store at its bid, the coins going to the employer.
                    let mut sold = 0;
                    while sold < before {
                        let (Some(price), Some(owner)) = (self.store_bid(to, WHEAT), self.store_owner(to)) else { break };
                        let Some(u) = self.npcs[i].take(WHEAT) else { break };
                        self.npcs[owner as usize].coins -= price;
                        self.npcs[boss as usize].coins += price;
                        self.stats.trade(price);
                        self.stats.goods_sold(WHEAT, price);
                        self.shop_stock[to as usize].push(u);
                        self.shop_last_trade[to as usize] = step;
                        self.stats.store_bought += 1;
                        self.stats.store_trades_coins = self.stats.store_trades_coins.saturating_add(price);
                        self.stats.trades[WHEAT] += 1;
                        self.stats.last_price[WHEAT] = price;
                        sold += 1;
                    }
                    sold
                } else if cfg.market && to == self.market {
                    // No room on the employer's land: sell it in their name; the coins are theirs.
                    let (belief, markup) = (self.npcs[boss as usize].price_belief[WHEAT], self.npcs[boss as usize].traits.markup());
                    let price = (belief * markup).round().max(1.0) as Coins;
                    for _ in 0..before {
                        if let Some(u) = self.npcs[i].take(WHEAT) {
                            self.listings.push(Listing { seller: boss, good: WHEAT as u8, price, expiry: u.expiry(), repriced_at: step });
                        }
                    }
                    before
                } else {
                    let had = self.npcs[i].count(WHEAT);
                    self.put_down(id, to, WHEAT, before as usize);
                    (had - self.npcs[i].count(WHEAT)) as u32
                };
                let n = &mut self.npcs[i];
                n.held -= delivered.min(n.held);
                if n.held == 0 {
                    n.held_for = NONE;
                }
                self.pay_wage(id, boss, delivered);
                self.npcs[i].task = Task::Idle;
            }
            Task::Mine { at, progress } => {
                if pos != at {
                    return self.move_toward(id, at);
                }
                if self.tiles[at as usize].kind != Kind::Mine || !self.may_take(id, at) || self.npcs[i].room(&cfg) == 0 {
                    self.npcs[i].task = Task::Idle;
                    return;
                }
                let progress = progress + 1;
                if (progress as u32) < cfg.mine_steps {
                    self.npcs[i].task = Task::Mine { at, progress };
                    return;
                }
                self.mine_used[at as usize] = step;
                if self.tiles[at as usize].salt {
                    self.stats.salt_created += 1;
                    self.npcs[i].carried.push(Unit::Salt);
                } else {
                    self.stats.iron_created += 1;
                    self.npcs[i].carried.push(Unit::Iron);
                }
                let n = &self.npcs[i];
                let hungry = n.hunger < n.traits.hungry_below(&cfg);
                self.npcs[i].task = if hungry || n.room(&cfg) == 0 { Task::Idle } else { Task::Mine { at, progress: 0 } };
            }
            Task::Cure { progress } => {
                let n = &self.npcs[i];
                if n.count(MEAT) == 0 || n.count(SALT) < cfg.salt_per_cure as usize {
                    self.npcs[i].task = Task::Idle;
                    return;
                }
                let progress = progress + 1;
                if (progress as u32) < cfg.cure_steps {
                    self.npcs[i].task = Task::Cure { progress };
                    return;
                }
                // One raw meat and its salt become one cured meat, which keeps far longer.
                self.npcs[i].take(MEAT);
                for _ in 0..cfg.salt_per_cure {
                    self.npcs[i].take(SALT);
                }
                self.stats.meat_cured += 1;
                self.stats.salt_used += cfg.salt_per_cure as u64;
                let f = self.npcs[i].family as usize;
                self.families[f].seen.mineral[1].add(cfg.salt_per_cure as f32, step);
                self.npcs[i].carried.push(Unit::Cured(step + cfg.cured_rot_steps));
                self.npcs[i].task = Task::Cure { progress: 0 };
            }
            Task::CraftTool { at, tool } => {
                if pos != at {
                    return self.move_toward(id, at);
                }
                let ws = self.workshops[at as usize];
                let ready = self.tiles[at as usize].kind == Kind::Workshop
                    && self.may_take(id, at)
                    && ws.iron >= cfg.tool_iron
                    && ws.wood >= cfg.tool_wood;
                if !ready {
                    self.npcs[i].task = Task::Idle;
                    return;
                }
                let ws = &mut self.workshops[at as usize];
                ws.tool_progress += 1;
                if ws.tool_progress >= cfg.tool_craft_steps {
                    ws.tool_progress = 0;
                    ws.iron -= cfg.tool_iron;
                    ws.wood -= cfg.tool_wood;
                    self.stats.iron_used += cfg.tool_iron as u64;
                    self.stats.wood_used += cfg.tool_wood as u64;
                    let f = self.npcs[i].family as usize;
                    self.families[f].seen.mineral[0].add(cfg.tool_iron as f32, self.step);
                    let k = if tool as usize == AXE { 0 } else { 1 };
                    self.stats.tools_made[k] += 1;
                    // The maker uses it if they have none; otherwise it goes into the workshop's
                    // stock, for the family or to sell.
                    if !self.npcs[i].tools[k] {
                        self.npcs[i].tools[k] = true;
                    } else {
                        self.workshops[at as usize].tools[k] += 1;
                    }
                    self.npcs[i].task = Task::Idle;
                }
            }
            Task::GetClothes(t) => {
                if pos != t {
                    return self.move_toward(id, t);
                }
                if self.npcs[i].clothes_until == 0 && self.may_take(id, t) {
                    let tile_kind = self.tiles[t as usize].kind;
                    let found = if tile_kind == Kind::Workshop && self.workshops[t as usize].clothes > 0 {
                        self.workshops[t as usize].clothes -= 1;
                        true
                    } else if let Some(k) = self.sheds[t as usize].units.iter().position(|u| *u == Unit::Clothes) {
                        self.sheds[t as usize].units.swap_remove(k);
                        true
                    } else if let Some(k) = self.shop_stock[t as usize].iter().position(|u| *u == Unit::Clothes) {
                        self.shop_stock[t as usize].swap_remove(k);
                        true
                    } else if let Some(k) = self.ground[t as usize].items.iter().position(|u| *u == Unit::Clothes) {
                        self.ground[t as usize].items.swap_remove(k);
                        true
                    } else {
                        false
                    };
                    if found {
                        self.npcs[i].clothes_until = step + cfg.clothes_wear_steps;
                    }
                }
                self.npcs[i].task = Task::Idle;
            }
            Task::CraftClothes(at) => {
                if pos != at {
                    return self.move_toward(id, at);
                }
                let ready = self.tiles[at as usize].kind == Kind::Workshop
                    && self.may_take(id, at)
                    && self.workshops[at as usize].flax >= cfg.clothes_flax;
                if !ready {
                    self.npcs[i].task = Task::Idle;
                    return;
                }
                let ws = &mut self.workshops[at as usize];
                ws.cloth_progress += 1;
                if ws.cloth_progress >= cfg.clothes_craft_steps {
                    ws.cloth_progress = 0;
                    ws.flax -= cfg.clothes_flax;
                    self.stats.flax_used += cfg.clothes_flax as u64;
                    self.stats.clothes_made += 1;
                    // The weaver wears them if they have none; otherwise they go into the
                    // workshop's stock, for the family or to sell.
                    if self.npcs[i].clothes_until == 0 {
                        self.npcs[i].clothes_until = step + cfg.clothes_wear_steps;
                    } else {
                        self.workshops[at as usize].clothes += 1;
                    }
                    self.npcs[i].task = Task::Idle;
                }
            }
            Task::Craft(t) => {
                if pos != t {
                    return self.move_toward(id, t);
                }
                let ready = self.tiles[t as usize].kind == Kind::Workshop
                    && self.may_take(id, t)
                    && self.workshops[t as usize].wood >= cfg.basket_wood;
                if !ready {
                    self.npcs[i].task = Task::Idle;
                    return;
                }
                let ws = &mut self.workshops[t as usize];
                ws.progress += 1;
                if ws.progress >= cfg.craft_steps {
                    ws.progress = 0;
                    ws.wood -= cfg.basket_wood;
                    self.stats.wood_used += cfg.basket_wood as u64;
                    self.stats.baskets_made += 1;
                    self.finish_basket(id, t);
                    self.npcs[i].task = Task::Idle;
                }
            }
        }
    }

    /// Puts down one non-food unit where they stand (lost if the tile has no room).
    fn free_hands(&mut self, id: u32) {
        let pos = self.npcs[id as usize].pos;
        let n = &mut self.npcs[id as usize];
        let held = n.held as usize;
        let Some(k) = n.carried.iter().position(|u| u.good() != FOOD && (u.good() != WHEAT || n.count(WHEAT) > held)) else {
            return;
        };
        let unit = n.carried.swap_remove(k);
        self.drop_unit(pos, unit);
    }

    /// A finished basket goes to the maker if they have none, else onto the workshop's ground,
    /// else into the workshop's stock.
    /// Baskets made for the market (no family order) go into stock, to be taken and sold.
    fn finish_basket(&mut self, id: u32, t: u32) {
        let for_market = !self.family_needs_basket(id);
        if !self.npcs[id as usize].basket {
            self.npcs[id as usize].basket = true;
        } else if for_market {
            self.workshops[t as usize].finished += 1;
        } else if !self.ground[t as usize].basket {
            self.ground[t as usize].basket = true;
        } else {
            self.workshops[t as usize].finished += 1;
        }
    }

    /// A harvested unit goes into the harvester's hands, else onto the tile, else it's lost.
    /// A hired hand's harvest on someone else's field belongs to the field's owner (no
    /// stealing). It's left on the field as far as the tile has room; the rest the hand carries
    /// for the owner and delivers to the owner's storage, or sells in the owner's name. The
    /// employer pays the wage per unit as it's left or delivered.
    fn hired_harvest(&mut self, id: u32, t: u32, unit: Unit) -> bool {
        let cfg = self.cfg;
        let owner = self.tiles[t as usize].owner;
        let i = id as usize;
        let n = &self.npcs[i];
        let can_carry = n.room(&cfg) > 0 && unit.good() == WHEAT && (n.held == 0 || n.held_for == owner);
        if self.ground[t as usize].room(&cfg) > 0 {
            self.count_made(unit);
            self.ground[t as usize].items.push(unit);
            self.pay_wage(id, owner, 1);
        } else if can_carry {
            self.count_made(unit);
            let n = &mut self.npcs[i];
            n.carried.push(unit);
            n.held += 1;
            n.held_for = owner;
        } else {
            // Nowhere to put it and not theirs to keep.
            return false;
        }
        true
    }

    /// Room to bring in some of the crop on `t`: in hand, or on the tile.
    fn harvest_room(&self, id: u32, t: u32, hired: bool) -> bool {
        let cfg = &self.cfg;
        let n = &self.npcs[id as usize];
        let owner = self.tiles[t as usize].owner;
        let hands = n.room(cfg) > 0 && (!hired || n.held == 0 || n.held_for == owner);
        hands || self.ground[t as usize].room(cfg) > 0
    }

    /// Pays a hired hand for `units` left or delivered to `boss`, if `boss` is who they work for.
    /// If the employer can't pay in full, the hand gets what they have and the job ends.
    fn pay_wage(&mut self, id: u32, boss: u32, units: u32) {
        let i = id as usize;
        if units == 0 || boss == NONE || self.npcs[i].employer != boss || !self.npcs[boss as usize].alive {
            return;
        }
        self.stats.hired_food += units as u64;
        let due = self.npcs[i].wage * units as Coins;
        let paid = due.min(self.npcs[boss as usize].coins);
        self.npcs[boss as usize].coins -= paid;
        self.npcs[i].coins += paid;
        self.stats.trade(paid);
        self.stats.wages_paid = self.stats.wages_paid.saturating_add(paid as u64);
        if paid < due {
            self.npcs[i].employer = NONE;
            self.stats.jobs_unpaid += 1;
        }
    }

    fn count_made(&mut self, unit: Unit) {
        match unit {
            Unit::Food(_) => self.stats.food_created += 1,
            Unit::Wood => self.stats.wood_created += 1,
            Unit::Fertilizer(_) => self.stats.fert_created += 1,
            Unit::Wheat(_) => self.stats.wheat_created += 1,
            Unit::Basket => self.stats.baskets_made += 1,
            Unit::Iron => self.stats.iron_created += 1,
            Unit::Axe => self.stats.tools_made[0] += 1,
            Unit::Hoe => self.stats.tools_made[1] += 1,
            Unit::Meat(_) => self.stats.meat_created += 1,
            Unit::Salt => self.stats.salt_created += 1,
            Unit::Cured(_) => self.stats.meat_cured += 1,
            Unit::Flax => self.stats.flax_created += 1,
            Unit::Clothes => self.stats.clothes_made += 1,
        }
    }

    /// Puts a newly made unit in the maker's hands, else on the tile. False (and nothing made)
    /// if there's room in neither.
    fn produce(&mut self, id: u32, t: u32, unit: Unit) -> bool {
        let cfg = self.cfg;
        if self.npcs[id as usize].room(&cfg) > 0 {
            self.count_made(unit);
            self.npcs[id as usize].carried.push(unit);
        } else if self.ground[t as usize].room(&cfg) > 0 {
            self.count_made(unit);
            self.ground[t as usize].items.push(unit);
        } else {
            return false;
        }
        true
    }

    fn lose(&mut self, unit: Unit) {
        match unit {
            Unit::Food(_) => self.stats.food_lost += 1,
            Unit::Wood => self.stats.wood_lost += 1,
            Unit::Fertilizer(_) => self.stats.fert_lost += 1,
            Unit::Wheat(_) => self.stats.wheat_lost += 1,
            Unit::Basket => self.stats.baskets_lost += 1,
            Unit::Iron => self.stats.iron_lost += 1,
            Unit::Axe => self.stats.tools_lost[0] += 1,
            Unit::Hoe => self.stats.tools_lost[1] += 1,
            Unit::Meat(_) => self.stats.meat_lost += 1,
            Unit::Salt => self.stats.salt_lost += 1,
            Unit::Cured(_) => self.stats.cured_lost += 1,
            Unit::Flax => self.stats.flax_lost += 1,
            Unit::Clothes => self.stats.clothes_lost += 1,
        }
    }

    /// Picks up as much of `good` from the tile as it can hold. Returns how many.
    fn pick_up(&mut self, id: u32, t: u32, good: usize) -> usize {
        if !self.may_take(id, t) {
            return 0;
        }
        let cfg = self.cfg;
        if good == BASKET {
            // A finished basket from the workshop's stock, carried as one item.
            let ws = &mut self.workshops[t as usize];
            if ws.finished == 0 || self.npcs[id as usize].room(&cfg) == 0 {
                return 0;
            }
            ws.finished -= 1;
            self.npcs[id as usize].carried.push(Unit::Basket);
            return 1;
        }
        // Finished clothes from the workshop's stock first.
        if good == CLOTHES && self.tiles[t as usize].kind == Kind::Workshop && self.workshops[t as usize].clothes > 0 {
            if self.npcs[id as usize].room(&cfg) == 0 {
                return 0;
            }
            self.workshops[t as usize].clothes -= 1;
            self.npcs[id as usize].carried.push(Unit::Clothes);
            return 1;
        }
        // A finished tool from the workshop's stock first.
        if let Some(k) = TOOLS.iter().position(|&g| g == good) {
            if self.tiles[t as usize].kind == Kind::Workshop && self.workshops[t as usize].tools[k] > 0 {
                if self.npcs[id as usize].room(&cfg) == 0 {
                    return 0;
                }
                self.workshops[t as usize].tools[k] -= 1;
                self.npcs[id as usize].carried.push(Unit::of(good, NONE));
                return 1;
            }
        }
        let mut took = 0;
        while self.npcs[id as usize].room(&cfg) > 0 {
            // From the shed first, then a family store's shelf, then the ground.
            let sh = &mut self.sheds[t as usize];
            let shelf = &mut self.shop_stock[t as usize];
            let granary = self.tiles[t as usize].kind == Kind::Granary;
            let unit = if let Some(k) = sh.units.iter().position(|u| u.good() == good) {
                sh.last_work = self.step;
                let u = sh.units.swap_remove(k);
                if granary { out_of_granary(u, self.step, self.cfg.granary_slowdown) } else { u }
            } else if let Some(k) = shelf.iter().position(|u| u.good() == good) {
                shelf.swap_remove(k)
            } else {
                let g = &mut self.ground[t as usize];
                let Some(k) = g.items.iter().position(|u| u.good() == good) else { break };
                g.items.swap_remove(k)
            };
            self.npcs[id as usize].carried.push(unit);
            took += 1;
        }
        took
    }

    /// Puts down up to `max` of `good` at the tile: wood into a workshop that needs it, otherwise
    /// onto the ground while there's room. Whatever doesn't fit stays in hand.
    fn put_down(&mut self, id: u32, t: u32, good: usize, max: usize) {
        let cfg = self.cfg;
        let mut placed = 0;
        while placed < max {
            let kind = self.tiles[t as usize].kind;
            let ws = &self.workshops[t as usize];
            let to_workshop = kind == Kind::Workshop
                && ((good == WOOD && ws.wood < cfg.basket_wood)
                    || (good == IRON && ws.iron < 2 * cfg.tool_iron)
                    || (good == FLAX && ws.flax < 2 * cfg.clothes_flax));
            let granary = kind == Kind::Granary;
            let to_site = (kind == Kind::Shed || granary) && good == WOOD && !self.sheds[t as usize].built;
            // A granary takes wheat only.
            let to_shed = (kind == Kind::Shed || (granary && good == WHEAT)) && self.sheds[t as usize].room(&cfg) > 0;
            let to_store = kind == Kind::Store && self.shop_stock[t as usize].len() < cfg.store_places as usize;
            if to_store {
                let Some(unit) = self.npcs[id as usize].take(good) else { break };
                self.shop_stock[t as usize].push(unit);
                placed += 1;
                continue;
            }
            if !to_workshop && !to_site && !to_shed && self.ground[t as usize].room(&cfg) == 0 {
                break;
            }
            let Some(unit) = self.npcs[id as usize].take(good) else { break };
            if to_workshop && good == IRON {
                self.workshops[t as usize].iron += 1;
            } else if to_workshop && good == FLAX {
                self.workshops[t as usize].flax += 1;
            } else if to_workshop {
                self.workshops[t as usize].wood += 1;
            } else if to_site {
                let sh = &mut self.sheds[t as usize];
                sh.wood += 1;
                sh.last_work = self.step;
                let need = if granary { cfg.granary_wood } else { cfg.shed_wood };
                if sh.wood >= need {
                    // The wood becomes the shed (or granary).
                    sh.built = true;
                    sh.wood = 0;
                    self.stats.wood_used += need as u64;
                    if granary {
                        self.stats.granaries_built += 1;
                    } else {
                        self.stats.sheds_built += 1;
                    }
                }
            } else if to_shed {
                // In a granary wheat rots `granary_slowdown` times more slowly: what's left of its
                // life is stretched on the way in and shrunk again on the way out.
                let unit = if granary { self.into_granary(unit) } else { unit };
                self.sheds[t as usize].last_work = self.step;
                self.sheds[t as usize].units.push(unit);
            } else {
                self.ground[t as usize].items.push(unit);
            }
            placed += 1;
        }
    }

    /// Stage 5: food or trees, whichever earns more at this person's own price estimates (a farm or
    /// arboretum switches instantly). The dice blur close calls: the comparison is made with
    /// up to 25% noise either way, so the town doesn't flip all at once.
    fn choose_crop(&mut self, id: u32) -> Kind {
        let cfg = self.cfg;
        // The family's own needs come first: if its workshop or shed site is waiting for wood and
        // this person has no tree growing, they plant one whatever the price. Prices decide what
        // gets grown for the market. Without this, wood was never planted (no trades, so no price
        // to make it worth it), so no baskets, so nobody could carry food to sell.
        let n = &self.npcs[id as usize];
        // Own food first: someone with no food crop growing plants food, whatever the prices say.
        // At the start nobody has traded, every estimate is the same, and 3 fertilizer beats 2
        // food: without this the founders all raised animals and starved by step 1,300.
        let has_food = n.crops.iter().any(|&t| self.tiles[t as usize].kind == Kind::Farm);
        if !has_food {
            return Kind::Farm;
        }
        let has_tree = n.crops.iter().any(|&t| self.tiles[t as usize].kind == Kind::Arboretum);
        if n.wants_wood && !has_tree {
            return Kind::Arboretum;
        }
        // Likewise flax when the family workshop is waiting for it to weave clothes.
        let has_flax = n.crops.iter().any(|&t| self.tiles[t as usize].kind == Kind::Flax);
        if cfg.clothes && n.wants_flax && !has_flax {
            return Kind::Flax;
        }
        let b = self.npcs[id as usize].price_belief;
        let food = b[WHEAT] * cfg.harvest_yield as f32;
        let wood = b[WOOD] * cfg.wood_per_tree as f32 * self.rng.range(0.8, 1.25);
        // Animals need wheat to be stocked: only someone holding the feed considers them,
        // and the feed counts against what they'd earn (fertilizer and meat).
        let n = &self.npcs[id as usize];
        let has_feed = n.count(WHEAT).saturating_sub(n.held as usize) >= cfg.pasture_feed as usize;
        let fert = if cfg.animals && has_feed {
            let gain = b[FERT] * cfg.pasture_yield as f32 + b[MEAT] * cfg.meat_yield as f32 - b[WHEAT] * cfg.pasture_feed as f32;
            gain * self.rng.range(0.8, 1.25)
        } else {
            0.0
        };
        let flax = if cfg.clothes { b[FLAX] * cfg.flax_yield as f32 * self.rng.range(0.8, 1.25) } else { 0.0 };
        if flax > food && flax > wood && flax > fert {
            Kind::Flax
        } else if wood > food && wood >= fert {
            Kind::Arboretum
        } else if fert > food {
            Kind::Pasture
        } else {
            Kind::Farm
        }
    }

    fn plant(&mut self, id: u32, t: u32) {
        let tile = &mut self.tiles[t as usize];
        if tile.kind == Kind::Empty {
            tile.kind = Kind::Farm;
        }
        tile.crop_planter = id;
        tile.crop_planted = self.step;
        tile.fertilized = false;
        tile.taken = 0;
        // Stocking a pasture feeds the animals wheat for the cycle; without the feed it's
        // farmed instead.
        let pasture = tile.kind == Kind::Pasture;
        if pasture {
            let n = &self.npcs[id as usize];
            if n.count(WHEAT).saturating_sub(n.held as usize) >= self.cfg.pasture_feed as usize {
                for _ in 0..self.cfg.pasture_feed {
                    self.npcs[id as usize].take(WHEAT);
                }
                self.stats.wheat_fed += self.cfg.pasture_feed as u64;
            } else {
                self.tiles[t as usize].kind = Kind::Farm;
            }
        }
        // A farmer holding fertilizer puts it on the crop (it makes the wheat grow faster).
        if matches!(self.tiles[t as usize].kind, Kind::Farm | Kind::Flax) && self.npcs[id as usize].take(FERT).is_some() {
            self.tiles[t as usize].fertilized = true;
            self.stats.fert_used += 1;
        }
        self.npcs[id as usize].crops.push(t);
    }

    fn list_surplus(&mut self, id: u32, wood: bool, wheat: bool) {
        let step = self.step;
        let cfg = self.cfg;
        let n = &mut self.npcs[id as usize];
        let mut sell: Vec<Unit> = Vec::new();
        // Their own wheat only; spare baskets always (they have one in use, or would have equipped
        // it).
        if wheat {
            let own = n.count(WHEAT).saturating_sub(n.held as usize);
            for _ in 0..own {
                sell.extend(n.take(WHEAT));
            }
            for good in [MEAT, CURED] {
                while let Some(u) = n.take(good) {
                    sell.push(u);
                }
            }
        }
        // Spare baskets and tools always (they have one in use, or would have equipped it), and
        // iron their family workshop isn't waiting for.
        for good in [BASKET, AXE, HOE, CLOTHES] {
            while let Some(u) = n.take(good) {
                sell.push(u);
            }
        }
        if !n.keep_flax {
            while let Some(u) = n.take(FLAX) {
                sell.push(u);
            }
        }
        if !n.keep_iron {
            while let Some(u) = n.take(IRON) {
                sell.push(u);
            }
        }
        if !n.keep_salt {
            while let Some(u) = n.take(SALT) {
                sell.push(u);
            }
        }
        let extra_food = n.count(FOOD).saturating_sub(n.reserve(&cfg));
        for _ in 0..extra_food {
            sell.extend(n.take(FOOD)); // the oldest food goes; the freshest is kept
        }
        if wood {
            while let Some(u) = n.take(WOOD) {
                sell.push(u);
            }
        }
        // Fertilizer beyond what they keep for their next crops is sold.
        while n.count(FERT) > n.fert_keep() {
            sell.extend(n.take(FERT));
        }
        for unit in sell {
            let good = unit.good();
            let price = (n.price_belief[good] * n.traits.markup()).round().max(1.0) as Coins;
            let expiry = unit.expiry();
            self.listings.push(Listing { seller: id, good: good as u8, price, expiry, repriced_at: step });
        }
    }

    /// Is anything of `good` on offer: listed at the market, or (with no market) on a store shelf?
    pub fn for_sale(&self, good: usize) -> bool {
        self.listings.iter().any(|l| l.good as usize == good) || (!self.cfg.market && self.best_ask[good].1 != NONE)
    }

    /// With no market, a buyer who finds no store selling a good posts what they'd pay on the
    /// "wanted" board in the menu, as they would at the market.
    fn post_wanted(&mut self, id: u32, good: usize) {
        let n = &self.npcs[id as usize];
        let urgency = if good == FOOD { 1.0 - n.hunger as f32 / self.cfg.hunger_max as f32 } else { 0.25 };
        let offer = ((n.price_belief[good] * (1.0 + urgency)).round() as Coins).min(n.coins);
        let f = n.family as usize;
        self.families[f].seen.store_business.add(offer as f32, self.step);
        self.stats.wanted_this_year[good] += 1;
        let (bid, at) = self.wanted[good];
        if offer > 0 && (bid <= offer || self.step - at > 1_000) {
            self.wanted[good] = (offer, self.step);
        }
    }

    /// Puts a unit on the owner's land (a shed first, then open ground), or loses it if there's no
    /// room anywhere. With no market, a closing store's stock and goods seized for a debt go here.
    fn stash(&mut self, owner: u32, unit: Unit) {
        let cfg = self.cfg;
        // A basket is left as a placed basket (a loose basket unit on the ground or in a shed isn't
        // a thing: before v1.12 those went uncounted and vanished).
        if unit == Unit::Basket {
            match self.npcs[owner as usize].owned.first() {
                Some(&t) => self.drop_basket(t),
                None => self.lose(unit),
            }
            return;
        }
        let owned = &self.npcs[owner as usize].owned;
        let shed = owned.iter().copied().find(|&t| self.tiles[t as usize].kind == Kind::Shed && self.sheds[t as usize].room(&cfg) > 0);
        let ground = owned.iter().copied().find(|&t| {
            !matches!(self.tiles[t as usize].kind, Kind::Workshop | Kind::Shed | Kind::Store) && self.ground[t as usize].room(&cfg) > 0
        });
        match (shed, ground) {
            (Some(t), _) => self.sheds[t as usize].units.push(unit),
            (None, Some(t)) => self.ground[t as usize].items.push(unit),
            _ => {
                self.note_no_room(owner, unit);
                self.lose(unit);
            }
        }
    }

    /// What someone notices about prices: the cheapest asking price of each good (at the market,
    /// or with no market the cheapest store's, shown in the menu), or, if none is for sale, what a
    /// buyer recently offered and couldn't get (the "wanted" board, seen within the last 1,000
    /// steps). Their estimate moves a tenth of the way toward it. This is how word of demand
    /// reaches producers: without it, nobody would ever learn that wood is wanted.
    fn observe_market(&mut self, id: u32) {
        let step = self.step;
        for good in 0..GOODS {
            let cheapest = if self.cfg.market {
                self.listings.iter().filter(|l| l.good as usize == good).map(|l| l.price).min()
            } else {
                Some(self.best_ask[good]).filter(|a| a.1 != NONE).map(|a| a.0)
            };
            let (bid, at) = self.wanted[good];
            let signal = match cheapest {
                Some(p) => p as f32,
                None if bid > 0 && step - at <= 1_000 => bid as f32,
                None => continue,
            };
            let n = &mut self.npcs[id as usize];
            let coins = n.coins as f32;
            let b = &mut n.price_belief[good];
            let moved = *b + (signal - *b) * 0.1;
            // Word of a high price can't make anyone value a good above what they could pay.
            *b = if moved > *b { moved.min(coins.max(*b)) } else { moved };
        }
    }

    fn try_buy(&mut self, id: u32, good: usize, want: usize, waited: u16) {
        let i = id as usize;
        let cfg = self.cfg;
        let (hunger, belief) = (self.npcs[i].hunger, self.npcs[i].price_belief[good]);
        let urgency = if good == FOOD { 1.0 - hunger as f32 / cfg.hunger_max as f32 } else { 0.25 };
        let max_price = (belief * (1.0 + urgency)).round().max(1.0) as Coins;
        let mut bought = 0;
        // Cheapest price seen that was more than this NPC would pay (but could afford).
        let mut too_pricey: Option<Coins> = None;
        let mut broke = false;
        let mut nothing_for_sale = false;
        while bought < want.max(1) && (self.npcs[i].room(&cfg) > 0 || self.puts_on(id, good)) {
            let best = self
                .listings
                .iter()
                .enumerate()
                .filter(|(_, l)| l.seller != id && l.good as usize == good)
                .min_by_key(|(_, l)| (l.price, Reverse(l.expiry)))
                .map(|(k, l)| (k, l.price));
            let Some((k, price)) = best else {
                nothing_for_sale = true;
                break;
            };
            if price > self.npcs[i].coins {
                broke = true;
                break;
            }
            if price > max_price {
                too_pricey = Some(price);
                break;
            }
            let listing = self.listings.swap_remove(k);
            self.npcs[i].coins -= price;
            self.npcs[listing.seller as usize].coins += price;
            self.stats.trade(price);
            self.stats.goods_sold(good, price);
            let unit = Unit::of(good, listing.expiry);
            self.receive(id, unit);
            // Both sides learn from the trade. The seller learns from the price minus its own
            // markup: otherwise every sale at its marked-up price ratchets its estimate upward,
            // and children inherit that estimate, so it compounds across generations.
            let buyer_b = &mut self.npcs[i].price_belief[good];
            *buyer_b = (*buyer_b * 3.0 + price as f32) / 4.0;
            let seller = &mut self.npcs[listing.seller as usize];
            let confirmed = price as f32 / seller.traits.markup();
            seller.price_belief[good] = (seller.price_belief[good] * 3.0 + confirmed) / 4.0;
            self.stats.trades[good] += 1;
            self.stats.last_price[good] = price;
            bought += 1;
        }
        if bought == 0 && nothing_for_sale {
            // Scarcity: nothing on offer at all. Post what they'd pay (no more than they have) on
            // the "wanted" board. When the trip ends empty-handed, they're ready to pay 5% more
            // next time, again never more than the coins in hand. Once per trip, not per step.
            let offer = max_price.min(self.npcs[i].coins);
            let (bid, at) = self.wanted[good];
            if offer > 0 && (bid <= offer || self.step - at > 1_000) {
                self.wanted[good] = (offer, self.step);
            }
            if waited >= 20 {
                let n = &mut self.npcs[i];
                let raised = (n.price_belief[good] * 1.05).min(n.coins as f32);
                n.price_belief[good] = raised.max(n.price_belief[good]);
            }
        }
        let n = &mut self.npcs[i];
        n.task = if bought > 0 || broke {
            // Can't afford the cheapest: waiting won't help, and being broke says nothing about
            // what the good is worth, so the price estimate stays put.
            Task::Idle
        } else if let Some(asked) = too_pricey {
            // Pricier than expected: move the estimate a tenth of the way toward what's actually
            // being asked. It can approach that price but never overshoot it.
            n.price_belief[good] += (asked as f32 - n.price_belief[good]) * 0.1;
            if waited >= 30 { Task::Idle } else { Task::Buy { good: good as u8, want: want as u8, waited: waited + 1 } }
        } else if waited >= 20 {
            Task::Idle
        } else {
            Task::Buy { good: good as u8, want: want as u8, waited: waited + 1 }
        };
    }

    // ---- stores ----

    /// The gap between a store's buy and sell prices, as a share of the owner's estimate: 10% for
    /// the least greedy owner, up to 50%.
    pub fn store_spread(&self, owner: u32) -> f32 {
        0.1 + 0.4 * self.npcs[owner as usize].traits.greed
    }

    fn store_owner(&self, t: u32) -> Option<u32> {
        let tile = &self.tiles[t as usize];
        (tile.kind == Kind::Store && tile.owner != NONE && self.npcs[tile.owner as usize].alive).then_some(tile.owner)
    }

    /// What the store sells one `good` for, if it has any.
    pub fn store_ask(&self, t: u32, good: usize) -> Option<Coins> {
        let owner = self.store_owner(t)?;
        if !self.shop_stock[t as usize].iter().any(|u| u.good() == good) {
            return None;
        }
        let b = self.npcs[owner as usize].price_belief[good];
        Some((b * (1.0 + self.store_spread(owner) / 2.0)).round().max(1.0) as Coins)
    }

    /// What the store pays for one `good`, if it's buying: shelf room for that good and the owner
    /// can pay. Store owners buy anything they could sell.
    pub fn store_bid(&self, t: u32, good: usize) -> Option<Coins> {
        let owner = self.store_owner(t)?;
        let stock = &self.shop_stock[t as usize];
        if stock.len() >= self.cfg.store_places as usize
            || stock.iter().filter(|u| u.good() == good).count() >= self.cfg.store_cap_per_good as usize
            || (matches!(good, FERT | MEAT) && !self.cfg.animals)
            || (matches!(good, SALT | CURED) && !self.cfg.salt)
            || (matches!(good, IRON | AXE | HOE) && !self.cfg.tools)
            || (matches!(good, FLAX | CLOTHES) && !self.cfg.clothes)
        {
            return None;
        }
        let b = self.npcs[owner as usize].price_belief[good];
        let price = (b * (1.0 - self.store_spread(owner) / 2.0)).round().max(1.0) as Coins;
        (self.npcs[owner as usize].coins >= price).then_some(price)
    }

    /// The nearest store, closer than the market, that sells `good` at a price they'd pay.
    fn store_to_buy(&self, id: u32, good: usize) -> Option<u32> {
        let n = &self.npcs[id as usize];
        let urgency = if good == FOOD { 1.0 - n.hunger as f32 / self.cfg.hunger_max as f32 } else { 0.25 };
        // With no market there's nowhere else to go: any store that sells it at a price they can
        // pay. If it's dearer than they think it's worth, they find out on arrival.
        let max = if self.cfg.market { n.price_belief[good] * (1.0 + urgency) } else { f32::MAX };
        let to_market = if self.cfg.market { self.dist(n.pos, self.market) } else { u32::MAX };
        self.stores
            .iter()
            .copied()
            .filter(|&t| self.tiles[t as usize].owner != id && self.dist(n.pos, t) < to_market)
            .filter(|&t| self.store_ask(t, good).is_some_and(|p| p as f32 <= max && p <= n.coins))
            .min_by_key(|&t| self.dist(n.pos, t))
    }

    /// The nearest store, closer than the market and not their family's own, that buys `good` for
    /// at least 90% of what they think it's worth.
    fn store_to_sell(&self, id: u32, good: usize) -> Option<u32> {
        let n = &self.npcs[id as usize];
        // With no market: any store that buys it; a low price is found out on arrival.
        let min = if self.cfg.market { n.price_belief[good] * 0.9 } else { 0.0 };
        let to_market = if self.cfg.market { self.dist(n.pos, self.market) } else { u32::MAX };
        self.stores
            .iter()
            .copied()
            .filter(|&t| self.tile_family(t) != Some(n.family) && self.dist(n.pos, t) < to_market)
            .filter(|&t| self.store_bid(t, good).is_some_and(|p| p as f32 >= min))
            .min_by_key(|&t| self.dist(n.pos, t))
    }

    /// A tile for a new store: their own, nothing growing, keeping another tile. One each.
    fn store_site(&self, id: u32, owned: &[u32]) -> Option<u32> {
        if owned.len() < 2 || owned.iter().any(|&t| self.tiles[t as usize].kind == Kind::Store) {
            return None;
        }
        let pos = self.npcs[id as usize].pos;
        owned
            .iter()
            .copied()
            .filter(|&t| {
                let tile = &self.tiles[t as usize];
                tile.kind.is_field()
                    && tile.crop_planter == NONE
                    && self.leases[t as usize].tenant == NONE
            })
            .min_by_key(|&t| self.dist(pos, t))
    }

    /// A trader's trip: the town's cheapest store ask for a good is at least 15% under the
    /// best store bid elsewhere, and they can pay the ask. Greedier people go more often.
    fn trade_choice(&mut self, id: u32) -> Option<Choice> {
        let coins = self.npcs[id as usize].coins;
        let greed = self.npcs[id as usize].traits.greed;
        for good in [FOOD, WHEAT, WOOD, BASKET, IRON, AXE, HOE, FERT, MEAT, SALT, CURED] {
            let ((ask, from), (bid, to)) = (self.best_ask[good], self.best_bid[good]);
            if from == NONE || to == NONE || from == to || coins < ask {
                continue;
            }
            if self.tiles[from as usize].owner == id || self.tiles[to as usize].owner == id {
                continue;
            }
            if bid as f32 >= ask as f32 * 1.15 && self.rng.chance(greed) {
                return Some(Choice::Trade { from, to, good: good as u8 });
            }
        }
        None
    }

    /// Every 10 steps: the list of stores, and the best ask and bid for each good across them.
    fn store_upkeep(&mut self) {
        if self.step % 10 != 0 {
            return;
        }
        self.stores = (0..self.tiles.len() as u32).filter(|&t| self.store_owner(t).is_some()).collect();
        let mut ask = [(Coins::MAX, NONE); GOODS];
        let mut bid = [(0, NONE); GOODS];
        for &t in &self.stores {
            for good in 0..GOODS {
                if let Some(p) = self.store_ask(t, good) {
                    if p < ask[good].0 {
                        ask[good] = (p, t);
                    }
                }
                if let Some(p) = self.store_bid(t, good) {
                    if p > bid[good].0 {
                        bid[good] = (p, t);
                    }
                }
            }
        }
        for g in 0..GOODS {
            if ask[g].1 == NONE {
                ask[g].0 = 0;
            }
        }
        self.best_ask = ask;
        self.best_bid = bid;
    }

    /// Sells one unit of `good` from the hand to the store at its bid. Both learn from the price;
    /// the owner, having bought, thinks the good a little less scarce (2% lower estimate).
    fn sell_one_to_store(&mut self, id: u32, t: u32, good: usize) -> bool {
        let Some(price) = self.store_bid(t, good) else { return false };
        let owner = self.tiles[t as usize].owner;
        if owner == id {
            return false;
        }
        let Some(unit) = self.npcs[id as usize].take(good) else { return false };
        self.npcs[owner as usize].coins -= price;
        self.npcs[id as usize].coins += price;
        self.stats.trade(price);
        self.stats.goods_sold(good, price);
        self.shop_stock[t as usize].push(unit);
        self.shop_last_trade[t as usize] = self.step;
        let b = &mut self.npcs[id as usize].price_belief[good];
        *b = (*b * 3.0 + price as f32) / 4.0;
        self.npcs[owner as usize].price_belief[good] *= 0.98;
        self.note_store_trade(id, good, price);
        self.stats.store_bought += 1;
        self.stats.store_trades_coins = self.stats.store_trades_coins.saturating_add(price);
        self.stats.trades[good] += 1;
        self.stats.last_price[good] = price;
        true
    }

    /// Buys one unit of `good` from the store at its ask (the oldest on the shelf). The owner, having
    /// sold, thinks the good a little scarcer (2% higher estimate).
    fn buy_one_from_store(&mut self, id: u32, t: u32, good: usize) -> bool {
        let Some(price) = self.store_ask(t, good) else { return false };
        let owner = self.tiles[t as usize].owner;
        if owner == id || self.npcs[id as usize].coins < price || (self.npcs[id as usize].room(&self.cfg) == 0 && !self.puts_on(id, good)) {
            return false;
        }
        let stock = &mut self.shop_stock[t as usize];
        let Some(k) = stock.iter().enumerate().filter(|(_, u)| u.good() == good).min_by_key(|(_, u)| u.expiry()).map(|(k, _)| k)
        else {
            return false;
        };
        let unit = stock.swap_remove(k);
        self.npcs[id as usize].coins -= price;
        self.npcs[owner as usize].coins += price;
        self.stats.trade(price);
        self.stats.goods_sold(good, price);
        self.receive(id, unit);
        self.shop_last_trade[t as usize] = self.step;
        let b = &mut self.npcs[id as usize].price_belief[good];
        *b = (*b * 3.0 + price as f32) / 4.0;
        self.npcs[owner as usize].price_belief[good] *= 1.02;
        self.note_store_trade(id, good, price);
        self.stats.store_sold += 1;
        self.stats.store_trades_coins = self.stats.store_trades_coins.saturating_add(price);
        self.stats.trades[good] += 1;
        self.stats.last_price[good] = price;
        true
    }

    /// Bought clothes go straight on someone wearing none, so buying them needs no free hand.
    fn puts_on(&self, id: u32, good: usize) -> bool {
        good == CLOTHES && self.npcs[id as usize].clothes_until == 0
    }

    /// A bought unit: worn if it's clothes they need, else carried.
    fn receive(&mut self, id: u32, unit: Unit) {
        if unit == Unit::Clothes && self.puts_on(id, CLOTHES) {
            self.npcs[id as usize].clothes_until = self.step + self.cfg.clothes_wear_steps;
        } else {
            self.npcs[id as usize].carried.push(unit);
        }
    }

    // ---- loans ----

    /// Coins beyond what this person keeps for themselves: enough for `lend_keep_loaves` loaves at
    /// their own bread estimate, plus a floor of 100.
    pub fn spare_coins(&self, id: u32) -> Coins {
        let n = &self.npcs[id as usize];
        let keep = (self.cfg.lend_keep_loaves as f32 * n.price_belief[FOOD]).round() as Coins + 100;
        n.coins.saturating_sub(keep)
    }

    /// Interest asked on a whole loan: 5% for the least greedy, up to 30%.
    fn loan_rate(&self, id: u32) -> f32 {
        0.05 + 0.25 * self.npcs[id as usize].traits.greed
    }

    fn wants_to_lend(&self, id: u32) -> bool {
        self.spare_coins(id) >= self.cfg.min_loan && !self.loan_offers.iter().any(|o| o.lender == id)
    }

    /// Lenders only lend to someone with no loan already whose family has never defaulted.
    pub fn can_borrow(&self, id: u32) -> bool {
        let n = &self.npcs[id as usize];
        !n.in_debt && !self.families[n.family as usize].defaulted && !self.loan_offers.is_empty()
    }

    /// The most this person could borrow from one lender right now.
    fn loan_available(&self, id: u32) -> Coins {
        if !self.cfg.loans || !self.can_borrow(id) {
            return 0;
        }
        self.loan_offers
            .iter()
            .filter(|o| o.lender != id && self.npcs[o.lender as usize].alive)
            .map(|o| o.amount.min(self.spare_coins(o.lender)))
            .max()
            .unwrap_or(0)
    }

    /// At the market: borrow `amount` from the cheapest lender who can lend that much. The coins
    /// change hands at once; repayment is `loan_payments` installments of the amount plus interest.
    fn borrow(&mut self, id: u32, amount: Coins) -> bool {
        if amount == 0 || !self.cfg.loans || !self.can_borrow(id) {
            return false;
        }
        let best = self
            .loan_offers
            .iter()
            .enumerate()
            .filter(|(_, o)| {
                o.lender != id && self.npcs[o.lender as usize].alive && o.amount.min(self.spare_coins(o.lender)) >= amount
            })
            .min_by(|a, b| a.1.rate.total_cmp(&b.1.rate))
            .map(|(k, _)| k);
        let Some(k) = best else { return false };
        let o = self.loan_offers[k];
        let cfg = self.cfg;
        self.npcs[o.lender as usize].coins -= amount;
        self.npcs[id as usize].coins += amount;
        self.stats.trade(amount);
        self.npcs[id as usize].in_debt = true;
        let total_due = (amount as f32 * (1.0 + o.rate)).round() as Coins;
        let installment = total_due.div_ceil(cfg.loan_payments as Coins);
        self.loans.push(Loan {
            lender: o.lender,
            borrower: id,
            principal: amount,
            total_due,
            installment,
            repaid: 0,
            next_due: self.step + cfg.loan_period,
            missed_in_row: 0,
        });
        self.loan_offers[k].amount -= amount;
        if self.loan_offers[k].amount < cfg.min_loan {
            self.loan_offers.swap_remove(k);
        }
        self.stats.loans_made += 1;
        self.stats.lent_total = self.stats.lent_total.saturating_add(amount);
        true
    }

    /// Every 10 steps: collect installments that are due, straight from the borrower's coins
    /// (no trip needed, like wages). A missed one is added to the next; `default_after` misses in
    /// a row is a default: the rest is written off and the borrower's family is marked for good.
    /// Unlent offers drop their rate 10% every `land_relist` steps (down to 1%).
    fn loan_upkeep(&mut self) {
        if self.step % 10 != 0 {
            return;
        }
        let step = self.step;
        let cfg = self.cfg;
        let mut k = 0;
        while k < self.loans.len() {
            let l = self.loans[k];
            if l.next_due > step {
                k += 1;
                continue;
            }
            let (b, len) = (l.borrower as usize, l.lender as usize);
            let owed = l.total_due - l.repaid;
            // What's due now: this installment plus any missed ones, never more than what's left.
            let periods = (step - (l.next_due - cfg.loan_period)) / cfg.loan_period;
            let scheduled = (l.installment * (l.missed_in_row + periods.max(1)) as Coins).min(owed);
            if self.npcs[b].coins >= scheduled {
                self.npcs[b].coins -= scheduled;
                self.npcs[len].coins += scheduled;
                self.stats.trade(scheduled);
                let loan = &mut self.loans[k];
                loan.repaid += scheduled;
                loan.missed_in_row = 0;
                loan.next_due += cfg.loan_period;
                if loan.repaid >= loan.total_due {
                    self.close_loan(k);
                    self.stats.loans_repaid += 1;
                    continue;
                }
            } else {
                self.stats.loan_payments_missed += 1;
                let loan = &mut self.loans[k];
                loan.missed_in_row += 1;
                loan.next_due += cfg.loan_period;
                if loan.missed_in_row >= cfg.default_after {
                    let family = self.npcs[b].family;
                    self.families[family as usize].defaulted = true;
                    // The lender collects from the family by force, at market prices, until made
                    // whole or there's nothing left; then the debt is settled either way.
                    let owed = (l.total_due - l.repaid) as u64;
                    let got = self.seize(l.lender, family, owed);
                    self.stats.seized_value = self.stats.seized_value.saturating_add(got);
                    if got >= owed {
                        self.stats.defaults_made_whole += 1;
                    }
                    self.close_loan(k);
                    self.stats.loans_defaulted += 1;
                    continue;
                }
            }
            k += 1;
        }
        let mut offers = std::mem::take(&mut self.loan_offers);
        offers.retain(|o| self.npcs[o.lender as usize].alive && self.spare_coins(o.lender) >= cfg.min_loan);
        for o in offers.iter_mut() {
            if step - o.repriced_at >= cfg.land_relist {
                o.rate = (o.rate * 0.9).max(0.01);
                o.repriced_at = step;
            }
        }
        self.loan_offers = offers;
    }

    /// What a unit of `good` fetches at the market now: the last trade price, or the lender's own
    /// estimate if it has never traded. At least 1.
    fn market_value(&self, good: usize, lender: u32) -> u64 {
        let p = self.stats.last_price[good];
        let v = if p > 0 { p as f32 } else { self.npcs[lender as usize].price_belief[good] };
        (v.round() as u64).max(1)
    }

    /// A default: the lender takes from every living member of the family, at market prices,
    /// until `owed` is covered. Coins first, then goods in hand, goods stored on family land,
    /// baskets (spare, then in use), then land. Goods are put up for sale in the lender's name
    /// at that price; land becomes the lender's. Returns the value collected.
    fn seize(&mut self, lender: u32, family: u32, owed: u64) -> u64 {
        let mut members: Vec<u32> = self.alive.iter().copied().filter(|&m| self.npcs[m as usize].family == family && m != lender).collect();
        members.sort_unstable();
        let mut got = 0u64;
        let step = self.step;
        // Coins.
        for &m in &members {
            if got >= owed {
                return got;
            }
            let take = (owed - got).min(self.npcs[m as usize].coins);
            self.npcs[m as usize].coins -= take;
            self.npcs[lender as usize].coins += take;
            self.stats.trade(take);
            got += take as u64;
        }
        // Goods in hand (not wheat a hired hand is carrying for their employer).
        for &m in &members {
            loop {
                if got >= owed {
                    return got;
                }
                let n = &self.npcs[m as usize];
                let own_wheat = n.count(WHEAT) > n.held as usize;
                let Some(k) = n.carried.iter().position(|u| u.good() != WHEAT || own_wheat) else { break };
                let unit = self.npcs[m as usize].carried.swap_remove(k);
                got += self.list_seized(lender, unit, step);
            }
        }
        // Goods stored on family land: on the ground, in sheds, finished baskets in workshops.
        let tiles: Vec<u32> = members.iter().flat_map(|&m| self.npcs[m as usize].owned.clone()).collect();
        for &t in &tiles {
            while got < owed {
                let granary = self.tiles[t as usize].kind == Kind::Granary;
                let unit = if let Some(u) = self.sheds[t as usize].units.pop() {
                    if granary { out_of_granary(u, step, self.cfg.granary_slowdown) } else { u }
                } else if let Some(u) = self.ground[t as usize].items.pop() {
                    u
                } else if self.workshops[t as usize].finished > 0 {
                    self.workshops[t as usize].finished -= 1;
                    Unit::Basket
                } else if let Some(k) = (0..2).find(|&k| self.workshops[t as usize].tools[k] > 0) {
                    self.workshops[t as usize].tools[k] -= 1;
                    Unit::of(TOOLS[k], NONE)
                } else if self.ground[t as usize].basket {
                    self.ground[t as usize].basket = false;
                    Unit::Basket
                } else {
                    break;
                };
                got += self.list_seized(lender, unit, step);
            }
        }
        // Baskets in use.
        for &m in &members {
            if got >= owed {
                return got;
            }
            if self.npcs[m as usize].basket {
                // Whatever doesn't fit in their hands without it is taken too.
                self.npcs[m as usize].basket = false;
                got += self.list_seized(lender, Unit::Basket, step);
                while self.npcs[m as usize].carried.len() > 1 {
                    let unit = self.npcs[m as usize].carried.pop().expect("more than one");
                    got += self.list_seized(lender, unit, step);
                }
            }
        }
        // Tools in use.
        for &m in &members {
            for k in 0..2 {
                if got >= owed {
                    return got;
                }
                if self.npcs[m as usize].tools[k] {
                    self.npcs[m as usize].tools[k] = false;
                    got += self.list_seized(lender, Unit::of(TOOLS[k], NONE), step);
                }
            }
        }
        // Land, at the last sale price.
        let land = self.stats.last_land_price.max(1) as u64;
        let land = if self.stats.last_land_price > 0 { land } else { (self.npcs[lender as usize].land_belief.round() as u64).max(1) };
        for t in tiles {
            if got >= owed {
                break;
            }
            if self.tiles[t as usize].owner != NONE && self.npcs[self.tiles[t as usize].owner as usize].family == family {
                self.transfer_tile(t, lender);
                self.stats.tiles_seized += 1;
                got += land;
            }
        }
        got
    }

    /// Puts a seized unit up for sale in the lender's name at its market value; returns the value.
    fn list_seized(&mut self, lender: u32, unit: Unit, step: u32) -> u64 {
        let good = unit.good();
        let v = self.market_value(good, lender);
        if !self.cfg.market {
            // No market to sell it at: it goes onto the lender's land.
            self.stash(lender, unit);
            return v;
        }
        self.listings.push(Listing { seller: lender, good: good as u8, price: v, expiry: unit.expiry(), repriced_at: step });
        v
    }

    /// Hands a tile to a new owner, with the crop on it if a member of the old owner's family
    /// planted it (a hired hand's crop stays theirs to harvest for the new owner).
    fn transfer_tile(&mut self, t: u32, to: u32) {
        let from = self.tiles[t as usize].owner;
        self.npcs[from as usize].owned.retain(|&x| x != t);
        self.npcs[to as usize].owned.push(t);
        self.tiles[t as usize].owner = to;
        self.remove_offer(false, t);
        self.remove_offer(true, t);
        let planter = self.tiles[t as usize].crop_planter;
        if planter != NONE && planter != to && self.npcs[planter as usize].family == self.npcs[from as usize].family {
            self.npcs[planter as usize].crops.retain(|&x| x != t);
            self.npcs[to as usize].crops.push(t);
            self.tiles[t as usize].crop_planter = to;
        }
    }

    fn close_loan(&mut self, k: usize) {
        let l = self.loans.swap_remove(k);
        self.npcs[l.borrower as usize].in_debt = false;
        self.stats.lent_closed += l.principal as u64;
        self.stats.repaid_closed += l.repaid as u64;
    }

    /// At a death: a borrower's estate pays what it can of what's left before heirs inherit; the
    /// rest is written off, but it isn't a default (nobody missed anything). A lender's loans
    /// pass to an heir, or are forgiven if there's none. Their loan offer is withdrawn.
    fn settle_loans_at_death(&mut self, id: u32, heirs: &[u32]) {
        self.loan_offers.retain(|o| o.lender != id);
        let mut k = 0;
        while k < self.loans.len() {
            let l = self.loans[k];
            if l.borrower == id {
                let pay = (l.total_due - l.repaid).min(self.npcs[id as usize].coins);
                if self.npcs[l.lender as usize].alive {
                    self.npcs[id as usize].coins -= pay;
                    self.npcs[l.lender as usize].coins += pay;
                    self.stats.trade(pay);
                    self.loans[k].repaid += pay;
                }
                if self.loans[k].repaid >= l.total_due {
                    self.stats.loans_repaid += 1;
                } else {
                    self.stats.loans_closed_at_death += 1;
                }
                self.close_loan(k);
                continue;
            }
            if l.lender == id {
                match heirs.first() {
                    Some(&h) if h != l.borrower => self.loans[k].lender = h,
                    _ => {
                        self.stats.loans_closed_at_death += 1;
                        self.close_loan(k);
                        continue;
                    }
                }
            }
            k += 1;
        }
    }

    /// Coin shares of the living: (top 1%, top 10%, bottom 50%) as fractions, and the Gini.
    pub fn coin_shares(&self) -> (f64, f64, f64) {
        let mut c: Vec<u64> = self.alive.iter().map(|&i| self.npcs[i as usize].coins as u64).collect();
        let total: u64 = c.iter().sum();
        if total == 0 || c.is_empty() {
            return (0.0, 0.0, 0.0);
        }
        c.sort_unstable_by(|a, b| b.cmp(a));
        let top = |frac: usize| c.iter().take((c.len() / frac).max(1)).sum::<u64>() as f64 / total as f64;
        let bottom = c.iter().rev().take(c.len() / 2).sum::<u64>() as f64 / total as f64;
        (top(100), top(10), bottom)
    }

    // ---- job contracts ----

    /// At the market: take the best-paid job whose employer can still pay for a harvest.
    fn take_job(&mut self, id: u32) -> bool {
        let cfg = self.cfg;
        let npcs = &self.npcs;
        let best = self
            .job_offers
            .iter()
            .enumerate()
            .filter(|(_, o)| o.employer != id && npcs[o.employer as usize].alive && npcs[o.employer as usize].coins >= o.wage * cfg.harvest_yield as Coins)
            .max_by_key(|(_, o)| o.wage)
            .map(|(k, _)| k);
        let Some(k) = best else { return false };
        let o = self.job_offers.swap_remove(k);
        let n = &mut self.npcs[id as usize];
        n.employer = o.employer;
        n.job_until = self.step + cfg.job_steps;
        n.wage = o.wage;
        self.stats.jobs_taken += 1;
        self.stats.last_wage = o.wage;
        true
    }

    /// Every 10 steps: drop jobs whose employer died or no longer has idle fields; an unfilled job
    /// pays 5% more every `land_relist` steps, up to what the employer thinks the food is worth.
    fn job_upkeep(&mut self) {
        if self.step % 10 != 0 || self.job_offers.is_empty() {
            return;
        }
        let step = self.step;
        let mut offers = std::mem::take(&mut self.job_offers);
        offers.retain(|o| self.npcs[o.employer as usize].alive && self.idle_fields(o.employer) >= self.cfg.idle_fields_to_hire);
        for o in offers.iter_mut() {
            if step - o.repriced_at >= self.cfg.land_relist {
                let cap = self.npcs[o.employer as usize].price_belief[FOOD].round().max(1.0) as Coins;
                o.wage = (o.wage + (o.wage / 20).max(1)).min(cap.max(o.wage));
                o.repriced_at = step;
            }
        }
        self.job_offers = offers;
    }

    /// People working for someone right now.
    pub fn hired_hands(&self) -> usize {
        self.alive.iter().filter(|&&i| self.has_job(i)).count()
    }

    // ---- land deals (stages 6 and 7) ----

    fn payment_period(&self) -> u32 {
        self.cfg.lease_steps / self.cfg.lease_payments
    }

    /// What one rent payment's worth of farming a tile earns at this person's own estimates: the
    /// harvests in one payment period of whichever pays more, food or wood.
    fn tile_value_per_payment(&self, id: u32) -> f32 {
        let cfg = &self.cfg;
        let b = self.npcs[id as usize].price_belief;
        let harvests = self.payment_period() as f32 / cfg.grow_steps as f32;
        let fert = if cfg.animals { b[FERT] * cfg.pasture_yield as f32 } else { 0.0 };
        harvests * (b[WHEAT] * cfg.harvest_yield as f32).max(b[WOOD] * cfg.wood_per_tree as f32).max(fert)
    }

    /// A lease of theirs or their immediate family (parent, children) with a payment due within
    /// 100 steps or overdue, that they can afford.
    fn rent_due(&self, id: u32) -> Option<u32> {
        let n = &self.npcs[id as usize];
        let period = self.payment_period();
        let mut tenants = vec![id];
        if n.parent != NONE && self.npcs[n.parent as usize].alive {
            tenants.push(n.parent);
        }
        tenants.extend(n.children.iter().copied().filter(|&c| self.npcs[c as usize].alive));
        for tenant in tenants {
            for &t in &self.npcs[tenant as usize].rented {
                let l = &self.leases[t as usize];
                if l.tenant == tenant && l.settled < self.cfg.lease_payments && n.coins >= l.rent {
                    let due = l.start + (l.settled + 1) * period;
                    if self.step + 100 >= due {
                        return Some(t);
                    }
                }
            }
        }
        None
    }

    /// How far a tile is from the rest of this person's land: the distance to their nearest other
    /// tile, or to where they stand if they own nothing else.
    pub fn isolation(&self, id: u32, t: u32) -> u32 {
        let n = &self.npcs[id as usize];
        n.owned.iter().copied().filter(|&o| o != t).map(|o| self.dist(o, t)).min().unwrap_or_else(|| self.dist(n.pos, t))
    }

    /// What a plot is worth to a buyer, as a share of what they think land is worth: all of it
    /// within reach of the rest of their land (`claim_radius`, how far a person tends land), less
    /// the farther beyond that it lies (half at twice the reach).
    fn closeness(&self, d: u32) -> f32 {
        let r = self.cfg.claim_radius.max(1) as f32;
        if d as f32 <= r { 1.0 } else { r / d as f32 }
    }

    /// The sale offer that leaves the most value after its price, valuing each plot by how close it
    /// is to the rest of the buyer's land; only offers they can pay and that cost no more than the
    /// plot is worth to them. Reads the 64 cheapest offers plus those posted since the last sort.
    fn best_nearby_offer(&self, id: u32, limit: f32, valid: impl Fn(&LandOffer) -> bool) -> Option<usize> {
        let land_b = self.npcs[id as usize].land_belief;
        let mut best: Option<(usize, f32)> = None;
        let mut consider = |k: usize, o: &LandOffer| {
            if !valid(o) {
                return;
            }
            let worth = land_b * self.closeness(self.isolation(id, o.tile));
            let price = o.price as f32;
            if price <= limit && price <= worth && best.is_none_or(|(_, s)| worth - price > s) {
                best = Some((k, worth - price));
            }
        };
        let sorted = self.sale_sorted;
        for (k, o) in self.sale_offers[..sorted].iter().enumerate().take(64) {
            if o.price as f32 > limit {
                break;
            }
            consider(k, o);
        }
        for (k, o) in self.sale_offers.iter().enumerate().skip(sorted) {
            consider(k, o);
        }
        best.map(|(k, _)| k)
    }

    /// Branch 10. Desperate (hungry, no food, can't afford a meal): put the farthest tile up for
    /// sale (with land distance on: the one farthest from the rest of their land). Otherwise advertise for rent a tile out of reach that nobody is working, or put up for
    /// sale one that's been offered for rent for two whole leases without a taker.
    fn manage_land_choice(&self, id: u32, hungry: bool, food: usize) -> Option<Choice> {
        let n = &self.npcs[id as usize];
        let pos = n.pos;
        let on_sale = |t: u32| self.offered_for_sale[t as usize] != NONE;
        let for_rent = |t: u32| self.offered_for_rent[t as usize] != NONE;
        if self.cfg.land_sales && hungry && food == 0 && (n.coins as f32) < n.price_belief[FOOD] {
            let far = |t: u32| if self.cfg.land_distance { self.isolation(id, t) } else { self.dist(pos, t) };
            if let Some(t) = n.owned.iter().copied().filter(|&t| !on_sale(t)).max_by_key(|&t| far(t)) {
                return Some(Choice::Offer { tile: t, sale: true });
            }
        }
        // An idle plot out of reach of the rest of their land is sold.
        if self.cfg.land_distance && self.cfg.land_sales && n.owned.len() >= 2 {
            let lonely = n.owned.iter().copied().filter(|&t| {
                let tile = &self.tiles[t as usize];
                self.leases[t as usize].tenant == NONE
                    && tile.crop_planter == NONE
                    && tile.kind.is_field()
                    && !on_sale(t)
                    && !for_rent(t)
                    && self.isolation(id, t) > self.cfg.claim_radius
            });
            if let Some(t) = lonely.max_by_key(|&t| self.isolation(id, t)) {
                return Some(Choice::Offer { tile: t, sale: true });
            }
        }
        let idle_far = n.owned.iter().copied().filter(|&t| {
            let tile = &self.tiles[t as usize];
            self.leases[t as usize].tenant == NONE
                && tile.crop_planter == NONE
                && tile.kind.is_field()
                && self.dist(pos, t) > self.cfg.claim_radius
                && !for_rent(t)
                && !on_sale(t)
        });
        if self.cfg.renting {
            if let Some(t) = idle_far.max_by_key(|&t| self.dist(pos, t)) {
                return Some(Choice::Offer { tile: t, sale: false });
            }
        }
        if !self.cfg.land_sales {
            return None;
        }
        let stale = n.owned.iter().copied().find(|&t| {
            let since = self.offered_for_rent[t as usize];
            since != NONE && self.step - since > 2 * self.cfg.lease_steps && !on_sale(t)
        });
        stale.map(|t| Choice::Offer { tile: t, sale: true })
    }

    /// Advertise a tile at the market: rent at their rent estimate plus their greed markup, with
    /// the lowest family credit they'll accept (cautious landlords are pickier); or sale at their
    /// land estimate plus markup.
    fn list_land(&mut self, id: u32, t: u32, sale: bool) {
        if self.tiles[t as usize].owner != id {
            return;
        }
        let n = &self.npcs[id as usize];
        let markup = n.traits.markup();
        let offer = |belief: f32| LandOffer {
            tile: t,
            owner: id,
            price: (belief * markup).round().max(1.0) as Coins,
            min_credit: n.min_credit,
            listed_at: self.step,
            repriced_at: self.step,
        };
        // Rent: half of what farming the plot would earn per payment, at the landlord's own
        // estimates for its best use (food, trees or fertilizer). Sale: what they think land is
        // worth, plus the wood in a shed standing on it (buildings add value; crops don't).
        let rent_ask = 0.5 * self.tile_value_per_payment(id);
        let building = if self.tiles[t as usize].kind == Kind::Shed && self.sheds[t as usize].built {
            self.cfg.shed_wood as f32 * n.price_belief[WOOD]
        } else {
            0.0
        };
        if sale {
            if !self.cfg.land_sales {
                return;
            }
            let o = offer(n.land_belief + building);
            self.remove_offer(true, t);
            self.offered_for_sale[t as usize] = o.listed_at;
            self.sale_offers.push(o);
        } else if self.cfg.renting && self.leases[t as usize].tenant == NONE {
            let o = offer(rent_ask);
            self.remove_offer(false, t);
            self.offered_for_rent[t as usize] = o.listed_at;
            self.rent_offers.push(o);
        }
    }

    /// Removes the offer for a tile from a list, keeping the order (and the sorted count) intact.
    fn remove_offer(&mut self, sale: bool, t: u32) {
        let (list, sorted) =
            if sale { (&mut self.sale_offers, &mut self.sale_sorted) } else { (&mut self.rent_offers, &mut self.rent_sorted) };
        if let Some(k) = list.iter().position(|o| o.tile == t) {
            list.remove(k);
            if k < *sorted {
                *sorted -= 1;
            }
        }
    }

    /// The cheapest offer passing `ok` (nearest the market on a tie, then earliest in the list).
    /// People read only the 64 cheapest offers on the board, stopping early once `too_dear` says
    /// the rest cost too much, plus the few offers posted since the board was last sorted.
    fn cheapest_offer(
        &self,
        sale: bool,
        ok: impl Fn(&LandOffer) -> bool,
        too_dear: impl Fn(&LandOffer) -> bool,
    ) -> Option<usize> {
        let (list, sorted) = if sale { (&self.sale_offers, self.sale_sorted) } else { (&self.rent_offers, self.rent_sorted) };
        let key = |o: &LandOffer| (o.price, self.dist(self.market, o.tile));
        let mut best: Option<usize> = None;
        for (k, o) in list[..sorted].iter().enumerate().take(64) {
            if too_dear(o) {
                break;
            }
            if ok(o) {
                best = Some(k);
                break;
            }
        }
        for (k, o) in list.iter().enumerate().skip(sorted) {
            if ok(o) && best.is_none_or(|b| key(o) < key(&list[b])) {
                best = Some(k);
            }
        }
        best
    }

    /// At the market, word of land prices: estimates move a tenth of the way toward the cheapest
    /// rent and sale asks (never above what they could pay).
    fn observe_land(&mut self, id: u32) {
        let rent = self.rent_offers.iter().map(|o| o.price).min();
        let sale = self.sale_offers.iter().map(|o| o.price).min();
        let n = &mut self.npcs[id as usize];
        let coins = n.coins as f32;
        let nudge = |b: &mut f32, signal: f32| {
            let moved = *b + (signal - *b) * 0.1;
            *b = if moved > *b { moved.min(coins.max(*b)) } else { moved };
        };
        if let Some(p) = rent {
            nudge(&mut n.rent_belief, p as f32);
        }
        if let Some(p) = sale {
            nudge(&mut n.land_belief, p as f32);
        }
    }

    /// Branch 9 at the market. Buy if a tile for sale is affordable and priced at or below what they
    /// think land is worth; otherwise rent the offer that leaves them the most after rent (the
    /// harvest must beat the rent), if their family's credit is good enough for that landlord.
    fn seek_land(&mut self, id: u32) -> bool {
        let n = &self.npcs[id as usize];
        let (coins, land_b) = (n.coins, n.land_belief);
        let family = n.family;
        let valid = |o: &LandOffer| {
            self.tiles[o.tile as usize].owner == o.owner
                && o.owner != id
                && self.npcs[o.owner as usize].alive
                && self.npcs[o.owner as usize].family != family
        };
        // A loan can cover what their coins don't. Loans are only for buying land.
        let credit_line = self.loan_available(id);
        let limit = ((coins + credit_line) as f32).min(land_b);
        let buy = if self.cfg.land_distance {
            self.best_nearby_offer(id, limit, valid)
        } else {
            self.cheapest_offer(true, |o| valid(o) && o.price as f32 <= limit, |o| o.price as f32 > limit)
        };
        if let Some(k) = buy {
            let price = self.sale_offers[k].price;
            if price > coins && !self.borrow(id, price - coins) {
                return false;
            }
            self.buy_land(id, k);
            return true;
        }
        let value = self.tile_value_per_payment(id);
        let credit = self.credit_of(id);
        // Landlords also want to see the tenant can pay: a basket to carry harvests to market, or
        // one payment's worth of coins.
        let (has_basket, cash) = (self.npcs[id as usize].basket, self.npcs[id as usize].coins);
        let rent = self.cheapest_offer(
            false,
            |o| {
                valid(o)
                    && self.leases[o.tile as usize].tenant == NONE
                    && credit >= o.min_credit
                    && (has_basket || cash >= o.price)
                    && (o.price as f32) < value
            },
            |o| o.price as f32 >= value,
        );
        if let Some(k) = rent {
            self.sign_lease(id, k);
            return true;
        }
        false
    }

    fn sign_lease(&mut self, id: u32, k: usize) {
        let o = self.rent_offers.remove(k);
        if k < self.rent_sorted {
            self.rent_sorted -= 1;
        }
        let t = o.tile;
        self.leases[t as usize] = Lease { tenant: id, rent: o.price, start: self.step, settled: 0, paid: 0, missed: 0 };
        self.active_leases.push(t);
        self.npcs[id as usize].rented.push(t);
        self.stats.leases_signed += 1;
        let tenant_b = &mut self.npcs[id as usize].rent_belief;
        *tenant_b = (*tenant_b * 3.0 + o.price as f32) / 4.0;
        let owner = &mut self.npcs[o.owner as usize];
        let confirmed = o.price as f32 / owner.traits.markup();
        owner.rent_belief = (owner.rent_belief * 3.0 + confirmed) / 4.0;
    }

    fn buy_land(&mut self, id: u32, k: usize) {
        let o = self.sale_offers.remove(k);
        if k < self.sale_sorted {
            self.sale_sorted -= 1;
        }
        let (t, seller) = (o.tile, o.owner);
        self.npcs[id as usize].coins -= o.price;
        self.npcs[seller as usize].coins += o.price;
        self.stats.trade(o.price);
        self.npcs[seller as usize].owned.retain(|&x| x != t);
        self.npcs[id as usize].owned.push(t);
        self.tiles[t as usize].owner = id;
        self.remove_offer(false, t);
        // A crop the seller planted goes with the land. A lease stays: the buyer is now landlord.
        if self.tiles[t as usize].crop_planter == seller {
            self.tiles[t as usize].crop_planter = id;
            self.npcs[seller as usize].crops.retain(|&x| x != t);
            self.npcs[id as usize].crops.push(t);
        }
        self.stats.land_sales += 1;
        self.stats.last_land_price = o.price;
        let buyer_b = &mut self.npcs[id as usize].land_belief;
        *buyer_b = (*buyer_b * 3.0 + o.price as f32) / 4.0;
        let s = &mut self.npcs[seller as usize];
        let confirmed = o.price as f32 / s.traits.markup();
        s.land_belief = (s.land_belief * 3.0 + confirmed) / 4.0;
    }

    /// Pays the next rent on a tile leased by someone in the payer's family; a cautious payer with
    /// plenty of coins pays one more ahead while they're here.
    fn pay_rent(&mut self, id: u32, t: u32) {
        let l = self.leases[t as usize];
        let owner = self.tiles[t as usize].owner;
        if l.tenant == NONE || owner == NONE || self.npcs[l.tenant as usize].family != self.npcs[id as usize].family {
            return;
        }
        let ahead = self.npcs[id as usize].traits.caution > 0.5 && self.npcs[id as usize].coins >= 3 * l.rent;
        for _ in 0..if ahead { 2 } else { 1 } {
            let l = &mut self.leases[t as usize];
            if l.settled >= self.cfg.lease_payments || self.npcs[id as usize].coins < l.rent {
                break;
            }
            l.settled += 1;
            l.paid += 1;
            let rent = l.rent;
            self.npcs[id as usize].coins -= rent;
            self.npcs[owner as usize].coins += rent;
            self.stats.trade(rent);
            self.stats.rent_paid += 1;
            self.adjust_credit(l_tenant(t, &self.leases), 0.02);
            let landlord = &mut self.npcs[owner as usize];
            landlord.min_credit = (landlord.min_credit - 0.01).max(0.2);
        }
    }

    /// Ends a lease when its time is up: the tenant loses the tile, and a crop they planted goes
    /// to the owner (or is lost if there's no owner).
    fn end_lease(&mut self, t: u32) {
        let tenant = self.leases[t as usize].tenant;
        if tenant == NONE {
            return;
        }
        self.npcs[tenant as usize].rented.retain(|&x| x != t);
        if self.tiles[t as usize].crop_planter == tenant {
            self.npcs[tenant as usize].crops.retain(|&x| x != t);
            let owner = self.tiles[t as usize].owner;
            if owner != NONE && self.npcs[owner as usize].alive {
                self.tiles[t as usize].crop_planter = owner;
                self.npcs[owner as usize].crops.push(t);
            } else {
                self.tiles[t as usize].crop_planter = NONE;
            }
        }
        self.leases[t as usize] = Lease::default();
        self.stats.leases_ended += 1;
    }

    /// Use it or lose it: owned land with nothing on it for
    /// `land_lapse_steps` goes back to being free. A crop or trees growing, any building or
    /// building site, or a tenant counts as use. Goods lying on the ground and a listing with no
    /// taker don't. A new owner (claim, heir, buyer) starts with a fresh clock.
    fn lapse_unused_land(&mut self) {
        let step = self.step;
        let lapse = self.cfg.land_lapse_steps;
        for t in 0..self.tiles.len() {
            let tile = &self.tiles[t];
            let owner = tile.owner;
            if owner == NONE {
                self.land_seen_owner[t] = NONE;
                continue;
            }
            let in_use = tile.crop_planter != NONE
                || !tile.kind.is_field()
                || self.leases[t].tenant != NONE;
            if in_use || self.land_seen_owner[t] != owner {
                self.land_seen_owner[t] = owner;
                self.land_used[t] = step;
            } else if step - self.land_used[t] >= lapse {
                self.tiles[t].owner = NONE;
                self.land_seen_owner[t] = NONE;
                self.npcs[owner as usize].owned.retain(|&x| x != t as u32);
                self.stats.land_lapsed += 1;
            }
        }
    }

    /// Every step: drop offers that no longer hold, lower unanswered asks, and run the lease clock:
    /// a payment not made within the grace period is missed (the whole family's credit drops);
    /// at the end of a lease the landlord decides whether to renew, and is unlikely to
    /// renew a tenant who is broke.
    fn land_upkeep(&mut self) {
        let step = self.step;
        let cfg = self.cfg;
        // Every 10 steps is plenty: asks only drop every `land_relist` steps, searches check each
        // offer is still good, and offers made in between are searched in full.
        if step % 10 != 0 {
            return;
        }
        if cfg.land_lapse_steps > 0 {
            // Before the offers are checked, so a listing on land that just lapsed drops with it.
            self.lapse_unused_land();
        }
        let tiles = &self.tiles;
        let npcs = &self.npcs;
        let leases = &self.leases;
        let holds =|o: &LandOffer| tiles[o.tile as usize].owner == o.owner && npcs[o.owner as usize].alive;
        self.rent_offers.retain(|o| holds(o) && leases[o.tile as usize].tenant == NONE);
        self.sale_offers.retain(|o| holds(o));
        self.offered_for_rent.fill(NONE);
        self.offered_for_sale.fill(NONE);
        for o in &self.rent_offers {
            self.offered_for_rent[o.tile as usize] = o.listed_at;
        }
        for o in &self.sale_offers {
            self.offered_for_sale[o.tile as usize] = o.listed_at;
        }
        for (offers, is_sale) in [(&mut self.rent_offers, false), (&mut self.sale_offers, true)] {
            for o in offers.iter_mut() {
                if step - o.repriced_at >= cfg.land_relist {
                    o.price = o.price.saturating_sub((o.price / 20).max(1)).max(1);
                    o.repriced_at = step;
                    let owner = &mut self.npcs[o.owner as usize];
                    let base = o.price as f32 / owner.traits.markup();
                    let b = if is_sale { &mut owner.land_belief } else { &mut owner.rent_belief };
                    *b = 0.9 * *b + 0.1 * base;
                }
            }
        }
        let market = self.market;
        let w = self.cfg.width as u32;
        let dist = |t: u32| (t % w).abs_diff(market % w) + (t / w).abs_diff(market / w);
        self.rent_offers.sort_by_key(|o| (o.price, dist(o.tile)));
        self.sale_offers.sort_by_key(|o| (o.price, dist(o.tile)));
        self.rent_sorted = self.rent_offers.len();
        self.sale_sorted = self.sale_offers.len();
        let period = self.payment_period();
        for t in self.active_leases.clone() {
            let l = self.leases[t as usize];
            if l.tenant == NONE {
                continue;
            }
            let owner = self.tiles[t as usize].owner;
            if owner == NONE || !self.npcs[owner as usize].alive || !self.npcs[l.tenant as usize].alive {
                self.end_lease(t);
                continue;
            }
            let mut l = l;
            while l.settled < cfg.lease_payments && step >= l.start + (l.settled + 1) * period + cfg.rent_grace {
                l.settled += 1;
                l.missed += 1;
                self.stats.rent_missed += 1;
                self.adjust_credit(l.tenant, -0.2);
                let landlord = &mut self.npcs[owner as usize];
                landlord.min_credit = (landlord.min_credit + 0.05).min(0.9);
            }
            self.leases[t as usize] = l;
            if l.settled >= cfg.lease_payments && step >= l.start + cfg.lease_steps {
                let landlord = &self.npcs[owner as usize];
                let tenant = &self.npcs[l.tenant as usize];
                let min_credit = landlord.min_credit;
                let new_rent = l.rent;
                // Judged on this lease: no misses, likely; one, maybe; more, no. Less likely if
                // the tenant is broke.
                let record = match l.missed {
                    0 => 0.9,
                    1 => 0.4,
                    _ => 0.0,
                };
                let chance = if tenant.coins >= new_rent { record } else { record * 0.3 };
                if self.credit_of(l.tenant) >= min_credit && self.rng.chance(chance) {
                    self.leases[t as usize] = Lease { tenant: l.tenant, rent: new_rent, start: step, settled: 0, paid: 0, missed: 0 };
                    self.stats.leases_renewed += 1;
                } else {
                    self.end_lease(t);
                }
            }
        }
        let leases = &self.leases;
        self.active_leases.retain(|&t| leases[t as usize].tenant != NONE);
    }

    fn refresh_family_state(&mut self) {
        let cfg = self.cfg;
        let land_price = self.stats.last_land_price as u64;
        let mut fs = vec![FamilyState::default(); self.families.len()];
        let mut kin: Vec<Vec<u32>> = vec![Vec::new(); self.families.len()];
        for &id in &self.alive {
            let n = &self.npcs[id as usize];
            if !n.alive {
                continue;
            }
            if n.hunger < n.traits.hungry_below(&cfg) && n.count(FOOD) == 0 {
                kin[n.family as usize].push(id);
            }
            let f = &mut fs[n.family as usize];
            f.members += 1;
            f.coins += n.coins as u64;
            f.tiles += n.owned.len() as u32;
            f.food_held += n.count(FOOD) as u32;
            for &t in &n.owned {
                let tile = &self.tiles[t as usize];
                let g = &self.ground[t as usize];
                let sh = &self.sheds[t as usize];
                f.food_stored += (g.count(FOOD) + sh.count(FOOD)) as u32;
                match tile.kind {
                    Kind::Shed if sh.built => {
                        f.sheds += 1;
                        f.storage_room += sh.room(&cfg) as u32;
                    }
                    Kind::Shed => f.shed_sites += 1,
                    Kind::Workshop | Kind::Store | Kind::Granary => {}
                    _ => f.storage_room += g.room(&cfg) as u32,
                }
            }
        }
        for f in fs.iter_mut() {
            f.wealth = f.coins + f.tiles as u64 * land_price;
        }
        self.family_state = fs;
        self.hungry_kin = kin;
    }

    /// The family with the most coins plus land at the going price.
    pub fn richest_family(&self) -> Option<u32> {
        self.family_state
            .iter()
            .enumerate()
            .filter(|(_, f)| f.members > 0)
            .max_by_key(|(_, f)| f.wealth)
            .map(|(k, _)| k as u32)
    }

    fn family_state_of(&self, id: u32) -> FamilyState {
        self.family_state.get(self.npcs[id as usize].family as usize).copied().unwrap_or_default()
    }

    fn refresh_credit_median(&mut self) {
        let mut seen = vec![false; self.families.len()];
        let mut credits: Vec<f32> = Vec::new();
        for &id in &self.alive {
            let f = self.npcs[id as usize].family as usize;
            if !seen[f] {
                seen[f] = true;
                credits.push(self.families[f].credit);
            }
        }
        if !credits.is_empty() {
            credits.sort_by(f32::total_cmp);
            self.credit_median = credits[credits.len() / 2];
        }
    }

    fn give_birth(&mut self, id: u32) {
        let i = id as usize;
        let cfg = self.cfg;
        self.npcs[i].last_birth = self.step;
        let pos = self.npcs[i].pos;
        let traits = self.npcs[i].traits.inherit(&mut self.rng);
        let child = self.spawn(pos, traits, Some(id));
        self.npcs[child as usize].hunger = cfg.hunger_max * 8 / 10;
        // The newborn can hold one thing, so it gets at most one unit of food.
        for _ in 0..cfg.birth_food {
            if self.npcs[child as usize].room(&cfg) == 0 {
                break;
            }
            let Some(unit) = self.npcs[i].take(FOOD) else { break };
            self.npcs[child as usize].carried.push(unit);
        }
        self.npcs[i].children.push(child);
        self.stats.births += 1;
    }

    // ---- death and inheritance ----

    fn starve_census(&mut self, id: u32) {
        let v = self.scan(id);
        let n = &self.npcs[id as usize];
        let own_raw = n.count(WHEAT).saturating_sub(n.held as usize) + n.count(MEAT) + n.count(CURED);
        let (ask, store) = self.best_ask[FOOD];
        let on_sale = self.for_sale(FOOD);
        let cheapest = self.listings.iter().filter(|l| l.good as usize == FOOD).map(|l| l.price).min();
        let cheapest = match (cheapest, store != NONE) {
            (Some(p), true) => Some(p.min(ask)),
            (Some(p), false) => Some(p),
            (None, true) => Some(ask),
            (None, false) => None,
        };
        let task = match n.task {
            Task::Buy { .. } | Task::BuyAtStore { .. } => 8,
            Task::Harvest(_) | Task::Plant(_) | Task::Claim(_) => 9,
            Task::Idle | Task::Wander(_) => 10,
            Task::Bake { .. } => 11,
            Task::Haul { .. } | Task::Deliver(_) | Task::Store { .. } => 12,
            _ => 13,
        };
        let fam = n.family;
        let kin_food = self.alive.iter().any(|&o| o != id && self.npcs[o as usize].family == fam && self.npcs[o as usize].count(FOOD) > 1);
        let idle_land = !n.owned.is_empty() && n.crops.is_empty();
        let facts = [
            self.is_young(id),
            own_raw > 0,
            !n.crops.is_empty(),
            self.nearest_ripe_crop(id).is_some(),
            v.stored_food.is_some(),
            on_sale,
            cheapest.is_some_and(|p| p <= n.coins),
            v.bakery.is_some(),
            task == 8,
            task == 9,
            task == 10,
            task == 11,
            task == 12,
            task == 13,
            kin_food,
            idle_land,
        ];
        for (k, f) in facts.iter().enumerate() {
            self.stats.starve_census[k] += u64::from(*f);
        }
    }

    fn die(&mut self, id: u32, cause: Cause) {
        let i = id as usize;
        let cfg = self.cfg;
        // Goods the NPC had up for sale are lost with them.
        let mut k = 0;
        while k < self.listings.len() {
            if self.listings[k].seller == id {
                let l = self.listings.swap_remove(k);
                self.lose(Unit::of(l.good as usize, 0));
            } else {
                k += 1;
            }
        }

        let heirs: Vec<u32> =
            self.npcs[i].children.iter().copied().filter(|&c| self.npcs[c as usize].alive).collect();
        let new_heads = heirs.clone();
        self.settle_loans_at_death(id, &heirs);
        let n = &mut self.npcs[i];
        let coins = std::mem::take(&mut n.coins);
        let carried = std::mem::take(&mut n.carried);
        let basket = std::mem::take(&mut n.basket);
        let tools = std::mem::take(&mut n.tools);
        // The clothes they wear are buried with them.
        if std::mem::take(&mut n.clothes_until) != 0 {
            self.stats.clothes_lost += 1;
        }
        let n = &mut self.npcs[i];
        let owned = std::mem::take(&mut n.owned);
        let crops = std::mem::take(&mut n.crops);
        let rented = std::mem::take(&mut n.rented);
        let pos = n.pos;
        let landless = owned.is_empty();
        n.held = 0;
        n.held_for = NONE;
        n.alive = false;
        n.task = Task::Idle;
        n.death = Some((self.step, cause));

        if heirs.is_empty() {
            self.coin_piles[pos as usize] += coins;
            // What they carried drops where they died, as far as the tile has room.
            if basket {
                self.drop_basket(pos);
            }
            for k in 0..2 {
                if tools[k] {
                    self.drop_unit(pos, Unit::of(TOOLS[k], NONE));
                }
            }
            for unit in carried {
                self.drop_unit(pos, unit);
            }
            for t in owned {
                self.tiles[t as usize].owner = NONE;
                // No landlord left: a lease on it ends.
                let tenant = self.leases[t as usize].tenant;
                if tenant != NONE {
                    self.npcs[tenant as usize].rented.retain(|&x| x != t);
                    self.leases[t as usize] = Lease::default();
                    self.stats.leases_ended += 1;
                }
            }
        } else {
            let mut order = heirs;
            self.rng.shuffle(&mut order);
            let count = order.len() as Coins;
            for (k, &h) in order.iter().enumerate() {
                let extra = Coins::from((k as Coins) < coins % count);
                self.npcs[h as usize].coins += coins / count + extra;
            }
            // A basket can't be split: one heir gets it. An heir who
            // already has one can't hold a second, so it's left where the parent died.
            if basket {
                match order.iter().copied().find(|&h| !self.npcs[h as usize].basket) {
                    Some(h) => self.npcs[h as usize].basket = true,
                    None => self.drop_basket(pos),
                }
            }
            // Tools the same way: to an heir who has none in use, else carried by one with room,
            // else left where the parent died.
            for k in 0..2 {
                if !tools[k] {
                    continue;
                }
                if let Some(h) = order.iter().copied().find(|&h| !self.npcs[h as usize].tools[k]) {
                    self.npcs[h as usize].tools[k] = true;
                } else if let Some(h) = order.iter().copied().find(|&h| self.npcs[h as usize].room(&cfg) > 0) {
                    self.npcs[h as usize].carried.push(Unit::of(TOOLS[k], NONE));
                } else {
                    self.drop_unit(pos, Unit::of(TOOLS[k], NONE));
                }
            }
            // Carried units round-robin to heirs with room; the rest drop where the parent died.
            for (k, unit) in carried.into_iter().enumerate() {
                let h = order[k % order.len()];
                if self.npcs[h as usize].room(&cfg) > 0 {
                    self.npcs[h as usize].carried.push(unit);
                } else {
                    self.drop_unit(pos, unit);
                }
            }
            // Land round robin: each heir in turn takes the remaining tile nearest to them.
            // Whatever lies on a tile, and a workshop's stock, goes with the tile.
            let mut remaining = owned;
            let mut k = 0;
            while !remaining.is_empty() {
                let h = order[k % order.len()];
                let hpos = self.npcs[h as usize].pos;
                let (j, _) = remaining
                    .iter()
                    .enumerate()
                    .min_by_key(|&(_, &t)| self.dist(hpos, t))
                    .expect("not empty");
                let t = remaining.swap_remove(j);
                self.tiles[t as usize].owner = h;
                self.npcs[h as usize].owned.push(t);
                k += 1;
            }
        }

        // A tenant's leases end with them (their crops are handled just below).
        for t in rented {
            if self.leases[t as usize].tenant == id {
                self.leases[t as usize] = Lease::default();
                self.stats.leases_ended += 1;
            }
        }
        // Crops and trees the deceased planted go to whoever owns the tile now, if anyone alive does.
        for t in crops {
            let owner = self.tiles[t as usize].owner;
            if owner != NONE && owner != id && self.npcs[owner as usize].alive {
                self.tiles[t as usize].crop_planter = owner;
                self.npcs[owner as usize].crops.push(t);
            } else {
                self.tiles[t as usize].crop_planter = NONE;
            }
        }

        match cause {
            Cause::Starvation => {
                self.stats.deaths_starved += 1;
                self.stats.starved_with_coins += u64::from(coins > 0);
                self.stats.starved_landless += u64::from(landless);
            }
            Cause::OldAge => self.stats.deaths_old_age += 1,
        }
        let family = self.npcs[i].family;
        match cause {
            Cause::Starvation => {
                self.families[family as usize].starved += 1;
                self.families[family as usize].last_starved = self.step;
            }
            Cause::OldAge => self.families[family as usize].died_old += 1,
        }
        // Each living child starts a new family, taking their own descendants with them.
        for head in new_heads {
            self.split_family(head, family);
        }
    }

    fn drop_unit(&mut self, t: u32, unit: Unit) {
        let cfg = self.cfg;
        if unit == Unit::Basket {
            return self.drop_basket(t);
        }
        if self.ground[t as usize].room(&cfg) > 0 {
            self.ground[t as usize].items.push(unit);
        } else {
            let owner = self.tiles[t as usize].owner;
            if owner != NONE {
                self.note_no_room(owner, unit);
            }
            self.lose(unit);
        }
    }

    /// A unit of `id`'s family lost for want of a place to put it: they remember what it was worth.
    fn note_no_room(&mut self, id: u32, unit: Unit) {
        let value = self.npcs[id as usize].price_belief[unit.good()];
        let f = self.npcs[id as usize].family as usize;
        self.families[f].seen.no_room.add(value, self.step);
    }

    /// Store business and mineral use, for the customer's family.
    fn note_store_trade(&mut self, id: u32, good: usize, price: Coins) {
        let step = self.step;
        let f = self.npcs[id as usize].family as usize;
        let seen = &mut self.families[f].seen;
        seen.store_business.add(price as f32, step);
        match good {
            IRON => seen.mineral[0].add(1.0, step),
            SALT => seen.mineral[1].add(1.0, step),
            _ => {}
        }
    }

    /// Leaves a basket on a tile. A loose unit already there goes into it. If the tile already
    /// holds a basket, it goes on the nearest tile without one (baskets don't expire); the
    /// market isn't storage. Lost only if every tile has one.
    fn drop_basket(&mut self, t: u32) {
        let spot = if !self.ground[t as usize].basket && !self.is_market(t) {
            Some(t)
        } else {
            (0..self.tiles.len() as u32)
                .filter(|&k| !self.is_market(k) && !self.ground[k as usize].basket)
                .min_by_key(|&k| self.dist(t, k))
        };
        match spot {
            Some(k) => self.ground[k as usize].basket = true,
            None => self.stats.baskets_lost += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small world for unit tests. They test the market's rules too, so it's switched on here;
    /// `no_market_world_trades_only_through_stores` covers the default without it.
    fn small() -> Config {
        Config { width: 32, height: 24, initial_npcs: 20, market: true, ..Config::default() }
    }

    fn empty_world() -> Sim {
        Sim::new(Config { initial_npcs: 0, ..small() }, 1)
    }

    fn food(n: &Npc) -> usize {
        n.count(FOOD)
    }

    /// Nothing appears or vanishes unaccounted: every unit made is still somewhere, or was
    /// eaten, used or lost; every basket made still exists or was lost.
    fn assert_accounts(s: &Sim) {
        let st = &s.stats;
        assert_eq!(s.coins_in_world(), s.total_coins, "coins at step {}", s.step);
        assert_eq!(
            st.food_created - st.food_eaten - st.food_lost,
            s.units_in_world(FOOD),
            "food at step {}",
            s.step
        );
        assert_eq!(st.wood_created - st.wood_used - st.wood_lost, s.units_in_world(WOOD), "wood at step {}", s.step);
        assert_eq!(st.fert_created - st.fert_used - st.fert_lost, s.units_in_world(FERT), "fertilizer at step {}", s.step);
        assert_eq!(st.wheat_created - st.wheat_baked - st.wheat_lost - st.wheat_fed, s.units_in_world(WHEAT), "wheat at step {}", s.step);
        assert_eq!(st.meat_created - st.meat_cooked - st.meat_lost - st.meat_cured, s.units_in_world(MEAT), "meat at step {}", s.step);
        assert_eq!(st.meat_cured - st.cured_cooked - st.cured_lost, s.units_in_world(CURED), "cured meat at step {}", s.step);
        assert_eq!(st.salt_created - st.salt_used - st.salt_lost, s.units_in_world(SALT), "salt at step {}", s.step);
        assert_eq!(st.baskets_made - st.baskets_lost, s.baskets_in_world(), "baskets at step {}", s.step);
        assert_eq!(st.iron_created - st.iron_used - st.iron_lost, s.units_in_world(IRON), "iron at step {}", s.step);
        for k in 0..2 {
            assert_eq!(st.tools_made[k] - st.tools_broken[k] - st.tools_lost[k], s.tools_in_world(k), "tool {k} at step {}", s.step);
        }
        assert_eq!(st.flax_created - st.flax_used - st.flax_lost, s.units_in_world(FLAX), "flax at step {}", s.step);
        assert_eq!(st.clothes_made - st.clothes_worn_out - st.clothes_lost, s.clothes_in_world(), "clothes at step {}", s.step);
    }

    #[test]
    fn no_market_world_trades_only_through_stores() {
        // The market only exists in the menu. Over a whole run nothing is listed at the
        // market, nobody stands on the market tile to trade, trade still happens through stores,
        // and nothing appears or vanishes.
        let mut s = Sim::new(Config { width: 32, height: 24, initial_npcs: 20, ..Config::default() }, 7);
        assert!(!s.cfg.market);
        for k in 0..40_000 {
            s.step();
            assert!(s.listings.is_empty(), "something was listed at step {}", s.step);
            if k % 250 == 0 {
                assert_accounts(&s);
            }
        }
        assert!(s.stats.store_bought + s.stats.store_sold > 0, "no store trade at all");
        assert_accounts(&s);
    }

    #[test]
    fn coins_food_wood_and_baskets_are_all_accounted_for() {
        let mut s = Sim::new(small(), 7);
        for k in 0..40_000 {
            s.step();
            if k % 250 == 0 {
                assert_accounts(&s);
            }
        }
        assert_accounts(&s);
    }

    #[test]
    fn baskets_and_wood_actually_get_made() {
        let mut s = Sim::new(Config::default(), 1);
        for _ in 0..60_000 {
            s.step();
        }
        assert!(s.stats.wood_created > 0, "nobody logged any wood");
        assert!(s.stats.baskets_made > 0, "nobody made a basket");
    }

    #[test]
    fn same_seed_same_run() {
        let run = |seed| {
            let mut s = Sim::new(small(), seed);
            for _ in 0..5_000 {
                s.step();
            }
            let wallets: Vec<(u64, u32)> = s.npcs.iter().map(|n| (n.coins, n.pos)).collect();
            (s.alive.len(), s.stats.clone(), wallets)
        };
        assert_eq!(run(3), run(3));
        assert_ne!(run(3), run(4));
    }

    #[test]
    fn holds_one_unit_without_a_basket_and_ten_with_one() {
        let mut s = empty_world();
        let id = s.spawn(5, Traits::random(&mut Rng::new(1)), None);
        let cfg = s.cfg;
        assert_eq!(s.npcs[id as usize].capacity(&cfg), 1);
        s.npcs[id as usize].basket = true;
        assert_eq!(s.npcs[id as usize].capacity(&cfg), 10);
    }

    #[test]
    fn harvest_overflow_goes_on_the_ground() {
        let mut s = empty_world();
        let id = s.spawn(5, Traits::random(&mut Rng::new(1)), None);
        s.tiles[5].owner = id;
        s.npcs[0].owned.push(5);
        s.plant(id, 5);
        s.step = s.cfg.grow_steps + 1;
        s.npcs[0].task = Task::Harvest(5);
        s.execute(id);
        assert_eq!(s.npcs[0].count(WHEAT), 1, "holds one wheat");
        assert_eq!(s.ground[5].count(WHEAT), 1, "the other lies on the tile");
        assert_eq!(food(&s.npcs[0]), 0, "farms grow wheat, not bread");
    }

    #[test]
    fn a_harvest_with_no_room_leaves_the_rest_standing_for_another_trip() {
        // Harvests shouldn't throw wheat away. Hands full and room for one on the tile: one
        // wheat goes on the tile, the other stays in the field until they come back with room.
        let mut s = empty_world();
        let id = s.spawn(5, Traits::random(&mut Rng::new(1)), None);
        s.tiles[5].owner = id;
        s.npcs[0].owned.push(5);
        s.plant(id, 5);
        s.npcs[0].carried.push(Unit::Food(99_999));
        s.stats.food_created = 1;
        s.step = s.cfg.grow_steps + 1;
        s.npcs[0].task = Task::Harvest(5);
        s.execute(id);
        assert_eq!(s.ground[5].count(WHEAT), 1, "one on the tile");
        assert!(s.crop_ripe(5), "the rest still standing");
        assert_eq!(s.tiles[5].taken, 1);
        assert_eq!(s.stats.harvest_wasted[WHEAT], 0, "nothing thrown away");
        assert!(s.nearest_ripe_crop(id).is_none(), "no point going back with no room");
        assert_accounts(&s);
        // Hands free again: they bring in the rest, and the field is clear for planting.
        s.npcs[0].carried.clear();
        s.stats.food_eaten = 1;
        assert_eq!(s.nearest_ripe_crop(id), Some(5));
        s.npcs[0].task = Task::Harvest(5);
        s.execute(id);
        assert_eq!(s.npcs[0].count(WHEAT), 1);
        assert_eq!(s.tiles[5].crop_planter, NONE);
        assert_eq!(s.stats.wheat_created, 2);
        assert_accounts(&s);
    }

    #[test]
    fn the_v1_11_harvest_threw_away_what_did_not_fit() {
        let mut s = empty_world();
        s.cfg.harvest_waits = false;
        let id = s.spawn(5, Traits::random(&mut Rng::new(1)), None);
        s.tiles[5].owner = id;
        s.npcs[0].owned.push(5);
        s.plant(id, 5);
        s.npcs[0].carried.push(Unit::Food(99_999));
        s.stats.food_created = 1;
        s.step = s.cfg.grow_steps + 1;
        s.npcs[0].task = Task::Harvest(5);
        s.execute(id);
        assert_eq!(s.stats.harvest_wasted[WHEAT], 1);
        assert_eq!(s.tiles[5].crop_planter, NONE);
        assert_accounts(&s);
    }

    /// A fed adult owning tiles 5..=8, all open land.
    fn landowner(s: &mut Sim) -> u32 {
        let id = s.spawn(5, Traits::random(&mut Rng::new(3)), None);
        s.npcs[0].age = s.cfg.adult_age;
        for t in 5u32..=8 {
            s.tiles[t as usize].owner = id;
            s.npcs[0].owned.push(t);
        }
        let reserve = s.npcs[0].traits.food_reserve();
        for _ in 0..reserve {
            s.npcs[0].carried.push(Unit::Food(99_999));
        }
        s.stats.food_created = reserve as u64;
        id
    }

    fn offers(s: &mut Sim, id: u32, kind: Kind) -> bool {
        s.options(id).iter().any(|c| matches!(c, Choice::SetUp(_, k) if *k == kind))
    }

    #[test]
    fn a_granary_goes_up_only_when_the_wheat_it_saves_beats_farming_the_tile() {
        // The opportunity cost of not farming: a family that has seen
        // little wheat rot keeps farming; one that has seen a lot builds a granary.
        let mut s = empty_world();
        let id = landowner(&mut s);
        s.npcs[0].carried.push(Unit::Wheat(99_999));
        s.stats.wheat_created = 1;
        let f = s.npcs[0].family as usize;
        assert!(!offers(&mut s, id, Kind::Granary), "nothing has rotted");
        // 10 rotted lately: about 2 a crop cycle, saving 1.6 wheat a cycle, less than a field
        // grows plus the granary's wood.
        s.families[f].seen.wheat_rotted.add(10.0, s.step);
        assert!(s.building_benefit(id, Kind::Granary) < s.farm_value(id));
        assert!(!offers(&mut s, id, Kind::Granary), "not worth a field");
        s.families[f].seen.wheat_rotted.add(90.0, s.step);
        assert!(offers(&mut s, id, Kind::Granary), "100 rotted: worth it");
        // Weighing off, v1.11: holding wheat was enough.
        let mut s = empty_world();
        let id = landowner(&mut s);
        s.npcs[0].carried.push(Unit::Wheat(99_999));
        s.cfg.weigh_buildings = false;
        assert!(offers(&mut s, id, Kind::Granary));
    }

    #[test]
    fn no_workshop_for_a_basket_that_is_cheaper_to_buy() {
        let mut s = empty_world();
        // Without clothes: they'd want a workshop to weave those too.
        s.cfg.clothes = false;
        let id = landowner(&mut s);
        assert!(offers(&mut s, id, Kind::Workshop), "nobody sells baskets: make one");
        // A store sells them for 30 coins: less than the wood and a crop of the tile.
        s.best_ask[BASKET] = (30, 9);
        assert!(!offers(&mut s, id, Kind::Workshop), "buy it instead");
    }

    #[test]
    fn clothes_keep_people_warm_and_wear_out() {
        // Without clothes people get hungry faster.
        let mut s = empty_world();
        let a = s.spawn(5, Traits::random(&mut Rng::new(3)), None);
        let b = s.spawn(6, Traits::random(&mut Rng::new(3)), None);
        for id in [a, b] {
            s.npcs[id as usize].hunger = s.cfg.hunger_max;
            s.npcs[id as usize].task = Task::Wander(5 + id);
        }
        s.npcs[a as usize].carried.push(Unit::Clothes);
        s.stats.clothes_made = 1;
        s.decide(a);
        assert_ne!(s.npcs[a as usize].clothes_until, 0, "a spare set in hand is put on");
        for _ in 0..300 {
            for id in [a, b] {
                s.tick_npc(id);
            }
        }
        let (warm, cold) = (s.cfg.hunger_max - s.npcs[a as usize].hunger, s.cfg.hunger_max - s.npcs[b as usize].hunger);
        assert_eq!(cold, 300);
        assert_eq!(warm, 200, "a third of the steps skipped");
        // They wear out.
        s.step = s.npcs[a as usize].clothes_until;
        s.tick_npc(a);
        assert_eq!(s.npcs[a as usize].clothes_until, 0);
        assert_eq!(s.stats.clothes_worn_out, 1);
    }

    #[test]
    fn a_family_without_clothes_sets_up_a_workshop_unless_clothes_are_cheaper_to_buy() {
        let mut s = empty_world();
        s.cfg.baskets = false;
        s.cfg.tools = false;
        let id = landowner(&mut s);
        assert!(offers(&mut s, id, Kind::Workshop), "nobody sells clothes: weave them");
        s.best_ask[CLOTHES] = (1, 9);
        assert!(!offers(&mut s, id, Kind::Workshop), "buy them instead");
        s.cfg.clothes = false;
        s.best_ask[CLOTHES] = (0, NONE);
        assert!(!offers(&mut s, id, Kind::Workshop), "no clothes unlock, no workshop");
    }

    #[test]
    fn a_weaver_waiting_for_flax_plants_it() {
        let mut s = empty_world();
        let id = landowner(&mut s);
        s.tiles[5].kind = Kind::Farm;
        s.tiles[5].crop_planter = id;
        s.npcs[0].crops.push(5);
        s.npcs[0].wants_flax = true;
        assert_eq!(s.choose_crop(id), Kind::Flax);
        s.cfg.clothes = false;
        assert_ne!(s.choose_crop(id), Kind::Flax);
    }

    #[test]
    fn a_family_short_of_iron_for_hoes_it_needs_opens_a_mine() {
        // Nobody has traded tools, so their price says little: a missing hoe is worth the work it
        // would save on the fields they grow.
        let mut s = empty_world();
        let id = landowner(&mut s);
        s.npcs[0].basket = true;
        s.stats.baskets_made = 1;
        for t in [5usize, 6, 7] {
            s.tiles[t].kind = Kind::Farm;
        }
        s.tiles[8].ore = true;
        assert!(s.tool_worth(id, 1) > s.farm_value(id));
        assert!(s.options(id).contains(&Choice::SetUp(8, Kind::Mine)), "{:?}", s.options(id));
        // Iron for sale somewhere: no need to give up a field for it.
        s.best_ask[IRON] = (40, 9);
        assert!(!s.options(id).contains(&Choice::SetUp(8, Kind::Mine)));
    }

    #[test]
    fn estate_is_split_equally_and_the_basket_goes_to_one_heir() {
        let mut s = empty_world();
        let parent = s.spawn(0, Traits::random(&mut Rng::new(1)), None);
        let kids: Vec<u32> = (0..3).map(|_| s.spawn(5, s.npcs[0].traits, Some(parent))).collect();
        s.npcs[0].children = kids.clone();
        s.npcs[0].coins = 10;
        s.npcs[0].basket = true;
        s.npcs[0].carried = vec![Unit::Food(500), Unit::Food(600), Unit::Wood];
        s.stats.food_created = 2;
        s.stats.wood_created = 1;
        s.stats.baskets_made = 1;
        for t in [1, 2, 3, 4] {
            s.tiles[t].owner = parent;
            s.npcs[0].owned.push(t as u32);
        }
        s.total_coins = 10;
        s.die(parent, Cause::OldAge);

        let mut coins: Vec<u64> = kids.iter().map(|&k| s.npcs[k as usize].coins).collect();
        let mut land: Vec<usize> = kids.iter().map(|&k| s.npcs[k as usize].owned.len()).collect();
        let baskets = kids.iter().filter(|&&k| s.npcs[k as usize].basket).count();
        coins.sort();
        land.sort();
        assert_eq!(coins, vec![3, 3, 4]);
        assert_eq!(land, vec![1, 1, 2]);
        assert_eq!(baskets, 1, "a basket can't be split");
        assert!((1..=4).all(|t| kids.contains(&s.tiles[t].owner)));
        assert_accounts(&s);
    }

    #[test]
    fn no_heirs_drops_a_coin_pile_and_frees_the_land() {
        let mut s = empty_world();
        let loner = s.spawn(7, Traits::random(&mut Rng::new(2)), None);
        s.npcs[0].coins = 42;
        s.tiles[3].owner = loner;
        s.npcs[0].owned.push(3);
        s.total_coins = 42;
        s.die(loner, Cause::Starvation);
        assert_eq!(s.coin_piles[7], 42);
        assert_eq!(s.tiles[3].owner, NONE);
    }

    #[test]
    fn price_index_follows_prices_not_quantities() {
        let mut st = Stats::default();
        // Year 1: bread at 10, wood at 5. That sets the starting prices; the index is 1.
        st.goods_this_year[FOOD] = (10, 100);
        st.goods_this_year[WOOD] = (20, 100);
        st.trade_this_year = (30, 200);
        st.end_year();
        assert_eq!((st.price_index_ppm, st.real_trade_last_year), (1_000_000, 200));
        // Year 2: bread doubles to 20, wood stays 5; different quantities. 50 bread and 1 wood
        // cost 1,005, and would have cost 505 at starting prices.
        st.goods_this_year[FOOD] = (50, 1_000);
        st.goods_this_year[WOOD] = (1, 5);
        st.trade_this_year = (51, 1_005);
        st.end_year();
        assert_eq!(st.price_index_ppm, (1_005.0f64 / 505.0 * 1e6).round() as u64);
        assert_eq!(st.real_trade_last_year, 505);
        // A good that first sells later starts at index 1 for itself; a year with no goods sold
        // keeps the last index.
        let before = st.price_index_ppm;
        st.trade_this_year = (1, 50);
        st.end_year();
        assert_eq!(st.price_index_ppm, before);
        // Prices back where they started: the index is 1 again (a chained index needn't be).
        st.goods_this_year[FOOD] = (3, 30);
        st.goods_this_year[WOOD] = (7, 35);
        st.end_year();
        assert_eq!(st.price_index_ppm, 1_000_000);
    }

    #[test]
    fn hungry_buyer_posts_wanted_when_no_bread_is_for_sale() {
        let mut s = Sim::new(Config { initial_npcs: 0, market: false, ..small() }, 1);
        let id = s.spawn(10, Traits::random(&mut Rng::new(3)), None);
        s.npcs[id as usize].hunger = s.cfg.starving;
        s.npcs[id as usize].coins = 100;
        s.options(id);
        assert_eq!(s.stats.wanted_this_year[FOOD], 1);
        assert!(s.wanted[FOOD].0 > 0, "the offer is on the board");
        assert!(s.families[s.npcs[id as usize].family as usize].seen.store_business.per(s.step, s.cfg.grow_steps) > 0.0);
    }

    #[test]
    fn starving_npc_with_food_always_eats() {
        let mut s = empty_world();
        let mut traits = Traits::random(&mut Rng::new(3));
        traits.discipline = 0.0;
        let id = s.spawn(10, traits, None);
        s.npcs[0].hunger = s.cfg.starving - 1;
        s.npcs[0].carried = vec![Unit::Food(10_000)];
        s.step();
        assert_eq!(food(&s.npcs[id as usize]), 0);
        assert!(s.npcs[id as usize].hunger > s.cfg.starving);
    }

    #[test]
    fn young_child_can_farm_parent_land_but_adult_cannot() {
        let mut s = empty_world();
        let t = Traits::random(&mut Rng::new(4));
        let parent = s.spawn(0, t, None);
        let child = s.spawn(0, t, Some(parent));
        s.tiles[9].owner = parent;
        assert!(s.can_use(child, 9));
        s.npcs[child as usize].age = s.cfg.adult_age;
        assert!(!s.can_use(child, 9));
    }

    #[test]
    fn only_the_family_may_take_from_its_land() {
        let mut s = empty_world();
        let t = Traits::random(&mut Rng::new(12));
        let owner = s.spawn(0, t, None);
        let stranger = s.spawn(0, t, None);
        s.tiles[4].owner = owner;
        s.ground[4].items.push(Unit::Wood);
        assert_eq!(s.pick_up(stranger, 4, WOOD), 0);
        assert_eq!(s.pick_up(owner, 4, WOOD), 1);
    }

    #[test]
    fn wood_delivered_to_a_workshop_becomes_a_basket() {
        let mut s = empty_world();
        let id = s.spawn(6, Traits::random(&mut Rng::new(13)), None);
        s.tiles[6].owner = id;
        s.tiles[6].kind = Kind::Workshop;
        s.npcs[0].owned.push(6);
        s.workshops[6].wood = s.cfg.basket_wood;
        s.npcs[0].task = Task::Craft(6);
        for _ in 0..s.cfg.craft_steps {
            s.execute(id);
        }
        assert!(s.npcs[0].basket);
        assert_eq!(s.workshops[6].wood, 0);
    }

    #[test]
    fn broke_buyer_does_not_inflate_its_price_estimate() {
        let mut s = empty_world();
        let market = s.market;
        let seller = s.spawn(market, Traits::random(&mut Rng::new(5)), None);
        let buyer = s.spawn(market, Traits::random(&mut Rng::new(6)), None);
        s.listings.push(Listing { seller, good: FOOD as u8, price: 50, expiry: 100_000, repriced_at: 0 });
        s.npcs[buyer as usize].coins = 10;
        s.npcs[buyer as usize].price_belief[FOOD] = 40.0;
        for _ in 0..200 {
            s.try_buy(buyer, FOOD, 1, 0);
        }
        assert_eq!(s.npcs[buyer as usize].price_belief[FOOD], 40.0);
        assert_eq!(s.npcs[buyer as usize].coins, 10);
    }

    #[test]
    fn price_estimate_never_overshoots_the_asking_price() {
        let mut s = empty_world();
        let market = s.market;
        let seller = s.spawn(market, Traits::random(&mut Rng::new(7)), None);
        let buyer = s.spawn(market, Traits::random(&mut Rng::new(8)), None);
        s.listings.push(Listing { seller, good: FOOD as u8, price: 50, expiry: 100_000, repriced_at: 0 });
        s.npcs[buyer as usize].coins = 1_000;
        s.npcs[buyer as usize].price_belief[FOOD] = 10.0;
        for _ in 0..500 {
            s.try_buy(buyer, FOOD, 1, 0);
            assert!(s.npcs[buyer as usize].price_belief[FOOD] <= 50.0);
        }
        assert!(s.npcs[buyer as usize].price_belief[FOOD] > 40.0);
    }

    #[test]
    fn greedy_seller_selling_at_its_ask_does_not_raise_its_estimate() {
        let mut s = empty_world();
        let market = s.market;
        let mut greedy = Traits::random(&mut Rng::new(9));
        greedy.greed = 1.0;
        let seller = s.spawn(market, greedy, None);
        let buyer = s.spawn(market, Traits::random(&mut Rng::new(10)), None);
        s.npcs[seller as usize].price_belief[FOOD] = 40.0;
        s.npcs[buyer as usize].price_belief[FOOD] = 60.0;
        s.npcs[buyer as usize].coins = 10_000;
        s.npcs[buyer as usize].basket = true;
        for _ in 0..9 {
            // The seller asks 60 (40 plus 50% markup) and the buyer pays it.
            s.listings.push(Listing { seller, good: FOOD as u8, price: 60, expiry: 100_000, repriced_at: 0 });
            s.try_buy(buyer, FOOD, 1, 0);
        }
        assert!((s.npcs[seller as usize].price_belief[FOOD] - 40.0).abs() < 0.01);
    }

    #[test]
    fn each_child_starts_a_new_family_when_the_parent_dies() {
        let mut s = empty_world();
        let t = Traits::random(&mut Rng::new(11));
        let parent = s.spawn(0, t, None);
        let kids: Vec<u32> = (0..3).map(|_| s.spawn(1, t, Some(parent))).collect();
        s.npcs[parent as usize].children = kids.clone();
        let grandchild = s.spawn(1, t, Some(kids[0]));
        s.npcs[kids[0] as usize].children = vec![grandchild];
        let old = s.npcs[parent as usize].family;
        assert!(kids.iter().all(|&k| s.npcs[k as usize].family == old));

        s.die(parent, Cause::OldAge);

        let fams: Vec<u32> = kids.iter().map(|&k| s.npcs[k as usize].family).collect();
        assert!(fams.iter().all(|&f| f != old));
        assert_ne!(fams[0], fams[1]);
        assert_ne!(fams[1], fams[2]);
        assert_ne!(fams[0], fams[2]);
        assert_eq!(s.npcs[grandchild as usize].family, fams[0], "grandchild goes with its parent");
        assert_eq!(s.families[fams[0] as usize].parent_family, old);
        assert_eq!(s.families[old as usize].died_old, 1);
    }

    #[test]
    fn lease_lets_the_tenant_farm_and_rent_goes_to_the_landlord() {
        let mut s = empty_world();
        let t = Traits::random(&mut Rng::new(14));
        let landlord = s.spawn(0, t, None);
        let market = s.market;
        let tenant = s.spawn(market, t, None);
        s.tiles[3].owner = landlord;
        s.npcs[landlord as usize].owned.push(3);
        s.npcs[tenant as usize].coins = 100;
        s.total_coins = 100;
        s.rent_offers.push(LandOffer { tile: 3, owner: landlord, price: 10, min_credit: 0.0, listed_at: 0, repriced_at: 0 });
        s.npcs[tenant as usize].price_belief = [50.0; GOODS];
        assert!(s.seek_land(tenant), "a harvest worth more than the rent should be rented");
        assert!(s.can_use(tenant, 3));
        assert!(!s.can_use(landlord, 3), "the owner can't farm it while it's leased");
        s.npcs[tenant as usize].traits.caution = 0.0;
        s.pay_rent(tenant, 3);
        assert_eq!(s.npcs[landlord as usize].coins, 10);
        assert_eq!(s.npcs[tenant as usize].coins, 90);
        // A cautious tenant with plenty of coins pays one ahead.
        s.npcs[tenant as usize].traits.caution = 1.0;
        s.pay_rent(tenant, 3);
        assert_eq!(s.leases[3].paid, 3);
        assert_eq!(s.npcs[landlord as usize].coins, 30);
        assert_eq!(s.coins_in_world(), s.total_coins);
    }

    #[test]
    fn a_missed_payment_lowers_the_whole_familys_credit() {
        let mut s = empty_world();
        let t = Traits::random(&mut Rng::new(15));
        let landlord = s.spawn(0, t, None);
        let tenant = s.spawn(1, t, None);
        let child = s.spawn(1, t, Some(tenant));
        s.tiles[3].owner = landlord;
        s.npcs[landlord as usize].owned.push(3);
        s.leases[3] = Lease { tenant, rent: 10, start: 0, settled: 0, paid: 0, missed: 0 };
        s.active_leases.push(3);
        s.npcs[tenant as usize].rented.push(3);
        s.step = s.payment_period() + s.cfg.rent_grace + 10;
        s.land_upkeep();
        assert_eq!(s.leases[3].missed, 1);
        assert!(s.credit_of(child) < 1.0, "the family shares the credit");
        assert_eq!(s.leases[3].tenant, tenant, "no eviction before the lease ends");
    }

    #[test]
    fn buying_land_moves_the_tile_and_the_coins() {
        // The plain rule (cheapest offer); distance is tested below.
        let mut s = Sim::new(Config { initial_npcs: 0, land_distance: false, ..small() }, 1);
        let t = Traits::random(&mut Rng::new(16));
        let seller = s.spawn(0, t, None);
        let market = s.market;
        let buyer = s.spawn(market, t, None);
        s.tiles[3].owner = seller;
        s.npcs[seller as usize].owned.push(3);
        s.npcs[buyer as usize].coins = 500;
        s.npcs[buyer as usize].land_belief = 400.0;
        s.total_coins = 500;
        s.sale_offers.push(LandOffer { tile: 3, owner: seller, price: 300, min_credit: 0.0, listed_at: 0, repriced_at: 0 });
        assert!(s.seek_land(buyer));
        assert_eq!(s.tiles[3].owner, buyer);
        assert!(s.npcs[buyer as usize].owned.contains(&3));
        assert!(!s.npcs[seller as usize].owned.contains(&3));
        assert_eq!(s.npcs[seller as usize].coins, 300);
        assert_eq!(s.coins_in_world(), s.total_coins);
    }

    #[test]
    fn buyers_prefer_land_near_their_own_and_sellers_shed_far_idle_plots() {
        let mut s = empty_world();
        let t = Traits::random(&mut Rng::new(17));
        let seller = s.spawn(0, t, None);
        let buyer = s.spawn(s.idx(20, 20), t, None);
        // The buyer owns (20, 20). For sale: a cheap plot far away and a dearer one next door.
        let home = s.idx(20, 20);
        let (far, near) = (s.idx(0, 0), s.idx(21, 20));
        s.tiles[home as usize].owner = buyer;
        s.npcs[buyer as usize].owned.push(home);
        for p in [far, near] {
            s.tiles[p as usize].owner = seller;
            s.npcs[seller as usize].owned.push(p);
        }
        s.npcs[buyer as usize].coins = 1_000;
        s.npcs[buyer as usize].land_belief = 400.0;
        s.total_coins = 1_000;
        s.sale_offers.push(LandOffer { tile: far, owner: seller, price: 100, min_credit: 0.0, listed_at: 0, repriced_at: 0 });
        s.sale_offers.push(LandOffer { tile: near, owner: seller, price: 300, min_credit: 0.0, listed_at: 0, repriced_at: 0 });
        assert!(s.seek_land(buyer));
        assert_eq!(s.tiles[near as usize].owner, buyer, "next to their land beats cheap and far");
        // The seller keeps the far plot and has two plots together at the other corner: the idle
        // far plot, out of reach of the rest, is put up for sale.
        let seller_home = s.idx(30, 22);
        for p in [seller_home, s.idx(31, 22)] {
            s.tiles[p as usize].owner = seller;
            s.npcs[seller as usize].owned.push(p);
        }
        s.sale_offers.clear();
        s.offered_for_sale = vec![NONE; s.tiles.len()];
        s.npcs[seller as usize].pos = seller_home;
        assert_eq!(s.manage_land_choice(seller, false, 1), Some(Choice::Offer { tile: far, sale: true }));
        assert_eq!(s.coins_in_world(), s.total_coins);
    }

    #[test]
    fn credit_starts_at_half_and_is_not_inherited() {
        let mut s = empty_world();
        let t = Traits::random(&mut Rng::new(17));
        let parent = s.spawn(0, t, None);
        let child = s.spawn(0, t, Some(parent));
        s.npcs[parent as usize].children = vec![child];
        assert_eq!(s.credit_of(parent), 0.5);
        s.adjust_credit(parent, -0.4);
        s.die(parent, Cause::OldAge);
        assert_eq!(s.credit_of(child), 0.5, "credit isn't inherited");
    }

    #[test]
    fn fertilized_crops_grow_faster_not_bigger() {
        let mut s = empty_world();
        let id = s.spawn(5, Traits::random(&mut Rng::new(18)), None);
        s.tiles[5].owner = id;
        s.tiles[5].kind = Kind::Farm;
        s.npcs[0].owned.push(5);
        s.npcs[0].basket = true;
        s.npcs[0].carried.push(Unit::Fertilizer(100_000));
        s.stats.fert_created = 1;
        s.stats.baskets_made = 1;
        s.plant(id, 5);
        assert!(s.tiles[5].fertilized);
        // Ripe in half the time, with the usual yield.
        let half = (s.cfg.grow_steps as f32 * s.cfg.fert_grow_factor) as u32;
        s.step = half - 1;
        assert!(!s.crop_ripe(5));
        s.step = half;
        assert!(s.crop_ripe(5));
        s.npcs[0].task = Task::Harvest(5);
        s.execute(id);
        assert_eq!(s.npcs[0].count(WHEAT) as u32, s.cfg.harvest_yield);
        assert_accounts(&s);
    }

    #[test]
    fn animals_eat_wheat_and_give_fertilizer_and_meat_which_is_cooked_at_a_bakery() {
        let mut s = empty_world();
        let id = s.spawn(5, Traits::random(&mut Rng::new(61)), None);
        for t in [5u32, 6] {
            s.tiles[t as usize].owner = id;
            s.npcs[0].owned.push(t);
        }
        s.npcs[0].basket = true;
        s.stats.baskets_made = 1;
        for _ in 0..s.cfg.pasture_feed {
            s.npcs[0].carried.push(Unit::Wheat(100_000));
        }
        s.stats.wheat_created = s.cfg.pasture_feed as u64;
        // Stocking the pasture eats the feed.
        s.tiles[5].kind = Kind::Pasture;
        s.plant(id, 5);
        assert_eq!(s.npcs[0].count(WHEAT), 0, "the wheat was fed to the animals");
        assert_eq!(s.stats.wheat_fed, s.cfg.pasture_feed as u64);
        s.step = s.cfg.grow_steps + 1;
        s.npcs[0].task = Task::Harvest(5);
        s.execute(id);
        assert_eq!(s.npcs[0].count(MEAT) as u32, s.cfg.meat_yield);
        assert_eq!(s.npcs[0].count(FERT) as u32, s.cfg.pasture_yield);
        assert_accounts(&s);
        // The pasture can be stocked again (it used to be left empty forever).
        assert_eq!(s.nearest_plantable(id), Some(5));
        // Raw meat is cooked at a bakery into food.
        s.set_up(6, Kind::Bakery);
        s.npcs[0].pos = 6;
        s.npcs[0].task = Task::Bake { at: 6, progress: 0 };
        for _ in 0..s.cfg.bake_steps {
            s.execute(id);
        }
        assert_eq!((food(&s.npcs[0]), s.npcs[0].count(MEAT) as u32), (1, s.cfg.meat_yield - 1));
        assert_eq!(s.stats.meat_cooked, 1);
        assert_accounts(&s);
    }

    #[test]
    fn fiat_mints_two_percent_a_year_in_whole_coins_for_the_poorest_tenth() {
        // A 2% increase a year (a year is 100 steps), no decimals, given to the poorest 10%.
        let mut s = empty_world();
        s.cfg.fiat = true;
        for k in 0..20u32 {
            let id = s.spawn(k, Traits::random(&mut Rng::new(70 + k as u64)), None);
            s.npcs[id as usize].coins = 100 + 10 * k as u64;
        }
        s.npcs[7].coins = 3;
        s.npcs[12].coins = 5;
        s.total_coins = s.coins_in_world();
        let before: Vec<u64> = s.npcs.iter().map(|n| n.coins).collect();
        let start = s.total_coins;
        for step in 1..=s.cfg.year_steps {
            s.step = step;
            s.mint();
        }
        assert_eq!(s.stats.coins_minted, start * 2 / 100, "2% of the supply in a year");
        assert_eq!(s.coins_in_world(), s.total_coins);
        // Only the two poorest (10% of 20) were paid.
        for (k, n) in s.npcs.iter().enumerate() {
            if k == 7 || k == 12 {
                assert!(n.coins > before[k], "the poor got the new coins");
            } else {
                assert_eq!(n.coins, before[k], "nobody else did");
            }
        }
        // The next year mints 2% of the larger supply.
        let year2 = s.total_coins * 2 / 100;
        for step in s.cfg.year_steps + 1..=2 * s.cfg.year_steps {
            s.step = step;
            s.mint();
        }
        assert_eq!(s.stats.coins_minted, start * 2 / 100 + year2);
    }

    #[test]
    fn careful_parents_need_a_childhood_of_food_a_living_and_no_recent_hunger() {
        let mut s = empty_world();
        let mut traits = Traits::random(&mut Rng::new(80));
        traits.family = 1.0;
        traits.caution = 0.0;
        let id = s.spawn(5, traits, None);
        let n = &mut s.npcs[0];
        n.age = s.cfg.adult_age;
        n.hunger = s.cfg.hunger_max;
        n.basket = true;
        for _ in 0..4 {
            n.carried.push(Unit::Food(100_000));
        }
        s.stats.baskets_made = 1;
        // The v1.13 rule: their reserve (1) and 2 loaves for the baby, right now.
        s.cfg.careful_births = false;
        assert!(s.can_reproduce(id, 4));
        // Careful: no fields and no job, so no.
        s.cfg.careful_births = true;
        assert!(!s.can_reproduce(id, 4), "no living to raise a child on");
        // Two wheat fields growing: 2 × 2 wheat × 4 harvests in 16 years, plus 4 in hand, covers
        // the reserve and 16 years of eating for parent and child (1 + 2 × 6).
        for t in [6u32, 7] {
            s.tiles[t as usize].owner = id;
            s.tiles[t as usize].kind = Kind::Farm;
            s.tiles[t as usize].crop_planter = id;
            s.npcs[0].owned.push(t);
            s.npcs[0].crops.push(t);
        }
        assert!(s.can_reproduce(id, 4));
        // One field isn't enough.
        s.npcs[0].crops.pop();
        assert!(!s.can_reproduce(id, 4), "one field doesn't feed two for 16 years");
        s.npcs[0].crops.push(7);
        // Someone in the family starved five years ago: not yet.
        s.step = 2_000;
        s.families[0].last_starved = 1_500;
        assert!(!s.can_reproduce(id, 4), "hunger in the family in the last ten years");
        s.step = 2_600;
        assert!(s.can_reproduce(id, 4));
    }

    #[test]
    fn bakers_fetch_stored_meat_and_buy_meat_to_cook() {
        // v1.13: bakers buy meat, and fetch stored meat instead of letting
        // it rot. v1.12 had neither: meat was cooked only by whoever raised it.
        let mut s = empty_world();
        let id = s.spawn(5, Traits::random(&mut Rng::new(62)), None);
        for t in [5u32, 6, 7] {
            s.tiles[t as usize].owner = id;
            s.npcs[0].owned.push(t);
        }
        s.npcs[0].basket = true;
        s.stats.baskets_made = 1;
        s.set_up(6, Kind::Bakery);
        s.npcs[0].coins = 500;
        s.npcs[0].price_belief[FOOD] = 50.0;
        s.npcs[0].price_belief[MEAT] = 10.0;
        s.npcs[0].price_belief[WHEAT] = 30.0;
        // Raw meat in the family's storage is fetched to cook.
        s.ground[7].items.push(Unit::Meat(100_000));
        assert!(s.options(id).contains(&Choice::FetchMeat(7)));
        s.cfg.meat_trade = false;
        assert!(!s.options(id).contains(&Choice::FetchMeat(7)), "v1.12: stored meat sat there");
        s.cfg.meat_trade = true;
        // With none stored, meat for sale is bought when cooking it pays.
        s.ground[7].items.clear();
        let seller = s.spawn(30, Traits::random(&mut Rng::new(63)), None);
        s.listings.push(Listing { seller, good: MEAT as u8, price: 10, expiry: 100_000, repriced_at: 0 });
        assert!(s.options(id).contains(&Choice::BuyMeat));
        s.cfg.meat_trade = false;
        assert!(!s.options(id).contains(&Choice::BuyMeat), "v1.12: nobody bought meat");
    }

    #[test]
    fn landlords_turn_away_a_tenant_with_no_basket_and_no_coins() {
        let mut s = empty_world();
        let t = Traits::random(&mut Rng::new(19));
        let landlord = s.spawn(0, t, None);
        let market = s.market;
        let tenant = s.spawn(market, t, None);
        s.tiles[3].owner = landlord;
        s.npcs[landlord as usize].owned.push(3);
        s.npcs[tenant as usize].price_belief = [50.0; GOODS];
        s.rent_offers.push(LandOffer { tile: 3, owner: landlord, price: 10, min_credit: 0.0, listed_at: 0, repriced_at: 0 });
        assert!(!s.seek_land(tenant), "no basket and no coins: no lease");
        s.npcs[tenant as usize].basket = true;
        s.total_coins = 0;
        assert!(s.seek_land(tenant), "with a basket they can carry harvests to market");
    }

    #[test]
    fn stalled_shed_sites_and_empty_sheds_are_torn_down() {
        let mut s = empty_world();
        let t = Traits::random(&mut Rng::new(23));
        let owner = s.spawn(0, t, None);
        for tile in [0u32, 1, 2] {
            s.tiles[tile as usize].owner = owner;
            s.npcs[owner as usize].owned.push(tile);
        }
        s.npcs[owner as usize].age = s.cfg.adult_age;
        // A site with some wood, untouched for longer than the limit: torn down, the wood lost.
        s.set_up(1, Kind::Shed);
        s.sheds[1].wood = 30;
        s.stats.wood_created = 30; // keep the books balanced for the wood the test put there
        s.step = s.cfg.shed_abandon_steps + 1;
        s.refresh_family_state();
        let owned = s.npcs[owner as usize].owned.clone();
        assert_eq!(s.unneeded_shed(owner, &owned, 0), Some(1));
        s.set_up(1, Kind::Farm);
        assert_eq!(s.stats.wood_lost, 30);
        assert_eq!(s.stats.sheds_torn_down, 1);
        // A built shed holding food stays; once empty, with room on other family land, it goes.
        s.set_up(2, Kind::Shed);
        s.sheds[2].built = true;
        s.sheds[2].units.push(Unit::Food(1_000_000));
        s.stats.food_created = 1;
        s.refresh_family_state();
        assert_eq!(s.unneeded_shed(owner, &owned, 0), None, "in use");
        s.sheds[2].units.clear();
        s.stats.food_lost = 1;
        s.refresh_family_state();
        assert_eq!(s.unneeded_shed(owner, &owned, 0), None, "no room elsewhere beyond the shed's own");
        s.cfg.shed_places = 1; // now the loose spots on the other two tiles are a shed's worth
        s.refresh_family_state();
        assert_eq!(s.unneeded_shed(owner, &owned, 0), Some(2));
        assert_accounts(&s);
    }

    #[test]
    fn a_hired_hand_farms_the_employers_field_and_is_paid_per_food() {
        let mut s = empty_world();
        let t = Traits::random(&mut Rng::new(31));
        let boss = s.spawn(0, t, None);
        let hand = s.spawn(s.market, t, None);
        for tile in [5u32, 6] {
            s.tiles[tile as usize].owner = boss;
            s.npcs[boss as usize].owned.push(tile);
        }
        s.npcs[boss as usize].age = s.cfg.adult_age;
        s.npcs[hand as usize].age = s.cfg.adult_age;
        s.npcs[boss as usize].coins = 1_000;
        s.total_coins = 1_000;
        s.job_offers.push(JobOffer { employer: boss, wage: 7, posted_at: 0, repriced_at: 0 });
        assert!(s.take_job(hand));
        assert!(s.has_job(hand) && s.job_offers.is_empty());
        assert!(s.can_use(hand, 5), "may work the employer's field");
        // Plant and harvest tile 5 as the hired hand.
        s.npcs[hand as usize].pos = 5;
        s.npcs[hand as usize].task = Task::Plant(5);
        // Preparing the field by hand takes `till_steps`, then it's planted.
        for _ in 0..=s.cfg.till_steps {
            s.execute(hand);
        }
        assert_eq!(s.tiles[5].crop_planter, hand);
        assert_eq!(s.tiles[5].kind, Kind::Farm, "hired hands grow food");
        s.step = s.cfg.grow_steps + 1;
        s.npcs[hand as usize].task = Task::Harvest(5);
        s.execute(hand);
        // A loose tile holds one unit: that one is left for the employer and paid. The other the
        // hand carries for the employer (no stealing), unpaid until delivered.
        assert_eq!(s.ground[5].count(WHEAT), 1);
        assert_eq!(s.npcs[hand as usize].count(WHEAT), 1);
        assert_eq!((s.npcs[hand as usize].held, s.npcs[hand as usize].held_for), (1, boss));
        assert_eq!(s.npcs[hand as usize].coins, 7);
        // It isn't theirs to sell, store or put down.
        assert!(!s.options(hand).iter().any(|c| matches!(c, Choice::Sell { .. } | Choice::Store { .. } | Choice::FreeHands)));
        assert_eq!(s.options(hand)[0], Choice::Deliver(6), "to the employer's tile with room");
        s.npcs[hand as usize].task = Task::Deliver(6);
        for _ in 0..5 {
            s.execute(hand);
        }
        assert_eq!(s.ground[6].count(WHEAT), 1, "delivered");
        assert_eq!((s.npcs[hand as usize].held, s.npcs[hand as usize].count(WHEAT)), (0, 0));
        assert_eq!(s.npcs[hand as usize].coins, 14, "paid on delivery");
        assert_eq!(s.npcs[boss as usize].coins, 986);
        assert_accounts(&s);
    }

    #[test]
    fn an_employer_who_cant_pay_loses_the_hand() {
        let mut s = empty_world();
        let t = Traits::random(&mut Rng::new(37));
        let boss = s.spawn(0, t, None);
        let hand = s.spawn(5, t, None);
        s.tiles[5].owner = boss;
        s.npcs[boss as usize].owned.push(5);
        s.npcs[boss as usize].coins = 3;
        s.total_coins = 3;
        s.npcs[hand as usize].employer = boss;
        s.npcs[hand as usize].job_until = 10_000;
        s.npcs[hand as usize].wage = 7;
        s.npcs[hand as usize].basket = true;
        s.stats.baskets_made = 1;
        s.plant(hand, 5);
        s.step = s.cfg.grow_steps + 1;
        s.npcs[hand as usize].task = Task::Harvest(5);
        s.execute(hand);
        assert_eq!(s.npcs[hand as usize].coins, 3, "gets what the employer had");
        assert_eq!(s.npcs[hand as usize].employer, NONE, "and the job ends");
        assert_eq!(s.stats.jobs_unpaid, 1);
        assert_accounts(&s);
    }

    #[test]
    fn relatives_feed_a_hungry_adult() {
        let mut s = empty_world();
        let mut t = Traits::random(&mut Rng::new(41));
        t.family = 1.0;
        t.discipline = 1.0;
        let giver = s.spawn(5, t, None);
        let kin = s.spawn(6, t, Some(giver));
        s.npcs[kin as usize].age = s.cfg.adult_age;
        s.npcs[kin as usize].hunger = 100;
        s.npcs[giver as usize].basket = true;
        s.stats.baskets_made = 1;
        s.npcs[giver as usize].carried = vec![Unit::Food(5_000), Unit::Food(5_000)];
        s.stats.food_created = 2;
        s.refresh_family_state();
        assert!(s.options(giver).contains(&Choice::Feed(kin)));
        s.npcs[giver as usize].task = Task::Feed(kin);
        s.execute(giver);
        assert_eq!(s.npcs[kin as usize].count(FOOD), 1);
        assert_eq!(s.stats.kin_fed, 1);
        s.cfg.family_help = false;
        s.npcs[kin as usize].carried.clear();
        s.stats.food_lost = 1;
        s.refresh_family_state();
        assert!(!s.options(giver).contains(&Choice::Feed(kin)), "switched off");
        assert_accounts(&s);
    }

    #[test]
    fn a_dropped_basket_goes_to_the_nearest_free_tile() {
        let mut s = empty_world();
        s.ground[5].basket = true;
        s.stats.baskets_made = 2;
        s.drop_basket(5);
        assert!(s.ground[5].basket);
        assert_eq!(s.stats.baskets_lost, 0);
        assert_eq!(s.baskets_in_world(), 2, "the second lands next door");
        // Not on the market.
        let m = s.market;
        s.drop_basket(m);
        assert!(!s.ground[m as usize].basket);
        assert_eq!(s.baskets_in_world(), 3);
    }

    #[test]
    fn a_bakery_turns_wheat_into_bread() {
        let mut s = empty_world();
        let id = s.spawn(5, Traits::random(&mut Rng::new(43)), None);
        for t in [5u32, 6] {
            s.tiles[t as usize].owner = id;
            s.npcs[0].owned.push(t);
        }
        s.npcs[0].carried.push(Unit::Wheat(100_000));
        s.stats.wheat_created = 1;
        s.npcs[0].hunger = 100;
        // Hungry with wheat and no bakery: set one up.
        let opts = s.options(id);
        assert!(opts.contains(&Choice::SetUpBakery(5)) || opts.contains(&Choice::SetUpBakery(6)), "{opts:?}");
        s.set_up(5, Kind::Bakery);
        s.npcs[0].task = Task::Bake { at: 5, progress: 0 };
        for _ in 0..s.cfg.bake_steps {
            s.execute(id);
        }
        assert_eq!((food(&s.npcs[0]), s.npcs[0].count(WHEAT)), (1, 0), "one wheat, one bread");
        assert_eq!(s.stats.wheat_baked, 1);
        assert_accounts(&s);
    }

    #[test]
    fn iron_is_dug_at_a_mine_and_a_workshop_makes_hoes_from_iron_and_wood() {
        let mut s = empty_world();
        let id = s.spawn(5, Traits::random(&mut Rng::new(47)), None);
        for t in [5u32, 6, 7] {
            s.tiles[t as usize].owner = id;
            s.npcs[0].owned.push(t);
        }
        s.tiles[5].kind = Kind::Farm;
        s.tiles[6].ore = true;
        s.npcs[0].basket = true;
        s.stats.baskets_made = 1;
        // The v1.11 rule (weighing has its own test): iron worth half a loaf.
        s.cfg.weigh_buildings = false;
        // An iron deposit of theirs, and iron worth digging: they open a mine on it.
        assert!(s.options(id).contains(&Choice::SetUp(6, Kind::Mine)));
        s.set_up(6, Kind::Mine);
        s.npcs[0].pos = 6;
        s.npcs[0].task = Task::Mine { at: 6, progress: 0 };
        for _ in 0..2 * s.cfg.mine_steps {
            s.execute(id);
        }
        assert_eq!(s.npcs[0].count(IRON), 2, "one iron every mine_steps");
        // Into the workshop with two wood; a farmer with no hoe has it make one.
        s.set_up(7, Kind::Workshop);
        s.npcs[0].pos = 7;
        s.put_down(id, 7, IRON, usize::MAX);
        s.workshops[7].wood = 2;
        s.stats.wood_created = 2;
        assert_eq!(s.workshops[7].iron, 2);
        assert!(s.options(id).contains(&Choice::CraftTool(7, HOE as u8)), "{:?}", s.options(id));
        s.npcs[0].task = Task::CraftTool { at: 7, tool: HOE as u8 };
        for _ in 0..s.cfg.tool_craft_steps {
            s.execute(id);
        }
        assert!(s.npcs[0].tools[1], "the maker uses the hoe");
        assert_eq!((s.workshops[7].iron, s.workshops[7].wood), (0, 0));
        assert_accounts(&s);
        // A spare hoe in hand, with one in use, is for sale.
        s.npcs[0].carried.push(Unit::Hoe);
        s.stats.tools_made[1] += 1;
        assert!(s.options(id).iter().any(|c| matches!(c, Choice::Sell { .. })));
        s.list_surplus(id, false, false);
        assert!(s.listings.iter().any(|l| l.good as usize == HOE));
        assert_accounts(&s);
    }

    #[test]
    fn an_axe_and_a_hoe_make_cutting_and_planting_much_quicker() {
        // Steps from arriving at a field until it's planted, with and without a hoe.
        let plant = |hoe: bool| {
            let mut s = empty_world();
            let id = s.spawn(5, Traits::random(&mut Rng::new(53)), None);
            s.tiles[5].owner = id;
            s.npcs[0].owned.push(5);
            s.npcs[0].tools[1] = hoe;
            s.npcs[0].task = Task::Plant(5);
            (1..=100).find(|_| {
                s.execute(id);
                s.tiles[5].crop_planter == id
            })
        };
        let cfg = Config::default();
        assert_eq!(plant(false), Some(cfg.till_steps + 1));
        assert_eq!(plant(true), Some(cfg.till_steps_hoe + 1));
        // Steps to cut down a grown tree, with and without an axe.
        let chop = |axe: bool| {
            let mut s = empty_world();
            let id = s.spawn(5, Traits::random(&mut Rng::new(59)), None);
            s.tiles[5].owner = id;
            s.npcs[0].owned.push(5);
            s.tiles[5].kind = Kind::Arboretum;
            s.plant(id, 5);
            s.step = s.cfg.grow_steps + 1;
            s.npcs[0].tools[0] = axe;
            s.npcs[0].task = Task::Harvest(5);
            (1..=100).find(|_| {
                s.execute(id);
                s.npcs[0].count(WOOD) == 1
            })
        };
        assert_eq!(chop(false), Some(cfg.chop_steps + 1));
        assert_eq!(chop(true), Some(cfg.chop_steps_axe + 1));
    }

    #[test]
    fn salt_is_dug_and_cures_meat_which_keeps_longer_and_is_cooked_when_food_runs_short() {
        let mut s = empty_world();
        let id = s.spawn(5, Traits::random(&mut Rng::new(67)), None);
        for t in [5u32, 6, 7] {
            s.tiles[t as usize].owner = id;
            s.npcs[0].owned.push(t);
        }
        s.npcs[0].basket = true;
        s.stats.baskets_made = 1;
        s.tiles[6].salt = true;
        // The v1.11 rule (weighing has its own test).
        s.cfg.weigh_buildings = false;
        // Holding raw meat with no salt: they'd use salt, so a salt mine is worth opening.
        s.npcs[0].carried.push(Unit::Meat(500));
        s.stats.meat_created = 1;
        assert!(s.options(id).contains(&Choice::SetUp(6, Kind::Mine)), "{:?}", s.options(id));
        s.set_up(6, Kind::Mine);
        s.npcs[0].pos = 6;
        s.npcs[0].task = Task::Mine { at: 6, progress: 0 };
        for _ in 0..s.cfg.mine_steps {
            s.execute(id);
        }
        assert_eq!(s.npcs[0].count(SALT), 1, "a salt mine gives salt");
        // With their food reserve in hand, they cure the meat.
        for _ in 0..s.npcs[0].reserve(&s.cfg) {
            s.npcs[0].carried.push(Unit::Food(100_000));
            s.stats.food_created += 1;
        }
        assert!(s.options(id).contains(&Choice::Cure));
        s.npcs[0].task = Task::Cure { progress: 0 };
        for _ in 0..s.cfg.cure_steps {
            s.execute(id);
        }
        assert_eq!((s.npcs[0].count(MEAT), s.npcs[0].count(SALT), s.npcs[0].count(CURED)), (0, 0, 1));
        let cured = s.npcs[0].carried.iter().find(|u| u.good() == CURED).unwrap().expiry();
        assert_eq!(cured, s.step + s.cfg.cured_rot_steps, "keeps ten times as long as raw meat");
        assert_accounts(&s);
        // At a bakery with food in hand, the cured meat is kept; short of food, it's cooked.
        s.set_up(7, Kind::Bakery);
        s.npcs[0].pos = 7;
        s.npcs[0].task = Task::Bake { at: 7, progress: 0 };
        s.execute(id);
        assert_eq!(s.npcs[0].task, Task::Idle, "nothing to bake: cured meat keeps");
        while s.npcs[0].take(FOOD).is_some() {
            s.stats.food_eaten += 1;
        }
        s.npcs[0].task = Task::Bake { at: 7, progress: 0 };
        for _ in 0..s.cfg.bake_steps {
            s.execute(id);
        }
        assert_eq!((food(&s.npcs[0]), s.stats.cured_cooked), (1, 1));
        assert_accounts(&s);
    }

    #[test]
    fn wheat_rots_more_slowly_in_a_granary() {
        let mut s = empty_world();
        let id = s.spawn(5, Traits::random(&mut Rng::new(71)), None);
        s.tiles[5].owner = id;
        s.npcs[0].owned.push(5);
        s.set_up(5, Kind::Granary);
        // Built from wood like a shed.
        for _ in 0..s.cfg.granary_wood {
            s.npcs[0].carried.push(Unit::Wood);
            s.stats.wood_created += 1;
            s.put_down(id, 5, WOOD, 1);
        }
        assert!(s.sheds[5].built);
        // Wheat with 100 steps left keeps 500 in the granary; wood isn't taken.
        s.npcs[0].carried.push(Unit::Wheat(100));
        s.stats.wheat_created = 1;
        s.put_down(id, 5, WHEAT, 1);
        assert_eq!(s.sheds[5].units, vec![Unit::Wheat(500)]);
        s.npcs[0].carried.push(Unit::Wood);
        s.stats.wood_created += 1;
        s.put_down(id, 5, WOOD, 1);
        assert_eq!(s.sheds[5].count(WOOD), 0, "a granary is for wheat only (the wood goes on the ground)");
        // 200 steps later, taken out: 300 left in the granary is 60 at normal speed.
        s.step = 200;
        assert_eq!(s.pick_up(id, 5, WHEAT), 1);
        let w = s.npcs[0].carried.iter().find(|u| u.good() == WHEAT).unwrap().expiry();
        assert_eq!(w, 260);
        assert_accounts(&s);
    }

    #[test]
    fn baskets_are_sold_and_bought_at_the_market() {
        let mut s = empty_world();
        let t = Traits::random(&mut Rng::new(47));
        let market = s.market;
        let seller = s.spawn(market, t, None);
        let buyer = s.spawn(market, t, None);
        s.npcs[seller as usize].basket = true;
        s.npcs[seller as usize].carried.push(Unit::Basket);
        s.stats.baskets_made = 2;
        s.npcs[buyer as usize].coins = 1_000;
        s.total_coins = 1_000;
        s.npcs[seller as usize].price_belief[BASKET] = 100.0;
        s.npcs[buyer as usize].price_belief[BASKET] = 200.0;
        assert!(s.options(seller).iter().any(|c| matches!(c, Choice::Sell { .. })), "a spare basket is for sale");
        s.list_surplus(seller, false, false);
        assert_eq!(s.listings.iter().filter(|l| l.good as usize == BASKET).count(), 1);
        assert_accounts(&s);
        assert!(s.options(buyer).contains(&Choice::BuyBasket));
        s.try_buy(buyer, BASKET, 1, 0);
        s.npcs[buyer as usize].task = Task::Idle;
        s.decide(buyer);
        assert!(s.npcs[buyer as usize].basket, "the bought basket is put to use");
        assert!(s.npcs[seller as usize].coins > 0);
        assert_accounts(&s);
    }

    #[test]
    fn a_loan_is_repaid_with_interest_and_three_misses_are_a_default() {
        let mut s = empty_world();
        let t = Traits::random(&mut Rng::new(53));
        let lender = s.spawn(0, t, None);
        let a = s.spawn(1, t, None);
        let b = s.spawn(2, t, None);
        s.npcs[lender as usize].coins = 10_000;
        s.total_coins = 10_000;
        s.npcs[lender as usize].price_belief[FOOD] = 10.0;
        assert!(s.wants_to_lend(lender));
        s.loan_offers.push(LoanOffer { lender, amount: 1_000, rate: 0.10, posted_at: 0, repriced_at: 0 });
        assert!(s.borrow(a, 500));
        assert!(!s.borrow(a, 100), "one loan at a time");
        assert_eq!(s.npcs[a as usize].coins, 500);
        assert_eq!(s.loans[0].total_due, 550, "10% interest");
        // Five installments of 110, collected automatically when due.
        for _ in 0..5 {
            s.step = s.loans.first().map(|l| l.next_due).unwrap_or(s.step);
            s.step += 10 - s.step % 10;
            s.npcs[a as usize].coins = s.npcs[a as usize].coins.max(110);
            s.loan_upkeep();
        }
        assert!(s.loans.is_empty());
        assert_eq!(s.stats.loans_repaid, 1);
        assert_eq!(s.stats.repaid_closed, 550);
        // b borrows and never pays: three misses in a row is a default, for the whole family.
        let total = s.coins_in_world();
        s.total_coins = total;
        assert!(s.borrow(b, 300));
        s.npcs[b as usize].coins = 0;
        s.total_coins = s.coins_in_world();
        for _ in 0..3 {
            s.step = s.loans[0].next_due;
            s.step += 10 - s.step % 10;
            s.loan_upkeep();
        }
        assert_eq!(s.stats.loans_defaulted, 1);
        assert!(s.families[s.npcs[b as usize].family as usize].defaulted);
        assert!(!s.can_borrow(b), "never lent to again");
        assert!(s.loans.is_empty());
        assert_eq!(s.coins_in_world(), s.total_coins);
    }

    #[test]
    fn a_default_is_collected_from_the_family_at_market_prices_then_settled() {
        let mut s = empty_world();
        let t = Traits::random(&mut Rng::new(59));
        let lender = s.spawn(0, t, None);
        let parent = s.spawn(1, t, None);
        let kid = s.spawn(2, t, Some(parent));
        s.npcs[parent as usize].children.push(kid);
        s.npcs[lender as usize].coins = 10_000;
        s.npcs[kid as usize].coins = 30;
        s.total_coins = 10_030;
        s.npcs[parent as usize].carried.push(Unit::Food(10_000));
        s.stats.food_created = 1;
        s.stats.last_price[FOOD] = 20;
        s.stats.last_land_price = 100;
        for tile in [10u32, 11, 12] {
            s.tiles[tile as usize].owner = parent;
            s.npcs[parent as usize].owned.push(tile);
        }
        s.loan_offers.push(LoanOffer { lender, amount: 1_000, rate: 0.0, posted_at: 0, repriced_at: 0 });
        assert!(s.borrow(parent, 200));
        s.npcs[parent as usize].coins = 0; // spent it
        s.npcs[lender as usize].coins += 200;
        for _ in 0..3 {
            s.step = s.loans[0].next_due;
            s.step += 10 - s.step % 10;
            s.loan_upkeep();
        }
        // Owed 200: the kid's 30 coins, the parent's bread (20), then two tiles (100 each) = 250.
        assert_eq!(s.stats.loans_defaulted, 1);
        assert_eq!(s.npcs[kid as usize].coins, 0);
        assert_eq!(s.stats.seized_value, 250);
        assert_eq!(s.stats.tiles_seized, 2);
        assert_eq!(s.npcs[parent as usize].owned.len(), 1, "one tile left: the debt is settled");
        assert_eq!(s.listings.iter().filter(|l| l.seller == lender && l.good as usize == FOOD).count(), 1);
        assert!(s.loans.is_empty() && !s.npcs[parent as usize].in_debt);
        assert_eq!(s.coins_in_world(), 10_030, "coins only moved");
    }

    #[test]
    fn loans_are_only_for_land() {
        let mut s = empty_world();
        let t = Traits::random(&mut Rng::new(61));
        let lender = s.spawn(0, t, None);
        let market = s.market;
        let buyer = s.spawn(market, t, None);
        let seller = s.spawn(market, t, None);
        s.npcs[lender as usize].coins = 10_000;
        s.total_coins = 10_000;
        s.loan_offers.push(LoanOffer { lender, amount: 1_000, rate: 0.1, posted_at: 0, repriced_at: 0 });
        s.listings.push(Listing { seller, good: FOOD as u8, price: 5, expiry: 100_000, repriced_at: 0 });
        s.stats.food_created = 1;
        s.npcs[buyer as usize].hunger = 100;
        s.try_buy(buyer, FOOD, 1, 0);
        assert!(s.loans.is_empty(), "no loans for bread");
        assert_eq!(s.npcs[buyer as usize].count(FOOD), 0);
    }

    #[test]
    fn a_store_buys_low_sells_high_and_traders_carry_goods_between_stores() {
        let mut s = empty_world();
        let mut t = Traits::random(&mut Rng::new(67));
        t.greed = 0.5; // spread 30%: buys at 85%, sells at 115% of the owner's estimate
        let a = s.spawn(10, t, None);
        let b = s.spawn(20, t, None);
        let farmer = s.spawn(10, t, None);
        for (owner, tile) in [(a, 10u32), (b, 20u32)] {
            s.tiles[tile as usize].owner = owner;
            s.npcs[owner as usize].owned.push(tile);
            s.set_up(tile, Kind::Store);
            s.npcs[owner as usize].coins = 1_000;
        }
        s.npcs[a as usize].price_belief[WHEAT] = 10.0;
        s.npcs[b as usize].price_belief[WHEAT] = 20.0;
        s.npcs[farmer as usize].price_belief[WHEAT] = 8.0;
        s.npcs[farmer as usize].basket = true;
        s.stats.baskets_made = 1;
        s.npcs[farmer as usize].carried = vec![Unit::Wheat(100_000), Unit::Wheat(100_000)];
        s.stats.wheat_created = 2;
        s.total_coins = 2_000;
        s.store_upkeep();
        assert_eq!(s.store_bid(10, WHEAT), Some(9));
        // The farmer sells to store a (it pays 9, over 90% of the 8 they think wheat is worth).
        s.npcs[farmer as usize].task = Task::SellAtStore { at: 10, wood: false, wheat: true };
        s.execute(farmer);
        assert_eq!(s.npcs[farmer as usize].coins, 9 + 8, "the second sells for less: the store now thinks wheat a little cheaper");
        assert_eq!(s.shop_stock[10].len(), 2);
        // Store a sells at 115% of its (now slightly lower) estimate; store b bids 17: a margin.
        s.step = 10;
        s.store_upkeep();
        let ask = s.store_ask(10, WHEAT).unwrap();
        let bid = s.store_bid(20, WHEAT).unwrap();
        assert!(ask <= 12 && bid == 17, "ask {ask}, bid {bid}");
        assert_eq!((s.best_ask[WHEAT].1, s.best_bid[WHEAT].1), (10, 20));
        // A trader buys at a and sells at b.
        let trader = s.spawn(10, t, None);
        s.npcs[trader as usize].coins = 100;
        s.total_coins += 100;
        s.npcs[trader as usize].basket = true;
        s.stats.baskets_made += 1;
        s.npcs[trader as usize].task = Task::Trade { from: 10, to: 20, good: WHEAT as u8, bought: false };
        for _ in 0..30 {
            s.execute(trader);
        }
        assert_eq!(s.shop_stock[20].len(), 2, "both wheat moved to store b");
        assert!(s.npcs[trader as usize].coins > 100, "and the trader made money");
        assert_accounts(&s);
    }

    #[test]
    fn cap_blocks_births() {
        let cfg = Config { max_population: 20, ..small() };
        let mut s = Sim::new(cfg, 5);
        for _ in 0..8_000 {
            s.step();
            assert!(s.alive.len() <= 20 + 1, "population passed the cap");
        }
    }
}
