use rand::seq::IteratorRandom;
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

/// Declares every team and its species: `Team, Habitat { Variant: "Display Name", Role; }`.
/// The model file is the display name in snake case, plus `_v2.glb`. Each team needs an `Economic` species to gather.
macro_rules! teams {
    ($($team:ident, $habitat:ident { $($variant:ident: $name:literal, $role:ident;)* })*) => {
        /// A playable group of species. Only that team fields them.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Team {
            $($team,)*
        }

        impl Team {
            pub const ALL: &[Team] = &[$(Team::$team,)*];

            pub fn units(&self) -> &'static [UnitType] {
                match self { $(Team::$team => &[$(UnitType::$variant,)*],)* }
            }
        }

        #[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
        pub enum UnitType {
            $($($variant,)*)*
        }

        impl UnitType {
            pub fn display_name(&self) -> &'static str {
                match self { $($(UnitType::$variant => $name,)*)* }
            }

            pub fn habitat(&self) -> Habitat {
                match self { $($(UnitType::$variant)|* => Habitat::$habitat,)* }
            }

            pub fn role(&self) -> UnitRole {
                match self { $($(UnitType::$variant => UnitRole::$role,)*)* }
            }
        }
    };
}

teams! {
    Ants, Ground {
        ArmyAntSoldier: "Army Ant Soldier", Dps;
        BulletAnt: "Bullet Ant", Elite;
        HoneypotAnt: "Honeypot Ant", Economic;
        LeafcutterAntMajor: "Leafcutter Ant Major", Economic;
        TrapJawAnt: "Trap Jaw Ant", Dps;
    }
    Bees, Air {
        AsianGiantHornet: "Asian Giant Hornet", Elite;
        BlueCarpenterBee: "Blue Carpenter Bee", Economic;
        HoneyBeeSoldier: "Honey Bee Soldier", Economic;
        PotterWasp: "Potter Wasp", Scout;
        TarantulaHawkWasp: "Tarantula Hawk Wasp", Dps;
    }
    Flies, Air {
        DeerBotfly: "Deer Botfly", Scout;
        GreenBottleFly: "Green Bottle Fly", Scout;
        HorseFly: "Horse Fly", Dps;
        Hoverfly: "Hoverfly", Economic;
        RobberFly: "Robber Fly", Dps;
    }
    Dragonflies, Air {
        CommonWhitetail: "Common Whitetail", Scout;
        EbonyJewelwing: "Ebony Jewelwing", Scout;
        EmperorDragonfly: "Emperor Dragonfly", Elite;
        GlobeSkimmer: "Globe Skimmer", Economic;
        GoldenRingedDragonfly: "Golden Ringed Dragonfly", Dps;
    }
    Mantises, Ground {
        DeadLeafMantis: "Dead Leaf Mantis", Dps;
        GiantAsianShieldMantis: "Giant Asian Shield Mantis", Tank;
        OrchidMantis: "Orchid Mantis", Economic;
        PrayingMantisStriker: "Praying Mantis Striker", Elite;
        SpinyFlowerMantis: "Spiny Flower Mantis", Dps;
    }
    Scorpions, Ground {
        ArizonaBarkScorpion: "Arizona Bark Scorpion", Dps;
        DeathstalkerScorpion: "Deathstalker Scorpion", Elite;
        FatTailedScorpion: "Fat Tailed Scorpion", Tank;
        ScorpionDisruptor: "Scorpion Disruptor", Siege;
        TaillessWhipScorpion: "Tailless Whip Scorpion", Economic;
    }
    Spiders, Ground {
        GoldenSilkOrbWeaver: "Golden Silk Orb Weaver", Dps;
        GoliathBirdeater: "Goliath Birdeater", Elite;
        PeacockSpider: "Peacock Spider", Economic;
        SydneyFunnelWeb: "Sydney Funnel Web", Dps;
        TrapdoorSpider: "Trapdoor Spider", Tank;
    }
    Centipedes, Ground {
        AmazonianGiantCentipede: "Amazonian Giant Centipede", Elite;
        ChineseRedHeadedCentipede: "Chinese Red Headed Centipede", Dps;
        FeatherLeggedCentipede: "Feather Legged Centipede", Tank;
        HouseCentipede: "House Centipede", Economic;
        StoneCentipede: "Stone Centipede", Tank;
    }
}

impl Team {
    pub fn workers(&self) -> impl Iterator<Item = UnitType> + Clone {
        self.units().iter().copied().filter(UnitType::is_worker)
    }

    pub fn military(&self) -> impl Iterator<Item = UnitType> {
        self.units().iter().copied().filter(|unit| !unit.is_worker())
    }

    /// A random species of this team that does the same job as `unit_type`.
    pub fn counterpart(&self, unit_type: UnitType) -> UnitType {
        let same_job = self.units().iter().filter(|unit| unit.is_worker() == unit_type.is_worker());
        same_job.choose(&mut rand::thread_rng()).copied().unwrap_or(unit_type)
    }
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
