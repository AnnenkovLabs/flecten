// Plain interface copy. Keep runtime values as numeric parts.
export default {
  Never: "Nunca",
  On: "Ativado",
  Off: "Desativado",
  Keep: "Manter",
  Clear: "Limpar",
  "Hide from selection": "Ocultar da seleção",
  Capabilities: "Recursos",
  Test: "Verificação",
  "Tested: {0}": ["Verificado: ", 0],
  text: "texto",
  tools: "ferramentas",
  reasoning: "raciocínio",
  "not tested": "não verificado",
  "Testing…": "Verificando…",
  "Text {0}, tools {1}, reasoning {2}.": [
    "Texto ",
    0,
    ", ferramentas ",
    1,
    ", raciocínio ",
    2,
    ".",
  ],
  "Add provider": "Adicionar provedor",
  "Choose a service from the catalog or connect your own server.":
    "Escolha um serviço do catálogo ou conecte seu próprio servidor.",
  "How to add": "Como adicionar",
  "From catalog": "Do catálogo",
  "Custom server": "Servidor próprio",
  "Search the provider catalog": "Buscar provedor no catálogo",
  "Loading model catalog…": "Carregando catálogo de modelos…",
  "No results found.": "Nenhum resultado encontrado.",
  "Change your search or switch to the “Custom server” tab.":
    "Altere a busca ou acesse a aba “Servidor próprio”.",
  "API URL": "Endereço da API",
  "Base URL, usually ending in /v1.": "Endereço base, geralmente termina em /v1.",
  "API key": "Chave de API",
  "optional for a local server": "opcional para servidor local",
  "Scanning API…": "Consultando a API…",
  "Connect and find models": "Conectar e buscar modelos",
  "Check connection before adding": "Verificar conexão antes de adicionar",
  "Turn off if your provider blocks checks. Add models manually after adding the provider.":
    "Desative se o provedor bloquear a verificação. Após adicionar o provedor, adicione os modelos manualmente.",
  "Add without checking": "Adicionar sem verificar",
  "The app will get the model list from the API and fill in context limits and capabilities from the catalog.":
    "O sistema lerá a lista de modelos da API e completará as informações de contexto e recursos com os dados do catálogo.",
  "Provider added without checking. Add models manually in the Models tab.":
    "Provedor adicionado sem verificação. Adicione os modelos manualmente na aba Modelos.",
  "Auto-filled from the model catalog. Override when a proxy or custom endpoint differs.":
    "Preenchido pelo catálogo de modelos. Altere se o seu proxy ou servidor funcionar de forma diferente.",
} as const;
