<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/hero-en-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../assets/readme/hero-en-light.svg">
  <img src="../assets/readme/hero-en-dark.svg" alt="Flecten: El harness de escritorio para programar al ritmo al que piensas. Banner vectorial con el isotipo Prism F y soporte para tema claro y oscuro." width="840">
</picture>

<p>
  <a href="../../CHANGELOG.md"><img src="https://img.shields.io/badge/versi%C3%B3n-0.2.4%20Beta-b7a1e8?style=flat-square" alt="Versión: 0.2.4 Beta"></a>
  <a href="../../LICENSE"><img src="https://img.shields.io/badge/licencia-AGPL--3.0-7c65b8?style=flat-square" alt="Licencia: AGPL-3.0"></a>
  <img src="https://img.shields.io/badge/plataformas-Win%20%C2%B7%20Linux%20%C2%B7%20macOS-242428?style=flat-square" alt="Plataformas: Windows, Linux, macOS">
  <a href="../../README.md"><img src="https://img.shields.io/badge/lang-English-a6c19f?style=flat-square" alt="Read in English"></a>
</p>

<p>
  <a href="../../README.md">English</a> · <a href="README.ru.md">Русский</a> · <a href="README.uk.md">Українська</a> · <strong>Español</strong> · <a href="README.pt-BR.md">Português (Brasil)</a> · <a href="README.ja.md">日本語</a> · <a href="README.zh-Hans.md">简体中文</a>
</p>

<p><strong>Mientras Talker habla contigo, Worker trabaja para ti.</strong><br>
Conversa con tu agente de código a velocidad humana mientras edita, verifica y entrega cambios en segundo plano: UI interactiva dentro de las respuestas, un clon 3D con criterio propio que defiende tu gusto y búsqueda de código que acierta la función exacta en el primer turno.</p>

<br>

<img src="../assets/desktop.png" alt="Captura del espacio de trabajo de escritorio de Flecten: selector superior Agent/IDE, barra lateral izquierda con Twin, Dictionary, Modules y el proyecto atlas, tarea de auditoría del checkout, barra de aprobación de Twin ('Twin accepted the result: Clean, direct, no fluff.', Corrections 0/4), tarjeta HTML interactiva dentro de la respuesta con 4 métricas (2 Blockers, 2 files Scope, -62% Steps, 12/12 Tests), tabla ordenable con enlaces a Cart.tsx y api.ts:11 y botones de acción bidireccionales (Apply both, GuestFlow only, Open in IDE) sobre el cuadro de chat." width="880">

<br><br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/glance-en-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../assets/readme/glance-en-light.svg">
  <img src="../assets/readme/glance-en-dark.svg" alt="Infografía de Flecten de un vistazo: 5 métricas clave (respuesta de Talker en menos de 1 s, búsqueda AST + BM25 en 25-40 ms, 3.52x menos tokens frescos, 10 herramientas importadas en Twin, 0 recuerdos inventados) y 4 pilares de capacidades (Diálogo y UI, Velocidad y búsqueda, Criterio y memoria, Flujo y seguridad)." width="840">
</picture>

</div>

<details>
<summary>Resumen en texto del banner principal, captura de escritorio y métricas clave (versión accesible)</summary>

- **Banner principal:** `Flecten` - *El harness de escritorio para programar al ritmo al que piensas.*
- **Captura del espacio de trabajo (`docs/assets/desktop.png`):** Interfaz nativa oscura con selector superior `Agent | IDE`, barra lateral (`New task`, `Search tasks`, `Twin`, `Dictionary`, `Modules`, proyecto `atlas`) y pestañas de tarea (`Conversation`, `Changes`, `History`, `Terminal`, `Worker activity 2`, `Side by side`). Debajo del encabezado, el personaje 3D peludo de Twin confirma `Twin accepted the result: Clean, direct, no fluff.` (`Corrections: 0 / 4`). Dentro de la respuesta, una tarjeta HTML interactiva muestra 4 indicadores (`2 Blockers`, `2 files Scope`, `-62% Steps`, `12 / 12 Tests`), una tabla ordenable (`Cart.tsx` / `Signup gate` / `High` y `api.ts:11` / `Retry key` / `High`) y botones interactivos (`Apply both`, `GuestFlow only`, `Open in IDE`) etiquetados `Next step (clicks go straight to the model)`.
- **Métricas de un vistazo (`docs/assets/readme/glance-en-dark.svg`):**
  - `< 1 s` respuesta de Talker | `25-40 ms` búsqueda AST + BM25 | `3.52x` menos tokens frescos | `10 herramientas` importadas en Twin | `0` recuerdos inventados
  - **Diálogo y UI:** Respuestas HTML interactivas, Talker instantáneo, Ramas de chat, IDE integrado
  - **Velocidad y búsqueda:** Worker en segundo plano, Búsqueda AST + BM25, Lecturas inteligentes, Terminal limpia
  - **Criterio y memoria:** Clon 3D Twin (10 herramientas), Memoria respaldada por citas, Diccionario de jerga con 114 términos
  - **Flujo y seguridad:** Proveedores en 10 segundos, Deshacer archivos y comandos, Módulos en caliente, Reintentos autorreparables

