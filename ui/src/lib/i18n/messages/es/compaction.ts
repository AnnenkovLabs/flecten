// Compaction row and context meter. Keep runtime values as numeric parts.
export default {
  "Will compact before the next step": "Se compactará antes del siguiente paso",
  "Compacting the chat": "Compactando el chat",
  "Compacting…": "Compactando…",
  "Chat compacted": "Chat compactado",
  "Could not compact the chat": "No se pudo compactar el chat",
  "Compaction stopped. The history is unchanged":
    "Compactación detenida. El historial no ha cambiado",
  "Compaction was interrupted. The history is unchanged":
    "La compactación se interrumpió. El historial no ha cambiado",
  "The chat got too long for the model": "El chat ya era demasiado largo para el modelo",
  "The agent asked for it": "Lo pidió el agente",
  "Focus: {0}": ["Enfoque: ", 0],
  "You can still read the messages above. The agent now works from this summary and the latest messages.":
    "Los mensajes de arriba se pueden seguir leyendo. El agente ahora trabaja con este resumen y los últimos mensajes.",
  "The summary model failed, so a simpler summary was made.":
    "El modelo de resumen falló, así que se hizo un resumen más simple.",
  "The chat is still short": "El chat todavía es corto",
  "The summary would not have been shorter": "El resumen no habría sido más corto",
  "The model could not write the summary": "El modelo no pudo escribir el resumen",
  "Summaries failed several times in a row": "El resumen falló varias veces seguidas",
  "The model's context window is too small":
    "La ventana de contexto del modelo es demasiado pequeña",
  "A hook blocked it": "Un hook lo bloqueó",
  "Older tool output was cut instead of summarized":
    "En lugar de resumir, se recortó la salida antigua de herramientas",
  "Try again": "Reintentar",
  "It compacts on its own when the chat gets too long for the model.":
    "Se compacta solo cuando el chat es demasiado largo para el modelo.",
} as const;
