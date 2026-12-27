# Flecten 0.3.1

27 de diciembre de 2026 · Beta

Esta versión es sobre todo de arreglos. Corregimos lo que reportaste aquí y en Telegram, después leímos los issue trackers de más de cien proyectos parecidos y contrastamos cada queja con Flecten. 525 también nos afectaban, y 512 ya están corregidas.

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
<summary>Más arreglos (175)</summary>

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

#### Seguridad

- Las contraseñas dentro de direcciones de bases de datos y más tipos de claves se enmascaran, y el texto normal después de `token` o `password` ya no se recorta.
- Los archivos `.env` y las claves que Git no rastrea ya no se envían al modelo de revisión.
- `web_fetch` rechaza más tipos de direcciones que llevan a tu red local.
- Las tres alertas abiertas de CodeQL en nuestro propio código están corregidas: cómo se crean las claves aleatorias, cómo se listan las interfaces de red y cómo se decodifican los nombres de los logos.

#### Sandbox y comandos

- `npm install`, `cargo build` con una dependencia nueva y otros gestores de paquetes funcionan en el sandbox: sus cachés eran de solo lectura.
- `nvidia-smi` y los programas que calculan en la tarjeta gráfica la ven.
- Las compilaciones grandes ya no mueren por un límite de 64 procesos: ahora son 512.
- `pkill` desde un agente ya no puede cerrar tus programas ni el propio Flecten, y `pkill -f` ya no mata su propio shell.
- Lo que imprima tu perfil de login ya no acaba en el resultado de cada comando.
- Se conserva la salida completa de una tarea en segundo plano, no solo el último megabyte.
- Los comandos encuentran `bash` en sistemas sin `/bin/bash`, y en macOS ven las herramientas instaladas en la carpeta personal.

#### Terminal

- `Ctrl+V` y `Ctrl+F` van a los programas a pantalla completa como `vim`; pegar y buscar siguen en `Ctrl+Shift+V` y `Ctrl+Shift+F`.
- Los emojis ya no desplazan la línea del cursor.
- Los enlaces creados por programas se abren, y un enlace partido en dos líneas se abre entero.
- La búsqueda encuentra texto partido por un salto de línea.
- `vim`, `tmux` y los programas por SSH pueden copiar a tu portapapeles.
- `Option` escribe caracteres especiales en macOS.
- Editar un mensaje ya no cierra los terminales del chat.

#### Deshacer e historial

- Deshacer recupera archivos grandes, archivos ocultos por `.gitignore` y archivos de repositorios anidados.
- Deshacer un comando no toca lo que otros cambiaron mientras tanto.
- `/undo` funciona después de subagentes, retrocede más si lo repites, y `/redo` recuerda dónde estaba tras recargar.
- Deshacer también restaura los permisos de archivo y elimina las carpetas vacías que creó un comando.
- Un enlace o una carpeta que estorbe ya no detiene un deshacer a medias.
- No se pueden revertir archivos mientras un agente trabaja en ellos, y al agente se le dice qué archivos se revirtieron.
- Lo que no se puede deshacer se nombra en vez de pasarlo en silencio.
- Las instantáneas de un proyecto ocupan hasta 2 GiB, no lo que les dé la gana.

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

#### Navegador del agente

- Un clic en un campo de archivo abre el diálogo de archivos habitual de tu ordenador, para archivos de hasta 50 MB.
- Una descarga ya no reemplaza un archivo con el mismo nombre, y la ventana muestra dónde se guardó.
- Tu propio sitio en `localhost` con un certificado autofirmado se abre en modo `devtools`.
- `Ctrl+C` y `Ctrl+X` en el navegador copian a tu portapapeles, y un texto muy largo se pega entero.
- La espera de un texto mira todas las coincidencias y dentro de los frames incrustados.
- Las conexiones WebSocket y el cuerpo completo de las peticiones largas están en el registro de red.
- Una página con un script sin fin detiene al agente cinco minutos como máximo, no más de media hora.
- Un inicio de sesión hecho con la bóveda bloqueada se guarda cuando la desbloqueas.

#### Búsqueda web

- Un captcha o una página de error ya no se toman por "no se encontró nada": se pregunta al siguiente servicio y ves por qué falló el primero.
- La búsqueda limitada a un sitio funciona con DuckDuckGo y los demás servicios que no tienen ese filtro.
- Las páginas se leen como es debido: se conservan celdas combinadas, listas anidadas, citas, código en tablas y pies de foto, y el texto oculto se deja fuera.
- Los sitios que ponen cookies durante una redirección se abren, y los archivos comprimidos ya no le llegan al modelo como basura.
- Un servicio de búsqueda que falló se consulta el último durante cinco minutos.

#### Revisión de código

