//! What devices exchange about each entity, and how two copies merge.
//!
//! The states are CRDTs: merging is commutative, associative and idempotent, so devices that
//! have seen the same changes agree, whatever the order, the repetitions or the route.
//!
//! - The **text** of a card (with its title and protection) is a set of versions. An edit
//!   replaces the version it was made on; two edits made without knowing each other leave
//!   two versions. One is shown, the same everywhere, and the rest wait for the user: no
//!   edit disappears silently.
//! - The **recycle bin** is a mark on the version that was discarded; the latest mark counts.
//!   An edit made elsewhere meanwhile has no mark, so the card comes back with it.
//! - **Purging** removes the versions and remembers only which changes were removed.
//! - **Tags** can be added and removed; adding wins over removing at the same time.
//! - Pin, favourite, order, and a tag's name and colour keep the **latest** value.

use std::collections::{BTreeMap, BTreeSet};

use notechest_core::{LockMode, Millis};
use serde::{Deserialize, Serialize};

use crate::clock::{Context, DeviceId, Dot, Stamp};

/// A value where the latest change wins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Latest<T> {
    /// When it was set.
    pub at: Stamp,
    /// The value.
    #[serde(rename = "v")]
    pub value: T,
}

impl<T: Clone> Latest<T> {
    fn merge(&mut self, other: &Self) {
        if other.at > self.at {
            *self = other.clone();
        }
    }
}

/// The text of a card and its protection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Body {
    /// Title in plain text.
    pub title: String,
    /// Document JSON; empty when encrypted.
    #[serde(default)]
    pub content: String,
    /// Plain text of the document; empty when encrypted.
    #[serde(default)]
    pub plain_text: String,
    /// [`LockMode`] name.
    pub lock_mode: String,
    /// Encrypted payload JSON.
    #[serde(default)]
    pub encrypted: Option<String>,
    /// The card key wrapped for the owner.
    #[serde(default)]
    pub owner_key: Option<String>,
}

impl Body {
    /// Fingerprint of what the user wrote, without the derived fields.
    pub fn hash(&self) -> String {
        let mut h = blake3::Hasher::new();
        for part in [
            self.title.as_str(),
            &self.content,
            &self.lock_mode,
            self.encrypted.as_deref().unwrap_or_default(),
            self.owner_key.as_deref().unwrap_or_default(),
        ] {
            h.update(&(part.len() as u64).to_le_bytes());
            h.update(part.as_bytes());
        }
        h.finalize().to_hex().to_string()
    }

    /// Whether the content is encrypted with the card's key.
    pub fn is_encrypted(&self) -> bool {
        self.lock_mode == LockMode::Encrypted.as_str()
    }
}

/// One version of a card's text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    /// The change that wrote it.
    pub dot: Dot,
    /// When.
    pub at: Stamp,
    /// [`Body::hash`].
    pub hash: String,
    /// Whether the user had the card encrypted in this version.
    pub encrypted: bool,
    /// It was written readable, but the card was encrypted elsewhere meanwhile, so a device
    /// encrypted it too: a readable copy of a protected card must not stay around.
    #[serde(default)]
    pub sealed: bool,
    /// Whether it is in the recycle bin, and since when (ms).
    pub trash: Latest<Option<Millis>>,
    /// Attachments it uses.
    #[serde(default)]
    pub blobs: BTreeSet<String>,
    /// The text. `None` only in the local database, for the version shown: it is in the
    /// card's own row.
    pub text: Option<Body>,
}

/// Everything known about a card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardState {
    /// Changes included here.
    pub ctx: Context,
    /// Versions nobody has replaced, by [`Version::dot`]. Empty = purged.
    pub versions: Vec<Version>,
    /// Tags, with the changes that added each.
    pub tags: BTreeMap<String, BTreeSet<Dot>>,
    /// Pinned.
    pub pinned: Latest<bool>,
    /// Favourite.
    pub favorite: Latest<bool>,
    /// Manual order key.
    pub sort_key: Latest<String>,
    /// Creation time (ms).
    pub created_at: Millis,
    /// Last change (ms), as shown to the user.
    pub updated_at: Millis,
}

