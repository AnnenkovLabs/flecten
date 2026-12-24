// Plain interface copy. Keep runtime values as numeric parts.
export default {
  "Speech recognition provider": "Speech recognition provider",
  "Audio is sent to the selected provider.":
    "Requires an OpenAI-compatible /audio/transcriptions endpoint.",
  "Current provider": "Current provider",
  "Speech recognition model": "Speech recognition model",
  "Speech language": "Speech language",
  "On this computer": "On this computer",
  "{0}: from your system and keyboard layouts": [0, ": from your system and keyboard layouts"],
  "Flecten will check this computer and recommend a model. The recognition engine takes about 23 MB.":
    "Flecten will check this computer and recommend a model. The recognition engine takes about 23 MB.",
  "Pick a model": "Pick a model",
  "Recommended model": "Recommended",
  "{0}% errors in your languages": [0, "% errors in your languages"],
  "Errors: share of wrong words on the public FLEURS recordings.":
    "Errors: share of wrong words on the public FLEURS recordings.",
  "Doesn't know: {0}": ["Doesn't know: ", 0],
  "Slow on this computer": "Slow on this computer",
  "Not enough memory": "Not enough memory",
  Download: "Download",
  "Download {0}": ["Download ", 0],
  Downloaded: "Downloaded",
  "Download paused. It continues from the same place.":
    "Download paused. It continues from the same place.",
  "Preparing the model…": "Preparing the model…",
  "Installing the engine…": "Installing the engine…",
  "Checking this computer…": "Checking this computer…",
  "Could not get the engine status.": "Could not get the engine status.",
  "Could not set up the local engine.": "Could not set up the local engine.",
  "Choose folders to load skills from. Your selection is saved in the current configuration.":
    "Scan these directories for SKILL.md packages.",
  "Takes effect after saving, with no restart needed. Active tasks use the new set on their next run.":
    "Applies on the next run after saving.",
  "All sources are disabled. No skills will be loaded after saving.":
    "All sources are disabled. No skills will be loaded after saving.",
  "The saved set of skills is shown below. Save your changes to update the list.":
    "The saved set of skills is shown below. Save your changes to update the list.",
  "Loaded skills": "Loaded skills",
  "Reload skills": "Reload skills",
  "Source: {0}. Trust: {1}.": ["Source: ", 0, ". Trust: ", 1, "."],
  "Trust skill": "Trust skill",
  "Allow instructions to be loaded. Tool restrictions still apply.":
    "Allow instructions to be loaded. Tool restrictions still apply.",
  "Trust skill {0}": ["Trust skill ", 0],
  "No additional files.": "No additional files.",
  " (showing the start of the file)": " (showing the start of the file)",
  "Close preview": "Close preview",
  "No skills.": "No skills.",
  "Skill issues: {0}": ["Skill issues: ", 0],
  "Request from server {0}": ["Request from server ", 0],
  "Authorization for {0}": ["Authorization for ", 0],
  "The server is asking to open a page. Check the address before opening it.":
    "The server is asking to open a page. Check the address before opening it.",
  "Open page": "Open page",
  Select: "Select",
  "Allow MCP server authorization in the browser?":
    "Allow MCP server authorization in the browser?",
  "Requested permissions: {0}. Tokens will be saved in secure storage.": [
    "Requested permissions: ",
    0,
    ". Tokens will be saved in secure storage.",
  ],
  Send: "Send",
  "Allow and open": "Allow and open",
  "Arguments, one per line": "Arguments, one per line",
  Disabled: "Disabled",
  "Not connected": "Not connected",
  Authorization: "Authorization",
  "No entries.": "No entries.",
  "Add server": "Add server",
  "Attach resource: {0}": ["Attach resource: ", 0],
  "Prompt: {0}": ["Prompt: ", 0],
  "Add to message": "Add to message",
  "Context added to the message draft. Close settings to review and send it.":
    "Context added to the message draft. Close settings to review and send it.",
  Tool: "Tool",
  "Spoken answers": "Spoken answers",
  "Speech synthesis": "Speech synthesis",
  "Speech synthesis provider": "Speech synthesis provider",
  "The reply text is sent to the selected provider.":
    "The reply text is sent to the selected provider.",
  "Speech synthesis model": "Speech synthesis model",
  Voice: "Voice",
  "Female {0}": ["Female ", 0, ""],
  "Male {0}": ["Male ", 0, ""],
  "Voice engine": "Voice engine",
  "Speaking speed": "Speaking speed",
  "Specify a voice.": "Specify a voice.",
  "The install downloads about 400 MB. After that, speech is made on this computer.":
    "The install downloads about 400 MB. After that, speech is made on this computer.",
} as const;
