//! Several devices used at random against a store that fails, and then left to settle.
//!
//! Whatever happened, all of them must show the same, and every text that nobody replaced or
//! purged on purpose must still be there.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use common::{Device, Memory, OWNER, Rng, give_keys, owner_db};
use notechest_core::CardId;
use notechest_db::Database;
use notechest_sync::{Engine, RecoveryPhrase, Resolution, Seen};

use common::Wire;

struct World {
    rng: Rng,
    devices: Vec<Device>,
    stores: Vec<Memory>,
    written: BTreeSet<String>,
    /// Texts somebody saw and replaced, or removed for good.
    gone: BTreeSet<String>,
    /// By device: the card being typed in, its title and content when that began.
    typing: BTreeMap<usize, (CardId, String, Seen)>,
    folder: tempfile::TempDir,
    /// Whether devices also talk to each other. The identity of each is its position.
    linked: bool,
    log: Vec<String>,
}

impl World {
    fn new(seed: u64, devices: usize, stores: usize, linked: bool) -> Self {
        if stores == 0 {
            return Self::without_stores(seed, devices);
        }
        let stores: Vec<_> = (0..stores as u64).map(|i| Memory::new(seed ^ i)).collect();
        let db = owner_db();
        give_keys(&db);
        let phrase = RecoveryPhrase::generate().unwrap();
        let engine = Engine::create(&db, OWNER.id, "s0", &stores[0], &phrase).unwrap();
        let mut all = vec![Device { db, engine }];
        for _ in 1..devices {
            let db = owner_db();
            let engine = Engine::join(&db, OWNER.id, "s0", &stores[0], &phrase, &[]).unwrap();
            all.push(Device { db, engine });
        }
        for (i, store) in stores.iter().enumerate().skip(1) {
            for device in &all {
                device.engine.add_store(&format!("s{i}"), store).unwrap();
            }
        }
        let mut world = Self::with(seed, all, stores, linked);
        if linked {
            for i in 0..world.devices.len() {
                world.introduce(i);
            }
        }
        world
    }

    fn without_stores(seed: u64, devices: usize) -> Self {
        let db = owner_db();
        give_keys(&db);
        let phrase = RecoveryPhrase::generate().unwrap();
        let engine = Engine::start(&db, OWNER.id, &phrase).unwrap();
        let mut world = Self::with(seed, vec![Device { db, engine }], Vec::new(), true);
        world.introduce(0);
        for i in 1..devices {
            // Any device in the vault can link another.
            let by = world.rng.below(i);
            let host = world.devices[by].engine.clone();
            host.add_peer(&name(i), &name(i)).unwrap();
            let db = owner_db();
            let engine = Engine::join_peer(&db, OWNER.id, &host.welcome().unwrap(), &[]).unwrap();
            world.devices.push(Device { db, engine });
            world.introduce(i);
        }
        world
    }

    fn with(seed: u64, devices: Vec<Device>, stores: Vec<Memory>, linked: bool) -> Self {
        Self {
            rng: Rng(seed),
            devices,
            stores,
            written: BTreeSet::new(),
            gone: BTreeSet::new(),
            typing: BTreeMap::new(),
            folder: tempfile::tempdir().unwrap(),
            linked,
            log: Vec::new(),
        }
    }

    /// Device `i` says who it is, and one of the others hears of it.
    fn introduce(&mut self, i: usize) {
        let device = &mut self.devices[i];
        device.engine = device
            .engine
            .clone()
            .wait_for_peers(std::time::Duration::ZERO);
        device.engine.introduce(&name(i), &name(i)).unwrap();
        if i > 0 {
            let other = self.rng.below(i);
            for (a, b) in [(i, other), (other, i)] {
                let engine = &self.devices[a].engine;
                engine.add_peer(&name(b), &name(b)).unwrap();
            }
        }
    }

    /// Device `a` calls device `b`, if they know each other.
    fn call(&mut self, a: usize, b: usize, trouble: usize) {
        let id = name(b);
        let knows = |engine: &Engine, id: &str| engine.peers().unwrap().iter().any(|p| p.id == id);
        if !knows(&self.devices[a].engine, &id) || !knows(&self.devices[b].engine, &name(a)) {
            return;
        }
        let wire = Wire::new(&name(a), &self.devices[b].engine, self.rng.0, trouble);
        let result = self.devices[a].engine.sync_peer(&id, &wire);
        if trouble == 0 {
            result.as_ref().unwrap();
        }
        self.log.push(format!("   {a} calls {b}: {result:?}"));
    }

