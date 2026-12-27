//! The Visible Hand: a window onto the town, and the player's controls. The simulation doesn't
//! know this exists.
//!
//!   cargo run --release --bin view -- [seed] [--sandbox] [--cheats]
//!
//! 1 the town · 2 priorities · 3 laws · 4 unlocks · 5 the wanted board · 6 charts · 7 items (DESIGN.md)
//! Space pause · N one step (about 4 days) while paused · Up/Down speed · R new game
//! Click a dot to inspect a person (click again to cycle through a crowd), or a tile to inspect it.
//! M the market · Tab next plot of the selected family · F the richest family
//! Left/Right the next or previous quarter of the world · Z the whole world at once
//! --sandbox: everything unlocked from the start, for experiments.
//! --cheats: P adds 100 points, for testing the unlocks without waiting.
//! --easy / --medium / --hard: skip the difficulty choice. Every 5 years the town votes on the
//! player (DESIGN.md); the sandbox has no elections.

use macroquad::prelude::*;
use town_sim::game::{DEFAULT_ORDER, Game, Priority, RANKED_COUNT, TECHS, Tech};
use town_sim::rng::Rng;
use town_sim::vote::{self, Difficulty, Election, Term};
use town_sim::{AXE, BASKET, CURED, Config, FERT, FOOD, GOOD_NAMES, HOE, IRON, Kind, MEAT, NONE, SALT, Sim, Task, Unit, WHEAT, WOOD};

/// Two columns: the town on the left, whatever is selected (and their family tree) on the right.
/// Text size follows the window's height so a column (about 60 lines) fits, and each column is
/// 20 characters' height wide; a tiled window smaller than asked for still shows everything.
fn layout() -> (f32, f32) {
    let font = (screen_height() / 60.0).clamp(10.0, 17.0).floor();
    (font, font * 20.0)
}

#[derive(Clone, Copy, PartialEq)]
enum Selected {
    Npc(u32),
    Tile(u32),
    /// The market menu.
    Market,
}

/// The part of the world on screen, in tiles, and the size of a tile in pixels. The world is shown
/// a quarter at a time (pages 1–4, left to right then top to bottom), or all at once zoomed out,
/// which shows a family's land across all of it.
#[derive(Clone, Copy)]
struct Cam {
    x0: u32,
    y0: u32,
    w: u32,
    h: u32,
    ts: f32,
}

impl Cam {
    fn new(sim: &Sim, page: u32, zoomed: bool, column: f32) -> Cam {
        let (ww, wh) = (sim.cfg.width as u32, sim.cfg.height as u32);
        let (x0, y0, w, h) = if zoomed {
            (0, 0, ww, wh)
        } else {
            let (pw, ph) = (ww.div_ceil(2), wh.div_ceil(2));
            let (x0, y0) = ((page % 2) * pw, (page / 2) * ph);
            (x0, y0, pw.min(ww - x0), ph.min(wh - y0))
        };
        let ts = ((screen_width() - 2.0 * column) / w as f32).min(screen_height() / h as f32).floor().max(2.0);
        Cam { x0, y0, w, h, ts }
    }

    fn shows(&self, sim: &Sim, t: u32) -> bool {
        let (x, y) = sim.xy(t);
        x >= self.x0 && x < self.x0 + self.w && y >= self.y0 && y < self.y0 + self.h
    }
}

/// The page a tile is on.
fn page_of(sim: &Sim, t: u32) -> u32 {
    let (x, y) = sim.xy(t);
    let (pw, ph) = ((sim.cfg.width as u32).div_ceil(2), (sim.cfg.height as u32).div_ceil(2));
    (x / pw) + 2 * (y / ph)
}

fn window_conf() -> Conf {
    Conf {
        window_title: "The Visible Hand".to_owned(),
        window_width: 1600,
        window_height: 1000,
        ..Default::default()
    }
}

/// Splits a panel line into pieces that fit `max` pixels, at spaces. Continuations keep the line's
/// indent plus two spaces, so a wrapped line reads as one item.
fn wrap(text: &str, max: f32, font: f32) -> Vec<String> {
    let width = |s: &str| measure_text(s, None, font as u16, 1.0).width;
    if width(text) <= max {
        return vec![text.to_string()];
    }
    let indent: String = text.chars().take_while(|c| *c == ' ').collect();
    let mut out = Vec::new();
    let mut cur = indent.clone();
    for word in text.trim_start().split(' ') {
        let candidate = if cur.trim().is_empty() { format!("{cur}{word}") } else { format!("{cur} {word}") };
        if width(&candidate) > max && !cur.trim().is_empty() {
            out.push(cur);
            cur = format!("{indent}  {word}");
        } else {
            cur = candidate;
        }
    }
    out.push(cur);
    out
}

fn hsv(h: f32, s: f32, v: f32, a: f32) -> Color {
    let i = (h * 6.0).floor();
    let f = h * 6.0 - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - f * s), v * (1.0 - (1.0 - f) * s));
    let (r, g, b) = match i as i32 % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    Color::new(r, g, b, a)
}

/// Each founding family gets its own colour; descendants and their land share it.
fn family_color(lineage: u32, alpha: f32) -> Color {
    let h = (lineage.wrapping_mul(2_654_435_761) >> 8) as f32 / 16_777_216.0;
    hsv(h, 0.6, 0.95, alpha)
}

fn task_name(t: Task) -> String {
    match t {
        Task::Idle => "idle".into(),
        Task::Harvest(_) => "going to harvest".into(),
        Task::Plant(_) => "going to plant".into(),
        Task::Claim(_) => "going to claim land".into(),
        Task::Sell { .. } => "going to sell".into(),
        Task::Buy { good, waited, .. } => format!("buying {} (waited {waited})", GOOD_NAMES[good as usize]),
        Task::Haul { to, good, .. } => {
            let what = GOOD_NAMES[good as usize];
            if to == NONE { format!("fetching {what}") } else { format!("carrying {what}") }
        }
        Task::Store { .. } => "putting things in storage".into(),
        Task::GetBasket(_) => "getting a basket".into(),
        Task::Craft(_) => "making a basket".into(),
        Task::PayRent(_) => "going to pay rent".into(),
        Task::SeekLand { .. } => "looking for land to rent or buy".into(),
        Task::Offer { sale: true, .. } => "going to sell land".into(),
        Task::Offer { sale: false, .. } => "going to offer land for rent".into(),
        Task::PostJob => "going to post a job".into(),
        Task::SeekJob => "looking for work".into(),
        Task::Bake { .. } => "baking bread".into(),
        Task::Deliver(_) => "delivering the employer's wheat".into(),
        Task::OfferLoan => "going to offer a loan".into(),
        Task::SellAtStore { .. } => "going to sell to a store".into(),
        Task::BuyAtStore { good, .. } => format!("going to buy {} at a store", GOOD_NAMES[good as usize]),
        Task::Trade { good, bought, .. } => {
            format!("trading {}: {}", GOOD_NAMES[good as usize], if bought { "taking it to the buyer" } else { "going to buy" })
        }
        Task::Mine { .. } => "digging at a mine".into(),
        Task::Cure { .. } => "salting meat".into(),
        Task::CraftTool { tool, .. } => format!("making {}", if tool as usize == AXE { "an axe" } else { "a hoe" }),
        Task::CraftClothes(_) => "weaving clothes".into(),
        Task::GetClothes(_) => "going to put on clothes".into(),
        Task::Feed(c) => format!("feeding child #{c}"),
        Task::Wander(_) => "wandering".into(),
    }
}

/// Where a person's dot is drawn. Offset by id so a crowd on one tile shows as several dots.
fn dot(sim: &Sim, id: u32, cam: &Cam) -> (f32, f32, f32) {
    let ts = cam.ts;
    let (x, y) = sim.xy(sim.npcs[id as usize].pos);
    let (x, y) = (x as i64 - cam.x0 as i64, y as i64 - cam.y0 as i64);
    let ox = ((id.wrapping_mul(73) % 9) as f32 / 9.0 - 0.45) * ts * 0.5;
    let oy = ((id.wrapping_mul(151) % 9) as f32 / 9.0 - 0.45) * ts * 0.5;
    let r = if sim.is_young(id) { ts * 0.18 } else { ts * 0.28 };
    (x as f32 * ts + ts / 2.0 + ox, y as f32 * ts + ts / 2.0 + oy, r)
}

fn selected_family(sim: &Sim, selected: Option<Selected>) -> Option<u32> {
    match selected? {
        Selected::Npc(id) => Some(sim.npcs[id as usize].family),
        Selected::Tile(t) => {
            let owner = sim.tiles[t as usize].owner;
            (owner != NONE).then(|| sim.npcs[owner as usize].family)
        }
        Selected::Market => None,
    }
}

/// The surviving family tree around a person: starting from their family's head, it climbs
/// to dead ancestors while the tree stays small enough to show (siblings and cousins appear once
/// it does), then lists everyone alive below, with the dead only where they link the living.
/// Returns (depth, id) in tree order.
fn family_tree(sim: &Sim, id: u32, max_living: usize) -> Vec<(usize, u32)> {
    // Living descendants (self included), stopping the count once it passes `cap`.
    fn living(sim: &Sim, id: u32, cap: usize) -> usize {
        let mut count = usize::from(sim.npcs[id as usize].alive);
        for &c in &sim.npcs[id as usize].children {
            if count > cap {
                break;
            }
            count += living(sim, c, cap - count.min(cap));
        }
        count
    }
    let mut root = sim.families[sim.npcs[id as usize].family as usize].head;
    while sim.npcs[root as usize].parent != NONE {
        let up = sim.npcs[root as usize].parent;
        if living(sim, up, max_living) > max_living {
            break;
        }
        root = up;
    }
    let mut out = Vec::new();
    let mut stack = vec![(0usize, root)];
    while let Some((d, n)) = stack.pop() {
        if living(sim, n, 1) == 0 {
            continue;
        }
        out.push((d, n));
        for &c in sim.npcs[n as usize].children.iter().rev() {
            stack.push((d + 1, c));
        }
    }
    out
}

/// The next plot (in map order) owned by the family, after the one currently selected.
fn next_plot(sim: &Sim, family: u32, current: Option<Selected>) -> Option<u32> {
    let after = match current {
        Some(Selected::Tile(t)) => t + 1,
        _ => 0,
    };
    let n = sim.tiles.len() as u32;
    (0..n).map(|k| (after + k) % n).find(|&t| {
        let owner = sim.tiles[t as usize].owner;
        owner != NONE && sim.npcs[owner as usize].family == family
    })
}

/// Someone to select for a family: its head if alive, otherwise any living member.
fn family_member(sim: &Sim, family: u32) -> Option<u32> {
    let head = sim.families[family as usize].head;
    if head != NONE && sim.npcs[head as usize].alive && sim.npcs[head as usize].family == family {
        return Some(head);
    }
    sim.alive.iter().copied().find(|&i| sim.npcs[i as usize].family == family)
}

fn tile_rect(sim: &Sim, t: u32, cam: &Cam) -> (f32, f32) {
    let (x, y) = sim.xy(t);
    ((x as f32 - cam.x0 as f32) * cam.ts, (y as f32 - cam.y0 as f32) * cam.ts)
}

