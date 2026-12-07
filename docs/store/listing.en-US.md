# Microsoft Store listing — English (United States)

Texts for each field of the Partner Center listing. Paste them as they are.

## Product name

NoteChest

## Description

NoteChest is a private, fast notes app that works like a modern card file. Write on cards, organize them with tags, find anything in an instant and stay in control of your data: everything is stored on your computer, with no account and no telemetry unless you turn it on.

WRITE LIKE IN A WORD PROCESSOR
• Headings, lists, checklists, tables, code blocks, colors, images and attachments. There is no Markdown to learn.
• Export a card, or all of them, to Markdown, HTML, PDF or JSON.

FIND AND ORGANIZE
• Instant full-text search across titles and contents.
• Tags, favorites, pinned cards, manual ordering, a recycle bin and version history.

PROTECT WHAT MATTERS
• Protect each card: read-only, private (a password to view it) or encrypted at rest.
• Choose a single password, several users or no password at all, and share cards with other users of the same computer.
• Automatic daily backups, and restore from any backup.

YOURS, ON YOUR TERMS
• Works offline. Your cards never leave your PC unless you export them.
• Portable mode, to carry your cards on a USB drive.
• 21 interface languages, including right-to-left scripts, and spell checking.
• Optional AI assistant: connect your own cloud or local AI service (OpenAI, Claude, Gemini, Ollama, LM Studio and more) to search, rewrite, format and tag your cards by chat. It stays hidden until you set it up, asks before it changes or deletes anything, and every change it makes is attributed to the AI and can be undone. Its answers are generated live by the service you choose and can be wrong or inappropriate: use the Report button in the assistant panel to flag them.
• A local MCP server (off by default) so AI apps such as Claude or Cursor can use your cards.

NoteChest is free and open source (MIT or Apache-2.0). It was previously called Cardfile: your existing cards are picked up automatically.

## What's new in this version

First stable release. Cardfile is now NoteChest, with a new identity and a Microsoft Store package. Your existing data is adopted automatically: cards, backups, settings and encrypted cards keep working. New: the setup starts in your system language, the window remembers its size and position, you can move your data folder from Settings, and daily backups are on by default.

## Product features

- Word-like editor: headings, lists, checklists, tables, code blocks, images and attachments
- Instant full-text search, tags, favorites, pinned cards and version history
- Read-only, private and encrypted cards, with a password or several users
- Automatic daily backups, restore from any backup and a portable mode for USB drives
- Export to Markdown, HTML, PDF and JSON
- 21 languages, right-to-left scripts and spell checking
- Optional AI assistant with your own cloud or local AI; every AI change can be undone
- Free, open source, works offline, no account, telemetry only if you opt in

## Search terms (7 at most)

notes, cards, card file, cardfile, encrypted notes, markdown, offline notes

## Copyright and trademark info

© 2026 FittyAr. Open source under the MIT or Apache-2.0 license.

## Additional license terms

NoteChest is free software, available under the MIT license or the Apache License 2.0, at your option. Source code and licenses: https://github.com/FittyAr/NoteChest

## Screenshots (Desktop), in this order

Files in `screenshots/en-US/`, 1600 x 900 PNG. Captions (200 characters at most):

1. `01-editor-dark.png` — A card with a table, a checklist and a quote, in the dark theme.
2. `02-search.png` — Instant full-text search highlights the matches in every card.
3. `03-light-theme.png` — The same card in the light theme. There are 14 themes to choose from.
4. `04-private-cards.png` — Private and encrypted cards stay locked until you enter your password.
5. `05-many-languages.png` — Chinese, Japanese, Korean, Hindi, Hebrew and Arabic, with right-to-left support.
6. `06-code-blocks.png` — Code blocks and inline code for technical notes.
7. `07-settings.png` — Settings: theme, language, editor size and optional AI services.

## Store logos

- 1:1 app tile icon, 300 x 300: `logos/app-tile-icon-300.png`
- 1:1 box art, 1080 x 1080: `logos/box-art-1080x1080.png` (a 2160 x 2160 version is also there)
- 2:3 poster art, 720 x 1080: `logos/poster-art-720x1080.png` (a 1440 x 2160 version is also there)
- 16:9 super hero art (Trailers and additional assets), 1920 x 1080, no text: `logos/hero-art-1920x1080.png`

## Product properties and submission options

- Category: Productivity.
- Support contact info (website): https://github.com/FittyAr/NoteChest/issues
- Website: https://github.com/FittyAr/NoteChest
- Privacy policy URL: https://github.com/FittyAr/NoteChest/blob/main/docs/PRIVACY.md
- Price: free. Markets: all. Visibility: public.
- Uses live generative AI: yes (see the Notes for certification).

## Notes for certification

