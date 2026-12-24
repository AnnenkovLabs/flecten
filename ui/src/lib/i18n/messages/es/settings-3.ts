// Plain interface copy. Keep runtime values as numeric parts.
export default {
  "Speech recognition provider": "Proveedor de reconocimiento",
  "Audio is sent to the selected provider.":
    "Requiere un endpoint /audio/transcriptions compatible con OpenAI.",
  "Current provider": "Proveedor actual",
  "Speech recognition model": "Modelo de reconocimiento",
  "Speech language": "Idioma de voz",
  "On this computer": "En este equipo",
  "{0}: from your system and keyboard layouts": [
    0,
    ": según el sistema y las distribuciones de teclado",
  ],
  "Flecten will check this computer and recommend a model. The recognition engine takes about 23 MB.":
    "Flecten revisará este equipo y recomendará un modelo. El motor de reconocimiento ocupa unos 23 MB.",
  "Pick a model": "Elegir un modelo",
  "Recommended model": "Recomendado",
  "{0}% errors in your languages": [0, "% de errores en tus idiomas"],
  "Errors: share of wrong words on the public FLEURS recordings.":
    "Errores: porcentaje de palabras incorrectas en las grabaciones públicas FLEURS.",
  "Doesn't know: {0}": ["No reconoce: ", 0],
  "Slow on this computer": "Lento en este equipo",
  "Not enough memory": "No hay memoria suficiente",
  Download: "Descargar",
  "Download {0}": ["Descargar ", 0],
  Downloaded: "Descargado",
  "Download paused. It continues from the same place.":
    "Descarga en pausa. Continuará desde el mismo punto.",
  "Preparing the model…": "Preparando el modelo…",
  "Installing the engine…": "Instalando el motor…",
  "Checking this computer…": "Revisando este equipo…",
  "Could not get the engine status.": "No se pudo obtener el estado del motor.",
  "Could not set up the local engine.": "No se pudo preparar el motor local.",
  "Choose folders to load skills from. Your selection is saved in the current configuration.":
    "Buscar paquetes SKILL.md en estas carpetas.",
  "Takes effect after saving, with no restart needed. Active tasks use the new set on their next run.":
    "Se aplica en la siguiente ejecución tras guardar.",
  "All sources are disabled. No skills will be loaded after saving.":
    "Todas las fuentes están desactivadas. Tras guardar, no se cargarán habilidades.",
  "The saved set of skills is shown below. Save your changes to update the list.":
    "A continuación se muestra el conjunto de habilidades guardado. Guarda los cambios para actualizar la lista.",
  "Loaded skills": "Habilidades cargadas",
  "Reload skills": "Volver a cargar habilidades",
  "Source: {0}. Trust: {1}.": ["Fuente: ", 0, ". Confianza: ", 1, "."],
  "Trust skill": "Confiar en la habilidad",
  "Allow instructions to be loaded. Tool restrictions still apply.":
    "Permitir la carga de instrucciones. Se mantienen las restricciones de las herramientas.",
  "Trust skill {0}": ["Confiar en la habilidad ", 0, ""],
  "No additional files.": "No hay archivos adicionales.",
  " (showing the start of the file)": " (se muestra el inicio del archivo)",
  "Close preview": "Cerrar vista",
  "No skills.": "No hay habilidades.",
  "Skill issues: {0}": ["Problemas con las habilidades: ", 0, ""],
  "Request from server {0}": ["Solicitud del servidor ", 0, ""],
  "Authorization for {0}": ["Autorización ", 0, ""],
  "The server is asking to open a page. Check the address before opening it.":
    "El servidor solicita abrir una página. Comprueba la dirección antes de abrirla.",
  "Open page": "Abrir página",
  Select: "Selecciona",
  "Allow MCP server authorization in the browser?":
    "¿Permitir la autorización del servidor MCP en el navegador?",
  "Requested permissions: {0}. Tokens will be saved in secure storage.": [
    "Permisos solicitados: ",
    0,
    ". Los tokens se guardarán en el almacenamiento seguro.",
  ],
  Send: "Enviar",
  "Allow and open": "Permitir y abrir",
  "Arguments, one per line": "Argumentos, uno por línea",
  Disabled: "Desactivado",
  "Not connected": "Sin conexión",
  Authorization: "Autenticación",
  "No entries.": "No hay entradas.",
  "Add server": "Añadir servidor",
  "Attach resource: {0}": ["Adjuntar recurso: ", 0],
  "Prompt: {0}": ["Prompt: ", 0],
  "Add to message": "Añadir al mensaje",
  "Context added to the message draft. Close settings to review and send it.":
    "El contexto se ha añadido al borrador del mensaje. Cierra los ajustes para revisarlo y enviarlo.",
  Tool: "Herramienta",
  "Spoken answers": "Respuestas habladas",
  "Speech synthesis": "Síntesis de voz",
  "Speech synthesis provider": "Proveedor de síntesis",
  "The reply text is sent to the selected provider.":
    "El texto de la respuesta se envía al proveedor seleccionado.",
  "Speech synthesis model": "Modelo de síntesis",
  Voice: "Voz",
  "Female {0}": ["Femenina ", 0, ""],
  "Male {0}": ["Masculina ", 0, ""],
  "Voice engine": "Motor de voz",
  "Speaking speed": "Velocidad del habla",
  "Specify a voice.": "Indica una voz.",
  "The install downloads about 400 MB. After that, speech is made on this computer.":
    "La instalación descarga unos 400 MB. Después, la voz se genera en este equipo.",
} as const;
