# Guía de usuario de NoteChest

English: [USER_GUIDE.md](USER_GUIDE.md)

## Primer arranque

La primera vez que abrís NoteChest, un asistente se abre en el idioma del sistema (en su
primera pantalla podés elegir otro; ver [Idioma de la app](#idioma-de-la-app)) y te pregunta
cuatro cosas:

1. **Almacenamiento.**
   - *Estándar* guarda las tarjetas en tu perfil de usuario.
   - *Portable* las guarda en una carpeta `data` junto a NoteChest, ideal para un pendrive.
2. **Inicio de sesión.**
   - *Sin contraseña*: NoteChest abre directo.
   - *Contraseña*: una cuenta protegida con contraseña.
   - *Varios usuarios*: cada persona entra con su usuario y contraseña, y tiene sus propias tarjetas.
3. **Protección de tarjetas.** Qué niveles de protección se pueden usar (ver [Proteger tarjetas](#proteger-tarjetas)).
4. **Tema.**

Todo esto se puede cambiar después en **Ajustes**. Ahí, las opciones que no son obvias tienen un
**?** al lado del nombre: tocalo y te explica qué hace y cuándo conviene.

### Idioma de la app

NoteChest se abre en el idioma del sistema si es uno de los 21 que tiene, y si no, en inglés. Para usar
otro, elegilo en Ajustes → General → *Idioma*: queda elegido aunque cambies el del sistema. Con
*Idioma del sistema* vuelve a seguirlo. En Android 13 o posterior también vale el idioma que elijas para
NoteChest en los ajustes del teléfono.

## Tarjetas

- **Nueva tarjeta:** el botón **+** o `Ctrl+N`. Escribí el título arriba y presioná `Enter` para pasar al texto.
- Las tarjetas se **guardan solas** mientras escribís.
- **Fijá (Pin)** una tarjeta para que quede arriba en la lista. Marcala con la **estrella** para sumarla a *Favoritos*.
- **Reordenar:** arrastrá las tarjetas en la lista. Requiere el orden *Manual* (botón de orden sobre la lista).
- **Borrar:** menú **⋯** o `Ctrl+Shift+Backspace`. Las tarjetas van a la **Papelera (Recycle bin)**, desde donde podés restaurarlas o borrarlas para siempre.

## Escribir

El editor funciona como un procesador de texto. Usá la barra de herramientas o estos atajos:

| Acción | Atajo |
|--------|-------|
| Negrita, cursiva, subrayado | `Ctrl+B`, `Ctrl+I`, `Ctrl+U` |
| Tachado, código en línea | `Ctrl+Shift+X`, ``Ctrl+` `` |
| Títulos 1–3, texto normal | `Ctrl+Alt+1`…`3`, `Ctrl+Alt+0` |
| Viñetas, numeración, checklist | `Ctrl+Shift+8`, `Ctrl+Shift+7`, `Ctrl+Shift+9` |
| Alinear izquierda, centro, derecha, justificar | `Ctrl+L`, `Ctrl+E`, `Ctrl+R`, `Ctrl+J` |
| Sangría | `Tab` / `Shift+Tab` en listas, o `Ctrl+]` / `Ctrl+[` |
| Vínculo | `Ctrl+K` |
| Salto de línea dentro del párrafo | `Shift+Enter` |
| Buscar / reemplazar en la tarjeta | `Ctrl+F` / `Ctrl+H`, y `F3` para la siguiente coincidencia |
| Deshacer / rehacer | `Ctrl+Z` / `Ctrl+Y` |
| Quitar formato | `Ctrl+Espacio` |

### Atajos al escribir

Si estás acostumbrado a Markdown, esto se convierte en formato mientras escribís (Ajustes → Editor → *Atajos de Markdown*):

- Al inicio de una línea:
  - `# `, `## `, `### ` → título
  - `- ` o `* ` → viñetas
  - `1. ` → numeración
  - `[] ` → checklist
  - `> ` → cita
- Solos en una línea, seguidos de `Enter`:
  - ```` ``` ```` → bloque de código
  - `---` → separador
- Alrededor de palabras: `**negrita**`, `*cursiva*`, `` `código` ``, `~~tachado~~`

Escribí `/` en una línea vacía para abrir un menú de bloques: títulos, listas, tabla, imagen, separador…

### Imágenes, archivos y tablas

- **Pegá** una imagen o **arrastrá** imágenes y archivos a la tarjeta. Las imágenes aparecen en el texto y los demás archivos quedan como adjuntos. Hacé doble clic en un adjunto para abrirlo.
- **Insert → Table** crea una tabla de 3×3.
  - `Tab` pasa a la celda siguiente; en la última celda agrega una fila.
  - Con clic derecho sobre la tabla podés agregar o quitar filas y columnas.
- Una imagen nueva se ve entera, sea del tamaño que sea, en la computadora y en el celular. Hacé clic en ella, o tocala, para ver sus manijas: arrastrá la **esquina** para cambiar el tamaño manteniendo la proporción, o el borde **derecho** o **inferior** para estirarla. Con clic derecho (o manteniéndola presionada) podés achicarla, agrandarla, volver a ajustarla a la vista, recuperar su proporción o quitarla.
- **Arrastrá una imagen o un adjunto** para moverlo dentro de la tarjeta. Soltalo sobre otra tarjeta de la lista para moverlo ahí; mantené `Ctrl` (o `Alt`) al soltar para copiarlo.
- **El audio se reproduce en la tarjeta.** El audio MP3, WAV, OGG y FLAC tiene un reproductor con play/pausa, barra de avance y silencio. El video, el AAC/M4A y los demás formatos se abren con el reproductor del sistema; si ninguna aplicación de tu computadora puede abrirlos, NoteChest te avisa.

### Otros idiomas y escrituras

El chino, el japonés y el coreano funcionan en todos lados, también al exportar a PDF (NoteChest usa una fuente CJK instalada en el sistema). El texto de derecha a izquierda (hebreo, árabe, persa) se muestra en el orden correcto y esos párrafos se alinean a la derecha. Límite conocido: los cuadros de texto de una línea (como el título de la tarjeta mientras lo editás) todavía muestran ese texto de izquierda a derecha.

### Ortografía

Las palabras mal escritas aparecen subrayadas. Con clic derecho ves sugerencias o podés **agregarla al diccionario**. Se activa, se desactiva y se elige el diccionario en Ajustes → Editor.

## Buscar y organizar

- `Ctrl+F` (fuera del editor) busca en todas las tarjetas.
- Elegí dónde buscar en Ajustes → Editor → *Buscar en*: solo títulos, títulos y contenido, o también etiquetas. Las coincidencias se resaltan en la lista.
- **Etiquetas:** se crean con el **+** junto a *TAGS* en la barra lateral, o con el botón de etiqueta de una tarjeta. Hacé clic en una etiqueta de la barra lateral para ver sus tarjetas. Con clic derecho sobre una etiqueta podés renombrarla, cambiarle el color o borrarla.
- **Historial de versiones:** menú **⋯** → *Historial de versiones* (`Ctrl+Shift+H`) muestra versiones anteriores de la tarjeta, y podés restaurar cualquiera. Mientras editás se guarda como máximo una versión cada 5 minutos.

## Proteger tarjetas

Usá el botón del candado arriba de la tarjeta.

| Nivel | Qué hace |
|-------|----------|
| **Solo lectura** | Podés leer la tarjeta, pero tenés que hacer clic en **Edit** antes de modificarla. Evita ediciones por error. |
| **Privada** | El título aparece enmascarado en la lista y el contenido queda oculto hasta que ingresás tu contraseña. |
| **Cifrada** | El contenido se guarda cifrado con tu contraseña (Argon2id + XChaCha20-Poly1305). **Si olvidás la contraseña, el contenido no se puede recuperar.** |

Las tarjetas privadas y cifradas se vuelven a bloquear después de un rato sin actividad (Ajustes → Seguridad).

Ajustes → Seguridad tiene dos partes:

- **Abrir NoteChest:** si pide una contraseña al abrirse. Sin ella, cualquiera que use el dispositivo puede leer las tarjetas que no protegiste.
- **Tarjetas protegidas:** la contraseña de tus tarjetas privadas y cifradas. La necesitan aunque NoteChest se abra sin preguntar.

**Cada usuario tiene su propia contraseña para las tarjetas.** Si NoteChest pide una contraseña al abrirse, es la misma; con *Usar otra…* ponés otra distinta (para volver a una sola, escribí como nueva la que abre NoteChest). Cambiarla no vuelve a cifrar tus tarjetas: cada tarjeta cifrada tiene su propia clave aleatoria, protegida por separado para cada persona que puede abrirla.

Si pide una contraseña al abrirse, NoteChest también puede **bloquearse solo** después de un tiempo de inactividad (al principio está desactivado). En un teléfono cuenta el tiempo en segundo plano. Para bloquearlo en el momento, usá `Ctrl+Shift+L`.

### Desbloquear con la huella o el rostro

Se activa en *Ajustes → Seguridad*: escribís tu contraseña una vez y confirmás con el dedo o el
rostro. Desde entonces abre tus tarjetas protegidas, y también NoteChest si pide una contraseña al
abrirse. Si no la pide, una casilla en ese mismo paso lo activa. La contraseña sigue funcionando, y
tenés que recordarla igual: es la única forma de entrar en otro dispositivo.

- **Android 11 o posterior:** la huella, o el rostro en los teléfonos donde Android lo considera seguro.
- **Windows:** Windows Hello, con el rostro, el dedo o el PIN.
- **Linux:** los lectores de huellas que reconoce el sistema (`fprintd`). Esos lectores no pueden
  proteger una contraseña, así que NoteChest no la guarda: se escribe una vez cada vez que lo abrís.

Se desactiva sola cuando cambiás la contraseña o, en Android, cuando alguien agrega un dedo o un rostro
al teléfono. Si tus tarjetas tienen otra contraseña, pide las dos al
activarlo.

## Compartir tarjetas

Con varios usuarios (modo multiusuario), abrí el menú **⋯** de una tarjeta → *Compartir…* (o el botón de personas) y elegí para cada usuario **Sin acceso**, **Puede ver** o **Puede editar**. Las tarjetas compartidas aparecen en **Compartidas conmigo** en la barra lateral. Solo el dueño puede borrar, proteger, etiquetar o compartir una tarjeta. Quienes pueden editar ven en la barra de estado y en el historial quién hizo el último cambio.

Para compartir una tarjeta **cifrada**, desbloqueala primero. La otra persona la abre con la contraseña de *sus propias* tarjetas; necesita haber iniciado sesión (o desbloqueado una tarjeta protegida) al menos una vez para que NoteChest cree sus claves.

## Asistente de IA

NoteChest puede trabajar con una IA en la nube o en tu computadora. No aparece nada relacionado con IA hasta que la configures.

1. Abrí **Ajustes → IA → Agregar servicio de IA** y elegí un preset: OpenAI, Anthropic (Claude), Google Gemini, Mistral, Groq, DeepSeek, xAI, OpenRouter, Together AI, Perplexity, Azure OpenAI, **Ollama** o **LM Studio** (locales), o *Personalizado* para cualquier servicio compatible.
2. Ingresá tu API key (los servicios locales no la necesitan), elegí un modelo y tocá **Probar conexión**.
3. El **botón del asistente** (ícono de robot arriba de la lista, o `Ctrl+Shift+A`) abre el panel de chat.

Pedile cosas con tus palabras: buscar tarjetas, reescribir o dar formato a una tarjeta, convertir notas en una lista de tareas, poner etiquetas, marcar favoritas, reordenar, mandar tarjetas a la papelera… Cada cambio queda registrado como hecho por **NoteChest AI** en tu nombre, la versión anterior queda en el historial y lo borrado va a la papelera, así que siempre podés deshacer. El asistente nunca ve tarjetas cifradas; las privadas solo si lo permitís en Ajustes → IA.

## Usar NoteChest desde otras apps de IA (MCP)

NoteChest incluye un servidor MCP para que apps como Claude Desktop, Claude Code, Cursor o VS Code usen tus tarjetas mientras NoteChest está abierto.

1. En **Ajustes → IA**, activá **Ejecutar el servidor MCP** (escucha solo en `127.0.0.1`; puerto por defecto 7337).
2. En **API keys**, creá una clave. Elegí *Solo lectura* o *Permitir tarjetas privadas* si querés. Copiala: se muestra una sola vez, junto con la configuración lista para pegar en cada app.
3. La app de IA ve exactamente lo que ves vos. Sus cambios quedan registrados como hechos por NoteChest AI a través de esa clave. **Revocá** una clave para cortar el acceso al instante. La lista muestra cuándo se usó cada clave por última vez y *Actividad reciente de la IA* muestra qué cambió.

## Actualizaciones

NoteChest busca versiones nuevas al iniciar (Ajustes → General). Cuando hay una, hacé clic en el aviso, mirá las novedades y elegí **Actualizar y reiniciar**: NoteChest la descarga, verifica su firma y la instala. Las copias instaladas desde Microsoft Store o un gestor de paquetes de Linux se actualizan por esa vía.

## Exportar y respaldar

- **Una tarjeta:** menú **⋯** → Markdown, HTML, PDF o JSON.
- **Todas las tarjetas:** Ajustes → Respaldos y archivos → Exportar.
  - Las tarjetas privadas y cifradas no se exportan.
  - Las exportaciones a Markdown guardan las imágenes en una carpeta `blobs`.
- **Respaldo:** menú de ajustes → *Hacer un respaldo ahora* guarda una copia en la carpeta configurable de respaldos (por defecto, `backups`). También se hace un respaldo automático antes de cada actualización de la base de datos.

## Sincronizar entre dispositivos

Ten las mismas tarjetas en tus computadoras y tu teléfono Android, sin un servidor de NoteChest y sin entregárselas a nadie.
Hay cuatro formas, y puedes combinarlas:

- **Una carpeta.** Tus dispositivos se dejan archivos cifrados en una carpeta que eliges: una unidad
  USB, una carpeta de red, o una que mantengan al día Syncthing, Google Drive u OneDrive. No hace
  falta que estén encendidos a la vez.
- **Un servidor WebDAV** que elijas, como Nextcloud. Es como la carpeta, pero sin otro programa: el
  servidor solo recibe archivos cifrados.
- **La red local.** Tus dispositivos se comunican directamente, con cifrado y sin internet. Los dos
  deben estar encendidos, en la misma red y con NoteChest abierto.
- **Por internet** *(experimental)*. Lo mismo que la red local, para dispositivos en lugares distintos.

### Con una carpeta

1. **Primera computadora:** Ajustes → Sincronización → *Configurar…*. Anota las 24 palabras de la frase de
   recuperación: hacen falta para agregar dispositivos y no se vuelven a mostrar. Después elige la
   carpeta.
2. **Las demás:** Ajustes → Sincronización → *Tengo las 24 palabras*. Escríbelas y elige
   la misma carpeta. Su colección debe estar vacía (la tarjeta de bienvenida no cuenta).

### Con un servidor WebDAV

Sigue los mismos pasos, con *En un servidor WebDAV* en la primera computadora y *Unirse por un servidor WebDAV…* en las demás. Si ya sincronizas, elige *Usar…* junto a *Servidor WebDAV*.

- **Dirección:** para Nextcloud basta la que abres en el navegador. Para otros servidores, la de la
  carpeta. Si tiene otras cosas, NoteChest crea una propia adentro.
- **Contraseña:** si el servidor tiene contraseñas de aplicación, crea una para NoteChest (en
  Nextcloud: Configuración → Seguridad). Con verificación en dos pasos es obligatoria. Si deja de
  servir, NoteChest no sigue intentando, para que no se bloquee tu cuenta, hasta que la cambies.
- La dirección debe empezar con `https://`. Con `http://` solo funciona dentro de tu red local, y
  después de aceptar que la contraseña viaja sin cifrar.
- Un servidor propio necesita un certificado válido: de Let's Encrypt, o de una autoridad agregada a
  cada computadora. nginx necesita su módulo `dav-ext`: sin él no se pueden listar carpetas.

### Por la red local

1. **Primera computadora:** Ajustes → Sincronización → *Configurar…*. Anota las 24 palabras, escribe las tres que
   pide y elige *Directamente, por la red local*. Si ya sincronizas con una carpeta o un servidor,
   elige en cambio *Activar* en *Tus dispositivos*.
2. En esa computadora, elige *Vincular un dispositivo…*. Muestra un código que vale 10 minutos y para un solo
   dispositivo.
3. **La otra computadora:** Ajustes → Sincronización → *Escribir un código…*, y escríbelo. Su colección debe estar
   vacía, salvo que ya sincronice con la misma carpeta o servidor.
4. La primera muestra el nombre de la otra. Comprueba que sea tuya y acéptala con *Dejarlo entrar*.

Vincular con un dispositivo vincula con todos. *Quitar* deja de sincronizar con un dispositivo en
todos los demás, a medida que se enteran; conserva las tarjetas que ya tenía.

- **Con solo la red local no hay copia en otro lugar.** Si pierdes todos los dispositivos, pierdes
  las tarjetas, aunque tengas las 24 palabras. Haz respaldos o agrega una carpeta.
- **Si no se encuentra el otro dispositivo**, escribe también la dirección que aparece debajo del
  código. Las redes de invitados y algunos routers aíslan los equipos. El cortafuegos debe dejar
  entrar a NoteChest: puerto 51927 (UDP; también TCP mientras se muestra un código) y 5353 UDP para
  que se encuentren. Con `ufw`: `sudo ufw allow from 192.168.0.0/16 to any port 51927` y
  `sudo ufw allow 5353/udp`. Windows lo pregunta la primera vez: permite las redes
  privadas. Si no lo permites, suele funcionar igual mientras el otro dispositivo acepte conexiones,
  pero dos que las rechacen no pueden encontrarse.

#### Por Tailscale

Si tus dispositivos están en la misma red de [Tailscale](https://tailscale.com), se sincronizan por ella
como si estuvieran en casa, sin configurar nada más. Ahí no se encuentran solos: al vincularlos, escribe
la dirección que aparece debajo del código y empieza con `100.`. El cortafuegos debe dejarlos entrar:
con `ufw`, `sudo ufw allow in on tailscale0 to any port 51927`.

NoteChest recuerda a qué dispositivos llega de esa forma. Cuando falta uno y Tailscale está apagado, te
avisa y te ofrece conectarlo. *Cuando Tailscale no está conectado*, en *Ajustes → Sincronización*, permite elegir
entre que pregunte, que lo conecte solo o que no haga nada.

- **Android** abre Tailscale si necesita algo de ti, como iniciar sesión.
- **Linux:** Tailscale solo obedece a su operador. Ejecuta una vez `sudo tailscale set --operator=$USER`.
- Si Tailscale dice que está conectado pero no pasa nada por él, NoteChest no puede distinguirlo de que
  el otro dispositivo esté apagado.

### Por internet (experimental)

Este método todavía es experimental: según las redes, puede tardar en conectar o no lograrlo. No
dependas solo de él. Las tarjetas viajan cifradas igual que con los demás.

Se suma a la red local: actívala primero y después elige *Usar…* junto a *Por internet* en cada
dispositivo. Los dos deben estar encendidos y con NoteChest abierto.

- **Con un repetidor tuyo (recomendado).** La mayoría de las redes no deja entrar a otros. Un
  repetidor es un servidor pequeño que presenta a tus dispositivos y, cuando no pueden conectarse
  directamente, pasa lo que envían, sin poder leerlo. NoteChest usa
  [`iroh-relay`](https://github.com/n0-computer/iroh/tree/main/iroh-relay), que puedes instalar en
  cualquier servidor con dirección pública, nombre y certificado. Abre sus puertos 443 TCP y 7842 UDP,
  activa `enable_quic_addr_discovery` (sin eso rara vez hay conexión directa) y define
  `access.shared_token` para que nadie más pueda usarlo. Ese valor es la clave que pide NoteChest.
- **Sin repetidor,** deja vacía la dirección. Al menos uno de los dos dispositivos necesita una
  dirección pública, o un router que se la dé (UPnP, NAT-PMP o PCP). *Ajustes → Sincronización* indica si esta
  computadora la tiene.
- **Para vincular un dispositivo que está en otra red,** elige *Vincular un dispositivo…* y después *Copiar invitación*. Envíala por un medio de confianza y pégala en el otro, en *Escribir un código…*. Vale 10
  minutos, y aun así tienes que aceptar el dispositivo. Lleva la clave de tu repetidor, si la tiene.
- NoteChest no usa repetidores de otras empresas.

### En un teléfono Android

La sincronización está en *Ajustes → Sincronización*, como en una computadora (ver
[NoteChest en un teléfono](#notechest-en-un-teléfono)). Los pasos son los mismos:

- **Para unirlo a tus otros dispositivos,** elige *Vincular un dispositivo…* en uno de ellos y *Escribir un código…* en el
  teléfono. Con un servidor WebDAV también puedes elegir *Unirse por un servidor WebDAV…* y escribir las
  24 palabras. El teléfono todavía no debe tener tarjetas tuyas.
- **Si el teléfono es el primero,** elige *Configurar…* y anota las 24 palabras.

Lo que cambia en el teléfono:

- Sincroniza solo mientras NoteChest está en pantalla, y al salir. Los cambios de los otros
  dispositivos llegan cuando lo abres.
- No puede usar una carpeta. En su lugar, usa un servidor WebDAV o conéctalo con una computadora que
  use la carpeta.
- Un servidor o repetidor con certificado de una autoridad propia necesita que la agregues en los
  ajustes de seguridad de Android.

### Conviene saber

- NoteChest sincroniza cada minuto, antes si hubo cambios, y al cerrar. Si la unidad no está
  conectada, sigue cuando vuelve.
- Se sincronizan tarjetas, etiquetas, adjuntos y la contraseña de las tarjetas. No se sincronizan los
  ajustes, el historial, las claves de IA ni la contraseña que abre NoteChest.
- **Una tarjeta cambiada en dos dispositivos** muestra un aviso. *Comparar…* permite conservar una
  versión, la otra o ambas. No se pierde nada hasta que elijas.
- **Si dejas de sincronizar** antes de elegir, cada versión queda como una tarjeta. En una tarjeta
  protegida solo queda en ese dispositivo la versión visible, así que elige antes.
- **Después de restaurar un respaldo**, la sincronización espera a que indiques en Ajustes → Sincronización si
  traer lo último de tus dispositivos o usar el respaldo en todos.
- Si pierdes las 24 palabras pero tienes un dispositivo que sincroniza, tus tarjetas están a salvo
  ahí: deja de sincronizar, configúrala de nuevo con otra carpeta y vuelve a unir los demás.
- No elijas la propia carpeta de datos, ni dejes que un servicio de sincronización la copie con
  NoteChest abierto. La carpeta de sincronización es otra.

## NoteChest en un teléfono

La app de Android es el mismo NoteChest, acomodado a una pantalla chica: una cosa por vez en lugar de
tres columnas. Una ventana angosta en la computadora se ve igual.

- **El menú de arriba a la izquierda** tiene tus etiquetas, los favoritos, la papelera y los **Ajustes**.
- **Mantén presionada una tarjeta** de la lista para ver todo lo que puedes hacer con ella: fijarla,
  etiquetarla, exportarla, moverla o borrarla.
- **Desliza la barra de formato** de una tarjeta para verla completa. *Insertar* tiene imágenes,
  archivos, tablas y enlaces.
- **Toca un archivo** para abrirlo en otra app. Para quitarlo, borra desde la línea siguiente.
- **Al exportar o respaldar** se pregunta dónde guardar. *Exportar*, en *Ajustes → Respaldos y archivos*, crea un solo
  `.zip`.
- El botón **Atrás** de Android cierra lo que está abierto, de a un paso.

Tus notas están en el almacenamiento privado de la app: **si la desinstalas, se borran**. Usa *Guardar una copia…* en *Ajustes → Respaldos y archivos*, o sincroniza. Algunas cosas son solo para computadoras: la conexión para
apps de IA (MCP), elegir carpetas, los atajos de teclado y las actualizaciones desde la propia app.

## Atajos de teclado y comandos

- `Ctrl+Shift+P` abre la **paleta de comandos**, con todos los comandos.
- Para cambiar cualquier atajo, abrí Ajustes → General → *Atajos de teclado*. Se abre `keymap.json`, que lista todos los nombres de acciones. Reiniciá NoteChest para aplicar los cambios.

## ¿Dónde están mis archivos?

Abrí el menú de ajustes y elegí **Abrir carpeta de datos**. Salvo que uses una de las opciones de abajo, es:

- Windows: `%APPDATA%\FittyAr\NoteChest\data`
- Linux: `~/.local/share/FittyAr/NoteChest` (`$XDG_DATA_HOME/FittyAr/NoteChest` si está definida)
- macOS: `~/Library/Application Support/FittyAr/NoteChest`

Las versiones anteriores usaban `~/.local/share/notechest` en Linux y `~/Library/Application Support/ar.FittyAr.NoteChest` en macOS; NoteChest mueve esa carpeta al lugar nuevo la primera vez que arranca. Si no puede moverla, la sigue usando.

La carpeta contiene:

- `notechest.db`: todas tus tarjetas
- `backups/`: respaldos de la base de datos
- `logs/`: registros, útiles para reportar errores
- `themes/`: temas adicionales, en formato JSON de gpui-component
- `keymap.json`: tus atajos

Opciones de línea de comandos:

- `notechest --portable` guarda los datos junto al ejecutable.
- `notechest --data-dir <carpeta>` usa la carpeta que elijas.


## Copias portables y recuperación

El instalador Windows ofrece **Install on this computer**, **Create a portable copy** y
una instalación explícita para todos los usuarios. Para portable, elegí una carpeta
escribible en pendrive, OneDrive u otro disco y abrí su `notechest.exe`. Mové siempre la
carpeta completa, con `portable.flag` y `data/`. El ZIP sigue disponible.

PowerShell descarga y verifica ese mismo instalador:

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/FittyAr/NoteChest/main/install.ps1))) -Portable -Destination "E:\NoteChest"
```

Para llevar los datos actuales, un administrador usa **Ajustes → Respaldos y archivos →
Llevarlo en una unidad USB** y elige la carpeta contenedora. Se crea `NoteChest portable` sin sobrescribir
un destino existente. Incluye todos los usuarios, fichas, adjuntos, historial y cifrado.
MCP y respaldos automáticos quedan desactivados en la copia. Las claves de IA del almacén
del sistema se ingresan nuevamente en el otro equipo. Las versiones de tienda o paquetes
del sistema indican cómo obtener la distribución portable.

En **Ajustes → Respaldos y archivos**, los administradores pueden elegir la carpeta de respaldos,
crear copias manuales y activar o desactivar las copias diarias. Las instalaciones nuevas
hacen una copia diaria en `backups/` por defecto y conservan las 10 copias automáticas más
recientes (las copias portables empiezan con esto desactivado). Se comprueba cada hora
mientras haya sesión abierta y se recupera una copia diaria pendiente al iniciar sesión.
Si falta el destino, se informa y se reintenta. La retención nunca borra copias manuales,
de otra colección o de seguridad anteriores a restauraciones y migraciones.

**Restaurar respaldo** reemplaza toda la colección, incluidos usuarios y permisos; no combina
fichas. Se valida el `.db`, se guardan ediciones, se crea un respaldo local obligatorio,
se prepara la base recuperada y se reinicia. Ingresá con las cuentas y contraseñas del
respaldo. Se conserva el archivo fuente y la configuración local de respaldos/ventana.
Los respaldos mantienen el cifrado existente, pero no cifran fichas que estaban sin cifrar.
No recuperan contraseñas olvidadas ni secretos externos del almacén del sistema.

Cerrá NoteChest antes de extraer el pendrive o cambiar de equipo. En OneDrive esperá a que
termine de sincronizar antes de abrir en otro equipo; no se admite uso simultáneo.
NoteChest muestra un aviso al iniciar sesión si sus datos están en una carpeta sincronizada
por OneDrive, Dropbox, Google Drive o un servicio similar.
El bloqueo local no coordina equipos diferentes. La app recuerda el tamaño, la posición y el estado
maximizado de la ventana en `local-config.json`, y vuelve a abrir en el mismo monitor
mientras siga conectado.

**Mover la carpeta de datos.** Los administradores pueden mover toda la colección con
**Ajustes → Respaldos y archivos → Mover…**. NoteChest copia la base (una instantánea consistente),
los respaldos, temas, atajos, diccionarios y preferencias locales a una carpeta `NoteChest`
nueva dentro de la que elijas, y se reinicia usándola. La carpeta anterior queda intacta;
bórrala cuando hayas comprobado la nueva. La ubicación se guarda en `data-location.txt`,
en la carpeta de configuración del usuario (`%APPDATA%\FittyAr\NoteChest\config` en
Windows, `~/.config/notechest` en Linux). Si después esa carpeta no aparece (por
ejemplo, un disco desconectado), NoteChest lo avisa al iniciar en vez de crear una colección
vacía; borra `data-location.txt` para volver a la carpeta predeterminada. Las copias
portables y las carpetas indicadas con `--data-dir` no se mueven de esta forma.


## Canal de actualizaciones

Ajustes → General → Update channel ofrece **Latest** (predeterminado) y
**Prerelease**. Latest sigue la release marcada como Latest en GitHub, aunque su
etiqueta diga `beta`. Prerelease incluye también las versiones de prueba. Ambos
canales mantienen las firmas y verificaciones y nunca instalan una versión menor.
Al cambiar el canal se comprueba inmediatamente y se recuerda la elección por usuario.
