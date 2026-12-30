//! Shared flow fields: one Dijkstra search per move order, sampled by every unit in it.

use bevy::prelude::*;
use hashbrown::{HashMap, HashSet};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;

use super::nav_grid::NavGrid;

const ORTHOGONAL_COST: u32 = 10;
const DIAGONAL_COST: u32 = 14;
const NEIGHBORS: [(i32, i32, u32); 8] = [
    (1, 0, ORTHOGONAL_COST), (-1, 0, ORTHOGONAL_COST), (0, 1, ORTHOGONAL_COST), (0, -1, ORTHOGONAL_COST),
    (1, 1, DIAGONAL_COST), (1, -1, DIAGONAL_COST), (-1, 1, DIAGONAL_COST), (-1, -1, DIAGONAL_COST),
];
/// Slopes cost this many times more to cross, so routes only use them when nothing else reaches the goal.
const SLOPE_COST: u32 = 100;
/// The search runs this much past the last start, so units jostled off their route stay on the map.
const SEARCH_MARGIN: u32 = 15 * ORTHOGONAL_COST;

/// Cost-to-goal for every cell the search reached. Sparse, so short trips stay cheap.
pub struct FlowField {
    costs: HashMap<usize, u32>,
    grid: Arc<NavGrid>,
}

impl FlowField {
    /// Dijkstra outward from `goal` until every start, or the nearest open ground to it, is reached.
    pub fn build(grid: Arc<NavGrid>, goal: Vec3, starts: &[Vec3]) -> Self {
        let mut costs = HashMap::new();
        let Some(goal_cell) = grid.cell_of(goal) else { return Self { costs, grid } };
        let mut remaining: HashSet<usize> = starts.iter().filter_map(|&s| grid.cell_of(s)).map(|c| grid.index(grid.exit_of(c))).collect();
        let mut limit = u32::MAX;
        let mut open = BinaryHeap::from([Reverse((0u32, goal_cell.x, goal_cell.y))]);
        costs.insert(grid.index(goal_cell), 0);
        while let Some(Reverse((cost, x, z))) = open.pop() {
            let cell = IVec2::new(x, z);
            if costs.get(&grid.index(cell)).is_some_and(|&best| cost > best) {
                continue;
            }
            if remaining.remove(&grid.index(cell)) && remaining.is_empty() {
                limit = cost + SEARCH_MARGIN;
            }
            if cost > limit {
                break;
            }
            for (next, step) in neighbors(&grid, cell) {
                // Charged for the cell being left on the way to the goal.
                let next_cost = cost + if grid.is_passable(next) { step } else { step * SLOPE_COST };
                let entry = costs.entry(grid.index(next)).or_insert(u32::MAX);
                if next_cost < *entry {
                    *entry = next_cost;
                    open.push(Reverse((next_cost, next.x, next.y)));
                }
            }
        }
        Self { costs, grid }
    }

    /// Downhill direction at `pos`, or `None` at the goal / outside the field.
    /// `preference` (length below 1) favours the cheaper neighbors lying along it, so each
    /// unit can take its own branch while still always heading downhill.
    /// On slopes the search didn't reach, heads for the nearest open ground.
    pub fn direction(&self, pos: Vec3, preference: Vec2) -> Option<Vec3> {
        let cell = self.grid.cell_of(pos)?;
        if self.costs.contains_key(&self.grid.index(cell)) {
            return self.downhill(cell, preference);
        }
        let exit = self.grid.exit_of(cell);
        let center = self.grid.cell_center(exit);
        (exit != cell).then(|| Vec3::new(center.x - pos.x, 0.0, center.y - pos.z).normalize_or_zero())
    }

    /// Average of the directions to every cheaper neighbor, weighted by how steeply cost drops
    /// and by `preference`. It depends only on the cell, not the unit's spot in it, so units
    /// sharing a cell travel side by side instead of all converging on the same point.
    /// On a slope it is just the steepest one, as opposite ways off a ridge would cancel out.
    fn downhill(&self, cell: IVec2, preference: Vec2) -> Option<Vec3> {
        let own = self.costs.get(&self.grid.index(cell)).copied()?;
        let ways = neighbors(&self.grid, cell).filter_map(|(next, step)| {
            let cost = *self.costs.get(&self.grid.index(next))?;
            let drop = own.checked_sub(cost).filter(|&d| d > 0)?;
            Some((next - cell).as_vec2().normalize() * drop as f32 / step as f32)
        });
        let way: Vec2 = if self.grid.is_passable(cell) {
            ways.map(|way| way * (1.0 + preference.dot(way.normalize()))).sum()
        } else {
            ways.max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))?
        };
        let dir = way.try_normalize()?;
        Some(Vec3::new(dir.x, 0.0, dir.y))
    }
}

