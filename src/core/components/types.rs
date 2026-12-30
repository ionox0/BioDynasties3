use rand::seq::IteratorRandom;
use serde::{Deserialize, Serialize};
use crate::core::checkpoints::{Checkpoint, CHITIN, FOSSIL, KILLS};
use crate::core::unit_stats::{get_unit_stats, UnitRole};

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

/// Declares every team and its species: `Team, Habitat { Variant: "Display Name", Role, [checkpoints to discover it]; }`.
/// The model file is the display name in snake case, plus `_v2.glb`. Each team needs an `Economic` species to gather,
/// and that and a fighter to start with.
macro_rules! teams {
    ($($team:ident, $habitat:ident { $($variant:ident: $name:literal, $role:ident, $checkpoints:expr;)* })*) => {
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

            /// What a player must achieve before producing this unit.
            pub fn checkpoints(&self) -> &'static [Checkpoint] {
                match self { $($(UnitType::$variant => &$checkpoints,)*)* }
            }
        }
    };
}

teams! {
    Ants, Ground {
        ArmyAntSoldier: "Army Ant Soldier", Dps, [];
        BulletAnt: "Bullet Ant", Elite, [FOSSIL];
        HoneypotAnt: "Honeypot Ant", Economic, [];
        LeafcutterAntMajor: "Leafcutter Ant Major", Economic, [];
        TrapJawAnt: "Trap Jaw Ant", Dps, [CHITIN];
    }
    Bees, Air {
        AsianGiantHornet: "Asian Giant Hornet", Elite, [FOSSIL];
        BlueCarpenterBee: "Blue Carpenter Bee", Economic, [];
        HoneyBeeSoldier: "Honey Bee Soldier", Economic, [];
        PotterWasp: "Potter Wasp", Scout, [];
        TarantulaHawkWasp: "Tarantula Hawk Wasp", Dps, [CHITIN];
    }
    Flies, Air {
        DeerBotfly: "Deer Botfly", Scout, [];
        GreenBottleFly: "Green Bottle Fly", Scout, [CHITIN];
        HorseFly: "Horse Fly", Dps, [KILLS];
        Hoverfly: "Hoverfly", Economic, [];
        RobberFly: "Robber Fly", Elite, [FOSSIL];
    }
    Dragonflies, Air {
        CommonWhitetail: "Common Whitetail", Scout, [];
        EbonyJewelwing: "Ebony Jewelwing", Scout, [CHITIN];
        EmperorDragonfly: "Emperor Dragonfly", Elite, [FOSSIL];
        GlobeSkimmer: "Globe Skimmer", Economic, [];
        GoldenRingedDragonfly: "Golden Ringed Dragonfly", Dps, [KILLS];
    }
    Mantises, Ground {
        DeadLeafMantis: "Dead Leaf Mantis", Dps, [];
        GiantAsianShieldMantis: "Giant Asian Shield Mantis", Tank, [KILLS];
        OrchidMantis: "Orchid Mantis", Economic, [];
        PrayingMantisStriker: "Praying Mantis Striker", Elite, [FOSSIL];
        SpinyFlowerMantis: "Spiny Flower Mantis", Dps, [CHITIN];
    }
    Scorpions, Ground {
        ArizonaBarkScorpion: "Arizona Bark Scorpion", Dps, [];
        DeathstalkerScorpion: "Deathstalker Scorpion", Elite, [FOSSIL];
        FatTailedScorpion: "Fat Tailed Scorpion", Tank, [CHITIN];
        ScorpionDisruptor: "Scorpion Disruptor", Siege, [KILLS];
        TaillessWhipScorpion: "Tailless Whip Scorpion", Economic, [];
    }
    Spiders, Ground {
        GoldenSilkOrbWeaver: "Golden Silk Orb Weaver", Dps, [CHITIN];
        GoliathBirdeater: "Goliath Birdeater", Elite, [FOSSIL];
        PeacockSpider: "Peacock Spider", Economic, [];
        SydneyFunnelWeb: "Sydney Funnel Web", Dps, [];
        TrapdoorSpider: "Trapdoor Spider", Tank, [KILLS];
    }
    Centipedes, Ground {
        AmazonianGiantCentipede: "Amazonian Giant Centipede", Elite, [FOSSIL];
        ChineseRedHeadedCentipede: "Chinese Red Headed Centipede", Dps, [];
        FeatherLeggedCentipede: "Feather Legged Centipede", Tank, [CHITIN];
        HouseCentipede: "House Centipede", Economic, [];
        StoneCentipede: "Stone Centipede", Tank, [KILLS];
    }
}

impl Team {
    pub fn workers(&self) -> impl Iterator<Item = UnitType> + Clone {
        self.units().iter().copied().filter(UnitType::is_worker)
    }

    pub fn military(&self) -> impl Iterator<Item = UnitType> + Clone {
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

    /// Model scale. The only size to set: every radius below follows from it.
    pub fn scale(&self) -> f32 {
        match self {
            BuildingType::Queen          => 60.0,
            BuildingType::Nursery        => 30.0,
            BuildingType::WarriorChamber => 45.0,
        }
    }

    /// Radius units can't walk into.
    pub fn collision_radius(&self) -> f32 {
        self.scale() * 0.6
    }

    /// Radius within which the cursor hits the building.
    pub fn selection_radius(&self) -> f32 {
        self.scale() * 0.5
    }

    /// Radius that must be clear of other buildings and passable terrain
    /// before a unit can spawn or a new building can be placed nearby.
    pub fn exclusion_radius(&self) -> f32 {
        self.collision_radius() + 30.0
    }

    /// How close to the centre a worker must get to deliver.
    pub fn dropoff_radius(&self) -> f32 {
        self.collision_radius() + 34.0
    }

    /// Seconds for one worker to construct this building.
    pub fn construction_time(&self) -> f32 {
        match self {
            BuildingType::Queen          => 45.0,
            BuildingType::Nursery        => 20.0,
            BuildingType::WarriorChamber => 30.0,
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
        match self.role() {
            UnitRole::Economic => 20.0,
            // Chitin pays the other half, so these are the best value for nectar once discovered.
            UnitRole::Elite | UnitRole::Siege => (get_unit_stats(self).nectar_cost() / 2.0).round(),
            UnitRole::Tank | UnitRole::Dps | UnitRole::Scout => get_unit_stats(self).nectar_cost(),
        }
    }

    /// Chitin cost to produce this unit, matching its nectar cost. Only advanced fighters need any.
    pub fn build_cost_chitin(&self) -> f32 {
        match self.role() {
            UnitRole::Elite | UnitRole::Siege => self.build_cost_nectar(),
            UnitRole::Economic | UnitRole::Tank | UnitRole::Dps | UnitRole::Scout => 0.0,
        }
    }

    /// Seconds to produce this unit. Follows nectar cost, so every building turns nectar into units at the same rate.
    pub fn build_time(&self) -> f32 {
        const NECTAR_PER_SECOND: f32 = 5.0;
        self.build_cost_nectar() / NECTAR_PER_SECOND
    }
}
