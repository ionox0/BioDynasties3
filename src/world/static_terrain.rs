//! Static Preloaded Terrain System
//! 
//! Simple, efficient terrain system designed specifically for RTS games.
//! Preloads the entire map at startup for instant camera response and zero lag.

use bevy::ecs::system::SystemParam;
use bevy::math::Vec3Swizzles;
use bevy::prelude::*;
use noise::{NoiseFn, Perlin};
use rand::random;
use super::triplanar_mapping::SimpleMaterial;
use tracing::instrument;
use crate::levels::Level;
use crate::core::constants::movement::TERRAIN_SIZE;
use super::fog_of_war::FogOfWar;
use crate::scene::BASE_SPAWNS;

/// How a level's land is formed. Heights are in world units; ground above 36 is impassable.
#[derive(Debug, Clone, Copy)]
pub struct TerrainShape {
    /// Rolling ground across the whole map.
    pub hill_height: f32,
    pub hill_size: f32,
    /// How many times longer hills are north to south; high values make dunes.
    pub stretch: f32,
    /// Height of winding lines across the map; negative values cut gullies.
    pub crease_height: f32,
    /// Raised blocks of land that armies must go around.
    pub mesa_height: f32,
    pub mesa_size: f32,
    /// How rare mesas are: 0 covers half the map, 0.5 almost none of it.
    pub mesa_level: f32,
    /// How gradually mesas rise: 0.05 gives cliffs and flat tops, 0.4 gives rounded hills.
    pub mesa_edge: f32,
    /// Height of small bumps.
    pub roughness: f32,
}

impl TerrainShape {
    fn height_at(&self, noise: &Perlin, x: f32, z: f32) -> f32 {
        // Values around -1 to 1 that vary over `size` units; `layer` picks an independent pattern.
        let sample = |x: f32, z: f32, size: f32, layer: f32| noise.get([f64::from(x / size + layer), f64::from(z / size + layer)]) as f32;
        // Bending the coordinates breaks up straight dunes and round mesas.
        let bend = 70.0;
        let (x, z) = (x + sample(x, z, 260.0, 11.3) * bend, z + sample(x, z, 260.0, 23.7) * bend);

        let hills = sample(x, z / self.stretch, self.hill_size, 0.0) * self.hill_height;
        let creases = (1.0 - sample(x, z, 650.0, 101.3).abs() * 9.0).max(0.0) * self.crease_height;
        let mesas = ((sample(x, z, self.mesa_size, 207.9) - self.mesa_level) / self.mesa_edge).clamp(0.0, 1.0);
        let mesas = mesas * mesas * (3.0 - 2.0 * mesas) * self.mesa_height;
        let bumps = (sample(x, z, 100.0, 301.1) + sample(x, z, 45.0, 407.5) * 0.5) * self.roughness;
        hills + creases + mesas + bumps
    }
}

// Shared constants for texture and navigation consistency
// These heights determine both texture selection and terrain passability
pub const ROCKY_TERRAIN_HEIGHT_THRESHOLD: f32 = 36.0;      // Above this = rocky_terrain (IMPASSABLE)



const NORMAL_GRID_RESOLUTION: usize = 256;

/// Precomputed terrain normals on a 256×256 grid — O(1) lookup at runtime.
#[derive(Resource)]
pub struct TerrainNormals {
    normals: Vec<Vec3>,
    terrain_size: f32,
}

impl TerrainNormals {
    fn build(terrain: &StaticTerrainHeights) -> Self {
        let res = NORMAL_GRID_RESOLUTION;
        let size = TERRAIN_SIZE;
        let step = size * 2.0 / (res - 1) as f32;
        let mut normals = Vec::with_capacity(res * res);
        for z in 0..res {
            for x in 0..res {
                let wx = -size + x as f32 * step;
                let wz = -size + z as f32 * step;
                normals.push(Vec3::from(calculate_terrain_normal(wx, wz, step, terrain)));
            }
        }
        Self { normals, terrain_size: size }
    }

    pub fn get_normal(&self, x: f32, z: f32) -> Vec3 {
        let res = NORMAL_GRID_RESOLUTION;
        let t = self.terrain_size;
        let ix = ((x + t) / (t * 2.0) * (res - 1) as f32).clamp(0.0, (res - 1) as f32) as usize;
        let iz = ((z + t) / (t * 2.0) * (res - 1) as f32).clamp(0.0, (res - 1) as f32) as usize;
        self.normals[iz * res + ix]
    }
}

/// Level ground around each base, and how far out the land takes its full shape.
const BASE_CLEARING: (f32, f32) = (170.0, 340.0);

