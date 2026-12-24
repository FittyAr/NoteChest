//! Who changed something, and in which order.

use std::collections::{BTreeMap, BTreeSet};

use notechest_core::{Millis, now_millis};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

/// Identifies one copy of the collection. It is not the machine: a cloned or restored
/// database gets a new one (see `Engine::sync`).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct DeviceId(pub Uuid);

/// One change made by a device. `n` grows with every change of the device, on any card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Dot {
    /// The device.
    #[serde(rename = "d")]
    pub device: DeviceId,
    /// Its change number.
    pub n: u64,
}

impl std::fmt::Display for Dot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.device.0.simple(), self.n)
    }
}

/// Changes of one device remembered one by one, for each entity.
const REMEMBERED: usize = 64;

/// The changes of one device included in something: exactly which, except that those up to
/// `floor` are all taken for known. The latest alone would not do. Two copies of a database
/// number their changes separately under one identity until they notice, and whoever has
/// number 100 of one copy would take number 90 of the other, which it never saw, for old.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Known {
    floor: u64,
    /// Those after `floor`.
    recent: BTreeSet<u64>,
}

impl Known {
    fn contains(&self, n: u64) -> bool {
        n <= self.floor || self.recent.contains(&n)
    }

    /// Whether all of `other` is here.
    fn includes(&self, other: &Self) -> bool {
        other.floor <= self.floor && other.recent.iter().all(|n| self.contains(*n))
    }

    fn join(&mut self, other: &Self) {
        self.floor = self.floor.max(other.floor);
        self.recent.extend(&other.recent);
        self.tidy();
    }

    /// Keep only the latest. The result does not depend on the order things were learned in.
    fn tidy(&mut self) {
        self.recent = self.recent.split_off(&self.floor.saturating_add(1));
        while self.recent.len() > REMEMBERED {
            self.floor = self.recent.pop_first().unwrap_or(self.floor);
        }
    }
}

// Written as `[floor, change, change...]`. Format 1 had only the latest, as a number.
impl Serialize for Known {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(std::iter::once(&self.floor).chain(&self.recent))
    }
}

impl<'de> Deserialize<'de> for Known {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Form {
            Latest(u64),
            Exact(Vec<u64>),
        }
        let (floor, recent) = match Form::deserialize(deserializer)? {
            Form::Latest(n) => (n, BTreeSet::new()),
            Form::Exact(all) => {
                let mut all = all.into_iter();
                (all.next().unwrap_or(0), all.collect())
            }
        };
        let mut known = Self { floor, recent };
        known.tidy();
        Ok(known)
    }
}

/// Everything known about one entity: the changes of each device included in it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Context(pub BTreeMap<DeviceId, Known>);

impl Context {
    /// Whether the change is known (its effect may be gone since).
    pub fn contains(&self, dot: Dot) -> bool {
        self.0.get(&dot.device).is_some_and(|k| k.contains(dot.n))
    }

    /// Learn a change.
    pub fn add(&mut self, dot: Dot) {
        let known = self.0.entry(dot.device).or_default();
        known.recent.insert(dot.n);
        known.tidy();
    }

    /// Learn everything `other` knows.
    pub fn join(&mut self, other: &Self) {
        for (device, known) in &other.0 {
            self.0.entry(*device).or_default().join(known);
        }
    }

    /// Whether every change of `device` in `other` is here.
    pub(crate) fn includes(&self, other: &Self, device: DeviceId) -> bool {
        other.0.get(&device).is_none_or(|theirs| {
            let ours = self.0.get(&device);
            ours.is_some_and(|ours| ours.includes(theirs))
        })
    }

    /// Forget the changes of `device` after number `last`.
    pub(crate) fn forget_after(&mut self, device: DeviceId, last: u64) {
        if let Some(known) = self.0.get_mut(&device) {
            known.floor = known.floor.min(last);
            known.recent.retain(|n| *n <= last);
            if *known == Known::default() {
                self.0.remove(&device);
            }
        }
    }
}

/// Hybrid logical time: wall clock, except that it never goes behind a change already seen.
/// So a change made after reading another always sorts after it, whatever the clocks say.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub struct Stamp {
    /// Milliseconds since the Unix epoch.
    pub ms: Millis,
    /// Order within the same millisecond.
    pub k: u32,
    /// Breaks the remaining ties, the same way everywhere.
    pub d: DeviceId,
}

/// Source of [`Stamp`]s and [`Dot`]s of this device.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Clock {
    pub device: DeviceId,
    /// Last change number used.
    pub counter: u64,
    last: (Millis, u32),
}

impl Clock {
    pub fn new(device: DeviceId) -> Self {
        Self {
            device,
            ..Self::default()
        }
    }

    /// The next change. Numbers skip a random amount, so that two copies of a database
    /// that go on separately do not give the same number to different changes: a repeated
    /// number could not be told apart, a higher one gives the copy away.
    pub fn dot(&mut self) -> Dot {
        self.counter += 1 + u64::from(random());
        Dot {
            device: self.device,
            n: self.counter,
        }
    }

    pub fn stamp(&mut self) -> Stamp {
        let now = now_millis();
        // Random for the same reason as in `dot`: equal stamps with different values would
        // leave each device with its own.
        let step = 1 + u32::from(random());
        self.last = if now > self.last.0 {
            (now, step)
        } else {
            (self.last.0, self.last.1.saturating_add(step))
        };
        Stamp {
            ms: self.last.0,
            k: self.last.1,
            d: self.device,
        }
    }

    /// Never stamp anything before a change that was read.
    pub fn observe(&mut self, seen: Stamp) {
        self.last = self.last.max((seen.ms, seen.k));
    }
}

fn random() -> u16 {
    let [.., a, b] = *Uuid::new_v4().as_bytes();
    u16::from_le_bytes([a, b])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_known_does_not_depend_on_the_order() {
        let known = |all: &[u64]| {
            let mut out = Known::default();
            for n in all {
                let one = Known {
                    floor: 0,
                    recent: [*n].into(),
                };
                out.join(&one);
            }
            out
        };
        let up: Vec<u64> = (1..=200).map(|n| n * 3).collect();
        let down: Vec<u64> = up.iter().rev().copied().collect();
        let (all, half) = (known(&up), known(&up[..100]));
        assert_eq!(all, known(&down));
        assert!(all.includes(&half) && !half.includes(&all));
        // The latest are exact; the oldest are all taken for known.
        assert!(all.contains(600) && !all.contains(599) && all.contains(1));
        let mut joined = half.clone();
        joined.join(&known(&up[80..]));
        assert_eq!(joined, all);
        let json = serde_json::to_string(&all).unwrap();
        assert_eq!(serde_json::from_str::<Known>(&json).unwrap(), all);
    }

    #[test]
    fn a_change_sorts_after_what_it_read_even_with_a_slow_clock() {
        let mut clock = Clock::new(DeviceId(Uuid::from_u128(1)));
        let future = Stamp {
            ms: now_millis() + 3_600_000,
            k: 4,
            d: DeviceId(Uuid::from_u128(9)),
        };
        clock.observe(future);
        let a = clock.stamp();
        let b = clock.stamp();
        assert!(a > future && b > a);
    }
}
