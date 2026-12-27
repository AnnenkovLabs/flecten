export default {
  "Main model": "Modelo principal",
  "Default main model": "Modelo principal predeterminado",
  "Used when Talker and Worker is off, and as the fallback for role defaults.":
    "Se usa en chats de un solo agente y como respaldo para roles sin modelo propio.",
  "Defaults apply to new chats. You can still choose a model in the message box.":
    "Se aplica a los nuevos chats. Puedes cambiar el modelo en cada chat desde el cuadro de mensaje.",
  "Talker handles your conversation. Worker carries out tasks with tools, for any kind of work.":
    "Talker mantiene la conversación ágil mientras Worker ejecuta herramientas y edita archivos en otra sesión.",
  "Talker model": "Modelo de Talker",
  "Worker model": "Modelo de Worker",
  "Understands requests, asks questions, and explains progress and results.":
    "Comprende solicitudes, hace preguntas y explica el progreso y los resultados.",
  "Executes tasks. A model selected in the message box overrides this default for that chat.":
    "Ejecuta herramientas y edita archivos. Se reemplaza si eliges otro modelo en el chat.",
  "Use chat model": "Usar modelo del chat",
  "Use main model": "Usar modelo principal",
  "Subagent models": "Modelos de subagentes",
  "Role issues: {0}": ["Problemas con los roles: ", 0],
  "Choose a default for each role. Unset roles inherit the model of the agent that starts them.":
    "Elige un modelo para cada rol. Los roles sin configurar heredan el modelo del agente que los inicia.",
  "Use parent model": "Usar modelo del agente principal",
  Explore: "Explorar",
  Implement: "Ejecutar",
  Review: "Revisar",
  "Find information and understand the task.": "Búsqueda y análisis del código en modo lectura.",
  "Carry out a focused assignment.": "Cambios acotados en código y verificación.",
  "Check results and identify risks.": "Revisión de diffs, casos límite y regresiones.",
  "Choose an enabled model that supports tools.":
    "Elige un modelo habilitado que admita herramientas.",
  "Choose a variant available for this model.": "Elige una variante disponible para este modelo.",
  "Reasoning level": "Nivel de razonamiento",
  "Model default": "Predeterminado del modelo",
  "Reasoning is not supported": "El modelo no admite razonamiento",
  "Select a model first": "Selecciona un modelo primero",
  "Changing reasoning selects the inherited model for this role.":
    "Cambiar el razonamiento fija el modelo heredado para este rol.",
  "Default: no reasoning": "Predeterminado: sin razonamiento",
  "Default: low": "Predeterminado: bajo",
  "Reasoning is set by the model variant.":
    "El nivel de razonamiento lo determina la variante del modelo.",
} as const;
