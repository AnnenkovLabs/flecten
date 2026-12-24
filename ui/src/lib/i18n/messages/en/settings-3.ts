// Plain interface copy. Keep runtime values as numeric parts.
export default {
  "Speech recognition provider": "Speech recognition provider",
  "Audio is sent to the selected provider.":
    "Requires an OpenAI-compatible /audio/transcriptions endpoint.",
  "Current provider": "Current provider",
  "Speech recognition model": "Speech recognition model",
  "Speech language": "Speech language",
  Russian: "Russian",
  Ukrainian: "Ukrainian",
  "Installing the engine and downloading the model. This may take a few minutes…":
    "Installing the engine and downloading the model. This may take a few minutes…",
  "Checking the local installation…": "Checking the local installation…",
  "Could not get the engine status.": "Could not get the engine status.",
  "Could not set up the local engine.": "Could not set up the local engine.",
  "Installation canceled. Downloaded models are kept.":
    "Installation canceled. Downloaded models are kept.",
  "Local model": "Local model",
  "Local faster-whisper model": "Local faster-whisper model",
  Processing: "Processing",
  "Speech recognition processing": "Speech recognition processing",
  CPU: "CPU",
  "NVIDIA GPU": "NVIDIA GPU",
  "Vosk language and model": "Vosk language and model",
  "Local Vosk model": "Local Vosk model",
  "After installation, audio is processed on this computer.":
    "Runs offline after setup; audio stays on this machine.",
  "Check installation": "Check installation",
  "Install engine and model": "Install engine and model",
  "NVIDIA requires CUDA 12 and cuDNN 9.": "NVIDIA requires CUDA 12 and cuDNN 9.",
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
} as const;
