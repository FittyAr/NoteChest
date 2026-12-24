# NoteChest 2.0 — Plan de reescritura en Rust + GPUI

> Estado: **aprobado** · Fecha: 2026-10-14 · Versión objetivo inicial: `2.0.0-alpha.1`

Este documento es la fuente de verdad del proyecto. `AGENTS.md` lo referencia y todo cambio de
alcance debe reflejarse aquí primero.

---

## 1. Decisiones tomadas

| # | Tema | Decisión |
|---|------|----------|
| 1 | Modo web / Docker | **Descartado**. Solo escritorio. |
| 2 | Autenticación | Configurable en el asistente de primer arranque: **multiusuario** (usuario + contraseña), **usuario único** (solo contraseña) o **sin contraseña**. |
| 3 | Bloqueo de tarjetas | Tres niveles, habilitables y elegibles por el usuario: **(A) Solo lectura** (evita ediciones accidentales, sin contraseña), **(B) Privada** (requiere contraseña para ver, título enmascarado), **(C) Cifrada** (contenido cifrado en reposo con clave derivada de contraseña). |
| 4 | Funcionalidades | Todas: etiquetas/categorías, imágenes embebidas, adjuntos, exportación (Markdown, HTML, PDF, JSON), favoritos/fijadas, orden manual, historial de versiones. |
| 5 | Búsqueda | Texto completo (título + contenido) con resaltado; alcance configurable (solo título / título + contenido / incluir etiquetas). |
| 6 | Papelera | Se mantiene (borrado lógico, restaurar, vaciar). |
| 7 | Importación | No se importa Flet, `.crd` ni backups JSON. Se admite restaurar una copia SQLite completa de NoteChest, validada y con respaldo previo obligatorio; no se combinan colecciones. El asistente de primer arranque también puede empezar desde una base existente (ver «Asistente con una base existente»). |
| 8 | Temas | Se portan los 9 temas actuales, se crean nuevos y se soportan temas JSON externos. |
| 9 | Idiomas | Se desarrolla **solo en inglés**, con infraestructura i18n completa desde el día 1 (ningún string de UI hardcodeado). La traducción se hará al final. |
| 10 | Modo portable | Se mantiene. |
| 11 | Sincronización | **En alcance** (2026-12-22; antes: fuera de alcance). Opcional, sin servidor de NoteChest y cifrada de extremo a extremo. Diseño en §11. |
| 12 | Plataformas | Windows y Linux. **Android** y después **iOS** en alcance (2026-12-22, §11.9); iOS espera una cuenta Apple Developer y un equipo o CI con macOS. **macOS queda fuera** por ahora; el código se mantiene portable para sumarlo luego. |
| 13 | Atajos | Configurables mediante keymap JSON (mismo modelo que Zed). |
| 14–15 | Editor | WYSIWYG "lo más parecido a Word sin exagerar". El usuario nunca ve Markdown. Exportación a Markdown. |
| 16 | Atajos Markdown al escribir | Sí (`# ` → título, `- ` → lista, `[] ` → checklist, etc.). |
| 17 | Corrector ortográfico | Sí. |
| 18 | UI | **GPUI + gpui-component**. **No** se hace fork de Zed. |
| 19 | ORM | **Diesel** (SQLite). |
| 20 | Licencia | **`MIT OR Apache-2.0`**, copyright **FittyAr**. |
| 21 | Toolchain | Rust stable más reciente (1.100 al 2026-12-24, el mínimo que pide GPUI 0.3.0), edición 2024. |
| 22 | Estructura | Workspace de Cargo con varios crates. |
| 23 | Limpieza | Se elimina todo el código Flet. Se conservan logos, imágenes y assets. El instalador Inno Setup se conserva y se actualiza. |
| 24 | Versión | `2.0.0-alpha.1`. |
| 25 | Idioma del repo | Código, identificadores y commits en inglés. Documentación en español e inglés. |
| 26 | Flujo Git | Conventional Commits, ramas + PR contra `main`. |
| 27 | Archivos de agente | Solo `AGENTS.md`. |
| 28 | Firma | Sin certificado pago. Microsoft Store firma el MSIX. Artefactos de release firmados con **minisign**. |
| 29 | Store / winget | Cuenta de Partner Center existente. ID winget: `FittyAr.NoteChest`. |
| 30 | Linux | Primero `.deb`, `.rpm`, AppImage; luego Flathub y AUR. |
| 31 | Actualizaciones | Aviso in-app de nueva versión (sin auto-instalar). Deshabilitado en builds de Store/winget/repos. |
| 32 | Telemetría | **Opcional y desactivada por defecto** (2026-12-06; antes: ninguna). Crate `notechest-telemetry` → servidor propio **Atalaya** (`atalaya.fitty.ar`, proyecto `notechest`, retención 30 días). Dos permisos independientes que se preguntan una vez tras iniciar sesión (casillas sin marcar; cerrar el diálogo = no enviar) y se cambian en Configuración → Diagnóstico: **(1) informes de fallos y errores** (panics y `error!` del código propio, como sobres de Sentry: mensaje depurado — sin texto entre comillas, rutas, URLs, correos, ids, números largos, usuario ni carpeta personal —, archivo y línea, versión, SO, arquitectura, canal de instalación); **(2) ping diario anónimo** (OTLP/JSON: versión, SO, arquitectura, canal, idioma; en Linux distro, versión, sesión y escritorio), sin ningún identificador. Nunca: contenido, títulos, etiquetas, nombres de archivo, rutas, usuarios, IA, ajustes, logs, host ni ids de instalación/usuario. Los builds de desarrollo no envían salvo `NOTECHEST_TELEMETRY_DSN`. |
| 33 | Bloqueo por usuario | Cada usuario tiene su **contraseña de bloqueo** (por defecto, la de inicio de sesión; puede ser distinta) y un par de claves X25519. Cada tarjeta cifrada tiene una **clave aleatoria propia**, envuelta para cada usuario con acceso (formato v2). Cambiar la contraseña solo re-sella la clave secreta del usuario. Las tarjetas v1 se migran al desbloquearlas o al cambiar la contraseña. |
| 34 | Compartir | El dueño comparte una tarjeta con otros usuarios como **ver** o **editar** (modo multiusuario). Sección "Compartidas conmigo". Solo el dueño borra, protege, etiqueta o vuelve a compartir. Las cifradas se comparten envolviendo su clave para el destinatario. |
| 35 | Usuario IA y auditoría | Existe una cuenta `notechest-ai` (tipo `ai`, sin login). Todo cambio guarda `updated_by`, el autor de cada revisión y una entrada en `activity` (actor, en nombre de quién, vía qué API key o "chat"). La IA ve exactamente lo que ve el usuario que le dio acceso. |
| 36 | MCP | Servidor MCP **HTTP (Streamable HTTP) dentro de la app**, solo en `127.0.0.1`, activable en Settings → IA, puerto configurable (7337). Autenticación con **API keys** por usuario (hash BLAKE3), con opciones *solo lectura* y *permitir privadas*; nunca cifradas. |
| 37 | Asistente IA | Presets para OpenAI, Anthropic, Gemini, Mistral, Groq, DeepSeek, xAI, OpenRouter, Together, Perplexity, Azure OpenAI, Ollama, LM Studio y personalizados. Panel de chat con herramientas (buscar, leer, crear, reescribir, editar texto, etiquetar, favoritos/fijadas, reordenar, papelera). Aplica cambios directo: revisión previa en el historial y borrados a la papelera. Toda la UI de IA se oculta hasta configurar un servicio. |
| 38 | Multimedia | Reproducción inline solo de audio libre de patentes: MP3, WAV, OGG/Vorbis y FLAC. El video, el AAC/M4A y los demás formatos se abren con el reproductor del sistema; si ninguna aplicación puede abrirlos, la app se lo informa al usuario. Sin códecs con patentes (H.264, AAC). |
| 39 | Adjuntos | Imágenes y adjuntos se arrastran dentro de la tarjeta (mover; Ctrl/Alt copia) o sobre otra tarjeta de la lista (mover; Ctrl/Alt copia). |
| 40 | Escrituras | CJK en UI y PDF (fuente de respaldo del sistema). RTL: el editor reordena los glifos según el algoritmo bidi Unicode y alinea a la derecha los párrafos RTL; etiquetas de UI en orden visual (con formas de presentación árabes); HTML con `dir="rtl"`. Límite: los inputs de una línea de gpui-component siguen mostrando RTL de izquierda a derecha. |
| 41 | Traducciones | 21 idiomas, todos salvo el inglés hechos con IA; los README lo indican y piden reportes. Por defecto se sigue el idioma del sistema (en Android, también el elegido para la app); si el usuario elige uno, ese vale siempre. |
| 42 | Barra de título | Propia, al estilo de Zed: decoraciones del cliente (`TitleBar` de gpui-component), menú de la app, ícono y título; controles de ventana dibujados por la app en Windows y Linux. |
| 43 | Tipografía | **Inter** (texto e interfaz) y **JetBrains Mono** (código), OFL 1.1, incrustadas en el binario (`notechest-doc::fonts`) y usadas también en el PDF. CJK/árabe/hebreo usan fuentes del sistema como respaldo. |
| 44 | Logo | Marca NoteChest (2026-11-22): monograma NC en papel plegado (coral/durazno), PNG con transparencia en `assets/brand/notechest/`; `python assets/brand/notechest/export.py` genera todos los tamaños (PNG, WebP, ICO) y copia a `packaging/` los iconos de Windows y Linux, las imágenes del MSIX y las del instalador. Sustituye al logo anterior (fichas apiladas), cuyos SVG y script se eliminaron. |
| 45 | Claves de IA | Las API keys de los servicios de IA se guardan en el almacén de credenciales del sistema (`keyring`: Credential Manager / Secret Service); si no está disponible, en la base con aviso. |
| 46 | Configuración | Diálogo amplio con barra lateral agrupada (App, Privacidad y seguridad, IA, Datos); la IA se divide en Servicios, Asistente y Apps de IA (MCP). Alta de servicios guiada: elegir proveedor (nube/local) → API key → modelo → nombre; opciones avanzadas plegadas. |
| 47 | Imágenes | Redimensionables con manijas: esquina mantiene proporción; bordes derecho/inferior estiran libremente (`Image.height`). Responden al ratón y al dedo. Sin tamaño elegido se ve entera (hasta el 60 % del alto de la ventana) y no se guarda ninguno, así cada equipo usa el suyo. |
| 48 | Campos de una línea | El título de la ficha y la entrada del chat usan el editor propio en modo una línea, que dispone el texto RTL correctamente. |
| 49 | Transportes de sincronización | Todos: **red local**, **WebDAV/Nextcloud**, **P2P por internet**, **carpeta**, **Google Drive** y **OneDrive**. Prioridad para los tres primeros. Se pueden activar varios a la vez (§11.5). |
| 50 | UI móvil | **GPUI** también en Android e iOS, reutilizando `notechest-editor`. Sin WebView ni UI nativa paralela. Las vistas del escritorio se adaptan al ancho: una sola aplicación, sin vistas paralelas (cambiado el 2026-12-23, §11.9). |
| 51 | Conflictos de sincronización | Nunca se descarta una edición en silencio: se elige una versión de forma determinista, se conserva la otra y el usuario decide (§11.4). |

### 1.1 ¿Por qué no un fork de Zed?

- **Licencia**: GPUI es Apache-2.0, pero la mayoría de los crates de Zed (`editor`, `workspace`,
  `project`, …) son **GPL-3.0 / AGPL-3.0**. Un fork obligaría a licenciar NoteChest como GPL.
- **Tamaño**: Zed tiene 200+ crates (LSP, colaboración, terminal, IA, extensiones). Recortarlo y
  mantenerlo sincronizado cuesta más que construir sobre GPUI.
- **gpui-component** (Longbridge, Apache-2.0) ya aporta 60+ widgets, temas, dock, render de
  Markdown/HTML y un input de texto basado en `ropey`.

**Regla**: nunca copiar código de crates GPL/AGPL de Zed. Solo se depende de `gpui`
(el oficial, Apache-2.0; hasta gpui-kit 0.9 se usaba su publicación `gpui-pre`) y crates con
licencia permisiva.

---

## 2. Stack tecnológico

Las versiones se fijan con `cargo add` (última disponible) al comenzar cada fase y se
registran en `Cargo.lock`. Valores verificados al 2026-10-14:

