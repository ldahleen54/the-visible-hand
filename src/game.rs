//! The Visible Hand (DESIGN.md, Player): what the player controls. Priorities rank the villagers'
//! choices, techs are unlocked once with points, and laws switch an unlocked feature on or off.
//! Points come from real trade (coins at starting prices).

use crate::config::Config;
use crate::sim::Sim;

/// A group of choices on the villagers' decision list (the "Player controlled?" column of the
/// table in DESIGN.md, Decisions). Survival and obligations always come first, wandering last; the player
/// ranks the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Priority {
    Survival,
    Cure,
    Harvest,
    Surplus,
    Build,
    Bake,
    Craft,
    OpenStore,
    Trade,
    TearDown,
    Plant,
    Mine,
    GetLand,
    SeekJob,
    ManageLand,
    Basket,
    Tools,
    StockUp,
    Children,
    Chores,
    Salt,
    Clothes,
    Fallback,
}

pub const PRIORITY_COUNT: usize = 23;
pub const RANKED_COUNT: usize = 21;

/// The default order: the order the decision tree has always pushed its options in.
pub const DEFAULT_ORDER: [Priority; RANKED_COUNT] = [
    Priority::Cure,
    Priority::Harvest,
    Priority::Surplus,
    Priority::Build,
    Priority::Bake,
    Priority::Craft,
    Priority::OpenStore,
    Priority::Trade,
    Priority::TearDown,
    Priority::Plant,
    Priority::Mine,
    Priority::GetLand,
    Priority::SeekJob,
    Priority::ManageLand,
    Priority::Basket,
    Priority::Tools,
    Priority::StockUp,
    Priority::Children,
    Priority::Chores,
    Priority::Salt,
    Priority::Clothes,
];

impl Priority {
    pub fn name(self) -> &'static str {
        match self {
            Priority::Survival => "Eat, feed children, pay debts",
            Priority::Cure => "Cure meat",
            Priority::Harvest => "Harvest",
            Priority::Surplus => "Store or sell surplus",
            Priority::Build => "Put up buildings",
            Priority::Bake => "Bake",
            Priority::Craft => "Craft",
            Priority::OpenStore => "Open a store",
            Priority::Trade => "Trade between stores",
            Priority::TearDown => "Clear unused buildings",
            Priority::Plant => "Plant",
            Priority::Mine => "Mine",
            Priority::GetLand => "Get land",
            Priority::SeekJob => "Look for a job",
            Priority::ManageLand => "Manage land, hire, lend",
            Priority::Basket => "Get a basket",
            Priority::Tools => "Get tools",
            Priority::StockUp => "Stock up on bread",
            Priority::Children => "Have children",
            Priority::Chores => "Chores",
            Priority::Salt => "Get salt",
            Priority::Clothes => "Get clothes",
            Priority::Fallback => "Wander",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Priority::Survival => "always first",
            Priority::Cure => "salt raw meat before it rots",
            Priority::Harvest => "ripe crops and grown trees",
            Priority::Surplus => "spare goods to storage, the family store or the best buyer (a bakery first for spare wheat)",
            Priority::Build => "granaries, workshops, sheds and mines, when they beat farming the tile",
            Priority::Bake => "bread from wheat or meat; fetch or buy what's needed",
            Priority::Craft => "baskets, tools and clothes at the family workshop",
            Priority::OpenStore => "a family with coins turns a tile into a store",
            Priority::Trade => "buy cheap at one store, sell dear at another; take finished baskets to sell",
            Priority::TearDown => "idle workshops, sheds, bakeries, stores and mines go back to farming",
            Priority::Plant => "sow an empty field (buying fertilizer when it pays)",
            Priority::Mine => "dig iron or salt",
            Priority::GetLand => "claim free land, else rent or buy",
            Priority::SeekJob => "people with nothing to farm take a posted job",
            Priority::ManageLand => "offer spare land, post jobs, lend spare coins",
            Priority::Basket => "carry ten things instead of one",
            Priority::Tools => "an axe or hoe they'd use",
            Priority::StockUp => "buy bread before the reserve runs out",
            Priority::Children => "when the family can feed a child",
            Priority::Chores => "carry wood, iron and flax to the workshop, tidy loose things away",
            Priority::Salt => "for curing meat",
            Priority::Clothes => "warm clothes: people without them get hungry faster",
            Priority::Fallback => "always last",
        }
    }

    /// The tech this group needs, if any. Without it the group never comes up.
    pub fn needs(self) -> Option<Tech> {
        match self {
            Priority::Cure | Priority::Salt => Some(Tech::Salt),
            Priority::Mine | Priority::Tools => Some(Tech::Tools),
            Priority::Basket | Priority::Craft => Some(Tech::Baskets),
            Priority::SeekJob => Some(Tech::Jobs),
            Priority::Clothes => Some(Tech::Clothes),
            _ => None,
        }
    }
}

