# Flecten 0.3.1

27 de diciembre de 2026 · Beta

Esta versión es sobre todo de arreglos. Corregimos más de 500 problemas, empezando por lo que reportaste aquí y en Telegram.

### Novedades

- **El agente ve vídeo y escucha audio.** Antes, un MP4 adjunto le llegaba al modelo como "Binary file", `read` se negaba a abrirlo y el agente tenía que sacar los fotogramas a mano. La nueva herramienta `media_read` le da justo los fotogramas y el sonido que pide, de forma nativa sobre la OpenAI Responses API. Si un modelo no puede oír, se le avisa y busca otra vía. Necesita FFmpeg.
- **El tema Flexure está terminado.** Solo la sección Agente seguía el tema, los espacios estaban mal por todas partes, los botones se metían debajo de la cabecera y el cuadro de mensaje en Lines estaba completamente roto. Ahora una sola barra lateral y un mismo aspecto cubren también el IDE, Atlas y Lines, y los chats viejos se pliegan abajo en `Resueltos`.
- **Una paleta `Oscuro` con los colores de T3 Code.** Funciona en todos los temas. De paso arreglamos las paletas claras: el editor de código se quedaba oscuro con texto casi invisible, los rellenos al pasar el cursor no se veían y los logos de GPT y Grok eran blanco sobre blanco.
- **Los diagramas Mermaid parecen dibujados a mano, como en Excalidraw.** La misma fuente, el mismo sombreado y los mismos colores, en paletas claras y oscuras.

### Arreglos