/// People under the cursor first; if none, the tile. Clicking the same crowd again moves on to
/// the next person in it.
fn click(sim: &Sim, cam: &Cam, mx: f32, my: f32, current: Option<Selected>) -> Option<Selected> {
    let ts = cam.ts;
    if mx >= cam.w as f32 * ts || my >= cam.h as f32 * ts {
        return current;
    }
    let mut hits: Vec<(f32, u32)> = sim
        .alive
        .iter()
        .filter(|&&id| cam.shows(sim, sim.npcs[id as usize].pos))
        .filter_map(|&id| {
            let (cx, cy, r) = dot(sim, id, cam);
            let d = ((cx - mx).powi(2) + (cy - my).powi(2)).sqrt();
            (d <= r + 3.0).then_some((d, id))
        })
        .collect();
    hits.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    if hits.is_empty() {
        return Some(Selected::Tile(sim.idx(cam.x0 + (mx / ts) as u32, cam.y0 + (my / ts) as u32)));
    }
    if let Some(Selected::Npc(cur)) = current {
        if let Some(k) = hits.iter().position(|&(_, id)| id == cur) {
            return Some(Selected::Npc(hits[(k + 1) % hits.len()].1));
        }
    }
    Some(Selected::Npc(hits[0].1))
}

// ---- the player's screens (The Visible Hand) ----

/// A clickable box; true on the frame it's clicked.
fn button(x: f32, y: f32, w: f32, h: f32, label: &str, enabled: bool, font: f32) -> bool {
    let (mx, my) = mouse_position();
    let hover = enabled && mx >= x && mx < x + w && my >= y && my < y + h;
    let fill = if !enabled {
        Color::from_rgba(40, 44, 40, 255)
    } else if hover {
        Color::from_rgba(90, 110, 80, 255)
    } else {
        Color::from_rgba(60, 74, 56, 255)
    };
    draw_rectangle(x, y, w, h, fill);
    let tw = measure_text(label, None, font as u16, 1.0).width;
    draw_text(label, x + (w - tw) / 2.0, y + h * 0.5 + font * 0.32, font, if enabled { WHITE } else { DARKGRAY });
    hover && is_mouse_button_pressed(MouseButton::Left)
}

/// Where a screen's content starts below the top bar, in lines of text.
const CONTENT_TOP: f32 = 5.4;

/// The top of every screen but the town's, in two rows: the tabs and points, then the next
/// election (it should be hard to miss), the date and the speed.
fn top_bar(sim: &Sim, game: &Game, screen: usize, speed: f32, paused: bool, next_vote: &str, font: f32) {
    let h = font * 2.2;
    let strip = font * 1.4;
    draw_rectangle(0.0, 0.0, screen_width(), h, Color::from_rgba(30, 36, 30, 255));
    draw_rectangle(0.0, h, screen_width(), strip, Color::from_rgba(24, 28, 24, 255));
    let mut x = 12.0;
    for (k, name) in ["1 Town", "2 Priorities", "3 Laws", "4 Unlocks", "5 Wanted", "6 Charts", "7 Items"].into_iter().enumerate() {
        let w = measure_text(name, None, font as u16, 1.0).width + 20.0;
        if k + 1 == screen {
            draw_rectangle(x, 4.0, w, h - 8.0, Color::from_rgba(90, 110, 80, 255));
        }
        draw_text(name, x + 10.0, h * 0.5 + font * 0.32, font, WHITE);
        x += w + 6.0;
    }
    let points = format!("Points {}", game.points(sim));
    let w = measure_text(&points, None, font as u16, 1.0).width;
    draw_text(&points, screen_width() - w - 12.0, h * 0.5 + font * 0.32, font, YELLOW);
    let row = h + strip * 0.5 + font * 0.32;
    draw_text(next_vote, 22.0, row, font, ORANGE);
    let right = format!("{}   speed {} a second{}", sim.date_at(sim.step), sim.span(speed as u32), if paused { " (PAUSED)" } else { "" });
    let w = measure_text(&right, None, font as u16, 1.0).width;
    draw_text(&right, screen_width() - w - 12.0, row, font, GRAY);
}

/// Text at (x, y), wrapped to `max` pixels; returns the y below it.
fn para(text: &str, x: f32, mut y: f32, max: f32, font: f32, color: Color) -> f32 {
    for part in wrap(text, max, font) {
        draw_text(&part, x, y, font, color);
        y += font * 1.25;
    }
    y
}

/// One chart: a title, a value per finished year, and how to print a value.
struct Series {
    title: &'static str,
    values: Vec<f64>,
    fmt: fn(f64) -> String,
    /// A faint reference line, e.g. 1.0 on the price index.
    guide: Option<f64>,
}

fn num(v: f64) -> String {
    if v >= 1e6 {
        format!("{:.1}M", v / 1e6)
    } else if v >= 1e4 {
        format!("{:.0}k", v / 1e3)
    } else {
        format!("{v:.0}")
    }
}

fn ratio(v: f64) -> String {
    format!("{v:.2}")
}

/// Charts: how the town changes year by year, one small chart per measure.
fn charts_screen(sim: &Sim, font: f32) {
    let x = 24.0;
    let max = screen_width() - 48.0;
    let mut y = font * CONTENT_TOP;
    draw_text("Charts", x, y, (font * 1.5).round(), WHITE);
    y += font * 1.6;
    y = para(
        "One point per finished year. Hover over a chart to read any year. Real trade values each year's goods at the price they first sold for, so it isn't fooled by prices rising or falling.",
        x,
        y,
        max,
        font,
        LIGHTGRAY,
    );
    let years = &sim.years;
    if years.len() < 2 {
        para("The charts start once two years have finished.", x, y + font, max, font, GRAY);
        return;
    }
    let col = |f: fn(&town_sim::sim::YearRecord) -> f64| years.iter().map(f).collect::<Vec<f64>>();
    let starved = (0..years.len())
        .map(|k| years[k].starved.saturating_sub(if k == 0 { 0 } else { years[k - 1].starved }) as f64)
        .collect();
    let series = [
        Series { title: "Population", values: col(|r| r.population as f64), fmt: num, guide: None },
        Series { title: "Starved that year", values: starved, fmt: num, guide: None },
        Series { title: "Trade (coins)", values: col(|r| r.trade as f64), fmt: num, guide: None },
        Series { title: "Real trade (starting prices)", values: col(|r| r.real_trade as f64), fmt: num, guide: None },
        Series {
            title: "Price index (starting prices = 1)",
            values: col(|r| r.price_index_ppm as f64 / 1e6),
            fmt: ratio,
            guide: Some(1.0),
        },
        Series { title: "Stores open", values: col(|r| r.stores as f64), fmt: num, guide: None },
    ];
    let top = y + font * 0.5;
    let gap = font * 2.0;
    let cw = (max - gap) / 2.0;
    let ch = (screen_height() - top - font) / 3.0;
    for (k, s) in series.iter().enumerate() {
        chart(s, x + (k % 2) as f32 * (cw + gap), top + (k / 2) as f32 * ch, cw, ch - font, font);
    }
}

fn chart(s: &Series, x: f32, y: f32, w: f32, h: f32, font: f32) {
    let n = s.values.len();
    let hi = s.values.iter().copied().fold(s.guide.unwrap_or(0.0), f64::max).max(1e-9);
    let small = (font * 0.85).round();
    let label_w = measure_text(&(s.fmt)(hi), None, small as u16, 1.0).width + 8.0;
    let (px, py) = (x + label_w, y + font * 1.8);
    let (pw, ph) = (w - label_w, h - font * 1.8 - small * 1.6);
    if pw < 20.0 || ph < 20.0 {
        return;
    }
    let (mx, my) = mouse_position();
    let hover = (mx >= px && mx <= px + pw && my >= py - 4.0 && my <= py + ph + 4.0)
        .then(|| (((mx - px) / pw * (n - 1) as f32).round() as usize).min(n - 1));
    let at = |i: usize| (px + pw * i as f32 / (n - 1) as f32, py + ph - (s.values[i] / hi) as f32 * ph);

    // Title on the left; the hovered year's value (or the latest) on the right.
    draw_text(s.title, x, y + font, font, WHITE);
    let k = hover.unwrap_or(n - 1);
    let value = format!("Year {}: {}", k + 1, (s.fmt)(s.values[k]));
    let vw = measure_text(&value, None, font as u16, 1.0).width;
    draw_text(&value, x + w - vw, y + font, font, if hover.is_some() { YELLOW } else { LIGHTGRAY });

    // Recessive grid: top and middle lines, a firmer baseline at zero.
    let grid = Color::from_rgba(52, 60, 52, 255);
    draw_line(px, py, px + pw, py, 1.0, grid);
    draw_line(px, py + ph / 2.0, px + pw, py + ph / 2.0, 1.0, grid);
    draw_line(px, py + ph, px + pw, py + ph, 1.0, GRAY);
    draw_text(&(s.fmt)(hi), x, py + small * 0.35, small, GRAY);
    draw_text(&(s.fmt)(hi / 2.0), x, py + ph / 2.0 + small * 0.35, small, GRAY);
    draw_text("0", x, py + ph + small * 0.35, small, GRAY);
    draw_text("Year 1", px, py + ph + small * 1.4, small, GRAY);
    let last = format!("Year {n}");
    let lw = measure_text(&last, None, small as u16, 1.0).width;
    draw_text(&last, px + pw - lw, py + ph + small * 1.4, small, GRAY);
    if let Some(g) = s.guide {
        let gy = py + ph - (g / hi) as f32 * ph;
        draw_line(px, gy, px + pw, gy, 1.0, Color::from_rgba(150, 150, 110, 255));
    }

    let line = Color::from_rgba(110, 185, 235, 255);
    for i in 1..n {
        let (a, b) = (at(i - 1), at(i));
        draw_line(a.0, a.1, b.0, b.1, 2.0, line);
    }
    if let Some(i) = hover {
        let (hx, hy) = at(i);
        draw_line(hx, py, hx, py + ph, 1.0, GRAY);
        draw_circle(hx, hy, 4.0, line);
    }
}