/// Merge two sets of tagged items: an item stays unless the side that lacks it knew it.
fn keep<'a, T>(
    mine: &'a [T],
    theirs: &'a [T],
    my_ctx: &'a Context,
    their_ctx: &'a Context,
    dot: impl Fn(&T) -> Dot + Copy + 'a,
) -> impl Iterator<Item = (&'a T, Option<&'a T>)> {
    let ours = mine.iter().filter_map(move |a| {
        let twin = theirs.iter().find(|b| dot(b) == dot(a));
        (twin.is_some() || !their_ctx.contains(dot(a))).then_some((a, twin))
    });
    let only_theirs = theirs.iter().filter_map(move |b| {
        let known = my_ctx.contains(dot(b)) || mine.iter().any(|a| dot(a) == dot(b));
        (!known).then_some((b, None))
    });
    ours.chain(only_theirs)
}

impl CardState {
    /// Whether the card was removed for good.
    pub fn is_purged(&self) -> bool {
        self.versions.is_empty()
    }

    /// When it went to the recycle bin; `None` if any version is out of it.
    pub fn trashed_at(&self) -> Option<Millis> {
        let mut latest = None;
        for version in &self.versions {
            latest = latest.max(Some(version.trash.value?));
        }
        latest
    }

    /// The version shown, chosen the same way on every device: an encrypted one first (never
    /// expose what someone decided to protect), then one out of the bin, then the latest.
    pub fn shown(&self) -> Option<&Version> {
        self.shown_index().and_then(|i| self.versions.get(i))
    }

    /// Position of [`Self::shown`].
    pub(crate) fn shown_index(&self) -> Option<usize> {
        self.versions
            .iter()
            .enumerate()
            .max_by_key(|(_, v)| (v.encrypted, v.trash.value.is_none(), !v.sealed, v.at, v.dot))
            .map(|(i, _)| i)
    }

    /// Attachments of every version.
    pub fn blobs(&self) -> BTreeSet<String> {
        self.versions
            .iter()
            .flat_map(|v| v.blobs.iter().cloned())
            .collect()
    }

    /// Give a new identity to the changes `old` made after its change number `last`: another
    /// copy of the database made different changes with the same numbers. Those of the other
    /// copy become unknown, so they are merged instead of taken for ours.
    pub(crate) fn restamp(&mut self, old: DeviceId, last: u64, mut next: impl FnMut() -> Dot) {
        let mut fresh = Vec::new();
        let mut renew = |dot: Dot| {
            if dot.device != old || dot.n <= last {
                return dot;
            }
            let new = next();
            fresh.push(new);
            new
        };
        for version in &mut self.versions {
            version.dot = renew(version.dot);
        }
        for dots in self.tags.values_mut() {
            *dots = dots.iter().map(|d| renew(*d)).collect();
        }
        self.ctx.forget_after(old, last);
        for dot in fresh {
            self.ctx.add(dot);
        }
        self.versions.sort_by_key(|v| v.dot);
    }

    /// Versions the user has to look at: they differ from the one shown.
    pub fn conflicts(&self) -> impl Iterator<Item = &Version> {
        let shown = self.shown().map(|v| v.hash.as_str());
        self.versions
            .iter()
            .filter(move |v| Some(v.hash.as_str()) != shown)
    }

    /// Replace the version shown (and exact copies of it). Conflicts stay.
    pub fn edit(&mut self, version: Version) {
        let shown = self.shown().map(|v| v.hash.clone());
        self.versions.retain(|v| Some(&v.hash) != shown.as_ref());
        self.ctx.add(version.dot);
        self.versions.push(version);
        self.versions.sort_by_key(|v| v.dot);
    }

    /// The latest change included, for the clock.
    pub fn latest(&self) -> Stamp {
        self.versions
            .iter()
            .map(|v| v.at.max(v.trash.at))
            .chain([self.pinned.at, self.favorite.at, self.sort_key.at])
            .max()
            .unwrap_or_default()
    }