- **Un comando aprobado ya no agota el tiempo al instante.** En `batch_exec`, el reloj seguía corriendo mientras la petición de permiso estaba abierta, así que si respondías tarde, la llamada aprobada se cortaba de inmediato. Ahora el tiempo solo cuenta mientras el trabajo se ejecuta.
- **"The file must be read in this session" ya no estorba.** La regla de leer antes de editar funcionaba fatal: rechazaba cambios en archivos que el agente acababa de ver con `bash` o `grep`. Ahora una edición pasa cuando el texto que reemplaza aparece en un único sitio, y un `write` rechazado devuelve el archivo actual en el momento.
- **Pegar en el terminal funciona.** Ni `Ctrl+V` ni el menú del clic derecho pegaban nada. Además, ahora se eliminan las secuencias de escape del texto pegado, para que un fragmento copiado no pueda ejecutarse solo.
- **El chat ya no da tirones cuando el agente llama a una herramienta.** La pantalla podía temblar hasta tres segundos, por ejemplo durante una búsqueda de archivos. Ahora las filas nuevas entran deslizándose y la vista se queda en su sitio.
- **Las imágenes que sueltas se ven.** Una foto arrastrada desde Telegram se adjuntaba, pero nada en la pantalla lo indicaba, y un tester añadió la misma foto diez veces. Ahora puedes soltar archivos en cualquier parte del chat, ves dónde van a caer y la miniatura aparece enseguida. Si sueltas un archivo dos veces, se resalta en lugar de añadirse otra vez.
- **Los proveedores ya no aparecen ni desaparecen solos.** Una instalación limpia mostraba once proveedores que nadie había añadido, y los comandos que ejecutaba el agente heredaban variables internas de Flecten y podían sobrescribir tus ajustes. Ahora la lista empieza vacía, con una pantalla clara para conectar un modelo.
- **Flamewake espera hasta estar configurado.** El encendido se guardaba antes de que eligieras un modelo, así que una configuración que cerrabas volvía en cada arranque, y cuando su ventana no se podía dibujar, solo lo sabía el log. Ahora solo arranca con Flecten cuando ya tiene un modelo, y la app te avisa cuando no puede dibujar. ([#31](https://github.com/AnnenkovLabs/flecten/issues/31))
- **Las peticiones de los servidores MCP vuelven a verse.** Si estabas en la pestaña del navegador o del terminal, la tarjeta se quedaba escondida dentro del chat y la llamada se rendía en silencio a los diez minutos. Ahora la tarjeta se abre sobre la ventana cuando el chat no está en pantalla.
- **El proyecto de otra persona ya no puede ejecutar código al abrirlo.** Los ajustes de Git, una carpeta `.flecten` preparada o un servidor de TypeScript sustituido dentro de un proyecto podían lanzar un programa antes de que decidieras confiar en la carpeta. Ahora nada del proyecto arranca hasta que lo decides.
- **Los comandos del agente ya no ven tus contraseñas.** En el sandbox de Linux, un comando podía leer tu sesión de GitHub, las claves GPG, archivos `.env` anidados y las claves del propio Flecten, y llegar a Docker y a los servicios del sistema. Todo eso está cerrado, y `docker`, `gh` y `git push` preguntan una vez por carpeta.
- **El trabajo sin guardar sobrevive.** Los cambios en el editor se perdían al hacer clic en una notificación o en un enlace a un chat, y una captura en un borrador desaparecía tras reiniciar. Ahora ambos se conservan, y los cambios sin guardar vuelven incluso después de un fallo.

<details>
<summary>Más arreglos (373)</summary>

#### Chat

- El aviso al cambiar de modelo ahora dice que la caché se reinicia y que el siguiente mensaje cuesta más, en vez de "el nuevo modelo volverá a leer todo el chat".
- Un mensaje que no se pudo enviar vuelve al campo de texto con sus adjuntos.
- Un mensaje en cola espera mientras lo editas, en vez de salir con el texto antiguo.
- Una respuesta a medio escribir a la pregunta del agente sobrevive a un cambio de chat.
- Un archivo que aún se está subiendo ya no acaba en el borrador del siguiente chat.
- Una respuesta cortada por un error o una parada forzada se queda en el chat tras reiniciar.
- Un chat con más de cien imágenes sigue funcionando: las más antiguas se quedan fuera de la petición.
- Las respuestas largas ralentizan menos la ventana mientras se escriben.
- `Copiar respuesta` también copia la tarjeta de resumen.
- El Markdown se muestra bien: dos `~` sueltos ya no tachan texto, `<br>` funciona en tablas, la negrita funciona junto a caracteres chinos y japoneses, y los signos de las fórmulas se conservan.
- El árabe y el hebreo se escriben de derecha a izquierda.
- Las imágenes del proyecto aparecen en las respuestas, los enlaces de correo y teléfono se abren, y el tooltip de un enlace muestra su dirección real.
- Puedes copiar un bloque de código mientras todavía crece, y un diagrama sin terminar ya no parpadea con un error.
- El texto después de una tarjeta de resumen ya no desaparece, y las pestañas dentro de una tarjeta mantienen su estado cuando haces scroll y te alejas.
- Los enlaces a otras aplicaciones, como `vscode://`, ahora muestran su dirección después del texto para que puedas copiarla.
- Un enlace suelto seguido de puntuación china o japonesa ya no se traga el texto que viene detrás.
- Una tarjeta de resumen sin ningún texto normal ya no se queda como un hueco vacío.
- Mencionar una etiqueta `<summary>` dentro de una frase ya no convierte el resto de la respuesta en una tarjeta.
- Las notas al pie se muestran tal como están escritas, y `[^1]` ya no se convierte en un enlace equivocado.
- Una respuesta que el analizador de Markdown no puede procesar, como una con citas anidadas a una profundidad extrema, se muestra como texto plano en vez de romper el chat.

#### Agente y subagentes

- Un agente ya no recibe "sin cambios desde la última lectura" en un archivo que solo había leído otro agente.
- Una lectura enviada justo después de una edición en la misma respuesta devuelve el contenido nuevo.
- Dos agentes editando el mismo archivo ya no se borran los cambios entre sí.
- Cuando un subagente en segundo plano termina, el agente principal despierta y continúa.
- Un chat que detuviste no lo vuelve a arrancar el agente que lo dirige, y un chat fallido ya no se muestra como terminado.
- El número de subagentes y de intentos de reparar un pull request está limitado, para que no gasten sin fin.
- Tras la compactación, el agente vuelve a recibir las instrucciones de las subcarpetas y las skills activas.
- `write` a través de un enlace simbólico cambia el archivo que hay detrás y conserva el enlace.
- `grep` encuentra finales de línea en archivos con saltos de línea de Windows, y tanto `grep` como `glob` avisan cuando una búsqueda se cortó.
- Un archivo de rol roto desactiva solo ese rol, no el proyecto entero.
- Un chat dirigido que respondió pero dejó un servidor en marcha ahora informa al agente principal a los cinco minutos, en vez de quedarse ocupado para siempre.
- El agente principal y los chats vecinos ahora ven los archivos que cambian los subagentes de otro chat.
- A un subagente que alguna vez llamó a una herramienta fuera de su rol ya no se le convierte en fallo el informe terminado.
- Cuando un chat falla antes de leer un mensaje de otro chat, ahora se avisa al remitente.
- Las definiciones de Rust con `pub(crate)` o `pub(super)`, `pub const`, `const fn` y `export enum` de TypeScript se reconocen en los esquemas de código y en el orden de los resultados de búsqueda.
- Cuando un resultado grande de `read` se acorta para que quepa, volver a leer el archivo devuelve su texto en vez de "sin cambios desde la última lectura".
- `grep` con look-around o retrorreferencias ahora nombra los archivos de más de 1 MB en los que no buscó, en vez de saltárselos en silencio.
- Fuera de un repositorio de Git, un `.gitignore` de una carpeta superior ya no oculta tus archivos a la búsqueda.
- Cuando la salida de `grep` se corta a medias, ahora dice que `offset` no continúa los mismos resultados.
- La compactación ya no vuelve a traer archivos enteros de los que el agente solo había visto coincidencias de `grep`.
- La salida completa de una llamada a herramienta ya no se sobrescribe cuando un proveedor repite el ID de la llamada.

#### Modelos y proveedores

- Las respuestas terminadas de servidores que nunca envían `[DONE]` ya no se piden una segunda vez.
- A un modelo que piensa más de un minuto ya no se le corta y se le vuelve a preguntar.
- Cambiar de proveedor en mitad de un chat ya no lo rompe con firmas de razonamiento rechazadas.
- Gemini 3 como respaldo, Groq, Cerebras, Mistral y los despliegues de Azure con tus propios nombres aceptan el historial del chat.
- Flecten usa el tamaño de contexto con el que Ollama o LM Studio arrancaron realmente el modelo, y un desbordamiento en llama.cpp compacta el chat.
- Las etiquetas `<think>` de los modelos locales se pueden mover al razonamiento con `compat.thinkTags`.
- Los costes incluyen el precio más alto de las peticiones largas y de la caché de una hora.
- Las listas de Gemini y Anthropic muestran hasta mil modelos, y un duplicado ya no descarta la lista entera.
- El inicio de sesión de ChatGPT pasa por el proxy del proveedor, y una renovación anticipada fallida ya no elimina una cuenta que sigue siendo válida.
- Una clave de API en una cabecera personalizada no se reenvía cuando un servidor redirige a otro host.
- Las respuestas vacías del asistente ya no se envían en las peticiones de `Chat Completions`, donde algunos proveedores rechazaban el chat en cada mensaje posterior.
- Los fragmentos desconocidos en un stream de `Chat Completions`, como tramas extra de coste o partes sin texto, se omiten en vez de hacer fallar toda la respuesta.
- Cambiar a Claude después de llamadas a herramientas de un modelo con identificadores como `functions.read:0` ya no hace que rechacen la petición.
- Una llamada a herramienta que llega sin `id` desde un servidor compatible ahora se ejecuta, en vez de terminar el turno con un error.
- Tras un `401`, el token de `auth.command` se vuelve a obtener para la siguiente petición, en vez de reutilizarse hasta que acabe el intervalo de renovación.
- Una respuesta de Gemini detenida con `OTHER`, `LANGUAGE` o un motivo desconocido ahora se muestra como error, no como una respuesta terminada.

#### Seguridad

- Las contraseñas dentro de direcciones de bases de datos y más tipos de claves se enmascaran, y el texto normal después de `token` o `password` ya no se recorta.
- Los archivos `.env` y las claves que Git no rastrea ya no se envían al modelo de revisión.
- `web_fetch` rechaza más tipos de direcciones que llevan a tu red local.
- Las tres alertas abiertas de CodeQL en nuestro propio código están corregidas: cómo se crean las claves aleatorias, cómo se listan las interfaces de red y cómo se decodifican los nombres de los logos.
- Las palabras y rutas normales de tus ajustes ya no se tratan como secretos ni se enmascaran.

#### Sandbox y comandos

- `npm install`, `cargo build` con una dependencia nueva y otros gestores de paquetes funcionan en el sandbox: sus cachés eran de solo lectura.
- `nvidia-smi` y los programas que calculan en la tarjeta gráfica la ven.
- Las compilaciones grandes ya no mueren por un límite de 64 procesos: ahora son 512.
- `pkill` desde un agente ya no puede cerrar tus programas ni el propio Flecten, y `pkill -f` ya no mata su propio shell.
- Lo que imprima tu perfil de login ya no acaba en el resultado de cada comando.
- Se conserva la salida completa de una tarea en segundo plano, no solo el último megabyte.
- Los comandos encuentran `bash` en sistemas sin `/bin/bash`, y en macOS ven las herramientas instaladas en la carpeta personal.
- Cuando `bash` agrupa líneas repetidas en su salida, el resultado ahora da la ruta al texto completo.
- En Linux, cuando `bwrap` está instalado pero no puede arrancar, los comandos ahora fallan con una explicación clara.
- En Linux, la memoria compartida entre procesos ya no se cuenta muchas veces, así que no se matan sin motivo los grupos grandes de procesos.
- En macOS, la app instalada toma el `PATH` de tu shell de login, así que los comandos y los hooks de Git encuentran herramientas como `node` de `nvm`.
- Cuando un comando en el sandbox crea un archivo protegido que antes no existía, como `.mcp.json`, el resultado lo nombra.
- Los comandos y terminales que se lanzan desde el AppImage de Linux ya no heredan las bibliotecas incluidas en él.

#### Terminal

- `Ctrl+V` y `Ctrl+F` van a los programas a pantalla completa como `vim`; pegar y buscar siguen en `Ctrl+Shift+V` y `Ctrl+Shift+F`.
- Los emojis ya no desplazan la línea del cursor.
- Los enlaces creados por programas se abren, y un enlace partido en dos líneas se abre entero.
- La búsqueda encuentra texto partido por un salto de línea.
- `vim`, `tmux` y los programas por SSH pueden copiar a tu portapapeles.
- `Option` escribe caracteres especiales en macOS.
- Editar un mensaje ya no cierra los terminales del chat.
- Una pestaña de terminal reabierta con una salida larga ya no empieza en mitad de una línea o de un código de color.

#### Deshacer e historial

- Deshacer recupera archivos grandes, archivos ocultos por `.gitignore` y archivos de repositorios anidados.
- Deshacer un comando no toca lo que otros cambiaron mientras tanto.
- `/undo` funciona después de subagentes, retrocede más si lo repites, y `/redo` recuerda dónde estaba tras recargar.
- Deshacer también restaura los permisos de archivo y elimina las carpetas vacías que creó un comando.
- Un enlace o una carpeta que estorbe ya no detiene un deshacer a medias.
- No se pueden revertir archivos mientras un agente trabaja en ellos, y al agente se le dice qué archivos se revirtieron.
- Lo que no se puede deshacer se nombra en vez de pasarlo en silencio.
- Las instantáneas de un proyecto ocupan hasta 2 GiB, no lo que les dé la gana.
- Editar un archivo fuera del proyecto ya no deja sin deshacer a los archivos del proyecto del mismo cambio.
- El panel de historial ahora muestra de qué otro chat viene un punto de control.
- Restaurar ya no trae preseleccionado sobrescribir las ediciones posteriores, y si eliges hacerlo, primero se guarda su contenido actual.
- Restaurar el punto de control de una escritura interrumpida ya no sobrescribe en silencio las ediciones hechas después.
- Deshacer comandos ahora funciona en repositorios que usan SHA-256.
- Cuando abres una subcarpeta de un repositorio, las instantáneas de comandos ahora respetan las reglas de `.gitignore` de las carpetas superiores.
- Una preparación fallida o un índice de instantáneas dañado ya no desactivan el deshacer de comandos hasta un reinicio.
- Los archivos incluidos en tu `core.excludesfile` o en el git ignore global ya no se copian en las instantáneas para deshacer.

#### Git y pull requests

- El push va a tu propia rama, no a la rama desde la que se creó.
- Un commit con comprobaciones largas ya no se corta a los 15 segundos: tiene diez minutos.
- Cambiar de rama y actualizar ya no sobrescriben archivos que Git ignora.
- Los chats, la memoria y las claves de `.flecten` ya no se cuelan en tus commits.
- Desde un fork, el pull request se abre en el repositorio original y el push va al fork.
- Los pull requests funcionan con alias de SSH.
- "Todas las comprobaciones pasaron" espera a que cada comprobación haya terminado de verdad.
- Cuando Git falla, ves su propio mensaje en vez de "aquí no hay repositorio".
- La descarga en segundo plano ya no reintenta cada 45 segundos tras un inicio de sesión fallido y ya no estorba a tu `git pull`.
- Las ramas borradas en el servidor desaparecen del menú.
- Un worktree con commits o archivos escritos por el agente ya no se borra, y aplicarlo una segunda vez ya no da conflicto.
- Un archivo que solo está parcialmente en el stage se marca antes de que hagas commit.
- Hacer checkout de un pull request en la carpeta del proyecto se rechaza mientras haya una tarea en marcha allí.
- Un `git worktree add` cortado a medias ahora se elimina junto con su nueva rama y se reporta como error, en vez de pasar por un éxito.
- Un chat cuya copia en worktree se borró ahora rechaza mensajes hasta que quites la copia de la lista, en vez de escribir en el proyecto.
- Hacer commit de una copia en worktree ahora tiene diez minutos en vez de 30 segundos, y un fallo ahí ya no reemplaza el informe del subagente.
- Un error largo de Git, por ejemplo de un hook, ahora conserva el principio y el final, no solo los últimos 600 caracteres.
- La lista de worktrees del agente ahora dice cuántos archivos de `.worktreeinclude` superaban el límite y no se copiaron.
- Después de renombrar la rama principal en el servidor, los clones antiguos ahora toman el nuevo nombre.
- Ahora se usa una plantilla de pull request en la raíz del repositorio o en `docs/PULL_REQUEST_TEMPLATE.md`.
- Los archivos que borras en el árbol de archivos ya no pueden acabar en un commit desde la papelera del proyecto.

#### Editor

- Cuando un archivo abierto cambió en disco, puedes comparar las dos versiones lado a lado y quedarte con los trozos que necesites.
- Los servidores de lenguaje sobreviven a una respuesta lenta, leen el texto actual de los archivos y esperan a la indexación, en vez de responder "sin problemas".
- Los servidores de Python usan el `.venv` del proyecto, y los servidores arrancan en proyectos dentro de una subcarpeta.
- Los submódulos y repositorios anidados aparecen en el árbol y en la búsqueda, y los archivos borrados salen del árbol.
- `Tab` sigue la indentación del archivo, con tabuladores reales en un Makefile.
- Reemplazar en el proyecto funciona en proyectos grandes y se salta los archivos de solo lectura, indicando cuáles.
- Los diffs y las listas de cambios largos avisan cuando están recortados.
- El cursor se queda en su sitio cuando el agente cambia el archivo abierto, y un PDF o vídeo abierto ya no vuelve a empezar.
- `Ctrl+Z` funciona en teclados AZERTY, y en macOS `Option` con las flechas avanza por palabras: atrás y adelante son `Control+-` y `Control+Shift+-`.
- `Ctrl` más clic abre enlaces en el código, y los archivos `.proto` tienen resaltado.
- El panel de Git se actualiza al guardar, y el árbol de archivos después de trabajar en el terminal.
- Una consulta SQLite lenta se detiene a los diez segundos.
- Los archivos abiertos junto a un chat se vuelven a leer cuando regresas a la ventana, así que se ven los cambios hechos fuera.
- Un servidor de lenguaje que responde a una petición con un error ya no se reinicia ni se desactiva.
- En un diff, una línea eliminada que empieza con dos guiones ya no se muestra como encabezado.
- Al saltar desde los resultados de búsqueda a un archivo CSV o SVG, ahora se muestra el lugar encontrado.
- La búsqueda ya no muestra tres veces un archivo con conflictos de merge.
- Un archivo con finales de línea mezclados ahora avisa de que al guardar todas las líneas se escribirán con `CRLF`.
- Escribir en archivos grandes de JavaScript y TypeScript tiene menos retraso: el símbolo bajo el cursor se calcula tras una breve pausa.

#### Atlas y tableros

- El agente ya no sobrescribe una página que cambiaste después de que la leyera, y sus cambios en tu canvas esperan tu consentimiento.
- El canvas tiene deshacer con `Ctrl+Z`.
- La rueda del ratón mueve el canvas y `Ctrl` con la rueda hace zoom, los grupos se mueven con su contenido y un canvas grande cabe en la pantalla.
- Si una página se borra o se mueve mientras escribes, tu texto se guarda al lado.
- En un conflicto puedes ver las diferencias, y la versión que descartas va a la papelera.
- Mover o renombrar una página conserva enlaces, imágenes, tarjetas del canvas e hitos, y deja en paz los `[[...]]` de los ejemplos de código.
- `[[Page|label]]` y `[[Page#section]]` funcionan.
- Puedes pegar o soltar una imagen en una página, y las imágenes se ven en las páginas personales.
- Una tarjeta dañada ya no bloquea todo el tablero, y una tarjeta con un estado desconocido sigue visible.
- La ventana de una tarea guarda solo los campos que cambiaste, y `Escape` pregunta antes de tirar tu texto.
- Un doble clic en `Iniciar chat` ya no arranca dos agentes.
- Kanban abre el tablero que ya tienes en vez de ofrecer a veces uno nuevo.
- Los atajos de Atlas funcionan con las distribuciones de teclado rusa y ucraniana.
- Un enlace wiki escrito con otras mayúsculas o minúsculas ahora también funciona para adjuntar una página a una petición y para renombrar.
- Mover una de dos páginas con el mismo título ya no redirige los enlaces que apuntan a la otra.
- Las páginas de Atlas ahora muestran las imágenes `data:`, y las imágenes de la web aparecen como un enlace `Abrir imagen` en vez de nada.
- Los campos que añadiste a mano en la cabecera de una tarjeta ya no se pierden al guardarla.
- En un Mac, la tecla de borrar habitual elimina una tarjeta del canvas.
- Cambiar el tamaño de la ventana ya no restablece tu vista del canvas.
- Los colores personalizados `#rrggbb` de un canvas importado se muestran.
- El `Enter` que confirma la entrada de caracteres chinos o japoneses ya no cierra antes de tiempo el campo de etiqueta del canvas ni el diálogo de mover.
- Si el proyecto se cambia desde otro sitio, como tu teléfono, el texto sin guardar de la página ahora se conserva en vez de descartarse.
- Un archivo que no es UTF-8 ya no se daña al guardarlo en Atlas: no se abre para editar.
- Las páginas guardadas con BOM ahora leen correctamente su título y autor.
- Guardar las columnas del tablero ya no sobrescribe un cambio más reciente del tablero.
- La vista previa de una página en un canvas ahora se actualiza cuando otro programa edita la página.
- Las páginas del proyecto se pueden borrar cuando la carpeta con los datos de Flecten está en otro disco.

#### Navegador del agente

- Un clic en un campo de archivo abre el diálogo de archivos habitual de tu ordenador, para archivos de hasta 50 MB.
- Una descarga ya no reemplaza un archivo con el mismo nombre, y la ventana muestra dónde se guardó.
- Tu propio sitio en `localhost` con un certificado autofirmado se abre en modo `devtools`.
- `Ctrl+C` y `Ctrl+X` en el navegador copian a tu portapapeles, y un texto muy largo se pega entero.
- La espera de un texto mira todas las coincidencias y dentro de los frames incrustados.
- Las conexiones WebSocket y el cuerpo completo de las peticiones largas están en el registro de red.
- Una página con un script sin fin detiene al agente cinco minutos como máximo, no más de media hora.
- Un inicio de sesión hecho con la bóveda bloqueada se guarda cuando la desbloqueas.
- `type` con un `ref` ahora escribe en ese elemento, y si este no puede recibir el teclado falla sin escribir, en vez de escribir donde estuviera el foco.
- Cerrar una pestaña en segundo plano ya no os cambia a ti y al agente a otra página.
- Una pestaña que se ha caído se cierra y se le dice al agente su dirección, en vez de seguir activa y responder a cada comando con un error.
- `browser_read` lee todos los frames incrustados de una página, no solo los primeros diez documentos.
- Un diálogo que se abre mientras carga una página se reporta al momento, en vez de a los 30 segundos como una página que no se abrió.

#### Búsqueda web

- Un captcha o una página de error ya no se toman por "no se encontró nada": se pregunta al siguiente servicio y ves por qué falló el primero.
- La búsqueda limitada a un sitio funciona con DuckDuckGo y los demás servicios que no tienen ese filtro.
- Las páginas se leen como es debido: se conservan celdas combinadas, listas anidadas, citas, código en tablas y pies de foto, y el texto oculto se deja fuera.
- Los sitios que ponen cookies durante una redirección se abren, y los archivos comprimidos ya no le llegan al modelo como basura.
- Un servicio de búsqueda que falló se consulta el último durante cinco minutos.
- El ajuste de contenido de página de la búsqueda web ahora pasa al modelo el texto de las páginas de `Tavily`, `Brave`, `Firecrawl` y `Jina`.
- Cuando un servicio de búsqueda no puede filtrar por fecha, la respuesta ahora dice que los resultados pueden ser de cualquier fecha.
- Los enlaces de las páginas descargadas que definen `<base href>` ahora llevan a la dirección correcta.
- Los códigos como `&mdash;` y `&copy;` de las páginas descargadas ahora se convierten en los caracteres que representan.
- Un `>` dentro de un atributo HTML ya no cuela marcado en el texto de la página ni pierde un enlace.
- Una comprobación antibots de `Cloudflare` o `AWS WAF` servida con estado 200 ahora es un error y no contenido de la página.
- Los dominios de búsqueda permitidos y bloqueados ahora funcionan si se escriben como direcciones completas o con letras no latinas, como el cirílico.
- Los anuncios ya no aparecen entre los resultados de `DuckDuckGo`.
- Una página con una etiqueta `nav`, `aside` o `svg` sin cerrar ya no pierde todo lo que viene después.
- Una búsqueda que recibe `429` o sufre un fallo temporal ahora se puede reintentar, `web_fetch` reintenta ante un `429` y se respetan las esperas cortas de `Retry-After`.
- Configurar solo el idioma de búsqueda o solo la región ahora funciona con `DuckDuckGo` y `Bing`.
- Los feeds que indican su codificación en la declaración `XML` y las páginas que la declaran tarde ahora se leen con esa codificación.
- Una página que redirige con `meta refresh` muestra al agente la dirección de destino en vez de un texto vacío.
- Los títulos y descripciones de los resultados de `Brave` ya no llegan con etiquetas HTML ni códigos de entidad.
- Las descripciones de búsqueda de varias líneas ahora se citan bajo su resultado en vez de parecer resultados de más.
- La respuesta de un servicio de búsqueda ahora está limitada a 8 MB; una mayor es un error.
- Los enlaces `data:` enormes ya no se copian en el texto de las páginas descargadas.

#### Revisión de código

- El cambio en revisión ya no puede dar instrucciones al revisor ni esconder su código mediante `.gitattributes`.
- Un archivo omitido o recortado deja la revisión incompleta, y solo cuentan como leídos los archivos que el revisor abrió de verdad.
- Un revisor que se queda sin presupuesto entrega lo que encontró, y uno que se cayó se arranca una vez más.
- El mismo defecto encontrado por varios modelos se muestra una sola vez.
- Un hallazgo que marcaste como `Intencional` no vuelve con otras palabras, y puedes quitar la marca.
- Las líneas y archivos borrados también se revisan.
- Las sugerencias se pueden detener mientras se están generando.
- Un verificador ahora solo puede descartar un hallazgo citando una línea; una explicación sola lo deja sin resolver.
- La revisión de un commit o de un rango ahora toma la lista de archivos, las reglas y las comprobaciones de citas de esa revisión, no de tu carpeta de trabajo.
- Los archivos que Git rastrea ahora se revisan incluso en carpetas con nombres de salida de compilación, como `out`, `target` o `vendor`.
- Cuando un proyecto es demasiado grande para listarlo entero, la revisión ahora dice que la lista se cortó.
- En modo enjambre, la revisión de un rango o de un alcance descrito ahora muestra el número de agentes como un mínimo, "o más".
- El agente ahora ve qué archivos no leyó o se saltó una revisión, así que no puede darlos por revisados.
- La advertencia sobre una tercera ronda de revisión ahora solo cuenta las ejecuciones terminadas del mismo objetivo y la misma base.
- Un `REVIEW.md` que es un enlace simbólico ahora aplica sus reglas en vez de la ruta del enlace.
- Un enlace simbólico nuevo sin rastrear ya no envía al modelo de revisión el archivo que hay detrás, que quizá esté fuera del proyecto.
- Los hallazgos ya recogidos ahora se conservan cuando la app o el ordenador se detienen en mitad de una revisión.
- Editar archivos mientras corre una revisión ya no baja la confianza de sus hallazgos.
- Un hallazgo que cita una línea eliminada ya no se degrada a confianza baja.
- Un submódulo movido ahora aparece como omitido por ser un submódulo, no como un archivo que falta.
- En un clon superficial, revisar un commit sin padre ahora se rechaza con una explicación en vez de revisar el proyecto entero.
- Si el chat que iba a corregir los hallazgos no puede arrancar, estos ya no se quedan marcados como en corrección.
- Un agente de revisión ahora se detiene a los 60 minutos y entrega lo que encontró.
- Si falla el guardado final de una revisión, por ejemplo con el disco lleno, la ejecución ahora muestra el error y sigue disponible.
- Después de cambiar de proyecto, la pestaña de revisión ya no muestra las ejecuciones ni las sugerencias del proyecto anterior.
- Cuando hay abierta una subcarpeta de un repositorio, la revisión ahora dice cuántos cambios de fuera de ella se dejaron sin incluir.
- Cuando Git falla o agota el tiempo al contar los cambios, la revisión ahora informa del fallo en vez de "no hay cambios".
- Ya se puede revisar el primer commit de un repositorio `SHA-256`.

#### MCP, skills y módulos

- Los servidores que necesitan más de 25 segundos para arrancar se conectan, y `timeoutMs` define cuánto esperar.
- Un servidor que se cae se reinicia una vez por minuto tras cinco intentos rápidos, no sin fin, y un servidor vuelve después de que se cayera la red.
- `npx` de `nvm` o Homebrew se encuentra cuando Flecten se abre desde el menú o el Dock.
- El inicio de sesión con Microsoft Entra funciona sin pedir el consentimiento del administrador.
- Iniciar sesión en un servidor de un proyecto en otro ordenador se completa solo.
- Los caracteres invisibles en las descripciones de herramientas ya no le llegan al modelo.
- Las skills escritas para Claude funcionan cuando limitan herramientas, usan campos opcionales con libertad o están en subcarpetas.
- Un `/skill` enviado mientras el agente trabaja se ejecuta como skill, y el modelo no lanza skills pensadas solo para ti.
- Los módulos se actualizan en su sitio, y la versión anterior con tus cambios se queda en `.flecten/modules-removed`.
- Un módulo que se cuelga al arrancar ya no deja el proyecto cerrado.
- Un widget MCP cuyo resultado supera 1 MB ahora dice que solo recibió el texto, en vez de no mostrar nada y sin explicación.
- Dos proyectos que renuevan a la vez el mismo inicio de sesión MCP ya no te obligan a iniciar sesión otra vez.
- El inicio de sesión MCP ya no falla por una barra final en la dirección del emisor ni por la plantilla `{tenantid}` de Microsoft Entra.
- El inicio de sesión MCP a través de Microsoft Entra ahora vuelve a `http://localhost`, que su portal acepta; si registraste `127.0.0.1`, añade `localhost`.
- Las herramientas MCP cuyo esquema de entrada no tiene `type`, como un esquema vacío, ya no se descartan.
- El inicio de sesión MCP funciona con un ID o un secreto de cliente que contenga caracteres especiales.
- En ejecuciones sin ventana, una pregunta de un servidor MCP se rechaza al momento en vez de esperar diez minutos.
- Los hooks con condiciones `path` o `pathPrefix` ahora ven los archivos cambiados por `apply_patch`, así que ya no se pueden esquivar por ahí los hooks de protección.
- Los hooks `stop` se ejecutan solo cuando el agente termina, no cuando una ejecución se corta por un límite o un error.
- Las copias temporales de módulos ya no se acumulan en `.flecten/module-runtime`.
- Se acabaron las falsas advertencias de "overrides" cuando carpetas enlazadas llevan a la misma skill.
- Una descarga lenta del catálogo de módulos ya no bloquea otros cambios de módulos.
- Una instalación de módulo interrumpida ya no deja una carpeta a medio escribir que impida instalarlo de nuevo.
- Una segunda parada, forzada, ahora interrumpe los hooks `stop` y `sessionEnd`.
- Con una paleta clara, a los widgets `MCP` y las tarjetas de resumen ya no se les dice que el tema es oscuro.

#### Memoria y Twin

- Un dato olvidado o caducado se puede guardar de nuevo, y uno olvidado ya no sigue vivo en el historial compactado.
- Apagar Twin lo detiene al instante.
- Twin aprende solo de tus propias palabras, no de texto pegado, otros agentes o notas de servicio.
- Un comentario puntual ya no se convierte en una regla permanente, y el historial antiguo ya no anula un hábito más reciente.
- El aprendizaje dice qué no pudo leer en vez de informar "listo".
- Un recuerdo con una fecha de caducidad que ya pasó ahora se rechaza en vez de darse por guardado.
- El texto escrito por un modelo, como la respuesta de un subagente, ya no cuenta como evidencia observada para la memoria.
- Un resumen de conversación en el que el modelo responde con una lista ya no recurre al resumen mecánico.
- Una sola lección no válida del modelo ya no descarta todo el lote de Twin, de hasta 120 mensajes.
- Una vez gastado el presupuesto, Twin ya no llama al modelo para aprender una lección.
- Twin ya no se salta en silencio los mensajes que contienen algo que enmascarar, como lo que viene tras la palabra `password`: aprende del texto enmascarado.
- Twin ya no registra como hechas las ediciones fallidas cuando aprende.
- El entrenamiento de Twin ahora vuelve a escanear las fuentes elegidas en vez de usar la lista de archivos de un escaneo anterior.
- Los comentarios que haces mientras Twin se entrena ahora se aprenden enseguida.
- Olvidar un ejemplo de Twin ahora también retira el patrón que ya no tiene dos sesiones que lo respalden.
- Twin ahora aprende de mensajes muy largos conservando el principio y el final, en vez de saltárselos.
- Twin encuentra los historiales movidos con `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `PI_CODING_AGENT_DIR`, `XDG_DATA_HOME` o `HERMES_HOME`.
- A Twin ahora se le dice que juzgue solo las ediciones del chat que sigue, no los cambios que hicisteis tú u otros chats.
- Cuando no caben todas las reglas generales de Twin, van primero las más recientes y se le dice cuántas quedaron fuera.
- Los mensajes cuyas lecciones de Twin no cabían en la cola de 100 ya no se marcan como aprendidos.
- Un mismo comentario ya no se aprende y se paga dos veces, una en directo y otra durante la importación.
- Pasadas las 240 entradas, Twin sigue viendo sus conclusiones anteriores, así que ya no vuelve a redactar la misma.

#### Lines

- Los eventos, plazos, recordatorios y tareas sobreviven a un reinicio, y una línea se entera de que su tarea se cortó o no pudo arrancar.
- Una pregunta hecha en segundo plano ya no retiene todo lo que viene detrás.
- Cuando se pierde el acceso a GitHub, los ajustes muestran el motivo.
- Una revisión en GitHub se adjunta al commit que la línea leyó de verdad.
- Una línea con archivos dañados ya no detiene a las demás.
- Las notificaciones de aprobación llegan en tu idioma.
- A una línea ya no se le dice `Done.` cuando el modelo de Flamewake no respondió ni hizo nada: la tarea se reporta como fallida.
- Cuando una tarea que una línea encargó a Flamewake falla en el modelo, la línea recibe el motivo en vez de `The request failed.`
- Un recordatorio o una comprobación programados de una línea cuyo turno falla o se interrumpe por un reinicio ahora se vuelven a ejecutar, con hasta tres reintentos.
- Una respuesta a un canal de un plugin ya no se pierde en silencio mientras se reinicia el proceso del plugin.
- El resumen, la comprobación nocturna y los eventos de seguimiento de una línea ahora se marcan como hechos solo cuando terminan.
- A un mensaje que llega a una línea justo cuando termina su turno ya no le toca un turno en el que `say` falla.
- Al eliminar una línea ahora se nombran las tareas que no pudo detener.
- Una vigilancia diaria que se perdió porque el ordenador estuvo apagado todo el día ahora se ejecuta una vez cuando este vuelve, dentro de una semana.
- Una tarjeta de "esperando tu respuesta" ya no se queda después de que haya muerto el proceso del proyecto que preguntó.
- Se listan todas las instalaciones de tu GitHub App cuando hay más de cien.
- Mencionar a una línea en GitHub ahora la despierta escribas como escribas las mayúsculas.
- Si falla el primer saludo de una línea nueva, se vuelve a intentar.
- Mover Lines a un servidor ya no falla cuando su historial contiene imágenes u otros archivos binarios. Actualiza también el servidor.

#### Teléfono, servidor y otros ordenadores

- Conectarse a un ordenador por SSH vuelve a funcionar en Windows: Flecten decía "ssh is not installed" aunque sí lo estaba. ([#32](https://github.com/AnnenkovLabs/flecten/issues/32))
- Un mensaje enviado desde el teléfono durante una reconexión se entrega.
- Cambiar un ajuste de acceso remoto que no tiene que ver ya no cambia la dirección del teléfono.
- `Enter` en una pantalla táctil empieza una línea nueva en vez de enviar el mensaje.
- Los archivos grandes y los de nombres largos en alfabetos no latinos se suben desde el teléfono.
- Las notificaciones desaparecen al abrir el chat, y los dispositivos que abandonaste hace tiempo ya no las reciben.
- Las conexiones funcionan detrás de un proxy HTTP y con un certificado raíz privado.
- Un túnel con nombre se muestra como activo solo cuando está conectado, y Tailscale se intenta de nuevo si no estaba listo.
- Cuando el teléfono pierde la red con un chat abierto, las notificaciones ahora se pierden como máximo durante 40 segundos en vez de dos minutos.
- Una notificación al teléfono que falla por un error de red o del servidor se envía una vez más a los cinco segundos.
- Tocar una notificación ahora abre el chat incluso antes de que la página se haya recargado por primera vez.
- En macOS y Windows, un túnel de `cloudflared` que se quedó en marcha tras un fallo ahora se detiene en el siguiente arranque del servicio en segundo plano.
- En una red local con `HTTP` sin cifrar, ahora funcionan copiar texto y mostrar widgets `MCP`.
- Por `SSH`, a un servicio de agentes que estaba demasiado ocupado para reiniciarse tras una actualización ahora se le vuelve a pedir en cada conexión hasta que se reinicia.

#### Dictado

- La grabación se conserva cuando falla el reconocimiento, y puedes volver a intentarlo.
- El dictado continúa cuando el chat empieza a trabajar, y su texto vuelve al borrador correcto si cambias de chat.
- Los proveedores que no aceptan WebM funcionan.
- Si la tarjeta gráfica se cuelga, el reconocimiento pasa al procesador a los 90 segundos.
- Las primeras palabras tras el clic ya no se pierden, y un micrófono silenciado se indica como la causa.
- Una grabación casi en silencio ya no se envía a reconocimiento, así que no puede convertirse en una frase inventada.
- El dictado ya no pone un espacio entre frases en japonés o chino.

#### Flamewake

- Tras una acción rechazada, el resto de esa respuesta no se ejecuta y las teclas pulsadas se sueltan.
- No se hace ninguna captura de pantalla cuando no se pueden reconocer las ventanas privadas.
- Una clave nueva incorrecta ya no reemplaza a la que funciona.
- El texto dictado que no se pudo insertar se muestra junto al cursor.
- El micrófono se cierra al bloquear la pantalla, y en Windows se detecta un micrófono perdido.
- En Windows, los atajos y los caracteres que necesitan `Shift` se escriben bien.
- En macOS, una línea con salto de línea de Windows ya no envía un mensaje dos veces.
- Rotar o sustituir un monitor en Hyprland ya no desplaza los clics.
- Un registro de conversación cortado en mitad de un carácter ya no impide que Flamewake arranque.
- Un archivo de notas ilegible ya no hace que Flamewake se caiga: se omite y las demás notas se cargan igual.
- Un mensaje que Flecten no aceptó vuelve al campo de Flamewake, y uno de más de 8000 caracteres no se envía y muestra el límite.
- El habla larga sin pausas ahora se parte al cabo de un minuto en Flamewake, en vez de crecer en memoria sin límite.
- Una comprobación tardía de una clave o un modelo ya reemplazados ya no cambia el estado del que usas ahora.
- Cuando falla el guardado de un ajuste como el micrófono, la página de Flamewake muestra el valor que de verdad se está usando.
- Un archivo de ajustes que no se puede leer se nombra junto con el motivo, y Flamewake no hace capturas de pantalla hasta que se pueda leer, en vez de usar los valores por defecto.
- Una petición al modelo que falla en Flamewake se envía una vez más en vez de terminar la tarea, salvo que ya hubiera empezado una acción o se hubiera rechazado la clave.
- Una pausa entre pasos de entrada se limita a 60 segundos, así que el modelo ya no puede dejar una tarea parada durante días.
- El habla reconocida tarde, después de que pulsaras Detener, ya no inicia una tarea, aunque ya hayas empezado a hablar otra vez.
- Cuando el reconocimiento de voz no da abasto, Flamewake cierra el micrófono tras un minuto de atraso y lo dice, en vez de acumular audio sin límite.
- En Hyprland, un escritorio que deja de responder ya no congela Flamewake ni su botón Detener: la petición se abandona a los 2 segundos.
- Un movimiento del puntero fuera de las coordenadas de la pantalla se rechaza, en vez de llevarlo al borde y hacer clic allí.
- En Windows, las ventanas de la barra de tareas sin título se pueden ver y elegir; aparecen como `untitled`.
- En macOS, Flamewake se niega a escribir cuando otra ventana de la misma app tiene el teclado, si la app indica qué ventana es.
- En Windows, tu ventana recupera el foco incluso cuando la entrada de Flamewake abrió un diálogo en el programa con el que estaba trabajando.
- Un clic por coordenadas de la captura se rechaza cuando la ventana se ha movido, cerrado o tapado desde entonces.
- En macOS, una captura de pantalla que el sistema nunca entrega se abandona a los 5 segundos en vez de dejar a Flamewake esperando.
- En Windows, un salto de línea partido entre dos trozos de la respuesta en streaming ya no pulsa `Enter` dos veces.
- La descarga de los modelos de voz se puede cancelar, una atascada se abandona al cabo de un minuto y un segundo clic ya no inicia otra.
- Teclear mientras se inserta el texto dictado ya no duplica su principio en macOS ni corta el resto en Linux.

#### VR

- La tarjeta de aprobación muestra el comando entero, y la tarjeta del plan muestra el plan, no solo su título.
- Un comando que se reportó como fallido ya no se ejecuta más tarde.
- Quitarte el visor o abrir el menú del sistema pausa la ronda.
- El ordenador ya no le habla a una habitación vacía después de que salgas de VR.
- El visor sigue intentando conectarse si el ordenador no respondió.
- Corregir una palabra ya no envía toda la petición una segunda vez.
- El texto que no se pudo enviar vuelve al teclado.
- Una escena que un modelo lento tarda más de 30 segundos en escribir ahora aparece, y desistir de ella cancela la petición en el ordenador.
- Cuando el ordenador no recibe tu respuesta a una tarjeta, la tarjeta vuelve y puedes responder otra vez.
- Un detector de voz que no logra arrancar ya no impide que el visor se conecte al ordenador.
- Una frase reconocida después de que cambiaras de chat ya no se envía al chat nuevo: se pone en el teclado.
- La campana ya no muestra el trabajo como detenido cuando la parada ha fallado, sino que lo dice.
- El contador de sentadillas ya no se congela tras un salto brusco de la altura de la cabeza.
- Si no hay ningún proyecto abierto en el ordenador, el visor te pide que abras uno en vez de conectar para siempre.
- Si la detección de voz no carga, el visor deja de escuchar y lo dice una vez en lugar de repetir el error.
- No poder abrir otro proyecto desde el menú ya no cierra la conexión que tenías.

#### Instalación y actualizaciones

- Un registro dañado de la migración de chats ya no deja un proyecto cerrado: `Reparar y continuar` lo aparta y los chats se quedan en su sitio. ([#25](https://github.com/AnnenkovLabs/flecten/issues/25))
- Una actualización pregunta antes de cortar chats, comandos, terminales o archivos sin guardar.
- En Linux, el archivo ahora se llama siempre `Flecten-linux-x86_64.AppImage`, así que los accesos directos sobreviven a las actualizaciones: crea el tuyo una vez más después de esta.
- El AppImage arranca sin `libfuse2`, y las próximas actualizaciones descargan solo lo que cambió.
- Una actualización ya no borra el AppImage cuando el disco está lleno.
- Tras una actualización, el servicio en segundo plano vuelve a arrancar en Windows y se reemplaza en macOS.
- Abrir un enlace a un chat de otro proyecto ya no hace que la app se caiga al arrancar, y los enlaces `flecten://` funcionan con un AppImage.
- El proxy del sistema en Windows y macOS se usa solo.
- Una actualización del servidor espera hasta una hora a los agentes que estén trabajando, y una interrumpida se revierte.
- En Linux, cuando borras el AppImage, el servicio en segundo plano quita su arranque automático y se cierra en vez de seguir en marcha.
- En macOS, cuando una actualización falla porque Flecten se ejecuta desde una imagen de disco, el mensaje ahora te dice que lo arrastres a Aplicaciones.
- Un servicio en segundo plano inactivo de una versión incompatible ahora lo reinicia la propia app, en vez de dar un error que nombra un comando que quizá no tengas.

</details>

[Todos los cambios desde 0.3.0](https://github.com/AnnenkovLabs/flecten/compare/v0.3.0...v0.3.1)

Léelo en: [English](https://github.com/AnnenkovLabs/flecten/blob/main/CHANGELOG.md) · [Русский](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/ru.md) · [Українська](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/uk.md) · [Português (Brasil)](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/pt-BR.md) · [日本語](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/ja.md) · [简体中文](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/zh-Hans.md)