| Área | Crate / herramienta | Versión ref. | Licencia |
|------|---------------------|--------------|----------|
| UI framework + widgets | `gpui-kit` (agrupa `gpui` 0.3.0 + gpui-component + assets) | 1.1.0 (2026-12-24) | Apache-2.0 |
| Buffer de texto | `ropey` (vía gpui-component) | 2.0.0-beta | MIT |
| ORM | `diesel` + `diesel_migrations` (feature `sqlite`, SQLite bundled) | 2.3.x | MIT OR Apache-2.0 |
| Búsqueda | SQLite **FTS5** (tabla virtual vía migraciones SQL) | — | Dominio público |
| IDs | `uuid` (v7) | última | MIT OR Apache-2.0 |
| Fechas | `jiff` o `time` | última | MIT OR Apache-2.0 |
| Serialización | `serde`, `serde_json` | última | MIT OR Apache-2.0 |
| Errores | `thiserror` (libs), `anyhow` (bin) | última | MIT OR Apache-2.0 |
| Logs | `tracing`, `tracing-subscriber`, `tracing-appender` | última | MIT |
| Hash de contraseñas | `argon2` (RustCrypto) | última | MIT OR Apache-2.0 |
| Cifrado | `chacha20poly1305` (XChaCha20-Poly1305), `zeroize`, `rand` | última | MIT OR Apache-2.0 |
| Hash de blobs | `blake3` | última | CC0 / Apache-2.0 |
| Markdown (export) | `pulldown-cmark` / `comrak` (GFM) | última | MIT / BSD-2 |
| PDF (export) | `krilla` + `harfrust` (medición; fuentes del sistema) | última | MIT OR Apache-2.0 / MIT |
| Resaltado de código | `syntect` + `two-face` (vía gpui-component) | última | MIT |
| Imágenes | `image` | última | MIT OR Apache-2.0 |
| Corrector | `spellbook` (Hunspell-compatible) + diccionarios en_US y es_ES de `wooorm/dictionaries` (el resto se descarga a pedido) | última | MPL-2.0* / MIT-like; es_ES bajo MPL-1.1 |
| Audio (adjuntos) | `rodio` (salida vía `cpal`, sin decoders propios) + `symphonia` (MP3, WAV, OGG/Vorbis, FLAC; sin AAC ni MP4) | 0.23.0 / 0.6.1 | MIT OR Apache-2.0 / MPL-2.0* |
| i18n | `rust-i18n` | última | MIT |
| Directorios | `directories` | última | MIT OR Apache-2.0 |
| Config | `serde` + TOML (`toml`) | última | MIT OR Apache-2.0 |
| Updater | `ureq` + `semver` + `minisign-verify` + `sha2`; `zip`, `tar`, `lzma-rust2` (desempaquetado, Rust puro) | última | MIT / Apache / MIT OR Apache |
| Diálogos de archivo | `rfd` (si GPUI no expone lo necesario) | última | MIT |
| Releases | `dist` (cargo-dist) | 0.32.x | MIT OR Apache-2.0 |
| Paquetes Linux | `cargo-deb`, `cargo-generate-rpm`, `linuxdeploy` (AppImage) | última | MIT |
| Licencias | `cargo-deny`, `cargo-about` | última | MIT OR Apache-2.0 |
| Changelog | `git-cliff` | última | MIT OR Apache-2.0 |

\* **MPL-2.0** es copyleft débil a nivel de archivo: compatible con distribuir NoteChest bajo
MIT/Apache siempre que no modifiquemos los archivos de `spellbook`. Se aprueba como excepción
explícita en `deny.toml`; si se prefiere evitarlo, alternativa: implementación propia sobre
listas de palabras (más pobre). Lo mismo aplica a los crates de `symphonia` (decodificación de
audio en `notechest-media`), usados sin modificar. El video, el AAC/M4A y cualquier otro formato
quedan fuera de alcance (se evitan los códecs con patentes): la UI los abre con el reproductor del
sistema. Nunca ffmpeg, GStreamer ni libvlc.

### 2.1 Política de licencias

- `deny.toml` con allowlist: `MIT`, `Apache-2.0`, `Apache-2.0 WITH LLVM-exception`, `BSD-2-Clause`,
  `BSD-3-Clause`, `ISC`, `Zlib`, `Unicode-3.0`, `CC0-1.0`, `MPL-2.0` (solo crates listados y sin modificar:
  `spellbook`; `symphonia`, `symphonia-core`, `symphonia-common`, `symphonia-metadata`,
  `symphonia-bundle-flac`, `symphonia-bundle-mp3`, `symphonia-codec-pcm`,
  `symphonia-codec-vorbis`, `symphonia-format-ogg`, `symphonia-format-riff` [decodificación de audio, `notechest-media`]; y transitivas `cbindgen`
  [build], `dwrote` [GPUI], `option-ext` [`directories`]).
  **GPL/AGPL/LGPL prohibidas.** `cargo deny check` corre en CI y bloquea el merge.
- `cargo about generate` produce `THIRD_PARTY_LICENSES.html` en cada release y se incluye en los
  paquetes y en la pantalla "About → Licenses" de la app.
- `docs/CREDITS.md` cita proyectos de los que tomamos ideas, assets o código (con enlace y licencia).
- Todo código copiado de terceros conserva su cabecera de licencia original.

---

## 3. Arquitectura

### 3.1 Workspace

```
NoteChest/
├─ Cargo.toml                 # [workspace], dependencias compartidas, perfiles
├─ rust-toolchain.toml        # channel = "stable"
├─ crates/
│  ├─ notechest/               # bin: entrypoint, wiring, CLI args (--portable, --data-dir)
│  ├─ notechest-core/          # dominio puro: entidades, servicios, errores, traits de repos
│  ├─ notechest-db/            # Diesel: schema.rs, migraciones, impl de repositorios
│  ├─ notechest-crypto/        # argon2, cifrado de tarjetas, manejo de claves en memoria
│  ├─ notechest-doc/           # modelo de documento + exportadores (md, html, pdf, json)
│  ├─ notechest-editor/        # widget GPUI del editor WYSIWYG
│  ├─ notechest-ui/            # vistas GPUI: shell, lista, wizard, settings, diálogos (escritorio y móvil)
│  ├─ notechest-i18n/          # carga de locales (en.yml) + macro t!()
│  ├─ notechest-media/         # reproducción inline de audio MP3/WAV/OGG/FLAC (sin GPUI)
│  ├─ notechest-ai/            # cliente LLM bloqueante: presets, formatos de API, tool calling
│  ├─ notechest-mcp/           # servidor MCP Streamable HTTP (tiny_http), herramientas vía trait
│  ├─ notechest-agent/         # herramientas de la IA sobre la DB (compartidas por MCP y chat)
│  ├─ notechest-sync/          # motor de sincronización: estados fusionables, bóveda, conflictos, vinculación
│  ├─ notechest-transport/     # conexiones: red local e internet (iroh), WebDAV (ureq)
│  ├─ notechest-devices/       # sincronización en uso: configuración, rondas y textos (escritorio y móvil)
│  ├─ notechest-telemetry/     # informes de fallos y ping diario opcionales (Atalaya), sin GPUI
│  └─ notechest-updater/       # chequeo de versión + verificación minisign
├─ assets/                    # iconos, logos, temas JSON, keymaps, fuentes, diccionarios
├─ locales/en.yml
├─ packaging/
│  ├─ windows/installer.iss   # Inno Setup actualizado
│  ├─ windows/msix/           # AppxManifest.xml + assets de Store
│  └─ linux/                  # .desktop, metainfo AppStream, iconos, AppImage, flatpak
├─ docs/
├─ scripts/                   # check_locales.py, gen-themes.py, …
└─ .github/workflows/
```

Dependencias permitidas entre crates (sin ciclos):
`core` ← `db`, `crypto`, `doc` ← `editor` ← `ui` ← `notechest` (bin). `core` no depende de GPUI ni de Diesel.

### 3.2 Modelo de documento (lo que guarda el editor)

Como el editor tiene capacidades tipo Word (colores, alineación) que Markdown no expresa,
el formato canónico es un **árbol de bloques JSON versionado** (`doc_version`), similar a
ProseMirror/Notion:

- **Bloques**: `paragraph`, `heading(1..3)`, `bullet_list`, `ordered_list`, `check_list`,
  `quote`, `code_block(lang)`, `table`, `image(blob_id, width)`, `attachment(blob_id)`,
  `divider`, `callout`.
- **Atributos de bloque**: alineación (izq/centro/der/justificado), sangría.
- **Marcas inline**: bold, italic, underline, strike, code, link, color de texto, resaltado,
  tamaño (pequeño/normal/grande/muy grande — escala fija, no libre), super/subíndice.
- **Exportación**: Markdown (GFM; lo no expresable se degrada o usa HTML inline opcional),
  HTML, PDF, JSON (copia fiel).
- Se guarda también `plain_text` derivado para FTS5 y vista previa en la lista.

### 3.3 Base de datos (Diesel + SQLite)

Base para la sincronización: PK `UUIDv7` (texto), `created_at`, `updated_at`, `deleted_at`
(tombstone) y `rev` (contador **local**). No alcanza por sí sola: no hay `device_id` ni versión de
origen, y `rev` no detecta ediciones simultáneas. Lo que falta está en §11.3.

| Tabla | Campos principales |
|-------|-------------------|
| `users` | id, username, password_hash (argon2id, null si sin contraseña), display_name, is_admin, settings_json, created/updated/deleted |
| `cards` | id, owner_id, title, content_json, plain_text, lock_mode (`none`/`read_only`/`private`/`encrypted`), encrypted_payload, crypto_meta, is_pinned, is_favorite, sort_key (fraccional), created/updated/deleted, rev |
| `card_revisions` | id, card_id, content_json (o cifrado), title, created_at — historial con límite configurable |
| `tags` | id, owner_id, name, color |
| `card_tags` | card_id, tag_id, created/updated/deleted, rev |
| `blobs` | id (blake3), mime, size, data (BLOB) — imágenes y adjuntos, deduplicados |
| `card_blobs` | card_id, blob_id |
| `app_settings` | key, value_json — config global (modo de auth, etc.) |
| `cards_fts` | tabla virtual FTS5 (title, plain_text) mantenida con triggers |

- Migraciones embebidas (`embed_migrations!`) aplicadas al arrancar, con backup automático previo.
- Acceso a DB en hilo de fondo (`cx.background_executor()`), nunca en el hilo de UI.
- Pragmas: `journal_mode=WAL`, `foreign_keys=ON`, `secure_delete=ON`, `busy_timeout`.
  Al cifrar una tarjeta se hace `wal_checkpoint(TRUNCATE)`; `cards_fts` usa la opción FTS5
  `secure-delete`, así el texto plano reemplazado no queda en páginas libres, el WAL ni el índice.
- Las tarjetas cifradas no se indexan en FTS (solo título si no es privada).
- Migración `2026-10-15-000000_ai_sharing`: `users.kind/lock_hash/public_key/secret_key`,
  `cards.updated_by`, `card_revisions.author_id`, tablas `card_shares`, `card_keys`, `api_keys`
  y `activity`.
- Migración `2026-10-19-000000_sync_links`: `card_shares` y `card_tags` ganan
  `updated_at`/`deleted_at`/`rev` (y `card_tags.created_at`); quitar un tag o dejar de compartir
  es un soft delete y volver a agregarlo revive la fila.
- **Excepciones al soft delete** (no son entidades sincronizadas o son secretos):
  `card_keys` (claves envueltas: se borran de verdad al dejar de compartir o descifrar),
  `card_revisions` (historial local: se podan, se borran al cifrar/descifrar y al limpiar el
  historial; al rotar la clave de una tarjeta cifrada se re-cifran o se borran), y el purgado
  de la papelera (que además vacía el `summary` de su `activity`).
- Una tarjeta en la papelera queda congelada: la DB rechaza editarla, protegerla, fijarla,
  etiquetarla, moverla o compartirla hasta restaurarla, y deja de verse para quienes la
  tienen compartida.

### 3.4 Autenticación y bloqueo

- **Modo de auth** se elige en el asistente de primer arranque (para las builds de Store no hay
  forma práctica de preguntar en el instalador, por eso es en el primer arranque).
  Modificable luego por un admin en Settings.
  - *Multiusuario*: pantalla de login; el primer usuario es admin y gestiona usuarios.
  - *Usuario único*: pantalla de solo contraseña.
  - *Sin contraseña*: entra directo.