/// The 8 cells around `cell`; diagonals between open cells can't cut across a slope's corner.
fn neighbors(grid: &NavGrid, cell: IVec2) -> impl Iterator<Item = (IVec2, u32)> + '_ {
    NEIGHBORS.iter().filter_map(move |&(dx, dz, cost)| {
        let next = cell + IVec2::new(dx, dz);
        let is_open = |c: IVec2| grid.is_passable(c);
        let cuts_corner = is_open(cell) && is_open(next) && !(is_open(cell + IVec2::new(dx, 0)) && is_open(cell + IVec2::new(0, dz)));
        (grid.contains(next) && !cuts_corner).then_some((next, cost))
    })
}

/// True if the straight segment between two points crosses only passable cells.
pub fn has_clear_line(grid: &NavGrid, from: Vec3, to: Vec3) -> bool {
    let delta = Vec2::new(to.x - from.x, to.z - from.z);
    let samples = (delta.length() / (super::nav_grid::CELL_SIZE * 0.5)).ceil() as usize;
    (0..=samples).all(|i| {
        let t = i as f32 / samples.max(1) as f32;
        let point = from + Vec3::new(delta.x * t, 0.0, delta.y * t);
        grid.cell_of(point).is_some_and(|c| grid.is_passable(c))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rts::movement::navigation::nav_grid::CELL_SIZE;

    /// 20×20 grid with a wall along x = 10, open only at z = 18.
    fn walled_grid() -> Arc<NavGrid> {
        let width = 20;
        let passable = (0..width * width).map(|i| i % width != 10 || i / width == 18).collect();
        Arc::new(NavGrid::from_cells(passable, width, 0.0))
    }

    fn world(cell: IVec2) -> Vec3 {
        Vec3::new((cell.x as f32 + 0.5) * CELL_SIZE, 0.0, (cell.y as f32 + 0.5) * CELL_SIZE)
    }

    #[test]
    fn units_route_through_the_gap_without_entering_walls() {
        let grid = walled_grid();
        let goal = world(IVec2::new(17, 2));
        // Off-centre starts and per-unit preferences must never lead into a wall.
        let starts = [(Vec3::ZERO, Vec2::ZERO), (Vec3::new(3.0, 0.0, -3.0), Vec2::Y * 0.9), (Vec3::new(-3.0, 0.0, 3.0), Vec2::NEG_X * 0.9)];
        for (offset, preference) in starts {
            let start = world(IVec2::new(2, 2)) + offset;
            let field = FlowField::build(Arc::clone(&grid), goal, &[start]);
            let mut pos = start;
            for _ in 0..2000 {
                let Some(dir) = field.direction(pos, preference) else { break };
                pos += dir * CELL_SIZE * 0.25;
                assert!(grid.cell_of(pos).is_some_and(|c| grid.is_passable(c)), "entered a wall at {pos:?}");
            }
            assert_eq!(grid.cell_of(pos), grid.cell_of(goal), "did not reach the goal cell");
        }
    }

    #[test]
    fn units_get_onto_slopes_and_out_of_pockets() {
        // The only open cell in a sloped area, x and z 10 to 16, is a pocket at its centre.
        let is_open = |x: i32, z: i32| !((10..=16).contains(&x) && (10..=16).contains(&z)) || (x, z) == (13, 13);
        let grid = Arc::new(NavGrid::from_cells((0..400).map(|i| is_open(i % 20, i / 20)).collect(), 20, 0.0));
        let (ground, pocket, slope) = (world(IVec2::new(3, 5)), world(IVec2::new(13, 13)), world(IVec2::new(12, 14)));
        for (start, goal) in [(pocket, ground), (slope, ground), (ground, pocket), (ground, slope)] {
            let field = FlowField::build(Arc::clone(&grid), goal, &[start]);
            let mut pos = start;
            for _ in 0..200 {
                let Some(dir) = field.direction(pos, Vec2::ZERO) else { break };
                pos += dir * CELL_SIZE * 0.25;
            }
            assert_eq!(grid.cell_of(pos), grid.cell_of(goal), "stuck between {start:?} and {goal:?}");
        }
    }

    #[test]
    fn clear_line_detects_walls() {
        let grid = walled_grid();
        assert!(has_clear_line(&grid, world(IVec2::new(2, 2)), world(IVec2::new(8, 15))));
        assert!(!has_clear_line(&grid, world(IVec2::new(2, 2)), world(IVec2::new(17, 2))));
    }
}
