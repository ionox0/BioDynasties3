use serde::{Deserialize, Serialize};
use crate::core::unit_stats::UnitRole;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum BuildingType {
    Queen,
    Nursery,
    WarriorChamber,
}

/// Whether a unit flies, which decides where it is produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Habitat {
    Ground,
    Air,
}

/// Declares `UnitType` from one line per species: `Variant: "Display Name", Habitat, Role;`.
/// The model file is the display name in snake case, plus `_v2.glb`.
macro_rules! unit_types {
    ($($variant:ident: $name:literal, $habitat:ident, $role:ident;)*) => {
        #[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
        pub enum UnitType {
            $($variant,)*
        }

        impl UnitType {
            pub const ALL: &[UnitType] = &[$(UnitType::$variant,)*];

            pub fn display_name(&self) -> &'static str {
                match self { $(UnitType::$variant => $name,)* }
            }

            pub fn habitat(&self) -> Habitat {
                match self { $(UnitType::$variant => Habitat::$habitat,)* }
            }

            pub fn role(&self) -> UnitRole {
                match self { $(UnitType::$variant => UnitRole::$role,)* }
            }
        }
    };
}

unit_types! {
    ArmyAntSoldier: "Army Ant Soldier", Ground, Dps;
    BulletAnt: "Bullet Ant", Ground, Elite;
    HoneypotAnt: "Honeypot Ant", Ground, Economic;
    LeafcutterAntMajor: "Leafcutter Ant Major", Ground, Economic;
    TrapJawAnt: "Trap Jaw Ant", Ground, Dps;

    AsianGiantHornet: "Asian Giant Hornet", Air, Elite;
    BlueCarpenterBee: "Blue Carpenter Bee", Air, Economic;
    HoneyBeeSoldier: "Honey Bee Soldier", Air, Economic;
    PotterWasp: "Potter Wasp", Air, Scout;
    TarantulaHawkWasp: "Tarantula Hawk Wasp", Air, Dps;

    DeerBotfly: "Deer Botfly", Air, Scout;
    GreenBottleFly: "Green Bottle Fly", Air, Scout;
    HorseFly: "Horse Fly", Air, Dps;
    Hoverfly: "Hoverfly", Air, Scout;
    RobberFly: "Robber Fly", Air, Dps;

    CommonWhitetail: "Common Whitetail", Air, Scout;
    EbonyJewelwing: "Ebony Jewelwing", Air, Scout;
    EmperorDragonfly: "Emperor Dragonfly", Air, Elite;
    GlobeSkimmer: "Globe Skimmer", Air, Scout;
    GoldenRingedDragonfly: "Golden Ringed Dragonfly", Air, Dps;

    DeadLeafMantis: "Dead Leaf Mantis", Ground, Dps;
    GiantAsianShieldMantis: "Giant Asian Shield Mantis", Ground, Tank;
    OrchidMantis: "Orchid Mantis", Ground, Dps;
    PrayingMantisStriker: "Praying Mantis Striker", Ground, Elite;
    SpinyFlowerMantis: "Spiny Flower Mantis", Ground, Dps;

    ArizonaBarkScorpion: "Arizona Bark Scorpion", Ground, Dps;
    DeathstalkerScorpion: "Deathstalker Scorpion", Ground, Elite;
    FatTailedScorpion: "Fat Tailed Scorpion", Ground, Tank;
    ScorpionDisruptor: "Scorpion Disruptor", Ground, Siege;
    TaillessWhipScorpion: "Tailless Whip Scorpion", Ground, Scout;

    GoldenSilkOrbWeaver: "Golden Silk Orb Weaver", Ground, Dps;
    GoliathBirdeater: "Goliath Birdeater", Ground, Elite;
    PeacockSpider: "Peacock Spider", Ground, Scout;
    SydneyFunnelWeb: "Sydney Funnel Web", Ground, Dps;
    TrapdoorSpider: "Trapdoor Spider", Ground, Tank;

    AmazonianGiantCentipede: "Amazonian Giant Centipede", Ground, Elite;
    ChineseRedHeadedCentipede: "Chinese Red Headed Centipede", Ground, Dps;
    FeatherLeggedCentipede: "Feather Legged Centipede", Ground, Tank;
    HouseCentipede: "House Centipede", Ground, Scout;
    StoneCentipede: "Stone Centipede", Ground, Tank;
}

impl BuildingType {
    pub fn display_name(&self) -> &'static str {
        match self {
            BuildingType::Queen => "Queen Chamber",
            BuildingType::Nursery => "Nursery",
            BuildingType::WarriorChamber => "Warrior Chamber",
        }
    }

    /// Radius (world units) that must be clear of other buildings and passable terrain
    /// before a unit can spawn or a new building can be placed nearby.
    pub fn exclusion_radius(&self) -> f32 {
        match self {
            BuildingType::Queen          => 42.0,  // collision 12 + 30 buffer
            BuildingType::Nursery        => 38.0,  // collision  8 + 30 buffer
            BuildingType::WarriorChamber => 40.0,  // collision 10 + 30 buffer
        }
    }

    /// Nectar cost to place this building.
    pub fn build_cost_nectar(&self) -> f32 {
        match self {
            BuildingType::Queen          => 200.0,
            BuildingType::Nursery        => 75.0,
            BuildingType::WarriorChamber => 120.0,
        }
    }
}

impl UnitType {
    pub fn is_worker(&self) -> bool {
        self.role() == UnitRole::Economic
    }

    pub fn is_flyer(&self) -> bool {
        self.habitat() == Habitat::Air
    }

    /// The building type required to produce this unit.
    pub fn required_building(&self) -> BuildingType {
        if self.is_worker() {
            BuildingType::Queen
        } else if self.is_flyer() {
            BuildingType::Nursery
        } else {
            BuildingType::WarriorChamber
        }
    }

    /// Nectar cost to produce this unit.
    pub fn build_cost_nectar(&self) -> f32 {
        if self.is_worker() { 20.0 } else { 30.0 }
    }
}