- Bloqueo automático por inactividad (configurable) y al minimizar (opcional).
- **Niveles de bloqueo por tarjeta**:
  - *Solo lectura*: el editor queda inmutable; un clic en el candado (o atajo) desbloquea.
  - *Privada*: título enmascarado, contenido oculto hasta ingresar contraseña; re-bloqueo temporal.
  - *Cifrada*: contenido con XChaCha20-Poly1305 bajo una clave aleatoria por tarjeta, envuelta
    (X25519 + BLAKE3 + XChaCha20) para cada usuario con acceso; la clave secreta del usuario se
    sella con Argon2id bajo su contraseña de bloqueo. Claves en memoria con `zeroize`.
    Advertencia clara: contraseña perdida = datos perdidos.
  - *Rotación al dejar de compartir*: cuando el dueño quita a alguien de una tarjeta cifrada,
    en la misma transacción la tarjeta pasa a una **clave nueva** (`KeyRotation`): el contenido
    actual y las revisiones se re-cifran con ella, las revisiones que no se pueden re-cifrar
    se borran y la clave se envuelve solo para el dueño y quienes siguen con acceso. Cada
    payload v2 guarda un `key_id` (huella pública de la clave), y la DB rechaza guardar con
    una clave rotada (`LockModeMismatch`). **Garantía**: una clave de tarjeta que el usuario
    quitado haya conservado no abre nada escrito después, ni el historial que queda. Lo que
    ya vio antes no se puede "des-ver": las imágenes y adjuntos sellados conservan su clave
    por blob (guardada dentro del documento, ahora bajo la clave nueva); los nuevos usan
    claves nuevas. Si un destinatario se va por su cuenta no hay rotación (no es de fiar
    para re-cifrar), solo se borra su clave envuelta.
- Settings permite habilitar/deshabilitar cada nivel y elegir el nivel por defecto.

### 3.5 Editor WYSIWYG (`notechest-editor`) — módulo de mayor riesgo

Componente propio sobre primitivas de texto de GPUI (`TextLayout`, `ShapedLine`,
`InputHandler` para IME), sin código GPL de Zed:

- Modelo: árbol de bloques (3.2) + selección/cursor por (bloque, offset). Cada bloque usa un `ropey`.
- Operaciones como transacciones → **undo/redo** con agrupación.
- Barra de herramientas tipo Word (compacta) + menú contextual + atajos (`Ctrl+B/I/U`, etc.).
- Atajos Markdown al escribir (input rules) y "slash menu" (`/` para insertar bloque).
- Pegado: texto plano, HTML (convertido al modelo), imágenes del portapapeles.
- Drag & drop de imágenes y archivos.
- Tablas: insertar/quitar filas/columnas, navegación con Tab.
- Corrector ortográfico con subrayado y sugerencias en menú contextual.
- IME y accesibilidad: soporte de IME desde el inicio; accesibilidad según lo que exponga GPUI.

Se valida con un **spike temprano** (Fase 1) antes de construir el resto de la UI sobre él.

### 3.6 UI

- Layout: sidebar (búsqueda, filtros por etiqueta, favoritos, papelera) + lista de tarjetas +
  panel de tarjeta (editor). Ventana redimensionable, estado persistido.
- Componentes de gpui-component (List, Input, Dialog, Popover, Sidebar, Dock, Theme).
- Temas: los 9 actuales (snow, midnight, cyber, forest, nordic, sunset, lavender, ocean,
  graphite) + nuevos (p. ej. "paper", "solarized light/dark", "high contrast"), en JSON en
  `assets/themes/`, más carpeta de temas del usuario.
- Keymap por defecto en `assets/keymaps/default.json`, override en el directorio de config.
- Command palette (`Ctrl+Shift+P`).

### 3.7 Datos y configuración en disco

- Estándar: carpeta `FittyAr/NoteChest`, compartida por todas las apps FittyAr: Windows
  `%APPDATA%\FittyAr\NoteChest\data` (`directories::ProjectDirs`), Linux
  `$XDG_DATA_HOME/FittyAr/NoteChest` (`~/.local/share` si no está), macOS
  `~/Library/Application Support/FittyAr/NoteChest`. La carpeta anterior (`$XDG_DATA_HOME/notechest`,
  `ar.FittyAr.NoteChest` en macOS) se renombra al arrancar: nunca se borra ni se mezcla, y si no se
  puede mover se sigue usando.
- Portable: si existe `portable.flag` (o `--portable`) junto al ejecutable, o ya hay un
  `data/notechest.db` junto a él (carpeta copiada o sincronizada, p. ej. en OneDrive), todo va en `./data`.
- Archivos: `notechest.db` (incluye toda la configuración: global en `app_settings`, preferencias en
  cada usuario), `keymap.json`, `themes/`, `logs/`, `backups/`. No hay `settings.toml`.
- `telemetry.json`: permisos de diagnóstico del equipo (no por usuario: se leen antes de iniciar
  sesión) y el día del último ping; `telemetry/pending/`: informes de fallos a enviar (JSON legible,
  máx. 20). Sin permiso no se escribe ningún informe y los pendientes se borran.

---

## 4. Convenciones (resumen; detalle en `AGENTS.md`)

- `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo deny check` deben pasar.
- Sin `unwrap()`/`expect()` fuera de tests salvo invariantes documentadas.
- Errores tipados por crate (`thiserror`); `anyhow` solo en el bin.
- Todo string visible pasa por `t!()`; se escribe primero en `locales/en.yml` y se traduce en todos los demás archivos de `locales/`; un test falla si a un idioma le falta un texto o cambia sus marcadores.
- Tests: unitarios en cada crate, integración de DB con SQLite en memoria, tests de
  ida y vuelta del modelo de documento y exportadores, tests de UI con `gpui::TestAppContext`.
- Conventional Commits (`feat:`, `fix:`, `chore:`, `docs:`, `refactor:`, `test:`, `ci:`, `build:`).
  Ramas `feat/...`, `fix/...`, `chore/...`; PR contra `main`, squash merge, título del PR = commit.

---

## 5. CI/CD y distribución

### 5.1 Workflows

| Workflow | Disparador | Jobs |
|----------|-----------|------|
| `ci.yml` | PR y push a `main` | fmt, clippy, test (matriz Windows/Linux), `cargo deny`, título de PR semántico |
| `release.yml` | tag `v*` | generado/ampliado desde `dist`: build por target, archivos, instaladores shell/PowerShell, Inno Setup, MSIX, `.deb`, `.rpm`, AppImage, `SHA256SUMS`, firma minisign, licencias de terceros, GitHub Release con changelog `git-cliff` |
| `winget.yml` | llamado por `release.yml` (post-announce job, con la release ya publicada) | `winget-releaser` → PR a `microsoft/winget-pkgs` para `FittyAr.NoteChest` (requiere PAT `WINGET_TOKEN`; la primera versión se envía a mano) |
| `store.yml` | manual / release estable | sube el MSIX a Partner Center (`msstore` CLI; secretos de Azure AD de Partner Center) |

Targets: `x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`, `x86_64-unknown-linux-gnu`,
`aarch64-unknown-linux-gnu`. (macOS se agregará cuando exista cuenta Apple Developer.)

### 5.2 Instalación con un comando

```powershell
irm https://raw.githubusercontent.com/FittyAr/NoteChest/main/install.ps1 | iex
```
```bash
curl -fsSL https://raw.githubusercontent.com/FittyAr/NoteChest/main/install.sh | sh
```
```powershell
winget install FittyAr.NoteChest
```

`install.ps1` e `install.sh` (raíz del repo, servidos desde `main`) no están atados a una versión:
consultan la API de GitHub e instalan la release más nueva (estable, o la pre-release más nueva si
no hay una estable posterior; `-Stable`/`--stable` y `-Version`/`--version` lo cambian), verifican
el SHA-256 contra el `SHA256SUMS` firmado y las firmas minisign (minisign oficial descargado y
fijado por SHA-256 si no está instalado), y crean los accesos directos:
- **Windows**: `install.ps1` descarga y verifica el instalador Inno Setup `.exe` de la arquitectura.
  Delega la instalación por usuario a `%LOCALAPPDATA%\Programs\FittyAr\NoteChest`, accesos y
  desinstalación en Inno. `-Portable -Destination <carpeta>` prepara una copia sin registro, PATH
  ni accesos. La migración retira registros anteriores solamente tras instalar correctamente;
  conserva carpetas y datos existentes.
- **Linux**: `~/.local/lib/FittyAr/NoteChest` + enlace `~/.local/bin/notechest`, `.desktop` en
  `~/.local/share/applications`, íconos hicolor y acceso en el escritorio (`xdg-user-dir`).
Migran la instalación anterior de cargo-dist (`~/.notechest/bin`). Inspirado en el instalador de
Pairee (mismo autor).

### 5.3 Firma

- **minisign**: clave secreta en el secreto `MINISIGN_SECRET_KEY` (+ password). Se firman todos los
  artefactos y `SHA256SUMS`. La clave pública va en el README, en `docs/` y embebida en el updater.
- **Windows**: el MSIX lo firma Microsoft Store. Los `.exe`/instalador Inno quedan sin firma
  Authenticode (SmartScreen avisará; documentado). Opción futura: Azure Trusted Signing.
- **macOS**: fuera de alcance por ahora.

### 5.4 Updater

Consulta las releases de GitHub al arrancar (configurable, desactivable), compara `semver`
(canal por usuario: Latest sigue la designación de GitHub; Prerelease incluye versiones de prueba) y solo anuncia releases cuyo
`SHA256SUMS` lleva una firma minisign válida de la clave embebida (`PUBLIC_KEY`).

Actualización automática (`notechest-updater`, sin GPUI, funciones bloqueantes en el executor de
fondo), al estilo de Zed (solo ideas; nada de su código GPL):

1. **Tipo de instalación** (`InstallKind::detect`): Store/MSIX (`WindowsApps`), gestor de
   paquetes Linux (`/usr`, salvo `/usr/local`), Flatpak (`FLATPAK_ID`), Snap (`SNAP`), AppImage
   (`APPIMAGE`), Inno Setup (`unins000.exe` junto al exe), portable (`portable.flag`) o binario
   suelto en carpeta escribible (`install.ps1`/`install.sh`, archivo descomprimido).
   Store, gestores de paquetes, Flatpak, Snap y copias en carpetas de solo lectura **no** se
   autoactualizan: siguen con el aviso y el enlace a la release.
2. **Asset**: `.zip` (Windows) o `.tar.xz` (Linux) para binario suelto/portable, el `.AppImage`
   de la arquitectura, o el `-setup-<arch>.exe` de Inno Setup.
3. **Descarga** con progreso y cancelación a un temporal junto al destino (mismo sistema de
   archivos). Se exigen **ambas** verificaciones: SHA-256 contra el `SHA256SUMS` firmado y la
   firma `.minisig` propia del asset (comentario de confianza con tag y nombre de archivo).
   Cualquier diferencia cancela la instalación.
4. **Instalación**: archivo → se desempaqueta junto al exe y cada archivo incluido reemplaza al
   instalado (en Windows el exe en uso se renombra a `notechest.exe.old`, borrado en el siguiente
   arranque por `cleanup_after_update`; en Linux, rename atómico). AppImage → se reemplaza el
   archivo (temporal + chmod + rename). Inno Setup → se ejecuta el instalador con
   `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS /RELAUNCH` y la app sale; el
   instalador la vuelve a abrir (`[Run]` con `/RELAUNCH`).
5. **Reinicio**: `restart(exe)` lanza el nuevo ejecutable con los mismos argumentos y la app sale.

Feature `update-check` en `notechest-ui` para desactivarlo en builds de tienda/paquete.

---

## 6. Fases

Cada fase termina con PR(s) mergeados, CI verde y criterios de aceptación cumplidos.

### Fase 0 — Limpieza y andamiaje
1. Rama `chore/rust-rewrite-bootstrap`.
2. Eliminar código Flet: `src/`, `tests/`, `docker/`, `lang/`, `main.py`, `requirements.txt`,
   `run.ps1`, `run.sh`, `build.spec`, docs obsoletas (`ANALISIS.md`, `MIGRACION.md`,
   `auth_redirect_fix.md`, `markdown_editor_*.md`, `compilacion_y_release.md`, `signing.md`,
   READMEs traducidos), workflow `release.yml` actual.
3. Conservar `assets/` y mover `installer.iss` → `packaging/windows/installer.iss` (se actualiza en Fase 8;
   se mantiene el `AppId` GUID original).
