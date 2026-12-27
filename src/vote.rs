//! Elections (DESIGN.md). Every five years the town votes on the hand.
//! Each adult votes yes or no by how their family fared over the term: richer in coins than five
//! years ago makes yes likelier, a death in the family makes it less likely. Coins are counted at
//! face value, so printing money can buy a re-election while prices eat the town.
//! Lose and the game is over. Nothing here touches the simulation: it only reads it.

use crate::rng::Rng;
use crate::sim::Sim;

/// Years between elections.
pub const TERM_YEARS: u32 = 5;

/// How much of the vote the hand needs: Easy 25%, Medium 40%, Hard 50%.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difficulty {
    Easy,
    Medium,
    Hard,
}

impl Difficulty {
    pub const ALL: [Difficulty; 3] = [Difficulty::Easy, Difficulty::Medium, Difficulty::Hard];

    pub fn name(self) -> &'static str {
        match self {
            Difficulty::Easy => "Easy",
            Difficulty::Medium => "Medium",
            Difficulty::Hard => "Hard",
        }
    }

    /// Share of the votes needed to stay, in percent.
    pub fn needed_pct(self) -> u32 {
        match self {
            Difficulty::Easy => 25,
            Difficulty::Medium => 40,
            Difficulty::Hard => 50,
        }
    }
}

// How a voter decides. Start even, plus a fear of change, so a
// term where nothing happens leans toward keeping the hand; richer or poorer moves
// the chance by 15 points, plus up to 15 more by how much; each death in the family takes 20
// points (two at most count); the town's mood moves everyone up to 10 points either way, so a
// re-election can come down to luck.
const BASE: f32 = 0.5;
const FEAR_OF_CHANGE: f32 = 0.1;
const WEALTH_STEP: f32 = 0.15;
const WEALTH_SCALE: f32 = 0.15;
const PER_DEATH: f32 = 0.2;
const MAX_DEATHS: u32 = 2;
const MOOD: f32 = 0.1;

/// The chance one voter votes yes. `then` and `now` are their family's coins per member at the
/// start of the term and today; `deaths` is how many of their family died during it.
pub fn chance(then: f64, now: f64, deaths: u32, mood: f32) -> f32 {
    let wealth = if now > then {
        // Change relative to the larger of the two, so it lies in [-1, 1].
        let r = ((now - then) / now.max(then)) as f32;
        WEALTH_STEP + WEALTH_SCALE * r
    } else if now < then {
        let r = ((now - then) / now.max(then)) as f32;
        -WEALTH_STEP + WEALTH_SCALE * r
    } else {
        0.0
    };
    let grief = PER_DEATH * deaths.min(MAX_DEATHS) as f32;
    (BASE + FEAR_OF_CHANGE + wealth - grief + mood).clamp(0.03, 0.97)
}

/// Each family's coins per living member, indexed by family. Families split when a parent dies
/// (each child heads a new one and inherits a share), so per member keeps a split from looking
/// like a loss. Children count as members: a new mouth makes a family poorer per head.
fn coins_per_member(sim: &Sim) -> Vec<f64> {
    let n = sim.families.len();
    let mut coins = vec![0u64; n];
    let mut members = vec![0u32; n];
    for &id in &sim.alive {
        let npc = &sim.npcs[id as usize];
        let f = npc.family as usize;
        if f < n {
            coins[f] += npc.coins;
            members[f] += 1;
        }
    }
    coins.iter().zip(&members).map(|(&c, &m)| if m == 0 { 0.0 } else { c as f64 / m as f64 }).collect()
}

/// What the town remembers from the start of a term.
#[derive(Clone, Debug)]
pub struct Term {
    /// The step the term began.
    pub start: u32,
    /// Each person's family when the term began (by NPC id; NONE-like `u32::MAX` if not alive).
    family_then: Vec<u32>,
    /// Each family's coins per member when the term began (by family).
    wealth_then: Vec<f64>,
}

impl Term {
    pub fn begin(sim: &Sim) -> Term {
        let mut family_then = vec![u32::MAX; sim.npcs.len()];
        for &id in &sim.alive {
            family_then[id as usize] = sim.npcs[id as usize].family;
        }
        Term { start: sim.step, family_then, wealth_then: coins_per_member(sim) }
    }

    /// The step of the election that ends this term.
    pub fn election_step(&self, sim: &Sim) -> u32 {
        self.start + TERM_YEARS * sim.cfg.year_steps.max(1)
    }
}

/// One election: the ballots in the order they're counted, and why people voted as they did.
#[derive(Clone, Debug)]
pub struct Election {
    pub step: u32,
    pub needed_pct: u32,
    pub ballots: Vec<bool>,
    /// Voters whose family has more coins per member than five years ago, and fewer.
    pub richer: u32,
    pub poorer: u32,
    /// Voters who lost someone in their family during the term.
    pub bereaved: u32,
    /// The town's mood this time, in points of chance (−10 to +10).
    pub mood: f32,
}

impl Election {
    pub fn yes(&self) -> u32 {
        self.ballots.iter().filter(|&&b| b).count() as u32
    }

