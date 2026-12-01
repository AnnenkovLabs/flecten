export default {
  "Module request queue is full. Wait for a pending request to finish.":
    "La cola de solicitudes del módulo está llena. Espera a que termine una solicitud pendiente.",
  "Project service": "Servicio del proyecto",
  "Native module code runs with the permissions of the agent process.":
    "El código nativo del módulo se ejecuta con los permisos del proceso del agente.",
  "Project services start when this module and project are trusted.":
    "Los servicios del proyecto se inician cuando se confía en el módulo y el proyecto.",
  "Session services start when the agent activates this module.":
    "Los servicios de la sesión se inician cuando el agente activa el módulo.",
  "Use module interface": "Usar interfaz del módulo",
  "Stop using module interface": "Dejar de usar la interfaz del módulo",
  "Native interface restored. Press Ctrl+Shift+F12 to resume module interfaces.":
    "Interfaz original restaurada. Pulsa Ctrl+Shift+F12 para reanudar las interfaces de módulos.",
  "Module interfaces resumed.": "Interfaces de módulos reanudadas.",
  "Interface changes can replace the entire app. Ctrl+Shift+F12 restores the native interface.":
    "Los módulos pueden reemplazar toda la interfaz. Ctrl+Shift+F12 restaura la interfaz original.",

  Modules: "Módulos",
  "Module folder": "Carpeta del módulo",
  "On demand": "Bajo demanda",
  "Could not load modules": "No se pudieron cargar los módulos",
  "Could not update module": "No se pudo actualizar el módulo",
  "Could not load module surface": "No se pudo abrir la interfaz del módulo",
  "Loading module surface…": "Cargando interfaz del módulo…",
  "The agent activates tools, instructions, hooks and workspace surfaces for the current task. Other modules stay out of context.":
    "El agente activa herramientas, instrucciones, hooks e interfaces para la tarea actual. Los demás módulos quedan fuera del contexto.",
  "Add a package containing .flecten-module/module.json, then review and trust its version.":
    "Añade un paquete con .flecten-module/module.json, revisa su contenido y confía en la versión.",
  "Reload local changes automatically": "Recargar cambios locales automáticamente",
  "Development reload trusts future edits in this folder. Active chats apply them between agent turns.":
    "El modo de desarrollo confía en los cambios futuros de esta carpeta. Los chats activos los aplican entre los turnos del agente.",
  "No modules installed. Add a module folder to get started.":
    "No hay módulos instalados. Añade una carpeta de módulo para empezar.",
  "Module installed. Turn it on to activate.": "Módulo instalado. Actívalo con el interruptor.",
  "Drop a local module folder from your computer.":
    "Arrastra una carpeta de módulo local desde tu equipo.",
  "Install a custom module": "Instalar un módulo personalizado",
  "Drop module folder to install": "Suelta la carpeta del módulo para instalar",
  "Choose a folder containing .flecten-module/module.json, or drop it here. New modules start turned off.":
    "Elige una carpeta con .flecten-module/module.json o arrástrala aquí. Los módulos nuevos empiezan desactivados.",
  "Choose folder": "Elegir carpeta",
  "Or enter a folder path": "O escribir una ruta",
  Install: "Instalar",
  "Enable module {0}": ["Activar módulo ", 0],
  "Open folder": "Abrir carpeta",
  "Installing copies the package into this project in the off state. Turn it on whenever you are ready.":
    "La instalación copia el paquete en este proyecto desactivado. Actívalo cuando quieras usarlo.",
  "Missing dependencies from this catalog are installed together.":
    "Las dependencias que falten de este catálogo se instalan juntas.",
} as const;
