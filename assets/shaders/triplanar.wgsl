#import bevy_pbr::{
    forward_io::VertexOutput,
    mesh_view_bindings::{fog, lights, view},
    pbr_functions::apply_fog,
    shadows::fetch_directional_shadow,
}

// Highland, lowland, lowland patches, and steep highland slopes.
@group(2) @binding(0) var high_texture: texture_2d<f32>;
@group(2) @binding(1) var ground_sampler: sampler;
@group(2) @binding(2) var low_texture: texture_2d<f32>;
@group(2) @binding(3) var patch_texture: texture_2d<f32>;
@group(2) @binding(4) var cliff_texture: texture_2d<f32>;
// Brightness of the ground under the fog of war, stretched over the whole map.
@group(2) @binding(5) var fog_of_war: texture_2d<f32>;

// Matches `MAP_SIZE * 2` in the game's constants.
const MAP_WIDTH: f32 = 6000.0;

fn hash22(p: vec2<f32>) -> vec2<f32> {
    let q = vec2<f32>(dot(p, vec2<f32>(127.1, 311.7)), dot(p, vec2<f32>(269.5, 183.3)));
    return fract(sin(q) * 43758.5453);
}

// Smooth random values in [0, 1], one bump per unit of `p`.
fn value_noise(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let bottom = mix(hash22(cell).x, hash22(cell + vec2<f32>(1.0, 0.0)).x, u.x);
    let top = mix(hash22(cell + vec2<f32>(0.0, 1.0)).x, hash22(cell + vec2<f32>(1.0, 1.0)).x, u.x);
    return mix(bottom, top, u.y);
}

// Large blobs with ragged edges, in [0, 1].
fn layered_noise(p: vec2<f32>) -> f32 {
    return value_noise(p) * 0.6 + value_noise(p * 2.7 + 17.0) * 0.27 + value_noise(p * 9.1 + 43.0) * 0.13;
}

// A point on one projection plane, with its screen-space derivatives.
struct Plane {
    uv: vec2<f32>,
    dx: vec2<f32>,
    dy: vec2<f32>,
}

// Sample with a random rotation and offset chosen per hex cell, so no two cells repeat.
fn sample_cell(texture: texture_2d<f32>, plane: Plane, cell: vec2<f32>) -> vec3<f32> {
    let h = hash22(cell);
    let angle = h.x * 6.2831853;
    let rotation = mat2x2<f32>(vec2<f32>(cos(angle), sin(angle)), vec2<f32>(-sin(angle), cos(angle)));
    // Bevy samplers clamp by default, so wrap manually; unwrapped derivatives keep mip selection seamless.
    return textureSampleGrad(texture, ground_sampler, fract(rotation * plane.uv + h * 10.0), rotation * plane.dx, rotation * plane.dy).rgb;
}

// Hex tiling (Heitz & Neyret / Mikkelsen): blend three randomised samples from the
// surrounding triangle-grid vertices to hide seams and repetition.
fn sample_tiled(texture: texture_2d<f32>, plane: Plane) -> vec3<f32> {
    let hex_cells_per_tile = 2.0;
    let skewed = mat2x2<f32>(vec2<f32>(1.0, 0.0), vec2<f32>(-0.57735027, 1.15470054)) * (plane.uv * hex_cells_per_tile * 1.7320508);
    let base = floor(skewed);
    let f = fract(skewed);
    let z = 1.0 - f.x - f.y;
    var weights = vec3<f32>(z, f.y, f.x);
    var v1 = base;
    var v2 = base + vec2<f32>(0.0, 1.0);
    var v3 = base + vec2<f32>(1.0, 0.0);
    if z <= 0.0 {
        weights = vec3<f32>(-z, 1.0 - f.y, 1.0 - f.x);
        v1 = base + vec2<f32>(1.0, 1.0);
        v2 = base + vec2<f32>(1.0, 0.0);
        v3 = base + vec2<f32>(0.0, 1.0);
    }
    // Sharpen weights so blends stay crisp instead of washing out contrast.
    let sharpened = pow(weights, vec3<f32>(3.0));
    let w = sharpened / (sharpened.x + sharpened.y + sharpened.z);
    return sample_cell(texture, plane, v1) * w.x
         + sample_cell(texture, plane, v2) * w.y
         + sample_cell(texture, plane, v3) * w.z;
}