    pub fn voters(&self) -> u32 {
        self.ballots.len() as u32
    }

    /// Re-elected: at least the needed share voted yes. A town with nobody left to vote is lost.
    pub fn won(&self) -> bool {
        let n = self.voters();
        n > 0 && self.yes() * 100 >= self.needed_pct * n
    }
}

/// Who votes: everyone but a child still in a living parent's care. Founders start at age 0 but
/// look after themselves, so they vote from the first election.
pub fn votes(sim: &Sim, id: u32) -> bool {
    let n = &sim.npcs[id as usize];
    !sim.is_young(id) || n.parent == crate::sim::NONE || !sim.npcs[n.parent as usize].alive
}

/// Everyone who votes (see `votes`) casts one ballot. Uses its own generator, so elections never change the simulation.
pub fn hold(sim: &Sim, term: &Term, difficulty: Difficulty, rng: &mut Rng) -> Election {
    let now = coins_per_member(sim);
    // Deaths during the term, by the family the person died in.
    let mut deaths = vec![0u32; sim.families.len()];
    for npc in &sim.npcs {
        if let Some((step, _)) = npc.death
            && step > term.start
            && (npc.family as usize) < deaths.len()
        {
            deaths[npc.family as usize] += 1;
        }
    }
    let mood = rng.range(-MOOD, MOOD);
    let mut e = Election {
        step: sim.step,
        needed_pct: difficulty.needed_pct(),
        ballots: Vec::new(),
        richer: 0,
        poorer: 0,
        bereaved: 0,
        mood,
    };
    for &id in &sim.alive {
        if !votes(sim, id) {
            continue;
        }
        let f_now = sim.npcs[id as usize].family;
        // Their family five years ago; today's if they weren't alive then.
        let f_then = term.family_then.get(id as usize).copied().filter(|&f| f != u32::MAX).unwrap_or(f_now);
        let then = term.wealth_then.get(f_then as usize).copied().unwrap_or(0.0);
        let today = now.get(f_now as usize).copied().unwrap_or(0.0);
        let mut lost = deaths.get(f_then as usize).copied().unwrap_or(0);
        if f_now != f_then {
            lost += deaths.get(f_now as usize).copied().unwrap_or(0);
        }
        if today > then {
            e.richer += 1;
        } else if today < then {
            e.poorer += 1;
        }
        if lost > 0 {
            e.bereaved += 1;
        }
        e.ballots.push(rng.chance(chance(then, today, lost, mood)));
    }
    rng.shuffle(&mut e.ballots);
    e
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn richer_helps_and_deaths_hurt() {
        let even = chance(100.0, 100.0, 0, 0.0);
        assert_eq!(even, BASE + FEAR_OF_CHANGE, "nothing changed: fear of change leans yes");
        assert!(even > 0.5);
        assert!(chance(100.0, 110.0, 0, 0.0) > even);
        assert!(chance(100.0, 90.0, 0, 0.0) < even);
        assert!(chance(100.0, 200.0, 0, 0.0) > chance(100.0, 110.0, 0, 0.0), "more richer, likelier");
        assert!(chance(100.0, 100.0, 1, 0.0) < even);
        assert_eq!(chance(100.0, 100.0, 2, 0.0), chance(100.0, 100.0, 5, 0.0), "two deaths at most count");
        assert!(chance(0.0, 0.0, 9, -MOOD) >= 0.03, "never certain");
        assert!(chance(1.0, 1e9, 0, MOOD) <= 0.97, "never certain");
    }

    #[test]
    fn needed_share_decides() {
        let e = |yes: usize, no: usize, pct| Election {
            step: 0,
            needed_pct: pct,
            ballots: [vec![true; yes], vec![false; no]].concat(),
            richer: 0,
            poorer: 0,
            bereaved: 0,
            mood: 0.0,
        };
        assert!(e(1, 3, 25).won() && !e(1, 4, 25).won());
        assert!(e(2, 3, 40).won() && !e(2, 4, 40).won());
        assert!(e(1, 1, 50).won() && !e(1, 2, 50).won());
        assert!(!e(0, 0, 25).won(), "nobody left to vote");
    }

    #[test]
    fn elections_only_read_the_town() {
        let cfg = Config { width: 16, height: 16, initial_npcs: 12, ..Config::default() };
        let mut a = Sim::new(cfg, 5);
        let mut b = Sim::new(cfg, 5);
        let mut rng = Rng::new(1);
        let mut term = Term::begin(&a);
        for _ in 0..3 * TERM_YEARS * cfg.year_steps {
            a.step();
            b.step();
            if a.step == term.election_step(&a) {
                let e = hold(&a, &term, Difficulty::Medium, &mut rng);
                assert_eq!(e.voters() as usize, a.alive.iter().filter(|&&id| votes(&a, id)).count());
                assert!(e.voters() > 0, "founders vote from the first election");
                term = Term::begin(&a);
            }
        }
        assert_eq!(a.alive, b.alive);
        assert_eq!(a.coins_in_world(), b.coins_in_world());
    }
}
