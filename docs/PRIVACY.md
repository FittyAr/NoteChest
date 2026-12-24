# Privacy policy

*Last updated: 2026-12-24* · [Español](#política-de-privacidad)

NoteChest is an app for computers and Android phones. Your cards stay on your device. The
developer does not run any server that receives your notes. There are no ads or analytics, and nothing
about you or your notes is ever sent. Crash reports and an anonymous daily ping exist
but are **off unless you turn them on** (see [Diagnostics](#diagnostics-optional)).

## What stays on your device

Where this policy says "your computer", it is the same on a phone, unless it says otherwise.

- **Cards, tags, attachments and history** are stored in a local SQLite database
  (`%APPDATA%\FittyAr\NoteChest` on Windows, `~/.local/share/FittyAr/NoteChest` on
  Linux, or a `data` folder next to the app in portable mode). Backups are written
  to the same place, or to a folder you choose. If you move the data (*Settings → Backups and
  files → Move…*) or keep using an existing database where it is (see below), it stays in the folder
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
- **Sync between devices (optional, off by default).** If you set it up in *Settings → Sync*,
  NoteChest writes your cards, tags, attachments and card protection keys to the folder you
  choose, always encrypted on your computer first. There is no NoteChest server: the folder
  is yours, and NoteChest only reads and writes files in it. If another program or service
  copies that folder (Syncthing, Google Drive, OneDrive…), it can see how many files there
  are, their sizes and when they change, but not what they contain. The key is kept in your
  system's credential manager, or only in memory if there is none, and can be recovered only
  with the 24 words shown to you when you set it up. Whoever has those words and the folder
  can read your cards, except the encrypted ones, which also need your password.
- **Sync through a WebDAV server (optional, off by default).** If you enter the address of a
  server, such as a Nextcloud, NoteChest leaves the same encrypted files there. Whoever runs it
  can see your user name, your internet address, how many files there are, their sizes and when
  they change, but not what they contain. The server's password is kept in NoteChest's settings
  on this computer, encrypted with the sync key, and is only sent to that address: over HTTPS,
  or without encryption if you accept that for a server in your local network.
- **Sync over the local network (optional, off by default).** If you turn it on, your devices
  also send each other those cards directly, encrypted, without going through the internet or
  any server. Only devices you linked with a code, and confirmed on the screen, are answered.
  While it is on, NoteChest announces a random identifier and the address of your computer in
  your network (multicast DNS), never your name or the name of the computer: whoever is in the
  same network can see that a NoteChest is there. The name of the computer is shown only on your
  other devices. A removed device keeps the cards it already had.
- **Sync through the internet (optional, off by default).** If you also turn this on, your linked
  devices can find each other from different networks. They still talk directly when they can,
  encrypted from one device to the other. Each one tells the others, encrypted, its internet
  address and its relay, and asks your router to let the others in. If you enter the address of a
  relay (a small server of your own), it introduces your devices and, when they cannot connect
  directly, passes on their data. Whoever runs it cannot read your cards, but sees the
  identifiers and internet addresses of your devices, when they connect and how much they send.
  NoteChest never uses a relay you did not enter, either here or in an invitation you pasted. An
  invitation has a code good for 10 minutes and, if your relay asks for one, its key: send it only
  in a way you trust.
- **On Android.** The phone app keeps your cards in its private storage, and the sync key encrypted
  by the Android Keystore. Neither goes into Google's cloud backup or to a new phone when you
  change phones. It asks only for access to the network, and syncs only while it is on the screen;
  when you leave it, it sends what is pending and disconnects.
- **Passwords** are not stored, unless you turn on unlocking with your fingerprint or face (see
  below). NoteChest keeps only an Argon2id hash. Encrypted cards are encrypted on your computer
  before they are saved.
- **Fingerprint, face or Windows Hello (optional, off by default).** NoteChest never sees your
  fingerprint or your face: the system checks them, and only answers yes or no. On Android and
  Windows your password is kept on that device, encrypted with a key that the system releases only
  when it recognizes you. On Linux it is not written anywhere: it stays in memory until you close
  NoteChest. It is never synced or included in backups, and turning this off deletes it.
- **Tailscale.** If your devices sync through it, NoteChest checks whether it is connected and, if you
  allow it, asks it to connect. It does not read your Tailscale account, nor tell it anything.
- **AI service API keys** are kept in your system's credential manager. If none is
  available, they are kept in the NoteChest database.

## When NoteChest connects to the internet

NoteChest only connects in these cases:

| Feature | Destination | What is sent | When |
|---------|-------------|--------------|------|
| Update check | `api.github.com` and `github.com` (FittyAr/NoteChest releases) | A standard request for the release list. No personal data. | Builds for computers downloaded from GitHub only. It is off in the Microsoft Store and in Linux package-manager builds, which update through the store, and in the Android app. |
| Spell-check dictionaries | `raw.githubusercontent.com` | A request for the dictionary file. | Only when you download a dictionary. |
| AI assistant | The AI service **you** configure (for example OpenAI, Azure OpenAI, OpenRouter, DeepSeek, Perplexity, or a local Ollama or LM Studio) | Your messages and the card content the assistant reads to answer you. | Only when you use the assistant. The service's own privacy policy applies. Encrypted cards are never sent; private cards only if you allow it in *Settings → AI*. |
| Diagnostics (optional) | `atalaya.fitty.ar`, the NoteChest developer's own server | Crash and error reports and an anonymous daily ping. See [Diagnostics](#diagnostics-optional). | Only if you turn them on. Both are off by default. |
| MCP server | `127.0.0.1` only (your own computer) | Card data, to the AI client you connect. | Only if you turn it on and give a client an API key. Other computers cannot reach it. |
| Sync over the local network | Your other devices, in the same local network. They are not looked for on the internet unless you also turn that on. | Your cards, tags, attachments and card protection keys, encrypted. To the whole network, only a random identifier and the address. | Only if you turn it on in *Settings → Sync*. |
| Sync through the internet | Your other devices, your router, and the relay **you** enter, if any. | To your devices, the same as over the local network, plus where to find this one. To the relay, a random identifier, your internet address, its key if it has one, and encrypted data it cannot read. | Only if you turn it on in *Settings → Sync*, or paste an invitation there. |
| Sync through a WebDAV server | The server **you** enter | Your user name and password for it, and your cards, tags, attachments and card protection keys, encrypted. | Only if you set it up in *Settings → Sync*. Every minute while NoteChest is open, and after changes. |
| Certificate check (Android only) | The authority that issued your server's or relay's certificate | A standard request asking whether certificates were revoked. It sees your internet address. | When the phone app connects to a server or relay over HTTPS and the certificate asks for that check. |
| Links | Your web browser | Nothing beyond opening the page. | When you click "User guide", "Report a problem" and similar links. |

## Diagnostics (optional)

After you first sign in, NoteChest asks once whether to send two kinds of diagnostics. Both
boxes start unchecked, and closing the question sends nothing. Change your choice at any
time in *Settings → Diagnostics*. The Android app has no diagnostics: it never sends any.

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
  Uninstalling the app does not delete your notes, except on a phone, where Android deletes
  the storage of the app with it. If you started from a database you
  already had, NoteChest left the original where it was: delete it too if you no longer
  need it.
- Stop syncing in *Settings → Sync*. Your cards stay on that device, and the encrypted files
  stay in the folder or the server until you delete them.
- Remove AI keys in *Settings → AI*. Turn off the MCP server in *Settings*.
- Turn diagnostics on or off in *Settings → Diagnostics*.

## Contact

Questions about this policy: <https://github.com/FittyAr/NoteChest/issues>.

---

# Política de privacidad

*Última actualización: 2026-12-24*

NoteChest es una app para computadoras y teléfonos Android. Tus tarjetas se quedan en tu
dispositivo. El desarrollador no tiene ningún servidor que reciba tus notas. No hay publicidad ni
analíticas, y nunca se envía nada sobre ti o tus notas. Existen informes de fallos y un
ping diario anónimo, pero están **desactivados salvo que los actives** (ver
[Diagnóstico](#diagnóstico-opcional)).

## Qué se queda en tu dispositivo

Donde esta política dice «tu computadora», en un teléfono es igual, salvo que diga otra cosa.

- **Tarjetas, etiquetas, adjuntos e historial** se guardan en una base SQLite local
  (`%APPDATA%\FittyAr\NoteChest` en Windows, `~/.local/share/FittyAr/NoteChest` en
  Linux, o una carpeta `data` junto a la app en modo portable). Los respaldos se
  escriben ahí mismo o en la carpeta que elijas. Si mueves los datos (*Ajustes → Respaldos y
  archivos → Mover…*) o sigues usando una base existente donde está (ver abajo), quedan en la carpeta que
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
- **Sincronización entre dispositivos (opcional, desactivada por defecto).** Si la activas en
  *Ajustes → Sincronización*, NoteChest escribe tus tarjetas, etiquetas, adjuntos y claves de protección
  en la carpeta que elijas, siempre cifrados antes en tu computadora. No hay un servidor de
  NoteChest: la carpeta es tuya, y NoteChest solo lee y escribe archivos en ella. Si otro
  programa o servicio copia esa carpeta (Syncthing, Google Drive, OneDrive…), puede ver cuántos
  archivos hay, su tamaño y cuándo cambian, pero no su contenido. La clave se guarda en el
  administrador de credenciales del sistema, o solo en memoria si no hay uno, y solo se recupera
  con las 24 palabras que se muestran al activarla. Quien tenga esas palabras y la carpeta puede
  leer tus tarjetas, salvo las cifradas, que además necesitan tu contraseña.
- **Sincronización por un servidor WebDAV (opcional, desactivada por defecto).** Si escribes la
  dirección de un servidor, como un Nextcloud, NoteChest deja ahí los mismos archivos cifrados.
  Quien lo administra puede ver tu nombre de usuario, tu dirección de internet, cuántos archivos
  hay, su tamaño y cuándo cambian, pero no su contenido. La contraseña del servidor se guarda en la
  configuración de NoteChest en esta computadora, cifrada con la clave de sincronización, y solo se
  envía a esa dirección: por HTTPS, o sin cifrar si lo aceptas para un servidor de tu red local.
- **Sincronización por la red local (opcional, desactivada por defecto).** Si la activas, tus
  dispositivos también se envían esas tarjetas directamente, cifradas, sin pasar por internet ni
  por ningún servidor. Solo se responde a los dispositivos que vinculaste con un código y
  confirmaste en pantalla. Mientras está activa, NoteChest anuncia en tu red un identificador
  aleatorio y la dirección de tu computadora (DNS multicast), nunca tu nombre ni el del equipo:
  quien esté en la misma red puede ver que hay un NoteChest. El nombre del equipo solo se muestra
  en tus otros dispositivos. Un dispositivo quitado conserva las tarjetas que ya tenía.
- **Sincronización por internet (opcional, desactivada por defecto).** Si además activas esto, tus
  dispositivos vinculados pueden encontrarse desde redes distintas. Se comunican directamente
  cuando pueden, con cifrado de un dispositivo al otro. Cada uno les dice a los demás, cifrados, su
  dirección de internet y su repetidor, y le pide a tu router que los deje entrar. Si escribes la
  dirección de un repetidor (un servidor pequeño, tuyo), este presenta a tus dispositivos y, cuando
  no pueden conectarse directamente, pasa sus datos. Quien lo administra no puede leer tus tarjetas,
  pero ve los identificadores y las direcciones de internet de tus dispositivos, cuándo se conectan
  y cuánto envían. NoteChest nunca usa un repetidor que no hayas escrito o que no venga en una
  invitación que pegaste. Una invitación lleva un código que vale 10 minutos y, si tu repetidor la
  pide, su clave: envíala solo por un medio de confianza.
- **En Android.** La app del teléfono guarda tus tarjetas en su almacenamiento privado, y la clave de
  sincronización cifrada por el Android Keystore. Ninguna de las dos entra en la copia de seguridad
  de Google ni pasa a un teléfono nuevo cuando cambias de equipo. Solo pide acceso a la red, y
  sincroniza únicamente mientras está en pantalla; al salir, envía lo pendiente y se desconecta.
- **Las contraseñas** no se guardan, salvo que actives el desbloqueo con la huella o el rostro (ver
  abajo); solo un hash Argon2id. Las tarjetas cifradas se cifran en tu computadora antes de guardarse.
- **Huella, rostro o Windows Hello (opcional, desactivado por defecto).** NoteChest nunca ve tu huella
  ni tu rostro: los comprueba el sistema, que solo responde sí o no. En Android y Windows, tu
  contraseña se guarda en ese dispositivo, cifrada con una clave que el sistema solo entrega cuando
  te reconoce. En Linux no se escribe en ningún lado: queda en memoria hasta que cierras NoteChest.
  Nunca se sincroniza ni entra en los respaldos, y al desactivarlo se borra.
- **Tailscale.** Si tus dispositivos sincronizan por él, NoteChest comprueba si está conectado y, si lo
  permites, le pide que se conecte. No lee tu cuenta de Tailscale ni le informa nada.
- **Las claves de API de servicios de IA** se guardan en el administrador de
  credenciales del sistema. Si no hay uno disponible, se guardan en la base de NoteChest.

## Cuándo se conecta a internet

NoteChest solo se conecta en estos casos:

| Función | Destino | Qué se envía | Cuándo |
|---------|---------|--------------|--------|
| Buscar actualizaciones | `api.github.com` y `github.com` (releases de FittyAr/NoteChest) | Una consulta estándar de la lista de versiones, sin datos personales. | Solo en las versiones para computadoras descargadas de GitHub. Está desactivada en la Microsoft Store y en los paquetes de Linux, que se actualizan por su tienda, y en la app de Android. |
| Diccionarios del corrector | `raw.githubusercontent.com` | La descarga del diccionario. | Solo cuando descargas un diccionario. |
| Asistente de IA | El servicio de IA que **tú** configures (por ejemplo OpenAI, Azure OpenAI, OpenRouter, DeepSeek, Perplexity, o un Ollama o LM Studio local) | Tus mensajes y el contenido de las tarjetas que el asistente lee para responder. | Solo cuando usas el asistente. Rige la política de privacidad de ese servicio. Las tarjetas cifradas nunca se envían; las privadas solo si lo permites en *Ajustes → IA*. |
| Diagnóstico (opcional) | `atalaya.fitty.ar`, el servidor propio del desarrollador de NoteChest | Informes de fallos y errores y un ping diario anónimo. Ver [Diagnóstico](#diagnóstico-opcional). | Solo si los activas. Ambos vienen desactivados. |
| Servidor MCP | Solo `127.0.0.1` (tu propia computadora) | Datos de tarjetas, al cliente de IA que conectes. | Solo si lo activas y le das una clave de API a un cliente. Otras computadoras no pueden acceder. |
| Sincronización por la red local | Tus otros dispositivos, en la misma red local. No se buscan en internet salvo que también actives eso. | Tus tarjetas, etiquetas, adjuntos y claves de protección, cifrados. A toda la red, solo un identificador aleatorio y la dirección. | Solo si la activas en *Ajustes → Sincronización*. |
| Sincronización por internet | Tus otros dispositivos, tu router y el repetidor que **tú** escribas, si lo hay. | A tus dispositivos, lo mismo que por la red local y dónde encontrar a este. Al repetidor, un identificador aleatorio, tu dirección de internet, su clave si la tiene, y datos cifrados que no puede leer. | Solo si la activas en *Ajustes → Sincronización*, o pegas ahí una invitación. |
| Sincronización por un servidor WebDAV | El servidor que **tú** indiques | Tu usuario y contraseña de ese servidor, y tus tarjetas, etiquetas, adjuntos y claves de protección, cifrados. | Solo si la configuras en *Ajustes → Sincronización*. Cada minuto con NoteChest abierto, y después de los cambios. |
| Comprobación de certificados (solo Android) | La autoridad que emitió el certificado de tu servidor o repetidor | Una consulta estándar para saber si hay certificados revocados. Ve tu dirección de internet. | Cuando la app del teléfono se conecta por HTTPS a un servidor o repetidor y el certificado pide esa comprobación. |
| Enlaces | Tu navegador | Nada más que abrir la página. | Al hacer clic en "Guía de usuario", "Reportar un problema" y enlaces similares. |

## Diagnóstico (opcional)

Después del primer inicio de sesión, NoteChest pregunta una sola vez si quieres enviar dos
tipos de diagnóstico. Las dos casillas empiezan sin marcar y cerrar la pregunta no envía nada.
Puedes cambiarlo cuando quieras en *Ajustes → Diagnóstico*. La app de Android no tiene
diagnóstico: nunca envía nada de esto.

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
  Desinstalar la app no borra tus notas, salvo en un teléfono, donde Android elimina con ella
  su almacenamiento. Si empezaste desde una base que ya tenías,
  NoteChest dejó el original donde estaba: bórralo también si ya no lo necesitas.
- Deja de sincronizar en *Ajustes → Sincronización*. Tus tarjetas quedan en ese dispositivo, y los
  archivos cifrados siguen en la carpeta o el servidor hasta que los borres.
- Quita las claves de IA en *Ajustes → IA*. Desactiva el servidor MCP en
  *Ajustes*.
- Activa o desactiva el diagnóstico en *Ajustes → Diagnóstico*.

## Contacto

Preguntas sobre esta política: <https://github.com/FittyAr/NoteChest/issues>.