4. Crear: `.gitignore` (Rust + IDE + OS), `.gitattributes`, `.editorconfig`, `rust-toolchain.toml`,
   `rustfmt.toml`, `clippy.toml`, `deny.toml`, `about.toml`, `cliff.toml`, `LICENSE-MIT`,
   `LICENSE-APACHE` (FittyAr), `README.md` + `README.es.md`, `AGENTS.md`, `CONTRIBUTING.md`,
   `docs/CREDITS.md`, `.github/` (ci.yml, plantillas de PR/issue, dependabot para cargo y actions).
5. Workspace con todos los crates vacíos; el bin abre una ventana GPUI "Hello NoteChest".
- **Aceptación**: `cargo build` en Windows y Linux en CI, `cargo deny` verde.

### Fase 1 — Spike del editor (riesgo técnico)
- Prototipo en `notechest-editor`: párrafos + headings + bold/italic, cursor, selección con
  mouse/teclado, IME, undo/redo, copy/paste de texto plano, varios miles de palabras sin lag.
- **Aceptación**: demo funcional en `examples/` y documento corto con decisiones/límites.
  Si el enfoque no escala, se replantea aquí, no después.

### Fase 2 — Núcleo de datos
- `notechest-core` (entidades, servicios, traits), `notechest-db` (schema, migraciones, repos, FTS5,
  triggers, backups), `notechest-doc` (modelo + serialización + `plain_text`).
- **Aceptación**: tests de repos y de búsqueda; ida y vuelta JSON del documento.

### Fase 3 — Shell de la aplicación
- Ventana, sidebar, lista de tarjetas, crear/renombrar/borrar/restaurar, papelera, búsqueda
  configurable con resaltado, temas (9 + nuevos + externos), keymap, command palette,
  Settings (General/Apariencia/Editor/Seguridad/Datos/Acerca de), i18n, modo portable, logs.
- **Aceptación**: CRUD completo con editor básico de Fase 1.

### Fase 4 — Seguridad
- Asistente de primer arranque (idioma, almacenamiento estándar/portable, modo de auth, tema).
- Login multiusuario / contraseña única / sin contraseña; gestión de usuarios (admin).
- Bloqueo por inactividad; niveles de tarjeta Solo lectura / Privada / Cifrada; cambio de contraseña
  con re-cifrado.
- **Aceptación**: tests de crypto (vectores, contraseña incorrecta, corrupción), flujos de UI.

### Fase 5 — Editor completo
- Listas (todas), checklists, citas, divisor, bloques de código con resaltado, tablas, links,
  colores, resaltado, tamaños, alineación, sangría, imágenes (pegar/arrastrar/redimensionar),
  adjuntos, atajos Markdown, slash menu, pegado HTML, buscar/reemplazar dentro de la tarjeta.
- **Aceptación**: suite de tests del modelo y de input rules; prueba manual guiada.

### Fase 6 — Organización y exportación
- Etiquetas con color, filtros, favoritos, fijadas, orden manual (drag & drop), historial de
  versiones con vista/restauración, exportación de tarjeta o colección a Markdown/HTML/PDF/JSON.
- **Aceptación**: exportaciones validadas con fixtures (golden files).

### Fase 7 — Corrector ortográfico
- `spellbook` + diccionario en_US, subrayado, sugerencias, "agregar al diccionario", activar/desactivar,
  diccionarios por idioma preparados para la traducción.
- en_US y es_ES vienen en todos los paquetes de escritorio; en el teléfono se descargan como los
  demás, desde Ajustes → Editor. Los demás idiomas de la interfaz con diccionario
  Hunspell (de, fa, fr, it, ko, nl, pl, pt-BR, ru, uk, vi) se descargan a pedido desde Ajustes, del
  mismo commit fijado de `wooorm/dictionaries` y verificados con SHA-256, a la carpeta de datos del
  usuario. No forman parte de la distribución de NoteChest (algunos son GPL; los baja el usuario).
- Al cambiar el idioma de la interfaz se elige el diccionario de ese idioma si está instalado; se
  puede elegir otro en Ajustes → Editor.

### Fase 8 — Empaquetado y distribución
- `dist` + jobs extra: Inno Setup actualizado (branding actual, idiomas),
  MSIX + Store, `.deb`/`.rpm`/AppImage, minisign, `THIRD_PARTY_LICENSES`, winget, updater.
- **Aceptación**: tag `v2.0.0-alpha.1` publica una release completa e instalable por cada vía.

### Fase 9 — Pulido y estable
- Rendimiento (10k tarjetas), accesibilidad, docs de usuario (es/en), `CREDITS.md` completo,
  entrega de `locales/en.yml` para traducción, Flathub y AUR, `2.0.0`.

---

## 7. Riesgos

| Riesgo | Mitigación |
|--------|-----------|
| GPUI es pre-1.0 y su API cambia | Pin exacto igual al de gpui-component; actualizar juntos; aislar GPUI en `editor`/`ui`. |
| Editor WYSIWYG es complejo | Spike en Fase 1; alcance "Word sin exagerar"; modelo propio simple. |
| Sin firma Authenticode / Apple | Store para Windows firmado, minisign + documentación; evaluar Azure Trusted Signing. |
| Dependencias Linux de GPUI (Vulkan, Wayland/X11) | Documentar requisitos; AppImage/Flatpak empaquetan lo necesario. |
| MPL-2.0 del corrector | Excepción explícita y sin modificar el crate; alternativa documentada. |
| Pérdida de datos cifrados | Advertencias, backups automáticos, tests exhaustivos. |
| GPUI móvil es experimental (IME, accesibilidad, ciclo de vida) | Spike con criterios de salida antes de construir la app (§11.9). Si falla, decide el mantenedor. |
| La sincronización pierde o resucita datos | Motor probado entre escritorios antes del móvil; simulación con fallos; respaldo previo obligatorio (§11.10). |
| Repetidores de terceros en P2P | Nunca activos por defecto; repetidor propio configurable (§11.5). |

---

## 8. Puntos resueltos

1. No hay importación Flet, `.crd` ni JSON. Se admite restauración de respaldos SQLite completos con validación y copia de seguridad previa.
2. Se acepta la excepción MPL-2.0 para `spellbook`.
3. macOS queda fuera hasta contar con cuenta Apple Developer. iOS depende de lo mismo (§11.9).

---

## 9. Estado (2026-10-14)

