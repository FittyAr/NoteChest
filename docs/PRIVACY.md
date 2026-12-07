# Privacy policy

*Last updated: 2026-12-07* · [Español](#política-de-privacidad)

NoteChest is a desktop app. Your cards stay on your computer. The developer does not
run any server that receives your notes. There are no ads or analytics, and nothing
about you or your notes is ever sent. Crash reports and an anonymous daily ping exist
but are **off unless you turn them on** (see [Diagnostics](#diagnostics-optional)).

## What stays on your computer

- **Cards, tags, attachments and history** are stored in a local SQLite database
  (`%APPDATA%\FittyAr\NoteChest` on Windows, `~/.local/share/FittyAr/NoteChest` on
  Linux, or a `data` folder next to the app in portable mode). Backups are written
  to the same place, or to a folder you choose. If you move the data (*Settings → Data →
  Move…*) or keep using an existing database where it is (see below), it stays in the folder
  you chose, and NoteChest only remembers that folder's path in a `data-location.txt` file
  in its settings folder.
- **Starting from a database you already have.** On first start, NoteChest can open a
  NoteChest database from another computer, another system's drive or an earlier
  installation. It is checked and read on your computer only; nothing is uploaded. By default
  NoteChest copies it into its own data folder and never changes the original, which stays
  where it was until you delete it.
- **Synced folders.** If the data folder (or a database you keep using where it is) is in a
  folder synced by OneDrive, Dropbox, Google Drive or a similar service, that service gets a
  copy of your notes and its own privacy policy applies. NoteChest warns you when it detects
  one. Encrypted cards stay encrypted in that copy.
- **Passwords** are never stored. NoteChest keeps only an Argon2id hash. Encrypted
  cards are encrypted on your computer before they are saved.
- **AI service API keys** are kept in your system's credential manager. If none is
  available, they are kept in the NoteChest database.

## When NoteChest connects to the internet

NoteChest only connects in these cases:

| Feature | Destination | What is sent | When |
|---------|-------------|--------------|------|
| Update check | `api.github.com` and `github.com` (FittyAr/NoteChest releases) | A standard request for the release list. No personal data. | Builds downloaded from GitHub only. It is off in the Microsoft Store and in Linux package-manager builds, which update through the store. |
| Spell-check dictionaries | `raw.githubusercontent.com` | A request for the dictionary file. | Only when you download a dictionary. |
| AI assistant | The AI service **you** configure (for example OpenAI, Azure OpenAI, OpenRouter, DeepSeek, Perplexity, or a local Ollama or LM Studio) | Your messages and the card content the assistant reads to answer you. | Only when you use the assistant. The service's own privacy policy applies. Encrypted cards are never sent; private cards only if you allow it in *Settings → AI*. |
| Diagnostics (optional) | `atalaya.fitty.ar`, the NoteChest developer's own server | Crash and error reports and an anonymous daily ping. See [Diagnostics](#diagnostics-optional). | Only if you turn them on. Both are off by default. |
| MCP server | `127.0.0.1` only (your own computer) | Card data, to the AI client you connect. | Only if you turn it on and give a client an API key. Other computers cannot reach it. |
| Links | Your web browser | Nothing beyond opening the page. | When you click "User guide", "Report a problem" and similar links. |

## Diagnostics (optional)

After you first sign in, NoteChest asks once whether to send two kinds of diagnostics. Both
boxes start unchecked, and closing the question sends nothing. Change your choice at any
time in *Settings → Diagnostics*.

**Crash and error reports.** When NoteChest crashes or its own code records an error, it
sends:

- the error message, after removing everything that could be your data: any text in quotes,
  file and folder paths, web addresses, e-mail addresses, long numbers and identifiers, and
  your account name;
- the NoteChest source file and line where it happened;
- the NoteChest version, the system (Windows or Linux), the processor type (for example
  `x86_64`) and how NoteChest was installed (Store, installer, AppImage…).

A crash is saved as a small readable file in the `telemetry/pending` folder inside the data
folder and sent the next time NoteChest starts. Turning crash reports off deletes reports
that were not sent yet.

**Anonymous daily ping.** At most once a day: the NoteChest version, the system, the
processor type, how NoteChest was installed and the interface language; on Linux also the
distribution and its version, and whether the desktop session is Wayland or X11 and which
desktop (KDE, GNOME…) it is. It contains no identifier of any kind, so pings cannot be linked
to you or to each other.

**Never sent:** cards, titles, tags, attachments, history, file or folder names, user names,
passwords, AI messages or keys, settings, the database or log files, your computer's name, or
any per-install or per-user identifier.

The server (Atalaya, run by the NoteChest developer) stores reports and pings without IP
addresses and deletes them after 30 days. They are used only to find and fix bugs and to decide which
systems and languages to support.

## AI-generated content

Assistant answers are generated live by the AI service you choose. They can be wrong
or inappropriate. Use **Report** in the assistant panel, or open an issue at
<https://github.com/FittyAr/NoteChest/issues>, to report a harmful answer. A report
contains only what you write in it.

## Your choices

- Delete cards, empty the recycle bin, or delete the data folder to remove your data.
  Uninstalling the app does not delete your notes. If you started from a database you
  already had, NoteChest left the original where it was: delete it too if you no longer
  need it.
- Remove AI keys in *Settings → AI*. Turn off the MCP server in *Settings*.
- Turn diagnostics on or off in *Settings → Diagnostics*.

## Contact

Questions about this policy: <https://github.com/FittyAr/NoteChest/issues>.

---

# Política de privacidad

*Última actualización: 2026-12-07*

NoteChest es una app de escritorio. Tus tarjetas se quedan en tu computadora. El
desarrollador no tiene ningún servidor que reciba tus notas. No hay publicidad ni
analíticas, y nunca se envía nada sobre ti o tus notas. Existen informes de fallos y un
ping diario anónimo, pero están **desactivados salvo que los actives** (ver
[Diagnóstico](#diagnóstico-opcional)).

## Qué se queda en tu computadora

- **Tarjetas, etiquetas, adjuntos e historial** se guardan en una base SQLite local
  (`%APPDATA%\FittyAr\NoteChest` en Windows, `~/.local/share/FittyAr/NoteChest` en
  Linux, o una carpeta `data` junto a la app en modo portable). Los respaldos se
  escriben ahí mismo o en la carpeta que elijas. Si mueves los datos (*Ajustes → Datos →
  Mover…*) o sigues usando una base existente donde está (ver abajo), quedan en la carpeta que
  elegiste, y NoteChest solo recuerda la ruta de esa carpeta en un archivo `data-location.txt`
  dentro de su carpeta de configuración.
- **Empezar desde una base que ya tienes.** En el primer arranque, NoteChest puede abrir una
  base de NoteChest de otra computadora, de la unidad de otro sistema o de una instalación
  anterior. Se revisa y se lee solo en tu computadora; no se sube nada. Por defecto NoteChest
  la copia a su propia carpeta de datos y nunca modifica el original, que queda donde estaba
  hasta que lo borres.
- **Carpetas sincronizadas.** Si la carpeta de datos (o una base que sigues usando donde está)
  está en una carpeta sincronizada por OneDrive, Dropbox, Google Drive o un servicio similar,
  ese servicio recibe una copia de tus notas y rige su propia política de privacidad. NoteChest
  te avisa cuando detecta una. Las tarjetas cifradas siguen cifradas en esa copia.
- **Las contraseñas** nunca se guardan; solo un hash Argon2id. Las tarjetas cifradas
  se cifran en tu computadora antes de guardarse.
- **Las claves de API de servicios de IA** se guardan en el administrador de
  credenciales del sistema. Si no hay uno disponible, se guardan en la base de NoteChest.

## Cuándo se conecta a internet

NoteChest solo se conecta en estos casos:

| Función | Destino | Qué se envía | Cuándo |
|---------|---------|--------------|--------|
| Buscar actualizaciones | `api.github.com` y `github.com` (releases de FittyAr/NoteChest) | Una consulta estándar de la lista de versiones, sin datos personales. | Solo en las versiones descargadas de GitHub. Está desactivada en la Microsoft Store y en los paquetes de Linux, que se actualizan por su tienda. |
| Diccionarios del corrector | `raw.githubusercontent.com` | La descarga del diccionario. | Solo cuando descargas un diccionario. |
| Asistente de IA | El servicio de IA que **tú** configures (por ejemplo OpenAI, Azure OpenAI, OpenRouter, DeepSeek, Perplexity, o un Ollama o LM Studio local) | Tus mensajes y el contenido de las tarjetas que el asistente lee para responder. | Solo cuando usas el asistente. Rige la política de privacidad de ese servicio. Las tarjetas cifradas nunca se envían; las privadas solo si lo permites en *Ajustes → IA*. |
| Diagnóstico (opcional) | `atalaya.fitty.ar`, el servidor propio del desarrollador de NoteChest | Informes de fallos y errores y un ping diario anónimo. Ver [Diagnóstico](#diagnóstico-opcional). | Solo si los activas. Ambos vienen desactivados. |
| Servidor MCP | Solo `127.0.0.1` (tu propia computadora) | Datos de tarjetas, al cliente de IA que conectes. | Solo si lo activas y le das una clave de API a un cliente. Otras computadoras no pueden acceder. |
| Enlaces | Tu navegador | Nada más que abrir la página. | Al hacer clic en "Guía de usuario", "Reportar un problema" y enlaces similares. |

## Diagnóstico (opcional)

Después del primer inicio de sesión, NoteChest pregunta una sola vez si quieres enviar dos
tipos de diagnóstico. Las dos casillas empiezan sin marcar y cerrar la pregunta no envía nada.
Puedes cambiarlo cuando quieras en *Ajustes → Diagnóstico*.

**Informes de fallos y errores.** Cuando NoteChest se cierra por un fallo o su propio código
registra un error, envía:

- el mensaje de error, quitando todo lo que podría ser un dato tuyo: cualquier texto entre
  comillas, rutas de archivos y carpetas, direcciones web, correos, números largos e
  identificadores, y tu nombre de usuario del sistema;
- el archivo de código de NoteChest y la línea donde ocurrió;
- la versión de NoteChest, el sistema (Windows o Linux), el tipo de procesador (por ejemplo
  `x86_64`) y cómo se instaló (Store, instalador, AppImage…).

Un fallo se guarda como un archivo pequeño y legible en la carpeta `telemetry/pending` dentro
de la carpeta de datos y se envía la próxima vez que se abre NoteChest. Desactivar los
informes borra los que todavía no se enviaron.

**Ping diario anónimo.** Como mucho una vez por día: la versión de NoteChest, el sistema, el
tipo de procesador, cómo se instaló y el idioma de la interfaz; en Linux también la
distribución y su versión, si la sesión es Wayland o X11 y qué escritorio es (KDE, GNOME…). No
lleva ningún identificador, así que los pings no se pueden vincular contigo ni entre sí.

**Nunca se envía:** tarjetas, títulos, etiquetas, adjuntos, historial, nombres de archivos o
carpetas, nombres de usuario, contraseñas, mensajes o claves de IA, configuración, la base de
datos ni los logs, el nombre de tu computadora, ni ningún identificador de instalación o de
usuario.

El servidor (Atalaya, del desarrollador de NoteChest) guarda los informes y pings sin
direcciones IP y los borra a los 30 días. Se usan solo para encontrar y corregir errores y para decidir
qué sistemas e idiomas soportar.

## Contenido generado por IA

Las respuestas del asistente las genera en el momento el servicio de IA que elijas, y
pueden ser incorrectas o inapropiadas. Usa **Reportar** en el panel del asistente, o
abre un issue en <https://github.com/FittyAr/NoteChest/issues>, para reportar una
respuesta dañina. El reporte contiene solo lo que escribas en él.

## Tus opciones

- Borra tarjetas, vacía la papelera o elimina la carpeta de datos para quitar tus datos.
  Desinstalar la app no borra tus notas. Si empezaste desde una base que ya tenías,
  NoteChest dejó el original donde estaba: bórralo también si ya no lo necesitas.
- Quita las claves de IA en *Ajustes → IA*. Desactiva el servidor MCP en
  *Ajustes*.
- Activa o desactiva el diagnóstico en *Ajustes → Diagnóstico*.

## Contacto

Preguntas sobre esta política: <https://github.com/FittyAr/NoteChest/issues>.
