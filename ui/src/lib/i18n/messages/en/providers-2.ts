// Plain interface copy. Keep runtime values as numeric parts.
export default {
  Never: "Never",
  On: "On",
  Off: "Off",
  Keep: "Keep",
  Clear: "Clear",
  "Hide from selection": "Hide from selection",
  Capabilities: "Capabilities",
  Test: "Test",
  "Tested: {0}": ["Tested: ", 0],
  text: "text",
  tools: "tools",
  reasoning: "reasoning",
  "not tested": "not tested",
  "Testing…": "Testing…",
  "Text {0}, tools {1}, reasoning {2}.": ["Text ", 0, ", tools ", 1, ", reasoning ", 2, "."],
  "Add provider": "Add provider",
  "Choose a service from the catalog or connect your own server.":
    "Choose a service from the catalog or connect your own server.",
  "How to add": "How to add",
  "From catalog": "From catalog",
  "Custom server": "Custom server",
  "Search the provider catalog": "Search the provider catalog",
  "Loading model catalog…": "Loading model catalog…",
  "No results found.": "No results found.",
  "Change your search or switch to the “Custom server” tab.":
    "Change your search or switch to the “Custom server” tab.",
  "API URL": "API URL",
  "Base URL, usually ending in /v1.": "Base URL, usually ending in /v1.",
  "API key": "API key",
  "optional for a local server": "optional for a local server",
  "Scanning API…": "Scanning API…",
  "Connect and find models": "Connect and find models",
  "Check connection before adding": "Check connection before adding",
  "Turn off if your provider blocks checks. Add models manually after adding the provider.":
    "Turn off if your provider blocks checks. Add models manually after adding the provider.",
  "Add without checking": "Add without checking",
  "The app will get the model list from the API and fill in context limits and capabilities from the catalog.":
    "The app will get the model list from the API and fill in context limits and capabilities from the catalog.",
  "Provider added without checking. Add models manually in the Models tab.":
    "Provider added without checking. Add models manually in the Models tab.",
  "Auto-filled from the model catalog. Override when a proxy or custom endpoint differs.":
    "Auto-filled from the model catalog. Override when a proxy or custom endpoint differs.",
} as const;