/// A rank for each group (lower comes first), from the player's order.
pub fn ranks(order: &[Priority; RANKED_COUNT]) -> [u8; PRIORITY_COUNT] {
    let mut r = [0u8; PRIORITY_COUNT];
    for (k, &p) in order.iter().enumerate() {
        r[p as usize] = k as u8 + 1;
    }
    r[Priority::Fallback as usize] = u8::MAX;
    r
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tech {
    Baskets,
    Jobs,
    LandSales,
    Sheds,
    Renting,
    Tools,
    Animals,
    Loans,
    Granaries,
    Salt,
    Fiat,
    Clothes,
}

// Family help is no longer a tech or a law: feeding hungry kin is rational
// self-interest, so it's simply how villagers behave (`Config::family_help`, on).
pub const TECH_COUNT: usize = 12;
pub const TECHS: [Tech; TECH_COUNT] = [
    Tech::Baskets,
    Tech::Jobs,
    Tech::LandSales,
    Tech::Sheds,
    Tech::Renting,
    Tech::Tools,
    Tech::Animals,
    Tech::Loans,
    Tech::Clothes,
    Tech::Granaries,
    Tech::Salt,
    Tech::Fiat,
];

impl Tech {
    pub fn name(self) -> &'static str {
        match self {
            Tech::Baskets => "Baskets",
            Tech::Jobs => "Job contracts",
            Tech::LandSales => "Land sales",
            Tech::Sheds => "Sheds",
            Tech::Renting => "Renting",
            Tech::Tools => "Iron and tools",
            Tech::Animals => "Animals",
            Tech::Loans => "Loans",
            Tech::Granaries => "Granaries",
            Tech::Salt => "Salt and curing",
            Tech::Fiat => "Fiat money",
            Tech::Clothes => "Clothes",
        }
    }

    pub fn what(self) -> &'static str {
        match self {
            Tech::Baskets => "workshops weave baskets from wood; a basket carries ten things instead of one",
            Tech::Jobs => "landowners with idle fields hire hands for wages",
            Tech::LandSales => "families sell land they can't use, or when desperate",
            Tech::Sheds => "storage for a hundred things, built from wood",
            Tech::Renting => "landowners lease out land for rent",
            Tech::Tools => "iron mines; axes and hoes make chopping and tilling much faster",
            Tech::Animals => "pastures fed with wheat give meat and fertilizer",
            Tech::Loans => "families with spare coins lend them at interest",
            Tech::Granaries => "wheat stores that slow rot five times",
            Tech::Salt => "salt mines; cured meat keeps ten times longer (needs meat, from Animals)",
            Tech::Fiat => "the town mints 2% more coins a year for the poorest tenth",
            Tech::Clothes => "flax fields; workshops weave clothes, and people who wear them get hungry more slowly",
        }
    }

    /// Points to unlock. Any tech can be bought as soon as it's
    /// affordable (no prerequisites; the order comes from the prices).
    pub fn cost(self) -> u64 {
        match self {
            Tech::Baskets => 10,
            Tech::Jobs | Tech::LandSales => 25,
            Tech::Sheds | Tech::Renting => 50,
            Tech::Tools | Tech::Animals | Tech::Loans | Tech::Clothes => 100,
            Tech::Granaries | Tech::Salt | Tech::Fiat => 200,
        }
    }

    /// A tech that is also a law can be switched off again, such as renting.
    pub fn is_law(self) -> bool {
        matches!(self, Tech::Jobs | Tech::LandSales | Tech::Renting | Tech::Loans | Tech::Fiat)
    }

    /// Text for the law screen.
    pub fn law(self) -> &'static str {
        match self {
            Tech::Jobs => "Landowners may hire",
            Tech::LandSales => "Land may be bought and sold",
            Tech::Renting => "Land may be rented",
            Tech::Loans => "Lending at interest",
            Tech::Fiat => "Mint new coins",
            _ => "",
        }
    }

    fn switch(self, cfg: &mut Config, on: bool) {
        match self {
            Tech::Baskets => cfg.baskets = on,
            Tech::Jobs => cfg.jobs = on,
            Tech::LandSales => cfg.land_sales = on,
            Tech::Sheds => cfg.sheds = on,
            Tech::Renting => cfg.renting = on,
            Tech::Tools => cfg.tools = on,
            Tech::Animals => {
                cfg.animals = on;
                cfg.meat_trade = on;
            }
            Tech::Loans => cfg.loans = on,
            Tech::Granaries => cfg.granaries = on,
            Tech::Salt => cfg.salt = on,
            Tech::Fiat => cfg.fiat = on,
            Tech::Clothes => cfg.clothes = on,
        }
    }
}

/// Real trade (coins at starting prices) that earns one point. It was 100 at
/// first, and points came far too easily.
pub const COINS_PER_POINT: u64 = 10_000;