// Project the texture along each axis and blend by how much the surface faces it.
fn sample_triplanar(texture: texture_2d<f32>, pos: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>, weights: vec3<f32>) -> vec3<f32> {
    return sample_tiled(texture, Plane(pos.yz, dx.yz, dy.yz)) * weights.x
         + sample_tiled(texture, Plane(pos.xz, dx.xz, dy.xz)) * weights.y
         + sample_tiled(texture, Plane(pos.xy, dx.xy, dy.xy)) * weights.z;
}

// Only layers that show here are sampled, so extra textures cost little.
fn ground_color(world_pos: vec3<f32>, normal: vec3<f32>) -> vec3<f32> {
    let pos = world_pos * 0.01; // Texture tiles per world unit
    let dx = dpdx(pos);
    let dy = dpdy(pos);
    let facing = abs(normal);
    let weights = facing / (facing.x + facing.y + facing.z);

    // Hills above 36 block movement, so they always look different from the lowland.
    let highness = smoothstep(20.0, 36.0, world_pos.y);
    var color = vec3<f32>(0.0);
    if highness < 1.0 {
        let patchiness = smoothstep(0.52, 0.6, layered_noise(world_pos.xz / 380.0));
        var low = vec3<f32>(0.0);
        if patchiness < 1.0 { low += sample_triplanar(low_texture, pos, dx, dy, weights) * (1.0 - patchiness); }
        if patchiness > 0.0 { low += sample_triplanar(patch_texture, pos, dx, dy, weights) * patchiness; }
        color += low * (1.0 - highness);
    }
    if highness > 0.0 {
        let steepness = smoothstep(0.88, 0.78, normal.y);
        var high = vec3<f32>(0.0);
        if steepness < 1.0 { high += sample_triplanar(high_texture, pos, dx, dy, weights) * (1.0 - steepness); }
        if steepness > 0.0 { high += sample_triplanar(cliff_texture, pos, dx, dy, weights) * steepness; }
        color += high * highness;
    }

    // Slow drifts in brightness and warmth keep wide areas from looking uniform.
    let brightness = mix(0.78, 1.22, layered_noise(world_pos.xz / 900.0 + 91.0));
    let warmth = (value_noise(world_pos.xz / 700.0 + 37.0) - 0.5) * 0.16;
    return color * brightness * vec3<f32>(1.0 + warmth, 1.0, 1.0 - warmth);
}

// A light's colour without its brightness.
fn tint(color: vec3<f32>) -> vec3<f32> {
    return color / max(max(color.r, color.g), max(color.b, 0.0001));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let world_normal = normalize(in.world_normal);

    // Shadows cast by units, buildings and hills block part of the sun (light 0)
    let view_z = (view.view_from_world * in.world_position).z;
    let sunlight = mix(1.0, fetch_directional_shadow(0u, in.world_position, world_normal, view_z), 0.8);
    let sun = lights.directional_lights[0];
    let light_factor = max(0.0, dot(world_normal, sun.direction_to_light));
    let ambient_level = 0.2375; // Raised so terrain stays light and units stand out
    let diffuse_strength = 0.775;
    let shading = tint(lights.ambient_color.rgb) * ambient_level + tint(sun.color.rgb) * diffuse_strength * light_factor * sunlight;

    // Lift toward pale tones so dark units contrast against the ground
    let base_color = mix(ground_color(in.world_position.xyz, world_normal), vec3<f32>(1.0), 0.0375);
    var color = vec4<f32>(base_color * shading, 1.0);
#ifdef DISTANCE_FOG
    color = apply_fog(fog, color, in.world_position.xyz, view.world_position.xyz);
#endif
    // After haze, which would otherwise glow over unexplored ground.
    let seen = textureSampleLevel(fog_of_war, ground_sampler, in.world_position.xz / MAP_WIDTH + 0.5, 0.0).r;
    return vec4<f32>(color.rgb * seen, 1.0);
}
