// Plain interface copy. Keep runtime values as numeric parts.
export default {
  Never: "Nunca",
  On: "Activado",
  Off: "Desactivado",
  Keep: "Conservar",
  Clear: "Borrar",
  "Hide from selection": "Ocultar en el selector",
  Capabilities: "Capacidades",
  Test: "Comprobación",
  "Tested: {0}": ["Comprobado: ", 0],
  text: "texto",
  tools: "herramientas",
  reasoning: "razonamiento",
  "not tested": "sin comprobar",
  "Testing…": "Comprobando…",
  "Text {0}, tools {1}, reasoning {2}.": [
    "Texto ",
    0,
    ", herramientas ",
    1,
    ", razonamiento ",
    2,
    ".",
  ],
  "Add provider": "Añadir proveedor",
  "Choose a service from the catalog or connect your own server.":
    "Elige un servicio del catálogo o conecta tu propio servidor.",
  "How to add": "Método para añadir",
  "From catalog": "Del catálogo",
  "Custom server": "Servidor propio",
  "Search the provider catalog": "Buscar proveedor en el catálogo",
  "Loading model catalog…": "Cargando el catálogo de modelos…",
  "No results found.": "No se encontraron resultados.",
  "Change your search or switch to the “Custom server” tab.":
    "Cambia la búsqueda o ve a la pestaña «Servidor propio».",
  "API URL": "Dirección de la API",
  "Base URL, usually ending in /v1.": "Dirección base, normalmente termina en /v1.",
  "API key": "Clave de API",
  "optional for a local server": "opcional para un servidor local",
  "Scanning API…": "Consultando la API…",
  "Connect and find models": "Conectar y buscar modelos",
  "Check connection before adding": "Comprobar la conexión antes de añadir",
  "Turn off if your provider blocks checks. Add models manually after adding the provider.":
    "Desactiva esta opción si el proveedor bloquea la comprobación. Tras añadir el proveedor, añade los modelos manualmente.",
  "Add without checking": "Añadir sin comprobar",
  "The app will get the model list from the API and fill in context limits and capabilities from the catalog.":
    "La aplicación obtendrá la lista de modelos de la API y completará los datos de contexto y capacidades con la información del catálogo.",
  "Provider added without checking. Add models manually in the Models tab.":
    "Proveedor añadido sin comprobar. Añade los modelos manualmente en la pestaña Modelos.",
  "Auto-filled from the model catalog. Override when a proxy or custom endpoint differs.":
    "Se rellena desde el catálogo de modelos. Cámbialo si tu proxy o servidor difiere.",
} as const;
