// Plain interface copy. Keep runtime values as numeric parts.
export default {
  "This project is already open in another Flecten window. Close it and send the message again, or open a different project.":
    "El proyecto ya está abierto en otra ventana de Flecten. Ciérrala y vuelve a enviar el mensaje o abre otro proyecto.",
  "The core returned an invalid response.": "Respuesta no válida del proceso del agente.",
  "The provider is not configured. Open Settings and check the key.":
    "El proveedor no está configurado. Abre los ajustes y revisa la clave.",
  "Connection to the core was lost. Start the task again.":
    "Se perdió la conexión con el proceso del agente. Haz clic en Continuar.",
  "The core is only available in the app.": "Requiere la aplicación de escritorio de Flecten.",
  "The provider reached its limit.": "El proveedor alcanzó su límite.",
  "The provider rate-limited requests.": "El proveedor limitó la frecuencia de las solicitudes.",
  "The subscription's 5-hour limit has been reached.":
    "Se agotó el límite de 5 horas de la suscripción.",
  "The subscription's weekly limit has been reached.":
    "Se agotó el límite semanal de la suscripción.",
  "Your provider account has run out of funds. Add funds or use a different key.":
    "La cuenta del proveedor se quedó sin saldo. Recarga el saldo o cambia la clave.",
  "at {0}": ["a las ", 0],
  "{0} at {1}": [0, " a las ", 1],
  "{0} Resets {1}.": [0, " Se restablece ", 1, "."],
  "The run stopped with an error. See the reason below.":
    "La ejecución se detuvo por un error. El motivo se indica a continuación.",
  "Rate limit": "Límite de solicitudes",
  "5-hour limit": "Límite de 5 horas",
  "Weekly limit": "Límite semanal",
  "No connection to provider": "Sin conexión con el proveedor",
  "Provider overloaded": "Proveedor sobrecargado",
  "Compacting context and retrying": "Comprimiendo el contexto y reintentando",
  "Retrying request": "Reintentando la solicitud",
  "the primary model hit its rate limit": "el modelo principal alcanzó el límite de solicitudes",
  "the primary model ran out of quota": "el modelo principal agotó su cuota",
  "the primary model's provider is overloaded":
    "el proveedor del modelo principal está sobrecargado",
  "no connection to the primary model": "no hay conexión con el modelo principal",
  "the primary model did not respond in time": "el modelo principal no respondió a tiempo",
  "the proxy blocked the request to the primary model":
    "el proxy bloqueó la solicitud al modelo principal",
  "the primary model failed recently, so the request went straight to the next model":
    "el modelo principal falló hace poco, la solicitud pasó directamente al siguiente",
  "the primary model did not respond": "el modelo principal no respondió",
  "sending again": "enviando de nuevo",
  "retrying in {0} s": ["reintento en ", 0, " s"],
  "resuming automatically in {0} min, {1}": ["continuaré automáticamente en ", 0, " min, ", 1],
  "resuming automatically {0}": ["continuaré automáticamente ", 0],
  "The task is still running. Stop it first": "La tarea sigue en curso: detenla primero",
  "Task moved to trash": "Tarea movida a la papelera",
  "The server did not return a new task": "No se pudo crear una nueva tarea",
  "Task copied": "Tarea copiada",
  project: "proyecto",
  you: "tú",
  "Could not open task: {0}": ["No se pudo abrir la tarea: ", 0],
  "Message was not queued: {0}": ["No se añadió el mensaje a la cola: ", 0],
  "The core is only available in the app. Open the Electron window.":
    "Requiere la aplicación de escritorio de Flecten.",
  "Could not stop: {0}": ["No se pudo detener: ", 0],
  task: "tarea",
  "Could not open the task. Select it again. {0}": [
    "No se pudo abrir la tarea. Vuelve a seleccionarla. ",
    0,
  ],
  "“{0}” is waiting for permission: {1}": ["«", 0, "» espera autorización: ", 1],
  "“{0}”: background command finished": ["«", 0, "»: el comando en segundo plano terminó"],
  "The core cannot start. Check Settings and restart the app.":
    "El proceso del agente no puede iniciarse. Revisa Ajustes y reinicia Flecten.",
  "The core stopped during the run. Restarting":
    "El proceso del agente se detuvo durante la ejecución. Reiniciando…",
  "Restarting core": "Reiniciando agente…",
  ", waiting for you: {0}": [", esperando tu respuesta: ", 0],
  "Resuming interrupted tasks: {0}{1}": ["Reanudando las tareas interrumpidas: ", 0, 1],
  "Interrupted tasks: {0}. Open a task and click Continue": [
    "Tareas interrumpidas: ",
    0,
    ". Abre la tarea y pulsa «Continuar»",
  ],
  "Collapse calls": "Contraer llamadas",
  "Show each call": "Mostrar cada llamada",
  "Hide details": "Ocultar detalles",
  "Show details": "Mostrar detalles",
  "Cancel call: the process will stop and the model will be notified of the cancellation":
    "Detener esta llamada y terminar sus procesos hijos",
  "Cancel: {0}": ["Cancelar: ", 0],
  action: "acción",
  actions: "acciones",
  thinking: "pensando",
  thought: "pensó",
  "Hide actions": "Ocultar acciones",
  "Show actions": "Mostrar acciones",
  Worked: "Trabajó",
  "Background commands and run budget": "Comandos en segundo plano y presupuesto de ejecución",
  "Stop background command {0}": ["Detener comando en segundo plano ", 0],
  "Limit reached": "Límite alcanzado",
  "Near limit": "Cerca del límite",
  "Scroll down, new messages: {0}": ["Ir abajo, mensajes nuevos: ", 0],
  "Scroll to latest message": "Ir abajo, al último mensaje",
  "Task progress": "Progreso de la tarea",
  "Scroll down": "Ir abajo",
  "Search conversation": "Buscar en la conversación",
  "Previous match": "Coincidencia anterior",
  "Next match": "Coincidencia siguiente",
  "Close search": "Cerrar búsqueda",
  times: "vez",
  " {0} s": [" ", 0, " s"],
  "Out of credits": "Sin saldo disponible",
  "Authentication failed": "Error de autenticación",
  "Your API key was rejected or is missing. Check the key in Providers.":
    "La clave API fue rechazada o falta. Revisa la clave en Proveedores.",
  "Access denied": "Acceso denegado",
  "This key does not have permission for the selected model or endpoint.":
    "Esta clave no tiene permiso para el modelo o endpoint seleccionado.",
  "Model not found": "Modelo no encontrado",
  "The provider could not find this model or endpoint. Choose another model in Providers.":
    "El proveedor no encontró este modelo o endpoint. Elige otro modelo en Proveedores.",
  "Blocked by safety policy": "Bloqueado por política de seguridad",
  "The provider's safety filter blocked this request. Rephrase your prompt and try again.":
    "El filtro de seguridad del proveedor bloqueó esta solicitud. Reformula tu mensaje e inténtalo de nuevo.",
  "Context window is full": "Ventana de contexto llena",
  "The conversation still exceeds the model limit after split compaction. Compact history or start a new task.":
    "La conversación sigue superando el límite del modelo tras la compactación por partes. Compacta el historial o inicia una nueva tarea.",
  "Invalid request": "Solicitud no válida",
  "The provider rejected the request parameters. Check your model settings or attachments.":
    "El proveedor rechazó los parámetros de la solicitud. Revisa la configuración del modelo o los archivos adjuntos.",
  "Usage limit reached": "Límite de uso alcanzado",
  "Open Providers": "Abrir Proveedores",
  "Compact context": "Compactar contexto",
} as const;