    fn step(&mut self, n: usize) {
        let d = self.rng.below(self.devices.len());
        let device = self.devices[d].clone();
        let cards = device.cards();
        let live: Vec<_> = cards
            .iter()
            .filter(|c| c.deleted_at.is_none())
            .cloned()
            .collect();
        let title = format!("text {n}");
        let id = |id: &str| id.parse::<CardId>().unwrap();
        let what = self.rng.below(100);
        let card = self.rng.pick(&live);
        self.log.push(format!(
            "{n}: device {d} does {what} on {:?}",
            card.as_ref().map(|c| (&c.id[30..], &c.title))
        ));
        match (what, card) {
            (0..10, _) => {
                device.create(&title);
                self.written.insert(title);
            }
            // Someone starts typing in a card, and saves some steps later.
            (10..16, Some(card)) if !self.typing.contains_key(&d) && card.encrypted.is_none() => {
                let seen = Seen::of(&device.db.card(id(&card.id)).unwrap());
                self.typing.insert(d, (id(&card.id), card.title, seen));
            }
            (10..16, _) if self.typing.contains_key(&d) => {
                let (card, before, seen) = self.typing.remove(&d).unwrap();
                let now = device.card(card);
                if now.is_some_and(|c| c.title == before && c.encrypted.is_none()) {
                    self.gone.insert(before);
                }
                device.type_over(card, &seen, &title);
                self.written.insert(title);
            }
            (10..35, Some(card)) => {
                let image = format!("image {}", self.rng.below(5));
                let image = self.rng.chance(40).then_some(image.as_bytes());
                device.edit(id(&card.id), &title, image);
                self.written.insert(title);
                self.gone.insert(card.title);
            }
            (35..39, Some(card)) => device.trash(id(&card.id)),
            (39..43, _) => {
                let binned: Vec<_> = cards.iter().filter(|c| c.deleted_at.is_some()).collect();
                if let Some(card) = self.rng.pick(&binned) {
                    if self.rng.chance(50) {
                        device.restore(id(&card.id));
                    } else {
                        // In this order: binning a card may change the version shown.
                        self.gone.extend(self.others(&device, &card.id));
                        self.gone.extend(device.card(id(&card.id)).map(|c| c.title));
                        device.purge(id(&card.id));
                    }
                }
            }
            (43..47, Some(card)) if card.encrypted.is_none() => device.encrypt(id(&card.id)),
            (43..47, Some(card)) => device.decrypt(id(&card.id)),
            (47..51, Some(card)) => device.pin(id(&card.id), !card.is_pinned),
            (51..60, Some(card)) => {
                let name = format!("tag {}", self.rng.below(3));
                let tags = device.tags();
                let tag = tags.iter().find(|t| t.1 == name).map(|t| t.0);
                let tag = tag.unwrap_or_else(|| device.tag(&name));
                match self.rng.below(5) {
                    0 => device.set_tags(id(&card.id), &[]),
                    1 => device.db.delete_tag(OWNER.id, tag).unwrap(),
                    _ => device.set_tags(id(&card.id), &[tag]),
                }
            }
            (60..68, _) => {
                let conflicts = device.engine.conflicts().unwrap();
                if let Some(conflict) = self.rng.pick(&conflicts) {
                    let others: Vec<_> = conflict.others.iter().map(|o| &o.body.title).collect();
                    let resolution = match self.rng.below(3) {
                        0 => {
                            self.gone.extend(others.into_iter().cloned());
                            Resolution::Keep
                        }
                        1 => {
                            self.gone
                                .extend(device.card(id(&conflict.card)).map(|c| c.title));
                            self.gone.extend(others.into_iter().skip(1).cloned());
                            Resolution::Use(conflict.others[0].id)
                        }
                        _ => Resolution::KeepBoth,
                    };
                    // Separating encrypted versions needs the password.
                    let encrypted = conflict.others.iter().any(|o| o.body.is_encrypted());
                    let done = device.engine.resolve(&conflict.card, resolution);
                    assert_eq!(
                        done.is_err(),
                        encrypted && resolution == Resolution::KeepBoth
                    );
                }
            }
            (68..70, _) if self.devices.len() < 5 => {
                // A disk is copied and both copies go on.
                let copy = device.db.backup(self.folder.path()).unwrap();
                let db = Database::open(&copy, None).unwrap();
                let engine = Engine::open(&db, device.engine.key().clone()).unwrap();
                self.devices.push(Device { db, engine });
                if self.linked {
                    self.introduce(self.devices.len() - 1);
                }
            }
            _ if self.linked && (self.stores.is_empty() || self.rng.chance(50)) => {
                let other = self.rng.below(self.devices.len());
                let trouble = if self.rng.chance(50) { 5 } else { 0 };
                if other != d {
                    self.call(d, other, trouble);
                }
            }
            _ => {
                let s = self.rng.below(self.stores.len());
                self.stores[s].trouble(if self.rng.chance(50) { 8 } else { 0 });
                let result = device.engine.sync(&format!("s{s}"), &self.stores[s]);
                self.log.push(format!("   sync s{s}: {result:?}"));
            }
        }
    }

    fn others(&self, device: &Device, card: &str) -> Vec<String> {
        let conflicts = device.engine.conflicts().unwrap();
        let here = conflicts.into_iter().filter(|c| c.card == card);
        here.flat_map(|c| c.others).map(|o| o.body.title).collect()
    }