| Fase | Estado | PR |
|------|--------|----|
| 0 — Limpieza y andamiaje | ✅ | #1 |
| 1 — Spike del editor | ✅ (validado con tests de interacción GPUI) | #2 |
| 2 — Núcleo de datos | ✅ | #2 |
| 3 — Shell de la aplicación | ✅ | #3 |
| 4 — Seguridad | ✅ | #3, #4 |
| 5 — Editor completo | ✅ (buscar/reemplazar y menú `/` en #4) | #2, #4 |
| 6 — Organización y exportación | ✅ | #3 |
| 7 — Corrector ortográfico | ✅ (diccionarios descargados en CI) | #3 |
| 8 — Empaquetado y distribución | ✅ configurado; se valida con el primer tag | #3 |
| 9 — Pulido y estable | 🔶 en curso | — |
| 10 — IA, compartir y multimedia (`2.0.0-alpha.2`) | ✅ | — |

Fase 10 (decisiones 33–41): bloqueo por usuario con claves por tarjeta, compartir tarjetas,
usuario IA con auditoría, servidor MCP con API keys, asistente IA con presets, reproducción de
audio/video, arrastre de adjuntos, CJK/RTL y 20 traducciones. Corregido el cierre inesperado al
insertar un link (doble préstamo de la entidad del editor).

Revisión de los PR #1–#4 (incluida en #4): imágenes y adjuntos de tarjetas cifradas sellados con
una clave por blob guardada dentro del documento cifrado (`sealed:<id>:<clave>`); el updater solo
anuncia releases con `SHA256SUMS` firmado por la clave minisign incrustada; `cards_fts` enlazado
por `card_id`; búsqueda sin mayúsculas con plegado Unicode; Argon2, diccionarios y lecturas del
login fuera del hilo de UI.

Pendiente (el seguimiento vivo está en el tablero Cardscape "Cardfile 2"; ver `AGENTS.md` →
"Task board"):

- Primer release `v2.0.0-alpha.1`: secreto y variable minisign ya configurados; falta `WINGET_TOKEN`
  (`docs/RELEASING.md`), crear el tag y revisar
  los artefactos generados por el pipeline.
- Primera publicación manual en winget (`wingetcreate new`) y en Microsoft Store (Partner Center).
- Traducciones: los 21 idiomas incluyen todas las claves actuales; revisar la calidad lingüística
  con hablantes nativos. `python scripts/check-locales.py --all` verifica cobertura y variables.
- Flathub y AUR.
- Pegado de HTML enriquecido: GPUI expone el portapapeles solo como texto, imagen o rutas; hoy se
  pega texto plano o Markdown.
- Rendimiento con decenas de miles de tarjetas: contadores con `COUNT(*)` en vez de listar.
- macOS cuando exista cuenta Apple Developer.


## 10. Ventana, portabilidad y recuperación (2026-11-03)

- `local-config.json` versionado en la carpeta de datos conserva tamaño normal en píxeles
  lógicos y estado maximizado, identidad local de colección, destino de respaldo (absoluto
  o relativo), programación y retención. Restaurar la DB no reemplaza estas preferencias.
- Instalador Windows único: instalado por usuario (predeterminado), para todos los usuarios
  mediante elevación explícita, o portable sin integración con Windows. `/MODE=installed|portable`
  y `/DIR` sirven también a PowerShell. Los marcadores evitan repetir almacenamiento en el
  asistente y rechazan conversiones implícitas. ZIP continúa para uso manual y actualización portable.
- Administradores: copias manuales, automáticas opcionales cada 24 horas con comprobación horaria
  mientras la app está abierta (10 automáticas por defecto), restauración completa y creación de
  portable con toda la colección. Un destino desconectado se informa y se reintenta; no se instala
  servicio ni tarea del sistema. La retención se limita a las automáticas de la misma colección.
- Instantáneas SQLite con `VACUUM INTO`, integridad verificada, publicación desde temporal y
  nombres únicos. Los respaldos previos a migración siguen siendo locales y obligatorios.
- Restauración: guardar editor, detener MCP, respaldo local obligatorio, validar/migrar un
  reemplazo y congelar la conexión; al reiniciar y adquirir el bloqueo de proceso se reemplaza
  la DB con registro de recuperación. Se rechazan bases ajenas, corruptas o de versiones futuras.
  Se conservan el respaldo fuente y las copias de seguridad; no se fusionan usuarios ni tarjetas.
- Portable desde la app: destino nuevo, publicación desde staging, ejecutable/recursos,
  DB consistente, temas, keymap y diccionarios personales. Sin logs, temporales, respaldos previos
  ni extracción de credenciales del sistema. MCP y programación desactivados en la copia.
- Todas las operaciones se serializan; un bloqueo del sistema operativo por DB impide dos
  procesos locales sobre la misma colección. No es un bloqueo entre equipos sincronizados.
- OneDrive: cerrar NoteChest y esperar a que termine de sincronizar antes de usar otro equipo;
  no se incorpora sincronización simultánea (de la base como archivo; la sincronización de §11
  funciona de otra forma). Pendrive: cerrar antes de extraer.


### Canal del actualizador y release de prueba (2026-11-04)

- Configuración → General ofrece Latest (predeterminado) o Prerelease por usuario,
  independientemente de si el binario actual tiene sufijo beta. Latest consulta
  `/releases/latest`: una beta promovida por el mantenedor sigue siendo Latest.
- Prerelease considera también releases normales publicadas. Se mantienen firmas,
  comprobaciones SHA-256 y comparación semver estrictamente creciente; no hay downgrade.
- `2.0.0-beta.3` se publica como prerelease; pasar a Latest queda a cargo del mantenedor
  después de probarla. Se actualizan pulldown-cmark y async-executor para desbloquear
  los controles de dependencias requeridos antes de integrar y publicar.


### Actualización de dependencias (2026-11-04)

Se actualizan las dependencias directas y transitivas publicadas compatibles con Rust
stable, incluido gpui-kit 0.9.0 junto con GPUI 0.3.11. El `gpui-pre` de pruebas se declara
en el workspace y permanece alineado con el pin del kit. libsqlite3-sys queda en 0.38.2:
Diesel 2.3.14 exige `<0.39` y no permite enlazar dos versiones de SQLite. Se conservan las
restricciones de licencia y las APIs públicas se adaptan sin migrar datos de usuarios.
Las acciones de CI se fijan a los SHA de sus últimas versiones publicadas; cargo-dist
se actualiza a 0.33.0 (0.34.0 genera rutas inválidas para los jobs personalizados) y regenera su workflow desde dist-workspace.toml.


### gpui-kit 1.1.0 y el GPUI oficial (2026-12-24)

gpui-kit 1.x deja `gpui-pre` y usa el **GPUI oficial**, `gpui` 0.3.0. NoteChest lo sigue, en el
escritorio y en Android; exige Rust 1.100. El motivo fue Linux y Android: el dibujo de GPUI 0.3.11 no
usaba el desplazamiento de cada glifo, y los signos del bengalí caían fuera de lugar.

- **Bidi del editor.** Los motores de texto entregan ahora las líneas RTL en orden visual, y GPUI las
  corta como si se leyeran de izquierda a derecha. El editor corta él mismo las filas en el orden del
  texto, da forma a cada una por separado y solo reordena si la plataforma no lo hizo.
- **Fuentes.** El kit busca al iniciar una fuente monoespaciada del sistema, y GPUI termina la app si no
  halla ninguna (Android, Linux con pocas fuentes). Las fuentes incluidas se cargan antes
  (`themes::start`) y ningún tema las cambia.
- **Dirección.** El kit refleja sus componentes si el sistema usa un idioma RTL. Nuestras vistas no se
  reflejan, así que se fija la dirección de izquierda a derecha.
- **Android.** `gpui-mobile` aún no admite GPUI 0.3.0: `gpui-mobile.patch` incluye la parte de Android
  del [PR 66](https://github.com/longbridge/gpui-mobile/pull/66), que se quita cuando se integre.
- **Límite conocido.** Con Noto Sans Bengali en Linux, la conjunción con র (como «প্র») muestra el
  hasanta suelto. Ya ocurría antes: `harfrust` (0.5.2, fijado por `cosmic-text`, y también 0.12.0)
  evalúa mal las reglas contextuales de formato 3 (`SequenceContextFormat3::would_apply`). Hay que
  corregirlo en ese proyecto.

El empaquetado Windows usa Inno Setup 7.1.1, descargado de la release oficial con SHA-256
fijado y extraído en modo portable dentro de la carpeta de herramientas del build.
El mismo script compila los instaladores de CI y release; no requiere instalar NoteChest
ni registrar el compilador en el equipo del mantenedor.

### Corrección de traducciones y selección de canal (2026-11-04)

- El selector de canal tiene una fila propia y la descripción se ajusta al ancho disponible,
  incluso al usar la ventana mínima. Las opciones explican su finalidad: Recommended (Latest)
  y Preview (Prerelease); las versiones de prueba pueden contener errores y no hay downgrade.
- Se completan las 51 claves pendientes en los 20 idiomas distintos del inglés, incluidos
  respaldos, restauración, copia portable y diccionarios. Los mensajes nuevos del instalador
  se traducen en sus cinco idiomas. Esta entrega incluye traducciones por petición explícita
  del mantenedor, además de las claves de desarrollo en inglés.
- La corrección se entrega como `2.0.0-beta.4` prerelease; la promoción a Latest
  sigue siendo una decisión del mantenedor después de probarla.

### Auditoría previa a 2.0.0 (2026-11-22)

- Cerrar la ventana (X, Alt+F4 o el botón de cierre que dibuja gpui-component en Linux) pasa por
  el mismo camino que *Salir*: se guarda la tarjeta abierta antes de cerrar. Si el guardado
  falla, se pregunta antes de salir en vez de perder los cambios en silencio.
- Al guardar contenido, la versión escrita por otro autor (IA, cliente MCP u otro usuario) se
  conserva siempre en el historial, aunque no haya pasado el intervalo entre instantáneas.
- Volver a pegar una imagen huérfana renueva su período de gracia frente a la recolección.
- Los respaldos diarios automáticos vienen activados por defecto en instalaciones nuevas.
- Aviso al iniciar si los datos están en una carpeta sincronizada (OneDrive, Dropbox, Google
  Drive, iCloud, Nextcloud, pCloud, MEGA).
- MSIX: la virtualización de escritura de AppData se desactiva **solo** para
  `%APPDATA%\FittyAr\NoteChest` (y el `FittyAr\Cardfile` anterior al cambio de nombre) con
  virtualización flexible (`virtualization:ExcludedDirectories` + `unvirtualizedResources`);
  requiere **Windows 11**. La Store rechazó (2026-12-04, política 10.6.3) la versión anterior,
  que la desactivaba para todo AppData con Windows 10 1903 como mínimo. Windows 10 sigue
  cubierto por el instalador, winget y la versión portable. El manifiesto declara los 21 idiomas.
- Store: política de privacidad en `docs/PRIVACY.md` y botón *Reportar* en el asistente
  (política 11.16 de contenido generado por IA).

### Ventana y ubicación de los datos (2026-11-22)

- La ventana recuerda tamaño, posición y estado maximizado. Al abrir se usa el monitor donde
  estaba (GPUI solo acepta una posición dentro del `display_id` indicado); si ese monitor ya
  no está, se centra en el principal.
- *Configuración → Respaldos y archivos → Mover…* (administradores): copia una instantánea consistente de la
  base y el resto de la carpeta de datos (respaldos, temas, atajos, diccionarios, preferencias
  locales) a `<elegida>/NoteChest`, vía carpeta temporal y `rename`, y reinicia. La carpeta
  anterior no se toca. La nueva ruta se guarda en `data-location.txt` dentro de la carpeta de
  configuración del usuario; si falta la carpeta apuntada, se muestra un error al iniciar en
  vez de abrir el asistente. No disponible en modo portable ni con `--data-dir`.
- Idioma antes de iniciar sesión: se usa el idioma del sistema (`sys-locale`, MIT/Apache-2.0,
  con coincidencia por idioma si no hay variante regional), y el asistente de primer arranque
  tiene un selector de idioma en la bienvenida. El idioma elegido queda en la cuenta, y el
  corrector usa ese idioma si su diccionario está instalado. Los nombres de idioma en árabe y
  persa se muestran en orden visual (también en Configuración).

### Renombrado a NoteChest y 2.0.0 estable (2026-11-22)

- El nombre «Cardfile» ya estaba tomado en la Microsoft Store: el proyecto, los crates
  (`notechest-*`), el binario, el id de aplicación (`ar.fittyar.NoteChest`), los paquetes, los
  textos de los 21 idiomas y el repositorio (`FittyAr/NoteChest`) pasan a llamarse **NoteChest**.
  Producto reservado en Partner Center: `NoteChest`, Store ID `9P52V0PJCKFD`, identidad
  `30176FittyDev.NoteChest` (variables del repo `MSIX_*` y `STORE_PRODUCT_ID`).
- Lo que los usuarios ya tienen en disco se **adopta**, no se pierde: la carpeta de datos
  `FittyAr/Cardfile` → `FittyAr/NoteChest` (también su puntero de «Mover…»), `cardfile.db` →
  `notechest.db` (se pliega el WAL y se renombra un solo archivo, con el bloqueo antiguo tomado
  para no pisar una versión vieja abierta), los respaldos `cardfile-…` siguen contando en la
  retención, las claves de IA del almacén de credenciales se trasladan al servicio nuevo y el
  usuario de IA conserva su cuenta. Las constantes criptográficas **no** cambian.
- Los instaladores (Inno, `install.ps1`, `install.sh`) reemplazan una instalación previa de
  Cardfile y quitan sus archivos y accesos directos. Las actualizaciones desde la app no cruzan el
  cambio de nombre (las betas buscan los nombres viejos): se instala NoteChest una vez.
- Marca nueva (monograma NC en papel plegado). El sitio pasó a
  `notechest.fitty.ar` (el dominio viejo ya no resuelve; el metainfo de Linux apunta al repo en
  GitHub porque la validación de AppStream descarga las URL). Pendiente: renombrar la carpeta
  local del repositorio.

### Asistente con una base existente (2026-12-06)

- Si no hay base de datos, el asistente pregunta primero **Colección nueva** o **Ya tengo una
  base de datos de NoteChest** (p. ej. instalar en Linux después de usar NoteChest en Windows).
  Antes, una instalación nueva siempre creaba una colección vacía.
- Para la segunda opción se elige el archivo (`notechest.db`, o el `cardfile.db` anterior al
  cambio de nombre, o cualquier copia de respaldo) o su carpeta de datos; también se acepta la
  carpeta que contiene `data/` (estructura de Windows `FittyAr\NoteChest\data`). Se valida como
  el origen de una restauración (`inspect_collection`: integridad, historial de migraciones
  conocido, tablas; se rechazan archivos ajenos, dañados o de versiones futuras) y debe estar
  configurada (con cuentas). La pantalla muestra la ruta y la cantidad de tarjetas.
- Dos formas de usarla:
  - **Copiarla a este equipo** (predeterminada): copia validada con `VACUUM INTO` a la carpeta
    de datos elegida (estándar o portable, se pregunta después), sin tocar el original ni
    reemplazar una colección existente. Solo se copia la base: temas, atajos y respaldos quedan
    en el origen.
  - **Seguir usándola donde está**: el mismo puntero `data-location.txt` de *Mover…*; se escribe
    solo después de abrirla bien. Disponible solo en instalaciones estándar (el modo portable y
    `--data-dir` tienen prioridad sobre el puntero) y cuando el archivo es el que la carpeta abre
    (`notechest.db`, o `cardfile.db` sin un `notechest.db` al lado, que se adopta con el nombre
    nuevo).
- Avisos: carpeta sincronizada (los mismos servicios que el aviso de inicio) o unidad de otro
  sistema operativo (NTFS/FAT/exFAT montada en Linux, recurso `\\wsl$` en Windows); recomiendan
  copiar.
- Al abrirla se aplican las migraciones pendientes como siempre (con respaldo previo). Después
  se omiten los pasos de cuenta, protección y tema y se va al inicio de sesión normal con los
  usuarios existentes.

---

## 11. Sincronización y app móvil (diseño, 2026-12-22)

> Estado: M0, M1a y S1 están hechos en Linux; falta probar S1 en Windows (ver §11.11). Lo demás es
> diseño. Los puntos marcados **[verificar]** se confirman en la fase
> indicada, antes de construir sobre ellos.

### 11.1 Objetivos y límites

- El dueño usa sus tarjetas en varios dispositivos **sin ceder su contenido a nadie**. NoteChest no
  opera servidores de sincronización. Usar la nube de un tercero es una elección explícita.
- Cada dispositivo tiene la colección completa en su SQLite y funciona sin conexión.
- Desactivada por defecto. Sin ella, la app no abre puertos ni conexiones nuevas.
- **Primera versión: una persona con varios dispositivos.** Quedan fuera la sincronización entre
  personas, las tarjetas de «Compartidas conmigo», la edición simultánea en vivo y la fusión
  automática de texto.
- El archivo `notechest.db` **nunca** se sincroniza: dos escritores lo pisan o lo corrompen.

### 11.2 Arquitectura

```
notechest-ui   (escritorio y, desde mobile/android, teléfono)
        │
notechest-devices   configuración, rondas, red y textos comunes (sin GPUI; bloquea)
        │
notechest-sync ─────────► notechest-db, notechest-crypto, notechest-core
   motor, bóveda, fusión, vinculación        (sin GPUI, sin red)
        │ trait
notechest-transport
   ├─ almacenes: carpeta · WebDAV · Google Drive · OneDrive
   └─ pares:     red local · P2P por internet (iroh)
```

Una **bóveda** es el conjunto de datos de un usuario compartido por sus dispositivos. Se compone de
**objetos cifrados e inmutables**; el motor no distingue por dónde llegan.

| Objeto | Contenido |
|--------|-----------|
| Cambios | Lote con el **estado completo** de cada entidad que cambió, escrito por un dispositivo y numerado en secuencia. |
| Adjunto | Los bytes de un blob. |
| Dispositivo | Nombre, claves públicas, dirección de red y hasta dónde leyó de cada dispositivo. |
| Recuperación | Clave de la bóveda sellada con la frase de recuperación. |

Reglas:

1. **Cada dispositivo escribe y borra solo sus objetos.** No hay archivos compartidos, bloqueos ni
   escrituras condicionales. Es un requisito: varios servidores WebDAV ignoran o aplican mal
   `If-Match` / `If-None-Match`.
2. La interfaz de los transportes es mínima: listar, leer, escribir completo y borrar lo propio.
   Un par responde las mismas operaciones que un almacén.
3. Aplicar un objeto es **idempotente**, y el orden de llegada no cambia el resultado. Por eso se
   pueden usar varios transportes a la vez y recibir duplicados.
4. Un dispositivo también entrega objetos de los demás: el teléfono puede llevar al portátil los
   cambios del equipo de escritorio.
5. Un hueco en la secuencia de un dispositivo se detecta y se informa; no se saltea en silencio.
6. Se escribe con nombre temporal y se renombra donde el almacén lo permite. Un objeto que no
   descifra se trata como incompleto y se reintenta.

El motor corre en su propio hilo, fuera de la UI. Los transportes que necesitan `tokio` (iroh,
OpenDAL) lo encapsulan en `notechest-transport`.

### 11.3 Cambios en el modelo de datos

Migración nueva, con el respaldo previo de siempre:

| Cambio | Motivo |
|--------|--------|
| Identidad del dispositivo, regenerable | Dos copias de la misma base no pueden escribir la misma secuencia. |
| Estado fusionable por entidad (`sync_entities`): versiones vigentes y vector `dispositivo → cambios conocidos` | `rev` local no distingue «más nuevo» de «editado en ambos lados». |
| Reloj híbrido (HLC) por cambio | Ordena cambios aunque los relojes difieran; `updated_at` queda para mostrar. |
| Registro permanente de purgas (el mismo estado, sin versiones ni contenido) | Vaciar la papelera borra la fila; otro dispositivo la haría reaparecer. |
| Versiones no elegidas, dentro del estado de la tarjeta | Se conservan hasta que el usuario decide, y viajan: el aviso sale en todos los dispositivos. |
| Marcas de cambio (`sync_dirty`), escritas por triggers | Cubren todas las vías de escritura, en la **misma transacción** que el cambio. No hacen nada sin bóveda. |
| Cola de salida y objetos propios por almacén | Reanudar tras un corte y saber qué objetos ya no hacen falta. |

**Se sincroniza:** tarjetas, etiquetas y sus vínculos, orden, favoritas y fijadas, papelera,
adjuntos en uso, y lo necesario para abrir las tarjetas protegidas (par de claves con la secreta ya
sellada, claves de tarjeta del dueño y hash de la contraseña de bloqueo).

**No se sincroniza:** contraseña de inicio de sesión, claves de IA y de API, credenciales de los
transportes, actividad, historial de versiones, índice FTS (se regenera), temas, atajos y ajustes
del equipo.

**Identidad.** El dispositivo nuevo **adopta el `id` del usuario** de la bóveda: la clave secreta
sellada está ligada a ese `id`. La primera versión vincula solo una colección vacía; unir una
colección con tarjetas es una fase posterior. En modo multiusuario, cada usuario vincula su propia
bóveda.

**Copias y restauraciones.** Copia portable, «Ya tengo una base», restauración o cambio de equipo:

- Se genera una identidad de dispositivo nueva. Si aparece en la bóveda un objeto propio que la base
  local no conoce, la base fue clonada: se regenera la identidad antes de seguir. También se detecta
  si otro dispositivo trae cambios a nuestro nombre que no hicimos. Los contadores avanzan a saltos
  al azar para que las dos copias no den el mismo número a cambios distintos.
- El vector guarda los números **exactos** de los últimos 64 cambios de cada dispositivo en cada
  tarjeta, no solo el mayor (formato 2, 2026-12-23). Con el mayor, un tercer equipo que tenía el cambio
  100 de una copia daba por conocido el 90 de la otra, que nunca vio, y se perdía esa edición. Lo mostró
  la simulación. El formato 1 se sigue leyendo; una versión anterior de la app pide actualizar.
- Restaurar un respaldo **pausa** la sincronización y pregunta: *traer lo más nuevo de la bóveda* o
  *hacer que esta copia sea la vigente*. Sin la pregunta, la bóveda desharía la restauración.

### 11.4 Fusión y conflictos

Se comparan los vectores: si una versión contiene a la otra, gana sin preguntar. Si son simultáneas:

| Caso | Resultado |
|------|-----------|
| Contenido, título o protección editados en ambos lados | Gana la de mayor HLC (desempata el id del dispositivo), igual en todos los equipos. La otra queda como conflicto. |
| Favorita, fijada, orden, nombre o color de etiqueta | Último cambio por campo; no genera aviso. |
| Etiqueta agregada y quitada a la vez | Queda agregada. |
| Etiquetas con el mismo nombre creadas por separado | Se ven como una sola: la de id más antiguo representa a las demás. |
| Editada en un lado, a la papelera en el otro | Se restaura con la edición. |
| Editada en un lado, purgada en el otro sin haber visto la edición | Sobrevive la edición. |
| Cifrada en un lado, editada en claro en el otro | Gana la cifrada. La versión en claro no se conserva legible: se cifra con la clave pública del usuario, igual que cualquier tarjeta cifrada. |

- La tarjeta muestra un aviso con **Quedarme con esta**, **Usar la otra** y **Conservar ambas**. La
  resolución es una versión nueva que contiene a las dos, así el conflicto se cierra en todos. Si dos
  dispositivos eligen distinto, vuelve a haber conflicto: ningún texto se pierde.
- Para una tarjeta cifrada, *Conservar ambas* exige desbloquearla: su contenido está ligado al id de
  la tarjeta y no se puede duplicar sin volver a cifrarlo. Las otras dos opciones no lo exigen.
- Un cambio recibido no reemplaza lo que se está escribiendo; se trata como edición simultánea. El
  motor compara con lo guardado, así que **la interfaz debe guardar lo pendiente antes de cada ronda**
  y recargar la tarjeta abierta después.
- **Dejar de sincronizar** con conflictos sin resolver convierte cada versión apartada en una tarjeta.
  Las cifradas no se pueden copiar sin la contraseña: se avisa antes de confirmar.
- Fusionar por bloque requiere agregar un identificador estable a cada bloque. Queda para después.
- **Versiones distintas de la app:** cada objeto indica el formato mínimo para leerlo. Si es más
  nuevo, el dispositivo conserva el objeto, detiene la aplicación y pide actualizar. Nunca reescribe
  una tarjeta que no entiende por completo.

### 11.5 Transportes

| Transporte | Tercero | Ambos encendidos | Implementación | Prioridad |
|------------|---------|------------------|----------------|-----------|
| Carpeta | No | No | Sistema de archivos | Base de pruebas |
| **Red local** | No | Sí | `iroh` + mDNS, sin repetidor | Alta |
| **WebDAV / Nextcloud** | El que elija el usuario | No | Cliente propio, mínimo, sobre `ureq` | Alta |
| **P2P por internet** | Repetidor, solo si hace falta | Sí | `iroh` | Alta |
| Google Drive | Google | No | OpenDAL `gdrive`, permiso `drive.file` | Normal |
| OneDrive | Microsoft | No | Cliente propio de Microsoft Graph | Normal |

Red local y P2P exigen que coincidan dos dispositivos encendidos. La UI lo explica y sugiere sumar un
almacén, o dejar un equipo siempre encendido, para quien no los usa a la vez.

**Red local.** Conexión directa y cifrada (QUIC); solo se aceptan dispositivos vinculados. El
descubrimiento por mDNS es opcional, con alternativa manual por IP o QR para redes que bloquean
multicast. Anuncia un identificador, nunca el nombre del usuario ni del equipo. **[verificar, S2]**
con captura de tráfico que con repetidor y DNS desactivados no sale nada de la red local.

**Tailscale (2026-12-24).** Sirve la red local tal cual, con la dirección escrita a mano: no lleva
multicast. Por cada dispositivo se guarda aparte su dirección en `100.64.0.0/10`, para que sincronizar en
casa no la pise, y si alguna vez hubo conexión por ella, lo que la distingue del CGNAT de los operadores
móviles. Si en una ronda falta un dispositivo así y Tailscale está apagado, la app pregunta, lo conecta
sola o no hace nada, según se elija; avisa una vez por caída. Android: su `AutomationActivity`; Linux y
Windows: `tailscale up` sin opciones. No distingue una VPN trabada de un dispositivo apagado.

**P2P por internet.** Mismo protocolo que la red local. Niveles, elegidos por el usuario:

1. *Solo conexión directa.* Las direcciones se intercambian cifradas por otro transporte de la
   bóveda. No atraviesa todas las redes: hace falta que uno de los dos tenga dirección pública (o un
   router que se la dé por UPnP, NAT-PMP o PCP).
2. *Repetidor propio.* El usuario indica la URL de su `iroh-relay` y, si la pide, su clave. Presenta a
   los dispositivos para que se conecten directamente y, si no pueden, pasa los datos cifrados.
3. *Repetidor público de n0.* Desactivado, con aviso: no lee el contenido, pero ve qué dispositivos
   se conectan, sus IP y cuántos datos pasan. n0 los ofrece para desarrollo y pruebas, con límites y
   sin garantía. **No se publica este nivel en una versión estable** sin una confirmación de n0 de
   que el uso es aceptable; no se incluye ninguna clave de servicio en la app.

Cada dispositivo dice a los demás dónde se lo puede llamar (repetidor y direcciones públicas, nunca
las privadas): en la conversación directa y, para los que comparten carpeta o servidor, en un archivo
cifrado de `devices/`. Para vincular uno que está en otra red se copia una *invitación*: el código más
la identidad, el repetidor y su clave. Se confirma en pantalla como siempre. Con internet apagado no
hay repetidor, ni consultas al router, ni se usa ninguna dirección fuera de la red local; encendido,
tampoco se usan los servidores de n0 ni los DNS públicos a los que `iroh` recurre por defecto.

**WebDAV.** Solo HTTPS, salvo que el usuario acepte HTTP para una dirección de su red. Admite
contraseñas de aplicación. Se prueba con Nextcloud, Apache y nginx.
El cliente es propio porque solo hacen falta cinco operaciones, `ureq` ya está en el proyecto y
bloquea igual que el motor; OpenDAL sumaría `tokio` y otro cliente HTTP. No sigue redirecciones, para
no llevar la contraseña a otro sitio, y tras un rechazo no reintenta solo, para no bloquear la cuenta.

**Google Drive.** OAuth con PKCE en el navegador del sistema. `drive.file` limita el acceso a lo que
crea la app y Google lo clasifica como no sensible. Se usa una carpeta visible para que el usuario
pueda verla y borrarla. Drive admite nombres duplicados: se resuelven por el id del objeto.
**[verificar, S4]** que escritorio y móvil, con clientes OAuth del mismo proyecto, vean los mismos
archivos, y el flujo de inicio de sesión admitido en Android.

**OneDrive.** Permiso `Files.ReadWrite.AppFolder`, limitado a la carpeta de la app y documentado solo
para cuentas personales. OpenDAL accede a la raíz de la unidad y exigiría un permiso mayor; por eso el
cliente es propio. No depende de `delta`, cuya disponibilidad con ese permiso no está clara: alcanza
con listar.

**Carpeta.** Local, de red, pendrive o administrada por otra herramienta (Syncthing). El aviso actual
de carpeta sincronizada sigue valiendo para la base, no para la bóveda. **En Android no se ofrece:** el
selector del sistema no entrega una ruta sino documentos (SAF), y el acceso a todos los archivos es un
permiso que la tienda reserva para gestores de archivos. Haría falta un almacén propio sobre SAF.

Las credenciales se guardan en la configuración del equipo, selladas con la clave de la bóveda, que
está en el almacén del sistema (`keyring`, con los backends de Android y Apple). Así hay un solo
secreto en el almacén, y sin él basta la frase de recuperación.

### 11.6 Cifrado

- **Clave de bóveda** aleatoria de 256 bits, creada en el primer dispositivo. Cada objeto se sella con
  XChaCha20-Poly1305 y una subclave derivada con BLAKE3, ligado a la bóveda, el tipo, el nombre y el
  formato. Los contextos nuevos usan el nombre NoteChest; los de `Cardfile` no se tocan.
- Los nombres remotos son hashes **con clave**. El id actual de un blob es el BLAKE3 de su contenido y
  permitiría al proveedor reconocer un archivo conocido.
- Las tarjetas cifradas viajan con su cifrado propio **dentro** del de la bóveda: tener la bóveda no
  las abre.
- El proveedor ve cantidad, tamaño y momento de los objetos. Los tamaños se redondean por tramos para
  revelar menos. Se documenta en `docs/PRIVACY.md`.
- El proveedor puede borrar u ocultar objetos, pero no leerlos ni falsificarlos. Los huecos se avisan.
- Todos los dispositivos vinculados son de igual confianza: quien controla uno desbloqueado accede a la
  bóveda.

**Quitar un dispositivo** rota la clave y la entrega sellada a los restantes. No borra lo que ese
dispositivo ya tenía; la UI lo dice así.

**Purgar.** Cada dispositivo reescribe sus objetos sin el contenido purgado. Los adjuntos sin uso se
borran del almacén a los 30 días: otro dispositivo pudo elegir, sin saberlo, una versión que los usa.
Las copias que el proveedor guarde en su papelera o versiones quedan cifradas, pero NoteChest no puede garantizar su
borrado.

### 11.7 Vinculación y recuperación

1. El primer dispositivo crea la bóveda y muestra una **frase de recuperación de 24 palabras**. Se pide
   confirmarla antes de activar un almacén.
2. *Vincular dispositivo* muestra un QR válido por 10 minutos y de un solo uso, con un secreto
   temporal y cómo conectarse. **La clave de la bóveda no está en el QR.** Hay alternativa en texto
   para equipos sin cámara.
3. El dispositivo existente muestra el nombre del nuevo y pide confirmación.
4. Se entrega la clave sellada, por conexión directa o por el almacén elegido, y se descarga la última
   instantánea.

La frase abre la bóveda **si queda una copia en un almacén**. Con solo red local o P2P no hay copia
externa: si se pierden todos los dispositivos, se pierden los datos. Si se pierden dispositivos y frase,
NoteChest no puede recuperarlos. La UI dice ambas cosas al configurar.

### 11.8 Limpieza y experiencia de uso

- Un dispositivo borra un lote propio cuando todo lo que contiene está en lotes suyos posteriores, y
  junta en uno los lotes casi vacíos. No espera confirmaciones: cada lote lleva estados completos, así
  que quien no leyó el viejo obtiene lo mismo del nuevo. Por eso no hacen falta instantáneas ni dar
  de baja a un dispositivo que pasó mucho tiempo sin conectarse.
- Configuración → **Sincronización**: transportes, dispositivos, último resultado, conflictos,
  pausar y desvincular. Desvincular conserva los datos locales y pregunta si borrar los remotos.
- Se sincroniza al abrir, tras una pausa al editar, cada cierto tiempo y a pedido. Los errores se
  muestran sin interrumpir.
- En móvil, adjuntos grandes solo por Wi-Fi o a pedido (configurable).
- Los cambios de la IA y de MCP se sincronizan como los demás.

### 11.9 App móvil con GPUI

**Situación al 2026-12-22.** `gpui-kit` compila sus componentes para móvil, pero deja la plataforma a la
aplicación. `gpui-pre-mobile` 0.1.0 (Longbridge, los autores de `gpui-kit`) aporta Android e iOS.
Para iOS existe además `gpui-pre-ios`, publicado junto con cada `gpui-pre`. Problemas conocidos:

- Se declara **experimental**: faltan completar composición IME, accesibilidad y ciclo de vida.
- Fija una versión de `gpui-pre`; NoteChest usa el GPUI oficial 0.3.0 desde el 2026-12-24. Hay que alinear versiones, contribuyendo el cambio al
  proyecto original. `deny.toml` prohíbe dependencias git, y una bifurcación publicada es el último
  recurso.
- Licencia `GPL-3.0 OR AGPL-3.0 OR Apache-2.0`: se usa bajo **Apache-2.0**. Antes de adoptarlo se
  revisa el origen del código, por la regla de §1.1.

**Estructura (cambiada el 2026-12-23).** Al principio el teléfono tenía vistas propias
(`notechest-mobile`). El mantenedor las probó: parecían otra aplicación y les faltaba casi todo. Se
eliminaron. Ahora el teléfono ejecuta `notechest-ui`, la misma interfaz del escritorio:

- **Un solo juego de vistas.** Con menos de 700 px de ancho (`touch::compact()`) se ve una cosa por vez:
  lista, tarjeta, asistente o Configuración, con la barra lateral como cajón. Vale también para una
  ventana angosta en el escritorio, y ahí se prueba. «Atrás» (o Escape) retrocede de a un paso.
- **Tacto.** `notechest-editor/src/touch.rs` agranda botones, campos, menús y texto chico (`touch::text`)
  donde se usan los dedos.
- **Textos de la interfaz.** Los títulos de grupo van como una oración, nunca en mayúsculas. Una lista vacía
  dice por qué lo está y, si se puede, ofrece el botón que la llena.
- **Lo que el sistema hace distinto** pasa por `notechest-ui/src/host.rs`, que implementa
  `mobile/android/src/system.rs`: guardar y abrir archivos con los diálogos de Android, reiniciar, salir,
  tema y nombre del equipo. `mobile/android` es la biblioteca nativa y el proyecto Android mínimos, con
  `gpui-mobile` parcheado.
- **Datos de la primera versión.** `phone.rs` los adopta: tarjetas, idioma y sincronización siguen.

**Alcance.** Todo lo del escritorio, salvo lo que Android no permite o no aplica: servidor MCP, servicios
de IA locales, elegir carpetas (datos, respaldos y sincronización), atajos de teclado, actualizador propio
y telemetría, que no se inicia en el teléfono. Exportar todo produce un `.zip`.

**El teclado no tapa el campo.** Los campos piden que se los muestre, pero de los contenedores de GPUI solo
las listas responden. `notechest-ui/src/reveal.rs` responde en Configuración, el asistente inicial y el
inicio de sesión.

**Probado en el emulador (2026-12-23):** datos de la primera versión, instalación nueva, tarjeta, menús,
paleta, historial, adjuntos, fotos (también giradas por EXIF), exportar una y todas, respaldo, restaurar,
cifrar y abrir una tarjeta, y que la clave de sincronización sobrevive a un cierre. **Falta:** un teléfono
real con esta interfaz (Gboard, SwiftKey en claves, escritura larga, enlace con el escritorio y datos
móviles) y el asistente de IA con un servicio real.

**Frases y códigos.** No se discute con el teclado: la app acepta mayúsculas, signos y saltos de línea y
los convierte a la forma correcta. En el teléfono lo hace al salir del campo, porque cambiar el texto
mientras se escribe reinicia el teclado y se pierde la letra siguiente.

**Spike (M0), antes de construir la app.** En un teléfono Android real, el editor actual debe cumplir:

| Criterio | Mínimo |
|----------|--------|
| Escritura | Gboard y otro teclado: predicción, autocorrección, tildes, borrado, dictado y un idioma con composición, sin perder ni duplicar texto. |
| Tacto | Cursor, selección con manijas, menú copiar/pegar y desplazamiento con inercia. |
| Teclado en pantalla | El cursor queda siempre visible al abrirse, cerrarse o rotar. |
| Ciclo de vida | Segundo plano, bloqueo, rotación y cierre por el sistema sin perder texto ni la superficie gráfica. |
| Rendimiento | Tarjeta de varios miles de palabras fluida, sin consumo de batería en reposo. |
| Accesibilidad | TalkBack lee la lista y la tarjeta. |

Si no se cumple, se documenta qué falta y el mantenedor decide: contribuir a GPUI, reducir el alcance
(captura y lectura) o revisar la decisión 50. No se cambia de tecnología sin esa decisión.

**Avance de M0 (2026-12-22).** El spike se convirtió en `mobile/android`, fuera del workspace, y se
compila en Docker (`scripts/android.sh`, ver `AGENTS.md`). Probado en un Galaxy A34 (Android 17,
SwiftKey). El mantenedor probó la escritura con los dedos y funciona bien; falta confirmar Gboard.

- El editor de escritorio compila para Android arm64 **sin cambios en NoteChest**. La rama principal de
  `gpui-mobile` usa `gpui-pre` 0.3.10; pasarla a 0.3.11 requirió ajustar una llamada y quitar una
  versión fija de `libc` que solo necesita iOS. (Desde el 2026-12-24 el parche la pasa a `gpui` 0.3.0.)
- Teclado: el puente Android vacía su texto tras cada palabra confirmada, y Gboard pierde el contexto
  ([informe 67](https://github.com/longbridge/gpui-mobile/issues/67)). Habrá que exponerle el texto y la
  selección que rodean al cursor.
- Tacto: el editor solo escucha el ratón. Tocar ubica el cursor y la pulsación larga abre el menú
  contextual, pero no selecciona la palabra y faltan las manijas. `gpui-base` ya las tiene para sus
  campos y sirve de modelo.
- **Cumple:** arranque en 0,6 a 1,2 s; desplazamiento a 110 fps sin cuadros perdidos (pantalla de
  120 Hz); 0,2 % de un núcleo en reposo; conserva el texto al rotar, pasar a segundo plano y tras un
  cierre forzado; composición con sugerencias.
- **Corregido y visto en el teléfono:** el teclado tapaba el cursor, la barra del sistema tapaba la
  parte superior y tocar no reabría el teclado. `gpui-mobile` no informaba esos márgenes ni atendía
  el pedido de teclado en Android: el arreglo está en `mobile/android/patches/` y conviene
  ofrecerlo a sus autores. El editor ahora pide el teclado al tocar y sigue al cursor si el área
  visible se achica.
- **Accesibilidad:** el puente de `gpui-mobile` funciona, pero el editor no exponía su texto y 17 de
  los 19 botones de la barra no tenían nombre, también en el escritorio. Ya se agregó: cada bloque es
  un nodo con su tipo, y los botones, casillas, imágenes y adjuntos se anuncian. En el teléfono, el
  árbol que recibe un lector de pantalla incluye el texto y los nombres; falta recorrerlo con TalkBack.
- **Botón Atrás:** `gpui-mobile` solo lo recibe como tecla, así que la app renuncia a los avisos nuevos
  de Android 16 (`enableOnBackInvokedCallback`). Android puede retirar esa opción: habrá que atenderlos.
- **Actividad recreada:** `gpui-mobile` no puede abrir otra ventana en el mismo proceso. La app guarda
  lo pendiente y termina el proceso, y Android la vuelve a abrir (`stateNotNeeded`).
- **Teclado físico:** `gpui-mobile` avisaba las teclas pero no insertaba el texto; lo corrige nuestro
  parche.
- **Pruebas sin teléfono:** emulador oficial de Android 16 en Docker (`scripts/android.sh emulator`),
  sin privilegios. Se descartó redroid porque exige `--privileged` y comparte el kernel del equipo.
- **Pendiente:** el idioma elegido por app en los ajustes de Android no se respeta, solo el del sistema.

**Particularidades de cada sistema**

- **Android:** excluir la base, las claves y los adjuntos de la **copia automática en la nube del
  sistema**; si no, los datos irían a Google sin que el usuario lo decida. Bloqueo de multicast para
  mDNS. Trabajo en segundo plano breve y diferido, sin servicio permanente. Distribución por APK
  firmada en cada versión de GitHub (desde 2.2.0-beta.1) y por Google Play, que exige verificar la
  cuenta y, a las cuentas personales nuevas, una prueba cerrada de 14 días con 12 personas. La app
  del teléfono no busca actualizaciones ni envía diagnóstico.
- **iOS:** excluir también de la copia de iCloud. Pide permiso de red local y restringe el multicast
  **[verificar, M2]**. El segundo plano no está garantizado: se sincroniza al abrir y antes de
  suspenderse. Sin cuenta Apple ni macOS no se puede publicar.
- **Ambos:** desbloqueo biométrico opcional para la app (hecho en Android, ver abajo), ocultar el
  contenido en el selector de aplicaciones y no registrar datos del usuario.

**Desbloqueo biométrico (2026-12-24).** En el teléfono y en la computadora. **La contraseña sigue siendo
lo que protege todo**; la huella o el rostro solo la devuelven, así que no cambia nada del cifrado.

| Sistema | Qué guarda | Con qué clave |
|---------|------------|---------------|
| Android 11+ | La contraseña, sellada (AES-GCM) | Una de Android Keystore, `BIOMETRIC_STRONG` en cada uso; una huella nueva la invalida. |
| Windows | La contraseña, sellada | SHA-256 de una firma de Windows Hello (`KeyCredentialManager`), que es determinista. |
| Linux | Nada en disco | `fprintd` solo dice sí o no. La contraseña queda en memoria tras escribirla una vez por arranque. |

- Queda en `local-config.json`, por usuario; nunca en la base, la sincronización ni los respaldos. Al
  cambiar la contraseña se desactiva y se avisa.
- Si NoteChest se abre sin contraseña, el diálogo para activarlo ofrece (marcado) pedirla también al abrir:
  con solo la contraseña de las tarjetas, activar la huella no protegía la entrada y no se entendía.
- En el teléfono se pide sola una vez por bloqueo; en la computadora, con un botón. En el teléfono el
  tiempo en segundo plano cuenta para el bloqueo por inactividad.
- Probado en el emulador (huella virtual) y en Linux con un `fprintd` simulado. **Windows Hello solo está
  compilado: falta probarlo en un equipo real.**

**Configuración (2026-12-24).** Ordenada por preguntas, no por tipos de control. Cada página abre con el
estado actual en una frase cuando lo hay; cada fila dice qué es, qué cambia y tiene un solo control. Las
contraseñas se crean y cambian en un diálogo, y encender algo que necesita una la pide ahí mismo.
Seguridad separa *abrir NoteChest* de *tarjetas protegidas*; Datos se dividió en *Sincronización* y
*Respaldos y archivos*. Las filas salen de `widgets.rs` (`group`, `setting`, `setting_wide`, `state`).

### 11.10 Pruebas

- **Simulación** con varios dispositivos en memoria y semillas reproducibles: orden aleatorio,
  duplicados, cortes en cada paso, relojes desfasados y particiones. Todos deben converger y **ninguna
  edición puede desaparecer** sin quedar en la tarjeta, como conflicto, o purgada.
- Un mismo juego de pruebas para todos los transportes; servidores WebDAV reales en CI.
- Casos dedicados: base clonada, restauración, purga frente a edición, disco lleno, bóveda alterada,
  versión futura y quitar un dispositivo.
- Archivos de referencia del formato y del cifrado, para no romper bóvedas existentes.
- Ida y vuelta de documentos entre escritorio y móvil sin cambios.

### 11.11 Fases

M0 puede avanzar en paralelo con S1. M1a no espera a S1 (2026-12-22): sirve para usar y corregir la app
cuanto antes, y sus tarjetas quedan solo en el teléfono. M1 necesita M1a, S1 y al menos un transporte
de S2 o S3.

| Fase | Entrega | Criterio de salida |
|------|---------|--------------------|
| **S1** — Motor | Migración, bóveda, cifrado, fusión, conflictos, transporte de carpeta | Simulación en verde; Windows y Linux sincronizan sin pérdidas. |
| **S2** — Red local | Vinculación por QR o código, `iroh` + mDNS | Funciona sin internet y sin tráfico externo. |
| **S3** — WebDAV y P2P | WebDAV, conexión directa por internet, repetidor propio | Nextcloud, Apache y nginx; dos redes distintas conectadas. |
| **S4** — Nubes | Google Drive y OneDrive | Aplicaciones registradas y permisos mínimos confirmados. |
| **M0** — Spike GPUI Android | Editor actual en un teléfono | Tabla de §11.9. |
| **M1a** — Android local | Lista, búsqueda, crear, editar y papelera, sin sincronizar | Funciona en un teléfono; las tarjetas sobreviven a un cierre forzado. |
| **M1** — Android | App con el alcance inicial | Uso diario junto a un escritorio; ningún conflicto silencioso. |
| **S5** — Transportes en móvil | Todos los de §11.5 disponibles en Android, o su límite documentado | Mismo juego de pruebas en el dispositivo. |
| **M2** — iOS | La misma app en iPhone | Cuenta Apple Developer y macOS disponibles. |

**S2, estado (2026-12-23). Hecho en escritorio.** Transporte (`notechest-transport`), vinculación por
código, conversación directa entre dispositivos (`notechest-sync`) y pantalla en Configuración. Probado
con tres equipos (dos Linux y Windows 11) en una red sin salida ni ruta por defecto: se encuentran
solos, basta vincular con uno para sincronizar con todos, los cambios hechos sin red terminan en un
conflicto visible y un equipo quitado deja de recibir. En las capturas, NoteChest solo habla con los
otros equipos (UDP 51927) y con mDNS (UDP 5353), donde anuncia un identificador y la dirección, sin
nombres ni contenido.

Decisiones: mDNS con `swarm-discovery` y no con el envoltorio de `iroh`, que pregunta solo por la
interfaz por defecto y falla sin ruta por defecto o con varias interfaces; el QR se deja para cuando el
teléfono pueda escanearlo; quitar un dispositivo no cambia la clave de la bóveda, y conserva lo que ya
tenía.

**S5, estado (2026-12-23). Hecho en Android, probado en el emulador y en un teléfono.** Red local, WebDAV y P2P (niveles 1
y 2) funcionan en el teléfono con las mismas reglas que en el escritorio, contra un escritorio real en
Docker: primer dispositivo, alta por código, por frase con Nextcloud y desde una colección vacía;
ediciones sin red en ambos lados, conflicto y comparación; servidor caído; certificado de una autoridad
desconocida (rechazado) y de una agregada al teléfono (aceptado); datos solo por el repetidor, con el
camino directo cortado; y dejar de sincronizar.

- **Clave.** En el Android Keystore. Ni la base ni las claves entran en la copia de Google ni en el paso a
  otro teléfono.
- **Cuándo.** Solo con la app en pantalla: al abrir, cada minuto y tras los cambios. Al salir envía lo
  pendiente y deja la red, salvo que esté mostrando un código. Sin servicio permanente.
- **Repetidor no anunciado.** Si un dispositivo no dijo cuál usa, porque se activó cuando ya no se podían
  comunicar, se lo busca en el propio.
- **Límites.** Sin carpeta (§11.5) ni QR. Con `targetSdk` mayor que 36, Android puede exigir un permiso de red local.
- **En un teléfono real** (Galaxy A34, SwiftKey), con la red local: se encontró por mDNS con el
  escritorio, sin escribir la dirección; tarjetas en ambos sentidos en segundos; al salir de la
  aplicación, lo escrito llegó en 1 s; al volver, lo del escritorio apareció en menos de medio segundo.
- **Corregido ahí:** si otro dispositivo cambiaba la tarjeta abierta con una palabra a medio componer,
  SwiftKey la insertaba otra vez en el texto nuevo. El editor avisa del reemplazo
  (`RichEditor::update_document`), `gpui-mobile` termina la composición, y el cursor y el desplazamiento
  se conservan.
- **El teclado ve el texto real.** `gpui-mobile` vaciaba su copia tras cada palabra: SwiftKey ponía
  mayúscula en todas, y borrar al principio de un párrafo no lo unía con el anterior. Ahora el teclado
  tiene el texto alrededor del cursor (hasta 1000 caracteres por lado), sin reiniciarse en cada Enter, y
  cada campo dice qué ayuda quiere: las tarjetas, mayúscula por frase, corrección y sugerencias; claves,
  frase y direcciones, ninguna. De un campo oculto solo recibe viñetas. Está en el parche, con pruebas que
  corren en Android (`cargo ndk -t x86_64 test --lib -p gpui-pre-mobile` y el binario en el emulador).
  Comprobado con SwiftKey en un teléfono real: mayúsculas, tildes, Enter, borrar y un cambio remoto con
  una palabra a medias. SwiftKey no respeta que un campo no pida ayuda: en los de la frase pone mayúscula
  y sugerencias igual, y la app lo convierte. Sin probar: Gboard y un campo oculto con SwiftKey.
- **Falta:** redes móviles y escritura prolongada en el teléfono. En el emulador, una vez, se guardó
  incompleto un texto inyectado justo después de instalar; no se repitió en más de 100 intentos.

**S3, estado (2026-12-23). Hecho en escritorio, con los niveles 1 y 2 de P2P.** El nivel 3 (repetidor
público) no está en la aplicación: espera la confirmación de n0.

*P2P.* `scripts/relay-networks.sh` arma en Docker dos redes, cada una detrás de su router, y un
`iroh-relay` con certificado y clave; también corre en CI. Pasa en tres casos: routers que permiten la
conexión directa, routers que no (todo por el repetidor) y dirección pública sin repetidor. Probado
también en la aplicación con dos equipos: invitación, tarjetas en ambos sentidos, clave equivocada,
caída y vuelta del repetidor (6 s) y cambio de router. En las capturas solo aparecen el repetidor, el
otro equipo y la red local, sin texto legible; con la opción apagada no sale nada. Falta probarlo en
Windows, con IPv6 y entre dos conexiones reales de internet. A un dispositivo ausente se lo llama cada
5 minutos, porque buscarlo tarda varios segundos y él llama al volver.

*WebDAV.* El mismo juego de
pruebas pasa con Nextcloud, Apache y nginx con `dav-ext` (`scripts/webdav-servers.sh`, también en CI),
incluido HTTPS con autoridad propia. Probado en la aplicación con dos equipos y Nextcloud: basta su
dirección, sigue solo después de una caída, y convive con la red local. Compartir servidor no vincula
en la red local: eso exige siempre un código. Límites: solo autenticación básica (en Nextcloud, con
contraseña de aplicación), y `rustls` no acepta un certificado autofirmado que sea su propia
autoridad.

**S1, estado (2026-12-22).** Hecho en `notechest-sync` y `notechest-db`: captura, fusión, bóveda, frase
de recuperación, carpeta, varios almacenes, conflictos y detección de copias. La simulación usa de 2 a 5
dispositivos con cortes, archivos dañados, listados incompletos, borrados que reaparecen y bases
clonadas. Con 5000 tarjetas (compilación optimizada, SSD): primer envío 0,9 s, alta de un dispositivo
1,4 s, ronda sin cambios 9 ms.

La interfaz de escritorio está en `notechest-ui` (`sync.rs`, `sync_settings.rs`, `sync_conflicts.rs`):

- **Cuándo.** Cada 60 s; con cambios propios o si la carpeta faltaba, a los 15 s; y al salir, con un
  máximo de 5 s. Una carpeta ausente (un USB) solo se avisa en Configuración.
- **Clave.** En el almacén de credenciales. Si no hay, queda solo en memoria y se pide la frase en cada
  arranque; nunca se guarda en la base.
- **Escribir mientras llegan cambios.** `Engine::save_card` compara con lo que mostraba el editor
  (`Seen`): si otro dispositivo cambió la tarjeta, la versión recibida se aparta como conflicto.
- **Conflictos.** Aviso en la tarjeta y comparación: conservar la visible, usar la otra o conservar
  ambas. Las versiones cifradas piden la contraseña y su copia sigue cifrada.
- **Alta de un dispositivo.** Exige una colección vacía; la tarjeta de bienvenida sin editar no cuenta.
- **Respaldo restaurado.** La sincronización se detiene hasta elegir entre traer lo último de los otros
  dispositivos o usar el respaldo en todos (`Engine::make_current`).
- **Copia portable.** No lleva la carpeta configurada: pide la frase o la carpeta.

Se probó la aplicación real en Linux con dos colecciones sobre una misma carpeta. Falta:

- Si dos dispositivos crean la contraseña de bloqueo antes de conocerse, gana una; las claves de la otra
  viajan (`UserState::all`), pero falta usarlas al desbloquear.
- Probar en Windows, y Windows con Linux sobre la misma carpeta.

**Requiere al mantenedor:** registrar la app en Google y Microsoft, consultar a n0 por los repetidores,
cuenta y verificación de desarrollador Android, y cuenta Apple Developer.

**Antes de publicar cada fase** se actualizan `docs/PRIVACY.md`, las guías de usuario y, al agregar los
crates, `AGENTS.md`. Las dependencias nuevas (`iroh`, `opendal`) pasan por `cargo deny` en la fase que
las incorpora.

### 11.12 Referencias

- [`gpui-pre-mobile`](https://github.com/longbridge/gpui-mobile) y su origen,
  [`gpui-mobile`](https://github.com/itsbalamurali/gpui-mobile)
- iroh: [repetidores](https://docs.iroh.computer/concepts/relays),
  [descubrimiento local](https://docs.iroh.computer/connecting/local-discovery),
  [preguntas frecuentes](https://docs.iroh.computer/about/faq)
- [Permisos de Google Drive](https://developers.google.com/workspace/drive/api/guides/api-specific-auth)
- [Carpeta de aplicación de OneDrive](https://learn.microsoft.com/en-us/graph/onedrive-sharepoint-appfolder)
- [OpenDAL](https://opendal.apache.org/)