/// Items: type an item's name (or click it) to chart how much of it the whole
/// town has, and what it sold for, year by year.
fn items_screen(sim: &Sim, query: &mut String, font: f32) {
    use town_sim::sim::{GOODS, GOOD_NAMES};
    while let Some(c) = get_char_pressed() {
        if (c.is_ascii_alphabetic() || c == ' ') && query.len() < 20 {
            query.push(c.to_ascii_lowercase());
        }
    }
    if is_key_pressed(KeyCode::Backspace) {
        query.pop();
    }
    let x = 24.0;
    let max = screen_width() - 48.0;
    let mut y = font * CONTENT_TOP;
    draw_text("Items", x, y, (font * 1.5).round(), WHITE);
    y += font * 1.6;
    y = para("Type an item's name, or click one. Supply counts every one in the town at the end of each year: carried, stored, on shelves, in workshops, and baskets and tools in use.", x, y, max, font, GRAY);
    y += font * 0.4;
    // "food" is what villagers eat: bread.
    let q = query.trim();
    let wanted = if q == "food" { "bread" } else { q };
    let found = (!wanted.is_empty())
        .then(|| (0..GOODS).find(|&g| GOOD_NAMES[g].starts_with(wanted)).or_else(|| (0..GOODS).find(|&g| GOOD_NAMES[g].contains(wanted))))
        .flatten();
    let shown = format!("Item: {}_", query);
    draw_text(&shown, x, y + font, font, YELLOW);
    let note = match found {
        Some(g) if GOOD_NAMES[g] != q => format!("showing {}", GOOD_NAMES[g]),
        Some(_) => String::new(),
        None if q.is_empty() => "type a name, Backspace to erase".to_string(),
        None => "no item by that name".to_string(),
    };
    let sw = measure_text(&shown, None, font as u16, 1.0).width;
    draw_text(&note, x + sw + font, y + font, font, GRAY);
    y += font * 1.8;
    // Every item as a button.
    let small = (font * 0.9).round();
    let mut bx = x;
    for g in 0..GOODS {
        let w = measure_text(GOOD_NAMES[g], None, small as u16, 1.0).width + 18.0;
        if bx + w > x + max {
            bx = x;
            y += font * 1.7;
        }
        if button(bx, y, w, font * 1.4, GOOD_NAMES[g], found != Some(g), small) {
            *query = GOOD_NAMES[g].to_string();
        }
        bx += w + 6.0;
    }
    y += font * 2.0;
    let years = &sim.years;
    let Some(g) = found else { return };
    if years.len() < 2 {
        para("The charts start once two years have finished.", x, y + font, max, font, GRAY);
        return;
    }
    let supply: Vec<f64> = years.iter().map(|r| r.supply[g] as f64).collect();
    // A year with no sales repeats the last price it sold for (0 until it first sells).
    let mut last = 0.0;
    let price: Vec<f64> = years
        .iter()
        .map(|r| {
            if r.price_ppm[g] > 0 {
                last = r.price_ppm[g] as f64 / 1e6;
            }
            last
        })
        .collect();
    let sold_years = years.iter().filter(|r| r.price_ppm[g] > 0).count();
    let titles: [&'static str; 2] = ["Supply (whole town)", "Average price (coins)"];
    let series = [
        Series { title: titles[0], values: supply, fmt: num, guide: None },
        Series { title: titles[1], values: price, fmt: ratio, guide: None },
    ];
    let ch = ((screen_height() - y - font * 2.0) / 2.0).max(font * 6.0);
    for (k, s) in series.iter().enumerate() {
        chart(s, x, y + k as f32 * ch, max, ch - font, font);
    }
    let foot = if sold_years == 0 {
        format!("No {} has been sold yet.", GOOD_NAMES[g])
    } else {
        format!("{} sold in {sold_years} of {} years; a year with no sales repeats the last price.", GOOD_NAMES[g], years.len())
    };
    draw_text(&foot, x, y + 2.0 * ch, small, GRAY);
}

/// Priorities: the player ranks what villagers do, in order. No weights. Rows can be
/// dragged to a new place, or nudged with the up and down buttons.
fn priority_screen(game: &mut Game, drag: &mut Option<usize>, font: f32) -> bool {
    let x = 24.0;
    let max = screen_width() - 48.0;
    let mut y = font * CONTENT_TOP;
    draw_text("Priorities", x, y, (font * 1.5).round(), WHITE);
    y += font * 1.6;
    y = para(
        "When villagers are free, they go down this list and do the first thing they can. Drag a row to move it. Disciplined villagers stick to the order; careless ones sometimes skip ahead. Eating, feeding their children and paying what they owe always come first, so the order can't starve them for a silly reason.",
        x,
        y,
        max,
        font,
        GRAY,
    );
    y += font * 0.6;
    let row = font * 1.75;
    let mut changed = false;
    let fixed = |y: f32, text: &str| draw_text(text, x + row * 2.0 + 16.0, y + row * 0.5 + font * 0.32, font, DARKGRAY);
    fixed(y, &format!("Always first:  {} (and buying food when hungry)", Priority::Survival.name()));
    y += row;
    // Dragging: press on a row (anywhere but its buttons), move the mouse, and the row follows,
    // pushing the others along. Released, it stays where it is.
    let bw = row * 0.95;
    let list_top = y;
    let (mx, my) = mouse_position();
    let row_at = |my: f32| (((my - list_top) / row).floor().max(0.0) as usize).min(RANKED_COUNT - 1);
    let in_list = mx >= x + bw * 2.0 + 8.0 && mx <= x + max && my >= list_top && my < list_top + row * RANKED_COUNT as f32;
    if drag.is_none() && in_list && is_mouse_button_pressed(MouseButton::Left) {
        *drag = Some(row_at(my));
    }
    if let Some(from) = *drag {
        if !is_mouse_button_down(MouseButton::Left) {
            *drag = None;
        } else {
            let to = row_at(my);
            if to != from {
                let p = game.order[from];
                let mut v: Vec<Priority> = game.order.to_vec();
                v.remove(from);
                v.insert(to, p);
                game.order.copy_from_slice(&v);
                *drag = Some(to);
                changed = true;
            }
        }
    }
    let mut swap: Option<(usize, usize)> = None;
    for k in 0..RANKED_COUNT {
        let p = game.order[k];
        if *drag == Some(k) {
            draw_rectangle(x - 6.0, y, max + 12.0, row, Color::from_rgba(70, 90, 60, 255));
        } else if k % 2 == 0 {
            draw_rectangle(x - 6.0, y, max + 12.0, row, Color::from_rgba(26, 31, 26, 255));
        }
        if button(x, y + 2.0, bw, row - 4.0, "up", k > 0, (font * 0.8).round()) {
            swap = Some((k, k - 1));
        }
        if button(x + bw + 4.0, y + 2.0, bw, row - 4.0, "down", k + 1 < RANKED_COUNT, (font * 0.8).round()) {
            swap = Some((k, k + 1));
        }
        let tx = x + row * 2.0 + 16.0;
        let ty = y + row * 0.5 + font * 0.32;
        let on = game.available(p);
        let label = format!("{:>2}. {}", k + 1, p.name());
        draw_text(&label, tx, ty, font, if on { WHITE } else { DARKGRAY });
        let lw = measure_text("00. Manage land, hire, lend  ", None, font as u16, 1.0).width;
        let note = match p.needs().filter(|_| !on) {
            Some(t) if game.unlocked[t as usize] => format!("{}  (off: the {} law)", p.detail(), t.name()),
            Some(t) => format!("{}  (needs {})", p.detail(), t.name()),
            None => p.detail().to_string(),
        };
        let note = wrap(&note, max - lw - row * 2.0 - 16.0, (font * 0.85).round()).into_iter().next().unwrap_or_default();
        draw_text(&note, tx + lw, ty, ((font * 0.85).round()).round(), if on { GRAY } else { DARKGRAY });
        y += row;
    }
    fixed(y, &format!("Always last:  {}", Priority::Fallback.name()));
    y += row * 1.4;
    if let Some((a, b)) = swap {
        game.order.swap(a, b);
        changed = true;
    }
    let w = measure_text("Reset to the default order", None, font as u16, 1.0).width + 24.0;
    if button(x, y, w, row, "Reset to the default order", game.order != DEFAULT_ORDER, font) {
        game.order = DEFAULT_ORDER;
        changed = true;
    }
    changed
}

/// Laws: switches for features already unlocked. Nothing locked is shown.
fn law_screen(game: &mut Game, font: f32) -> bool {
    let x = 24.0;
    let max = screen_width() - 48.0;
    let mut y = font * CONTENT_TOP;
    draw_text("Laws", x, y, (font * 1.5).round(), WHITE);
    y += font * 1.6;
    y = para("Switch a law on or off at any time. Villagers stop starting what a law forbids; deals already made run their course.", x, y, max, font, GRAY);
    y += font * 0.6;
    let laws: Vec<Tech> = TECHS.into_iter().filter(|&t| t.is_law() && game.unlocked[t as usize]).collect();
    if laws.is_empty() {
        para("No laws yet. Some unlocks come with a law (4 Unlocks).", x, y + font, max, font, DARKGRAY);
        return false;
    }
    let row = font * 2.0;
    let mut changed = false;
    for t in laws {
        let on = game.law_on[t as usize];
        let bw = font * 4.0;
        if button(x, y + 2.0, bw, row - 4.0, if on { "ON" } else { "OFF" }, true, font) {
            game.law_on[t as usize] = !on;
            changed = true;
        }
        let ty = y + row * 0.5 + font * 0.32;
        draw_text(t.law(), x + bw + 16.0, ty, font, if on { WHITE } else { GRAY });
        let lw = measure_text("Land may be bought and sold    ", None, font as u16, 1.0).width;
        draw_text(t.what(), x + bw + 16.0 + lw, ty, ((font * 0.85).round()).round(), GRAY);
        y += row;
    }
    changed
}

/// Unlocks: techs bought once, for good, with points from trade.
fn unlock_screen(game: &mut Game, sim: &Sim, font: f32) -> bool {
    let x = 24.0;
    let max = screen_width() - 48.0;
    let mut y = font * CONTENT_TOP;
    draw_text("Unlocks", x, y, (font * 1.5).round(), WHITE);
    y += font * 1.6;
    y = para(
        &format!(
            "Points: {} to spend ({} earned, {} spent). Every {} coins of trade between villagers, counted at starting prices, earns a point when the year ends. Buy any unlock you can afford, in any order. Farming, bread and stores come free.",
            game.points(sim),
            game.earned(sim),
            game.spent,
            town_sim::game::COINS_PER_POINT
        ),
        x,
        y,
        max,
        font,
        GRAY,
    );
    y += font * 0.6;
    let row = font * 2.0;
    let mut changed = false;
    for t in TECHS {
        let unlocked = game.unlocked[t as usize];
        let bw = font * 7.0;
        let label = if unlocked { "Unlocked".to_string() } else { format!("{} points", t.cost()) };
        if button(x, y + 2.0, bw, row - 4.0, &label, game.can_unlock(t, sim), font) {
            changed = game.unlock(t, sim);
        }
        let ty = y + row * 0.5 + font * 0.32;
        let name = if t.is_law() { format!("{} (+ law)", t.name()) } else { t.name().to_string() };
        let ready = game.can_unlock(t, sim);
        draw_text(&name, x + bw + 16.0, ty, font, if unlocked { GREEN } else if ready { WHITE } else { GRAY });
        let lw = measure_text("Salt and curing (+ law)   ", None, font as u16, 1.0).width;
        let what = wrap(t.what(), max - bw - lw - 16.0, (font * 0.85).round()).into_iter().next().unwrap_or_default();
        draw_text(&what, x + bw + 16.0 + lw, ty, ((font * 0.85).round()).round(), GRAY);
        y += row;
    }
    changed
}

/// The wanted board: what villagers looked for and found nobody selling, beside what the
/// stores have. Goods of locked techs aren't shown.
fn wanted_screen(game: &Game, sim: &Sim, font: f32) {
    let x = 24.0;
    let max = screen_width() - 48.0;
    let mut y = font * CONTENT_TOP;
    draw_text("Wanted", x, y, (font * 1.5).round(), WHITE);
    y += font * 1.6;
    y = para(
        "When villagers want to buy something and no store sells it, they post what they'd pay here. A family that sees enough demand may open a store to meet it.",
        x,
        y,
        max,
        font,
        GRAY,
    );
    y += font * 0.8;
    let st = &sim.stats;
    let cols = [0.0, 8.0, 17.0, 26.0, 42.0].map(|c| x + c * font);
    let heads = ["Good", "Last year", "This year", "Best offer", "In stores"];
    for (k, h) in heads.into_iter().enumerate() {
        draw_text(h, cols[k], y, font, GRAY);
    }
    y += font * 1.6;
    let needs = |good: usize| match good {
        BASKET => Some(Tech::Baskets),
        IRON | AXE | HOE => Some(Tech::Tools),
        FERT | MEAT => Some(Tech::Animals),
        SALT | CURED => Some(Tech::Salt),
        _ => None,
    };
    for good in [FOOD, WHEAT, WOOD, BASKET, IRON, AXE, HOE, FERT, MEAT, SALT, CURED] {
        if needs(good).is_some_and(|t| !game.unlocked[t as usize]) {
            continue;
        }
        let (offer, at) = sim.wanted[good];
        let posted = st.wanted_last_year[good] + st.wanted_this_year[good] > 0;
        let shelves: usize = sim.stores.iter().map(|&t| sim.shop_stock[t as usize].iter().filter(|u| u.good() == good).count()).sum();
        let (ask, from) = sim.best_ask[good];
        let color = if posted && from == NONE { ORANGE } else { WHITE };
        draw_text(GOOD_NAMES[good], cols[0], y, font, color);
        draw_text(&st.wanted_last_year[good].to_string(), cols[1], y, font, color);
        draw_text(&st.wanted_this_year[good].to_string(), cols[2], y, font, color);
        let best = if offer > 0 { format!("{offer} coins, {} ago", sim.span(sim.step.saturating_sub(at))) } else { "-".to_string() };
        draw_text(&best, cols[3], y, font, color);
        let stock = if from != NONE { format!("{shelves}, cheapest {ask} coins") } else if shelves > 0 { format!("{shelves}, not for sale") } else { "none".to_string() };
        draw_text(&stock, cols[4], y, font, color);
        y += font * 1.4;
    }
    y += font;
    let open = sim.stores.len();
    para(
        &format!(
            "{} {} open. Orange: wanted, and no store sells it.",
            open,
            if open == 1 { "store" } else { "stores" }
        ),
        x,
        y,
        max,
        font,
        GRAY,
    );
}

/// How long the votes take to come in, in seconds (gradual, not an instant screen).
const COUNT_SECONDS: f64 = 10.0;

/// Ballots counted so far, `elapsed` seconds into the count: quick at first, slowing toward the end.
fn counted(e: &Election, elapsed: f64) -> u32 {
    let x = (elapsed / COUNT_SECONDS).clamp(0.0, 1.0);
    (e.voters() as f64 * (1.0 - (1.0 - x) * (1.0 - x))).round() as u32
}

/// The choice of difficulty before a new game. Keys 1–3 or a click.
fn difficulty_screen(font: f32) -> Option<Difficulty> {
    clear_background(Color::from_rgba(18, 22, 18, 255));
    let max = (screen_width() - 80.0).min(font * 40.0);
    let x = (screen_width() - max) / 2.0;
    let mut y = screen_height() * 0.2;
    draw_text("The Visible Hand", x, y, (font * 2.5).round(), WHITE);
    y += font * 2.5;
    y = para(
        &format!(
            "Every {} years the town votes on you. People vote yes when their family has more coins \
             than at the last election, and no when someone in their family has died. Fall short and \
             the game is over.",
            vote::TERM_YEARS
        ),
        x,
        y,
        max,
        font,
        GRAY,
    );
    y += font * 1.5;
    draw_text("Choose a difficulty:", x, y, font, WHITE);
    y += font;
    let mut chosen = None;
    for (k, d) in Difficulty::ALL.into_iter().enumerate() {
        let label = format!("{}  {}: you need {}% of the votes", k + 1, d.name(), d.needed_pct());
        if button(x, y, max, font * 2.2, &label, true, font) {
            chosen = Some(d);
        }
        y += font * 2.8;
    }
    for (k, key) in [KeyCode::Key1, KeyCode::Key2, KeyCode::Key3].into_iter().enumerate() {
        if is_key_pressed(key) {
            chosen = Some(Difficulty::ALL[k]);
        }
    }
    chosen
}

/// The election takes over the whole window while the votes come in: two bars, yes and no,
/// growing as ballots are counted, with a line where yes has to reach.
/// Returns true when the player carries on after winning.
fn election_screen(sim: &Sim, e: &Election, elapsed: f64, difficulty: Difficulty, terms: u32, font: f32) -> bool {
    clear_background(Color::from_rgba(14, 16, 24, 255));
    let n = e.voters();
    let shown = counted(e, elapsed);
    let done = shown >= n;
    let yes = e.ballots[..shown as usize].iter().filter(|&&b| b).count() as u32;
    let no = shown - yes;
    let need = (n * e.needed_pct).div_ceil(100);
    let pct = |k: u32| if n == 0 { 0.0 } else { k as f64 * 100.0 / n as f64 };

    let cx = screen_width() / 2.0;
    let title = format!("ELECTION   {}", sim.date_at(e.step));
    let big = (font * 2.5).round();
    let tw = measure_text(&title, None, big as u16, 1.0).width;
    draw_text(&title, cx - tw / 2.0, font * 3.5, big, YELLOW);
    let sub = format!("{}: you need {}% of the votes ({} of {}). Terms served: {}", difficulty.name(), e.needed_pct, need, n, terms);
    let sw = measure_text(&sub, None, font as u16, 1.0).width;
    draw_text(&sub, cx - sw / 2.0, font * 5.2, font, GRAY);

    // The bars share one scale: every voter, so a full bar is a unanimous vote.
    let top = font * 7.5;
    let height = screen_height() * 0.5;
    let base = top + height;
    let bar_w = (screen_width() * 0.12).max(font * 6.0);
    let gap = bar_w * 0.8;
    let scale = |k: u32| if n == 0 { 0.0 } else { height * k as f32 / n as f32 };
    for (k, (label, count, color)) in
        [("YES", yes, Color::from_rgba(80, 190, 110, 255)), ("NO", no, Color::from_rgba(210, 80, 70, 255))].into_iter().enumerate()
    {
        let x = cx - gap / 2.0 - bar_w + k as f32 * (bar_w + gap);
        draw_rectangle_lines(x, top, bar_w, height, 2.0, Color::from_rgba(60, 64, 80, 255));
        let h = scale(count);
        draw_rectangle(x, base - h, bar_w, h, color);
        let figure = format!("{count}  ({:.0}%)", pct(count));
        let fw = measure_text(&figure, None, font as u16, 1.0).width;
        draw_text(&figure, x + (bar_w - fw) / 2.0, base - h - font * 0.5, font, WHITE);
        let lw = measure_text(label, None, (font * 1.5) as u16, 1.0).width;
        draw_text(label, x + (bar_w - lw) / 2.0, base + font * 1.6, (font * 1.5).round(), WHITE);
    }
    // Where yes has to reach, across both bars.
    let line_y = base - scale(need);
    let left = cx - gap / 2.0 - bar_w - font;
    let right = cx + gap / 2.0 + bar_w + font;
    draw_line(left, line_y, right, line_y, 2.0, YELLOW);
    draw_text(&format!("needed {}%", e.needed_pct), right + 8.0, line_y + font * 0.3, font, YELLOW);

    let mut y = base + font * 3.6;
    let center = |text: &str, y: f32, size: f32, color: Color| {
        let w = measure_text(text, None, size as u16, 1.0).width;
        draw_text(text, cx - w / 2.0, y, size, color);
    };
    if !done {
        center(&format!("Counting... {shown} of {n} votes"), y, font, GRAY);
        return false;
    }
    y += font * 1.4;
    if e.won() {
        center("RE-ELECTED", y, big, Color::from_rgba(80, 190, 110, 255));
    } else {
        center("VOTED OUT", y, big, Color::from_rgba(210, 80, 70, 255));
    }
    y += font * 2.2;
    if n == 0 {
        center("Nobody is left to vote.", y, font, GRAY);
    } else {
        center(
            &format!(
                "Families richer in coins than at the last election: {:.0}% of voters.  Poorer: {:.0}%.  Lost someone: {:.0}%.",
                pct(e.richer),
                pct(e.poorer),
                pct(e.bereaved)
            ),
            y,
            font,
            GRAY,
        );
        y += font * 1.3;
        center(&format!("The town's mood (luck): {:+.0} points", e.mood * 100.0), y, font, GRAY);
    }
    y += font * 2.0;
    if e.won() {
        let w = font * 12.0;
        let go = button(cx - w / 2.0, y, w, font * 2.2, "Continue (Enter)", true, font);
        go || is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter)
    } else {
        let years = sim.years(e.step);
        center(&format!("Game over after {terms} terms ({years} years).   R: a new town"), y, font, WHITE);
        false
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    // A seed given on the command line, else a fresh one from the OS's secure generator.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut seed: u64 = args.iter().find_map(|s| s.parse().ok()).unwrap_or_else(town_sim::os_seed);
    let sandbox = args.iter().any(|a| a == "--sandbox");
    let new_game = |order| Game { order, ..if sandbox { Game::sandbox() } else { Game::new() } };
    let cheats = args.iter().any(|a| a == "--cheats");
    let mut game = new_game(DEFAULT_ORDER);
    let cfg = Config::default();
    let mut sim = Sim::new(cfg, seed);
    game.apply(&mut sim);
    // Elections (DESIGN.md): chosen difficulty, the current term, the vote
    // being counted (with the time counting began), and terms won. None in the sandbox.
    let elections = !sandbox;
    let mut difficulty: Option<Difficulty> = [("--easy", Difficulty::Easy), ("--medium", Difficulty::Medium), ("--hard", Difficulty::Hard)]
        .into_iter()
        .find(|(flag, _)| args.iter().any(|a| a == flag))
        .map(|(_, d)| d);
    if !elections || std::env::var("TOWN_SIM_SHOT").is_ok() {
        difficulty.get_or_insert(Difficulty::Medium);
    }
    let mut term = Term::begin(&sim);
    let mut vote_rng = Rng::new(seed ^ 0x5EED_E1EC);
    let mut election: Option<(Election, f64)> = None;
    let mut terms: u32 = 0;
    // Which screen is showing: 1 the town, 2 priorities, 3 laws, 4 unlocks,
    // 5 the wanted board, 6 charts, 7 items.
    let mut screen: usize = std::env::var("TOWN_SIM_SCREEN").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    let mut paused = false;
    // The priority row being dragged, if any.
    let mut drag: Option<usize> = None;
    // What's typed on the Items screen.
    let mut item_query = String::from("wheat");
    // Steps per second, independent of the frame rate, so it can go slower than one per frame.
    // Starts at the slowest: at full speed the game seems to play itself.
    let mut speed: f32 = 1.0;
    let mut owed: f32 = 0.0;
    let mut selected: Option<Selected> = None;
    // Which quarter of the world is on screen, and whether it's zoomed out to all of it.
    let mut page: u32 = 0;
    let mut zoomed = false;
    // How scattered land is (refreshed every 50 steps: it scans every tile).
    let mut land_spread = (0.0, 0.0);
    // For checking the layout without a person at the controls: TOWN_SIM_SHOT=out.png runs
    // 30,000 steps, selects the richest family's head, saves one frame and exits.
    let shot = std::env::var("TOWN_SIM_SHOT").ok();
    let mut shot_frames = 0;
    if shot.is_some() {
        paused = true;
        for _ in 0..30_000 {
            sim.step();
        }
        selected = sim.richest_family().and_then(|f| family_member(&sim, f)).map(Selected::Npc);
        // TOWN_SIM_ZOOM=1 shoots the whole world; otherwise the page the selected person is on.
        zoomed = std::env::var("TOWN_SIM_ZOOM").is_ok();
        if let Some(Selected::Npc(id)) = selected {
            page = page_of(&sim, sim.npcs[id as usize].pos);
        }
        // TOWN_SIM_ELECTION=<seconds> shoots the election screen that far into the count.
        if let Some(t) = std::env::var("TOWN_SIM_ELECTION").ok().and_then(|v| v.parse::<f64>().ok()) {
            let e = vote::hold(&sim, &Term::begin(&sim), Difficulty::Medium, &mut vote_rng);
            election = Some((e, get_time() - t));
        }
    }

    loop {
        // A new game starts with the choice of difficulty.
        let Some(diff) = difficulty else {
            difficulty = difficulty_screen(layout().0);
            next_frame().await;
            continue;
        };
        // An election takes over the window until the votes are counted (the game pauses
        // and the player can't miss it). Won: carry on with a new term. Lost: R starts a new town.
        if let Some((e, began)) = &election {
            let shown_for = if shot.is_some() { std::env::var("TOWN_SIM_ELECTION").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0) } else { get_time() - began };
            if election_screen(&sim, e, shown_for, diff, terms, layout().0) {
                terms += 1;
                term = Term::begin(&sim);
                election = None;
            } else if !e.won() && counted(e, shown_for) >= e.voters() && is_key_pressed(KeyCode::R) {
                seed = town_sim::os_seed();
                sim = Sim::new(cfg, seed);
                game = new_game(game.order);
                game.apply(&mut sim);
                term = Term::begin(&sim);
                vote_rng = Rng::new(seed ^ 0x5EED_E1EC);
                election = None;
                terms = 0;
                selected = None;
                owed = 0.0;
                difficulty = None;
            }
            if let Some(path) = &shot {
                shot_frames += 1;
                if shot_frames == 10 {
                    get_screen_data().export_png(path);
                    return;
                }
            }
            next_frame().await;
            continue;
        }
        // On the Items screen letters spell an item's name, so the letter and space shortcuts
        // (R starts a new game!) are off there. Elsewhere typed letters are thrown away.
        let typing = screen == 7;
        if !typing {
            while get_char_pressed().is_some() {}
        }
        if !typing && is_key_pressed(KeyCode::Space) {
            paused = !paused;
        }
        if cheats && !typing && is_key_pressed(KeyCode::P) {
            game.bonus += 100;
        }
        if is_key_pressed(KeyCode::Up) {
            speed = (speed * 2.0).min(512_000.0);
        }
        if is_key_pressed(KeyCode::Down) {
            speed = (speed / 2.0).max(1.0);
        }
        if !typing && is_key_pressed(KeyCode::R) {
            // A new game: new world, nothing unlocked; the player's priority order is kept.
            seed = town_sim::os_seed();
            sim = Sim::new(cfg, seed);
            game = new_game(game.order);
            selected = None;
            owed = 0.0;
            term = Term::begin(&sim);
            vote_rng = Rng::new(seed ^ 0x5EED_E1EC);
            terms = 0;
            difficulty = None;
        }
        for (k, key) in [KeyCode::Key1, KeyCode::Key2, KeyCode::Key3, KeyCode::Key4, KeyCode::Key5, KeyCode::Key6, KeyCode::Key7]
            .into_iter()
            .enumerate()
        {
            if is_key_pressed(key) {
                screen = k + 1;
            }
        }
        game.apply(&mut sim);
        if !typing && is_key_pressed(KeyCode::M) {
            selected = Some(Selected::Market);
        }
        if is_key_pressed(KeyCode::Right) {
            page = (page + 1) % 4;
        }
        if is_key_pressed(KeyCode::Left) {
            page = (page + 3) % 4;
        }
        if !typing && is_key_pressed(KeyCode::Z) {
            zoomed = !zoomed;
        }
        // Tab and F turn to the page the plot or person is on.
        if is_key_pressed(KeyCode::Tab) {
            if let Some(f) = selected_family(&sim, selected) {
                if let Some(t) = next_plot(&sim, f, selected) {
                    selected = Some(Selected::Tile(t));
                    page = page_of(&sim, t);
                }
            }
        }
        if !typing && is_key_pressed(KeyCode::F) {
            if let Some(id) = sim.richest_family().and_then(|f| family_member(&sim, f)) {
                selected = Some(Selected::Npc(id));
                page = page_of(&sim, sim.npcs[id as usize].pos);
            }
        }
        if !paused {
            // Run however many steps are due for the time since the last frame. The cap on frame
            // time stops a slow frame from triggering a burst of catch-up steps.
            owed += get_frame_time().min(0.1) * speed;
            let due = owed.floor();
            owed -= due;
            for _ in 0..due as u32 {
                sim.step();
                // However fast the game runs, it stops on election day.
                if elections && sim.step >= term.election_step(&sim) {
                    election = Some((vote::hold(&sim, &term, diff, &mut vote_rng), get_time()));
                    owed = 0.0;
                    break;
                }
            }
        } else if !typing && is_key_pressed(KeyCode::N) {
            sim.step();
            if elections && sim.step >= term.election_step(&sim) {
                election = Some((vote::hold(&sim, &term, diff, &mut vote_rng), get_time()));
            }
        }
        // Shown on every screen: when the next election is, and what it takes.
        let next_vote = if elections {
            let left = term.election_step(&sim).saturating_sub(sim.step);
            format!("Election in {} ({}, {}%)", sim.span(left), diff.name(), diff.needed_pct())
        } else {
            String::new()
        };

        let (font, column) = layout();
        let cam = Cam::new(&sim, page, zoomed, column);
        let ts = cam.ts;

        if screen != 1 {
            clear_background(Color::from_rgba(18, 22, 18, 255));
            let changed = match screen {
                2 => priority_screen(&mut game, &mut drag, font),
                3 => law_screen(&mut game, font),
                5 => {
                    wanted_screen(&game, &sim, font);
                    false
                }
                6 => {
                    charts_screen(&sim, font);
                    false
                }
                7 => {
                    items_screen(&sim, &mut item_query, font);
                    false
                }
                _ => unlock_screen(&mut game, &sim, font),
            };
            if changed {
                game.apply(&mut sim);
            }
            top_bar(&sim, &game, screen, speed, paused, &next_vote, font);
            if let Some(path) = &shot {
                shot_frames += 1;
                if shot_frames == 10 {
                    get_screen_data().export_png(path);
                    return;
                }
            }
            next_frame().await;
            continue;
        }
        if is_mouse_button_pressed(MouseButton::Left) {
            let (mx, my) = mouse_position();
            selected = click(&sim, &cam, mx, my, selected);
        }
        // A selected person who died is no longer shown.
        if let Some(Selected::Npc(id)) = selected {
            if !sim.npcs[id as usize].alive {
                selected = None;
            }
        }

        clear_background(Color::from_rgba(18, 22, 18, 255));

        // Land: grass, or the owning family's colour; crops and coin piles on top.
        for t in 0..sim.tiles.len() as u32 {
            if !cam.shows(&sim, t) {
                continue;
            }
            let (px, py) = tile_rect(&sim, t, &cam);
            let tile = sim.tiles[t as usize];
            let color = if sim.is_market(t) {
                Color::from_rgba(214, 170, 60, 255)
            } else if tile.owner != NONE {
                family_color(sim.npcs[tile.owner as usize].family, 0.35)
            } else {
                Color::from_rgba(52, 88, 48, 255)
            };
            draw_rectangle(px, py, ts - 1.0, ts - 1.0, color);
            let grown = ((sim.step.saturating_sub(tile.crop_planted)) as f32 / sim.cfg.grow_steps as f32).min(1.0);
            match tile.kind {
                // Crops: a square, green while growing, yellow when ripe.
                Kind::Farm | Kind::Empty if tile.crop_planter != NONE => {
                    let size = ts * (0.2 + 0.35 * grown);
                    let c = if grown >= 1.0 { Color::from_rgba(240, 210, 70, 255) } else { Color::from_rgba(120, 200, 90, 255) };
                    draw_rectangle(px + (ts - size) / 2.0, py + (ts - size) / 2.0, size, size, c);
                }
                // Flax: a square like wheat, blue while flowering, straw-coloured when ripe.
                Kind::Flax => {
                    if tile.crop_planter != NONE {
                        let size = ts * (0.2 + 0.35 * grown);
                        let c = if grown >= 1.0 { Color::from_rgba(205, 185, 140, 255) } else { Color::from_rgba(110, 150, 230, 255) };
                        draw_rectangle(px + (ts - size) / 2.0, py + (ts - size) / 2.0, size, size, c);
                    }
                }
                // Arboretum: a tree (triangle), dark green while growing, brown-green when ready.
                Kind::Arboretum => {
                    let c = if tile.crop_planter == NONE {
                        Color::from_rgba(70, 60, 40, 255)
                    } else if grown >= 1.0 {
                        Color::from_rgba(150, 110, 50, 255)
                    } else {
                        Color::from_rgba(30, 110, 50, 255)
                    };
                    let s = if tile.crop_planter == NONE { 0.25 } else { 0.3 + 0.4 * grown };
                    let (cx, base) = (px + ts / 2.0, py + ts * 0.85);
                    draw_triangle(
                        vec2(cx, base - ts * s),
                        vec2(cx - ts * s * 0.6, base),
                        vec2(cx + ts * s * 0.6, base),
                        c,
                    );
                }
                // Workshop: a grey bench; the bar shows wood toward the next basket.
                Kind::Workshop => {
                    draw_rectangle(px + ts * 0.15, py + ts * 0.3, ts * 0.7, ts * 0.35, Color::from_rgba(150, 150, 160, 255));
                    let ws = sim.workshops[t as usize];
                    let frac = (ws.wood as f32 / sim.cfg.basket_wood as f32).min(1.0);
                    draw_rectangle(px + ts * 0.15, py + ts * 0.75, ts * 0.7 * frac, ts * 0.1, BROWN);
                }
                // Shed: a brown hut; while being built, an outline and a bar for the wood so far.
                Kind::Shed => {
                    let sh = &sim.sheds[t as usize];
                    let c = Color::from_rgba(130, 85, 45, 255);
                    if sh.built {
                        draw_rectangle(px + ts * 0.2, py + ts * 0.45, ts * 0.6, ts * 0.4, c);
                        draw_triangle(vec2(px + ts * 0.1, py + ts * 0.45), vec2(px + ts * 0.9, py + ts * 0.45), vec2(px + ts * 0.5, py + ts * 0.15), c);
                    } else {
                        draw_rectangle_lines(px + ts * 0.2, py + ts * 0.3, ts * 0.6, ts * 0.5, 1.5, c);
                        let frac = sh.wood as f32 / sim.cfg.shed_wood as f32;
                        draw_rectangle(px + ts * 0.15, py + ts * 0.85, ts * 0.7 * frac, ts * 0.08, BROWN);
                    }
                }
                // Store: a blue shop front with an awning; the bar shows how full the shelves are.
                Kind::Store => {
                    let c = Color::from_rgba(70, 130, 220, 255);
                    draw_rectangle(px + ts * 0.15, py + ts * 0.35, ts * 0.7, ts * 0.5, c);
                    draw_rectangle(px + ts * 0.1, py + ts * 0.2, ts * 0.8, ts * 0.15, Color::from_rgba(230, 230, 240, 255));
                    let frac = (sim.shop_stock[t as usize].len() as f32 / sim.cfg.store_places as f32).min(1.0);
                    draw_rectangle(px + ts * 0.15, py + ts * 0.9, ts * 0.7 * frac, ts * 0.07, WHITE);
                }
                // Bakery: an orange oven with a dark door.
                Kind::Bakery => {
                    let c = Color::from_rgba(215, 120, 50, 255);
                    draw_circle(px + ts * 0.5, py + ts * 0.55, ts * 0.32, c);
                    draw_rectangle(px + ts * 0.4, py + ts * 0.55, ts * 0.2, ts * 0.3, Color::from_rgba(60, 30, 20, 255));
                }
                // Mine: a dark grey pit with a dot for what it gives: rust for iron, white for salt.
                Kind::Mine => {
                    draw_rectangle(px + ts * 0.2, py + ts * 0.3, ts * 0.6, ts * 0.45, Color::from_rgba(60, 60, 65, 255));
                    let c = if tile.salt { Color::from_rgba(240, 240, 240, 255) } else { Color::from_rgba(180, 90, 50, 255) };
                    draw_circle(px + ts * 0.5, py + ts * 0.52, ts * 0.12, c);
                }
                // Granary: a wheat-coloured hut; while being built, an outline and a bar for the wood.
                Kind::Granary => {
                    let sh = &sim.sheds[t as usize];
                    let c = Color::from_rgba(220, 180, 70, 255);
                    if sh.built {
                        draw_rectangle(px + ts * 0.25, py + ts * 0.35, ts * 0.5, ts * 0.5, c);
                        draw_circle(px + ts * 0.5, py + ts * 0.35, ts * 0.25, c);
                    } else {
                        draw_rectangle_lines(px + ts * 0.25, py + ts * 0.3, ts * 0.5, ts * 0.5, 1.5, c);
                        let frac = sh.wood as f32 / sim.cfg.granary_wood as f32;
                        draw_rectangle(px + ts * 0.15, py + ts * 0.85, ts * 0.7 * frac, ts * 0.08, BROWN);
                    }
                }
                // Animal farm: a white blob (the animals); a purple dot while fertilizer builds up.
                Kind::Pasture => {
                    draw_circle(px + ts * 0.5, py + ts * 0.5, ts * 0.22, Color::from_rgba(235, 235, 225, 255));
                    if tile.crop_planter != NONE {
                        draw_circle(px + ts * 0.75, py + ts * 0.75, ts * 0.08 + ts * 0.06 * grown, Color::from_rgba(150, 120, 200, 255));
                    }
                }
                _ => {}
            }
            // An iron deposit not yet mined: a small rust-coloured mark in the bottom-right corner.
            if tile.ore && tile.kind != Kind::Mine {
                draw_rectangle(px + ts * 0.72, py + ts * 0.72, ts * 0.2, ts * 0.2, Color::from_rgba(180, 90, 50, 255));
            }
            // A salt deposit: the same mark in white.
            if tile.salt && tile.kind != Kind::Mine {
                draw_rectangle(px + ts * 0.72, py + ts * 0.72, ts * 0.2, ts * 0.2, Color::from_rgba(240, 240, 240, 255));
            }
            // Leased land gets a small white corner mark.
            if sim.leases[t as usize].tenant != NONE {
                draw_triangle(vec2(px + ts - 1.0, py), vec2(px + ts * 0.7, py), vec2(px + ts - 1.0, py + ts * 0.3), WHITE);
            }
            // On the ground: a placed basket is a brown ring; units are dots (food red, wood brown).
            let g = &sim.ground[t as usize];
            if g.basket {
                draw_circle_lines(px + ts * 0.25, py + ts * 0.25, ts * 0.18, 2.0, Color::from_rgba(160, 110, 60, 255));
            }
            for (k, u) in g.items.iter().take(5).enumerate() {
                let c = match u {
                    Unit::Food(_) => Color::from_rgba(230, 80, 60, 255),
                    Unit::Wood => Color::from_rgba(120, 80, 40, 255),
                    Unit::Fertilizer(_) => Color::from_rgba(150, 120, 200, 255),
                    Unit::Wheat(_) => Color::from_rgba(235, 200, 90, 255),
                    Unit::Basket => Color::from_rgba(160, 110, 60, 255),
                    Unit::Iron => Color::from_rgba(180, 90, 50, 255),
                    Unit::Axe | Unit::Hoe => Color::from_rgba(200, 200, 210, 255),
                    Unit::Meat(_) => Color::from_rgba(200, 60, 110, 255),
                    Unit::Salt => Color::from_rgba(240, 240, 240, 255),
                    Unit::Cured(_) => Color::from_rgba(150, 50, 60, 255),
                    Unit::Flax => Color::from_rgba(205, 185, 140, 255),
                    Unit::Clothes => Color::from_rgba(110, 150, 230, 255),
                };
                draw_circle(px + ts * (0.15 + 0.17 * k as f32), py + ts * 0.9, ts * 0.07, c);
            }
            if sim.coin_piles[t as usize] > 0 {
                draw_circle(px + ts * 0.8, py + ts * 0.2, ts * 0.15, GOLD);
            }
        }
        if sim.cfg.market && cam.shows(&sim, sim.market) {
            let (mkx, mky) = tile_rect(&sim, sim.market, &cam);
            draw_text("$", mkx + ts * 0.25, mky + ts * 0.8, ts, BLACK);
        }

        // Highlight the selected family's land in yellow; the selected person's own land, or the
        // selected tile, in white on top.
        let focus_family = selected_family(&sim, selected);
        if let Some(f) = focus_family {
            for t in 0..sim.tiles.len() as u32 {
                if !cam.shows(&sim, t) {
                    continue;
                }
                let owner = sim.tiles[t as usize].owner;
                let theirs = owner != NONE && sim.npcs[owner as usize].family == f;
                let (px, py) = tile_rect(&sim, t, &cam);
                if zoomed {
                    // Zoomed out, outlines are lost in the noise: fill their land and dim the rest,
                    // so the whole family's spread shows at a glance.
                    if theirs {
                        draw_rectangle(px, py, ts - 1.0, ts - 1.0, Color::from_rgba(255, 230, 60, 200));
                    } else {
                        draw_rectangle(px, py, ts, ts, Color::from_rgba(0, 0, 0, 150));
                    }
                } else if theirs {
                    draw_rectangle_lines(px, py, ts - 1.0, ts - 1.0, 2.0, YELLOW);
                }
            }
        }
        match selected {
            Some(Selected::Npc(id)) => {
                for &t in sim.npcs[id as usize].owned.iter().filter(|&&t| cam.shows(&sim, t)) {
                    let (px, py) = tile_rect(&sim, t, &cam);
                    draw_rectangle_lines(px, py, ts - 1.0, ts - 1.0, 2.0, WHITE);
                }
            }
            Some(Selected::Tile(t)) if cam.shows(&sim, t) => {
                let (px, py) = tile_rect(&sim, t, &cam);
                draw_rectangle_lines(px - 1.0, py - 1.0, ts + 1.0, ts + 1.0, 3.0, WHITE);
            }
            _ => {}
        }

        // People: a dot in their family colour; children are smaller.
        for &id in sim.alive.iter().filter(|&&id| cam.shows(&sim, sim.npcs[id as usize].pos)) {
            let (cx, cy, r) = dot(&sim, id, &cam);
            draw_circle(cx, cy, r + 1.0, BLACK);
            draw_circle(cx, cy, r, family_color(sim.npcs[id as usize].family, 1.0));
            if selected == Some(Selected::Npc(id)) {
                draw_circle_lines(cx, cy, r + 3.0, 2.0, WHITE);
            } else if focus_family == Some(sim.npcs[id as usize].family) {
                draw_circle_lines(cx, cy, r + 2.0, 2.0, YELLOW);
            }
        }

        // Side panel.
        let px = cam.w as f32 * ts + 14.0;
        let mut y = font + 8.0;
        let mut line = |text: &str, color: Color| {
            for part in wrap(text, column - 14.0, font) {
                draw_text(&part, px, y, font, color);
                y += font;
            }
        };
        let st = &sim.stats;
        line(&format!("{}   seed {}", sim.date_at(sim.step), seed), WHITE);
        if zoomed {
            line("Whole world (Z for pages)", GRAY);
        } else {
            line(&format!("Page {} of 4 (Left/Right, Z whole world)", page + 1), GRAY);
        }
        line(&format!("Speed {} a second{}", sim.span(speed as u32), if paused { "  PAUSED" } else { "" }), GRAY);
        line(&format!("Points {}   (4 to spend them)", game.points(&sim)), YELLOW);
        if elections {
            line(&next_vote, ORANGE);
        }
        line("1 Town  2 Priorities  3 Laws  4 Unlocks  5 Wanted  6 Charts  7 Items", GRAY);
        line("", WHITE);
        line(&format!("Population {}   births {}", sim.alive.len(), st.births), WHITE);
        line(&format!("Starved {}   old age {}", st.deaths_starved, st.deaths_old_age), WHITE);
        if st.births_blocked_by_cap > 0 {
            line(&format!("Births held by cap {}", st.births_blocked_by_cap), GRAY);
        }
        let all_deaths = st.deaths_starved + st.deaths_old_age;
        let pct = |a: u64, b: u64| if b == 0 { 0.0 } else { a as f64 * 100.0 / b as f64 };
        line(&format!("Starvation: {:.0}% of all deaths", pct(st.deaths_starved, all_deaths)), WHITE);
        let (s10, d10, per_k) = sim.starvation(10_000);
        line(&format!("  last {}: {s10} of {d10} deaths ({:.0}%)", sim.span(10_000), pct(s10, d10)), WHITE);
        line(&format!("  = {per_k:.0} per 1,000 residents"), WHITE);
        line("", WHITE);
        // Trade: completed transactions only, coins that actually changed hands.
        // Real trade: coins at starting prices, by the price index (CPI).
        let (deals, coins) = st.trade_last_year;
        line(&format!("Trade last year: {deals} deals, {coins} coins"), WHITE);
        if st.price_index_ppm > 0 {
            line(
                &format!(
                    "  real: {} coins at starting prices (prices x{:.2})",
                    st.real_trade_last_year,
                    st.price_index_ppm as f64 / 1e6
                ),
                WHITE,
            );
        }
        let (deals, coins) = st.trade_this_year;
        line(&format!("  this year so far: {deals} deals, {coins} coins"), GRAY);
        line("", WHITE);
        let farms = sim.tiles_of_kind(Kind::Farm);
        let growing = sim.tiles.iter().filter(|t| t.kind == Kind::Farm && t.crop_planter != NONE).count();
        line(
            &format!("Farms {farms} ({growing} growing)   bakeries {}   stores {}", sim.tiles_of_kind(Kind::Bakery), sim.stores.len()),
            WHITE,
        );
        line(&format!("Bread price  {} coins ({} trades)", st.last_price[FOOD], st.trades[FOOD]), WHITE);
        line(&format!("Wheat price  {} coins ({} trades)", st.last_price[WHEAT], st.trades[WHEAT]), WHITE);
        line(&format!("Basket price {} coins ({} sold)", st.last_price[BASKET], st.trades[BASKET]), WHITE);
        line(&format!("Wood price   {} coins ({} trades)", st.last_price[WOOD], st.trades[WOOD]), WHITE);
        // Iron and tools.
        let (axes, hoes) = (sim.tools_in_world(0), sim.tools_in_world(1));
        line(
            &format!(
                "Mines {}  iron {} coins ({} trades), {} dug",
                sim.tiles_of_kind(Kind::Mine),
                st.last_price[IRON],
                st.trades[IRON],
                st.iron_created
            ),
            WHITE,
        );
        line(
            &format!(
                "Axes {axes} ({} coins)  hoes {hoes} ({} coins); {} made, {} broken",
                st.last_price[AXE],
                st.last_price[HOE],
                st.tools_made[0] + st.tools_made[1],
                st.tools_broken[0] + st.tools_broken[1]
            ),
            WHITE,
        );
        line(
            &format!(
                "  trees cut with an axe {:.0}%, fields with a hoe {:.0}%",
                pct(st.chops_with_axe, st.chops),
                pct(st.tilled_with_hoe, st.tilled)
            ),
            GRAY,
        );
        if sim.cfg.animals || st.trades[FERT] > 0 {
            line(
                &format!(
                    "Pastures {}  meat {} coins ({} trades), {} cooked",
                    sim.tiles_of_kind(Kind::Pasture),
                    st.last_price[MEAT],
                    st.trades[MEAT],
                    st.meat_cooked
                ),
                WHITE,
            );
            line(&format!("Fertilizer   {} coins ({} trades)", st.last_price[FERT], st.trades[FERT]), WHITE);
        }
        // Salt and granaries.
        line(
            &format!(
                "Salt {} coins ({} dug)  meat cured {}, cooked {}, rotted {}",
                st.last_price[SALT],
                st.salt_created,
                st.meat_cured,
                st.cured_cooked,
                st.cured_lost
            ),
            WHITE,
        );
        line(
            &format!(
                "Granaries {} built ({} standing); wheat rotted {} of {}",
                st.granaries_built,
                sim.tiles.iter().enumerate().filter(|(t, k)| k.kind == Kind::Granary && sim.sheds[*t].built).count(),
                st.wheat_lost,
                st.wheat_created
            ),
            WHITE,
        );
        line(
            &format!(
                "Arboretums {}  workshops {}  baskets {}",
                sim.tiles_of_kind(Kind::Arboretum),
                sim.tiles_of_kind(Kind::Workshop),
                sim.baskets_in_world()
            ),
            WHITE,
        );
        let standing = (0..sim.tiles.len()).filter(|&t| sim.tiles[t].kind == Kind::Shed && sim.sheds[t].built).count();
        line(
            &format!(
                "Sheds {standing} (+{} sites, {} torn down){}",
                sim.tiles_of_kind(Kind::Shed) - standing,
                st.sheds_torn_down,
                if sim.cfg.animals { format!("  pastures {}", sim.tiles_of_kind(Kind::Pasture)) } else { String::new() }
            ),
            WHITE,
        );
        line(&format!("Goods for sale {}", sim.listings.len()), WHITE);
        line(&format!("Land owned   {} / {}", sim.owned_tiles(), sim.tiles.len() - 1), WHITE);
        if sim.step % 50 == 0 || land_spread.1 == 0.0 {
            land_spread = sim.land_spread();
        }
        line(
            &format!(
                "  {:.0}% touching family land, {:.1} tiles to the owner's nearest other",
                land_spread.0 * 100.0,
                land_spread.1
            ),
            GRAY,
        );
        line(&format!("Coin inequality {:.2}", sim.coin_gini()), WHITE);
        // Renting (how many rent, and the default rate lately).
        let renters = sim.renters();
        line(
            &format!(
                "Renting: {renters} people ({:.0}%), {} leases",
                pct(renters as u64, sim.alive.len() as u64),
                sim.active_leases.len()
            ),
            WHITE,
        );
        let (paid, missed) = sim.rent_record(10_000);
        line(
            &format!("  last {}: {paid} paid, {missed} missed ({:.0}% default)", sim.span(10_000), pct(missed, paid + missed)),
            WHITE,
        );
        line(
            &format!("  {} plots for rent, {} for sale, credit median {:.2}", sim.rent_offers.len(), sim.sale_offers.len(), sim.credit_median),
            GRAY,
        );
        line(
            &format!(
                "Jobs: {} hired hands, {} on the board, wage {}",
                sim.hired_hands(),
                sim.job_offers.len(),
                st.last_wage
            ),
            WHITE,
        );
        line(
            &format!("  {} food harvested for hire, {} coins paid; kin fed {}", st.hired_food, st.wages_paid, st.kin_fed),
            GRAY,
        );
        line(
            &format!(
                "Stores bought {} and sold {} units; {} trader trips",
                st.store_bought, st.store_sold, st.arbitrage_trips
            ),
            GRAY,
        );
        let defaulted = sim.families.iter().filter(|f| f.defaulted).count();
        line(
            &format!(
                "Loans: {} being repaid, {} offered; {} repaid, {} defaulted",
                sim.loans.len(),
                sim.loan_offers.len(),
                st.loans_repaid,
                st.loans_defaulted
            ),
            WHITE,
        );
        let profit = (st.repaid_closed + st.seized_value) as i64 - st.lent_closed as i64;
        line(
            &format!("  lenders' net on closed loans {profit:+} (seized {}); {defaulted} families defaulted", st.seized_value),
            GRAY,
        );
        let (top1, top10, bottom50) = sim.coin_shares();
        line(
            &format!("Coins: top 1% {:.0}%, top 10% {:.0}%, bottom 50% {:.1}%", top1 * 100.0, top10 * 100.0, bottom50 * 100.0),
            GRAY,
        );
        if let Some(f) = sim.richest_family() {
            let w = sim.family_state[f as usize].wealth;
            line(&format!("Richest family {f}: worth {w} (F to show)"), family_color(f, 1.0));
        }
        let ok = sim.coins_in_world() == sim.total_coins;
        line(
            &format!(
                "Coins {} {}",
                sim.coins_in_world(),
                match (ok, sim.stats.coins_minted > 0) {
                    (false, _) => "(BUG)".to_string(),
                    (true, false) => "(conserved)".to_string(),
                    (true, true) => format!("({} minted for the poorest 10%)", sim.stats.coins_minted),
                }
            ),
            if ok { GRAY } else { RED },
        );
        line("", WHITE);
        line("Space pause  N step (4 days)  Up/Down speed  R new game", DARKGRAY);
        if cheats {
            line("Cheats on: P adds 100 points", DARKGRAY);
        }
        line("M market  Tab family's next plot  F richest family", DARKGRAY);
        line("Left/Right page  Z whole world", DARKGRAY);

        // Second column: what's selected.
        let px = px + column;
        let mut y = font + 8.0;
        let mut line = |text: &str, color: Color| {
            for part in wrap(text, column - 14.0, font) {
                draw_text(&part, px, y, font, color);
                y += font;
            }
        };
        match selected {
            Some(Selected::Npc(id)) => {
                let n = &sim.npcs[id as usize];
                let (x, y) = sim.xy(n.pos);
                let crowd = sim.alive.iter().filter(|&&o| sim.npcs[o as usize].pos == n.pos).count();
                line(&format!("Person #{id}  generation {}", n.generation), family_color(n.family, 1.0));
                line(&format!("Age {} (lives to {}){}", sim.years(n.age), sim.years(n.lifespan), if sim.is_young(id) { " (child)" } else { "" }), WHITE);
                line(&format!("Hunger {} / {}", n.hunger, sim.cfg.hunger_max), WHITE);
                line(&format!("Coins {}", n.coins), WHITE);
                let cap = n.capacity(&sim.cfg);
                line(
                    &format!(
                        "Holding {}/{}: {} food, {} wheat{}{}, {} wood{}{}",
                        n.carried.len(),
                        cap,
                        n.count(FOOD),
                        n.count(WHEAT),
                        if n.count(MEAT) + n.count(CURED) + n.count(SALT) > 0 {
                            format!(", {} raw meat, {} cured, {} salt", n.count(MEAT), n.count(CURED), n.count(SALT))
                        } else {
                            String::new()
                        },
                        if n.held > 0 { format!(" ({} the employer's)", n.held) } else { String::new() },
                        n.count(WOOD),
                        if n.count(FERT) > 0 || n.count(BASKET) > 0 {
                            format!(", {} fertilizer, {} spare baskets", n.count(FERT), n.count(BASKET))
                        } else {
                            String::new()
                        },
                        if n.basket { " (in a basket)" } else { " (no basket)" }
                    ),
                    WHITE,
                );
                line(&format!("Land {} (outlined), renting {}   crops {}", n.owned.len(), n.rented.len(), n.crops.len()), WHITE);
                line(
                    &format!(
                        "Thinks bread is worth {:.1}, wheat {:.1}, wood {:.1}{}",
                        n.price_belief[FOOD],
                        n.price_belief[WHEAT],
                        n.price_belief[WOOD],
                        if sim.cfg.animals { format!(", fert {:.1}", n.price_belief[FERT]) } else { String::new() }
                    ),
                    WHITE,
                );
                if sim.cfg.weigh_buildings {
                    // What they weigh a building against (v1.12): a field's crop, per crop cycle.
                    let b = |k: Kind| sim.building_benefit(id, k);
                    line(
                        &format!(
                            "Per crop cycle a field earns {:.0}; a granary {:.0}, shed {:.0}, bakery {:.0}, store {:.0}",
                            sim.farm_value(id),
                            b(Kind::Granary),
                            b(Kind::Shed),
                            b(Kind::Bakery),
                            b(Kind::Store)
                        ),
                        GRAY,
                    );
                }
                if let Some(l) = sim.loans.iter().find(|l| l.borrower == id) {
                    line(
                        &format!(
                            "Owes #{}: {} of {} left, {} missed in a row",
                            l.lender,
                            l.total_due - l.repaid,
                            l.total_due,
                            l.missed_in_row
                        ),
                        YELLOW,
                    );
                }
                let lent: u64 = sim.loans.iter().filter(|l| l.lender == id).map(|l| l.total_due - l.repaid).sum();
                if lent > 0 {
                    line(&format!("Owed {lent} coins by borrowers"), WHITE);
                }
                let tools: Vec<&str> = [(0, "axe"), (1, "hoe")].iter().filter(|(k, _)| n.tools[*k]).map(|(_, s)| *s).collect();
                let spare = n.count(AXE) + n.count(HOE);
                line(
                    &format!(
                        "Tools: {}{}{}",
                        if tools.is_empty() { "none".to_string() } else { tools.join(", ") },
                        if spare > 0 { format!(", {spare} spare") } else { String::new() },
                        if n.count(IRON) > 0 { format!("; holding {} iron", n.count(IRON)) } else { String::new() }
                    ),
                    WHITE,
                );
                if sim.has_job(id) {
                    line(
                        &format!("Works for #{} at {} a food, until {}", n.employer, n.wage, sim.date_at(n.job_until)),
                        WHITE,
                    );
                }
                line(&format!("At ({x}, {y}), {}", task_name(n.task)), GRAY);
                let t = n.traits;
                line(&format!("discipline {:.2}  greed {:.2}", t.discipline, t.greed), GRAY);
                line(&format!("caution {:.2}  ambition {:.2}", t.caution, t.ambition), GRAY);
                line(&format!("family {:.2}", t.family), GRAY);
                if crowd > 1 {
                    line(&format!("{} people here: click again for the next", crowd), YELLOW);
                }
                // Their surviving family tree.
                line("", WHITE);
                line("Family tree (living, and the dead who link them)", WHITE);
                let tree = family_tree(&sim, id, 24);
                for &(d, m) in tree.iter().take(26) {
                    let p = &sim.npcs[m as usize];
                    let indent = "  ".repeat(d.min(8));
                    let text = if p.alive {
                        format!("{indent}#{m}  age {}{}", sim.years(p.age), if sim.is_young(m) { " (child)" } else { "" })
                    } else {
                        format!("{indent}#{m}  (died)")
                    };
                    let color = if m == id {
                        YELLOW
                    } else if p.alive {
                        family_color(p.family, 1.0)
                    } else {
                        GRAY
                    };
                    line(&text, color);
                }
                if tree.len() > 26 {
                    line(&format!("  ... {} more", tree.len() - 26), GRAY);
                }
            }
            Some(Selected::Tile(t)) => {
                let (x, y) = sim.xy(t);
                let tile = sim.tiles[t as usize];
                line(&format!("Tile ({x}, {y})"), WHITE);
                if sim.is_market(t) {
                    line("The market (M for the market menu)", GOLD);
                } else if tile.owner != NONE {
                    let o = &sim.npcs[tile.owner as usize];
                    line(&format!("Owned by #{} (family {})", tile.owner, o.family), family_color(o.family, 1.0));
                } else {
                    line("Unowned", WHITE);
                }
                if !sim.is_market(t) {
                    let kind = match tile.kind {
                        Kind::Empty => "Empty",
                        Kind::Farm => "Farm",
                        Kind::Arboretum => "Arboretum",
                        Kind::Workshop => "Workshop (makes baskets, tools and clothes)",
                        Kind::Flax => "Flax field (for clothes)",
                        Kind::Shed if sim.sheds[t as usize].built => "Shed (storage)",
                        Kind::Shed => "Shed being built",
                        Kind::Pasture => "Animal farm (fertilizer)",
                        Kind::Bakery => "Bakery (wheat into bread)",
                        Kind::Store => "Store",
                        Kind::Mine if tile.salt => "Salt mine",
                        Kind::Mine => "Iron mine",
                        Kind::Granary if sim.sheds[t as usize].built => "Granary (wheat keeps 5 times longer)",
                        Kind::Granary => "Granary being built",
                    };
                    line(kind, WHITE);
                    if tile.salt && tile.kind != Kind::Mine {
                        line("Salt deposit (can become a mine)", Color::from_rgba(230, 230, 230, 255));
                    }
                    if tile.ore && tile.kind != Kind::Mine {
                        line("Iron deposit (can become a mine)", Color::from_rgba(200, 120, 80, 255));
                    }
                    if tile.kind == Kind::Mine {
                        line(&format!("Last dug {} ago", sim.span(sim.step - sim.mine_used[t as usize])), GRAY);
                    }
                }
                if tile.kind == Kind::Store && tile.owner != NONE {
                    line(&format!("Spread {:.0}% (owner's greed)", sim.store_spread(tile.owner) * 100.0), GRAY);
                    for good in [FOOD, WHEAT, MEAT, CURED, WOOD, BASKET, IRON, SALT, AXE, HOE] {
                        let stock = sim.shop_stock[t as usize].iter().filter(|u| u.good() == good).count();
                        let bid = sim.store_bid(t, good).map(|p| p.to_string()).unwrap_or("-".into());
                        let ask = sim.store_ask(t, good).map(|p| p.to_string()).unwrap_or("-".into());
                        line(&format!("{}: {stock} on the shelf, buys at {bid}, sells at {ask}", GOOD_NAMES[good]), WHITE);
                    }
                }
                if tile.kind == Kind::Workshop {
                    let ws = sim.workshops[t as usize];
                    line(&format!("Wood {}/{} for the next basket", ws.wood, sim.cfg.basket_wood), WHITE);
                    if ws.progress > 0 {
                        line(&format!("Basket {}% made", ws.progress * 100 / sim.cfg.craft_steps), WHITE);
                    }
                    if ws.finished > 0 {
                        line(&format!("{} finished baskets waiting", ws.finished), WHITE);
                    }
                    line(&format!("Iron {}/{} for the next tool", ws.iron, sim.cfg.tool_iron), WHITE);
                    if ws.tool_progress > 0 {
                        line(&format!("Tool {}% made", ws.tool_progress * 100 / sim.cfg.tool_craft_steps), WHITE);
                    }
                    if ws.tools != [0, 0] {
                        line(&format!("In stock: {} axes, {} hoes", ws.tools[0], ws.tools[1]), WHITE);
                    }
                } else if tile.crop_planter != NONE {
                    let age = sim.step - tile.crop_planted;
                    let what = if tile.kind == Kind::Arboretum { "Tree" } else { "Crop" };
                    line(&format!("{what} planted by #{}", tile.crop_planter), WHITE);
                    if age < sim.cfg.grow_steps {
                        let pct = age * 100 / sim.cfg.grow_steps;
                        line(&format!("Growing, {pct}% (ready in {})", sim.span(sim.cfg.grow_steps - age)), WHITE);
                    } else if tile.kind == Kind::Arboretum {
                        line(&format!("Ready to log: {} wood", sim.cfg.wood_per_tree), WHITE);
                    } else {
                        let rots = (sim.cfg.grow_steps + sim.cfg.rot_steps).saturating_sub(age);
                        line(&format!("Ripe: {} wheat, rots in {}", sim.cfg.harvest_yield, sim.span(rots)), WHITE);
                    }
                } else if t != sim.market {
                    line("Nothing planted", GRAY);
                }
                if tile.kind == Kind::Granary {
                    let sh = &sim.sheds[t as usize];
                    if sh.built {
                        line(&format!("Wheat stored {}/{}", sh.count(WHEAT), sh.capacity(&sim.cfg)), WHITE);
                    } else {
                        line(&format!("Wood delivered {}/{}", sh.wood, sim.cfg.granary_wood), WHITE);
                    }
                }
                if tile.kind == Kind::Shed {
                    let sh = &sim.sheds[t as usize];
                    if sh.built {
                        line(
                            &format!(
                                "Stored {}/{}: {} bread, {} wheat, {} wood, {} iron, {} tools",
                                sh.units.len(),
                                sh.capacity(&sim.cfg),
                                sh.count(FOOD),
                                sh.count(WHEAT),
                                sh.count(WOOD),
                                sh.count(IRON),
                                sh.count(AXE) + sh.count(HOE)
                            ),
                            WHITE,
                        );
                    } else {
                        line(&format!("Wood delivered {}/{}", sh.wood, sim.cfg.shed_wood), WHITE);
                        let idle = sim.step - sh.last_work;
                        if idle > 0 {
                            line(&format!("No wood for {} (given up at {})", sim.span(idle), sim.span(sim.cfg.shed_abandon_steps)), GRAY);
                        }
                    }
                }
                let lease = sim.leases[t as usize];
                if lease.tenant != NONE {
                    let period = sim.cfg.lease_steps / sim.cfg.lease_payments;
                    let ends = (lease.start + sim.cfg.lease_steps).saturating_sub(sim.step);
                    line(&format!("Leased to #{} for {} coins a payment", lease.tenant, lease.rent), WHITE);
                    line(
                        &format!("Paid {} / missed {} of {}; ends in {}", lease.paid, lease.missed, sim.cfg.lease_payments, sim.span(ends)),
                        WHITE,
                    );
                    if lease.settled < sim.cfg.lease_payments {
                        let due = (lease.start + (lease.settled + 1) * period).saturating_sub(sim.step);
                        line(&format!("Next payment due in {}", sim.span(due)), GRAY);
                    }
                }
                if let Some(o) = sim.rent_offers.iter().find(|o| o.tile == t) {
                    line(&format!("Offered for rent at {} a payment", o.price), YELLOW);
                }
                if let Some(o) = sim.sale_offers.iter().find(|o| o.tile == t) {
                    line(&format!("For sale at {} coins", o.price), YELLOW);
                }
                let g = &sim.ground[t as usize];
                if g.basket || !g.items.is_empty() {
                    let (f, w) = (g.count(FOOD), g.count(WOOD));
                    let wheat = g.count(WHEAT);
                    let holder = if g.basket { "In a placed basket" } else { "Lying loose" };
                    let mut fert = if g.count(FERT) > 0 { format!(", {} fertilizer", g.count(FERT)) } else { String::new() };
                    for (good, name) in [(IRON, "iron"), (AXE, "axes"), (HOE, "hoes")] {
                        if g.count(good) > 0 {
                            fert += &format!(", {} {name}", g.count(good));
                        }
                    }
                    line(&format!("{holder}: {f} bread, {wheat} wheat, {w} wood{fert} ({}/{})", g.items.len(), g.capacity(&sim.cfg)), WHITE);
                }
                let pile = sim.coin_piles[t as usize];
                if pile > 0 {
                    line(&format!("{pile} coins lying here"), GOLD);
                }
                let here: Vec<u32> = sim.alive.iter().copied().filter(|&o| sim.npcs[o as usize].pos == t).collect();
                if !here.is_empty() {
                    let ids: Vec<String> = here.iter().take(6).map(|o| format!("#{o}")).collect();
                    let more = if here.len() > 6 { format!(" +{}", here.len() - 6) } else { String::new() };
                    line(&format!("People here: {}{more}", ids.join(" ")), WHITE);
                }
            }
            Some(Selected::Market) => {
                line(if sim.cfg.market { "The market (a place: key 0 to remove)" } else { "The market menu (prices and boards)" }, GOLD);
                let cheapest = |list: &[town_sim::sim::LandOffer]| list.iter().map(|o| o.price).min();
                if let Some(p) = cheapest(&sim.rent_offers) {
                    line(&format!("{} plots for rent, cheapest {p} a payment", sim.rent_offers.len()), WHITE);
                }
                if let Some(p) = cheapest(&sim.sale_offers) {
                    line(&format!("{} plots for sale, cheapest {p} coins", sim.sale_offers.len()), WHITE);
                }
                if let Some(r) = sim.loan_offers.iter().map(|o| o.rate).min_by(|a, b| a.total_cmp(b)) {
                    let total: u64 = sim.loan_offers.iter().map(|o| o.amount as u64).sum();
                    line(&format!("{} loan offers ({total} coins), best {:.0}% interest", sim.loan_offers.len(), r * 100.0), WHITE);
                }
                if let Some(w) = sim.job_offers.iter().map(|o| o.wage).max() {
                    line(&format!("{} jobs posted, best wage {w} a food", sim.job_offers.len()), WHITE);
                }
                for good in [FOOD, WHEAT, MEAT, CURED, WOOD, BASKET, IRON, SALT, AXE, HOE, FERT] {
                    let name = GOOD_NAMES[good];
                    if matches!(good, FERT | MEAT) && !sim.cfg.animals {
                        continue;
                    }
                    if sim.cfg.market {
                        let offers = sim.listings.iter().filter(|l| l.good as usize == good);
                        let count = offers.clone().count();
                        match offers.map(|l| l.price).min() {
                            Some(p) => line(&format!("{count} {name} for sale, cheapest {p} coins"), WHITE),
                            None => line(&format!("No {name} for sale"), WHITE),
                        }
                    } else {
                        // The stores' best prices, as the menu shows them.
                        let shelves: usize = sim.stores.iter().map(|&t| sim.shop_stock[t as usize].iter().filter(|u| u.good() == good).count()).sum();
                        let (ask, at) = sim.best_ask[good];
                        let (bid, by) = sim.best_bid[good];
                        let sell = if at != NONE { format!("from {ask}") } else { "none".into() };
                        let buy = if by != NONE { format!("up to {bid}") } else { "no".into() };
                        line(&format!("{name}: {shelves} in stores, sold {sell}, bought {buy}"), WHITE);
                    }
                    let (w, at) = sim.wanted[good];
                    if w > 0 && sim.step - at <= 1_000 {
                        line(&format!("  wanted at {w}"), GRAY);
                    }
                }
            }
            None => line("Click a person or a tile to inspect it", GRAY),
        }

        // The family of whoever is selected (or of the selected tile's owner).
        if let Some(f) = focus_family {
            let fam = sim.families[f as usize];
            let s = sim.family_summary(f);
            line("", WHITE);
            line(&format!("Family {f}  (land outlined in yellow)"), family_color(f, 1.0));
            let origin = if fam.parent_family == NONE {
                "a founding family".to_string()
            } else {
                format!("split from family {} in {}", fam.parent_family, sim.date_at(fam.founded))
            };
            line(&format!("Head #{}, {origin}", fam.head), GRAY);
            line(&format!("Members {} ({} children)", s.members, s.children), WHITE);
            line(&format!("Coins {}   bread {}   wood {}", s.coins, s.food, s.wood), WHITE);
            line(&format!("Baskets {}", s.baskets), WHITE);
            line(&format!("Land {} tiles", s.tiles), WHITE);
            line(&format!("Starved {}   died of old age {}", fam.starved, fam.died_old), WHITE);
            line(
                if fam.defaulted { "Has defaulted on a loan: no lender will lend" } else { "Never defaulted" },
                if fam.defaulted { RED } else { GRAY },
            );
            let renting: usize = sim.alive.iter().filter(|&&i| sim.npcs[i as usize].family == f).map(|&i| sim.npcs[i as usize].rented.len()).sum();
            line(&format!("Renting {renting} plots   (Tab: next plot)"), GRAY);
        }
        if let Some(path) = &shot {
            shot_frames += 1;
            if shot_frames == 3 {
                get_screen_data().export_png(path);
                return;
            }
        }
        next_frame().await
    }
}