    fn settle(&mut self) {
        for store in &self.stores {
            store.trouble(0);
        }
        // Two rounds carry everything everywhere; the rest is for what those rounds
        // publish: new identities, sealed versions, tidied objects.
        for _ in 0..5 {
            for device in &self.devices {
                for (i, store) in self.stores.iter().enumerate() {
                    device.engine.sync(&format!("s{i}"), store).unwrap();
                }
            }
            if self.linked {
                let n = self.devices.len();
                for (a, b) in (0..n).flat_map(|a| (0..n).map(move |b| (a, b))) {
                    if a != b {
                        self.call(a, b, 0);
                    }
                }
            }
        }
    }

    /// The merge states behind some cards, without texts.
    fn states<'a>(&self, differing: impl Iterator<Item = &'a String>) -> String {
        let ids: BTreeSet<&str> = differing.map(|line| &line[..36]).collect();
        let mut out = String::new();
        for id in ids {
            for (i, device) in self.devices.iter().enumerate() {
                let me = Engine::info(&device.db).unwrap().unwrap().device.0;
                let state = device
                    .db
                    .sync_tx::<_, notechest_db::DbError>(|tx| tx.entity("card", id))
                    .unwrap();
                let Some((state, _)) = state else { continue };
                let state: notechest_sync::state::CardState = serde_json::from_str(&state).unwrap();
                let _ = writeln!(out, "{id} on device {i} ({me})\n  ctx {:?}", state.ctx.0);
                for v in &state.versions {
                    let _ = writeln!(
                        out,
                        "  {} sealed {} trash {:?}",
                        v.dot, v.sealed, v.trash.value
                    );
                }
                let _ = writeln!(out, "  tags {:?}", state.tags);
            }
        }
        out
    }

    fn check(&self, seed: u64) {
        let log = || self.log.join("\n");
        let only = |a: &BTreeMap<String, String>, b: &BTreeMap<String, String>| -> Vec<String> {
            a.iter()
                .filter(|(k, v)| b.get(*k) != Some(v))
                .map(|(k, v)| format!("{k}: {v}"))
                .collect()
        };
        let first = self.devices[0].view();
        for (i, device) in self.devices.iter().enumerate() {
            let view = device.view();
            assert!(
                view == first,
                "seed {seed}: device {i} differs\n{:#?}\n{:#?}\n{}\n{}",
                only(&first, &view),
                only(&view, &first),
                self.states(only(&first, &view).iter().chain(&only(&view, &first))),
                log()
            );
            device.check_content();
            for (s, store) in self.stores.iter().enumerate() {
                let report = device.engine.sync(&format!("s{s}"), store).unwrap();
                assert_eq!(
                    (report.sent, report.received, report.missing),
                    (0, 0, 0),
                    "seed {seed}: device {i} is not at rest: {report:?}\n{}",
                    log()
                );
                assert_eq!((report.unreadable, report.missing_attachments), (0, 0));
            }
        }
        if self.linked {
            for (a, b) in [(0, 1), (1, 0)] {
                let wire = Wire::new(&name(a), &self.devices[b].engine, 0, 0);
                let report = self.devices[a].engine.sync_peer(&name(b), &wire).unwrap();
                assert_eq!(
                    (report.sent, report.received, report.missing_attachments),
                    (0, 0, 0),
                    "seed {seed}: device {a} is not at rest: {report:?}\n{}",
                    log()
                );
            }
        }
        let there = self.devices[0].reachable();
        let lost: Vec<_> = self
            .written
            .difference(&self.gone)
            .filter(|t| !there.contains(*t))
            .collect();
        assert!(lost.is_empty(), "seed {seed}: lost {lost:?}\n{}", log());
    }
}

fn name(device: usize) -> String {
    format!("device{device}")
}

fn simulate(seeds: std::ops::Range<u64>, devices: usize, stores: usize, linked: bool) {
    // Ids and change numbers are random, so a seed fixes the story but not every detail:
    // other offsets, and repeating, explore more.
    let number = |name: &str| std::env::var(name).ok().and_then(|v| v.parse().ok());
    let offset = number("NOTECHEST_SIM_OFFSET").unwrap_or(0);
    let count = number("NOTECHEST_SIM_COUNT").unwrap_or(u64::MAX);
    for (seed, _) in seeds.zip(0..count) {
        let seed = seed + offset;
        let mut world = World::new(seed, devices, stores, linked);
        for n in 0..120 {
            world.step(n);
        }
        world.settle();
        world.check(seed);
    }
}

#[test]
fn two_devices_one_store() {
    simulate(0..20, 2, 1, false);
}

#[test]
fn three_devices_one_store() {
    simulate(1000..1020, 3, 1, false);
}

#[test]
fn three_devices_two_stores() {
    simulate(2000..2020, 3, 2, false);
}

#[test]
fn two_linked_devices() {
    simulate(3000..3020, 2, 0, true);
}

#[test]
fn three_linked_devices() {
    simulate(4000..4020, 3, 0, true);
}

#[test]
fn three_linked_devices_and_a_store() {
    simulate(5000..5020, 3, 1, true);
}
