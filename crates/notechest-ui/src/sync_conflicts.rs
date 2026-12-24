//! Comparing the versions of a card that was changed on two devices, and choosing.

use std::rc::Rc;

use anyhow::{Context as _, Result, anyhow};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use notechest_core::{Actor, Card, CardId, EncryptedPayload, LockMode, NewCard, User};
use notechest_crypto::{CardKey, UserSecret};
use notechest_db::Database;
use notechest_doc::Document;
use notechest_editor::touch::{self, Fit as _};
use notechest_i18n::{t, t_args};
use notechest_sync::state::Body;
use notechest_sync::{OtherVersion, Resolution};
use zeroize::Zeroizing;

use crate::card_pane::CardPane;
use crate::state::AppState;
use crate::widgets::format_date;

/// A version as shown in the dialog. `doc` is `None` if it cannot be read.
#[derive(Clone)]
struct Side {
    title: String,
    doc: Option<Document>,
}

struct Versions {
    card: Card,
    shown: Side,
    others: Vec<(OtherVersion, Side)>,
}

/// Compare the versions of `card`; asks for the password first if it hides its content.
pub fn open(card: CardId, pane: Entity<CardPane>, window: &mut Window, cx: &mut App) {
    let Some(others) = crate::sync::others(cx, card) else {
        return;
    };
    let hides = |mode: &str| {
        [LockMode::Private, LockMode::Encrypted]
            .iter()
            .any(|m| m.as_str() == mode)
    };
    let protected = pane
        .read(cx)
        .card()
        .is_some_and(|c| c.lock_mode.hides_content())
        || others.iter().any(|o| hides(&o.body.lock_mode));
    if !protected {
        load(card, others, None, window, cx);
        return;
    }
    crate::dialogs::ask_password(
        t("sync.conflict.title"),
        t("sync.conflict.unlock_body"),
        pane,
        move |_, password, window, cx| load(card, others.clone(), Some(password), window, cx),
        window,
        cx,
    );
}

fn load(
    id: CardId,
    others: Vec<OtherVersion>,
    password: Option<Zeroizing<String>>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(user) = AppState::session(cx).map(|s| s.user.clone()) else {
        return;
    };
    let db = AppState::db(cx);
    let task = cx.background_spawn(async move { read(&db, &user, id, others, password) });
    window
        .spawn(cx, async move |cx| {
            let versions = task.await;
            let _ = cx.update(|window, cx| match versions {
                Ok(versions) => show(versions, window, cx),
                Err(e) => window.push_notification(Notification::error(e.to_string()), cx),
            });
        })
        .detach();
}

/// Read every version (blocking).
fn read(
    db: &Database,
    user: &User,
    id: CardId,
    others: Vec<OtherVersion>,
    password: Option<Zeroizing<String>>,
) -> Result<Versions> {
    let card = db.card(id)?;
    let encrypted =
        card.lock_mode == LockMode::Encrypted || others.iter().any(|o| o.body.is_encrypted());
    let secret = match password {
        Some(password) if encrypted => Some(crate::locks::unlock_user(db, user, &password)?.1),
        _ => None,
    };
    let doc = match (&card.encrypted, &secret) {
        (Some(payload), Some(secret)) => crate::locks::card_key(db, user.id, secret, id)
            .and_then(|key| decrypt(payload, &key, id)),
        (Some(_), None) => Err(anyhow!("locked")),
        (None, _) => Document::from_json(&card.content).map_err(Into::into),
    };
    let shown = Side {
        title: card.title.clone(),
        doc: doc.ok(),
    };
    let others = others
        .into_iter()
        .map(|other| {
            let side = Side {
                title: other.body.title.clone(),
                doc: open_body(&other.body, secret.as_ref(), id).ok(),
            };
            (other, side)
        })
        .collect();
    Ok(Versions {
        card,
        shown,
        others,
    })
}

fn decrypt(payload: &EncryptedPayload, key: &CardKey, id: CardId) -> Result<Document> {
    let json = notechest_crypto::decrypt_with_key(payload, key, id.to_string().as_bytes())?;
    Ok(Document::from_json(&json)?)
}

/// The document of a version. An encrypted one brings its own key, wrapped for the user.
fn open_body(body: &Body, secret: Option<&UserSecret>, id: CardId) -> Result<Document> {
    let Some(payload) = &body.encrypted else {
        return Ok(Document::from_json(&body.content)?);
    };
    let payload: EncryptedPayload = serde_json::from_str(payload)?;
    let wrapped = body.owner_key.as_deref().context("version without key")?;
    let secret = secret.context("locked")?;
    let key = notechest_crypto::unwrap_card_key(wrapped, secret, &id.to_string())?;
    decrypt(&payload, &key, id)
}