- El cambio en revisión ya no puede dar instrucciones al revisor ni esconder su código mediante `.gitattributes`.
- Un archivo omitido o recortado deja la revisión incompleta, y solo cuentan como leídos los archivos que el revisor abrió de verdad.
- Un revisor que se queda sin presupuesto entrega lo que encontró, y uno que se cayó se arranca una vez más.
- El mismo defecto encontrado por varios modelos se muestra una sola vez.
- Un hallazgo que marcaste como `Intencional` no vuelve con otras palabras, y puedes quitar la marca.
- Las líneas y archivos borrados también se revisan.
- Las sugerencias se pueden detener mientras se están generando.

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

#### Memoria y Twin

- Un dato olvidado o caducado se puede guardar de nuevo, y uno olvidado ya no sigue vivo en el historial compactado.
- Apagar Twin lo detiene al instante.
- Twin aprende solo de tus propias palabras, no de texto pegado, otros agentes o notas de servicio.
- Un comentario puntual ya no se convierte en una regla permanente, y el historial antiguo ya no anula un hábito más reciente.
- El aprendizaje dice qué no pudo leer en vez de informar "listo".

#### Lines

- Los eventos, plazos, recordatorios y tareas sobreviven a un reinicio, y una línea se entera de que su tarea se cortó o no pudo arrancar.
- Una pregunta hecha en segundo plano ya no retiene todo lo que viene detrás.
- Cuando se pierde el acceso a GitHub, los ajustes muestran el motivo.
- Una revisión en GitHub se adjunta al commit que la línea leyó de verdad.
- Una línea con archivos dañados ya no detiene a las demás.
- Las notificaciones de aprobación llegan en tu idioma.

#### Teléfono, servidor y otros ordenadores

- Conectarse a un ordenador por SSH vuelve a funcionar en Windows: Flecten decía "ssh is not installed" aunque sí lo estaba. ([#32](https://github.com/AnnenkovLabs/flecten/issues/32))
- Un mensaje enviado desde el teléfono durante una reconexión se entrega.
- Cambiar un ajuste de acceso remoto que no tiene que ver ya no cambia la dirección del teléfono.
- `Enter` en una pantalla táctil empieza una línea nueva en vez de enviar el mensaje.
- Los archivos grandes y los de nombres largos en alfabetos no latinos se suben desde el teléfono.
- Las notificaciones desaparecen al abrir el chat, y los dispositivos que abandonaste hace tiempo ya no las reciben.
- Las conexiones funcionan detrás de un proxy HTTP y con un certificado raíz privado.
- Un túnel con nombre se muestra como activo solo cuando está conectado, y Tailscale se intenta de nuevo si no estaba listo.

#### Dictado

- La grabación se conserva cuando falla el reconocimiento, y puedes volver a intentarlo.
- El dictado continúa cuando el chat empieza a trabajar, y su texto vuelve al borrador correcto si cambias de chat.
- Los proveedores que no aceptan WebM funcionan.
- Si la tarjeta gráfica se cuelga, el reconocimiento pasa al procesador a los 90 segundos.
- Las primeras palabras tras el clic ya no se pierden, y un micrófono silenciado se indica como la causa.

#### Flamewake

- Tras una acción rechazada, el resto de esa respuesta no se ejecuta y las teclas pulsadas se sueltan.
- No se hace ninguna captura de pantalla cuando no se pueden reconocer las ventanas privadas.
- Una clave nueva incorrecta ya no reemplaza a la que funciona.
- El texto dictado que no se pudo insertar se muestra junto al cursor.
- El micrófono se cierra al bloquear la pantalla, y en Windows se detecta un micrófono perdido.
- En Windows, los atajos y los caracteres que necesitan `Shift` se escriben bien.
- En macOS, una línea con salto de línea de Windows ya no envía un mensaje dos veces.
- Rotar o sustituir un monitor en Hyprland ya no desplaza los clics.

#### VR

- La tarjeta de aprobación muestra el comando entero, y la tarjeta del plan muestra el plan, no solo su título.
- Un comando que se reportó como fallido ya no se ejecuta más tarde.
- Quitarte el visor o abrir el menú del sistema pausa la ronda.
- El ordenador ya no le habla a una habitación vacía después de que salgas de VR.
- El visor sigue intentando conectarse si el ordenador no respondió.
- Corregir una palabra ya no envía toda la petición una segunda vez.
- El texto que no se pudo enviar vuelve al teclado.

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

</details>

[Todos los cambios desde 0.3.0](https://github.com/AnnenkovLabs/flecten/compare/v0.3.0...v0.3.1)

Léelo en: [English](https://github.com/AnnenkovLabs/flecten/blob/main/CHANGELOG.md) · [Русский](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/ru.md) · [Українська](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/uk.md) · [Português (Brasil)](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/pt-BR.md) · [日本語](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/ja.md) · [简体中文](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/zh-Hans.md)