</details>

| | | |
| :--- | :--- | :--- |
| **[Respuestas HTML interactivas](#respuestas-html-interactivas)**<br>No te limites a leer respuestas: haz clic en ellas. Tablas ordenables, pestañas y botones envían tus elecciones directo al agente. | **[Talker y Worker](#talker-y-worker)**<br>Mientras Talker habla contigo, Worker trabaja para ti. El chat responde en menos de un segundo mientras ediciones y pruebas corren en paralelo. | **[Twin (clon digital 3D)](#twin)**<br>Tu criterio en piloto automático. Aprende tus estándares de 10 herramientas de IA y frena código flojo con tu propia voz. |
| **[Búsqueda de precisión y velocidad](#búsqueda-de-precisión-y-velocidad)**<br>Encuentra la función exacta en el primer turno, no en el quinto. Búsqueda AST + BM25, lecturas por función y ~90% de caché reutilizada. | **[Pensado para el flujo diario](#pensado-para-el-flujo-diario)**<br>Todo a un clic y todo reversible. Proveedores en 10 segundos, ramas tipo ChatGPT clásico, rollback **incluso de comandos de terminal** e IDE integrado. | **[Bajo el capó](#bajo-el-capó)**<br>Extiéndelo en vivo y no te repitas jamás. Módulos en caliente, memoria de proyecto con tus reglas y lecciones sin inventos, diccionario de jerga de 114 términos. |

<br>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/strip-html-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/strip-html-en-light.svg">
    <img src="../assets/readme/strip-html-en-dark.svg" alt="Banner de sección: HTML interactivo - haces clic dentro de la respuesta y el agente actúa" width="840">
  </picture>
</p>

## Respuestas HTML interactivas

> **No leas muros de Markdown. Haz clic dentro de la respuesta y el agente actúa.**

La mayoría de los harnesses te sueltan una pared de Markdown y te dejan copiando rutas a mano o escribiendo `"sí, haz la opción 2"`. En Flecten, el modelo renderiza auténticas **miniapps interactivas** dentro de la propia respuesta: tablas con ordenación y filtros, pestañas comparativas, deslizadores, casillas, diagramas y botones de acción conectados a tu proyecto.

Y no es simple adorno de solo lectura. Es un **bucle bidireccional real entre tú y el modelo**:

- **Haz clic en el informe y mueve la sesión:** Marca los arreglos que quieres aplicar, cambia un interruptor o pulsa un botón dentro de la tarjeta. Tus decisiones reales vuelven directo al agente para que ejecute justo el camino elegido sin volver a explicarlo.
- **Cuatro ritmos inteligentes de entrega:** Las tarjetas pueden esperar en silencio hasta tu próximo mensaje, dispararse al instante al pulsar un botón, activarse tras tus primeros clics o darte una breve cuenta atrás antes de seguir.
- **Solo clics humanos reales:** Cada acción se valida en la frontera del navegador como un gesto genuino del usuario. Ningún script dentro del informe puede falsificar clics ni suplantar tu aprobación.
- **Salta directo al código:** Los enlaces a archivos y líneas dentro de cualquier tabla abren ese punto exacto en el IDE integrado de Flecten o te llevan directo al panel correcto de Ajustes.
- **Sandbox offline de confianza cero:** Cada tarjeta interactiva corre aislada por completo: sin red, sin acceso a la ventana padre y sin acceso al disco. La vista previa empieza a llegar en streaming mientras el modelo aún escribe y consume `-65%` menos tokens de salida que los paneles inflados.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/flow-html-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/flow-html-en-light.svg">
    <img src="../assets/readme/flow-html-en-dark.svg" alt="Diagrama de 4 pasos del bucle HTML interactivo bidireccional: 1. RENDER tarjeta offline HTML/CSS/JS con tablas, pestañas, gráficos y enlaces exactos a líneas; 2. TU CLIC solo gestos reales (botones, selecciones, interruptores, p. ej. 'Apply both fixes', clics por script bloqueados); 3. 4 MODOS DE ENTREGA (siguiente mensaje, botón enviar, primeros clics, tras temporizador); 4. EL MODELO ACTÚA, despierta con tu elección, aplica el cambio o pasa al siguiente paso, verificado y listo." width="840">
  </picture>
</p>

<details>
<summary>Versión en texto del diagrama: Bucle bidireccional de HTML interactivo</summary>

```text
[1 · RENDER]                [2 · TU CLIC]                 [3 · 4 MODOS DE ENTREGA]     [4 · EL MODELO ACTÚA]
Tarjeta HTML offline  --->  Solo gestos reales      --->  - Siguiente mensaje    --->  Despierta con tu elección
Tablas, pestañas,           Botones, opciones, toggles    - Botón de envío             Aplica el cambio o abre
gráficos y enlaces          (clics por script bloqueados) - Primeros clics             el siguiente paso
HTML · CSS · JS             CTA: [Apply both fixes]       - Tras temporizador          Estado: Verificado y listo
```

</details>

---

## Talker y Worker

> **Mientras Talker habla contigo, Worker trabaja para ti.**

En un harness de bucle único, una pregunta rápida queda atrapada detrás de un refactor de diez minutos. O esperas a que terminen todas las llamadas a herramientas rezando para que el modelo recuerde lo que pediste arriba, o pulsas Stop y tiras a la basura la mitad del trabajo.

Flecten divide el trabajo en dos, como un tech lead y un ingeniero enfocado:

- **Talker se queda contigo (`< 1 s`):** Convierte tu petición normal en una asignación concreta y sin ambigüedades con el contexto exacto, responde preguntas al instante y renderiza avances limpios y resúmenes HTML interactivos sin bloquear nunca el cuadro de entrada.
- **Worker ejecuta en segundo plano:** Lee archivos, escribe parches, lanza subagentes en paralelo, corre pruebas y envía tarjetas de actividad en vivo hacia arriba mientras Talker sigue libre para ti.
- **Corrige el rumbo en vuelo sin reiniciar:** Si cambias de idea a mitad de camino y escribes un ajuste rápido, Talker lo traduce en una corrección quirúrgica para el Worker en marcha sin tumbar la sesión ni romper la caché de prompts.
- **Compactación de fases sin trampas:** Al cerrar hitos naturales, Worker comprime largas trazas de herramientas en resúmenes nítidos anclados a comprobaciones reales. El trabajo abierto jamás puede marcarse como terminado en silencio sin pruebas.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/flow-talker-worker-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/flow-talker-worker-en-light.svg">
    <img src="../assets/readme/flow-talker-worker-en-dark.svg" alt="Diagrama de arquitectura paralela en dos carriles: carril superior TÚ + TALKER (menos de 1 s, chat limpio) va de tu petición directa al brief preciso con cita exacta, ajuste al vuelo sin parar y respuesta HTML interactiva; carril inferior WORKER EN SEGUNDO PLANO (paralelo, nunca congela el chat) lee y edita en paralelo, sube tarjetas de actividad en vivo, se adapta sobre la marcha y compacta fases con verificaciones." width="840">
  </picture>
</p>

<details>
<summary>Versión en texto del diagrama: Flujo paralelo de Talker y Worker</summary>

```text
CARRIL 1 · TÚ + TALKER (< 1 s · chat limpio)
  Tu petición directa     --->  Brief preciso + cita exacta  --->  Ajuste al vuelo, cero stop  --->  Respuesta HTML interactiva
                                         |                                    |                                 ^
                                         v                                    v                                 |
CARRIL 2 · WORKER EN SEGUNDO PLANO (paralelo · nunca congela el chat)
  Lee y edita en paralelo --->  Tarjetas en vivo hacia arriba ---> Se adapta sobre la marcha   --->  Compacta fase + pruebas
```

</details>

---

## Twin

> **No tienes que vigilar al agente como un halcón. Twin frena el mal trabajo con tu propia voz, y el modelo cree que salió directamente de ti.**

<img src="../assets/readme/twin-furious.png" align="right" width="175" alt="Render 3D de Twin en modo furioso: pequeña mascota redonda lila y peluda con el ceño fruncido, ojos oscuros brillantes, mejillas sonrojadas y gesto enfadado">

**La memoria guarda hechos objetivos del proyecto. Twin captura tu gusto subjetivo, tus reacciones instintivas y el instante exacto en el que pierdes la paciencia.** No puedes escribir en una especificación fría "este diseño se siente apretado y huele a basura generada por IA", "deja de darme sermones con descargos de responsabilidad" o "no conviertas un retoque de dos líneas en un museo de arquitectura". Twin aprende esos instintos a partir de **10 herramientas de programación con IA** en tu equipo: Claude Code, Codex, Cursor, OpenCode, Oh-My-Pi, Gemini CLI, Kilo Code, DeepSeek CLI, Command Code y el propio Flecten.

Flecten analiza localmente hasta **50.000 mensajes deduplicados** y destila hasta **200 reglas vivas** con citas literales y un nivel de intensidad emocional (`like`, `delight` o `anger` sin filtros). Tú decides qué entra y activas o apagas Twin por proyecto. Mientras el agente trabaja, Twin observa en silencio sin frenar un solo paso. Y cuando salta una alarma de criterio, **irrumpe directo en el chat con tu propia voz** dentro de una burbuja 3D peluda que pulsa. Lo mejor: **el modelo no tiene ni idea de que lo escribió Twin.** Para el agente, el usuario real acaba de pisar el freno en persona, así que suelta el piloto automático de golpe y lo corrige bien.

<br clear="all">

<p align="center">
  <img src="../assets/readme/twin-quote-en.png" alt="Burbuja de chat 3D lila y peluda con la etiqueta 'Twin · the agent thinks this came straight from you' y una cita directa rechazando un diseño genérico hecho por IA con botones apelotonados y texto de relleno." width="680">
</p>

<br>

<p align="center">
  <img src="../assets/twin-bargein.png" alt="Captura de un hilo real de Flecten para la tarea 'Refactor checkout into a one-screen guest flow - no login wall.': tras 1.1 s (6 acciones, 1 archivo +0 -1), Your Twin interrumpe dentro de una burbuja 3D lila peluda exigiendo eliminar un popup de registro colado y el paso de contraseña en GuestFlow.tsx y ejecutar bun test; la barra superior confirma que Twin aprobó el resultado corregido ('Clean, direct, zero login walls.')." width="860">
</p>

<br>

<p align="center">
  <img src="../assets/twin.png" alt="Captura de la pantalla de control de Twin en Flecten: interruptor 'Twin is on', pestañas Sources y Your character, tarjeta izquierda con Twin 3D lila sonriente ('Ready to work with you', 'Your standards, applied automatically', etiquetas Anger, Like, Delight) y panel derecho con historiales locales detectados (DeepSeek Harness 12, OpenCode, Hermes Agent, Command Code 22, Flecten 2), modelo de entrenamiento (Claude Opus 4.7), nivel de razonamiento y botones Train Twin y Scan sources." width="860">
</p>

<details>
<summary>Transcripción de las capturas de Twin e interrupción en vivo</summary>

- **Cita en burbuja 3D peluda (`docs/assets/readme/twin-quote-en.png`):**
  > **Twin · el agente cree que esto salió directo de ti:**
  > "Wait, did you even look at this?! It looks like generic AI slop: buttons crammed together, zero breathing room, and filler copy everywhere. Tear this plastic mess down and make it actually feel sharp!"
- **Interrupción en vivo en una tarea (`docs/assets/twin-bargein.png`):**
  - **Tarea:** `Refactor checkout into a one-screen guest flow - no login wall.`
  - **Paso de Worker:** `Worked 1.1 sec · 6 actions · 1 file +0 -1`
  - **Tu Twin (en burbuja 3D lila peluda):** frena al agente por haber colado un modal de registro y campo de contraseña frente al botón Pay en `GuestFlow.tsx`, exige dejar el checkout de invitado en una sola pantalla (email, tarjeta y Pay) y correr `bun test`.
  - **Barra de resultado:** `Twin accepted the result: Clean, direct, zero login walls.` (`Corrections: 0 / 4`)
- **Pantalla de configuración de Twin (`docs/assets/twin.png`):** Muestra la tarjeta del personaje 3D lila sonriente (`Your standards, applied automatically`, etiquetas `Anger`, `Like`, `Delight`), el interruptor `Twin is on` por proyecto, fuentes locales detectadas (`DeepSeek Harness`, `OpenCode`, `Hermes Agent`, `Command Code`, `Flecten`), selectores de `Training model` y `Reasoning level`, botones `Train Twin` y `Scan sources`, además del aviso desplegable `What is sent to the model?`.

</details>

<br>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/strip-search-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/strip-search-en-light.svg">
    <img src="../assets/readme/strip-search-en-dark.svg" alt="Banner de sección: Búsqueda de precisión y velocidad - acierta la función exacta en el primer turno" width="840">
  </picture>
</p>

## Búsqueda de precisión y velocidad

> **Una búsqueda que entrega al agente la función exacta en el turno uno, en vez de quemar cinco turnos leyendo tests y changelogs.**

Los agentes corrientes queman los primeros cinco turnos dando tumbos por tests, changelogs y nombres parecidos antes de tocar la función de verdad. Flecten trata la búsqueda y el contexto como código de sistemas sensible a la latencia para que el agente caiga en el bloque exacto al primer turno y mantenga caliente la caché de prompts.

- **Divide nombres compuestos por significado:** Busca con camelCase, guiones bajos, guiones o abreviaturas. El buscador descompone los identificadores en piezas semánticas y resuelve símbolos exactos, consultas de varias palabras y grep literal veloz de forma automática.
- **Sube las definiciones reales por encima del ruido:** Las declaraciones (funciones, clases, hooks, tipos) flotan arriba del todo mientras suites de tests, fixtures, artefactos de build, lockfiles y documentación vieja se quedan abajo.
- **Muestra el cuerpo de las funciones clave dentro de la propia búsqueda:** En las tres mejores coincidencias, Flecten expande la función completa directamente en el resultado. Casi siempre el agente evita una lectura extra y edita en el turno uno (`25-40 ms` de búsqueda, cero idas y vueltas de más).
- **Lecturas conscientes de funciones y memoria compartida de lecturas:** Abrir un archivo encaja con los límites reales de la función en lugar de cortar la lógica por la mitad. Entre subagentes paralelos y workers en segundo plano, un registro compartido de estado devuelve avisos compactos (`304 unchanged` si nada cambió, o solo el delta desde la última lectura) en vez de gastar tokens releyendo código idéntico.
- **Salida de terminal limpia y caché de prompt caliente:** Spinners, basura ANSI y barras de progreso repetitivas se recortan antes de llegar al modelo, mientras el estado dinámico vive tras una frontera solo de anexado para que `~90%` de cada prompt permanezca en caché.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/flow-search-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/flow-search-en-light.svg">
    <img src="../assets/readme/flow-search-en-dark.svg" alt="Comparativa visual de búsqueda: la BÚSQUEDA COMÚN devuelve 184 resultados ruidosos entre tests/checkout.spec.ts, tests/e2e/flow.spec.ts, docs/CHANGELOG.md y fixtures/cart.json (4-6 turnos perdidos), mientras FLECTEN AST + BM25 termina en 25-40 ms dividiendo nombres compuestos, elevando definiciones reales sobre tests y docs y mostrando los cuerpos de las funciones clave para editar desde el turno 1." width="840">
  </picture>
</p>

<details>
<summary>Versión en texto del diagrama: Búsqueda común frente a Flecten AST + BM25</summary>

```text
BÚSQUEDA COMÚN (184 resultados ruidosos)        FLECTEN AST + BM25 (25-40 ms)
  tests/checkout.spec.ts  (coincidencia test)     1. Divide nombres compuestos por significado
  tests/e2e/flow.spec.ts  (línea mock)            2. Sube definiciones reales sobre tests y docs
  docs/CHANGELOG.md       (nota de versión)       3. Muestra los cuerpos clave en la propia búsqueda
  fixtures/cart.json      (datos de prueba)
-> 4-6 turnos perdidos filtrando ruido          -> Función exacta en el #1 -> edición en el turno 1
```

</details>

### Qué te da esto en sesiones reales

| Métrica | Antes (Harness típico) | Después (Flecten) | Mejora |
| :--- | :--- | :--- | :--- |
| **Tokens frescos sin caché** | Volcados repetidos de archivos y prefijos fríos | Lecturas compartidas + frontera append-only | **`3.52x` menos tokens** |
| **Velocidad en ediciones multiarchivo** | Un archivo por turno y esperas secuenciales | Lotes paralelos + resultados de búsqueda inline | **Hasta `4.33x` más rápido** *(sesión real · v0.1.5)* |
| **Tiempo para localizar código** | 4-6 turnos explorando tests y docs | Ranking estructural AST + BM25 + top-3 cuerpos | **`25-40 ms` · acierto en turno 1** |
| **Tasa de acierto de caché** | Inserciones dinámicas rompen el prefijo cada turno | Sistema estable + diccionario + frontera dinámica | **`~90%` entrada en caché** *(teórico / medido)* |
| **Peso de informes interactivos** | Muros de estado largos en varios turnos | Etiquetas semánticas compactas hidratadas en sandbox | **`-65%` tokens de resumen** |

<br>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/strip-workspace-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/strip-workspace-en-light.svg">
    <img src="../assets/readme/strip-workspace-en-dark.svg" alt="Banner de sección: Flujo diario - proveedores, ramas de chat, IDE integrado" width="840">
  </picture>
</p>

## Pensado para el flujo diario

### Cualquier proveedor conectado en 10 segundos

> **Elige proveedor, pega la clave y ponte a programar. Cero arqueología de configuraciones.**

Olvídate de editar archivos de configuración frágiles a mano. Elige un servicio del catálogo integrado en vivo con decenas de proveedores, capacidades y precios automáticos, conecta servidores locales (Ollama, LM Studio, vLLM, LocalAI) detectados solos en tu máquina o pega cualquier endpoint propio. ¿Trabajas detrás de un gateway corporativo que bloquea el listado de modelos? Desactiva el descubrimiento automático y agrega el modelo en dos clics.

<p align="center">
  <img src="../assets/providers.png" alt="Captura del diálogo Add provider de Flecten: pestañas From catalog y Custom server, búsqueda en vivo y entradas del catálogo (302.AI con 127 modelos, 50X con 1 modelo, Abacus con 108 modelos, AbliteratedLLM con 15 modelos, above.dev con 10 modelos, Adaption con 7 modelos) con URLs, insignias OpenAI Chat, variables de entorno de API key y botones de añadir en un clic." width="840">
</p>

---

### Ramas de conversación como en el ChatGPT clásico

> **Prueba dos ideas en paralelo sin tirar ninguna a la basura.**

**¿Quieres rehacer una instrucción o comparar dos enfoques cara a cara?** Edita cualquier mensaje anterior igual que en el ChatGPT clásico y abre una rama alternativa limpia. Cambia libremente entre versiones con `< 1 / 2 >` en cualquier momento sin perder ejecuciones previas ni siquiera el borrador sin enviar que tengas en el cuadro de texto.

<p align="center">
  <img src="../assets/branching.png" alt="Captura de ramificación de diálogo en Flecten: tarea 'Use Redis sessions for cart caching.' con el mensaje editado en la rama 2/2 ('Keep cart state stateless in signed cookies instead - no Redis dependency.') y el agente respondiendo en 164 ms tras cambiar a cookies firmadas sin estado y dejar /undo listo." width="800">
</p>

---

### Deshaz archivos E INCLUSO comandos de terminal

<img src="../assets/readme/twin-pleading.png" align="right" width="125" alt="Render 3D de Twin en modo suplicante: la mascota redonda lila y peluda con ojos llorosos y una lágrima, ilustrando el instante previo a deshacer un mal comando">

**La mayoría de los agentes de código solo pueden deshacer cambios hechos por su propia herramienta de edición. En cuanto un comando de terminal instala paquetes, corre un generador, reformatea veinte archivos o mueve carpetas, te toca limpiar el desastre a mano.** Flecten rastrea los cambios del workspace tanto en **ediciones de archivos COMO en comandos de shell**, de forma totalmente independiente de Git.

Instantáneas en la sombra capturan qué tocó realmente cada comando en disco sin commits de Git ni malabares con ramas sucias: ejecuta `/undo` o `/redo` y rebobina el paso entero con limpieza, apoyado en una caché caliente de instantáneas para que volver atrás se sienta instantáneo.

<br clear="all">

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/flow-timemachine-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/flow-timemachine-en-light.svg">
    <img src="../assets/readme/flow-timemachine-en-dark.svg" alt="Diagrama de máquina del tiempo en dos paneles: panel izquierdo RAMAS DE DIÁLOGO (como en ChatGPT clásico) con v1 'Use Redis cart' y v2 'Stateless cookie cart' usando el selector 2/2 sin perder borradores; panel derecho DESHACER ARCHIVOS + COMANDOS (sin Git) con Edit file, Run bash cmd y Patch 3 files rebobinados por /undo con caché caliente de instantáneas." width="840">
  </picture>
</p>

<details>
<summary>Versión en texto del diagrama: Ramas de diálogo y deshacer archivos + comandos</summary>

```text
RAMAS DE DIÁLOGO (como ChatGPT clásico)         DESHACER ARCHIVOS + COMANDOS (sin Git)
  v1 · Use Redis cart                             [Edit file] -> [Run bash cmd] -> [Patch 3 files]
  v2 · Stateless cookie cart  < 2 / 2 >           /undo revierte archivos Y efectos de shell
  Cambia de rama cuando quieras; borrador a salvo Caché caliente restaura el estado al instante
```

</details>

---

### IDE completo integrado a un clic

> **Un clic del chat al código, los diffs y la terminal, sin saltar entre ventanas.**

Nada de hacer Alt+Tab todo el día solo para retocar tres líneas o revisar un diff. Pulsa **IDE** arriba en el centro (o cualquier enlace dentro de una respuesta HTML interactiva) para abrir un entorno ágil con explorador de archivos, editor con resaltado, diffs divididos en línea para cada cambio del agente, comentarios por línea, terminales vivas y la conversación acoplada a la derecha.

<p align="center">
  <img src="../assets/ide.png" alt="Captura del IDE integrado de Flecten: diseño de 3 paneles con selector superior Agent/IDE, explorador izquierdo con atlas/src/checkout/api.ts y GuestFlow.tsx, editor central TypeScript JSX con resaltado y Ctrl+P en línea 17 col 10, y panel derecho del agente mostrando la tarjeta HTML interactiva de auditoría del checkout sobre el cuadro de chat." width="860">
</p>

<br>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/strip-deep-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/strip-deep-en-light.svg">
    <img src="../assets/readme/strip-deep-en-dark.svg" alt="Banner de sección: Bajo el capó - módulos en caliente, memoria verificada, diccionario de jerga" width="840">
  </picture>
</p>

## Bajo el capó

### Módulos en caliente que incluso rediseñan la UI

> **Conecta nuevas herramientas, hooks o una interfaz propia completa sin reiniciar la app.**

¿Necesitas herramientas propias, hooks del ciclo de vida, pasadas automáticas de revisión o incluso automatización de escritorio (`Computer Use` con capturas de pantalla, ratón y teclado)? Deja un módulo en Flecten, actívalo en tiempo de ejecución sin reiniciar la app y mantén intacta tu caché de prompts. Los módulos pueden incluso montar una **interfaz de usuario personalizada completa**, para que equipos o creadores adapten y extiendan Flecten sin mantener un fork.

---

### Memoria honesta verificada con citas (cero inventos)

> **Corrige al agente una vez y los futuros chats del proyecto recordarán de verdad la lección, sin bots en segundo plano inventando reglas.**

La mayoría de los sistemas de "memoria IA" corren un resumidor ruidoso en segundo plano tras cada chat que acaba derivando en reglas alucinadas y contradiciendo lo que pediste la semana pasada. Flecten toma el camino de ingeniería opuesto:

- **Cero bots de memoria en segundo plano:** Solo el agente principal guarda recuerdos, únicamente cuando tú lo pides o expresas una preferencia duradera. No se adivina nada de comentarios casuales.
- **Citas literales verificadas byte a byte:** Cada hecho guardado debe coincidir con una cita real que escribiste en esta sesión o en una anterior. Si el modelo no puede respaldar un recuerdo con tus palabras exactas, el almacén lo rechaza en el acto.
- **Reemplazo limpio en lugar de acumulación de reglas rotas:** Si cambias de base de datos, framework de tests o estilo de formato, la nueva regla reemplaza a la anterior en conflicto en vez de apilar instrucciones contradictorias para siempre.
- **A prueba de secretos y transparente:** Claves API, tokens y credenciales se detectan y bloquean antes de guardarse. Cada regla queda legible, buscable y editable directamente en Ajustes cuando quieras ajustarla o borrarla.

---

### Diccionario de jerga y teclado cambiado con 0 ms de latencia

> **Escribe rápido, usa jerga, olvídate del idioma del teclado. Flecten lo arregla en 0 ms antes de gastar un solo token.**

Todos los devs escribimos atajos como `fix auth flow`, `make it pop`, o se nos olvida cambiar la distribución del teclado y mandamos `ghbdtn` o `rfr ltkf?`. Flecten trae un **diccionario integrado de ingeniería con 114 términos** de jerga en inglés, ruso y ucraniano, más reparación instantánea de distribución de teclado (`EN <-> RU/UK`) en **0 ms**, antes de que ningún token llegue a la API. Tu equipo puede sumar acrónimos del proyecto y jerga interna justo al lado para que el modelo te entienda al pie de la letra a la primera sin quemar turnos aclarando.

---

## Todo lo que ya te gusta en otros harnesses (sí, también está aquí)

Sin ensayos de ventas para lo básico. Directo al grano:

| | | | |
| :--- | :--- | :--- | :--- |
| **MCP** (`stdio`, `HTTP`, `OAuth`) | **Skills** | **Hooks de ciclo de vida** | **Subagentes en paralelo** |
| **Modos de acceso y reglas de permisos** | **Sandbox del SO** (`bwrap` / `Seatbelt` / Win) | **Símbolos y diagnósticos LSP** | **Diffs de Git y contexto de PR** |
| **Imágenes y visión** | **Entrada de voz** (Whisper / Groq) | **Traducción en segundo plano** | **Computer Use** |
| **Tareas en segundo plano y terminal** | **Búsqueda y lectura web** | **Comandos slash propios** | **Menciones `@file` inline** |
| **Niveles de esfuerzo de razonamiento** | **Presupuestos en tokens y USD** | **Búsqueda y exportación de sesiones** | **Cola de mensajes y ajuste al vuelo** |
| **Selector multiproyecto** | **Marketplace de módulos** | **7 idiomas de interfaz** | **Actualizaciones delta firmadas** |

---

## Manejo de errores autorreparable

> **Cuando una API falla, Flecten se recupera en silencio en vez de tirar tu tarea a mitad de camino.**

Los proveedores se cuelgan, cortan streams en mitad de un JSON, rotan límites de tasa y chocan contra topes de salida. Flecten absorbe esos golpes en segundo plano:

- **Recuperación automática de streams:** Detecta respuestas vacías, argumentos truncados y cortes de solo razonamiento, reintentando con backoff limpio en vez de dejar la tarea rota a medias.
- **Failover adaptativo y enfriamientos:** Recorre modelos de respaldo ante caídas o límites de tasa, aislando en cuarentena los endpoints inestables y reiniciando los contadores de presupuesto solo en turnos sanos.
- **Ediciones autorreparables:** El emparejamiento difuso de líneas corrige pequeñas derivas de espacios o indentación automáticamente en vez de rebotar cada parche menor como fallo.
- **Ventana de contexto protegida:** Archivos enormes, volcados binarios y salidas gigantes de herramientas se acotan con limpieza en cada frontera para que un log descontrolado jamás desborde tu contexto.

---

## Inicio rápido

### Opción 1: Instalar la app de escritorio (recomendado)

Descarga el instalador para tu sistema operativo desde [GitHub Releases](https://github.com/AnnenkovLabs/flecten/releases):
- **Windows:** instalador `.exe`
- **Linux:** `.AppImage` o `.deb`
- **macOS:** `.dmg`

### Opción 2: Ejecutar o compilar desde el código fuente

Requiere **[Bun](https://bun.sh) 1.4.4+**:

```bash
git clone https://github.com/AnnenkovLabs/flecten.git
cd flecten
bun install
bun run app:dev
```

<details>
<summary>¿Actualizas desde Liquid Harness?</summary>

Los datos existentes en `~/.liquidharness`, `.liquidharness/` y `liquid.config.json` se detectan automáticamente y se migran de forma segura a `.flecten/` y `flecten.config.json` en el primer arranque.

</details>

---

## Documentación

| Guía | Tema |
| :--- | :--- |
| [Twin](../TWIN.md) | Clon 3D de tu gusto, importación desde 10 herramientas, vigilancia en segundo plano e interrupción |
| [Talker y Worker](../TALKER-WORKER.md) | División en dos agentes, ajuste en vivo, aceptación de fases |
| [Memoria](../MEMORY.md) | Memoria duradera verificada con citas y protección de secretos |
| [Diccionario](../DICTIONARY.md) | Jerga a latencia cero, glosario y reparación de teclado |
| [Módulos](../MODULES.md) | Plugins en caliente, herramientas propias y reemplazo de UI |
| [Computer Use](../COMPUTER-USE.md) | Módulo de automatización de pantalla, ratón y teclado |
| [Voz](../VOICE.md) | Dictado push-to-talk con Whisper local y Groq |
| [Protección de proveedores](../PROVIDER-PROTECTION.md) | Seguridad adaptativa y reglas de enfriamiento de endpoints |
| [Arquitectura](../ARCHITECTURE.md) | Fronteras del sistema, capas y modelo de seguridad |

<div align="center">

<br>

<img src="../assets/readme/twin-ready.png" width="54" alt="Render 3D de Twin sonriendo feliz, listo para ayudar">

Licenciado bajo **[AGPL-3.0](../../LICENSE)** · Hecho por [AnnenkovLabs](https://github.com/AnnenkovLabs/flecten) · [Changelog](../../CHANGELOG.md)

</div>