/// Make cards of the encrypted versions, which the engine cannot open (blocking).
fn separate(db: &Database, actor: &Actor, card: &Card, sides: &[Side]) -> Result<()> {
    // All or none: a version that cannot be read must not be dropped.
    let docs: Vec<(&str, &Document)> = sides
        .iter()
        .map(|s| Some((s.title.as_str(), s.doc.as_ref()?)))
        .collect::<Option<_>>()
        .ok_or_else(|| anyhow!(t("sync.conflict.unreadable")))?;
    for (title, doc) in docs {
        let copy = db.create_card(
            actor,
            NewCard {
                title: title.to_owned(),
                ..Default::default()
            },
        )?;
        let key = CardKey::generate()?;
        let keys = crate::locks::wrap_for_all(db, copy.id, card.owner_id, &key)?;
        let id = copy.id.to_string();
        let payload = notechest_crypto::encrypt_with_key(&doc.to_json(), &key, id.as_bytes())?;
        db.set_card_lock(
            actor,
            copy.id,
            LockMode::Encrypted,
            "",
            "",
            Some(&payload),
            &keys,
            &doc.blob_ids(),
        )?;
        db.set_card_tags(actor, copy.id, &card.tags)?;
    }
    Ok(())
}

fn show(versions: Versions, window: &mut Window, cx: &mut App) {
    if versions.others.is_empty() {
        return;
    }
    let selected = cx.new(|_| 0usize);
    let versions = Rc::new(versions);
    window.open_dialog(cx, move |dialog, _, cx| {
        let ix = (*selected.read(cx)).min(versions.others.len() - 1);
        let (other, side) = &versions.others[ix];
        let mut choices = h_flex().gap(px(6.));
        if versions.others.len() > 1 {
            for (i, (version, _)) in versions.others.iter().enumerate() {
                let selected = selected.clone();
                choices = choices.child(
                    Button::new(("version", i))
                        .fit()
                        .map(|b| if i == ix { b.primary() } else { b.outline() })
                        .label(format_date(version.at))
                        .on_click(move |_, _, cx| {
                            selected.update(cx, |s, cx| {
                                *s = i;
                                cx.notify();
                            });
                            cx.refresh_windows();
                        }),
                );
            }
        }
        let heading = t_args("sync.conflict.other", &[("date", &format_date(other.at))]);
        let id = versions.card.id;
        let choice = |button: Button, resolution: Resolution, label: String| {
            let versions = versions.clone();
            button.fit().label(label).on_click(move |_, window, cx| {
                choose(id, &versions, resolution, window, cx);
                window.close_dialog(cx);
            })
        };
        dialog
            .title(t("sync.conflict.title"))
            .w(px(760.))
            .child(
                v_flex().gap(px(10.)).child(choices).child(
                    if touch::compact() { v_flex() } else { h_flex() }
                        .gap(px(12.))
                        .items_start()
                        .child(column(
                            "shown",
                            t("sync.conflict.shown"),
                            &versions.shown,
                            cx,
                        ))
                        .child(column("other", heading, side, cx)),
                ),
            )
            .footer(
                h_flex()
                    .justify_end()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(choice(
                        Button::new("keep-shown").outline(),
                        Resolution::Keep,
                        t("sync.conflict.keep"),
                    ))
                    .child(choice(
                        Button::new("use-other").outline(),
                        Resolution::Use(other.id),
                        t("sync.conflict.use"),
                    ))
                    .child(choice(
                        Button::new("keep-both").primary(),
                        Resolution::KeepBoth,
                        t("sync.conflict.both"),
                    )),
            )
    });
}

fn choose(
    id: CardId,
    versions: &Versions,
    resolution: Resolution,
    window: &mut Window,
    cx: &mut App,
) {
    let encrypted = versions.others.iter().any(|(o, _)| o.body.is_encrypted());
    if resolution != Resolution::KeepBoth || !encrypted {
        crate::sync::resolve(id, resolution, |_| Ok(()), window, cx);
        return;
    }
    let Some(actor) = AppState::actor(cx) else {
        return;
    };
    let card = versions.card.clone();
    let sides: Vec<Side> = versions.others.iter().map(|(_, s)| s.clone()).collect();
    crate::sync::resolve(
        id,
        Resolution::Keep,
        move |db| separate(db, &actor, &card, &sides),
        window,
        cx,
    );
}

fn column(id: &'static str, heading: String, side: &Side, cx: &App) -> impl IntoElement {
    let th = cx.theme();
    let text = side.doc.as_ref().map_or_else(
        || t("sync.conflict.unreadable"),
        notechest_doc::to_plain_text,
    );
    v_flex()
        .map(|d| {
            if touch::compact() {
                d.w_full()
            } else {
                d.flex_1()
            }
        })
        .min_w_0()
        .gap(px(6.))
        .child(
            div()
                .text_size(touch::text(12.))
                .text_color(th.muted_foreground)
                .child(heading),
        )
        .child(
            div()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .truncate()
                .child(side.title.clone()),
        )
        .child(
            div()
                .id(id)
                .h(px(if touch::compact() { 170. } else { 320. }))
                .p(px(10.))
                .rounded(px(6.))
                .bg(th.muted)
                .text_size(touch::text(13.))
                .overflow_y_scroll()
                .child(text),
        )
}
