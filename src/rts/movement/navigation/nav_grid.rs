//! Coarse terrain passability grid shared by all flow-field builds.

use bevy::prelude::*;
use std::collections::VecDeque;

use crate::world::static_terrain::StaticTerrainHeights;

/// World units covered by one navigation cell.
pub const CELL_SIZE: f32 = 8.0;
/// Passability samples per cell side (every 2 world units).
const SAMPLES_PER_SIDE: usize = 4;

/// Passability per coarse cell. Built once at startup, shared across async tasks via `Arc`.
pub struct NavGrid {
    /// Cells of the largest connected open area. Pockets cut off by slopes count as slope.
    passable: Vec<bool>,
    /// Index of the nearest passable cell to each cell (itself if passable).
    exits: Vec<usize>,
    pub(super) width: i32,
    world_min: f32,
}

impl NavGrid {
    /// A cell is blocked if any 2-unit sample inside it is impassable terrain.
    pub fn from_terrain(terrain: &StaticTerrainHeights, world_size: f32) -> Self {
        let width = (world_size / CELL_SIZE) as i32;
        let world_min = -world_size * 0.5;
        let sample_step = CELL_SIZE / SAMPLES_PER_SIDE as f32;
        let passable = (0..width * width)
            .map(|i| {
                let (x0, z0) = (world_min + (i % width) as f32 * CELL_SIZE, world_min + (i / width) as f32 * CELL_SIZE);
                (0..SAMPLES_PER_SIDE * SAMPLES_PER_SIDE).all(|s| {
                    let wx = x0 + ((s % SAMPLES_PER_SIDE) as f32 + 0.5) * sample_step;
                    let wz = z0 + ((s / SAMPLES_PER_SIDE) as f32 + 0.5) * sample_step;
                    terrain.is_passable(wx, wz)
                })
            })
            .collect();
        Self::new(passable, width, world_min)
    }

    /// Grid from explicit passability (row-major, `width` × `width`), for tests.
    #[cfg(test)]
    pub(super) fn from_cells(passable: Vec<bool>, width: i32, world_min: f32) -> Self {
        Self::new(passable, width, world_min)
    }

    fn new(passable: Vec<bool>, width: i32, world_min: f32) -> Self {
        let mut grid = Self { passable, exits: Vec::new(), width, world_min };
        let main_area = grid.largest_area();
        grid.passable.fill(false);
        for &cell in &main_area {
            grid.passable[cell] = true;
        }
        grid.exits = grid.find_exits(main_area);
        grid
    }

    /// The largest set of orthogonally connected passable cells.
    fn largest_area(&self) -> Vec<usize> {
        let mut is_visited = vec![false; self.passable.len()];
        let mut largest = Vec::new();
        for start in 0..self.passable.len() {
            if !self.passable[start] || is_visited[start] { continue }
            is_visited[start] = true;
            let mut area = vec![start];
            let mut next = 0;
            while let Some(&index) = area.get(next) {
                next += 1;
                for step in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
                    let neighbor = self.cell_at(index) + step;
                    if self.is_passable(neighbor) && !is_visited[self.index(neighbor)] {
                        is_visited[self.index(neighbor)] = true;
                        area.push(self.index(neighbor));
                    }
                }
            }
            if area.len() > largest.len() { largest = area }
        }
        largest
    }

    /// Spreads outward from the `open` cells, so every cell learns its nearest one.
    fn find_exits(&self, open: Vec<usize>) -> Vec<usize> {
        let mut exits: Vec<usize> = (0..self.passable.len()).collect();
        let mut is_reached = self.passable.clone();
        let mut frontier = VecDeque::from(open);
        while let Some(index) = frontier.pop_front() {
            for step in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y, IVec2::ONE, IVec2::NEG_ONE, IVec2::new(1, -1), IVec2::new(-1, 1)] {
                let neighbor = self.cell_at(index) + step;
                if self.contains(neighbor) && !is_reached[self.index(neighbor)] {
                    is_reached[self.index(neighbor)] = true;
                    exits[self.index(neighbor)] = exits[index];
                    frontier.push_back(self.index(neighbor));
                }
            }
        }
        exits
    }

    /// The nearest passable cell to `cell`.
    pub fn exit_of(&self, cell: IVec2) -> IVec2 {
        self.cell_at(self.exits[self.index(cell)])
    }

    fn cell_at(&self, index: usize) -> IVec2 {
        IVec2::new(index as i32 % self.width, index as i32 / self.width)
    }

    pub fn cell_of(&self, pos: Vec3) -> Option<IVec2> {
        let cell = IVec2::new(
            ((pos.x - self.world_min) / CELL_SIZE).floor() as i32,
            ((pos.z - self.world_min) / CELL_SIZE).floor() as i32,
        );
        self.contains(cell).then_some(cell)
    }

    pub fn cell_center(&self, cell: IVec2) -> Vec2 {
        Vec2::new(
            self.world_min + (cell.x as f32 + 0.5) * CELL_SIZE,
            self.world_min + (cell.y as f32 + 0.5) * CELL_SIZE,
        )
    }

    pub(super) fn contains(&self, cell: IVec2) -> bool {
        cell.x >= 0 && cell.y >= 0 && cell.x < self.width && cell.y < self.width
    }

    pub(super) fn index(&self, cell: IVec2) -> usize {
        (cell.y * self.width + cell.x) as usize
    }

    pub fn is_passable(&self, cell: IVec2) -> bool {
        self.contains(cell) && self.passable[self.index(cell)]
    }
}