    /// Include everything `other` knows.
    pub fn merge(&mut self, other: &Self) {
        let mut versions: Vec<Version> = keep(
            &self.versions,
            &other.versions,
            &self.ctx,
            &other.ctx,
            |v: &Version| v.dot,
        )
        .map(|(version, twin)| {
            let mut merged = version.clone();
            if let Some(twin) = twin {
                // The same change is the same text, except that one side may have sealed it
                // (or, for cloned databases, reused the number): choose the same everywhere.
                if twin.rank() > version.rank() {
                    merged = twin.clone();
                }
                merged.trash = version.trash.clone();
                merged.trash.merge(&twin.trash);
                merged.blobs = version.blobs.union(&twin.blobs).cloned().collect();
            }
            merged
        })
        .collect();
        versions.sort_by_key(|v| v.dot);

        let names: BTreeSet<&String> = self.tags.keys().chain(other.tags.keys()).collect();
        let mut tags = BTreeMap::new();
        for name in names {
            let list = |state: &Self| -> Vec<Dot> {
                state
                    .tags
                    .get(name)
                    .into_iter()
                    .flatten()
                    .copied()
                    .collect()
            };
            let dots: BTreeSet<Dot> = keep(
                &list(self),
                &list(other),
                &self.ctx,
                &other.ctx,
                |d: &Dot| *d,
            )
            .map(|(d, _)| *d)
            .collect();
            if !dots.is_empty() {
                tags.insert(name.clone(), dots);
            }
        }

        self.versions = versions;
        self.tags = tags;
        self.pinned.merge(&other.pinned);
        self.favorite.merge(&other.favorite);
        self.sort_key.merge(&other.sort_key);
        self.created_at = self.created_at.min(other.created_at);
        self.updated_at = self.updated_at.max(other.updated_at);
        self.ctx.join(&other.ctx);
    }
}

impl Version {
    /// Order between two forms of the same change.
    fn rank(&self) -> (bool, Stamp, &str) {
        (self.sealed, self.at, &self.hash)
    }
}

/// Everything known about a tag.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagState {
    /// Name.
    pub name: Latest<String>,
    /// Colour.
    pub color: Latest<String>,
    /// Whether it was deleted.
    pub deleted: Latest<bool>,
    /// Creation time (ms).
    pub created_at: Millis,
}

impl TagState {
    /// Include everything `other` knows.
    pub fn merge(&mut self, other: &Self) {
        self.name.merge(&other.name);
        self.color.merge(&other.color);
        self.deleted.merge(&other.deleted);
        self.created_at = self.created_at.min(other.created_at);
    }

    /// The latest change included, for the clock.
    pub fn latest(&self) -> Stamp {
        self.name.at.max(self.color.at).max(self.deleted.at)
    }
}

/// What opens the protected cards of the user.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keys {
    /// Hash that verifies the lock password.
    pub lock_hash: Option<String>,
    /// Public key (base64).
    pub public_key: Option<String>,
    /// Secret key sealed under the lock password.
    pub secret_key: Option<String>,
}

impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Keys(..)")
    }
}

/// Everything known about the user's keys.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserState {
    /// The keys in use.
    pub keys: Latest<Keys>,
    /// Every key pair ever in use, by public key. Two devices may each create one before
    /// they meet, and the cards encrypted with the one not in use still need it.
    pub all: BTreeMap<String, Latest<Keys>>,
}

impl UserState {
    /// Start using `keys`.
    pub fn set(&mut self, keys: Latest<Keys>) {
        if let Some(public) = &keys.value.public_key {
            self.all.insert(public.clone(), keys.clone());
        }
        self.keys = keys;
    }