Paste into *Additional Testing Information → Notes for Certification* (6000 characters at
most; this text is in sync with [RELEASING.md](../RELEASING.md)):

```text
NoteChest is a local notes app for Windows. It needs no account or sign-in: a first-run wizard sets it up and then it works offline.

RESTRICTED CAPABILITIES

runFullTrust: NoteChest is a Win32 desktop application written in Rust.

unvirtualizedResources, in answer to the previous review (policy 10.6.3):

Scope. Write virtualization is disabled only for %APPDATA%\FittyAr\NoteChest (and %APPDATA%\FittyAr\Cardfile, the folder of versions released before the app was renamed, which NoteChest moves to the new name on first start). Everything else in AppData stays virtualized. The package no longer declares desktop6:FileSystemWriteVirtualization, does not touch registry virtualization, and requires Windows 11 (MinVersion 10.0.22000.0), so the per-directory declaration is the only one that ever applies.

Why the directory exclusion is needed. The user's notes are a SQLite database in that folder, together with its WAL, a lock file, automatic daily backups, settings and logs. (1) Under virtualization, files the app creates there (the WAL, the lock, every backup) go to a per-package location that Windows deletes on uninstall, so uninstalling to reinstall would delete the user's backups and the newest notes. (2) Many users already use NoteChest from our installer, winget or a portable copy, which keep the same data in the same real folder; virtualization would split one database between the real folder and a private copy. (3) The app shows the data folder in its settings and our privacy policy names it, so users back it up and copy it to other computers; it must be the real folder. The directory exclusion is the narrowest declaration that keeps the notes in one real place; it still requires this capability.

Manifest:
<virtualization:FileSystemWriteVirtualization>
  <virtualization:ExcludedDirectories>
    <virtualization:ExcludedDirectory>$(KnownFolder:RoamingAppData)\FittyAr\NoteChest</virtualization:ExcludedDirectory>
    <virtualization:ExcludedDirectory>$(KnownFolder:RoamingAppData)\FittyAr\Cardfile</virtualization:ExcludedDirectory>
  </virtualization:ExcludedDirectories>
</virtualization:FileSystemWriteVirtualization>
<rescap:Capability Name="unvirtualizedResources" />

Testing. These exact packages passed an automated test suite on Windows 11 (arm64) and Windows Server 2025 (x64, build 26100), installed next to the standalone build of the same release: the Store version opens the notes a standalone installation created, and its journal, lock, logs and backups are created in the real folder, never under %LOCALAPPDATA%\Packages; with both versions running, the second one refuses to open the database, in either order; a folder the package writes elsewhere in AppData goes to its private LocalCache, not to the real AppData, and the Store version creates nothing in the real AppData outside the two excluded folders; uninstalling leaves the notes, journal and logs untouched and the reinstalled version opens them; on a machine without any previous version the data goes to %APPDATA%\FittyAr\NoteChest. Test script: https://github.com/FittyAr/NoteChest/blob/main/scripts/test-msix.ps1

Data protection. Only one process can use a database at a time. When NoteChest opens notechest.db it takes an exclusive operating-system lock (LockFileEx) on notechest.lock next to it and holds it until it exits; Windows releases it even after a crash. A second process, Store or standalone, waits up to five seconds, then refuses to open the database and tells the user it is already open. SQLite runs in WAL mode, and restoring a backup checks its integrity and backs up the current database first. The exclusion is what makes this lock work across both versions: under virtualization the Store version would create its own lock and WAL in a private folder while editing the same database file as the standalone version.

LIVE GENERATIVE AI (policy 11.16)

The assistant is optional and hidden until the user connects their own AI service with their own API key. It is disclosed in the description and in the product declarations. It asks for confirmation before changing or deleting cards and never sends encrypted cards. Users report inappropriate answers with the Report button in the assistant panel (it opens a blank issue form; nothing is sent automatically). To try it you need your own API key; the rest of the app needs no network.

OTHER

Optional diagnostics (crash and error reports, an anonymous daily ping) are off until the user turns them on; NoteChest asks once after sign-in. The update check is disabled in the Store package: the Store updates the app. Privacy policy: https://github.com/FittyAr/NoteChest/blob/main/docs/PRIVACY.md
```

## Restricted capabilities (Submission options)

Each answer holds 500 characters at most. `unvirtualizedResources`:

```text
Only %APPDATA%\FittyAr\NoteChest (and the pre-rename FittyAr\Cardfile) is excluded, with virtualization:ExcludedDirectories; the rest of AppData and the registry stay virtualized, and the package requires Windows 11. The notes are a SQLite database there: its WAL, lock and backups must be real files, so the Store, installer and winget versions share one database and uninstalling never deletes notes. An OS file lock stops two versions opening it at once. Details: Additional Testing Information.
```
