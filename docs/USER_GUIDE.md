# NoteChest user guide

Español: [GUIA_DE_USUARIO.md](GUIA_DE_USUARIO.md)

## First run

The first time you start NoteChest, a short wizard opens in your system's language (you can
pick another one on its first screen; see [App language](#app-language)) and asks four things:

1. **Storage.**
   - *Standard* keeps your cards in your user profile.
   - *Portable* keeps them in a `data` folder next to NoteChest, which is handy on a USB drive.
2. **Sign-in.**
   - *No password*: NoteChest opens directly.
   - *Password*: one account, protected by a password.
   - *Several users*: everyone signs in with their own name and password and has their own cards.
3. **Card protection.** Choose which protection levels can be used (see [Protecting cards](#protecting-cards)).
4. **Theme.**

You can change all of this later in **Settings**. There, options that are not obvious have a **?**
next to their name: click it to read what they do and when they help.

### App language

NoteChest opens in your system's language if it is one of the 21 it has, and in English otherwise. To use
another one, choose it in Settings → General → *Language*: it stays even if the system's changes. *System
language* follows the system again. On Android 13 or later, the language you choose for NoteChest in the
phone's settings counts too.

## Cards

- **New card:** the **+** button, or `Ctrl+N`. Type the title at the top. Press `Enter` to jump into the text.
- Cards are **saved automatically** while you type.
- **Pin** a card to keep it at the top of the list. **Star** it to add it to *Favorites*.
- **Reorder:** drag cards in the list. This needs the *Manual* sort order (the sort button above the list).
- **Delete:** the **⋯** menu or `Ctrl+Shift+Backspace`. Deleted cards go to the **Recycle bin**, where you can restore them or delete them permanently.

## Writing

The editor works like a word processor. Use the toolbar or these shortcuts:

| Action | Shortcut |
|--------|----------|
| Bold, italic, underline | `Ctrl+B`, `Ctrl+I`, `Ctrl+U` |
| Strikethrough, inline code | `Ctrl+Shift+X`, ``Ctrl+` `` |
| Headings 1–3, normal text | `Ctrl+Alt+1`…`3`, `Ctrl+Alt+0` |
| Bulleted, numbered, checklist | `Ctrl+Shift+8`, `Ctrl+Shift+7`, `Ctrl+Shift+9` |
| Align left, center, right, justify | `Ctrl+L`, `Ctrl+E`, `Ctrl+R`, `Ctrl+J` |
| Indent / outdent | `Tab` / `Shift+Tab` in lists, or `Ctrl+]` / `Ctrl+[` |
| Link | `Ctrl+K` |
| Line break inside a paragraph | `Shift+Enter` |
| Find / replace in the card | `Ctrl+F` / `Ctrl+H`, then `F3` for the next match |
| Undo / redo | `Ctrl+Z` / `Ctrl+Y` |
| Clear formatting | `Ctrl+Space` |

### Shortcuts while typing

If you prefer Markdown habits, these turn into formatting as you type (Settings → Editor → *Markdown shortcuts*):

- At the start of a line:
  - `# `, `## `, `### ` → heading
  - `- ` or `* ` → bulleted list
  - `1. ` → numbered list
  - `[] ` → checklist
  - `> ` → quote
- On a line of its own, followed by `Enter`:
  - ```` ``` ```` → code block
  - `---` → divider
- Around words: `**bold**`, `*italic*`, `` `code` ``, `~~strike~~`

Type `/` in an empty line to open a menu of blocks: headings, lists, table, image, divider…

### Images, files and tables

- **Paste** an image, or **drag** images and files into a card. Images appear in the text; other files become attachments. Double-click an attachment to open it.
- **Insert → Table** creates a 3×3 table.
  - `Tab` moves to the next cell; in the last cell it adds a row.
  - Right-click a table to add or remove rows and columns.
- A new image is shown whole, whatever its size, on a computer and on a phone. Click or tap it to show its handles: drag the **corner** to resize it keeping its proportions, or the **right** or **bottom** edge to stretch it. Right-click it (or touch and hold it) to make it smaller, larger, fit it to view again, restore its proportions or remove it.
- **Drag an image or attachment** to move it inside the card. Drop it on another card in the list to move it there; hold `Ctrl` (or `Alt`) while dropping to copy it instead.
- **Audio plays inside the card.** MP3, WAV, OGG and FLAC audio get a player with play/pause, a seek bar and mute. Video, AAC/M4A and other formats open in your system player; if no application on your computer can open them, NoteChest tells you.

### Other languages and scripts

Chinese, Japanese and Korean text works everywhere, including PDF export (NoteChest uses a CJK font installed on your system). Right-to-left text (Hebrew, Arabic, Persian) is shown in the right order and right-to-left paragraphs are aligned to the right. Known limit: one-line text boxes (such as the card title while you edit it) still show right-to-left text left to right.

### Spelling

Misspelled words are underlined. Right-click one for suggestions or **Add to dictionary**. You can turn this on or off and choose the dictionary in Settings → Editor.

## Searching and organizing

- `Ctrl+F` (outside the editor) searches every card.
- Choose where to search in Settings → Editor → *Search in*: titles only, titles and content, or also tags. Matches are highlighted in the list.
- **Tags:** create them with the **+** next to *TAGS* in the sidebar, or with the tag button on a card. Click a tag in the sidebar to see its cards. Right-click a tag to rename it, change its color or delete it.
- **Version history:** the **⋯** menu → *Version history* (`Ctrl+Shift+H`) shows earlier versions of a card. You can restore any of them. A version is kept at most every 5 minutes while you edit.

## Protecting cards

Use the lock button at the top of a card.

| Level | What it does |
|-------|--------------|
| **Read-only** | You can read the card, but you must click **Edit** before changing it. This prevents accidental edits. |
| **Private** | The title is masked in the list and the content is hidden until you enter your password. |
| **Encrypted** | The content is encrypted on disk with your password (Argon2id + XChaCha20-Poly1305). **If you forget the password, the content cannot be recovered.** |

Private and encrypted cards lock again after a while without activity (Settings → Security).

Settings → Security has two parts:

- **Opening NoteChest:** whether it asks for a password when it opens. Without it, anyone who uses the device can read the cards you have not protected.
- **Protected cards:** the password of your private and encrypted cards. They need one even if NoteChest opens without asking.

**Every user has their own password for the cards.** If NoteChest asks for a password when it opens, it is the same one; *Use another…* sets a different one (to go back to one password, enter the one that opens NoteChest as the new one). Changing it does not re-encrypt your cards: each encrypted card has its own random key, locked separately for every person who can open it.

If it asks for a password when it opens, NoteChest can also **lock itself** after a period of inactivity (*Lock after inactivity*, off at first). On a phone, the time in the background counts. Lock it now with `Ctrl+Shift+L`.

### Unlocking with your fingerprint or face

Turn it on in *Settings → Security*: enter your password once, and confirm with your finger or face.
From then on it opens your protected cards, and NoteChest too if it asks for a password when it opens.
If it does not, a box in the same step turns that on. The password always works too, and you
still have to remember it: it is the only way back in on another device.

- **Android 11 or later:** fingerprint, or face on phones where Android considers it secure.
- **Windows:** Windows Hello, with your face, finger or PIN.
- **Linux:** the fingerprint readers that the system knows (`fprintd`). These readers cannot protect
  a password, so NoteChest does not store it: type it once each time you start NoteChest.

It is turned off by itself when you change your password or, on Android, when somebody adds a finger
or a face to the phone. If your cards have a different password,
it asks for both when you turn it on.

## Sharing cards

With several users (multi-user mode), open a card's **⋯** menu → *Share…* (or the people button) and choose, for each user, **No access**, **Can view** or **Can edit**. Shared cards appear under **Shared with me** in the sidebar. Only the owner can delete, protect, tag or share a card. People who can edit see who made the last change in the status bar and in the version history.

To share an **encrypted** card, unlock it first. The other person opens it with the password of *their own* cards; they need to have signed in (or unlocked a protected card) once so that NoteChest created their keys.

## AI assistant

NoteChest can work with an AI, in the cloud or on your computer. Nothing AI-related appears until you set it up.

1. Open **Settings → AI → Add AI service** and pick a preset: OpenAI, Anthropic (Claude), Google Gemini, Mistral, Groq, DeepSeek, xAI, OpenRouter, Together AI, Perplexity, Azure OpenAI, **Ollama** or **LM Studio** (local), or *Custom* for any compatible service.
2. Enter your API key (local services don't need one), choose a model and press **Test connection**.
3. The **assistant button** (robot icon above the card list, or `Ctrl+Shift+A`) opens the chat panel.

Ask in your own words: find cards, rewrite or format a card, turn notes into a checklist, add tags, mark favorites, reorder cards, move cards to the recycle bin… Every change is recorded as made by **NoteChest AI** on your behalf, the previous version is kept in the history, and deleted cards go to the recycle bin, so you can always undo. The assistant never sees encrypted cards; private cards only if you allow it in Settings → AI.

## Using NoteChest from other AI apps (MCP)

NoteChest includes an MCP server so AI apps such as Claude Desktop, Claude Code, Cursor or VS Code can use your cards while NoteChest is open.

1. In **Settings → AI**, turn on **Run the MCP server** (it listens on `127.0.0.1` only; default port 7337).
2. Under **API keys**, create a key. Choose *Read only* or *Allow private cards* if you want. Copy the key: it is shown only once, together with ready-to-paste settings for each AI app.
3. The AI app sees exactly what you see. Its changes are recorded as made by NoteChest AI, through that key. **Revoke** a key to cut its access immediately. The list shows when each key was last used, and *Recent AI activity* shows what the AI changed.

## Updates

NoteChest checks for new versions at startup (Settings → General). When one is available, click the notice, read what's new and choose **Update and restart**: NoteChest downloads it, checks its signature and installs it. Copies installed from the Microsoft Store or a Linux package manager are updated by them instead.

## Export and backup

- **One card:** the **⋯** menu → Markdown, HTML, PDF or JSON.
- **All cards:** Settings → Backups and files → Export.
  - Private and encrypted cards are not exported.
  - Markdown exports put images in a `blobs` folder.
- **Backup:** the settings menu → *Back up now* writes a copy of the database to the `backups` folder. A backup is also made automatically before every database upgrade.

## Sync between devices

Keep the same cards on your computers and your Android phone, without a NoteChest server and without handing them to anyone.
There are four ways, and you can use them together:

- **A folder.** Your devices leave encrypted files for each other in a folder you choose: a USB
  drive, a network folder, or one that Syncthing, Google Drive or OneDrive keeps in step. They do
  not have to be on at the same time.
- **A WebDAV server** of your choice, such as Nextcloud. It is like the folder, without another
  program: the server only gets encrypted files.
- **The local network.** Your devices talk to each other directly, encrypted, without internet.
  Both have to be on, in the same network and with NoteChest open.
- **Through the internet** *(experimental)*. The same as the local network, for devices in different places.

### With a folder

1. **First computer:** Settings → Sync → *Set up…*. Write down the 24 words of the recovery
   phrase. They are needed to add devices and are not shown again. Then choose the folder.
2. **Every other computer:** Settings → Sync → *I have the 24 words*. Enter them
   and choose the same folder. Its collection must be empty (the welcome card does not count).

### With a WebDAV server

Follow the same steps, choosing *On a WebDAV server* on the first computer and *Join through a
WebDAV server…* on the others. If you already sync, choose *Use…* next to
*WebDAV server*.

- **Address:** for Nextcloud, the one you open in the browser is enough. For other servers, the
  address of the folder. If it has other things, NoteChest makes a folder of its own inside.
- **Password:** if the server has app passwords, make one for NoteChest (in Nextcloud: Settings →
  Security). With two-step verification it is required. If the password stops working, NoteChest
  stops trying, so that your account is not locked, until you change it here.
- The address must start with `https://`. With `http://` it only works inside your local network,
  after you accept that the password travels without encryption.
- A server of your own needs a valid certificate: from Let's Encrypt, or from an authority added to
  each computer. nginx needs its `dav-ext` module, as without it folders cannot be listed.

### Over the local network

1. **First computer:** Settings → Sync → *Set up…*. Write down the 24 words, enter the three it
   asks for, and choose *Directly, over the local network*. If you already sync with a folder or a
   server, choose *Turn on* under *Your devices* instead.
2. On that computer, choose *Link a device…*. It shows a code, good for 10 minutes and one device.
3. **The other computer:** Settings → Sync → *Enter a code…*, and type it. Its collection must be
   empty, unless it already syncs with the same folder or server.
4. The first computer shows the name of the other one. Check that it is yours and let it in.

Linking with one device links with all of them. *Remove* stops syncing with a device on every
other one, as they hear of it; it keeps the cards it already had.

- **With the local network only there is no copy anywhere else.** If you lose all the devices, the
  cards are lost, even with the 24 words. Keep backups, or add a folder.
- **If the other device is not found**, enter the address shown under the code too. Guest networks
  and some routers keep devices apart. A firewall has to let NoteChest in: port 51927 (UDP; also
  TCP while a code is on the screen), and 5353 UDP for devices to find each other. With `ufw`:
  `sudo ufw allow from 192.168.0.0/16 to any port 51927` and
  `sudo ufw allow 5353/udp`. Windows asks the first
  time: allow private networks. If you say no, syncing usually still works while the other device
  accepts connections, but two devices that both refuse them cannot meet.

#### Through Tailscale

If your devices are in the same [Tailscale](https://tailscale.com) network, they sync through it as if
they were at home, with nothing else to set up. Devices are not found by themselves there: when you
link them, enter the address shown under the code that starts with `100.`. A firewall has to let
them in: with `ufw`, `sudo ufw allow in on tailscale0 to any port 51927`.

NoteChest remembers which devices it reaches that way. When one is missing and Tailscale is off, it
tells you and offers to connect it. *When Tailscale is not connected*, in *Settings → Sync*, chooses
between being asked, connecting it by itself, and doing nothing.

- **Android** opens Tailscale if it needs something from you, such as signing in.
- **Linux:** Tailscale obeys only its operator. Run `sudo tailscale set --operator=$USER` once.
- If Tailscale says it is connected but nothing gets through, NoteChest cannot tell that apart from
  the other device being off.

### Through the internet (experimental)

This method is still experimental: depending on the networks it may take long to connect, or not
manage to. Do not depend on it alone. Cards travel encrypted, as with the others.

It adds to the local network: turn that on first, and then choose *Use…* next to
*Through the internet* on every device. Both devices have to be on, with NoteChest open.

- **With a relay of yours (recommended).** Most networks do not let others in. A relay is a small
  server that introduces your devices and, when they cannot connect directly, passes on what they
  send, which it cannot read. NoteChest uses [`iroh-relay`](https://github.com/n0-computer/iroh/tree/main/iroh-relay),
  which you can run on any server with a public address, a name and a certificate. Open its ports
  443 TCP and 7842 UDP, turn on `enable_quic_addr_discovery` (without it, direct connections are
  rarely possible), and set `access.shared_token` so that nobody else can use it. That token is the
  key NoteChest asks for.
- **Without a relay,** leave the address empty. At least one of the two devices needs a public
  address, or a router that gives it one (UPnP, NAT-PMP or PCP). *Settings → Sync* says whether this
  computer has it.
- **To link a device in another network,** choose *Link a device…* and then *Copy invitation*. Send it
  in a way you trust and paste it on the other device, in *Enter a code…*. It is good for 10 minutes,
  and you still have to let the device in. It has the key of your relay, if there is one.
- NoteChest does not use relays of other companies.

### On an Android phone

Sync is in *Settings → Sync*, as on a computer (see [NoteChest on a phone](#notechest-on-a-phone)).
The steps are the same:

- **To join your other devices,** choose *Link a device…* on one of them, and *Enter a code…* on the
  phone. With a WebDAV server you can choose *Join through a WebDAV server…* instead, and enter the 24
  words. The phone must have no cards of yours yet.
- **If the phone is the first one,** choose *Set up…* and write down the 24 words.

What is different on the phone:

- It syncs only while NoteChest is on the screen, and when you leave it. Changes made on other devices
  arrive when you open it.
- It cannot use a folder. For that, use a WebDAV server or connect it to a computer that uses the folder.
- A server or relay with a certificate of your own authority needs that authority added in the
  security settings of Android.

### Good to know

- NoteChest syncs every minute, sooner after a change, and before closing. If the drive is not
  connected, it goes on when it is back.
- Cards, tags, attachments and the password of the cards are synced. Settings, history, AI
  keys and the password that opens NoteChest are not.
- **A card changed on two devices** shows a notice. *Compare…* lets you keep one version, the
  other, or both. Nothing is lost until you choose.
- **If you stop syncing** before choosing, each version becomes a card. In a protected card only the
  version shown stays on that device, so choose first.
- **After restoring a backup**, sync waits until you say in Settings → Sync whether to bring the
  latest cards from your devices or to use the backup on all of them.
- If you lose the 24 words but still have a device that syncs, your cards are safe there: stop
  syncing, set it up again with a new folder, and join the other computers to it.
- Do not choose the data folder itself, and do not let a sync service copy it while NoteChest is
  open. The sync folder is a different one.

## NoteChest on a phone

The Android app is the same NoteChest, arranged for a small screen: one thing at a time instead of
three columns. A narrow window on a computer looks the same.

- **The menu at the top left** has your tags, favorites, the recycle bin and **Settings**.
- **Hold a card** of the list for everything you can do with it: pin, tag, export, move, delete.
- **Slide the toolbar** of a card to see all of it. *Insert* has images, files, tables and links.
- **Tap a file** to open it in another app. To remove it, press Backspace from the next line.
- **Export and backup** ask where to save. *Export* in *Settings → Backups and files* makes one `.zip`.
- Android's **Back** closes what is open, one step at a time.

Your notes are in the private storage of the app: **uninstalling it deletes them**. Use *Save a
copy…* in *Settings → Backups and files*, or sync. Some things are only for computers: the connection for AI apps
(MCP), choosing folders, keyboard shortcuts and updates from inside the app.

## Keyboard shortcuts and commands

- `Ctrl+Shift+P` opens the **command palette**, which lists every command.
- To change any shortcut, open Settings → General → *Keyboard shortcuts*. This opens `keymap.json`, which lists every action name. Restart NoteChest to apply your changes.

## Where are my files?

Open the settings menu and choose **Open data folder**. Unless you use one of the options below, it is:

- Windows: `%APPDATA%\FittyAr\NoteChest\data`
- Linux: `~/.local/share/FittyAr/NoteChest` (`$XDG_DATA_HOME/FittyAr/NoteChest` when set)
- macOS: `~/Library/Application Support/FittyAr/NoteChest`

Earlier versions used `~/.local/share/notechest` on Linux and `~/Library/Application Support/ar.FittyAr.NoteChest` on macOS; NoteChest moves that folder to the new place the first time it starts. If it cannot be moved, NoteChest keeps using it.

The folder contains:

- `notechest.db`: all your cards
- `backups/`: database backups
- `logs/`: logs, which help with bug reports
- `themes/`: extra themes, as gpui-component theme JSON files
- `keymap.json`: your shortcuts

Command line options:

- `notechest --portable` stores data next to the executable.
- `notechest --data-dir <folder>` uses any folder you choose.


## Portable folders and recovery

The Windows setup offers **Install on this computer**, **Create a portable copy** and
an explicit all-users installation. For portable use, choose a writable folder on a USB
 drive, OneDrive, or another local disk. Open `notechest.exe` in that folder. Move the
entire folder, including `portable.flag` and `data/`, together. ZIP downloads remain available.

PowerShell uses the same verified setup executable:

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/FittyAr/NoteChest/main/install.ps1))) -Portable -Destination "E:\NoteChest"
```

To include an existing collection, an administrator can use **Settings → Backups and files →
Take it on a USB drive**. Select the parent folder; NoteChest creates a new `NoteChest portable`
subfolder and refuses to overwrite an existing destination. All accounts, cards,
attachments, history and card encryption are retained. MCP and automatic backups are
disabled in the copy. Re-enter AI keys stored in the original computer's credential store.
Store and system-package distributions instead direct you to the portable download.

Administrators can choose a backup folder in **Settings → Backups and files**, create a backup now,
and turn daily backups on or off. New installations make a daily copy in `backups/` by
default and keep the 10 newest automatic copies (portable copies start with it off). Checks run hourly while signed
in; a missed daily copy runs after sign-in. An unavailable folder reports an error and
is retried. Manual and safety copies are never removed by automatic retention.

**Go back to a backup** replaces the entire collection, including users and permissions;
it does not merge cards. NoteChest validates the selected `.db`, saves current edits,
creates a local safety backup, prepares the replacement and restarts. Use the restored
accounts/passwords. Local backup preferences and window dimensions stay unchanged.
Backups preserve existing encryption but do not encrypt otherwise unencrypted cards.
Passwords and external credential-store secrets cannot be recovered from a backup.

Close NoteChest before removing a USB drive or changing computers. With OneDrive, wait
until synchronization finishes before opening the folder on another computer; simultaneous
use is unsupported. NoteChest shows a warning at sign-in when its data is in a folder synced
by OneDrive, Dropbox, Google Drive or a similar service. The local process lock does not coordinate different computers.
The app remembers the window's size, position and maximized state in `local-config.json`
and reopens on the same monitor while it is connected.

**Move the data folder.** Administrators can move the whole collection with **Settings →
Data → Move…**. NoteChest copies the database (a consistent snapshot), backups, themes,
shortcuts, dictionaries and local preferences to a new `NoteChest` folder inside the one
you choose, then restarts using it. The previous folder is left untouched; delete it
once you have checked the new one. The new location is remembered in
`data-location.txt` in the user configuration folder (`%APPDATA%\FittyAr\NoteChest\config`
on Windows, `~/.config/notechest` on Linux). If that folder later goes missing
(for example, an unplugged drive), NoteChest says so at start instead of creating an empty
collection; delete `data-location.txt` to go back to the default folder. Portable copies
and folders set with `--data-dir` cannot be moved this way.


## Update channel

Settings → General → Update channel has a dropdown with **Recommended (Latest)**
(default) and **Preview (Prerelease)**. Latest follows the release designated Latest
on GitHub, even if its tag contains `beta`. Prerelease also includes testing releases
that may still have bugs. Both channels verify signed
checksums and asset signatures; neither downgrades the installed version. Changing
the choice checks immediately, and it is remembered for your account.