/// The player's side of the game.
#[derive(Clone, Debug)]
pub struct Game {
    pub unlocked: [bool; TECH_COUNT],
    /// For techs that are laws: switched on. A new law starts on.
    pub law_on: [bool; TECH_COUNT],
    pub spent: u64,
    pub order: [Priority; RANKED_COUNT],
    /// Points added by the viewer's cheat key (`--cheats`), for testing.
    pub bonus: u64,
}

impl Game {
    /// A new game: farming, bread and stores only.
    pub fn new() -> Game {
        Game { unlocked: [false; TECH_COUNT], law_on: [false; TECH_COUNT], spent: 0, order: DEFAULT_ORDER, bonus: 0 }
    }

    /// Everything unlocked for free, laws as the default config has them: for experiments.
    pub fn sandbox() -> Game {
        let cfg = Config::default();
        let mut g = Game::new();
        for t in TECHS {
            g.unlocked[t as usize] = true;
            let mut probe = cfg;
            t.switch(&mut probe, false);
            // On by default if switching it off changed something.
            g.law_on[t as usize] = !same_switches(&probe, &cfg);
        }
        g
    }

    pub fn earned(&self, sim: &Sim) -> u64 {
        sim.stats.real_trade_total / COINS_PER_POINT + self.bonus
    }

    pub fn points(&self, sim: &Sim) -> u64 {
        self.earned(sim).saturating_sub(self.spent)
    }

    pub fn can_unlock(&self, t: Tech, sim: &Sim) -> bool {
        !self.unlocked[t as usize] && self.points(sim) >= t.cost()
    }

    pub fn unlock(&mut self, t: Tech, sim: &Sim) -> bool {
        if !self.can_unlock(t, sim) {
            return false;
        }
        self.spent += t.cost();
        self.unlocked[t as usize] = true;
        self.law_on[t as usize] = true;
        true
    }

    pub fn active(&self, t: Tech) -> bool {
        self.unlocked[t as usize] && (!t.is_law() || self.law_on[t as usize])
    }

    pub fn available(&self, p: Priority) -> bool {
        p.needs().is_none_or(|t| self.active(t))
    }

    /// Puts the player's choices into the town's switches and priority ranks.
    pub fn apply(&self, sim: &mut Sim) {
        self.apply_cfg(&mut sim.cfg);
        sim.rank = ranks(&self.order);
    }

    pub fn apply_cfg(&self, cfg: &mut Config) {
        for t in TECHS {
            t.switch(cfg, self.active(t));
        }
    }
}

impl Default for Game {
    fn default() -> Self {
        Game::new()
    }
}

fn same_switches(a: &Config, b: &Config) -> bool {
    let f = |c: &Config| [c.baskets, c.jobs, c.land_sales, c.sheds, c.renting, c.tools, c.animals, c.meat_trade, c.loans, c.granaries, c.salt, c.fiat, c.clothes];
    f(a) == f(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_order_ranks_every_group_once() {
        let r = ranks(&DEFAULT_ORDER);
        assert_eq!(r[Priority::Survival as usize], 0);
        let mut seen: Vec<u8> = DEFAULT_ORDER.iter().map(|&p| r[p as usize]).collect();
        seen.sort();
        assert_eq!(seen, (1..=RANKED_COUNT as u8).collect::<Vec<_>>());
    }

    #[test]
    fn sandbox_matches_default_switches() {
        let g = Game::sandbox();
        let mut sim = Sim::new(Config { width: 8, height: 8, initial_npcs: 2, ..Config::default() }, 1);
        let before = sim.cfg;
        g.apply(&mut sim);
        assert!(same_switches(&sim.cfg, &before));
        assert!(!g.law_on[Tech::Renting as usize] && !g.law_on[Tech::Fiat as usize]);
    }

    #[test]
    fn unlocking_costs_points_with_no_prerequisites() {
        let mut sim = Sim::new(Config { width: 8, height: 8, initial_npcs: 2, ..Config::default() }, 1);
        let mut g = Game::new();
        assert!(!g.unlock(Tech::Baskets, &sim), "no points yet");
        sim.stats.real_trade_total = 40 * COINS_PER_POINT;
        assert!(!g.unlock(Tech::Tools, &sim), "too expensive");
        assert!(g.unlock(Tech::Baskets, &sim));
        assert_eq!(g.points(&sim), 30);
        assert!(g.unlock(Tech::Jobs, &sim));
        assert_eq!(g.points(&sim), 5);
        sim.stats.real_trade_total = 240 * COINS_PER_POINT;
        assert!(g.unlock(Tech::Fiat, &sim), "no prerequisites: loans aren't needed first");
        g.bonus = 100;
        assert!(g.unlock(Tech::Tools, &sim), "cheat points count like earned ones");
        g.apply(&mut sim);
        assert!(sim.cfg.baskets && sim.cfg.jobs && sim.cfg.fiat && sim.cfg.tools && !sim.cfg.renting);
        g.law_on[Tech::Jobs as usize] = false;
        g.apply(&mut sim);
        assert!(!sim.cfg.jobs);
    }
}
