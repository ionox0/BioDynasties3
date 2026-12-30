//! Unit statistics configuration.
//!
//! Pure data module — role-based stat generation.
//! Call `get_unit_stats` to retrieve the complete `UnitStatsConfig` for any unit type.

use crate::core::components::{AttackType, UnitType};
use crate::core::constants::collision;

// Base unit statistics
const BASE_HEALTH: f32 = 100.0;
const BASE_DAMAGE: f32 = 8.0;
const BASE_SPEED: f32 = 80.0;
const BASE_MELEE_RANGE: f32 = 3.0;
const BASE_SIEGE_RANGE: f32 = 8.0;

/// Logical role of a unit, used for stat generation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum UnitRole {
    Economic,
    Tank,
    Dps,
    Scout,
    Siege,
    Elite,
}

#[derive(Debug, Clone)]
struct BaseStats {
    pub health_multiplier: f32,
    pub damage_multiplier: f32,
    pub speed_multiplier: f32,
    pub armor_base: f32,
    pub attack_type: AttackType,
    pub animation_speed: f32,
    pub model_scale: f32,
}

/// Health statistics for a unit type.
#[derive(Debug, Clone, Copy)]
pub struct HealthStats {
    pub current: f32,
    pub max: f32,
    pub armor: f32,
    pub regeneration_rate: f32,
}

/// Movement statistics for a unit type.
#[derive(Debug, Clone, Copy)]
pub struct MovementStats {
    pub max_speed: f32,
}

/// Combat statistics for a unit type.
#[derive(Debug, Clone)]
pub struct CombatStats {
    pub attack_damage: f32,
    pub attack_range: f32,
    pub attack_speed: f32,
    pub attack_type: AttackType,
    pub auto_attack: bool,
}

/// Complete unit statistics configuration.
#[derive(Debug, Clone)]
pub struct UnitStatsConfig {
    pub health: HealthStats,
    pub combat: CombatStats,
    pub movement: MovementStats,
    pub collision_radius: f32,
    pub animation_speed: f32,
    pub model_scale: f32,
}

impl UnitStatsConfig {
    /// Fair nectar price for these stats, so changing a stat reprices the unit.
    ///
    /// Based on Lanchester's square law, where a unit is worth √(health × damage per second).
    /// The exponents are tuned so armies of equal cost fight about evenly.
    pub fn nectar_cost(&self) -> f32 {
        const NECTAR_PER_WORTH: f32 = 0.0698;
        const FIGHT_EXPONENT: f32 = 0.6;
        const SPEED_EXPONENT: f32 = 0.18;
        const RANGE_EXPONENT: f32 = 0.35;
        let effective_health = self.health.max * (1.0 + self.health.armor / 100.0);
        let damage_per_second = self.combat.attack_damage * self.combat.attack_speed;
        let worth = (effective_health * damage_per_second).powf(FIGHT_EXPONENT)
            * self.movement.max_speed.powf(SPEED_EXPONENT)
            * self.combat.attack_range.powf(RANGE_EXPONENT);
        (worth * NECTAR_PER_WORTH).round()
    }
}

// ─── Dynamic generation ───────────────────────────────────────────────────────

fn generate_unit_stats(unit_type: &UnitType) -> UnitStatsConfig {
    let role = unit_type.role();
    let base = role_base_stats(&role);

    let collision_radius = if unit_type.is_worker() { collision::WORKER_COLLISION_RADIUS } else { collision::DEFAULT_UNIT_COLLISION_RADIUS };

    let base_range = match base.attack_type {
        AttackType::Melee => BASE_MELEE_RANGE,
        AttackType::Siege => BASE_SIEGE_RANGE,
    };
    let attack_range = collision_radius + base_range;
    let health = BASE_HEALTH * base.health_multiplier;
    let damage = BASE_DAMAGE * base.damage_multiplier;
    let forager_boost = if unit_type.is_worker() && unit_type.is_flyer() { 2.0 } else { 1.0 };
    let speed = BASE_SPEED * base.speed_multiplier * forager_boost;

    UnitStatsConfig {
        health: HealthStats {
            current: health,
            max: health,
            armor: base.armor_base,
            regeneration_rate: if role == UnitRole::Economic { 0.1 } else { 0.3 },
        },
        combat: CombatStats {
            attack_damage: damage,
            attack_range,
            attack_speed: match base.attack_type {
                AttackType::Melee => 1.5,
                AttackType::Siege => 0.9,
            },
            attack_type: base.attack_type,
            auto_attack: role != UnitRole::Economic,
        },
        movement: MovementStats { max_speed: speed },
        collision_radius,
        animation_speed: base.animation_speed,
        model_scale: base.model_scale,
    }
}

/// Each role trades strengths for weaknesses; `UnitStatsConfig::nectar_cost` prices what is left over.
fn role_base_stats(role: &UnitRole) -> BaseStats {
    match role {
        UnitRole::Economic => BaseStats {
            health_multiplier: 0.8,
            damage_multiplier: 0.4,
            speed_multiplier: 1.0,
            armor_base: 0.0,
            attack_type: AttackType::Melee,
            animation_speed: 1.5,
            model_scale: 14.0,
        },
        UnitRole::Tank => BaseStats {
            health_multiplier: 1.8,
            damage_multiplier: 0.8,
            speed_multiplier: 0.7,
            armor_base: 3.0,
            attack_type: AttackType::Melee,
            animation_speed: 0.7,
            model_scale: 22.0,
        },
        UnitRole::Dps => BaseStats {
            health_multiplier: 0.9,
            damage_multiplier: 1.4,
            speed_multiplier: 0.9,
            armor_base: 0.5,
            attack_type: AttackType::Melee,
            animation_speed: 1.2,
            model_scale: 20.0,
        },
        UnitRole::Scout => BaseStats {
            health_multiplier: 0.7,
            damage_multiplier: 0.6,
            speed_multiplier: 1.6,
            armor_base: 0.0,
            attack_type: AttackType::Melee,
            animation_speed: 1.4,
            model_scale: 17.0,
        },
        UnitRole::Siege => BaseStats {
            health_multiplier: 1.5,
            damage_multiplier: 2.0,
            speed_multiplier: 0.6,
            armor_base: 2.0,
            attack_type: AttackType::Siege,
            animation_speed: 0.8,
            model_scale: 25.0,
        },
        UnitRole::Elite => BaseStats {
            health_multiplier: 2.5,
            damage_multiplier: 2.2,
            speed_multiplier: 0.9,
            armor_base: 3.0,
            attack_type: AttackType::Melee,
            animation_speed: 1.0,
            model_scale: 27.0,
        },
    }
}

/// Returns the complete stats configuration for a given unit type.
pub fn get_unit_stats(unit_type: &UnitType) -> UnitStatsConfig {
    generate_unit_stats(unit_type)
}