/// 0 on the level ground around a base, rising to 1 where the land takes its full shape.
fn wildness(x: f32, z: f32) -> f32 {
    let to_base = BASE_SPAWNS.map(|base| base.xz().distance(Vec2::new(x, z))).into_iter().fold(f32::MAX, f32::min);
    let t = ((to_base - BASE_CLEARING.0) / (BASE_CLEARING.1 - BASE_CLEARING.0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Random maps to try before giving up on finding one that connects every base.
const MAX_MAP_ATTEMPTS: usize = 100;

pub struct StaticTerrainPlugin;

impl Plugin for StaticTerrainPlugin {
    #[instrument(skip_all)]
    fn build(&self, app: &mut App) {
        let shape = app.world().resource::<Level>().shape;
        let (seed, terrain) = std::iter::repeat_with(random::<u32>)
            .take(MAX_MAP_ATTEMPTS)
            .map(|seed| (seed, StaticTerrainHeights::from_seed(seed, &shape)))
            .find(|(_, terrain)| terrain.connects_bases())
            .expect("the level's terrain shape should leave a path between the bases");
        info!("Map seed: {seed}");
        let normals = TerrainNormals::build(&terrain);
        app.insert_resource(terrain)
            .insert_resource(normals)
            .add_event::<TerrainTextureSelected>()
            .add_systems(Startup, spawn_terrain_mesh)
            .add_systems(Update, (apply_terrain_texture, generate_terrain_mipmaps));
    }
}

/// Which part of the terrain a texture applies to.
#[derive(Clone, Copy, Debug)]
pub enum TerrainLayer {
    Low,
    Patch,
    High,
    Cliff,
}

/// Request to swap the texture of one terrain layer.
#[derive(Event)]
pub struct TerrainTextureSelected {
    pub layer: TerrainLayer,
    pub path: String,
}

/// Gives the terrain's active textures a mip chain once loaded; Bevy doesn't generate mips for JPG/WebP,
/// and without them zoomed-out sampling thrashes the GPU texture cache.
fn generate_terrain_mipmaps(
    terrain: Query<&MeshMaterial3d<SimpleMaterial>>,
    materials: Res<Assets<SimpleMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let textures = terrain
        .iter()
        .filter_map(|handle| materials.get(handle))
        .flat_map(|material| [&material.high_texture, &material.low_texture, &material.patch_texture, &material.cliff_texture].map(Handle::id));
    for id in textures {
        let is_missing_mips = images.get(id).is_some_and(|image| image.texture_descriptor.mip_level_count == 1);
        if !is_missing_mips {
            continue;
        }
        if let Some(image) = images.get_mut(id) {
            build_mip_chain(image);
        }
    }
}

/// Appends 2×2 box-filtered mip levels down to 1×1 (levels are stored back to back in `data`).
fn build_mip_chain(image: &mut Image) {
    use bevy::render::render_resource::TextureFormat;
    if !matches!(image.texture_descriptor.format, TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm) {
        return;
    }
    let (mut width, mut height) = (image.width(), image.height());
    let (mut level_start, mut level_count) = (0, 1);
    while width > 1 || height > 1 {
        let level = downsample_rgba8(&image.data[level_start..], width, height);
        level_start = image.data.len();
        image.data.extend(level);
        (width, height) = ((width / 2).max(1), (height / 2).max(1));
        level_count += 1;
    }
    image.texture_descriptor.mip_level_count = level_count;
}

fn downsample_rgba8(source: &[u8], width: u32, height: u32) -> Vec<u8> {
    let (width, height) = (width as usize, height as usize);
    let (out_width, out_height) = ((width / 2).max(1), (height / 2).max(1));
    let texel = |x: usize, y: usize, channel: usize| u32::from(source[(y.min(height - 1) * width + x.min(width - 1)) * 4 + channel]);
    let mut output = Vec::with_capacity(out_width * out_height * 4);
    for y in 0..out_height {
        for x in 0..out_width {
            for channel in 0..4 {
                let (sx, sy) = (x * 2, y * 2);
                let sum = texel(sx, sy, channel) + texel(sx + 1, sy, channel) + texel(sx, sy + 1, channel) + texel(sx + 1, sy + 1, channel);
                output.push(((sum + 2) / 4) as u8);
            }
        }
    }
    output
}

/// Applies texture selections to the terrain material.
fn apply_terrain_texture(
    mut events: EventReader<TerrainTextureSelected>,
    terrain: Query<&MeshMaterial3d<SimpleMaterial>>,
    mut materials: ResMut<Assets<SimpleMaterial>>,
    asset_server: Res<AssetServer>,
) {
    for event in events.read() {
        for handle in &terrain {
            let Some(material) = materials.get_mut(handle) else { continue };
            let texture = asset_server.load(&event.path);
            match event.layer {
                TerrainLayer::Low => material.low_texture = texture,
                TerrainLayer::Patch => material.patch_texture = texture,
                TerrainLayer::High => material.high_texture = texture,
                TerrainLayer::Cliff => material.cliff_texture = texture,
            }
        }
    }
}

/// Vertices per side of the terrain mesh and the baked height grid (they share one lattice).
pub const HEIGHT_GRID_RESOLUTION: usize = 256;

/// Terrain heights baked once from noise at the mesh vertices.
/// Lookups interpolate the same triangles the mesh renders, so units sit exactly on the visible surface.
#[derive(Resource, Debug)]
pub struct StaticTerrainHeights {
    heights: Vec<f32>,
}

impl StaticTerrainHeights {
    pub fn from_seed(seed: u32, shape: &TerrainShape) -> Self {
        let noise = Perlin::new(seed);
        let res = HEIGHT_GRID_RESOLUTION;
        let step = height_grid_step();
        let heights = (0..res * res)
            .map(|i| {
                let (x, z) = ((i % res) as f32 * step - TERRAIN_SIZE, (i / res) as f32 * step - TERRAIN_SIZE);
                shape.height_at(&noise, x, z) * wildness(x, z)
            })
            .collect();
        Self { heights }
    }

    fn vertex(&self, x: usize, z: usize) -> f32 {
        self.heights[z * HEIGHT_GRID_RESOLUTION + x]
    }

    /// Terrain height at any world position, interpolated across the mesh triangle containing it.
    pub fn get_height(&self, x: f32, z: f32) -> f32 {
        let last = (HEIGHT_GRID_RESOLUTION - 1) as f32;
        let gx = ((x + TERRAIN_SIZE) / height_grid_step()).clamp(0.0, last - 1e-3);
        let gz = ((z + TERRAIN_SIZE) / height_grid_step()).clamp(0.0, last - 1e-3);
        let (ix, iz) = (gx as usize, gz as usize);
        let (fx, fz) = (gx.fract(), gz.fract());
        // Mesh splits each quad along the bottom-right → top-left diagonal.
        let bottom_left = self.vertex(ix, iz);
        let bottom_right = self.vertex(ix + 1, iz);
        let top_left = self.vertex(ix, iz + 1);
        let top_right = self.vertex(ix + 1, iz + 1);
        if fx + fz <= 1.0 {
            bottom_left + (bottom_right - bottom_left) * fx + (top_left - bottom_left) * fz
        } else {
            top_right + (top_left - top_right) * (1.0 - fx) + (bottom_right - top_right) * (1.0 - fz)
        }
    }
    
    /// Check if a position is passable for unit movement
    pub fn is_passable(&self, x: f32, z: f32) -> bool {
        self.get_height(x, z) <= ROCKY_TERRAIN_HEIGHT_THRESHOLD
    }

    /// Whether units can walk between all the bases.
    fn connects_bases(&self) -> bool {
        const QUADS: usize = HEIGHT_GRID_RESOLUTION - 1;
        let is_open = |x: usize, z: usize| {
            [(x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1)].iter().all(|&(x, z)| self.vertex(x, z) <= ROCKY_TERRAIN_HEIGHT_THRESHOLD)
        };
        let [start, others @ ..] = BASE_SPAWNS.map(|base| {
            let grid = (base.xz() + TERRAIN_SIZE) / height_grid_step();
            (grid.x as usize, grid.y as usize)
        });
        let mut is_reached = vec![false; QUADS * QUADS];
        let mut frontier = vec![start];
        while let Some((x, z)) = frontier.pop() {
            if x >= QUADS || z >= QUADS || is_reached[z * QUADS + x] || !is_open(x, z) { continue; }
            is_reached[z * QUADS + x] = true;
            frontier.extend([(x + 1, z), (x.wrapping_sub(1), z), (x, z + 1), (x, z.wrapping_sub(1))]);
        }
        others.iter().all(|&(x, z)| is_reached[z * QUADS + x])
    }

    /// Searches outward from `origin` in 50-unit rings until a passable cell is found.
    /// Returns the original point if it is already passable.
    pub fn find_passable_near(&self, origin: Vec2) -> Vec2 {
        const STEP: f32 = 50.0;
        const MAX_RING: i32 = 40; // up to 2 000 units away
        if self.is_passable(origin.x, origin.y) {
            return origin;
        }
        for ring in 1..=MAX_RING {
            for dx in -ring..=ring {
                for dz in -ring..=ring {
                    if dx.abs() != ring && dz.abs() != ring { continue; }
                    let x = origin.x + dx as f32 * STEP;
                    let z = origin.y + dz as f32 * STEP;
                    if self.is_passable(x, z) {
                        return Vec2::new(x, z);
                    }
                }
            }
        }
        origin
    }
}


#[derive(SystemParam)]
struct TerrainAssets<'w> {
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<SimpleMaterial>>,
    server: Res<'w, AssetServer>,
}

/// Spawns the heightfield terrain mesh with the level's ground textures.
#[instrument(skip_all)]
fn spawn_terrain_mesh(
    mut commands: Commands,
    mut assets: TerrainAssets,
    terrain_heights: Res<StaticTerrainHeights>,
    level: Res<Level>,
    fog: Res<FogOfWar>,
) {
    let mesh = generate_heightfield_mesh(TERRAIN_SIZE * 2.0, &terrain_heights);
    let material = SimpleMaterial {
        high_texture: assets.server.load(level.high_texture),
        low_texture: assets.server.load(level.low_texture),
        patch_texture: assets.server.load(level.patch_texture),
        cliff_texture: assets.server.load(level.cliff_texture),
        fog_of_war: fog.image.clone(),
    };
    commands.spawn((
        Mesh3d(assets.meshes.add(mesh)),
        MeshMaterial3d(assets.materials.add(material)),
        Transform::default(),
        Name::new("Terrain"),
    ));
}

/// Heightfield mesh on the shared height-grid lattice. Vertex colours mark passability
/// (green passable, red blocked) for the triplanar shader.
#[instrument(skip_all)]
fn generate_heightfield_mesh(terrain_size: f32, terrain_heights: &StaticTerrainHeights) -> Mesh {
    use bevy::render::mesh::{Indices, PrimitiveTopology};
    use bevy::render::render_asset::RenderAssetUsages;
    const TEXTURE_SCALE: f32 = 0.01; // UV units per world unit

    let resolution = HEIGHT_GRID_RESOLUTION;
    let step = terrain_size / (resolution - 1) as f32;
    let points: Vec<(f32, f32)> = (0..resolution * resolution)
        .map(|i| ((i % resolution) as f32 * step - terrain_size * 0.5, (i / resolution) as f32 * step - terrain_size * 0.5))
        .collect();
    let positions: Vec<[f32; 3]> = points.iter().map(|&(x, z)| [x, terrain_heights.get_height(x, z), z]).collect();
    let normals: Vec<[f32; 3]> = points.iter().map(|&(x, z)| calculate_terrain_normal(x, z, step, terrain_heights)).collect();
    let uvs: Vec<[f32; 2]> = points.iter().map(|&(x, z)| [x * TEXTURE_SCALE, z * TEXTURE_SCALE]).collect();
    let colors: Vec<[f32; 4]> = points
        .iter()
        .map(|&(x, z)| if terrain_heights.is_passable(x, z) { [0.2, 1.0, 0.2, 1.0] } else { [1.0, 0.2, 0.2, 1.0] })
        .collect();

    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(grid_triangle_indices(resolution as u32)));
    mesh
}

/// Two triangles per grid quad, split along the bottom-right → top-left diagonal
/// (`StaticTerrainHeights::get_height` interpolates the same triangles).
fn grid_triangle_indices(resolution: u32) -> Vec<u32> {
    (0..resolution - 1)
        .flat_map(|z| (0..resolution - 1).map(move |x| z * resolution + x))
        .flat_map(|bottom_left| {
            let (bottom_right, top_left) = (bottom_left + 1, bottom_left + resolution);
            [bottom_left, top_left, bottom_right, bottom_right, top_left, top_left + 1]
        })
        .collect()
}

/// Calculate smooth terrain normal using neighboring heights
fn calculate_terrain_normal(x: f32, z: f32, step: f32, terrain_heights: &StaticTerrainHeights) -> [f32; 3] {
    // Sample neighboring heights for normal calculation
    let h_left = terrain_heights.get_height(x - step, z);
    let h_right = terrain_heights.get_height(x + step, z);
    let h_down = terrain_heights.get_height(x, z - step);
    let h_up = terrain_heights.get_height(x, z + step);
    
    // Calculate gradients
    let dx = (h_right - h_left) / (2.0 * step);
    let dz = (h_up - h_down) / (2.0 * step);
    
    // Normal vector (cross product of tangent vectors)
    let normal = Vec3::new(-dx, 1.0, -dz).normalize();
    [normal.x, normal.y, normal.z]
}



fn height_grid_step() -> f32 {
    TERRAIN_SIZE * 2.0 / (HEIGHT_GRID_RESOLUTION - 1) as f32
}