    /// Include everything `other` knows.
    pub fn merge(&mut self, other: &Self) {
        self.keys.merge(&other.keys);
        for (public, keys) in &other.all {
            self.all
                .entry(public.clone())
                .and_modify(|mine| mine.merge(keys))
                .or_insert_with(|| keys.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::clock::Clock;

    /// Small deterministic generator (SplitMix64).
    struct Rng(u64);
    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((z ^ (z >> 31)) % n as u64) as usize
        }
    }

    fn body(title: &str, encrypted: bool) -> Body {
        Body {
            title: title.into(),
            content: String::new(),
            plain_text: String::new(),
            lock_mode: if encrypted { "encrypted" } else { "none" }.into(),
            encrypted: None,
            owner_key: None,
        }
    }

    fn version(clock: &mut Clock, title: &str, encrypted: bool) -> Version {
        let body = body(title, encrypted);
        let at = clock.stamp();
        Version {
            dot: clock.dot(),
            at,
            hash: body.hash(),
            encrypted,
            sealed: false,
            trash: Latest { at, value: None },
            blobs: BTreeSet::new(),
            text: Some(body),
        }
    }

    fn card(clock: &mut Clock, title: &str) -> CardState {
        let at = clock.stamp();
        let mut state = CardState {
            ctx: Context::default(),
            versions: Vec::new(),
            tags: BTreeMap::new(),
            pinned: Latest { at, value: false },
            favorite: Latest { at, value: false },
            sort_key: Latest {
                at,
                value: "a".into(),
            },
            created_at: 0,
            updated_at: 0,
        };
        let v = version(clock, title, false);
        state.edit(v);
        state
    }

    fn device(n: u128) -> Clock {
        Clock::new(DeviceId(Uuid::from_u128(n)))
    }

    fn trash(state: &mut CardState, clock: &mut Clock) {
        for i in 0..state.versions.len() {
            let at = clock.stamp();
            state.versions[i].trash = Latest {
                at,
                value: Some(at.ms),
            };
        }
    }

    fn title(state: &CardState) -> &str {
        match state.shown().map(|v| &v.text) {
            Some(Some(b)) => &b.title,
            _ => "",
        }
    }

    fn merged(a: &CardState, b: &CardState) -> CardState {
        let mut out = a.clone();
        out.merge(b);
        let mut other = b.clone();
        other.merge(a);
        assert_eq!(out, other, "merging must not depend on the order");
        out
    }

    #[test]
    fn simultaneous_edits_keep_both_and_an_edit_keeps_the_conflict() {
        let (mut a, mut b) = (device(1), device(2));
        let base = card(&mut a, "base");
        let (mut left, mut right) = (base.clone(), base.clone());
        left.edit(version(&mut a, "left", false));
        b.observe(left.latest());
        right.edit(version(&mut b, "right", false));
        let mut both = merged(&left, &right);
        assert_eq!(title(&both), "right");
        assert_eq!(both.conflicts().count(), 1);
        // Editing the version shown does not decide about the other one.
        both.edit(version(&mut a, "right 2", false));
        let after = merged(&both, &right);
        assert_eq!(title(&after), "right 2");
        assert_eq!(after.conflicts().count(), 1);
        // Choosing one closes it everywhere: it is a new version that replaces both.
        let mut resolved = after.clone();
        resolved.versions.clear();
        resolved.edit(version(&mut a, "right 2", false));
        assert_eq!(merged(&resolved, &after).conflicts().count(), 0);
        assert_eq!(merged(&resolved, &left).conflicts().count(), 0);
    }

    #[test]
    fn an_edit_beats_the_bin_and_purging_but_only_if_unseen() {
        let (mut a, mut b) = (device(1), device(2));
        let base = card(&mut a, "base");
        let mut binned = base.clone();
        trash(&mut binned, &mut a);
        assert!(binned.trashed_at().is_some());
        let mut purged = binned.clone();
        purged.versions.clear();
        let mut edited = base.clone();
        edited.edit(version(&mut b, "edited", false));

        let back = merged(&binned, &edited);
        assert_eq!((title(&back), back.trashed_at()), ("edited", None));
        assert_eq!(back.conflicts().count(), 0);
        assert_eq!(title(&merged(&purged, &edited)), "edited");
        // Old copies do not bring a purged card back.
        assert!(merged(&purged, &base).is_purged());
        assert!(merged(&purged, &binned).is_purged());
    }

    #[test]
    fn encryption_wins_over_a_later_readable_edit() {
        let (mut a, mut b) = (device(1), device(2));
        let base = card(&mut a, "base");
        let (mut left, mut right) = (base.clone(), base.clone());
        left.edit(version(&mut a, "secret", true));
        b.observe(left.latest());
        right.edit(version(&mut b, "later", false));
        let both = merged(&left, &right);
        assert_eq!(title(&both), "secret");
        assert_eq!(both.conflicts().count(), 1);
        // Decrypting on purpose replaces the encrypted version.
        let mut opened = left.clone();
        opened.edit(version(&mut a, "opened", false));
        assert_eq!(title(&merged(&opened, &left)), "opened");
    }

    /// A database is copied and both copies change the card under the same identity. A third
    /// device that has the later change must not take the other for one it already knew.
    #[test]
    fn a_change_of_a_copy_is_not_taken_for_an_old_one() {
        let mut one = device(1);
        let base = card(&mut one, "base");
        let mut copy = one.clone();
        let (mut left, mut right) = (base.clone(), base);
        left.edit(version(&mut one, "left", false));
        // The other copy is ahead, and goes further after its edit.
        copy.counter = one.counter;
        right.edit(version(&mut copy, "right", false));
        let dot = copy.dot();
        right.ctx.add(dot);
        right.tags.insert("t".into(), BTreeSet::from([dot]));
        one.counter = copy.counter;
        let dot = one.dot();
        left.ctx.add(dot);
        left.tags.insert("t".into(), BTreeSet::from([dot]));
        for both in [merged(&left, &right), merged(&right, &left)] {
            assert_eq!(both.versions.len(), 2);
            assert_eq!(merged(&right, &both), both);
        }
        assert!(!left.ctx.includes(&right.ctx, one.device));
    }

    #[test]
    fn adding_a_tag_wins_over_removing_it() {
        let (mut a, mut b) = (device(1), device(2));
        let add = |state: &mut CardState, clock: &mut Clock| {
            let dot = clock.dot();
            state.ctx.add(dot);
            state.tags.insert("t".into(), BTreeSet::from([dot]));
        };
        let mut base = card(&mut a, "base");
        add(&mut base, &mut a);
        let mut removed = base.clone();
        removed.tags.clear();
        assert!(merged(&base, &removed).tags.is_empty());
        let mut again = base.clone();
        add(&mut again, &mut b);
        assert!(merged(&removed, &again).tags.contains_key("t"));
    }

    /// Random histories on three devices that merge at random; then every order of merging
    /// the results has to give the same state.
    #[test]
    fn merging_is_associative_commutative_and_idempotent() {
        for seed in 0..400 {
            let mut rng = Rng(seed);
            let mut clocks = [device(1), device(2), device(3)];
            let base = card(&mut clocks[0], "base");
            let mut states = [base.clone(), base.clone(), base];
            for step in 0..14 {
                let i = rng.below(3);
                let clock = &mut clocks[i];
                match rng.below(8) {
                    0 | 1 => {
                        let v = version(clock, &format!("{seed}-{step}"), rng.below(4) == 0);
                        states[i].edit(v);
                    }
                    2 => trash(&mut states[i], clock),
                    3 => {
                        let restored = Latest {
                            at: clock.stamp(),
                            value: None,
                        };
                        let versions = states[i].versions.iter_mut();
                        versions.for_each(|v| v.trash = restored.clone());
                    }
                    4 if rng.below(3) == 0 => states[i].versions.clear(),
                    5 => {
                        let dot = clock.dot();
                        states[i].ctx.add(dot);
                        states[i].tags.entry("t".into()).or_default().insert(dot);
                    }
                    6 => {
                        states[i].tags.clear();
                        states[i].pinned = Latest {
                            at: clock.stamp(),
                            value: rng.below(2) == 0,
                        };
                    }
                    _ => {
                        let other = states[rng.below(3)].clone();
                        clock.observe(other.latest());
                        states[i].merge(&other);
                    }
                }
            }
            let [a, b, c] = &states;
            let left = merged(&merged(a, b), c);
            assert_eq!(left, merged(a, &merged(b, c)), "seed {seed}");
            assert_eq!(left, merged(&merged(a, c), b), "seed {seed}");
            assert_eq!(left, merged(&left, a), "seed {seed}");
            assert_eq!(left, merged(&left, &left), "seed {seed}");
        }
    }
}
